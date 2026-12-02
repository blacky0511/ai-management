//! Gate C minimal single Worker Run execution with real Git Worktree isolation.

use crate::core::{
    now, ArtifactRecord, AssignmentSnapshotRecord, Ledger, ReviewInput, ReviewRecord, RunRecord,
    WorkerArtifactInput, WorkerRunInput,
};
use crate::errors::{CoreError, CoreResult};
use crate::isolation::{ToolExecutionInput, WorktreeInput};
use crate::providers::{
    redact_diagnostic_text, ExecutionMode, ModelProvider, ModelRequest, ModelResponseStatus,
    ProviderError, TimeoutOverrides, TimeoutPolicy,
};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct WorkerRunRequest {
    pub task_id: String,
    pub employee_id: Option<String>,
    pub provider_override: Option<String>,
    pub model_override: Option<String>,
    pub reasoning_override: Option<String>,
    pub reviewer: String,
    pub enforce_v2_only: bool,
    pub run_cargo_checks: bool,
    pub cleanup_worktree: bool,
    pub enqueue_merge_queue: bool,
    pub cargo_target_dir: Option<PathBuf>,
}

impl WorkerRunRequest {
    pub fn for_task(task_id: impl Into<String>) -> Self {
        Self {
            task_id: task_id.into(),
            employee_id: None,
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            reviewer: "gate-c-verifier".to_string(),
            enforce_v2_only: true,
            run_cargo_checks: true,
            cleanup_worktree: true,
            enqueue_merge_queue: false,
            cargo_target_dir: None,
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct WorkerExecutionContext {
    pub project_id: String,
    pub goal_version_id: String,
    pub task_id: String,
    pub run_id: String,
    pub employee_id: String,
    pub provider_id: String,
    pub model_id: String,
    pub execution_mode: ExecutionMode,
    pub worktree_id: String,
    pub base_commit: String,
}

#[derive(Debug, Clone)]
pub struct WorkerExecutionOutput {
    pub summary: String,
}

#[derive(Debug, Clone)]
pub enum WorkerFailure {
    Failed(String),
    Blocked(String),
}

pub trait WorkerExecutor {
    fn execute(
        &self,
        worktree_dir: &Path,
        context: &WorkerExecutionContext,
    ) -> Result<WorkerExecutionOutput, WorkerFailure>;
}

/// Deterministic Gate C first worker task: appends 1 deterministic Provider contract
/// unit test inside `v2/src/providers/mod.rs` in the isolated worktree.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProviderContractTestWorker;

const GATE_C_TEST_FN_NAME: &str = "gate_c_worker_verifies_frozen_provider_contract";

const GATE_C_PROVIDER_CONTRACT_TEST: &str = r#"
    #[test]
    fn gate_c_worker_verifies_frozen_provider_contract() {
        assert_eq!(ExecutionMode::CouncilReview.as_str(), "council_review");
        assert_eq!(ExecutionMode::WorkerExecution.as_str(), "worker_execution");
        let policy = TimeoutPolicy::default();
        let none = TimeoutOverrides::default();
        assert_eq!(
            policy.resolve("openai-codex", Some("gpt-6.1-sol"), &none),
            90
        );
        assert_eq!(
            policy.resolve("inferhub", Some("deepseek-v4.1-flash"), &none),
            60
        );
        assert_eq!(
            policy.resolve("inferhub", Some("kimi-k3.1-pro"), &none),
            120
        );
        let override_180 = TimeoutOverrides {
            profile_timeout_seconds: Some(180),
            ..TimeoutOverrides::default()
        };
        assert_eq!(
            policy.resolve("inferhub", Some("kimi-k3.1-pro"), &override_180),
            180
        );
    }
"#;

impl WorkerExecutor for ProviderContractTestWorker {
    fn execute(
        &self,
        worktree_dir: &Path,
        context: &WorkerExecutionContext,
    ) -> Result<WorkerExecutionOutput, WorkerFailure> {
        if context.execution_mode != ExecutionMode::WorkerExecution {
            return Err(WorkerFailure::Blocked(
                "worker executor refuses non-WorkerExecution mode".to_string(),
            ));
        }
        let target = worktree_dir
            .join("v2")
            .join("src")
            .join("providers")
            .join("mod.rs");
        let source = fs::read_to_string(&target).map_err(|err| {
            WorkerFailure::Failed(format!("failed to read {}: {err}", target.display()))
        })?;
        if source.contains(GATE_C_TEST_FN_NAME) {
            return Err(WorkerFailure::Blocked(format!(
                "test {GATE_C_TEST_FN_NAME} already exists in {}",
                target.display()
            )));
        }
        let Some(insert_pos) = source.rfind('}') else {
            return Err(WorkerFailure::Failed(
                "could not locate closing brace of tests module in v2/src/providers/mod.rs"
                    .to_string(),
            ));
        };
        let mut updated = String::with_capacity(source.len() + GATE_C_PROVIDER_CONTRACT_TEST.len());
        updated.push_str(&source[..insert_pos]);
        updated.push_str(GATE_C_PROVIDER_CONTRACT_TEST);
        updated.push_str(&source[insert_pos..]);
        fs::write(&target, updated).map_err(|err| {
            WorkerFailure::Failed(format!("failed to write {}: {err}", target.display()))
        })?;
        Ok(WorkerExecutionOutput {
            summary: format!(
                "Added deterministic provider contract test {GATE_C_TEST_FN_NAME} in v2/src/providers/mod.rs"
            ),
        })
    }
}

/// Phase 3 (Gate D) live/provider-backed WorkerExecutor.
/// Uses `ExecutionMode::WorkerExecution` bound strictly to the isolated `worktree_dir`,
/// enforces layered `TimeoutPolicy`, and performs zero auto-retry or model fallback.
pub struct ProviderWorkerExecutor<'a, P: ModelProvider + ?Sized> {
    pub provider: &'a P,
    pub task_instruction: String,
    pub timeout_overrides: TimeoutOverrides,
}

impl<'a, P: ModelProvider + ?Sized> ProviderWorkerExecutor<'a, P> {
    pub fn new(provider: &'a P, task_instruction: impl Into<String>) -> Self {
        Self {
            provider,
            task_instruction: task_instruction.into(),
            timeout_overrides: TimeoutOverrides::from_env(),
        }
    }
}

impl<P: ModelProvider + ?Sized> WorkerExecutor for ProviderWorkerExecutor<'_, P> {
    fn execute(
        &self,
        worktree_dir: &Path,
        context: &WorkerExecutionContext,
    ) -> Result<WorkerExecutionOutput, WorkerFailure> {
        if context.execution_mode != ExecutionMode::WorkerExecution {
            return Err(WorkerFailure::Blocked(
                "provider worker executor refuses non-WorkerExecution mode".to_string(),
            ));
        }
        let policy = TimeoutPolicy::default();
        let timeout_seconds = policy.resolve(
            &context.provider_id,
            Some(&context.model_id),
            &self.timeout_overrides,
        );
        let system_prompt = format!(
            "You are V2 Worker {} operating in ExecutionMode::WorkerExecution inside isolated worktree {}. \
             Modify ONLY files under v2/**. Never commit, push, or merge main. Return a brief summary of edits.",
            context.employee_id,
            context.worktree_id
        );
        let user_prompt = format!(
            "Project: {}\nGoal Version: {}\nTask: {}\nRun: {}\nInstruction:\n{}",
            context.project_id,
            context.goal_version_id,
            context.task_id,
            context.run_id,
            self.task_instruction
        );
        let frozen_packet_hash = sha256_hex(&format!("{system_prompt}\n{user_prompt}"));
        let request = ModelRequest {
            provider_id: context.provider_id.clone(),
            model_id: context.model_id.clone(),
            system_prompt,
            user_prompt,
            frozen_packet_hash,
            timeout_seconds,
            execution_mode: ExecutionMode::WorkerExecution,
            metadata: json!({
                "working_dir": worktree_dir.display().to_string(),
                "project_id": context.project_id,
                "goal_version_id": context.goal_version_id,
                "task_id": context.task_id,
                "run_id": context.run_id,
                "worktree_id": context.worktree_id
            }),
        };

        let response = self.provider.complete(&request);
        match response.status {
            ModelResponseStatus::Succeeded => {
                let summary = redact_diagnostic_text(&response.text)
                    .unwrap_or_else(|| "provider worker completed".to_string());
                let clipped: String = summary.chars().take(400).collect();
                Ok(WorkerExecutionOutput {
                    summary: format!(
                        "provider={} model={} identity={} latency_ms={} summary={}",
                        response.provider_id,
                        response.requested_model_id,
                        response.model_identity_status.as_str(),
                        response.latency_ms,
                        clipped
                    ),
                })
            }
            ModelResponseStatus::Blocked | ModelResponseStatus::Drift => {
                let msg = response.error_message.unwrap_or_else(|| {
                    response
                        .error_type
                        .map(|e| e.as_str().to_string())
                        .unwrap_or_else(|| "provider blocked worker run".to_string())
                });
                Err(WorkerFailure::Blocked(msg))
            }
            ModelResponseStatus::Failed => {
                let is_timeout = response.error_type == Some(ProviderError::Timeout);
                let msg = response.error_message.unwrap_or_else(|| {
                    response
                        .error_type
                        .map(|e| e.as_str().to_string())
                        .unwrap_or_else(|| "provider worker failed".to_string())
                });
                if is_timeout {
                    Err(WorkerFailure::Blocked(format!(
                        "timeout after {timeout_seconds}s: {msg}"
                    )))
                } else {
                    Err(WorkerFailure::Failed(msg))
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct VerificationCommandResult {
    pub command: String,
    pub exit_code: i64,
    pub passed: bool,
    pub output_hash: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkerRunReport {
    pub project_id: String,
    pub goal_version_id: String,
    pub task_id: String,
    pub employee_id: String,
    pub run: RunRecord,
    pub assignment_snapshot: AssignmentSnapshotRecord,
    pub execution_mode: String,
    pub worktree_id: String,
    pub worktree_path: String,
    pub branch_name: String,
    pub base_commit: String,
    pub worktree_isolated: bool,
    pub main_branch_unchanged: bool,
    pub changed_files: Vec<String>,
    pub artifact: Option<ArtifactRecord>,
    pub review: Option<ReviewRecord>,
    pub verification_checks: Vec<VerificationCommandResult>,
    pub final_state: String,
    pub approval_state: String,
    pub auto_merge_count: usize,
    pub push_count: usize,
    pub execution_summary: Option<String>,
    pub failure_reason: Option<String>,
}

pub fn execute_single_worker_run(
    ledger: &mut Ledger,
    request: &WorkerRunRequest,
    executor: &dyn WorkerExecutor,
) -> CoreResult<WorkerRunReport> {
    let task = ledger
        .get_task(&request.task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {}", request.task_id)))?;
    let project = ledger
        .get_project(&task.project_id)?
        .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;

    let employee = match request.employee_id.as_deref() {
        Some(employee_id) => ledger
            .get_employee(employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {employee_id}")))?,
        None => ledger.select_unassigned_employee()?.ok_or_else(|| {
            CoreError::InvalidState("no available unassigned employee found".to_string())
        })?,
    };

    let repo_root = PathBuf::from(&project.repository_root);
    let base_commit = resolve_base_commit(&repo_root, &project.base_branch)?;
    let main_status_before = git_status_porcelain(&repo_root)?;

    let worktree_id = Uuid::new_v4().simple().to_string()[..12].to_string();
    let branch_name = format!("codex/v2-worker/{worktree_id}");
    let worktree_path = std::env::temp_dir().join(format!("v2-worker-wt-{worktree_id}"));
    create_git_worktree(&repo_root, &worktree_path, &branch_name, &base_commit)?;

    let worktree_guard = WorktreeCleanupGuard {
        repo_root: repo_root.clone(),
        worktree_path: worktree_path.clone(),
        branch_name: branch_name.clone(),
        cleanup: request.cleanup_worktree,
    };

    let worktree_isolated =
        verify_worktree_isolation(&repo_root, &worktree_path, &branch_name, &base_commit)?;

    let (run, assignment_snapshot) = ledger.create_worker_run(WorkerRunInput {
        task_id: task.id.clone(),
        employee_id: employee.id.clone(),
        provider_override: request.provider_override.clone(),
        model_override: request.model_override.clone(),
        reasoning_override: request.reasoning_override.clone(),
        execution_mode: ExecutionMode::WorkerExecution.as_str().to_string(),
        worktree_id: worktree_id.clone(),
        worktree_path: worktree_path.display().to_string(),
        branch_name: branch_name.clone(),
        base_commit: base_commit.clone(),
    })?;

    ledger.record_worktree(WorktreeInput {
        id: worktree_id.clone(),
        project_id: project.id.clone(),
        task_id: task.id.clone(),
        run_id: Some(run.id.clone()),
        repository_root: project.repository_root.clone(),
        base_commit: base_commit.clone(),
        branch_name: branch_name.clone(),
        worktree_path: worktree_path.display().to_string(),
        lifecycle_state: "active".to_string(),
    })?;

    if !worktree_isolated {
        let reason = "worktree failed isolation verification against repository root".to_string();
        let blocked_run = ledger.fail_or_block_run(&run.id, "blocked", &reason)?;
        let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "blocked");
        let main_unchanged = verify_main_unchanged(
            &repo_root,
            &project.base_branch,
            &base_commit,
            &main_status_before,
        )?;
        drop(worktree_guard);
        if request.cleanup_worktree {
            let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "cleaned");
        }
        return Ok(build_failure_report(
            &project.id,
            &task.goal_version_id,
            &task.id,
            &employee.id,
            blocked_run,
            assignment_snapshot,
            worktree_id,
            worktree_path,
            branch_name,
            base_commit,
            false,
            main_unchanged,
            Vec::new(),
            None,
            Vec::new(),
            reason,
        ));
    }

    let exec_context = WorkerExecutionContext {
        project_id: project.id.clone(),
        goal_version_id: task.goal_version_id.clone(),
        task_id: task.id.clone(),
        run_id: run.id.clone(),
        employee_id: employee.id.clone(),
        provider_id: run.resolved_provider.clone(),
        model_id: run.resolved_model_id.clone(),
        execution_mode: ExecutionMode::WorkerExecution,
        worktree_id: worktree_id.clone(),
        base_commit: base_commit.clone(),
    };

    let exec_output = match executor.execute(&worktree_path, &exec_context) {
        Ok(output) => output,
        Err(failure) => {
            let (terminal_state, raw_reason) = match failure {
                WorkerFailure::Failed(msg) => ("failed", msg),
                WorkerFailure::Blocked(msg) => ("blocked", msg),
            };
            let safe_reason = redact_diagnostic_text(&raw_reason)
                .unwrap_or_else(|| "worker execution failed".to_string());
            let failed_run = ledger.fail_or_block_run(&run.id, terminal_state, &safe_reason)?;
            let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), terminal_state);
            let main_unchanged = verify_main_unchanged(
                &repo_root,
                &project.base_branch,
                &base_commit,
                &main_status_before,
            )?;
            drop(worktree_guard);
            if request.cleanup_worktree {
                let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "cleaned");
            }
            return Ok(build_failure_report(
                &project.id,
                &task.goal_version_id,
                &task.id,
                &employee.id,
                failed_run,
                assignment_snapshot,
                worktree_id,
                worktree_path,
                branch_name,
                base_commit,
                worktree_isolated,
                main_unchanged,
                Vec::new(),
                None,
                Vec::new(),
                safe_reason,
            ));
        }
    };

    let changed_files = collect_changed_files(&worktree_path)?;
    if changed_files.is_empty() {
        let reason = "worker produced no file changes inside worktree".to_string();
        let failed_run = ledger.fail_or_block_run(&run.id, "failed", &reason)?;
        let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "failed");
        let main_unchanged = verify_main_unchanged(
            &repo_root,
            &project.base_branch,
            &base_commit,
            &main_status_before,
        )?;
        drop(worktree_guard);
        if request.cleanup_worktree {
            let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "cleaned");
        }
        return Ok(build_failure_report(
            &project.id,
            &task.goal_version_id,
            &task.id,
            &employee.id,
            failed_run,
            assignment_snapshot,
            worktree_id,
            worktree_path,
            branch_name,
            base_commit,
            worktree_isolated,
            main_unchanged,
            changed_files,
            None,
            Vec::new(),
            reason,
        ));
    }

    if request.enforce_v2_only {
        let out_of_scope: Vec<String> = changed_files
            .iter()
            .filter(|path| !path.starts_with("v2/"))
            .cloned()
            .collect();
        if !out_of_scope.is_empty() {
            let reason = format!(
                "worker modified files outside v2/**: {}",
                out_of_scope.join(", ")
            );
            let blocked_run = ledger.fail_or_block_run(&run.id, "blocked", &reason)?;
            let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "blocked");
            let main_unchanged = verify_main_unchanged(
                &repo_root,
                &project.base_branch,
                &base_commit,
                &main_status_before,
            )?;
            drop(worktree_guard);
            if request.cleanup_worktree {
                let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "cleaned");
            }
            return Ok(build_failure_report(
                &project.id,
                &task.goal_version_id,
                &task.id,
                &employee.id,
                blocked_run,
                assignment_snapshot,
                worktree_id,
                worktree_path,
                branch_name,
                base_commit,
                worktree_isolated,
                main_unchanged,
                changed_files,
                None,
                Vec::new(),
                reason,
            ));
        }
    }

