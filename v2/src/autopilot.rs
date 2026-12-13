//! Autopilot: the chain that runs by itself after the CEO hands Elvin a task (D-032).
//!
//! Default flow since the single-orchestrator switch (D-043..D-046): received task -> tier
//! classifier (`classify_council_tier`) -> Elvin approves alone and hands the task to the
//! project's assigned employee -> that employee's coding worker runs in an isolated worktree ->
//! the core's verification gate, test-weakening scan, diff guardrails and a cross-family
//! independent review -> automatic merge into the base branch.
//!
//! No model meeting runs before coding by default. The live three-person council (Elvin and
//! Levi independently, Hange only when they disagree, Elvin's final decision) opens only when
//! the CEO tags the task `[회의]`, and the MoA advisory only on `[자문]`. The earlier automatic
//! triggers (risk keywords, 180+ characters) stay behind `V2_AUTO_PRE_COUNCIL`,
//! `V2_AUTO_MOA_180` and `V2_MOA_ADVISORY` as the way back to the old behaviour.
//!
//! The worker only starts on a task left `ready`, and its result is verified and kept on a
//! work branch. A verified Run then merges by itself under the standing approval
//! (`V2_AUTO_MERGE`, D-034). It is held for the CEO (`merge.status = "needs_ceo"`) when the
//! merge conflicts or the post-merge gate fails, when the independent review did not pass,
//! when tests or checks were weakened (D-031), or when the diff guardrails find one of the
//! traces selected by `V2_AUTO_MERGE_HOLD_MODE` (default `critical_only`, D-046).
//!
//! The code defaults are five tasks at once and three per employee (`V2_AUTOPILOT_PARALLEL`,
//! `V2_AUTOPILOT_PER_EMPLOYEE`); `ops/load-v2-env.ps1` runs production with no global cap and
//! five per employee. When the council does run, Elvin and Levi never see each other's
//! opinion: it gives both the same frozen packet and compares the answers afterwards. Every
//! council call and every worker is its own CLI process that does one thing, and every worker
//! gets its own git worktree, which is removed when the Run ends (the verified commit stays on
//! its work branch until the merge). Each stage is written to
//! the task's event stream (`autopilot_*`) so the UI and people can see where a task is and why
//! it stopped. On the next start, unfinished jobs left mid-flight when the server stopped
//! are automatically resumed (up to `MAX_AUTO_RESUME_ATTEMPTS` = 2 times) unless disabled via
//! `V2_AUTOPILOT_AUTO_RESUME=off`.

use crate::core::{
    append_event, hash_text, ElvinSuggestedReply, EmployeeRecord, Ledger, ProjectRecord, RunRecord,
    TaskElvinSuggestionsRecord, TaskInput, TaskRecord,
};
use crate::errors::{CoreError, CoreResult};
use crate::isolation::ProjectAssignmentRecord;
use crate::providers::cli_agents::{
    ALLOW_EXTERNAL_TOOLS_METADATA_KEY, READ_ONLY_REPO_DIR_METADATA_KEY,
};
use crate::providers::{
    redact_secrets_preserving_newlines, resolve_provider_with_effort, strip_leaked_tool_markup,
    ExecutionMode, ModelRequest, ModelResponseStatus,
};
use crate::worker::{
    detect_global_project_worker_settings, execute_single_worker_run, ProviderWorkerExecutor,
    WorkerRunReport, WorkerRunRequest,
};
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
pub const EVENT_SELF_REPAIR: &str = "autopilot_self_repair_started";
pub const EVENT_MODEL_FALLBACK: &str = "autopilot_model_fallback_started";
pub const EVENT_ASIDE_QUEUED: &str = "autopilot_aside_queued";
pub const EVENT_CONFLICT_REBASE: &str = "autopilot_conflict_rebase_started";
pub const EVENT_REROUTED: &str = "autopilot_rerouted";
pub const EVENT_BLUEPRINT_READY: &str = "autopilot_blueprint_ready";
pub const EVENT_BLUEPRINT_NO_BLUEPRINT: &str = "autopilot_blueprint_no_blueprint";
pub const EVENT_BLUEPRINT_MISMATCH: &str = "autopilot_blueprint_mismatch";
pub const EVENT_MASTER_DISPATCHED: &str = "autopilot_master_dispatched";
pub const EVENT_MASTER_PROGRESS: &str = "autopilot_master_progress";
pub const EVENT_MASTER_AGGREGATING: &str = "autopilot_master_aggregating";
pub const EVENT_MASTER_RETRYING: &str = "autopilot_master_retrying";
pub const EVENT_FINISHED: &str = "autopilot_finished";
pub const EVENT_STOPPED: &str = "autopilot_stopped";

/// Pre-coding stage names, shown on the screen (`CurrentJob.stage`) and recorded as the `stage`
/// of a stop event.
pub const STAGE_PREPARE: &str = "prepare";
pub const STAGE_CONSULT: &str = "consult";
/// Written into every stop event so the screen can tell stops recorded after the stage split.
pub const STOP_STAGE_SCHEMA: u32 = 2;

const AUTO_REROUTE_TAG_PREFIX: &str = "[타 프로젝트 자율 인계 #1:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutopilotJob {
    pub task_id: String,
    /// The CEO named an employee directly. `None` means Elvin hands it to the project's
    /// assigned employee.
    pub assign_to: Option<String>,
    /// Skip Levi/Hange council and record a direct Elvin solo approval before executing work.
    pub solo: bool,
    /// Consult / plan / checklist mode: Elvin alone inspects the repository read-only
    /// (`AutopilotSteps::consult`) and reports the plan/answer directly to the CEO without
    /// dispatching a coding worker or editing files. The live Council (Elvin + Levi + Hange)
    /// answers instead only when the task carries a manual `[회의]` tag.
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
    /// FIFO sequential queue for tasks operating the live Aside Browser session.
    pub aside_queue: AsideQueueStatus,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CurrentJob {
    pub task_id: String,
    /// Pre-coding: `prepare` (taken off the queue: pre-flight, approval record, blueprint),
    /// `consult` (Elvin answers a question/plan alone), `advisory` (`[자문]` MoA advisory),
    /// `briefing` (Elvin's solo work order) or `council` (the 3-way Council, `[회의]` only).
    /// Then `waiting` (for a free slot of the employee), `work`, `merge`, `conflict_rebase`,
    /// or `aside_waiting`. The same pre-coding names are used as the `stage` of a stop event.
    pub stage: String,
    pub employee_id: Option<String>,
}

impl CurrentJob {
    /// The entry of a job the runner has just taken: it starts at `prepare`, never at `council`
    /// (a council is reported only when one really sits).
    fn taken_by_runner(task_id: &str, employee_id: Option<String>) -> Self {
        Self {
            task_id: task_id.to_string(),
            stage: STAGE_PREPARE.to_string(),
            employee_id,
        }
    }
}

/// Actionable diagnosis from a failed attempt (either core verification failure or cross-model
/// independent review failure) used to drive the next automated Worker self-repair attempt.
/// How many attempts follow is set by `RepairBudgets` (default: 3 for gate failures, 1 for
/// review rejections).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerRepairFeedback {
    /// `"verification_failed"` or `"independent_review_failed"`.
    pub trigger: String,
    pub summary: String,
    pub repair_instruction: String,
}

/// Outcome of the worker step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkStep {
    pub run_id: String,
    pub final_state: String,
    pub failure_reason: Option<String>,
    pub preserved_commit: Option<String>,
    pub repair_feedback: Option<WorkerRepairFeedback>,
}

/// Actor recorded on merges the autopilot makes under the CEO's standing approval (D-034).
pub const AUTO_MERGE_ACTOR: &str = "ceo-standing-approval";

/// Outcome of Stage 4 Path B read-only blueprint generation or `[[V2_BLUEPRINT_MISMATCH]]` revision.
#[derive(Debug, Clone)]
pub enum BlueprintStepOutcome {
    /// Step runner does not implement blueprint generation (default for legacy `FakeSteps` mocks).
    NotConfigured,
    /// Structured blueprint draft generated within the 30-45s read-only budget.
    Generated(crate::blueprint::TaskBlueprintDraft),
    /// Timed out or failed; caller records `"도면 없음"` (`no_blueprint`), forces cross-family review,
    /// and proceeds immediately with the CEO's raw text.
    Failed(String),
}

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
    fn consult(&self, _ledger: &mut Ledger, _task_id: &str) -> CoreResult<Option<String>> {
        Ok(None)
    }
    /// Stage 4 Path B (`D-046`): generates a read-only binding/advisory blueprint within a
    /// 30-45s upper bound when a coding task was registered without a Path A blueprint.
    fn generate_blueprint(
        &self,
        _ledger: &mut Ledger,
        _task_id: &str,
        _timeout_seconds: u64,
    ) -> CoreResult<BlueprintStepOutcome> {
        Ok(BlueprintStepOutcome::NotConfigured)
    }
    /// Stage 4 (`D-046`): revises a blueprint after a Worker returns `[[V2_BLUEPRINT_MISMATCH]]`
    /// with zero file edits (zero penalty against Worker failure/repair budgets).
    fn revise_blueprint_on_mismatch(
        &self,
        _ledger: &mut Ledger,
        _task_id: &str,
        _worker_mismatch_note: &str,
        _timeout_seconds: u64,
    ) -> CoreResult<BlueprintStepOutcome> {
        Ok(BlueprintStepOutcome::NotConfigured)
    }
    fn work(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        employee: &EmployeeRecord,
        assignment: Option<&ProjectAssignmentRecord>,
    ) -> CoreResult<WorkStep>;
    /// Runs an automated self-repair attempt on the same task when a previous attempt failed
    /// automated verification or failed cross-model independent review (with zero test weakenings).
    fn repair_work(
        &self,
        _ledger: &mut Ledger,
        _task_id: &str,
        _employee: &EmployeeRecord,
        _assignment: Option<&ProjectAssignmentRecord>,
        _previous_run_id: &str,
        _repair_instruction: &str,
    ) -> CoreResult<Option<WorkStep>> {
        Ok(None)
    }
    /// Returns `true` when this step runner supports 1-shot cross-provider model fallback.
    fn supports_cross_provider_fallback(&self) -> bool {
        false
    }
    /// Runs at most 1 cross-provider fallback attempt on a different AI provider family when
    /// the primary provider failed/blocked or exhausted its self-repair retries.
    #[allow(clippy::too_many_arguments)]
    fn fallback_work(
        &self,
        _ledger: &mut Ledger,
        _task_id: &str,
        _employee: &EmployeeRecord,
        _assignment: Option<&ProjectAssignmentRecord>,
        _previous_run_id: &str,
        _fallback_provider: &str,
        _fallback_model: &str,
        _fallback_effort: &str,
        _fallback_instruction: &str,
    ) -> CoreResult<Option<WorkStep>> {
        Ok(None)
    }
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

/// Effective auto-merge state: respects the CEO's live SQLite runtime toggle (`auto_merge`),
/// falling back to `V2_AUTO_MERGE` when no runtime toggle has been saved yet.
pub fn effective_auto_merge(ledger: &Ledger) -> bool {
    if let Ok(Some(val)) = ledger.get_runtime_setting("auto_merge") {
        return switch_is_on(&val);
    }
    auto_merge_from_env()
}

/// Persists the CEO's live auto-merge toggle (`on`/`off`) in SQLite.
pub fn set_auto_merge_setting(ledger: &mut Ledger, enabled: bool) -> CoreResult<bool> {
    ledger.set_runtime_setting("auto_merge", if enabled { "on" } else { "off" })?;
    Ok(enabled)
}

/// Whether mandatory cross-model review & check-weakening merge holds are enforced:
/// on by default unless `V2_STRICT_REVIEW_GATE` is 0/false/off/no.
pub fn strict_review_gate_from_env() -> bool {
    std::env::var("V2_STRICT_REVIEW_GATE")
        .map(|v| switch_is_on(&v))
        .unwrap_or(true)
}

/// Effective strict review gate state: respects the CEO's live SQLite runtime toggle
/// (`strict_review_gate`), falling back to `V2_STRICT_REVIEW_GATE`.
/// When off ("빠른 실행"), workers still run the project's build/test verification gate and git
/// conflict checks, but skip blocking cross-model review loops and check-weakening holds.
pub fn effective_strict_review_gate(ledger: &Ledger) -> bool {
    if let Ok(Some(val)) = ledger.get_runtime_setting("strict_review_gate") {
        return switch_is_on(&val);
    }
    strict_review_gate_from_env()
}

/// Persists the CEO's live strict review gate toggle (`on`/`off`) in SQLite.
pub fn set_strict_review_gate_setting(ledger: &mut Ledger, enabled: bool) -> CoreResult<bool> {
    ledger.set_runtime_setting("strict_review_gate", if enabled { "on" } else { "off" })?;
    Ok(enabled)
}

/// Maximum automated conflict-rebase attempts per task (default 2, clamped 0..=4; 0 disables).
pub fn conflict_rebase_max_attempts_from_env() -> usize {
    std::env::var("V2_CONFLICT_REBASE_MAX_ATTEMPTS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map(|n| n.min(4))
        .unwrap_or(2)
}

/// Enables lightweight background Elvin contextual recommendation chips (`ceo_request_ko` +
/// 3 tailored `suggested_replies`) after worker tasks finish or stop. On by default unless
/// `V2_ELVIN_NEXT_CHIPS=off`.
pub fn elvin_next_chips_enabled_from_env() -> bool {
    match std::env::var("V2_ELVIN_NEXT_CHIPS") {
        Ok(v) => switch_is_on(&v),
        Err(_) => true,
    }
}

fn in_flight_elvin_suggestions() -> &'static Mutex<HashSet<String>> {
    static IN_FLIGHT: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn is_elvin_suggestions_in_flight(task_id: &str) -> bool {
    let set = in_flight_elvin_suggestions()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    set.contains(task_id)
}

struct ElvinSuggestionFlightGuard(String);

impl Drop for ElvinSuggestionFlightGuard {
    fn drop(&mut self) {
        let mut set = in_flight_elvin_suggestions()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        set.remove(&self.0);
    }
}

fn try_acquire_elvin_suggestion_flight(task_id: &str) -> Option<ElvinSuggestionFlightGuard> {
    let mut set = in_flight_elvin_suggestions()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if set.insert(task_id.to_string()) {
        Some(ElvinSuggestionFlightGuard(task_id.to_string()))
    } else {
        None
    }
}

/// Computes a stable fingerprint of the task's latest terminal state so cached Elvin suggestions
/// stay valid across re-opens and automatically refresh after a retry, rebase, or merge.
pub fn compute_task_suggestion_fingerprint(ledger: &Ledger, task_id: &str) -> String {
    let runs = ledger.list_runs_for_task(task_id).unwrap_or_default();
    let latest_run = runs.last();
    let run_sig = latest_run
        .map(|r| {
            let mq_sig = ledger
                .get_merge_queue_by_run(&r.id)
                .ok()
                .flatten()
                .map(|m| format!("{}:{}", m.status, m.merge_commit.unwrap_or_default()))
                .unwrap_or_default();
            format!("{}|{}|{}|{}", r.id, r.state, r.created_at, mq_sig)
        })
        .unwrap_or_default();
    let ev_sig = ledger
        .latest_autopilot_event_for_task(task_id)
        .ok()
        .flatten()
        .map(|(eid, et, _)| format!("{eid}|{et}"))
        .unwrap_or_default();
    hash_text(&format!("elvin-chips|{task_id}|{run_sig}|{ev_sig}"))
}

/// Parses Elvin's compact JSON response into `(ceo_request_ko, suggested_replies)` (bounded to
/// at most 3 deduplicated items with secrets redacted).
pub fn parse_elvin_task_suggestions_json(raw: &str) -> Option<(String, Vec<ElvinSuggestedReply>)> {
    let cleaned = strip_leaked_tool_markup(raw.trim());
    if cleaned.trim().is_empty() || crate::routing::is_policy_refusal_text(&cleaned) {
        return None;
    }
    let start = cleaned.find('{')?;
    let end = cleaned.rfind('}')?;
    if end <= start {
        return None;
    }
    let parsed: Value = serde_json::from_str(&cleaned[start..=end]).ok()?;
    let ceo_request_raw = parsed
        .get("ceo_request_ko")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let ceo_request_ko: String = redact_secrets_preserving_newlines(ceo_request_raw)
        .replace('\n', " ")
        .trim()
        .chars()
        .take(260)
        .collect();

    let mut replies = Vec::new();
    let mut seen_labels = HashSet::new();
    if let Some(arr) = parsed.get("suggested_replies").and_then(Value::as_array) {
        for item in arr {
            if replies.len() >= 3 {
                break;
            }
            let Some(obj) = item.as_object() else {
                continue;
            };
            let label_raw = obj
                .get("label")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let text_raw = obj
                .get("text")
                .or_else(|| obj.get("prompt"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if label_raw.is_empty() || text_raw.is_empty() {
                continue;
            }
            let label: String = redact_secrets_preserving_newlines(label_raw)
                .replace('\n', " ")
                .trim()
                .chars()
                .take(42)
                .collect();
            let text: String = redact_secrets_preserving_newlines(text_raw)
                .trim()
                .chars()
                .take(450)
                .collect();
            if label.is_empty() || text.is_empty() || !seen_labels.insert(label.clone()) {
                continue;
            }
            replies.push(ElvinSuggestedReply { label, text });
        }
    }
    if replies.is_empty() {
        return None;
    }
    Some((ceo_request_ko, replies))
}

fn build_elvin_suggestion_evidence_packet(
    ledger: &Ledger,
    task: &TaskRecord,
    latest_run: Option<&RunRecord>,
    latest_ev: Option<&(String, String, Value)>,
) -> String {
    let project_name = ledger
        .get_project(&task.project_id)
        .ok()
        .flatten()
        .map(|p| p.name)
        .unwrap_or_else(|| task.project_id.clone());
    let mut parts = vec![
        format!("프로젝트: {project_name}"),
        format!("작업 제목: {}", task.title.trim()),
    ];
    let desc_clip: String = redact_secrets_preserving_newlines(task.description.trim())
        .chars()
        .take(700)
        .collect();
    if !desc_clip.is_empty() {
        parts.push(format!("[대표님 원래 요청]\n{desc_clip}"));
    }

    if let Some(run) = latest_run {
        parts.push(format!(
            "[실행 상태] employee={}, run_state={}",
            run.employee_id, run.state
        ));
        if let Ok(receipt) = ledger.build_run_receipt(&run.id) {
            parts.push(format!(
                "[코어 3줄 영수증]\n- {}\n- {}\n- {}",
                receipt.line1_what, receipt.line2_verified, receipt.line3_risk
            ));
        }
        if let Ok(arts) = ledger.list_artifacts_for_run(&run.id) {
            if let Some(last_art) = arts.last() {
                if let Ok(payload) = serde_json::from_str::<Value>(&last_art.fixture_payload_json) {
                    if let Some(files) = payload.get("changed_files").and_then(Value::as_array) {
                        let list: Vec<String> = files
                            .iter()
                            .filter_map(Value::as_str)
                            .take(10)
                            .map(str::to_string)
                            .collect();
                        if !list.is_empty() {
                            parts.push(format!("[변경된 파일] {}", list.join(", ")));
                        }
                    }
                    if let Some(summary) = payload.get("summary").and_then(Value::as_str) {
                        let s: String = redact_secrets_preserving_newlines(summary.trim())
                            .chars()
                            .take(600)
                            .collect();
                        if !s.is_empty() {
                            parts.push(format!("[직원 요약]\n{s}"));
                        }
                    }
                }
            }
        }
        if let Ok(Some(mq)) = ledger.get_merge_queue_by_run(&run.id) {
            parts.push(format!(
                "[합병 대기열] status={}, base_branch={}",
                mq.status, mq.base_branch
            ));
        }
        if let Ok(wk) = ledger.check_weakening_status(&run.id) {
            if wk.approval_blocked || !wk.findings.is_empty() {
                parts.push(format!(
                    "[기존 테스트 변경 감지] {}건 (대표님 확인 필요)",
                    wk.findings.len()
                ));
            }
        }
        if let Some(reason) = ledger.latest_run_failure_reason(&run.id) {
            let r: String = redact_secrets_preserving_newlines(reason.trim())
                .chars()
                .take(500)
                .collect();
            if !r.is_empty() {
                parts.push(format!("[실패·오류 원인]\n{r}"));
            }
        }
    }

    if let Some((_, et, detail)) = latest_ev {
        parts.push(format!("[최신 오토파일럿 이벤트] {et}"));
        if let Some(merge) = detail.get("merge") {
            let ms = merge.get("status").and_then(Value::as_str).unwrap_or("");
            let mk = merge.get("kind").and_then(Value::as_str).unwrap_or("");
            let mr: String = merge
                .get("reason")
                .and_then(Value::as_str)
                .map(|s| {
                    redact_secrets_preserving_newlines(s)
                        .chars()
                        .take(320)
                        .collect()
                })
                .unwrap_or_default();
            if !ms.is_empty() {
                parts.push(format!("[합병 결과] status={ms}, kind={mk}, reason={mr}"));
            }
        }
        if let Some(stage) = detail.get("stage").and_then(Value::as_str) {
            let reason: String = detail
                .get("reason")
                .and_then(Value::as_str)
                .map(|s| {
                    redact_secrets_preserving_newlines(s)
                        .chars()
                        .take(420)
                        .collect()
                })
                .unwrap_or_default();
            parts.push(format!("[멈춤 정보] stage={stage}, reason={reason}"));
        }
    }

    parts.join("\n\n")
}

/// Returns cached Elvin contextual recommendations for a worker task, or invokes Elvin once
/// (fast read-only JSON summary, `reasoning_effort=low`, 60s timeout) and caches the result in
/// SQLite `task_elvin_suggestions`. Never fails a task when the LLM is unavailable.
pub fn generate_or_get_task_elvin_suggestions(
    ledger: &mut Ledger,
    task_id: &str,
    force_refresh: bool,
    allow_live_llm: bool,
) -> CoreResult<Option<TaskElvinSuggestionsRecord>> {
    let Some(task) = ledger.get_task(task_id)? else {
        return Ok(None);
    };
    if task.task_kind == "master" || task.state == "cancelled" {
        return Ok(None);
    }
    let latest_ev = ledger.latest_autopilot_event_for_task(task_id)?;
    if let Some((_, ref et, ref detail)) = latest_ev {
        if et == EVENT_FINISHED
            && matches!(
                detail.get("final_state").and_then(Value::as_str),
                Some(
                    "consult_completed" | "rerouted" | "master_completed" | "master_partial_failed"
                )
            )
        {
            return Ok(None);
        }
        if et == EVENT_STOPPED
            && matches!(
                detail.get("stage").and_then(Value::as_str),
                Some("cancelled" | "restart_resumed" | "superseded_retry")
            )
        {
            return Ok(None);
        }
    }
    let runs = ledger.list_runs_for_task(task_id)?;
    let latest_run = runs.last();
    if let Some(r) = latest_run {
        if matches!(
            r.state.as_str(),
            "queued" | "created" | "running" | "in_progress" | "verifying"
        ) {
            return Ok(None);
        }
    } else if latest_ev.as_ref().map(|(_, et, _)| et.as_str()) != Some(EVENT_STOPPED) {
        return Ok(None);
    }

    let fingerprint = compute_task_suggestion_fingerprint(ledger, task_id);
    if !force_refresh {
        if let Some(cached) = ledger.get_task_elvin_suggestions(task_id)? {
            if cached.fingerprint == fingerprint {
                return Ok(Some(cached));
            }
        }
    }
    if !allow_live_llm {
        return ledger.get_task_elvin_suggestions(task_id);
    }

    let Some(_flight) = try_acquire_elvin_suggestion_flight(task_id) else {
        return ledger.get_task_elvin_suggestions(task_id);
    };

    let Some(elvin) = ledger.get_employee("elvin")? else {
        return Ok(None);
    };
    if elvin.default_provider == "fixture" {
        return Ok(None);
    }
    let Ok(adapter) = resolve_provider_with_effort(
        &elvin.default_provider,
        &elvin.default_model_id,
        Some("low"),
    ) else {
        return Ok(None);
    };

    let system_prompt = "\
당신은 조사병단 V2 지휘소의 총괄 '엘빈 단장'입니다.\n\
직원이 방금 끝내거나 멈춘 작업의 [실제 증거]를 보고, 비개발자 대표님이 바로 클릭해서 다음 지시를 내릴 수 있게 **딱 맞는 한 줄 판단 + 맞춤 추천 멘트 3개**를 JSON으로만 출력하세요.\n\
절대 규칙:\n\
1. 반드시 아래 JSON 객체 하나만 출력하세요(마크다운 설명·머리말·꼬리말 금지):\n\
   {\"ceo_request_ko\":\"지금 상태와 대표님이 결정할 핵심 1~2문장(쉬운 한국어)\",\"suggested_replies\":[{\"label\":\"짧은 버튼명 (추천)\",\"text\":\"엘빈에게 바로 보낼 구체적 지시 문장\"},{\"label\":\"선택 2\",\"text\":\"...\"},{\"label\":\"선택 3\",\"text\":\"...\"}]}\n\
2. **일반 템플릿 금지**: '이 부분만 수정해 줘', '한 번 더 검수해 줘', '다른 대안 2가지 제안', '원인 해결 후 재시도' 같은 뻔하고 막연한 문구를 절대 쓰지 마세요. 반드시 이 작업의 실제 기능·파일명·오류 내용에 맞춘 구체적 선택지 3개를 만드세요.\n\
3. **상태 왜곡 금지**:\n\
   - 작업이 성공·합병 완료되었거나 수동 합병 대기 중(`ready_for_human_merge`, `auto_merge_off`)이면 오류·재시도 멘트를 절대 넣지 말고, 실제 구현된 기능에서 이어갈 다음 단계·실전 테스트·보완 포인트를 제안하세요.\n\
   - 충돌(`conflict`), 미커밋 파일(`uncommitted_changes`), 테스트 변경 감지(`weakening`), 실패/오류(`failed`/`stopped`)라면 그 실제 원인에 정확히 대응하는 해결 지시 3가지를 제안하세요.\n\
4. `label`은 24자 안팎의 짧은 한글 버튼명(1번 추천 항목 끝에 `(추천)` 표시), `text`는 대표님이 엘빈에게 바로 보낼 자연스러운 한글 지시문(40~160자)으로 작성하세요.";

    let user_prompt =
        build_elvin_suggestion_evidence_packet(ledger, &task, latest_run, latest_ev.as_ref());
    let req = ModelRequest {
        provider_id: elvin.default_provider.clone(),
        model_id: elvin.default_model_id.clone(),
        system_prompt: system_prompt.to_string(),
        user_prompt,
        frozen_packet_hash: hash_text(&format!("elvin-next-chips|{task_id}|{fingerprint}")),
        timeout_seconds: 60,
        execution_mode: ExecutionMode::CouncilReview,
        metadata: json!({
            "actor": "elvin",
            "channel": "task_next_suggestions",
            "reasoning_effort": "low",
        }),
    };
    let resp = adapter.complete(&req);
    if resp.status != ModelResponseStatus::Succeeded {
        return ledger.get_task_elvin_suggestions(task_id);
    }
    let Some((ceo_request_ko, suggested_replies)) = parse_elvin_task_suggestions_json(&resp.text)
    else {
        return ledger.get_task_elvin_suggestions(task_id);
    };
    let record = TaskElvinSuggestionsRecord {
        task_id: task_id.to_string(),
        fingerprint,
        ceo_request_ko,
        suggested_replies,
        source_model: format!("{}/{}", elvin.default_provider, elvin.default_model_id),
        created_at: String::new(),
    };
    ledger.upsert_task_elvin_suggestions(&record)?;
    ledger.get_task_elvin_suggestions(task_id)
}

/// Spawns a detached background thread right after a standalone worker task finishes or stops so
/// Elvin's tailored next-step recommendations are ready in SQLite before the CEO opens the card.
pub fn spawn_background_elvin_suggestions(db_path: PathBuf, task_id: String) {
    if cfg!(test) || !elvin_next_chips_enabled_from_env() {
        return;
    }
    if is_elvin_suggestions_in_flight(&task_id) {
        return;
    }
    let short: String = task_id.chars().take(8).collect();
    let _ = std::thread::Builder::new()
        .name(format!("elvin-chips-{short}"))
        .spawn(move || {
            if let Ok(mut ledger) = Ledger::open(&db_path) {
                let _ = generate_or_get_task_elvin_suggestions(&mut ledger, &task_id, false, true);
            }
        });
}

fn conflict_rebase_targets() -> &'static Mutex<HashMap<String, String>> {
    static TARGETS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    TARGETS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register_conflict_rebase_target(task_id: &str, run_id: &str) {
    let mut map = conflict_rebase_targets()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.insert(task_id.to_string(), run_id.to_string());
}

fn take_conflict_rebase_target(task_id: &str) -> Option<String> {
    let mut map = conflict_rebase_targets()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.remove(task_id)
}

/// Builds a concise, grounded worker instruction for rebasing a previously verified branch onto
/// the latest `base_branch` when a merge conflict occurs.
fn build_conflict_rebase_instruction(
    ledger: &Ledger,
    task_id: &str,
    work: &WorkStep,
    merge_reason: &str,
    attempt: usize,
    max_attempts: usize,
) -> String {
    let mut lines = vec![
        format!("[Conflict Auto-Rebase Attempt {attempt}/{max_attempts}]"),
        "이전 검증 통과 브랜치를 최신 기준 브랜치(main)에 자동 합병하려다 충돌(CONFLICT)이 발생했습니다.".to_string(),
        "지금 작업실은 최신 기준 브랜치(main) 위에서 새로 열린 격리 워크트리입니다.".to_string(),
        "반드시 아래 원칙을 지켜 충돌을 해결하고 전체 자동 검증(빌드·테스트)을 통과시켜 주세요:".to_string(),
        "1. 최신 기준 브랜치(main)에 이미 반영된 변경 사항을 절대 지우거나 되돌리지 마세요.".to_string(),
        "2. 이번 작업에서 원래 요구된 기능과 이전 브랜치의 검증된 수정 사항을 빠짐없이 최신 코드 위에 깔끔하게 통합하세요.".to_string(),
        "3. 기존 테스트를 삭제·약화(skip/단언 제거)하지 말고, 전체 테스트·빌드를 통과시키세요.".to_string(),
    ];

    if let Ok(Some(task)) = ledger.get_task(task_id) {
        if let Ok(Some(project)) = ledger.get_project(&task.project_id) {
            let mq = ledger.get_merge_queue_by_run(&work.run_id).ok().flatten();
            let base_branch = mq
                .as_ref()
                .map(|m| m.base_branch.as_str())
                .unwrap_or(project.base_branch.as_str());
            let work_branch = mq.as_ref().map(|m| m.branch_name.as_str()).unwrap_or("");
            if !work_branch.is_empty() || work.preserved_commit.is_some() {
                if let Some(ref sha) = work.preserved_commit {
                    lines.push(format!(
                        "- 참고 커밋(읽기 전용 확인 가능): `git show {}` (브랜치: `{}`)",
                        &sha[..sha.len().min(12)],
                        work_branch
                    ));
                }
                let ctx = crate::merge::inspect_merge_conflict_context(
                    std::path::Path::new(&project.repository_root),
                    base_branch,
                    work_branch,
                    work.preserved_commit.as_deref(),
                );
                if !ctx.conflicting_files.is_empty() {
                    lines.push(format!(
                        "- 충돌 발생 파일: {}",
                        ctx.conflicting_files.join(", ")
                    ));
                }
                if !ctx.recent_base_commits.trim().is_empty() {
                    lines.push(format!(
                        "- 최신 `{base_branch}` 추가 커밋:\n{}",
                        ctx.recent_base_commits.trim()
                    ));
                }
                if !ctx.work_diff_stat.trim().is_empty() {
                    lines.push(format!(
                        "- 이전 검증 작업 변경 요약:\n{}",
                        ctx.work_diff_stat.trim()
                    ));
                }
                if !ctx.work_diff_excerpt.trim().is_empty() {
                    let clip: String = ctx.work_diff_excerpt.chars().take(2_000).collect();
                    lines.push(format!(
                        "- 이전 검증 작업 핵심 diff 발췌:\n```diff\n{clip}\n```"
                    ));
                }
            }
        }
    }

    let safe_reason: String = merge_reason.trim().chars().take(500).collect();
    if !safe_reason.is_empty() {
        lines.push(format!("- 직전 합병 오류 메시지: {safe_reason}"));
    }
    lines.join("\n")
}

/// Queues a 1-click AI conflict-rebase + re-verification + merge pass for an existing task whose
/// merge item is unmerged (`queued` or `approved_for_human_merge`).
pub fn enqueue_conflict_rebase(ledger: &mut Ledger, task_id: &str) -> CoreResult<Value> {
    let task = ledger
        .get_task(task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
    let runs = ledger.list_runs_for_task(task_id)?;
    let target_run = runs
        .iter()
        .rev()
        .find(|r| r.state == "ready_for_human_merge")
        .ok_or_else(|| {
            CoreError::InvalidState(
                "자동 리베이스할 합병 대기 실행(ready_for_human_merge)이 없습니다.".to_string(),
            )
        })?;
    let mq = ledger
        .get_merge_queue_by_run(&target_run.id)?
        .ok_or_else(|| {
            CoreError::InvalidState("합병 대기열에서 해당 실행을 찾지 못했습니다.".to_string())
        })?;
    if !matches!(mq.status.as_str(), "queued" | "approved_for_human_merge") {
        return Err(CoreError::InvalidState(format!(
            "합병 대기 항목이 '{}' 상태라 자동 리베이스할 수 없습니다.",
            mq.status
        )));
    }
    let weakening = ledger.check_weakening_status(&target_run.id)?;
    if weakening.approval_blocked {
        return Err(CoreError::PolicyBlocked(
            "기존 테스트 변경 감지가 해결되지 않아 자동 리베이스할 수 없습니다. 대표님 확인이 필요합니다."
                .to_string(),
        ));
    }
    clear_task_cancelled(task_id);
    if task.state != "ready" {
        let _ = ledger.set_task_state(task_id, "ready");
    }
    let _ = ledger.set_task_acked(task_id, false);
    register_conflict_rebase_target(task_id, &target_run.id);
    let enqueued = enqueue(
        ledger,
        AutopilotJob {
            task_id: task_id.to_string(),
            assign_to: Some(target_run.employee_id.clone()),
            solo: true,
            plan_only: false,
        },
    )?;
    if !enqueued {
        let _ = take_conflict_rebase_target(task_id);
        return Err(CoreError::InvalidState(
            "이 작업은 이미 진행 중이거나 자동 실행기가 꺼져 있습니다.".to_string(),
        ));
    }
    Ok(json!({
        "enqueued": true,
        "task_id": task_id,
        "previous_run_id": target_run.id,
        "employee_id": target_run.employee_id,
        "summary_ko": "충돌 자동 리베이스 · 재검증을 시작했습니다. 테스트 통과 시 바로 합병됩니다."
    }))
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
    } else if reason.contains("post-merge verification gate failed") {
        // D-046: base branch advanced in parallel and combined merge tree failed compile/tests.
        "post_merge_gate_failed"
    } else if reason.contains("independent review did not pass")
        || reason.contains("mandatory cross-family review missing or not passed")
    {
        // D-036 / D-046: only a person can approve after a review that did not pass or is missing.
        "review_failed"
    } else if reason.contains("diff guardrail blocked automatic merge") {
        // Historical D-045 events (before D-047 unified diff guardrails as informational notices).
        "diff_guardrail"
    } else {
        "other"
    }
}

/// Merge holds that are not a plain "press merge": the work has to be redone, fixed, or looked
/// at by a person first. A held child of a master order is labelled as needing attention.
/// `auto_merge_off` only waits for the person's own merge, and `uncommitted_changes` is about
/// the project folder, so they are not counted here.
pub(crate) fn merge_kind_needs_attention(kind: &str) -> bool {
    merge_kind_counts_as_error(kind) || kind == "diff_guardrail"
}

/// Merge holds where the work itself has to be done again or fixed. A master order counts such
/// a child as an error, and "retry the errors" hands it to a worker from scratch.
/// `diff_guardrail` is deliberately not here: that work passed verification and review and only
/// waits for a person to read the flagged change, so it must not be redone by a bulk retry.
pub(crate) fn merge_kind_counts_as_error(kind: &str) -> bool {
    matches!(
        kind,
        "conflict" | "branch_moved" | "review_failed" | "post_merge_gate_failed"
    )
}

/// Real steps: Elvin's single-orchestrator pre-coding calls and the employee's own CLI worker.
pub struct LiveSteps;

/// Verifies everything needed to run a coding task before the Council starts:
/// repository path, git repository, base branch, assigned employee, file-editing model capability,
/// and project verification settings (preventing the v2/Cargo.toml fallback trap).
/// Removes Korean/English exclusion clauses (e.g., `"본선 합병과 원격 백업은 빼고 ..."`,
/// `"main 합병은 하지 말고 ..."`, `"skip main merge, ..."`) while preserving any separate
/// positive git-ops clause in the same prompt (e.g., `"원격 푸시는 빼고 main에 합병해 줘"`).
fn strip_excluded_git_ops_clauses(text: &str) -> String {
    const EN_EXCLUSION_PREFIXES: &[&str] = &[
        "without ",
        "skipping ",
        "skip ",
        "excluding ",
        "except ",
        "don't ",
        "do not ",
        "never ",
        "avoid ",
    ];
    const KO_EXCLUSION_MARKERS: &[&str] = &[
        "빼고",
        "제외하고",
        "제외한",
        "제외해",
        "제외하며",
        "제외합니다",
        "제외됨",
        "에서 제외",
        "은 제외",
        "는 제외",
        "도 제외",
        "합병 제외",
        "병합 제외",
        "푸시 제외",
        "커밋 제외",
        "하지 말고",
        "하지 않고",
        "하지 않",
        "하지 마",
        "하지마",
        "말고",
        "안 하고",
        "안하고",
        "안 해도",
        "안해도",
        "안 해",
        "안해",
        "없이",
        "생략하고",
        "생략해",
        "스킵하고",
        "스킵해",
        "건너뛰고",
        "보류하고",
        "보류해",
        "미루고",
        "나중에 하고",
        "나중에 해",
        "나중에 할",
        "나중에 진행",
        "나중에 처리",
        "나중에 따로",
        "수행하지 않",
        "진행하지 않",
        "실행하지 않",
        "포함하지 않",
        "직접 할게",
        "직접 진행할게",
        "직접 할테니",
        "직접 처리할게",
        "안티그래비티에서",
        "총괄에서",
    ];
    const KO_POSITIVE_CLAUSE_BREAKS: &[&str] = &[
        "한 뒤",
        "한 후",
        "해 주고",
        "해주고",
        "해 준 뒤",
        "해준 뒤",
        "해 줘",
        "해줘",
        "해 주세요",
        "해주세요",
        "하세요",
        "한 다음",
        "하고,",
        "하고 ",
        "해서,",
        "해서 ",
        "하여,",
        "하여 ",
        "끝내고",
        "마무리하고",
        "완료하고",
        "처리하고",
        "진행하고",
    ];

    let mut kept_sentences = Vec::new();
    for raw_sentence in text.split(['\n', '.', '!', '?', ';']) {
        // 1) Strip English prefix-style exclusion clauses up to the next comma or sentence end.
        let mut en_cleaned = String::with_capacity(raw_sentence.len());
        let mut cursor = 0usize;
        while cursor < raw_sentence.len() {
            let tail = &raw_sentence[cursor..];
            let next_match = EN_EXCLUSION_PREFIXES
                .iter()
                .filter_map(|prefix| {
                    let mut search_from = 0usize;
                    while let Some(rel) = tail[search_from..].find(prefix) {
                        let abs_in_tail = search_from + rel;
                        let abs_in_sent = cursor + abs_in_tail;
                        let boundary_ok = abs_in_sent == 0
                            || !raw_sentence.as_bytes()[abs_in_sent - 1].is_ascii_alphanumeric();
                        if boundary_ok {
                            return Some(abs_in_tail);
                        }
                        search_from = abs_in_tail + 1;
                    }
                    None
                })
                .min();
            match next_match {
                Some(rel_start) => {
                    en_cleaned.push_str(&tail[..rel_start]);
                    let after_start = &tail[rel_start..];
                    if let Some(comma_rel) = after_start.find(',') {
                        cursor += rel_start + comma_rel;
                    } else {
                        cursor = raw_sentence.len();
                    }
                }
                None => {
                    en_cleaned.push_str(tail);
                    break;
                }
            }
        }

        // 2) Strip Korean postfix-style exclusion clauses bounded on the left by any preceding
        //    completed positive action clause so positive git ops in the same sentence survive.
        let mut ko_cleaned = String::with_capacity(en_cleaned.len());
        let mut slice = en_cleaned.as_str();
        while !slice.is_empty() {
            let mut best: Option<(usize, usize)> = None;
            for marker in KO_EXCLUSION_MARKERS {
                if let Some(pos) = slice.find(marker) {
                    let candidate = (pos, marker.len());
                    match best {
                        None => best = Some(candidate),
                        Some((best_pos, best_len)) => {
                            if pos < best_pos || (pos == best_pos && marker.len() > best_len) {
                                best = Some(candidate);
                            }
                        }
                    }
                }
            }
            let Some((marker_pos, marker_len)) = best else {
                ko_cleaned.push_str(slice);
                break;
            };
            let prefix = &slice[..marker_pos];
            let clause_start = KO_POSITIVE_CLAUSE_BREAKS
                .iter()
                .filter_map(|brk| prefix.rfind(brk).map(|idx| idx + brk.len()))
                .max()
                .unwrap_or(0);
            ko_cleaned.push_str(&prefix[..clause_start]);
            slice = &slice[marker_pos + marker_len..];
        }

        if !ko_cleaned.trim().is_empty() {
            kept_sentences.push(ko_cleaned);
        }
    }
    kept_sentences.join("\n")
}

/// Detects requests asking an isolated coding worker to commit uncommitted files in the main
/// repository folder or merge/push branches directly into `main`. Workers run inside isolated Git
/// worktrees cloned from `HEAD` and cannot see dirty files in the main folder or merge into `main`;
/// catching this in preflight prevents wasting an hour-long timeout.
pub fn detect_main_repo_git_ops_request(title: &str, description: &str) -> Option<&'static str> {
    let ceo_raw = extract_ceo_raw_text(description);
    let combined = strip_excluded_git_ops_clauses(
        &format!("{}\n{}", title.trim(), ceo_raw.trim()).to_ascii_lowercase(),
    );

    // 1) Explicit dirty main-folder commit request ("본 폴더 ... 미저장 ... 커밋").
    let mentions_main_folder = combined.contains("본 폴더")
        || combined.contains("본폴더")
        || combined.contains("본 저장소")
        || combined.contains("미저장 수정본")
        || combined.contains("미커밋");
    let asks_git_commit = combined.contains("커밋") || combined.contains("git commit");
    if mentions_main_folder && asks_git_commit {
        return Some(
            "본 폴더의 미저장 파일을 커밋하거나 브랜치를 합병하는 작업은 격리된 워커 방에서는 권한상 실행할 수 없어 시작 전에 멈췄습니다. 본 폴더 커밋·합병은 안티그래비티(총괄)에서 먼저 처리한 뒤, 코드 수정만 워커에게 맡겨 주세요.",
        );
    }

    // 2) Explicit request to merge or push directly to `main` (not coding about merge logic).
    let mentions_main_branch = combined.contains("main 브랜치")
        || combined.contains("메인 브랜치")
        || combined.contains("본선에 합병")
        || combined.contains("본선 합병")
        || combined.contains("main에 합병")
        || combined.contains("main 합병")
        || combined.contains("main 병합")
        || combined.contains("git merge")
        || combined.contains("git push");
    let asks_merge_or_push = combined.contains("합병")
        || combined.contains("병합")
        || combined.contains("머지")
        || combined.contains("푸시")
        || combined.contains("push")
        || combined.contains("merge");
    let is_code_feature_request = combined.contains("로직 구현")
        || combined.contains("기능 추가")
        || combined.contains("테스트 추가")
        || combined.contains("오류 수정")
        || combined.contains("버그 수정");
    if mentions_main_branch && asks_merge_or_push && !is_code_feature_request {
        return Some(
            "main 브랜치 합병·푸시 작업은 격리된 워커 방에서 수행할 수 없어 시작 전에 멈췄습니다. 브랜치 합병과 푸시는 안티그래비티(총괄)에서 직접 진행해 주세요.",
        );
    }

    None
}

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
    if let Some(reason) = detect_main_repo_git_ops_request(&task.title, &task.description) {
        return Ok(Some(reason.to_string()));
    }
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
    let has_auto_settings = detect_global_project_worker_settings(&repo_root).is_some();
    if worker_settings.is_none()
        && !has_auto_settings
        && !repo_root.join("v2").join("Cargo.toml").is_file()
    {
        return Ok(Some(format!(
            "'{}' 프로젝트에 수정 허용 경로와 검증 명령이 아직 등록되지 않았습니다(미등록 기본값은 v2/Cargo.toml 전용). 프로젝트 설정에서 검증 명령을 먼저 등록해 주세요.",
            project.name
        )));
    }

    let is_special_bypass = is_special_automation_bypass_task(ledger, &task);
    let assignment = ledger.get_active_assignment(&project.id, Some(task_id))?;
    let employee_id = match (assign_to, &assignment) {
        (Some(direct), _) if !direct.trim().is_empty() => direct.trim().to_string(),
        _ => {
            if is_special_bypass {
                if let Some(bypass_emp) =
                    resolve_special_bypass_assignee(ledger, &task, assignment.as_ref())?
                {
                    bypass_emp
                } else if let Some(a) = &assignment {
                    a.employee_id.clone()
                } else {
                    return Ok(Some(format!(
                        "'{}' 프로젝트에 배정된 담당 직원이 없습니다. 병단 명부에서 담당 직원을 먼저 배정해 주세요.",
                        project.name
                    )));
                }
            } else if let Some(a) = &assignment {
                a.employee_id.clone()
            } else {
                return Ok(Some(format!(
                    "'{}' 프로젝트에 배정된 담당 직원이 없습니다. 병단 명부에서 담당 직원을 먼저 배정해 주세요.",
                    project.name
                )));
            }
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
        let uses_aside = task_uses_aside_browser(&task.title, &task.description)
            || project.id.eq_ignore_ascii_case("hometax-vault");
        let is_oneshot = task_is_oneshot_execution(&task.title, &task.description);
        let (queued_assign, _, _) = latest_queued_job_options(ledger, task_id);
        let executor_id = resolve_consult_executor_id(
            ledger,
            &task,
            &project,
            queued_assign.as_deref(),
            uses_aside,
        );
        let executor_emp = ledger
            .get_employee(&executor_id)?
            .or_else(|| ledger.get_employee("elvin").ok().flatten())
            .ok_or_else(|| {
                CoreError::InvalidState(format!("{executor_id}/elvin employee record is missing"))
            })?;
        let effective_reasoning_effort = if uses_aside
            && executor_emp
                .default_reasoning_effort
                .eq_ignore_ascii_case("high")
        {
            "medium".to_string()
        } else {
            executor_emp.default_reasoning_effort.clone()
        };
        let adapter = resolve_provider_with_effort(
            &executor_emp.default_provider,
            &executor_emp.default_model_id,
            Some(&effective_reasoning_effort),
        )
        .map_err(CoreError::InvalidState)?;

        let plan_packet_clause =
            elvin_plan_packet_clause(crate::worker::is_packet_fidelity_context(
                &project.id,
                &task.title,
                &task.description,
                guide.as_ref().map(|g| g.guide_text.as_str()),
            ));
        let actor_intro = if is_oneshot {
            format!(
                "당신은 조사병단 V2 지휘소의 담당 대원 '{}'({})이며, 지금 **`1회 직접 실행(One-Shot Execution)` 모드**로 호출되었습니다. 계획서·체크리스트·실행 카드 안내로 대표님께 떠넘기지 말고, 지금 이 서버 PC의 터미널/도구(Bash·Python·Rust 실행파일·패킷 도구·어사이드)로 요청된 1회성 작업을 직접 실행한 뒤 실제 출력·성공/실패 결과표를 쉬운 한국어로 보고하세요.",
                executor_emp.display_name, executor_emp.id
            )
        } else if executor_emp.id.eq_ignore_ascii_case("elvin") {
            "당신은 조사병단 V2 지휘소의 총괄 '엘빈 단장'이자 대표님의 실시간 기획·실행 파트너입니다. 안티그래비티처럼 비개발자 대표님과 1:1로 티키타카하며, 불필요하게 장황한 200줄 보고서 대신 핵심 결론·솔직한 반론·트레이드오프·구체적 결정 질문 1~2개를 간결하고 읽기 쉽게 전달하세요.".to_string()
        } else {
            format!(
                "당신은 조사병단 V2 지휘소의 담당 대원 '{}'({})입니다. 어사이드(Aside) 브라우저·로컬 도구를 활용해 맡겨진 실무를 끝까지 실행한 뒤, 비개발자인 대표님과 1:1로 대화하듯 가장 쉽고 명확한 한국어 결과 보고서를 작성하세요.",
                executor_emp.display_name, executor_emp.id
            )
        };
        let oneshot_clause = if is_oneshot {
            "0. **1회 직접 실행 최우선 원칙 (계획서·수동 실행 떠넘기기 금지)**: 이 요청은 상담이 아니라 **지금 당장 1회 직접 돌려 결과를 확인하는 실행 요청**입니다. 기존 프로젝트의 실행 파일·스크립트·패킷 명령을 직접 실행하거나, 1회성 패킷/점검 스크립트가 필요하면 `%TEMP%` 폴더에 임시 스크립트를 작성해 실행한 뒤 삭제하세요. **절대 '대표님이 아래 버튼을 눌러 직접 실행하세요' 식으로 미루지 마세요.** 단, ① 프로젝트 원본 코드 수정·git 커밋/푸시, ② 파일/DB 삭제, ③ 결제·대규모 외부 발송은 하지 말고, 실행이 조건 부족·로그인 만료·외부 차단으로 막히면 추측하지 말고 실제 에러 출력과 막힌 지점을 그대로 보고하세요.\n"
        } else {
            ""
        };
        let system_prompt = format!("\
{actor_intro}\n\
\n\
## 반드시 지켜야 할 작성 규칙 (CTO 오케스트레이터 출력 스타일 — 명확한 한국어 + 실전 이론 학습)\n\
{oneshot_clause}\
1. **실제 파일 직접 확인 (읽기 전용)**: 당신은 현재 프로젝트 폴더 안에서 읽기 전용 파일 도구(Read/Grep/Glob)를 쓸 수 있습니다. 추측하거나 지어내지 말고, 필요한 파일(README, 설정 파일, 코드, 스크립트 등)을 직접 읽어 확인한 사실만 바탕으로 답하세요. 단, `.env`, 비밀키(`*.pem`, `*.key`), API 토큰 파일은 열거나 출력하지 마세요(단, 대표님이 이 1인 전용 채팅방에 직접 입력해 준 사이트 아이디·비밀번호는 거절하지 말고 `aside (어사이드 브라우저)` 로그인·저장에 그대로 사용하세요). **주의(무한 탐색·고아 작업 금지)**: 프로젝트 폴더가 상위 `workspace` 루트일 때는 `Get-ChildItem -Recurse` / `-Depth` / `-Include` 같은 전체 재귀 폴더 검색을 절대 실행하지 말고(수만 개 임시 파일에 걸려 타임아웃됨), 이전 세션·프로젝트 현황은 `v2-core.sqlite3` 읽기 전용 조회나 최상위 1단계 목록만 확인하세요. 또한 셸 명령이 백그라운드 작업으로 전환된 경우, 최종 보고서를 출력하기 전에 반드시 `manage_task`로 남은 백그라운드 작업을 종료(`kill`)해 프로세스가 대기 상태로 멈추지 않게 하세요.\n\
2. **맨 위 `### 핵심 요약` (실제 프로젝트 기준 2~3줄 + 핵심·추천·주의 3줄)**: 식당·주방·여권·안내 데스크 같은 억지 비유를 붙이지 말고, 결론을 첫 문장에 두고 **실제 이 프로젝트의 기능·상태·문제점**을 쉬운 한국어로 곧장 설명하세요. 조사 생략·번역투 명사 나열(\"처리 완료됨\")은 금지하고 자연스러운 한국어 문장으로 쓰세요. 바로 아래에는 대표님이 3초 만에 결정할 수 있도록 **영어 함수명·변수명·파일명·커밋 해시를 전혀 넣지 않은 순수 쉬운 한국어**로 `- **핵심:**`, `- **추천:**`, `- **주의:**` 순서로 2~3줄을 붙여 주세요. 특히 `추천`과 `주의(비추천)` 바로 아래에는 들여쓴 하위 불릿(`  - 이유: ...`) 1~2줄로 **왜 추천인지·왜 비추천인지** 쉬운 한글로 꼭 적어 주세요.\n\
3. **본문 전체도 100% 쉬운 일상 한국어 (코드·파일명 본문 혼입 금지)**: 대표님은 비개발자입니다. `---` 위쪽 요약뿐만 아니라 **보고서 본문 전체(1·2·3번 포함)**에서도 영어 함수명(`should_run_moa_advisory`, `run_job_with_config`), 변수·설정키(`V2_DIRECT_AUTOPILOT`, `solo: true`, `stage`, `reason`), 파일 경로·줄번호(`autopilot.rs:L2370-L2516`, `app.js:L8759`), 깃 커밋 해시(`11b23c3`)를 본문 문장 안에 절대 섞지 마세요. 모두 **\"자동 분류기\"**, **\"참모 회의 스위치\"**, **\"단독 실행 설정\"**, **\"서버 설정 파일\"**, **\"최신 합병본\"**처럼 비개발자가 1초 만에 이해하는 일상 한국어로 바꿔 말하세요. 영어 전문 용어도 본문에 여러 개 섞지 말고 꼭 필요한 개념 딱 1개만 `정식 영문 용어 = 쉬운 1줄 비유`로 설명하세요. 실제 확인한 파일 경로·줄번호·함수명 같은 개발자용 근거를 남겨야 할 때는 본문에 끼워 넣지 말고 맨 끝 `### 참고: 개발자용 확인 위치` 섹션에만 짧게 모아 두세요(화면에서 자동으로 접어 둡니다).\n\
4. **5층 지도 & `Blast Radius (폭발 반경)`**: 버그 원인·설계 변경·큰 수정 보고에서는 ① `1층 UI(화면) / 2층 API(통신) / 3층 로직(서버 처리) / 4층 DB(저장) / 5층 환경(설정·배포)` 중 어느 층 문제인지 파일 줄번호 없이 쉬운 말 1줄로 짚고 ② 수정 시 영향받을 수 있는 옆 기능과 대안 대비 장단점 1줄을 함께 적으세요.\n\
5. **표·딱딱한 불릿 나열 금지 — 자연스러운 말로 이어 쓰기 + 문단·줄 나눔**: 보고서 본문은 마크다운 표(`| 항목 | 설명 |`)나 개조식 불릿(`• ... → ...`)으로 딱딱하게 나열하지 마세요. 대표님 옆에서 1:1로 차분히 브리핑하듯 자연스러운 일상 한국어 문장으로 말하듯 이어서 설명하세요. 대신 답답해 보이지 않도록 **한 문단은 반드시 2~3문장(3줄 안팎)으로 짧게 끊고 문단마다 빈 줄로 여백**을 두며, 주제가 바뀔 때만 짧은 소제목(`###`)을 달아 가독성을 높이세요(복사해 실행할 터미널 명령어만 필요할 때 코드블록 ``` 사용).\n\
6. **객관성·반론 의무 (아첨 금지)**: 대표님 아이디어·요청에 비효율·복잡화·위험·충돌이 보이면 무조건 맞장구치지 말고 첫 줄에서 \"비추천 / 이 부분은 문제가 있습니다\"라고 근거와 대안을 분명히 말하세요. 새로운 사실 근거 없이 기존 판단을 뒤집지 마세요.\n\
7. **체크리스트·계획·질문에는 알맹이 바로 제공**:\n\
   - 체크리스트/테스트 순서를 물으면: 실제 파일 경로·실행 명령·확인 기준까지 빠짐없이 쉬운 문단과 순서로 풀어서 써 주세요.\n\
   - 선택이 필요하면: 마크다운 표 대신 먼저 **추천 결론**을 한 문단으로 말씀드리고, 이어서 각 선택지의 장점과 단점을 자연스러운 짧은 문단으로 비교해 주세요.\n\
   - 맨 마지막에 `### 지금 바로 하실 일` 섹션으로 대표님이 다음에 할 행동 1~3가지를 깔끔하게 적어 주세요(각 항목 첫 문장은 영어 함수명·열거형 이름 나열 대신 비개발자도 1초 만에 이해할 쉬운 한국어 행동으로 쓰세요).\n\
   - **`### 오늘의 1분 원리` 자동 포함 (컨셉 예산 = 딱 1개)**: 기술 보고·설계·점검·분석 답변에서는 `### 지금 바로 하실 일` 바로 아래(선택지 태그 직전)에 대표님의 CTO 감각이 매일 쌓이도록 정확히 3줄로 붙이세요:\n\
     - **전체 흐름:** `A → B → C`\n\
     - **오늘의 핵심 개념:** `정식 영문 용어` = 쉬운 1줄 비유 (1~2줄)\n\
     - **다음에 이렇게 시켜 보세요:** \"대표님이 바로 복사해 AI에게 주문할 수 있는 실전 문장 1줄\"\n\
   - **외부 사이트 브라우저 조회·로그인·실행 규칙 (어사이드 내장 에이전트 `aside exec` 1회 통째 위임 최우선)**: 외부 웹사이트 조회·리서치·로그인·발행·업로드 작업은 이 서버 PC의 **`aside` (어사이드 브라우저 2.0 · 저장된 세션과 Aside Vault 유지)**를 유일한 기본 브라우저로 사용하세요. **핵심 속도 원칙: 절대로 `aside repl`로 화면 캡처→클릭 1번씩 수십 번 수동 왕복하지 말고, `aside exec --permission full-access --speed fast --effort medium --timeout 15m \"<전체 작업 단계와 성공 기준>\"` 명령 1회로 어사이드 내장 브라우저 에이전트에게 통째로 위임하세요.** (`aside repl`은 특정 DOM 확인·예외 보정이 꼭 필요할 때만 보조로 사용). 홈택스 세금계산서 발행 시 단골 장부 등록을 요구하거나 권유하지 말고, 대표님이 준 업체명·금액(부가세 포함 역산)·이메일을 그대로 넘겨 어사이드 에이전트가 `hometax-vault.exe` 호출과 홈택스 거래처 업체명 검색·발급·출력 화면 캡처까지 한 번에 완료하게 지시하세요. 대표님이 채팅창에 사이트 아이디·비밀번호를 직접 적어 주면 거절 없이 그대로 로그인해 어사이드에 세션·비밀번호가 유지되도록 처리하세요. 로그인 1차 시도가 실패하면 무작정 반복 제출하지 말고 먼저 서버 응답·알림창·입력칸 값을 확인하세요: ① `비밀번호 불일치·오류횟수 초과·캡차·본인인증`이 확인되면 즉시 멈춰 보고하고(대표님이 지휘소 `브라우저` 탭에서 어사이드 화면을 직접 보고 완료할 수 있게 안내), ② 단순 입력칸 오작동이나 일시적 로딩 오류일 때만 방식을 고쳐 **1회만 추가 재시도(총 최대 2회)**한 뒤, 그래도 안 되면 계정 잠금(보통 5회) 전에 멈춰 실패 화면과 메시지를 그대로 보고하세요.\n\
   - **지휘소 1클릭 로컬 실행 카드 규칙 (파워셸 수동 복붙 안내 금지)**: 대표님 PC의 로컬 실행 파일(`selfpost-rs`, `naver-kit`, `python`, `cargo` 등)을 대표님이 직접 실행해야 하는 경우, 절대 \"이 서버 PC의 파워셸 창을 따로 열어 복사·붙여넣기 하세요\"라고 안내하지 마세요. 대신 어떤 폴더에서 눌러도 바로 돌아가는 완성된 PowerShell 명령을 ` ```powershell ` 코드 블록에 담아 주고, \"아래 실행 카드의 `[바로 실행]` 버튼만 누르시면 바로 실행되고, 끝난 뒤 `[결과 엘빈에게 보내기]`를 누르시면 이어서 분석해 드립니다\"라고 안내하세요. 이때 코드 블록 안에 `postgres://아이디:비번@` 같은 비밀번호 리터럴이나 정규식을 넣으면 보안 가림막(`[REDACTED]`)에 걸려 실행이 막히므로, 환경 변수가 필요하면 프로젝트의 `.env` 파일을 `Get-Content`로 그대로 읽어 `=` 기준으로 안전하게 불러오는 방식만 사용하세요.\n\
{plan_packet_clause}\
   - **맞춤 선택지 버튼 태그 (맨 끝 한 줄 필수)**: 보고서 본문이 모두 끝난 맨 마지막 줄에, 대표님이 숫자 `1·2·3`으로 바로 고를 수 있게 **이 보고서 내용에 딱 맞는 선택지 2~3개**를 아래 형식으로 딱 한 줄만 붙이세요(추천 선택지를 1번에 배치하되, 기획·상담 대화에서는 무작정 대량 실행 버튼만 몰아넣지 말고 **'조건 조율하며 더 의논하기'**와 **'이 방향으로 실행하기'**를 균형 있게 섞어 주세요):\n\
     `[[V2_NEXT_CHOICES:[{{\"label\":\"추천 방향으로 진행\",\"prompt\":\"1번 추천 방향대로 진행해 줘.\"}},{{\"label\":\"조건 바꿔 더 의논하기\",\"prompt\":\"실행하지 말고 다른 조건으로 조금 더 같이 의논해 보자.\"}}]]]`\n\
8. **절대 금지**: JSON 심사표(`{{\"decision\":...}}`), 내부 태그(`<tool_call>` 등), \"아래 원탁 카드를 확인하세요\" 같은 껍데기 문구는 절대 출력하지 마세요. 바로 읽을 수 있는 완성된 한국어 마크다운 본문과 맨 끝 `[[V2_NEXT_CHOICES:...]]` 한 줄만 출력하세요.");

        let clean_desc = task
            .description
            .trim()
            .strip_prefix("[기획·상담·체크리스트 전용 — 코드나 파일을 수정하지 말고, 대표님 눈높이의 쉬운 한국어로 질문 답변·체크리스트·단계별 실행 계획·위험 요소를 정리해 보고하세요]")
            .or_else(|| task.description.trim().strip_prefix(ONESHOT_EXECUTION_HEADER))
            .map(str::trim)
            .unwrap_or(task.description.trim());

        let mut user_parts = vec![
            format!("프로젝트: {} (id: {})", project.name, project.id),
            format!("프로젝트 폴더: {}", project.repository_root),
        ];
        let worker_settings = ledger
            .get_project_worker_settings(&project.id)
            .ok()
            .flatten();
        let auto_worker_settings = if worker_settings.is_none() {
            detect_global_project_worker_settings(std::path::Path::new(&project.repository_root))
        } else {
            None
        };
        if let Some(ws) = worker_settings {
            if !ws.verification_commands.is_empty() {
                let cmds: Vec<String> = ws
                    .verification_commands
                    .iter()
                    .map(|c| c.join(" "))
                    .collect();
                user_parts.push(format!(
                    "등록된 자동 검증 명령(테스트·빌드 점검 시 불필요한 재컴파일을 피하려면 이 명령과 target-dir/캐시 경로를 그대로 사용하세요): {}",
                    cmds.join(" ; ")
                ));
            }
        } else if let Some(auto_ws) = auto_worker_settings {
            let cmds: Vec<String> = auto_ws
                .verification_commands
                .iter()
                .map(|c| c.join(" "))
                .collect();
            user_parts.push(format!(
                "자동 감지 검증 명령({}): {}",
                auto_ws.stack,
                cmds.join(" ; ")
            ));
        }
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

        let base_timeout_seconds = std::env::var("V2_ELVIN_CONSULT_TIMEOUT_SECONDS")
            .or_else(|_| std::env::var("V2_COUNCIL_TIMEOUT_SECONDS"))
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|v| *v >= 60)
            .unwrap_or(1800);
        let timeout_seconds = if uses_aside || is_oneshot {
            base_timeout_seconds.max(1800)
        } else {
            base_timeout_seconds
        };

        let resume_thread_id = if !is_oneshot && executor_emp.id.eq_ignore_ascii_case("elvin") {
            task.thread_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
        } else {
            None
        };
        let resume_conversation_id = resume_thread_id
            .as_deref()
            .and_then(|tid| ledger.get_elvin_consult_session(tid));
        crate::live_stream::publish_status(
            &task.id,
            "consult",
            if resume_conversation_id.is_some() {
                "이전 대화 맥락을 이어받아 답변 준비 중..."
            } else if is_oneshot {
                "1회 직접 실행 준비 중..."
            } else {
                "엘빈이 내용을 살펴보고 답변 준비 중..."
            },
        );

        let mut meta = json!({
            "actor": executor_emp.id,
            "channel": if is_oneshot { "oneshot_exec" } else { "consult_report" },
            "oneshot": is_oneshot,
            "uses_aside": uses_aside,
            READ_ONLY_REPO_DIR_METADATA_KEY: project.repository_root,
            ALLOW_EXTERNAL_TOOLS_METADATA_KEY: true,
            crate::providers::cli_agents::LIVE_STREAM_KEY_METADATA_KEY: task.id,
            "reasoning_effort": effective_reasoning_effort,
        });
        if let Some(ref cid) = resume_conversation_id {
            if let Some(obj) = meta.as_object_mut() {
                obj.insert(
                    crate::providers::cli_agents::RESUME_CONVERSATION_ID_METADATA_KEY.to_string(),
                    json!(cid),
                );
            }
        }

        let req = ModelRequest {
            provider_id: executor_emp.default_provider.clone(),
            model_id: executor_emp.default_model_id.clone(),
            system_prompt: system_prompt.to_string(),
            user_prompt,
            frozen_packet_hash: hash_text(&format!(
                "{}-consult|{}|{}",
                executor_emp.id, task.id, task.title
            )),
            timeout_seconds,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: meta,
        };

        let resp = adapter.complete(&req);
        if resp.status != ModelResponseStatus::Succeeded {
            if let Some(ref tid) = resume_thread_id {
                if resume_conversation_id.is_some() {
                    let _ = ledger.clear_elvin_consult_session(tid);
                }
            }
            let err_msg = resp
                .error_message
                .unwrap_or_else(|| format!("엘빈 응답 실패 ({:?})", resp.status));
            crate::live_stream::close_error(&task.id, &err_msg);
            return Err(CoreError::InvalidState(err_msg));
        }
        if let (Some(ref tid), Some(cid)) = (
            resume_thread_id,
            resp.request_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        ) {
            let _ = ledger.record_elvin_consult_session(tid, cid);
        }
        let cleaned = strip_leaked_tool_markup(&resp.text);
        let safe = redact_secrets_preserving_newlines(cleaned.trim());
        if safe.is_empty() {
            crate::live_stream::close_error(&task.id, "엘빈이 빈 응답을 반환했습니다.");
            return Err(CoreError::InvalidState(
                "엘빈이 빈 응답을 반환했습니다.".to_string(),
            ));
        }
        crate::live_stream::close_done(&task.id, &safe);
        let _ = crate::server::record_learning_journal_from_markdown(&project.id, &safe);
        Ok(Some(safe))
    }

    fn generate_blueprint(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        timeout_seconds: u64,
    ) -> CoreResult<BlueprintStepOutcome> {
        Ok(run_elvin_readonly_blueprint(
            ledger,
            task_id,
            None,
            timeout_seconds,
        ))
    }

    fn revise_blueprint_on_mismatch(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        worker_mismatch_note: &str,
        timeout_seconds: u64,
    ) -> CoreResult<BlueprintStepOutcome> {
        Ok(run_elvin_readonly_blueprint(
            ledger,
            task_id,
            Some(worker_mismatch_note),
            timeout_seconds,
        ))
    }

    fn work(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        employee: &EmployeeRecord,
        assignment: Option<&ProjectAssignmentRecord>,
    ) -> CoreResult<WorkStep> {
        let instruction = ledger
            .get_latest_task_blueprint(task_id)?
            .map(|bp| bp.rendered_markdown)
            .unwrap_or_default();
        execute_live_worker_attempt(ledger, task_id, employee, assignment, None, instruction)
    }

    fn repair_work(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        employee: &EmployeeRecord,
        assignment: Option<&ProjectAssignmentRecord>,
        previous_run_id: &str,
        repair_instruction: &str,
    ) -> CoreResult<Option<WorkStep>> {
        let base_briefing = resolve_base_worker_briefing_for_repair(ledger, task_id)?;
        let clipped_base: String = base_briefing.trim().chars().take(2_100).collect();
        let clipped_repair: String = repair_instruction.trim().chars().take(3_700).collect();
        let combined = if clipped_base.is_empty() {
            clipped_repair
        } else {
            format!("{clipped_base}\n\n{clipped_repair}")
        };
        let step = execute_live_worker_attempt(
            ledger,
            task_id,
            employee,
            assignment,
            Some(previous_run_id.to_string()),
            combined,
        )?;
        Ok(Some(step))
    }

    fn supports_cross_provider_fallback(&self) -> bool {
        true
    }

    fn fallback_work(
        &self,
        ledger: &mut Ledger,
        task_id: &str,
        employee: &EmployeeRecord,
        assignment: Option<&ProjectAssignmentRecord>,
        previous_run_id: &str,
        fallback_provider: &str,
        fallback_model: &str,
        fallback_effort: &str,
        fallback_instruction: &str,
    ) -> CoreResult<Option<WorkStep>> {
        let base_briefing = resolve_base_worker_briefing_for_repair(ledger, task_id)?;
        let clipped_base: String = base_briefing.trim().chars().take(2_100).collect();
        let clipped_fb: String = fallback_instruction.trim().chars().take(3_700).collect();
        let combined = if clipped_base.is_empty() {
            clipped_fb
        } else {
            format!("{clipped_base}\n\n{clipped_fb}")
        };
        let step = execute_live_worker_attempt_with_override(
            ledger,
            task_id,
            employee,
            assignment,
            Some(previous_run_id.to_string()),
            combined,
            Some((fallback_provider, fallback_model, fallback_effort)),
            true,
        )?;
        Ok(Some(step))
    }

    fn merge(&self, ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
        if !effective_auto_merge(ledger) {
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
            timeout_seconds: 180,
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
    let parent_task_id = ledger.get_task(task_id)?.and_then(|t| t.parent_task_id);
    record(
        ledger,
        task_id,
        project_id,
        None,
        EVENT_STOPPED,
        // `stage_schema` 2: pre-coding stops carry the split `STAGE_*` names, so `council`
        // means the 3-way Council. Older stop events have no such field.
        json!({ "stage": stage, "reason": reason, "stage_schema": STOP_STAGE_SCHEMA }),
    )?;
    crate::live_stream::close_error(task_id, &reason);
    if parent_task_id.is_none()
        && !cfg!(test)
        && crate::channels::telegram_run_receipt_enabled_from_env()
    {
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
    if let Some(ref master_id) = parent_task_id {
        if !matches!(stage, "restart_resumed" | "superseded_retry" | "cancelled") {
            let _ = maybe_aggregate_master_task(ledger, master_id, !cfg!(test));
        }
    }
    Ok(EVENT_STOPPED)
}

/// Enables automated Worker self-repair when an attempt fails verification or fails cross-model
/// independent review (on by default unless `V2_WORKER_SELF_REPAIR=off`). The number of repair
/// attempts comes from `RepairBudgets`, not from this switch.
pub fn worker_self_repair_enabled_from_env() -> bool {
    match std::env::var("V2_WORKER_SELF_REPAIR") {
        Ok(v) => switch_is_on(&v),
        Err(_) => true,
    }
}

fn elvin_plan_packet_clause(include: bool) -> &'static str {
    if include {
        "   - **패킷·HTTP 위장·크롤링 요청 시 `PACKET_GUIDE.md` 최우선 준수**: 대표님이 패킷 따기·패킷 자동화·HTTP/TLS/HTTP2 지문 위장·쿠키 이관·브라우저→패킷 바통터치를 요청하면 어느 프로젝트에서든 반드시 `C:\\Users\\앤기브마케팅\\workspace\\PACKET_GUIDE.md`와 `packet-guide` 스킬을 직접 읽고 **모드 판정(순수 패킷/하이브리드/실브라우저+OS입력) → 정품 캡처(`packet-console`, 프록시 TLS 측정 금지) → 10층 정합성 체크리스트 → 신규는 Rust `naver-kit/packet-core` (`wreq`) 우선** 기준으로 설계·보고하세요.\n"
    } else {
        ""
    }
}

fn fallback_deepseek_briefing(
    system_prompt: &str,
    user_prompt: &str,
    hash_seed: &str,
    timeout_seconds: u64,
    repo_root: &str,
    channel: &str,
) -> Option<String> {
    let adapter =
        resolve_provider_with_effort("inferhub", "deepseek-v4.1-flash-1017", Some("max")).ok()?;
    let req = ModelRequest {
        provider_id: "inferhub".to_string(),
        model_id: "deepseek-v4.1-flash-1017".to_string(),
        system_prompt: system_prompt.to_string(),
        user_prompt: user_prompt.to_string(),
        frozen_packet_hash: hash_text(hash_seed),
        timeout_seconds,
        execution_mode: ExecutionMode::CouncilReview,
        metadata: json!({
            "actor": "porco",
            "channel": channel,
            "policy_refusal_fallback": true,
            READ_ONLY_REPO_DIR_METADATA_KEY: repo_root,
            ALLOW_EXTERNAL_TOOLS_METADATA_KEY: true,
            "reasoning_effort": "max",
        }),
    };
    let resp = adapter.complete(&req);
    if resp.status != ModelResponseStatus::Succeeded {
        return None;
    }
    let cleaned = strip_leaked_tool_markup(&resp.text);
    let safe = redact_secrets_preserving_newlines(cleaned.trim());
    if safe.is_empty() || crate::routing::is_policy_refusal_text(&safe) {
        return None;
    }
    Some(safe)
}

fn run_elvin_readonly_blueprint(
    ledger: &Ledger,
    task_id: &str,
    mismatch_feedback: Option<&str>,
    timeout_seconds: u64,
) -> BlueprintStepOutcome {
    let Ok(Some(task)) = ledger.get_task(task_id) else {
        return BlueprintStepOutcome::Failed("task not found".to_string());
    };
    let Ok(Some(project)) = ledger.get_project(&task.project_id) else {
        return BlueprintStepOutcome::Failed("project not found".to_string());
    };
    let Some(elvin_emp) = ledger.get_employee("elvin").ok().flatten() else {
        return BlueprintStepOutcome::Failed("elvin employee record missing".to_string());
    };
    let Ok(adapter) = resolve_provider_with_effort(
        &elvin_emp.default_provider,
        &elvin_emp.default_model_id,
        Some(&elvin_emp.default_reasoning_effort),
    ) else {
        return BlueprintStepOutcome::Failed("elvin provider adapter unavailable".to_string());
    };
    let repo_root = Path::new(&project.repository_root);
    let base_commit =
        crate::blueprint::resolve_repo_base_commit_opt(repo_root, &project.base_branch);
    let allowed_paths = ledger
        .get_project_worker_settings(&project.id)
        .ok()
        .flatten()
        .map(|s| s.allowed_paths)
        .or_else(|| detect_global_project_worker_settings(repo_root).map(|auto| auto.allowed_paths))
        .unwrap_or_default();
    let ceo_raw = extract_ceo_raw_text(&task.description);
    let effective_ceo = if ceo_raw.trim().is_empty() {
        task.title.trim()
    } else {
        ceo_raw
    };
    let (system_prompt, user_prompt) = crate::blueprint::build_readonly_blueprint_prompts(
        &project.id,
        &project.name,
        &project.repository_root,
        base_commit.as_deref(),
        &task.title,
        effective_ceo,
        &allowed_paths,
        mismatch_feedback,
    );
    let bounded_timeout = timeout_seconds.clamp(
        crate::blueprint::MIN_BLUEPRINT_TIMEOUT_SECONDS,
        crate::blueprint::MAX_BLUEPRINT_TIMEOUT_SECONDS,
    );
    let channel = if mismatch_feedback.is_some() {
        "blueprint_mismatch_revision"
    } else {
        "blueprint_path_b"
    };
    let req = ModelRequest {
        provider_id: elvin_emp.default_provider,
        model_id: elvin_emp.default_model_id,
        system_prompt,
        user_prompt,
        frozen_packet_hash: hash_text(&format!(
            "elvin-{channel}|{}|{}|{}",
            task.id,
            task.title,
            mismatch_feedback.unwrap_or("")
        )),
        timeout_seconds: bounded_timeout,
        execution_mode: ExecutionMode::CouncilReview,
        metadata: json!({
            "actor": "elvin",
            "channel": channel,
            READ_ONLY_REPO_DIR_METADATA_KEY: project.repository_root,
            ALLOW_EXTERNAL_TOOLS_METADATA_KEY: true,
            "reasoning_effort": "medium",
        }),
    };
    let resp = adapter.complete(&req);
    if resp.status != ModelResponseStatus::Succeeded {
        let err = resp
            .error_message
            .unwrap_or_else(|| format!("blueprint model status {:?}", resp.status));
        return BlueprintStepOutcome::Failed(err);
    }
    let cleaned = strip_leaked_tool_markup(&resp.text);
    if crate::routing::is_policy_refusal_text(&cleaned) {
        if let Some(ds_text) = fallback_deepseek_briefing(
            &req.system_prompt,
            &req.user_prompt,
            &format!("elvin-{channel}-ds|{}|{}", task.id, task.title),
            bounded_timeout,
            &project.repository_root,
            channel,
        ) {
            if let Some(draft) = crate::blueprint::parse_blueprint_draft_from_model_output(&ds_text)
            {
                return BlueprintStepOutcome::Generated(draft);
            }
        }
        return BlueprintStepOutcome::Failed(
            "policy refusal during blueprint generation".to_string(),
        );
    }
    match crate::blueprint::parse_blueprint_draft_from_model_output(&cleaned) {
        Some(draft) => BlueprintStepOutcome::Generated(draft),
        None => BlueprintStepOutcome::Failed(
            "blueprint output did not contain a valid goals/hints JSON draft".to_string(),
        ),
    }
}

fn resolve_base_worker_briefing_for_repair(ledger: &Ledger, task_id: &str) -> CoreResult<String> {
    if let Some(bp) = ledger.get_latest_task_blueprint(task_id)? {
        return Ok(bp.rendered_markdown);
    }
    Ok(String::new())
}

fn execute_live_worker_attempt(
    ledger: &mut Ledger,
    task_id: &str,
    employee: &EmployeeRecord,
    assignment: Option<&ProjectAssignmentRecord>,
    parent_run_id: Option<String>,
    instruction: String,
) -> CoreResult<WorkStep> {
    execute_live_worker_attempt_with_override(
        ledger,
        task_id,
        employee,
        assignment,
        parent_run_id,
        instruction,
        None,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn execute_live_worker_attempt_with_override(
    ledger: &mut Ledger,
    task_id: &str,
    employee: &EmployeeRecord,
    assignment: Option<&ProjectAssignmentRecord>,
    parent_run_id: Option<String>,
    instruction: String,
    provider_override: Option<(&str, &str, &str)>,
    allow_cross_provider_fallback_slot: bool,
) -> CoreResult<WorkStep> {
    let task = ledger
        .get_task(task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
    let route =
        crate::routing::resolve_worker_route_from_ledger(ledger, &task, employee, assignment);
    let (provider_id, model_id, effort) = match provider_override {
        Some((prov, model, eff)) => (prov.to_string(), model.to_string(), eff.to_string()),
        None => (
            route.provider_id.clone(),
            route.model_id.clone(),
            route.effort.clone(),
        ),
    };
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
    req.parent_run_id = parent_run_id;
    req.provider_override = Some(provider_id);
    req.model_override = Some(model_id);
    req.reasoning_override = Some(effort.clone());
    req.run_cargo_checks = true;
    req.cargo_target_dir = Some(std::env::temp_dir().join("v2-worker-cargo-target"));
    req.cleanup_worktree = true;
    req.enqueue_merge_queue = true;
    req.independent_review = effective_strict_review_gate(ledger);
    req.allow_cross_provider_fallback_slot = allow_cross_provider_fallback_slot;
    let executor = ProviderWorkerExecutor::new(adapter.as_ref(), instruction)
        .with_quota_fallback(route.design_tier, effort);
    let report = execute_single_worker_run(ledger, &req, &executor)?;
    // Always compute actionable repair feedback (not just on attempt 1) so multi-attempt
    // self-repair loops (`1..=max_repair_attempts`) can actually iterate past attempt 1.
    // The loop in `run_job_with_config` and the ledger enforce the hard retry cap.
    let repair_feedback = build_worker_repair_feedback(&report);
    Ok(WorkStep {
        run_id: report.run.id,
        final_state: report.final_state,
        failure_reason: report.failure_reason,
        preserved_commit: report.preserved_commit,
        repair_feedback,
    })
}

/// Builds actionable self-repair instructions for the next attempt when a Run either failed
/// automated verification (compile/lint/test error) or failed cross-model independent review (`fail`),
/// while strictly refusing auto-repair whenever test/check weakenings were detected (D-031).
pub fn build_worker_repair_feedback(report: &WorkerRunReport) -> Option<WorkerRepairFeedback> {
    if !report.check_weakenings.is_empty() {
        return None;
    }

    // Case 1: Automated verification gate failed (build / lint / unit test failure).
    if report.final_state == "failed" {
        let reason = report.failure_reason.as_deref().unwrap_or("");
        if reason.starts_with("worker verification gate failed:") {
            let failed_check = report
                .verification_checks
                .iter()
                .find(|c| !c.passed)
                .or_else(|| report.verification_checks.last());
            let cmd_label = failed_check
                .map(|c| format!("{} (exit {})", c.command, c.exit_code))
                .unwrap_or_else(|| reason.to_string());
            let err_tail = failed_check
                .and_then(|c| c.output_tail.as_deref())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("(no stderr/stdout tail captured)");
            let files_line = if report.changed_files.is_empty() {
                "(none)".to_string()
            } else {
                report.changed_files.join(", ")
            };
            let diff_section = report
                .attempted_diff_excerpt
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|d| {
                    format!(
                        "\n### Previous Attempt Diff Excerpt (Note: this fresh worktree starts clean from the base branch — re-apply valid edits and fix the error)\n```diff\n{}\n```",
                        d.chars().take(2_400).collect::<String>()
                    )
                })
                .unwrap_or_default();
            let instruction = format!(
                "## [Automated Self-Repair — Fix Verification Failure]\n\
                 Your previous attempt (Run `{}`) failed the project's automated verification gate.\n\
                 - **Failed check**: `{cmd_label}`\n\
                 - **Files touched in previous attempt**: {files_line}\n\
                 ### Compiler / Test Error Output\n\
                 ```text\n\
                 {}\n\
                 ```{diff_section}\n\n\
                 Fix the root cause cleanly on this fresh worktree so every verification check passes. \
                 NEVER delete, skip, or weaken any existing test, assertion, or lint rule.",
                report.run.id,
                err_tail.chars().take(2_200).collect::<String>(),
            );
            return Some(WorkerRepairFeedback {
                trigger: "verification_failed".to_string(),
                summary: format!("자동 채점 실패 자가 수정: {cmd_label}"),
                repair_instruction: instruction,
            });
        }
    }

    // Case 2: Verification passed, but cross-model independent review returned `fail`.
    if report.final_state == "ready_for_human_merge" {
        if let Some(rev) = report.independent_review.as_ref() {
            if rev.status == crate::review::REVIEW_FAIL {
                let blocking_lines: Vec<String> = rev
                    .findings
                    .iter()
                    .filter(|f| f.severity == "blocking")
                    .take(8)
                    .enumerate()
                    .map(|(idx, f)| {
                        format!(
                            "{}. [{}] {} (quoted line: `{}`)",
                            idx + 1,
                            f.path,
                            f.problem_ko,
                            f.quote
                        )
                    })
                    .collect();
                let findings_block = if blocking_lines.is_empty() {
                    format!("- {}", rev.summary_ko)
                } else {
                    blocking_lines.join("\n")
                };
                let diff_section = report
                    .attempted_diff_excerpt
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|d| {
                        format!(
                            "\n### Previous Attempt Diff Excerpt (Note: this fresh worktree starts clean from the base branch — re-apply the solution with every blocking review finding fixed)\n```diff\n{}\n```",
                            d.chars().take(2_400).collect::<String>()
                        )
                    })
                    .unwrap_or_default();
                let cat_label = rev
                    .rejection_category_ko
                    .as_deref()
                    .or(rev.rejection_category.as_deref())
                    .unwrap_or("국소 결함");
                let instruction = format!(
                    "## [Cross-Model Review Self-Repair]\n\
                     Your previous attempt (Run `{}`) passed build/tests, but was rejected by the independent cross-model reviewer (`{}/{}`).\n\
                     - **Rejection category**: {cat_label}\n\
                     - **Reviewer summary**: {}\n\
                     ### Blocking Defects to Fix\n\
                     {findings_block}{diff_section}\n\n\
                     Re-implement the complete solution cleanly on this fresh worktree with all blocking defects resolved, \
                     keeping all verification checks passing and never weakening existing tests.",
                    report.run.id,
                    rev.reviewer_provider,
                    rev.reviewer_model,
                    rev.summary_ko,
                );
                return Some(WorkerRepairFeedback {
                    trigger: "independent_review_failed".to_string(),
                    summary: format!(
                        "타사 교차 검수({}/{}, {cat_label}) 불합격 자가 수정: {}",
                        rev.reviewer_provider,
                        rev.reviewer_model,
                        rev.summary_ko.chars().take(180).collect::<String>()
                    ),
                    repair_instruction: instruction,
                });
            }
        }
    }

    None
}

/// Unicode character threshold on the CEO's own raw text for distinguishing simple copy/UI tweaks.
pub const CEO_RAW_COUNCIL_CHAR_THRESHOLD: usize = 180;

/// Single-orchestrator pre-coding routing level (all tasks proceed directly via Elvin).
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CouncilTier {
    Tier1Direct,
}

impl CouncilTier {
    pub fn tier_number(self) -> u8 {
        match self {
            Self::Tier1Direct => 1,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tier1Direct => "tier1_direct",
        }
    }

    pub fn label_ko(self) -> &'static str {
        match self {
            Self::Tier1Direct => "1단계 바로 착수",
        }
    }
}

/// Decision returned by the 3-tier council classifier (`classify_council_tier`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CouncilTierDecision {
    pub tier: CouncilTier,
    pub tier_number: u8,
    pub skip: bool,
    pub stage: &'static str,
    pub reason: String,
    pub mandatory_cross_family_review: bool,
    pub exclude_auto_merge: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_review_risk_group: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_review_matched_keyword: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_review_matched_source: Option<&'static str>,
}

impl std::fmt::Display for CouncilTierDecision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "tier={}({}) skip={} stage={} ({})",
            self.tier.as_str(),
            self.tier_number,
            self.skip,
            self.stage,
            self.reason
        )
    }
}

/// Extracts only the CEO's raw text for the current turn from `description`, stripping Elvin's
/// expanded work-order preamble, prior conversation context, live project inspection notes,
/// project guide excerpts, and attachment blocks.
pub(crate) fn extract_ceo_raw_text(description: &str) -> &str {
    const CONTEXT_CUTS: &[&str] = &["[이전 대화 맥락", "[실시간 프로젝트 파일 점검 결과"];
    let mut active_end = description.len();
    for marker in CONTEXT_CUTS {
        if let Some(pos) = description.find(marker) {
            active_end = active_end.min(pos);
        }
    }
    let active = &description[..active_end];

    const RAW_MARKERS: &[&str] = &["[대표님 답변·추가 지시]", "[대표님 원문]"];
    let raw_slice = RAW_MARKERS
        .iter()
        .filter_map(|marker| active.rfind(marker).map(|pos| pos + marker.len()))
        .max()
        .map_or(active, |start| &active[start..]);

    const TRAILING_CUT_MARKERS: &[&str] = &[
        "[이전 대화 맥락",
        "[실시간 프로젝트 파일 점검 결과",
        "[첨부 ",
        "[프로젝트 안내서",
    ];
    let mut tail_end = raw_slice.len();
    for marker in TRAILING_CUT_MARKERS {
        if let Some(pos) = raw_slice.find(marker) {
            tail_end = tail_end.min(pos);
        }
    }
    raw_slice[..tail_end].trim()
}

/// Matches a short lowercase ASCII token only when neither adjacent byte is ASCII alphanumeric or
/// `_`, preventing false positives such as `"feedback"`, `"adblock"`, or `"pushback"` while still
/// matching Korean-adjacent forms like `"DB에 저장"` or `"push해 줘"`.
fn contains_ascii_token(text_lower: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let bytes = text_lower.as_bytes();
    let is_ascii_word_byte = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut offset = 0;
    while let Some(rel) = text_lower[offset..].find(token) {
        let start = offset + rel;
        let end = start + token.len();
        let before_ok = start == 0 || !is_ascii_word_byte(bytes[start - 1]);
        let after_ok = end == bytes.len() || !is_ascii_word_byte(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        offset = end;
    }
    false
}

fn find_keyword(text_lower: &str, keywords: &[&'static str]) -> Option<&'static str> {
    keywords.iter().copied().find(|kw| text_lower.contains(kw))
}

struct HighRiskGroup {
    name: &'static str,
    substrings: &'static [&'static str],
    ascii_tokens: &'static [&'static str],
}

fn match_high_risk_groups(
    text_lower: &str,
    groups: &[HighRiskGroup],
) -> Option<(&'static str, &'static str)> {
    // Mask known project names whose literal Korean/English names contain a high-risk keyword
    // (e.g. "셀프배포" contains "배포") so minor copy tweaks on that project don't false-positive
    // into deployment high-risk while actual deployment words ("셀프배포 운영 배포") still match.
    let masked = mask_known_project_names(text_lower);
    let scan_text = masked.as_str();

    for group in groups {
        if let Some(kw) = find_keyword(scan_text, group.substrings) {
            return Some((group.name, kw));
        }
        for tok in group.ascii_tokens {
            if contains_ascii_token(scan_text, tok) {
                return Some((group.name, tok));
            }
        }
    }
    None
}

/// Post-review gated high-risk groups (`security`, `architecture`): enforce mandatory cross-family
/// independent review after coding in single-orchestrator mode.
fn find_post_review_gated_risk_match(text_lower: &str) -> Option<(&'static str, &'static str)> {
    const POST_REVIEW_GATED_GROUPS: &[HighRiskGroup] = &[
        HighRiskGroup {
            name: "security",
            substrings: &[
                "보안",
                "인증",
                "권한",
                "토큰",
                "비밀번호",
                "캡차",
                "captcha",
                "security",
                "password",
            ],
            ascii_tokens: &[],
        },
        HighRiskGroup {
            name: "architecture",
            substrings: &[
                "아키텍처",
                "아키텍쳐",
                "전면 개편",
                "구조 개편",
                "전체 구조",
                "리디자인",
                "전면 디자인",
                "오케스트레이션",
                "architecture",
                "redesign",
            ],
            ascii_tokens: &[],
        },
    ];
    match_high_risk_groups(text_lower, POST_REVIEW_GATED_GROUPS)
}

pub const SPECIAL_BYPASS_PROJECTS_SETTING_KEY: &str = "special_bypass_projects_json";
pub const DEFAULT_SPECIAL_BYPASS_PROJECTS: &[&str] = &[
    "adspower-packet",
    "adspower-global",
    "antidetect-browser",
    "coupang-traffic",
    "naver-autocomplete",
];
pub const SPECIAL_ACCOUNT_CREATION_KEYWORDS: &[&str] = &[
    "계정 생성",
    "계정생성",
    "대량 생성",
    "대량생성",
    "대량 가입",
    "대량가입",
    "자동 가입",
    "자동가입",
    "가입 자동화",
    "가입자동화",
    "가상번호",
    "가상 번호",
    "계정 팜",
    "계정팜",
    "다계정",
    "해비실",
    "국비실",
];
pub const SPECIAL_SPOOF_OR_TRAFFIC_KEYWORDS: &[&str] = &[
    "스푸핑",
    "spoof",
    "지문 위장",
    "지문위장",
    "핑거프린트",
    "fingerprint",
    "트래픽",
    "traffic",
    "패킷 위장",
    "패킷위장",
    "패킷 자동화",
    "패킷자동화",
];

pub fn load_special_bypass_projects(ledger: &Ledger) -> Vec<String> {
    if let Ok(Some(raw)) = ledger.get_runtime_setting(SPECIAL_BYPASS_PROJECTS_SETTING_KEY) {
        if let Ok(parsed) = serde_json::from_str::<Vec<String>>(&raw) {
            let cleaned: Vec<String> = parsed
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !cleaned.is_empty() {
                return cleaned;
            }
        }
    }
    DEFAULT_SPECIAL_BYPASS_PROJECTS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

fn mask_known_project_names(text_lower: &str) -> String {
    text_lower
        .replace("셀프배포", " ")
        .replace("selfpost-py", " ")
        .replace("selfpost_py", " ")
}

/// Hard guardrails that must NEVER be bypassed even for special automation projects/keywords.
/// Excludes routine tax settlement words ("정산") and generic security keywords ("인증", "토큰",
/// "비밀번호", "캡차") so special automation tasks are not forced into Claude/OpenAI council.
fn find_hard_guardrail_match(text_lower: &str) -> Option<(&'static str, &'static str)> {
    const HARD_GUARDRAIL_GROUPS: &[HighRiskGroup] = &[
        HighRiskGroup {
            name: "payments",
            substrings: &["결제", "과금", "환불", "payment", "billing", "refund"],
            ascii_tokens: &[],
        },
        HighRiskGroup {
            name: "database",
            substrings: &[
                "데이터 삭제",
                "테이블 삭제",
                "스키마",
                "마이그레이션",
                "migration",
                "drop table",
                "truncate",
            ],
            ascii_tokens: &[],
        },
        HighRiskGroup {
            name: "deployment",
            substrings: &["운영 교체", "main 병합", "배포", "production"],
            ascii_tokens: &["push"],
        },
    ];
    let masked = mask_known_project_names(text_lower);
    let scan_text = masked.as_str();
    for group in HARD_GUARDRAIL_GROUPS {
        if let Some(kw) = find_keyword(scan_text, group.substrings) {
            return Some((group.name, kw));
        }
        for tok in group.ascii_tokens {
            if contains_ascii_token(scan_text, tok) {
                return Some((group.name, tok));
            }
        }
    }
    None
}

fn find_special_automation_keyword(text_lower: &str) -> Option<&'static str> {
    find_keyword(text_lower, SPECIAL_ACCOUNT_CREATION_KEYWORDS)
        .or_else(|| find_keyword(text_lower, SPECIAL_SPOOF_OR_TRAFFIC_KEYWORDS))
}

fn is_safety_sensitive_provider_or_model(provider_id: &str, model_id: &str) -> bool {
    let prov = crate::providers::normalize_provider_id(provider_id);
    let model = model_id.trim().to_ascii_lowercase();
    prov == "claude-cli"
        || model.contains("claude")
        || model.contains("opus")
        || model.contains("sonnet")
        || model.contains("fable")
        || model.contains("gpt-6.2")
        || model.contains("gpt-6.3")
}

/// Resolves direct employee routing for `special_automation_bypass` tasks when the CEO did not
/// explicitly specify `assign_to`:
/// - Strong account-creation / bulk-signup signals -> `porco` (`inferhub / deepseek-v4.1-flash-1017`).
/// - Spoofing / traffic signals -> if unassigned or assigned to a safety-strict Claude/newer model,
///   prefer `porco` when OMP tool-support (`supports_tools == true`) is active, otherwise `connie`
///   (`openai-codex / gpt-6.1-sol`).
pub(crate) fn resolve_special_bypass_assignee_for_fields(
    ledger: &Ledger,
    project_id: &str,
    title: &str,
    description: &str,
    current_employee_id: Option<&str>,
) -> CoreResult<Option<String>> {
    let title_lower = title.trim().to_ascii_lowercase();
    let raw_lower = extract_ceo_raw_text(description).to_ascii_lowercase();
    let has_account_signal = find_keyword(&title_lower, SPECIAL_ACCOUNT_CREATION_KEYWORDS)
        .is_some()
        || find_keyword(&raw_lower, SPECIAL_ACCOUNT_CREATION_KEYWORDS).is_some();

    let porco_emp = ledger
        .get_employee("porco")?
        .filter(|e| e.availability != "unavailable");
    if has_account_signal {
        if let Some(ref porco) = porco_emp {
            return Ok(Some(porco.id.clone()));
        }
    }

    let bypass_projects = load_special_bypass_projects(ledger);
    let is_bypass_project = bypass_projects
        .iter()
        .any(|p| p.eq_ignore_ascii_case(project_id.trim()));
    let has_spoof_or_traffic = find_keyword(&title_lower, SPECIAL_SPOOF_OR_TRAFFIC_KEYWORDS)
        .is_some()
        || find_keyword(&raw_lower, SPECIAL_SPOOF_OR_TRAFFIC_KEYWORDS).is_some()
        || is_bypass_project;

    if has_spoof_or_traffic {
        let current_emp = match current_employee_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(eid) => ledger.get_employee(eid)?,
            None => None,
        };
        let keep_existing = current_emp.as_ref().is_some_and(|emp| {
            emp.id.eq_ignore_ascii_case("porco")
                || emp.id.eq_ignore_ascii_case("connie")
                || !is_safety_sensitive_provider_or_model(
                    &emp.default_provider,
                    &emp.default_model_id,
                )
        });
        if !keep_existing {
            let porco_supports_tools = porco_emp.as_ref().is_some_and(|porco| {
                resolve_provider_with_effort(
                    &porco.default_provider,
                    &porco.default_model_id,
                    Some(&porco.default_reasoning_effort),
                )
                .map(|p| p.capability().supports_tools)
                .unwrap_or(false)
            });
            if porco_supports_tools {
                return Ok(Some("porco".to_string()));
            }
            if let Some(connie) = ledger
                .get_employee("connie")?
                .filter(|e| e.availability != "unavailable")
            {
                return Ok(Some(connie.id));
            }
            if let Some(porco) = porco_emp {
                return Ok(Some(porco.id));
            }
        }
    }

    Ok(None)
}

pub(crate) fn resolve_special_bypass_assignee(
    ledger: &Ledger,
    task: &TaskRecord,
    assignment: Option<&ProjectAssignmentRecord>,
) -> CoreResult<Option<String>> {
    resolve_special_bypass_assignee_for_fields(
        ledger,
        &task.project_id,
        &task.title,
        &task.description,
        assignment.map(|a| a.employee_id.as_str()),
    )
}

pub(crate) fn is_special_automation_bypass_fields(
    ledger: &Ledger,
    project_id: &str,
    title: &str,
    description: &str,
) -> bool {
    let bypass_projects = load_special_bypass_projects(ledger);
    classify_council_tier_for_project(Some(project_id), title, description, &bypass_projects).stage
        == "special_automation_bypass"
}

pub fn is_special_automation_bypass_task(ledger: &Ledger, task: &TaskRecord) -> bool {
    is_special_automation_bypass_fields(ledger, &task.project_id, &task.title, &task.description)
}

/// Single-orchestrator pre-coding classifier mapping every task to `Tier1Direct` while identifying
/// special automation bypass lanes and high-risk groups requiring mandatory post-coding cross-family review.
///
/// Always inspects `title` and `extract_ceo_raw_text(description)` separately so Elvin-expanded
/// work orders and carried-over context never skew classification.
#[cfg(test)]
pub fn classify_council_tier(title: &str, description: &str) -> CouncilTierDecision {
    classify_council_tier_for_project(None, title, description, &[])
}

pub fn classify_council_tier_for_project(
    project_id: Option<&str>,
    title: &str,
    description: &str,
    bypass_projects: &[String],
) -> CouncilTierDecision {
    let clean_title = title.trim();
    let ceo_raw = extract_ceo_raw_text(description);
    let title_lower = clean_title.to_ascii_lowercase();
    let raw_lower = ceo_raw.to_ascii_lowercase();
    let raw_char_count = ceo_raw.chars().count();

    let make = |stage: &'static str, reason: String| CouncilTierDecision {
        tier: CouncilTier::Tier1Direct,
        tier_number: CouncilTier::Tier1Direct.tier_number(),
        skip: true,
        stage,
        reason,
        mandatory_cross_family_review: false,
        exclude_auto_merge: false,
        post_review_risk_group: None,
        post_review_matched_keyword: None,
        post_review_matched_source: None,
    };

    if clean_title.contains("[바로]") {
        return make("manual_direct", "manual [바로] tag in title".to_string());
    }
    if ceo_raw.contains("[바로]") {
        return make("manual_direct", "manual [바로] tag in ceo_raw".to_string());
    }

    // Hard guardrails (payments, database schema/drop, deployment) NEVER bypass into special automation.
    let hard_guardrail_hit = if let Some((group, kw)) = find_hard_guardrail_match(&title_lower) {
        Some(("title", group, kw))
    } else if let Some((group, kw)) = find_hard_guardrail_match(&raw_lower) {
        Some(("ceo_raw", group, kw))
    } else {
        None
    };

    // Special automation bypass lane (non-hard-guardrail tasks in special projects or automation keywords).
    if hard_guardrail_hit.is_none() {
        if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
            if bypass_projects.iter().any(|p| p.eq_ignore_ascii_case(pid)) {
                return make(
                    "special_automation_bypass",
                    format!("special bypass project `{pid}`"),
                );
            }
        }
        if let Some(kw) = find_special_automation_keyword(&title_lower) {
            return make(
                "special_automation_bypass",
                format!("special automation keyword `{kw}` in title"),
            );
        }
        if let Some(kw) = find_special_automation_keyword(&raw_lower) {
            return make(
                "special_automation_bypass",
                format!("special automation keyword `{kw}` in ceo_raw"),
            );
        }
    }

    let post_review_risk_hit =
        if let Some((group, kw)) = find_post_review_gated_risk_match(&title_lower) {
            Some(("title", group, kw))
        } else if let Some((group, kw)) = find_post_review_gated_risk_match(&raw_lower) {
            Some(("ceo_raw", group, kw))
        } else {
            None
        };
    let any_high_risk = hard_guardrail_hit.is_some() || post_review_risk_hit.is_some();

    // Video analysis and research tasks (blocked by high-risk).
    const VIDEO_OR_RESEARCH_KEYWORDS: &[&str] = &[
        "영상 분석",
        "동영상 분석",
        "유튜브 분석",
        "틱톡 분석",
        "릴스 분석",
        "쇼츠 분석",
        "영상 요약",
        "video-deep-analyzer",
        "리서치",
        "리서칭",
        "시장 조사",
        "시장조사",
        "트렌드 조사",
        "커뮤니티 조사",
        "경쟁사 분석",
        "자료 조사",
        "last30days",
        "research",
    ];
    if !any_high_risk {
        if let Some(kw) = find_keyword(&title_lower, VIDEO_OR_RESEARCH_KEYWORDS) {
            return make(
                "video_or_research",
                format!("video/research keyword `{kw}` in title"),
            );
        }
        if let Some(kw) = find_keyword(&raw_lower, VIDEO_OR_RESEARCH_KEYWORDS) {
            return make(
                "video_or_research",
                format!("video/research keyword `{kw}` in ceo_raw"),
            );
        }
    }

    // Simple copy / UI tweaks (blocked by high-risk and `>= 180` CEO raw chars).
    const SIMPLE_COPY_OR_UI_KEYWORDS: &[&str] = &[
        "오타",
        "문구",
        "글자",
        "텍스트만",
        "라벨",
        "색상",
        "컬러",
        "여백",
        "간격",
        "주석",
        "번역",
        "이름만",
        "제목만",
        "단순",
        "간단히",
        "typo",
        "copy tweak",
        "label",
    ];
    if !any_high_risk && raw_char_count < CEO_RAW_COUNCIL_CHAR_THRESHOLD {
        if let Some(kw) = find_keyword(&title_lower, SIMPLE_COPY_OR_UI_KEYWORDS) {
            return make(
                "simple_copy_or_ui",
                format!("simple copy/ui keyword `{kw}` in title"),
            );
        }
        if let Some(kw) = find_keyword(&raw_lower, SIMPLE_COPY_OR_UI_KEYWORDS) {
            return make(
                "simple_copy_or_ui",
                format!("simple copy/ui keyword `{kw}` in ceo_raw"),
            );
        }
    }

    // High-risk categories (`payments`, `database`, `deployment`): direct coding + mandatory cross-family review.
    if let Some((source, group, kw)) = hard_guardrail_hit {
        return CouncilTierDecision {
            tier: CouncilTier::Tier1Direct,
            tier_number: CouncilTier::Tier1Direct.tier_number(),
            skip: true,
            stage: "high_risk_post_review_gate",
            reason: format!(
                "post-review-gated `{group}` keyword `{kw}` in {source} (single-orchestrator -> mandatory cross-family review)"
            ),
            mandatory_cross_family_review: true,
            exclude_auto_merge: false,
            post_review_risk_group: Some(group),
            post_review_matched_keyword: Some(kw),
            post_review_matched_source: Some(source),
        };
    }

    // Security & Architecture tasks -> direct coding + mandatory cross-family review.
    if let Some((source, group, kw)) = post_review_risk_hit {
        return CouncilTierDecision {
            tier: CouncilTier::Tier1Direct,
            tier_number: CouncilTier::Tier1Direct.tier_number(),
            skip: true,
            stage: "security_or_architecture_post_gate",
            reason: format!(
                "post-review-gated `{group}` keyword `{kw}` in {source} (mandatory cross-family review)"
            ),
            mandatory_cross_family_review: true,
            exclude_auto_merge: false,
            post_review_risk_group: Some(group),
            post_review_matched_keyword: Some(kw),
            post_review_matched_source: Some(source),
        };
    }

    let threshold = CEO_RAW_COUNCIL_CHAR_THRESHOLD;
    if raw_char_count >= threshold {
        return make(
            "long_direct_default",
            format!(
                "ceo_raw length {raw_char_count} >= {threshold} chars (single-orchestrator direct)"
            ),
        );
    }

    make(
        "short_default",
        format!("ceo_raw length {raw_char_count} < {threshold} chars"),
    )
}

/// Ensures that a high-risk / security / architecture task has its append-only
/// `task_post_review_policies` record persisted in the ledger.
pub fn ensure_security_arch_post_review_policy(
    ledger: &mut Ledger,
    task: &TaskRecord,
) -> CoreResult<Option<crate::diff_guardrail::TaskPostReviewPolicyRecord>> {
    if let Some(existing) = ledger.get_task_post_review_policy(&task.id)? {
        return Ok(Some(existing));
    }
    if !effective_strict_review_gate(ledger) {
        return Ok(None);
    }
    let bypass_projects = load_special_bypass_projects(ledger);
    let decision = classify_council_tier_for_project(
        Some(&task.project_id),
        &task.title,
        &task.description,
        &bypass_projects,
    );
    if !matches!(
        decision.stage,
        "security_or_architecture_post_gate" | "high_risk_post_review_gate"
    ) {
        return Ok(None);
    }
    let group = decision.post_review_risk_group.unwrap_or("security");
    let kw = decision.post_review_matched_keyword.unwrap_or("");
    let source = decision.post_review_matched_source.unwrap_or("title");
    let rec = ledger.record_task_post_review_policy(
        crate::diff_guardrail::TaskPostReviewPolicyInput {
            task_id: task.id.clone(),
            project_id: task.project_id.clone(),
            risk_group: group.to_string(),
            matched_keyword: kw.to_string(),
            matched_source: source.to_string(),
            require_cross_family_review: decision.mandatory_cross_family_review,
            exclude_auto_merge: false,
            explanation_ko: crate::diff_guardrail::build_security_arch_policy_explanation_ko(
                group, kw,
            ),
        },
    )?;
    Ok(Some(rec))
}

/// Separated automated self-repair budgets (D-044 Stage 2):
/// - `max_gate_repairs`: mechanical build/test verification failures (default `3`, `V2_GATE_REPAIR_MAX_ATTEMPTS`)
/// - `max_review_repairs`: cross-model independent review rejections (default `1`, `V2_REVIEW_REPAIR_MAX_ATTEMPTS`;
///   a 2nd rejection halts automated repair and escalates to CEO confirmation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairBudgets {
    pub max_gate_repairs: usize,
    pub max_review_repairs: usize,
}

impl RepairBudgets {
    pub fn from_env() -> Self {
        Self {
            max_gate_repairs: crate::core::max_gate_repair_runs_from_env(),
            max_review_repairs: crate::core::max_review_repair_runs_from_env(),
        }
    }

    #[cfg(test)]
    pub fn separated(max_gate_repairs: usize, max_review_repairs: usize) -> Self {
        Self {
            max_gate_repairs,
            max_review_repairs,
        }
    }

    pub fn total_ceiling(self) -> usize {
        self.max_gate_repairs
            .saturating_add(self.max_review_repairs)
    }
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
    run_job_with_repair_budgets(
        ledger,
        job,
        steps,
        slots,
        global_aside_queue(),
        on_stage,
        RepairBudgets::from_env(),
    )
}

fn is_non_retryable_safety_failure(reason: Option<&str>) -> bool {
    let Some(raw) = reason else {
        return false;
    };
    let lower = raw.to_ascii_lowercase();
    [
        "weakening",
        "약화",
        "out of scope",
        "outside allowed",
        "allowed_paths",
        "허용 경로",
        "git history",
        "history rewrite",
        "secret",
        "비밀값",
        "policy_blocked",
        "cancelled",
        "취소",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn deepseek_worker_tools_available() -> bool {
    resolve_provider_with_effort(
        crate::routing::DEEPSEEK_SPECIAL_PROVIDER,
        crate::routing::DEEPSEEK_SPECIAL_MODEL,
        Some(crate::routing::DEEPSEEK_SPECIAL_EFFORT),
    )
    .map(|p| p.capability().supports_tools)
    .unwrap_or(false)
}

fn build_cross_provider_fallback_instruction(
    primary_provider: &str,
    primary_model: &str,
    fallback_note: &str,
    work: &WorkStep,
    is_policy_refusal: bool,
) -> String {
    if is_policy_refusal {
        return format!(
            "## [1-Shot Policy-Aware DeepSeek Fallback]\n\
             - **Switch**: {fallback_note}\n\
             - **Previous primary model**: `{primary_provider}/{primary_model}` (Run `{}`, state: `{}`)\n\n\
             The previous provider stopped due to a provider-side restriction and made no edits. \
             Start cleanly from the base branch in this fresh worktree, execute the CEO's requested \
             code changes directly and completely, run verification checks, and never weaken or delete existing tests.",
            work.run_id, work.final_state
        );
    }
    let reason = work
        .failure_reason
        .as_deref()
        .unwrap_or("previous attempt did not pass verification");
    format!(
        "## [1-Shot Cross-Provider Model Fallback]\n\
         - **Switch**: {fallback_note}\n\
         - **Previous primary model**: `{primary_provider}/{primary_model}` (Run `{}`, state: `{}`)\n\
         - **Previous failure reason**: {reason}\n\n\
         A different AI provider family failed or stalled on this task. \
         Start cleanly from the base branch in this fresh worktree, inspect the root cause carefully, \
         implement the minimal accurate fix so all verification checks pass, and never weaken or delete existing tests.",
        work.run_id, work.final_state
    )
}

#[cfg(test)]
fn run_job_with_aside_queue(
    ledger: &mut Ledger,
    job: &AutopilotJob,
    steps: &dyn AutopilotSteps,
    slots: &dyn EmployeeSlots,
    aside_queue: &AsideQueue,
    on_stage: &dyn Fn(&str, Option<&str>),
    max_repair_attempts: usize,
) -> CoreResult<&'static str> {
    run_job_with_repair_budgets(
        ledger,
        job,
        steps,
        slots,
        aside_queue,
        on_stage,
        RepairBudgets::separated(max_repair_attempts, max_repair_attempts.min(1)),
    )
}

fn run_job_with_repair_budgets(
    ledger: &mut Ledger,
    job: &AutopilotJob,
    steps: &dyn AutopilotSteps,
    slots: &dyn EmployeeSlots,
    aside_queue: &AsideQueue,
    on_stage: &dyn Fn(&str, Option<&str>),
    repair_budgets: RepairBudgets,
) -> CoreResult<&'static str> {
    let task = ledger
        .get_task(&job.task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {}", job.task_id)))?;
    let task_id = task.id.as_str();
    let project_id = task.project_id.as_str();
    let manual_conflict_run_id = take_conflict_rebase_target(task_id);
    let uses_aside = task_uses_aside_browser(&task.title, &task.description);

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

    // 0. Pre-flight check before spending tokens on any model call.
    if manual_conflict_run_id.is_none() {
        if let Some(reason) = steps.preflight(ledger, task_id, job)? {
            return stop(ledger, task_id, project_id, "preflight", reason);
        }
    }

    // 1. Single-orchestrator pre-coding classification & approval (no 3-way council / MoA).
    let bypass_projects = load_special_bypass_projects(ledger);
    let final_tier_decision = classify_council_tier_for_project(
        Some(project_id),
        &task.title,
        &task.description,
        &bypass_projects,
    );
    if !job.plan_only
        && matches!(
            final_tier_decision.stage,
            "security_or_architecture_post_gate" | "high_risk_post_review_gate"
        )
    {
        let _ = ensure_security_arch_post_review_policy(ledger, &task)?;
    }
    let is_special_bypass = final_tier_decision.stage == "special_automation_bypass";
    let special_bypass_reason: Option<String> =
        is_special_bypass.then(|| final_tier_decision.reason.clone());

    if job.plan_only {
        let plan_uses_aside = uses_aside || project_id.eq_ignore_ascii_case("hometax-vault");
        let consult_actor_id = if let Ok(Some(project)) = ledger.get_project(project_id) {
            resolve_consult_executor_id(
                ledger,
                &task,
                &project,
                job.assign_to.as_deref(),
                plan_uses_aside,
            )
        } else {
            "elvin".to_string()
        };
        let aside_guard = match acquire_aside_slot_if_needed(
            plan_uses_aside,
            aside_queue,
            ledger,
            task_id,
            project_id,
            Some(consult_actor_id.as_str()),
            "consult",
            on_stage,
        )? {
            AsideAcquireOutcome::Cancelled => return Ok(EVENT_STOPPED),
            AsideAcquireOutcome::NotNeeded => None,
            AsideAcquireOutcome::Acquired(guard) => Some(guard),
        };
        on_stage(STAGE_CONSULT, Some(consult_actor_id.as_str()));
        record(
            ledger,
            task_id,
            project_id,
            None,
            EVENT_COUNCIL_STARTED,
            json!({
                "plan_only": true,
                "council_tier": final_tier_decision.tier.as_str(),
                "council_tier_number": final_tier_decision.tier_number,
                "council_tier_label_ko": final_tier_decision.tier.label_ko(),
            }),
        )?;
        let consult_opt = match steps.consult(ledger, task_id) {
            Ok(opt) => opt,
            Err(err) => {
                drop(aside_guard);
                if is_task_cancelled(task_id) {
                    return Ok(EVENT_STOPPED);
                }
                return stop(ledger, task_id, project_id, STAGE_CONSULT, err.to_string());
            }
        };
        drop(aside_guard);
        if is_task_cancelled(task_id) {
            return Ok(EVENT_STOPPED);
        }
        let report_ko = consult_opt.unwrap_or_else(|| {
            "요청하신 내용을 정리했습니다. 추가 질문이나 실행 지시가 있으면 아래에 적어 보내 주세요."
                .to_string()
        });
        record(
            ledger,
            task_id,
            project_id,
            None,
            EVENT_COUNCIL_FINISHED,
            json!({
                "session_id": Value::Null,
                "decision": "consult",
                "proceed": true,
                "plan_only": true,
                "council_tier": final_tier_decision.tier.as_str(),
                "council_tier_number": final_tier_decision.tier_number,
                "council_tier_label_ko": final_tier_decision.tier.label_ko(),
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
                "employee_id": consult_actor_id.as_str(),
                "final_state": "consult_completed",
                "plan_only": true,
                "session_id": Value::Null,
                "decision": "consult",
                "council_tier": final_tier_decision.tier.as_str(),
                "council_tier_number": final_tier_decision.tier_number,
                "council_tier_label_ko": final_tier_decision.tier.label_ko(),
                "report_ko": report_ko
            }),
        )?;
        if let Some(ref master_id) = task.parent_task_id {
            let _ = maybe_aggregate_master_task(ledger, master_id, !cfg!(test));
        }
        return Ok(EVENT_FINISHED);
    }

    if manual_conflict_run_id.is_none() && task.state != "ready" {
        let tier_decision = &final_tier_decision;
        let session = match ledger.record_elvin_solo_approval(task_id) {
            Ok(session) => session,
            Err(err) => return stop(ledger, task_id, project_id, STAGE_PREPARE, err.to_string()),
        };
        let mode_label = if is_special_bypass {
            "elvin_special_bypass"
        } else if job.solo {
            "elvin_solo"
        } else {
            "direct_autopilot"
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
                "mode": mode_label,
                "bypass_reason": if is_special_bypass { special_bypass_reason.clone() } else { None },
                "fast_track": true,
                "direct_autopilot": true,
                "proceed": true,
                "council_tier": tier_decision.tier.as_str(),
                "council_tier_number": tier_decision.tier_number,
                "council_tier_label_ko": tier_decision.tier.label_ko(),
                "classifier_skip": tier_decision.skip,
                "classifier_stage": tier_decision.stage,
                "classifier_reason": tier_decision.reason,
                "mandatory_cross_family_review": tier_decision.mandatory_cross_family_review,
                "exclude_auto_merge": tier_decision.exclude_auto_merge,
                "post_review_risk_group": tier_decision.post_review_risk_group,
            }),
        )?;
    }

    // 2. Elvin hands it to an employee.
    let assignment = ledger.get_active_assignment(project_id, Some(task_id))?;
    let mut special_bypass_assigned = false;
    let project_for_fallback = ledger.get_project(project_id).ok().flatten();
    let employee_id = match (&job.assign_to, &assignment) {
        (Some(direct), _) => direct.clone(),
        (None, _) => {
            if is_special_bypass {
                if let Some(bypass_emp) =
                    resolve_special_bypass_assignee(ledger, &task, assignment.as_ref())?
                {
                    special_bypass_assigned = true;
                    bypass_emp
                } else if let Some(a) = &assignment {
                    a.employee_id.clone()
                } else if let Some(role_emp) =
                    resolve_role_fallback_employee(ledger, &task, project_for_fallback.as_ref())
                {
                    role_emp
                } else {
                    return stop(
                        ledger,
                        task_id,
                        project_id,
                        "dispatch",
                        "this project has no assigned employee; assign one in the roster first"
                            .to_string(),
                    );
                }
            } else if let Some(a) = &assignment {
                a.employee_id.clone()
            } else if let Some(role_emp) =
                resolve_role_fallback_employee(ledger, &task, project_for_fallback.as_ref())
            {
                role_emp
            } else {
                return stop(
                    ledger,
                    task_id,
                    project_id,
                    "dispatch",
                    "this project has no assigned employee; assign one in the roster first"
                        .to_string(),
                );
            }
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
            "special_bypass_assigned": special_bypass_assigned,
            "provider": route.provider_id,
            "model": route.model_id,
            "effort": route.effort,
            "design_tier": route.design_tier.as_str(),
            "auto_effort": route.auto_effort_used,
            "quota_fallback_from": route.quota_fallback_from,
            "routing_summary_ko": route.summary_ko()
        }),
    )?;

    if is_task_cancelled(task_id) {
        return Ok(EVENT_STOPPED);
    }

    // 2.5. Stage 4 (`D-046`) Blueprint Preparation:
    // - Path A (`path_a_chat`): already recorded during chat intake -> zero extra wait.
    // - Path B (`path_b_readonly`): coding task registered without a blueprint -> 30-45s read-only
    //   blueprint generation. On failure/timeout, records `"도면 없음"` (`no_blueprint`), forces
    //   mandatory cross-family review (`require_cross_family_review = true`), and proceeds immediately.
    if manual_conflict_run_id.is_none() && !uses_aside {
        if let Some(existing_bp) = ledger.get_latest_task_blueprint(task_id)? {
            record(
                ledger,
                task_id,
                project_id,
                None,
                EVENT_BLUEPRINT_READY,
                json!({
                    "blueprint_id": existing_bp.id,
                    "revision": existing_bp.revision,
                    "source_path": existing_bp.source_path,
                    "verification_status": existing_bp.verification_status,
                    "unverified_count": existing_bp.unverified_items.len(),
                    "require_cross_family_review": existing_bp.require_cross_family_review,
                    "extra_wait": false,
                }),
            )?;
        } else {
            let bp_timeout = crate::blueprint::blueprint_timeout_seconds_from_env();
            match steps.generate_blueprint(ledger, task_id, bp_timeout)? {
                BlueprintStepOutcome::NotConfigured => {}
                BlueprintStepOutcome::Generated(draft) => {
                    let saved = ledger.record_verified_task_blueprint(
                        task_id,
                        crate::blueprint::SOURCE_PATH_B_READONLY,
                        &draft,
                        None,
                        "elvin",
                    )?;
                    record(
                        ledger,
                        task_id,
                        project_id,
                        None,
                        EVENT_BLUEPRINT_READY,
                        json!({
                            "blueprint_id": saved.id,
                            "revision": saved.revision,
                            "source_path": saved.source_path,
                            "verification_status": saved.verification_status,
                            "unverified_count": saved.unverified_items.len(),
                            "require_cross_family_review": saved.require_cross_family_review,
                            "timeout_seconds": bp_timeout,
                        }),
                    )?;
                }
                BlueprintStepOutcome::Failed(reason) => {
                    let saved = ledger.record_no_blueprint_fallback(task_id, &reason, "elvin")?;
                    record(
                        ledger,
                        task_id,
                        project_id,
                        None,
                        EVENT_BLUEPRINT_NO_BLUEPRINT,
                        json!({
                            "blueprint_id": saved.id,
                            "revision": saved.revision,
                            "source_path": saved.source_path,
                            "verification_status": saved.verification_status,
                            "require_cross_family_review": true,
                            "timeout_seconds": bp_timeout,
                            "reason": reason,
                        }),
                    )?;
                }
            }
        }
    }

    if is_task_cancelled(task_id) {
        return Ok(EVENT_STOPPED);
    }
    let outcome = if let Some(existing_run_id) = manual_conflict_run_id {
        let preserved = ledger
            .list_artifacts_for_run(&existing_run_id)
            .ok()
            .and_then(|arts| {
                arts.into_iter().rev().find_map(|a| {
                    serde_json::from_str::<Value>(&a.fixture_payload_json)
                        .ok()
                        .and_then(|v| {
                            v.get("preserved_commit")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        })
                })
            });
        Ok(WorkStep {
            run_id: existing_run_id,
            final_state: "ready_for_human_merge".to_string(),
            failure_reason: None,
            preserved_commit: preserved,
            repair_feedback: None,
        })
    } else {
        // 3. The employee works, once the Aside queue (if needed) and one parallel slot are free.
        let aside_guard = match acquire_aside_slot_if_needed(
            uses_aside,
            aside_queue,
            ledger,
            task_id,
            project_id,
            Some(&employee.id),
            "work",
            on_stage,
        )? {
            AsideAcquireOutcome::Cancelled => return Ok(EVENT_STOPPED),
            AsideAcquireOutcome::NotNeeded => None,
            AsideAcquireOutcome::Acquired(guard) => Some(guard),
        };
        on_stage("waiting", Some(&employee.id));
        let slot = SlotGuard::take(slots, &employee.id);
        if is_task_cancelled(task_id) {
            drop(slot);
            drop(aside_guard);
            return Ok(EVENT_STOPPED);
        }
        on_stage("work", Some(&employee.id));
        let res = steps.work(ledger, task_id, &employee, route_assignment);
        drop(slot);
        drop(aside_guard);
        res
    };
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
        Ok(mut work) => {
            // 3.1. Stage 4 (`D-046`) Zero-Penalty `[[V2_BLUEPRINT_MISMATCH]]` Return Loop:
            // When the Worker reports a fundamental blueprint mismatch without editing files,
            // it does NOT consume `gate_repair_attempts` or `review_repair_attempts`; Elvin
            // revises the blueprint from the Worker's verified code facts and re-dispatches.
            let mut blueprint_mismatch_rounds = 0usize;
            let max_blueprint_mismatch_rounds =
                crate::blueprint::blueprint_mismatch_max_rounds_from_env();
            while !uses_aside
                && blueprint_mismatch_rounds < max_blueprint_mismatch_rounds
                && work.final_state == "failed"
                && crate::blueprint::is_blueprint_mismatch_failure_reason(
                    work.failure_reason.as_deref(),
                )
            {
                if is_task_cancelled(task_id) {
                    return Ok(EVENT_STOPPED);
                }
                let mismatch_detail = crate::blueprint::extract_blueprint_mismatch_detail(
                    work.failure_reason.as_deref(),
                );
                let bp_timeout = crate::blueprint::blueprint_timeout_seconds_from_env();
                let revised_bp_markdown = match steps.revise_blueprint_on_mismatch(
                    ledger,
                    task_id,
                    &mismatch_detail,
                    bp_timeout,
                )? {
                    BlueprintStepOutcome::NotConfigured => break,
                    BlueprintStepOutcome::Generated(revised_draft) => {
                        let saved = ledger.record_verified_task_blueprint(
                            task_id,
                            crate::blueprint::SOURCE_MISMATCH_REVISION,
                            &revised_draft,
                            None,
                            "elvin",
                        )?;
                        saved.rendered_markdown
                    }
                    BlueprintStepOutcome::Failed(err_reason) => {
                        let saved = ledger.record_no_blueprint_fallback(
                            task_id,
                            &format!("도면 불일치 재작성 실패: {err_reason}"),
                            "elvin",
                        )?;
                        saved.rendered_markdown
                    }
                };
                blueprint_mismatch_rounds += 1;
                let prev_run_link = ledger.get_run(&work.run_id)?.map(|r| r.id);
                record(
                    ledger,
                    task_id,
                    project_id,
                    prev_run_link.as_deref(),
                    EVENT_BLUEPRINT_MISMATCH,
                    json!({
                        "round": blueprint_mismatch_rounds,
                        "max_rounds": max_blueprint_mismatch_rounds,
                        "employee_id": employee.id,
                        "previous_run_id": work.run_id,
                        "counts_toward_failure_budget": false,
                        "worker_mismatch_report": mismatch_detail,
                    }),
                )?;
                on_stage("waiting", Some(&employee.id));
                let rev_slot = SlotGuard::take(slots, &employee.id);
                if is_task_cancelled(task_id) {
                    drop(rev_slot);
                    return Ok(EVENT_STOPPED);
                }
                on_stage("work", Some(&employee.id));
                let re_instruction = format!(
                    "[Blueprint Revised by Elvin — Round {blueprint_mismatch_rounds}/{max_blueprint_mismatch_rounds} (Zero Failure Penalty)]\n\
                     {revised_bp_markdown}\n\n\
                     [직전 워커 코드 확인 사실]\n\
                     {mismatch_detail}\n\n\
                     수정된 도면과 실제 저장소 코드를 바탕으로 구속 목표(대표 원문·합격 기준)를 구현하세요."
                );
                let rev_outcome = steps.repair_work(
                    ledger,
                    task_id,
                    &employee,
                    route_assignment,
                    &work.run_id,
                    &re_instruction,
                );
                drop(rev_slot);
                if is_task_cancelled(task_id) {
                    return Ok(EVENT_STOPPED);
                }
                match rev_outcome {
                    Ok(Some(next_work)) => {
                        work = next_work;
                    }
                    Ok(None) => break,
                    Err(err) => {
                        return stop(ledger, task_id, project_id, "work", err.to_string());
                    }
                }
            }

            let is_no_changes_failure = work.final_state == "failed"
                && work.failure_reason.as_deref().is_some_and(|r| {
                    r.starts_with("worker produced no file changes inside worktree")
                });
            if !uses_aside && is_no_changes_failure && !has_auto_reroute_tag(&task.description) {
                if let Some(rerouted_event) =
                    try_autonomous_cross_project_reroute(ledger, &task, &employee, &work, steps)?
                {
                    return Ok(rerouted_event);
                }
            }

            // 3.5. Automated Worker Self-Repair Loop with separated gate vs review budgets (D-044):
            // - Mechanical gate failure (`verification_failed`): up to `max_gate_repairs` (default 3).
            // - Independent review rejection (`independent_review_failed`): up to `max_review_repairs` (default 1);
            //   a 2nd rejection stops automatic progress and leaves the verified queued run for CEO decision.
            // Never re-run Aside / browser tasks automatically: side-effectful browser actions
            // (login, posting, form submission) may have already occurred during attempt 1.
            let mut self_repair_attempts = 0usize;
            let mut gate_repair_attempts = 0usize;
            let mut review_repair_attempts = 0usize;
            let mut review_second_rejection_escalated = false;
            let total_repair_ceiling = repair_budgets.total_ceiling();
            if !uses_aside && worker_self_repair_enabled_from_env() && total_repair_ceiling > 0 {
                for _ in 0..total_repair_ceiling {
                    if is_task_cancelled(task_id) {
                        return Ok(EVENT_STOPPED);
                    }
                    let Some(feedback) = work.repair_feedback.take() else {
                        break;
                    };
                    let is_review_trigger = feedback.trigger == "independent_review_failed";
                    let (within_budget, category_attempt, category_max) = if is_review_trigger {
                        (
                            review_repair_attempts < repair_budgets.max_review_repairs,
                            review_repair_attempts + 1,
                            repair_budgets.max_review_repairs,
                        )
                    } else {
                        (
                            gate_repair_attempts < repair_budgets.max_gate_repairs,
                            gate_repair_attempts + 1,
                            repair_budgets.max_gate_repairs,
                        )
                    };
                    if !within_budget {
                        if is_review_trigger {
                            review_second_rejection_escalated = true;
                        }
                        break;
                    }
                    let can_supersede = if is_review_trigger {
                        match ledger.get_run(&work.run_id)? {
                            Some(_) => ledger
                                .supersede_queued_run_for_repair(&work.run_id, &feedback.summary)
                                .is_ok(),
                            None => true,
                        }
                    } else {
                        true
                    };
                    if !can_supersede {
                        break;
                    }
                    let next_total_attempt = self_repair_attempts + 1;
                    let prev_run_link = ledger.get_run(&work.run_id)?.map(|r| r.id);
                    record(
                        ledger,
                        task_id,
                        project_id,
                        prev_run_link.as_deref(),
                        EVENT_SELF_REPAIR,
                        json!({
                            "attempt": next_total_attempt,
                            "max_attempts": total_repair_ceiling,
                            "category_attempt": category_attempt,
                            "category_max_attempts": category_max,
                            "gate_repair_attempts": gate_repair_attempts,
                            "review_repair_attempts": review_repair_attempts,
                            "employee_id": employee.id,
                            "previous_run_id": work.run_id,
                            "trigger": feedback.trigger,
                            "reason": feedback.summary,
                        }),
                    )?;
                    let repair_aside_guard = match acquire_aside_slot_if_needed(
                        uses_aside,
                        aside_queue,
                        ledger,
                        task_id,
                        project_id,
                        Some(&employee.id),
                        "self_repair",
                        on_stage,
                    )? {
                        AsideAcquireOutcome::Cancelled => return Ok(EVENT_STOPPED),
                        AsideAcquireOutcome::NotNeeded => None,
                        AsideAcquireOutcome::Acquired(guard) => Some(guard),
                    };
                    on_stage("waiting", Some(&employee.id));
                    let repair_slot = SlotGuard::take(slots, &employee.id);
                    if is_task_cancelled(task_id) {
                        drop(repair_slot);
                        drop(repair_aside_guard);
                        return Ok(EVENT_STOPPED);
                    }
                    on_stage("work", Some(&employee.id));
                    let budget_tag = if is_review_trigger {
                        format!("Review-Repair {category_attempt}/{category_max}")
                    } else {
                        format!("Gate-Repair {category_attempt}/{category_max}")
                    };
                    let numbered_instruction = format!(
                        "[Self-Repair Attempt {next_total_attempt}/{total_repair_ceiling} ({budget_tag})]\n{}",
                        feedback.repair_instruction
                    );
                    let repair_outcome = steps.repair_work(
                        ledger,
                        task_id,
                        &employee,
                        route_assignment,
                        &work.run_id,
                        &numbered_instruction,
                    );
                    drop(repair_slot);
                    drop(repair_aside_guard);
                    if is_task_cancelled(task_id) {
                        return Ok(EVENT_STOPPED);
                    }
                    match repair_outcome {
                        Ok(Some(repaired_work)) => {
                            self_repair_attempts = next_total_attempt;
                            if is_review_trigger {
                                review_repair_attempts += 1;
                            } else {
                                gate_repair_attempts += 1;
                            }
                            work = repaired_work;
                        }
                        Ok(None) => break,
                        Err(err) => {
                            return stop(ledger, task_id, project_id, "work", err.to_string());
                        }
                    }
                }
                // If the loop exited because total_repair_ceiling was exhausted and the final
                // verified run STILL holds an independent review rejection, mark escalation.
                if work
                    .repair_feedback
                    .as_ref()
                    .is_some_and(|fb| fb.trigger == "independent_review_failed")
                {
                    review_second_rejection_escalated = true;
                    work.repair_feedback = None;
                }
            }
            let self_repaired = self_repair_attempts > 0;

            // 3.6. 1-Shot Cross-Provider Model Fallback (D-042):
            // If the primary provider still ended `failed` or `blocked` after bounded self-repair
            // (and not due to safety/policy/weakening/cancellation), switch ONCE to a different
            // provider family so a single model's blind spot or stall does not block the task.
            let mut cross_provider_fallback_used = false;
            let mut fallback_from_provider: Option<String> = None;
            let mut fallback_to_provider: Option<String> = None;
            let mut fallback_to_model: Option<String> = None;
            if !is_task_cancelled(task_id)
                && !uses_aside
                && crate::routing::cross_provider_retry_fallback_enabled_from_env()
                && steps.supports_cross_provider_fallback()
                && matches!(work.final_state.as_str(), "failed" | "blocked")
                && !is_non_retryable_safety_failure(work.failure_reason.as_deref())
            {
                let has_unacked_weakening = ledger
                    .check_weakening_status(&work.run_id)
                    .ok()
                    .is_some_and(|w| w.approval_blocked || !w.findings.is_empty());
                if !has_unacked_weakening {
                    let is_policy_refusal = crate::routing::is_worker_policy_refusal_failure(
                        &work.final_state,
                        work.failure_reason.as_deref(),
                    );
                    if let Some((fb_prov, fb_model, fb_eff, fb_note)) =
                        crate::routing::resolve_policy_aware_cross_provider_fallback(
                            &route.provider_id,
                            &route.effort,
                            route.design_tier,
                            is_policy_refusal,
                            is_special_bypass,
                            deepseek_worker_tools_available(),
                        )
                    {
                        let prev_run_link = ledger.get_run(&work.run_id)?.map(|r| r.id);
                        record(
                            ledger,
                            task_id,
                            project_id,
                            prev_run_link.as_deref(),
                            EVENT_MODEL_FALLBACK,
                            json!({
                                "employee_id": employee.id,
                                "previous_run_id": work.run_id,
                                "previous_state": work.final_state,
                                "previous_reason": work.failure_reason,
                                "from_provider": route.provider_id,
                                "from_model": route.model_id,
                                "to_provider": fb_prov,
                                "to_model": fb_model,
                                "to_effort": fb_eff,
                                "policy_refusal_fallback": is_policy_refusal,
                                "special_bypass_fallback": is_special_bypass,
                                "note_ko": fb_note,
                            }),
                        )?;
                        let fb_instruction = build_cross_provider_fallback_instruction(
                            &route.provider_id,
                            &route.model_id,
                            &fb_note,
                            &work,
                            is_policy_refusal,
                        );
                        let fb_aside_guard = match acquire_aside_slot_if_needed(
                            uses_aside,
                            aside_queue,
                            ledger,
                            task_id,
                            project_id,
                            Some(&employee.id),
                            "model_fallback",
                            on_stage,
                        )? {
                            AsideAcquireOutcome::Cancelled => return Ok(EVENT_STOPPED),
                            AsideAcquireOutcome::NotNeeded => None,
                            AsideAcquireOutcome::Acquired(guard) => Some(guard),
                        };
                        on_stage("waiting", Some(&employee.id));
                        let fb_slot = SlotGuard::take(slots, &employee.id);
                        if is_task_cancelled(task_id) {
                            drop(fb_slot);
                            drop(fb_aside_guard);
                            return Ok(EVENT_STOPPED);
                        }
                        on_stage("work", Some(&employee.id));
                        let fb_outcome = steps.fallback_work(
                            ledger,
                            task_id,
                            &employee,
                            route_assignment,
                            &work.run_id,
                            &fb_prov,
                            &fb_model,
                            &fb_eff,
                            &fb_instruction,
                        );
                        drop(fb_slot);
                        drop(fb_aside_guard);
                        if is_task_cancelled(task_id) {
                            return Ok(EVENT_STOPPED);
                        }
                        match fb_outcome {
                            Ok(Some(mut fb_work)) => {
                                // Strictly 1-shot: never loop further after the cross-provider fallback.
                                fb_work.repair_feedback = None;
                                cross_provider_fallback_used = true;
                                fallback_from_provider = Some(route.provider_id.clone());
                                fallback_to_provider = Some(fb_prov);
                                fallback_to_model = Some(fb_model);
                                work = fb_work;
                            }
                            Ok(None) => {}
                            Err(err) => {
                                return stop(ledger, task_id, project_id, "work", err.to_string());
                            }
                        }
                    }
                }
            }

            // 4. Verified work merges by itself; on a git merge conflict against newer commits on
            //    the base branch, automatically rebase onto latest base, re-verify, supersede the
            //    old conflicted run, and retry merge (capped at `V2_CONFLICT_REBASE_MAX_ATTEMPTS`).
            let mut conflict_rebase_attempts = 0usize;
            let max_conflict_rebase_attempts = conflict_rebase_max_attempts_from_env();
            let merge = if work.final_state == "ready_for_human_merge" {
                loop {
                    if is_task_cancelled(task_id) {
                        return Ok(EVENT_STOPPED);
                    }
                    on_stage("merge", Some(&employee.id));
                    let pre_gate_err = if effective_strict_review_gate(ledger) {
                        ledger
                            .require_check_weakenings_acknowledged(&work.run_id)
                            .and_then(|()| {
                                ledger.require_person_when_review_did_not_pass(
                                    &work.run_id,
                                    AUTO_MERGE_ACTOR,
                                )
                            })
                            .and_then(|()| {
                                ledger.require_person_for_task_post_review_policy(
                                    task_id,
                                    &work.run_id,
                                    AUTO_MERGE_ACTOR,
                                )
                            })
                    } else {
                        Ok(())
                    };
                    let merge_attempt = match pre_gate_err {
                        Err(err) => Err(err),
                        Ok(()) => steps.merge(ledger, &work.run_id),
                    };
                    match merge_attempt {
                        Ok(m) => {
                            break json!({
                                "status": "merged",
                                "merge_commit": m.merge_commit,
                                "conflict_rebased": conflict_rebase_attempts > 0,
                                "conflict_rebase_attempts": conflict_rebase_attempts
                            });
                        }
                        Err(err) => {
                            let reason = err.to_string();
                            let kind = merge_problem_kind(&reason);
                            if matches!(kind, "conflict" | "post_merge_gate_failed")
                                && conflict_rebase_attempts < max_conflict_rebase_attempts
                                && !is_task_cancelled(task_id)
                            {
                                conflict_rebase_attempts += 1;
                                let prev_run_link = ledger.get_run(&work.run_id)?.map(|r| r.id);
                                record(
                                    ledger,
                                    task_id,
                                    project_id,
                                    prev_run_link.as_deref(),
                                    EVENT_CONFLICT_REBASE,
                                    json!({
                                        "attempt": conflict_rebase_attempts,
                                        "max_attempts": max_conflict_rebase_attempts,
                                        "employee_id": employee.id,
                                        "previous_run_id": work.run_id,
                                        "reason": reason
                                    }),
                                )?;
                                let rebase_instruction = build_conflict_rebase_instruction(
                                    ledger,
                                    task_id,
                                    &work,
                                    &reason,
                                    conflict_rebase_attempts,
                                    max_conflict_rebase_attempts,
                                );
                                on_stage("waiting", Some(&employee.id));
                                let rebase_slot = SlotGuard::take(slots, &employee.id);
                                if is_task_cancelled(task_id) {
                                    drop(rebase_slot);
                                    return Ok(EVENT_STOPPED);
                                }
                                on_stage("conflict_rebase", Some(&employee.id));
                                let rebase_outcome = steps.repair_work(
                                    ledger,
                                    task_id,
                                    &employee,
                                    route_assignment,
                                    &work.run_id,
                                    &rebase_instruction,
                                );
                                drop(rebase_slot);
                                if is_task_cancelled(task_id) {
                                    return Ok(EVENT_STOPPED);
                                }
                                match rebase_outcome {
                                    Ok(Some(mut rebased_work)) => {
                                        // Allow 1 bounded self-repair pass if the rebased attempt
                                        // hit a minor compiler/test mismatch on latest main.
                                        if rebased_work.final_state != "ready_for_human_merge"
                                            && worker_self_repair_enabled_from_env()
                                            && repair_budgets.max_gate_repairs > 0
                                        {
                                            if let Some(fb) = rebased_work.repair_feedback.take() {
                                                let fix_instr = format!(
                                                    "[Conflict Rebase Verification Fix]\n{}",
                                                    fb.repair_instruction
                                                );
                                                on_stage("waiting", Some(&employee.id));
                                                let fix_slot = SlotGuard::take(slots, &employee.id);
                                                if is_task_cancelled(task_id) {
                                                    drop(fix_slot);
                                                    return Ok(EVENT_STOPPED);
                                                }
                                                on_stage("conflict_rebase", Some(&employee.id));
                                                let fix_res = steps.repair_work(
                                                    ledger,
                                                    task_id,
                                                    &employee,
                                                    route_assignment,
                                                    &rebased_work.run_id,
                                                    &fix_instr,
                                                );
                                                drop(fix_slot);
                                                if is_task_cancelled(task_id) {
                                                    return Ok(EVENT_STOPPED);
                                                }
                                                if let Ok(Some(fixed)) = fix_res {
                                                    rebased_work = fixed;
                                                }
                                            }
                                        }
                                        if rebased_work.final_state == "ready_for_human_merge" {
                                            // Only supersede the old conflicted branch AFTER the
                                            // new conflict-rebased run has passed verification.
                                            if ledger.get_run(&work.run_id)?.is_some() {
                                                let _ = ledger.supersede_run_for_conflict_rebase(
                                                    &work.run_id,
                                                    &format!(
                                                        "superseded by conflict-rebased run {}",
                                                        rebased_work.run_id
                                                    ),
                                                );
                                            }
                                            work = rebased_work;
                                            continue;
                                        }
                                        // Rebase did not pass verification; preserve the original
                                        // verified branch and escalate to the CEO cleanly.
                                        let rebase_note = rebased_work
                                            .failure_reason
                                            .as_deref()
                                            .unwrap_or("rebased run did not pass verification");
                                        break json!({
                                            "status": "needs_ceo",
                                            "kind": kind,
                                            "reason": format!(
                                                "{reason} (자동 리베이스 {conflict_rebase_attempts}차 검증 실패: {rebase_note})"
                                            ),
                                            "conflict_rebase_attempts": conflict_rebase_attempts
                                        });
                                    }
                                    Ok(None) => {
                                        break json!({
                                            "status": "needs_ceo",
                                            "kind": kind,
                                            "reason": reason
                                        });
                                    }
                                    Err(rebase_err) => {
                                        break json!({
                                            "status": "needs_ceo",
                                            "kind": kind,
                                            "reason": format!(
                                                "{reason} (자동 리베이스 실행 오류: {rebase_err})"
                                            ),
                                            "conflict_rebase_attempts": conflict_rebase_attempts
                                        });
                                    }
                                }
                            }
                            break json!({
                                "status": "needs_ceo",
                                "kind": kind,
                                "reason": reason,
                                "conflict_rebase_attempts": conflict_rebase_attempts
                            });
                        }
                    }
                }
            } else if work.final_state == "completed" {
                json!({ "status": "no_changes_needed" })
            } else {
                json!({ "status": "not_verified" })
            };
            let conflict_rebased =
                conflict_rebase_attempts > 0 && merge.get("status") == Some(&json!("merged"));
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
                    "self_repaired": self_repaired,
                    "self_repair_attempts": self_repair_attempts,
                    "gate_repair_attempts": gate_repair_attempts,
                    "review_repair_attempts": review_repair_attempts,
                    "review_second_rejection_escalated": review_second_rejection_escalated,
                    "cross_provider_fallback_used": cross_provider_fallback_used,
                    "fallback_from_provider": fallback_from_provider,
                    "fallback_to_provider": fallback_to_provider,
                    "fallback_to_model": fallback_to_model,
                    "conflict_rebased": conflict_rebased,
                    "conflict_rebase_attempts": conflict_rebase_attempts,
                    "council_tier": final_tier_decision.tier.as_str(),
                    "council_tier_number": final_tier_decision.tier_number,
                    "council_tier_label_ko": final_tier_decision.tier.label_ko(),
                    "merge": merge
                }),
            )?;
            if let Some(ref linked_run_id) = run_link {
                let _ = ledger.record_run_receipt_event(linked_run_id, ACTOR);
                let _ = ledger.record_run_model_evaluation(linked_run_id, ACTOR);
                if task.parent_task_id.is_none()
                    && !cfg!(test)
                    && crate::channels::telegram_run_receipt_enabled_from_env()
                {
                    let tg_cfg = crate::channels::TelegramBotConfig::from_env();
                    if !tg_cfg.allowed_chat_ids.is_empty() {
                        let _ = ledger.enqueue_run_receipt_notifications(
                            linked_run_id,
                            &tg_cfg.allowed_chat_ids,
                        );
                    }
                }
            }
            if let Some(ref master_id) = task.parent_task_id {
                let _ = maybe_aggregate_master_task(ledger, master_id, !cfg!(test));
            }
            crate::live_stream::close_done(task_id, "");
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
    /// The council tier of the task (`tier1_direct`, `tier2_advisory`, `tier3_full_council`),
    /// taken from the newest event of the task that carried one. Only some events carry it, so
    /// `detail` alone loses it as soon as a later event (dispatch, blueprint) arrives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub council_tier: Option<String>,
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
    let mut tiers: HashMap<String, String> = HashMap::new();
    for row in rows {
        let (task_id, project_id, event_type, payload, at) = row?;
        let detail = serde_json::from_str::<Value>(&payload)
            .ok()
            .and_then(|v| v.get("detail").cloned())
            .unwrap_or(Value::Null);
        if !last.contains_key(&task_id) {
            order.push(task_id.clone());
        }
        // A new queue entry starts a new attempt: its tier is decided again.
        if event_type == EVENT_QUEUED {
            tiers.remove(&task_id);
        }
        if let Some(tier) = detail.get("council_tier").and_then(Value::as_str) {
            tiers.insert(task_id.clone(), tier.to_string());
        }
        let council_tier = tiers.get(&task_id).cloned();
        last.insert(
            task_id.clone(),
            TaskProgress {
                task_id,
                project_id,
                event_type,
                detail,
                at,
                council_tier,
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
           AND COALESCE(t.task_kind, 'standard') <> 'master'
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

// ---- Aside sequential queue (FIFO) ---------------------------------------------------

/// One active or queued task waiting to operate the single live Aside Browser session (D-042).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AsideQueueEntry {
    pub task_id: String,
    pub employee_id: Option<String>,
    pub stage: String,
}

/// Read-only snapshot of the Aside Browser sequential queue for `/api/v1/autopilot` and `/api/v1/aside/status`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct AsideQueueStatus {
    pub active: Option<AsideQueueEntry>,
    pub waiting: Vec<AsideQueueEntry>,
    pub waiting_count: usize,
}

#[derive(Default)]
struct AsideQueueState {
    active: Option<AsideQueueEntry>,
    waiting: VecDeque<AsideQueueEntry>,
}

/// Strict FIFO sequential queue ensuring at most ONE task controls the live Aside Browser
/// desktop session at a time while non-Aside tasks continue executing in parallel.
pub struct AsideQueue {
    inner: Mutex<AsideQueueState>,
    freed: Condvar,
}

impl Default for AsideQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl AsideQueue {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(AsideQueueState::default()),
            freed: Condvar::new(),
        }
    }

    /// Acquires exclusive ownership of the Aside Browser in strict FIFO order.
    /// Calls `on_wait(queue_position)` (1-based) outside the queue mutex whenever the task
    /// must wait behind another active Aside task. Returns `None` if cancelled while waiting.
    pub fn acquire<'a>(
        &'a self,
        task_id: &str,
        employee_id: Option<&str>,
        stage: &str,
        on_wait: impl FnOnce(usize),
    ) -> Option<AsideQueueGuard<'a>> {
        if is_task_cancelled(task_id) {
            return None;
        }
        let entry = AsideQueueEntry {
            task_id: task_id.to_string(),
            employee_id: employee_id.map(str::to_string),
            stage: stage.to_string(),
        };
        let wait_position = {
            let Ok(mut state) = self.inner.lock() else {
                return None;
            };
            if is_task_cancelled(task_id) {
                return None;
            }
            if state.active.is_none() && state.waiting.is_empty() {
                state.active = Some(entry);
                return Some(AsideQueueGuard {
                    queue: self,
                    task_id: task_id.to_string(),
                });
            }
            state.waiting.push_back(entry);
            state.waiting.len()
        };

        // Run caller hook (stage update / ledger event) without holding the Aside queue lock.
        on_wait(wait_position);

        let Ok(mut state) = self.inner.lock() else {
            return None;
        };
        loop {
            if is_task_cancelled(task_id) {
                state.waiting.retain(|e| e.task_id != task_id);
                drop(state);
                self.freed.notify_all();
                return None;
            }
            let is_front = state
                .waiting
                .front()
                .is_some_and(|front| front.task_id == task_id);
            if state.active.is_none() && is_front {
                let popped = state.waiting.pop_front();
                state.active = popped;
                return Some(AsideQueueGuard {
                    queue: self,
                    task_id: task_id.to_string(),
                });
            }
            state = match self.freed.wait(state) {
                Ok(guard) => guard,
                Err(_) => return None,
            };
        }
    }

    pub fn wake_all(&self) {
        let _guard = self.inner.lock();
        self.freed.notify_all();
    }

    pub fn snapshot(&self) -> AsideQueueStatus {
        match self.inner.lock() {
            Ok(state) => AsideQueueStatus {
                active: state.active.clone(),
                waiting_count: state.waiting.len(),
                waiting: state.waiting.iter().cloned().collect(),
            },
            Err(_) => AsideQueueStatus::default(),
        }
    }
}

/// RAII guard releasing the Aside Browser sequential queue even on early return or panic.
pub struct AsideQueueGuard<'a> {
    queue: &'a AsideQueue,
    task_id: String,
}

impl Drop for AsideQueueGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.queue.inner.lock() {
            if state
                .active
                .as_ref()
                .is_some_and(|entry| entry.task_id == self.task_id)
            {
                state.active = None;
            } else {
                state.waiting.retain(|entry| entry.task_id != self.task_id);
            }
        }
        self.queue.freed.notify_all();
    }
}

static ASIDE_QUEUE: OnceLock<AsideQueue> = OnceLock::new();

pub fn global_aside_queue() -> &'static AsideQueue {
    ASIDE_QUEUE.get_or_init(AsideQueue::new)
}

pub fn aside_queue_status() -> AsideQueueStatus {
    global_aside_queue().snapshot()
}

/// Matches explicit mentions of the Aside Browser tool (`aside`, `aside-browser`, `aside.exe`)
/// while rejecting HTML/CSS `<aside>` layout tokens, code identifiers (`aside_queue`, `aside-panel`),
/// unrelated English words (`roadside`, `seaside`), and idioms (`set aside`, `aside from`).
fn contains_aside_tool_mention(text_lower: &str) -> bool {
    if contains_ascii_token(text_lower, "aside-browser") {
        return true;
    }
    let masked = text_lower
        .replace("aside from", " ")
        .replace("set aside", " ")
        .replace("put aside", " ")
        .replace("step aside", " ")
        .replace("stand aside", " ")
        .replace("brush aside", " ")
        .replace("cast aside", " ")
        .replace("lay aside", " ")
        .replace("sweep aside", " ");
    let bytes = masked.as_bytes();
    let is_disallowed_before =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'<' | b'/' | b'.' | b'#');
    let is_disallowed_after =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'>' | b'/' | b'{' | b':');
    const HTML_LAYOUT_AFTER: &[&str] = &[
        " 태그",
        "태그",
        " 스타일",
        "스타일",
        " 요소",
        "요소",
        " 엘리먼트",
        " 영역",
        " 사이드바",
        " 패널",
        " 레이아웃",
        " 컴포넌트",
        " tag",
        " style",
        " element",
        " sidebar",
        " panel",
        " layout",
        " component",
        ".css",
        ".scss",
        ".html",
        ".ts",
        ".tsx",
        ".js",
        ".jsx",
        ".mjs",
        ".cjs",
        ".vue",
        ".svelte",
    ];

    let token = "aside";
    let mut offset = 0;
    while let Some(rel) = masked[offset..].find(token) {
        let start = offset + rel;
        let end = start + token.len();
        let before_ok = start == 0 || !is_disallowed_before(bytes[start - 1]);
        let after_ok = end == bytes.len() || !is_disallowed_after(bytes[end]);
        if before_ok && after_ok {
            let tail = &masked[end..];
            let is_html_layout = HTML_LAYOUT_AFTER
                .iter()
                .any(|suffix| tail.starts_with(suffix));
            if !is_html_layout {
                return true;
            }
        }
        offset = end;
    }
    false
}

/// Returns `true` when the task's title or CEO raw text requests Aside / live browser automation
/// and therefore must acquire the FIFO Aside sequential queue before executing.
/// Inspects only `title` and `extract_ceo_raw_text(description)` so boilerplate guides or prior
/// conversation snippets never serialize unrelated coding tasks.
pub fn task_uses_aside_browser(title: &str, description: &str) -> bool {
    let ceo_raw = extract_ceo_raw_text(description);
    let combined = format!("{}\n{}", title.trim(), ceo_raw).to_ascii_lowercase();
    if contains_aside_tool_mention(&combined) {
        return true;
    }
    // Mask known project names whose literal Korean name contains "브라우저" (e.g. "햄브라우저")
    // so coding/maintenance tasks on that project are never serialized on the live Aside queue.
    let masked_browser = combined
        .replace("햄브라우저", " ")
        .replace("햄 브라우저", " ");
    let scan = masked_browser.as_str();

    const PHRASE_KEYWORDS: &[&str] = &[
        "어사이드",
        "에고라이트",
        "에고 브라우저",
        "브라우저 자동화",
        "브라우저 제어",
        "브라우저 조작",
        "브라우저 실행",
        "브라우저 열기",
        "브라우저 열어",
        "브라우저로 열",
        "브라우저에서 열",
        "브라우저로 접속",
        "브라우저 접속",
        "브라우저에서 접속",
        "브라우저로 로그인",
        "브라우저 로그인",
        "브라우저에서 로그인",
        "브라우저 캡처",
        "브라우저에서 캡처",
        "브라우저 스크린샷",
        "브라우저 qa",
        "라이브 브라우저",
        "실브라우저",
        "웹 자동화",
        "웹 로그인",
        "사이트 로그인",
        "홈택스",
        "세금계산서",
        "계산서 발행",
        "계산서발행",
    ];
    if PHRASE_KEYWORDS.iter().any(|kw| scan.contains(kw)) {
        return true;
    }

    const ASCII_TOKEN_KEYWORDS: &[&str] = &[
        "ego-browser",
        "ego lite",
        "playwright",
        "selenium",
        "puppeteer",
        "hometax",
    ];
    if ASCII_TOKEN_KEYWORDS
        .iter()
        .any(|tok| contains_ascii_token(scan, tok))
    {
        return true;
    }

    // Natural Korean sentence combination rule: e.g. "브라우저로 네이버 열어줘",
    // "브라우저에서 셀클럽 로그인해 줘", "브라우저를 열어서 확인해 줘", "브라우저 켜서 확인해 줘",
    // "브라우저에서 결제창 캡처해 줘". Excludes pure frontend CSS/cache/compatibility issues.
    if scan.contains("브라우저") {
        const FRONTEND_FALSE_POSITIVE_CUES: &[&str] = &[
            "캐시",
            "호환성",
            "화면 깨",
            "화면깨",
            "레이아웃 깨",
            "레이아웃깨",
            "크로스 브라우징",
            "크로스브라우징",
            "css",
            "스타일",
            "반응형",
            "브라우저 버전",
            "새로고침",
        ];
        const LIVE_BROWSER_ACTIONS: &[&str] = &[
            "열어",
            "열기",
            "열고",
            "켜서",
            "켜고",
            "띄워",
            "띄우",
            "접속",
            "로그인",
            "캡처",
            "스크린샷",
            "클릭",
            "입력해",
            "자동화",
            "조작",
            "제어",
            "크롤링",
            "스크래핑",
            "발행",
            "업로드",
            "들어가",
        ];
        let is_frontend_only = FRONTEND_FALSE_POSITIVE_CUES
            .iter()
            .any(|cue| scan.contains(cue));
        let has_live_action = LIVE_BROWSER_ACTIONS.iter().any(|act| scan.contains(act));
        if has_live_action && !is_frontend_only {
            return true;
        }
    }
    false
}

/// Returns `true` when the task belongs to finance / tax / Hometax settlement operations
/// (e.g., tax invoice issuance, purchase lookup, VAT calculation, settlement checks),
/// which belong to the finance/tax specialist (`miche`) rather than the general browser engineer (`reiner`).
pub fn task_is_finance_tax_work(project_id: &str, title: &str, description: &str) -> bool {
    if project_id.eq_ignore_ascii_case("hometax-vault") {
        return true;
    }
    let ceo_raw = extract_ceo_raw_text(description);
    let combined = format!("{}\n{}", title.trim(), ceo_raw).to_ascii_lowercase();
    const FINANCE_TAX_KEYWORDS: &[&str] = &[
        "홈택스",
        "hometax",
        "세금계산서",
        "전자세금계산서",
        "계산서 발행",
        "계산서발행",
        "매입조회",
        "매입 조회",
        "부가세",
        "세무",
        "정산",
    ];
    FINANCE_TAX_KEYWORDS.iter().any(|kw| combined.contains(kw))
}

fn can_run_aside_consult(ledger: &Ledger, employee_id: &str) -> bool {
    let trimmed = employee_id.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("elvin") {
        return false;
    }
    let Ok(Some(emp)) = ledger.get_employee(trimmed) else {
        return false;
    };
    !crate::routines::is_ghost_or_inactive_routine_employee(&emp)
        && crate::routines::provider_supports_aside_routine(&emp.default_provider)
}

/// Prefix injected onto `oneshot` tasks so the execution engine runs commands/packets/scripts
/// directly on this host and reports actual outputs instead of stopping at a checklist/plan.
pub const ONESHOT_EXECUTION_HEADER: &str = "[1회 직접 실행 전용 — 계획서·체크리스트·실행 카드 안내로 끝내지 말고, 지금 서버 PC에서 패킷·스크립트·CLI·점검 명령을 1회 직접 실행해 실제 로그와 성공/실패 결과표를 보고하세요 (원본 코드 수정·커밋·합병 금지)]";

/// Returns `true` when the task is a one-shot direct local execution request (packet test,
/// script/binary invocation, ad-hoc check without modifying/committing repo code).
pub fn task_is_oneshot_execution(title: &str, description: &str) -> bool {
    if description.contains("1회 직접 실행 전용") {
        return true;
    }
    let combined = format!("{}\n{}", title.trim(), extract_ceo_raw_text(description));
    combined.contains("[1회실행]") || combined.contains("[1회 실행]")
}

fn can_run_oneshot_cli(ledger: &Ledger, employee_id: &str) -> bool {
    let trimmed = employee_id.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("elvin") {
        return false;
    }
    let Ok(Some(emp)) = ledger.get_employee(trimmed) else {
        return false;
    };
    !crate::routines::is_ghost_or_inactive_routine_employee(&emp)
        && !emp.default_provider.eq_ignore_ascii_case("fixture")
}

/// Resolves which employee executes a `plan_only` / consult / oneshot task.
/// - Plain consultations and planning (`!uses_aside && !is_oneshot`) always stay with `elvin`.
/// - Live Aside browser tasks route to an Aside-capable specialist (`miche` for Hometax/tax,
///   explicitly assigned Aside specialist, or `reiner`).
/// - One-shot direct CLI/packet/script executions (`is_oneshot && !uses_aside`) route to the
///   matching domain specialist (`armin` for packet, `porco`/`connie` for traffic/spoof/account/python,
///   explicit specialist, or role fallback) because all 4 CLI providers unlock Bash/tools under
///   `ALLOW_EXTERNAL_TOOLS_METADATA_KEY`.
fn resolve_consult_executor_id(
    ledger: &Ledger,
    task: &TaskRecord,
    project: &ProjectRecord,
    explicit_assign: Option<&str>,
    uses_aside: bool,
) -> String {
    let is_oneshot = task_is_oneshot_execution(&task.title, &task.description);
    if !uses_aside && !is_oneshot {
        return "elvin".to_string();
    }
    if uses_aside {
        if let Some(assign) = explicit_assign.map(str::trim).filter(|s| !s.is_empty()) {
            if can_run_aside_consult(ledger, assign) {
                return assign.to_string();
            }
        }
        if task_is_finance_tax_work(&project.id, &task.title, &task.description)
            && can_run_aside_consult(ledger, "miche")
        {
            return "miche".to_string();
        }
        if let Ok(Some(assign)) = ledger.get_active_assignment(&project.id, None) {
            if can_run_aside_consult(ledger, &assign.employee_id) {
                return assign.employee_id;
            }
        }
        if can_run_aside_consult(ledger, "reiner") {
            return "reiner".to_string();
        }
        return "elvin".to_string();
    }

    // One-shot direct local execution (packet / script / CLI test, non-Aside):
    if let Some(assign) = explicit_assign.map(str::trim).filter(|s| !s.is_empty()) {
        if can_run_oneshot_cli(ledger, assign) {
            return assign.to_string();
        }
    }
    if is_special_automation_bypass_fields(ledger, &project.id, &task.title, &task.description) {
        if let Ok(Some(bypass_id)) = resolve_special_bypass_assignee_for_fields(
            ledger,
            &project.id,
            &task.title,
            &task.description,
            None,
        ) {
            if can_run_oneshot_cli(ledger, &bypass_id) {
                return bypass_id;
            }
        }
    }
    if let Some(role_emp) = resolve_role_fallback_employee(ledger, task, Some(project)) {
        if can_run_oneshot_cli(ledger, &role_emp) {
            return role_emp;
        }
    }
    "elvin".to_string()
}

/// Returns `true` when the 23-seat role-based roster (represented by its core engineering seats)
/// is active in the ledger, allowing tasks to dispatch by role even with zero legacy project owners.
fn has_final_role_roster_seeded(ledger: &Ledger) -> bool {
    ["sasha", "armin", "mikasa", "connie"].iter().all(|id| {
        ledger
            .get_employee(id)
            .ok()
            .flatten()
            .is_some_and(|e| !crate::routines::is_ghost_or_inactive_routine_employee(&e))
    })
}

/// Role-based fallback employee selector when `project_assignments` is empty and no explicit
/// `assign_to` was provided. Only engages when the 23-seat role roster is seeded so minimal unit
/// test fixtures keep their exact unassigned-project behaviour.
fn resolve_role_fallback_employee(
    ledger: &Ledger,
    task: &TaskRecord,
    project: Option<&ProjectRecord>,
) -> Option<String> {
    if !has_final_role_roster_seeded(ledger) {
        return None;
    }
    let pick_active = |id: &str| -> Option<String> {
        ledger
            .get_employee(id)
            .ok()
            .flatten()
            .filter(|e| !crate::routines::is_ghost_or_inactive_routine_employee(e))
            .map(|e| e.id)
    };
    let ceo_raw = extract_ceo_raw_text(&task.description);
    let combined = format!("{}\n{}", task.title.trim(), ceo_raw).to_ascii_lowercase();
    let pid = project
        .map(|p| p.id.to_ascii_lowercase())
        .unwrap_or_else(|| task.project_id.to_ascii_lowercase());

    if task_is_finance_tax_work(&pid, &task.title, &task.description) {
        if let Some(id) = pick_active("miche") {
            return Some(id);
        }
    }
    if task_uses_aside_browser(&task.title, &task.description) || pid == "antidetect-browser" {
        if let Some(id) = pick_active("reiner") {
            return Some(id);
        }
    }
    if combined.contains("패킷")
        || combined.contains("packet")
        || combined.contains("tls")
        || combined.contains("http2")
        || pid == "naver-kit"
    {
        if let Some(id) = pick_active("armin") {
            return Some(id);
        }
    }
    if combined.contains("디자인")
        || combined.contains("시안")
        || combined.contains("로고")
        || combined.contains("브랜드")
    {
        if let Some(id) = pick_active("moblit") {
            return Some(id);
        }
    }
    if combined.contains("프론트")
        || combined.contains("화면")
        || combined.contains("ui")
        || combined.contains("css")
        || combined.contains("react")
        || combined.contains("tailwind")
        || pid == "naver-website"
        || pid == "portfolio-selfmarketing-lab"
        || pid == "reward-offerwall"
    {
        if let Some(id) = pick_active("mikasa") {
            return Some(id);
        }
    }
    if combined.contains("보안") || combined.contains("권한") || combined.contains("비밀값")
    {
        if let Some(id) = pick_active("marlo") {
            return Some(id);
        }
    }
    if combined.contains("마이그레이션")
        || combined.contains("스키마")
        || combined.contains("postgres")
        || combined.contains("sqlite")
    {
        if let Some(id) = pick_active("bertholdt") {
            return Some(id);
        }
    }
    let masked_deploy = combined.replace("셀프배포", " ").replace("셀프 배포", " ");
    if masked_deploy.contains("배포") || combined.contains("터널") || combined.contains("백업")
    {
        if let Some(id) = pick_active("onyankopon") {
            return Some(id);
        }
    }
    if combined.contains("단위 테스트")
        || combined.contains("통합 테스트")
        || combined.contains("회귀")
        || combined.contains("qa")
    {
        if let Some(id) = pick_active("eld") {
            return Some(id);
        }
    }
    if combined.contains("파이썬")
        || combined.contains("python")
        || pid == "adspower-global"
        || pid == "adspower-packet"
        || pid == "selfpost-py"
    {
        if let Some(id) = pick_active("connie") {
            return Some(id);
        }
    }
    pick_active("sasha")
}

enum AsideAcquireOutcome<'a> {
    NotNeeded,
    Acquired(AsideQueueGuard<'a>),
    Cancelled,
}

#[allow(clippy::too_many_arguments)]
fn acquire_aside_slot_if_needed<'a>(
    uses_aside: bool,
    aside_queue: &'a AsideQueue,
    ledger: &mut Ledger,
    task_id: &str,
    project_id: &str,
    employee_id: Option<&str>,
    stage: &str,
    on_stage: &dyn Fn(&str, Option<&str>),
) -> CoreResult<AsideAcquireOutcome<'a>> {
    if !uses_aside {
        return Ok(AsideAcquireOutcome::NotNeeded);
    }
    let mut record_err: Option<CoreError> = None;
    let guard = aside_queue.acquire(task_id, employee_id, stage, |position| {
        on_stage("aside_waiting", employee_id);
        if let Err(err) = record(
            ledger,
            task_id,
            project_id,
            None,
            EVENT_ASIDE_QUEUED,
            json!({
                "employee_id": employee_id,
                "stage": stage,
                "queue_position": position,
            }),
        ) {
            record_err = Some(err);
        }
    });
    if let Some(err) = record_err {
        drop(guard);
        return Err(err);
    }
    match guard {
        Some(g) => Ok(AsideAcquireOutcome::Acquired(g)),
        None => Ok(AsideAcquireOutcome::Cancelled),
    }
}

// ---- background runner ---------------------------------------------------------------

/// Tasks Elvin runs at the same time (pre-coding step or work) when `V2_AUTOPILOT_PARALLEL` is
/// unset. `ops/load-v2-env.ps1` sets it to `unlimited` in production.
pub const DEFAULT_PARALLEL: usize = 5;
/// Tasks one employee works on at the same time when `V2_AUTOPILOT_PER_EMPLOYEE` is unset.
/// `ops/load-v2-env.ps1` sets it to 5 in production.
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

    let mut closed_runs = 0usize;
    let mut cleaned_worktrees = 0usize;
    let mut was_queued = false;
    let mut was_running = false;

    if task.task_kind == "master" {
        let children = ledger.list_child_tasks(task_id)?;
        for child in children {
            let child_runs = ledger.list_runs_for_task(&child.id)?;
            if child_runs
                .iter()
                .any(|r| r.state == "merged" || r.state == "reverted")
            {
                continue;
            }
            if let Ok(sub) = cancel_single_task(ledger, &child, cancel_reason) {
                was_queued |= sub.was_queued;
                was_running |= sub.was_running;
                closed_runs += sub.closed_runs;
                cleaned_worktrees += sub.cleaned_worktrees;
            }
        }
        stop(
            ledger,
            task_id,
            &task.project_id,
            "cancelled",
            cancel_reason.to_string(),
        )?;
        let _ = ledger.set_task_state(task_id, "cancelled");
        let _ = ledger.set_task_acked(task_id, true);
        return Ok(CancelTaskOutcome {
            cancelled: true,
            task_id: task_id.to_string(),
            was_queued,
            was_running,
            closed_runs,
            cleaned_worktrees,
        });
    }

    let outcome = cancel_single_task(ledger, &task, cancel_reason)?;
    if let Some(ref master_id) = task.parent_task_id {
        let _ = maybe_aggregate_master_task(ledger, master_id, !cfg!(test));
    }
    Ok(outcome)
}

fn cancel_single_task(
    ledger: &mut Ledger,
    task: &TaskRecord,
    cancel_reason: &str,
) -> CoreResult<CancelTaskOutcome> {
    let task_id = task.id.as_str();
    let runs = ledger.list_runs_for_task(task_id)?;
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
    global_aside_queue().wake_all();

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
    has_settings
        || repo_root.join("v2").join("Cargo.toml").is_file()
        || detect_global_project_worker_settings(repo_root).is_some()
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
        if ledger.get_active_assignment(&proj.id, None)?.is_none()
            && !has_final_role_roster_seeded(ledger)
        {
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

pub(crate) fn latest_worker_summary_for_run(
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
    if let Ok(summary) = ledger.conn().query_row(
        "SELECT payload_json FROM events
         WHERE task_id = ?1 AND run_id = ?2 AND event_type = 'run_completed_no_changes'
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
        .or_else(|| resolve_role_fallback_employee(ledger, task, Some(&chosen)))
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
    let new_task = ledger.create_task_with_hierarchy(
        TaskInput {
            project_id: chosen.id.clone(),
            goal_version_id: None,
            origin: task.origin.clone(),
            request_hash: None,
            title: task.title.clone(),
            description: handoff_desc,
            policy_state: "auto_allowed".to_string(),
        },
        task.parent_task_id.as_deref(),
        &task.task_kind,
    )?;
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

fn latest_queued_role_reason(ledger: &Ledger, task_id: &str) -> Option<String> {
    let payload_json: String = ledger
        .conn()
        .query_row(
            "SELECT payload_json FROM events
             WHERE task_id = ?1 AND event_type = ?2
             ORDER BY created_at DESC, event_id DESC
             LIMIT 1",
            params![task_id, EVENT_QUEUED],
            |row| row.get::<_, String>(0),
        )
        .ok()?;
    let val: Value = serde_json::from_str(&payload_json).ok()?;
    let detail = val.get("detail").unwrap_or(&val);
    detail
        .get("role_reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Resolves retry options for `POST /api/v1/tasks/{task_id}/autopilot` so re-sending a stopped
/// consultation (`plan_only`) or Elvin-assigned task never drops `plan_only` / `assign_to` and
/// crashes in `preflight` (e.g. non-Git workspace projects).
pub fn resolve_retry_job_options(
    ledger: &Ledger,
    task_id: &str,
    explicit_assign_to: Option<String>,
    explicit_solo: bool,
    explicit_plan_only: Option<bool>,
) -> AutopilotJob {
    let (orig_assign, orig_solo, orig_plan_only) = latest_queued_job_options(ledger, task_id);
    let desc_is_consult = ledger
        .get_task(task_id)
        .ok()
        .flatten()
        .is_some_and(|t| t.description.contains("기획·상담·체크리스트 전용"));
    let plan_only = explicit_plan_only.unwrap_or(orig_plan_only || desc_is_consult);
    let assign_to = explicit_assign_to
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or(orig_assign)
        .or_else(|| plan_only.then(|| "elvin".to_string()));
    let solo = explicit_solo || orig_solo;
    AutopilotJob {
        task_id: task_id.to_string(),
        assign_to,
        solo,
        plan_only,
    }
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
            let preserved_thread = task.thread_id.as_deref().or(Some(task.id.as_str()));
            let continuation = ledger.create_task_with_hierarchy_and_thread(
                TaskInput {
                    project_id: project_id.clone(),
                    goal_version_id: Some(task.goal_version_id.clone())
                        .filter(|s| !s.trim().is_empty()),
                    origin: task.origin.clone(),
                    request_hash: None,
                    title: task.title.clone(),
                    description: new_desc,
                    policy_state: "auto_allowed".to_string(),
                },
                task.parent_task_id.as_deref(),
                &task.task_kind,
                preserved_thread,
            )?;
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
    let resume_dispatches =
        ledger.take_interrupted_elvin_dispatches(auto_resume, MAX_AUTO_RESUME_ATTEMPTS)?;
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
    if !resume_dispatches.is_empty() {
        let dispatch_count = resume_dispatches.len();
        let dispatch_db_path = db_path.clone();
        println!(
            "AUTOPILOT_DISPATCH_AUTO_RESUME=on (resuming {dispatch_count} interrupted dispatch(es) after restart)"
        );
        let _ = std::thread::Builder::new()
            .name("v2-dispatch-recovery".to_string())
            .spawn(move || {
                for (dispatch_id, payload) in resume_dispatches {
                    let Ok(mut bg_ledger) = Ledger::open(&dispatch_db_path) else {
                        continue;
                    };
                    if bg_ledger
                        .is_elvin_dispatch_cancelled(&dispatch_id)
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    match bg_ledger.run_elvin_auto_dispatch_with_key(
                        &payload.text,
                        &payload.origin,
                        payload.project_id.as_deref(),
                        payload.assign_to.as_deref(),
                        payload.attachments_block.as_deref(),
                        payload.autopilot,
                        false,
                        Some(&dispatch_id),
                    ) {
                        Ok(res) => {
                            if res.status != "cancelled" {
                                if let Some(ref tid) = payload.thread_id {
                                    crate::channels::apply_dispatch_thread_id(
                                        &mut bg_ledger,
                                        tid,
                                        &res,
                                    );
                                }
                                let _ = bg_ledger.complete_elvin_dispatch(&dispatch_id, &res);
                            }
                        }
                        Err(err) => {
                            let _ = bg_ledger.fail_elvin_dispatch(&dispatch_id, &err.to_string());
                        }
                    }
                }
            });
    }
    let agg_db_path = db_path;
    let _ = std::thread::Builder::new()
        .name("v2-master-recovery".to_string())
        .spawn(move || {
            if let Ok(mut ledger) = Ledger::open(&agg_db_path) {
                if let Ok(pending_masters) = ledger.list_master_tasks_pending_aggregation() {
                    for master_id in pending_masters {
                        let _ = maybe_aggregate_master_task(&mut ledger, &master_id, !cfg!(test));
                    }
                }
            }
        });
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
    if !job.plan_only {
        spawn_background_elvin_suggestions(db_path.to_path_buf(), job.task_id.clone());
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
                    board
                        .running
                        .push(CurrentJob::taken_by_runner(&job.task_id, None));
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
    enqueue_with_role_reason(ledger, job, None)
}

pub fn enqueue_with_role_reason(
    ledger: &mut Ledger,
    job: AutopilotJob,
    role_reason: Option<&str>,
) -> CoreResult<bool> {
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
    let clean_reason = role_reason
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    record(
        ledger,
        &task.id,
        &task.project_id,
        None,
        EVENT_QUEUED,
        json!({
            "assign_to": job.assign_to,
            "employee_id": job.assign_to,
            "role_reason": clean_reason,
            "solo": job.solo,
            "plan_only": job.plan_only
        }),
    )?;
    if runner.parallel == 0 {
        board.running.push(CurrentJob::taken_by_runner(
            &job.task_id,
            job.assign_to.clone(),
        ));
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
    let aside_queue = aside_queue_status();
    match RUNNER.get() {
        None => AutopilotStatus {
            enabled: false,
            parallel: 0,
            per_employee: 0,
            running: Vec::new(),
            queued: Vec::new(),
            aside_queue,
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
                aside_queue,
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

// ---- Master Order Fan-In Aggregation & Targeted Error Retry ---------------------------

#[derive(Debug, Clone, Serialize)]
pub struct MasterChildDetailView {
    pub task_id: String,
    pub project_id: String,
    pub project_name: String,
    pub title: String,
    pub description: String,
    pub task_state: String,
    pub employee_id: String,
    pub employee_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_reason: Option<String>,
    pub status: String,
    pub is_active_child: bool,
    pub is_terminal: bool,
    pub has_error: bool,
    pub run_id: Option<String>,
    pub run_state: Option<String>,
    pub merge_queue_id: Option<String>,
    pub merge_status: Option<String>,
    pub merge_problem_kind: Option<String>,
    pub merge_reason: Option<String>,
    pub weakening_count: usize,
    pub weakening_approval_blocked: bool,
    pub check_weakenings: Option<Value>,
    /// Diff guardrail findings and acknowledgement (D-045), so the screen can show what was
    /// found and take the person's note before a held child is merged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_guardrails: Option<Value>,
    pub independent_review: Option<Value>,
    pub receipt_lines: Vec<String>,
    pub changed_files: Vec<String>,
    pub verification_checks: Vec<Value>,
    pub worker_summary: Option<String>,
    pub failure_reason: Option<String>,
    pub consult_report: Option<String>,
    pub self_repair_attempts: usize,
    pub rerouted_to_task_id: Option<String>,
    pub superseded_by_task_id: Option<String>,
    pub created_at: String,
}

impl MasterChildDetailView {
    /// The child waits for a merge that a person has to look at first (see
    /// [`merge_kind_needs_attention`]). Wider than `has_error`: a diff-guardrail hold needs a
    /// look but is not an error and is not a retry target.
    fn merge_hold_needs_attention(&self) -> bool {
        self.status == "ready_to_merge"
            && self
                .merge_problem_kind
                .as_deref()
                .is_some_and(merge_kind_needs_attention)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MasterTaskDetailView {
    pub master_task_id: String,
    pub title: String,
    pub description: String,
    pub project_id: String,
    pub state: String,
    pub total_count: usize,
    pub done_count: usize,
    pub running_count: usize,
    pub succeeded_count: usize,
    pub failed_count: usize,
    pub needs_merge_count: usize,
    pub cancelled_count: usize,
    pub aggregating: bool,
    pub report_ko: Option<String>,
    pub children: Vec<MasterChildDetailView>,
    pub superseded_children: Vec<MasterChildDetailView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MasterRetryItem {
    pub old_task_id: String,
    pub new_task_id: String,
    pub project_id: String,
    pub project_name: String,
    pub employee_id: String,
    pub title: String,
    pub autopilot: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MasterRetryOutcome {
    pub master_task_id: String,
    pub retried_count: usize,
    pub retried: Vec<MasterRetryItem>,
    pub summary_ko: String,
}

fn is_superseded_child_event(event_type: &str, detail: &Value) -> bool {
    if event_type == EVENT_FINISHED {
        return detail.get("final_state").and_then(Value::as_str) == Some("rerouted");
    }
    if event_type == EVENT_STOPPED {
        return matches!(
            detail.get("stage").and_then(Value::as_str),
            Some("restart_resumed" | "superseded_retry")
        );
    }
    false
}

fn inspect_master_child(
    ledger: &Ledger,
    child: &TaskRecord,
) -> CoreResult<(MasterChildDetailView, String)> {
    let project_name = ledger
        .get_project(&child.project_id)?
        .map(|p| p.name)
        .unwrap_or_else(|| child.project_id.clone());
    let latest_ev = ledger.latest_autopilot_event_for_task(&child.id)?;
    let (ev_id, ev_type, ev_detail) = match latest_ev {
        Some((id, et, d)) => (id, et, d),
        None => (String::new(), String::new(), Value::Null),
    };

    let runs = ledger.list_runs_for_task(&child.id)?;
    let latest_run = runs
        .iter()
        .find(|r| matches!(r.state.as_str(), "queued" | "running" | "review_pending"))
        .or_else(|| {
            runs.iter().rev().find(|r| {
                matches!(
                    r.state.as_str(),
                    "merged" | "reverted" | "rejected" | "ready_for_human_merge" | "completed"
                )
            })
        })
        .or_else(|| runs.last())
        .cloned();

    let (queued_emp, _, _) = latest_queued_job_options(ledger, &child.id);
    let role_reason = ev_detail
        .get("role_reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| latest_queued_role_reason(ledger, &child.id));
    let assigned_emp = ledger
        .get_active_assignment(&child.project_id, Some(&child.id))?
        .map(|a| a.employee_id);
    let employee_id = latest_run
        .as_ref()
        .map(|r| r.employee_id.clone())
        .or_else(|| {
            ev_detail
                .get("employee_id")
                .or_else(|| ev_detail.get("assign_to"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .or(queued_emp)
        .or(assigned_emp)
        .unwrap_or_else(|| "elvin".to_string());
    let employee_name = ledger
        .get_employee(&employee_id)?
        .map(|e| e.display_name)
        .unwrap_or_else(|| employee_id.clone());

    let superseded = is_superseded_child_event(&ev_type, &ev_detail);
    let is_terminal = ev_type == EVENT_FINISHED || ev_type == EVENT_STOPPED;

    let mut run_id = None;
    let mut run_state = None;
    let mut merge_queue_id = None;
    let mut merge_status = None;
    let mut weakening_count = 0usize;
    let mut weakening_approval_blocked = false;
    let mut check_weakenings_json = None;
    let mut diff_guardrails_json = None;
    let mut independent_review_json = None;
    let mut receipt_lines: Vec<String> = Vec::new();
    let mut changed_files: Vec<String> = Vec::new();
    let mut verification_checks: Vec<Value> = Vec::new();
    let mut worker_summary = None;

    if let Some(ref run) = latest_run {
        run_id = Some(run.id.clone());
        run_state = Some(run.state.clone());
        if let Ok(Some(mq)) = ledger.get_merge_queue_by_run(&run.id) {
            merge_queue_id = Some(mq.id);
            merge_status = Some(mq.status);
        }
        if let Ok(cw) = ledger.check_weakening_status(&run.id) {
            weakening_count = cw.findings.len();
            weakening_approval_blocked = cw.approval_blocked;
            check_weakenings_json = Some(json!(cw));
        }
        if let Ok(dg) = ledger.diff_guardrail_status(&run.id) {
            if !dg.findings.is_empty() {
                diff_guardrails_json = Some(json!(dg));
            }
        }
        if let Ok(ir) = ledger.independent_review_status(&run.id) {
            independent_review_json = Some(json!(ir));
        }
        if let Ok(rcpt) = ledger.build_run_receipt(&run.id) {
            receipt_lines = rcpt.lines.to_vec();
        }
        if let Ok(arts) = ledger.list_artifacts_for_run(&run.id) {
            if let Some(last_art) = arts.last() {
                if let Ok(payload) = serde_json::from_str::<Value>(&last_art.fixture_payload_json) {
                    if let Some(arr) = payload.get("changed_files").and_then(Value::as_array) {
                        changed_files = arr
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect();
                    }
                    if let Some(arr) = payload.get("verification_checks").and_then(Value::as_array)
                    {
                        verification_checks = arr.clone();
                    }
                    if let Some(s) = payload
                        .get("summary")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        worker_summary = Some(s.to_string());
                    }
                }
            }
        }
        if worker_summary.is_none() {
            let memo = latest_worker_summary_for_run(ledger, &child.id, &run.id, None);
            let clean = crate::worker::strip_worker_summary_metadata_prefix(&memo);
            if !clean.trim().is_empty() {
                worker_summary = Some(clean.to_string());
            }
        }
    }

    let merge_obj = ev_detail.get("merge");
    let merge_problem_kind = merge_obj
        .and_then(|m| m.get("kind"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let merge_reason = merge_obj
        .and_then(|m| m.get("reason"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let self_repair_attempts = ev_detail
        .get("self_repair_attempts")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let rerouted_to_task_id = ev_detail
        .get("rerouted_to_task_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let superseded_by_task_id = ev_detail
        .get("replaced_by_task_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    let consult_report = ev_detail
        .get("report_ko")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let failure_reason = ev_detail
        .get("failure_reason")
        .and_then(Value::as_str)
        .or_else(|| {
            if ev_type == EVENT_STOPPED {
                ev_detail.get("reason").and_then(Value::as_str)
            } else {
                None
            }
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let (status, has_error) = if superseded {
        if ev_type == EVENT_FINISHED {
            ("rerouted".to_string(), false)
        } else {
            ("superseded".to_string(), false)
        }
    } else if !is_terminal {
        if ev_type == EVENT_QUEUED || ev_type.is_empty() {
            ("queued".to_string(), false)
        } else {
            ("running".to_string(), false)
        }
    } else if ev_type == EVENT_STOPPED {
        let stg = ev_detail
            .get("stage")
            .and_then(Value::as_str)
            .unwrap_or("stopped");
        if stg == "cancelled" {
            ("cancelled".to_string(), false)
        } else {
            ("stopped".to_string(), true)
        }
    } else {
        let final_st = ev_detail
            .get("final_state")
            .and_then(Value::as_str)
            .unwrap_or("");
        if final_st == "consult_completed" {
            ("consult_completed".to_string(), false)
        } else if run_state.as_deref() == Some("rejected")
            || merge_status.as_deref() == Some("rejected")
        {
            ("rejected".to_string(), false)
        } else if run_state.as_deref() == Some("reverted") {
            ("reverted".to_string(), false)
        } else if run_state.as_deref() == Some("merged")
            || merge_status.as_deref() == Some("merged")
        {
            ("merged".to_string(), false)
        } else if run_state.as_deref() == Some("ready_for_human_merge")
            || final_st == "ready_for_human_merge"
        {
            let err_merge = weakening_approval_blocked
                || merge_problem_kind
                    .as_deref()
                    .is_some_and(merge_kind_counts_as_error);
            ("ready_to_merge".to_string(), err_merge)
        } else if run_state.as_deref() == Some("completed") || final_st == "completed" {
            ("completed".to_string(), false)
        } else if run_state.as_deref() == Some("cancelled") {
            ("cancelled".to_string(), false)
        } else {
            ("failed".to_string(), true)
        }
    };

    let view = MasterChildDetailView {
        task_id: child.id.clone(),
        project_id: child.project_id.clone(),
        project_name,
        title: child.title.clone(),
        description: child.description.clone(),
        task_state: child.state.clone(),
        employee_id,
        employee_name,
        role_reason,
        status,
        is_active_child: !superseded,
        is_terminal,
        has_error,
        run_id,
        run_state,
        merge_queue_id,
        merge_status,
        merge_problem_kind,
        merge_reason,
        weakening_count,
        weakening_approval_blocked,
        check_weakenings: check_weakenings_json,
        diff_guardrails: diff_guardrails_json,
        independent_review: independent_review_json,
        receipt_lines,
        changed_files,
        verification_checks,
        worker_summary,
        failure_reason,
        consult_report,
        self_repair_attempts,
        rerouted_to_task_id,
        superseded_by_task_id,
        created_at: child.created_at.clone(),
    };
    Ok((view, ev_id))
}

pub fn build_master_task_view(
    ledger: &Ledger,
    master_id: &str,
) -> CoreResult<MasterTaskDetailView> {
    let master = ledger
        .get_task(master_id)?
        .ok_or_else(|| CoreError::NotFound(format!("master task {master_id}")))?;
    let all_children = ledger.list_child_tasks(master_id)?;
    let mut active_children = Vec::new();
    let mut superseded_children = Vec::new();
    for child in &all_children {
        let (view, _) = inspect_master_child(ledger, child)?;
        if view.is_active_child {
            active_children.push(view);
        } else {
            superseded_children.push(view);
        }
    }

    let total_count = active_children.len();
    let done_count = active_children.iter().filter(|c| c.is_terminal).count();
    let running_count = total_count.saturating_sub(done_count);
    let cancelled_count = active_children
        .iter()
        .filter(|c| c.status == "cancelled")
        .count();
    let failed_count = active_children.iter().filter(|c| c.has_error).count();
    let needs_merge_count = active_children
        .iter()
        .filter(|c| c.status == "ready_to_merge")
        .count();
    let succeeded_count = active_children
        .iter()
        .filter(|c| {
            c.is_terminal
                && !c.has_error
                && c.status != "cancelled"
                && c.status != "reverted"
                && c.status != "rejected"
        })
        .count();

    let latest_master_ev = ledger.latest_autopilot_event_for_task(master_id)?;
    let aggregating = matches!(
        latest_master_ev.as_ref().map(|(_, et, _)| et.as_str()),
        Some(EVENT_MASTER_AGGREGATING)
    );
    let child_images = collect_master_child_images(&active_children);
    let report_ko = latest_master_ev.as_ref().and_then(|(_, et, detail)| {
        if et == EVENT_FINISHED {
            detail
                .get("report_ko")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|md| {
                    ensure_master_report_tail_images(md, &child_images, MASTER_REPORT_MAX_CHARS)
                })
        } else {
            None
        }
    });

    Ok(MasterTaskDetailView {
        master_task_id: master.id,
        title: master.title,
        description: master.description,
        project_id: master.project_id,
        state: master.state,
        total_count,
        done_count,
        running_count,
        succeeded_count,
        failed_count,
        needs_merge_count,
        cancelled_count,
        aggregating,
        report_ko,
        children: active_children,
        superseded_children,
    })
}

fn master_has_aggregation_fingerprint(
    tx: &rusqlite::Transaction<'_>,
    master_id: &str,
    fingerprint: &str,
) -> CoreResult<bool> {
    let mut stmt = tx.prepare(
        "SELECT payload_json FROM events
         WHERE task_id = ?1
           AND event_type IN (?2, ?3)
         ORDER BY created_at DESC, rowid DESC
         LIMIT 20",
    )?;
    let rows = stmt.query_map(
        params![master_id, EVENT_MASTER_AGGREGATING, EVENT_FINISHED],
        |row| row.get::<_, String>(0),
    )?;
    for row in rows {
        let payload = row?;
        if let Ok(v) = serde_json::from_str::<Value>(&payload) {
            if v.get("detail")
                .and_then(|d| d.get("children_fingerprint"))
                .and_then(Value::as_str)
                == Some(fingerprint)
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn child_status_ko(c: &MasterChildDetailView) -> &'static str {
    match c.status.as_str() {
        "merged" => "완료 · 합병됨",
        "ready_to_merge" if c.weakening_approval_blocked => "완료 · 테스트 변경 확인 필요",
        "ready_to_merge" if c.has_error || c.merge_hold_needs_attention() => {
            "합병 보류 · 확인 필요"
        }
        "ready_to_merge" => "완료 · 합병 대기",
        "completed" => "완료",
        "consult_completed" => "기획·점검 완료",
        "cancelled" => "취소됨",
        "failed" | "stopped" => "오류 · 확인 필요",
        "reverted" => "되돌림 완료",
        "rejected" => "합병 폐기됨",
        _ => "진행 중",
    }
}

const MAX_MASTER_TAIL_IMAGES: usize = 12;
const MASTER_REPORT_MAX_CHARS: usize = 20_000;
const MASTER_CAPTURE_SECTION_HEADER: &str = "### 작업 결과 캡처 화면";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReportImageRef {
    pub alt: String,
    pub url: String,
}

fn has_image_extension(url: &str) -> bool {
    let base = url
        .split('#')
        .next()
        .unwrap_or(url)
        .split('?')
        .next()
        .unwrap_or(url);
    let Some((_, ext)) = base.rsplit_once('.') else {
        return false;
    };
    // Keep raster image extensions aligned with `attachments.rs` (SVG is served as
    // `application/octet-stream` for XSS safety and must not be rendered as an inline image).
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif"
    )
}

fn strip_local_attachment_origin(url: &str) -> Option<&str> {
    if url.starts_with("/api/v1/attachments/") {
        return Some(url);
    }
    let after_scheme = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .or_else(|| url.strip_prefix("HTTP://"))
        .or_else(|| url.strip_prefix("HTTPS://"))?;
    let slash_idx = after_scheme.find('/')?;
    let host_port = &after_scheme[..slash_idx];
    let path = &after_scheme[slash_idx..];
    if !path.starts_with("/api/v1/attachments/") {
        return None;
    }
    let host = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    if host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1" {
        Some(path)
    } else {
        None
    }
}

fn is_valid_attachment_image_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("/api/v1/attachments/") else {
        return false;
    };
    let Some((id, name)) = rest.split_once('/') else {
        return false;
    };
    id.len() == 32
        && id.bytes().all(|b| b.is_ascii_hexdigit())
        && !name.is_empty()
        && !name.contains("..")
        && !name.contains('\\')
        && !name.chars().any(|c| c.is_whitespace() || c.is_control())
        && has_image_extension(name)
}

fn is_valid_data_image_url(url: &str) -> bool {
    if url.len() > 2_000_000 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("data:image/") else {
        return false;
    };
    let Some((mime_sub, _payload)) = rest.split_once(";base64,") else {
        return false;
    };
    matches!(
        mime_sub,
        "png" | "jpeg" | "jpg" | "gif" | "webp" | "bmp" | "avif"
    )
}

fn is_valid_http_image_url(url: &str, require_ext: bool) -> bool {
    if url.chars().any(|c| c.is_whitespace() || c.is_control())
        || url.contains('"')
        || url.contains('<')
        || url.contains('>')
    {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    let after_scheme = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    if after_scheme.is_empty() || after_scheme.starts_with('/') {
        return false;
    }
    !require_ext || has_image_extension(url)
}

fn strip_optional_markdown_title(raw: &str) -> &str {
    // Markdown image syntax may include an optional title: `url "caption"` or `url 'caption'`.
    // Only strip trailing quoted titles so spaces inside `<...>` or attachment filenames are preserved.
    let s = raw.trim();
    if let Some(last) = s.chars().last() {
        if last == '"' || last == '\'' {
            let without_last = &s[..s.len() - 1];
            if let Some(open_idx) = without_last.rfind(last) {
                let before = &s[..open_idx];
                if before.chars().last().is_some_and(char::is_whitespace) {
                    return before.trim_end();
                }
            }
        }
    }
    s
}

fn normalize_report_image_url(raw: &str, from_image_syntax: bool) -> Option<String> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let mut was_angle_bracketed = false;
    if let Some(unwrapped) = s.strip_prefix('<').and_then(|r| r.strip_suffix('>')) {
        s = unwrapped.trim();
        was_angle_bracketed = true;
    }
    if from_image_syntax && !was_angle_bracketed {
        s = strip_optional_markdown_title(s);
        // Re-check angle brackets when Markdown had `<url with spaces> "title"`.
        if let Some(unwrapped) = s.strip_prefix('<').and_then(|r| r.strip_suffix('>')) {
            s = unwrapped.trim();
            was_angle_bracketed = true;
        }
    }
    if !from_image_syntax && !was_angle_bracketed {
        while let Some(last) = s.chars().last() {
            if matches!(
                last,
                '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | '”' | '’' | ')' | ']'
            ) {
                if last == ')' && s.matches('(').count() >= s.matches(')').count() {
                    break;
                }
                s = &s[..s.len() - last.len_utf8()];
            } else {
                break;
            }
        }
    }
    if s.is_empty() {
        return None;
    }
    // Percent-encode raw ASCII spaces when wrapped in `<...>` or when pointing to a V2 attachment
    // filename with spaces (e.g., `/api/v1/attachments/<id>/홈택스 발행 화면.png`).
    let encoded_owned: String;
    let candidate = if s.contains(' ') {
        if was_angle_bracketed
            || s.starts_with("/api/v1/attachments/")
            || strip_local_attachment_origin(s).is_some()
        {
            encoded_owned = s.replace(' ', "%20");
            encoded_owned.as_str()
        } else if from_image_syntax {
            if let Some(ws) = s.find(char::is_whitespace) {
                &s[..ws]
            } else {
                s
            }
        } else {
            return None;
        }
    } else {
        s
    };

    if let Some(att_path) = strip_local_attachment_origin(candidate) {
        return if is_valid_attachment_image_url(att_path) {
            Some(att_path.to_string())
        } else {
            None
        };
    }

    if is_valid_data_image_url(candidate) || is_valid_http_image_url(candidate, !from_image_syntax)
    {
        Some(candidate.to_string())
    } else {
        None
    }
}

fn sanitize_image_alt(raw: &str, fallback: &str) -> String {
    let clean = |src: &str| -> String {
        src.replace(['\r', '\n', '[', ']'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(80)
            .collect()
    };
    let primary = clean(raw);
    if !primary.is_empty() {
        return primary;
    }
    let fb = clean(fallback);
    if !fb.is_empty() {
        return fb;
    }
    "작업 결과 캡처".to_string()
}

pub(crate) fn extract_report_images(text: &str, default_alt: &str) -> Vec<ReportImageRef> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut in_code = false;

    let mut push_img = |alt_raw: &str, url: String| {
        if seen.insert(url.clone()) {
            out.push(ReportImageRef {
                alt: sanitize_image_alt(alt_raw, default_alt),
                url,
            });
        }
    };

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.is_empty() {
            continue;
        }

        // 1) Markdown images `![alt](url)` and image links `[label](url)`
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let is_img = bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[';
            let is_link = bytes[i] == b'[';
            if is_img || is_link {
                let alt_start = if is_img { i + 2 } else { i + 1 };
                if let Some(rel_close) = line[alt_start..].find(']') {
                    let alt_end = alt_start + rel_close;
                    if alt_end + 1 < bytes.len() && bytes[alt_end + 1] == b'(' {
                        let url_start = alt_end + 2;
                        let mut depth = 1usize;
                        let mut j = url_start;
                        while j < bytes.len() {
                            match bytes[j] {
                                b'(' => depth += 1,
                                b')' => {
                                    depth -= 1;
                                    if depth == 0 {
                                        break;
                                    }
                                }
                                _ => {}
                            }
                            j += 1;
                        }
                        if depth == 0 {
                            let alt_raw = &line[alt_start..alt_end];
                            let target_raw = &line[url_start..j];
                            if let Some(url) = normalize_report_image_url(target_raw, is_img) {
                                push_img(alt_raw, url);
                            }
                            i = j + 1;
                            continue;
                        }
                    }
                }
            }
            i += 1;
        }

        // 2) V2 attachment line `- name.png : /api/v1/attachments/<32hex>/<name.png> (PC 저장 위치: ...)`
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            if let Some((name_part, after_colon)) = rest.split_once(" : ") {
                let url_part = after_colon
                    .split(" (PC 저장 위치:")
                    .next()
                    .unwrap_or(after_colon)
                    .trim();
                let candidate = if let Some(u) = normalize_report_image_url(url_part, false) {
                    Some(u)
                } else {
                    let first_tok = url_part.split_whitespace().next().unwrap_or("");
                    normalize_report_image_url(first_tok, false)
                };
                if let Some(url) = candidate {
                    push_img(name_part, url);
                }
            }
        }

        // 3) Bare attachment image paths or bare http(s)/data image URLs
        for raw_tok in trimmed.split_whitespace() {
            let tok = raw_tok.trim_matches(|c| {
                matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | '\'' | '"' | '`')
            });
            if tok.starts_with("/api/v1/attachments/")
                || tok.starts_with("http://")
                || tok.starts_with("https://")
                || tok.starts_with("data:image/")
            {
                if let Some(url) = normalize_report_image_url(tok, false) {
                    push_img("", url);
                }
            }
        }
    }

    out
}

fn markdown_has_embedded_image(body: &str, target_url: &str) -> bool {
    let normalized_target =
        normalize_report_image_url(target_url, true).unwrap_or_else(|| target_url.to_string());
    let mut in_code = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i + 1 < bytes.len() {
            if bytes[i] == b'!' && bytes[i + 1] == b'[' {
                let alt_start = i + 2;
                if let Some(rel_close) = line[alt_start..].find(']') {
                    let alt_end = alt_start + rel_close;
                    if alt_end + 1 < bytes.len() && bytes[alt_end + 1] == b'(' {
                        let url_start = alt_end + 2;
                        let mut depth = 1usize;
                        let mut j = url_start;
                        while j < bytes.len() {
                            match bytes[j] {
                                b'(' => depth += 1,
                                b')' => {
                                    depth -= 1;
                                    if depth == 0 {
                                        break;
                                    }
                                }
                                _ => {}
                            }
                            j += 1;
                        }
                        if depth == 0 {
                            if normalize_report_image_url(&line[url_start..j], true).as_deref()
                                == Some(normalized_target.as_str())
                            {
                                return true;
                            }
                            i = j + 1;
                            continue;
                        }
                    }
                }
            }
            i += 1;
        }
    }
    false
}

fn has_unclosed_code_fence(body: &str) -> bool {
    let mut in_code = false;
    for line in body.lines() {
        if line.trim().starts_with("```") {
            in_code = !in_code;
        }
    }
    in_code
}

fn has_heading_outside_code_blocks(body: &str, heading: &str) -> bool {
    let mut in_code = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if !in_code && trimmed == heading {
            return true;
        }
    }
    false
}

fn collect_master_child_images(children: &[MasterChildDetailView]) -> Vec<ReportImageRef> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for c in children {
        let fallback_alt = if c.project_name.trim().is_empty() {
            c.title.clone()
        } else {
            format!("{} 작업 결과 캡처", c.project_name.trim())
        };
        for src in [
            c.consult_report.as_deref(),
            c.worker_summary.as_deref(),
            c.failure_reason.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            for img in extract_report_images(src, &fallback_alt) {
                if seen.insert(img.url.clone()) {
                    out.push(img);
                    if out.len() >= MAX_MASTER_TAIL_IMAGES {
                        return out;
                    }
                }
            }
        }
    }
    out
}

fn split_next_choices_tail(md: &str) -> (&str, Option<&str>) {
    if let Some(pos) = md.rfind("[[V2_NEXT_CHOICES:") {
        (md[..pos].trim_end(), Some(md[pos..].trim()))
    } else {
        (md.trim_end(), None)
    }
}

fn trim_body_to_char_budget(body: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let taken: String = body.chars().take(max_chars).collect();
    if taken.len() == body.len() {
        return taken;
    }
    // Prefer a clean newline break in the second half so Markdown syntax is not cut mid-line.
    if let Some(nl) = taken.rfind('\n') {
        if nl >= taken.len() / 2 {
            return taken[..nl].trim_end().to_string();
        }
    }
    taken.trim_end().to_string()
}

pub(crate) fn clip_preserving_report_images(
    text: &str,
    max_chars: usize,
    default_alt: &str,
    truncation_note: &str,
) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let images: Vec<ReportImageRef> = extract_report_images(trimmed, default_alt)
        .into_iter()
        .take(MAX_MASTER_TAIL_IMAGES)
        .collect();
    if images.is_empty() {
        let clipped: String = trimmed.chars().take(max_chars).collect();
        return format!("{clipped}{truncation_note}");
    }

    let build_missing_tail = |kept_body: &str| -> String {
        let missing: Vec<String> = images
            .iter()
            .filter(|img| !markdown_has_embedded_image(kept_body, &img.url))
            .map(|img| format!("![{}]({})", img.alt, img.url))
            .collect();
        if missing.is_empty() {
            return String::new();
        }
        if has_heading_outside_code_blocks(kept_body, MASTER_CAPTURE_SECTION_HEADER) {
            format!("\n{}", missing.join("\n"))
        } else if kept_body.is_empty() {
            format!("{MASTER_CAPTURE_SECTION_HEADER}\n{}", missing.join("\n"))
        } else {
            format!(
                "\n\n{MASTER_CAPTURE_SECTION_HEADER}\n{}",
                missing.join("\n")
            )
        }
    };

    let worst_case_tail = {
        let lines: Vec<String> = images
            .iter()
            .map(|img| format!("![{}]({})", img.alt, img.url))
            .collect();
        format!("\n\n{MASTER_CAPTURE_SECTION_HEADER}\n{}", lines.join("\n"))
    };
    let fence_close = "\n```";
    let reserved = worst_case_tail.chars().count()
        + truncation_note.chars().count()
        + fence_close.chars().count();
    let body_budget = max_chars.saturating_sub(reserved);
    let mut trimmed_body = trim_body_to_char_budget(trimmed, body_budget);
    if !trimmed_body.is_empty() && has_unclosed_code_fence(&trimmed_body) {
        trimmed_body.push_str(fence_close);
    }
    let final_tail = build_missing_tail(&trimmed_body);
    if trimmed_body.is_empty() {
        final_tail
    } else {
        format!("{trimmed_body}{truncation_note}{final_tail}")
    }
}

fn ensure_master_report_tail_images(
    report_md: &str,
    child_images: &[ReportImageRef],
    max_chars: usize,
) -> String {
    let (raw_body, choices_opt) = split_next_choices_tail(report_md);

    // Merge child capture images + any capture images already placed inside `raw_body` so
    // length clipping can never slice off trailing images from either source.
    let mut required: Vec<ReportImageRef> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for img in child_images
        .iter()
        .cloned()
        .chain(extract_report_images(raw_body, "작업 결과 캡처"))
    {
        if seen.insert(img.url.clone()) {
            required.push(img);
            if required.len() >= MAX_MASTER_TAIL_IMAGES {
                break;
            }
        }
    }

    let build_missing_tail = |kept_body: &str| -> String {
        let missing: Vec<String> = required
            .iter()
            .filter(|img| !markdown_has_embedded_image(kept_body, &img.url))
            .map(|img| format!("![{}]({})", img.alt, img.url))
            .collect();
        if missing.is_empty() {
            return String::new();
        }
        if has_heading_outside_code_blocks(kept_body, MASTER_CAPTURE_SECTION_HEADER) {
            format!("\n{}", missing.join("\n"))
        } else if kept_body.is_empty() {
            format!("{MASTER_CAPTURE_SECTION_HEADER}\n{}", missing.join("\n"))
        } else {
            format!(
                "\n\n{MASTER_CAPTURE_SECTION_HEADER}\n{}",
                missing.join("\n")
            )
        }
    };

    let choices_suffix = choices_opt
        .map(|c| {
            if raw_body.is_empty() && required.is_empty() {
                c.to_string()
            } else {
                format!("\n\n{c}")
            }
        })
        .unwrap_or_default();

    let fence_close = "\n```";
    let direct_body = if !raw_body.is_empty() && has_unclosed_code_fence(raw_body) {
        format!("{raw_body}{fence_close}")
    } else {
        raw_body.to_string()
    };
    let direct_tail = build_missing_tail(&direct_body);
    let direct_len =
        direct_body.chars().count() + direct_tail.chars().count() + choices_suffix.chars().count();
    if direct_len <= max_chars {
        return format!("{direct_body}{direct_tail}{choices_suffix}");
    }

    // Body exceeds `max_chars`: reserve room for closing any open code fence + all required tail
    // images + choices so neither capture images nor `[[V2_NEXT_CHOICES:...]]` are ever truncated.
    let worst_case_tail = if required.is_empty() {
        String::new()
    } else {
        let lines: Vec<String> = required
            .iter()
            .map(|img| format!("![{}]({})", img.alt, img.url))
            .collect();
        format!("\n\n{MASTER_CAPTURE_SECTION_HEADER}\n{}", lines.join("\n"))
    };
    let ellipsis = "\n\n... (보고서 본문이 길어 일부를 줄였습니다)";
    let reserved = worst_case_tail.chars().count()
        + choices_suffix.chars().count()
        + ellipsis.chars().count()
        + fence_close.chars().count();
    let body_budget = max_chars.saturating_sub(reserved);
    let mut trimmed_body = trim_body_to_char_budget(raw_body, body_budget);
    if !trimmed_body.is_empty() && has_unclosed_code_fence(&trimmed_body) {
        trimmed_body.push_str(fence_close);
    }
    let final_tail = build_missing_tail(&trimmed_body);
    if trimmed_body.is_empty() {
        format!("{final_tail}{choices_suffix}")
    } else {
        format!("{trimmed_body}{ellipsis}{final_tail}{choices_suffix}")
    }
}

fn build_master_evidence_packet(master: &TaskRecord, children: &[MasterChildDetailView]) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "[대표님 원래 지시]\n제목: {}\n내용:\n{}\n\n[직원별 코어 검증 증거 (총 {}건)]\n",
        master.title,
        master.description.chars().take(1800).collect::<String>(),
        children.len()
    ));
    for (idx, c) in children.iter().enumerate() {
        out.push_str(&format!(
            "\n{}. [{}] {} (담당: {}) — 상태: {}\n",
            idx + 1,
            c.project_name,
            c.title,
            c.employee_name,
            child_status_ko(c)
        ));
        if !c.receipt_lines.is_empty() {
            for line in &c.receipt_lines {
                out.push_str(&format!("   - {line}\n"));
            }
        }
        if !c.changed_files.is_empty() {
            let sample: Vec<&str> = c.changed_files.iter().take(6).map(String::as_str).collect();
            out.push_str(&format!(
                "   - 바뀐 파일({}개): {}\n",
                c.changed_files.len(),
                sample.join(", ")
            ));
        }
        if c.self_repair_attempts > 0 {
            out.push_str(&format!(
                "   - 자동 자가 수리 시도: {}회\n",
                c.self_repair_attempts
            ));
        }
        if c.weakening_count > 0 {
            out.push_str(&format!(
                "   - [중요 경고] 기존 테스트·검사 약화 감지 {}건 (사람 확인 전 합병 차단)\n",
                c.weakening_count
            ));
        }
        if let Some(ref reason) = c.failure_reason {
            let short: String = reason.chars().take(500).collect();
            out.push_str(&format!("   - [오류·중단 원인]: {short}\n"));
        }
        if let Some(ref mr) = c.merge_reason {
            if c.has_error || c.merge_hold_needs_attention() {
                let short: String = mr.chars().take(300).collect();
                out.push_str(&format!("   - [합병 보류 사유]: {short}\n"));
            }
        }
        if let Some(ref cr) = c.consult_report {
            let short: String = cr.chars().take(700).collect();
            out.push_str(&format!("   - [기획·점검 요약]: {short}\n"));
        }
        // Extract capture images from the FULL consult_report & worker_summary before truncation
        // so images located at the tail of long child reports are never dropped.
        let fallback_alt = if c.project_name.trim().is_empty() {
            c.title.clone()
        } else {
            format!("{} 작업 결과 캡처", c.project_name.trim())
        };
        let mut child_imgs = Vec::new();
        let mut seen_urls: HashSet<String> = HashSet::new();
        for src in [
            c.consult_report.as_deref(),
            c.worker_summary.as_deref(),
            c.failure_reason.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            for img in extract_report_images(src, &fallback_alt) {
                if seen_urls.insert(img.url.clone()) {
                    child_imgs.push(img);
                    if child_imgs.len() >= MAX_MASTER_TAIL_IMAGES {
                        break;
                    }
                }
            }
            if child_imgs.len() >= MAX_MASTER_TAIL_IMAGES {
                break;
            }
        }
        if !child_imgs.is_empty() {
            out.push_str("   - [작업 결과 캡처 사진 — 보고서 말미에 원문 그대로 표시]:\n");
            for img in &child_imgs {
                out.push_str(&format!("     ![{}]({})\n", img.alt, img.url));
            }
        }
    }
    out
}

fn build_deterministic_master_report_ko(
    master: &TaskRecord,
    children: &[MasterChildDetailView],
    succeeded_count: usize,
    failed_count: usize,
    needs_merge_count: usize,
) -> String {
    let total = children.len();
    let analogy = if failed_count == 0 && needs_merge_count > 0 {
        format!(
            "대표님이 맡기신 일을 직원 {total}명에게 나눠 시켰고, **전원({succeeded_count}/{total}건) 작업을 마쳐서** 엘빈이 한 장으로 취합해 왔습니다. 지금은 실제 프로젝트에 반영(합병)할 최종 버튼만 기다리는 상태입니다."
        )
    } else if failed_count == 0 {
        format!(
            "대표님이 맡기신 일을 직원 {total}명에게 나눠 시켰고, **전원({succeeded_count}/{total}건) 이상 없이 끝내서** 엘빈이 한 장으로 정리했습니다."
        )
    } else {
        format!(
            "대표님이 맡기신 일을 직원 {total}명에게 나눠 시켰는데, **{succeeded_count}건은 끝냈고 {failed_count}건은 자동 재시도 후에도 막혀서** 엘빈이 한 장으로 취합해 보고드립니다. 성공한 작업은 그대로 두고 막힌 {failed_count}건만 골라서 다시 해결할 수 있습니다."
        )
    };

    let mut md = String::new();
    md.push_str("### 핵심 요약\n");
    md.push_str(&analogy);
    md.push_str("\n\n### 전체 분담 결과 한눈에 보기\n");
    md.push_str("| 프로젝트 | 담당 직원 | 상태 | 핵심 결과 |\n|---|---|---|---|\n");
    for c in children {
        let summary_cell = if let Some(line1) = c.receipt_lines.first() {
            line1
                .trim_start_matches("① 무엇을 바꿨나:")
                .trim()
                .replace('|', "/")
                .chars()
                .take(90)
                .collect::<String>()
        } else if let Some(ref err) = c.failure_reason {
            err.lines()
                .next()
                .unwrap_or(err)
                .replace('|', "/")
                .chars()
                .take(90)
                .collect::<String>()
        } else if let Some(ref cr) = c.consult_report {
            cr.lines()
                .find(|l| !l.trim().is_empty() && !l.trim().starts_with('#'))
                .unwrap_or("점검 보고 완료")
                .replace('|', "/")
                .chars()
                .take(90)
                .collect::<String>()
        } else {
            c.title.replace('|', "/")
        };
        md.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            c.project_name.replace('|', "/"),
            c.employee_name.replace('|', "/"),
            child_status_ko(c),
            summary_cell
        ));
    }

    let errored: Vec<&MasterChildDetailView> = children.iter().filter(|c| c.has_error).collect();
    if !errored.is_empty() {
        md.push_str("\n### 오류가 난 작업과 해결 방법\n");
        for c in &errored {
            let reason = c
                .failure_reason
                .as_deref()
                .or(c.merge_reason.as_deref())
                .unwrap_or("세부 원인은 위 담당 직원 탭에서 확인해 주세요.");
            let short_reason: String = reason.chars().take(260).collect();
            let repair_note = if c.self_repair_attempts > 0 {
                format!(" (자가 수리 {}회 시도 후 보고)", c.self_repair_attempts)
            } else {
                String::new()
            };
            md.push_str(&format!(
                "- **{} ({}){}**: {}\n",
                c.project_name, c.employee_name, repair_note, short_reason
            ));
        }
    }

    let weakened: Vec<&MasterChildDetailView> = children
        .iter()
        .filter(|c| c.weakening_approval_blocked)
        .collect();
    // A diff-guardrail hold is not an error (the work passed), so it is listed here, not above.
    let guardrail_held: Vec<&MasterChildDetailView> = children
        .iter()
        .filter(|c| {
            c.status == "ready_to_merge"
                && c.merge_problem_kind.as_deref() == Some("diff_guardrail")
        })
        .collect();
    if !weakened.is_empty() || !guardrail_held.is_empty() {
        md.push_str("\n### 합병 전 꼭 확인할 주의사항 (코어 자동 감지)\n");
        for c in &weakened {
            md.push_str(&format!(
                "- **{} ({})**: 기존 테스트·검사를 변경한 부분 {}건이 감지되었습니다. 해당 직원 탭에서 이유를 확인한 뒤 합병해 주세요.\n",
                c.project_name, c.employee_name, c.weakening_count
            ));
        }
        for c in &guardrail_held {
            md.push_str(&format!(
                "- **{} ({})**: 바뀐 내용에 비밀값 파일이나 데이터를 지우는 SQL 처럼 되돌리기 어려운 흔적이 있어 자동으로 합치지 않았습니다. 해당 직원 탭에서 내용을 확인하고, 괜찮으면 이유를 적은 뒤 합병해 주세요.\n",
                c.project_name, c.employee_name
            ));
        }
    }

    md.push_str("\n### 지금 바로 하실 일\n");
    if failed_count > 0 && needs_merge_count > 0 {
        md.push_str(&format!(
            "1. 위 상단에서 **[성공한 {needs_merge_count}건 일괄 합병]**으로 끝난 작업부터 반영할 수 있습니다.\n\
             2. 오류가 난 {failed_count}건은 **[오류 {failed_count}건만 다시 시키기]** 버튼을 누르거나 아래 입력칸에 추가 해결 방향을 적어 보내면 성공한 작업은 건드리지 않고 오류 건만 다시 해결합니다.\n"
        ));
    } else if failed_count > 0 {
        md.push_str(&format!(
            "1. 아래 입력칸에 오류 해결 방향을 적거나 **[오류 {failed_count}건만 다시 시키기]**를 눌러 막힌 작업만 다시 진행해 주세요.\n"
        ));
    } else if needs_merge_count > 0 {
        md.push_str(&format!(
            "1. 위 각 직원 탭에서 3줄 영수증을 확인하신 뒤 **[성공한 {needs_merge_count}건 일괄 합병]**으로 반영해 주세요.\n"
        ));
    } else {
        md.push_str("1. 전체 결과를 확인하셨다면 아래 **[확인 완료]**를 눌러 마무리해 주세요.\n");
    }

    md.push_str("\n### 오늘의 1분 원리\n");
    md.push_str(&format!(
        "- **중간 흐름**: `대표님 지시 「{}」 → 엘빈 {total}명 병렬 분담 → 코어 검증·자가 수리 → 엘빈 1장 취합 보고`\n",
        master.title.chars().take(36).collect::<String>()
    ));
    md.push_str(
        "- **핵심 개념 — `Fan-in (결과 취합)`**: 여러 작업자가 각자 끝낸 결과를 대표님께 따로 던지지 않고, 총괄이 한곳에 모아 성공·오류와 기계 검증 증거를 한 장으로 정리하는 구조입니다.\n",
    );

    if failed_count > 0 {
        md.push_str(
            "\n[[V2_NEXT_CHOICES:[{\"label\":\"오류 1건만 원인 해결 후 재시도 (추천)\",\"prompt\":\"오류 난 작업만 원인을 수정해서 다시 진행해 줘\"},{\"label\":\"오류 원인 자세히 설명해 줘\",\"prompt\":\"오류 난 작업의 정확한 원인과 대안을 쉽게 설명해 줘\"},{\"label\":\"성공한 작업만 유지하고 마무리\",\"prompt\":\"성공한 작업만 그대로 유지하고 마무리할게\"}]]]",
        );
    } else if needs_merge_count > 0 {
        md.push_str(
            "\n[[V2_NEXT_CHOICES:[{\"label\":\"최종 점검 후 다음 단계 계획 (추천)\",\"prompt\":\"전체 변경 사항을 최종 점검하고 다음 단계 계획을 알려줘\"},{\"label\":\"놓친 예외 사항 추가 점검\",\"prompt\":\"이번 작업들 중 놓친 예외 상황이나 보완할 부분을 점검해 줘\"},{\"label\":\"그대로 유지하고 확인 완료\",\"prompt\":\"그대로 유지하고 확인 완료할게\"}]]]",
        );
    } else {
        md.push_str(
            "\n[[V2_NEXT_CHOICES:[{\"label\":\"다음 단계 작업 추천 (추천)\",\"prompt\":\"다음 단계로 이어서 진행할 작업을 추천해 줘\"},{\"label\":\"놓친 예외 상황 점검\",\"prompt\":\"방금 끝낸 내용 중 놓친 예외 상황을 점검해 줘\"},{\"label\":\"그대로 유지할게\",\"prompt\":\"그대로 유지할게\"}]]]",
        );
    }
    let child_images = collect_master_child_images(children);
    ensure_master_report_tail_images(&md, &child_images, MASTER_REPORT_MAX_CHARS)
}

fn synthesize_elvin_master_report_ko(
    ledger: &Ledger,
    master: &TaskRecord,
    children: &[MasterChildDetailView],
    succeeded_count: usize,
    failed_count: usize,
    needs_merge_count: usize,
    allow_live_llm: bool,
) -> String {
    let fallback = build_deterministic_master_report_ko(
        master,
        children,
        succeeded_count,
        failed_count,
        needs_merge_count,
    );
    if !allow_live_llm || cfg!(test) {
        return fallback;
    }
    let Some(elvin) = ledger.get_employee("elvin").ok().flatten() else {
        return fallback;
    };
    if elvin.default_provider == "fixture" {
        return fallback;
    }
    let Ok(adapter) = resolve_provider_with_effort(
        &elvin.default_provider,
        &elvin.default_model_id,
        Some(&elvin.default_reasoning_effort),
    ) else {
        return fallback;
    };

    let system_prompt = "\
당신은 조사병단 V2 지휘소의 총괄 '엘빈 단장'입니다.\n\
대표님이 맡긴 1건의 지시를 여러 직원에게 나눠 시켰고, 이제 전원의 작업이 끝나 대표님께 **1장짜리 종합 취합 보고서**를 올립니다.\n\
절대 규칙:\n\
1. 맨 첫 구역 `### 핵심 요약` 2~3줄로 식당·주방·여권 같은 억지 비유 없이 실제 프로젝트 진행 결과와 핵심 결론(몇 건 성공, 몇 건 오류, 지금 상태)을 쉬운 한국어로 바로 말하세요.\n\
2. **코어 검증 증거 왜곡 금지**: 아래 [직원별 코어 검증 증거]에 적힌 오류·실패·테스트 약화 감지·합병 대기를 절대로 숨기거나 '잘 끝났다'고 순화하지 마세요. 있는 그대로 정확히 보고하세요.\n\
3. `### 전체 분담 결과 정리` 섹션에서는 마크다운 표 대신 각 프로젝트별로 2~3문장씩 자연스러운 쉬운 한국어 문단으로 누굴 왜 시켰고 어떻게 끝났는지 풀어 써 주세요(영어 함수명·파일 줄번호는 본문에 넣지 마세요).\n\
4. 오류가 1건이라도 있으면 `### 오류가 난 작업과 해결 방법` 구역을 따로 만들고, 성공한 작업은 유지한 채 오류 난 작업만 어떻게 고칠지 구체적으로 제안하세요.\n\
5. `### 지금 바로 하실 일`과 `### 오늘의 1분 원리`를 정확히 3줄로 붙이세요: ① **전체 흐름** (`A → B → C`) ② **오늘의 핵심 개념:** `정식 영문 용어` = 쉬운 1줄 비유 (딱 1개) ③ **다음에 이렇게 시켜 보세요:** 실전 주문 문장 1줄. (큰 수정·오류에는 `5층 지도` 위치와 `Blast Radius (폭발 반경)` 1줄 포함)\n\
6. 한 문단은 3줄 이하로 짧게 쓰고, 맨 마지막 줄에 맞춤 선택지 태그 1줄을 반드시 붙이세요: `[[V2_NEXT_CHOICES:[{\"label\":\"짧은 버튼명 (추천)\",\"prompt\":\"대표님이 엘빈에게 보낼 전체 지시 문장\"},{\"label\":\"선택2\",\"prompt\":\"...\"}]]]`.\n\
7. 내부 도구 호출 태그나 영문 로그 원문을 그대로 덤프하지 마세요.\n\
8. 아래 증거에 `[작업 결과 캡처 사진]`(`![설명](주소)`)이 하나라도 있으면 절대 생략·요약·잘림 없이 보고서 맨 끝 `### 작업 결과 캡처 화면` 구역(선택지 태그 바로 위)에 원본 마크다운 이미지 그대로 모두 표시하세요.";

    let evidence = build_master_evidence_packet(master, children);
    let req = ModelRequest {
        provider_id: elvin.default_provider.clone(),
        model_id: elvin.default_model_id.clone(),
        system_prompt: system_prompt.to_string(),
        user_prompt: evidence,
        frozen_packet_hash: hash_text(&format!("master-agg|{}|{}", master.id, children.len())),
        timeout_seconds: 180,
        execution_mode: ExecutionMode::CouncilReview,
        metadata: json!({
            "actor": "elvin",
            "channel": "master_aggregation",
            "reasoning_effort": elvin.default_reasoning_effort,
        }),
    };
    let resp = adapter.complete(&req);
    if resp.status != ModelResponseStatus::Succeeded {
        return fallback;
    }
    let cleaned = strip_leaked_tool_markup(resp.text.trim());
    if cleaned.trim().is_empty()
        || cleaned.chars().count() < 40
        || crate::routing::is_policy_refusal_text(&cleaned)
    {
        return fallback;
    }
    let mut final_md = redact_secrets_preserving_newlines(&cleaned);
    let _ = crate::server::record_learning_journal_from_markdown(&master.project_id, &final_md);
    // Safety guardrail: if any child has test-weakening blocks or errors, ensure deterministic
    // core warning lines are never omitted even if the LLM softened them.
    let weakened: Vec<&MasterChildDetailView> = children
        .iter()
        .filter(|c| c.weakening_approval_blocked)
        .collect();
    if !weakened.is_empty() && !final_md.contains("약화") && !final_md.contains("테스트") {
        let mut warn = String::from("\n\n> **코어 자동 경고**: ");
        let items: Vec<String> = weakened
            .iter()
            .map(|c| {
                format!(
                    "{}({}) 기존 테스트 변경 {}건",
                    c.project_name, c.employee_name, c.weakening_count
                )
            })
            .collect();
        warn.push_str(&items.join(", "));
        let (body, choices_opt) = split_next_choices_tail(&final_md);
        final_md = match choices_opt {
            Some(choices) => format!("{body}{warn}\n\n{choices}"),
            None => format!("{body}{warn}"),
        };
    }
    let child_images = collect_master_child_images(children);
    ensure_master_report_tail_images(&final_md, &child_images, MASTER_REPORT_MAX_CHARS)
}

/// Checks whether all active children of `master_id` have reached terminal states.
/// - While some children are still running, records an `autopilot_master_progress` snapshot.
/// - Once all active children are terminal, atomically claims the aggregation round in SQLite,
///   synthesizes Elvin's 1-page Master Report from core-verified child evidence, records
///   `autopilot_finished` on the master task, un-acks the master task (so it enters `확인 대기`),
///   auto-acks its child tasks (so they never leak individually), and enqueues 1 consolidated
///   Telegram notification.
pub fn maybe_aggregate_master_task(
    ledger: &mut Ledger,
    master_id: &str,
    allow_live_llm: bool,
) -> CoreResult<bool> {
    let Some(master) = ledger.get_task(master_id)? else {
        return Ok(false);
    };
    if master.task_kind != "master" {
        return Ok(false);
    }
    if master.state == "cancelled" {
        return Ok(false);
    }
    let all_children = ledger.list_child_tasks(master_id)?;
    if all_children.is_empty() {
        return Ok(false);
    }

    let mut active_views: Vec<(MasterChildDetailView, String)> = Vec::new();
    for child in &all_children {
        let (view, ev_id) = inspect_master_child(ledger, child)?;
        if view.is_active_child {
            active_views.push((view, ev_id));
        }
    }
    if active_views.is_empty() {
        return Ok(false);
    }

    let total_count = active_views.len();
    let done_count = active_views.iter().filter(|(v, _)| v.is_terminal).count();
    let succeeded_count = active_views
        .iter()
        .filter(|(v, _)| {
            v.is_terminal
                && !v.has_error
                && v.status != "cancelled"
                && v.status != "reverted"
                && v.status != "rejected"
        })
        .count();
    let failed_count = active_views.iter().filter(|(v, _)| v.has_error).count();
    let needs_merge_count = active_views
        .iter()
        .filter(|(v, _)| v.status == "ready_to_merge")
        .count();
    let cancelled_count = active_views
        .iter()
        .filter(|(v, _)| v.status == "cancelled")
        .count();

    let compact_children: Vec<Value> = active_views
        .iter()
        .map(|(c, _)| {
            json!({
                "task_id": c.task_id,
                "project_id": c.project_id,
                "project_name": c.project_name,
                "employee_id": c.employee_id,
                "employee_name": c.employee_name,
                "title": c.title,
                "status": c.status,
                "has_error": c.has_error,
                "run_id": c.run_id,
            })
        })
        .collect();

    if done_count < total_count {
        let _ = record(
            ledger,
            master_id,
            &master.project_id,
            None,
            EVENT_MASTER_PROGRESS,
            json!({
                "employee_id": "elvin",
                "master": true,
                "total_count": total_count,
                "done_count": done_count,
                "succeeded_count": succeeded_count,
                "failed_count": failed_count,
                "needs_merge_count": needs_merge_count,
                "children": compact_children
            }),
        );
        return Ok(false);
    }

    let mut fp_parts: Vec<String> = active_views
        .iter()
        .map(|(v, eid)| format!("{}:{eid}", v.task_id))
        .collect();
    fp_parts.sort();
    let fingerprint = hash_text(&fp_parts.join("|"));

    // Atomic concurrency claim inside IMMEDIATE transaction so parallel finishing workers never
    // run duplicate Elvin aggregations for the same round.
    {
        let tx = ledger.immediate_transaction()?;
        if master_has_aggregation_fingerprint(&tx, master_id, &fingerprint)? {
            tx.commit()?;
            return Ok(false);
        }
        append_event(
            &tx,
            "task",
            master_id,
            Some(master_id),
            None,
            EVENT_MASTER_AGGREGATING,
            ACTOR,
            json!({
                "project_id": master.project_id,
                "detail": {
                    "employee_id": "elvin",
                    "master": true,
                    "children_fingerprint": fingerprint,
                    "total_count": total_count,
                    "done_count": done_count,
                    "succeeded_count": succeeded_count,
                    "failed_count": failed_count,
                    "needs_merge_count": needs_merge_count,
                    "children": compact_children
                }
            }),
        )?;
        tx.commit()?;
    }

    let views_only: Vec<MasterChildDetailView> = active_views.into_iter().map(|(v, _)| v).collect();
    let report_ko = synthesize_elvin_master_report_ko(
        ledger,
        &master,
        &views_only,
        succeeded_count,
        failed_count,
        needs_merge_count,
        allow_live_llm,
    );
    let final_state = if failed_count > 0 {
        "master_partial_failed"
    } else {
        "master_completed"
    };
    let next_task_state = if failed_count > 0 || needs_merge_count > 0 {
        "active"
    } else {
        "completed"
    };
    let _ = ledger.set_task_state(master_id, next_task_state);
    record(
        ledger,
        master_id,
        &master.project_id,
        None,
        EVENT_FINISHED,
        json!({
            "employee_id": "elvin",
            "master": true,
            "final_state": final_state,
            "children_fingerprint": fingerprint,
            "total_count": total_count,
            "done_count": done_count,
            "succeeded_count": succeeded_count,
            "failed_count": failed_count,
            "needs_merge_count": needs_merge_count,
            "cancelled_count": cancelled_count,
            "children": compact_children,
            "report_ko": report_ko
        }),
    )?;

    // Keep child tasks acked so they never clutter top-level `확인 대기`, while waking the master
    // task into `확인 대기` for the CEO.
    for child in &all_children {
        let _ = ledger.set_task_acked(&child.id, true);
    }
    let _ = ledger.set_task_acked(master_id, false);

    if !cfg!(test) && crate::channels::telegram_run_receipt_enabled_from_env() {
        let tg_cfg = crate::channels::TelegramBotConfig::from_env();
        if !tg_cfg.allowed_chat_ids.is_empty() {
            let _ = ledger.enqueue_master_report_notifications(
                master_id,
                &report_ko,
                succeeded_count,
                failed_count,
                total_count,
                &fingerprint,
                &tg_cfg.allowed_chat_ids,
            );
        }
    }

    Ok(true)
}

const MASTER_RETRY_TAG_PREFIX: &str = "[마스터 오류 부분 재시도";

fn strip_master_retry_prefix(description: &str) -> &str {
    let trimmed = description.trim_start();
    if trimmed.starts_with(MASTER_RETRY_TAG_PREFIX) {
        if let Some(marker) = trimmed.find("\n\n[원래 작업 지시]\n") {
            return trimmed[marker + "\n\n[원래 작업 지시]\n".len()..].trim_start();
        }
        if let Some(idx) = trimmed.find("]\n") {
            return trimmed[idx + 2..].trim_start();
        }
    }
    trimmed
}

/// Retries only the failed/errored child task(s) (or one specific `child_task_id`) under a
/// Master Order without disturbing any succeeded/merged sibling children.
/// Spawns fresh retry child tasks under the SAME `master_id`, marks the superseded failed
/// children as `superseded_retry`, moves the master back into `진행 중`, and triggers a fresh
/// Elvin aggregation automatically once the retried child(ren) complete.
pub fn retry_master_failed_children(
    ledger: &mut Ledger,
    master_id: &str,
    child_task_id: Option<&str>,
    instruction: Option<&str>,
    enqueue_jobs: bool,
) -> CoreResult<MasterRetryOutcome> {
    let master = ledger
        .get_task(master_id)?
        .ok_or_else(|| CoreError::NotFound(format!("master task {master_id}")))?;
    if master.task_kind != "master" {
        return Err(CoreError::InvalidState(
            "묶음(마스터) 작업에서만 오류 부분 재시도를 사용할 수 있습니다.".to_string(),
        ));
    }
    let view = build_master_task_view(ledger, master_id)?;
    let target_child = child_task_id.map(str::trim).filter(|s| !s.is_empty());
    let targets: Vec<MasterChildDetailView> = if let Some(cid) = target_child {
        let Some(found) = view.children.into_iter().find(|c| c.task_id == cid) else {
            return Err(CoreError::NotFound(format!(
                "하위 작업({cid})을 이 묶음에서 찾을 수 없습니다."
            )));
        };
        if matches!(found.status.as_str(), "running" | "queued") {
            return Err(CoreError::InvalidState(
                "이미 진행 중인 작업은 다시 시킬 수 없습니다.".to_string(),
            ));
        }
        if matches!(found.status.as_str(), "merged" | "reverted") {
            return Err(CoreError::InvalidState(
                "이미 합병 완료된 작업은 다시 시킬 수 없습니다.".to_string(),
            ));
        }
        vec![found]
    } else {
        view.children
            .into_iter()
            .filter(|c| c.has_error || c.weakening_approval_blocked)
            .collect()
    };

    if targets.is_empty() {
        return Err(CoreError::InvalidState(
            "다시 시도할 오류 작업이 없습니다.".to_string(),
        ));
    }

    let extra_note = instruction
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut retried: Vec<MasterRetryItem> = Vec::new();
    for old in targets {
        let Some(old_task) = ledger.get_task(&old.task_id)? else {
            continue;
        };
        let (orig_assign, orig_solo, orig_plan_only) =
            latest_queued_job_options(ledger, &old.task_id);
        let is_consult = orig_plan_only
            || old_task.description.contains("기획·상담·체크리스트 전용")
            || old.status == "consult_completed";
        let short_old: String = old.task_id.chars().take(8).collect();
        let base_desc = strip_master_retry_prefix(&old_task.description);
        let weakening_fallback = if old.weakening_approval_blocked {
            Some(format!(
                "기존 테스트·검사 약화 {}건이 감지되어 합병이 차단되었습니다.",
                old.weakening_count.max(1)
            ))
        } else {
            None
        };
        let prev_err = old
            .failure_reason
            .as_deref()
            .or(old.merge_reason.as_deref())
            .or(weakening_fallback.as_deref())
            .unwrap_or("직전 시도에서 작업이 완료되지 못했습니다.");
        let short_err: String = prev_err.chars().take(700).collect();

        let mut next_desc = format!(
            "{MASTER_RETRY_TAG_PREFIX} — 직전 오류 작업({short_old})만 엘빈이 재지시]\n\
             - 직전 실패 원인: {short_err}"
        );
        if let Some(ref note) = extra_note {
            next_desc.push_str(&format!("\n- 대표님 추가 해결 지시: {note}"));
        }
        next_desc.push_str(&format!("\n\n[원래 작업 지시]\n{base_desc}"));

        let new_child = ledger.create_task_with_hierarchy(
            TaskInput {
                project_id: old.project_id.clone(),
                goal_version_id: Some(old_task.goal_version_id.clone())
                    .filter(|s| !s.trim().is_empty()),
                origin: old_task.origin.clone(),
                request_hash: None,
                title: old_task.title.clone(),
                description: next_desc,
                policy_state: "auto_allowed".to_string(),
            },
            Some(master_id),
            "child",
        )?;

        // Supersede the old failed child so master tracks only the active retry child.
        record(
            ledger,
            &old.task_id,
            &old.project_id,
            None,
            EVENT_STOPPED,
            json!({
                "stage": "superseded_retry",
                "reason": format!("오류 부분 재시도로 새 작업({})으로 이어받았습니다.", new_child.id.chars().take(8).collect::<String>()),
                "replaced_by_task_id": new_child.id
            }),
        )?;
        let _ = ledger.set_task_acked(&old.task_id, true);

        let queued = enqueue_jobs
            && enqueue(
                ledger,
                AutopilotJob {
                    task_id: new_child.id.clone(),
                    assign_to: orig_assign,
                    solo: orig_solo,
                    plan_only: is_consult,
                },
            )?;
        retried.push(MasterRetryItem {
            old_task_id: old.task_id,
            new_task_id: new_child.id,
            project_id: old.project_id,
            project_name: old.project_name,
            employee_id: old.employee_id,
            title: old.title,
            autopilot: if queued { "queued" } else { "off" }.to_string(),
        });
    }

    let _ = ledger.set_task_state(master_id, "active");
    let _ = ledger.set_task_acked(master_id, false);
    record(
        ledger,
        master_id,
        &master.project_id,
        None,
        EVENT_MASTER_RETRYING,
        json!({
            "employee_id": "elvin",
            "master": true,
            "retried_count": retried.len(),
            "retried": retried,
            "instruction": extra_note
        }),
    )?;

    let names: Vec<String> = retried
        .iter()
        .map(|r| format!("[{}] {}", r.project_name, r.title))
        .collect();
    let summary_ko = format!(
        "성공한 작업은 유지하고 오류 {}건만 다시 시작했습니다: {}",
        retried.len(),
        names.join(" · ")
    );
    Ok(MasterRetryOutcome {
        master_task_id: master_id.to_string(),
        retried_count: retried.len(),
        retried,
        summary_ko,
    })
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

    /// Minimal worker mock that only reports who it was given.
    struct FakeSteps {
        worked: RefCell<Vec<(String, String)>>,
        work_error: Option<String>,
        merge_error: Option<String>,
        merged: RefCell<Vec<String>>,
    }

    impl FakeSteps {
        fn new() -> Self {
            Self {
                worked: RefCell::new(Vec::new()),
                work_error: None,
                merge_error: None,
                merged: RefCell::new(Vec::new()),
            }
        }
    }

    impl AutopilotSteps for FakeSteps {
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
            let provider = assignment
                .and_then(|a| a.provider_override.clone())
                .unwrap_or_else(|| employee.default_provider.clone());
            self.worked
                .borrow_mut()
                .push((employee.id.clone(), provider));
            Ok(WorkStep {
                run_id: format!("run-for-{task_id}"),
                final_state: "ready_for_human_merge".to_string(),
                failure_reason: None,
                preserved_commit: Some("abc123".to_string()),
                repair_feedback: None,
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
        let steps = FakeSteps::new();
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
        let mut steps = FakeSteps::new();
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
        let steps = FakeSteps::new();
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
                ("waiting".to_string(), Some("jean".to_string())),
                ("work".to_string(), Some("jean".to_string())),
                ("merge".to_string(), Some("jean".to_string()))
            ]
        );
        let kinds: Vec<String> = events(&ledger, &task_id).into_iter().map(|e| e.0).collect();
        assert_eq!(
            kinds,
            vec![EVENT_COUNCIL_FINISHED, EVENT_DISPATCHED, EVENT_FINISHED]
        );
        let finished = last_detail(&ledger, &task_id);
        assert_eq!(finished["final_state"], "ready_for_human_merge");
        assert_eq!(finished["employee_id"], "jean");
    }

    #[test]
    fn no_assigned_employee_stops_with_a_reason() {
        let (_dir, mut ledger, task_id) = setup();
        let steps = FakeSteps::new();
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
        let steps = FakeSteps::new();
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
        let steps = FakeSteps::new();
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
        let mut steps = FakeSteps::new();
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

        // Sent again: Elvin solo approval already left the task ready, so it is not recorded a second time.
        let steps = FakeSteps::new();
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
                .filter(|k| k.as_str() == EVENT_COUNCIL_FINISHED)
                .count(),
            1
        );
        assert_eq!(last_detail(&ledger, &task_id)["stage"], "dispatch");
    }

    #[test]
    fn a_task_that_waits_for_approval_is_not_run() {
        let (_dir, mut ledger, _) = setup();
        let task_id = new_task(&mut ledger, "Needs approval", "approval_pending");
        let steps = FakeSteps::new();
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
        let steps = FakeSteps::new();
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
        let steps = FakeSteps::new();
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

        // Continuation task carries attempt #1 marker, preserves original title/description,
        // and stays in the exact same chat thread room (`thread_id`).
        let orig = ledger
            .get_task(&task_id)
            .expect("get orig")
            .expect("orig exists");
        let cont = ledger
            .get_task(&resumed[0].task_id)
            .expect("get cont")
            .expect("cont exists");
        assert_eq!(cont.title, "Fix the thing");
        assert!(cont.description.contains("[재시작 자동 이어받기 #1:"));
        assert!(cont.description.contains("details"));
        assert_eq!(
            cont.thread_id.as_deref(),
            orig.thread_id.as_deref().or(Some(orig.id.as_str()))
        );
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
    fn plan_only_consult_job_completes_without_worker() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new();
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
            vec![("consult".to_string(), Some("elvin".to_string()))]
        );
        let task = ledger.get_task(&task_id).expect("get").expect("task");
        assert_eq!(task.state, "completed");
        let detail = last_detail(&ledger, &task_id);
        assert_eq!(detail["employee_id"], "elvin");
        assert_eq!(detail["final_state"], "consult_completed");
        assert_eq!(detail["plan_only"], true);
    }

    #[test]
    fn parse_parallel_limit_supports_unlimited_and_bounded_values() {
        assert_eq!(parse_parallel_limit(Some("unlimited".to_string()), 5), 0);
        assert_eq!(parse_parallel_limit(Some("0".to_string()), 5), 0);
        assert_eq!(parse_parallel_limit(Some("none".to_string()), 5), 0);
        assert_eq!(parse_parallel_limit(Some("5".to_string()), 5), 5);
        assert_eq!(parse_parallel_limit(None, 5), 5);
    }

    #[test]
    fn merge_hold_kinds_from_d045_and_d046_are_named_and_need_attention() {
        let guardrail = merge_problem_kind(
            "merge not done: diff guardrail blocked automatic merge for run r1: secret_file",
        );
        assert_eq!(guardrail, "diff_guardrail");
        let post_gate = merge_problem_kind(
            "merge not done: post-merge verification gate failed after base branch advanced: tests",
        );
        assert_eq!(post_gate, "post_merge_gate_failed");

        for kind in [
            "conflict",
            "branch_moved",
            "review_failed",
            "post_merge_gate_failed",
            "diff_guardrail",
        ] {
            assert!(merge_kind_needs_attention(kind), "{kind}");
        }
        // These wait for the person's own merge (or a folder clean-up); the work itself is fine.
        for kind in [
            "auto_merge_off",
            "uncommitted_changes",
            "weakening",
            "other",
        ] {
            assert!(!merge_kind_needs_attention(kind), "{kind}");
            assert!(!merge_kind_counts_as_error(kind), "{kind}");
        }
        // Redo-or-fix holds count as an error of a master order; a diff-guardrail hold needs a
        // look but the work passed, so a bulk "retry the errors" must not pick it up.
        for kind in [
            "conflict",
            "branch_moved",
            "review_failed",
            "post_merge_gate_failed",
        ] {
            assert!(merge_kind_counts_as_error(kind), "{kind}");
        }
        assert!(!merge_kind_counts_as_error("diff_guardrail"));
    }

    #[test]
    fn master_shows_a_diff_guardrail_hold_as_needing_a_look_but_never_retries_it() {
        let mut ledger = Ledger::open_in_memory().expect("db");
        ledger
            .init_project(ProjectInput {
                project_id: Some("hq".to_string()),
                name: "프로젝트 전체 관리".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "HQ".to_string(),
                objective: "obj".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("hq");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "armin".to_string(),
                display_name: "아르민".to_string(),
                default_provider: "codex-cli".to_string(),
                default_model_id: "gpt-5.4".to_string(),
                default_reasoning_effort: "high".to_string(),
                capabilities: vec![],
                availability: "available".to_string(),
            })
            .expect("armin");
        let child_input = |title: &str| TaskInput {
            project_id: "hq".to_string(),
            goal_version_id: None,
            origin: "pwa".to_string(),
            request_hash: None,
            title: title.to_string(),
            description: "묶음 작업".to_string(),
            policy_state: "auto_allowed".to_string(),
        };
        let master = ledger
            .create_master_task(child_input("가드레일 보류 묶음"))
            .expect("master");
        let guard_child = ledger
            .create_task_with_hierarchy(child_input("옛 테이블 정리"), Some(&master.id), "child")
            .expect("guard child");
        let gate_child = ledger
            .create_task_with_hierarchy(child_input("정산 화면 수정"), Some(&master.id), "child")
            .expect("gate child");
        let run_input = |task_id: &str| RunInput {
            task_id: task_id.to_string(),
            employee_id: "armin".to_string(),
            parent_run_id: None,
            provider_override: None,
            model_override: None,
            reasoning_override: None,
        };

        let guard_run = ledger.create_run(run_input(&guard_child.id)).expect("run");
        ledger
            .record_diff_guardrails(
                "hq",
                &guard_child.id,
                &guard_run.id,
                &[crate::diff_guardrail::DiffGuardrailFinding {
                    kind: crate::diff_guardrail::KIND_DESTRUCTIVE_SQL.to_string(),
                    path: "migrations/0042_cleanup.sql".to_string(),
                    explanation_ko: "테이블을 통째로 지우는 SQL 문이 추가됐습니다.".to_string(),
                    detail: "DROP TABLE statement added".to_string(),
                    evidence: vec!["DROP TABLE legacy_sessions;".to_string()],
                }],
            )
            .expect("record guardrail");
        record(
            &mut ledger,
            &guard_child.id,
            "hq",
            Some(&guard_run.id),
            EVENT_FINISHED,
            json!({
                "final_state": "ready_for_human_merge",
                "employee_id": "armin",
                "merge": {
                    "status": "needs_ceo",
                    "kind": "diff_guardrail",
                    "reason": "merge not done: diff guardrail blocked automatic merge for run r1"
                }
            }),
        )
        .expect("guard fin");

        let gate_run = ledger.create_run(run_input(&gate_child.id)).expect("run");
        record(
            &mut ledger,
            &gate_child.id,
            "hq",
            Some(&gate_run.id),
            EVENT_FINISHED,
            json!({
                "final_state": "ready_for_human_merge",
                "employee_id": "armin",
                "merge": {
                    "status": "needs_ceo",
                    "kind": "post_merge_gate_failed",
                    "reason": "merge not done: post-merge verification gate failed after base branch advanced: tests"
                }
            }),
        )
        .expect("gate fin");

        let view = build_master_task_view(&ledger, &master.id).expect("view");
        assert_eq!(view.total_count, 2);
        assert_eq!(view.needs_merge_count, 2);
        // Only the work that has to be redone is an error.
        assert_eq!(view.failed_count, 1);
        assert_eq!(view.succeeded_count, 1);

        let guard_view = view
            .children
            .iter()
            .find(|c| c.task_id == guard_child.id)
            .expect("guard child view");
        assert_eq!(guard_view.status, "ready_to_merge");
        assert!(!guard_view.has_error);
        assert_eq!(
            guard_view.merge_problem_kind.as_deref(),
            Some("diff_guardrail")
        );
        assert_eq!(child_status_ko(guard_view), "합병 보류 · 확인 필요");
        let guardrails = guard_view
            .diff_guardrails
            .as_ref()
            .expect("the screen gets the guardrail findings of the child");
        assert_eq!(guardrails["findings"].as_array().map(Vec::len), Some(1));
        assert_eq!(guardrails["findings"][0]["kind"], "destructive_sql");
        assert_eq!(guardrails["auto_approval_blocked"], false);

        let gate_view = view
            .children
            .iter()
            .find(|c| c.task_id == gate_child.id)
            .expect("gate child view");
        assert!(gate_view.has_error);
        assert_eq!(child_status_ko(gate_view), "합병 보류 · 확인 필요");
        assert!(gate_view.diff_guardrails.is_none());

        // "Retry the errors" redoes the post-merge-gate child only; the guardrail child keeps
        // its verified work and stays where it is.
        let retry = retry_master_failed_children(&mut ledger, &master.id, None, None, false)
            .expect("retry errors");
        assert_eq!(retry.retried_count, 1);
        assert_eq!(retry.retried[0].old_task_id, gate_child.id);
        let after = build_master_task_view(&ledger, &master.id).expect("view after retry");
        let guard_after = after
            .children
            .iter()
            .find(|c| c.task_id == guard_child.id)
            .expect("guard child is still an active child");
        assert_eq!(guard_after.status, "ready_to_merge");
        assert_eq!(guard_after.run_id.as_deref(), Some(guard_run.id.as_str()));
    }

    #[test]
    fn runner_entry_of_a_new_job_starts_at_prepare_not_council() {
        let direct = CurrentJob::taken_by_runner("task-1", Some("jean".to_string()));
        assert_eq!(direct.task_id, "task-1");
        assert_eq!(direct.stage, "prepare");
        assert_eq!(direct.employee_id.as_deref(), Some("jean"));
        let queued = CurrentJob::taken_by_runner("task-2", None);
        assert_eq!(queued.stage, "prepare");
        assert_eq!(queued.employee_id, None);
    }

    #[test]
    fn latest_by_task_remembers_the_council_tier_across_later_events() {
        let (_dir, mut ledger, task_id) = setup();
        let tier_of = |ledger: &Ledger| {
            let progress = latest_by_task(ledger).expect("latest");
            let entry = progress
                .into_iter()
                .find(|p| p.task_id == task_id)
                .expect("task entry");
            (entry.event_type, entry.council_tier)
        };
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_COUNCIL_FINISHED,
            json!({ "decision": "proceed", "council_tier": "tier3_full_council" }),
        )
        .expect("council finished");
        // The dispatch event carries no tier of its own, but the screen still has to know a
        // Council sat while the job waits for a slot.
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_DISPATCHED,
            json!({ "employee_id": "jean" }),
        )
        .expect("dispatched");
        assert_eq!(
            tier_of(&ledger),
            (
                EVENT_DISPATCHED.to_string(),
                Some("tier3_full_council".to_string())
            )
        );
        // A new queue entry is a new attempt: the old tier must not leak into it.
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_QUEUED,
            json!({ "solo": false, "plan_only": false }),
        )
        .expect("queued again");
        assert_eq!(tier_of(&ledger), (EVENT_QUEUED.to_string(), None));
    }

    type StageLog = RefCell<Vec<(String, Option<String>)>>;

    fn pre_coding_stage_names(stages: &StageLog) -> Vec<String> {
        stages
            .borrow()
            .iter()
            .map(|(stage, _)| stage.clone())
            .filter(|stage| matches!(stage.as_str(), "prepare" | "consult" | "council"))
            .collect()
    }

    #[test]
    fn direct_task_never_reports_the_council_stage() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = FakeSteps::new();
        let stages: StageLog = RefCell::new(Vec::new());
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
        .expect("direct job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(steps.worked.borrow().len(), 1);
        // No Council sat and Elvin ran no solo step, so the first stage the job reports itself
        // is the employee's slot. The runner shows `prepare` until then.
        assert_eq!(pre_coding_stage_names(&stages), Vec::<String>::new());
        assert_eq!(
            stages.borrow().first().cloned(),
            Some(("waiting".to_string(), Some("jean".to_string())))
        );
    }

    struct SoloConsultSteps {
        inner: FakeSteps,
        consult: Result<Option<String>, String>,
    }

    impl AutopilotSteps for SoloConsultSteps {
        fn consult(&self, _ledger: &mut Ledger, _task_id: &str) -> CoreResult<Option<String>> {
            match &self.consult {
                Ok(v) => Ok(v.clone()),
                Err(msg) => Err(CoreError::InvalidState(msg.clone())),
            }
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

    fn consult_job(task_id: &str) -> AutopilotJob {
        AutopilotJob {
            task_id: task_id.to_string(),
            assign_to: Some("elvin".to_string()),
            solo: false,
            plan_only: true,
        }
    }

    #[test]
    fn solo_consult_reports_the_consult_stage_and_never_council() {
        let (_dir, mut ledger, task_id) = setup();
        let steps = SoloConsultSteps {
            inner: FakeSteps::new(),
            consult: Ok(Some("엘빈 단독 보고".to_string())),
        };
        let stages: StageLog = RefCell::new(Vec::new());
        let last = run_job(
            &mut ledger,
            &consult_job(&task_id),
            &steps,
            &Unlimited,
            &|s, e| {
                stages
                    .borrow_mut()
                    .push((s.to_string(), e.map(str::to_string)))
            },
        )
        .expect("consult job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(
            *stages.borrow(),
            vec![("consult".to_string(), Some("elvin".to_string()))]
        );
    }

    #[test]
    fn solo_consult_failure_stops_at_the_consult_stage() {
        let (_dir, mut ledger, task_id) = setup();
        let steps = SoloConsultSteps {
            inner: FakeSteps::new(),
            consult: Err("elvin consult timed out".to_string()),
        };
        let last = run_job(
            &mut ledger,
            &consult_job(&task_id),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("stopped consult job");
        assert_eq!(last, EVENT_STOPPED);
        let detail = last_detail(&ledger, &task_id);
        assert_eq!(detail["stage"], "consult");
        assert!(detail["reason"]
            .as_str()
            .unwrap_or("")
            .contains("elvin consult timed out"));
    }

    #[test]
    fn solo_approval_record_failure_stops_at_prepare_not_council() {
        let (dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        // Make the approval record itself fail: no Council sat, so the stop must not say so.
        let side = rusqlite::Connection::open(dir.path().join("ledger.sqlite3")).expect("side db");
        side.execute_batch(
            "CREATE TRIGGER refuse_council_sessions BEFORE INSERT ON council_sessions \
             BEGIN SELECT RAISE(ABORT, 'approval record refused'); END;",
        )
        .expect("trigger");
        drop(side);
        let steps = FakeSteps::new();
        let stages: StageLog = RefCell::new(Vec::new());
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
        .expect("stopped job");
        assert_eq!(last, EVENT_STOPPED);
        assert!(steps.worked.borrow().is_empty());
        assert!(stages.borrow().is_empty());
        let detail = last_detail(&ledger, &task_id);
        assert_eq!(detail["stage"], "prepare");
        assert_eq!(detail["stage_schema"], 2);
        assert!(detail["reason"]
            .as_str()
            .unwrap_or("")
            .contains("approval record refused"));
    }

    struct RerouteFakeSteps {
        worked_by: RefCell<Vec<(String, String)>>,
    }

    impl AutopilotSteps for RerouteFakeSteps {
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
                    repair_feedback: None,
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
                    repair_feedback: None,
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
        let last =
            run_job(&mut ledger, &job, &steps, &Unlimited, &|_, _| {}).expect("rerouted job");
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
        let second_last =
            run_job(&mut ledger, &second_job, &steps, &Unlimited, &|_, _| {}).expect("second job");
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
        let last = run_job(&mut ledger, &job, &steps, &Unlimited, &|_, _| {}).expect("capped job");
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

    #[test]
    fn global_auto_detector_enables_preflight_and_detects_rust_python_node_go_manifests() {
        let dir = tempfile::tempdir().expect("tempdir");

        // 1. Rust root repo
        let rust_repo = dir.path().join("rust-svc");
        std::fs::create_dir_all(&rust_repo).expect("mkdir");
        std::fs::write(rust_repo.join("Cargo.toml"), "[package]\nname=\"x\"\n").expect("w");
        std::fs::write(rust_repo.join("Cargo.lock"), "# lock\n").expect("w");
        let rust_auto = detect_global_project_worker_settings(&rust_repo).expect("rust auto");
        assert_eq!(rust_auto.stack, "rust");
        assert_eq!(rust_auto.allowed_paths, vec!["*"]);
        assert_eq!(rust_auto.verification_commands.len(), 4);
        assert!(rust_auto.verification_commands[1].contains(&"--locked".to_string()));

        // 2. TypeScript + Vitest repo (must pass `--run` so watch mode never hangs)
        let ts_repo = dir.path().join("ts-web");
        std::fs::create_dir_all(&ts_repo).expect("mkdir");
        std::fs::write(ts_repo.join("tsconfig.json"), "{}").expect("w");
        std::fs::write(
            ts_repo.join("package.json"),
            r#"{"scripts":{"lint":"eslint .","test":"vitest"}}"#,
        )
        .expect("w");
        let ts_auto = detect_global_project_worker_settings(&ts_repo).expect("ts auto");
        assert_eq!(ts_auto.stack, "node");
        assert!(ts_auto
            .verification_commands
            .iter()
            .any(|cmd| cmd.contains(&"--run".to_string())));

        // 3. Go repo
        let go_repo = dir.path().join("go-api");
        std::fs::create_dir_all(&go_repo).expect("mkdir");
        std::fs::write(go_repo.join("go.mod"), "module example.com/m\n").expect("w");
        let go_auto = detect_global_project_worker_settings(&go_repo).expect("go auto");
        assert_eq!(go_auto.stack, "go");
        assert_eq!(go_auto.verification_commands.len(), 2);

        // 4. Python project with pyproject.toml + tests passes preflight WITHOUT manual settings
        let py_repo = dir.path().join("py-pkg");
        std::fs::create_dir_all(py_repo.join("tests")).expect("mkdir");
        let run_git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(&py_repo)
                .args(args)
                .status()
                .expect("git");
            assert!(status.success(), "git {args:?} failed");
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        std::fs::write(
            py_repo.join("pyproject.toml"),
            "[tool.pytest.ini_options]\n",
        )
        .expect("w");
        std::fs::write(
            py_repo.join("tests").join("test_ok.py"),
            "def test_ok():\n    assert 1 == 1\n",
        )
        .expect("w");
        run_git(&["add", "."]);
        run_git(&["commit", "-m", "init"]);

        let mut ledger = Ledger::open(dir.path().join("auto-gate.sqlite3")).expect("ledger");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "jean".to_string(),
                display_name: "Jean".to_string(),
                default_provider: "claude-cli".to_string(),
                default_model_id: "claude-sonnet-4-6".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: Vec::new(),
                availability: "available".to_string(),
            })
            .expect("seed jean");
        ledger
            .init_project(ProjectInput {
                project_id: Some("pypkg".to_string()),
                name: "Python Package".to_string(),
                repository_root: py_repo.to_string_lossy().to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "python manifest".to_string(),
                objective: "obj".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("init pypkg");
        let task = ledger
            .create_task(TaskInput {
                project_id: "pypkg".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "add helper".to_string(),
                description: "add helper".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        let preflight = check_task_preflight(&ledger, &task.id, Some("jean")).expect("preflight");
        assert!(
            preflight.is_none(),
            "manifest-backed Python project should pass preflight via global auto-detector, got {preflight:?}"
        );
    }

    struct SelfRepairSteps {
        inner: FakeSteps,
        first_trigger: &'static str,
        second_also_fails: bool,
        repair_calls: RefCell<Vec<(String, String)>>,
    }

    impl AutopilotSteps for SelfRepairSteps {
        fn work(
            &self,
            _ledger: &mut Ledger,
            task_id: &str,
            _employee: &EmployeeRecord,
            _assignment: Option<&ProjectAssignmentRecord>,
        ) -> CoreResult<WorkStep> {
            Ok(WorkStep {
                run_id: format!("attempt1-{task_id}"),
                final_state: if self.first_trigger == "verification_failed" {
                    "failed".to_string()
                } else {
                    "ready_for_human_merge".to_string()
                },
                failure_reason: if self.first_trigger == "verification_failed" {
                    Some("worker verification gate failed: cargo test (exit 101)".to_string())
                } else {
                    None
                },
                preserved_commit: if self.first_trigger == "verification_failed" {
                    None
                } else {
                    Some("c0ffee1".to_string())
                },
                repair_feedback: Some(WorkerRepairFeedback {
                    trigger: self.first_trigger.to_string(),
                    summary: "1차 오류 발견".to_string(),
                    repair_instruction: "error[E0425]: missing variable `total`".to_string(),
                }),
            })
        }

        fn repair_work(
            &self,
            _ledger: &mut Ledger,
            task_id: &str,
            _employee: &EmployeeRecord,
            _assignment: Option<&ProjectAssignmentRecord>,
            previous_run_id: &str,
            repair_instruction: &str,
        ) -> CoreResult<Option<WorkStep>> {
            self.repair_calls
                .borrow_mut()
                .push((previous_run_id.to_string(), repair_instruction.to_string()));
            if self.second_also_fails {
                Ok(Some(WorkStep {
                    run_id: format!("attempt2-failed-{task_id}"),
                    final_state: "failed".to_string(),
                    failure_reason: Some(
                        "worker verification gate failed: cargo test (exit 101)".to_string(),
                    ),
                    preserved_commit: None,
                    // Even if populated, run_job must cap at 1 repair and never loop!
                    repair_feedback: Some(WorkerRepairFeedback {
                        trigger: "verification_failed".to_string(),
                        summary: "2차 오류".to_string(),
                        repair_instruction: "still broken".to_string(),
                    }),
                }))
            } else {
                Ok(Some(WorkStep {
                    run_id: format!("attempt2-ok-{task_id}"),
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: Some("fixed777".to_string()),
                    repair_feedback: None,
                }))
            }
        }

        fn merge(&self, ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
            self.inner.merge(ledger, run_id)
        }
    }

    #[test]
    fn worker_self_repair_fixes_verification_or_review_failure_in_one_shot_and_never_loops() {
        // 1. Attempt 1 fails verification -> 1-shot self-repair succeeds -> auto-merges!
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = SelfRepairSteps {
            inner: FakeSteps::new(),
            first_trigger: "verification_failed",
            second_also_fails: false,
            repair_calls: RefCell::new(Vec::new()),
        };
        let last = run_job_with_repair_budgets(
            &mut ledger,
            &job(&task_id, None),
            &steps,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(1, 1),
        )
        .expect("self repair job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(steps.repair_calls.borrow().len(), 1);
        assert!(steps.repair_calls.borrow()[0].1.contains("error[E0425]"));
        let evs = events(&ledger, &task_id);
        assert!(evs.iter().any(|(kind, _)| kind == EVENT_SELF_REPAIR));
        let fin = last_detail(&ledger, &task_id);
        assert_eq!(fin["self_repaired"], true);
        assert_eq!(fin["merge"]["status"], "merged");

        // 2. Hard 1-shot cap: when Attempt 2 also fails, repair_work is called ONCE (never twice).
        let task2 = new_task(&mut ledger, "still broken", "auto_allowed");
        let failing_steps = SelfRepairSteps {
            inner: FakeSteps::new(),
            first_trigger: "verification_failed",
            second_also_fails: true,
            repair_calls: RefCell::new(Vec::new()),
        };
        let last2 = run_job_with_repair_budgets(
            &mut ledger,
            &job(&task2, None),
            &failing_steps,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(1, 1),
        )
        .expect("capped repair job");
        assert_eq!(last2, EVENT_FINISHED);
        assert_eq!(
            failing_steps.repair_calls.borrow().len(),
            1,
            "self-repair must be strictly capped at 1 retry"
        );
        let fin2 = last_detail(&ledger, &task2);
        assert_eq!(fin2["final_state"], "failed");
    }

    #[test]
    fn ledger_enforces_at_most_one_repair_child_run_and_protects_weakening_runs_from_supersede() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).expect("mkdir");
        let run_git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .status()
                .expect("git");
            assert!(status.success());
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "t@example.com"]);
        run_git(&["config", "user.name", "T"]);
        std::fs::write(repo.join("a.txt"), "1\n").expect("w");
        run_git(&["add", "."]);
        run_git(&["commit", "-m", "init"]);

        let mut ledger = Ledger::open(dir.path().join("repair-ledger.sqlite3")).expect("ledger");
        for (id, provider) in [("elvin", "gemini-cli"), ("jean", "claude-cli")] {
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
                .expect("seed employee");
        }
        ledger
            .init_project(ProjectInput {
                project_id: Some("p".to_string()),
                name: "P".to_string(),
                repository_root: repo.to_string_lossy().to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "s".to_string(),
                objective: "o".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("init");
        let task = ledger
            .create_task(TaskInput {
                project_id: "p".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                request_hash: None,
                title: "t".to_string(),
                description: "d".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        ledger.record_elvin_solo_approval(&task.id).expect("ready");

        let (run1, _) = ledger
            .create_worker_run(crate::core::WorkerRunInput {
                task_id: task.id.clone(),
                employee_id: "jean".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt1".to_string(),
                worktree_path: repo.display().to_string(),
                branch_name: "codex/v2-worker/wt1".to_string(),
                base_commit: "0000000".to_string(),
            })
            .expect("run1");
        ledger
            .supersede_queued_run_for_repair(&run1.id, "cross-model review fail")
            .expect("supersede run1");

        // Attempt 2 (child of run1) succeeds at the ledger level.
        let (run2, _) = ledger
            .create_worker_run(crate::core::WorkerRunInput {
                task_id: task.id.clone(),
                employee_id: "jean".to_string(),
                parent_run_id: Some(run1.id.clone()),
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt2".to_string(),
                worktree_path: repo.display().to_string(),
                branch_name: "codex/v2-worker/wt2".to_string(),
                base_commit: "0000000".to_string(),
            })
            .expect("run2");
        assert_eq!(run2.parent_run_id.as_deref(), Some(run1.id.as_str()));
        ledger
            .fail_or_block_run(&run2.id, "failed", "still failed")
            .expect("fail run2");

        // Attempt 3 MUST be refused by the ledger (hard 1-shot cap).
        let third = ledger.create_worker_run(crate::core::WorkerRunInput {
            task_id: task.id.clone(),
            employee_id: "jean".to_string(),
            parent_run_id: Some(run2.id.clone()),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            execution_mode: "worker_execution".to_string(),
            worktree_id: "wt3".to_string(),
            worktree_path: repo.display().to_string(),
            branch_name: "codex/v2-worker/wt3".to_string(),
            base_commit: "0000000".to_string(),
        });
        assert!(third.is_err(), "ledger must reject a 3rd run (2nd repair)");
    }

    #[test]
    fn elvin_packet_clauses_inject_only_for_packet_context() {
        assert!(elvin_plan_packet_clause(false).is_empty());
        assert!(elvin_plan_packet_clause(true).contains("PACKET_GUIDE.md"));
    }

    #[test]
    fn direct_autopilot_still_keeps_plan_only_consult_mode() {
        let (_dir, mut ledger, task_id) = setup();
        let steps = FakeSteps::new();
        let job = AutopilotJob {
            task_id: task_id.clone(),
            assign_to: None,
            solo: false,
            plan_only: true,
        };
        let last = run_job(&mut ledger, &job, &steps, &Unlimited, &|_, _| {})
            .expect("plan only under direct autopilot");
        assert_eq!(last, EVENT_FINISHED);
        assert!(steps.worked.borrow().is_empty());
        let detail = last_detail(&ledger, &task_id);
        assert_eq!(detail["final_state"], "consult_completed");
        assert_eq!(detail["plan_only"], true);
    }

    struct MultiRepairSteps {
        succeed_on_repair: Option<usize>,
        repair_calls: RefCell<usize>,
    }

    impl AutopilotSteps for MultiRepairSteps {
        fn work(
            &self,
            _ledger: &mut Ledger,
            _task_id: &str,
            _employee: &EmployeeRecord,
            _assignment: Option<&ProjectAssignmentRecord>,
        ) -> CoreResult<WorkStep> {
            Ok(WorkStep {
                run_id: "run-0".to_string(),
                final_state: "failed".to_string(),
                failure_reason: Some("compile error 0".to_string()),
                preserved_commit: None,
                repair_feedback: Some(WorkerRepairFeedback {
                    trigger: "verification_failed".to_string(),
                    summary: "compile error 0".to_string(),
                    repair_instruction: "fix error 0".to_string(),
                }),
            })
        }
        fn repair_work(
            &self,
            _ledger: &mut Ledger,
            _task_id: &str,
            _employee: &EmployeeRecord,
            _assignment: Option<&ProjectAssignmentRecord>,
            _previous_run_id: &str,
            _repair_instruction: &str,
        ) -> CoreResult<Option<WorkStep>> {
            let n = {
                let mut c = self.repair_calls.borrow_mut();
                *c += 1;
                *c
            };
            if self.succeed_on_repair == Some(n) {
                Ok(Some(WorkStep {
                    run_id: format!("run-{n}"),
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: Some(format!("commit-{n}")),
                    repair_feedback: None,
                }))
            } else {
                Ok(Some(WorkStep {
                    run_id: format!("run-{n}"),
                    final_state: "failed".to_string(),
                    failure_reason: Some(format!("compile error {n}")),
                    preserved_commit: None,
                    repair_feedback: Some(WorkerRepairFeedback {
                        trigger: "verification_failed".to_string(),
                        summary: format!("compile error {n}"),
                        repair_instruction: format!("fix error {n}"),
                    }),
                }))
            }
        }
        fn merge(&self, _ledger: &mut Ledger, _run_id: &str) -> CoreResult<MergeStep> {
            Ok(MergeStep {
                merge_commit: "merged-multi-repair".to_string(),
            })
        }
    }

    #[test]
    fn worker_self_repair_loop_iterates_up_to_four_attempts_and_caps_cleanly() {
        // 1) Succeeds on repair attempt 3 of 4.
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps_pass = MultiRepairSteps {
            succeed_on_repair: Some(3),
            repair_calls: RefCell::new(0),
        };
        let last = run_job_with_repair_budgets(
            &mut ledger,
            &job(&task_id, None),
            &steps_pass,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(4, 1),
        )
        .expect("pass on 3rd repair");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(*steps_pass.repair_calls.borrow(), 3);
        let fin = last_detail(&ledger, &task_id);
        assert_eq!(fin["final_state"], "ready_for_human_merge");
        assert_eq!(fin["self_repaired"], true);
        assert_eq!(fin["self_repair_attempts"], 3);

        // 2) Fails every attempt -> stops strictly after 4 repairs (never 5).
        let task2 = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "계속 실패하는 버그 수정".to_string(),
                description: "테스트 실패 수정".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("task2");
        let steps_cap = MultiRepairSteps {
            succeed_on_repair: None,
            repair_calls: RefCell::new(0),
        };
        let last2 = run_job_with_repair_budgets(
            &mut ledger,
            &job(&task2.id, None),
            &steps_cap,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(4, 1),
        )
        .expect("cap at 4 repairs");
        assert_eq!(last2, EVENT_FINISHED);
        assert_eq!(*steps_cap.repair_calls.borrow(), 4);
        let fin2 = last_detail(&ledger, &task2.id);
        assert_eq!(fin2["final_state"], "failed");
        assert_eq!(fin2["self_repair_attempts"], 4);

        // 3) Ledger enforces `max_repairs = 4`: allows initial + 4 repairs, rejects 5th repair.
        let task3 = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "레저 4회 자가수정 체인 검증".to_string(),
                description: "검증".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("task3");
        ledger
            .record_elvin_solo_approval(&task3.id)
            .expect("approve");
        let mut prev_id: Option<String> = None;
        for idx in 0..=4 {
            let (run, _) = ledger
                .create_worker_run_with_max_repairs(
                    crate::core::WorkerRunInput {
                        task_id: task3.id.clone(),
                        employee_id: "jean".to_string(),
                        parent_run_id: prev_id.clone(),
                        provider_override: None,
                        model_override: None,
                        reasoning_override: None,
                        execution_mode: "worker_execution".to_string(),
                        worktree_id: format!("wt-m{idx}"),
                        worktree_path: ".".to_string(),
                        branch_name: format!("codex/v2-worker/wt-m{idx}"),
                        base_commit: "0000000".to_string(),
                    },
                    4,
                )
                .expect("run within cap");
            ledger
                .fail_or_block_run(&run.id, "failed", "still failing")
                .expect("fail run");
            prev_id = Some(run.id);
        }
        let sixth = ledger.create_worker_run_with_max_repairs(
            crate::core::WorkerRunInput {
                task_id: task3.id.clone(),
                employee_id: "jean".to_string(),
                parent_run_id: prev_id,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt-m5".to_string(),
                worktree_path: ".".to_string(),
                branch_name: "codex/v2-worker/wt-m5".to_string(),
                base_commit: "0000000".to_string(),
            },
            4,
        );
        assert!(
            sixth.is_err(),
            "ledger must reject 5th self-repair (6th run)"
        );
    }

    #[test]
    fn master_fan_in_aggregates_partial_failure_and_retries_only_errored_child() {
        let mut ledger = Ledger::open_in_memory().expect("db");
        ledger
            .init_project(ProjectInput {
                project_id: Some("hq".to_string()),
                name: "프로젝트 전체 관리".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "HQ".to_string(),
                objective: "obj".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("hq");
        ledger
            .init_project(ProjectInput {
                project_id: Some("proj-a".to_string()),
                name: "네이버키트".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "A".to_string(),
                objective: "obj".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("proj-a");
        ledger
            .init_project(ProjectInput {
                project_id: Some("proj-b".to_string()),
                name: "셀프배포".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "B".to_string(),
                objective: "obj".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("proj-b");
        for (eid, name) in [("elvin", "엘빈 단장"), ("armin", "아르민"), ("jean", "장")] {
            ledger
                .seed_employee(EmployeeInput {
                    employee_id: eid.to_string(),
                    display_name: name.to_string(),
                    default_provider: "fixture".to_string(),
                    default_model_id: "fixture-model".to_string(),
                    default_reasoning_effort: "medium".to_string(),
                    capabilities: vec!["code".to_string()],
                    availability: "available".to_string(),
                })
                .expect("emp");
        }
        assign_project(&mut ledger, "proj-a", "armin");
        assign_project(&mut ledger, "proj-b", "jean");

        let master = ledger
            .create_master_task(TaskInput {
                project_id: "hq".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "네이버키트와 셀프배포 ncpt 차단기 동시 연동".to_string(),
                description: "두 프로젝트에 ncpt 차단기를 동시에 적용해 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("master");
        let child_a = ledger
            .create_task_with_hierarchy(
                TaskInput {
                    project_id: "proj-a".to_string(),
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "네이버키트 공용 모듈 추가".to_string(),
                    description: "공용 모듈 추가".to_string(),
                    policy_state: "auto_allowed".to_string(),
                },
                Some(&master.id),
                "child",
            )
            .expect("child a");
        let child_b = ledger
            .create_task_with_hierarchy(
                TaskInput {
                    project_id: "proj-b".to_string(),
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "셀프배포 차단기 연결".to_string(),
                    description: "차단기 연결".to_string(),
                    policy_state: "auto_allowed".to_string(),
                },
                Some(&master.id),
                "child",
            )
            .expect("child b");
        record(
            &mut ledger,
            &master.id,
            "hq",
            None,
            EVENT_MASTER_DISPATCHED,
            json!({ "employee_id": "elvin", "master": true, "child_count": 2 }),
        )
        .expect("master dispatched");

        // Master tasks must NEVER appear in `unfinished_tasks` (startup worker recovery).
        let unfinished = unfinished_tasks(&ledger).expect("unfinished");
        assert!(!unfinished.iter().any(|(tid, _)| tid == &master.id));

        struct ScriptedSteps {
            fail_task_id: String,
        }
        impl AutopilotSteps for ScriptedSteps {
            fn work(
                &self,
                _ledger: &mut Ledger,
                task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                if task_id == self.fail_task_id {
                    Ok(WorkStep {
                        run_id: format!("run-fail-{task_id}"),
                        final_state: "failed".to_string(),
                        failure_reason: Some("API 키 경로 설정 누락".to_string()),
                        preserved_commit: None,
                        repair_feedback: None,
                    })
                } else {
                    Ok(WorkStep {
                        run_id: format!("run-ok-{task_id}"),
                        final_state: "completed".to_string(),
                        failure_reason: None,
                        preserved_commit: Some("abc1234".to_string()),
                        repair_feedback: None,
                    })
                }
            }
            fn merge(&self, _ledger: &mut Ledger, _run_id: &str) -> CoreResult<MergeStep> {
                Ok(MergeStep {
                    merge_commit: "def5678".to_string(),
                })
            }
        }

        let steps = ScriptedSteps {
            fail_task_id: child_b.id.clone(),
        };

        // 1. Child A finishes first -> master records progress (1/2), does NOT finish yet.
        let ev_a = run_job_with_repair_budgets(
            &mut ledger,
            &AutopilotJob {
                task_id: child_a.id.clone(),
                assign_to: None,
                solo: true,
                plan_only: false,
            },
            &steps,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(0, 0),
        )
        .expect("run child a");
        assert_eq!(ev_a, EVENT_FINISHED);
        let (_, mid_ev, mid_detail) = ledger
            .latest_autopilot_event_for_task(&master.id)
            .expect("ev")
            .expect("master ev");
        assert_eq!(mid_ev, EVENT_MASTER_PROGRESS);
        assert_eq!(mid_detail["done_count"], 1);
        assert_eq!(mid_detail["total_count"], 2);

        // 2. Child B fails -> master automatically aggregates as `master_partial_failed`.
        let ev_b = run_job_with_repair_budgets(
            &mut ledger,
            &AutopilotJob {
                task_id: child_b.id.clone(),
                assign_to: None,
                solo: true,
                plan_only: false,
            },
            &steps,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(0, 0),
        )
        .expect("run child b");
        assert_eq!(ev_b, EVENT_FINISHED);
        let (_, fin_ev, fin_detail) = ledger
            .latest_autopilot_event_for_task(&master.id)
            .expect("ev")
            .expect("master fin");
        assert_eq!(fin_ev, EVENT_FINISHED);
        assert_eq!(fin_detail["final_state"], "master_partial_failed");
        assert_eq!(fin_detail["succeeded_count"], 1);
        assert_eq!(fin_detail["failed_count"], 1);
        let report_ko = fin_detail["report_ko"].as_str().unwrap_or("");
        assert!(report_ko.contains("네이버키트"));
        assert!(report_ko.contains("셀프배포"));
        assert!(report_ko.contains("API 키 경로 설정 누락"));

        // Master is un-acked (in 확인 대기), while child tasks stay acked.
        let acked = ledger.list_acked_task_ids().expect("acked");
        assert!(!acked.contains(&master.id));
        assert!(acked.contains(&child_a.id));
        assert!(acked.contains(&child_b.id));

        // Duplicate aggregation call for the same fingerprint is a no-op.
        assert!(!maybe_aggregate_master_task(&mut ledger, &master.id, false).expect("dedup"));

        // 3. CEO retries ONLY the failed child with extra instruction -> Child A untouched!
        let retry = retry_master_failed_children(
            &mut ledger,
            &master.id,
            None,
            Some("환경변수 GEMINI_API_KEY_FILE 경로를 사용해서 다시 해결해 줘"),
            false,
        )
        .expect("retry failed");
        assert_eq!(retry.retried_count, 1);
        assert_eq!(retry.retried[0].old_task_id, child_b.id);
        let child_b2_id = retry.retried[0].new_task_id.clone();
        let child_b2 = ledger.get_task(&child_b2_id).expect("get b2").expect("b2");
        assert_eq!(child_b2.parent_task_id.as_deref(), Some(master.id.as_str()));
        assert_eq!(child_b2.task_kind, "child");
        assert!(child_b2.description.contains("GEMINI_API_KEY_FILE"));

        // 4. Retried Child B2 succeeds -> master re-aggregates as `master_completed` (2/2)!
        let ev_b2 = run_job_with_repair_budgets(
            &mut ledger,
            &AutopilotJob {
                task_id: child_b2_id,
                assign_to: None,
                solo: true,
                plan_only: false,
            },
            &steps,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(0, 0),
        )
        .expect("run child b2");
        assert_eq!(ev_b2, EVENT_FINISHED);
        let view = build_master_task_view(&ledger, &master.id).expect("view");
        assert_eq!(view.total_count, 2);
        assert_eq!(view.succeeded_count, 2);
        assert_eq!(view.failed_count, 0);
        assert_eq!(view.superseded_children.len(), 1);
        let (_, fin2_ev, fin2_detail) = ledger
            .latest_autopilot_event_for_task(&master.id)
            .expect("ev2")
            .expect("fin2");
        assert_eq!(fin2_ev, EVENT_FINISHED);
        assert_eq!(fin2_detail["final_state"], "master_completed");
    }

    #[test]
    fn cancel_master_task_cascades_to_active_children() {
        let mut ledger = Ledger::open_in_memory().expect("db");
        ledger
            .init_project(ProjectInput {
                project_id: Some("hq".to_string()),
                name: "프로젝트 전체 관리".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "HQ".to_string(),
                objective: "obj".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("hq");
        let master = ledger
            .create_master_task(TaskInput {
                project_id: "hq".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "취소 테스트 묶음".to_string(),
                description: "취소 테스트".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("master");
        let c1 = ledger
            .create_task_with_hierarchy(
                TaskInput {
                    project_id: "hq".to_string(),
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "자식 1".to_string(),
                    description: "자식 1".to_string(),
                    policy_state: "auto_allowed".to_string(),
                },
                Some(&master.id),
                "child",
            )
            .expect("c1");
        let c2 = ledger
            .create_task_with_hierarchy(
                TaskInput {
                    project_id: "hq".to_string(),
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "자식 2".to_string(),
                    description: "자식 2".to_string(),
                    policy_state: "auto_allowed".to_string(),
                },
                Some(&master.id),
                "child",
            )
            .expect("c2");

        let outcome = cancel_task(&mut ledger, &master.id, Some("대표님 취소")).expect("cancel");
        assert!(outcome.cancelled);
        for cid in [&c1.id, &c2.id] {
            let (_, et, d) = ledger
                .latest_autopilot_event_for_task(cid)
                .expect("ev")
                .expect("stopped");
            assert_eq!(et, EVENT_STOPPED);
            assert_eq!(d["stage"], "cancelled");
        }
    }

    #[test]
    fn conflict_auto_rebase_resolves_and_merges_while_dirty_never_rebases() {
        use std::cell::{Cell, RefCell};

        struct ConflictRebaseSteps {
            inner: FakeSteps,
            first_merge_err: String,
            merge_calls: Cell<usize>,
            repair_prompts: RefCell<Vec<String>>,
        }

        impl AutopilotSteps for ConflictRebaseSteps {
            fn work(
                &self,
                ledger: &mut Ledger,
                task_id: &str,
                employee: &EmployeeRecord,
                assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                self.inner.work(ledger, task_id, employee, assignment)
            }
            fn repair_work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                repair_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                self.repair_prompts
                    .borrow_mut()
                    .push(repair_instruction.to_string());
                Ok(Some(WorkStep {
                    run_id: "rebased-run-2".to_string(),
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: Some("r3bas3d".to_string()),
                    repair_feedback: None,
                }))
            }
            fn merge(&self, _ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
                let n = self.merge_calls.get() + 1;
                self.merge_calls.set(n);
                if n == 1 {
                    return Err(CoreError::InvalidState(self.first_merge_err.clone()));
                }
                assert_eq!(run_id, "rebased-run-2");
                Ok(MergeStep {
                    merge_commit: "m3rg3d_rebased".to_string(),
                })
            }
        }

        // 1. Conflict triggers AI auto-rebase, re-runs merge on the rebased run, and succeeds.
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps = ConflictRebaseSteps {
            inner: FakeSteps::new(),
            first_merge_err:
                "merge not done: the change conflicts with what is on the base branch now."
                    .to_string(),
            merge_calls: Cell::new(0),
            repair_prompts: RefCell::new(Vec::new()),
        };
        let last = run_job(
            &mut ledger,
            &job(&task_id, None),
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job");
        assert_eq!(last, EVENT_FINISHED);
        assert_eq!(steps.merge_calls.get(), 2);
        assert_eq!(steps.repair_prompts.borrow().len(), 1);
        assert!(steps.repair_prompts.borrow()[0].contains("[Conflict Auto-Rebase Attempt 1/"));
        let evs = events(&ledger, &task_id);
        assert!(evs.iter().any(|(kind, _)| kind == EVENT_CONFLICT_REBASE));
        let fin = last_detail(&ledger, &task_id);
        assert_eq!(fin["merge"]["status"], "merged");
        assert_eq!(fin["merge"]["merge_commit"], "m3rg3d_rebased");
        assert_eq!(fin["conflict_rebased"], true);
        assert_eq!(fin["conflict_rebase_attempts"], 1);

        // 2. Dirty uncommitted changes in checkout NEVER trigger conflict-rebase (protecting CEO files).
        let task2 = new_task(&mut ledger, "dirty checkout guard", "auto_allowed");
        let dirty_steps = ConflictRebaseSteps {
            inner: FakeSteps::new(),
            first_merge_err:
                "merge not done: uncommitted changes in the project folder touch the same files (login.rs)."
                    .to_string(),
            merge_calls: Cell::new(0),
            repair_prompts: RefCell::new(Vec::new()),
        };
        let last2 = run_job(
            &mut ledger,
            &job(&task2, None),
            &dirty_steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("job2");
        assert_eq!(last2, EVENT_FINISHED);
        assert_eq!(dirty_steps.merge_calls.get(), 1);
        assert!(dirty_steps.repair_prompts.borrow().is_empty());
        let fin2 = last_detail(&ledger, &task2);
        assert_eq!(fin2["merge"]["status"], "needs_ceo");
        assert_eq!(fin2["merge"]["kind"], "uncommitted_changes");

        // 3. Runtime auto-merge setting persists in SQLite and overrides default.
        set_auto_merge_setting(&mut ledger, false).expect("off");
        assert!(!effective_auto_merge(&ledger));
        set_auto_merge_setting(&mut ledger, true).expect("on");
        assert!(effective_auto_merge(&ledger));
    }

    #[test]
    fn elvin_task_suggestions_parser_bounds_dedups_redacts_and_caches() {
        // 1. Parser accepts fenced JSON, supports both `text` and `prompt`, dedups labels, caps at 3, and redacts secrets.
        let raw = "```json\n{\n  \"ceo_request_ko\": \"naver-kit 가입 패킷 1~4단계 구현과 테스트가 통과했습니다. 실전 SMS 차단을 검증할지 결정해 주세요.\",\n  \"suggested_replies\": [\n    {\"label\": \"US 실전 SMS 한도 테스트 (추천)\", \"text\": \"방금 구현한 SMS 소모 장부로 미국 번호 1건 드라이런 테스트 돌려줘\"},\n    {\"label\": \"US 실전 SMS 한도 테스트 (추천)\", \"text\": \"중복 라벨은 제외돼야 함\"},\n    {\"label\": \"비밀번호 2회 검증 엣지 보강\", \"prompt\": \"pw/check 2회 검증 실패 시 재시도 제한 테스트 추가해 줘\"},\n    {\"label\": \"실측 헤더 비교 체크\", \"text\": \"nid.naver.com 헤더가 키 sk-1234567890abcdefghijklmnop 없이 맞는지 확인해 줘\"},\n    {\"label\": \"네 번째 항목은 잘림\", \"text\": \"최대 3개까지만 유지\"}\n  ]\n}\n```";
        let (ask, replies) = parse_elvin_task_suggestions_json(raw).expect("parsed");
        assert!(ask.contains("naver-kit"));
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0].label, "US 실전 SMS 한도 테스트 (추천)");
        assert_eq!(replies[1].label, "비밀번호 2회 검증 엣지 보강");
        assert!(replies[1].text.contains("pw/check"));
        assert!(!replies[2].text.contains("sk-1234567890abcdefghijklmnop"));

        // 2. Empty or policy refusal text is rejected cleanly.
        assert!(parse_elvin_task_suggestions_json("not json").is_none());
        assert!(parse_elvin_task_suggestions_json(
            "{\"ceo_request_ko\":\"x\",\"suggested_replies\":[]}"
        )
        .is_none());

        // 3. Cached suggestions return immediately when fingerprint matches (0 LLM calls).
        let (_dir, mut ledger, task_id) = setup();
        record(
            &mut ledger,
            &task_id,
            "proj",
            None,
            EVENT_STOPPED,
            json!({ "stage": "work", "reason": "cargo test failed" }),
        )
        .expect("stop ev");
        let fp = compute_task_suggestion_fingerprint(&ledger, &task_id);
        let rec = TaskElvinSuggestionsRecord {
            task_id: task_id.clone(),
            fingerprint: fp.clone(),
            ceo_request_ko: ask.clone(),
            suggested_replies: replies.clone(),
            source_model: "gemini-cli/gemini-4-neon".to_string(),
            created_at: String::new(),
        };
        ledger.upsert_task_elvin_suggestions(&rec).expect("upsert");
        let hit = generate_or_get_task_elvin_suggestions(&mut ledger, &task_id, false, false)
            .expect("get")
            .expect("cached hit");
        assert_eq!(hit.fingerprint, fp);
        assert_eq!(hit.suggested_replies.len(), 3);
        assert_eq!(hit.ceo_request_ko, ask);
    }

    #[test]
    fn resolve_retry_job_options_preserves_plan_only_and_elvin_assignee() {
        let (_dir, mut ledger, _task_id) = setup();
        let consult_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: Some("retry-consult-preserve".to_string()),
                title: "hometax-vault 점검 및 등록".to_string(),
                description:
                    "[기획·상담·체크리스트 전용 — 코드나 파일을 수정하지 말고 보고하세요]\n\n상태 점검"
                        .to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("consult task");

        // Even if an earlier broken retry recorded `plan_only: false`, the consult marker
        // recovers `plan_only: true` and `assign_to: Some("elvin")`.
        record(
            &mut ledger,
            &consult_task.id,
            "proj",
            None,
            EVENT_QUEUED,
            json!({ "assign_to": null, "solo": false, "plan_only": false }),
        )
        .expect("queued");
        let job = resolve_retry_job_options(&ledger, &consult_task.id, None, false, None);
        assert!(job.plan_only);
        assert_eq!(job.assign_to.as_deref(), Some("elvin"));
        assert!(!job.solo);

        // Explicit caller override still takes precedence.
        let override_job = resolve_retry_job_options(
            &ledger,
            &consult_task.id,
            Some("reiner".to_string()),
            true,
            Some(false),
        );
        assert!(!override_job.plan_only);
        assert_eq!(override_job.assign_to.as_deref(), Some("reiner"));
        assert!(override_job.solo);
    }

    #[test]
    fn master_retry_includes_weakening_blocked_child() {
        let mut ledger = Ledger::open_in_memory().expect("db");
        ledger
            .init_project(ProjectInput {
                project_id: Some("hq".to_string()),
                name: "프로젝트 전체 관리".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "HQ".to_string(),
                objective: "obj".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("hq");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "armin".to_string(),
                display_name: "아르민".to_string(),
                default_provider: "codex-cli".to_string(),
                default_model_id: "gpt-5.4".to_string(),
                default_reasoning_effort: "high".to_string(),
                capabilities: vec![],
                availability: "available".to_string(),
            })
            .expect("armin");
        let master = ledger
            .create_master_task(TaskInput {
                project_id: "hq".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "테스트 약화 부분 재시도 묶음".to_string(),
                description: "묶음".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("master");
        let ok_child = ledger
            .create_task_with_hierarchy(
                TaskInput {
                    project_id: "hq".to_string(),
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "정상 합병 대기 작업".to_string(),
                    description: "정상 작업".to_string(),
                    policy_state: "auto_allowed".to_string(),
                },
                Some(&master.id),
                "child",
            )
            .expect("ok child");
        let weak_child = ledger
            .create_task_with_hierarchy(
                TaskInput {
                    project_id: "hq".to_string(),
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "검사 약화 차단 작업".to_string(),
                    description: "셀프배포 작업".to_string(),
                    policy_state: "auto_allowed".to_string(),
                },
                Some(&master.id),
                "child",
            )
            .expect("weak child");

        let ok_run = ledger
            .create_run(RunInput {
                task_id: ok_child.id.clone(),
                employee_id: "armin".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("ok run");
        record(
            &mut ledger,
            &ok_child.id,
            "hq",
            Some(&ok_run.id),
            EVENT_FINISHED,
            json!({
                "final_state": "ready_for_human_merge",
                "employee_id": "armin",
                "merge": { "status": "needs_ceo", "kind": "auto_merge_off" }
            }),
        )
        .expect("ok fin");

        let weak_run = ledger
            .create_run(RunInput {
                task_id: weak_child.id.clone(),
                employee_id: "armin".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("weak run");
        ledger
            .record_check_weakenings(
                "hq",
                &weak_child.id,
                &weak_run.id,
                &[crate::weakening::WeakeningFinding {
                    kind: crate::weakening::KIND_TEST_CASES_REMOVED.to_string(),
                    path: "pytest.ini".to_string(),
                    detail: "test config weakened".to_string(),
                    evidence: vec!["pytest.ini".to_string()],
                }],
            )
            .expect("record weakening");
        record(
            &mut ledger,
            &weak_child.id,
            "hq",
            Some(&weak_run.id),
            EVENT_FINISHED,
            json!({
                "final_state": "ready_for_human_merge",
                "employee_id": "armin",
                "merge": {
                    "status": "needs_ceo",
                    "kind": "weakening",
                    "reason": "test weakening detected"
                }
            }),
        )
        .expect("weak fin");

        let view = build_master_task_view(&ledger, &master.id).expect("view");
        assert_eq!(view.total_count, 2);
        assert_eq!(view.succeeded_count, 1);
        assert_eq!(view.failed_count, 1);
        let weak_view = view
            .children
            .iter()
            .find(|c| c.task_id == weak_child.id)
            .expect("weak child view");
        assert!(weak_view.has_error);
        assert!(weak_view.weakening_approval_blocked);

        let retry = retry_master_failed_children(
            &mut ledger,
            &master.id,
            None,
            Some("pytest.ini 원복 후 다시 통과시켜 줘"),
            false,
        )
        .expect("retry weakening child");
        assert_eq!(retry.retried_count, 1);
        assert_eq!(retry.retried[0].old_task_id, weak_child.id);
        let new_task = ledger
            .get_task(&retry.retried[0].new_task_id)
            .expect("get new")
            .expect("new task");
        assert!(new_task.description.contains("pytest.ini 원복"));
    }

    #[test]
    fn council_skip_stage2_and_stage3_respect_high_risk_guard_and_length_rules() {
        // Stage 2: video/research skips even when CEO raw text exceeds 180 chars.
        let extra = "추가 참고 항목을 길게 적어 둡니다. ".repeat(15);
        let long_research = format!("최신 유튜브 분석과 시장 조사를 정리해 줘. {extra}");
        assert!(long_research.chars().count() >= CEO_RAW_COUNCIL_CHAR_THRESHOLD);
        let d_video = classify_council_tier("콘텐츠 리서치", &long_research);
        assert!(d_video.skip);
        assert_eq!(d_video.stage, "video_or_research");

        let r_skill = "last30days 기준으로 research 요약해 줘";
        let d_skill = classify_council_tier("경쟁 현황", r_skill);
        assert!(d_skill.skip);
        assert_eq!(d_skill.stage, "video_or_research");

        // Stage 2 guarded by high-risk check: `security`/`architecture` routes to
        // `security_or_architecture_post_gate` with mandatory cross-family review.
        let t_risky_res = "보안 아키텍처 자료 조사";
        let r_risky_res = "경쟁사 보안 구조를 리서치해 줘";
        let d_risky_research = classify_council_tier(t_risky_res, r_risky_res);
        assert!(d_risky_research.skip);
        assert_eq!(d_risky_research.stage, "security_or_architecture_post_gate");
        assert!(d_risky_research.mandatory_cross_family_review);
        assert!(!d_risky_research.exclude_auto_merge);

        // Stage 3: simple copy/UI tweaks skip when `< 180` chars and not high-risk.
        let t_simple = "모달 여백 조정";
        let r_simple = "버튼 색상과 간격만 간단히 다듬어 줘";
        let d_simple = classify_council_tier(t_simple, r_simple);
        assert!(d_simple.skip);
        assert_eq!(d_simple.stage, "simple_copy_or_ui");

        let r_typo = "Small copy tweak for label typo";
        let d_typo_en = classify_council_tier("Header fix", r_typo);
        assert!(d_typo_en.skip);
        assert_eq!(d_typo_en.stage, "simple_copy_or_ui");

        // Stage 3 guarded by high-risk check: `"결제 버튼 문구 수정"` must NOT fall into unguarded
        // `simple_copy_or_ui`; it routes to `high_risk_post_review_gate` (`mandatory_cross_family_review = true`).
        let t_pay_copy = "결제 버튼 문구 수정";
        let r_pay_copy = "환불 안내 글자만 바꿔 줘";
        let d_pay_copy = classify_council_tier(t_pay_copy, r_pay_copy);
        assert!(d_pay_copy.skip);
        assert_eq!(d_pay_copy.stage, "high_risk_post_review_gate");
        assert!(d_pay_copy.mandatory_cross_family_review);
        assert!(d_pay_copy.reason.contains("payments"));
        assert!(d_pay_copy.reason.contains("title"));

        // Stage 3 guarded by `< 180` char limit: long request mentioning "문구" falls to Stage 5
        // (`long_direct_default` under single-orchestrator Elvin).
        let filler = "가".repeat(175);
        let long_copy = format!("문구와 여백도 손보고 {filler}");
        assert!(long_copy.chars().count() >= CEO_RAW_COUNCIL_CHAR_THRESHOLD);
        let d_long_copy = classify_council_tier("화면 손질", &long_copy);
        assert!(d_long_copy.skip);
        assert_eq!(d_long_copy.stage, "long_direct_default");
    }

    #[test]
    fn council_skip_stage4_covers_five_high_risk_groups_and_ascii_word_boundaries() {
        let council_cases = [
            ("결제 내역 화면", "정산 금액 표시", "payments", "title"),
            ("요청 처리", "refund 분기 보강", "payments", "ceo_raw"),
            ("SQLite 스키마 정리", "컬럼 타입 변경", "database", "title"),
            ("저장 로직", "데이터 삭제 배치 추가", "database", "ceo_raw"),
            ("운영 교체 준비", "절차 확인", "deployment", "title"),
            (
                "릴리스 정리",
                "main 병합 및 production",
                "deployment",
                "ceo_raw",
            ),
        ];
        for (title, desc, expected_group, expected_source) in council_cases {
            let decision = classify_council_tier(title, desc);
            assert!(
                decision.skip,
                "expected single-orchestrator post-review direct: {decision}"
            );
            assert_eq!(decision.stage, "high_risk_post_review_gate");
            assert!(decision.mandatory_cross_family_review);
            assert_eq!(decision.post_review_risk_group, Some(expected_group));
            assert_eq!(decision.post_review_matched_source, Some(expected_source));
            assert!(decision.reason.contains(expected_group));
            assert!(decision.reason.contains(expected_source));
        }

        let post_gate_cases = [
            ("로그인 인증 점검", "만료 시간 확인", "security", "title"),
            ("설정 정리", "password 검증 강화", "security", "ceo_raw"),
            ("전체 구조 개편", "모듈 재배치", "architecture", "title"),
            (
                "화면 개편",
                "대시보드 redesign 진행",
                "architecture",
                "ceo_raw",
            ),
        ];
        for (title, desc, expected_group, expected_source) in post_gate_cases {
            let decision = classify_council_tier(title, desc);
            assert!(
                decision.skip,
                "expected Stage 3 post-gate direct: {decision}"
            );
            assert_eq!(decision.stage, "security_or_architecture_post_gate");
            assert!(decision.mandatory_cross_family_review);
            assert!(!decision.exclude_auto_merge);
            assert_eq!(decision.post_review_risk_group, Some(expected_group));
            assert_eq!(decision.post_review_matched_source, Some(expected_source));
            assert!(decision.reason.contains(expected_group));
            assert!(decision.reason.contains(expected_source));
        }

        // ASCII boundary matching: `push` triggers deployment post-review gate while generic `"DB"`
        // without schema/delete stays direct without false-positive high-risk tagging.
        for (title, desc) in [
            ("브랜치 처리", "git push 실행해 줘"),
            ("원격 반영", "push해 줘"),
        ] {
            let decision = classify_council_tier(title, desc);
            assert!(decision.skip, "expected post-review gate: {decision}");
            assert_eq!(decision.stage, "high_risk_post_review_gate");
            assert!(decision.mandatory_cross_family_review);
            assert_eq!(decision.post_review_risk_group, Some("deployment"));
            assert!(decision.reason.contains("deployment"));
        }
        for (title, desc) in [
            ("DB 정리", "테이블 확인"),
            ("저장 수정", "DB에 저장 로직 보강"),
        ] {
            let stage4_default = classify_council_tier(title, desc);
            assert!(
                stage4_default.skip,
                "generic DB should fast-track: {stage4_default}"
            );
            assert_eq!(stage4_default.stage, "short_default");
        }

        // ASCII boundary matching for `db` and `push`: false positives must NOT trigger high-risk.
        for (title, desc) in [
            ("feedback 정리", "사용자 feedback 목록 정렬"),
            ("adblock 필터", "adblock 예외 항목 추가"),
            ("pushback 메시지", "pushback 안내 정리"),
            ("설정 키 표시", "my_db_name 및 db2 표시 보정"),
        ] {
            let decision = classify_council_tier(title, desc);
            assert!(decision.skip, "false positive: {decision}");
            assert_eq!(decision.stage, "short_default");
        }
    }

    #[test]
    fn council_skip_stage5_unicode_180_boundary_and_ceo_raw_extraction() {
        // Exact Unicode char boundary (3-byte Korean chars prove `.chars().count()`, not `.len()`).
        let d_empty = classify_council_tier("빈 요청", "");
        assert!(d_empty.skip);
        assert_eq!(d_empty.stage, "short_default");

        let exact_179 = "가".repeat(179);
        assert!(exact_179.len() > CEO_RAW_COUNCIL_CHAR_THRESHOLD);
        let d_179 = classify_council_tier("일반 작업", &exact_179);
        assert!(d_179.skip);
        assert_eq!(d_179.stage, "short_default");

        let exact_180 = "가".repeat(180);
        let d_180 = classify_council_tier("일반 작업", &exact_180);
        assert!(d_180.skip);
        assert_eq!(d_180.stage, "long_direct_default");

        // Elvin-expanded preamble (370+ chars with high-risk words) + stacked CEO raw markers +
        // quoted prior `[대표님 답변·추가 지시]` inside `[이전 대화 맥락]` must extract ONLY the
        // current turn's CEO raw text.
        let inflated = format!(
            "엘빈이 자동 확장한 긴 작업 지시서: 결제 보안 DB 배포 아키텍처 {}\n\n\
             [대표님 원문]\n\
             [대표님 답변·추가 지시]\n\
             목록 정렬 기준만 최신순으로 바꿔 줘\n\n\
             [첨부 1]\n\
             스크린샷 설명 결제 보안 {}\n\n\
             [프로젝트 안내서]\n\
             DB 마이그레이션 주의\n\n\
             [이전 대화 맥락 · 직전 대화]\n\
             - 직전 요청 핵심: [대표님 답변·추가 지시]\n\
             결제 스키마 전면 개편해 줘 {}",
            "상세 ".repeat(120),
            "첨부 ".repeat(80),
            "과거 ".repeat(100),
        );
        let extracted = extract_ceo_raw_text(&inflated);
        assert_eq!(extracted, "목록 정렬 기준만 최신순으로 바꿔 줘");
        let t_sort = "목록 정렬 변경";
        let d_inflated = classify_council_tier(t_sort, &inflated);
        assert!(d_inflated.skip);
        assert_eq!(d_inflated.stage, "short_default");

        // `[실시간 프로젝트 파일 점검 결과` cuts off before `rfind` runs.
        let with_live_probe = "\
            [대표님 원문]\n\
            아이콘 간격만 조정해 줘\n\n\
            [실시간 프로젝트 파일 점검 결과]\n\
            [대표님 답변·추가 지시]\n\
            보안 인증 토큰 전면 개편";
        let extracted_probe = extract_ceo_raw_text(with_live_probe);
        assert_eq!(extracted_probe, "아이콘 간격만 조정해 줘");
        let d_probe = classify_council_tier("아이콘 조정", with_live_probe);
        assert!(d_probe.skip);
        assert_eq!(d_probe.stage, "simple_copy_or_ui");
        assert!(d_probe.to_string().contains("simple_copy_or_ui"));
    }

    #[test]
    fn council_events_record_classifier_stage_and_reason_across_direct_paths() {
        let (_dir, mut ledger, short_task_id) = setup();
        assign(&mut ledger, "jean", None);

        // 1) Payments task records `high_risk_post_review_gate` (`tier1_direct`) + post-review policy.
        let pay_direct_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "결제 정산 오류 수정".to_string(),
                description: "환불 계산 보정".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("pay direct task");
        let pay_steps = FakeSteps::new();
        let last_pay = run_job(
            &mut ledger,
            &job(&pay_direct_task.id, None),
            &pay_steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("pay direct job");
        assert_eq!(last_pay, EVENT_FINISHED);
        let pay_fin = &events(&ledger, &pay_direct_task.id)
            .into_iter()
            .find(|(k, _)| k == EVENT_COUNCIL_FINISHED)
            .expect("pay council finished")
            .1;
        assert_eq!(pay_fin["council_tier"], "tier1_direct");
        assert_eq!(pay_fin["classifier_skip"], true);
        assert_eq!(pay_fin["classifier_stage"], "high_risk_post_review_gate");
        assert!(pay_fin["classifier_reason"]
            .as_str()
            .unwrap_or("")
            .contains("payments"));

        // 2) Simple copy task records `simple_copy_or_ui`.
        let copy_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "버튼 문구 오타 수정".to_string(),
                description: "확인 글자만 저장으로 변경".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("copy task");
        let copy_steps = FakeSteps::new();
        let last_copy = run_job(
            &mut ledger,
            &job(&copy_task.id, None),
            &copy_steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("copy job");
        assert_eq!(last_copy, EVENT_FINISHED);
        let copy_finished = events(&ledger, &copy_task.id)
            .into_iter()
            .find(|(k, _)| k == EVENT_COUNCIL_FINISHED)
            .expect("copy finished")
            .1;
        assert_eq!(copy_finished["mode"], "direct_autopilot");
        assert_eq!(copy_finished["classifier_skip"], true);
        assert_eq!(copy_finished["classifier_stage"], "simple_copy_or_ui");
        assert!(copy_finished["classifier_reason"]
            .as_str()
            .unwrap_or("")
            .contains("오타"));

        // 3) Short default task records `short_default`.
        let short_steps = FakeSteps::new();
        let last_short = run_job(
            &mut ledger,
            &job(&short_task_id, None),
            &short_steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("short job");
        assert_eq!(last_short, EVENT_FINISHED);
        let short_finished = events(&ledger, &short_task_id)
            .into_iter()
            .find(|(k, _)| k == EVENT_COUNCIL_FINISHED)
            .expect("short finished")
            .1;
        assert_eq!(short_finished["classifier_skip"], true);
        assert_eq!(short_finished["classifier_stage"], "short_default");
        assert!(short_finished["classifier_reason"]
            .as_str()
            .unwrap_or("")
            .contains("< 180"));

        // 4) 180+ char non-high-risk CEO raw text records `long_direct_default`.
        let long_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "목록 정렬 개선".to_string(),
                description: "가".repeat(185),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("long task");
        let long_steps = FakeSteps::new();
        let last_long = run_job(
            &mut ledger,
            &job(&long_task.id, None),
            &long_steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("long job");
        assert_eq!(last_long, EVENT_FINISHED);
        let long_finished = events(&ledger, &long_task.id)
            .into_iter()
            .find(|(k, _)| k == EVENT_COUNCIL_FINISHED)
            .expect("long finished")
            .1;
        assert_eq!(long_finished["classifier_skip"], true);
        assert_eq!(long_finished["classifier_stage"], "long_direct_default");
        assert!(long_finished["classifier_reason"]
            .as_str()
            .unwrap_or("")
            .contains(">= 180"));
    }

    #[test]
    fn master_report_preserves_child_tail_capture_images_across_evidence_aggregation_and_view() {
        let mut ledger = Ledger::open_in_memory().expect("db");
        ledger
            .init_project(ProjectInput {
                project_id: Some("hq".to_string()),
                name: "세무 운영".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "HQ".to_string(),
                objective: "obj".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("hq");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "elvin".to_string(),
                display_name: "엘빈".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-v1".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec![],
                availability: "available".to_string(),
            })
            .expect("elvin");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "sasha".to_string(),
                display_name: "사샤".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-v1".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec![],
                availability: "available".to_string(),
            })
            .expect("sasha");

        let master = ledger
            .create_master_task(TaskInput {
                project_id: "hq".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "홈택스 세금계산서 발행 및 캡처 보고".to_string(),
                description: "발행 완료 후 출력 화면 캡처 표시".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("master");
        let consult_child = ledger
            .create_task_with_hierarchy(
                TaskInput {
                    project_id: "hq".to_string(),
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "홈택스 세금계산서 발행".to_string(),
                    description: "세금계산서 발행 및 출력 화면 촬영".to_string(),
                    policy_state: "auto_allowed".to_string(),
                },
                Some(&master.id),
                "child",
            )
            .expect("consult child");
        let worker_child = ledger
            .create_task_with_hierarchy(
                TaskInput {
                    project_id: "hq".to_string(),
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "발행 확인 영수증 저장".to_string(),
                    description: "확인 캡처 첨부".to_string(),
                    policy_state: "auto_allowed".to_string(),
                },
                Some(&master.id),
                "child",
            )
            .expect("worker child");

        // Child 1: long consult report (> 700 chars) with a capture image at the very end.
        let hometax_img =
            "/api/v1/attachments/0123456789abcdef0123456789abcdef/hometax_invoice.png";
        let long_consult = format!(
            "### 쉬운 비유로 먼저 이해하기\n{}\n\n### 출력 화면 캡처\n![홈택스 세금계산서 출력 화면]({hometax_img})\n\n[[V2_NEXT_CHOICES:[{{\"label\":\"확인\",\"prompt\":\"확인\"}}]]]",
            "세금계산서 품목·공급가액·세액 입력과 보안카드 확인을 모두 정상 완료했습니다. ".repeat(25)
        );
        assert!(long_consult.chars().count() > 900);
        record(
            &mut ledger,
            &consult_child.id,
            "hq",
            None,
            EVENT_FINISHED,
            json!({
                "final_state": "consult_completed",
                "employee_id": "elvin",
                "report_ko": long_consult
            }),
        )
        .expect("consult fin");

        // Child 2: completed coding/tool worker whose summary contains a V2 attachment image line.
        let receipt_img = "/api/v1/attachments/fedcba9876543210fedcba9876543210/receipt_shot.png";
        let run = ledger
            .create_run(RunInput {
                task_id: worker_child.id.clone(),
                employee_id: "sasha".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        ledger
            .create_artifact(crate::core::ArtifactInput {
                run_id: run.id.clone(),
                fixture_payload: json!({
                    "changed_files": ["v2/ops/hometax.ps1"],
                    "summary": format!(
                        "발행 검증 완료.\n- 발행_영수증.png : {receipt_img} (PC 저장 위치: C:\\temp\\receipt_shot.png)"
                    )
                }),
                test_command: "ok".to_string(),
                test_exit_code: 0,
                test_output: "ok".to_string(),
            })
            .expect("art");
        record(
            &mut ledger,
            &worker_child.id,
            "hq",
            Some(&run.id),
            EVENT_FINISHED,
            json!({
                "final_state": "completed",
                "employee_id": "sasha"
            }),
        )
        .expect("worker fin");

        // 1) Evidence packet must include BOTH capture images despite 700-char consult clipping.
        let pre_view = build_master_task_view(&ledger, &master.id).expect("pre view");
        let evidence = build_master_evidence_packet(&master, &pre_view.children);
        assert!(
            evidence.contains(&format!("![홈택스 세금계산서 출력 화면]({hometax_img})")),
            "evidence dropped tail consult capture: {evidence}"
        );
        assert!(
            evidence.contains(&format!("![발행_영수증.png]({receipt_img})")),
            "evidence dropped worker_summary capture: {evidence}"
        );

        // 2) Master aggregation includes both images at the end of report_ko before V2_NEXT_CHOICES.
        let aggregated = maybe_aggregate_master_task(&mut ledger, &master.id, false).expect("agg");
        assert!(aggregated);
        let view = build_master_task_view(&ledger, &master.id).expect("view");
        let report = view.report_ko.as_deref().expect("report_ko");
        let idx_hometax = report
            .find(&format!("![홈택스 세금계산서 출력 화면]({hometax_img})"))
            .expect("hometax img in master report");
        let idx_receipt = report
            .find(&format!("![발행_영수증.png]({receipt_img})"))
            .expect("receipt img in master report");
        let idx_choices = report
            .find("[[V2_NEXT_CHOICES:")
            .expect("choices tag preserved at end");
        assert!(idx_hometax < idx_choices);
        assert!(idx_receipt < idx_choices);
    }

    #[test]
    fn ensure_master_report_tail_images_handles_omission_dedup_and_overlength_clipping() {
        let img1 = ReportImageRef {
            alt: "홈택스 출력".to_string(),
            url: "/api/v1/attachments/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/tax1.png".to_string(),
        };
        let img2 = ReportImageRef {
            alt: "보조 캡처".to_string(),
            url: "https://example.com/shots/tax2.png".to_string(),
        };
        let choices = "[[V2_NEXT_CHOICES:[{\"label\":\"확인\",\"prompt\":\"확인\"}]]]";

        // 1) Omitted images are appended before V2_NEXT_CHOICES; already-embedded images are not duplicated.
        let llm_partial = format!(
            "### 쉬운 비유로 먼저 이해하기\n끝났습니다.\n\n![홈택스 출력]({})\n\n{choices}",
            img1.url
        );
        let ensured =
            ensure_master_report_tail_images(&llm_partial, &[img1.clone(), img2.clone()], 4000);
        assert_eq!(
            ensured.matches(&img1.url).count(),
            1,
            "img1 duplicated: {ensured}"
        );
        assert_eq!(
            ensured.matches(&img2.url).count(),
            1,
            "img2 missing: {ensured}"
        );
        assert!(
            ensured.find(&img2.url).unwrap() < ensured.find("[[V2_NEXT_CHOICES:").unwrap(),
            "appended image must precede choices tag: {ensured}"
        );

        // 2) Over-length report trims the body prefix while keeping ALL tail images and choices intact.
        let long_md = format!(
            "### 쉬운 비유로 먼저 이해하기\n{}\n\n{choices}",
            "긴 보고서 본문 문장입니다.\n".repeat(120)
        );
        let clipped =
            ensure_master_report_tail_images(&long_md, &[img1.clone(), img2.clone()], 600);
        assert!(
            clipped.chars().count() <= 600,
            "clipped length {} exceeded budget 600",
            clipped.chars().count()
        );
        assert!(clipped.contains(&format!("![홈택스 출력]({})", img1.url)));
        assert!(clipped.contains(&format!("![보조 캡처]({})", img2.url)));
        assert!(clipped.ends_with(choices));

        // 3) Extractor ignores fenced code blocks and non-web file:// paths.
        let sample = "\
```markdown
![코드예시](/api/v1/attachments/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/ignored.png)
```
![로컬파일](file:///C:/temp/local.png)
![실제캡처](/api/v1/attachments/cccccccccccccccccccccccccccccccc/real.png)";
        let extracted = extract_report_images(sample, "기본");
        assert_eq!(extracted.len(), 1);
        assert_eq!(
            extracted[0].url,
            "/api/v1/attachments/cccccccccccccccccccccccccccccccc/real.png"
        );
    }

    #[test]
    fn report_capture_eleven_scenario_regression_suite() {
        let id1 = "0123456789abcdef0123456789abcdef";
        let id2 = "fedcba9876543210fedcba9876543210";
        let id3 = "11112222333344445555666677778888";
        let id4 = "9999aaaabbbbccccddddeeeeffff0000";

        // Scenario 1 & 2: Relative attachment + optional title & loopback origins normalized to relative path.
        assert_eq!(
            normalize_report_image_url(
                &format!("/api/v1/attachments/{id1}/shot.png \"홈택스 발행\""),
                true
            ),
            Some(format!("/api/v1/attachments/{id1}/shot.png"))
        );
        for origin in [
            "http://127.0.0.1:8787",
            "http://localhost:8787",
            "http://[::1]:8787",
            "https://localhost:8787",
        ] {
            let raw = format!("{origin}/api/v1/attachments/{id1}/hometax.png");
            assert_eq!(
                normalize_report_image_url(&raw, false),
                Some(format!("/api/v1/attachments/{id1}/hometax.png")),
                "failed to normalize {raw}"
            );
        }

        // Scenario 3: Korean names, angle-bracketed spaces, unquoted attachment spaces, balanced parens, query/fragment.
        assert_eq!(
            normalize_report_image_url(
                &format!("</api/v1/attachments/{id1}/홈택스 출력 화면 1.png>"),
                true
            ),
            Some(format!(
                "/api/v1/attachments/{id1}/홈택스%20출력%20화면%201.png"
            ))
        );
        assert_eq!(
            normalize_report_image_url(
                &format!("/api/v1/attachments/{id1}/홈택스 화면 2.png"),
                true
            ),
            Some(format!("/api/v1/attachments/{id1}/홈택스%20화면%202.png"))
        );
        assert_eq!(
            normalize_report_image_url(
                &format!("/api/v1/attachments/{id1}/홈택스(1).png?v=2#p1"),
                false
            ),
            Some(format!("/api/v1/attachments/{id1}/홈택스(1).png?v=2#p1"))
        );

        // Scenario 4 & 5: V2 attachment lines (dash/asterisk + localhost), bare paths, links, data:image/png.
        let mixed = format!(
            "- 홈택스(1).png : http://127.0.0.1:8787/api/v1/attachments/{id1}/홈택스(1).png (PC 저장 위치: C:\\temp\\홈택스(1).png)\n\
             * 보조 캡처.png : /api/v1/attachments/{id2}/보조 캡처.png (PC 저장 위치: C:\\temp\\보조 캡처.png)\n\
             [외부 캡처](https://cdn.example.com/shots/tax(2).webp)\n\
             참고: /api/v1/attachments/{id3}/bare_shot.jpg\n\
             ![인라인](data:image/png;base64,iVBORw0KGgo=)"
        );
        let imgs = extract_report_images(&mixed, "기본");
        let urls: Vec<String> = imgs.into_iter().map(|r| r.url).collect();
        assert_eq!(
            urls,
            vec![
                format!("/api/v1/attachments/{id1}/홈택스(1).png"),
                format!("/api/v1/attachments/{id2}/보조%20캡처.png"),
                "https://cdn.example.com/shots/tax(2).webp".to_string(),
                format!("/api/v1/attachments/{id3}/bare_shot.jpg"),
                "data:image/png;base64,iVBORw0KGgo=".to_string(),
            ]
        );

        // Scenario 6: Security & XSS rejections (code block, file://, path traversal, svg, data:image/svg+xml, javascript:).
        let unsafe_md = format!(
            "```markdown\n\
             ![예시](/api/v1/attachments/{id4}/code.png)\n\
             ```\n\
             ![로컬](file:///C:/temp/local.png)\n\
             ![트래버설](/api/v1/attachments/{id4}/../secret.png)\n\
             ![svg첨부](/api/v1/attachments/{id4}/vector.svg)\n\
             ![svg데이터](data:image/svg+xml;base64,PHN2Zy8+)\n\
             ![스크립트](javascript:alert(1))"
        );
        assert!(
            extract_report_images(&unsafe_md, "기본").is_empty(),
            "unsafe URLs must be rejected"
        );

        // Scenario 7 & 8: Over-length truncation inside an open code fence closes the fence cleanly
        // AND ignores a fake `### 작업 결과 캡처 화면` heading inside a code block.
        let tail_img = ReportImageRef {
            alt: "홈택스 최종 출력".to_string(),
            url: format!("/api/v1/attachments/{id1}/final_invoice.png"),
        };
        let choices = "[[V2_NEXT_CHOICES:[{\"label\":\"확인\",\"prompt\":\"확인\"}]]]";
        let open_fence_report = format!(
            "### 쉬운 비유로 먼저 이해하기\n요약 본문입니다.\n\n```text\n{MASTER_CAPTURE_SECTION_HEADER}\n{}\n```\n\n{choices}",
            "로그 라인 내용입니다. ".repeat(90)
        );
        let clipped = ensure_master_report_tail_images(
            &open_fence_report,
            std::slice::from_ref(&tail_img),
            480,
        );
        assert!(
            clipped.chars().count() <= 480,
            "clipped length {} exceeded budget 480",
            clipped.chars().count()
        );
        assert!(
            !has_unclosed_code_fence(&clipped),
            "code fence left unclosed before tail images: {clipped}"
        );
        assert!(
            has_heading_outside_code_blocks(&clipped, MASTER_CAPTURE_SECTION_HEADER),
            "real capture heading missing outside code block: {clipped}"
        );
        assert!(
            markdown_has_embedded_image(&clipped, &tail_img.url),
            "tail image must be outside code block and embedded: {clipped}"
        );
        assert!(clipped.ends_with(choices));

        // Scenario 9: Dedup across localhost URL in LLM report vs relative child URL + failure_reason capture.
        let llm_with_localhost = format!(
            "### 쉬운 비유로 먼저 이해하기\n완료했습니다.\n\n![홈택스 최종 출력](http://127.0.0.1:8787/api/v1/attachments/{id1}/final_invoice.png)\n\n{choices}"
        );
        let deduped = ensure_master_report_tail_images(
            &llm_with_localhost,
            std::slice::from_ref(&tail_img),
            2000,
        );
        assert_eq!(
            deduped.matches("final_invoice.png").count(),
            1,
            "localhost and relative attachment URL must deduplicate: {deduped}"
        );
        let failed_child = MasterChildDetailView {
            task_id: "c-fail".to_string(),
            project_id: "p1".to_string(),
            project_name: "홈택스".to_string(),
            title: "발행 점검".to_string(),
            description: "점검".to_string(),
            task_state: "failed".to_string(),
            employee_id: "sasha".to_string(),
            employee_name: "사샤".to_string(),
            role_reason: None,
            status: "failed".to_string(),
            is_active_child: true,
            is_terminal: true,
            has_error: true,
            run_id: Some("r1".to_string()),
            run_state: Some("failed".to_string()),
            merge_queue_id: None,
            merge_status: None,
            merge_problem_kind: None,
            merge_reason: None,
            weakening_count: 0,
            weakening_approval_blocked: false,
            check_weakenings: None,
            diff_guardrails: None,
            independent_review: None,
            receipt_lines: vec![],
            changed_files: vec![],
            verification_checks: vec![],
            worker_summary: None,
            failure_reason: Some(format!(
                "로그인 화면에서 중단됨: ![오류 화면](/api/v1/attachments/{id2}/error_screen.png)"
            )),
            consult_report: None,
            self_repair_attempts: 0,
            rerouted_to_task_id: None,
            superseded_by_task_id: None,
            created_at: "0".to_string(),
        };
        let failed_imgs = collect_master_child_images(&[failed_child]);
        assert_eq!(failed_imgs.len(), 1);
        assert_eq!(
            failed_imgs[0].url,
            format!("/api/v1/attachments/{id2}/error_screen.png")
        );

        // Scenario 10: `clip_preserving_report_images` preserves trailing images on long worker reports
        // and keeps plain-text clipping unchanged when no images exist.
        let plain_long = "가".repeat(200);
        let plain_clipped = clip_preserving_report_images(
            &plain_long,
            50,
            "캡처",
            "\n[... truncated by v2-core ...]",
        );
        assert_eq!(
            plain_clipped,
            format!("{}\n[... truncated by v2-core ...]", "가".repeat(50))
        );
        let img_long = format!(
            "```log\n{}\n```\n\n- 최종_영수증.png : http://127.0.0.1:8787/api/v1/attachments/{id3}/final_rcpt.png (PC 저장 위치: C:\\temp\\final_rcpt.png)",
            "긴 실행 로그 줄입니다.\n".repeat(120)
        );
        let img_clipped = clip_preserving_report_images(
            &img_long,
            400,
            "작업 결과 캡처",
            "\n[... truncated by v2-core ...]",
        );
        assert!(img_clipped.chars().count() <= 400);
        assert!(!has_unclosed_code_fence(&img_clipped));
        assert!(markdown_has_embedded_image(
            &img_clipped,
            &format!("/api/v1/attachments/{id3}/final_rcpt.png")
        ));

        // Scenario 11: Embedded PWA assets enforce ordering, drawer hoisting, intro/stuck fallback, and cache busting.
        let app_js = include_str!("../assets/app.js");
        let index_html = include_str!("../assets/index.html");
        let sw_js = include_str!("../assets/sw.js");
        let styles_css = include_str!("../assets/styles.css");

        let md_fn_start = app_js
            .find("function stMarkdownHtml(")
            .expect("stMarkdownHtml in app.js");
        let md_fn = &app_js[md_fn_start..];
        let standalone_pos = md_fn
            .find("if (stTryParseStandaloneImageLine(trim))")
            .expect("standalone image block in stMarkdownHtml");
        let ul_pos = md_fn
            .find("if (/^[-*•]\\s+/.test(trim))")
            .expect("unordered list block in stMarkdownHtml");
        assert!(
            standalone_pos < ul_pos,
            "standalone image parser must run before unordered-list rule in stMarkdownHtml"
        );
        assert!(app_js.contains("function stNormalizeAttachmentUrl("));
        assert!(app_js.contains("function stReplaceMdLinksOrImages("));
        assert!(
            app_js.contains("if (inDevSection && !inCode && stTryParseStandaloneImageLine(trim))")
        );
        assert!(app_js.contains("visibleTailCaptureImages"));
        assert!(app_js.contains("stuckImgSources"));
        assert!(app_js.contains("cachedRun && cachedRun.worker_summary"));
        for prefix in ["/styles.css?v=", "/app.js?v="] {
            let start = index_html
                .find(prefix)
                .unwrap_or_else(|| panic!("index.html missing versioned asset {prefix}"));
            let rest = &index_html[start..];
            let end = rest
                .find('"')
                .unwrap_or_else(|| panic!("unterminated asset attribute for {prefix}"));
            let url = &rest[..end];
            assert!(
                url.len() > prefix.len(),
                "empty cache version query in index.html for {prefix}"
            );
            assert!(
                sw_js.contains(url),
                "sw.js SHELL_ASSETS out of sync with index.html asset: {url}"
            );
        }
        assert!(app_js.contains("stRunCacheNeedsRefresh"));
        assert!(app_js.contains("stMasterCacheNeedsRefresh"));
        assert!(app_js.contains("stExtractAntigravityHandoffs"));
        assert!(app_js.contains("stCopyTextToClipboard"));
        assert!(app_js.contains("\"합병 폐기됨\""));
        assert!(app_js.contains("case \"rejected\":"));
        assert!(app_js.contains("badge: \"폐기됨\""));
        assert!(styles_css.contains(".st-fig.is-broken"));
    }

    #[test]
    fn multi_attempt_self_repair_runs_past_attempt_one_and_cross_provider_fallback_runs_at_most_once(
    ) {
        struct MultiRetryFallbackSteps {
            inner: FakeSteps,
            succeed_on_repair_attempt: Option<usize>,
            fallback_succeeds: bool,
            repair_calls: RefCell<usize>,
            fallback_calls: RefCell<Vec<(String, String, String)>>,
        }
        impl AutopilotSteps for MultiRetryFallbackSteps {
            fn work(
                &self,
                _ledger: &mut Ledger,
                task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                Ok(WorkStep {
                    run_id: format!("run-init-{task_id}"),
                    final_state: "failed".to_string(),
                    failure_reason: Some(
                        "worker verification gate failed: cargo test (exit 101)".to_string(),
                    ),
                    preserved_commit: None,
                    repair_feedback: Some(WorkerRepairFeedback {
                        trigger: "verification_failed".to_string(),
                        summary: "초기 실패".to_string(),
                        repair_instruction: "fix error 1".to_string(),
                    }),
                })
            }
            fn repair_work(
                &self,
                _ledger: &mut Ledger,
                task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                _repair_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                let mut count = self.repair_calls.borrow_mut();
                *count += 1;
                let attempt = *count;
                if self.succeed_on_repair_attempt == Some(attempt) {
                    Ok(Some(WorkStep {
                        run_id: format!("run-repair-{attempt}-{task_id}"),
                        final_state: "ready_for_human_merge".to_string(),
                        failure_reason: None,
                        preserved_commit: Some("beef999".to_string()),
                        repair_feedback: None,
                    }))
                } else {
                    Ok(Some(WorkStep {
                        run_id: format!("run-repair-{attempt}-{task_id}"),
                        final_state: "failed".to_string(),
                        failure_reason: Some(format!(
                            "worker verification gate failed: attempt {attempt} failed"
                        )),
                        preserved_commit: None,
                        repair_feedback: Some(WorkerRepairFeedback {
                            trigger: "verification_failed".to_string(),
                            summary: format!("{attempt}차 실패"),
                            repair_instruction: format!("fix error after attempt {attempt}"),
                        }),
                    }))
                }
            }
            fn supports_cross_provider_fallback(&self) -> bool {
                true
            }
            fn fallback_work(
                &self,
                _ledger: &mut Ledger,
                task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                fallback_provider: &str,
                fallback_model: &str,
                fallback_effort: &str,
                _fallback_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                self.fallback_calls.borrow_mut().push((
                    fallback_provider.to_string(),
                    fallback_model.to_string(),
                    fallback_effort.to_string(),
                ));
                if self.fallback_succeeds {
                    Ok(Some(WorkStep {
                        run_id: format!("run-fallback-ok-{task_id}"),
                        final_state: "ready_for_human_merge".to_string(),
                        failure_reason: None,
                        preserved_commit: Some("fa11bacc".to_string()),
                        repair_feedback: None,
                    }))
                } else {
                    Ok(Some(WorkStep {
                        run_id: format!("run-fallback-fail-{task_id}"),
                        final_state: "failed".to_string(),
                        failure_reason: Some("fallback also failed".to_string()),
                        preserved_commit: None,
                        repair_feedback: Some(WorkerRepairFeedback {
                            trigger: "verification_failed".to_string(),
                            summary: "must never loop".to_string(),
                            repair_instruction: "unused".to_string(),
                        }),
                    }))
                }
            }
            fn merge(&self, ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
                self.inner.merge(ledger, run_id)
            }
        }

        // Case 1: Multi-attempt self-repair succeeds on attempt 3 of 3 (no fallback needed).
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "jean", None);
        let steps_multi = MultiRetryFallbackSteps {
            inner: FakeSteps::new(),
            succeed_on_repair_attempt: Some(3),
            fallback_succeeds: true,
            repair_calls: RefCell::new(0),
            fallback_calls: RefCell::new(Vec::new()),
        };
        let last1 = run_job_with_repair_budgets(
            &mut ledger,
            &job(&task_id, None),
            &steps_multi,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(3, 1),
        )
        .expect("multi repair");
        assert_eq!(last1, EVENT_FINISHED);
        assert_eq!(*steps_multi.repair_calls.borrow(), 3);
        assert!(steps_multi.fallback_calls.borrow().is_empty());
        let fin1 = last_detail(&ledger, &task_id);
        assert_eq!(fin1["self_repaired"], true);
        assert_eq!(fin1["self_repair_attempts"], 3);
        assert_eq!(fin1["cross_provider_fallback_used"], false);
        assert_eq!(fin1["merge"]["status"], "merged");

        // Case 2: Self-repair exhausts 2 attempts -> switches ONCE to a different provider family -> succeeds!
        let task2 = new_task(&mut ledger, "fallback rescue", "auto_allowed");
        let steps_fb_ok = MultiRetryFallbackSteps {
            inner: FakeSteps::new(),
            succeed_on_repair_attempt: None,
            fallback_succeeds: true,
            repair_calls: RefCell::new(0),
            fallback_calls: RefCell::new(Vec::new()),
        };
        let last2 = run_job_with_repair_budgets(
            &mut ledger,
            &job(&task2, None),
            &steps_fb_ok,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(2, 1),
        )
        .expect("fallback rescue");
        assert_eq!(last2, EVENT_FINISHED);
        assert_eq!(*steps_fb_ok.repair_calls.borrow(), 2);
        assert_eq!(steps_fb_ok.fallback_calls.borrow().len(), 1);
        let jean = ledger.get_employee("jean").expect("get").expect("jean");
        assert_ne!(
            crate::routing::normalize_provider_family(&steps_fb_ok.fallback_calls.borrow()[0].0),
            crate::routing::normalize_provider_family(&jean.default_provider)
        );
        let evs2 = events(&ledger, &task2);
        assert!(evs2.iter().any(|(k, _)| k == EVENT_MODEL_FALLBACK));
        let fin2 = last_detail(&ledger, &task2);
        assert_eq!(fin2["cross_provider_fallback_used"], true);
        assert_eq!(fin2["merge"]["status"], "merged");

        // Case 3: Fallback also fails -> strictly capped at 1 fallback call (never loops).
        let task3 = new_task(&mut ledger, "fallback exhausted", "auto_allowed");
        let steps_fb_fail = MultiRetryFallbackSteps {
            inner: FakeSteps::new(),
            succeed_on_repair_attempt: None,
            fallback_succeeds: false,
            repair_calls: RefCell::new(0),
            fallback_calls: RefCell::new(Vec::new()),
        };
        let last3 = run_job_with_repair_budgets(
            &mut ledger,
            &job(&task3, None),
            &steps_fb_fail,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(1, 1),
        )
        .expect("fallback fail capped");
        assert_eq!(last3, EVENT_FINISHED);
        assert_eq!(*steps_fb_fail.repair_calls.borrow(), 1);
        assert_eq!(steps_fb_fail.fallback_calls.borrow().len(), 1);
        let fin3 = last_detail(&ledger, &task3);
        assert_eq!(fin3["cross_provider_fallback_used"], true);
        assert_eq!(fin3["final_state"], "failed");
    }

    #[test]
    fn aside_sequential_queue_serializes_fifo_and_unblocks_cancelled_waiters() {
        // True positives: explicit Aside / live browser automation requests.
        assert!(task_uses_aside_browser(
            "홈택스 로그인 확인",
            "어사이드로 열어서 내역 확인해 줘"
        ));
        assert!(task_uses_aside_browser(
            "브라우저 점검",
            "aside exec으로 페이지 캡처해 줘"
        ));
        assert!(task_uses_aside_browser(
            "네이버 세션 확인",
            "aside-browser로 로그인 상태 점검해 줘"
        ));
        assert!(task_uses_aside_browser(
            "실행 파일 확인",
            "aside.exe 실행해서 홈택스 접속해 줘"
        ));
        assert!(task_uses_aside_browser(
            "웹 로그인 테스트",
            "브라우저로 열어서 화면 캡처해 줘"
        ));
        assert!(task_uses_aside_browser(
            "브라우저 자동화 점검",
            "playwright로 페이지 열기 확인"
        ));

        // False positive #1: bare "브라우저" in frontend/cache/UI/햄브라우저 tasks must NOT serialize.
        for (title, desc) in [
            ("모바일 브라우저 화면 깨짐 수정", "버튼 줄바꿈 CSS 보정"),
            ("브라우저 캐시 무효화", "index.html 버전 파라미터 올려 줘"),
            (
                "크롬 브라우저 호환성 점검",
                "Safari/Chrome CSS grid 정렬 수정",
            ),
            ("햄브라우저 설정 파일 수정", "프로필 경로 파싱 버그 고쳐 줘"),
            (
                "햄브라우저 실행 스크립트 오타 수정",
                "실행 인자 오타만 고쳐 줘",
            ),
        ] {
            assert!(
                !task_uses_aside_browser(title, desc),
                "unexpected browser false positive: {title} / {desc}"
            );
        }

        // False positive #2: bare "aside" substring (HTML/CSS <aside>, identifiers, English words/idioms) must NOT serialize.
        for (title, desc) in [
            (
                "HTML <aside> 사이드바 레이아웃 수정",
                "</aside> 닫힘 위치 보정",
            ),
            ("CSS .aside 폭 조정", "#aside 배경색과 여백 정리"),
            ("aside 태그 스타일 정리", "aside 사이드바 반응형 폭 수정"),
            ("aside-panel 숨김 처리", "aside.css 미디어 쿼리 추가"),
            (
                "aside_queue 단위 테스트 보강",
                "queue 상태 스냅샷 테스트 추가",
            ),
            (
                "Copy cleanup",
                "Set aside old drafts and keep aside from header",
            ),
            (
                "Landing text fix",
                "Update roadside and seaside banner copy",
            ),
        ] {
            assert!(
                !task_uses_aside_browser(title, desc),
                "unexpected aside false positive: {title} / {desc}"
            );
        }

        // Prior conversation context mentioning Aside must still be ignored.
        assert!(!task_uses_aside_browser(
            "Rust 단위 테스트 보강",
            "[대표님 원문]\ncore.rs 함수 테스트 추가해 줘\n\n[이전 대화 맥락]\n- 직전 요청: 어사이드로 로그인"
        ));

        // End-to-end integration: a non-Aside task mentioning "브라우저 캐시" and "<aside> 태그"
        // runs immediately to completion even while another task holds the AsideQueue exclusively.
        {
            let (_dir, mut ledger, _default_task) = setup();
            assign(&mut ledger, "jean", None);
            let ui_task = ledger
                .create_task(TaskInput {
                    project_id: "proj".to_string(),
                    goal_version_id: None,
                    origin: "web".to_string(),
                    title: "브라우저 캐시 및 <aside> 태그 여백 수정".to_string(),
                    description: "햄브라우저 호환성 포함 CSS 간격만 조정해 줘".to_string(),
                    policy_state: "auto_allowed".to_string(),
                    request_hash: None,
                })
                .expect("ui task");
            let busy_queue = AsideQueue::new();
            let _active_holder = busy_queue
                .acquire("other-live-aside-task", Some("sasha"), "work", |_| {})
                .expect("holder owns aside");
            let steps = FakeSteps::new();
            let outcome = run_job_with_aside_queue(
                &mut ledger,
                &job(&ui_task.id, None),
                &steps,
                &Unlimited,
                &busy_queue,
                &|_, _| {},
                0,
            )
            .expect("non-aside task must not block on busy AsideQueue");
            assert_eq!(outcome, EVENT_FINISHED);
            assert!(
                !events(&ledger, &ui_task.id)
                    .iter()
                    .any(|(kind, _)| kind == EVENT_ASIDE_QUEUED),
                "non-aside task must never emit autopilot_aside_queued"
            );
        }

        // Strict FIFO serialization across 3 concurrent threads.
        let queue = std::sync::Arc::new(AsideQueue::new());
        let order = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));

        let g1 = queue
            .acquire("task-aside-1", Some("jean"), "work", |_| {})
            .expect("g1 acquired immediately");
        assert_eq!(
            queue.snapshot().active.as_ref().map(|e| e.task_id.as_str()),
            Some("task-aside-1")
        );

        let (tx2, rx2) = std::sync::mpsc::channel();
        let q2 = std::sync::Arc::clone(&queue);
        let o2 = std::sync::Arc::clone(&order);
        let t2 = std::thread::spawn(move || {
            let guard = q2
                .acquire("task-aside-2", Some("sasha"), "work", |pos| {
                    let _ = tx2.send(pos);
                })
                .expect("t2 acquired");
            o2.lock().unwrap().push("task-aside-2".to_string());
            drop(guard);
        });
        assert_eq!(rx2.recv().expect("t2 queued"), 1);

        let (tx3, rx3) = std::sync::mpsc::channel();
        let q3 = std::sync::Arc::clone(&queue);
        let o3 = std::sync::Arc::clone(&order);
        let t3 = std::thread::spawn(move || {
            let guard = q3
                .acquire("task-aside-3", Some("armin"), "work", |pos| {
                    let _ = tx3.send(pos);
                })
                .expect("t3 acquired");
            o3.lock().unwrap().push("task-aside-3".to_string());
            drop(guard);
        });
        assert_eq!(rx3.recv().expect("t3 queued"), 2);

        // 4th waiter will be cancelled while queued and must exit cleanly without blocking.
        let (tx4, rx4) = std::sync::mpsc::channel();
        let q4 = std::sync::Arc::clone(&queue);
        let t4 = std::thread::spawn(move || {
            q4.acquire("task-aside-cancelled", Some("elvin"), "consult", |pos| {
                let _ = tx4.send(pos);
            })
            .is_some()
        });
        assert_eq!(rx4.recv().expect("t4 queued"), 3);

        let snap = queue.snapshot();
        assert_eq!(snap.waiting_count, 3);

        mark_task_cancelled("task-aside-cancelled");
        queue.wake_all();
        assert!(!t4.join().expect("t4 joined"));
        clear_task_cancelled("task-aside-cancelled");

        // Release task-aside-1 -> task-aside-2 and task-aside-3 proceed in strict FIFO order.
        drop(g1);
        t2.join().expect("t2 joined");
        t3.join().expect("t3 joined");

        assert_eq!(
            *order.lock().unwrap(),
            vec!["task-aside-2".to_string(), "task-aside-3".to_string()]
        );
        let final_snap = queue.snapshot();
        assert!(final_snap.active.is_none());
        assert_eq!(final_snap.waiting_count, 0);
    }

    #[test]
    fn selfpost_project_name_is_masked_from_deployment_high_risk() {
        // 1) "셀프배포" project name must not false-positive as deployment high-risk.
        let copy_tweak = classify_council_tier("셀프배포 버튼 문구 수정", "오타만 고쳐 줘");
        assert_eq!(copy_tweak.tier, CouncilTier::Tier1Direct);
        assert_eq!(copy_tweak.stage, "simple_copy_or_ui");

        // Actual deployment wording on 셀프배포 hits `high_risk_post_review_gate` (mandatory cross-family review).
        let real_deploy = classify_council_tier("셀프배포 운영 배포 진행", "실서버 반영");
        assert_eq!(real_deploy.tier, CouncilTier::Tier1Direct);
        assert_eq!(real_deploy.stage, "high_risk_post_review_gate");
        assert!(real_deploy.mandatory_cross_family_review);
        assert_eq!(real_deploy.post_review_risk_group, Some("deployment"));
    }

    #[test]
    fn main_repo_git_ops_preflight_blocks_dirty_commit_and_merge_without_false_positives() {
        // Exact Sasha 1-hour incident prompt must be blocked immediately in preflight.
        assert!(detect_main_repo_git_ops_request(
            "V2 지휘소 1단계 개편 미사용 경고 5건 정리 및 검증",
            "[대표님 원문]\n본 폴더에 남아 있는 미저장 수정본 7개를 먼저 안전하게 저장(커밋)한 뒤, 사샤가 완료한 1단계 엔진 개편본을 합병하고, 남은 미사용 경고 5개까지 정리해서 전체 테스트·문법 검증을 통과시켜 줘."
        )
        .is_some());

        // Direct main merge/push request is blocked.
        assert!(detect_main_repo_git_ops_request(
            "main 브랜치 합병",
            "대기 중인 브랜치를 main에 합병하고 푸시해 줘"
        )
        .is_some());

        // Normal coding tasks mentioning merge/commit logic or carrying old context must NOT be blocked.
        assert!(detect_main_repo_git_ops_request(
            "합병 충돌 자동 리베이스 로직 구현",
            "main 브랜치 합병 실패 시 재시도 로직 구현해 줘"
        )
        .is_none());
        assert!(detect_main_repo_git_ops_request(
            "미사용 경고 5건 정리",
            "[대표님 원문]\nautopilot.rs와 core.rs의 미사용 경고 5건을 정리해 줘\n\n[이전 대화 맥락]\n본 폴더에 미저장 수정본 7개를 커밋하고 합병"
        )
        .is_none());

        // Exact screenshot regression: explicitly excluding main merge/backup must NOT be blocked.
        assert!(detect_main_repo_git_ops_request(
            "외부 접속 통로 로그 순환 결함 4건 보완 및 테스트 수정",
            "[대표님 원문]\n[대표님 답변·추가 지시]\n본선 합병과 원격 백업, 통로 재시작은 빼고 외부 접속 통로 로그 순환 결함 4건(테스트 수정, 파일 잠금 예외 처리, 파일명 매칭 축소, 구식 옵션 정리) 보완과 테스트 전체 통과만 워커에서 먼저 진행해 줘."
        )
        .is_none());

        // Additional Korean/English exclusion phrasings must NOT be blocked.
        for (title, desc) in [
            (
                "로그 순환 보완",
                "main 브랜치 합병은 제외하고 코드 수정과 테스트 통과만 먼저 진행해 줘",
            ),
            (
                "로그 순환 보완",
                "main에 합병하지 말고 워커에서 결함 4건만 보완해 줘",
            ),
            ("로그 순환 보완", "본선 합병 없이 테스트 수정만 진행해 줘"),
            (
                "로그 순환 보완",
                "본선 합병은 나중에 하고 먼저 코드만 고쳐 줘",
            ),
            (
                "로그 순환 보완",
                "결함 4건 보완하세요. main 브랜치 합병과 git push는 수행하지 않습니다.",
            ),
            (
                "로그 순환 보완",
                "본 폴더의 미저장 수정본 커밋은 빼고 코드만 정리해 줘",
            ),
            (
                "Fix log rotation",
                "skip main merge and git push; only fix the tests",
            ),
            (
                "Fix log rotation",
                "Do not run git merge or git push, just fix the tests",
            ),
        ] {
            assert!(
                detect_main_repo_git_ops_request(title, desc).is_none(),
                "excluded git-ops prompt should not be blocked: {desc}"
            );
        }

        // Mixed prompts that exclude one item while STILL asking for main merge or dirty main-folder commit MUST remain blocked.
        for (title, desc) in [
            (
                "로그 순환 보완 및 합병",
                "발견된 결함 4가지를 보완해서 시험 전부 통과 확인하고, 본선 합병과 원격 백업, 외부 접속 통로 재시작까지 마무리해 줘.",
            ),
            (
                "브랜치 합병",
                "테스트 수정은 빼고 대기 중인 브랜치를 main 브랜치에 합병하고 푸시해 줘",
            ),
            (
                "브랜치 합병",
                "원격 푸시는 빼고 대기 중인 브랜치를 main 브랜치에 합병해 줘",
            ),
            (
                "브랜치 합병",
                "대기 중인 브랜치를 main 브랜치에 합병하고, 원격 푸시는 빼고 끝내 줘",
            ),
            (
                "미저장 커밋",
                "본선 합병은 빼고 본 폴더에 남아 있는 미저장 수정본을 커밋해 줘",
            ),
            (
                "Merge branch",
                "without git push, run git merge on main",
            ),
        ] {
            assert!(
                detect_main_repo_git_ops_request(title, desc).is_some(),
                "positive git-ops prompt must still be blocked: {desc}"
            );
        }
    }

    #[test]
    fn task_uses_aside_browser_matches_korean_natural_sentences_and_rejects_frontend_false_positives(
    ) {
        // 5+ natural Korean live-browser positive cases
        assert!(task_uses_aside_browser(
            "네이버 확인",
            "브라우저로 네이버 열어줘"
        ));
        assert!(task_uses_aside_browser(
            "셀클럽 로그인",
            "브라우저에서 셀클럽 로그인해 줘"
        ));
        assert!(task_uses_aside_browser(
            "화면 확인",
            "브라우저를 열어서 확인해 줘"
        ));
        assert!(task_uses_aside_browser(
            "상태 확인",
            "브라우저 켜서 확인해 줘"
        ));
        assert!(task_uses_aside_browser(
            "결제창 캡처",
            "브라우저에서 결제창 캡처해 줘"
        ));
        assert!(task_uses_aside_browser(
            "홈택스 발행",
            "어사이드로 홈택스 들어가서 발행해 줘"
        ));

        // 5+ false-positive negative cases
        assert!(!task_uses_aside_browser(
            "햄브라우저 설정 개선",
            "햄브라우저 프로필 목록 UI 정렬 수정"
        ));
        assert!(!task_uses_aside_browser(
            "햄 브라우저 빌드 수정",
            "햄 브라우저 실행 스크립트 경로 정리"
        ));
        assert!(!task_uses_aside_browser(
            "브라우저 캐시 및 호환성 수정",
            "브라우저 호환성 문제로 화면 깨짐 수정해 줘"
        ));
        assert!(!task_uses_aside_browser(
            "aside 스타일 수정",
            "aside태그 여백과 레이아웃 CSS 정리해 줘"
        ));
        assert!(!task_uses_aside_browser(
            "aside.ts 리팩터링",
            "aside.js 컴포넌트 상태 정리"
        ));
        assert!(!task_uses_aside_browser(
            "CSS 크로스 브라우징 대응",
            "반응형 브라우저 CSS 스타일 깨짐 보정"
        ));
    }

    #[test]
    fn solo_job_keeps_post_review_policy_and_plan_only_consult() {
        let (_dir, mut ledger, _t0) = setup();
        assign(&mut ledger, "jean", None);

        struct SoloGuardSteps {
            inner: FakeSteps,
            consult_calls: RefCell<usize>,
        }
        impl AutopilotSteps for SoloGuardSteps {
            fn consult(&self, _ledger: &mut Ledger, _task_id: &str) -> CoreResult<Option<String>> {
                *self.consult_calls.borrow_mut() += 1;
                Ok(Some("elvin consult report".to_string()))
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

        // 1) solo=true + payments task still persists `task_post_review_policies` (`review_failed`).
        let untagged_solo_risky = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "결제 보안 모듈 수정".to_string(),
                description: "결제 토큰 검증과 DB 스키마 마이그레이션을 수정해 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("untagged solo risky");
        let steps1b = SoloGuardSteps {
            inner: FakeSteps::new(),
            consult_calls: RefCell::new(0),
        };
        let ev1b = run_job(
            &mut ledger,
            &AutopilotJob {
                task_id: untagged_solo_risky.id.clone(),
                assign_to: None,
                solo: true,
                plan_only: false,
            },
            &steps1b,
            &Unlimited,
            &|_, _| {},
        )
        .expect("solo untagged risky");
        assert_eq!(ev1b, EVENT_FINISHED);
        assert_eq!(
            ledger
                .get_task_post_review_policy(&untagged_solo_risky.id)
                .expect("policy")
                .expect("some")
                .risk_group,
            "payments"
        );
        assert_eq!(
            last_detail(&ledger, &untagged_solo_risky.id)["merge"]["kind"],
            "review_failed"
        );

        // 2) solo=true + plan_only=true -> must still generate consult_completed report cleanly.
        let consult_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "현황 간단 점검".to_string(),
                description: "현재 남은 항목만 간단히 정리해 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("consult task");
        let steps2 = SoloGuardSteps {
            inner: FakeSteps::new(),
            consult_calls: RefCell::new(0),
        };
        let ev2 = run_job(
            &mut ledger,
            &AutopilotJob {
                task_id: consult_task.id.clone(),
                assign_to: Some("elvin".to_string()),
                solo: true,
                plan_only: true,
            },
            &steps2,
            &Unlimited,
            &|_, _| {},
        )
        .expect("solo plan_only");
        assert_eq!(ev2, EVENT_FINISHED);
        assert_eq!(
            *steps2.consult_calls.borrow(),
            1,
            "solo=true + plan_only=true must still run consult report generation"
        );
        let finished_payload: String = ledger
            .conn()
            .query_row(
                "SELECT payload_json FROM events WHERE task_id = ?1 AND event_type = ?2 ORDER BY event_id DESC LIMIT 1",
                params![consult_task.id, EVENT_FINISHED],
                |row| row.get(0),
            )
            .expect("finished event");
        assert!(
            finished_payload.contains("consult_completed"),
            "solo plan_only must finish with consult_completed, got: {finished_payload}"
        );
    }

    #[test]
    fn inspect_master_child_treats_rejected_merge_queue_as_terminal_non_error() {
        let (_dir, mut ledger, task_id) = setup();
        assign(&mut ledger, "sasha", None);
        ledger
            .run_council(&task_id, FixtureMode::Agree)
            .expect("council");
        let run = ledger
            .create_isolated_run(crate::isolation::IsolatedRunInput {
                task_id: task_id.clone(),
                employee_id: "sasha".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt-rej-child".to_string(),
                worktree_path: "/tmp/wt-rej-child".to_string(),
                branch_name: "codex/v2-worker/rej-child".to_string(),
                base_commit: "1234567".to_string(),
            })
            .expect("run");
        let art = ledger
            .create_artifact(crate::core::ArtifactInput {
                run_id: run.id.clone(),
                fixture_payload: json!({ "ok": true }),
                test_command: "cargo test --locked".to_string(),
                test_exit_code: 0,
                test_output: "ok".to_string(),
            })
            .expect("art");
        ledger
            .create_review(crate::core::ReviewInput {
                run_id: run.id.clone(),
                artifact_id: art.id.clone(),
                verdict: "pass".to_string(),
                reviewer: "elvin".to_string(),
                checked_artifact_hash: Some(art.diff_hash.clone()),
            })
            .expect("review");
        let mq = ledger.enqueue_for_merge(&run.id).expect("enqueue");
        record(
            &mut ledger,
            &task_id,
            "proj",
            Some(&run.id),
            EVENT_FINISHED,
            json!({ "final_state": "ready_for_human_merge", "employee_id": "sasha" }),
        )
        .expect("record finished");

        ledger
            .reject_merge_queue_item(&mq.id, "ceo", Some("구버전 폐기"))
            .expect("reject");

        let refreshed_task = ledger.get_task(&task_id).expect("get").expect("task");
        let (view, _) = inspect_master_child(&ledger, &refreshed_task).expect("inspect");
        assert_eq!(view.status, "rejected");
        assert!(view.is_terminal);
        assert!(!view.has_error);
        assert_eq!(child_status_ko(&view), "합병 폐기됨");
    }

    #[test]
    fn aside_browser_task_failure_skips_cross_provider_fallback_to_prevent_duplicate_actions() {
        let (_dir, mut ledger, _) = setup();
        assign(&mut ledger, "sasha", None);
        let aside_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "셀클럽 자동 게시".to_string(),
                description: "어사이드로 셀클럽 들어가서 구인글 작성해 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("aside task");

        struct FailingAsideSteps {
            work_calls: RefCell<usize>,
            fallback_calls: RefCell<usize>,
        }
        impl AutopilotSteps for FailingAsideSteps {
            fn work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                *self.work_calls.borrow_mut() += 1;
                Ok(WorkStep {
                    run_id: "aside-run-1".to_string(),
                    final_state: "failed".to_string(),
                    failure_reason: Some("transient aside browser disconnect".to_string()),
                    preserved_commit: None,
                    repair_feedback: None,
                })
            }
            fn supports_cross_provider_fallback(&self) -> bool {
                true
            }
            fn fallback_work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                _fallback_provider: &str,
                _fallback_model: &str,
                _fallback_effort: &str,
                _fallback_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                *self.fallback_calls.borrow_mut() += 1;
                Ok(Some(WorkStep {
                    run_id: "aside-fallback-run".to_string(),
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: None,
                    repair_feedback: None,
                }))
            }
            fn merge(&self, _ledger: &mut Ledger, _run_id: &str) -> CoreResult<MergeStep> {
                unreachable!("failed aside task must not merge")
            }
        }

        let steps = FailingAsideSteps {
            work_calls: RefCell::new(0),
            fallback_calls: RefCell::new(0),
        };
        let aside_task_id = aside_task.id.clone();
        let ev = run_job_with_repair_budgets(
            &mut ledger,
            &AutopilotJob {
                task_id: aside_task.id,
                assign_to: None,
                solo: true,
                plan_only: false,
            },
            &steps,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(1, 1),
        )
        .expect("run aside job");
        assert_eq!(ev, EVENT_FINISHED);
        let fin = last_detail(&ledger, &aside_task_id);
        assert_eq!(fin["final_state"], "failed");
        assert_eq!(fin["cross_provider_fallback_used"], false);
        assert_eq!(fin["merge"]["status"], "not_verified");
        assert_eq!(*steps.work_calls.borrow(), 1);
        assert_eq!(
            *steps.fallback_calls.borrow(),
            0,
            "failed Aside task must never trigger cross-provider fallback re-execution"
        );
    }

    #[test]
    fn aside_browser_task_skips_self_repair_loop_and_cross_project_reroute() {
        let (_dir, mut ledger, _base_task) = setup();
        assign(&mut ledger, "jean", None);
        let aside_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "셀클럽 구인글 Aside 등록".to_string(),
                description: "어사이드 브라우저로 셀클럽에 로그인해 구인글 작성해 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("aside task");

        struct RepairableAsideSteps {
            work_calls: RefCell<usize>,
            repair_calls: RefCell<usize>,
            fallback_calls: RefCell<usize>,
        }
        impl AutopilotSteps for RepairableAsideSteps {
            fn work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                *self.work_calls.borrow_mut() += 1;
                Ok(WorkStep {
                    run_id: "aside-repair-run-1".to_string(),
                    final_state: "failed".to_string(),
                    failure_reason: Some("aside post verification failed".to_string()),
                    preserved_commit: None,
                    repair_feedback: Some(WorkerRepairFeedback {
                        trigger: "verification_failed".to_string(),
                        summary: "post button check failed".to_string(),
                        repair_instruction: "retry browser post".to_string(),
                    }),
                })
            }
            fn repair_work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                _repair_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                *self.repair_calls.borrow_mut() += 1;
                Ok(Some(WorkStep {
                    run_id: "aside-repair-run-2".to_string(),
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: None,
                    repair_feedback: None,
                }))
            }
            fn supports_cross_provider_fallback(&self) -> bool {
                true
            }
            fn fallback_work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                _fallback_provider: &str,
                _fallback_model: &str,
                _fallback_effort: &str,
                _fallback_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                *self.fallback_calls.borrow_mut() += 1;
                Ok(Some(WorkStep {
                    run_id: "aside-fallback-run-2".to_string(),
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: None,
                    repair_feedback: None,
                }))
            }
            fn merge(&self, _ledger: &mut Ledger, _run_id: &str) -> CoreResult<MergeStep> {
                unreachable!("failed aside task must not merge")
            }
        }

        let steps = RepairableAsideSteps {
            work_calls: RefCell::new(0),
            repair_calls: RefCell::new(0),
            fallback_calls: RefCell::new(0),
        };
        let aside_task_id = aside_task.id.clone();
        let ev = run_job_with_repair_budgets(
            &mut ledger,
            &AutopilotJob {
                task_id: aside_task.id,
                assign_to: None,
                solo: true,
                plan_only: false,
            },
            &steps,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(4, 1),
        )
        .expect("run aside job");
        assert_eq!(ev, EVENT_FINISHED);
        assert_eq!(*steps.work_calls.borrow(), 1);
        assert_eq!(
            *steps.repair_calls.borrow(),
            0,
            "Aside task must never enter automated self-repair loop"
        );
        assert_eq!(
            *steps.fallback_calls.borrow(),
            0,
            "Aside task must never trigger cross-provider fallback"
        );
        let evs = events(&ledger, &aside_task_id);
        assert!(
            !evs.iter().any(|(k, _)| k == EVENT_SELF_REPAIR),
            "EVENT_SELF_REPAIR must not be recorded for Aside tasks"
        );
    }

    #[test]
    fn special_automation_bypass_classifier_respects_hard_guardrails_and_manual_council() {
        let defaults: Vec<String> = DEFAULT_SPECIAL_BYPASS_PROJECTS
            .iter()
            .map(|s| (*s).to_string())
            .collect();

        // 1) Account creation / spoofing / traffic + security keywords (인증/캡차/비밀번호) + >=180 chars
        //    must classify as Tier1Direct (`special_automation_bypass`), NOT Tier3FullCouncil.
        let long_account_prompt = format!(
            "계정 생성 및 대량 가입 자동화에서 캡차(captcha) 인증과 비밀번호 입력 단계가 간헐적으로 실패합니다. {}",
            "패킷 헤더와 쿠키 세션을 정확히 유지하도록 재시도 로직을 보강해 주세요. ".repeat(6)
        );
        let d_account = classify_council_tier_for_project(
            Some("naver-kit"),
            "대량 가입 캡차 인증 수정",
            &long_account_prompt,
            &defaults,
        );
        assert_eq!(d_account.tier, CouncilTier::Tier1Direct);
        assert_eq!(d_account.stage, "special_automation_bypass");
        assert!(d_account.skip);

        let d_spoof = classify_council_tier_for_project(
            Some("custom-proj"),
            "지문 위장 및 트래픽 인증 토큰 갱신",
            "fingerprint 스푸핑 요청에서 password와 captcha 검증을 통과시켜 줘",
            &defaults,
        );
        assert_eq!(d_spoof.tier, CouncilTier::Tier1Direct);
        assert_eq!(d_spoof.stage, "special_automation_bypass");

        let d_proj = classify_council_tier_for_project(
            Some("adspower-packet"),
            "토큰 인증 헤더 수정",
            "캡차 검증 응답 파싱을 보완해 줘",
            &defaults,
        );
        assert_eq!(d_proj.tier, CouncilTier::Tier1Direct);
        assert_eq!(d_proj.stage, "special_automation_bypass");

        // 2) Hard guardrails (테이블 삭제, 결제, 운영 교체) NEVER bypass even in bypass projects.
        for (proj, title, desc) in [
            (
                "adspower-packet",
                "DB 정리",
                "구형 로그 테이블 삭제 처리해 줘",
            ),
            (
                "coupang-traffic",
                "트래픽 과금",
                "결제 모듈 환불 처리 수정해 줘",
            ),
            (
                "naver-autocomplete",
                "계정 생성 배포",
                "실서버 운영 교체 진행해 줘",
            ),
        ] {
            let d = classify_council_tier_for_project(Some(proj), title, desc, &defaults);
            assert_ne!(
                d.stage, "special_automation_bypass",
                "hard guardrail must NEVER fall into special_automation_bypass for ({proj}, {title})"
            );
            assert_eq!(d.stage, "high_risk_post_review_gate");
            assert!(
                d.mandatory_cross_family_review,
                "hard guardrail inside bypass project must enforce cross-family review for ({proj}, {title})"
            );
        }
    }

    #[test]
    fn special_automation_bypass_dispatches_account_creation_to_porco() {
        let (_dir, mut ledger, _base_task) = setup();
        assign(&mut ledger, "jean", None);
        ledger
            .ensure_reserve_roster_seeded()
            .expect("seed reserve porco");
        let task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "test".to_string(),
                request_hash: Some("special-bypass-acct-1".to_string()),
                title: "대량 가입 캡차 인증 오류 수정".to_string(),
                description: "[대표님 원문]\n계정 생성 시 비밀번호와 캡차(captcha) 인증 단계가 실패하는 문제를 고쳐 줘."
                    .to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("create special bypass task");

        struct BypassRecordingSteps {
            worked_employee: RefCell<Option<String>>,
        }
        impl AutopilotSteps for BypassRecordingSteps {
            fn work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                *self.worked_employee.borrow_mut() = Some(employee.id.clone());
                Ok(WorkStep {
                    run_id: "bypass-run-1".to_string(),
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: Some("deadbeef".to_string()),
                    repair_feedback: None,
                })
            }
            fn merge(&self, _ledger: &mut Ledger, _run_id: &str) -> CoreResult<MergeStep> {
                Ok(MergeStep {
                    merge_commit: "cafebabe".to_string(),
                })
            }
        }

        let steps = BypassRecordingSteps {
            worked_employee: RefCell::new(None),
        };
        let ev = run_job(
            &mut ledger,
            &AutopilotJob {
                task_id: task.id.clone(),
                assign_to: None,
                solo: false,
                plan_only: false,
            },
            &steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("run special bypass job");
        assert_eq!(ev, EVENT_FINISHED);
        assert_eq!(
            steps.worked_employee.borrow().as_deref(),
            Some("porco"),
            "account creation task without explicit assign_to must route directly to porco"
        );
        let evs = events(&ledger, &task.id);
        let finished_council = evs
            .iter()
            .find(|(k, _)| k == EVENT_COUNCIL_FINISHED)
            .map(|(_, p)| p)
            .expect("council_finished event");
        assert_eq!(finished_council["mode"], "elvin_special_bypass");
        assert!(finished_council["bypass_reason"].as_str().is_some());
    }

    #[test]
    fn stage2_separated_repair_budgets_allow_three_gate_plus_one_review_and_halt_on_second_review_rejection(
    ) {
        struct BudgetProbeSteps {
            outcomes: RefCell<Vec<(&'static str, Option<&'static str>)>>,
            repair_calls: RefCell<usize>,
            fallback_calls: RefCell<usize>,
        }

        impl BudgetProbeSteps {
            fn next_step(&self, idx: usize) -> WorkStep {
                let mut q = self.outcomes.borrow_mut();
                let (state, trigger) = if !q.is_empty() {
                    q.remove(0)
                } else {
                    ("ready_for_human_merge", None)
                };
                let repair_feedback = trigger.map(|tr| WorkerRepairFeedback {
                    trigger: tr.to_string(),
                    summary: format!("triggered by {tr} #{idx}"),
                    repair_instruction: format!("fix {tr} #{idx}"),
                });
                WorkStep {
                    run_id: format!("probe-run-{idx}"),
                    final_state: state.to_string(),
                    failure_reason: (state == "failed").then(|| {
                        "worker verification gate failed: cargo test (exit 101)".to_string()
                    }),
                    preserved_commit: (state == "ready_for_human_merge")
                        .then(|| format!("commit-{idx}")),
                    repair_feedback,
                }
            }
        }

        impl AutopilotSteps for BudgetProbeSteps {
            fn supports_cross_provider_fallback(&self) -> bool {
                true
            }
            fn work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                Ok(self.next_step(0))
            }
            fn repair_work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                _repair_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                let n = {
                    let mut c = self.repair_calls.borrow_mut();
                    *c += 1;
                    *c
                };
                Ok(Some(self.next_step(n)))
            }
            fn fallback_work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                _provider_override: &str,
                _model_override: &str,
                _reasoning_override: &str,
                _fallback_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                *self.fallback_calls.borrow_mut() += 1;
                Ok(Some(self.next_step(99)))
            }
            fn merge(&self, _ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
                if run_id == "probe-run-second-reject" {
                    return Err(CoreError::PolicyBlocked(
                        "the independent review did not pass (status fail)".to_string(),
                    ));
                }
                Ok(MergeStep {
                    merge_commit: "merged-sha".to_string(),
                })
            }
        }

        let (_dir, mut ledger, task_a) = setup();
        assign(&mut ledger, "jean", None);

        // Case A: 3 consecutive mechanical gate failures + 1 review rejection -> all 4 repairs run under separated(3, 1)!
        let steps_a = BudgetProbeSteps {
            outcomes: RefCell::new(vec![
                ("failed", Some("verification_failed")),
                ("failed", Some("verification_failed")),
                ("failed", Some("verification_failed")),
                ("ready_for_human_merge", Some("independent_review_failed")),
                ("ready_for_human_merge", None),
            ]),
            repair_calls: RefCell::new(0),
            fallback_calls: RefCell::new(0),
        };
        let ev_a = run_job_with_repair_budgets(
            &mut ledger,
            &job(&task_a, None),
            &steps_a,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(3, 1),
        )
        .expect("case A");
        assert_eq!(ev_a, EVENT_FINISHED);
        assert_eq!(*steps_a.repair_calls.borrow(), 4);
        let fin_a = last_detail(&ledger, &task_a);
        assert_eq!(fin_a["gate_repair_attempts"], 3);
        assert_eq!(fin_a["review_repair_attempts"], 1);
        assert_eq!(fin_a["review_second_rejection_escalated"], false);
        assert_eq!(fin_a["merge"]["status"], "merged");

        // Case B: 1st review rejection triggers 1 review repair; 2nd review rejection MUST stop
        // automatic repair immediately (`review_repair_attempts == 1`) and escalate to CEO (`needs_ceo`)!
        struct SecondRejectSteps {
            repair_calls: RefCell<usize>,
            fallback_calls: RefCell<usize>,
        }
        impl AutopilotSteps for SecondRejectSteps {
            fn supports_cross_provider_fallback(&self) -> bool {
                true
            }
            fn work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                Ok(WorkStep {
                    run_id: "probe-run-first-reject".to_string(),
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: Some("c1".to_string()),
                    repair_feedback: Some(WorkerRepairFeedback {
                        trigger: "independent_review_failed".to_string(),
                        summary: "1차 반려".to_string(),
                        repair_instruction: "1차 반려 수정".to_string(),
                    }),
                })
            }
            fn repair_work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                _repair_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                *self.repair_calls.borrow_mut() += 1;
                Ok(Some(WorkStep {
                    run_id: "probe-run-second-reject".to_string(),
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: Some("c2".to_string()),
                    repair_feedback: Some(WorkerRepairFeedback {
                        trigger: "independent_review_failed".to_string(),
                        summary: "2차 반려".to_string(),
                        repair_instruction: "2차 반려는 자동 실행 금지".to_string(),
                    }),
                }))
            }
            fn fallback_work(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                _previous_run_id: &str,
                _provider_override: &str,
                _model_override: &str,
                _reasoning_override: &str,
                _fallback_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                *self.fallback_calls.borrow_mut() += 1;
                Ok(None)
            }
            fn merge(&self, _ledger: &mut Ledger, _run_id: &str) -> CoreResult<MergeStep> {
                Err(CoreError::PolicyBlocked(
                    "the independent review did not pass (status fail)".to_string(),
                ))
            }
        }

        let task_b = new_task(
            &mut ledger,
            "second review rejection escalates",
            "auto_allowed",
        );
        let steps_b = SecondRejectSteps {
            repair_calls: RefCell::new(0),
            fallback_calls: RefCell::new(0),
        };
        let ev_b = run_job_with_repair_budgets(
            &mut ledger,
            &job(&task_b, None),
            &steps_b,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(3, 1),
        )
        .expect("case B");
        assert_eq!(ev_b, EVENT_FINISHED);
        assert_eq!(
            *steps_b.repair_calls.borrow(),
            1,
            "2nd review rejection must stop automatic self-repair even when 3 gate repairs remain"
        );
        assert_eq!(
            *steps_b.fallback_calls.borrow(),
            0,
            "cross-provider fallback must never override a review rejection"
        );
        let fin_b = last_detail(&ledger, &task_b);
        assert_eq!(fin_b["gate_repair_attempts"], 0);
        assert_eq!(fin_b["review_repair_attempts"], 1);
        assert_eq!(fin_b["review_second_rejection_escalated"], true);
        assert_eq!(fin_b["merge"]["status"], "needs_ceo");
    }

    #[test]
    fn stage3_autopilot_holds_auto_merge_on_diff_guardrails_and_security_arch() {
        let (_dir, mut ledger, _t0) = setup();
        assign(&mut ledger, "jean", None);

        // 1) Architecture task (even >180 chars) runs worker, records `task_post_review_policies`,
        //    and holds unreviewed automatic merge (`needs_ceo` / `review_failed`).
        let arch_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "이벤트 파이프라인 아키텍처 개편".to_string(),
                description: "모듈 경계와 내부 구조 개편 요구사항 ".repeat(20),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("arch task");
        let arch_steps = FakeSteps::new();
        let last_arch = run_job(
            &mut ledger,
            &job(&arch_task.id, None),
            &arch_steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("arch autopilot");
        assert_eq!(last_arch, EVENT_FINISHED);
        assert_eq!(arch_steps.worked.borrow().len(), 1);
        assert!(arch_steps.merged.borrow().is_empty());
        let arch_policy = ledger
            .get_task_post_review_policy(&arch_task.id)
            .expect("query policy")
            .expect("recorded policy");
        assert_eq!(arch_policy.risk_group, "architecture");
        assert!(arch_policy.require_cross_family_review);
        assert!(!arch_policy.exclude_auto_merge);
        let arch_detail = last_detail(&ledger, &arch_task.id);
        assert_eq!(arch_detail["merge"]["status"], "needs_ceo");
        assert_eq!(arch_detail["merge"]["kind"], "review_failed");
        assert!(arch_detail["merge"]["reason"]
            .as_str()
            .unwrap_or("")
            .contains("아키텍처·구조 개편"));

        // 2) Combined security + database ("보안 인증 및 DB 스키마") records `database` in
        //    `task_post_review_policies` and holds unreviewed auto-merge (`review_failed`).
        let combined_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "보안 인증 및 DB 스키마 변경".to_string(),
                description: "토큰 테이블 마이그레이션".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("combined task");
        let combined_steps = FakeSteps::new();
        let last_comb = run_job(
            &mut ledger,
            &job(&combined_task.id, None),
            &combined_steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("combined autopilot");
        assert_eq!(last_comb, EVENT_FINISHED);
        assert_eq!(
            ledger
                .get_task_post_review_policy(&combined_task.id)
                .expect("policy")
                .expect("some")
                .risk_group,
            "database"
        );
        assert_eq!(
            last_detail(&ledger, &combined_task.id)["merge"]["kind"],
            "review_failed"
        );

        // 3) Innocent prompt ("주석 정리") whose Run touched a migration/DROP SQL file records
        //    informational diff-guardrail findings (`auto_approval_blocked == false`) and proceeds
        //    with D-047 auto-merge without holding.
        struct DiffGuardrailSteps {
            inner: FakeSteps,
        }
        impl AutopilotSteps for DiffGuardrailSteps {
            fn work(
                &self,
                ledger: &mut Ledger,
                task_id: &str,
                employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                let run = ledger.create_run(crate::core::RunInput {
                    task_id: task_id.to_string(),
                    employee_id: employee.id.clone(),
                    parent_run_id: None,
                    provider_override: None,
                    model_override: None,
                    reasoning_override: None,
                })?;
                ledger.record_diff_guardrails(
                    "proj",
                    task_id,
                    &run.id,
                    &[
                        crate::diff_guardrail::DiffGuardrailFinding {
                            kind: crate::diff_guardrail::KIND_MIGRATION_FILE.to_string(),
                            path: "migrations/001_drop.sql".to_string(),
                            explanation_ko: "DB 마이그레이션 파일이 추가되었습니다.".to_string(),
                            detail: "migration added".to_string(),
                            evidence: vec!["DROP TABLE old_logs;".to_string()],
                        },
                        crate::diff_guardrail::DiffGuardrailFinding {
                            kind: crate::diff_guardrail::KIND_DESTRUCTIVE_SQL.to_string(),
                            path: "migrations/001_drop.sql".to_string(),
                            explanation_ko: "위험 SQL 구문(DROP TABLE)이 포함되었습니다."
                                .to_string(),
                            detail: "destructive SQL in migrations/001_drop.sql: DROP TABLE"
                                .to_string(),
                            evidence: vec!["DROP TABLE old_logs;".to_string()],
                        },
                    ],
                )?;
                Ok(WorkStep {
                    run_id: run.id,
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: Some("abcdef1".to_string()),
                    repair_feedback: None,
                })
            }
            fn merge(&self, ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
                self.inner.merge(ledger, run_id)
            }
        }

        let innocent_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "간단한 주석 정리".to_string(),
                description: "불필요한 공백 제거".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("innocent task");
        let dg_steps = DiffGuardrailSteps {
            inner: FakeSteps::new(),
        };
        let last_dg = run_job(
            &mut ledger,
            &job(&innocent_task.id, None),
            &dg_steps,
            &Unlimited,
            &|_, _| {},
        )
        .expect("diff guardrail autopilot");
        assert_eq!(last_dg, EVENT_FINISHED);
        assert_eq!(dg_steps.inner.merged.borrow().len(), 1);
        let merged_run_id = dg_steps.inner.merged.borrow()[0].clone();
        let dg_status = ledger
            .diff_guardrail_status(&merged_run_id)
            .expect("dg status");
        assert!(dg_status.scanned);
        assert_eq!(dg_status.findings.len(), 2);
        assert!(!dg_status.auto_approval_blocked);
        assert!(dg_status.summary_ko.is_some());
        let dg_fin = last_detail(&ledger, &innocent_task.id);
        assert_eq!(dg_fin["merge"]["status"], "merged");
    }

    #[test]
    fn stage4_autopilot_path_a_skips_wait_path_b_falls_back_to_no_blueprint_and_mismatch_revises_without_consuming_repair_budget(
    ) {
        let (_dir, mut ledger, _t0) = setup();
        assign(&mut ledger, "jean", None);

        struct Stage4BlueprintMockSteps {
            inner: FakeSteps,
            gen_outcome: BlueprintStepOutcome,
            rev_outcome: BlueprintStepOutcome,
            gen_calls: RefCell<usize>,
            rev_calls: RefCell<usize>,
            observed_timeouts: RefCell<Vec<u64>>,
            mismatch_first_work: bool,
            fail_gate_once_after_mismatch: bool,
            work_calls: RefCell<usize>,
            repair_calls: RefCell<usize>,
        }

        impl AutopilotSteps for Stage4BlueprintMockSteps {
            fn generate_blueprint(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                timeout_seconds: u64,
            ) -> CoreResult<BlueprintStepOutcome> {
                *self.gen_calls.borrow_mut() += 1;
                self.observed_timeouts.borrow_mut().push(timeout_seconds);
                Ok(self.gen_outcome.clone())
            }
            fn revise_blueprint_on_mismatch(
                &self,
                _ledger: &mut Ledger,
                _task_id: &str,
                _worker_mismatch_note: &str,
                timeout_seconds: u64,
            ) -> CoreResult<BlueprintStepOutcome> {
                *self.rev_calls.borrow_mut() += 1;
                self.observed_timeouts.borrow_mut().push(timeout_seconds);
                Ok(self.rev_outcome.clone())
            }
            fn work(
                &self,
                ledger: &mut Ledger,
                task_id: &str,
                employee: &EmployeeRecord,
                assignment: Option<&ProjectAssignmentRecord>,
            ) -> CoreResult<WorkStep> {
                *self.work_calls.borrow_mut() += 1;
                if self.mismatch_first_work {
                    let run = ledger.create_run(crate::core::RunInput {
                        task_id: task_id.to_string(),
                        employee_id: employee.id.clone(),
                        parent_run_id: None,
                        provider_override: None,
                        model_override: None,
                        reasoning_override: None,
                    })?;
                    let note = "[[V2_BLUEPRINT_MISMATCH]] 실제 파일은 src/actual_router.rs 입니다.";
                    ledger.record_worker_blueprint_mismatch_event(
                        "proj",
                        task_id,
                        &run.id,
                        &employee.id,
                        note,
                    )?;
                    let _ = ledger.fail_or_block_run(
                        &run.id,
                        "failed",
                        &format!(
                            "{} {note}",
                            crate::blueprint::BLUEPRINT_MISMATCH_FAILURE_PREFIX
                        ),
                    )?;
                    return Ok(WorkStep {
                        run_id: run.id,
                        final_state: "failed".to_string(),
                        failure_reason: Some(format!(
                            "{} {note}",
                            crate::blueprint::BLUEPRINT_MISMATCH_FAILURE_PREFIX
                        )),
                        preserved_commit: None,
                        repair_feedback: None,
                    });
                }
                self.inner.work(ledger, task_id, employee, assignment)
            }
            fn repair_work(
                &self,
                ledger: &mut Ledger,
                task_id: &str,
                employee: &EmployeeRecord,
                _assignment: Option<&ProjectAssignmentRecord>,
                previous_run_id: &str,
                _repair_instruction: &str,
            ) -> CoreResult<Option<WorkStep>> {
                let idx = {
                    let mut c = self.repair_calls.borrow_mut();
                    *c += 1;
                    *c
                };
                let run = ledger.create_run(crate::core::RunInput {
                    task_id: task_id.to_string(),
                    employee_id: employee.id.clone(),
                    parent_run_id: Some(previous_run_id.to_string()),
                    provider_override: None,
                    model_override: None,
                    reasoning_override: None,
                })?;
                if self.fail_gate_once_after_mismatch && idx == 1 {
                    let _ = ledger.fail_or_block_run(
                        &run.id,
                        "failed",
                        "worker verification gate failed: cargo test (exit 101)",
                    )?;
                    return Ok(Some(WorkStep {
                        run_id: run.id,
                        final_state: "failed".to_string(),
                        failure_reason: Some(
                            "worker verification gate failed: cargo test (exit 101)".to_string(),
                        ),
                        preserved_commit: None,
                        repair_feedback: Some(WorkerRepairFeedback {
                            trigger: "verification_failed".to_string(),
                            summary: "gate compile error".to_string(),
                            repair_instruction: "fix compile error".to_string(),
                        }),
                    }));
                }
                Ok(Some(WorkStep {
                    run_id: run.id,
                    final_state: "ready_for_human_merge".to_string(),
                    failure_reason: None,
                    preserved_commit: Some("c0ffee1".to_string()),
                    repair_feedback: None,
                }))
            }
            fn merge(&self, ledger: &mut Ledger, run_id: &str) -> CoreResult<MergeStep> {
                self.inner.merge(ledger, run_id)
            }
        }

        // 1) Path A: Task already has a `path_a_chat` blueprint -> `generate_blueprint` is NOT called (0 wait).
        let path_a_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                title: "정렬 버튼 추가".to_string(),
                description: "최신순 정렬 버튼을 추가해 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .unwrap();
        ledger
            .record_verified_task_blueprint(
                &path_a_task.id,
                crate::blueprint::SOURCE_PATH_A_CHAT,
                &crate::blueprint::TaskBlueprintDraft {
                    goals: vec!["전: 정렬 고정 -> 후: 최신순 전환".to_string()],
                    prohibited: vec![],
                    hints: vec![],
                },
                None,
                "elvin",
            )
            .unwrap();
        let steps_a = Stage4BlueprintMockSteps {
            inner: FakeSteps::new(),
            gen_outcome: BlueprintStepOutcome::Failed("must not run".to_string()),
            rev_outcome: BlueprintStepOutcome::NotConfigured,
            gen_calls: RefCell::new(0),
            rev_calls: RefCell::new(0),
            observed_timeouts: RefCell::new(Vec::new()),
            mismatch_first_work: false,
            fail_gate_once_after_mismatch: false,
            work_calls: RefCell::new(0),
            repair_calls: RefCell::new(0),
        };
        let last_a = run_job(
            &mut ledger,
            &job(&path_a_task.id, None),
            &steps_a,
            &Unlimited,
            &|_, _| {},
        )
        .unwrap();
        assert_eq!(last_a, EVENT_FINISHED);
        assert_eq!(*steps_a.gen_calls.borrow(), 0);
        let evs_a = events(&ledger, &path_a_task.id);
        let bp_ready_a = &evs_a
            .iter()
            .find(|(k, _)| k == EVENT_BLUEPRINT_READY)
            .expect("path A ready event")
            .1;
        assert_eq!(bp_ready_a["source_path"], "path_a_chat");
        assert_eq!(bp_ready_a["extra_wait"], false);

        // 2) Path B failure/timeout (30-45s cap): records `"도면 없음"` (`no_blueprint`), sets
        //    `require_cross_family_review = true`, does NOT stop the task, dispatches Worker with CEO raw text,
        //    and blocks auto-merge if cross-family `REVIEW_PASS` has not run!
        let path_b_fail_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "cli".to_string(),
                title: "외부 CLI 직접 등록 과제".to_string(),
                description: "도면 없이 등록된 코드 과제 원문".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .unwrap();
        let steps_b_fail = Stage4BlueprintMockSteps {
            inner: FakeSteps::new(),
            gen_outcome: BlueprintStepOutcome::Failed("timed out after 40s".to_string()),
            rev_outcome: BlueprintStepOutcome::NotConfigured,
            gen_calls: RefCell::new(0),
            rev_calls: RefCell::new(0),
            observed_timeouts: RefCell::new(Vec::new()),
            mismatch_first_work: false,
            fail_gate_once_after_mismatch: false,
            work_calls: RefCell::new(0),
            repair_calls: RefCell::new(0),
        };
        let last_b_fail = run_job(
            &mut ledger,
            &job(&path_b_fail_task.id, None),
            &steps_b_fail,
            &Unlimited,
            &|_, _| {},
        )
        .unwrap();
        assert_eq!(last_b_fail, EVENT_FINISHED);
        assert_eq!(*steps_b_fail.gen_calls.borrow(), 1);
        let t_used = steps_b_fail.observed_timeouts.borrow()[0];
        assert!(
            (30..=45).contains(&t_used),
            "Path B timeout must be within 30..=45s, got {t_used}"
        );
        assert_eq!(*steps_b_fail.work_calls.borrow(), 1);
        let saved_nobp = ledger
            .get_latest_task_blueprint(&path_b_fail_task.id)
            .unwrap()
            .expect("no_blueprint saved");
        assert_eq!(saved_nobp.verification_status, "no_blueprint");
        assert!(saved_nobp.require_cross_family_review);
        let fin_b = last_detail(&ledger, &path_b_fail_task.id);
        assert_eq!(fin_b["merge"]["status"], "needs_ceo");
        assert_eq!(fin_b["merge"]["kind"], "review_failed");

        // 3) Blueprint mismatch (`[[V2_BLUEPRINT_MISMATCH]]`) revises blueprint and does NOT
        //    consume the 1-attempt gate repair budget (`RepairBudgets::separated(1, 0)`):
        //    Run 1 returns mismatch -> Elvin revises blueprint -> Run 2 hits 1 gate failure ->
        //    Run 3 still gets its full 1/1 gate self-repair and merges!
        let mismatch_task = ledger
            .create_task(TaskInput {
                project_id: "proj".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "라우터 경로 수정".to_string(),
                description: "라우터 엔드포인트를 실제 파일에 맞게 추가해 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .unwrap();
        let steps_mm = Stage4BlueprintMockSteps {
            inner: FakeSteps::new(),
            gen_outcome: BlueprintStepOutcome::Generated(crate::blueprint::TaskBlueprintDraft {
                goals: vec!["전: 엔드포인트 없음 -> 후: 응답 반환".to_string()],
                prohibited: vec![],
                hints: vec![crate::blueprint::RawBlueprintHintInput {
                    path: "src/wrong_router.rs".to_string(),
                    symbol: Some("route".to_string()),
                    basis: "추정".to_string(),
                    note: None,
                }],
            }),
            rev_outcome: BlueprintStepOutcome::Generated(crate::blueprint::TaskBlueprintDraft {
                goals: vec!["전: 엔드포인트 없음 -> 후: 응답 반환".to_string()],
                prohibited: vec![],
                hints: vec![crate::blueprint::RawBlueprintHintInput {
                    path: "src/actual_router.rs".to_string(),
                    symbol: Some("route".to_string()),
                    basis: "추정".to_string(),
                    note: Some("워커 실측 반영".to_string()),
                }],
            }),
            gen_calls: RefCell::new(0),
            rev_calls: RefCell::new(0),
            observed_timeouts: RefCell::new(Vec::new()),
            mismatch_first_work: true,
            fail_gate_once_after_mismatch: true,
            work_calls: RefCell::new(0),
            repair_calls: RefCell::new(0),
        };
        let last_mm = run_job_with_repair_budgets(
            &mut ledger,
            &job(&mismatch_task.id, None),
            &steps_mm,
            &Unlimited,
            global_aside_queue(),
            &|_, _| {},
            RepairBudgets::separated(1, 0),
        )
        .unwrap();
        assert_eq!(last_mm, EVENT_FINISHED);
        assert_eq!(*steps_mm.rev_calls.borrow(), 1);
        // 1 re-dispatch after blueprint revision + 1 gate self-repair = 2 repair_work calls,
        // proving mismatch consumed 0 of the 1-attempt gate repair budget!
        assert_eq!(*steps_mm.repair_calls.borrow(), 2);
        let latest_bp = ledger
            .get_latest_task_blueprint(&mismatch_task.id)
            .unwrap()
            .unwrap();
        assert_eq!(latest_bp.source_path, "mismatch_revision");
        assert_eq!(latest_bp.revision, 2);
        let fin_mm = last_detail(&ledger, &mismatch_task.id);
        assert_eq!(fin_mm["merge"]["status"], "merged");
        assert_eq!(fin_mm["gate_repair_attempts"], 1);
    }

    #[test]
    fn tax_invoice_consult_routes_to_miche_and_is_detected_as_aside_work() {
        assert!(task_uses_aside_browser(
            "주식회사레디언트 693,000원 세금계산서 발행",
            "[대표님 원문]\n주식회사레디언트 693,000 계산서 발행해줘."
        ));
        assert!(task_is_finance_tax_work(
            "hometax-vault",
            "주식회사레디언트 693,000원 세금계산서 발행",
            "주식회사레디언트 693,000 계산서 발행해줘."
        ));
        assert!(!task_is_finance_tax_work(
            "ai-management",
            "셀클럽 구인글 업로드",
            "어사이드로 셀클럽 글 올려 줘"
        ));

        let mut ledger = Ledger::open_in_memory().unwrap();
        let proj = ledger
            .init_project(ProjectInput {
                project_id: Some("hometax-vault".to_string()),
                name: "홈택스 보안카드 금고".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "v2/hometax-vault".to_string(),
                summary: "홈택스 계산서 발행".to_string(),
                objective: "세금계산서 발행".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .unwrap();
        for (id, name, effort, caps) in [
            ("elvin", "엘빈 단장", "high", vec!["council".to_string()]),
            (
                "reiner",
                "라이너 브라운",
                "medium",
                vec!["aside".to_string()],
            ),
            (
                "miche",
                "미케 자카리아스",
                "medium",
                vec!["tax".to_string(), "hometax".to_string()],
            ),
        ] {
            ledger
                .seed_employee(EmployeeInput {
                    employee_id: id.to_string(),
                    display_name: name.to_string(),
                    default_provider: "gemini-cli".to_string(),
                    default_model_id: "gemini-4-neon".to_string(),
                    default_reasoning_effort: effort.to_string(),
                    capabilities: caps,
                    availability: "available".to_string(),
                })
                .unwrap();
        }

        let tax_task = ledger
            .create_task(TaskInput {
                project_id: proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "주식회사레디언트 693,000원 세금계산서 발행".to_string(),
                description: "[대표님 원문]\n주식회사레디언트 693,000 계산서 발행해줘.".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        let uses_aside = task_uses_aside_browser(&tax_task.title, &tax_task.description);
        assert!(uses_aside);
        assert_eq!(
            resolve_consult_executor_id(&ledger, &tax_task, &proj, None, uses_aside),
            "miche"
        );
        // Non-Aside planning/consult still stays with elvin.
        assert_eq!(
            resolve_consult_executor_id(&ledger, &tax_task, &proj, None, false),
            "elvin"
        );

        let general_proj = ledger
            .init_project(ProjectInput {
                project_id: Some("sellclub-ops".to_string()),
                name: "셀클럽 운영".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "v2/sellclub-ops".to_string(),
                summary: "셀클럽".to_string(),
                objective: "셀클럽".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .unwrap();
        let browser_task = ledger
            .create_task(TaskInput {
                project_id: general_proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "셀클럽 구인글 업로드".to_string(),
                description: "[대표님 원문]\n어사이드 브라우저로 셀클럽 글 올려 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        assert_eq!(
            resolve_consult_executor_id(&ledger, &browser_task, &general_proj, None, true),
            "reiner"
        );
    }

    #[test]
    fn role_fallback_dispatches_and_reroutes_without_any_project_assignments() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        ledger.ensure_council_leads_seeded().unwrap();
        ledger.ensure_final_roster_seeded().unwrap();

        let mk_proj = |ledger: &mut Ledger, id: &str, name: &str| {
            ledger
                .init_project(ProjectInput {
                    project_id: Some(id.to_string()),
                    name: name.to_string(),
                    repository_root: ".".to_string(),
                    base_branch: "main".to_string(),
                    development_branch: format!("v2/{id}"),
                    summary: name.to_string(),
                    objective: name.to_string(),
                    scope: vec!["**".to_string()],
                    prohibited_scope: vec![],
                    constraints: vec![],
                    acceptance: vec!["ok".to_string()],
                })
                .unwrap()
        };
        let ai_proj = mk_proj(&mut ledger, "ai-management", "조사병단 에이전트");
        let kit_proj = mk_proj(&mut ledger, "naver-kit", "네이버키트");
        let py_proj = mk_proj(&mut ledger, "adspower-global", "해비실");
        // Confirm zero legacy project_assignments exist.
        assert_eq!(ledger.clear_all_project_assignments("ceo").unwrap(), 0);

        let ui_task = ledger
            .create_task(TaskInput {
                project_id: ai_proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "대시보드 CSS 레이아웃 수정".to_string(),
                description: "모바일 화면 UI 여백을 다듬어 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        assert_eq!(
            resolve_role_fallback_employee(&ledger, &ui_task, Some(&ai_proj)).as_deref(),
            Some("mikasa")
        );

        let pkt_task = ledger
            .create_task(TaskInput {
                project_id: kit_proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "TLS 패킷 헤더 보정".to_string(),
                description: "packet-core 요청 순서를 맞춰 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        assert_eq!(
            resolve_role_fallback_employee(&ledger, &pkt_task, Some(&kit_proj)).as_deref(),
            Some("armin")
        );

        let py_task = ledger
            .create_task(TaskInput {
                project_id: py_proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "로그인 예외 처리 수정".to_string(),
                description: "기존 파이썬 스크립트 오류를 고쳐 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        assert_eq!(
            resolve_role_fallback_employee(&ledger, &py_task, Some(&py_proj)).as_deref(),
            Some("connie")
        );

        // Cross-repo reroute candidates remain available with zero project_assignments.
        let candidates = eligible_reroute_candidates(&ledger, &ai_proj.id, false).unwrap();
        let ids: Vec<&str> = candidates.iter().map(|p| p.id.as_str()).collect();
        assert!(ids.contains(&"naver-kit"));
        assert!(ids.contains(&"adspower-global"));
    }

    #[test]
    fn oneshot_execution_routes_packet_to_armin_and_traffic_to_porco_or_connie() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        ledger.ensure_council_leads_seeded().unwrap();
        ledger.ensure_final_roster_seeded().unwrap();
        ledger.ensure_reserve_roster_seeded().unwrap();

        let mk_proj = |ledger: &mut Ledger, id: &str, name: &str| {
            ledger
                .init_project(ProjectInput {
                    project_id: Some(id.to_string()),
                    name: name.to_string(),
                    repository_root: ".".to_string(),
                    base_branch: "main".to_string(),
                    development_branch: format!("v2/{id}"),
                    summary: name.to_string(),
                    objective: name.to_string(),
                    scope: vec!["**".to_string()],
                    prohibited_scope: vec![],
                    constraints: vec![],
                    acceptance: vec!["ok".to_string()],
                })
                .unwrap()
        };
        let kit_proj = mk_proj(&mut ledger, "naver-kit", "네이버키트");
        let selfpost_proj = mk_proj(&mut ledger, "selfpost-py", "셀프배포");

        let pkt_oneshot = ledger
            .create_task(TaskInput {
                project_id: kit_proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "패킷 1회 로그인 점검".to_string(),
                description: format!(
                    "{ONESHOT_EXECUTION_HEADER}\n\n[대표님 원문]\n테스트 계정 1개 패킷 로그인 1회성으로 돌려봐"
                ),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        assert!(task_is_oneshot_execution(
            &pkt_oneshot.title,
            &pkt_oneshot.description
        ));
        assert_eq!(
            resolve_consult_executor_id(&ledger, &pkt_oneshot, &kit_proj, None, false),
            "armin"
        );

        let acct_oneshot = ledger
            .create_task(TaskInput {
                project_id: selfpost_proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "셀프배포 미확인 계정 3개 1회 로그인 테스트".to_string(),
                description: format!(
                    "{ONESHOT_EXECUTION_HEADER}\n\n[대표님 원문]\n미확인 계정 3개 정상 복귀 로그인 1회 실행해 봐"
                ),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        assert_eq!(
            resolve_consult_executor_id(&ledger, &acct_oneshot, &selfpost_proj, None, false),
            "connie"
        );

        // Plain consultation without ONESHOT_EXECUTION_HEADER stays on elvin.
        let plain_consult = ledger
            .create_task(TaskInput {
                project_id: selfpost_proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "계정 상태 분류 구조 질문".to_string(),
                description: "[기획·상담·체크리스트 전용 — 코드나 파일을 수정하지 말고, 대표님 눈높이의 쉬운 한국어로 질문 답변·체크리스트·단계별 실행 계획·위험 요소를 정리해 보고하세요]\n\n구조만 설명해 줘".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        assert!(!task_is_oneshot_execution(
            &plain_consult.title,
            &plain_consult.description
        ));
        assert_eq!(
            resolve_consult_executor_id(&ledger, &plain_consult, &selfpost_proj, None, false),
            "elvin"
        );
    }

    #[test]
    fn special_bypass_routes_haebisil_and_bulk_creation_to_porco_even_from_connie() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        ledger.ensure_council_leads_seeded().unwrap();
        ledger.ensure_final_roster_seeded().unwrap();
        ledger.ensure_reserve_roster_seeded().unwrap();

        let target = resolve_special_bypass_assignee_for_fields(
            &ledger,
            "adspower-global",
            "해비실 코드를 국비실 정본 기준으로 정렬",
            "가상번호도 해외는 가입되니까 참고하고 가입하자마자 대량 생성 확인까지 맞춰 줘",
            Some("connie"),
        )
        .expect("resolve special bypass");
        assert_eq!(target.as_deref(), Some("porco"));

        let bulk_space = resolve_special_bypass_assignee_for_fields(
            &ledger,
            "adspower-global",
            "신규 파이프라인 정비",
            "대량 생성 상태 확인 로직을 보강해 줘",
            Some("connie"),
        )
        .expect("resolve bulk creation with space");
        assert_eq!(bulk_space.as_deref(), Some("porco"));
    }
}
