//! Three-line plain-Korean receipt built strictly from core-held evidence (D-037).
//!
//! Never repeats the Worker's self-reported "done" text. Instead, every line is assembled from
//! records the core itself produced or verified:
//! - line 1 (what changed): independent review's checked `summary_ko` and git-recorded changed files
//! - line 2 (how it was verified): core verification gate results + independent review status (D-036)
//! - line 3 (remaining risk): D-031 weakening findings/ack/scan status, D-036 objections/truncation,
//!   failure or merge/revert status

use crate::core::{append_event, Ledger};
use crate::diff_guardrail::guardrail_kind_label_ko;
use crate::errors::{CoreError, CoreResult};
use crate::providers::redact_secrets_in_text;
use crate::review::{
    IndependentReviewRecord, REVIEW_FAIL, REVIEW_NEEDS_HUMAN, REVIEW_PASS, REVIEW_STARTED,
    REVIEW_UNAVAILABLE,
};
use crate::weakening::{
    KIND_ASSERTIONS_CHANGED, KIND_CHECK_CONFIG_CHANGED, KIND_CHECK_SUPPRESSION_ADDED,
    KIND_SCAN_INCOMPLETE, KIND_TEST_CASES_REMOVED, KIND_TEST_DATA_CHANGED, KIND_TEST_FILE_DELETED,
    KIND_TEST_FILE_RENAMED, KIND_TEST_SKIP_MARKER_ADDED, KIND_VERIFICATION_TARGET_CHANGED,
};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RunReceipt {
    pub run_id: String,
    pub project_id: String,
    pub task_id: String,
    pub run_state: String,
    pub line1_what: String,
    pub line2_verified: String,
    pub line3_risk: String,
    pub lines: [String; 3],
    pub text: String,
}

const RECEIPT_LINE_MAX_CHARS: usize = 240;

fn clean_single_line(raw: &str, max_chars: usize) -> String {
    let masked = redact_secrets_in_text(raw).unwrap_or_default();
    let flat = masked.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = flat.chars().count();
    if count <= max_chars {
        flat
    } else {
        let kept: String = flat.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{kept}…")
    }
}

fn weakening_kind_ko(kind: &str) -> &'static str {
    match kind {
        KIND_TEST_FILE_DELETED => "테스트 파일 삭제",
        KIND_TEST_CASES_REMOVED => "테스트 항목 삭제",
        KIND_TEST_FILE_RENAMED => "테스트 파일 이름·위치 변경",
        KIND_TEST_SKIP_MARKER_ADDED => "테스트 건너뛰기 추가",
        KIND_ASSERTIONS_CHANGED => "기대값·단언 변경",
        KIND_TEST_DATA_CHANGED => "테스트 자료 변경",
        KIND_CHECK_SUPPRESSION_ADDED => "검사 무시 표시 추가",
        KIND_CHECK_CONFIG_CHANGED => "검사 설정 변경",
        KIND_VERIFICATION_TARGET_CHANGED => "검증 대상 파일 변경",
        KIND_SCAN_INCOMPLETE => "일부 미판독",
        _ => "검사 변경",
    }
}

fn short_commit(sha: &str) -> &str {
    let s = sha.trim();
    &s[..s.len().min(7)]
}

fn format_files_brief(files: &[String]) -> String {
    if files.is_empty() {
        return String::new();
    }
    let shown: Vec<String> = files
        .iter()
        .take(3)
        .map(|f| clean_single_line(f, 60))
        .collect();
    if files.len() <= 3 {
        format!("바뀐 파일 {}개 ({})", files.len(), shown.join(", "))
    } else {
        format!(
            "바뀐 파일 {}개 ({} 외 {}개)",
            files.len(),
            shown.join(", "),
            files.len() - 3
        )
    }
}

fn run_no_changes_verification_checks(ledger: &Ledger, run_id: &str) -> Vec<(String, i64, bool)> {
    let Ok(events) = ledger.list_events(Some(run_id), 50) else {
        return Vec::new();
    };
    for ev in events.iter().rev() {
        if ev.event_type == "run_completed_no_changes" {
            let payload: Value = serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null);
            let checks = parse_verification_checks(&payload);
            if !checks.is_empty() {
                return checks;
            }
        }
    }
    Vec::new()
}

