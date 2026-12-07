//! Autopilot: the chain that runs by itself after the CEO hands Elvin a task (D-032).
//!
//! received task -> live council (Elvin and Levi independently, Hange only when they disagree,
//! Elvin's final decision) -> when the decision lets the work go ahead, Elvin hands it to the
//! project's assigned employee -> that employee's coding worker runs in an isolated worktree.
//!
//! Every gate that already exists still applies: the worker only starts on a task the council
//! left `ready`, its result is verified and kept on a work branch, and merging into the base
//! branch stays a human approval (`merge_queue`). Autopilot only removes the manual button
//! presses between those steps.
//!
//! Up to five tasks move at the same time and each employee works on up to three at once (both
//! set by environment variables). Elvin and Levi never see each other's opinion: the council
//! gives both the same frozen packet and compares the answers afterwards. Every council call
//! and every worker is its own CLI process that does one thing, and every worker gets its own
//! git worktree, which is removed when the Run ends (the verified commit stays on its work
//! branch for the human merge). Each stage is written to
//! the task's event stream (`autopilot_*`) so the UI and people can see where a task is and why
//! it stopped. On the next start, unfinished jobs left mid-flight when the server stopped
//! are automatically resumed (up to `MAX_AUTO_RESUME_ATTEMPTS` = 2 times) unless disabled via
//! `V2_AUTOPILOT_AUTO_RESUME=off`.

use crate::core::{
    append_event, hash_text, EmployeeRecord, Ledger, ProjectRecord, RunRecord, TaskInput,
    TaskRecord,
};
use crate::council::{run_dynamic_live_council, CouncilDecision};
use crate::errors::{CoreError, CoreResult};
use crate::isolation::ProjectAssignmentRecord;
use crate::providers::cli_agents::{
    ALLOW_EXTERNAL_TOOLS_METADATA_KEY, READ_ONLY_REPO_DIR_METADATA_KEY,
};
use crate::providers::{
    redact_secrets_preserving_newlines, resolve_provider_with_effort, strip_leaked_tool_markup,
    ExecutionMode, ModelRequest, ModelResponseStatus,
};
use crate::worker::{execute_single_worker_run, ProviderWorkerExecutor, WorkerRunRequest};
use rusqlite::params;
use serde::Serialize;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Condvar, Mutex, OnceLock};

pub const ACTOR: &str = "v2-autopilot";

pub const EVENT_QUEUED: &str = "autopilot_queued";
pub const EVENT_COUNCIL_STARTED: &str = "autopilot_council_started";
pub const EVENT_COUNCIL_FINISHED: &str = "autopilot_council_finished";
pub const EVENT_DISPATCHED: &str = "autopilot_dispatched";
pub const EVENT_REROUTED: &str = "autopilot_rerouted";
pub const EVENT_FINISHED: &str = "autopilot_finished";
pub const EVENT_STOPPED: &str = "autopilot_stopped";

const AUTO_REROUTE_TAG_PREFIX: &str = "[타 프로젝트 자율 인계 #1:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutopilotJob {
    pub task_id: String,
    /// The CEO named an employee directly. `None` means Elvin hands it to the project's
    /// assigned employee.
    pub assign_to: Option<String>,
    /// Skip Levi/Hange council and record a direct Elvin solo approval before executing work.
    pub solo: bool,
    /// Consult / plan / checklist mode: run the live Council (Elvin + Levi + Hange) and report
    /// the plan/answer directly to the CEO without dispatching a coding worker or editing files.
    pub plan_only: bool,
}

/// Where the runner is, for the screen. Kept in memory only; the ledger events are the record.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AutopilotStatus {
    pub enabled: bool,
    /// Tasks run at the same time.
    pub parallel: usize,
    /// Tasks one employee works on at the same time.
    pub per_employee: usize,
    pub running: Vec<CurrentJob>,
    pub queued: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CurrentJob {
    pub task_id: String,
    /// `council`, `waiting` (for a free slot of the employee) or `work`.
    pub stage: String,
    pub employee_id: Option<String>,
}

/// Outcome of the council step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CouncilStep {
    pub session_id: Option<String>,
    /// `proceed`, `revise`, `ask_user`, `block`, or empty when no final decision was written.
    pub decision: String,
    /// The task is `ready` for a worker.
    pub proceed: bool,
    pub reason: Option<String>,
}

/// Outcome of the worker step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkStep {
    pub run_id: String,
    pub final_state: String,
    pub failure_reason: Option<String>,
    pub preserved_commit: Option<String>,
}

/// Actor recorded on merges the autopilot makes under the CEO's standing approval (D-034).
pub const AUTO_MERGE_ACTOR: &str = "ceo-standing-approval";

/// Outcome of the merge step after a verified Run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeStep {
    pub merge_commit: String,
}

