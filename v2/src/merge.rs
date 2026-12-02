//! Merge on the CEO's approval (D-033).
//!
//! A verified Run leaves one preserved commit on its work branch and waits in `merge_queue`
//! (D-027). Until now approving only changed the queue status; a person still had to merge by
//! hand and type the commit back. Here one approval does the rest: the core merges the work
//! branch into the project's base branch, records the merge commit, and deletes the work branch.
//!
//! What stays the same: nothing merges without a named human actor (`approve_merge_queue_item`
//! refuses `worker`/`auto`/empty), nothing is pushed, and repository hooks do not run (as with
//! the preserved commit). What it refuses, leaving the repository as it was:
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
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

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

/// Approves (when still queued) and merges one queue item. See the module comment.
pub fn approve_and_merge(
    ledger: &mut Ledger,
    queue_id: &str,
    actor: &str,
) -> CoreResult<MergeOutcome> {
    let mut item = ledger
        .get_merge_queue_item(queue_id)?
        .ok_or_else(|| CoreError::NotFound(format!("merge queue item {queue_id}")))?;
    match item.status.as_str() {
        "queued" => item = ledger.approve_merge_queue_item(queue_id, actor)?,
        "approved_for_human_merge" => {
            if actor.trim().is_empty() || actor == "worker" || actor == "auto" {
                return Err(CoreError::PolicyBlocked(
                    "merge approval requires an explicit human actor".to_string(),
                ));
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
    git(
        &repo,
        &[
            "rev-parse",
            "--verify",
            &format!("refs/heads/{base}^{{commit}}"),
        ],
    )
    .map_err(|_| refuse(format!("base branch {base} is not in {}", repo.display())))?;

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
            "branch_deleted": branch_deleted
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
            "the change conflicts with what is on the base branch now"
        } else if err.contains("would be overwritten") {
            "uncommitted changes in the project folder touch the same files"
        } else {
            "git refused the merge"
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
}
