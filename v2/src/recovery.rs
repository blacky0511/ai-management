//! Phase 4 (Gate E) Run leases, crash/restart expiry reaping, and child-run recovery.
//!
//! Contracts (`TASK_LIFECYCLE.md` §6, §8; `MVP_ACCEPTANCE_TESTS.md` §3):
//! - Active Runs hold explicit leases with heartbeat and expiry timestamps
//! - Expired leases mark the Run `blocked` (`lease_expired`) and emit append-only events
//! - Resuming a `failed` or `blocked` Run NEVER overwrites the prior Run or its Artifacts;
//!   it creates a new child Run linked via `parent_run_id`

use crate::core::{append_event, new_id, now, now_micros, Ledger, RunRecord};
use crate::errors::{CoreError, CoreResult};
use crate::isolation::IsolatedRunInput;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, Clone, Serialize)]
pub struct RunLeaseRecord {
    pub run_id: String,
    pub holder_id: String,
    pub lease_token: String,
    pub acquired_at: String,
    pub heartbeat_at: String,
    pub expires_at_micros: i64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReapLeasesReport {
    pub expired_run_ids: Vec<String>,
    pub reaped_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunRecoveryReport {
    pub prior_run_id: String,
    pub prior_run_state: String,
    pub new_run: RunRecord,
}

impl Ledger {
    pub fn acquire_run_lease(
        &mut self,
        run_id: &str,
        holder_id: &str,
        ttl_seconds: u64,
    ) -> CoreResult<RunLeaseRecord> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        if run.state != "queued" && run.state != "running" {
            return Err(CoreError::InvalidState(format!(
                "cannot acquire lease for run {} in state {}",
                run.id, run.state
            )));
        }
        let now_us = now_micros();
        if let Some(existing) = self.get_run_lease(run_id)? {
            if existing.status == "active" && existing.expires_at_micros > now_us {
                return Err(CoreError::InvalidState(format!(
                    "run {} already holds an active lease by {}",
                    run.id, existing.holder_id
                )));
            }
        }
        let ttl_us = i64::try_from(ttl_seconds)
            .unwrap_or(60)
            .saturating_mul(1_000_000);
        let expires_at = now_us.saturating_add(ttl_us);
        let token = new_id();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO run_leases (run_id, holder_id, lease_token, acquired_at, heartbeat_at, expires_at_micros, status) VALUES (?, ?, ?, ?, ?, ?, 'active') ON CONFLICT(run_id) DO UPDATE SET holder_id = excluded.holder_id, lease_token = excluded.lease_token, acquired_at = excluded.acquired_at, heartbeat_at = excluded.heartbeat_at, expires_at_micros = excluded.expires_at_micros, status = 'active'",
            params![run.id, holder_id, token, timestamp, timestamp, expires_at],
        )?;
        if run.state == "queued" {
            tx.execute(
                "UPDATE runs SET state = 'running', updated_at = ? WHERE id = ?",
                params![timestamp, run.id],
            )?;
        }
        append_event(
            &tx,
            "run_lease",
            &run.id,
            Some(&run.task_id),
            Some(&run.id),
            "run_lease_acquired",
            holder_id,
            json!({
                "run_id": run.id,
                "holder_id": holder_id,
                "ttl_seconds": ttl_seconds,
                "expires_at_micros": expires_at
            }),
        )?;
        tx.commit()?;
        self.get_run_lease(&run.id)?
            .ok_or_else(|| CoreError::NotFound(format!("lease for run {}", run.id)))
    }