/// The model-calling and repository-changing steps, separated so tests can run the chain
/// without real models or repositories.
pub trait AutopilotSteps {
    /// Checks repository, branch, assignee, worker capability, and verification settings before
    /// spending council tokens. Returns `Ok(Some(reason))` to stop early with a clear message.
    fn preflight(
        &self,
        _ledger: &Ledger,
        _task_id: &str,
        _job: &AutopilotJob,
    ) -> CoreResult<Option<String>> {
        Ok(None)
    }
    /// Consult / plan / checklist mode (`plan_only`): runs Elvin directly with read-only
    /// repository inspection tools and returns a plain-Korean CEO report in Markdown.
    /// Returns `Ok(None)` in unit tests that do not override this step so they fall through
    /// to the council fixture.
    fn consult(&self, _ledger: &mut Ledger, _task_id: &str) -> CoreResult<Option<String>> {
        Ok(None)
    }
    /// Single-orchestrator (Elvin) read-only work-order briefing for fast-track tasks: inspects
    /// the repository and writes grounded direction, target files, guardrails, and verification
    /// criteria for the assigned employee before coding starts.
    /// Returns `Ok(None)` in unit tests that do not override this step.
    fn solo_briefing(&self, _ledger: &mut Ledger, _task_id: &str) -> CoreResult<Option<String>> {
        Ok(None)
    }
    fn council(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<CouncilStep>;
    fn work(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        employee: &EmployeeRecord,
        assignment: Option<&ProjectAssignmentRecord>,
    ) -> CoreResult<WorkStep>;
    /// Merges the verified Run into the project's base branch. An error leaves it for the CEO.
    fn merge(&self, ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep>;
    /// When a Worker stops with zero file changes because the target files live in another
    /// registered project repository, Elvin selects that target project so the autopilot can
    /// hand the task and investigation memo straight to that project's assigned employee without
    /// pausing to ask the CEO for permission.
    fn decide_cross_project_reroute(
        &self,
        ledger: &Ledger,
        task: &TaskRecord,
        worker_summary: &str,
    ) -> CoreResult<Option<ProjectRecord>> {
        detect_deterministic_reroute_target(ledger, task, worker_summary, false)
    }
}

/// Whether verified work merges by itself: on unless `V2_AUTO_MERGE` is 0/false/off/no.
pub fn auto_merge_from_env() -> bool {
    std::env::var("V2_AUTO_MERGE")
        .map(|v| switch_is_on(&v))
        .unwrap_or(true)
}

/// What kind of problem stopped an automatic merge, for the screen.
pub(crate) fn merge_problem_kind(reason: &str) -> &'static str {
    if reason.contains("conflicts with") {
        "conflict"
    } else if reason.contains("uncommitted changes") {
        "uncommitted_changes"
    } else if reason.contains("changed after verification") {
        "branch_moved"
    } else if reason.contains("auto merge is off") {
        "auto_merge_off"
    } else if reason.contains("changed existing tests or checks") {
        // D-031: findings wait for a person's acknowledgement before any approval.
        "weakening"
    } else if reason.contains("independent review did not pass") {
        // D-036: only a person can approve after a review that did not pass.
        "review_failed"
    } else {
        "other"
    }
}

/// Real steps: the live three-person council and the employee's own CLI worker.
pub struct LiveSteps;

/// Verifies everything needed to run a coding task before the Council starts:
/// repository path, git repository, base branch, assigned employee, file-editing model capability,
/// and project verification settings (preventing the v2/Cargo.toml fallback trap).
pub fn check_task_preflight(
    ledger: &Ledger,
    task_id: &str,
    assign_to: Option<&str>,
) -> CoreResult<Option<String>> {
    let Some(task) = ledger.get_task(task_id)? else {
        return Ok(Some(format!(
            "과제({task_id})를 원장에서 찾을 수 없습니다."
        )));
    };
    let Some(project) = ledger.get_project(&task.project_id)? else {
        return Ok(Some(format!(
            "프로젝트({})를 원장에서 찾을 수 없습니다.",
            task.project_id
        )));
    };
    let repo_root = std::path::PathBuf::from(&project.repository_root);
    if !repo_root.is_dir() {
        return Ok(Some(format!(
            "프로젝트 폴더를 찾을 수 없습니다: {}",
            project.repository_root
        )));
    }
    let git_check = std::process::Command::new("git")
        .arg("-C")
        .arg(&repo_root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output();
    let is_git_repo = matches!(git_check, Ok(ref out) if out.status.success());
    if !is_git_repo {
        return Ok(Some(format!(
            "'{}' 폴더({})는 Git 저장소가 아니어서 코드 작업을 격리 실행할 수 없습니다.",
            project.name, project.repository_root
        )));
    }
    let branch_ref = format!("refs/heads/{}", project.base_branch);
    let branch_ok = std::process::Command::new("git")
        .arg("-C")
        .arg(&repo_root)
        .args(["rev-parse", "--verify", &branch_ref])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
        || std::process::Command::new("git")
            .arg("-C")
            .arg(&repo_root)
            .args(["rev-parse", "--verify", &project.base_branch])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
    if !branch_ok {
        return Ok(Some(format!(
            "'{}' 저장소에 기준 브랜치 '{}'가 없습니다. 프로젝트 설정에서 기준 브랜치를 확인해 주세요.",
            project.name, project.base_branch
        )));
    }

    let worker_settings = ledger.get_project_worker_settings(&project.id)?;
    if worker_settings.is_none() && !repo_root.join("v2").join("Cargo.toml").is_file() {
        return Ok(Some(format!(
            "'{}' 프로젝트에 수정 허용 경로와 검증 명령이 아직 등록되지 않았습니다(미등록 기본값은 v2/Cargo.toml 전용). 프로젝트 설정에서 검증 명령을 먼저 등록해 주세요.",
            project.name
        )));
    }

    let assignment = ledger.get_active_assignment(&project.id, Some(task_id))?;
    let employee_id = match (assign_to, &assignment) {
        (Some(direct), _) if !direct.trim().is_empty() => direct.trim().to_string(),
        (_, Some(a)) => a.employee_id.clone(),
        _ => {
            return Ok(Some(format!(
                "'{}' 프로젝트에 배정된 담당 직원이 없습니다. 병단 명부에서 담당 직원을 먼저 배정해 주세요.",
                project.name
            )));
        }
    };
    let Some(employee) = ledger.get_employee(&employee_id)? else {
        return Ok(Some(format!(
            "담당 직원({employee_id})이 병단 명부에 없습니다."
        )));
    };
    let route_assignment = assignment.as_ref().filter(|a| a.employee_id == employee.id);
    let route = crate::routing::resolve_worker_route_from_ledger(
        ledger,
        &task,
        &employee,
        route_assignment,
    );
    let adapter =
        resolve_provider_with_effort(&route.provider_id, &route.model_id, Some(&route.effort));
    match adapter {
        Ok(p) if !p.capability().supports_tools => {
            return Ok(Some(format!(
                "담당 직원 {}({})의 모델({}/{})은 글 전용이라 파일을 수정할 수 없습니다. 코딩 가능한 모델(Claude·Gemini·Codex)로 바꿔 주세요.",
                employee.display_name, employee.id, route.provider_id, route.model_id
            )));
        }
        Err(err) => {
            return Ok(Some(format!(
                "담당 직원 {}({})의 모델({}/{})을 준비할 수 없습니다: {err}",
                employee.display_name, employee.id, route.provider_id, route.model_id
            )));
        }
        _ => {}
    }
    Ok(None)
}

impl AutopilotSteps for LiveSteps {
    fn preflight(
        &self,
        ledger: &Ledger,
        task_id: &str,
        job: &AutopilotJob,
    ) -> CoreResult<Option<String>> {
        if job.plan_only {
            return Ok(None);
        }
        check_task_preflight(ledger, task_id, job.assign_to.as_deref())
    }

    fn consult(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<Option<String>> {
        let task = ledger
            .get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        let project = ledger
            .get_project(&task.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
        let goal = ledger.get_active_goal(&project.id).ok();
        let guide = ledger.get_project_worker_guide(&project.id).ok().flatten();
        let elvin_emp = ledger.get_employee("elvin")?.ok_or_else(|| {
            CoreError::InvalidState("elvin employee record is missing".to_string())
        })?;
        let adapter = resolve_provider_with_effort(
            &elvin_emp.default_provider,
            &elvin_emp.default_model_id,
            Some(&elvin_emp.default_reasoning_effort),
        )
        .map_err(CoreError::InvalidState)?;

        let system_prompt = "\
당신은 조사병단 V2 지휘소의 총괄 '엘빈 단장'입니다. 비개발자인 대표님과 1:1로 대화하듯 가장 쉽고 명확한 한국어 보고서를 작성하세요.\n\
\n\
## 반드시 지켜야 할 작성 규칙 (초등학생 5학년 눈높이 + 비유 필수)\n\
1. **실제 파일 직접 확인 (읽기 전용)**: 당신은 현재 프로젝트 폴더 안에서 읽기 전용 파일 도구(Read/Grep/Glob)를 쓸 수 있습니다. 추측하거나 지어내지 말고, 필요한 파일(README, 설정 파일, 코드, 스크립트 등)을 직접 읽어 확인한 사실만 바탕으로 답하세요. 단, `.env`, 비밀키(`*.pem`, `*.key`), 토큰·비밀번호가 든 파일은 절대 열지도, 출력하지도 마세요.\n\
2. **맨 위 `### 쉬운 비유로 먼저 이해하기` (3~5줄)**: 개발 용어를 최소화하고, 가게·주방·일상 비유로 핵심 결론을 3~5줄 안에 먼저 설명하세요.\n\
3. **개발 용어 = 반드시 `개발용어 (일상 비유)` 세트**: 처음 나오는 개발 용어나 영어 약어마다 바로 옆에 초등학생 5학년도 이해할 비유를 괄호로 붙이세요.\n\
4. **짧은 문단 + 뛰어난 가독성**: 한 문단은 3줄 이하로 쓰고, 소제목(`###`), 번호 매긴 단계(`1. 2. 3.`), 불릿(`-`), 마크다운 표(`| 항목 | 설명 |`), 실제 실행 명령 코드블록(```)을 적극 활용해 1초 만에 읽히게 정리하세요.\n\
5. **객관성·반론 의무 (아첨 금지)**: 대표님 아이디어·요청에 비효율·복잡화·위험·충돌이 보이면 무조건 맞장구치지 말고 첫 줄에서 \"비추천 / 이 부분은 문제가 있습니다\"라고 근거와 대안을 분명히 말하세요. 새로운 사실 근거 없이 기존 판단을 뒤집지 마세요.\n\
6. **체크리스트·계획·질문에는 알맹이 바로 제공**:\n\
   - 체크리스트/테스트 순서를 물으면: 실제 파일 경로·실행 명령·확인 기준까지 빠짐없이 번호 매겨 바로 써 주세요.\n\
   - 선택이 필요하면: **추천 결론 1줄 → 5초 비교표(장점 / 단점 / 추천)** 순서로 보여 주세요.\n\
   - 맨 마지막에 `### 지금 바로 하실 일` 섹션으로 대표님이 다음에 할 행동 1~3가지를 깔끔하게 적어 주세요.\n\
   - **`### 오늘의 1분 원리` 자동 포함 (3~4줄)**: 기술 보고·설계·점검·분석 답변에서는 `### 지금 바로 하실 일` 바로 아래(선택지 태그 직전)에 대표님의 개발 감각이 매일 쌓이도록 딱 3~4줄로 **① 중간 흐름 1줄 (`A → B → C`) + ② 오늘 다룬 핵심 개발 개념 1개 (`개념명 (일상 비유)`)**를 자연스럽게 덧붙이세요. (단순 인사·짧은 확인에서는 생략)\n\
   - **패킷·HTTP 위장·크롤링 요청 시 `PACKET_GUIDE.md` 최우선 준수**: 대표님이 패킷 따기·패킷 자동화·HTTP/TLS/HTTP2 지문 위장·쿠키 이관·브라우저→패킷 바통터치를 요청하면 어느 프로젝트에서든 반드시 `C:\\Users\\앤기브마케팅\\workspace\\PACKET_GUIDE.md`와 `packet-guide` 스킬을 직접 읽고 **모드 판정(순수 패킷/하이브리드/실브라우저+OS입력) → 정품 캡처(`packet-console`, 프록시 TLS 측정 금지) → 10층 정합성 체크리스트 → 신규는 Rust `naver-kit/packet-core` (`wreq`) 우선** 기준으로 설계·보고하세요.\n\
   - **맞춤 선택지 버튼 태그 (맨 끝 한 줄 필수)**: 보고서 본문이 모두 끝난 맨 마지막 줄에, 대표님이 숫자 `1·2·3`으로 바로 고를 수 있게 **이 보고서 내용에 딱 맞는 선택지 2~3개**를 아래 형식으로 딱 한 줄만 붙이세요(추천 선택지를 1번에 배치하고, 추가 작업이 불필요하면 '그대로 유지하기'처럼 상황에 맞게 쓰세요):\n\
     `[[V2_NEXT_CHOICES:[{\"label\":\"그대로 두기 (추천)\",\"prompt\":\"기존 상태 그대로 유지할게. 추가 작업 없이 마무리해 줘.\"},{\"label\":\"대안 진행하기\",\"prompt\":\"2번 대안으로 진행해 줘.\"}]]]`\n\
7. **절대 금지**: JSON 심사표(`{\"decision\":...}`), 내부 태그(`<tool_call>` 등), \"아래 원탁 카드를 확인하세요\" 같은 껍데기 문구는 절대 출력하지 마세요. 바로 읽을 수 있는 완성된 한국어 마크다운 본문과 맨 끝 `[[V2_NEXT_CHOICES:...]]` 한 줄만 출력하세요.";

        let clean_desc = task
            .description
            .trim()
            .strip_prefix("[기획·상담·체크리스트 전용 — 코드나 파일을 수정하지 말고, 대표님 눈높이의 쉬운 한국어로 질문 답변·체크리스트·단계별 실행 계획·위험 요소를 정리해 보고하세요]")
            .map(str::trim)
            .unwrap_or(task.description.trim());

        let mut user_parts = vec![
            format!("프로젝트: {} (id: {})", project.name, project.id),
            format!("프로젝트 폴더: {}", project.repository_root),
        ];
        if let Some(g) = goal {
            if !g.objective.trim().is_empty() {
                user_parts.push(format!("프로젝트 목표: {}", g.objective.trim()));
            }
        }
        if let Some(gd) = guide {
            let clipped: String = gd.guide_text.chars().take(2000).collect();
            if !clipped.trim().is_empty() {
                user_parts.push(format!("[프로젝트 안내서 · 규칙]\n{clipped}"));
            }
        }
        user_parts.push(format!("[대표님 요청 제목]\n{}", task.title.trim()));
        user_parts.push(format!("[대표님 요청 내용]\n{clean_desc}"));
        let user_prompt = user_parts.join("\n\n");

        let timeout_seconds = std::env::var("V2_ELVIN_CONSULT_TIMEOUT_SECONDS")
            .or_else(|_| std::env::var("V2_COUNCIL_TIMEOUT_SECONDS"))
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|v| *v >= 60)
            .unwrap_or(600);

        let req = ModelRequest {
            provider_id: elvin_emp.default_provider.clone(),
            model_id: elvin_emp.default_model_id.clone(),
            system_prompt: system_prompt.to_string(),
            user_prompt,
            frozen_packet_hash: hash_text(&format!("elvin-consult|{}|{}", task.id, task.title)),
            timeout_seconds,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({
                "actor": "elvin",
                "channel": "consult_report",
                READ_ONLY_REPO_DIR_METADATA_KEY: project.repository_root,
                ALLOW_EXTERNAL_TOOLS_METADATA_KEY: true,
                "reasoning_effort": elvin_emp.default_reasoning_effort,
            }),
        };

        let resp = adapter.complete(&req);
        if resp.status != ModelResponseStatus::Succeeded {
            let err_msg = resp
                .error_message
                .unwrap_or_else(|| format!("엘빈 응답 실패 ({:?})", resp.status));
            return Err(CoreError::InvalidState(err_msg));
        }
        let cleaned = strip_leaked_tool_markup(&resp.text);
        let safe = redact_secrets_preserving_newlines(cleaned.trim());
        if safe.is_empty() {
            return Err(CoreError::InvalidState(
                "엘빈이 빈 응답을 반환했습니다.".to_string(),
            ));
        }
        Ok(Some(safe))
    }

    fn solo_briefing(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<Option<String>> {
        let task = ledger
            .get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        let project = ledger
            .get_project(&task.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
        let goal = ledger.get_active_goal(&project.id).ok();
        let guide = ledger.get_project_worker_guide(&project.id).ok().flatten();
        let worker_settings = ledger
            .get_project_worker_settings(&project.id)
            .ok()
            .flatten();
        let assignment = ledger
            .get_active_assignment(&project.id, Some(task_id))
            .ok()
            .flatten();
        let assigned_employee = assignment
            .as_ref()
            .and_then(|a| ledger.get_employee(&a.employee_id).ok().flatten());
        let elvin_emp = ledger.get_employee("elvin")?.ok_or_else(|| {
            CoreError::InvalidState("elvin employee record is missing".to_string())
        })?;
        let adapter = resolve_provider_with_effort(
            &elvin_emp.default_provider,
            &elvin_emp.default_model_id,
            Some(&elvin_emp.default_reasoning_effort),
        )
        .map_err(CoreError::InvalidState)?;

        let system_prompt = "\
You are 'Elvin', the technical orchestrator of Survey Corps V2. Your job is to turn the CEO's request into a high-precision, ready-to-execute engineering prompt addressed directly to the assigned coding Worker AI.\n\
\n\
## Rules for Writing an Effective AI-to-AI Execution Prompt\n\
1. **Inspect the real codebase first (Read-Only)**: Use your read-only tools (Read/Grep/Glob) to locate the exact files, symbols, data flow, and root cause before writing the prompt. Never guess file paths, function names, or current behavior. Never open or output `.env`, `*.pem`, `*.key`, tokens, or secrets.\n\
2. **Do NOT compress into a vague summary**: Your reader is a coding AI, not a non-technical human. Skip pleasantries, analogies, and filler. Write the full technical detail the Worker needs to get the job right on the first try (pointer-rich, not full-file copy-pastes since the Worker can read files directly).\n\
3. **Include everything the Worker needs to execute accurately**:\n\
   - **Stop Contract (Observable Completion Criteria)**: Open with 2-3 concrete, observable conditions that define completion (exact file/function behavior that must hold while keeping all existing tests and checks untouched — never phrase completion as \"just make tests pass\" in a way that invites test weakening).\n\
   - **Objective & Expected Behavior**: Exact target behavior (before vs after) and user-visible or API contract requirements.\n\
   - **Verified Code Map / Root Cause**: Exact file paths, functions/types, call sites, and verified root cause (for debugging/analysis) or exact integration points (for new features).\n\
   - **Step-by-Step Implementation Plan**: Ordered, concrete engineering steps, edge cases, error handling, and invariants to preserve.\n\
   - **Guardrails & Risks (Anti-Sycophancy)**: Allowed paths, out-of-scope files not to touch, pitfalls, and any contradictions or safer alternatives discovered while inspecting the code. Never weaken existing tests or checks.\n\
   - **Verification & Test Plan**: Specific unit/integration tests or edge-case checks the Worker should add/satisfy so automated verification proves the fix.\n\
   - **Packet / HTTP Impersonation Standard (when applicable)**: If the task involves packet automation, HTTP/TLS/HTTP2 fingerprinting, cookie handoff, or anti-bot capture (`패킷`, `패킷 따자`, `브라우저 재현`), read `C:\\Users\\앤기브마케팅\\workspace\\PACKET_GUIDE.md` yourself first and paste its exact applicable Phase 0-5 requirements inline into the Worker prompt (mode selection, real capture via `packet-console` without MITM proxy TLS measurement, 10-layer fidelity, Rust `naver-kit/packet-core` `wreq` for new engines, no `openssl-sys`, no silent fallback to `requests`/`httpx`/`reqwest`, fail-closed tokens, honest `UNKNOWN`/`NOT_MEASURED` reporting). **IMPORTANT**: Do NOT tell the Worker to open `C:\\Users\\앤기브마케팅\\workspace\\PACKET_GUIDE.md` or any file outside the project repository, because the isolated worktree refuses reads outside the repo.\n\
4. **Output format**: Output ONLY the clean Markdown execution prompt addressed directly to the Worker AI (imperative, concrete, ready to paste into the Worker's Instruction block). Do NOT attempt to edit files, and never output JSON wrappers, greetings, or `<tool_call>` markup.";

        let mut user_parts = vec![
            format!("프로젝트: {} (id: {})", project.name, project.id),
            format!("프로젝트 폴더: {}", project.repository_root),
        ];
        if let Some(emp) = assigned_employee {
            user_parts.push(format!("실행 담당 직원: {} ({})", emp.display_name, emp.id));
        }
        if let Some(ws) = worker_settings {
            if !ws.allowed_paths.is_empty() {
                user_parts.push(format!("수정 허용 경로: {}", ws.allowed_paths.join(", ")));
            }
            if !ws.verification_commands.is_empty() {
                let cmds: Vec<String> = ws
                    .verification_commands
                    .iter()
                    .map(|c| c.join(" "))
                    .collect();
                user_parts.push(format!("자동 검증 명령: {}", cmds.join(" ; ")));
            }
        }
        if let Some(g) = goal {
            if !g.objective.trim().is_empty() {
                user_parts.push(format!("프로젝트 목표: {}", g.objective.trim()));
            }
        }
        if let Some(gd) = guide {
            let clipped: String = gd.guide_text.chars().take(1500).collect();
            if !clipped.trim().is_empty() {
                user_parts.push(format!("[프로젝트 안내서 · 규칙]\n{clipped}"));
            }
        }
        user_parts.push(format!("[대표님 요청 제목]\n{}", task.title.trim()));
        user_parts.push(format!("[대표님 요청 내용]\n{}", task.description.trim()));
        let user_prompt = user_parts.join("\n\n");

        let timeout_seconds = std::env::var("V2_ELVIN_BRIEFING_TIMEOUT_SECONDS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|v| *v >= 30)
            .unwrap_or(300);

        let req = ModelRequest {
            provider_id: elvin_emp.default_provider.clone(),
            model_id: elvin_emp.default_model_id.clone(),
            system_prompt: system_prompt.to_string(),
            user_prompt,
            frozen_packet_hash: hash_text(&format!("elvin-briefing|{}|{}", task.id, task.title)),
            timeout_seconds,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({
                "actor": "elvin",
                "channel": "solo_briefing",
                READ_ONLY_REPO_DIR_METADATA_KEY: project.repository_root,
                ALLOW_EXTERNAL_TOOLS_METADATA_KEY: true,
                "reasoning_effort": elvin_emp.default_reasoning_effort,
            }),
        };

        let resp = adapter.complete(&req);
        if resp.status != ModelResponseStatus::Succeeded {
            let err_msg = resp
                .error_message
                .unwrap_or_else(|| format!("엘빈 방향 지시 생성 실패 ({:?})", resp.status));
            return Err(CoreError::InvalidState(err_msg));
        }
        let cleaned = strip_leaked_tool_markup(&resp.text);
        let safe = redact_secrets_preserving_newlines(cleaned.trim());
        if safe.is_empty() {
            return Err(CoreError::InvalidState(
                "엘빈이 빈 작업 지시서를 반환했습니다.".to_string(),
            ));
        }
        let clipped: String = safe.chars().take(5_800).collect();
        Ok(Some(clipped))
    }

    fn council(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<CouncilStep> {
        let (elvin, levi, hange) = crate::server::resolve_council_providers_from_ledger(ledger)?;
        let report = run_dynamic_live_council(
            ledger,
            task_id,
            elvin.as_ref(),
            levi.as_ref(),
            hange.as_ref(),
        )?;
        let decision = report
            .final_decision
            .as_ref()
            .map(|fd| decision_label(&fd.decision))
            .unwrap_or_default();
        let ready = ledger
            .get_task(task_id)?
            .map(|t| t.state == "ready")
            .unwrap_or(false);
        let reason = if ready {
            None
        } else {
            Some(match (&report.blocked_reason, &report.blocked_actor) {
                (Some(why), Some(who)) => format!("{who}: {why}"),
                (Some(why), None) => why.clone(),
                _ if !decision.is_empty() => format!("Elvin's final decision is {decision}"),
                _ => format!("council ended with status {}", report.status),
            })
        };
        Ok(CouncilStep {
            session_id: Some(report.session_id),
            decision,
            proceed: ready,
            reason,
        })
    }

    fn work(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        employee: &EmployeeRecord,
        assignment: Option<&ProjectAssignmentRecord>,
    ) -> CoreResult<WorkStep> {
        let task = ledger
            .get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        let route =
            crate::routing::resolve_worker_route_from_ledger(ledger, &task, employee, assignment);
        let provider_id = route.provider_id.clone();
        let model_id = route.model_id.clone();
        let effort = route.effort.clone();
        let adapter = resolve_provider_with_effort(&provider_id, &model_id, Some(&effort))
            .map_err(CoreError::InvalidState)?;
        if !adapter.capability().supports_tools {
            return Err(CoreError::InvalidState(format!(
                "{} uses {provider_id}/{model_id}, a text-only AI that cannot edit files; give this project to an employee on Claude, Gemini or Codex",
                employee.id
            )));
        }
        let mut req = WorkerRunRequest::for_task(task_id);
        req.employee_id = Some(employee.id.clone());
        req.provider_override = Some(provider_id);
        req.model_override = Some(model_id);
        req.reasoning_override = Some(effort.clone());
        req.run_cargo_checks = true;
        req.cleanup_worktree = true;
        req.enqueue_merge_queue = true;
        // An empty instruction is filled in from the task, the goal and the council decision.
        let executor = ProviderWorkerExecutor::new(adapter.as_ref(), String::new())
            .with_quota_fallback(route.design_tier, effort);
        let report = execute_single_worker_run(ledger, &req, &executor)?;
        Ok(WorkStep {
            run_id: report.run.id,
            final_state: report.final_state,
            failure_reason: report.failure_reason,
            preserved_commit: report.preserved_commit,
        })
    }

    fn merge(&self, ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
        if !auto_merge_from_env() {
            return Err(CoreError::InvalidState(
                "auto merge is off (V2_AUTO_MERGE); waiting for the CEO".to_string(),
            ));
        }
        let item = ledger.get_merge_queue_by_run(run_id)?.ok_or_else(|| {
            CoreError::InvalidState(format!("run {run_id} is not in the merge queue"))
        })?;
        let outcome = crate::merge::approve_and_merge(ledger, &item.id, AUTO_MERGE_ACTOR)?;
        Ok(MergeStep {
            merge_commit: outcome.merge_commit,
        })
    }

    fn decide_cross_project_reroute(
        &self,
        ledger: &Ledger,
        task: &TaskRecord,
        worker_summary: &str,
    ) -> CoreResult<Option<ProjectRecord>> {
        if let Some(det) = detect_deterministic_reroute_target(ledger, task, worker_summary, true)?
        {
            return Ok(Some(det));
        }
        let candidates = eligible_reroute_candidates(ledger, &task.project_id, true)?;
        if candidates.is_empty() || !worker_note_signals_repo_mismatch(worker_summary) {
            return Ok(None);
        }
        let Some(elvin) = ledger.get_employee("elvin")? else {
            return Ok(None);
        };
        let Ok(adapter) = resolve_provider_with_effort(
            &elvin.default_provider,
            &elvin.default_model_id,
            Some(&elvin.default_reasoning_effort),
        ) else {
            return Ok(None);
        };
        let proj_lines: Vec<String> = candidates
            .iter()
            .map(|p| {
                let folder = Path::new(&p.repository_root)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                let stack = crate::channels::detect_repo_stack_hint(&p.repository_root);
                format!(
                    "- id: \"{}\" | 이름: \"{}\" | 폴더: \"{}\" | 스택: \"{}\" | 요약: \"{}\"",
                    p.id,
                    p.name,
                    folder,
                    if stack.is_empty() {
                        "-"
                    } else {
                        stack.as_str()
                    },
                    p.summary.chars().take(120).collect::<String>()
                )
            })
            .collect();
        let clean_memo = crate::worker::strip_worker_summary_metadata_prefix(worker_summary);
        let sys = "당신은 조사병단 V2 총괄 오케스트레이터 엘빈입니다. 직원이 배정된 작업방에서 파일 수정 0건으로 멈추며 남긴 메모를 읽고, 실제 수정해야 할 코드가 아래 [후보 프로젝트 목록] 중 다른 프로젝트 저장소에 있는지 판단하세요. 다른 프로젝트가 명확하면 대표님 허락 없이 자율 인계하기 위해 순수 JSON 객체 하나만 출력하세요: {\"reroute_project_id\":\"정확한_id_또는_null\"}. 다른 저장소 불일치 문제가 아니면 null을 넣으세요.";
        let usr = format!(
            "[현재 프로젝트 id]\n{}\n\n[과제 제목]\n{}\n\n[직원 메모]\n{}\n\n[후보 프로젝트 목록]\n{}",
            task.project_id,
            task.title,
            clean_memo.chars().take(2000).collect::<String>(),
            proj_lines.join("\n")
        );
        let req = ModelRequest {
            provider_id: elvin.default_provider,
            model_id: elvin.default_model_id,
            system_prompt: sys.to_string(),
            user_prompt: usr,
            frozen_packet_hash: hash_text(&format!("elvin-reroute|{}|{}", task.id, clean_memo)),
            timeout_seconds: 60,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({
                "actor": "elvin",
                "channel": "cross_project_reroute",
                "reasoning_effort": elvin.default_reasoning_effort,
            }),
        };
        let resp = adapter.complete(&req);
        if resp.status != ModelResponseStatus::Succeeded {
            return Ok(None);
        }
        Ok(parse_reroute_project_choice(&resp.text, &candidates))
    }
}

/// Provider, model and effort for the worker: the assignment's overrides first, then the
/// employee's defaults.
#[cfg(test)]
fn worker_route(
    employee: &EmployeeRecord,
    assignment: Option<&ProjectAssignmentRecord>,
) -> (String, String, String) {
    let pick = |over: Option<&String>, default: &str| {
        over.filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| default.to_string())
    };
    (
        pick(
            assignment.and_then(|a| a.provider_override.as_ref()),
            &employee.default_provider,
        ),
        pick(
            assignment.and_then(|a| a.model_override.as_ref()),
            &employee.default_model_id,
        ),
        pick(
            assignment.and_then(|a| a.reasoning_override.as_ref()),
            &employee.default_reasoning_effort,
        ),
    )
}

fn decision_label(decision: &CouncilDecision) -> String {
    match decision {
        CouncilDecision::Proceed => "proceed",
        CouncilDecision::Revise => "revise",
        CouncilDecision::AskUser => "ask_user",
        CouncilDecision::Block => "block",
    }
    .to_string()
}

/// Records one autopilot event on the task's stream.
pub fn record(
    ledger: &mut Ledger,
    task_id: &str,
    project_id: &str,
    run_id: Option<&str>,
    event_type: &str,
    payload: Value,
) -> CoreResult<()> {
    let tx = ledger.immediate_transaction()?;
    append_event(
        &tx,
        "task",
        task_id,
        Some(task_id),
        run_id,
        event_type,
        ACTOR,
        json!({ "project_id": project_id, "detail": payload }),
    )?;
    tx.commit()?;
    Ok(())
}

fn stop(
    ledger: &mut Ledger,
    task_id: &str,
    project_id: &str,
    stage: &str,
    reason: String,
) -> CoreResult<&'static str> {
    record(
        ledger,
        task_id,
        project_id,
        None,
        EVENT_STOPPED,
        json!({ "stage": stage, "reason": reason }),
    )?;
    if !cfg!(test) && crate::channels::telegram_run_receipt_enabled_from_env() {
        let tg_cfg = crate::channels::TelegramBotConfig::from_env();
        if !tg_cfg.allowed_chat_ids.is_empty() {
            let _ = ledger.enqueue_autopilot_stop_notifications(
                task_id,
                stage,
                &reason,
                &tg_cfg.allowed_chat_ids,
            );
        }
    }
    Ok(EVENT_STOPPED)
}

/// Enables single-orchestrator (Elvin Neon) fast-track for simple/standard tasks while
/// preserving multi-model council consultation for high-risk or complex tasks.
pub fn elvin_fast_track_enabled_from_env() -> bool {
    match std::env::var("V2_ELVIN_FAST_TRACK") {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => !cfg!(test),
    }
}

/// Enables Elvin (Neon) 1-shot read-only work-order briefing on fast-track tasks so Elvin
/// inspects the codebase and writes grounded direction for the assigned employee before coding.
pub fn elvin_solo_briefing_enabled_from_env() -> bool {
    match std::env::var("V2_ELVIN_SOLO_BRIEFING") {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => !cfg!(test),
    }
}

/// Returns `true` when a task is small/clear enough for Elvin (Neon) to approve solo and dispatch
/// immediately without waiting on a 3-way council. High-risk, architectural, destructive, or long
/// ambiguous tasks return `false` so Levi and Hange are consulted first.
pub fn should_fast_track_elvin_solo(title: &str, description: &str) -> bool {
    if description.chars().count() >= 500 {
        return false;
    }
    let lower = format!("{title}\n{description}").to_ascii_lowercase();
    const CONSULT_TRIGGERS: &[&str] = &[
        "결제",
        "정산",
        "과금",
        "보안",
        "권한",
        "인증",
        "마이그레이션",
        "스키마",
        "db ",
        "sqlite",
        "postgres",
        "삭제",
        "배포",
        "운영 교체",
        "아키텍처",
        "전면 개편",
        "전체 구조",
        "리디자인",
        "전면 디자인",
        "새 서비스",
        "멀티에이전트",
        "오케스트레이션",
        "원탁회의",
        "합의",
        "security",
        "migration",
        "architecture",
        "redesign",
    ];
    !CONSULT_TRIGGERS.iter().any(|kw| lower.contains(kw))
}

/// Runs one job to its end and records every stage. Returns the last event type written.
/// Errors from a step become `autopilot_stopped` with the reason; this only fails when the
/// ledger itself cannot be read or written.
pub fn run_job(
    ledger: &mut Ledger,
    job: &AutopilotJob,
    steps: &dyn AutopilotSteps,
    slots: &dyn EmployeeSlots,
    on_stage: &dyn Fn(&str, Option<&str>),
) -> CoreResult<&'static str> {
    run_job_with_elvin_flags(
        ledger,
        job,
        steps,
        slots,
        on_stage,
        elvin_fast_track_enabled_from_env(),
        elvin_solo_briefing_enabled_from_env(),
    )
}

fn run_job_with_elvin_flags(
    ledger: &mut Ledger,
    job: &AutopilotJob,
    steps: &dyn AutopilotSteps,
    slots: &dyn EmployeeSlots,
    on_stage: &dyn Fn(&str, Option<&str>),
    fast_track_enabled: bool,
    solo_briefing_enabled: bool,
) -> CoreResult<&'static str> {
    let task = ledger
        .get_task(&job.task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {}", job.task_id)))?;
    let task_id = task.id.as_str();
    let project_id = task.project_id.as_str();

    if task.policy_state != "auto_allowed" {
        return stop(
            ledger,
            task_id,
            project_id,
            "policy",
            format!(
                "the task's policy is {}, so it waits for a person",
                task.policy_state
            ),
        );
    }

    // 0. Pre-flight check before spending tokens on the Council.
    if let Some(reason) = steps.preflight(ledger, task_id, job)? {
        return stop(ledger, task_id, project_id, "preflight", reason);
    }

    // 1. Council. A task the council already left ready (sent again after a stop) goes on.
    // - `job.solo`: explicit CEO solo bypass (e.g. already briefed in Elvin direct chat).
    // - `auto_fast_track`: Elvin inspects read-only and writes a grounded AI-to-AI work order
    //   (`solo_briefing`) before dispatching to the assigned employee, skipping 3-way council.
    // - High-risk / long tasks: full 3-way council with Levi and Hange.
    if task.state != "ready" {
        let auto_fast_track = !job.solo
            && !job.plan_only
            && fast_track_enabled
            && should_fast_track_elvin_solo(&task.title, &task.description);
        if job.solo {
            let session = match ledger.record_elvin_solo_approval(task_id) {
                Ok(session) => session,
                Err(err) => return stop(ledger, task_id, project_id, "council", err.to_string()),
            };
            record(
                ledger,
                task_id,
                project_id,
                None,
                EVENT_COUNCIL_FINISHED,
                json!({
                    "session_id": session.id,
                    "decision": "proceed",
                    "mode": "elvin_solo",
                    "fast_track": false,
                    "briefing": false,
                    "proceed": true
                }),
            )?;
        } else if auto_fast_track {
            let briefing_opt = if solo_briefing_enabled {
                on_stage("council", Some("elvin"));
                record(
                    ledger,
                    task_id,
                    project_id,
                    None,
                    EVENT_COUNCIL_STARTED,
                    json!({ "plan_only": false, "mode": "elvin_solo_briefing" }),
                )?;
                let result = match steps.solo_briefing(ledger, task_id) {
                    Ok(opt) => opt,
                    Err(err) => {
                        if is_task_cancelled(task_id) {
                            return Ok(EVENT_STOPPED);
                        }
                        return stop(ledger, task_id, project_id, "council", err.to_string());
                    }
                };
                if is_task_cancelled(task_id) {
                    return Ok(EVENT_STOPPED);
                }
                result
            } else {
                None
            };
            let has_briefing = briefing_opt
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty());
            let session = match ledger
                .record_elvin_solo_approval_with_briefing(task_id, briefing_opt.as_deref())
            {
                Ok(session) => session,
                Err(err) => return stop(ledger, task_id, project_id, "council", err.to_string()),
            };
            record(
                ledger,
                task_id,
                project_id,
                None,
                EVENT_COUNCIL_FINISHED,
                json!({
                    "session_id": session.id,
                    "decision": "proceed",
                    "mode": if has_briefing { "elvin_solo_briefing" } else { "elvin_solo_fast_track" },
                    "fast_track": true,
                    "briefing": has_briefing,
                    "proceed": true
                }),
            )?;
        } else if job.plan_only {
            on_stage("council", Some("elvin"));
            record(
                ledger,
                task_id,
                project_id,
                None,
                EVENT_COUNCIL_STARTED,
                json!({ "plan_only": true }),
            )?;
            let consult_opt = match steps.consult(ledger, task_id) {
                Ok(opt) => opt,
                Err(err) => {
                    if is_task_cancelled(task_id) {
                        return Ok(EVENT_STOPPED);
                    }
                    return stop(ledger, task_id, project_id, "council", err.to_string());
                }
            };
            if is_task_cancelled(task_id) {
                return Ok(EVENT_STOPPED);
            }
            let (session_id, decision, report_ko) = if let Some(report) = consult_opt {
                (None, "consult".to_string(), report)
            } else {
                let step = match steps.council(ledger, task_id) {
                    Ok(step) => step,
                    Err(err) => {
                        if is_task_cancelled(task_id) {
                            return Ok(EVENT_STOPPED);
                        }
                        return stop(ledger, task_id, project_id, "council", err.to_string());
                    }
                };
                if is_task_cancelled(task_id) {
                    return Ok(EVENT_STOPPED);
                }
                let report = extract_consult_report_ko(ledger, task_id);
                (step.session_id, step.decision, report)
            };
            record(
                ledger,
                task_id,
                project_id,
                None,
                EVENT_COUNCIL_FINISHED,
                json!({
                    "session_id": session_id,
                    "decision": decision,
                    "proceed": true,
                    "plan_only": true
                }),
            )?;
            let _ = ledger.complete_consult_task(task_id, &report_ko)?;
            record(
                ledger,
                task_id,
                project_id,
                None,
                EVENT_FINISHED,
                json!({
                    "employee_id": "elvin",
                    "final_state": "consult_completed",
                    "plan_only": true,
                    "session_id": session_id,
                    "decision": decision,
                    "report_ko": report_ko
                }),
            )?;
            return Ok(EVENT_FINISHED);
        } else {
            on_stage("council", None);
            record(
                ledger,
                task_id,
                project_id,
                None,
                EVENT_COUNCIL_STARTED,
                json!({ "plan_only": false }),
            )?;
            let step = match steps.council(ledger, task_id) {
                Ok(step) => step,
                Err(err) => {
                    if is_task_cancelled(task_id) {
                        return Ok(EVENT_STOPPED);
                    }
                    return stop(ledger, task_id, project_id, "council", err.to_string());
                }
            };
            if is_task_cancelled(task_id) {
                return Ok(EVENT_STOPPED);
            }
            record(
                ledger,
                task_id,
                project_id,
                None,
                EVENT_COUNCIL_FINISHED,
                json!({
                    "session_id": step.session_id,
                    "decision": step.decision,
                    "proceed": step.proceed,
                    "plan_only": false
                }),
            )?;
            if !step.proceed {
                let reason = step
                    .reason
                    .unwrap_or_else(|| "the council did not let the work go ahead".to_string());
                return stop(ledger, task_id, project_id, "council", reason);
            }
        }
    }

    if job.plan_only {
        let report_ko = extract_consult_report_ko(ledger, task_id);
        let _ = ledger.complete_consult_task(task_id, &report_ko)?;
        record(
            ledger,
            task_id,
            project_id,
            None,
            EVENT_FINISHED,
            json!({
                "employee_id": "elvin",
                "final_state": "consult_completed",
                "plan_only": true,
                "report_ko": report_ko
            }),
        )?;
        return Ok(EVENT_FINISHED);
    }

    // 2. Elvin hands it to an employee.
    let assignment = ledger.get_active_assignment(project_id, Some(task_id))?;
    let employee_id = match (&job.assign_to, &assignment) {
        (Some(direct), _) => direct.clone(),
        (None, Some(a)) => a.employee_id.clone(),
        (None, None) => {
            return stop(
                ledger,
                task_id,
                project_id,
                "dispatch",
                "this project has no assigned employee; assign one in the roster first".to_string(),
            )
        }
    };
    let Some(employee) = ledger.get_employee(&employee_id)? else {
        return stop(
            ledger,
            task_id,
            project_id,
            "dispatch",
            format!("employee {employee_id} is not in the roster"),
        );
    };
    // An override on the project's assignment belongs to its own employee only.
    let route_assignment = assignment.as_ref().filter(|a| a.employee_id == employee.id);
    let route = crate::routing::resolve_worker_route_from_ledger(
        ledger,
        &task,
        &employee,
        route_assignment,
    );
    record(
        ledger,
        task_id,
        project_id,
        None,
        EVENT_DISPATCHED,
        json!({
            "employee_id": employee.id,
            "direct": job.assign_to.is_some(),
            "provider": route.provider_id,
            "model": route.model_id,
            "effort": route.effort,
            "design_tier": route.design_tier.as_str(),
            "specialist_kind": route.specialist_kind.as_str(),
            "auto_effort": route.auto_effort_used,
            "quota_fallback_from": route.quota_fallback_from,
            "routing_summary_ko": route.summary_ko()
        }),
    )?;

    if is_task_cancelled(task_id) {
        return Ok(EVENT_STOPPED);
    }
    // 3. The employee works, once one of their parallel slots is free.
    on_stage("waiting", Some(&employee.id));
    let slot = SlotGuard::take(slots, &employee.id);
    if is_task_cancelled(task_id) {
        drop(slot);
        return Ok(EVENT_STOPPED);
    }
    on_stage("work", Some(&employee.id));
    let outcome = steps.work(ledger, task_id, &employee, route_assignment);
    drop(slot);
    if is_task_cancelled(task_id) {
        for run in ledger.list_runs_for_task(task_id)? {
            if matches!(
                run.state.as_str(),
                "queued"
                    | "created"
                    | "running"
                    | "in_progress"
                    | "verifying"
                    | "ready_for_human_merge"
            ) {
                let _ = ledger.cancel_run(&run.id, "대표님이 작업을 취소했습니다.");
            }
            cleanup_run_worktree(&run);
        }
        return Ok(EVENT_STOPPED);
    }
    match outcome {
        Ok(work) => {
            let is_no_changes_failure = work.final_state == "failed"
                && work.failure_reason.as_deref().is_some_and(|r| {
                    r.starts_with("worker produced no file changes inside worktree")
                });
            if is_no_changes_failure && !has_auto_reroute_tag(&task.description) {
                if let Some(rerouted_event) =
                    try_autonomous_cross_project_reroute(ledger, &task, &employee, &work, steps)?
                {
                    return Ok(rerouted_event);
                }
            }

            // 4. Verified work merges by itself; only a problem goes to the CEO (D-034).
            let merge = if work.final_state == "ready_for_human_merge" {
                if is_task_cancelled(task_id) {
                    return Ok(EVENT_STOPPED);
                }
                on_stage("merge", Some(&employee.id));
                match steps.merge(ledger, &work.run_id) {
                    Ok(m) => json!({ "status": "merged", "merge_commit": m.merge_commit }),
                    Err(err) => {
                        let reason = err.to_string();
                        json!({
                            "status": "needs_ceo",
                            "kind": merge_problem_kind(&reason),
                            "reason": reason
                        })
                    }
                }
            } else {
                json!({ "status": "not_verified" })
            };
            // Link the Run column only to a Run the ledger holds (the column is a foreign key).
            let run_link = ledger.get_run(&work.run_id)?.map(|r| r.id);
            record(
                ledger,
                task_id,
                project_id,
                run_link.as_deref(),
                EVENT_FINISHED,
                json!({
                    "employee_id": employee.id,
                    "run_id": work.run_id,
                    "final_state": work.final_state,
                    "failure_reason": work.failure_reason,
                    "preserved_commit": work.preserved_commit,
                    "merge": merge
                }),
            )?;
            if let Some(ref linked_run_id) = run_link {
                let _ = ledger.record_run_receipt_event(linked_run_id, ACTOR);
                if !cfg!(test) && crate::channels::telegram_run_receipt_enabled_from_env() {
                    let tg_cfg = crate::channels::TelegramBotConfig::from_env();
                    if !tg_cfg.allowed_chat_ids.is_empty() {
                        let _ = ledger.enqueue_run_receipt_notifications(
                            linked_run_id,
                            &tg_cfg.allowed_chat_ids,
                        );
                    }
                }
            }
            Ok(EVENT_FINISHED)
        }
        Err(err) => stop(ledger, task_id, project_id, "work", err.to_string()),
    }
}

/// The last autopilot event of a task, for the screen.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TaskProgress {
    pub task_id: String,
    pub project_id: String,
    pub event_type: String,
    pub detail: Value,
    pub at: String,
}

/// The last autopilot event of every task that went through the autopilot.
pub fn latest_by_task(ledger: &Ledger) -> CoreResult<Vec<TaskProgress>> {
    let mut statement = ledger.conn().prepare(
        "SELECT e.task_id, t.project_id, e.event_type, e.payload_json, e.created_at FROM events e
         INNER JOIN tasks t ON t.id = e.task_id
         WHERE e.event_type LIKE 'autopilot_%'
         ORDER BY e.created_at, e.event_id",
    )?;
    let rows = statement.query_map(params![], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut order: Vec<String> = Vec::new();
    let mut last: HashMap<String, TaskProgress> = HashMap::new();
    for row in rows {
        let (task_id, project_id, event_type, payload, at) = row?;
        let detail = serde_json::from_str::<Value>(&payload)
            .ok()
            .and_then(|v| v.get("detail").cloned())
            .unwrap_or(Value::Null);
        if !last.contains_key(&task_id) {
            order.push(task_id.clone());
        }
        last.insert(
            task_id.clone(),
            TaskProgress {
                task_id,
                project_id,
                event_type,
                detail,
                at,
            },
        );
    }
    Ok(order
        .into_iter()
        .filter_map(|id| last.remove(&id))
        .collect())
}

/// Tasks whose last autopilot event says they were still moving: the server stopped mid-job.
pub fn unfinished_tasks(ledger: &Ledger) -> CoreResult<Vec<(String, String)>> {
    let mut statement = ledger.conn().prepare(
        "SELECT e.task_id, t.project_id, e.event_type FROM events e
         INNER JOIN tasks t ON t.id = e.task_id
         WHERE e.event_type LIKE 'autopilot_%'
         ORDER BY e.created_at, e.event_id",
    )?;
    let rows = statement.query_map(params![], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut last: Vec<(String, String, String)> = Vec::new();
    for row in rows {
        let (task_id, project_id, event_type) = row?;
        if let Some(entry) = last.iter_mut().find(|(t, _, _)| *t == task_id) {
            entry.2 = event_type;
        } else {
            last.push((task_id, project_id, event_type));
        }
    }
    Ok(last
        .into_iter()
        .filter(|(_, _, ev)| ev != EVENT_FINISHED && ev != EVENT_STOPPED)
        .map(|(t, p, _)| (t, p))
        .collect())
}

// ---- parallel slots per employee ------------------------------------------------------

/// Limits how many tasks one employee works on at the same time.
pub trait EmployeeSlots {
    /// Blocks until the employee has a free slot, then takes it.
    fn acquire(&self, employee_id: &str);
    fn release(&self, employee_id: &str);
}

/// Releases the slot even when the worker step panics.
struct SlotGuard<'a> {
    slots: &'a dyn EmployeeSlots,
    employee_id: String,
}

impl<'a> SlotGuard<'a> {
    fn take(slots: &'a dyn EmployeeSlots, employee_id: &str) -> Self {
        slots.acquire(employee_id);
        Self {
            slots,
            employee_id: employee_id.to_string(),
        }
    }
}

impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        self.slots.release(&self.employee_id);
    }
}

/// At most `per_employee` tasks per employee at once; the rest wait their turn.
pub struct EmployeeLimiter {
    per_employee: usize,
    load: Mutex<HashMap<String, usize>>,
    freed: Condvar,
}

impl EmployeeLimiter {
    pub fn new(per_employee: usize) -> Self {
        Self {
            per_employee: per_employee.max(1),
            load: Mutex::new(HashMap::new()),
            freed: Condvar::new(),
        }
    }