fn run_failure_reason_raw(ledger: &Ledger, run_id: &str) -> Option<String> {
    let events = ledger.list_events(Some(run_id), 50).ok()?;
    for ev in events.iter().rev() {
        if matches!(
            ev.event_type.as_str(),
            "run_failed" | "run_blocked" | "run_failed_or_blocked" | "run_recovered"
        ) {
            let payload: Value = serde_json::from_str(&ev.payload_json).unwrap_or(Value::Null);
            if let Some(reason) = payload
                .get("reason")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                return redact_secrets_in_text(reason);
            }
        }
    }
    None
}

fn run_failure_reason(ledger: &Ledger, run_id: &str) -> Option<String> {
    run_failure_reason_raw(ledger, run_id).map(|r| clean_single_line(&r, 160))
}

fn blocked_stop_label_ko(reason: Option<&str>) -> &'static str {
    let lower = reason.unwrap_or_default().to_ascii_lowercase();
    if lower.contains("timeout") || lower.contains("timed out") || lower.contains("시간 초과") {
        "시간 초과로 종료"
    } else if lower.contains("server restarted")
        || lower.contains("orphaned")
        || lower.contains("재시작")
    {
        "서버 재시작으로 중단"
    } else {
        "규칙 차단으로 종료"
    }
}

fn parse_verification_checks(payload: &Value) -> Vec<(String, i64, bool)> {
    let Some(arr) = payload.get("verification_checks").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let cmd = item.get("command").and_then(Value::as_str)?.to_string();
            let code = item.get("exit_code").and_then(Value::as_i64).unwrap_or(0);
            let passed = item
                .get("passed")
                .and_then(Value::as_bool)
                .unwrap_or(code == 0);
            Some((cmd, code, passed))
        })
        .collect()
}

fn independent_review_brief(latest: Option<&IndependentReviewRecord>) -> String {
    let Some(rev) = latest else {
        return "다른 AI 검수 없음".to_string();
    };
    let who = if rev.reviewer.trim().is_empty() {
        String::new()
    } else {
        format!("({})", rev.reviewer.trim())
    };
    let blocking = rev
        .findings
        .iter()
        .filter(|f| f.severity == "blocking")
        .count();
    match rev.status.as_str() {
        REVIEW_PASS => format!("다른 AI 검수 통과{who}"),
        REVIEW_FAIL => {
            if blocking > 0 {
                format!("다른 AI 검수 불합격{who} (막는 지적 {blocking}건)")
            } else {
                format!("다른 AI 검수 불합격{who}")
            }
        }
        REVIEW_NEEDS_HUMAN => format!("다른 AI 검수 사람 확인 필요{who}"),
        REVIEW_UNAVAILABLE => format!("다른 AI 검수 못 함{who}"),
        REVIEW_STARTED => format!("다른 AI 검수 미완료{who}"),
        other => format!("다른 AI 검수 {other}{who}"),
    }
}

impl Ledger {
    /// Returns the full secret-masked failure or block reason recorded for a run (bounded to 2000 chars).
    pub fn latest_run_failure_reason(&self, run_id: &str) -> Option<String> {
        let raw = run_failure_reason_raw(self, run_id)?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let max_chars = 2000usize;
        if trimmed.chars().count() <= max_chars {
            Some(trimmed.to_string())
        } else {
            let kept: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
            Some(format!("{kept}…"))
        }
    }