    pub fn renew_run_lease(
        &mut self,
        run_id: &str,
        lease_token: &str,
        ttl_seconds: u64,
    ) -> CoreResult<RunLeaseRecord> {
        let existing = self
            .get_run_lease(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("lease for run {run_id}")))?;
        if existing.status != "active" || existing.lease_token != lease_token {
            return Err(CoreError::InvalidState(format!(
                "lease for run {run_id} is not active or token mismatch"
            )));
        }
        let ttl_us = i64::try_from(ttl_seconds)
            .unwrap_or(60)
            .saturating_mul(1_000_000);
        let expires_at = now_micros().saturating_add(ttl_us);
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE run_leases SET heartbeat_at = ?, expires_at_micros = ? WHERE run_id = ?",
            params![timestamp, expires_at, run_id],
        )?;
        tx.commit()?;
        self.get_run_lease(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("lease for run {run_id}")))
    }

    pub fn release_run_lease(
        &mut self,
        run_id: &str,
        lease_token: &str,
    ) -> CoreResult<RunLeaseRecord> {
        let existing = self
            .get_run_lease(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("lease for run {run_id}")))?;
        if existing.lease_token != lease_token {
            return Err(CoreError::InvalidState(format!(
                "lease token mismatch for run {run_id}"
            )));
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE run_leases SET status = 'released', heartbeat_at = ? WHERE run_id = ?",
            params![timestamp, run_id],
        )?;
        tx.commit()?;
        self.get_run_lease(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("lease for run {run_id}")))
    }

    /// Scans active leases whose `expires_at_micros <= reference_micros` (crash/restart recovery),
    /// marks the lease `expired`, transitions the Run to `blocked`, and appends an audit event.
    pub fn reap_expired_leases_at(
        &mut self,
        reference_micros: i64,
    ) -> CoreResult<ReapLeasesReport> {
        let mut statement = self.conn().prepare(
            "SELECT run_id, holder_id FROM run_leases WHERE status = 'active' AND expires_at_micros <= ?",
        )?;
        let expired: Vec<(String, String)> = statement
            .query_map([reference_micros], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        drop(statement);

        let timestamp = now();
        let mut expired_run_ids = Vec::with_capacity(expired.len());
        let tx = self.immediate_transaction()?;
        for (run_id, holder_id) in expired {
            tx.execute(
                "UPDATE run_leases SET status = 'expired', heartbeat_at = ? WHERE run_id = ?",
                params![timestamp, run_id],
            )?;
            let task_id: Option<String> = tx
                .query_row("SELECT task_id FROM runs WHERE id = ?", [&run_id], |row| {
                    row.get(0)
                })
                .optional()?;
            tx.execute(
                "UPDATE runs SET state = 'blocked', policy_state = 'blocked', updated_at = ? WHERE id = ? AND state = 'running'",
                params![timestamp, run_id],
            )?;
            append_event(
                &tx,
                "run",
                &run_id,
                task_id.as_deref(),
                Some(&run_id),
                "run_lease_expired",
                "recovery_reaper",
                json!({
                    "run_id": run_id,
                    "holder_id": holder_id,
                    "reason": "lease_expired"
                }),
            )?;
            expired_run_ids.push(run_id);
        }
        tx.commit()?;

        let reaped_count = expired_run_ids.len();
        Ok(ReapLeasesReport {
            expired_run_ids,
            reaped_count,
        })
    }

    pub fn reap_expired_leases(&mut self) -> CoreResult<ReapLeasesReport> {
        self.reap_expired_leases_at(now_micros())
    }

    /// Recovers a `failed`, `blocked`, or `rejected` Run by creating a brand-new child Run
    /// linked via `parent_run_id` while leaving the prior Run and its Artifacts untouched.
    pub fn recover_run(
        &mut self,
        failed_or_blocked_run_id: &str,
        actor: &str,
    ) -> CoreResult<RunRecoveryReport> {
        let prior = self
            .get_run(failed_or_blocked_run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {failed_or_blocked_run_id}")))?;
        if prior.state != "failed" && prior.state != "blocked" && prior.state != "rejected" {
            return Err(CoreError::InvalidState(format!(
                "only failed/blocked/rejected runs can be recovered, got {}",
                prior.state
            )));
        }
        let wt_id = new_id();
        let branch = format!("codex/v2-recover/{}", &wt_id[..8]);
        let new_run = self.create_isolated_run(IsolatedRunInput {
            task_id: prior.task_id.clone(),
            employee_id: prior.employee_id.clone(),
            parent_run_id: Some(prior.id.clone()),
            provider_override: Some(prior.resolved_provider.clone()),
            model_override: Some(prior.resolved_model_id.clone()),
            reasoning_override: Some(prior.resolved_reasoning_effort.clone()),
            execution_mode: "worker_execution".to_string(),
            worktree_id: wt_id,
            worktree_path: format!("pending-recovery://{}", branch),
            branch_name: branch,
            base_commit: "pending".to_string(),
        })?;
        let tx = self.immediate_transaction()?;
        append_event(
            &tx,
            "run",
            &new_run.id,
            Some(&prior.task_id),
            Some(&new_run.id),
            "run_recovered",
            actor,
            json!({
                "prior_run_id": prior.id,
                "prior_state": prior.state,
                "new_run_id": new_run.id
            }),
        )?;
        tx.commit()?;
        Ok(RunRecoveryReport {
            prior_run_id: prior.id,
            prior_run_state: prior.state,
            new_run,
        })
    }

    pub fn get_run_lease(&self, run_id: &str) -> CoreResult<Option<RunLeaseRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT run_id, holder_id, lease_token, acquired_at, heartbeat_at, expires_at_micros, status FROM run_leases WHERE run_id = ?",
                [run_id],
                |row| {
                    Ok(RunLeaseRecord {
                        run_id: row.get(0)?,
                        holder_id: row.get(1)?,
                        lease_token: row.get(2)?,
                        acquired_at: row.get(3)?,
                        heartbeat_at: row.get(4)?,
                        expires_at_micros: row.get(5)?,
                        status: row.get(6)?,
                    })
                },
            )
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EmployeeInput, FixtureMode, ProjectInput, TaskInput};

    #[test]
    fn expired_lease_blocks_run_and_recovery_creates_child_run_preserving_prior() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("rec-proj".to_string()),
                name: "Recovery Project".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/rec".to_string(),
                summary: "recovery".to_string(),
                objective: "survive restart".to_string(),
                scope: vec!["v2/**".to_string()],
                prohibited_scope: vec!["main".to_string()],
                constraints: vec!["SQLite".to_string()],
                acceptance: vec!["tests".to_string()],
            })
            .expect("project");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "worker-rec".to_string(),
                display_name: "Recovery Scout".to_string(),
                default_provider: "openai-codex".to_string(),
                default_model_id: "gpt-6.1-sol".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec!["rust".to_string()],
                availability: "available".to_string(),
            })
            .expect("emp");
        let task = ledger
            .create_task(TaskInput {
                project_id: project.id,
                goal_version_id: None,
                origin: "cli".to_string(),
                request_hash: Some("rec-task-1".to_string()),
                title: "Lease Test".to_string(),
                description: "Simulate crash".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        ledger
            .run_council(&task.id, FixtureMode::Agree)
            .expect("council");
        let run = ledger
            .create_isolated_run(IsolatedRunInput {
                task_id: task.id,
                employee_id: "worker-rec".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
                execution_mode: "worker_execution".to_string(),
                worktree_id: "wt-rec".to_string(),
                worktree_path: "/tmp/wt-rec".to_string(),
                branch_name: "codex/wt-rec".to_string(),
                base_commit: "abc1234".to_string(),
            })
            .expect("run");

        let lease = ledger
            .acquire_run_lease(&run.id, "worker-pid-42", 10)
            .expect("lease");
        assert_eq!(lease.status, "active");
        assert_eq!(ledger.get_run(&run.id).unwrap().unwrap().state, "running");

        // Second holder cannot steal active lease
        assert!(ledger
            .acquire_run_lease(&run.id, "worker-pid-99", 10)
            .is_err());

        // Simulate time advancing past expiry
        let reaped = ledger
            .reap_expired_leases_at(lease.expires_at_micros + 1)
            .expect("reap");
        assert_eq!(reaped.reaped_count, 1);
        assert_eq!(reaped.expired_run_ids, vec![run.id.clone()]);
        assert_eq!(ledger.get_run(&run.id).unwrap().unwrap().state, "blocked");

        // Recover creates a brand-new child run with parent_run_id = blocked run
        let recovered = ledger.recover_run(&run.id, "elvin").expect("recover");
        assert_eq!(recovered.prior_run_id, run.id);
        assert_eq!(recovered.prior_run_state, "blocked");
        assert_eq!(
            recovered.new_run.parent_run_id.as_deref(),
            Some(run.id.as_str())
        );
        assert_eq!(ledger.get_run(&run.id).unwrap().unwrap().state, "blocked");
    }
}