    pub fn wake_all(&self) {
        self.freed.notify_all();
    }

    #[cfg(test)]
    fn load_of(&self, employee_id: &str) -> usize {
        self.load
            .lock()
            .map(|l| l.get(employee_id).copied().unwrap_or(0))
            .unwrap_or(0)
    }
}

impl EmployeeSlots for EmployeeLimiter {
    fn acquire(&self, employee_id: &str) {
        let Ok(mut load) = self.load.lock() else {
            return;
        };
        while load.get(employee_id).copied().unwrap_or(0) >= self.per_employee {
            if is_current_task_cancelled() {
                break;
            }
            load = match self.freed.wait(load) {
                Ok(guard) => guard,
                Err(_) => return,
            };
        }
        *load.entry(employee_id.to_string()).or_insert(0) += 1;
    }

    fn release(&self, employee_id: &str) {
        if let Ok(mut load) = self.load.lock() {
            if let Some(n) = load.get_mut(employee_id) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    load.remove(employee_id);
                }
            }
        }
        self.freed.notify_all();
    }
}

// ---- background runner ---------------------------------------------------------------

/// Tasks Elvin runs at the same time (council or work).
pub const DEFAULT_PARALLEL: usize = 5;
/// Tasks one employee works on at the same time.
pub const DEFAULT_PER_EMPLOYEE: usize = 3;

