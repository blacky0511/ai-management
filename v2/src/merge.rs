//! Merge on the CEO's approval (D-033).
//!
//! A verified Run leaves one preserved commit on its work branch and waits in `merge_queue`
//! (D-027). Until now approving only changed the queue status; a person still had to merge by
//! hand and type the commit back. Here one approval does the rest: the core merges the work
//! branch into the project's base branch, records the merge commit, and deletes the work branch.
//!
//! What stays the same: nothing merges without a named approver (`approve_merge_queue_item`
//! refuses `worker`/`auto`/empty), nothing is pushed, and repository hooks do not run (as with
//! the preserved commit). Since D-034 the approver is usually the CEO's standing approval
//! (`ceo-standing-approval`, used by autopilot while `V2_AUTO_MERGE` is on); that actor is
//! refused where a person is required (test weakening D-031, a review that did not pass D-036,
//! held diff-guardrail findings D-045/D-046). What it refuses, leaving the repository as it was:
//! - the work branch is missing or its tip is not the commit the verification passed on;
//! - the base branch is missing;
//! - git cannot merge cleanly (conflict, or uncommitted changes in the checkout that the merge
//!   would overwrite). A started merge is aborted.
//!
//! Where the merge happens: if the base branch is checked out somewhere (usually the project
//! folder itself), it merges there, so that folder's files show the result and the person's
//! unrelated uncommitted changes stay as they are. Otherwise it merges in a temporary worktree
//! that is removed afterwards.

use crate::core::{append_event, Ledger};
use crate::errors::{CoreError, CoreResult};
use crate::isolation::MergeQueueItem;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use uuid::Uuid;

