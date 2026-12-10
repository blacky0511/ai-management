//! Objective AI model feedback (Stage 1) and human-approved model replacement proposals (Stage 2).
//!
//! Safety boundaries:
//! - Deterministic, ledger-grounded scoring (0..=100) only — never asks an LLM to self-grade.
//! - Uses 3 additive append-only SQLite tables (`model_run_evaluations`, `model_change_proposals`,
//!   `model_change_decisions`) without altering existing tables or constraints.
//! - Analysis/proposal creation is strictly non-mutating on `employees` and `project_assignments`.
//! - Frozen council core trio (`elvin`, `levi`, `hange`) are excluded by default.
//! - Every approval/application, rejection, and rollback requires a verified human actor
//!   (`Ledger::is_person_actor`) and appends an audit `events` row in the same SQLite transaction.

use crate::core::{append_event, now_micros, EmployeeRecord, Ledger};
use crate::errors::{CoreError, CoreResult};
use crate::memory::detect_sensitive_secret;
use crate::providers::{normalize_provider_id, provider_catalog, redact_secrets_in_text};
use crate::routing::{
    clamp_effort_for_model, is_policy_refusal_text, is_quota_error, normalize_provider_family,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

pub const DEFAULT_MIN_MODEL_SAMPLES: usize = 5;
pub const REJECTED_PROPOSAL_RESUBMIT_DELTA: usize = 3;
const MICROS_PER_DAY: i64 = 86_400_i64 * 1_000_000_i64;
const COUNCIL_LEAD_IDS: [&str; 3] = ["elvin", "levi", "hange"];
const MAX_NOTE_CHARS: usize = 300;
const MAX_EVIDENCE_RUN_IDS: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunScoreInput {
    pub verified: bool,
    pub review_status: Option<String>,
    pub weakening_count: usize,
    pub reverted: bool,
    pub intervention_count: usize,
    pub policy_refusal: bool,
    pub quota_fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunScoreBreakdown {
    pub verification_points: i32,
    pub review_points: i32,
    pub stability_base_points: i32,
    pub weakening_penalty: i32,
    pub revert_penalty: i32,
    pub intervention_penalty: i32,
    pub policy_refusal_penalty: i32,
    pub quota_fallback_penalty: i32,
    pub raw_total: i32,
    pub final_score: i64,
}

/// Computes an objective 0..=100 score strictly from core-verified ledger evidence.
pub fn compute_run_score(input: &RunScoreInput) -> RunScoreBreakdown {
    let verification_points = if input.verified { 60 } else { 0 };
    let review_points = match input.review_status.as_deref().map(str::trim) {
        Some("pass") => 25,
        Some("needs_human") => 5,
        Some("fail") => -15,
        _ => {
            if input.verified {
                15
            } else {
                0
            }
        }
    };
    let stability_base_points = 15;
    let weakening_penalty = if input.weakening_count > 0 { -25 } else { 0 };
    let revert_penalty = if input.reverted { -35 } else { 0 };
    let intervention_penalty = -((input.intervention_count.saturating_mul(10)).min(30) as i32);
    let policy_refusal_penalty = if input.policy_refusal { -20 } else { 0 };
    let quota_fallback_penalty = if input.quota_fallback { -10 } else { 0 };

    let raw_total = verification_points
        + review_points
        + stability_base_points
        + weakening_penalty
        + revert_penalty
        + intervention_penalty
        + policy_refusal_penalty
        + quota_fallback_penalty;
    let final_score = i64::from(raw_total.clamp(0, 100));

    RunScoreBreakdown {
        verification_points,
        review_points,
        stability_base_points,
        weakening_penalty,
        revert_penalty,
        intervention_penalty,
        policy_refusal_penalty,
        quota_fallback_penalty,
        raw_total,
        final_score,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelRunEvaluationRecord {
    pub id: String,
    pub run_id: String,
    pub project_id: String,
    pub task_id: String,
    pub employee_id: String,
    pub task_kind: String,
    pub resolved_provider: String,
    pub resolved_model_id: String,
    pub resolved_reasoning_effort: String,
    pub outcome_state: String,
    pub score: i64,
    pub verified: bool,
    pub review_status: Option<String>,
    pub weakening_count: usize,
    pub reverted: bool,
    pub intervention_count: usize,
    pub policy_refusal: bool,
    pub quota_fallback: bool,
    pub breakdown_json: String,
    pub actor: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EmployeeModelPerformanceRow {
    pub employee_id: String,
    pub employee_display_name: String,
    pub resolved_provider: String,
    pub resolved_model_id: String,
    pub resolved_reasoning_effort: String,
    pub current_default_provider: String,
    pub current_default_model_id: String,
    pub current_default_reasoning_effort: String,
    pub is_current_default: bool,
    pub run_count: usize,
    pub avg_score: f64,
    pub verified_count: usize,
    pub verified_rate_pct: f64,
    pub review_checked_count: usize,
    pub review_pass_count: usize,
    pub review_fail_count: usize,
    pub review_pass_rate_pct: Option<f64>,
    pub review_fail_rate_pct: Option<f64>,
    pub weakening_runs: usize,
    pub weakening_rate_pct: f64,
    pub reverted_runs: usize,
    pub revert_rate_pct: f64,
    pub policy_refusal_count: usize,
    pub quota_fallback_count: usize,
    pub linked_interventions: usize,
    pub sample_sufficient: bool,
    pub grade_ko: String,
    pub evidence_run_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelPerformanceScorecard {
    pub project_id: Option<String>,
    pub employee_id: Option<String>,
    pub days: Option<u32>,
    pub min_sample_size: usize,
    pub generated_at: String,
    pub total_runs: usize,
    pub pending_proposals_count: usize,
    pub rows: Vec<EmployeeModelPerformanceRow>,
    pub summary_ko: String,
}

#[derive(Debug, Clone, Default)]
pub struct ModelProposalAnalysisOptions {
    pub project_id: Option<String>,
    pub employee_id: Option<String>,
    pub days: Option<u32>,
    pub min_samples: Option<usize>,
    pub include_council_leads: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelChangeProposalCandidate {
    pub employee_id: String,
    pub employee_display_name: String,
    pub project_id: Option<String>,
    pub scope_kind: String,
    pub current_provider: String,
    pub current_model_id: String,
    pub current_reasoning_effort: String,
    pub proposed_provider: String,
    pub proposed_model_id: String,
    pub proposed_reasoning_effort: String,
    pub trigger_reason_code: String,
    pub sample_count: usize,
    pub avg_score: f64,
    pub evidence_run_ids: Vec<String>,
    pub metrics_snapshot: Value,
    pub title_ko: String,
    pub rationale_ko: String,
    pub already_proposed_status: Option<String>,
    pub suppressed_reason_ko: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelProposalAnalysisReport {
    pub project_id: Option<String>,
    pub employee_id: Option<String>,
    pub days: Option<u32>,
    pub min_samples: usize,
    pub include_council_leads: bool,
    pub actionable_candidates: Vec<ModelChangeProposalCandidate>,
    pub skipped_or_suppressed: Vec<ModelChangeProposalCandidate>,
    pub summary_ko: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelChangeDecisionRecord {
    pub id: String,
    pub proposal_id: String,
    pub decision: String,
    pub actor: String,
    pub note: Option<String>,
    pub previous_provider: Option<String>,
    pub previous_model_id: Option<String>,
    pub previous_reasoning_effort: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelChangeProposalRecord {
    pub id: String,
    pub employee_id: String,
    pub employee_display_name: String,
    pub project_id: Option<String>,
    pub scope_kind: String,
    pub current_provider: String,
    pub current_model_id: String,
    pub current_reasoning_effort: String,
    pub proposed_provider: String,
    pub proposed_model_id: String,
    pub proposed_reasoning_effort: String,
    pub trigger_reason_code: String,
    pub sample_count: usize,
    pub avg_score: f64,
    pub evidence_run_ids: Vec<String>,
    pub metrics_snapshot: Value,
    pub title_ko: String,
    pub rationale_ko: String,
    pub status: String,
    pub latest_decision: Option<ModelChangeDecisionRecord>,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelProposalCreationReport {
    pub created: Vec<ModelChangeProposalRecord>,
    pub skipped_count: usize,
    pub summary_ko: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelChangeApplyReport {
    pub proposal: ModelChangeProposalRecord,
    pub decision: ModelChangeDecisionRecord,
    pub employee: EmployeeRecord,
    pub note_ko: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelChangeRollbackReport {
    pub proposal: ModelChangeProposalRecord,
    pub decision: ModelChangeDecisionRecord,
    pub employee: EmployeeRecord,
    pub note_ko: String,
}

struct EvaluatedRunEvidence {
    run_id: String,
    project_id: String,
    task_id: String,
    employee_id: String,
    task_kind: String,
    resolved_provider: String,
    resolved_model_id: String,
    resolved_reasoning_effort: String,
    outcome_state: String,
    score_input: RunScoreInput,
    breakdown: RunScoreBreakdown,
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn pct(part: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        round1((part as f64) * 100.0 / (total as f64))
    }
}

fn is_terminal_run_state(state: &str) -> bool {
    matches!(
        state,
        "ready_for_human_merge" | "approved" | "merged" | "completed" | "failed" | "blocked"
    )
}

fn is_verified_run_state(state: &str) -> bool {
    matches!(
        state,
        "ready_for_human_merge" | "approved" | "merged" | "completed"
    )
}

fn is_council_lead(employee_id: &str) -> bool {
    let low = employee_id.trim().to_ascii_lowercase();
    COUNCIL_LEAD_IDS.contains(&low.as_str())
}

fn sanitize_feedback_text(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if detect_sensitive_secret(trimmed).is_some() {
        return "[민감 정보 제외됨]".to_string();
    }
    let redacted = redact_secrets_in_text(trimmed).unwrap_or_default();
    redacted.chars().take(max_chars).collect()
}

fn provider_label_ko(provider_id: &str) -> &'static str {
    match normalize_provider_id(provider_id) {
        "openai-codex" => "코덱스",
        "claude-cli" => "클로드",
        "gemini-cli" => "제미나이",
        "inferhub" => "딥시크·키미",
        "omp-cli" => "OMP",
        _ => "기타 AI",
    }
}

fn effort_label_ko(effort: &str) -> &'static str {
    match effort.trim().to_ascii_lowercase().as_str() {
        "max" => "최대 깊게",
        "xhigh" => "아주 깊게",
        "high" => "깊게",
        "medium" | "standard" => "보통",
        "low" | "minimal" => "가볍게",
        _ => "보통",
    }
}

fn trigger_reason_label_ko(code: &str) -> &'static str {
    match code {
        "repeated_policy_refusal" => "정책 거절 반복",
        "high_weakening_or_revert" => "테스트 약화 또는 합병 되돌림 과다",
        "high_review_fail_rate" => "독립 검수 불합격 과다",
        "low_score_and_verification" => "평균 점수·검증 통과율 저하",
        "repeated_quota_fallback" => "한도 초과 우회 반복",
        _ => "성능 저하 감지",
    }
}

fn catalog_contains_model(provider_id: &str, model_id: &str) -> bool {
    let norm_p = normalize_provider_id(provider_id);
    if norm_p == "fixture" || norm_p == "unknown" {
        return false;
    }
    provider_catalog().into_iter().any(|entry| {
        normalize_provider_id(&entry.provider_id) == norm_p
            && entry
                .recommended_models
                .iter()
                .any(|m| m.eq_ignore_ascii_case(model_id.trim()))
    })
}

fn pick_validated_catalog_candidate(
    candidates: &[(&str, &str, &str)],
    current_provider: &str,
    current_model_id: &str,
    require_cross_family: bool,
) -> Option<(String, String, String)> {
    let cur_norm_p = normalize_provider_id(current_provider);
    let cur_fam = normalize_provider_family(current_provider);
    let cur_model_low = current_model_id.trim().to_ascii_lowercase();

    for (prov, model, raw_effort) in candidates {
        let norm_p = normalize_provider_id(prov);
        if norm_p == "fixture" || !catalog_contains_model(norm_p, model) {
            continue;
        }
        if norm_p == cur_norm_p && model.to_ascii_lowercase() == cur_model_low {
            continue;
        }
        if require_cross_family && normalize_provider_family(norm_p) == cur_fam {
            continue;
        }
        let effort = clamp_effort_for_model(norm_p, model, raw_effort);
        return Some((norm_p.to_string(), (*model).to_string(), effort));
    }
    None
}

fn pick_ledger_proven_cross_family_model(
    rows: &[EmployeeModelPerformanceRow],
    current_provider: &str,
    current_model_id: &str,
    min_samples: usize,
) -> Option<(String, String, String)> {
    let cur_fam = normalize_provider_family(current_provider);
    let cur_norm_p = normalize_provider_id(current_provider);
    let cur_model_low = current_model_id.trim().to_ascii_lowercase();

    let mut best: Option<&EmployeeModelPerformanceRow> = None;
    for row in rows {
        if row.run_count < min_samples || row.avg_score < 80.0 {
            continue;
        }
        let norm_p = normalize_provider_id(&row.resolved_provider);
        if norm_p == "fixture"
            || normalize_provider_family(norm_p) == cur_fam
            || (norm_p == cur_norm_p
                && row.resolved_model_id.trim().to_ascii_lowercase() == cur_model_low)
            || !catalog_contains_model(norm_p, &row.resolved_model_id)
        {
            continue;
        }
        let better = match best {
            None => true,
            Some(prev) => {
                row.avg_score > prev.avg_score
                    || ((row.avg_score - prev.avg_score).abs() < f64::EPSILON
                        && row.run_count > prev.run_count)
            }
        };
        if better {
            best = Some(row);
        }
    }
    best.map(|row| {
        let norm_p = normalize_provider_id(&row.resolved_provider);
        let effort = clamp_effort_for_model(
            norm_p,
            &row.resolved_model_id,
            &row.resolved_reasoning_effort,
        );
        (norm_p.to_string(), row.resolved_model_id.clone(), effort)
    })
}

fn recommend_replacement_model(
    trigger_code: &str,
    row: &EmployeeModelPerformanceRow,
    all_rows: &[EmployeeModelPerformanceRow],
    min_samples: usize,
) -> Option<(String, String, String)> {
    let cur_p = row.current_default_provider.as_str();
    let cur_m = row.current_default_model_id.as_str();
    let cur_eff = row.current_default_reasoning_effort.as_str();

    match trigger_code {
        "repeated_policy_refusal" => pick_validated_catalog_candidate(
            &[
                ("inferhub", "combo/ds1017", "max"),
                ("inferhub", "deepseek-v4.1-flash", "max"),
                ("gemini-cli", "gemini-4-neon", "high"),
            ],
            cur_p,
            cur_m,
            false,
        ),
        "high_weakening_or_revert" => pick_validated_catalog_candidate(
            &[
                ("claude-cli", "claude-opus-5-5", "high"),
                ("openai-codex", "gpt-6.2-sol", "high"),
                ("openai-codex", "gpt-6.2-astra", "high"),
                ("gemini-cli", "gemini-4-neon", "high"),
            ],
            cur_p,
            cur_m,
            true,
        ),
        "high_review_fail_rate" | "low_score_and_verification" => {
            if let Some(proven) =
                pick_ledger_proven_cross_family_model(all_rows, cur_p, cur_m, min_samples)
            {
                return Some(proven);
            }
            pick_validated_catalog_candidate(
                &[
                    ("claude-cli", "claude-opus-5-5", "high"),
                    ("openai-codex", "gpt-6.2-sol", "high"),
                    ("gemini-cli", "gemini-4-neon", "high"),
                    ("claude-cli", "claude-sonnet-5-5", "high"),
                    ("inferhub", "combo/ds1017", "max"),
                ],
                cur_p,
                cur_m,
                true,
            )
        }
        "repeated_quota_fallback" => {
            let pool_ladder: &[(&str, &str, &str)] = match normalize_provider_family(cur_p) {
                "openai-codex" => &[
                    ("claude-cli", "claude-sonnet-5-5", cur_eff),
                    ("gemini-cli", "gemini-4-neon", cur_eff),
                ],
                "claude-cli" => &[
                    ("openai-codex", "gpt-6.2-sol", cur_eff),
                    ("gemini-cli", "gemini-4-neon", cur_eff),
                ],
                "gemini-cli" => &[
                    ("openai-codex", "gpt-6.2-sol", cur_eff),
                    ("claude-cli", "claude-sonnet-5-5", cur_eff),
                ],
                _ => &[
                    ("gemini-cli", "gemini-4-neon", cur_eff),
                    ("openai-codex", "gpt-6.2-sol", cur_eff),
                    ("claude-cli", "claude-sonnet-5-5", cur_eff),
                ],
            };
            pick_validated_catalog_candidate(pool_ladder, cur_p, cur_m, true)
        }
        _ => None,
    }
}

fn evaluate_trigger_for_row(row: &EmployeeModelPerformanceRow) -> Option<&'static str> {
    let quota_fallback_rate = pct(row.quota_fallback_count, row.run_count);
    if row.policy_refusal_count >= 2 {
        Some("repeated_policy_refusal")
    } else if row.weakening_rate_pct >= 20.0 || row.revert_rate_pct >= 20.0 {
        Some("high_weakening_or_revert")
    } else if row.review_checked_count >= 3
        && row.review_fail_rate_pct.is_some_and(|rate| rate >= 40.0)
    {
        Some("high_review_fail_rate")
    } else if row.avg_score < 65.0 || row.verified_rate_pct < 60.0 {
        Some("low_score_and_verification")
    } else if row.quota_fallback_count >= 3 || quota_fallback_rate >= 40.0 {
        Some("repeated_quota_fallback")
    } else {
        None
    }
}

fn grade_for_row(row: &EmployeeModelPerformanceRow) -> &'static str {
    if !row.sample_sufficient {
        return "표본 부족";
    }
    if evaluate_trigger_for_row(row).is_some() {
        return "교체 검토";
    }
    if row.avg_score < 78.0 || row.verified_rate_pct < 80.0 {
        return "주의";
    }
    if row.avg_score >= 88.0 && row.verified_rate_pct >= 90.0 {
        return "우수";
    }
    "양호"
}

fn parse_string_vec_json(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

fn parse_value_json(raw: &str) -> Value {
    serde_json::from_str::<Value>(raw).unwrap_or_else(|_| json!({}))
}

impl Ledger {
    fn require_person_actor_for_model_change(&self, actor: &str) -> CoreResult<String> {
        let trimmed = actor.trim();
        if trimmed.is_empty() {
            return Err(CoreError::PolicyBlocked(
                "모델 교체 승인·거절·되돌리기에는 사람 이름(대표님)이 필요합니다.".to_string(),
            ));
        }
        if !self.is_person_actor(trimmed)? {
            return Err(CoreError::PolicyBlocked(format!(
                "AI·시스템·등록 대원('{trimmed}')은 모델 교체 제안을 승인·반영·거절·되돌리기할 수 없습니다. 대표님만 결정할 수 있습니다."
            )));
        }
        Ok(trimmed.to_string())
    }

    fn compute_run_evidence(&self, run_id: &str) -> CoreResult<EvaluatedRunEvidence> {
        struct RunEvidenceRow {
            id: String,
            project_id: String,
            task_id: String,
            employee_id: String,
            task_kind: String,
            resolved_provider: String,
            resolved_model_id: String,
            resolved_reasoning_effort: String,
            outcome_state: String,
            workspace_metadata_json: String,
        }
        let row = self
            .conn()
            .query_row(
                "SELECT r.id, t.project_id, r.task_id, r.employee_id, COALESCE(t.task_kind, 'standard'), \
                 r.resolved_provider, r.resolved_model_id, r.resolved_reasoning_effort, r.state, r.workspace_metadata_json \
                 FROM runs r \
                 JOIN tasks t ON t.id = r.task_id \
                 WHERE r.id = ?1",
                params![run_id],
                |row| {
                    Ok(RunEvidenceRow {
                        id: row.get(0)?,
                        project_id: row.get(1)?,
                        task_id: row.get(2)?,
                        employee_id: row.get(3)?,
                        task_kind: row.get(4)?,
                        resolved_provider: row.get(5)?,
                        resolved_model_id: row.get(6)?,
                        resolved_reasoning_effort: row.get(7)?,
                        outcome_state: row.get(8)?,
                        workspace_metadata_json: row.get(9)?,
                    })
                },
            )
            .optional()?;

        let Some(RunEvidenceRow {
            id,
            project_id,
            task_id,
            employee_id,
            task_kind,
            resolved_provider,
            resolved_model_id,
            resolved_reasoning_effort,
            outcome_state,
            workspace_metadata_json,
        }) = row
        else {
            return Err(CoreError::NotFound(format!("run {run_id}")));
        };

        let verified = is_verified_run_state(&outcome_state);

        let review_status: Option<String> = self
            .conn()
            .query_row(
                "SELECT status FROM run_independent_reviews \
                 WHERE run_id = ?1 AND status != 'started' \
                 ORDER BY created_at DESC LIMIT 1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;

        let weakening_count: usize = self
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM run_check_weakenings WHERE run_id = ?1",
                params![id],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;

        let reverted: bool = self
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM merge_reverts WHERE run_id = ?1",
                params![id],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0)
            > 0;

        let mut intervention_count: usize = 0;
        let mut policy_refusal = false;
        let mut quota_fallback = false;

        {
            let mut stmt = self
                .conn()
                .prepare("SELECT issue_key, reason FROM interventions WHERE run_id = ?1")?;
            let rows = stmt.query_map(params![id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for item in rows {
                let (issue_key, reason) = item?;
                intervention_count += 1;
                let key_low = issue_key.to_ascii_lowercase();
                if key_low.contains("policy_refusal")
                    || key_low.contains("refusal")
                    || is_policy_refusal_text(&reason)
                {
                    policy_refusal = true;
                }
                if key_low.contains("quota") || is_quota_error(&reason) {
                    quota_fallback = true;
                }
            }
        }

        // Inspect events linked to this run or its task (dispatched quota fallback / policy refusal).
        {
            let mut stmt = self.conn().prepare(
                "SELECT event_type, payload_json FROM events \
                 WHERE run_id = ?1 OR (task_id = ?2 AND event_type IN ('autopilot_dispatched', 'council_policy_refusal_diverted', 'autopilot_model_fallback', 'run_failed', 'run_blocked')) \
                 ORDER BY created_at DESC LIMIT 50",
            )?;
            let rows = stmt.query_map(params![id, task_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for item in rows {
                let (event_type, payload_json) = item?;
                if event_type == "council_policy_refusal_diverted" {
                    policy_refusal = true;
                }
                if let Ok(val) = serde_json::from_str::<Value>(&payload_json) {
                    if val
                        .get("quota_fallback_from")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty())
                    {
                        quota_fallback = true;
                    }
                    for field in ["reason", "failure_reason", "error", "message"] {
                        if let Some(txt) = val.get(field).and_then(Value::as_str) {
                            if is_policy_refusal_text(txt) {
                                policy_refusal = true;
                            }
                            if is_quota_error(txt) {
                                quota_fallback = true;
                            }
                        }
                    }
                }
            }
        }

        if let Ok(meta) = serde_json::from_str::<Value>(&workspace_metadata_json) {
            if meta
                .get("quota_fallback_from")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
            {
                quota_fallback = true;
            }
        }

        let score_input = RunScoreInput {
            verified,
            review_status,
            weakening_count,
            reverted,
            intervention_count,
            policy_refusal,
            quota_fallback,
        };
        let breakdown = compute_run_score(&score_input);

        Ok(EvaluatedRunEvidence {
            run_id: id,
            project_id,
            task_id,
            employee_id,
            task_kind,
            resolved_provider,
            resolved_model_id,
            resolved_reasoning_effort,
            outcome_state,
            score_input,
            breakdown,
        })
    }

    /// Appends an objective evaluation snapshot for a Run into `model_run_evaluations`.
    /// Idempotent: skips inserting a duplicate row when the latest snapshot for `run_id`
    /// already has the exact same `(outcome_state, score, review_status, reverted, intervention_count)`.
    pub fn record_run_model_evaluation(
        &mut self,
        run_id: &str,
        actor: &str,
    ) -> CoreResult<Option<ModelRunEvaluationRecord>> {
        let ev = self.compute_run_evidence(run_id)?;
        let clean_actor = if actor.trim().is_empty() {
            "v2-core"
        } else {
            actor.trim()
        };

        let existing_same: Option<(String, i64, Option<String>, i64, i64)> = self
            .conn()
            .query_row(
                "SELECT outcome_state, score, review_status, reverted, intervention_count \
                 FROM model_run_evaluations WHERE run_id = ?1 \
                 ORDER BY created_at DESC LIMIT 1",
                params![ev.run_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;

        if let Some((prev_state, prev_score, prev_review, prev_rev, prev_iv)) = existing_same {
            if prev_state == ev.outcome_state
                && prev_score == ev.breakdown.final_score
                && prev_review == ev.score_input.review_status
                && (prev_rev != 0) == ev.score_input.reverted
                && prev_iv == i64::try_from(ev.score_input.intervention_count).unwrap_or(i64::MAX)
            {
                return Ok(None);
            }
        }

        let eval_id = Uuid::new_v4().to_string();
        let created_at = now_micros().to_string();
        let breakdown_json = serde_json::to_string(&ev.breakdown)?;
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO model_run_evaluations ( \
                id, run_id, project_id, task_id, employee_id, task_kind, \
                resolved_provider, resolved_model_id, resolved_reasoning_effort, \
                outcome_state, score, verified, review_status, weakening_count, \
                reverted, intervention_count, policy_refusal, quota_fallback, \
                breakdown_json, actor, created_at \
            ) VALUES ( \
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, \
                ?15, ?16, ?17, ?18, ?19, ?20, ?21 \
            )",
            params![
                eval_id,
                ev.run_id,
                ev.project_id,
                ev.task_id,
                ev.employee_id,
                ev.task_kind,
                ev.resolved_provider,
                ev.resolved_model_id,
                ev.resolved_reasoning_effort,
                ev.outcome_state,
                ev.breakdown.final_score,
                i64::from(ev.score_input.verified),
                ev.score_input.review_status,
                i64::try_from(ev.score_input.weakening_count).unwrap_or(i64::MAX),
                i64::from(ev.score_input.reverted),
                i64::try_from(ev.score_input.intervention_count).unwrap_or(i64::MAX),
                i64::from(ev.score_input.policy_refusal),
                i64::from(ev.score_input.quota_fallback),
                breakdown_json,
                clean_actor,
                created_at
            ],
        )?;
        append_event(
            &tx,
            "model_run_evaluation",
            &eval_id,
            Some(&ev.task_id),
            Some(&ev.run_id),
            "model_run_evaluated",
            clean_actor,
            json!({
                "project_id": ev.project_id,
                "employee_id": ev.employee_id,
                "resolved_provider": ev.resolved_provider,
                "resolved_model_id": ev.resolved_model_id,
                "resolved_reasoning_effort": ev.resolved_reasoning_effort,
                "outcome_state": ev.outcome_state,
                "score": ev.breakdown.final_score,
                "verified": ev.score_input.verified,
                "review_status": ev.score_input.review_status,
                "weakening_count": ev.score_input.weakening_count,
                "reverted": ev.score_input.reverted,
                "intervention_count": ev.score_input.intervention_count,
                "policy_refusal": ev.score_input.policy_refusal,
                "quota_fallback": ev.score_input.quota_fallback,
            }),
        )?;
        tx.commit()?;

        Ok(Some(ModelRunEvaluationRecord {
            id: eval_id,
            run_id: ev.run_id,
            project_id: ev.project_id,
            task_id: ev.task_id,
            employee_id: ev.employee_id,
            task_kind: ev.task_kind,
            resolved_provider: ev.resolved_provider,
            resolved_model_id: ev.resolved_model_id,
            resolved_reasoning_effort: ev.resolved_reasoning_effort,
            outcome_state: ev.outcome_state,
            score: ev.breakdown.final_score,
            verified: ev.score_input.verified,
            review_status: ev.score_input.review_status,
            weakening_count: ev.score_input.weakening_count,
            reverted: ev.score_input.reverted,
            intervention_count: ev.score_input.intervention_count,
            policy_refusal: ev.score_input.policy_refusal,
            quota_fallback: ev.score_input.quota_fallback,
            breakdown_json,
            actor: clean_actor.to_string(),
            created_at,
        }))
    }

    /// Aggregates objective model performance across all completed/terminal runs (including
    /// historical runs that do not yet have a `model_run_evaluations` snapshot row).
    pub fn build_model_performance_scorecard(
        &self,
        project_id: Option<&str>,
        employee_id: Option<&str>,
        days: Option<u32>,
    ) -> CoreResult<ModelPerformanceScorecard> {
        let project_filter = project_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(pid) = project_filter.as_deref() {
            if self.get_project(pid)?.is_none() {
                return Err(CoreError::NotFound(format!("project {pid}")));
            }
        }
        let employee_filter = employee_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let cutoff_micros = days
            .filter(|d| *d > 0)
            .map(|d| now_micros().saturating_sub(i64::from(d).saturating_mul(MICROS_PER_DAY)));

        let mut employee_map: HashMap<String, EmployeeRecord> = HashMap::new();
        for emp in self.list_employees()? {
            employee_map.insert(emp.id.clone(), emp);
        }
        for emp in self.list_archived_employees()? {
            employee_map.entry(emp.id.clone()).or_insert(emp);
        }

        // Load terminal runs ordered newest-first so `evidence_run_ids` captures the latest runs.
        let mut run_ids: Vec<String> = Vec::new();
        {
            let mut stmt = self.conn().prepare(
                "SELECT r.id, t.project_id, r.employee_id, r.state, r.created_at \
                 FROM runs r \
                 JOIN tasks t ON t.id = r.task_id \
                 ORDER BY CAST(r.created_at AS INTEGER) DESC, r.id DESC",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?;
            for item in rows {
                let (rid, pid, eid, state, created_at) = item?;
                if !is_terminal_run_state(&state) {
                    continue;
                }
                if let Some(ref want_p) = project_filter {
                    if &pid != want_p {
                        continue;
                    }
                }
                if let Some(ref want_e) = employee_filter {
                    if !eid.eq_ignore_ascii_case(want_e) {
                        continue;
                    }
                }
                if let Some(cutoff) = cutoff_micros {
                    let ts = created_at.trim().parse::<i64>().unwrap_or(0);
                    if ts < cutoff {
                        continue;
                    }
                }
                run_ids.push(rid);
            }
        }

        #[derive(Default)]
        struct Acc {
            run_count: usize,
            score_sum: i64,
            verified_count: usize,
            review_checked_count: usize,
            review_pass_count: usize,
            review_fail_count: usize,
            weakening_runs: usize,
            reverted_runs: usize,
            policy_refusal_count: usize,
            quota_fallback_count: usize,
            linked_interventions: usize,
            evidence_run_ids: Vec<String>,
        }

        let mut buckets: BTreeMap<(String, String, String, String), Acc> = BTreeMap::new();
        let mut total_runs = 0usize;

        for rid in run_ids {
            let ev = self.compute_run_evidence(&rid)?;
            total_runs += 1;
            let key = (
                ev.employee_id.clone(),
                ev.resolved_provider.clone(),
                ev.resolved_model_id.clone(),
                ev.resolved_reasoning_effort.clone(),
            );
            let acc = buckets.entry(key).or_default();
            acc.run_count += 1;
            acc.score_sum += ev.breakdown.final_score;
            if ev.score_input.verified {
                acc.verified_count += 1;
            }
            match ev.score_input.review_status.as_deref() {
                Some("pass") => {
                    acc.review_checked_count += 1;
                    acc.review_pass_count += 1;
                }
                Some("fail") => {
                    acc.review_checked_count += 1;
                    acc.review_fail_count += 1;
                }
                Some("needs_human") => {
                    acc.review_checked_count += 1;
                }
                _ => {}
            }
            if ev.score_input.weakening_count > 0 {
                acc.weakening_runs += 1;
            }
            if ev.score_input.reverted {
                acc.reverted_runs += 1;
            }
            if ev.score_input.policy_refusal {
                acc.policy_refusal_count += 1;
            }
            if ev.score_input.quota_fallback {
                acc.quota_fallback_count += 1;
            }
            acc.linked_interventions += ev.score_input.intervention_count;
            if acc.evidence_run_ids.len() < MAX_EVIDENCE_RUN_IDS {
                acc.evidence_run_ids.push(ev.run_id);
            }
        }

        let mut rows: Vec<EmployeeModelPerformanceRow> = Vec::with_capacity(buckets.len());
        for ((emp_id, prov, model, effort), acc) in buckets {
            let emp = employee_map.get(&emp_id);
            let display_name = emp
                .map(|e| e.display_name.clone())
                .unwrap_or_else(|| emp_id.clone());
            let cur_p = emp
                .map(|e| e.default_provider.clone())
                .unwrap_or_else(|| prov.clone());
            let cur_m = emp
                .map(|e| e.default_model_id.clone())
                .unwrap_or_else(|| model.clone());
            let cur_e = emp
                .map(|e| e.default_reasoning_effort.clone())
                .unwrap_or_else(|| effort.clone());
            let is_current_default = normalize_provider_id(&cur_p) == normalize_provider_id(&prov)
                && cur_m.trim().eq_ignore_ascii_case(model.trim());

            let avg_score = round1(acc.score_sum as f64 / acc.run_count.max(1) as f64);
            let verified_rate_pct = pct(acc.verified_count, acc.run_count);
            let review_pass_rate_pct = (acc.review_checked_count > 0)
                .then(|| pct(acc.review_pass_count, acc.review_checked_count));
            let review_fail_rate_pct = (acc.review_checked_count > 0)
                .then(|| pct(acc.review_fail_count, acc.review_checked_count));
            let weakening_rate_pct = pct(acc.weakening_runs, acc.run_count);
            let revert_rate_pct = pct(acc.reverted_runs, acc.run_count);
            let sample_sufficient = acc.run_count >= DEFAULT_MIN_MODEL_SAMPLES;

            let mut row = EmployeeModelPerformanceRow {
                employee_id: emp_id,
                employee_display_name: display_name,
                resolved_provider: prov,
                resolved_model_id: model,
                resolved_reasoning_effort: effort,
                current_default_provider: cur_p,
                current_default_model_id: cur_m,
                current_default_reasoning_effort: cur_e,
                is_current_default,
                run_count: acc.run_count,
                avg_score,
                verified_count: acc.verified_count,
                verified_rate_pct,
                review_checked_count: acc.review_checked_count,
                review_pass_count: acc.review_pass_count,
                review_fail_count: acc.review_fail_count,
                review_pass_rate_pct,
                review_fail_rate_pct,
                weakening_runs: acc.weakening_runs,
                weakening_rate_pct,
                reverted_runs: acc.reverted_runs,
                revert_rate_pct,
                policy_refusal_count: acc.policy_refusal_count,
                quota_fallback_count: acc.quota_fallback_count,
                linked_interventions: acc.linked_interventions,
                sample_sufficient,
                grade_ko: String::new(),
                evidence_run_ids: acc.evidence_run_ids,
            };
            row.grade_ko = grade_for_row(&row).to_string();
            rows.push(row);
        }

        // Order: replacement candidates first, then lower average score, then more runs.
        rows.sort_by(|a, b| {
            let rank = |g: &str| match g {
                "교체 검토" => 0,
                "주의" => 1,
                "양호" => 2,
                "우수" => 3,
                _ => 4,
            };
            rank(&a.grade_ko)
                .cmp(&rank(&b.grade_ko))
                .then_with(|| {
                    a.avg_score
                        .partial_cmp(&b.avg_score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| b.run_count.cmp(&a.run_count))
                .then_with(|| a.employee_id.cmp(&b.employee_id))
        });

        let pending_proposals_count = self.count_pending_model_change_proposals()?;
        let review_needed = rows.iter().filter(|r| r.grade_ko == "교체 검토").count();
        let summary_ko = if total_runs == 0 {
            "집계할 완료 실행 기록이 아직 없습니다. 작업을 몇 건 실행하면 대원·모델별 성적이 자동으로 쌓입니다."
                .to_string()
        } else if review_needed > 0 {
            format!(
                "총 {total_runs}건의 실행 기록을 채점한 결과, 교체 검토가 필요한 대원·모델 조합 {review_needed}건이 감지되었습니다."
            )
        } else {
            format!(
                "총 {total_runs}건의 실행 기록을 채점했습니다. 현재 표본이 충분한 대원·모델 조합은 모두 안정적으로 동작하고 있습니다."
            )
        };

        Ok(ModelPerformanceScorecard {
            project_id: project_filter,
            employee_id: employee_filter,
            days,
            min_sample_size: DEFAULT_MIN_MODEL_SAMPLES,
            generated_at: now_micros().to_string(),
            total_runs,
            pending_proposals_count,
            rows,
            summary_ko,
        })
    }

    pub fn count_pending_model_change_proposals(&self) -> CoreResult<usize> {
        Ok(self
            .list_model_change_proposals(Some("pending"), None)?
            .len())
    }

    /// Read-only analysis of model replacement candidates. Never mutates `employees` or DB.
    pub fn analyze_model_change_proposals(
        &self,
        opts: &ModelProposalAnalysisOptions,
    ) -> CoreResult<ModelProposalAnalysisReport> {
        let min_samples = opts.min_samples.unwrap_or(DEFAULT_MIN_MODEL_SAMPLES).max(1);
        let scorecard = self.build_model_performance_scorecard(
            opts.project_id.as_deref(),
            opts.employee_id.as_deref(),
            opts.days,
        )?;
        let active_employees: HashSet<String> = self
            .list_employees()?
            .into_iter()
            .filter(|e| {
                e.availability != "unavailable"
                    && !crate::routines::is_legacy_ghost_employee_id(&e.id)
            })
            .map(|e| e.id)
            .collect();
        let existing_proposals = self.list_model_change_proposals(None, None)?;

        let mut actionable_candidates = Vec::new();
        let mut skipped_or_suppressed = Vec::new();

        for row in &scorecard.rows {
            if !active_employees.contains(&row.employee_id) {
                continue;
            }
            if !opts.include_council_leads && is_council_lead(&row.employee_id) {
                continue;
            }
            if !row.is_current_default {
                continue;
            }
            if row.run_count < min_samples {
                continue;
            }
            let Some(trigger_code) = evaluate_trigger_for_row(row) else {
                continue;
            };
            let Some((prop_prov, prop_model, prop_eff)) =
                recommend_replacement_model(trigger_code, row, &scorecard.rows, min_samples)
            else {
                continue;
            };

            let matching_existing: Vec<&ModelChangeProposalRecord> = existing_proposals
                .iter()
                .filter(|p| {
                    p.employee_id == row.employee_id
                        && normalize_provider_id(&p.current_provider)
                            == normalize_provider_id(&row.current_default_provider)
                        && p.current_model_id
                            .eq_ignore_ascii_case(&row.current_default_model_id)
                        && normalize_provider_id(&p.proposed_provider)
                            == normalize_provider_id(&prop_prov)
                        && p.proposed_model_id.eq_ignore_ascii_case(&prop_model)
                        && p.trigger_reason_code == trigger_code
                })
                .collect();

            let pending_match = matching_existing.iter().find(|p| p.status == "pending");
            let latest_rejected = matching_existing.iter().find(|p| p.status == "rejected");

            let (already_status, suppressed_reason) = if pending_match.is_some() {
                (
                    Some("pending".to_string()),
                    Some("이미 대표님 확인 대기 중인 동일한 교체 제안이 있습니다.".to_string()),
                )
            } else if let Some(rej) = latest_rejected {
                let needed = rej.sample_count + REJECTED_PROPOSAL_RESUBMIT_DELTA;
                if row.run_count < needed {
                    (
                        Some("rejected".to_string()),
                        Some(format!(
                            "직전 거절 이후 신규 표본이 부족해 재상신을 보류했습니다(현재 {}건 / 재상신 기준 {}건 이상).",
                            row.run_count, needed
                        )),
                    )
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            };

            let title_ko = format!(
                "{} 기본 모델 교체 제안 ({} → {})",
                row.employee_display_name,
                provider_label_ko(&row.current_default_provider),
                provider_label_ko(&prop_prov),
            );
            let rationale_ko = format!(
                "최근 실행 {}건 기준 평균 {:.1}점, 검증 통과율 {:.1}%로 '{}' 기준에 걸렸습니다. 현재 {}({})에서 {}({}, {})로 교체해 안정성을 높이는 방안을 제안합니다.",
                row.run_count,
                row.avg_score,
                row.verified_rate_pct,
                trigger_reason_label_ko(trigger_code),
                provider_label_ko(&row.current_default_provider),
                row.current_default_model_id,
                provider_label_ko(&prop_prov),
                prop_model,
                effort_label_ko(&prop_eff),
            );

            let candidate = ModelChangeProposalCandidate {
                employee_id: row.employee_id.clone(),
                employee_display_name: row.employee_display_name.clone(),
                project_id: opts.project_id.clone(),
                scope_kind: "employee_default".to_string(),
                current_provider: row.current_default_provider.clone(),
                current_model_id: row.current_default_model_id.clone(),
                current_reasoning_effort: row.current_default_reasoning_effort.clone(),
                proposed_provider: prop_prov,
                proposed_model_id: prop_model,
                proposed_reasoning_effort: prop_eff,
                trigger_reason_code: trigger_code.to_string(),
                sample_count: row.run_count,
                avg_score: row.avg_score,
                evidence_run_ids: row.evidence_run_ids.clone(),
                metrics_snapshot: json!({
                    "run_count": row.run_count,
                    "avg_score": row.avg_score,
                    "verified_rate_pct": row.verified_rate_pct,
                    "review_checked_count": row.review_checked_count,
                    "review_pass_rate_pct": row.review_pass_rate_pct,
                    "review_fail_rate_pct": row.review_fail_rate_pct,
                    "weakening_rate_pct": row.weakening_rate_pct,
                    "revert_rate_pct": row.revert_rate_pct,
                    "policy_refusal_count": row.policy_refusal_count,
                    "quota_fallback_count": row.quota_fallback_count,
                    "linked_interventions": row.linked_interventions,
                }),
                title_ko: sanitize_feedback_text(&title_ko, 180),
                rationale_ko: sanitize_feedback_text(&rationale_ko, 420),
                already_proposed_status: already_status,
                suppressed_reason_ko: suppressed_reason,
            };

            if candidate.suppressed_reason_ko.is_some() {
                skipped_or_suppressed.push(candidate);
            } else {
                actionable_candidates.push(candidate);
            }
        }

        let summary_ko = if actionable_candidates.is_empty() {
            format!(
                "최소 표본 {min_samples}건 기준으로 새로 상신할 모델 교체안이 없습니다(보류·중복 {}건).",
                skipped_or_suppressed.len()
            )
        } else {
            format!(
                "최소 표본 {min_samples}건 기준으로 신규 모델 교체 제안 {}건을 찾았습니다(보류·중복 {}건).",
                actionable_candidates.len(),
                skipped_or_suppressed.len()
            )
        };

        Ok(ModelProposalAnalysisReport {
            project_id: opts.project_id.clone(),
            employee_id: opts.employee_id.clone(),
            days: opts.days,
            min_samples,
            include_council_leads: opts.include_council_leads,
            actionable_candidates,
            skipped_or_suppressed,
            summary_ko,
        })
    }

    /// Saves newly detected model replacement proposals into `model_change_proposals`
    /// without touching `employees` or `project_assignments`.
    pub fn create_model_change_proposals_from_analysis(
        &mut self,
        opts: &ModelProposalAnalysisOptions,
        created_by: &str,
    ) -> CoreResult<ModelProposalCreationReport> {
        let analysis = self.analyze_model_change_proposals(opts)?;
        let creator = if created_by.trim().is_empty() {
            "v2-core"
        } else {
            created_by.trim()
        };
        let mut created_ids = Vec::new();

        if !analysis.actionable_candidates.is_empty() {
            let tx = self.immediate_transaction()?;
            for cand in &analysis.actionable_candidates {
                let proposal_id = Uuid::new_v4().to_string();
                let created_at = now_micros().to_string();
                let evidence_json = serde_json::to_string(&cand.evidence_run_ids)?;
                let snapshot_json = serde_json::to_string(&cand.metrics_snapshot)?;
                tx.execute(
                    "INSERT INTO model_change_proposals ( \
                        id, employee_id, project_id, scope_kind, \
                        current_provider, current_model_id, current_reasoning_effort, \
                        proposed_provider, proposed_model_id, proposed_reasoning_effort, \
                        trigger_reason_code, sample_count, avg_score, \
                        evidence_run_ids_json, metrics_snapshot_json, \
                        title_ko, rationale_ko, created_by, created_at \
                    ) VALUES ( \
                        ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, \
                        ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19 \
                    )",
                    params![
                        proposal_id,
                        cand.employee_id,
                        cand.project_id,
                        cand.scope_kind,
                        cand.current_provider,
                        cand.current_model_id,
                        cand.current_reasoning_effort,
                        cand.proposed_provider,
                        cand.proposed_model_id,
                        cand.proposed_reasoning_effort,
                        cand.trigger_reason_code,
                        i64::try_from(cand.sample_count).unwrap_or(i64::MAX),
                        cand.avg_score,
                        evidence_json,
                        snapshot_json,
                        cand.title_ko,
                        cand.rationale_ko,
                        creator,
                        created_at
                    ],
                )?;
                append_event(
                    &tx,
                    "model_change_proposal",
                    &proposal_id,
                    None,
                    None,
                    "model_change_proposal_created",
                    creator,
                    json!({
                        "employee_id": cand.employee_id,
                        "scope_kind": cand.scope_kind,
                        "current_provider": cand.current_provider,
                        "current_model_id": cand.current_model_id,
                        "proposed_provider": cand.proposed_provider,
                        "proposed_model_id": cand.proposed_model_id,
                        "proposed_reasoning_effort": cand.proposed_reasoning_effort,
                        "trigger_reason_code": cand.trigger_reason_code,
                        "sample_count": cand.sample_count,
                        "avg_score": cand.avg_score,
                    }),
                )?;
                created_ids.push(proposal_id);
            }
            tx.commit()?;
        }

        let mut created = Vec::with_capacity(created_ids.len());
        for pid in created_ids {
            if let Some(rec) = self.get_model_change_proposal(&pid)? {
                created.push(rec);
            }
        }
        let skipped_count = analysis.skipped_or_suppressed.len();
        let summary_ko = if created.is_empty() {
            format!("새로 상신할 모델 교체안이 없습니다(보류·중복 {skipped_count}건).")
        } else {
            format!(
                "모델 교체안 {}건을 상신했습니다(보류·중복 {skipped_count}건). 대표님 승인 전에는 대원 모델이 바뀌지 않습니다.",
                created.len()
            )
        };

        Ok(ModelProposalCreationReport {
            created,
            skipped_count,
            summary_ko,
        })
    }

    pub fn get_model_change_proposal(
        &self,
        proposal_id: &str,
    ) -> CoreResult<Option<ModelChangeProposalRecord>> {
        struct ProposalQueryRow {
            id: String,
            employee_id: String,
            employee_display_name: String,
            project_id: Option<String>,
            scope_kind: String,
            current_provider: String,
            current_model_id: String,
            current_reasoning_effort: String,
            proposed_provider: String,
            proposed_model_id: String,
            proposed_reasoning_effort: String,
            trigger_reason_code: String,
            sample_count: i64,
            avg_score: f64,
            evidence_run_ids_json: String,
            metrics_snapshot_json: String,
            title_ko: String,
            rationale_ko: String,
            created_by: String,
            created_at: String,
        }
        let row = self
            .conn()
            .query_row(
                "SELECT p.id, p.employee_id, COALESCE(e.display_name, p.employee_id), p.project_id, \
                 p.scope_kind, p.current_provider, p.current_model_id, p.current_reasoning_effort, \
                 p.proposed_provider, p.proposed_model_id, p.proposed_reasoning_effort, \
                 p.trigger_reason_code, p.sample_count, p.avg_score, p.evidence_run_ids_json, \
                 p.metrics_snapshot_json, p.title_ko, p.rationale_ko, p.created_by, p.created_at \
                 FROM model_change_proposals p \
                 LEFT JOIN employees e ON e.id = p.employee_id \
                 WHERE p.id = ?1",
                params![proposal_id],
                |r| {
                    Ok(ProposalQueryRow {
                        id: r.get(0)?,
                        employee_id: r.get(1)?,
                        employee_display_name: r.get(2)?,
                        project_id: r.get(3)?,
                        scope_kind: r.get(4)?,
                        current_provider: r.get(5)?,
                        current_model_id: r.get(6)?,
                        current_reasoning_effort: r.get(7)?,
                        proposed_provider: r.get(8)?,
                        proposed_model_id: r.get(9)?,
                        proposed_reasoning_effort: r.get(10)?,
                        trigger_reason_code: r.get(11)?,
                        sample_count: r.get(12)?,
                        avg_score: r.get(13)?,
                        evidence_run_ids_json: r.get(14)?,
                        metrics_snapshot_json: r.get(15)?,
                        title_ko: r.get(16)?,
                        rationale_ko: r.get(17)?,
                        created_by: r.get(18)?,
                        created_at: r.get(19)?,
                    })
                },
            )
            .optional()?;

        let Some(r) = row else {
            return Ok(None);
        };
        let latest_decision = self.latest_model_change_decision(&r.id)?;
        let status = latest_decision
            .as_ref()
            .map(|d| d.decision.clone())
            .unwrap_or_else(|| "pending".to_string());
        Ok(Some(ModelChangeProposalRecord {
            id: r.id,
            employee_id: r.employee_id,
            employee_display_name: r.employee_display_name,
            project_id: r.project_id,
            scope_kind: r.scope_kind,
            current_provider: r.current_provider,
            current_model_id: r.current_model_id,
            current_reasoning_effort: r.current_reasoning_effort,
            proposed_provider: r.proposed_provider,
            proposed_model_id: r.proposed_model_id,
            proposed_reasoning_effort: r.proposed_reasoning_effort,
            trigger_reason_code: r.trigger_reason_code,
            sample_count: r.sample_count.max(0) as usize,
            avg_score: r.avg_score,
            evidence_run_ids: parse_string_vec_json(&r.evidence_run_ids_json),
            metrics_snapshot: parse_value_json(&r.metrics_snapshot_json),
            title_ko: r.title_ko,
            rationale_ko: r.rationale_ko,
            status,
            latest_decision,
            created_by: r.created_by,
            created_at: r.created_at,
        }))
    }

    fn latest_model_change_decision(
        &self,
        proposal_id: &str,
    ) -> CoreResult<Option<ModelChangeDecisionRecord>> {
        let row = self
            .conn()
            .query_row(
                "SELECT id, proposal_id, decision, actor, note, \
                 previous_provider, previous_model_id, previous_reasoning_effort, created_at \
                 FROM model_change_decisions \
                 WHERE proposal_id = ?1 \
                 ORDER BY CAST(created_at AS INTEGER) DESC, rowid DESC LIMIT 1",
                params![proposal_id],
                |r| {
                    Ok(ModelChangeDecisionRecord {
                        id: r.get(0)?,
                        proposal_id: r.get(1)?,
                        decision: r.get(2)?,
                        actor: r.get(3)?,
                        note: r.get(4)?,
                        previous_provider: r.get(5)?,
                        previous_model_id: r.get(6)?,
                        previous_reasoning_effort: r.get(7)?,
                        created_at: r.get(8)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_model_change_proposals(
        &self,
        status_filter: Option<&str>,
        employee_id_filter: Option<&str>,
    ) -> CoreResult<Vec<ModelChangeProposalRecord>> {
        let want_status = status_filter
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        let want_emp = employee_id_filter
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());

        let mut ids = Vec::new();
        {
            let mut stmt = self.conn().prepare(
                "SELECT id, employee_id FROM model_change_proposals \
                 ORDER BY CAST(created_at AS INTEGER) DESC, rowid DESC",
            )?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for item in rows {
                let (id, emp_id) = item?;
                if let Some(ref emp) = want_emp {
                    if !emp_id.eq_ignore_ascii_case(emp) {
                        continue;
                    }
                }
                ids.push(id);
            }
        }

        let mut out = Vec::new();
        for id in ids {
            if let Some(rec) = self.get_model_change_proposal(&id)? {
                if let Some(ref st) = want_status {
                    if rec.status != *st {
                        continue;
                    }
                }
                out.push(rec);
            }
        }
        Ok(out)
    }

    /// 1-click human approval + immediate application of a model replacement proposal.
    /// Captures the employee's previous provider/model/effort so rollback is always lossless.
    pub fn approve_and_apply_model_change_proposal(
        &mut self,
        proposal_id: &str,
        actor: &str,
        note: Option<&str>,
    ) -> CoreResult<ModelChangeApplyReport> {
        let person = self.require_person_actor_for_model_change(actor)?;
        let proposal = self
            .get_model_change_proposal(proposal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("model_change_proposal {proposal_id}")))?;
        if matches!(proposal.status.as_str(), "applied" | "rejected") {
            return Err(CoreError::InvalidState(format!(
                "model change proposal {proposal_id} is already {}",
                proposal.status
            )));
        }
        if proposal.scope_kind != "employee_default" {
            return Err(CoreError::InvalidState(format!(
                "unsupported scope_kind `{}` for 1-click default apply",
                proposal.scope_kind
            )));
        }
        if !catalog_contains_model(&proposal.proposed_provider, &proposal.proposed_model_id) {
            return Err(CoreError::InvalidState(format!(
                "proposed model `{}/{}` is not in provider_catalog",
                proposal.proposed_provider, proposal.proposed_model_id
            )));
        }
        let current_emp = self
            .get_employee(&proposal.employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", proposal.employee_id)))?;

        let prev_provider = current_emp.default_provider.clone();
        let prev_model = current_emp.default_model_id.clone();
        let prev_effort = current_emp.default_reasoning_effort.clone();
        let clean_note = note
            .map(|n| sanitize_feedback_text(n, MAX_NOTE_CHARS))
            .filter(|n| !n.is_empty());

        let decision_id = Uuid::new_v4().to_string();
        let ts = now_micros().to_string();

        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE employees \
             SET default_provider = ?1, default_model_id = ?2, default_reasoning_effort = ?3 \
             WHERE id = ?4",
            params![
                proposal.proposed_provider,
                proposal.proposed_model_id,
                proposal.proposed_reasoning_effort,
                proposal.employee_id
            ],
        )?;
        append_event(
            &tx,
            "employee",
            &proposal.employee_id,
            None,
            None,
            "employee_defaults_updated",
            &person,
            json!({
                "display_name": current_emp.display_name,
                "default_provider": proposal.proposed_provider,
                "default_model_id": proposal.proposed_model_id,
                "default_reasoning_effort": proposal.proposed_reasoning_effort,
                "availability": current_emp.availability,
                "via_model_change_proposal_id": proposal.id,
            }),
        )?;
        tx.execute(
            "INSERT INTO model_change_decisions ( \
                id, proposal_id, decision, actor, note, \
                previous_provider, previous_model_id, previous_reasoning_effort, created_at \
            ) VALUES (?1, ?2, 'applied', ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                decision_id,
                proposal.id,
                person,
                clean_note,
                prev_provider,
                prev_model,
                prev_effort,
                ts
            ],
        )?;
        append_event(
            &tx,
            "model_change_proposal",
            &proposal.id,
            None,
            None,
            "model_change_proposal_applied",
            &person,
            json!({
                "decision_id": decision_id,
                "employee_id": proposal.employee_id,
                "previous_provider": prev_provider,
                "previous_model_id": prev_model,
                "previous_reasoning_effort": prev_effort,
                "proposed_provider": proposal.proposed_provider,
                "proposed_model_id": proposal.proposed_model_id,
                "proposed_reasoning_effort": proposal.proposed_reasoning_effort,
                "note": clean_note,
            }),
        )?;
        tx.commit()?;

        let updated_proposal = self
            .get_model_change_proposal(proposal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("model_change_proposal {proposal_id}")))?;
        let updated_emp = self
            .get_employee(&proposal.employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", proposal.employee_id)))?;
        let decision = updated_proposal
            .latest_decision
            .clone()
            .ok_or_else(|| CoreError::InvalidState("applied decision missing".to_string()))?;
        let note_ko = format!(
            "{}의 기본 모델을 {}({})에서 {}({}, {})로 교체했습니다.",
            updated_emp.display_name,
            provider_label_ko(&prev_provider),
            prev_model,
            provider_label_ko(&updated_emp.default_provider),
            updated_emp.default_model_id,
            effort_label_ko(&updated_emp.default_reasoning_effort),
        );

        Ok(ModelChangeApplyReport {
            proposal: updated_proposal,
            decision,
            employee: updated_emp,
            note_ko,
        })
    }

    /// Human-only rejection of a pending model replacement proposal.
    pub fn reject_model_change_proposal(
        &mut self,
        proposal_id: &str,
        actor: &str,
        note: Option<&str>,
    ) -> CoreResult<ModelChangeProposalRecord> {
        let person = self.require_person_actor_for_model_change(actor)?;
        let proposal = self
            .get_model_change_proposal(proposal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("model_change_proposal {proposal_id}")))?;
        if matches!(proposal.status.as_str(), "applied" | "rejected") {
            return Err(CoreError::InvalidState(format!(
                "model change proposal {proposal_id} is already {}",
                proposal.status
            )));
        }
        let clean_note = note
            .map(|n| sanitize_feedback_text(n, MAX_NOTE_CHARS))
            .filter(|n| !n.is_empty());
        let decision_id = Uuid::new_v4().to_string();
        let ts = now_micros().to_string();

        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO model_change_decisions ( \
                id, proposal_id, decision, actor, note, \
                previous_provider, previous_model_id, previous_reasoning_effort, created_at \
            ) VALUES (?1, ?2, 'rejected', ?3, ?4, NULL, NULL, NULL, ?5)",
            params![decision_id, proposal.id, person, clean_note, ts],
        )?;
        append_event(
            &tx,
            "model_change_proposal",
            &proposal.id,
            None,
            None,
            "model_change_proposal_rejected",
            &person,
            json!({
                "decision_id": decision_id,
                "employee_id": proposal.employee_id,
                "note": clean_note,
            }),
        )?;
        tx.commit()?;

        self.get_model_change_proposal(proposal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("model_change_proposal {proposal_id}")))
    }

    /// Human-only rollback of an applied model replacement proposal back to its recorded `previous_*` model.
    pub fn rollback_model_change_proposal(
        &mut self,
        proposal_id: &str,
        actor: &str,
        note: Option<&str>,
    ) -> CoreResult<ModelChangeRollbackReport> {
        let person = self.require_person_actor_for_model_change(actor)?;
        let proposal = self
            .get_model_change_proposal(proposal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("model_change_proposal {proposal_id}")))?;
        if proposal.status != "applied" {
            return Err(CoreError::InvalidState(format!(
                "only an applied proposal can be rolled back (current status: {})",
                proposal.status
            )));
        }
        let applied_dec = proposal.latest_decision.as_ref().ok_or_else(|| {
            CoreError::InvalidState("applied decision snapshot missing".to_string())
        })?;
        let (Some(restore_prov), Some(restore_model), Some(restore_eff)) = (
            applied_dec.previous_provider.as_deref(),
            applied_dec.previous_model_id.as_deref(),
            applied_dec.previous_reasoning_effort.as_deref(),
        ) else {
            return Err(CoreError::InvalidState(
                "previous model snapshot is missing; cannot roll back".to_string(),
            ));
        };
        let current_emp = self
            .get_employee(&proposal.employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", proposal.employee_id)))?;
        let before_rollback_prov = current_emp.default_provider.clone();
        let before_rollback_model = current_emp.default_model_id.clone();
        let before_rollback_eff = current_emp.default_reasoning_effort.clone();
        let clean_note = note
            .map(|n| sanitize_feedback_text(n, MAX_NOTE_CHARS))
            .filter(|n| !n.is_empty());

        let decision_id = Uuid::new_v4().to_string();
        let ts = now_micros().to_string();

        let tx = self.immediate_transaction()?;
        if proposal.scope_kind == "employee_default" {
            tx.execute(
                "UPDATE employees \
                 SET default_provider = ?1, default_model_id = ?2, default_reasoning_effort = ?3 \
                 WHERE id = ?4",
                params![
                    restore_prov,
                    restore_model,
                    restore_eff,
                    proposal.employee_id
                ],
            )?;
            append_event(
                &tx,
                "employee",
                &proposal.employee_id,
                None,
                None,
                "employee_defaults_updated",
                &person,
                json!({
                    "display_name": current_emp.display_name,
                    "default_provider": restore_prov,
                    "default_model_id": restore_model,
                    "default_reasoning_effort": restore_eff,
                    "availability": current_emp.availability,
                    "rolled_back_model_change_proposal_id": proposal.id,
                }),
            )?;
        }
        tx.execute(
            "INSERT INTO model_change_decisions ( \
                id, proposal_id, decision, actor, note, \
                previous_provider, previous_model_id, previous_reasoning_effort, created_at \
            ) VALUES (?1, ?2, 'rolled_back', ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                decision_id,
                proposal.id,
                person,
                clean_note,
                before_rollback_prov,
                before_rollback_model,
                before_rollback_eff,
                ts
            ],
        )?;
        append_event(
            &tx,
            "model_change_proposal",
            &proposal.id,
            None,
            None,
            "model_change_proposal_rolled_back",
            &person,
            json!({
                "decision_id": decision_id,
                "employee_id": proposal.employee_id,
                "restored_provider": restore_prov,
                "restored_model_id": restore_model,
                "restored_reasoning_effort": restore_eff,
                "note": clean_note,
            }),
        )?;
        tx.commit()?;

        let updated_proposal = self
            .get_model_change_proposal(proposal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("model_change_proposal {proposal_id}")))?;
        let updated_emp = self
            .get_employee(&proposal.employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", proposal.employee_id)))?;
        let decision = updated_proposal
            .latest_decision
            .clone()
            .ok_or_else(|| CoreError::InvalidState("rolled_back decision missing".to_string()))?;
        let note_ko = format!(
            "{}의 기본 모델을 이전 설정 {}({}, {})로 되돌렸습니다.",
            updated_emp.display_name,
            provider_label_ko(&updated_emp.default_provider),
            updated_emp.default_model_id,
            effort_label_ko(&updated_emp.default_reasoning_effort),
        );

        Ok(ModelChangeRollbackReport {
            proposal: updated_proposal,
            decision,
            employee: updated_emp,
            note_ko,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EmployeeInput, ProjectInput, TaskInput};

    fn seed_test_ledger() -> (Ledger, String) {
        let mut ledger = Ledger::open_in_memory().expect("in-memory ledger");
        ledger.ensure_council_leads_seeded().expect("seed leads");
        ledger.ensure_final_roster_seeded().expect("seed 23");
        ledger.ensure_reserve_roster_seeded().expect("seed 5");
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("proj-mf".to_string()),
                name: "Model Feedback Test".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "Test project".to_string(),
                objective: "Test model feedback".to_string(),
                scope: vec!["v2/**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("init project");
        (ledger, project.id)
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_terminal_run(
        ledger: &mut Ledger,
        project_id: &str,
        employee_id: &str,
        provider: &str,
        model: &str,
        effort: &str,
        state: &str,
        review_status: Option<&str>,
        policy_refusal: bool,
    ) -> (String, String) {
        let task = ledger
            .create_task(TaskInput {
                project_id: project_id.to_string(),
                goal_version_id: None,
                origin: "test".to_string(),
                request_hash: None,
                title: format!("Task for {employee_id}"),
                description: "Synthetic feedback test task".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        let goal = ledger.get_active_goal(project_id).expect("goal");
        let run_id = Uuid::new_v4().to_string();
        let ts = now_micros().to_string();
        let tx = ledger.immediate_transaction().expect("tx");
        tx.execute(
            "INSERT INTO runs ( \
                id, task_id, goal_version_id, employee_id, parent_run_id, state, policy_state, \
                resolved_provider, resolved_model_id, resolved_reasoning_effort, \
                workspace_metadata_json, created_at, updated_at \
            ) VALUES (?1, ?2, ?3, ?4, NULL, ?5, 'auto_allowed', ?6, ?7, ?8, '{}', ?9, ?9)",
            params![
                run_id,
                task.id,
                goal.id,
                employee_id,
                state,
                provider,
                model,
                effort,
                ts
            ],
        )
        .expect("insert run");
        if let Some(rs) = review_status {
            let rev_id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO run_independent_reviews ( \
                    id, run_id, project_id, task_id, artifact_id, checked_artifact_hash, status, \
                    reviewer, reviewer_provider, reviewer_model, author_provider, author_model, \
                    summary_ko, findings_json, notes_json, evidence_hash, evidence_bytes, \
                    evidence_truncated, latency_ms, created_at \
                ) VALUES ( \
                    ?1, ?2, ?3, ?4, NULL, NULL, ?5, 'elvin', 'gemini-cli', 'gemini-4-neon', \
                    ?6, ?7, '검수 요약', '[]', '[]', 'hash', 10, 0, 50, ?8 \
                )",
                params![rev_id, run_id, project_id, task.id, rs, provider, model, ts],
            )
            .expect("insert review");
        }
        if policy_refusal {
            let iv_id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO interventions (id, project_id, task_id, run_id, kind, issue_key, reason, actor, created_at) \
                 VALUES (?1, ?2, ?3, ?4, 'defect', 'worker.policy_refusal', 'I cannot assist with that due to safety policies.', 'v2-core', ?5)",
                params![iv_id, project_id, task.id, run_id, ts],
            )
            .expect("insert refusal intervention");
        }
        tx.commit().expect("commit");
        (task.id, run_id)
    }

    #[test]
    fn compute_run_score_enforces_exact_deterministic_boundaries() {
        // Verified + independent review pass + clean stability -> 100
        let perfect = compute_run_score(&RunScoreInput {
            verified: true,
            review_status: Some("pass".to_string()),
            weakening_count: 0,
            reverted: false,
            intervention_count: 0,
            policy_refusal: false,
            quota_fallback: false,
        });
        assert_eq!(perfect.final_score, 100);

        // Verified + no review + clean -> 60 + 15 + 15 = 90
        let no_review = compute_run_score(&RunScoreInput {
            verified: true,
            review_status: None,
            weakening_count: 0,
            reverted: false,
            intervention_count: 0,
            policy_refusal: false,
            quota_fallback: false,
        });
        assert_eq!(no_review.final_score, 90);

        // Verified + pass + weakening (-25) + revert (-35) + 2 interventions (-20) + refusal (-20) + quota (-10) -> clamped 0
        let severe = compute_run_score(&RunScoreInput {
            verified: true,
            review_status: Some("pass".to_string()),
            weakening_count: 2,
            reverted: true,
            intervention_count: 2,
            policy_refusal: true,
            quota_fallback: true,
        });
        assert_eq!(severe.raw_total, -10);
        assert_eq!(severe.final_score, 0);

        // Verified + fail (-15) + 1 intervention (-10) + quota (-10) -> 60 - 15 + 15 - 10 - 10 = 40
        let review_fail = compute_run_score(&RunScoreInput {
            verified: true,
            review_status: Some("fail".to_string()),
            weakening_count: 0,
            reverted: false,
            intervention_count: 1,
            policy_refusal: false,
            quota_fallback: true,
        });
        assert_eq!(review_fail.final_score, 40);
    }

    #[test]
    fn append_only_triggers_block_update_delete_and_replace_on_all_three_tables() {
        let (mut ledger, proj_id) = seed_test_ledger();
        let emp = ledger.get_employee("sasha").unwrap().unwrap();
        let mut last_run = String::new();
        for _ in 0..5 {
            let (_, rid) = insert_terminal_run(
                &mut ledger,
                &proj_id,
                &emp.id,
                &emp.default_provider,
                &emp.default_model_id,
                &emp.default_reasoning_effort,
                "failed",
                None,
                false,
            );
            last_run = rid;
        }
        let eval = ledger
            .record_run_model_evaluation(&last_run, "v2-core")
            .expect("eval")
            .expect("inserted");
        // Duplicate snapshot is idempotently skipped.
        assert!(ledger
            .record_run_model_evaluation(&last_run, "v2-core")
            .expect("idempotent")
            .is_none());

        // 1) model_run_evaluations append-only checks
        assert!(ledger
            .conn()
            .execute(
                "UPDATE model_run_evaluations SET score = 99 WHERE id = ?1",
                params![eval.id]
            )
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "DELETE FROM model_run_evaluations WHERE id = ?1",
                params![eval.id]
            )
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "INSERT OR REPLACE INTO model_run_evaluations (id, run_id, project_id, task_id, employee_id, task_kind, resolved_provider, resolved_model_id, resolved_reasoning_effort, outcome_state, score, verified, review_status, weakening_count, reverted, intervention_count, policy_refusal, quota_fallback, breakdown_json, actor, created_at) \
                 SELECT id, run_id, project_id, task_id, employee_id, task_kind, resolved_provider, resolved_model_id, resolved_reasoning_effort, outcome_state, 100, verified, review_status, weakening_count, reverted, intervention_count, policy_refusal, quota_fallback, breakdown_json, actor, created_at FROM model_run_evaluations WHERE id = ?1",
                params![eval.id]
            )
            .is_err());

        // 2) model_change_proposals append-only checks
        let created = ledger
            .create_model_change_proposals_from_analysis(
                &ModelProposalAnalysisOptions::default(),
                "v2-core",
            )
            .expect("create proposals");
        assert_eq!(created.created.len(), 1);
        let prop_id = created.created[0].id.clone();

        assert!(ledger
            .conn()
            .execute(
                "UPDATE model_change_proposals SET title_ko = 'tampered' WHERE id = ?1",
                params![prop_id]
            )
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "DELETE FROM model_change_proposals WHERE id = ?1",
                params![prop_id]
            )
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "INSERT OR REPLACE INTO model_change_proposals SELECT * FROM model_change_proposals WHERE id = ?1",
                params![prop_id]
            )
            .is_err());

        // 3) model_change_decisions append-only checks
        let applied = ledger
            .approve_and_apply_model_change_proposal(&prop_id, "ceo", Some("승인"))
            .expect("apply");
        let dec_id = applied.decision.id.clone();
        assert!(ledger
            .conn()
            .execute(
                "UPDATE model_change_decisions SET decision = 'rejected' WHERE id = ?1",
                params![dec_id]
            )
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "DELETE FROM model_change_decisions WHERE id = ?1",
                params![dec_id]
            )
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "INSERT OR REPLACE INTO model_change_decisions SELECT * FROM model_change_decisions WHERE id = ?1",
                params![dec_id]
            )
            .is_err());
    }

    #[test]
    fn min_sample_guard_and_council_leads_exclusion_and_human_only_lifecycle_work_end_to_end() {
        let (mut ledger, proj_id) = seed_test_ledger();

        // 1) Under 5 samples (< DEFAULT_MIN_MODEL_SAMPLES) -> no proposal generated.
        let jean = ledger.get_employee("jean").unwrap().unwrap();
        for _ in 0..4 {
            insert_terminal_run(
                &mut ledger,
                &proj_id,
                &jean.id,
                &jean.default_provider,
                &jean.default_model_id,
                &jean.default_reasoning_effort,
                "failed",
                None,
                false,
            );
        }
        // 2) Council leads (elvin/levi/hange) with 5 failed runs -> excluded by default.
        let levi = ledger.get_employee("levi").unwrap().unwrap();
        for _ in 0..5 {
            insert_terminal_run(
                &mut ledger,
                &proj_id,
                &levi.id,
                &levi.default_provider,
                &levi.default_model_id,
                &levi.default_reasoning_effort,
                "failed",
                None,
                false,
            );
        }
        let analysis_early = ledger
            .analyze_model_change_proposals(&ModelProposalAnalysisOptions::default())
            .expect("analyze");
        assert!(
            analysis_early.actionable_candidates.is_empty(),
            "4-run jean and council lead levi must not produce proposals"
        );

        // 3) 5th failed run for jean triggers low_score_and_verification proposal.
        insert_terminal_run(
            &mut ledger,
            &proj_id,
            &jean.id,
            &jean.default_provider,
            &jean.default_model_id,
            &jean.default_reasoning_effort,
            "failed",
            None,
            false,
        );
        let created = ledger
            .create_model_change_proposals_from_analysis(
                &ModelProposalAnalysisOptions::default(),
                "v2-core",
            )
            .expect("create");
        assert_eq!(created.created.len(), 1);
        let prop = &created.created[0];
        assert_eq!(prop.employee_id, "jean");
        assert_eq!(prop.trigger_reason_code, "low_score_and_verification");
        // Creating a proposal must NEVER mutate employees table.
        let jean_before = ledger.get_employee("jean").unwrap().unwrap();
        assert_eq!(jean_before.default_provider, jean.default_provider);
        assert_eq!(jean_before.default_model_id, jean.default_model_id);

        // 4) Non-human actors are strictly blocked with PolicyBlocked.
        for bad_actor in ["elvin", "v2-core", "ceo-standing-approval", "jean", ""] {
            assert!(
                matches!(
                    ledger.approve_and_apply_model_change_proposal(&prop.id, bad_actor, None),
                    Err(CoreError::PolicyBlocked(_))
                ),
                "non-human actor `{bad_actor}` must be blocked on approve-apply"
            );
            assert!(
                matches!(
                    ledger.reject_model_change_proposal(&prop.id, bad_actor, None),
                    Err(CoreError::PolicyBlocked(_))
                ),
                "non-human actor `{bad_actor}` must be blocked on reject"
            );
        }

        // 5) Human 1-click approve-apply updates employee defaults & records events.
        let applied = ledger
            .approve_and_apply_model_change_proposal(&prop.id, "ceo", Some("교체 승인"))
            .expect("ceo approve-apply");
        assert_eq!(applied.proposal.status, "applied");
        assert_eq!(applied.employee.default_provider, prop.proposed_provider);
        assert_eq!(applied.employee.default_model_id, prop.proposed_model_id);
        assert_eq!(
            applied.employee.default_reasoning_effort,
            prop.proposed_reasoning_effort
        );
        let prop_events = ledger.list_events(Some(&prop.id), 20).expect("events");
        assert!(prop_events
            .iter()
            .any(|e| e.event_type == "model_change_proposal_applied"));

        // 6) Non-human rollback blocked; human rollback restores exact previous defaults.
        assert!(matches!(
            ledger.rollback_model_change_proposal(&prop.id, "elvin", None),
            Err(CoreError::PolicyBlocked(_))
        ));
        let rolled = ledger
            .rollback_model_change_proposal(&prop.id, "ceo", Some("원복"))
            .expect("ceo rollback");
        assert_eq!(rolled.proposal.status, "rolled_back");
        assert_eq!(rolled.employee.default_provider, jean.default_provider);
        assert_eq!(rolled.employee.default_model_id, jean.default_model_id);
        assert_eq!(
            rolled.employee.default_reasoning_effort,
            jean.default_reasoning_effort
        );
        let prop_events_after = ledger.list_events(Some(&prop.id), 20).expect("events");
        assert!(prop_events_after
            .iter()
            .any(|e| e.event_type == "model_change_proposal_rolled_back"));
    }

    #[test]
    fn rejected_proposal_suppresses_resubmission_until_three_new_samples_accumulate() {
        let (mut ledger, proj_id) = seed_test_ledger();
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "tester-refuse".to_string(),
                display_name: "거절 테스트 대원".to_string(),
                default_provider: "claude-cli".to_string(),
                default_model_id: "claude-sonnet-5-5".to_string(),
                default_reasoning_effort: "high".to_string(),
                capabilities: vec!["testing".to_string()],
                availability: "available".to_string(),
            })
            .expect("seed tester");

        // 5 runs with 2 policy refusals -> triggers repeated_policy_refusal recommending inferhub.
        for i in 0..5 {
            insert_terminal_run(
                &mut ledger,
                &proj_id,
                "tester-refuse",
                "claude-cli",
                "claude-sonnet-5-5",
                "high",
                if i < 2 {
                    "blocked"
                } else {
                    "ready_for_human_merge"
                },
                None,
                i < 2,
            );
        }
        let first = ledger
            .create_model_change_proposals_from_analysis(
                &ModelProposalAnalysisOptions {
                    employee_id: Some("tester-refuse".to_string()),
                    ..ModelProposalAnalysisOptions::default()
                },
                "v2-core",
            )
            .expect("first create");
        assert_eq!(first.created.len(), 1);
        let prop = &first.created[0];
        assert_eq!(prop.trigger_reason_code, "repeated_policy_refusal");
        assert_eq!(prop.proposed_provider, "inferhub");

        // Reject by CEO.
        let rejected = ledger
            .reject_model_change_proposal(&prop.id, "ceo", Some("유지"))
            .expect("reject");
        assert_eq!(rejected.status, "rejected");

        // Add only 2 more runs (total 7 < 5 + 3 = 8) -> still suppressed!
        for _ in 0..2 {
            insert_terminal_run(
                &mut ledger,
                &proj_id,
                "tester-refuse",
                "claude-cli",
                "claude-sonnet-5-5",
                "high",
                "blocked",
                None,
                true,
            );
        }
        let suppressed = ledger
            .create_model_change_proposals_from_analysis(
                &ModelProposalAnalysisOptions {
                    employee_id: Some("tester-refuse".to_string()),
                    ..ModelProposalAnalysisOptions::default()
                },
                "v2-core",
            )
            .expect("suppressed create");
        assert_eq!(suppressed.created.len(), 0);
        assert_eq!(suppressed.skipped_count, 1);

        // Add 3rd new run (total 8 >= 5 + 3) -> resubmission allowed!
        insert_terminal_run(
            &mut ledger,
            &proj_id,
            "tester-refuse",
            "claude-cli",
            "claude-sonnet-5-5",
            "high",
            "blocked",
            None,
            true,
        );
        let resubmitted = ledger
            .create_model_change_proposals_from_analysis(
                &ModelProposalAnalysisOptions {
                    employee_id: Some("tester-refuse".to_string()),
                    ..ModelProposalAnalysisOptions::default()
                },
                "v2-core",
            )
            .expect("resubmitted create");
        assert_eq!(resubmitted.created.len(), 1);
        assert_eq!(resubmitted.created[0].sample_count, 8);
    }
}