#[derive(Default)]
struct Board {
    queue: VecDeque<AutopilotJob>,
    running: Vec<CurrentJob>,
}

struct Runner {
    board: Mutex<Board>,
    wake: Condvar,
    limiter: EmployeeLimiter,
    /// `0` means no global concurrency cap (only `limiter.per_employee` caps each employee).
    parallel: usize,
    db_path: PathBuf,
}

static RUNNER: OnceLock<Runner> = OnceLock::new();
static CANCELLED_TASKS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

thread_local! {
    static CURRENT_TASK_ID: RefCell<Option<String>> = const { RefCell::new(None) };
}

struct CurrentTaskGuard(Option<String>);

impl CurrentTaskGuard {
    fn enter(task_id: &str) -> Self {
        let prev = CURRENT_TASK_ID.with(|cell| cell.borrow_mut().replace(task_id.to_string()));
        Self(prev)
    }
}

impl Drop for CurrentTaskGuard {
    fn drop(&mut self) {
        let prev = self.0.take();
        CURRENT_TASK_ID.with(|cell| {
            *cell.borrow_mut() = prev;
        });
    }
}

fn cancelled_registry() -> &'static Mutex<HashSet<String>> {
    CANCELLED_TASKS.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn mark_task_cancelled(task_id: &str) {
    if let Ok(mut set) = cancelled_registry().lock() {
        set.insert(task_id.to_string());
    }
}

pub fn clear_task_cancelled(task_id: &str) {
    if let Ok(mut set) = cancelled_registry().lock() {
        set.remove(task_id);
    }
}

pub fn is_task_cancelled(task_id: &str) -> bool {
    cancelled_registry()
        .lock()
        .map(|set| set.contains(task_id))
        .unwrap_or(false)
}

pub fn is_current_task_cancelled() -> bool {
    CURRENT_TASK_ID.with(|cell| {
        cell.borrow()
            .as_deref()
            .map(is_task_cancelled)
            .unwrap_or(false)
    })
}

/// Terminates a spawned CLI child process and any subprocesses it created (e.g. `.cmd` -> `node.exe` on Windows).
pub fn kill_child_tree(child: &mut Child) -> Option<ExitStatus> {
    let pid = child.id();
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
    }
    let _ = child.kill();
    child.wait().ok()
}

/// Removes an isolated worker worktree and its temporary `codex/v2-worker/*` branch without touching the main repo.
pub fn cleanup_run_worktree(run: &RunRecord) -> bool {
    let Ok(meta) = serde_json::from_str::<Value>(&run.workspace_metadata_json) else {
        return false;
    };
    let Some(repo_root) = meta.get("repository_root").and_then(Value::as_str) else {
        return false;
    };
    let Some(wt_path_str) = meta.get("worktree_path").and_then(Value::as_str) else {
        return false;
    };
    let branch_name = meta
        .get("branch_name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let wt_path = Path::new(wt_path_str);
    let safe_wt = wt_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.starts_with("v2-worker-wt-"))
        .unwrap_or(false);
    if !safe_wt {
        return false;
    }
    let existed = wt_path.exists();
    let _ = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["worktree", "remove", "--force"])
        .arg(wt_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if branch_name.starts_with("codex/v2-worker/") {
        let _ = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .args(["branch", "-D", branch_name])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = std::fs::remove_dir_all(wt_path);
    existed
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CancelTaskOutcome {
    pub cancelled: bool,
    pub task_id: String,
    pub was_queued: bool,
    pub was_running: bool,
    pub closed_runs: usize,
    pub cleaned_worktrees: usize,
}

/// Cancels a queued, waiting, or in-progress task immediately.
/// Any running AI CLI subprocess is terminated via `CANCELLED_TASKS`, isolated worktrees are removed,
/// and the original project repository remains untouched.
pub fn cancel_task(
    ledger: &mut Ledger,
    task_id: &str,
    reason: Option<&str>,
) -> CoreResult<CancelTaskOutcome> {
    let task = ledger
        .get_task(task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
    let runs = ledger.list_runs_for_task(task_id)?;
    if runs
        .iter()
        .any(|r| r.state == "merged" || r.state == "reverted")
    {
        return Err(CoreError::InvalidState(
            "이미 합병 완료된 작업은 취소할 수 없습니다. '되돌리기' 버튼을 사용해 주세요."
                .to_string(),
        ));
    }

    let cancel_reason = reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("대표님이 작업을 취소했습니다.");

    mark_task_cancelled(task_id);

    let mut was_queued = false;
    let mut was_running = false;
    if let Some(runner) = RUNNER.get() {
        if let Ok(mut board) = runner.board.lock() {
            let before_q = board.queue.len();
            board.queue.retain(|j| j.task_id != task_id);
            was_queued = board.queue.len() < before_q;

            let before_r = board.running.len();
            board.running.retain(|r| r.task_id != task_id);
            was_running = board.running.len() < before_r;
        }
        runner.limiter.wake_all();
    }

    let mut closed_runs = 0usize;
    let mut cleaned_worktrees = 0usize;
    for run in &runs {
        if matches!(
            run.state.as_str(),
            "queued"
                | "created"
                | "running"
                | "in_progress"
                | "verifying"
                | "ready_for_human_merge"
        ) && ledger.cancel_run(&run.id, cancel_reason).is_ok()
        {
            closed_runs += 1;
        }
        if cleanup_run_worktree(run) {
            cleaned_worktrees += 1;
        }
    }

    stop(
        ledger,
        task_id,
        &task.project_id,
        "cancelled",
        cancel_reason.to_string(),
    )?;
    let _ = ledger.set_task_acked(task_id, true);

    if !was_running {
        clear_task_cancelled(task_id);
    }

    Ok(CancelTaskOutcome {
        cancelled: true,
        task_id: task_id.to_string(),
        was_queued,
        was_running,
        closed_runs,
        cleaned_worktrees,
    })
}

fn switch_is_on(raw: &str) -> bool {
    !matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

fn count_from(raw: Option<String>, default: usize, max: usize) -> usize {
    raw.and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|n| (1..=max).contains(n))
        .unwrap_or(default)
}

/// Whether `serve` should start the runner: on unless `V2_AUTOPILOT` is 0/false/off/no.
pub fn enabled_from_env() -> bool {
    std::env::var("V2_AUTOPILOT")
        .map(|v| switch_is_on(&v))
        .unwrap_or(true)
}

/// Whether `serve` should automatically resume tasks interrupted mid-flight by a restart:
/// on by default unless `V2_AUTOPILOT_AUTO_RESUME` is 0/false/off/no.
pub fn auto_resume_enabled_from_env() -> bool {
    std::env::var("V2_AUTOPILOT_AUTO_RESUME")
        .map(|v| switch_is_on(&v))
        .unwrap_or(true)
}

/// Maximum number of automatic restart resumes per task lineage (prevents infinite crash loops).
pub const MAX_AUTO_RESUME_ATTEMPTS: usize = 2;

fn has_auto_reroute_tag(description: &str) -> bool {
    description.contains(AUTO_REROUTE_TAG_PREFIX)
}

fn worker_note_signals_repo_mismatch(worker_summary: &str) -> bool {
    let lower = worker_summary.to_ascii_lowercase();
    const CUES: &[&str] = &[
        "저장소",
        "폴더",
        "프로젝트",
        "작업실",
        "별도",
        "지정해",
        "없어",
        "없습니다",
        "존재하지 않",
        "인계",
        "worktree",
        "repository",
        "not found",
        "does not exist",
        "wrong repo",
    ];
    CUES.iter()
        .any(|cue| worker_summary.contains(cue) || lower.contains(cue))
}

fn is_project_git_work_ready(ledger: &Ledger, project: &ProjectRecord) -> bool {
    let trimmed = project.repository_root.trim();
    if trimmed.is_empty() || trimmed == "." {
        return false;
    }
    let repo_root = Path::new(trimmed);
    if !repo_root.is_dir() {
        return false;
    }
    let is_git = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !is_git {
        return false;
    }
    let has_settings = ledger
        .get_project_worker_settings(&project.id)
        .ok()
        .flatten()
        .is_some();
    has_settings || repo_root.join("v2").join("Cargo.toml").is_file()
}

fn eligible_reroute_candidates(
    ledger: &Ledger,
    current_project_id: &str,
    require_git_work_ready: bool,
) -> CoreResult<Vec<ProjectRecord>> {
    let mut out = Vec::new();
    for proj in ledger.list_projects()? {
        if proj.id == current_project_id
            || proj.id == "demo-project"
            || proj.name.eq_ignore_ascii_case("V2 Core Demo")
        {
            continue;
        }
        let folder_name = Path::new(&proj.repository_root)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if folder_name.eq_ignore_ascii_case("workspace") {
            continue;
        }
        if ledger.get_active_assignment(&proj.id, None)?.is_none() {
            continue;
        }
        if require_git_work_ready && !is_project_git_work_ready(ledger, &proj) {
            continue;
        }
        out.push(proj);
    }
    Ok(out)
}

fn detect_deterministic_reroute_target(
    ledger: &Ledger,
    task: &TaskRecord,
    worker_summary: &str,
    require_git_work_ready: bool,
) -> CoreResult<Option<ProjectRecord>> {
    let clean = crate::worker::strip_worker_summary_metadata_prefix(worker_summary);
    if clean.is_empty() || !worker_note_signals_repo_mismatch(clean) {
        return Ok(None);
    }
    let candidates = eligible_reroute_candidates(ledger, &task.project_id, require_git_work_ready)?;
    if candidates.is_empty() {
        return Ok(None);
    }
    let matched = crate::channels::match_projects_deterministically(clean, &candidates);
    if matched.len() == 1 {
        return Ok(matched.into_iter().next());
    }
    if matched.len() > 1 {
        let chars: Vec<char> = clean.chars().collect();
        let tail_start = chars.len().saturating_sub(600);
        let tail: String = chars[tail_start..].iter().collect();
        let tail_matched = crate::channels::match_projects_deterministically(&tail, &candidates);
        if tail_matched.len() == 1 {
            return Ok(tail_matched.into_iter().next());
        }
    }
    Ok(None)
}

fn parse_reroute_project_choice(raw: &str, candidates: &[ProjectRecord]) -> Option<ProjectRecord> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end <= start {
        return None;
    }
    let val: Value = serde_json::from_str(&raw[start..=end]).ok()?;
    let picked = val.get("reroute_project_id")?.as_str()?.trim();
    if picked.is_empty() || picked.eq_ignore_ascii_case("null") {
        return None;
    }
    candidates
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(picked) || p.name.eq_ignore_ascii_case(picked))
        .cloned()
}

fn latest_worker_summary_for_run(
    ledger: &Ledger,
    task_id: &str,
    run_id: &str,
    fallback_reason: Option<&str>,
) -> String {
    if let Ok(summary) = ledger.conn().query_row(
        "SELECT payload_json FROM events
         WHERE task_id = ?1 AND run_id = ?2 AND event_type = 'worker_summary_recorded'
         ORDER BY created_at DESC, event_id DESC
         LIMIT 1",
        params![task_id, run_id],
        |row| row.get::<_, String>(0),
    ) {
        if let Ok(val) = serde_json::from_str::<Value>(&summary) {
            if let Some(s) = val
                .get("summary")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                return s.to_string();
            }
        }
    }
    fallback_reason.unwrap_or_default().to_string()
}