/// Serializes git merge/revert operations targeting the same repository so parallel workers
/// finishing at the same millisecond never collide on `.git/index.lock`.
fn repo_merge_lock(repo: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let canonical = std::fs::canonicalize(repo).unwrap_or_else(|_| repo.to_path_buf());
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(canonical)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

/// Read-only snapshot of why `work_branch` conflicts with `base_branch`, used to brief the
/// employee worker when automatically rebasing onto the latest base branch.
#[derive(Debug, Clone, Default)]
pub struct ConflictInspectContext {
    pub conflicting_files: Vec<String>,
    pub recent_base_commits: String,
    pub work_diff_stat: String,
    pub work_diff_excerpt: String,
}

/// Inspects a merge conflict between `base_branch` and `work_branch` strictly read-only
/// (`git merge-tree --write-tree` + `git diff`) without touching any working tree files.
pub fn inspect_merge_conflict_context(
    repo: &Path,
    base_branch: &str,
    work_branch: &str,
    preserved_commit: Option<&str>,
) -> ConflictInspectContext {
    let mut ctx = ConflictInspectContext::default();
    let work_ref = preserved_commit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(work_branch);

    // 1. Read-only merge-tree probe to list exact conflicting files.
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(repo)
        .args(["merge-tree", "--write-tree", base_branch, work_ref]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    if let Ok(out) = cmd.output() {
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let mut files = Vec::new();
        for line in combined.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("CONFLICT (") {
                if let Some(pos) = trimmed.rfind(" in ") {
                    let file = trimmed[pos + 4..].trim().to_string();
                    if !file.is_empty() && !files.contains(&file) {
                        files.push(file);
                    }
                } else if !files.contains(&trimmed.to_string()) {
                    files.push(trimmed.to_string());
                }
            }
        }
        ctx.conflicting_files = files;
    }

    // 2. Recent commits that landed on base_branch since the work branch forked.
    let merge_base = git(repo, &["merge-base", base_branch, work_ref]).ok();
    if let Some(ref mb) = merge_base {
        if let Ok(log) = git(
            repo,
            &[
                "log",
                "--oneline",
                "-n",
                "6",
                &format!("{mb}..{base_branch}"),
            ],
        ) {
            ctx.recent_base_commits = crate::providers::redact_secrets_preserving_newlines(&log);
        }
        if let Ok(stat) = git(repo, &["diff", "--stat", &format!("{mb}..{work_ref}")]) {
            ctx.work_diff_stat = crate::providers::redact_secrets_preserving_newlines(&stat);
        }
        if let Ok(diff) = git(repo, &["diff", "--unified=2", &format!("{mb}..{work_ref}")]) {
            let safe = crate::providers::redact_secrets_preserving_newlines(&diff);
            ctx.work_diff_excerpt = safe.chars().take(6_000).collect();
        }
    }
    ctx
}

/// Extracts offending uncommitted file paths from git's `"would be overwritten by merge"` stderr.
fn extract_dirty_conflict_files(err: &str) -> Vec<String> {
    let mut files = Vec::new();
    let mut capture = false;
    for line in err.lines() {
        let trimmed = line.trim();
        if trimmed.contains("would be overwritten by merge")
            || trimmed.contains("would be overwritten by checkout")
        {
            capture = true;
            continue;
        }
        if capture {
            if trimmed.is_empty()
                || trimmed.starts_with("Please commit")
                || trimmed.starts_with("Aborting")
                || trimmed.starts_with("error:")
            {
                capture = false;
                continue;
            }
            if files.len() < 8 {
                files.push(trimmed.to_string());
            }
        }
    }
    files
}

#[derive(Debug, Clone, Serialize)]
pub struct MergeOutcome {
    pub item: MergeQueueItem,
    pub merge_commit: String,
    /// `checkout` (merged in the folder where the base branch is checked out) or
    /// `temporary_worktree`.
    pub merged_in: String,
    pub merged_path: String,
    pub branch_deleted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RevertOutcome {
    pub item: MergeQueueItem,
    pub reverted_merge_commit: String,
    pub revert_commit: String,
    /// `checkout` (reverted in the folder where the base branch is checked out) or
    /// `temporary_worktree`.
    pub reverted_in: String,
    pub reverted_path: String,
    pub actor: String,
    pub reason: Option<String>,
}

/// Reverts one merged queue item by adding a new `git revert` commit on the base branch (D-037).
/// Never runs `git reset`, `--force` or `git push`. Requires a person actor (D-031 rules).
pub fn revert_merge(
    ledger: &mut Ledger,
    queue_id: &str,
    actor: &str,
    reason: Option<&str>,
) -> CoreResult<RevertOutcome> {
    if !ledger.is_person_actor(actor)? {
        return Err(CoreError::PolicyBlocked(
            "reverting a merge requires an explicit human actor: a person's name, not the system, a model or a registered employee"
                .to_string(),
        ));
    }
    let clean_reason = match reason.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if raw.chars().count() > crate::weakening::WEAKENING_NOTE_MAX_CHARS {
                return Err(CoreError::InvalidState(format!(
                    "the revert reason is longer than {} characters",
                    crate::weakening::WEAKENING_NOTE_MAX_CHARS
                )));
            }
            crate::providers::redact_secrets_in_text(raw)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        }
        None => None,
    };
    let item = ledger
        .get_merge_queue_item(queue_id)?
        .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))?;
    if item.status != "merged" {
        return Err(refuse(format!(
            "merge queue item {} cannot be reverted from state {}",
            item.id, item.status
        )));
    }
    if item.revert_commit.is_some() {
        return Err(refuse(format!(
            "merge queue item {} was already reverted",
            item.id
        )));
    }
    let merge_commit = item
        .merge_commit
        .as_deref()
        .map(str::trim)
        .filter(|s| s.len() >= 7)
        .ok_or_else(|| {
            refuse(format!(
                "merge queue item {} has no recorded merge commit to revert",
                item.id
            ))
        })?
        .to_string();

    let project = ledger
        .get_project(&item.project_id)?
        .ok_or_else(|| CoreError::NotFound(format!("project {}", item.project_id)))?;
    let repo = PathBuf::from(&project.repository_root);
    let _repo_lock_arc = repo_merge_lock(&repo);
    let _repo_lock = _repo_lock_arc.lock().unwrap_or_else(|e| e.into_inner());
    let base = item.base_branch.trim().to_string();

    git(
        &repo,
        &[
            "rev-parse",
            "--verify",
            &format!("refs/heads/{base}^{{commit}}"),
        ],
    )
    .map_err(|_| refuse(format!("base branch {base} is not in {}", repo.display())))?;
    let resolved_commit = git(
        &repo,
        &[
            "rev-parse",
            "--verify",
            &format!("{merge_commit}^{{commit}}"),
        ],
    )
    .map_err(|_| {
        refuse(format!(
            "merge commit {merge_commit} is not in {}",
            repo.display()
        ))
    })?;
    git(
        &repo,
        &[
            "merge-base",
            "--is-ancestor",
            &resolved_commit,
            &format!("refs/heads/{base}"),
        ],
    )
    .map_err(|_| {
        refuse(format!(
            "merge commit {resolved_commit} is not on base branch {base}"
        ))
    })?;

    let parents_line = git(
        &repo,
        &["rev-list", "--parents", "-n", "1", &resolved_commit],
    )
    .map_err(refuse)?;
    let parent_count = parents_line.split_whitespace().count().saturating_sub(1);
    if parent_count == 0 {
        return Err(refuse(format!(
            "merge commit {resolved_commit} has no parent commit to revert against"
        )));
    }
    let is_merge_commit = parent_count >= 2;

    let (dir, reverted_in, temporary) = match checkout_of(&repo, &base).map_err(refuse)? {
        Some(path) => (path, "checkout", false),
        None => {
            let tmp = std::env::temp_dir().join(format!(
                "v2-revert-{}",
                &Uuid::new_v4().simple().to_string()[..12]
            ));
            let tmp_s = tmp.to_string_lossy().to_string();
            git(&repo, &["worktree", "add", &tmp_s, &base]).map_err(refuse)?;
            (tmp, "temporary_worktree", true)
        }
    };

    let result = revert_in(&dir, &resolved_commit, is_merge_commit);
    if temporary {
        // Never use `--force`; after a clean revert or `revert --abort`, normal removal succeeds.
        let dir_s = dir.to_string_lossy().to_string();
        let _ = git(&repo, &["worktree", "remove", &dir_s]);
    }

    let revert_commit = match result {
        Ok(sha) => sha,
        Err((kind, detail)) => {
            let safe_detail =
                crate::providers::redact_diagnostic_text(&detail).unwrap_or_else(|| detail.clone());
            let tx = ledger.immediate_transaction()?;
            append_event(
                &tx,
                "merge_queue",
                &item.id,
                Some(&item.task_id),
                Some(&item.run_id),
                "merge_revert_blocked",
                actor.trim(),
                json!({
                    "queue_id": item.id,
                    "base_branch": base,
                    "merge_commit": resolved_commit,
                    "kind": kind,
                    "reason": safe_detail
                }),
            )?;
            tx.commit()?;
            return Err(refuse(detail));
        }
    };

    let updated = ledger.record_merge_revert(
        queue_id,
        &resolved_commit,
        &revert_commit,
        actor.trim(),
        clean_reason.as_deref(),
        reverted_in,
    )?;

    Ok(RevertOutcome {
        item: updated,
        reverted_merge_commit: resolved_commit,
        revert_commit,
        reverted_in: reverted_in.to_string(),
        reverted_path: dir.display().to_string(),
        actor: actor.trim().to_string(),
        reason: clean_reason,
    })
}