    /// Builds a 3-line plain-Korean receipt for a Run strictly from core-held evidence (D-037).
    pub fn build_run_receipt(&self, run_id: &str) -> CoreResult<RunReceipt> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        let task = self
            .get_task(&run.task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {}", run.task_id)))?;
        let artifacts = self.list_artifacts_for_run(run_id)?;
        let latest_art = artifacts.last();
        let payload: Value = latest_art
            .and_then(|a| serde_json::from_str::<Value>(&a.fixture_payload_json).ok())
            .unwrap_or(Value::Null);

        let changed_files: Vec<String> = payload
            .get("changed_files")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let mut checks = parse_verification_checks(&payload);
        if checks.is_empty() && run.state == "completed" {
            checks = run_no_changes_verification_checks(self, run_id);
        }
        let weakenings = self.check_weakening_status(run_id)?;
        let diff_guardrails = self.diff_guardrail_status(run_id)?;
        let post_review_policy = self.get_task_post_review_policy(&run.task_id)?;
        let ir_status = self.independent_review_status(run_id)?;
        let latest_ir = ir_status.latest.as_ref();
        let merge_item = self.get_merge_queue_by_run(run_id)?;

        let verification_status = payload
            .get("verification_status")
            .and_then(Value::as_str)
            .unwrap_or("");
        let no_tests_executed = verification_status == "no_tests_executed";
        // D-047: merging is automatic unless the work failed, so a Run whose gate ran zero tests
        // must say so where the CEO looks first (line 1 tag, first item of line 3).
        let zero_tests_flag =
            no_tests_executed && !matches!(run.state.as_str(), "failed" | "blocked");
        let merged_now = matches!(
            merge_item.as_ref().map(|m| m.status.as_str()),
            Some("merged")
        ) || (merge_item.is_none() && run.state == "merged");

        // ---- Line 1: What changed (core-checked independent review summary + git changed files) ----
        let status_prefix = match merge_item.as_ref().map(|m| m.status.as_str()) {
            Some("reverted") => "[되돌림 완료] ",
            Some("merged") if zero_tests_flag => "[합병 완료 · 테스트 없이] ",
            Some("merged") => "[합병 완료] ",
            Some("queued" | "approved_for_human_merge") if zero_tests_flag => {
                "[합병 대기 · 테스트 없이] "
            }
            Some("queued" | "approved_for_human_merge") => "[합병 대기] ",
            _ if run.state == "reverted" => "[되돌림 완료] ",
            _ if run.state == "merged" && zero_tests_flag => "[합병 완료 · 테스트 없이] ",
            _ if run.state == "merged" => "[합병 완료] ",
            _ if zero_tests_flag => "[테스트 없음] ",
            _ => "",
        };
        let ir_summary = latest_ir
            .map(|r| r.summary_ko.trim())
            .filter(|s| !s.is_empty())
            .map(|s| clean_single_line(s, 140));
        let failure_reason = if matches!(run.state.as_str(), "failed" | "blocked") {
            run_failure_reason(self, run_id)
        } else {
            None
        };
        let files_brief = format_files_brief(&changed_files);
        let what_body = match (ir_summary, files_brief.is_empty()) {
            (Some(summary), false) => format!("{summary} ({files_brief})"),
            (Some(summary), true) => summary,
            (None, false) => format!("{files_brief}를 수정했습니다."),
            (None, true) => match run.state.as_str() {
                "completed" => {
                    "코드 수정 없이 최신 상태 자동 검증을 통과했습니다 (이미 정상).".to_string()
                }
                "failed" => "바꾼 파일이 없습니다 (작업 실패로 종료).".to_string(),
                "blocked" => format!(
                    "바꾼 파일이 없습니다 ({}).",
                    blocked_stop_label_ko(failure_reason.as_deref())
                ),
                "queued" | "running" => {
                    "아직 제출된 변경 파일이 없습니다 (작업 진행 중).".to_string()
                }
                _ => "기록된 변경 파일이 없습니다.".to_string(),
            },
        };
        let line1_what = clean_single_line(
            &format!("① 무엇을 바꿨나: {status_prefix}{what_body}"),
            RECEIPT_LINE_MAX_CHARS,
        );

        // ---- Line 2: How it was verified (core verification commands + D-036 independent review) ----
        let verify_skipped = verification_status == "verification_skipped"
            || checks
                .iter()
                .any(|(cmd, _, _)| cmd == "verification_skipped_in_unit_fixture");
        let compile_only_passed = verification_status == "compile_only_passed";
        let verify_part = if verify_skipped {
            "검증 명령을 돌리지 않았습니다 (시험용 생략)".to_string()
        } else if !checks.is_empty() {
            let total = checks.len();
            let passed = checks.iter().filter(|(_, _, ok)| *ok).count();
            if passed == total {
                if no_tests_executed {
                    format!(
                        "검증 명령 {total}개 중 {passed}개 통과 (실행된 테스트 0개 — 테스트 통과 아님)"
                    )
                } else if compile_only_passed {
                    format!("검증 명령 {total}개 중 {passed}개 통과 (컴파일·구문 확인 전용)")
                } else {
                    format!("검증 명령 {total}개 중 {passed}개 통과")
                }
            } else if let Some((cmd, code, _)) = checks.iter().find(|(_, _, ok)| !*ok) {
                format!(
                    "검증 명령 {total}개 중 {passed}개 통과 (실패: {}, 종료 코드 {code})",
                    clean_single_line(cmd, 50)
                )
            } else {
                format!("검증 명령 {total}개 중 {passed}개 통과")
            }
        } else if let Some(art) = latest_art {
            if art.test_exit_code == 0 {
                "검증 명령 통과".to_string()
            } else {
                format!("검증 명령 실패 (종료 코드 {})", art.test_exit_code)
            }
        } else {
            "검증 단계에 도달하지 못했습니다".to_string()
        };
        let ir_part = independent_review_brief(latest_ir);
        let line2_verified = clean_single_line(
            &format!("② 어떻게 확인했나: {verify_part} · {ir_part}"),
            RECEIPT_LINE_MAX_CHARS,
        );

        // ---- Line 3: Remaining risks (weakenings, review objections, failures, revert state) ----
        let mut risks: Vec<String> = Vec::new();
        if let Some(mq) = merge_item.as_ref().filter(|m| m.status == "reverted") {
            let rev_sha = mq
                .revert_commit
                .as_deref()
                .map(short_commit)
                .unwrap_or("unknown");
            let who = mq.reverted_by.as_deref().unwrap_or("사람");
            risks.push(format!(
                "이미 되돌려진 작업입니다 (되돌림 커밋 {rev_sha}, {who})"
            ));
        }
        if zero_tests_flag {
            risks.push(if merged_now {
                "⚠ 테스트 없이 합쳐졌습니다 — 실행된 자동 테스트가 0개라 실제 동작은 확인되지 않았습니다".to_string()
            } else {
                "⚠ 실행된 자동 테스트가 0개입니다 — 검증·검수를 통과하면 테스트 없이 합쳐집니다".to_string()
            });
        }
        if !weakenings.findings.is_empty() {
            let mut kinds: Vec<&'static str> = weakenings
                .findings
                .iter()
                .map(|f| weakening_kind_ko(&f.kind))
                .collect();
            kinds.sort_unstable();
            kinds.dedup();
            let kinds_str = kinds.into_iter().take(2).collect::<Vec<_>>().join("·");
            if let Some(ack) = &weakenings.acknowledgement {
                risks.push(format!(
                    "기존 테스트·검사 약화 {}건({kinds_str})은 사람({})이 확인함",
                    weakenings.findings.len(),
                    clean_single_line(&ack.actor, 30)
                ));
            } else {
                risks.push(format!(
                    "기존 테스트·검사 약화 {}건({kinds_str}) — 사람 확인 필요",
                    weakenings.findings.len()
                ));
            }
        } else if !weakenings.scanned && latest_art.is_some() {
            risks.push("테스트 약화 자동 검사를 실행하지 않은 작업입니다".to_string());
        }
        if !diff_guardrails.findings.is_empty() {
            let mut kinds: Vec<&'static str> = diff_guardrails
                .findings
                .iter()
                .map(|f| guardrail_kind_label_ko(&f.kind))
                .collect();
            kinds.sort_unstable();
            kinds.dedup();
            let kinds_str = kinds.into_iter().take(2).collect::<Vec<_>>().join("·");
            if let Some(ack) = &diff_guardrails.acknowledgement {
                risks.push(format!(
                    "변경분 위험 흔적 {}건({kinds_str})은 사람({})이 확인함",
                    diff_guardrails.findings.len(),
                    clean_single_line(&ack.actor, 30)
                ));
            } else if diff_guardrails.auto_approval_blocked {
                risks.push(format!(
                    "변경분 위험 흔적 {}건({kinds_str}) — 자동 합병 보류, 대표님 확인 필요",
                    diff_guardrails.findings.len()
                ));
            } else {
                risks.push(format!(
                    "변경분 민감 영역 {}건({kinds_str}) 포함(검증·검수 통과 기준 자동 합병 허용)",
                    diff_guardrails.findings.len()
                ));
            }
        }
        if let Some(pol) = post_review_policy.as_ref().filter(|p| p.exclude_auto_merge) {
            let already_merged_or_reverted =
                matches!(
                    merge_item.as_ref().map(|m| m.status.as_str()),
                    Some("merged" | "reverted")
                ) || matches!(run.state.as_str(), "merged" | "reverted");
            if !already_merged_or_reverted && !matches!(run.state.as_str(), "failed" | "blocked") {
                let group_ko = match pol.risk_group.as_str() {
                    "payments" => "결제·과금",
                    "database" => "DB 스키마·삭제",
                    "deployment" => "운영 배포·교체",
                    "security" => "보안·인증",
                    _ => "아키텍처·구조 개편",
                };
                risks.push(format!(
                    "{group_ko} 과제 — 자동 합병 제외(대표님 직접 확인 후 합병)"
                ));
            }
        }

        if let Some(rev) = latest_ir {
            match rev.status.as_str() {
                REVIEW_FAIL => risks.push("다른 AI 검수 불합격 — 사람 판단 필요".to_string()),
                REVIEW_NEEDS_HUMAN => {
                    risks.push("다른 AI 검수가 사람 확인을 요청했습니다".to_string())
                }
                REVIEW_UNAVAILABLE => {
                    risks.push("다른 AI 검수를 완료하지 못해 사람이 확인해야 합니다".to_string())
                }
                REVIEW_STARTED => risks.push("다른 AI 검수가 아직 끝나지 않았습니다".to_string()),
                _ => {}
            }
            if rev.evidence_truncated {
                risks.push("변경분이 커서 일부가 검수에서 빠졌습니다".to_string());
            }
        } else if latest_art.is_some() && !matches!(run.state.as_str(), "failed" | "blocked") {
            risks.push("다른 AI 독립 검수가 없어 사람이 한 번 더 보는 편이 안전합니다".to_string());
        }

        if matches!(run.state.as_str(), "failed" | "blocked") {
            let (label, ended_phrase) = if run.state == "failed" {
                ("작업 실패", "작업 실패로 끝나 반영되지 않았습니다")
            } else {
                ("작업 차단", "작업 차단으로 끝나 반영되지 않았습니다")
            };
            if let Some(reason) = failure_reason {
                risks.push(format!("{label}: {reason}"));
            } else {
                risks.push(ended_phrase.to_string());
            }
        } else if verify_skipped {
            risks.push("실제 검증 없이 끝난 작업이라 병합할 수 없습니다".to_string());
        }

        let risk_body = if risks.is_empty() {
            "자동 검사와 다른 AI 검수에서 남은 위험이 발견되지 않았습니다 (실제 동작·화면 확인은 별도).".to_string()
        } else {
            risks.join(" / ")
        };
        let line3_risk =
            clean_single_line(&format!("③ 남은 위험: {risk_body}"), RECEIPT_LINE_MAX_CHARS);

        let lines = [
            line1_what.clone(),
            line2_verified.clone(),
            line3_risk.clone(),
        ];
        let text = lines.join("\n");
        Ok(RunReceipt {
            run_id: run.id,
            project_id: task.project_id,
            task_id: task.id,
            run_state: run.state,
            line1_what,
            line2_verified,
            line3_risk,
            lines,
            text,
        })
    }