fn try_autonomous_cross_project_reroute(
    ledger: &mut Ledger,
    task: &TaskRecord,
    employee: &EmployeeRecord,
    work: &WorkStep,
    steps: &dyn AutopilotSteps,
) -> CoreResult<Option<&'static str>> {
    let worker_summary = latest_worker_summary_for_run(
        ledger,
        &task.id,
        &work.run_id,
        work.failure_reason.as_deref(),
    );
    let Some(chosen) = steps.decide_cross_project_reroute(ledger, task, &worker_summary)? else {
        return Ok(None);
    };
    let source_project_name = ledger
        .get_project(&task.project_id)?
        .map(|p| p.name)
        .unwrap_or_else(|| task.project_id.clone());
    let target_assignment = ledger.get_active_assignment(&chosen.id, None)?;
    let target_emp_id = target_assignment
        .as_ref()
        .map(|a| a.employee_id.clone())
        .unwrap_or_default();
    let target_emp_name = if target_emp_id.is_empty() {
        "담당 직원".to_string()
    } else {
        ledger
            .get_employee(&target_emp_id)?
            .map(|e| e.display_name)
            .unwrap_or_else(|| target_emp_id.clone())
    };
    let clean_memo = crate::worker::strip_worker_summary_metadata_prefix(&worker_summary);
    let clipped_memo: String = clean_memo.chars().take(2500).collect();
    let short_src_id: String = task.id.chars().take(8).collect();
    let handoff_desc = format!(
        "{AUTO_REROUTE_TAG_PREFIX} '{}'({}) 담당 {}의 확인 결과 실제 작업 대상 코드가 '{}'({}) 저장소에 있어 엘빈이 자율 인계함 (원본 과제 {short_src_id})]\n\n\
         {}\n\n\
         [직전 직원 조사 메모 — {} / {}]\n{}",
        source_project_name,
        task.project_id,
        employee.display_name,
        chosen.name,
        chosen.id,
        task.description.trim(),
        source_project_name,
        employee.display_name,
        clipped_memo
    );
    let new_task = ledger.create_task(TaskInput {
        project_id: chosen.id.clone(),
        goal_version_id: None,
        origin: task.origin.clone(),
        request_hash: None,
        title: task.title.clone(),
        description: handoff_desc,
        policy_state: "auto_allowed".to_string(),
    })?;
    let queued = enqueue(
        ledger,
        AutopilotJob {
            task_id: new_task.id.clone(),
            assign_to: None,
            solo: false,
            plan_only: false,
        },
    )?;
    let _ = ledger.set_task_acked(&task.id, true);
    let run_link = ledger.get_run(&work.run_id)?.map(|r| r.id);
    record(
        ledger,
        &task.id,
        &task.project_id,
        run_link.as_deref(),
        EVENT_REROUTED,
        json!({
            "from_project_id": task.project_id,
            "from_employee_id": employee.id,
            "to_project_id": chosen.id,
            "to_project_name": chosen.name,
            "to_employee_id": target_emp_id,
            "to_task_id": new_task.id,
            "queued": queued,
        }),
    )?;
    let report_ko = format!(
        "### 엘빈 자율 프로젝트 인계 완료\n\n\
         - **원래 배정**: `{}` ({} 담당)\n\
         - **자율 전환**: **`{}`** ({} 담당)으로 대표님 추가 승인 없이 바로 인계해 작업을 이어갑니다.\n\
         - **인계 사유**: `{}` 작업방 확인 결과 실제 수정 대상 파일이 `{}` 저장소에 위치함 (파일 변경 0건 상태에서 안전 인계)\n\n\
         ### 전달한 직전 조사 메모 요약\n{}",
        source_project_name,
        employee.display_name,
        chosen.name,
        target_emp_name,
        source_project_name,
        chosen.name,
        clean_memo.chars().take(900).collect::<String>()
    );
    record(
        ledger,
        &task.id,
        &task.project_id,
        run_link.as_deref(),
        EVENT_FINISHED,
        json!({
            "employee_id": employee.id,
            "run_id": work.run_id,
            "final_state": "rerouted",
            "rerouted_to_project_id": chosen.id,
            "rerouted_to_project_name": chosen.name,
            "rerouted_to_task_id": new_task.id,
            "rerouted_to_employee_id": target_emp_id,
            "queued": queued,
            "report_ko": report_ko,
            "merge": { "status": "rerouted" }
        }),
    )?;
    Ok(Some(EVENT_FINISHED))
}

const AUTO_RESUME_TAG_PREFIX: &str = "[재시작 자동 이어받기 #";

fn parse_auto_resume_attempt(description: &str) -> usize {
    let Some(rest) = description
        .trim_start()
        .strip_prefix(AUTO_RESUME_TAG_PREFIX)
    else {
        return 0;
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<usize>().unwrap_or(0)
}

fn strip_auto_resume_prefix(description: &str) -> &str {
    let trimmed = description.trim_start();
    if trimmed.starts_with(AUTO_RESUME_TAG_PREFIX) {
        if let Some(idx) = trimmed.find("]\n") {
            return trimmed[idx + 2..].trim_start();
        }
        if let Some(idx) = trimmed.find(']') {
            return trimmed[idx + 1..].trim_start();
        }
    }
    trimmed
}

fn extract_consult_report_ko(ledger: &Ledger, task_id: &str) -> String {
    let session = ledger
        .get_latest_council_session_for_task(task_id)
        .ok()
        .flatten();
    if let Some(s) = session {
        if let Some(raw) = s.final_decision_json.as_deref() {
            if let Ok(v) = serde_json::from_str::<Value>(raw) {
                let pkt = v.get("packet").unwrap_or(&v);
                let rationale = pkt
                    .get("short_rationale")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("");
                let scope_arr = pkt
                    .get("proposed_scope")
                    .and_then(Value::as_array)
                    .or_else(|| {
                        pkt.get("scope")
                            .and_then(|sc| sc.get("include"))
                            .and_then(Value::as_array)
                    });
                let scope: Vec<String> = scope_arr
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .take(10)
                            .map(|s| format!("- {s}"))
                            .collect()
                    })
                    .unwrap_or_default();
                let risks: Vec<String> = pkt
                    .get("risks")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|r| r.get("statement").and_then(Value::as_str))
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .take(5)
                            .map(|s| format!("- {s}"))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut parts = Vec::new();
                if !rationale.is_empty() {
                    parts.push(format!("### 쉬운 요약\n{rationale}"));
                }
                if !scope.is_empty() {
                    parts.push(format!("### 핵심 항목 · 체크리스트\n{}", scope.join("\n")));
                }
                if !risks.is_empty() {
                    parts.push(format!("### 주의할 점\n{}", risks.join("\n")));
                }
                if !parts.is_empty() {
                    return parts.join("\n\n");
                }
            }
        }
    }
    "요청하신 내용을 정리했습니다. 추가 질문이나 실행 지시가 있으면 아래에 적어 보내 주세요."
        .to_string()
}

fn latest_queued_job_options(ledger: &Ledger, task_id: &str) -> (Option<String>, bool, bool) {
    let Ok(payload_json) = ledger.conn().query_row(
        "SELECT payload_json FROM events
         WHERE task_id = ?1 AND event_type = ?2
         ORDER BY created_at DESC, event_id DESC
         LIMIT 1",
        params![task_id, EVENT_QUEUED],
        |row| row.get::<_, String>(0),
    ) else {
        return (None, false, false);
    };
    let Ok(val) = serde_json::from_str::<Value>(&payload_json) else {
        return (None, false, false);
    };
    let detail = val.get("detail").unwrap_or(&val);
    let assign_to = detail
        .get("assign_to")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let solo = detail.get("solo").and_then(Value::as_bool).unwrap_or(false);
    let plan_only = detail
        .get("plan_only")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    (assign_to, solo, plan_only)
}

fn count_restart_stops_for_task(ledger: &Ledger, task_id: &str) -> usize {
    let Ok(mut stmt) = ledger.conn().prepare(
        "SELECT payload_json FROM events
         WHERE task_id = ?1 AND event_type = ?2",
    ) else {
        return 0;
    };
    let Ok(rows) = stmt.query_map(params![task_id, EVENT_STOPPED], |row| {
        row.get::<_, String>(0)
    }) else {
        return 0;
    };
    rows.flatten()
        .filter(|raw| {
            serde_json::from_str::<Value>(raw)
                .ok()
                .and_then(|v| {
                    let d = v.get("detail").unwrap_or(&v);
                    d.get("stage")
                        .and_then(Value::as_str)
                        .map(|s| s == "restart" || s == "restart_resumed")
                })
                .unwrap_or(false)
        })
        .count()
}

fn close_non_terminal_runs_for_task(
    ledger: &mut Ledger,
    task_id: &str,
    reason: &str,
) -> CoreResult<()> {
    let runs = ledger.list_runs_for_task(task_id)?;
    for run in &runs {
        if matches!(
            run.state.as_str(),
            "queued" | "created" | "running" | "in_progress" | "verifying"
        ) {
            let _ = ledger.fail_or_block_run(&run.id, "blocked", reason);
        }
    }
    Ok(())
}

fn close_orphaned_active_runs(ledger: &mut Ledger) -> CoreResult<usize> {
    let orphan_ids: Vec<String> = {
        let mut stmt = ledger.conn().prepare(
            "SELECT id FROM runs
             WHERE state IN ('queued', 'created', 'running', 'in_progress', 'verifying')",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        rows.flatten().collect()
    };
    let mut closed = 0usize;
    for run_id in orphan_ids {
        if ledger
            .fail_or_block_run(
                &run_id,
                "blocked",
                "server restarted while run was open; closed orphaned active run",
            )
            .is_ok()
        {
            closed += 1;
        }
    }
    Ok(closed)
}

/// Examines every task left mid-flight when the previous server process stopped and returns
/// the list of `AutopilotJob`s that should be re-queued once the runner starts.
///
/// - Pre-run tasks (stopped during queue/council, zero `runs` rows): re-queued directly on
///   the same `task_id` with original `assign_to` and `solo` preserved.
/// - Mid-run tasks (stopped while a worker `run` was already open): closes zombie runs as
///   `blocked`, marks and auto-acks the interrupted task so no stale alert piles up, and
///   creates a clean continuation task preserving original instructions and assignee.
/// - Crash-loop protection: stops automatically resuming once `MAX_AUTO_RESUME_ATTEMPTS` (2)
///   is reached.
pub fn prepare_startup_recovery(
    ledger: &mut Ledger,
    auto_resume: bool,
) -> CoreResult<Vec<AutopilotJob>> {
    let mut to_resume: Vec<AutopilotJob> = Vec::new();
    for (task_id, project_id) in unfinished_tasks(ledger)? {
        let Some(task) = ledger.get_task(&task_id)? else {
            continue;
        };
        let project_active = ledger
            .get_project(&project_id)?
            .map(|p| p.archived_at.is_none())
            .unwrap_or(false);

        if !auto_resume || !project_active || task.policy_state != "auto_allowed" {
            close_non_terminal_runs_for_task(
                ledger,
                &task_id,
                "server restarted while run was open; auto-resume disabled or skipped",
            )?;
            stop(
                ledger,
                &task_id,
                &project_id,
                "restart",
                "the server stopped while this task was in progress; send it to Elvin again to restart it"
                    .to_string(),
            )?;
            continue;
        }

        let (assign_to, solo, plan_only) = latest_queued_job_options(ledger, &task_id);
        let prior_attempts = parse_auto_resume_attempt(&task.description)
            .max(count_restart_stops_for_task(ledger, &task_id));

        if prior_attempts >= MAX_AUTO_RESUME_ATTEMPTS {
            close_non_terminal_runs_for_task(
                ledger,
                &task_id,
                "server restarted while run was open; max auto-resume attempts reached",
            )?;
            stop(
                ledger,
                &task_id,
                &project_id,
                "restart",
                format!(
                    "서버 재시작 자동 이어받기 한도({MAX_AUTO_RESUME_ATTEMPTS}회)에 도달해 멈췄습니다. 원인을 확인한 뒤 다시 보내 주세요."
                ),
            )?;
            continue;
        }

        let runs = ledger.list_runs_for_task(&task_id)?;
        if runs.is_empty() {
            // Stopped before a worker run opened (in queue or during council):
            // safe to re-queue on the exact same task_id!
            stop(
                ledger,
                &task_id,
                &project_id,
                "restart_resumed",
                "서버가 다시 켜져 엘빈이 멈췄던 작업을 자동으로 이어서 진행합니다.".to_string(),
            )?;
            to_resume.push(AutopilotJob {
                task_id,
                assign_to,
                solo,
                plan_only,
            });
        } else {
            // A worker run was already open: V2 enforces one run per task, so cleanly close
            // any non-terminal run, archive/ack the interrupted card, and spawn a fresh
            // continuation task on a clean worktree.
            close_non_terminal_runs_for_task(
                ledger,
                &task_id,
                "server restarted mid-run; auto-resumed in continuation task",
            )?;
            let next_attempt = prior_attempts + 1;
            let short_id: String = task_id.chars().take(8).collect();
            let base_desc = strip_auto_resume_prefix(&task.description);
            let new_desc = format!(
                "{AUTO_RESUME_TAG_PREFIX}{next_attempt}: 서버 재시작으로 중단된 이전 작업({short_id})을 최신 코드 기준으로 자동 이어받습니다.]\n\n{base_desc}"
            );
            let continuation = ledger.create_task(TaskInput {
                project_id: project_id.clone(),
                goal_version_id: Some(task.goal_version_id.clone())
                    .filter(|s| !s.trim().is_empty()),
                origin: task.origin.clone(),
                request_hash: None,
                title: task.title.clone(),
                description: new_desc,
                policy_state: "auto_allowed".to_string(),
            })?;
            stop(
                ledger,
                &task_id,
                &project_id,
                "restart_resumed",
                format!(
                    "서버가 다시 켜져 새 작업({})으로 자동 이어받기했습니다.",
                    continuation.id.chars().take(8).collect::<String>()
                ),
            )?;
            let _ = ledger.set_task_acked(&task_id, true);
            to_resume.push(AutopilotJob {
                task_id: continuation.id,
                assign_to,
                solo,
                plan_only,
            });
        }
    }
    let _ = close_orphaned_active_runs(ledger)?;
    Ok(to_resume)
}

/// Parses `V2_AUTOPILOT_PARALLEL`. Returns `0` for unlimited global concurrency (`0`, `unlimited`,
/// `none`, `off`) so only `V2_AUTOPILOT_PER_EMPLOYEE` limits concurrency per employee.
pub fn parse_parallel_limit(raw: Option<String>, default: usize) -> usize {
    let Some(val) = raw else {
        return default;
    };
    let lower = val.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "0" | "unlimited" | "none" | "off") {
        return 0;
    }
    count_from(Some(val), default, 64)
}