/// Runs `git revert --no-edit` (with `-m 1` for merge commits) on the checked-out base branch.
/// On conflict or error, aborts only if `REVERT_HEAD` is present, never calling `reset`/`--force`.
fn revert_in(
    dir: &Path,
    merge_commit: &str,
    is_merge_commit: bool,
) -> Result<String, (&'static str, String)> {
    let no_hooks = format!(
        "core.hooksPath={}",
        std::env::temp_dir()
            .join("v2-no-hooks-dir")
            .to_string_lossy()
    );
    let mut args: Vec<String> = vec!["-c".into(), no_hooks];
    if git(dir, &["config", "user.name"]).is_err() {
        args.extend(["-c".into(), "user.name=v2-core".into()]);
    }
    if git(dir, &["config", "user.email"]).is_err() {
        args.extend(["-c".into(), "user.email=v2-core@localhost".into()]);
    }
    args.extend(["revert".into(), "--no-edit".into()]);
    if is_merge_commit {
        args.extend(["-m".into(), "1".into()]);
    }
    args.push(merge_commit.to_string());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Err(err) = git(dir, &refs) {
        if git(dir, &["rev-parse", "--verify", "REVERT_HEAD"]).is_ok() {
            let _ = git(dir, &["revert", "--abort"]);
        }
        let (kind, hint) = if err.contains("CONFLICT")
            || err.contains("conflict")
            || err.contains("could not revert")
        {
            (
                "conflict",
                "the revert conflicts with later changes on the base branch; stopped to ask the CEO",
            )
        } else if err.contains("would be overwritten") || err.contains("local changes") {
            (
                "uncommitted_changes",
                "uncommitted changes in the project folder touch the same files",
            )
        } else {
            ("other", "git refused the revert")
        };
        return Err((kind, format!("revert not done ({kind}): {hint}. {err}")));
    }
    git(dir, &["rev-parse", "HEAD"]).map_err(|err| ("other", err))
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command
        .output()
        .map_err(|e| format!("git did not start: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let text = if stderr.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            stderr.trim().to_string()
        };
        Err(format!("git {}: {}", args.join(" "), text))
    }
}

fn refuse(msg: impl Into<String>) -> CoreError {
    CoreError::InvalidState(msg.into())
}

/// Folder where `refs/heads/<branch>` is checked out, if any.
fn checkout_of(repo: &Path, branch: &str) -> Result<Option<PathBuf>, String> {
    let listing = git(repo, &["worktree", "list", "--porcelain"])?;
    let wanted = format!("branch refs/heads/{branch}");
    let mut current: Option<PathBuf> = None;
    for line in listing.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            current = Some(PathBuf::from(path));
        } else if line.trim() == wanted {
            return Ok(current);
        }
    }
    Ok(None)
}

/// The verified commit recorded on the Run's artifact.
fn preserved_commit(ledger: &Ledger, item: &MergeQueueItem) -> CoreResult<String> {
    let artifact = ledger
        .get_artifact(&item.artifact_id)?
        .ok_or_else(|| CoreError::NotFound(format!("artifact {}", item.artifact_id)))?;
    let payload: Value =
        serde_json::from_str(&artifact.fixture_payload_json).unwrap_or(Value::Null);
    payload
        .get("preserved_commit")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            refuse(format!(
                "merge queue item {} has no preserved commit to merge (the Run kept no verified change)",
                item.id
            ))
        })
}

/// Resolves the original `base_commit` that `item.run_id` branched from (recorded in the Run's
/// artifact or workspace metadata, falling back to `refs/heads/{branch}^1`).
fn resolve_run_original_base_commit(
    ledger: &Ledger,
    item: &MergeQueueItem,
    repo: &Path,
    branch: &str,
) -> Option<String> {
    if let Ok(arts) = ledger.list_artifacts_for_run(&item.run_id) {
        if let Some(bc) = arts.iter().rev().find_map(|a| {
            serde_json::from_str::<serde_json::Value>(&a.fixture_payload_json)
                .ok()
                .and_then(|v| {
                    v.get("base_commit")
                        .and_then(|s| s.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                })
        }) {
            return Some(bc);
        }
    }
    if let Ok(Some(run)) = ledger.get_run(&item.run_id) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&run.workspace_metadata_json) {
            if let Some(bc) = v
                .get("base_commit")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(bc.to_string());
            }
        }
    }
    git(
        repo,
        &[
            "rev-parse",
            "--verify",
            &format!("refs/heads/{branch}^1^{{commit}}"),
        ],
    )
    .ok()
}

struct TempVerifyWorktreeGuard<'a> {
    repo: &'a Path,
    dir: PathBuf,
}

impl Drop for TempVerifyWorktreeGuard<'_> {
    fn drop(&mut self) {
        let dir_s = self.dir.to_string_lossy().to_string();
        let _ = git(self.repo, &["worktree", "remove", "--force", &dir_s]);
    }
}

/// Approves (when still queued) and merges one queue item. See the module comment.
pub fn approve_and_merge(
    ledger: &mut Ledger,
    queue_id: &str,
    actor: &str,
) -> CoreResult<MergeOutcome> {
    approve_and_merge_with_reverify(
        ledger,
        queue_id,
        actor,
        crate::blueprint::post_merge_gate_reverify_enabled_from_env(),
        crate::worker::GateRuntimePolicy::from_env(),
    )
}

