//! Project page support (D-035): rename a project, move its folder, and pick the base branch
//! from the repository instead of assuming `main`.
//!
//! Kept apart from `core.rs` so the screen's needs do not touch the ledger core. Every change
//! is an event on the project stream, like `set_project_base_branch`.

use crate::core::{append_event, Ledger, ProjectRecord};
use crate::errors::{CoreError, CoreResult};
use rusqlite::params;
use serde_json::json;
use std::path::Path;
use std::process::Command;

fn git_ok(dir: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = command.output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The branch Worker Runs should start from: `main` or `master` when the repository has it,
/// otherwise the branch checked out in the folder. `None` when the folder is not a git
/// repository or has no branch yet.
pub fn detect_base_branch(repository_root: &Path) -> Option<String> {
    for name in ["main", "master"] {
        if git_ok(
            repository_root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/heads/{name}"),
            ],
        )
        .is_some()
        {
            return Some(name.to_string());
        }
    }
    git_ok(
        repository_root,
        &["symbolic-ref", "--quiet", "--short", "HEAD"],
    )
    .filter(|b| !b.is_empty())
}

/// Refuses a folder that does not exist; the message is shown on screen as it is.
pub fn check_folder(repository_root: &str) -> CoreResult<()> {
    let trimmed = repository_root.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidState("경로를 적어 주세요.".to_string()));
    }
    if !Path::new(trimmed).is_dir() {
        return Err(CoreError::InvalidState(format!(
            "이 PC에 `{trimmed}` 폴더가 없습니다. 경로를 다시 확인해 주세요."
        )));
    }
    Ok(())
}

impl Ledger {
    /// Renames a project and/or moves it to another folder. When the folder changes and the
    /// caller names no base branch, the base branch is read from the new repository.
    pub fn update_project_identity(
        &mut self,
        project_id: &str,
        name: Option<&str>,
        repository_root: Option<&str>,
        actor: &str,
    ) -> CoreResult<ProjectRecord> {
        let previous = self
            .get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
        let name = name.map(str::trim).filter(|s| !s.is_empty());
        let root = repository_root.map(str::trim).filter(|s| !s.is_empty());
        if let Some(root) = root {
            check_folder(root)?;
        }
        let new_name = name.unwrap_or(&previous.name).to_string();
        let new_root = root.unwrap_or(&previous.repository_root).to_string();
        if new_name == previous.name && new_root == previous.repository_root {
            return Ok(previous);
        }
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE projects SET name = ?, repository_root = ? WHERE id = ?",
            params![new_name, new_root, project_id],
        )?;
        append_event(
            &tx,
            "project",
            project_id,
            None,
            None,
            "project_identity_changed",
            actor,
            json!({
                "name": { "from": previous.name, "to": new_name },
                "repository_root": { "from": previous.repository_root, "to": new_root }
            }),
        )?;
        tx.commit()?;
        if new_root != previous.repository_root {
            if let Some(branch) = detect_base_branch(Path::new(&new_root)) {
                if branch != previous.base_branch {
                    return self.set_project_base_branch(project_id, &branch, actor);
                }
            }
        }
        self.get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ProjectInput;
    use tempfile::tempdir;

    fn git(dir: &Path, args: &[&str]) {
        assert!(git_ok(dir, args).is_some(), "git {args:?}");
    }

    fn repo_on(branch: &str) -> tempfile::TempDir {
        let dir = tempdir().unwrap();
        git(dir.path(), &["init", "-q", "-b", branch]);
        git(dir.path(), &["config", "user.name", "t"]);
        git(dir.path(), &["config", "user.email", "t@example.com"]);
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-q", "-m", "a"]);
        dir
    }

    fn ledger_with(root: &str) -> (tempfile::TempDir, Ledger) {
        let dir = tempdir().unwrap();
        let mut ledger = Ledger::open(dir.path().join("l.sqlite3")).unwrap();
        ledger
            .init_project(ProjectInput {
                project_id: Some("p".into()),
                name: "Old".into(),
                repository_root: root.into(),
                base_branch: "main".into(),
                development_branch: "dev".into(),
                summary: String::new(),
                objective: "o".into(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec![],
            })
            .unwrap();
        (dir, ledger)
    }

    #[test]
    fn base_branch_is_read_from_the_repository() {
        assert_eq!(
            detect_base_branch(repo_on("master").path()).as_deref(),
            Some("master")
        );
        assert_eq!(
            detect_base_branch(repo_on("main").path()).as_deref(),
            Some("main")
        );
        assert_eq!(
            detect_base_branch(repo_on("trunk").path()).as_deref(),
            Some("trunk")
        );
        assert_eq!(detect_base_branch(tempdir().unwrap().path()), None);
    }

    #[test]
    fn rename_and_move_update_the_project_and_its_base_branch() {
        let first = repo_on("main");
        let second = repo_on("master");
        let (_db, mut ledger) = ledger_with(&first.path().display().to_string());

        let p = ledger
            .update_project_identity("p", Some("  New name "), None, "ceo")
            .unwrap();
        assert_eq!(p.name, "New name");
        assert_eq!(p.base_branch, "main");

        let moved = second.path().display().to_string();
        let p = ledger
            .update_project_identity("p", None, Some(&moved), "ceo")
            .unwrap();
        assert_eq!(p.repository_root, moved);
        assert_eq!(p.base_branch, "master");
        let kinds: Vec<String> = ledger
            .list_events(Some("p"), 50)
            .unwrap()
            .into_iter()
            .map(|e| e.event_type)
            .collect();
        assert_eq!(
            kinds
                .iter()
                .filter(|k| k.as_str() == "project_identity_changed")
                .count(),
            2
        );
        assert!(kinds.iter().any(|k| k == "project_base_branch_changed"));
    }

    #[test]
    fn a_missing_folder_is_refused_and_nothing_changes() {
        let first = repo_on("main");
        let (_db, mut ledger) = ledger_with(&first.path().display().to_string());
        let err = ledger
            .update_project_identity("p", Some("X"), Some("Z:\\no\\such\\folder"), "ceo")
            .unwrap_err();
        assert!(err.to_string().contains("폴더가 없습니다"), "{err}");
        assert_eq!(ledger.get_project("p").unwrap().unwrap().name, "Old");
    }
}