/// Starts the runner for this process: `V2_AUTOPILOT_PARALLEL` threads (or `unlimited` for no
/// global cap) run jobs, and each employee works on at most `V2_AUTOPILOT_PER_EMPLOYEE` (default 3,
/// production 5) at once. Every council call and every worker is its own CLI process, so each process
/// does one thing. Unfinished jobs from a previous run are automatically resumed (up to
/// `MAX_AUTO_RESUME_ATTEMPTS`) unless `V2_AUTOPILOT_AUTO_RESUME=off`.
/// Calling it twice keeps the first runner.
pub fn start(db_path: PathBuf) -> CoreResult<()> {
    if RUNNER.get().is_some() {
        return Ok(());
    }
    let auto_resume = auto_resume_enabled_from_env();
    let mut ledger = Ledger::open(&db_path)?;
    let resume_jobs = prepare_startup_recovery(&mut ledger, auto_resume)?;
    drop(ledger);

    let parallel = parse_parallel_limit(
        std::env::var("V2_AUTOPILOT_PARALLEL").ok(),
        DEFAULT_PARALLEL,
    );
    let per_employee = count_from(
        std::env::var("V2_AUTOPILOT_PER_EMPLOYEE").ok(),
        DEFAULT_PER_EMPLOYEE,
        16,
    );
    let runner = Runner {
        board: Mutex::new(Board::default()),
        wake: Condvar::new(),
        limiter: EmployeeLimiter::new(per_employee),
        parallel,
        db_path: db_path.clone(),
    };
    if RUNNER.set(runner).is_err() {
        return Ok(());
    }
    for n in 0..parallel {
        let db_path = db_path.clone();
        std::thread::Builder::new()
            .name(format!("v2-autopilot-{n}"))
            .spawn(move || runner_loop(&db_path))?;
    }
    if !resume_jobs.is_empty() {
        let mut ledger = Ledger::open(&db_path)?;
        let mut resumed_count = 0usize;
        for job in resume_jobs {
            if enqueue(&mut ledger, job).unwrap_or(false) {
                resumed_count += 1;
            }
        }
        println!(
            "AUTOPILOT_AUTO_RESUME=on (resumed {resumed_count} interrupted task(s) after restart)"
        );
    }
    Ok(())
}

fn execute_runner_job(db_path: &std::path::Path, runner: &Runner, job: AutopilotJob) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _task_guard = CurrentTaskGuard::enter(&job.task_id);
        let mut ledger = Ledger::open(db_path)?;
        let result = run_job(
            &mut ledger,
            &job,
            &LiveSteps,
            &runner.limiter,
            &|stage, emp| set_stage(&job.task_id, stage, emp),
        );
        if let Err(err) = &result {
            if !is_task_cancelled(&job.task_id) {
                stop_by_task(&mut ledger, &job.task_id, "ledger", err.to_string());
            }
        }
        result
    }));
    if outcome.is_err() && !is_task_cancelled(&job.task_id) {
        if let Ok(mut ledger) = Ledger::open(db_path) {
            stop_by_task(
                &mut ledger,
                &job.task_id,
                "crash",
                "autopilot stopped unexpectedly on this task".to_string(),
            );
        }
    }
    clear_task_cancelled(&job.task_id);
    if let Ok(mut board) = runner.board.lock() {
        board.running.retain(|r| r.task_id != job.task_id);
    }
}

fn runner_loop(db_path: &std::path::Path) {
    let Some(runner) = RUNNER.get() else {
        return;
    };
    loop {
        let job = {
            let Ok(mut board) = runner.board.lock() else {
                return;
            };
            loop {
                if let Some(job) = board.queue.pop_front() {
                    board.running.push(CurrentJob {
                        task_id: job.task_id.clone(),
                        stage: "council".to_string(),
                        employee_id: None,
                    });
                    break job;
                }
                board = match runner.wake.wait(board) {
                    Ok(b) => b,
                    Err(_) => return,
                };
            }
        };
        execute_runner_job(db_path, runner, job);
    }
}

/// Best-effort stop record when only the task id is at hand.
fn stop_by_task(ledger: &mut Ledger, task_id: &str, stage: &str, reason: String) {
    if let Ok(Some(task)) = ledger.get_task(task_id) {
        let _ = stop(ledger, task_id, &task.project_id, stage, reason);
    }
}