    let verify_started = now();
    let (verification_checks, all_checks_passed, combined_summary) = if request.run_cargo_checks {
        run_v2_cargo_verification_gate(&worktree_path, request.cargo_target_dir.as_deref())?
    } else {
        (
            vec![VerificationCommandResult {
                command: "verification_skipped_in_unit_fixture".to_string(),
                exit_code: 0,
                passed: true,
                output_hash: sha256_hex("ok"),
            }],
            true,
            "verification_skipped_in_unit_fixture: exit=0".to_string(),
        )
    };
    let verify_finished = now();

    let patch_hash = compute_worktree_patch_hash(&worktree_path, &changed_files)?;
    let test_command = verification_checks
        .iter()
        .map(|check| check.command.as_str())
        .collect::<Vec<_>>()
        .join(" && ");
    let aggregate_exit_code = if all_checks_passed {
        0
    } else {
        verification_checks
            .iter()
            .find(|check| !check.passed)
            .map(|check| check.exit_code)
            .unwrap_or(1)
    };

    let artifact = ledger.create_worker_artifact(WorkerArtifactInput {
        run_id: run.id.clone(),
        patch_hash,
        changed_files: changed_files.clone(),
        base_commit: base_commit.clone(),
        worktree_id: worktree_id.clone(),
        worktree_path: worktree_path.display().to_string(),
        execution_mode: ExecutionMode::WorkerExecution.as_str().to_string(),
        test_command,
        test_exit_code: aggregate_exit_code,
        test_output_summary: combined_summary,
        verification_checks: json!(verification_checks),
    })?;