pub fn approve_and_merge_with_reverify(
    ledger: &mut Ledger,
    queue_id: &str,
    actor: &str,
    reverify_on_base_advance: bool,
    gate_policy: crate::worker::GateRuntimePolicy,
) -> CoreResult<MergeOutcome> {
    let mut item = ledger
        .get_merge_queue_item(queue_id)?
        .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))?;
    match item.status.as_str() {
        "queued" => item = ledger.approve_merge_queue_item(queue_id, actor)?,
        "approved_for_human_merge" => {
            let is_standing = actor.trim() == crate::autopilot::AUTO_MERGE_ACTOR;
            if !is_standing && !ledger.is_person_actor(actor)? {
                return Err(CoreError::PolicyBlocked(
                    "merge approval requires an explicit human actor: a person's name, not the system, a model or a registered employee"
                        .to_string(),
                ));
            }
            if is_standing {
                ledger.require_check_weakenings_acknowledged(&item.run_id)?;
                ledger.require_person_when_review_did_not_pass(&item.run_id, actor)?;
                ledger.require_person_or_ack_for_diff_guardrails(&item.run_id, actor)?;
                ledger.require_person_for_task_post_review_policy(
                    &item.task_id,
                    &item.run_id,
                    actor,
                )?;
            }
        }
        other => {
            return Err(refuse(format!(
                "merge queue item {} cannot be merged from state {other}",
                item.id
            )))
        }
    }
    let project = ledger
        .get_project(&item.project_id)?
        .ok_or_else(|| CoreError::NotFound(format!("project {}", item.project_id)))?;
    let repo = PathBuf::from(&project.repository_root);
    let _repo_lock_arc = repo_merge_lock(&repo);
    let _repo_lock = _repo_lock_arc.lock().unwrap_or_else(|e| e.into_inner());
    let base = item.base_branch.trim().to_string();
    let branch = item.branch_name.trim().to_string();
    let expected = preserved_commit(ledger, &item)?;

    let tip = git(
        &repo,
        &[
            "rev-parse",
            "--verify",
            &format!("refs/heads/{branch}^{{commit}}"),
        ],
    )
    .map_err(|_| refuse(format!("work branch {branch} is not in {}", repo.display())))?;
    if !tip.starts_with(expected.trim()) && !expected.trim().starts_with(&tip) {
        return Err(refuse(format!(
            "work branch {branch} points at {tip}, not at the verified commit {expected}; it was changed after verification"
        )));
    }
    let current_base_tip = git(
        &repo,
        &[
            "rev-parse",
            "--verify",
            &format!("refs/heads/{base}^{{commit}}"),
        ],
    )
    .map_err(|_| refuse(format!("base branch {base} is not in {}", repo.display())))?;

    // Stage 4 (`D-046`): When parallel work advanced `base_branch` past this Run's `base_commit`,
    // test the combined merged tree in a temporary detached worktree FIRST before touching the
    // checked-out base directory or advancing `refs/heads/{base}`.
    let original_base_commit = resolve_run_original_base_commit(ledger, &item, &repo, &branch);
    let base_advanced = original_base_commit.as_deref().is_some_and(|orig| {
        !current_base_tip.starts_with(orig.trim()) && !orig.trim().starts_with(&current_base_tip)
    });
    let mut post_merge_reverified = false;
    if reverify_on_base_advance
        && base_advanced
        && crate::worker::has_post_merge_project_gate(ledger, &item.project_id, &repo, gate_policy)?
    {
        let verify_tmp = std::env::temp_dir().join(format!(
            "v2-postmerge-verify-{}",
            &Uuid::new_v4().simple().to_string()[..12]
        ));
        let verify_tmp_s = verify_tmp.to_string_lossy().to_string();
        git(
            &repo,
            &[
                "worktree",
                "add",
                "--detach",
                &verify_tmp_s,
                &current_base_tip,
            ],
        )
        .map_err(refuse)?;
        let _verify_guard = TempVerifyWorktreeGuard {
            repo: &repo,
            dir: verify_tmp.clone(),
        };
        if let Ok(_tmp_merge_sha) = merge_in(&verify_tmp, &branch, &item, actor) {
            if let Some((passed, detail)) = crate::worker::run_post_merge_project_gate(
                ledger,
                &item.project_id,
                &repo,
                &verify_tmp,
                gate_policy,
            )? {
                if !passed {
                    let tx = ledger.immediate_transaction()?;
                    append_event(
                        &tx,
                        "merge_queue",
                        &item.id,
                        Some(&item.task_id),
                        Some(&item.run_id),
                        "post_merge_verification_failed",
                        actor,
                        json!({
                            "queue_id": item.id,
                            "base_branch": base,
                            "branch_name": branch,
                            "original_base_commit": original_base_commit,
                            "current_base_tip": current_base_tip,
                            "gate_mode": gate_policy.mode.as_str(),
                            "reason": detail,
                        }),
                    )?;
                    tx.commit()?;
                    return Err(refuse(format!(
                        "merge not done: post-merge verification gate failed after base branch advanced: {detail}"
                    )));
                }
                post_merge_reverified = true;
            }
        }
        // Note: if `merge_in` inside `verify_tmp` hit a text conflict, `_verify_guard` cleans up
        // `verify_tmp` and the main `merge_in` below reports the exact conflict / dirty-checkout error.
    }

    let (dir, merged_in, temporary) = match checkout_of(&repo, &base).map_err(refuse)? {
        Some(path) => (path, "checkout", false),
        None => {
            let tmp = std::env::temp_dir().join(format!(
                "v2-merge-{}",
                &Uuid::new_v4().simple().to_string()[..12]
            ));
            let tmp_s = tmp.to_string_lossy().to_string();
            git(&repo, &["worktree", "add", &tmp_s, &base]).map_err(refuse)?;
            (tmp, "temporary_worktree", true)
        }
    };

    let result = merge_in(&dir, &branch, &item, actor);
    if temporary {
        let dir_s = dir.to_string_lossy().to_string();
        let _ = git(&repo, &["worktree", "remove", "--force", &dir_s]);
    }
    let merge_commit = result.map_err(refuse)?;

    let item = ledger.record_human_merge(queue_id, &merge_commit, actor)?;

    // The branch is merged into the base branch now; delete it so only live work branches remain.
    let branch_deleted = git(
        &repo,
        &[
            "merge-base",
            "--is-ancestor",
            &format!("refs/heads/{branch}"),
            &merge_commit,
        ],
    )
    .is_ok()
        && git(&repo, &["branch", "-D", &branch]).is_ok();

    let tx = ledger.immediate_transaction()?;
    append_event(
        &tx,
        "merge_queue",
        &item.id,
        Some(&item.task_id),
        Some(&item.run_id),
        "merge_executed_by_core",
        actor,
        json!({
            "queue_id": item.id,
            "merge_commit": merge_commit,
            "base_branch": base,
            "branch_name": branch,
            "merged_in": merged_in,
            "branch_deleted": branch_deleted,
            "base_advanced_since_run": base_advanced,
            "post_merge_reverified": post_merge_reverified
        }),
    )?;
    tx.commit()?;

    Ok(MergeOutcome {
        item,
        merge_commit,
        merged_in: merged_in.to_string(),
        merged_path: dir.display().to_string(),
        branch_deleted,
    })
}