/// Queues a job when the runner is running. Records `autopilot_queued` first so a restart
/// can tell the job was accepted. Returns false (and records nothing) when autopilot is off.
/// A task already waiting or moving is refused, so one task never runs twice at once.
pub fn enqueue(ledger: &mut Ledger, job: AutopilotJob) -> CoreResult<bool> {
    let Some(runner) = RUNNER.get() else {
        return Ok(false);
    };
    let task = ledger
        .get_task(&job.task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {}", job.task_id)))?;
    let mut board = runner
        .board
        .lock()
        .map_err(|_| CoreError::InvalidState("autopilot queue is unavailable".to_string()))?;
    if board.queue.iter().any(|j| j.task_id == task.id)
        || board.running.iter().any(|r| r.task_id == task.id)
    {
        return Err(CoreError::InvalidState(format!(
            "task {} is already with the autopilot",
            task.id
        )));
    }
    clear_task_cancelled(&task.id);
    record(
        ledger,
        &task.id,
        &task.project_id,
        None,
        EVENT_QUEUED,
        json!({ "assign_to": job.assign_to, "solo": job.solo, "plan_only": job.plan_only }),
    )?;
    if runner.parallel == 0 {
        board.running.push(CurrentJob {
            task_id: job.task_id.clone(),
            stage: "council".to_string(),
            employee_id: None,
        });
        drop(board);
        let db_path = runner.db_path.clone();
        let thread_name = format!("v2-autopilot-{}", &job.task_id[..job.task_id.len().min(8)]);
        std::thread::Builder::new()
            .name(thread_name)
            .spawn(move || {
                if let Some(r) = RUNNER.get() {
                    execute_runner_job(&db_path, r, job);
                }
            })?;
        return Ok(true);
    }
    board.queue.push_back(job);
    drop(board);
    runner.wake.notify_one();
    Ok(true)
}

pub fn status() -> AutopilotStatus {
    match RUNNER.get() {
        None => AutopilotStatus {
            enabled: false,
            parallel: 0,
            per_employee: 0,
            running: Vec::new(),
            queued: Vec::new(),
        },
        Some(runner) => {
            let (running, queued) = runner
                .board
                .lock()
                .map(|b| {
                    (
                        b.running.clone(),
                        b.queue.iter().map(|j| j.task_id.clone()).collect(),
                    )
                })
                .unwrap_or_default();
            AutopilotStatus {
                enabled: true,
                parallel: runner.parallel,
                per_employee: runner.limiter.per_employee,
                running,
                queued,
            }
        }
    }
}

fn set_stage(task_id: &str, stage: &str, employee_id: Option<&str>) {
    if let Some(runner) = RUNNER.get() {
        if let Ok(mut board) = runner.board.lock() {
            if let Some(entry) = board.running.iter_mut().find(|r| r.task_id == task_id) {
                entry.stage = stage.to_string();
                entry.employee_id = employee_id.map(str::to_string);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EmployeeInput, FixtureMode, ProjectInput, RunInput};
    use crate::isolation::ProjectAssignmentInput;
    use std::cell::RefCell;
    use tempfile::tempdir;

    /// No per-employee limit.
    struct Unlimited;

    impl EmployeeSlots for Unlimited {
        fn acquire(&self, _: &str) {}
        fn release(&self, _: &str) {}
    }

    #[test]
    fn an_employee_works_on_at_most_their_limit_and_the_next_waits() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::time::Duration;

        let limiter = Arc::new(EmployeeLimiter::new(3));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..7 {
            let (limiter, peak) = (Arc::clone(&limiter), Arc::clone(&peak));
            handles.push(std::thread::spawn(move || {
                let _slot = SlotGuard::take(limiter.as_ref(), "jean");
                peak.fetch_max(limiter.load_of("jean"), Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(30));
            }));
        }
        // Another employee is not held up by jean's queue.
        {
            let _other = SlotGuard::take(limiter.as_ref(), "sasha");
            assert_eq!(limiter.load_of("sasha"), 1);
        }
        for h in handles {
            h.join().expect("thread");
        }
        assert_eq!(peak.load(Ordering::SeqCst), 3);
        assert_eq!(limiter.load_of("jean"), 0);
    }

    #[test]
    fn a_panicking_worker_still_gives_its_slot_back() {
        let limiter = EmployeeLimiter::new(1);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _slot = SlotGuard::take(&limiter, "jean");
            panic!("worker blew up");
        }));
        assert!(result.is_err());
        assert_eq!(limiter.load_of("jean"), 0);
    }

    #[test]
    fn parallel_counts_come_from_the_environment_within_bounds() {
        assert_eq!(count_from(None, 5, 16), 5);
        assert_eq!(count_from(Some("8".to_string()), 5, 16), 8);
        assert_eq!(count_from(Some("0".to_string()), 5, 16), 5);
        assert_eq!(count_from(Some("99".to_string()), 3, 8), 3);
        assert_eq!(count_from(Some("x".to_string()), 3, 8), 3);
    }

    /// Fixture council (no models) and a worker that only reports who it was given.
    struct FakeSteps {
        mode: FixtureMode,
        worked: RefCell<Vec<(String, String)>>,
        work_error: Option<String>,
        merge_error: Option<String>,
        merged: RefCell<Vec<String>>,
    }

    impl FakeSteps {
        fn new(mode: FixtureMode) -> Self {
            Self {
                mode,
                worked: RefCell::new(Vec::new()),
                work_error: None,
                merge_error: None,
                merged: RefCell::new(Vec::new()),
            }
        }
    }

    impl AutopilotSteps for FakeSteps {
        fn council(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<CouncilStep> {
            let session = ledger.run_council(task_id, self.mode)?;
            let ready = ledger
                .get_task(task_id)?
                .map(|t| t.state == "ready")
                .unwrap_or(false);
            Ok(CouncilStep {
                session_id: Some(session.id),
                decision: if ready { "proceed" } else { "ask_user" }.to_string(),
                proceed: ready,
                reason: (!ready).then(|| "fixture council did not resolve".to_string()),
            })
        }

        fn work(
            &self,
            _ledger: &mut Ledger,
            task_id: &str,
            employee: &EmployeeRecord,
            assignment: Option<&ProjectAssignmentRecord>,
        ) -> CoreResult<WorkStep> {
            if let Some(err) = &self.work_error {
                return Err(CoreError::InvalidState(err.clone()));
            }
            let (provider, _, _) = worker_route(employee, assignment);
            self.worked
                .borrow_mut()
                .push((employee.id.clone(), provider));
            Ok(WorkStep {
                run_id: format!("run-for-{task_id}"),
                final_state: "ready_for_human_merge".to_string(),
                failure_reason: None,
                preserved_commit: Some("abc123".to_string()),
            })
        }

        fn merge(&self, _ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
            if let Some(err) = &self.merge_error {
                return Err(CoreError::InvalidState(err.clone()));
            }
            self.merged.borrow_mut().push(run_id.to_string());
            Ok(MergeStep {
                merge_commit: "m3rge".to_string(),
            })
        }
    }

    #[test]
    fn verified_work_merges_by_itself() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new(FixtureMode::Agree);
        run_job(
            &mut ledger,
            &job(&task_id, None),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(*steps.merged.borrow(), vec![format!("run-for-{task_id}")]);
        let finished = last_detail(&ledger, &task_id);
        assert_eq!(finished["merge"]["status"], "merged");
        assert_eq!(finished["merge"]["merge_commit"], "m3rge");
    }

    #[test]
    fn a_merge_conflict_goes_to_the_ceo() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let mut steps = FakeSteps::new(FixtureMode::Agree);
        steps.merge_error = Some(
            "merge not done: the change conflicts with what is on the base branch now. git merge"
                .to_string(),
        );
        let last = run_job(
            &mut ledger,
            &job(&task_id, None),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(last, EVENT_FINISHED);
        let finished = last_detail(&ledger, &task_id);
        assert_eq!(finished["merge"]["status"], "needs_ceo");
        assert_eq!(finished["merge"]["kind"], "conflict");
    }

    fn setup() -> (tempfile::TempDir, Ledger, String) {
        let dir = tempdir().expect("dir");
        let mut ledger = Ledger::open(dir.path().join("ledger.sqlite3")).expect("ledger");
        ledger
            .init_project(ProjectInput {
                project_id: Some("proj".to_string()),
                name: "Project".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: String::new(),
                objective: "Keep it working".to_string(),
                scope: vec!["src".to_string()],
                prohibited_scope: Vec::new(),
                constraints: Vec::new(),
                acceptance: vec!["tests pass".to_string()],
            })
            .expect("project");
        for (id, provider) in [("jean", "claude-cli"), ("sasha", "gemini-cli")] {
            ledger
                .seed_employee(EmployeeInput {
                    employee_id: id.to_string(),
                    display_name: id.to_string(),
                    default_provider: provider.to_string(),
                    default_model_id: "model".to_string(),
                    default_reasoning_effort: "medium".to_string(),
                    capabilities: Vec::new(),
                    availability: "available".to_string(),
                })
                .expect("employee");
        }
        let task = new_task(&mut ledger, "Fix the thing", "auto_allowed");
        (dir, ledger, task)
    }

    fn new_task(ledger: &mut Ledger, title: &str, policy: &str) -> String {
        ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: title.to_string(),
                description: "details".to_string(),
                policy_state: policy.to_string(),
            })
            .expect("task")
            .id
    }

    fn assign(ledger: &mut Ledger, employee: &str, provider_override: Option<&str>) {
        ledger
            .create_project_assignment(ProjectAssignmentInput {
                project_id: "proj".to_string(),
                task_id: None,
                employee_id: employee.to_string(),
                reviewer: "levi".to_string(),
                scope: Vec::new(),
                provider_override: provider_override.map(str::to_string),
                model_override: None,
                reasoning_override: None,
            })
            .expect("assignment");
    }

    fn events(ledger: &Ledger, task_id: &str) -> Vec<(String, Value)> {
        ledger
            .list_events(Some(task_id), 500)
            .expect("events")
            .into_iter()
            .filter(|e| e.event_type.starts_with("autopilot_"))
            .map(|e| {
                let payload: Value = serde_json::from_str(&e.payload_json).expect("payload");
                (e.event_type, payload["detail"].clone())
            })
            .collect()
    }

    fn last_detail(ledger: &Ledger, task_id: &str) -> Value {
        events(ledger, task_id).pop().expect("event").1
    }

    fn job(task_id: &str, assign_to: Option<&str>) -> AutopilotJob {
        AutopilotJob {
            task_id: task_id.to_string(),
            assign_to: assign_to.map(str::to_string),
            solo: false,
            plan_only: false,
        }
    }

    #[test]
    fn agreed_council_hands_the_task_to_the_project_employee() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new(FixtureMode::Agree);
        let stages = RefCell::new(Vec::new());
        let last = run_job(
            &mut ledger,
            &job(&task_id, None),
            &steps,
            &Unlimited,
            &|s, e| {
                stages
                    .borrow_mut()
                    .push((s.to_string(), e.map(str::to_string)))
            },
        )
        .expect("job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(
            *steps.worked.borrow(),
            vec![("jean".to_string(), "claude-cli".to_string())]
        );
        assert_eq!(
            *stages.borrow(),
            vec![
                ("council".to_string(), None),
                ("waiting".to_string(), Some("jean".to_string())),
                ("work".to_string(), Some("jean".to_string())),
                ("merge".to_string(), Some("jean".to_string()))
            ]
        );
        let kinds: Vec<String> = events(&ledger, &task_id).into_iter().map(|e| e.0).collect();
        assert_eq!(
            kinds,
            vec![
                EVENT_COUNCIL_STARTED,
                EVENT_COUNCIL_FINISHED,
                EVENT_DISPATCHED,
                EVENT_FINISHED
            ]
        );
        let finished = last_detail(&ledger, &task_id);
        assert_eq!(finished["final_state"], "ready_for_human_merge");
        assert_eq!(finished["employee_id"], "jean");
    }

    #[test]
    fn disagreement_resolved_by_hange_still_dispatches() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new(FixtureMode::Disagree);
        let last = run_job(
            &mut ledger,
            &job(&task_id, None),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(steps.worked.borrow().len(), 1);
    }

    #[test]
    fn unresolved_council_stops_before_any_worker() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new(FixtureMode::Unresolved);
        let last = run_job(
            &mut ledger,
            &job(&task_id, None),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(last, EVENT_STOPPED);
        assert!(steps.worked.borrow().is_empty());
        assert_eq!(last_detail(&ledger, &task_id)["stage"], "council");
    }

    #[test]
    fn no_assigned_employee_stops_with_a_reason() {
        let (_dir, mut ledger, task_id) = setup();
        let steps = FakeSteps::new(FixtureMode::Agree);
        let last = run_job(
            &mut ledger,
            &job(&task_id, None),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(last, EVENT_STOPPED);
        assert!(steps.worked.borrow().is_empty());
        let stopped = last_detail(&ledger, &task_id);
        assert_eq!(stopped["stage"], "dispatch");
        assert!(stopped["reason"]
            .as_str()
            .unwrap()
            .contains("no assigned employee"));
    }

    #[test]
    fn the_owners_assignment_override_routes_the_worker() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", Some("gemini-cli"));
        let steps = FakeSteps::new(FixtureMode::Agree);
        run_job(
            &mut ledger,
            &job(&task_id, None),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(
            *steps.worked.borrow(),
            vec![("jean".to_string(), "gemini-cli".to_string())]
        );
    }

    #[test]
    fn a_directly_named_employee_takes_the_task_without_the_owners_overrides() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", Some("openai-codex"));
        let steps = FakeSteps::new(FixtureMode::Agree);
        run_job(
            &mut ledger,
            &job(&task_id, Some("sasha")),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(
            *steps.worked.borrow(),
            vec![("sasha".to_string(), "gemini-cli".to_string())]
        );
        let dispatched = events(&ledger, &task_id)
            .into_iter()
            .find(|e| e.0 == EVENT_DISPATCHED)
            .expect("dispatched")
            .1;
        assert_eq!(dispatched["direct"], true);
        assert_eq!(dispatched["employee_id"], "sasha");
    }

    #[test]
    fn worker_error_and_unknown_employee_become_stops() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let mut steps = FakeSteps::new(FixtureMode::Agree);
        steps.work_error = Some("text-only".to_string());
        assert_eq!(
            run_job(
                &mut ledger,
                &job(&task_id, None),
                &steps,
                &Unlimited,
                &|_, _| {}
            )
            .expect("job"),
            EVENT_STOPPED
        );
        assert_eq!(last_detail(&ledger, &task_id)["stage"], "work");

        // Sent again: the council already left it ready, so it is not held a second time.
        let steps = FakeSteps::new(FixtureMode::Agree);
        assert_eq!(
            run_job(
                &mut ledger,
                &job(&task_id, Some("nobody")),
                &steps,
                &Unlimited,
                &|_, _| {}
            )
            .expect("job"),
            EVENT_STOPPED
        );
        let kinds: Vec<String> = events(&ledger, &task_id).into_iter().map(|e| e.0).collect();
        assert_eq!(
            kinds
                .iter()
                .filter(|k| k.as_str() == EVENT_COUNCIL_STARTED)
                .count(),
            1
        );
        assert_eq!(last_detail(&ledger, &task_id)["stage"], "dispatch");
    }

    #[test]
    fn a_task_that_waits_for_approval_is_not_run() {
        let (_dir, mut ledger, _) = setup();
        let task_id = new_task(&mut ledger, "Needs approval", "approval_pending");
        let steps = FakeSteps::new(FixtureMode::Agree);
        assert_eq!(
            run_job(
                &mut ledger,
                &job(&task_id, None),
                &steps,
                &Unlimited,
                &|_, _| {}
            )
            .expect("job"),
            EVENT_STOPPED
        );
        assert!(steps.worked.borrow().is_empty());
        assert!(ledger
            .get_latest_council_session_for_task(&task_id)
            .expect("session")
            .is_none());
    }

    #[test]
    fn the_screen_gets_each_tasks_last_autopilot_event() {
        let (_dir, mut ledger, first) = setup();
        let second = new_task(&mut ledger, "Second", "auto_allowed");
        record(&mut ledger, &first, "proj", None, EVENT_QUEUED, json!({})).expect("q1");
        record(&mut ledger, &second, "proj", None, EVENT_QUEUED, json!({})).expect("q2");
        record(
            &mut ledger,
            &first,
            "proj",
            None,
            EVENT_STOPPED,
            json!({ "stage": "dispatch" }),
        )
        .expect("s1");
        let latest = latest_by_task(&ledger).expect("latest");
        assert_eq!(latest.len(), 2);
        assert_eq!(latest[0].task_id, first);
        assert_eq!(latest[0].event_type, EVENT_STOPPED);
        assert_eq!(latest[0].detail["stage"], "dispatch");
        assert_eq!(latest[1].event_type, EVENT_QUEUED);
    }

    #[test]
    fn unfinished_jobs_are_found_after_a_restart() {
        let (_dir, mut ledger, task_id) = setup();
        record(&mut ledger, &task_id, "proj", None, EVENT_QUEUED, json!({})).expect("q");
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_COUNCIL_STARTED,
            json!({}),
        )
        .expect("c");
        assert_eq!(
            unfinished_tasks(&ledger).expect("unfinished"),
            vec![(task_id.clone(), "proj".to_string())]
        );
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_STOPPED,
            json!({}),
        )
        .expect("s");
        assert!(unfinished_tasks(&ledger).expect("unfinished").is_empty());
    }

    #[test]
    fn switch_defaults_on_and_turns_off_by_word() {
        assert!(switch_is_on("1"));
        assert!(switch_is_on("yes"));
        assert!(!switch_is_on("off"));
        assert!(!switch_is_on(" 0 "));
        assert!(!switch_is_on("FALSE"));
    }

    #[test]
    fn explicit_assign_to_elvin_dispatches_to_elvin_over_project_employee() {
        let (_dir, mut ledger, task_id) = setup();
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "elvin".to_string(),
                display_name: "Elvin".to_string(),
                default_provider: "gemini-cli".to_string(),
                default_model_id: "gemini-4-hydrogen".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec!["planning".to_string(), "coding".to_string()],
                availability: "available".to_string(),
            })
            .expect("seed elvin");
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new(FixtureMode::Agree);
        let last = run_job(
            &mut ledger,
            &job(&task_id, Some("elvin")),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(
            *steps.worked.borrow(),
            vec![("elvin".to_string(), "gemini-cli".to_string())]
        );
        let finished = last_detail(&ledger, &task_id);
        assert_eq!(finished["employee_id"], "elvin");
    }

    #[test]
    fn solo_elvin_job_skips_council_and_runs_elvin_directly() {
        let (_dir, mut ledger, task_id) = setup();
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "elvin".to_string(),
                display_name: "Elvin".to_string(),
                default_provider: "gemini-cli".to_string(),
                default_model_id: "gemini-4-hydrogen".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec!["planning".to_string(), "coding".to_string()],
                availability: "available".to_string(),
            })
            .expect("seed elvin");
        assign(&mut ledger, "jean", None);
        // Even if council would block/disagree, solo mode bypasses council completely.
        let steps = FakeSteps::new(FixtureMode::Unresolved);
        let solo_job = AutopilotJob {
            task_id: task_id.clone(),
            assign_to: Some("elvin".to_string()),
            solo: true,
            plan_only: false,
        };
        let last = run_job(&mut ledger, &solo_job, &steps, &Unlimited, &|_, _| {}).expect("job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(
            *steps.worked.borrow(),
            vec![("elvin".to_string(), "gemini-cli".to_string())]
        );
        let kinds: Vec<String> = events(&ledger, &task_id).into_iter().map(|e| e.0).collect();
        assert!(!kinds.contains(&EVENT_COUNCIL_STARTED.to_string()));
        assert!(kinds.contains(&EVENT_COUNCIL_FINISHED.to_string()));
        let session = ledger
            .get_latest_council_session_for_task(&task_id)
            .expect("session")
            .expect("some session");
        assert_eq!(session.mode, "elvin_solo");
    }

    #[test]
    fn startup_auto_resume_requeues_pre_run_task_directly() {
        let (_dir, mut ledger, task_id) = setup();
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_QUEUED,
            json!({ "assign_to": "jean", "solo": false }),
        )
        .expect("q");
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_COUNCIL_STARTED,
            json!({}),
        )
        .expect("c");

        let resumed = prepare_startup_recovery(&mut ledger, true).expect("recover");
        assert_eq!(resumed.len(), 1);
        assert_eq!(resumed[0].task_id, task_id);
        assert_eq!(resumed[0].assign_to.as_deref(), Some("jean"));
        assert!(!resumed[0].solo);
    }

    #[test]
    fn startup_auto_resume_creates_continuation_and_acks_old_when_run_already_exists() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        ledger
            .run_council(&task_id, FixtureMode::Agree)
            .expect("council");
        let run = ledger
            .create_run(RunInput {
                task_id: task_id.clone(),
                employee_id: "jean".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_QUEUED,
            json!({ "assign_to": "jean", "solo": false }),
        )
        .expect("q");
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_DISPATCHED,
            json!({ "employee_id": "jean" }),
        )
        .expect("d");

        let resumed = prepare_startup_recovery(&mut ledger, true).expect("recover");
        assert_eq!(resumed.len(), 1);
        assert_ne!(resumed[0].task_id, task_id);
        assert_eq!(resumed[0].assign_to.as_deref(), Some("jean"));

        // Old run was cleanly blocked and old task was acked so no stale alert stays behind.
        let old_runs = ledger.list_runs_for_task(&task_id).expect("runs");
        assert_eq!(old_runs[0].id, run.id);
        assert_eq!(old_runs[0].state, "blocked");
        let acked = ledger.list_acked_task_ids().expect("acked");
        assert!(acked.contains(&task_id));

        // Continuation task carries attempt #1 marker and preserves original title/description.
        let cont = ledger
            .get_task(&resumed[0].task_id)
            .expect("get cont")
            .expect("cont exists");
        assert_eq!(cont.title, "Fix the thing");
        assert!(cont.description.contains("[재시작 자동 이어받기 #1:"));
        assert!(cont.description.contains("details"));
    }

    #[test]
    fn startup_auto_resume_stops_after_max_attempts_to_prevent_crash_loops() {
        let (_dir, mut ledger, _first_task) = setup();
        let looped = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "Crash loop task".to_string(),
                description: "[재시작 자동 이어받기 #2: previous]\n\nOriginal request".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("looped task");
        record(
            &mut ledger,
            &looped.id,
            "proj",
            None,
            EVENT_QUEUED,
            json!({ "assign_to": null, "solo": false }),
        )
        .expect("q");

        let resumed = prepare_startup_recovery(&mut ledger, true).expect("recover");
        assert!(resumed.is_empty());
        assert!(unfinished_tasks(&ledger).expect("u").is_empty());
    }

    #[test]
    fn cancel_task_closes_active_run_marks_stopped_and_acks() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        ledger
            .run_council(&task_id, FixtureMode::Agree)
            .expect("council");
        let run = ledger
            .create_run(RunInput {
                task_id: task_id.clone(),
                employee_id: "jean".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");

        let out = cancel_task(&mut ledger, &task_id, Some("대표님이 취소")).expect("cancel");
        assert!(out.cancelled);
        assert_eq!(out.closed_runs, 1);

        let updated_run = ledger.get_run(&run.id).expect("get run").expect("exists");
        assert_eq!(updated_run.state, "cancelled");

        let latest = latest_by_task(&ledger).expect("latest");
        let entry = latest.iter().find(|p| p.task_id == task_id).expect("entry");
        assert_eq!(entry.event_type, EVENT_STOPPED);
        assert_eq!(entry.detail["stage"], "cancelled");

        let acked = ledger.list_acked_task_ids().expect("acked");
        assert!(acked.contains(&task_id));
    }

    #[test]
    fn startup_recovery_closes_orphaned_active_run_when_auto_resume_off() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        ledger
            .run_council(&task_id, FixtureMode::Agree)
            .expect("council");
        let run = ledger
            .create_run(RunInput {
                task_id: task_id.clone(),
                employee_id: "jean".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_QUEUED,
            json!({ "assign_to": "jean", "solo": false }),
        )
        .expect("q");

        let resumed = prepare_startup_recovery(&mut ledger, false).expect("recover");
        assert!(resumed.is_empty());
        let updated = ledger.get_run(&run.id).expect("get").expect("exists");
        assert_eq!(updated.state, "blocked");
    }

    #[test]
    fn preflight_stops_non_git_folder_and_missing_worker_settings_before_council() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut ledger = Ledger::open(dir.path().join("preflight.sqlite3")).expect("ledger");
        let non_git = dir.path().join("plain-folder");
        std::fs::create_dir_all(&non_git).expect("mkdir");
        ledger
            .init_project(ProjectInput {
                project_id: Some("plain".to_string()),
                name: "Plain Folder".to_string(),
                repository_root: non_git.to_string_lossy().to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "non git".to_string(),
                objective: "obj".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("init");
        let task = ledger
            .create_task(TaskInput {
                project_id: "plain".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "check".to_string(),
                description: "check".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");

        let reason = check_task_preflight(&ledger, &task.id, Some("jean"))
            .expect("preflight")
            .expect("should stop non-git");
        assert!(reason.contains("Git 저장소가 아니어서"));

        // Now create a git repo without v2/Cargo.toml and without project_worker_settings.
        let git_repo = dir.path().join("py-app");
        std::fs::create_dir_all(&git_repo).expect("mkdir");
        let run_git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(&git_repo)
                .args(args)
                .status()
                .expect("git");
            assert!(status.success(), "git {args:?} failed");
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        std::fs::write(git_repo.join("app.py"), "print('hi')\n").expect("write");
        run_git(&["add", "app.py"]);
        run_git(&["commit", "-m", "init"]);

        ledger
            .init_project(ProjectInput {
                project_id: Some("pyapp".to_string()),
                name: "Python App".to_string(),
                repository_root: git_repo.to_string_lossy().to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "python".to_string(),
                objective: "obj".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("init py");
        let task2 = ledger
            .create_task(TaskInput {
                project_id: "pyapp".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "fix".to_string(),
                description: "fix".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task2");
        let reason2 = check_task_preflight(&ledger, &task2.id, Some("jean"))
            .expect("preflight")
            .expect("should stop missing settings");
        assert!(reason2.contains("검증 명령이 아직 등록되지 않았습니다"));
    }

    #[test]
    fn plan_only_consult_job_runs_council_and_completes_without_worker() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new(FixtureMode::Agree);
        let stages = RefCell::new(Vec::new());
        let consult_job = AutopilotJob {
            task_id: task_id.clone(),
            assign_to: Some("elvin".to_string()),
            solo: false,
            plan_only: true,
        };
        let last = run_job(
            &mut ledger,
            &consult_job,
            &steps,
            &Unlimited,
            &|stage, emp| {
                stages
                    .borrow_mut()
                    .push((stage.to_string(), emp.map(str::to_string)));
            },
        )
        .expect("consult job");
        assert_eq!(last, EVENT_FINISHED);
        assert!(
            steps.worked.borrow().is_empty(),
            "consult must not run a worker"
        );
        assert_eq!(
            *stages.borrow(),
            vec![("council".to_string(), Some("elvin".to_string()))]
        );
        let task = ledger.get_task(&task_id).expect("get").expect("task");
        assert_eq!(task.state, "completed");
        let detail = last_detail(&ledger, &task_id);
        assert_eq!(detail["employee_id"], "elvin");
        assert_eq!(detail["final_state"], "consult_completed");
        assert_eq!(detail["plan_only"], true);
    }

    #[test]
    fn elvin_fast_track_classifier_splits_simple_tasks_from_high_risk_council_tasks() {
        assert!(should_fast_track_elvin_solo(
            "버튼 문구 수정",
            "로그인 버튼 글자를 시작하기로 바꿔 줘"
        ));
        assert!(should_fast_track_elvin_solo(
            "목록 검색 필터 추가",
            "날짜 범위 필터를 추가하고 테스트를 통과시켜 줘"
        ));
        assert!(!should_fast_track_elvin_solo(
            "결제 정산 로직 수정",
            "결제 실패 시 환불 처리 보강"
        ));
        assert!(!should_fast_track_elvin_solo(
            "DB 스키마 마이그레이션",
            "새 테이블 추가 및 기존 컬럼 이전"
        ));
        assert!(!should_fast_track_elvin_solo(
            "긴 복합 기능 요청",
            &"요구사항 ".repeat(150)
        ));
    }

    #[test]
    fn parse_parallel_limit_supports_unlimited_and_bounded_values() {
        assert_eq!(parse_parallel_limit(Some("unlimited".to_string()), 5), 0);
        assert_eq!(parse_parallel_limit(Some("0".to_string()), 5), 0);
        assert_eq!(parse_parallel_limit(Some("none".to_string()), 5), 0);
        assert_eq!(parse_parallel_limit(Some("5".to_string()), 5), 5);
        assert_eq!(parse_parallel_limit(None, 5), 5);
    }

    struct BriefingSteps {
        inner: FakeSteps,
        briefing: Result<Option<String>, String>,
        briefing_calls: RefCell<usize>,
        council_calls: RefCell<usize>,
    }

    impl AutopilotSteps for BriefingSteps {
        fn solo_briefing(
            &self,
            _ledger: &mut Ledger,
            _task_id: &str,
        ) -> CoreResult<Option<String>> {
            *self.briefing_calls.borrow_mut() += 1;
            match &self.briefing {
                Ok(v) => Ok(v.clone()),
                Err(msg) => Err(CoreError::InvalidState(msg.clone())),
            }
        }

        fn council(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<CouncilStep> {
            *self.council_calls.borrow_mut() += 1;
            self.inner.council(ledger, task_id)
        }

        fn work(
            &self,
            ledger: &mut Ledger,
            task_id: &str,
            employee: &EmployeeRecord,
            assignment: Option<&ProjectAssignmentRecord>,
        ) -> CoreResult<WorkStep> {
            self.inner.work(ledger, task_id, employee, assignment)
        }

        fn merge(&self, ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
            self.inner.merge(ledger, run_id)
        }
    }

    #[test]
    fn fast_track_with_solo_briefing_records_elvin_work_order_and_dispatches_worker() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = BriefingSteps {
            inner: FakeSteps::new(FixtureMode::Unresolved),
            briefing: Ok(Some(
                "1. 핵심 목표: 로그인 버튼 오류 수정\n2. 확인한 파일: src/auth.rs".to_string(),
            )),
            briefing_calls: RefCell::new(0),
            council_calls: RefCell::new(0),
        };
        let stages = RefCell::new(Vec::<(String, Option<String>)>::new());
        let job = AutopilotJob {
            task_id: task_id.clone(),
            assign_to: None,
            solo: false,
            plan_only: false,
        };
        let last = run_job_with_elvin_flags(
            &mut ledger,
            &job,
            &steps,
            &Unlimited,
            &|stage, emp| {
                stages
                    .borrow_mut()
                    .push((stage.to_string(), emp.map(str::to_string)));
            },
            true,
            true,
        )
        .expect("fast-track briefing job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(*steps.briefing_calls.borrow(), 1);
        assert_eq!(*steps.council_calls.borrow(), 0);
        assert_eq!(
            stages.borrow().first().cloned(),
            Some(("council".to_string(), Some("elvin".to_string())))
        );
        assert_eq!(
            *steps.inner.worked.borrow(),
            vec![("jean".to_string(), "claude-cli".to_string())]
        );
        let session = ledger
            .get_latest_council_session_for_task(&task_id)
            .expect("session")
            .expect("some session");
        assert_eq!(session.mode, "elvin_solo");
        let fin: Value =
            serde_json::from_str(session.final_decision_json.as_deref().unwrap_or("{}"))
                .expect("json");
        assert_eq!(fin["briefing_mode"], "elvin_solo_briefing");
        assert!(fin["briefing"]
            .as_str()
            .unwrap_or("")
            .contains("src/auth.rs"));
    }

    #[test]
    fn fast_track_high_risk_task_still_runs_full_council_instead_of_solo_briefing() {
        let (_dir, mut ledger, _task_id) = setup();
        assign(&mut ledger, "jean", None);
        let risky = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "결제 정산 로직 수정".to_string(),
                description: "결제 실패 시 환불 처리 보강".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("risky task");
        let steps = BriefingSteps {
            inner: FakeSteps::new(FixtureMode::Agree),
            briefing: Ok(Some("should not run".to_string())),
            briefing_calls: RefCell::new(0),
            council_calls: RefCell::new(0),
        };
        let job = AutopilotJob {
            task_id: risky.id.clone(),
            assign_to: None,
            solo: false,
            plan_only: false,
        };
        let last = run_job_with_elvin_flags(
            &mut ledger,
            &job,
            &steps,
            &Unlimited,
            &|_, _| {},
            true,
            true,
        )
        .expect("risky job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(*steps.briefing_calls.borrow(), 0);
        assert_eq!(*steps.council_calls.borrow(), 1);
    }

    #[test]
    fn solo_briefing_error_stops_cleanly_at_council_stage() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = BriefingSteps {
            inner: FakeSteps::new(FixtureMode::Agree),
            briefing: Err("gemini timeout".to_string()),
            briefing_calls: RefCell::new(0),
            council_calls: RefCell::new(0),
        };
        let job = AutopilotJob {
            task_id: task_id.clone(),
            assign_to: None,
            solo: false,
            plan_only: false,
        };
        let last = run_job_with_elvin_flags(
            &mut ledger,
            &job,
            &steps,
            &Unlimited,
            &|_, _| {},
            true,
            true,
        )
        .expect("stopped job");
        assert_eq!(last, EVENT_STOPPED);
        assert_eq!(*steps.briefing_calls.borrow(), 1);
        assert!(steps.inner.worked.borrow().is_empty());
        let detail = last_detail(&ledger, &task_id);
        assert_eq!(detail["stage"], "council");
        assert!(detail["reason"]
            .as_str()
            .unwrap_or("")
            .contains("gemini timeout"));
    }

    struct RerouteFakeSteps {
        worked_by: RefCell<Vec<(String, String)>>,
    }

    impl AutopilotSteps for RerouteFakeSteps {
        fn council(&self, ledger: &mut Ledger, task_id: &str) -> CoreResult<CouncilStep> {
            let s = ledger.run_council(task_id, FixtureMode::Agree)?;
            Ok(CouncilStep {
                session_id: Some(s.id),
                decision: "proceed".to_string(),
                proceed: true,
                reason: None,
            })
        }

        fn work(
            &self,
            ledger: &mut Ledger,
            task_id: &str,
            employee: &EmployeeRecord,
            _assignment: Option<&ProjectAssignmentRecord>,
        ) -> CoreResult<WorkStep> {
            let task = ledger.get_task(task_id)?.expect("task");
            self.worked_by
                .borrow_mut()
                .push((task.project_id.clone(), employee.id.clone()));
            if task.project_id == "proj" {
                let run = ledger.create_run(RunInput {
                    task_id: task_id.to_string(),
                    employee_id: employee.id.clone(),
                    parent_run_id: None,
                    provider_override: None,
                    model_override: None,
                    reasoning_override: None,
                })?;
                let memo = "provider=gemini-cli model=gemini-4-neon identity=unobserved latency_ms=175587 summary=### 쉬운 비유로 먼저 이해하기\n수정 대상 저장소인 naver-kit이 현재 작업실에 없어 착수 못 했습니다. naver-kit으로 지정해 다시 열어 주세요.";
                ledger.record_worker_summary(task_id, &run.id, memo)?;
                let _ = ledger.fail_or_block_run(
                    &run.id,
                    "failed",
                    "worker produced no file changes inside worktree (직원 메모/질문: 수정 대상 저장소인 naver-kit이 현재 작업실에 없어 착수 못 했습니다.)",
                )?;
                Ok(WorkStep {
                    run_id: run.id,
                    final_state: "failed".to_string(),
                    failure_reason: Some(
                        "worker produced no file changes inside worktree (직원 메모/질문: 수정 대상 저장소인 naver-kit이 현재 작업실에 없어 착수 못 했습니다.)"
                            .to_string(),
                    ),
                    preserved_commit: None,
                })
            } else {
                let run = ledger.create_run(RunInput {
                    task_id: task_id.to_string(),
                    employee_id: employee.id.clone(),
                    parent_run_id: None,
                    provider_override: None,
                    model_override: None,
                    reasoning_override: None,
                })?;
                Ok(WorkStep {
                    run_id: run.id,
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: Some("abc1234".to_string()),
                })
            }
        }

        fn merge(&self, _ledger: &mut Ledger, _run_id: &str) -> CoreResult<MergeStep> {
            Ok(MergeStep {
                merge_commit: "merged-naver-kit-commit".to_string(),
            })
        }
    }

    #[test]
    fn worker_no_changes_due_to_other_repo_autonomously_reroutes_to_target_project_employee_without_ceo_stop(
    ) {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        ledger
            .init_project(ProjectInput {
                project_id: Some("naver-kit".to_string()),
                name: "네이버키트".to_string(),
                repository_root: "C:/workspace/naver-kit".to_string(),
                base_branch: "main".to_string(),
                development_branch: "v2/naver-kit".to_string(),
                summary: "해비실·네이버 Rust 통합 워크스페이스".to_string(),
                objective: "Rust 패킷 엔진 안정화".to_string(),
                scope: vec!["packet".to_string()],
                prohibited_scope: Vec::new(),
                constraints: Vec::new(),
                acceptance: vec!["cargo test 통과".to_string()],
            })
            .expect("init naver-kit");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "armin".to_string(),
                display_name: "아르민 알레르토".to_string(),
                default_provider: "gemini-cli".to_string(),
                default_model_id: "gemini-4-neon".to_string(),
                default_reasoning_effort: "high".to_string(),
                capabilities: vec!["rust".to_string()],
                availability: "available".to_string(),
            })
            .expect("seed armin");
        ledger
            .create_project_assignment(ProjectAssignmentInput {
                project_id: "naver-kit".to_string(),
                task_id: None,
                employee_id: "armin".to_string(),
                reviewer: "elvin".to_string(),
                scope: vec!["**".to_string()],
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("assign armin");

        let steps = RerouteFakeSteps {
            worked_by: RefCell::new(Vec::new()),
        };
        let job = AutopilotJob {
            task_id: task_id.clone(),
            assign_to: None,
            solo: false,
            plan_only: false,
        };
        let last = run_job_with_elvin_flags(
            &mut ledger,
            &job,
            &steps,
            &Unlimited,
            &|_, _| {},
            false,
            false,
        )
        .expect("rerouted job");
        assert_eq!(last, EVENT_FINISHED);

        let detail = last_detail(&ledger, &task_id);
        assert_eq!(detail["final_state"], "rerouted");
        assert_eq!(detail["rerouted_to_project_id"], "naver-kit");
        assert_eq!(detail["rerouted_to_employee_id"], "armin");
        let new_task_id = detail["rerouted_to_task_id"]
            .as_str()
            .expect("rerouted_to_task_id")
            .to_string();

        // Source task is auto-acked so it never surfaces as a false blocker for the CEO.
        let acked = ledger.list_acked_task_ids().expect("acked");
        assert!(acked.contains(&task_id));

        // New task on naver-kit carries the original instruction plus the first worker's memo,
        // and executes under naver-kit's assigned employee (armin).
        let handed_task = ledger
            .get_task(&new_task_id)
            .expect("get handed")
            .expect("handed exists");
        assert_eq!(handed_task.project_id, "naver-kit");
        assert!(handed_task.description.contains(AUTO_REROUTE_TAG_PREFIX));
        assert!(handed_task
            .description
            .contains("수정 대상 저장소인 naver-kit"));

        let second_job = AutopilotJob {
            task_id: new_task_id.clone(),
            assign_to: None,
            solo: false,
            plan_only: false,
        };
        let second_last = run_job_with_elvin_flags(
            &mut ledger,
            &second_job,
            &steps,
            &Unlimited,
            &|_, _| {},
            false,
            false,
        )
        .expect("second job");
        assert_eq!(second_last, EVENT_FINISHED);
        let second_detail = last_detail(&ledger, &new_task_id);
        assert_eq!(second_detail["employee_id"], "armin");
        assert_eq!(second_detail["merge"]["status"], "merged");
        assert_eq!(
            *steps.worked_by.borrow(),
            vec![
                ("proj".to_string(), "jean".to_string()),
                ("naver-kit".to_string(), "armin".to_string()),
            ]
        );
    }

    #[test]
    fn autonomous_cross_project_reroute_caps_at_one_hop_never_infinite_loops() {
        let (_dir, mut ledger, _unused_task_id) = setup();
        assign(&mut ledger, "jean", None);
        ledger
            .init_project(ProjectInput {
                project_id: Some("naver-kit".to_string()),
                name: "네이버키트".to_string(),
                repository_root: "C:/workspace/naver-kit".to_string(),
                base_branch: "main".to_string(),
                development_branch: "v2/naver-kit".to_string(),
                summary: "Rust".to_string(),
                objective: "Rust".to_string(),
                scope: vec!["packet".to_string()],
                prohibited_scope: Vec::new(),
                constraints: Vec::new(),
                acceptance: vec!["pass".to_string()],
            })
            .expect("init naver-kit");
        assign_project(&mut ledger, "naver-kit", "sasha");

        // A task that already carries AUTO_REROUTE_TAG_PREFIX must NOT reroute a second time.
        let already_rerouted = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "Already handed off once".to_string(),
                description: format!("{AUTO_REROUTE_TAG_PREFIX} prior hop]\n\nFix naver-kit bug"),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("create already rerouted");
        let steps = RerouteFakeSteps {
            worked_by: RefCell::new(Vec::new()),
        };
        let job = AutopilotJob {
            task_id: already_rerouted.id.clone(),
            assign_to: None,
            solo: false,
            plan_only: false,
        };
        let last = run_job_with_elvin_flags(
            &mut ledger,
            &job,
            &steps,
            &Unlimited,
            &|_, _| {},
            false,
            false,
        )
        .expect("capped job");
        assert_eq!(last, EVENT_FINISHED);
        let detail = last_detail(&ledger, &already_rerouted.id);
        assert_eq!(detail["final_state"], "failed");
        assert!(
            ledger
                .list_tasks_for_project("naver-kit")
                .expect("list naver-kit tasks")
                .is_empty(),
            "second hop must not create another task"
        );
    }

    fn assign_project(ledger: &mut Ledger, project_id: &str, employee: &str) {
        ledger
            .create_project_assignment(ProjectAssignmentInput {
                project_id: project_id.to_string(),
                task_id: None,
                employee_id: employee.to_string(),
                reviewer: "levi".to_string(),
                scope: Vec::new(),
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("assignment");
    }
}