    /// Builds the 3-line receipt and appends a `run_receipt_generated` audit event.
    pub fn record_run_receipt_event(
        &mut self,
        run_id: &str,
        actor: &str,
    ) -> CoreResult<RunReceipt> {
        let receipt = self.build_run_receipt(run_id)?;
        let tx = self.immediate_transaction()?;
        append_event(
            &tx,
            "run",
            &receipt.run_id,
            Some(&receipt.task_id),
            Some(&receipt.run_id),
            "run_receipt_generated",
            actor,
            json!({
                "project_id": receipt.project_id,
                "run_state": receipt.run_state,
                "lines": receipt.lines
            }),
        )?;
        tx.commit()?;
        Ok(receipt)
    }

    /// Receipt of the most recent finished Run in a project, for Telegram summaries.
    pub fn latest_finished_run_receipt_for_project(
        &self,
        project_id: &str,
    ) -> CoreResult<Option<RunReceipt>> {
        let runs = self.list_runs_for_project(project_id)?;
        let latest = runs
            .iter()
            .rev()
            .find(|r| !matches!(r.state.as_str(), "queued" | "running"));
        match latest {
            Some(run) => Ok(Some(self.build_run_receipt(&run.id)?)),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        ArtifactInput, EmployeeInput, FixtureMode, ProjectInput, ReviewInput, RunInput, TaskInput,
    };
    use crate::isolation::ProjectAssignmentInput;
    use crate::review::{IndependentReviewInput, ReviewFinding};
    use crate::weakening::WeakeningFinding;

    fn seed_run(ledger: &mut Ledger) -> (String, String, String) {
        ledger
            .init_project(ProjectInput {
                project_id: Some("p-rcpt".into()),
                name: "Receipt Shop".into(),
                repository_root: ".".into(),
                base_branch: "main".into(),
                development_branch: "dev".into(),
                summary: String::new(),
                objective: "Keep pricing right".into(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["tests pass".into()],
            })
            .unwrap();
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "jean".into(),
                display_name: "Jean".into(),
                default_provider: "claude-cli".into(),
                default_model_id: "claude-sonnet-4-6".into(),
                default_reasoning_effort: "medium".into(),
                capabilities: vec![],
                availability: "available".into(),
            })
            .unwrap();
        let task = ledger
            .create_task(TaskInput {
                project_id: "p-rcpt".into(),
                goal_version_id: None,
                origin: "pwa".into(),
                request_hash: None,
                title: "할인 계산 고치기".into(),
                description: String::new(),
                policy_state: "auto_allowed".into(),
            })
            .unwrap();
        ledger.run_council(&task.id, FixtureMode::Agree).unwrap();
        ledger
            .create_project_assignment(ProjectAssignmentInput {
                project_id: "p-rcpt".into(),
                task_id: None,
                employee_id: "jean".into(),
                reviewer: "elvin".into(),
                scope: vec![],
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .unwrap();
        let run = ledger
            .create_run(RunInput {
                task_id: task.id.clone(),
                employee_id: "jean".into(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .unwrap();
        ("p-rcpt".into(), task.id, run.id)
    }

    #[test]
    fn receipt_ignores_worker_claim_and_uses_core_evidence_only() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (pid, tid, rid) = seed_run(&mut ledger);
        let art = ledger
            .create_artifact(ArtifactInput {
                run_id: rid.clone(),
                fixture_payload: json!({
                    "summary": "WORKER_FAKE_CLAIM_100_PERCENT_DONE",
                    "changed_files": ["shop/pricing.py", "tests/test_pricing.py"],
                    "verification_checks": [
                        { "command": "pytest tests/test_pricing.py", "exit_code": 0, "passed": true },
                        { "command": "ruff check shop", "exit_code": 0, "passed": true }
                    ],
                    "preserved_commit": "abcdef1234567"
                }),
                test_command: "pytest && ruff".into(),
                test_exit_code: 0,
                test_output: "ok".into(),
            })
            .unwrap();
        ledger
            .record_check_weakenings(&pid, &tid, &rid, &[])
            .unwrap();
        ledger
            .create_review(ReviewInput {
                run_id: rid.clone(),
                artifact_id: art.id.clone(),
                verdict: "pass".into(),
                reviewer: "gate-c-verifier".into(),
                checked_artifact_hash: None,
            })
            .unwrap();
        ledger.enqueue_for_merge(&rid).unwrap();
        ledger
            .record_independent_review(IndependentReviewInput {
                run_id: rid.clone(),
                project_id: pid,
                task_id: tid,
                artifact_id: Some(art.id),
                checked_artifact_hash: Some(art.diff_hash),
                status: REVIEW_PASS.into(),
                reviewer: "elvin".into(),
                reviewer_provider: "gemini-cli".into(),
                reviewer_model: "gemini-4-neon".into(),
                summary_ko: "10개 이상 주문 할인 조건을 고치고 테스트를 더했습니다.".into(),
                ..IndependentReviewInput::default()
            })
            .unwrap();

        let r = ledger.build_run_receipt(&rid).unwrap();
        assert!(!r.text.contains("WORKER_FAKE_CLAIM"));
        assert!(r.line1_what.contains("10개 이상 주문 할인 조건"));
        assert!(r.line1_what.contains("2개"));
        assert!(r.line2_verified.contains("2개 중 2개 통과"));
        assert!(r.line2_verified.contains("다른 AI 검수 통과"));
        assert!(r.line3_risk.contains("남은 위험이 발견되지 않았습니다"));
        assert_eq!(r.lines.len(), 3);
        assert_eq!(r.text.lines().count(), 3);
    }

    #[test]
    fn receipt_reports_weakenings_and_failed_independent_review_as_risks() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (pid, tid, rid) = seed_run(&mut ledger);
        let art = ledger
            .create_artifact(ArtifactInput {
                run_id: rid.clone(),
                fixture_payload: json!({
                    "changed_files": ["tests/test_pricing.py"],
                    "verification_checks": [
                        { "command": "pytest", "exit_code": 0, "passed": true }
                    ]
                }),
                test_command: "pytest".into(),
                test_exit_code: 0,
                test_output: "ok".into(),
            })
            .unwrap();
        ledger
            .record_check_weakenings(
                &pid,
                &tid,
                &rid,
                &[WeakeningFinding {
                    kind: KIND_TEST_CASES_REMOVED.into(),
                    path: "tests/test_pricing.py".into(),
                    detail: "removed old case".into(),
                    evidence: vec!["test_zero".into()],
                }],
            )
            .unwrap();
        ledger
            .record_independent_review(IndependentReviewInput {
                run_id: rid.clone(),
                project_id: pid,
                task_id: tid,
                artifact_id: Some(art.id),
                status: REVIEW_FAIL.into(),
                reviewer: "elvin".into(),
                reviewer_provider: "gemini-cli".into(),
                reviewer_model: "gemini-4-neon".into(),
                summary_ko: "할인 경계 조건을 잘못 고쳤습니다.".into(),
                findings: vec![ReviewFinding {
                    severity: "blocking".into(),
                    path: "shop/pricing.py".into(),
                    quote: "qty > 100".into(),
                    problem_ko: "100개 이상이 아니라 초과로 바꿨습니다.".into(),
                    quote_verified: true,
                }],
                ..IndependentReviewInput::default()
            })
            .unwrap();

        let r = ledger.build_run_receipt(&rid).unwrap();
        assert!(r.line2_verified.contains("1개 중 1개 통과"));
        assert!(r.line2_verified.contains("불합격"));
        assert!(r.line2_verified.contains("막는 지적 1건"));
        assert!(r.line3_risk.contains("약화 1건"));
        assert!(r.line3_risk.contains("사람 확인 필요"));
        assert!(r.line3_risk.contains("다른 AI 검수 불합격"));

        // After person acknowledgement, line 3 reflects acknowledgement instead of unacked block.
        ledger
            .acknowledge_check_weakenings(&rid, "ceo", "새 표 테스트로 옮김")
            .unwrap();
        let after_ack = ledger.build_run_receipt(&rid).unwrap();
        assert!(after_ack.line3_risk.contains("사람(ceo)이 확인함"));
    }

    fn seed_zero_test_artifact(ledger: &mut Ledger, rid: &str) -> crate::core::ArtifactRecord {
        ledger
            .create_artifact(ArtifactInput {
                run_id: rid.to_string(),
                fixture_payload: json!({
                    "changed_files": ["shop/pricing.py"],
                    "verification_status": "no_tests_executed",
                    "verification_checks": [
                        { "command": "python -m unittest", "exit_code": 0, "passed": true }
                    ]
                }),
                test_command: "python -m unittest".into(),
                test_exit_code: 0,
                test_output: "Ran 0 tests".into(),
            })
            .unwrap()
    }

    #[test]
    fn receipt_puts_the_zero_test_warning_first_while_waiting_and_after_merge() {
        // Waiting to merge, with a weakening finding that would otherwise come first.
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (pid, tid, rid) = seed_run(&mut ledger);
        let art = seed_zero_test_artifact(&mut ledger, &rid);
        ledger
            .create_review(ReviewInput {
                run_id: rid.clone(),
                artifact_id: art.id,
                verdict: "pass".into(),
                reviewer: "gate-c-verifier".into(),
                checked_artifact_hash: None,
            })
            .unwrap();
        ledger
            .record_check_weakenings(
                &pid,
                &tid,
                &rid,
                &[WeakeningFinding {
                    kind: KIND_TEST_CASES_REMOVED.into(),
                    path: "tests/test_pricing.py".into(),
                    detail: "removed old case".into(),
                    evidence: vec!["test_old".into()],
                }],
            )
            .unwrap();
        ledger.enqueue_for_merge(&rid).unwrap();
        let waiting = ledger.build_run_receipt(&rid).unwrap();
        assert!(waiting
            .line1_what
            .starts_with("① 무엇을 바꿨나: [합병 대기 · 테스트 없이] "));
        assert!(waiting.line2_verified.contains("실행된 테스트 0개"));
        assert!(waiting
            .line3_risk
            .starts_with("③ 남은 위험: ⚠ 실행된 자동 테스트가 0개입니다 — 검증·검수를 통과하면 테스트 없이 합쳐집니다"));
        assert!(waiting.line3_risk.contains("약화 1건"));

        // Merged.
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (pid, tid, rid) = seed_run(&mut ledger);
        let art = seed_zero_test_artifact(&mut ledger, &rid);
        ledger
            .record_check_weakenings(&pid, &tid, &rid, &[])
            .unwrap();
        ledger
            .create_review(ReviewInput {
                run_id: rid.clone(),
                artifact_id: art.id.clone(),
                verdict: "pass".into(),
                reviewer: "gate-c-verifier".into(),
                checked_artifact_hash: None,
            })
            .unwrap();
        let queued = ledger.enqueue_for_merge(&rid).unwrap();
        ledger
            .record_independent_review(IndependentReviewInput {
                run_id: rid.clone(),
                project_id: pid,
                task_id: tid,
                artifact_id: Some(art.id),
                checked_artifact_hash: Some(art.diff_hash),
                status: REVIEW_PASS.into(),
                reviewer: "elvin".into(),
                reviewer_provider: "gemini-cli".into(),
                reviewer_model: "gemini-4-neon".into(),
                summary_ko: "할인 계산을 고쳤습니다.".into(),
                ..IndependentReviewInput::default()
            })
            .unwrap();
        ledger.approve_merge_queue_item(&queued.id, "ceo").unwrap();
        ledger
            .record_human_merge(&queued.id, "abcdef123456", "ceo")
            .unwrap();
        let merged = ledger.build_run_receipt(&rid).unwrap();
        assert!(merged
            .line1_what
            .starts_with("① 무엇을 바꿨나: [합병 완료 · 테스트 없이] "));
        assert!(merged
            .line3_risk
            .starts_with("③ 남은 위험: ⚠ 테스트 없이 합쳐졌습니다 — 실행된 자동 테스트가 0개라"));
        assert!(!merged
            .line3_risk
            .contains("남은 위험이 발견되지 않았습니다"));
    }

    #[test]
    fn receipt_handles_failed_run_without_artifact_and_masks_secrets() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (_pid, _tid, rid) = seed_run(&mut ledger);
        ledger
            .fail_or_block_run(
                &rid,
                "failed",
                "endpoint rejected API_KEY=sk-secret-9999999999",
            )
            .unwrap();

        let r = ledger.build_run_receipt(&rid).unwrap();
        assert!(r.line1_what.contains("바꾼 파일이 없습니다"));
        assert!(r.line2_verified.contains("검증"));
        assert!(!r.text.contains("sk-secret-9999999999"));
        assert!(r.line3_risk.contains("실패"));
        assert!(r.line3_risk.contains("endpoint rejected"));
    }

    #[test]
    fn receipt_distinguishes_timeout_and_fixes_korean_particle() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (_pid, _tid, rid) = seed_run(&mut ledger);
        ledger
            .fail_or_block_run(
                &rid,
                "blocked",
                "timeout after 900s: Oh My Pi CLI timed out",
            )
            .unwrap();
        let r = ledger.build_run_receipt(&rid).unwrap();
        assert!(r.line1_what.contains("시간 초과로 종료"));
        assert!(!r.line1_what.contains("규칙 차단"));
        assert!(r.line3_risk.contains("timeout after 900s"));
        assert!(!r.text.contains("작업 차단로"));

        let (_pid2, _tid2, rid2) = seed_run(&mut ledger);
        ledger.fail_or_block_run(&rid2, "blocked", "").unwrap();
        let r2 = ledger.build_run_receipt(&rid2).unwrap();
        assert!(r2.line3_risk.contains("작업 차단으로 끝나"));
        assert!(!r2.line3_risk.contains("작업 차단로"));
    }

    #[test]
    fn receipt_records_event_and_finds_latest_finished_for_project() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (pid, _tid, rid) = seed_run(&mut ledger);
        ledger
            .fail_or_block_run(&rid, "blocked", "out of scope")
            .unwrap();
        let saved = ledger.record_run_receipt_event(&rid, "v2-core").unwrap();
        assert_eq!(saved.run_id, rid);
        let events = ledger.list_events(Some(&rid), 20).unwrap();
        assert!(events
            .iter()
            .any(|e| e.event_type == "run_receipt_generated"));
        let latest = ledger
            .latest_finished_run_receipt_for_project(&pid)
            .unwrap()
            .expect("latest receipt");
        assert_eq!(latest.run_id, rid);
    }
}