    for check in &verification_checks {
        ledger.record_tool_execution(ToolExecutionInput {
            tool_name: "cargo_verification_gate".to_string(),
            command_text: check.command.clone(),
            actor: employee.id.clone(),
            project_id: project.id.clone(),
            task_id: Some(task.id.clone()),
            run_id: Some(run.id.clone()),
            goal_version_id: task.goal_version_id.clone(),
            requested_scope: "v2/**".to_string(),
            started_at: verify_started.clone(),
            finished_at: verify_finished.clone(),
            exit_status: check.exit_code,
            output_hash: check.output_hash.clone(),
            artifact_ref: Some(artifact.id.clone()),
        })?;
    }

    if !all_checks_passed {
        let failed_cmd = verification_checks
            .iter()
            .find(|check| !check.passed)
            .map(|check| format!("{} (exit {})", check.command, check.exit_code))
            .unwrap_or_else(|| "verification gate failed".to_string());
        let reason = format!("worker verification gate failed: {failed_cmd}");
        let failed_run = ledger.fail_or_block_run(&run.id, "failed", &reason)?;
        let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "failed");
        let main_unchanged = verify_main_unchanged(
            &repo_root,
            &project.base_branch,
            &base_commit,
            &main_status_before,
        )?;
        drop(worktree_guard);
        if request.cleanup_worktree {
            let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "cleaned");
        }
        return Ok(build_failure_report(
            &project.id,
            &task.goal_version_id,
            &task.id,
            &employee.id,
            failed_run,
            assignment_snapshot,
            worktree_id,
            worktree_path,
            branch_name,
            base_commit,
            worktree_isolated,
            main_unchanged,
            changed_files,
            Some(artifact),
            verification_checks,
            reason,
        ));
    }

    let review = ledger.create_review(ReviewInput {
        run_id: run.id.clone(),
        artifact_id: artifact.id.clone(),
        verdict: "pass".to_string(),
        reviewer: request.reviewer.clone(),
        checked_artifact_hash: Some(artifact.diff_hash.clone()),
    })?;

    if request.enqueue_merge_queue {
        ledger.enqueue_for_merge(&run.id)?;
    }
    let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "verified");

    let final_run = ledger
        .get_run(&run.id)?
        .ok_or_else(|| CoreError::NotFound(format!("run {} after review", run.id)))?;
    let main_unchanged = verify_main_unchanged(
        &repo_root,
        &project.base_branch,
        &base_commit,
        &main_status_before,
    )?;

    drop(worktree_guard);
    if request.cleanup_worktree {
        let _ = ledger.update_worktree_state(&worktree_id, Some(&run.id), "cleaned");
    }

    Ok(WorkerRunReport {
        project_id: project.id,
        goal_version_id: task.goal_version_id,
        task_id: task.id,
        employee_id: employee.id,
        final_state: final_run.state.clone(),
        approval_state: final_run.policy_state.clone(),
        run: final_run,
        assignment_snapshot,
        execution_mode: ExecutionMode::WorkerExecution.as_str().to_string(),
        worktree_id,
        worktree_path: worktree_path.display().to_string(),
        branch_name,
        base_commit,
        worktree_isolated,
        main_branch_unchanged: main_unchanged,
        changed_files,
        artifact: Some(artifact),
        review: Some(review),
        verification_checks,
        auto_merge_count: 0,
        push_count: 0,
        execution_summary: Some(exec_output.summary),
        failure_reason: None,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_failure_report(
    project_id: &str,
    goal_version_id: &str,
    task_id: &str,
    employee_id: &str,
    run: RunRecord,
    assignment_snapshot: AssignmentSnapshotRecord,
    worktree_id: String,
    worktree_path: PathBuf,
    branch_name: String,
    base_commit: String,
    worktree_isolated: bool,
    main_branch_unchanged: bool,
    changed_files: Vec<String>,
    artifact: Option<ArtifactRecord>,
    verification_checks: Vec<VerificationCommandResult>,
    failure_reason: String,
) -> WorkerRunReport {
    WorkerRunReport {
        project_id: project_id.to_string(),
        goal_version_id: goal_version_id.to_string(),
        task_id: task_id.to_string(),
        employee_id: employee_id.to_string(),
        final_state: run.state.clone(),
        approval_state: run.policy_state.clone(),
        run,
        assignment_snapshot,
        execution_mode: ExecutionMode::WorkerExecution.as_str().to_string(),
        worktree_id,
        worktree_path: worktree_path.display().to_string(),
        branch_name,
        base_commit,
        worktree_isolated,
        main_branch_unchanged,
        changed_files,
        artifact,
        review: None,
        verification_checks,
        auto_merge_count: 0,
        push_count: 0,
        execution_summary: None,
        failure_reason: Some(failure_reason),
    }
}

struct WorktreeCleanupGuard {
    repo_root: PathBuf,
    worktree_path: PathBuf,
    branch_name: String,
    cleanup: bool,
}

impl Drop for WorktreeCleanupGuard {
    fn drop(&mut self) {
        if !self.cleanup {
            return;
        }
        let _ = Command::new("git")
            .arg("-C")
            .arg(&self.repo_root)
            .args(["worktree", "remove", "--force"])
            .arg(&self.worktree_path)
            .output();
        let _ = Command::new("git")
            .arg("-C")
            .arg(&self.repo_root)
            .args(["branch", "-D", &self.branch_name])
            .output();
        let _ = fs::remove_dir_all(&self.worktree_path);
    }
}

fn run_git(dir: &Path, args: &[&str]) -> CoreResult<String> {
    let output = Command::new("git").arg("-C").arg(dir).args(args).output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(CoreError::InvalidState(format!(
            "git {} failed: {}",
            args.join(" "),
            stderr.trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn resolve_base_commit(repo_root: &Path, base_branch: &str) -> CoreResult<String> {
    if let Ok(commit) = run_git(repo_root, &["rev-parse", "--verify", base_branch]) {
        return Ok(commit.trim().to_string());
    }
    let head = run_git(repo_root, &["rev-parse", "--verify", "HEAD"])?;
    Ok(head.trim().to_string())
}

fn git_status_porcelain(repo_root: &Path) -> CoreResult<String> {
    run_git(repo_root, &["status", "--porcelain"])
}

fn create_git_worktree(
    repo_root: &Path,
    worktree_path: &Path,
    branch_name: &str,
    base_commit: &str,
) -> CoreResult<()> {
    let wt_str = worktree_path.to_string_lossy().to_string();
    run_git(
        repo_root,
        &["worktree", "add", "-b", branch_name, &wt_str, base_commit],
    )?;
    Ok(())
}

fn verify_worktree_isolation(
    repo_root: &Path,
    worktree_path: &Path,
    expected_branch: &str,
    expected_commit: &str,
) -> CoreResult<bool> {
    let canon_repo = fs::canonicalize(repo_root)?;
    let canon_wt = fs::canonicalize(worktree_path)?;
    if canon_repo == canon_wt || canon_wt.starts_with(&canon_repo) {
        return Ok(false);
    }
    let current_branch = run_git(worktree_path, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let current_commit = run_git(worktree_path, &["rev-parse", "HEAD"])?;
    Ok(current_branch.trim() == expected_branch && current_commit.trim() == expected_commit)
}

fn verify_main_unchanged(
    repo_root: &Path,
    base_branch: &str,
    expected_base_commit: &str,
    expected_status: &str,
) -> CoreResult<bool> {
    let current_base = resolve_base_commit(repo_root, base_branch)?;
    let current_status = git_status_porcelain(repo_root)?;
    Ok(current_base == expected_base_commit && current_status == expected_status)
}

fn collect_changed_files(worktree_path: &Path) -> CoreResult<Vec<String>> {
    let porcelain = run_git(worktree_path, &["status", "--porcelain"])?;
    let mut files = Vec::new();
    for line in porcelain.lines() {
        if line.len() < 4 {
            continue;
        }
        let raw_path = line[3..].trim().trim_matches('"');
        let normalized = raw_path.replace('\\', "/");
        if !normalized.is_empty() {
            files.push(normalized);
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn compute_worktree_patch_hash(
    worktree_path: &Path,
    changed_files: &[String],
) -> CoreResult<String> {
    let diff = run_git(worktree_path, &["diff", "--no-color"])?;
    let mut hasher = Sha256::new();
    hasher.update(b"DIFF\n");
    hasher.update(diff.as_bytes());
    for file in changed_files {
        let full = worktree_path.join(file);
        if full.is_file() {
            hasher.update(b"\nFILE:");
            hasher.update(file.as_bytes());
            hasher.update(b"\n");
            hasher.update(fs::read(&full)?);
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn run_v2_cargo_verification_gate(
    worktree_path: &Path,
    cargo_target_dir: Option<&Path>,
) -> CoreResult<(Vec<VerificationCommandResult>, bool, String)> {
    let v2_dir = worktree_path.join("v2");
    if !v2_dir.join("Cargo.toml").is_file() {
        return Err(CoreError::InvalidState(format!(
            "worktree missing v2/Cargo.toml at {}",
            v2_dir.display()
        )));
    }
    let steps: [(&str, &[&str]); 4] = [
        ("cargo fmt --check", &["fmt", "--check"]),
        ("cargo check --locked", &["check", "--locked"]),
        ("cargo test --locked", &["test", "--locked"]),
        (
            "cargo clippy --locked --all-targets -- -D warnings",
            &[
                "clippy",
                "--locked",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        ),
    ];

    let mut results = Vec::with_capacity(steps.len());
    let mut summary_lines = Vec::with_capacity(steps.len());
    let mut all_passed = true;

    for (label, args) in steps {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(&v2_dir).args(args);
        if let Some(target_dir) = cargo_target_dir {
            cmd.env("CARGO_TARGET_DIR", target_dir);
        }
        let output = cmd.output()?;
        let code = i64::from(output.status.code().unwrap_or(1));
        let passed = output.status.success();
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let output_hash = sha256_hex(&combined);
        summary_lines.push(format!("{label}: exit={code} hash={output_hash}"));
        results.push(VerificationCommandResult {
            command: label.to_string(),
            exit_code: code,
            passed,
            output_hash,
        });
        if !passed {
            all_passed = false;
            break;
        }
    }

    Ok((results, all_passed, summary_lines.join("\n")))
}

fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EmployeeInput, FixtureMode, ProjectInput, TaskInput};
    use tempfile::TempDir;

    fn create_temp_git_repo_with_v2_stub() -> (TempDir, PathBuf) {
        let dir = TempDir::new().expect("tempdir");
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join("v2/src/providers")).expect("dirs");
        fs::write(
            repo.join("v2/src/providers/mod.rs"),
            "#[cfg(test)]\nmod tests {\n    #[test]\n    fn stub() {}\n}\n",
        )
        .expect("stub");

        run_git(&repo, &["init", "-b", "main"]).expect("git init");
        run_git(&repo, &["config", "user.email", "gate-c@example.local"]).expect("email");
        run_git(&repo, &["config", "user.name", "Gate C Test"]).expect("name");
        run_git(&repo, &["add", "."]).expect("add");
        run_git(&repo, &["commit", "-m", "seed v2 stub"]).expect("commit");
        (dir, repo)
    }

    fn seed_ready_task(ledger: &mut Ledger, repo: &Path) -> (String, String) {
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("gate-c-test-project".to_string()),
                name: "Gate C Test Project".to_string(),
                repository_root: repo.display().to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/v2-gate-c".to_string(),
                summary: "Gate C isolated worker test project".to_string(),
                objective: "Execute one isolated worker run and stop at ready_for_human_merge"
                    .to_string(),
                scope: vec!["v2/src/providers/mod.rs".to_string()],
                prohibited_scope: vec!["main auto-merge".to_string(), "apps/**".to_string()],
                constraints: vec!["v2/** only".to_string(), "single run".to_string()],
                acceptance: vec!["ready_for_human_merge with artifact and review".to_string()],
            })
            .expect("project");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "worker-unassigned-1".to_string(),
                display_name: "Unassigned Rust Worker".to_string(),
                default_provider: "openai-codex".to_string(),
                default_model_id: "gpt-6.1-sol".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec!["rust".to_string(), "v2".to_string()],
                availability: "available".to_string(),
            })
            .expect("employee");
        let task = ledger
            .create_task(TaskInput {
                project_id: project.id.clone(),
                goal_version_id: None,
                origin: "gate-c-test".to_string(),
                request_hash: Some("gate-c-req-1".to_string()),
                title: "Add deterministic provider contract test".to_string(),
                description: "Add 1 deterministic test in v2/src/providers/mod.rs".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        ledger
            .run_council(&task.id, FixtureMode::Agree)
            .expect("council ready");
        assert_eq!(
            ledger.get_task(&task.id).expect("task").unwrap().state,
            "ready"
        );
        (project.id, task.id)
    }

    #[test]
    fn gate_c_single_worker_run_uses_isolated_worktree_and_stops_at_ready_for_human_merge() {
        let (_dir, repo) = create_temp_git_repo_with_v2_stub();
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let (_project_id, task_id) = seed_ready_task(&mut ledger, &repo);
        let base_before = resolve_base_commit(&repo, "main").expect("base");

        let mut req = WorkerRunRequest::for_task(&task_id);
        req.run_cargo_checks = false;
        req.model_override = Some("gpt-6.1-sol".to_string());
        req.reasoning_override = Some("high".to_string());

        let report =
            execute_single_worker_run(&mut ledger, &req, &ProviderContractTestWorker).expect("run");

        assert!(report.worktree_isolated);
        assert!(report.main_branch_unchanged);
        assert_eq!(
            resolve_base_commit(&repo, "main").expect("base"),
            base_before
        );
        assert_eq!(report.execution_mode, "worker_execution");
        assert_eq!(report.employee_id, "worker-unassigned-1");
        assert_eq!(
            report.assignment_snapshot.employee_default_model_id,
            "gpt-6.1-sol"
        );
        assert_eq!(
            report.assignment_snapshot.employee_default_reasoning_effort,
            "medium"
        );
        assert_eq!(
            report.assignment_snapshot.run_resolved_model_id,
            "gpt-6.1-sol"
        );
        assert_eq!(
            report.assignment_snapshot.run_resolved_reasoning_effort,
            "high"
        );
        assert_eq!(
            report.changed_files,
            vec!["v2/src/providers/mod.rs".to_string()]
        );
        assert_eq!(report.final_state, "ready_for_human_merge");
        assert_eq!(report.approval_state, "approval_pending");
        assert_eq!(report.auto_merge_count, 0);
        assert_eq!(report.push_count, 0);
        assert!(report.artifact.is_some());
        assert!(report.review.is_some());
        assert_eq!(ledger.list_runs_for_task(&task_id).expect("runs").len(), 1);
        assert_eq!(
            ledger
                .list_artifacts_for_run(&report.run.id)
                .expect("artifacts")
                .len(),
            1
        );
        assert_eq!(
            ledger
                .list_reviews_for_run(&report.run.id)
                .expect("reviews")
                .len(),
            1
        );
        assert!(matches!(
            ledger.block_main_merge(&report.run.id),
            Err(CoreError::PolicyBlocked(_))
        ));
        // Source repo file was never modified directly.
        let main_file = fs::read_to_string(repo.join("v2/src/providers/mod.rs")).expect("read");
        assert!(!main_file.contains(GATE_C_TEST_FN_NAME));
    }

    struct FailingWorker;
    impl WorkerExecutor for FailingWorker {
        fn execute(
            &self,
            _worktree_dir: &Path,
            _context: &WorkerExecutionContext,
        ) -> Result<WorkerExecutionOutput, WorkerFailure> {
            Err(WorkerFailure::Failed(
                "simulated build failure with secret Bearer sk-worker-secret-999".to_string(),
            ))
        }
    }

    #[test]
    fn failed_worker_records_failed_state_without_retry_or_completion_and_redacts_secrets() {
        let (_dir, repo) = create_temp_git_repo_with_v2_stub();
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let (_project_id, task_id) = seed_ready_task(&mut ledger, &repo);

        let mut req = WorkerRunRequest::for_task(&task_id);
        req.run_cargo_checks = false;

        let report = execute_single_worker_run(&mut ledger, &req, &FailingWorker).expect("run");

        assert_eq!(report.final_state, "failed");
        assert!(report.artifact.is_none());
        assert!(report.review.is_none());
        assert_eq!(ledger.list_runs_for_task(&task_id).expect("runs").len(), 1);
        assert!(matches!(
            ledger.mark_run_ready_for_human_merge(&report.run.id),
            Err(CoreError::InvalidState(_))
        ));
        let serialized = serde_json::to_string(&report).expect("json");
        assert!(!serialized.contains("sk-worker-secret-999"));
    }

    struct OutOfScopeWorker;
    impl WorkerExecutor for OutOfScopeWorker {
        fn execute(
            &self,
            worktree_dir: &Path,
            _context: &WorkerExecutionContext,
        ) -> Result<WorkerExecutionOutput, WorkerFailure> {
            fs::write(worktree_dir.join("outside.txt"), "illegal").expect("write");
            Ok(WorkerExecutionOutput {
                summary: "touched outside v2".to_string(),
            })
        }
    }

    #[test]
    fn worker_modifying_files_outside_v2_is_blocked_without_artifact_or_merge() {
        let (_dir, repo) = create_temp_git_repo_with_v2_stub();
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let (_project_id, task_id) = seed_ready_task(&mut ledger, &repo);

        let mut req = WorkerRunRequest::for_task(&task_id);
        req.run_cargo_checks = false;

        let report = execute_single_worker_run(&mut ledger, &req, &OutOfScopeWorker).expect("run");

        assert_eq!(report.final_state, "blocked");
        assert_eq!(report.approval_state, "blocked");
        assert!(report.artifact.is_none());
        assert!(report.review.is_none());
        assert!(report.main_branch_unchanged);
        assert!(!repo.join("outside.txt").exists());
    }

    #[test]
    fn worker_run_rejects_unready_task_and_second_run_on_same_task() {
        let (_dir, repo) = create_temp_git_repo_with_v2_stub();
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("gate-c-guard-project".to_string()),
                name: "Gate C Guard Project".to_string(),
                repository_root: repo.display().to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/v2-gate-c".to_string(),
                summary: "guard test".to_string(),
                objective: "enforce single run and ready task".to_string(),
                scope: vec!["v2/**".to_string()],
                prohibited_scope: vec!["main".to_string()],
                constraints: vec!["single run".to_string()],
                acceptance: vec!["single run only".to_string()],
            })
            .expect("project");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "worker-unassigned-2".to_string(),
                display_name: "Guard Worker".to_string(),
                default_provider: "openai-codex".to_string(),
                default_model_id: "gpt-6.1-sol".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec!["rust".to_string()],
                availability: "available".to_string(),
            })
            .expect("employee");
        let task = ledger
            .create_task(TaskInput {
                project_id: project.id,
                goal_version_id: None,
                origin: "gate-c-guard".to_string(),
                request_hash: Some("gate-c-guard-req".to_string()),
                title: "Guard check".to_string(),
                description: "Must fail before council ready".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");

        let mut req = WorkerRunRequest::for_task(&task.id);
        req.run_cargo_checks = false;
        // Before Council decision: task is not ready -> rejected!
        assert!(matches!(
            execute_single_worker_run(&mut ledger, &req, &ProviderContractTestWorker),
            Err(CoreError::InvalidState(_))
        ));

        ledger
            .run_council(&task.id, FixtureMode::Agree)
            .expect("council");
        let first =
            execute_single_worker_run(&mut ledger, &req, &ProviderContractTestWorker).expect("run");
        assert_eq!(first.final_state, "ready_for_human_merge");

        // Second run on same task -> rejected (single Run only)!
        assert!(matches!(
            execute_single_worker_run(&mut ledger, &req, &ProviderContractTestWorker),
            Err(CoreError::InvalidState(_))
        ));
        assert_eq!(ledger.list_runs_for_task(&task.id).expect("runs").len(), 1);
    }

    struct FakeWorkerProvider {
        fail_timeout: bool,
    }

    impl ModelProvider for FakeWorkerProvider {
        fn provider_id(&self) -> &str {
            "openai-codex"
        }

        fn model_id(&self) -> Option<&str> {
            Some("gpt-6.1-sol")
        }

        fn capability(&self) -> crate::providers::ProviderCapability {
            crate::providers::ProviderCapability {
                supports_structured_json: true,
                supports_tools: true,
                transport: "fake".to_string(),
            }
        }

        fn readiness(&self) -> crate::providers::Readiness {
            crate::providers::Readiness {
                provider_id: "openai-codex".to_string(),
                model_display_name: "GPT-6.1 Sol".to_string(),
                requested_model_id: Some("gpt-6.1-sol".to_string()),
                observed_model_id: None,
                status: crate::providers::ReadinessStatus::Ready,
                error_type: None,
                message: None,
            }
        }

        fn complete(&self, request: &ModelRequest) -> crate::providers::ModelResponse {
            assert_eq!(request.execution_mode, ExecutionMode::WorkerExecution);
            assert_eq!(request.timeout_seconds, 90);
            if self.fail_timeout {
                return crate::providers::ModelResponse {
                    provider_id: request.provider_id.clone(),
                    requested_model_id: request.model_id.clone(),
                    observed_model_id: None,
                    normalized_observed_model_id: None,
                    served_upstream: None,
                    model_identity_status: crate::providers::ModelIdentityStatus::Unobserved,
                    text: String::new(),
                    structured_json: None,
                    request_id: None,
                    usage: None,
                    latency_ms: 90_000,
                    status: ModelResponseStatus::Failed,
                    error_type: Some(ProviderError::Timeout),
                    error_message: Some("codex timed out".to_string()),
                    model_drift: None,
                    diagnostic: None,
                };
            }
            let wt = PathBuf::from(
                request.metadata["working_dir"]
                    .as_str()
                    .expect("working_dir"),
            );
            let target = wt.join("v2/src/providers/mod.rs");
            let mut src = fs::read_to_string(&target).expect("read");
            src.push_str("\n// provider worker verified edit\n");
            fs::write(&target, src).expect("write");

            crate::providers::ModelResponse {
                provider_id: request.provider_id.clone(),
                requested_model_id: request.model_id.clone(),
                observed_model_id: None,
                normalized_observed_model_id: None,
                served_upstream: None,
                model_identity_status: crate::providers::ModelIdentityStatus::Unobserved,
                text: "Updated v2/src/providers/mod.rs in worktree".to_string(),
                structured_json: None,
                request_id: Some("req-worker-1".to_string()),
                usage: None,
                latency_ms: 420,
                status: ModelResponseStatus::Succeeded,
                error_type: None,
                error_message: None,
                model_drift: None,
                diagnostic: None,
            }
        }
    }

    #[test]
    fn provider_worker_executor_uses_worker_execution_mode_records_worktree_tool_audit_and_merge_queue(
    ) {
        let (_dir, repo) = create_temp_git_repo_with_v2_stub();
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let (project_id, task_id) = seed_ready_task(&mut ledger, &repo);

        let provider = FakeWorkerProvider {
            fail_timeout: false,
        };
        let executor = ProviderWorkerExecutor {
            provider: &provider,
            task_instruction: "Add verified comment inside v2/src/providers/mod.rs".to_string(),
            timeout_overrides: TimeoutOverrides::default(),
        };
        let mut req = WorkerRunRequest::for_task(&task_id);
        req.run_cargo_checks = false;
        req.enqueue_merge_queue = true;

        let report = execute_single_worker_run(&mut ledger, &req, &executor).expect("run");
        assert_eq!(report.final_state, "ready_for_human_merge");
        assert_eq!(report.approval_state, "approval_pending");
        assert!(report.main_branch_unchanged);

        let worktrees = ledger.list_worktrees(Some(&project_id)).expect("worktrees");
        assert_eq!(worktrees.len(), 1);
        assert_eq!(worktrees[0].lifecycle_state, "cleaned");

        let tool_execs = ledger
            .list_tool_executions(Some(&report.run.id), 10)
            .expect("tool_execs");
        assert_eq!(tool_execs.len(), 1);

        let queue = ledger
            .list_merge_queue(Some(&project_id))
            .expect("merge_queue");
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].status, "queued");
        assert_eq!(queue[0].policy_state, "approval_pending");
    }

    #[test]
    fn provider_worker_timeout_blocks_without_retry_or_fallback() {
        let (_dir, repo) = create_temp_git_repo_with_v2_stub();
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let (_project_id, task_id) = seed_ready_task(&mut ledger, &repo);

        let provider = FakeWorkerProvider { fail_timeout: true };
        let executor = ProviderWorkerExecutor {
            provider: &provider,
            task_instruction: "Trigger timeout".to_string(),
            timeout_overrides: TimeoutOverrides::default(),
        };
        let mut req = WorkerRunRequest::for_task(&task_id);
        req.run_cargo_checks = false;

        let report = execute_single_worker_run(&mut ledger, &req, &executor).expect("run");
        assert_eq!(report.final_state, "blocked");
        assert_eq!(report.approval_state, "blocked");
        assert!(report.artifact.is_none());
        assert!(report.review.is_none());
    }
}