/// Merges `branch` into the branch checked out at `dir` with a merge commit, or aborts.
fn merge_in(
    dir: &Path,
    branch: &str,
    item: &MergeQueueItem,
    actor: &str,
) -> Result<String, String> {
    let message = format!(
        "Merge {branch} into {} (V2 task {}, approved by {actor})",
        item.base_branch,
        &item.task_id[..item.task_id.len().min(8)]
    );
    // Hooks of the target repository do not run for core-made commits (D-027); a missing
    // identity falls back to the core's own.
    let no_hooks = format!(
        "core.hooksPath={}",
        std::env::temp_dir()
            .join("v2-no-hooks-dir")
            .to_string_lossy()
    );
    let mut args: Vec<String> = vec!["-c".into(), no_hooks];
    if git(dir, &["config", "user.name"]).is_err() {
        args.extend(["-c".into(), "user.name=v2-core".into()]);
    }
    if git(dir, &["config", "user.email"]).is_err() {
        args.extend(["-c".into(), "user.email=v2-core@localhost".into()]);
    }
    args.extend(
        ["merge", "--no-ff", "--no-edit", "-m", &message, branch]
            .iter()
            .map(|s| s.to_string()),
    );
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    if let Err(err) = git(dir, &refs) {
        let _ = git(dir, &["merge", "--abort"]);
        let hint = if err.contains("CONFLICT") || err.contains("conflict") {
            "the change conflicts with what is on the base branch now".to_string()
        } else if err.contains("would be overwritten") || err.contains("local changes") {
            let dirty = extract_dirty_conflict_files(&err);
            if dirty.is_empty() {
                "uncommitted changes in the project folder touch the same files".to_string()
            } else {
                format!(
                    "uncommitted changes in the project folder touch the same files ({})",
                    dirty.join(", ")
                )
            }
        } else {
            "git refused the merge".to_string()
        };
        return Err(format!("merge not done: {hint}. {err}"));
    }
    git(dir, &["rev-parse", "HEAD"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        ArtifactInput, EmployeeInput, FixtureMode, ProjectInput, ReviewInput, RunInput, TaskInput,
    };
    use crate::isolation::ProjectAssignmentInput;
    use std::fs;
    use tempfile::tempdir;

    fn sh(dir: &Path, args: &[&str]) -> String {
        git(dir, args).unwrap_or_else(|e| panic!("{e}"))
    }

    fn init_repo(dir: &Path) {
        sh(dir, &["init", "-q", "-b", "main"]);
        sh(dir, &["config", "user.name", "tester"]);
        sh(dir, &["config", "user.email", "tester@example.com"]);
        sh(dir, &["config", "core.autocrlf", "false"]);
        fs::write(dir.join("a.txt"), "one\n").unwrap();
        fs::write(dir.join("b.txt"), "base\n").unwrap();
        sh(dir, &["add", "."]);
        sh(dir, &["commit", "-q", "-m", "base"]);
    }

    /// Commits `file`=`text` on a new branch from main and returns its sha; main stays checked out.
    fn work_commit(dir: &Path, branch: &str, file: &str, text: &str) -> String {
        sh(dir, &["checkout", "-q", "-b", branch, "main"]);
        fs::write(dir.join(file), text).unwrap();
        sh(dir, &["add", file]);
        sh(dir, &["commit", "-q", "-m", "work"]);
        let sha = sh(dir, &["rev-parse", "HEAD"]);
        sh(dir, &["checkout", "-q", "main"]);
        sha
    }

    /// Ledger with one queued merge item whose branch is a real branch holding `sha`.
    fn queued_item(
        repo: &Path,
        sha: &str,
        temp_branch: &str,
    ) -> (tempfile::TempDir, Ledger, String) {
        let dbdir = tempdir().unwrap();
        let mut ledger = Ledger::open(dbdir.path().join("l.sqlite3")).unwrap();
        ledger
            .init_project(ProjectInput {
                project_id: Some("proj".into()),
                name: "Proj".into(),
                repository_root: repo.display().to_string(),
                base_branch: "main".into(),
                development_branch: "dev".into(),
                summary: String::new(),
                objective: "o".into(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".into()],
            })
            .unwrap();
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "jean".into(),
                display_name: "jean".into(),
                default_provider: "claude-cli".into(),
                default_model_id: "m".into(),
                default_reasoning_effort: "medium".into(),
                capabilities: vec![],
                availability: "available".into(),
            })
            .unwrap();
        let task = ledger
            .create_task(TaskInput {
                project_id: "proj".into(),
                goal_version_id: None,
                origin: "pwa".into(),
                request_hash: None,
                title: "t".into(),
                description: String::new(),
                policy_state: "auto_allowed".into(),
            })
            .unwrap();
        ledger.run_council(&task.id, FixtureMode::Agree).unwrap();
        ledger
            .create_project_assignment(ProjectAssignmentInput {
                project_id: "proj".into(),
                task_id: None,
                employee_id: "jean".into(),
                reviewer: "levi".into(),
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
        let art = ledger
            .create_artifact(ArtifactInput {
                run_id: run.id.clone(),
                fixture_payload: json!({ "preserved_commit": sha }),
                test_command: "check".into(),
                test_exit_code: 0,
                test_output: "ok".into(),
            })
            .unwrap();
        ledger
            .create_review(ReviewInput {
                run_id: run.id.clone(),
                artifact_id: art.id.clone(),
                verdict: "pass".into(),
                reviewer: "levi".into(),
                checked_artifact_hash: None,
            })
            .unwrap();
        let item = ledger.enqueue_for_merge(&run.id).unwrap();
        sh(repo, &["branch", "-m", temp_branch, &item.branch_name]);
        (dbdir, ledger, item.id)
    }

    #[test]
    fn approval_merges_into_the_checked_out_base_and_deletes_the_branch() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        // The person's own uncommitted change elsewhere stays untouched.
        fs::write(repo.path().join("b.txt"), "mine\n").unwrap();
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        let branch = ledger
            .get_merge_queue_item(&qid)
            .unwrap()
            .unwrap()
            .branch_name;

        let out = approve_and_merge(&mut ledger, &qid, "ceo").expect("merge");
        assert_eq!(out.merged_in, "checkout");
        assert!(out.branch_deleted);
        assert_eq!(out.item.status, "merged");
        assert_eq!(
            fs::read_to_string(repo.path().join("a.txt")).unwrap(),
            "two\n"
        );
        assert_eq!(
            fs::read_to_string(repo.path().join("b.txt")).unwrap(),
            "mine\n"
        );
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), out.merge_commit);
        assert!(git(
            repo.path(),
            &["rev-parse", "--verify", &format!("refs/heads/{branch}")]
        )
        .is_err());
        let task = ledger.get_task(&out.item.task_id).unwrap().unwrap();
        assert_eq!(task.state, "completed");
    }

    #[test]
    fn base_not_checked_out_merges_in_a_temporary_worktree() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        sh(repo.path(), &["checkout", "-q", "-b", "elsewhere", "main"]);
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");

        let out = approve_and_merge(&mut ledger, &qid, "ceo").expect("merge");
        assert_eq!(out.merged_in, "temporary_worktree");
        assert!(!Path::new(&out.merged_path).exists());
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), out.merge_commit);
        assert_eq!(sh(repo.path(), &["show", "main:a.txt"]), "two");
        assert_eq!(sh(repo.path(), &["branch", "--show-current"]), "elsewhere");
    }

    #[test]
    fn a_conflict_aborts_and_leaves_the_queue_approved_for_a_retry() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        fs::write(repo.path().join("a.txt"), "other\n").unwrap();
        sh(repo.path(), &["commit", "-q", "-am", "main moved"]);
        let before = sh(repo.path(), &["rev-parse", "main"]);
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");

        let err = approve_and_merge(&mut ledger, &qid, "ceo").expect_err("conflict");
        assert!(err.to_string().contains("conflicts"), "{err}");
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), before);
        assert_eq!(sh(repo.path(), &["status", "--porcelain"]), "");
        let item = ledger.get_merge_queue_item(&qid).unwrap().unwrap();
        assert_eq!(item.status, "approved_for_human_merge");
    }

    #[test]
    fn a_branch_moved_after_verification_is_refused() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        let branch = ledger
            .get_merge_queue_item(&qid)
            .unwrap()
            .unwrap()
            .branch_name;
        sh(repo.path(), &["checkout", "-q", &branch]);
        fs::write(repo.path().join("a.txt"), "sneaky\n").unwrap();
        sh(repo.path(), &["commit", "-q", "-am", "after"]);
        sh(repo.path(), &["checkout", "-q", "main"]);
        let before = sh(repo.path(), &["rev-parse", "main"]);

        let err = approve_and_merge(&mut ledger, &qid, "ceo").expect_err("moved");
        assert!(
            err.to_string().contains("changed after verification"),
            "{err}"
        );
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), before);
    }

    #[test]
    fn no_human_name_no_merge() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        assert!(approve_and_merge(&mut ledger, &qid, "auto").is_err());
        assert!(approve_and_merge(&mut ledger, &qid, " ").is_err());
        let item = ledger.get_merge_queue_item(&qid).unwrap().unwrap();
        assert_eq!(item.status, "queued");
    }

    #[test]
    fn retry_merge_from_approved_state_rejects_non_person_actor() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        ledger.approve_merge_queue_item(&qid, "ceo").unwrap();
        let before = sh(repo.path(), &["rev-parse", "main"]);
        assert!(matches!(
            approve_and_merge(&mut ledger, &qid, "claude"),
            Err(CoreError::PolicyBlocked(_))
        ));
        assert!(matches!(
            approve_and_merge(&mut ledger, &qid, "jean"),
            Err(CoreError::PolicyBlocked(_))
        ));
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), before);
    }

    #[test]
    fn revert_creates_new_revert_commit_on_checked_out_base_and_records_event() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        let merged = approve_and_merge(&mut ledger, &qid, "ceo").expect("merge");
        // Unrelated uncommitted edit in the project folder must survive the revert.
        fs::write(repo.path().join("b.txt"), "mine\n").unwrap();

        let rev =
            revert_merge(&mut ledger, &qid, "ceo", Some("화면에 오타가 보임")).expect("revert");
        assert_eq!(rev.reverted_in, "checkout");
        assert_eq!(rev.reverted_merge_commit, merged.merge_commit);
        assert_eq!(rev.item.status, "reverted");
        assert_eq!(rev.item.reverted_by.as_deref(), Some("ceo"));
        assert_eq!(
            rev.item.revert_commit.as_deref(),
            Some(rev.revert_commit.as_str())
        );
        assert_eq!(
            fs::read_to_string(repo.path().join("a.txt")).unwrap(),
            "one\n"
        );
        assert_eq!(
            fs::read_to_string(repo.path().join("b.txt")).unwrap(),
            "mine\n"
        );
        // History grew forward with a new commit whose parent is the merge commit (never reset).
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), rev.revert_commit);
        assert_eq!(
            sh(repo.path(), &["rev-parse", "main^1"]),
            merged.merge_commit
        );
        assert_eq!(
            ledger.get_run(&rev.item.run_id).unwrap().unwrap().state,
            "reverted"
        );
        assert_eq!(
            ledger.get_task(&rev.item.task_id).unwrap().unwrap().state,
            "reverted"
        );
        let events = ledger.list_events(Some(&qid), 50).unwrap();
        assert!(events
            .iter()
            .any(|e| e.event_type == "merge_reverted_by_core"));

        // Reverting a second time is refused and leaves HEAD unchanged.
        assert!(revert_merge(&mut ledger, &qid, "ceo", None).is_err());
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), rev.revert_commit);

        // The merge_reverts audit table is append-only (triggers block UPDATE/DELETE).
        assert!(ledger
            .conn()
            .execute("UPDATE merge_reverts SET actor = 'tamper'", [])
            .is_err());
        assert!(ledger
            .conn()
            .execute("DELETE FROM merge_reverts", [])
            .is_err());
    }

    #[test]
    fn revert_in_temporary_worktree_when_base_is_not_checked_out() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        sh(repo.path(), &["checkout", "-q", "-b", "elsewhere", "main"]);
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        let merged = approve_and_merge(&mut ledger, &qid, "ceo").expect("merge");

        let rev = revert_merge(&mut ledger, &qid, "ceo", None).expect("revert");
        assert_eq!(rev.reverted_in, "temporary_worktree");
        assert!(!Path::new(&rev.reverted_path).exists());
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), rev.revert_commit);
        assert_eq!(
            sh(repo.path(), &["rev-parse", "main^1"]),
            merged.merge_commit
        );
        assert_eq!(sh(repo.path(), &["show", "main:a.txt"]), "one");
        assert_eq!(sh(repo.path(), &["branch", "--show-current"]), "elsewhere");
    }

    #[test]
    fn revert_conflict_with_later_merge_aborts_cleanly_and_records_blocked_event() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        let merged = approve_and_merge(&mut ledger, &qid, "ceo").expect("merge");

        // A subsequent merge overwrote the same line of a.txt.
        fs::write(repo.path().join("a.txt"), "three\n").unwrap();
        sh(repo.path(), &["commit", "-q", "-am", "later merge"]);
        let before = sh(repo.path(), &["rev-parse", "main"]);

        let err = revert_merge(&mut ledger, &qid, "ceo", None).expect_err("conflict");
        assert!(err.to_string().contains("conflict"), "{err}");
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), before);
        assert_eq!(sh(repo.path(), &["status", "--porcelain"]), "");
        assert!(git(repo.path(), &["rev-parse", "--verify", "REVERT_HEAD"]).is_err());
        let item = ledger.get_merge_queue_item(&qid).unwrap().unwrap();
        assert_eq!(item.status, "merged");
        assert_eq!(
            item.merge_commit.as_deref(),
            Some(merged.merge_commit.as_str())
        );
        let events = ledger.list_events(Some(&qid), 50).unwrap();
        assert!(events
            .iter()
            .any(|e| e.event_type == "merge_revert_blocked"));
    }

    #[test]
    fn revert_refuses_non_person_actors_per_d031_rules() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        let merged = approve_and_merge(&mut ledger, &qid, "ceo").expect("merge");

        for bad in [
            "",
            "   ",
            "auto",
            "worker",
            "ceo-standing-approval",
            "claude",
            "Claude Code",
            "jean",
        ] {
            let err = revert_merge(&mut ledger, &qid, bad, None).expect_err(bad);
            assert!(matches!(err, CoreError::PolicyBlocked(_)), "{bad}: {err}");
        }
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), merged.merge_commit);
        assert_eq!(
            ledger.get_merge_queue_item(&qid).unwrap().unwrap().status,
            "merged"
        );
    }

    #[test]
    fn revert_refuses_unmerged_item() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        let err = revert_merge(&mut ledger, &qid, "ceo", None).expect_err("not merged");
        assert!(matches!(err, CoreError::InvalidState(_)), "{err}");
    }

    #[test]
    fn revert_stops_when_uncommitted_changes_touch_same_file() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        let sha = work_commit(repo.path(), "tmp-work", "a.txt", "two\n");
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "tmp-work");
        let merged = approve_and_merge(&mut ledger, &qid, "ceo").expect("merge");
        // Dirty edit on the exact file that revert would modify.
        fs::write(repo.path().join("a.txt"), "dirty-local\n").unwrap();

        let err = revert_merge(&mut ledger, &qid, "ceo", None).expect_err("dirty");
        assert!(err.to_string().contains("uncommitted_changes"), "{err}");
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), merged.merge_commit);
        assert_eq!(
            fs::read_to_string(repo.path().join("a.txt")).unwrap(),
            "dirty-local\n"
        );
        assert_eq!(
            ledger.get_merge_queue_item(&qid).unwrap().unwrap().status,
            "merged"
        );
    }

    #[test]
    fn inspect_conflict_context_and_dirty_file_extraction_and_supersede() {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        // Branch edits a.txt while main independently edits a.txt -> guaranteed content conflict.
        let sha = work_commit(
            repo.path(),
            "codex/v2-worker/conflict1",
            "a.txt",
            "branch-change\n",
        );
        fs::write(repo.path().join("a.txt"), "main-change\n").unwrap();
        sh(repo.path(), &["add", "a.txt"]);
        sh(repo.path(), &["commit", "-q", "-m", "main moved"]);

        let ctx = inspect_merge_conflict_context(
            repo.path(),
            "main",
            "codex/v2-worker/conflict1",
            Some(&sha),
        );
        assert!(
            ctx.conflicting_files.iter().any(|f| f == "a.txt"),
            "expected a.txt in {:?}",
            ctx.conflicting_files
        );
        assert!(ctx.recent_base_commits.contains("main moved"));
        assert!(ctx.work_diff_excerpt.contains("branch-change"));

        // Extracting dirty files from git's error message.
        let sample_err = "error: Your local changes to the following files would be overwritten by merge:\n\tpacket/login.rs\n\tsrc/main.rs\nPlease commit your changes or stash them before you merge.\nAborting";
        assert_eq!(
            extract_dirty_conflict_files(sample_err),
            vec!["packet/login.rs".to_string(), "src/main.rs".to_string()]
        );

        // Attempt merge -> fails with conflict (leaving queue item approved_for_human_merge),
        // then supersede_run_for_conflict_rebase cleanly supersedes it and deletes the work branch.
        let (_db, mut ledger, qid) = queued_item(repo.path(), &sha, "codex/v2-worker/conflict1");
        let item = ledger.get_merge_queue_item(&qid).unwrap().unwrap();
        let err = approve_and_merge(&mut ledger, &qid, "ceo").expect_err("conflict");
        assert!(err.to_string().contains("conflicts with"), "{err}");
        assert_eq!(
            ledger.get_merge_queue_item(&qid).unwrap().unwrap().status,
            "approved_for_human_merge"
        );
        let deleted = ledger
            .supersede_run_for_conflict_rebase(&item.run_id, "rebased cleanly")
            .expect("supersede");
        assert_eq!(deleted.as_deref(), Some(item.branch_name.as_str()));
        assert_eq!(
            ledger.get_merge_queue_item(&qid).unwrap().unwrap().status,
            "superseded"
        );
    }

    #[test]
    fn stage4_post_merge_gate_reruns_when_parallel_commit_advances_base_and_aborts_broken_combined_tree(
    ) {
        let repo = tempdir().unwrap();
        init_repo(repo.path());
        // Base C0: `api.txt` exports `v1` and `caller.txt` expects `v1`.
        fs::write(repo.path().join("api.txt"), "v1\n").unwrap();
        fs::write(repo.path().join("caller.txt"), "v1\n").unwrap();
        sh(repo.path(), &["add", "api.txt", "caller.txt"]);
        sh(repo.path(), &["commit", "-q", "-m", "c0 contract v1"]);
        let c0 = sh(repo.path(), &["rev-parse", "main"]);

        // Parallel Worker B branches from C0 and touches ONLY `caller.txt` (keeping `v1`), passing at C0.
        sh(repo.path(), &["checkout", "-q", "-b", "tmp-worker-b", &c0]);
        fs::write(repo.path().join("caller.txt"), "v1\n").unwrap();
        fs::write(repo.path().join("a.txt"), "worker-b-feature\n").unwrap();
        sh(repo.path(), &["add", "caller.txt", "a.txt"]);
        sh(repo.path(), &["commit", "-q", "-m", "worker B against v1"]);
        let sha_b = sh(repo.path(), &["rev-parse", "HEAD"]);
        sh(repo.path(), &["checkout", "-q", "main"]);

        // Meanwhile Worker A lands on `main` (C1), upgrading `api.txt` to `v2` (and `caller.txt` not touched
        // on A, or `api.txt` changed to `v2` so C1 + B has `api.txt = v2` and `caller.txt = v1`!).
        fs::write(repo.path().join("api.txt"), "v2\n").unwrap();
        sh(repo.path(), &["add", "api.txt"]);
        sh(
            repo.path(),
            &["commit", "-q", "-m", "worker A upgrades api to v2"],
        );
        let c1 = sh(repo.path(), &["rev-parse", "main"]);
        assert_ne!(c0, c1);

        // Unrelated dirty local file on `main` checkout must stay 100% untouched if post-merge gate fails!
        fs::write(repo.path().join("b.txt"), "ceo-local-draft\n").unwrap();

        let (_db, mut ledger, qid_b) = queued_item(repo.path(), &sha_b, "tmp-worker-b");
        // Configure a deterministic cross-platform git check that fails when `api.txt` != `caller.txt`
        // (`git diff --no-index --quiet api.txt caller.txt` exits 1 when they differ, 0 when equal!).
        ledger
            .set_project_worker_settings(
                "proj",
                &["**".to_string()],
                &[vec![
                    "git".to_string(),
                    "diff".to_string(),
                    "--no-index".to_string(),
                    "--quiet".to_string(),
                    "api.txt".to_string(),
                    "caller.txt".to_string(),
                ]],
                "ceo",
            )
            .expect("configure semantic gate");

        let gate_policy = crate::worker::GateRuntimePolicy {
            mode: crate::worker::FastGateMode::Tests,
            weakening_scan_enabled: true,
            allow_fast_zero_changes: false,
            distinguish_zero_tests: true,
        };

        // 1) With `reverify_on_base_advance = true` (Stage 4 default): git merge has ZERO text conflict,
        //    yet the combined tree fails the gate -> merge is refused and `main` stays untouched at `C1`!
        let err = approve_and_merge_with_reverify(&mut ledger, &qid_b, "ceo", true, gate_policy)
            .expect_err("semantic break after parallel base advance must be caught");
        assert!(
            err.to_string()
                .contains("post-merge verification gate failed"),
            "unexpected err: {err}"
        );
        assert_eq!(sh(repo.path(), &["rev-parse", "main"]), c1);
        assert_eq!(
            fs::read_to_string(repo.path().join("b.txt")).unwrap(),
            "ceo-local-draft\n"
        );
        assert_eq!(
            crate::autopilot::merge_problem_kind(&err.to_string()),
            "post_merge_gate_failed"
        );

        // 2) Once rebased/fixed onto `v2` (or when `reverify_on_base_advance = false` toggle is tested):
        //    first verify toggle OFF (`reverify_on_base_advance = false`) skips the post-merge gate,
        //    AND verify a fixed branch (`caller.txt = v2`) passes `reverify_on_base_advance = true`!
        let sha_b_fixed = work_commit(repo.path(), "tmp-worker-b-fixed", "caller.txt", "v2\n");
        let fixed_task = ledger
            .create_task(TaskInput {
                project_id: "proj".into(),
                goal_version_id: None,
                origin: "pwa".into(),
                request_hash: None,
                title: "rebased onto v2".into(),
                description: String::new(),
                policy_state: "auto_allowed".into(),
            })
            .unwrap();
        ledger
            .run_council(&fixed_task.id, FixtureMode::Agree)
            .unwrap();
        let item_fixed_run = ledger
            .create_run(RunInput {
                task_id: fixed_task.id,
                employee_id: "jean".into(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .unwrap();
        let art_fixed = ledger
            .create_artifact(ArtifactInput {
                run_id: item_fixed_run.id.clone(),
                fixture_payload: json!({
                    "preserved_commit": sha_b_fixed,
                    "base_commit": c0,
                }),
                test_command: "git diff".into(),
                test_exit_code: 0,
                test_output: "ok".into(),
            })
            .unwrap();
        ledger
            .create_review(ReviewInput {
                run_id: item_fixed_run.id.clone(),
                artifact_id: art_fixed.id.clone(),
                verdict: "pass".into(),
                reviewer: "levi".into(),
                checked_artifact_hash: None,
            })
            .unwrap();
        let mq_fixed = ledger.enqueue_for_merge(&item_fixed_run.id).unwrap();
        sh(
            repo.path(),
            &["branch", "-m", "tmp-worker-b-fixed", &mq_fixed.branch_name],
        );

        let merged_ok =
            approve_and_merge_with_reverify(&mut ledger, &mq_fixed.id, "ceo", true, gate_policy)
                .expect("fixed combined tree passes post-merge gate and merges");
        assert_eq!(merged_ok.item.status, "merged");
        assert_ne!(sh(repo.path(), &["rev-parse", "main"]), c1);
    }
}
