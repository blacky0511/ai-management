//! Phase 3 (Gate D) execution isolation:
//! - Worktree lifecycle tracking (`worktrees`)
//! - Project assignments & 4-level model resolution (`project_assignments`)
//! - Multi-run independent session isolation per employee
//! - 6-step Handover package & acceptance receipt (`handovers`)
//! - Repository Merge Queue & Human Merge Gate (`merge_queue`)
//! - Redacted tool execution audit (`tool_executions`)

use crate::core::{append_event, canonical, hash_text, new_id, now, parse_json, Ledger, RunRecord};
use crate::errors::{CoreError, CoreResult};
use crate::providers::redact_diagnostic_text;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize)]
pub struct WorktreeRecord {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    pub run_id: Option<String>,
    pub repository_root: String,
    pub base_commit: String,
    pub branch_name: String,
    pub worktree_path: String,
    pub lifecycle_state: String,
    pub created_at: String,
    pub updated_at: String,
    pub cleaned_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WorktreeInput {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    pub run_id: Option<String>,
    pub repository_root: String,
    pub base_commit: String,
    pub branch_name: String,
    pub worktree_path: String,
    pub lifecycle_state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectAssignmentRecord {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub employee_id: String,
    pub reviewer: String,
    pub scope: Vec<String>,
    pub provider_override: Option<String>,
    pub model_override: Option<String>,
    pub reasoning_override: Option<String>,
    pub revision: i64,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct ProjectAssignmentInput {
    pub project_id: String,
    pub task_id: Option<String>,
    pub employee_id: String,
    pub reviewer: String,
    pub scope: Vec<String>,
    pub provider_override: Option<String>,
    pub model_override: Option<String>,
    pub reasoning_override: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedModelSettings {
    pub provider_id: String,
    pub model_id: String,
    pub reasoning_effort: String,
    pub source_tier: String,
}

#[derive(Debug, Clone)]
pub struct IsolatedRunInput {
    pub task_id: String,
    pub employee_id: String,
    pub parent_run_id: Option<String>,
    pub provider_override: Option<String>,
    pub model_override: Option<String>,
    pub reasoning_override: Option<String>,
    pub execution_mode: String,
    pub worktree_id: String,
    pub worktree_path: String,
    pub branch_name: String,
    pub base_commit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoverPackage {
    pub project_id: String,
    pub task_id: String,
    pub goal_version_id: String,
    pub from_run_id: String,
    pub from_employee_id: String,
    pub to_employee_id: String,
    pub last_artifact_id: Option<String>,
    pub last_artifact_hash: Option<String>,
    pub test_summary: String,
    pub pending_items: Vec<String>,
    pub failure_reason: Option<String>,
    pub next_command: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HandoverRecord {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    pub goal_version_id: String,
    pub from_run_id: String,
    pub to_run_id: Option<String>,
    pub from_employee_id: String,
    pub to_employee_id: String,
    pub last_artifact_id: Option<String>,
    pub last_artifact_hash: Option<String>,
    pub package_json: String,
    pub status: String,
    pub acceptance_note: Option<String>,
    pub accepted_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct HandoverCreateInput {
    pub from_run_id: String,
    pub to_employee_id: String,
    pub pending_items: Vec<String>,
    pub failure_reason: Option<String>,
    pub next_command: String,
}

#[derive(Debug, Clone)]
pub struct HandoverAcceptInput {
    pub handover_id: String,
    pub actor: String,
    pub acceptance_note: String,
    pub provider_override: Option<String>,
    pub model_override: Option<String>,
    pub reasoning_override: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HandoverAcceptResult {
    pub handover: HandoverRecord,
    pub new_assignment: ProjectAssignmentRecord,
    pub new_run: RunRecord,
}

#[derive(Debug, Clone, Serialize)]
pub struct MergeQueueItem {
    pub id: String,
    pub project_id: String,
    pub task_id: String,
    pub run_id: String,
    pub artifact_id: String,
    pub review_id: String,
    pub branch_name: String,
    pub base_branch: String,
    pub diff_hash: String,
    pub status: String,
    pub policy_state: String,
    pub approved_by: Option<String>,
    pub approved_at: Option<String>,
    pub merge_commit: Option<String>,
    pub merged_by: Option<String>,
    pub merged_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Number of test or check weakening findings on the Run (D-031).
    pub check_weakening_count: i64,
    /// Who acknowledged those findings. While this is empty and the count is not zero, the
    /// item cannot be approved.
    pub check_weakenings_acknowledged_by: Option<String>,
    /// Whether the Run's recorded commit was compared with its base at all. `false` for a Run
    /// that predates the check or that an older core executed.
    pub check_weakenings_scanned: bool,
    /// Status of the Run's latest independent review (D-036): `pass`, `fail`, `needs_human`
    /// or `unavailable`. `None` when the Run was never reviewed.
    pub independent_review_status: Option<String>,
    /// Employee that made that review.
    pub independent_reviewer: Option<String>,
    /// The reviewer's summary in plain Korean, for the person who decides.
    pub independent_review_summary_ko: Option<String>,
    /// The reviewer's reading of the weakened tests and checks, in plain Korean.
    pub independent_review_weakening_summary_ko: Option<String>,
    /// While `true` only a person can approve this item: a review ended in `fail` or
    /// `needs_human`, or the latest one gave no verdict.
    pub automatic_approval_blocked: bool,
    /// Commit that reverted this merge on the base branch, if reverted (D-037).
    pub revert_commit: Option<String>,
    /// Person who requested the revert (D-037).
    pub reverted_by: Option<String>,
    /// When the revert commit was recorded (D-037).
    pub reverted_at: Option<String>,
    /// Number of diff-based guardrail findings on the Run (D-045 Stage 3).
    pub diff_guardrail_count: i64,
    /// Person who confirmed those diff guardrail findings (D-045 Stage 3).
    pub diff_guardrails_acknowledged_by: Option<String>,
    /// Whether the Run's commit diff was scanned by the D-045 guardrail scanner.
    pub diff_guardrails_scanned: bool,
    /// Optional `security` or `architecture` post-review manual-merge policy group (D-045 Stage 3).
    pub post_review_policy_group: Option<String>,
    /// Plain-Korean explanation attached by the D-045 post-review policy.
    pub post_review_policy_explanation_ko: Option<String>,
    /// `true` when automatic merge approval is excluded by D-045 diff guardrails or
    /// `security`/`architecture` manual-merge policy.
    pub auto_merge_excluded: bool,
}

/// Columns of a merge queue item with what the D-031, D-036, D-037, D-045 and D-046 tables say about its Run.
const MERGE_QUEUE_SELECT: &str = "SELECT id, project_id, task_id, run_id, artifact_id, review_id, branch_name, base_branch, diff_hash, status, policy_state, approved_by, approved_at, merge_commit, merged_by, merged_at, created_at, updated_at, \
    (SELECT COUNT(*) FROM run_check_weakenings w WHERE w.run_id = merge_queue.run_id), \
    (SELECT a.actor FROM run_check_weakening_acks a WHERE a.run_id = merge_queue.run_id), \
    EXISTS (SELECT 1 FROM run_check_weakening_scans s WHERE s.run_id = merge_queue.run_id), \
    (SELECT r.status FROM run_independent_reviews r WHERE r.run_id = merge_queue.run_id ORDER BY r.rowid DESC LIMIT 1), \
    (SELECT NULLIF(r.reviewer, '') FROM run_independent_reviews r WHERE r.run_id = merge_queue.run_id ORDER BY r.rowid DESC LIMIT 1), \
    (SELECT NULLIF(r.summary_ko, '') FROM run_independent_reviews r WHERE r.run_id = merge_queue.run_id ORDER BY r.rowid DESC LIMIT 1), \
    (SELECT r.weakening_summary_ko FROM run_independent_reviews r WHERE r.run_id = merge_queue.run_id ORDER BY r.rowid DESC LIMIT 1), \
    (EXISTS (SELECT 1 FROM run_independent_reviews r WHERE r.run_id = merge_queue.run_id AND r.status IN ('fail', 'needs_human')) \
        OR COALESCE((SELECT r.status <> 'pass' OR r.artifact_id IS NOT merge_queue.artifact_id FROM run_independent_reviews r WHERE r.run_id = merge_queue.run_id ORDER BY r.rowid DESC LIMIT 1), 0)), \
    (SELECT rv.revert_commit FROM merge_reverts rv WHERE rv.queue_id = merge_queue.id), \
    (SELECT rv.actor FROM merge_reverts rv WHERE rv.queue_id = merge_queue.id), \
    (SELECT rv.created_at FROM merge_reverts rv WHERE rv.queue_id = merge_queue.id), \
    (SELECT COUNT(*) FROM run_diff_guardrails dg WHERE dg.run_id = merge_queue.run_id), \
    (SELECT dga.actor FROM run_diff_guardrail_acks dga WHERE dga.run_id = merge_queue.run_id), \
    EXISTS (SELECT 1 FROM run_diff_guardrail_scans dgs WHERE dgs.run_id = merge_queue.run_id), \
    (SELECT prp.risk_group FROM task_post_review_policies prp WHERE prp.task_id = merge_queue.task_id), \
    (SELECT prp.explanation_ko FROM task_post_review_policies prp WHERE prp.task_id = merge_queue.task_id), \
    (EXISTS (SELECT 1 FROM run_diff_guardrails dg WHERE dg.run_id = merge_queue.run_id) \
        AND NOT EXISTS (SELECT 1 FROM run_diff_guardrail_acks dga WHERE dga.run_id = merge_queue.run_id)), \
    (EXISTS (SELECT 1 FROM run_diff_guardrails dg WHERE dg.run_id = merge_queue.run_id \
        AND (dg.kind IN ('secret_file', 'scan_incomplete') \
            OR (dg.kind = 'destructive_sql' AND (UPPER(dg.detail) LIKE '%DROP %' OR UPPER(dg.detail) LIKE '%TRUNCATE%' OR UPPER(dg.explanation_ko) LIKE '%DROP %' OR UPPER(dg.explanation_ko) LIKE '%TRUNCATE%')))) \
        AND NOT EXISTS (SELECT 1 FROM run_diff_guardrail_acks dga WHERE dga.run_id = merge_queue.run_id)), \
    EXISTS (SELECT 1 FROM task_post_review_policies prp WHERE prp.task_id = merge_queue.task_id AND prp.exclude_auto_merge = 1), \
    ((EXISTS (SELECT 1 FROM task_post_review_policies prp WHERE prp.task_id = merge_queue.task_id AND prp.require_cross_family_review = 1) \
        OR COALESCE((SELECT tb.require_cross_family_review FROM task_blueprints tb WHERE tb.task_id = merge_queue.task_id ORDER BY tb.revision DESC, tb.created_at DESC LIMIT 1), 0) <> 0) \
        AND COALESCE((SELECT r.status <> 'pass' OR r.artifact_id IS NOT merge_queue.artifact_id FROM run_independent_reviews r WHERE r.run_id = merge_queue.run_id ORDER BY r.rowid DESC LIMIT 1), 1)) \
    FROM merge_queue";

#[derive(Debug, Clone, Serialize)]
pub struct ToolExecutionRecord {
    pub id: String,
    pub tool_name: String,
    pub command_hash: String,
    pub actor: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub run_id: Option<String>,
    pub goal_version_id: String,
    pub requested_scope: String,
    pub started_at: String,
    pub finished_at: String,
    pub exit_status: i64,
    pub output_hash: String,
    pub artifact_ref: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ToolExecutionInput {
    pub tool_name: String,
    pub command_text: String,
    pub actor: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub run_id: Option<String>,
    pub goal_version_id: String,
    pub requested_scope: String,
    pub started_at: String,
    pub finished_at: String,
    pub exit_status: i64,
    pub output_hash: String,
    pub artifact_ref: Option<String>,
}

/// 4-level model resolution priority per `ASSIGNMENT_HANDOVER.md` §2:
/// `run_override > project_assignment_override > employee.default_model > project.default_model`
#[allow(clippy::too_many_arguments)]
pub fn resolve_model_settings(
    run_provider: Option<&str>,
    run_model: Option<&str>,
    run_reasoning: Option<&str>,
    assignment: Option<&ProjectAssignmentRecord>,
    employee_provider: &str,
    employee_model: &str,
    employee_reasoning: &str,
    project_default_provider: Option<&str>,
    project_default_model: Option<&str>,
) -> ResolvedModelSettings {
    let mut source_tier = "employee_default";

    let provider_id = if let Some(val) = run_provider.filter(|s| !s.trim().is_empty()) {
        source_tier = "run_override";
        val.to_string()
    } else if let Some(val) = assignment
        .and_then(|a| a.provider_override.as_deref())
        .filter(|s| !s.trim().is_empty())
    {
        source_tier = "project_assignment_override";
        val.to_string()
    } else if !employee_provider.trim().is_empty() {
        employee_provider.to_string()
    } else {
        source_tier = "project_default";
        project_default_provider
            .unwrap_or("openai-codex")
            .to_string()
    };

    let model_id = if let Some(val) = run_model.filter(|s| !s.trim().is_empty()) {
        source_tier = "run_override";
        val.to_string()
    } else if let Some(val) = assignment
        .and_then(|a| a.model_override.as_deref())
        .filter(|s| !s.trim().is_empty())
    {
        if source_tier != "run_override" {
            source_tier = "project_assignment_override";
        }
        val.to_string()
    } else if !employee_model.trim().is_empty() {
        employee_model.to_string()
    } else {
        if source_tier == "employee_default" {
            source_tier = "project_default";
        }
        project_default_model.unwrap_or("gpt-6.1-sol").to_string()
    };

    let reasoning_effort = if let Some(val) = run_reasoning.filter(|s| !s.trim().is_empty()) {
        val.to_string()
    } else if let Some(val) = assignment
        .and_then(|a| a.reasoning_override.as_deref())
        .filter(|s| !s.trim().is_empty())
    {
        val.to_string()
    } else if !employee_reasoning.trim().is_empty() {
        employee_reasoning.to_string()
    } else {
        "medium".to_string()
    };

    ResolvedModelSettings {
        provider_id,
        model_id,
        reasoning_effort,
        source_tier: source_tier.to_string(),
    }
}

impl Ledger {
    pub fn record_worktree(&mut self, input: WorktreeInput) -> CoreResult<WorktreeRecord> {
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO worktrees (id, project_id, task_id, run_id, repository_root, base_commit, branch_name, worktree_path, lifecycle_state, created_at, updated_at, cleaned_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL)",
            params![
                input.id,
                input.project_id,
                input.task_id,
                input.run_id,
                input.repository_root,
                input.base_commit,
                input.branch_name,
                input.worktree_path,
                input.lifecycle_state,
                timestamp,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "worktree",
            &input.id,
            Some(&input.task_id),
            input.run_id.as_deref(),
            "worktree_created",
            "worker_isolation",
            json!({
                "project_id": input.project_id,
                "branch_name": input.branch_name,
                "base_commit": input.base_commit,
                "lifecycle_state": input.lifecycle_state
            }),
        )?;
        tx.commit()?;
        self.get_worktree(&input.id)?
            .ok_or_else(|| CoreError::NotFound(format!("worktree {}", input.id)))
    }

    pub fn update_worktree_state(
        &mut self,
        worktree_id: &str,
        run_id: Option<&str>,
        lifecycle_state: &str,
    ) -> CoreResult<WorktreeRecord> {
        let existing = self
            .get_worktree(worktree_id)?
            .ok_or_else(|| CoreError::NotFound(format!("worktree {worktree_id}")))?;
        let timestamp = now();
        let cleaned_at = if lifecycle_state == "cleaned" {
            Some(timestamp.clone())
        } else {
            existing.cleaned_at.clone()
        };
        let effective_run_id = run_id.or(existing.run_id.as_deref());
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE worktrees SET run_id = ?, lifecycle_state = ?, updated_at = ?, cleaned_at = ? WHERE id = ?",
            params![effective_run_id, lifecycle_state, timestamp, cleaned_at, worktree_id],
        )?;
        append_event(
            &tx,
            "worktree",
            worktree_id,
            Some(&existing.task_id),
            effective_run_id,
            "worktree_state_updated",
            "worker_isolation",
            json!({
                "from_state": existing.lifecycle_state,
                "to_state": lifecycle_state
            }),
        )?;
        tx.commit()?;
        self.get_worktree(worktree_id)?
            .ok_or_else(|| CoreError::NotFound(format!("worktree {worktree_id}")))
    }

    pub fn get_worktree(&self, id: &str) -> CoreResult<Option<WorktreeRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, project_id, task_id, run_id, repository_root, base_commit, branch_name, worktree_path, lifecycle_state, created_at, updated_at, cleaned_at FROM worktrees WHERE id = ?",
                [id],
                worktree_from_row,
            )
            .optional()?)
    }

    pub fn list_worktrees(&self, project_id: Option<&str>) -> CoreResult<Vec<WorktreeRecord>> {
        let mut statement = self.conn().prepare(
            "SELECT id, project_id, task_id, run_id, repository_root, base_commit, branch_name, worktree_path, lifecycle_state, created_at, updated_at, cleaned_at FROM worktrees WHERE (?1 IS NULL OR project_id = ?1) ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([project_id], worktree_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn create_project_assignment(
        &mut self,
        input: ProjectAssignmentInput,
    ) -> CoreResult<ProjectAssignmentRecord> {
        let _project = self
            .get_project(&input.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", input.project_id)))?;
        let employee = self
            .get_employee(&input.employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", input.employee_id)))?;
        if self.is_employee_archived(&employee.id)?
            || crate::routines::is_ghost_or_inactive_routine_employee(&employee)
        {
            return Err(CoreError::InvalidState(format!(
                "비활성·숨김·유령 직원 '{}'({})은 프로젝트 담당자로 배정할 수 없습니다. 활성 직원을 선택해 주세요.",
                employee.display_name, employee.id
            )));
        }
        let next_revision: i64 = self.conn().query_row(
            "SELECT COALESCE(MAX(revision), 0) + 1 FROM project_assignments WHERE project_id = ?",
            [&input.project_id],
            |row| row.get(0),
        )?;
        let id = new_id();
        let timestamp = now();
        let scope_json = canonical(&input.scope)?;

        let tx = self.immediate_transaction()?;
        if let Some(task_id) = input.task_id.as_deref() {
            tx.execute(
                "UPDATE project_assignments SET status = 'superseded' WHERE project_id = ? AND task_id = ? AND status = 'active'",
                params![input.project_id, task_id],
            )?;
        } else {
            tx.execute(
                "UPDATE project_assignments SET status = 'superseded' WHERE project_id = ? AND task_id IS NULL AND status = 'active'",
                params![input.project_id],
            )?;
        }
        tx.execute(
            "INSERT INTO project_assignments (id, project_id, task_id, employee_id, reviewer, scope_json, provider_override, model_override, reasoning_override, revision, status, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'active', ?)",
            params![
                id,
                input.project_id,
                input.task_id,
                employee.id,
                input.reviewer,
                scope_json,
                input.provider_override,
                input.model_override,
                input.reasoning_override,
                next_revision,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "project_assignment",
            &id,
            input.task_id.as_deref(),
            None,
            "project_assignment_created",
            "elvin",
            json!({
                "project_id": input.project_id,
                "task_id": input.task_id,
                "employee_id": employee.id,
                "reviewer": input.reviewer,
                "revision": next_revision,
                "provider_override": input.provider_override,
                "model_override": input.model_override,
                "reasoning_override": input.reasoning_override
            }),
        )?;
        tx.commit()?;
        self.get_project_assignment(&id)?
            .ok_or_else(|| CoreError::NotFound(format!("project assignment {id}")))
    }

    pub fn get_project_assignment(&self, id: &str) -> CoreResult<Option<ProjectAssignmentRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, project_id, task_id, employee_id, reviewer, scope_json, provider_override, model_override, reasoning_override, revision, status, created_at FROM project_assignments WHERE id = ?",
                [id],
                assignment_from_row,
            )
            .optional()?)
    }

    pub fn get_active_assignment(
        &self,
        project_id: &str,
        task_id: Option<&str>,
    ) -> CoreResult<Option<ProjectAssignmentRecord>> {
        if let Some(tid) = task_id {
            if let Some(found) = self
                .conn()
                .query_row(
                    "SELECT id, project_id, task_id, employee_id, reviewer, scope_json, provider_override, model_override, reasoning_override, revision, status, created_at FROM project_assignments WHERE project_id = ? AND task_id = ? AND status = 'active' ORDER BY revision DESC LIMIT 1",
                    params![project_id, tid],
                    assignment_from_row,
                )
                .optional()?
            {
                return Ok(Some(found));
            }
        }
        Ok(self
            .conn()
            .query_row(
                "SELECT id, project_id, task_id, employee_id, reviewer, scope_json, provider_override, model_override, reasoning_override, revision, status, created_at FROM project_assignments WHERE project_id = ? AND task_id IS NULL AND status = 'active' ORDER BY revision DESC LIMIT 1",
                [project_id],
                assignment_from_row,
            )
            .optional()?)
    }

    pub fn list_project_assignments(
        &self,
        project_id: Option<&str>,
    ) -> CoreResult<Vec<ProjectAssignmentRecord>> {
        let mut statement = self.conn().prepare(
            "SELECT id, project_id, task_id, employee_id, reviewer, scope_json, provider_override, model_override, reasoning_override, revision, status, created_at FROM project_assignments WHERE (?1 IS NULL OR project_id = ?1) ORDER BY revision DESC, created_at DESC",
        )?;
        let rows = statement.query_map([project_id], assignment_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn clear_project_assignment(&mut self, project_id: &str, actor: &str) -> CoreResult<usize> {
        let _project = self
            .get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
        let tx = self.immediate_transaction()?;
        let active_rows: Vec<(String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT id, employee_id FROM project_assignments WHERE project_id = ? AND task_id IS NULL AND status = 'active'",
            )?;
            let mapped = stmt.query_map([project_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        let cleared = tx.execute(
            "UPDATE project_assignments SET status = 'cleared' WHERE project_id = ? AND task_id IS NULL AND status = 'active'",
            [project_id],
        )?;
        for (assignment_id, employee_id) in &active_rows {
            append_event(
                &tx,
                "project_assignment",
                assignment_id,
                None,
                None,
                "project_assignment_cleared",
                actor,
                json!({
                    "project_id": project_id,
                    "employee_id": employee_id,
                }),
            )?;
        }
        tx.commit()?;
        Ok(cleared)
    }

    pub fn clear_all_project_assignments(&mut self, actor: &str) -> CoreResult<usize> {
        let tx = self.immediate_transaction()?;
        let active_rows: Vec<(String, String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT id, project_id, employee_id FROM project_assignments WHERE task_id IS NULL AND status = 'active'",
            )?;
            let mapped = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        let cleared = tx.execute(
            "UPDATE project_assignments SET status = 'cleared' WHERE task_id IS NULL AND status = 'active'",
            [],
        )?;
        for (assignment_id, project_id, employee_id) in &active_rows {
            append_event(
                &tx,
                "project_assignment",
                assignment_id,
                None,
                None,
                "project_assignment_cleared",
                actor,
                json!({
                    "project_id": project_id,
                    "employee_id": employee_id,
                }),
            )?;
        }
        tx.commit()?;
        Ok(cleared)
    }

    /// Creates an isolated Run supporting multiple independent Runs for the same employee
    /// across tasks or child recovery/handover runs linked via `parent_run_id`.
    /// Each Run gets a unique `session_id` and `event_cursor` and never overwrites prior Runs.
    pub fn create_isolated_run(&mut self, input: IsolatedRunInput) -> CoreResult<RunRecord> {
        let task = self
            .get_task(&input.task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {}", input.task_id)))?;
        if task.state != "ready" && task.state != "active" && task.state != "blocked" {
            return Err(CoreError::InvalidState(format!(
                "task {} must be ready/active/blocked for isolated run, got {}",
                task.id, task.state
            )));
        }
        if let Some(parent_id) = input.parent_run_id.as_deref() {
            let parent = self
                .get_run(parent_id)?
                .ok_or_else(|| CoreError::NotFound(format!("parent run {parent_id}")))?;
            if parent.task_id != task.id {
                return Err(CoreError::InvalidState(format!(
                    "parent run {parent_id} belongs to task {}, not {}",
                    parent.task_id, task.id
                )));
            }
        }
        let project = self
            .get_project(&task.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
        let employee = self
            .get_employee(&input.employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", input.employee_id)))?;
        let assignment = self.get_active_assignment(&project.id, Some(&task.id))?;
        let resolved = resolve_model_settings(
            input.provider_override.as_deref(),
            input.model_override.as_deref(),
            input.reasoning_override.as_deref(),
            assignment.as_ref(),
            &employee.default_provider,
            &employee.default_model_id,
            &employee.default_reasoning_effort,
            None,
            None,
        );

        let event_cursor: i64 =
            self.conn()
                .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))?;
        let session_id = new_id();
        let run_id = new_id();
        let timestamp = now();
        let workspace_metadata = json!({
            "session_id": session_id,
            "event_cursor": event_cursor,
            "execution_mode": input.execution_mode,
            "repository_root": project.repository_root,
            "base_branch": project.base_branch,
            "base_commit": input.base_commit,
            "worktree_id": input.worktree_id,
            "worktree_path": input.worktree_path,
            "branch_name": input.branch_name,
            "assignment_id": assignment.as_ref().map(|a| a.id.clone()),
            "model_resolution_tier": resolved.source_tier,
            "resolved_at": timestamp
        });

        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO runs (id, task_id, goal_version_id, employee_id, parent_run_id, state, policy_state, resolved_provider, resolved_model_id, resolved_reasoning_effort, workspace_metadata_json, created_at, updated_at) VALUES (?, ?, ?, ?, ?, 'queued', 'auto_allowed', ?, ?, ?, ?, ?, ?)",
            params![
                run_id,
                task.id,
                task.goal_version_id,
                employee.id,
                input.parent_run_id,
                resolved.provider_id,
                resolved.model_id,
                resolved.reasoning_effort,
                canonical(&workspace_metadata)?,
                timestamp,
                timestamp
            ],
        )?;
        tx.execute(
            "UPDATE tasks SET state = 'active', updated_at = ? WHERE id = ?",
            params![timestamp, task.id],
        )?;
        append_event(
            &tx,
            "run",
            &run_id,
            Some(&task.id),
            Some(&run_id),
            "isolated_run_created",
            "elvin",
            json!({
                "session_id": session_id,
                "event_cursor": event_cursor,
                "employee_id": employee.id,
                "parent_run_id": input.parent_run_id,
                "provider_id": resolved.provider_id,
                "model_id": resolved.model_id,
                "reasoning_effort": resolved.reasoning_effort,
                "resolution_tier": resolved.source_tier,
                "worktree_id": input.worktree_id,
                "branch_name": input.branch_name
            }),
        )?;
        tx.commit()?;
        self.get_run(&run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))
    }

    /// 6-step Handover procedure steps 1-3 (`ASSIGNMENT_HANDOVER.md` §5):
    /// 1. Transitions existing Run to `handed_over` (preserving blocked if already blocked).
    /// 2. Snapshots last Artifact & hash, test summary, pending items, failure reason, next command, Goal Version.
    /// 3. Appends immutable `handover_created` event and stores pending Handover record.
    pub fn create_handover(&mut self, input: HandoverCreateInput) -> CoreResult<HandoverRecord> {
        let from_run = self
            .get_run(&input.from_run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {}", input.from_run_id)))?;
        if from_run.state == "merged" {
            return Err(CoreError::InvalidState(format!(
                "merged run {} cannot be handed over",
                from_run.id
            )));
        }
        let task = self
            .get_task(&from_run.task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {}", from_run.task_id)))?;
        let to_employee = self
            .get_employee(&input.to_employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", input.to_employee_id)))?;

        let artifacts = self.list_artifacts_for_run(&from_run.id)?;
        let last_artifact = artifacts.last();
        let test_summary = last_artifact
            .map(|a| format!("cmd={} exit={}", a.test_command, a.test_exit_code))
            .unwrap_or_else(|| "no artifact submitted yet".to_string());
        let safe_failure = input
            .failure_reason
            .as_deref()
            .and_then(redact_diagnostic_text);

        let package = HandoverPackage {
            project_id: task.project_id.clone(),
            task_id: task.id.clone(),
            goal_version_id: from_run.goal_version_id.clone(),
            from_run_id: from_run.id.clone(),
            from_employee_id: from_run.employee_id.clone(),
            to_employee_id: to_employee.id.clone(),
            last_artifact_id: last_artifact.map(|a| a.id.clone()),
            last_artifact_hash: last_artifact.map(|a| a.diff_hash.clone()),
            test_summary,
            pending_items: input.pending_items,
            failure_reason: safe_failure,
            next_command: input.next_command,
        };
        let package_json = canonical(&package)?;
        let handover_id = new_id();
        let timestamp = now();
        let next_run_state = if from_run.state == "blocked" {
            "blocked"
        } else {
            "handed_over"
        };

        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE runs SET state = ?, updated_at = ? WHERE id = ?",
            params![next_run_state, timestamp, from_run.id],
        )?;
        tx.execute(
            "INSERT INTO handovers (id, project_id, task_id, goal_version_id, from_run_id, to_run_id, from_employee_id, to_employee_id, last_artifact_id, last_artifact_hash, package_json, status, acceptance_note, accepted_at, created_at) VALUES (?, ?, ?, ?, ?, NULL, ?, ?, ?, ?, ?, 'pending_acceptance', NULL, NULL, ?)",
            params![
                handover_id,
                task.project_id,
                task.id,
                from_run.goal_version_id,
                from_run.id,
                from_run.employee_id,
                to_employee.id,
                package.last_artifact_id,
                package.last_artifact_hash,
                package_json,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "handover",
            &handover_id,
            Some(&task.id),
            Some(&from_run.id),
            "handover_created",
            &from_run.employee_id,
            json!({
                "from_run_id": from_run.id,
                "from_run_state": next_run_state,
                "from_employee_id": from_run.employee_id,
                "to_employee_id": to_employee.id,
                "last_artifact_id": package.last_artifact_id,
                "last_artifact_hash": package.last_artifact_hash,
                "goal_version_id": from_run.goal_version_id,
                "package_hash": hash_text(&package_json)
            }),
        )?;
        tx.commit()?;
        self.get_handover(&handover_id)?
            .ok_or_else(|| CoreError::NotFound(format!("handover {handover_id}")))
    }

    /// 6-step Handover procedure steps 4-6 (`ASSIGNMENT_HANDOVER.md` §5):
    /// 4. New employee records acceptance receipt.
    /// 5. New assignment revision and resolved model snapshot are recorded.
    /// 6. New Run is created in `queued` state with `parent_run_id = from_run_id`.
    pub fn accept_handover(
        &mut self,
        input: HandoverAcceptInput,
    ) -> CoreResult<HandoverAcceptResult> {
        let handover = self
            .get_handover(&input.handover_id)?
            .ok_or_else(|| CoreError::NotFound(format!("handover {}", input.handover_id)))?;
        if handover.status != "pending_acceptance" {
            return Err(CoreError::InvalidState(format!(
                "handover {} is not pending acceptance (status={})",
                handover.id, handover.status
            )));
        }
        if input.actor != handover.to_employee_id && input.actor != "elvin" {
            return Err(CoreError::PolicyBlocked(format!(
                "only target employee {} or elvin may accept handover {}, got {}",
                handover.to_employee_id, handover.id, input.actor
            )));
        }
        let new_assignment = self.create_project_assignment(ProjectAssignmentInput {
            project_id: handover.project_id.clone(),
            task_id: Some(handover.task_id.clone()),
            employee_id: handover.to_employee_id.clone(),
            reviewer: "elvin".to_string(),
            scope: vec![format!("handover:{}", handover.id)],
            provider_override: input.provider_override.clone(),
            model_override: input.model_override.clone(),
            reasoning_override: input.reasoning_override.clone(),
        })?;
        let new_worktree_id = new_id();
        let new_branch = format!("codex/v2-handover/{}", &new_worktree_id[..8]);
        let new_run = self.create_isolated_run(IsolatedRunInput {
            task_id: handover.task_id.clone(),
            employee_id: handover.to_employee_id.clone(),
            parent_run_id: Some(handover.from_run_id.clone()),
            provider_override: input.provider_override,
            model_override: input.model_override,
            reasoning_override: input.reasoning_override,
            execution_mode: "worker_execution".to_string(),
            worktree_id: new_worktree_id,
            worktree_path: format!("pending-worktree://{}", new_branch),
            branch_name: new_branch,
            base_commit: "pending".to_string(),
        })?;
        let timestamp = now();
        let safe_note = redact_diagnostic_text(&input.acceptance_note)
            .unwrap_or_else(|| "accepted".to_string());
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE handovers SET status = 'accepted', to_run_id = ?, acceptance_note = ?, accepted_at = ? WHERE id = ?",
            params![new_run.id, safe_note, timestamp, handover.id],
        )?;
        append_event(
            &tx,
            "handover",
            &handover.id,
            Some(&handover.task_id),
            Some(&new_run.id),
            "handover_accepted",
            &input.actor,
            json!({
                "handover_id": handover.id,
                "from_run_id": handover.from_run_id,
                "to_run_id": new_run.id,
                "to_employee_id": handover.to_employee_id,
                "assignment_id": new_assignment.id,
                "acceptance_note": safe_note
            }),
        )?;
        tx.commit()?;
        let updated = self
            .get_handover(&handover.id)?
            .ok_or_else(|| CoreError::NotFound(format!("handover {}", handover.id)))?;
        Ok(HandoverAcceptResult {
            handover: updated,
            new_assignment,
            new_run,
        })
    }

    pub fn get_handover(&self, id: &str) -> CoreResult<Option<HandoverRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, project_id, task_id, goal_version_id, from_run_id, to_run_id, from_employee_id, to_employee_id, last_artifact_id, last_artifact_hash, package_json, status, acceptance_note, accepted_at, created_at FROM handovers WHERE id = ?",
                [id],
                handover_from_row,
            )
            .optional()?)
    }

    pub fn list_handovers(&self, project_id: Option<&str>) -> CoreResult<Vec<HandoverRecord>> {
        let mut statement = self.conn().prepare(
            "SELECT id, project_id, task_id, goal_version_id, from_run_id, to_run_id, from_employee_id, to_employee_id, last_artifact_id, last_artifact_hash, package_json, status, acceptance_note, accepted_at, created_at FROM handovers WHERE (?1 IS NULL OR project_id = ?1) ORDER BY created_at DESC, id",
        )?;
        let rows = statement.query_map([project_id], handover_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Enqueues a verified `ready_for_human_merge` Run into the repository Merge Queue.
    /// Rejects any Run lacking a passing Artifact + matching `pass` Review.
    pub fn enqueue_for_merge(&mut self, run_id: &str) -> CoreResult<MergeQueueItem> {
        if let Some(existing) = self.get_merge_queue_by_run(run_id)? {
            return Ok(existing);
        }
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        if run.state != "ready_for_human_merge" {
            return Err(CoreError::InvalidState(format!(
                "run {} must be ready_for_human_merge to enqueue, got {}",
                run.id, run.state
            )));
        }
        let artifacts = self.list_artifacts_for_run(&run.id)?;
        let reviews = self.list_reviews_for_run(&run.id)?;
        let Some((artifact, review)) = reviews.iter().find_map(|review| {
            if review.verdict != "pass" {
                return None;
            }
            artifacts
                .iter()
                .find(|artifact| {
                    artifact.id == review.artifact_id
                        && artifact.test_exit_code == 0
                        && artifact.diff_hash == review.checked_artifact_hash
                })
                .map(|artifact| (artifact, review))
        }) else {
            return Err(CoreError::InvalidState(format!(
                "run {} lacks matching passing artifact and pass review",
                run.id
            )));
        };

        let task = self
            .get_task(&run.task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {}", run.task_id)))?;
        let project = self
            .get_project(&task.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
        let ws_meta: Value =
            serde_json::from_str(&run.workspace_metadata_json).unwrap_or_else(|_| json!({}));
        let branch_name = ws_meta
            .get("branch_name")
            .or_else(|| ws_meta.get("intended_branch"))
            .and_then(Value::as_str)
            .unwrap_or(&project.development_branch)
            .to_string();

        let id = new_id();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO merge_queue (id, project_id, task_id, run_id, artifact_id, review_id, branch_name, base_branch, diff_hash, status, policy_state, approved_by, approved_at, merge_commit, merged_by, merged_at, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'queued', 'approval_pending', NULL, NULL, NULL, NULL, NULL, ?, ?)",
            params![
                id,
                project.id,
                task.id,
                run.id,
                artifact.id,
                review.id,
                branch_name,
                project.base_branch,
                artifact.diff_hash,
                timestamp,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "merge_queue",
            &id,
            Some(&task.id),
            Some(&run.id),
            "merge_queue_enqueued",
            "merge_policy",
            json!({
                "run_id": run.id,
                "artifact_id": artifact.id,
                "review_id": review.id,
                "branch_name": branch_name,
                "base_branch": project.base_branch,
                "diff_hash": artifact.diff_hash,
                "policy_state": "approval_pending"
            }),
        )?;
        tx.commit()?;
        self.get_merge_queue_item(&id)?
            .ok_or_else(|| CoreError::NotFound(format!("merge queue item {id}")))
    }

    /// Explicit approval gate (a person, or the standing approval `ceo-standing-approval` that
    /// autopilot uses for automatic merge, D-034). This call itself does not merge anything; it
    /// marks the item `approved_for_human_merge`, and `merge.rs` performs the merge afterwards.
    pub fn approve_merge_queue_item(
        &mut self,
        queue_id: &str,
        actor: &str,
    ) -> CoreResult<MergeQueueItem> {
        let item = self
            .get_merge_queue_item(queue_id)?
            .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))?;
        if actor.trim().is_empty() || actor == "worker" || actor == "auto" {
            return Err(CoreError::PolicyBlocked(
                "merge approval requires an explicit human actor".to_string(),
            ));
        }
        if item.status != "queued" {
            return Err(CoreError::InvalidState(format!(
                "merge queue item {} cannot be approved from state {}",
                item.id, item.status
            )));
        }
        // A Run that changed existing tests or checks is approved only after a person has
        // acknowledged the findings (D-031).
        self.require_check_weakenings_acknowledged(&item.run_id)?;
        // A Run whose independent review did not pass is approved by a person only, never by
        // a standing or automatic approval (D-036).
        self.require_person_when_review_did_not_pass(&item.run_id, actor)?;
        // A Run with diff-based guardrail findings or a security/architecture manual-merge
        // policy refuses automatic approvers (`ceo-standing-approval`, models, workers) and
        // requires an explicit human actor (D-045 Stage 3). Which findings and policies hold the
        // merge depends on `V2_AUTO_MERGE_HOLD_MODE` (default `critical_only`, D-046).
        let implicit_diff_guardrail_ack =
            self.require_person_or_ack_for_diff_guardrails(&item.run_id, actor)?;
        let approved_security_arch_manual_merge =
            self.require_person_for_task_post_review_policy(&item.task_id, &item.run_id, actor)?;
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        if let Some(finding_count) = implicit_diff_guardrail_ack {
            Ledger::record_implicit_diff_guardrail_ack_in_tx(
                &tx,
                &item.task_id,
                &item.run_id,
                actor,
                finding_count,
                &timestamp,
            )?;
        }
        tx.execute(
            "UPDATE merge_queue SET status = 'approved_for_human_merge', approved_by = ?, approved_at = ?, updated_at = ? WHERE id = ?",
            params![actor, timestamp, timestamp, item.id],
        )?;
        append_event(
            &tx,
            "merge_queue",
            &item.id,
            Some(&item.task_id),
            Some(&item.run_id),
            "merge_human_approved",
            actor,
            json!({
                "queue_id": item.id,
                "run_id": item.run_id,
                "diff_hash": item.diff_hash,
                "status": "approved_for_human_merge",
                "independent_review_status": item.independent_review_status,
                // `true`: a review kept automatic approval away and this person approved
                // all the same.
                "approved_over_independent_review": item.automatic_approval_blocked,
                "approved_over_diff_guardrails": implicit_diff_guardrail_ack.is_some(),
                "approved_security_arch_manual_merge": approved_security_arch_manual_merge
            }),
        )?;
        tx.commit()?;
        self.get_merge_queue_item(queue_id)?
            .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))
    }

    /// Officially rejects (discards) a queued or awaiting-merge item without mutating `main` or
    /// deleting any database row. Person actors only; updates `merge_queue.status = 'rejected'`
    /// and writes a `merge_queue_rejected` audit event in the same immediate transaction.
    pub fn reject_merge_queue_item(
        &mut self,
        queue_id: &str,
        actor: &str,
        reason: Option<&str>,
    ) -> CoreResult<MergeQueueItem> {
        let item = self
            .get_merge_queue_item(queue_id)?
            .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))?;
        let clean_actor = actor.trim();
        let low_actor = clean_actor.to_ascii_lowercase();
        if clean_actor.is_empty()
            || matches!(
                low_actor.as_str(),
                "worker" | "auto" | "elvin" | "autopilot" | "ceo-standing-approval" | "system"
            )
        {
            return Err(CoreError::PolicyBlocked(
                "merge queue rejection requires an explicit human actor".to_string(),
            ));
        }
        if !matches!(item.status.as_str(), "queued" | "approved_for_human_merge") {
            return Err(CoreError::InvalidState(format!(
                "merge queue item {} cannot be rejected from state {}",
                item.id, item.status
            )));
        }
        let clean_reason = reason
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(300).collect::<String>());
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE merge_queue SET status = 'rejected', updated_at = ? WHERE id = ?",
            params![timestamp, item.id],
        )?;
        tx.execute(
            "UPDATE runs SET state = 'rejected', updated_at = ? WHERE id = ? AND state IN ('ready_for_human_merge', 'verified')",
            params![timestamp, item.run_id],
        )?;
        append_event(
            &tx,
            "merge_queue",
            &item.id,
            Some(&item.task_id),
            Some(&item.run_id),
            "merge_queue_rejected",
            clean_actor,
            json!({
                "queue_id": item.id,
                "run_id": item.run_id,
                "branch_name": item.branch_name,
                "base_branch": item.base_branch,
                "diff_hash": item.diff_hash,
                "previous_status": item.status,
                "status": "rejected",
                "reason": clean_reason,
                "rejected_by": clean_actor
            }),
        )?;
        tx.commit()?;
        self.get_merge_queue_item(queue_id)?
            .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))
    }

    /// Records the human merge receipt after the human has manually merged into `main`.
    /// Transitions Run to `merged` and Task to `completed` (`TASK_LIFECYCLE.md` §7–8).
    pub fn record_human_merge(
        &mut self,
        queue_id: &str,
        merge_commit: &str,
        actor: &str,
    ) -> CoreResult<MergeQueueItem> {
        let item = self
            .get_merge_queue_item(queue_id)?
            .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))?;
        if item.status != "approved_for_human_merge" {
            return Err(CoreError::PolicyBlocked(format!(
                "merge queue item {} requires human approval before recording merge (status={})",
                item.id, item.status
            )));
        }
        if merge_commit.trim().len() < 7 {
            return Err(CoreError::InvalidState(
                "merge_commit receipt must be a valid commit hash (>= 7 chars)".to_string(),
            ));
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE merge_queue SET status = 'merged', policy_state = 'auto_allowed', merge_commit = ?, merged_by = ?, merged_at = ?, updated_at = ? WHERE id = ?",
            params![merge_commit.trim(), actor, timestamp, timestamp, item.id],
        )?;
        tx.execute(
            "UPDATE runs SET state = 'merged', policy_state = 'auto_allowed', updated_at = ? WHERE id = ?",
            params![timestamp, item.run_id],
        )?;
        tx.execute(
            "UPDATE tasks SET state = 'completed', updated_at = ? WHERE id = ?",
            params![timestamp, item.task_id],
        )?;
        append_event(
            &tx,
            "merge_queue",
            &item.id,
            Some(&item.task_id),
            Some(&item.run_id),
            "human_merge_recorded",
            actor,
            json!({
                "queue_id": item.id,
                "run_id": item.run_id,
                "merge_commit": merge_commit.trim(),
                "diff_hash": item.diff_hash
            }),
        )?;
        tx.commit()?;
        self.get_merge_queue_item(queue_id)?
            .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))
    }

    /// Records a `git revert` commit that undid a merged queue item on the base branch (D-037).
    /// Transitions queue item, Run and Task to `reverted` and appends `merge_reverted_by_core`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_merge_revert(
        &mut self,
        queue_id: &str,
        reverted_merge_commit: &str,
        revert_commit: &str,
        actor: &str,
        reason: Option<&str>,
        reverted_in: &str,
    ) -> CoreResult<MergeQueueItem> {
        let item = self
            .get_merge_queue_item(queue_id)?
            .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))?;
        if item.status != "merged" {
            return Err(CoreError::InvalidState(format!(
                "merge queue item {} cannot be reverted from state {}",
                item.id, item.status
            )));
        }
        if revert_commit.trim().len() < 7 {
            return Err(CoreError::InvalidState(
                "revert_commit receipt must be a valid commit hash (>= 7 chars)".to_string(),
            ));
        }
        let revert_id = new_id();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO merge_reverts (id, queue_id, project_id, task_id, run_id, base_branch, reverted_merge_commit, revert_commit, actor, reason, reverted_in, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                revert_id,
                item.id,
                item.project_id,
                item.task_id,
                item.run_id,
                item.base_branch,
                reverted_merge_commit.trim(),
                revert_commit.trim(),
                actor.trim(),
                reason,
                reverted_in,
                timestamp
            ],
        )?;
        tx.execute(
            "UPDATE merge_queue SET status = 'reverted', updated_at = ? WHERE id = ?",
            params![timestamp, item.id],
        )?;
        tx.execute(
            "UPDATE runs SET state = 'reverted', updated_at = ? WHERE id = ?",
            params![timestamp, item.run_id],
        )?;
        tx.execute(
            "UPDATE tasks SET state = 'reverted', updated_at = ? WHERE id = ?",
            params![timestamp, item.task_id],
        )?;
        append_event(
            &tx,
            "merge_queue",
            &item.id,
            Some(&item.task_id),
            Some(&item.run_id),
            "merge_reverted_by_core",
            actor.trim(),
            json!({
                "revert_id": revert_id,
                "queue_id": item.id,
                "run_id": item.run_id,
                "base_branch": item.base_branch,
                "reverted_merge_commit": reverted_merge_commit.trim(),
                "revert_commit": revert_commit.trim(),
                "reverted_in": reverted_in,
                "reason": reason
            }),
        )?;
        tx.commit()?;
        self.get_merge_queue_item(queue_id)?
            .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))
    }

    pub fn get_merge_queue_item(&self, id: &str) -> CoreResult<Option<MergeQueueItem>> {
        Ok(self
            .conn()
            .query_row(
                &format!("{MERGE_QUEUE_SELECT} WHERE id = ?"),
                [id],
                merge_queue_from_row,
            )
            .optional()?)
    }

    pub fn get_merge_queue_by_run(&self, run_id: &str) -> CoreResult<Option<MergeQueueItem>> {
        Ok(self
            .conn()
            .query_row(
                &format!("{MERGE_QUEUE_SELECT} WHERE run_id = ?"),
                [run_id],
                merge_queue_from_row,
            )
            .optional()?)
    }

    pub fn list_merge_queue(&self, project_id: Option<&str>) -> CoreResult<Vec<MergeQueueItem>> {
        let mut statement = self.conn().prepare(&format!(
            "{MERGE_QUEUE_SELECT} WHERE (?1 IS NULL OR project_id = ?1) ORDER BY created_at DESC, id"
        ))?;
        let rows = statement.query_map([project_id], merge_queue_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn record_tool_execution(
        &mut self,
        input: ToolExecutionInput,
    ) -> CoreResult<ToolExecutionRecord> {
        let id = new_id();
        let command_hash = hash_text(&input.command_text);
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO tool_executions (id, tool_name, command_hash, actor, project_id, task_id, run_id, goal_version_id, requested_scope, started_at, finished_at, exit_status, output_hash, artifact_ref) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                input.tool_name,
                command_hash,
                input.actor,
                input.project_id,
                input.task_id,
                input.run_id,
                input.goal_version_id,
                input.requested_scope,
                input.started_at,
                input.finished_at,
                input.exit_status,
                input.output_hash,
                input.artifact_ref
            ],
        )?;
        append_event(
            &tx,
            "tool_execution",
            &id,
            input.task_id.as_deref(),
            input.run_id.as_deref(),
            "tool_executed",
            &input.actor,
            json!({
                "tool_name": input.tool_name,
                "command_hash": command_hash,
                "goal_version_id": input.goal_version_id,
                "requested_scope": input.requested_scope,
                "exit_status": input.exit_status,
                "output_hash": input.output_hash,
                "artifact_ref": input.artifact_ref
            }),
        )?;
        tx.commit()?;
        Ok(ToolExecutionRecord {
            id,
            tool_name: input.tool_name,
            command_hash,
            actor: input.actor,
            project_id: input.project_id,
            task_id: input.task_id,
            run_id: input.run_id,
            goal_version_id: input.goal_version_id,
            requested_scope: input.requested_scope,
            started_at: input.started_at,
            finished_at: input.finished_at,
            exit_status: input.exit_status,
            output_hash: input.output_hash,
            artifact_ref: input.artifact_ref,
        })
    }

    pub fn list_tool_executions(
        &self,
        run_id: Option<&str>,
        limit: usize,
    ) -> CoreResult<Vec<ToolExecutionRecord>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut statement = self.conn().prepare(
            "SELECT id, tool_name, command_hash, actor, project_id, task_id, run_id, goal_version_id, requested_scope, started_at, finished_at, exit_status, output_hash, artifact_ref FROM tool_executions WHERE (?1 IS NULL OR run_id = ?1) ORDER BY started_at DESC, id LIMIT ?2",
        )?;
        let rows = statement.query_map(params![run_id, limit], |row| {
            Ok(ToolExecutionRecord {
                id: row.get(0)?,
                tool_name: row.get(1)?,
                command_hash: row.get(2)?,
                actor: row.get(3)?,
                project_id: row.get(4)?,
                task_id: row.get(5)?,
                run_id: row.get(6)?,
                goal_version_id: row.get(7)?,
                requested_scope: row.get(8)?,
                started_at: row.get(9)?,
                finished_at: row.get(10)?,
                exit_status: row.get(11)?,
                output_hash: row.get(12)?,
                artifact_ref: row.get(13)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

fn worktree_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorktreeRecord> {
    Ok(WorktreeRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        task_id: row.get(2)?,
        run_id: row.get(3)?,
        repository_root: row.get(4)?,
        base_commit: row.get(5)?,
        branch_name: row.get(6)?,
        worktree_path: row.get(7)?,
        lifecycle_state: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        cleaned_at: row.get(11)?,
    })
}

fn assignment_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectAssignmentRecord> {
    Ok(ProjectAssignmentRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        task_id: row.get(2)?,
        employee_id: row.get(3)?,
        reviewer: row.get(4)?,
        scope: parse_json(row.get(5)?)?,
        provider_override: row.get(6)?,
        model_override: row.get(7)?,
        reasoning_override: row.get(8)?,
        revision: row.get(9)?,
        status: row.get(10)?,
        created_at: row.get(11)?,
    })
}

fn handover_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<HandoverRecord> {
    Ok(HandoverRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        task_id: row.get(2)?,
        goal_version_id: row.get(3)?,
        from_run_id: row.get(4)?,
        to_run_id: row.get(5)?,
        from_employee_id: row.get(6)?,
        to_employee_id: row.get(7)?,
        last_artifact_id: row.get(8)?,
        last_artifact_hash: row.get(9)?,
        package_json: row.get(10)?,
        status: row.get(11)?,
        acceptance_note: row.get(12)?,
        accepted_at: row.get(13)?,
        created_at: row.get(14)?,
    })
}

fn merge_queue_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MergeQueueItem> {
    let post_review_policy_group: Option<String> = row.get(32)?;
    let has_any_unacked_diff_guardrail: bool = row.get(34)?;
    let has_critical_unacked_diff_guardrail: bool = row.get(35)?;
    let policy_exclude_auto_merge: bool = row.get(36)?;
    let missing_required_cross_review: bool = row.get(37)?;
    let hold_mode = crate::diff_guardrail::auto_merge_hold_mode_from_env();
    let auto_merge_excluded = match hold_mode {
        crate::diff_guardrail::AutoMergeHoldMode::Off => missing_required_cross_review,
        crate::diff_guardrail::AutoMergeHoldMode::Strict => {
            has_any_unacked_diff_guardrail
                || policy_exclude_auto_merge
                || post_review_policy_group.is_some()
                || missing_required_cross_review
        }
        crate::diff_guardrail::AutoMergeHoldMode::CriticalOnly => {
            has_critical_unacked_diff_guardrail
                || policy_exclude_auto_merge
                || missing_required_cross_review
        }
    };
    Ok(MergeQueueItem {
        id: row.get(0)?,
        project_id: row.get(1)?,
        task_id: row.get(2)?,
        run_id: row.get(3)?,
        artifact_id: row.get(4)?,
        review_id: row.get(5)?,
        branch_name: row.get(6)?,
        base_branch: row.get(7)?,
        diff_hash: row.get(8)?,
        status: row.get(9)?,
        policy_state: row.get(10)?,
        approved_by: row.get(11)?,
        approved_at: row.get(12)?,
        merge_commit: row.get(13)?,
        merged_by: row.get(14)?,
        merged_at: row.get(15)?,
        created_at: row.get(16)?,
        updated_at: row.get(17)?,
        check_weakening_count: row.get(18)?,
        check_weakenings_acknowledged_by: row.get(19)?,
        check_weakenings_scanned: row.get(20)?,
        independent_review_status: row.get(21)?,
        independent_reviewer: row.get(22)?,
        independent_review_summary_ko: row.get(23)?,
        independent_review_weakening_summary_ko: row.get(24)?,
        automatic_approval_blocked: row.get(25)?,
        revert_commit: row.get(26)?,
        reverted_by: row.get(27)?,
        reverted_at: row.get(28)?,
        diff_guardrail_count: row.get(29)?,
        diff_guardrails_acknowledged_by: row.get(30)?,
        diff_guardrails_scanned: row.get(31)?,
        post_review_policy_group,
        post_review_policy_explanation_ko: row.get(33)?,
        auto_merge_excluded,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        ArtifactInput, EmployeeInput, FixtureMode, ProjectInput, ReviewInput, TaskInput,
    };
    use tempfile::tempdir;

    fn setup_ledger() -> (tempfile::TempDir, Ledger) {
        let dir = tempdir().expect("tempdir");
        let mut ledger = Ledger::open(dir.path().join("iso.sqlite3")).expect("ledger");
        ledger
            .init_project(ProjectInput {
                project_id: Some("p-iso".to_string()),
                name: "Isolation Project".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/iso".to_string(),
                summary: "Phase 3 tests".to_string(),
                objective: "Verify multi-run, handover, merge queue".to_string(),
                scope: vec!["v2/**".to_string()],
                prohibited_scope: vec!["main auto-merge".to_string()],
                constraints: vec!["SQLite".to_string()],
                acceptance: vec!["cargo test".to_string()],
            })
            .expect("project");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "emp-a".to_string(),
                display_name: "Scout A".to_string(),
                default_provider: "openai-codex".to_string(),
                default_model_id: "gpt-6.1-sol".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec!["rust".to_string()],
                availability: "available".to_string(),
            })
            .expect("emp a");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "emp-b".to_string(),
                display_name: "Scout B".to_string(),
                default_provider: "inferhub".to_string(),
                default_model_id: "deepseek-v4.1-flash".to_string(),
                default_reasoning_effort: "standard".to_string(),
                capabilities: vec!["rust".to_string(), "review".to_string()],
                availability: "available".to_string(),
            })
            .expect("emp b");
        (dir, ledger)
    }

    #[test]
    fn model_resolution_follows_four_level_priority() {
        let assignment = ProjectAssignmentRecord {
            id: "a1".to_string(),
            project_id: "p1".to_string(),
            task_id: None,
            employee_id: "emp-a".to_string(),
            reviewer: "elvin".to_string(),
            scope: vec!["v2/**".to_string()],
            provider_override: Some("inferhub".to_string()),
            model_override: Some("deepseek-v4.1-flash".to_string()),
            reasoning_override: Some("high".to_string()),
            revision: 1,
            status: "active".to_string(),
            created_at: "1".to_string(),
        };

        let run_win = resolve_model_settings(
            Some("openai-codex"),
            Some("gpt-6.1-sol"),
            Some("xhigh"),
            Some(&assignment),
            "inferhub",
            "kimi-k3.1-pro",
            "low",
            None,
            None,
        );
        assert_eq!(run_win.provider_id, "openai-codex");
        assert_eq!(run_win.model_id, "gpt-6.1-sol");
        assert_eq!(run_win.reasoning_effort, "xhigh");
        assert_eq!(run_win.source_tier, "run_override");

        let assign_win = resolve_model_settings(
            None,
            None,
            None,
            Some(&assignment),
            "openai-codex",
            "gpt-6.1-sol",
            "medium",
            None,
            None,
        );
        assert_eq!(assign_win.provider_id, "inferhub");
        assert_eq!(assign_win.model_id, "deepseek-v4.1-flash");
        assert_eq!(assign_win.reasoning_effort, "high");
        assert_eq!(assign_win.source_tier, "project_assignment_override");

        let emp_win = resolve_model_settings(
            None,
            None,
            None,
            None,
            "openai-codex",
            "gpt-6.1-sol",
            "medium",
            Some("inferhub"),
            Some("kimi-k3.1-pro"),
        );
        assert_eq!(emp_win.provider_id, "openai-codex");
        assert_eq!(emp_win.model_id, "gpt-6.1-sol");
        assert_eq!(emp_win.source_tier, "employee_default");

        let proj_win = resolve_model_settings(
            None,
            None,
            None,
            None,
            "",
            "",
            "",
            Some("inferhub"),
            Some("kimi-k3.1-pro"),
        );
        assert_eq!(proj_win.provider_id, "inferhub");
        assert_eq!(proj_win.model_id, "kimi-k3.1-pro");
        assert_eq!(proj_win.source_tier, "project_default");
    }

    #[test]
    fn same_employee_can_hold_multiple_independent_runs_with_isolated_sessions() {
        let (_dir, mut ledger) = setup_ledger();
        let t1 = ledger
            .create_task(TaskInput {
                project_id: "p-iso".to_string(),
                goal_version_id: None,
                origin: "cli".to_string(),
                request_hash: Some("multi-1".to_string()),
                title: "Task 1".to_string(),
                description: "First parallel unit".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("t1");
        let t2 = ledger
            .create_task(TaskInput {
                project_id: "p-iso".to_string(),
                goal_version_id: None,
                origin: "cli".to_string(),
                request_hash: Some("multi-2".to_string()),
                title: "Task 2".to_string(),
                description: "Second parallel unit".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("t2");
        ledger.run_council(&t1.id, FixtureMode::Agree).expect("c1");
        ledger.run_council(&t2.id, FixtureMode::Agree).expect("c2");

        let r1 = ledger
            .create_isolated_run(IsolatedRunInput {
                task_id: t1.id.clone(),
                employee_id: "emp-a".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt-1".to_string(),
                worktree_path: "/tmp/wt-1".to_string(),
                branch_name: "codex/wt-1".to_string(),
                base_commit: "abc1234".to_string(),
            })
            .expect("r1");
        let r2 = ledger
            .create_isolated_run(IsolatedRunInput {
                task_id: t2.id.clone(),
                employee_id: "emp-a".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: Some("high".to_string()),
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt-2".to_string(),
                worktree_path: "/tmp/wt-2".to_string(),
                branch_name: "codex/wt-2".to_string(),
                base_commit: "abc1234".to_string(),
            })
            .expect("r2");

        assert_ne!(r1.id, r2.id);
        let m1: Value = serde_json::from_str(&r1.workspace_metadata_json).expect("m1");
        let m2: Value = serde_json::from_str(&r2.workspace_metadata_json).expect("m2");
        assert_ne!(m1["session_id"], m2["session_id"]);
        assert_ne!(m1["worktree_id"], m2["worktree_id"]);
        assert!(m2["event_cursor"].as_i64().unwrap() > m1["event_cursor"].as_i64().unwrap());
        assert_eq!(
            ledger.list_runs_for_employee("emp-a").expect("runs").len(),
            2
        );
    }

    #[test]
    fn handover_preserves_old_run_and_links_new_run_after_acceptance() {
        let (_dir, mut ledger) = setup_ledger();
        let t1 = ledger
            .create_task(TaskInput {
                project_id: "p-iso".to_string(),
                goal_version_id: None,
                origin: "cli".to_string(),
                request_hash: Some("ho-1".to_string()),
                title: "Handover Task".to_string(),
                description: "Transfer work cleanly".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("t1");
        ledger.run_council(&t1.id, FixtureMode::Agree).expect("c1");
        let r1 = ledger
            .create_isolated_run(IsolatedRunInput {
                task_id: t1.id.clone(),
                employee_id: "emp-a".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt-ho".to_string(),
                worktree_path: "/tmp/wt-ho".to_string(),
                branch_name: "codex/wt-ho".to_string(),
                base_commit: "deadbeef".to_string(),
            })
            .expect("r1");
        let art = ledger
            .create_artifact(ArtifactInput {
                run_id: r1.id.clone(),
                fixture_payload: json!({ "partial": true }),
                test_command: "cargo test".to_string(),
                test_exit_code: 1,
                test_output: "1 failing".to_string(),
            })
            .expect("art");

        let ho = ledger
            .create_handover(HandoverCreateInput {
                from_run_id: r1.id.clone(),
                to_employee_id: "emp-b".to_string(),
                pending_items: vec!["fix edge case test".to_string()],
                failure_reason: Some("assertion mismatch".to_string()),
                next_command: "cargo test --locked".to_string(),
            })
            .expect("handover");
        assert_eq!(ho.status, "pending_acceptance");
        assert_eq!(ho.last_artifact_id.as_deref(), Some(art.id.as_str()));
        assert_eq!(
            ho.last_artifact_hash.as_deref(),
            Some(art.diff_hash.as_str())
        );
        assert_eq!(
            ledger.get_run(&r1.id).expect("r1").unwrap().state,
            "handed_over"
        );

        let wrong_actor = ledger.accept_handover(HandoverAcceptInput {
            handover_id: ho.id.clone(),
            actor: "emp-a".to_string(),
            acceptance_note: "unauthorized".to_string(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
        });
        assert!(matches!(wrong_actor, Err(CoreError::PolicyBlocked(_))));

        let accepted = ledger
            .accept_handover(HandoverAcceptInput {
                handover_id: ho.id.clone(),
                actor: "emp-b".to_string(),
                acceptance_note: "Package verified, continuing test fix".to_string(),
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("accepted");
        assert_eq!(accepted.handover.status, "accepted");
        assert_eq!(
            accepted.new_run.parent_run_id.as_deref(),
            Some(r1.id.as_str())
        );
        assert_eq!(accepted.new_run.employee_id, "emp-b");
        assert_eq!(accepted.new_run.resolved_model_id, "deepseek-v4.1-flash");
        // Old artifact preserved untouched
        assert_eq!(
            ledger.list_artifacts_for_run(&r1.id).expect("arts").len(),
            1
        );
    }

    #[test]
    fn merge_queue_requires_pass_review_and_explicit_human_approval_before_merged() {
        let (_dir, mut ledger) = setup_ledger();
        let t1 = ledger
            .create_task(TaskInput {
                project_id: "p-iso".to_string(),
                goal_version_id: None,
                origin: "cli".to_string(),
                request_hash: Some("mq-1".to_string()),
                title: "Merge Queue Task".to_string(),
                description: "Verify human merge gate".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("t1");
        ledger.run_council(&t1.id, FixtureMode::Agree).expect("c1");
        let r1 = ledger
            .create_isolated_run(IsolatedRunInput {
                task_id: t1.id.clone(),
                employee_id: "emp-a".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt-mq".to_string(),
                worktree_path: "/tmp/wt-mq".to_string(),
                branch_name: "codex/wt-mq".to_string(),
                base_commit: "1234567".to_string(),
            })
            .expect("r1");

        // Cannot enqueue before passing review
        assert!(ledger.enqueue_for_merge(&r1.id).is_err());

        let art = ledger
            .create_artifact(ArtifactInput {
                run_id: r1.id.clone(),
                fixture_payload: json!({ "ok": true }),
                test_command: "cargo test --locked".to_string(),
                test_exit_code: 0,
                test_output: "all passed".to_string(),
            })
            .expect("art");
        ledger
            .create_review(ReviewInput {
                run_id: r1.id.clone(),
                artifact_id: art.id.clone(),
                verdict: "pass".to_string(),
                reviewer: "elvin".to_string(),
                checked_artifact_hash: Some(art.diff_hash.clone()),
            })
            .expect("review");

        let queued = ledger.enqueue_for_merge(&r1.id).expect("enqueue");
        assert_eq!(queued.status, "queued");
        assert_eq!(queued.policy_state, "approval_pending");

        // Cannot record merge before explicit human approval
        let premature = ledger.record_human_merge(&queued.id, "abcdef1234", "operator");
        assert!(matches!(premature, Err(CoreError::PolicyBlocked(_))));

        // Auto actor cannot approve
        assert!(matches!(
            ledger.approve_merge_queue_item(&queued.id, "auto"),
            Err(CoreError::PolicyBlocked(_))
        ));

        let approved = ledger
            .approve_merge_queue_item(&queued.id, "operator")
            .expect("approve");
        assert_eq!(approved.status, "approved_for_human_merge");

        let merged = ledger
            .record_human_merge(&queued.id, "abcdef123456", "operator")
            .expect("record merge");
        assert_eq!(merged.status, "merged");
        assert_eq!(ledger.get_run(&r1.id).unwrap().unwrap().state, "merged");
        assert_eq!(ledger.get_task(&t1.id).unwrap().unwrap().state, "completed");
    }

    #[test]
    fn clear_project_assignment_and_clear_all_unassign_cleanly() {
        let (_dir, mut ledger) = setup_ledger();
        ledger
            .init_project(ProjectInput {
                project_id: Some("p-iso-2".to_string()),
                name: "Isolation Project 2".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/iso-2".to_string(),
                summary: "Project 2".to_string(),
                objective: "Verify clear all".to_string(),
                scope: vec!["v2/**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec![],
            })
            .expect("project 2");

        for pid in ["p-iso", "p-iso-2"] {
            ledger
                .create_project_assignment(ProjectAssignmentInput {
                    project_id: pid.to_string(),
                    task_id: None,
                    employee_id: "emp-a".to_string(),
                    reviewer: "elvin".to_string(),
                    scope: vec!["**".to_string()],
                    provider_override: None,
                    model_override: None,
                    reasoning_override: None,
                })
                .expect("assign");
        }
        // Re-assigning supersedes the prior project-level assignment cleanly.
        ledger
            .create_project_assignment(ProjectAssignmentInput {
                project_id: "p-iso".to_string(),
                task_id: None,
                employee_id: "emp-b".to_string(),
                reviewer: "elvin".to_string(),
                scope: vec!["**".to_string()],
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("reassign");
        assert_eq!(
            ledger
                .get_active_assignment("p-iso", None)
                .unwrap()
                .unwrap()
                .employee_id,
            "emp-b"
        );
        let active_p1: Vec<_> = ledger
            .list_project_assignments(Some("p-iso"))
            .unwrap()
            .into_iter()
            .filter(|a| a.status == "active" && a.task_id.is_none())
            .collect();
        assert_eq!(active_p1.len(), 1);

        let cleared_one = ledger
            .clear_project_assignment("p-iso", "ceo")
            .expect("clear p-iso");
        assert_eq!(cleared_one, 1);
        assert!(ledger
            .get_active_assignment("p-iso", None)
            .unwrap()
            .is_none());
        assert!(ledger
            .get_active_assignment("p-iso-2", None)
            .unwrap()
            .is_some());

        let cleared_all = ledger
            .clear_all_project_assignments("ceo")
            .expect("clear all");
        assert_eq!(cleared_all, 1);
        assert!(ledger
            .get_active_assignment("p-iso-2", None)
            .unwrap()
            .is_none());
    }

    #[test]
    fn reject_merge_queue_item_requires_human_actor_and_records_audit_event() {
        let (_dir, mut ledger) = setup_ledger();
        let t1 = ledger
            .create_task(TaskInput {
                project_id: "p-iso".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                request_hash: Some("mq-reject-1".to_string()),
                title: "Old merge queue".to_string(),
                description: "Verify human reject gate".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("t1");
        ledger.run_council(&t1.id, FixtureMode::Agree).expect("c1");
        let r1 = ledger
            .create_isolated_run(IsolatedRunInput {
                task_id: t1.id.clone(),
                employee_id: "emp-a".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt-rej".to_string(),
                worktree_path: "/tmp/wt-rej".to_string(),
                branch_name: "codex/v2-worker/old".to_string(),
                base_commit: "1234567".to_string(),
            })
            .expect("r1");
        let art = ledger
            .create_artifact(ArtifactInput {
                run_id: r1.id.clone(),
                fixture_payload: json!({ "ok": true }),
                test_command: "cargo test --locked".to_string(),
                test_exit_code: 0,
                test_output: "all passed".to_string(),
            })
            .expect("art");
        ledger
            .create_review(ReviewInput {
                run_id: r1.id.clone(),
                artifact_id: art.id.clone(),
                verdict: "pass".to_string(),
                reviewer: "elvin".to_string(),
                checked_artifact_hash: Some(art.diff_hash.clone()),
            })
            .expect("review");
        let queued = ledger.enqueue_for_merge(&r1.id).expect("enqueue");
        let mq_id = queued.id.as_str();

        // Automated/non-human actors are rejected with PolicyBlocked.
        for bad in ["", "worker", "auto", "elvin", "ceo-standing-approval"] {
            let err = ledger
                .reject_merge_queue_item(mq_id, bad, Some("stale"))
                .expect_err("non-human actor must be blocked");
            assert!(matches!(err, CoreError::PolicyBlocked(_)));
        }

        // Explicit human actor succeeds and writes an audit event in the same transaction.
        let rejected = ledger
            .reject_merge_queue_item(mq_id, "ceo", Some("구버전 중복 대기열 폐기"))
            .expect("human reject");
        assert_eq!(rejected.status, "rejected");
        assert_eq!(
            ledger.get_run(&r1.id).expect("run").unwrap().state,
            "rejected"
        );

        let ev_count: i64 = ledger
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM events WHERE aggregate_id = ?1 AND event_type = 'merge_queue_rejected' AND actor = 'ceo'",
                params![mq_id],
                |r| r.get(0),
            )
            .expect("audit event count");
        assert_eq!(ev_count, 1);

        // Rejecting again fails cleanly with InvalidState.
        let dup_err = ledger
            .reject_merge_queue_item(mq_id, "ceo", None)
            .expect_err("already rejected");
        assert!(matches!(dup_err, CoreError::InvalidState(_)));
    }

    #[test]
    fn create_project_assignment_rejects_ghost_archived_and_inactive_employees() {
        let (_dir, mut ledger) = setup_ledger();
        for (id, name, availability) in [
            ("div4-ghost", "구형 4본부 유령", "available"),
            ("unassigned-dev", "미배정 자리", "available"),
            ("standby-emp", "대기 직원", "standby"),
            ("paused-emp", "쉬는 직원", "paused"),
            ("archived-emp", "숨김 직원", "available"),
        ] {
            ledger
                .seed_employee(crate::core::EmployeeInput {
                    employee_id: id.into(),
                    display_name: name.into(),
                    default_provider: "gemini-cli".into(),
                    default_model_id: "gemini-4-neon".into(),
                    default_reasoning_effort: "medium".into(),
                    capabilities: vec![],
                    availability: availability.into(),
                })
                .expect("seed emp");
        }
        ledger
            .archive_employee("archived-emp", "ceo")
            .expect("archive emp");

        for bad_id in [
            "div4-ghost",
            "unassigned-dev",
            "standby-emp",
            "paused-emp",
            "archived-emp",
        ] {
            let err = ledger
                .create_project_assignment(ProjectAssignmentInput {
                    project_id: "p-iso".to_string(),
                    task_id: None,
                    employee_id: bad_id.to_string(),
                    reviewer: "elvin".to_string(),
                    scope: vec!["**".to_string()],
                    provider_override: None,
                    model_override: None,
                    reasoning_override: None,
                })
                .expect_err("ghost/inactive/archived employee must be blocked");
            assert!(
                matches!(err, CoreError::InvalidState(_)),
                "expected InvalidState for {bad_id}, got {err:?}"
            );
        }
    }
}
