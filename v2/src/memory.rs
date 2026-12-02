//! Phase 4 (Gate E) Source-Linked Memory engine (`MEMORY_DESIGN.md`).
//!
//! Rules enforced:
//! - Five kinds: `event_memory`, `project_memory`, `global_memory`, `explicit_memory`, `working_note`
//! - Auto-save allowlist ONLY from verified events (Goal constraints, Council decision, project env,
//!   verified test fix, verified probe); working notes and speculation are never auto-promoted
//! - Explicit memory ("기억해") scans for secrets/tokens/JWT/passwords/Authorization headers BEFORE
//!   persisting; if detected, blocks save and returns `policy_state = ask_user`
//! - Revisions create a new `memory_id` with `supersedes_memory_id` (no in-place body overwrite)
//! - Stale or contradicted items include explicit warnings in query results

use crate::core::{append_event, canonical, hash_text, new_id, now, parse_json, Ledger};
use crate::errors::{CoreError, CoreResult};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::json;

const ALLOWED_KINDS: [&str; 5] = [
    "event_memory",
    "project_memory",
    "global_memory",
    "explicit_memory",
    "working_note",
];

const ALLOWED_CONFIDENCE: [&str; 3] = ["low", "medium", "high"];
const ALLOWED_VERIFICATION: [&str; 5] = [
    "unverified",
    "checked",
    "confirmed",
    "contradicted",
    "stale",
];

/// Allowlist of verified event types eligible for automatic memory promotion (`MEMORY_DESIGN.md` §2).
const AUTO_SAVE_EVENT_ALLOWLIST: [&str; 6] = [
    "goal_version_created",
    "council_completed",
    "live_council_dry_run_completed",
    "project_initialized",
    "human_merge_recorded",
    "probe_verified",
];

#[derive(Debug, Clone, Serialize)]
pub struct MemoryItemRecord {
    pub memory_id: String,
    pub kind: String,
    pub content: String,
    pub scope: String,
    pub project_id: Option<String>,
    pub source_event_ids: Vec<String>,
    pub source_hashes: Vec<String>,
    pub confidence: String,
    pub verification_status: String,
    pub provenance: String,
    pub verified_by: Option<String>,
    pub supersedes_memory_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub expires_at: Option<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AutoMemoryInput {
    pub source_event_id: String,
    pub kind: String,
    pub content: String,
    pub scope: String,
    pub project_id: Option<String>,
    pub confidence: String,
    pub verified_by: String,
}

#[derive(Debug, Clone)]
pub struct ExplicitMemoryInput {
    pub content: String,
    pub scope: String,
    pub project_id: Option<String>,
    pub actor: String,
    pub source_message: String,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExplicitMemoryResult {
    pub saved: bool,
    pub policy_state: String,
    pub warning: Option<String>,
    pub item: Option<MemoryItemRecord>,
}

#[derive(Debug, Clone)]
pub struct MemoryReviseInput {
    pub supersedes_memory_id: String,
    pub new_content: String,
    pub actor: String,
    pub verification_status: String,
}

/// Returns a descriptive reason if text appears to contain a secret or credential that
/// must never be stored in memory (`MEMORY_DESIGN.md` §3, `TOOLS_POLICY.md` §5).
pub fn detect_sensitive_secret(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    if lower.contains("authorization:")
        || lower.contains("bearer ")
        || lower.contains("set-cookie:")
        || lower.contains("cookie:")
    {
        return Some("raw authorization or cookie header detected");
    }
    if lower.contains("-----begin") && lower.contains("private key") {
        return Some("private key material detected");
    }
    for key_marker in [
        "api_key=",
        "api-key:",
        "apikey=",
        "password=",
        "passwd=",
        "oauth_token=",
        "access_token=",
        "refresh_token=",
        "client_secret=",
    ] {
        if lower.contains(key_marker) {
            return Some("credential key-value assignment detected");
        }
    }
    for token in text.split_whitespace() {
        let trimmed = token.trim_matches(|ch: char| {
            matches!(
                ch,
                '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'
            )
        });
        if (trimmed.starts_with("sk-") && trimmed.len() > 8)
            || (trimmed.starts_with("ghp_") && trimmed.len() > 8)
            || (trimmed.starts_with("xoxb-") && trimmed.len() > 8)
            || (trimmed.starts_with("eyJ") && trimmed.matches('.').count() >= 2)
        {
            return Some("secret token or JWT detected");
        }
    }
    None
}

impl Ledger {
    /// Auto-saves a memory item strictly from an allowlisted verified source event.
    pub fn promote_event_memory(&mut self, input: AutoMemoryInput) -> CoreResult<MemoryItemRecord> {
        validate_kind(&input.kind)?;
        if input.kind == "working_note" {
            return Err(CoreError::PolicyBlocked(
                "working_note cannot be auto-promoted to long-term memory".to_string(),
            ));
        }
        validate_confidence(&input.confidence)?;
        if let Some(reason) = detect_sensitive_secret(&input.content) {
            return Err(CoreError::PolicyBlocked(format!(
                "refused to persist secret in auto memory: {reason}"
            )));
        }

        let source_event: Option<(String, String)> = self
            .conn()
            .query_row(
                "SELECT event_type, payload_hash FROM events WHERE event_id = ?",
                [&input.source_event_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((event_type, payload_hash)) = source_event else {
            return Err(CoreError::NotFound(format!(
                "source event {}",
                input.source_event_id
            )));
        };
        if !AUTO_SAVE_EVENT_ALLOWLIST.contains(&event_type.as_str()) {
            return Err(CoreError::PolicyBlocked(format!(
                "event_type {event_type} is not in the memory auto-save allowlist"
            )));
        }

        let memory_id = new_id();
        let timestamp = now();
        let source_events = vec![input.source_event_id.clone()];
        let source_hashes = vec![payload_hash.clone()];
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO memory_items (memory_id, kind, content, scope, project_id, source_event_ids_json, source_hashes_json, confidence, verification_status, provenance, verified_by, supersedes_memory_id, created_at, updated_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'confirmed', ?, ?, NULL, ?, ?, NULL)",
            params![
                memory_id,
                input.kind,
                input.content,
                input.scope,
                input.project_id,
                canonical(&source_events)?,
                canonical(&source_hashes)?,
                input.confidence,
                format!("auto_allowlist:{event_type}"),
                input.verified_by,
                timestamp,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "memory",
            &memory_id,
            None,
            None,
            "memory_auto_saved",
            &input.verified_by,
            json!({
                "kind": input.kind,
                "scope": input.scope,
                "source_event_id": input.source_event_id,
                "source_hash": payload_hash,
                "content_hash": hash_text(&input.content)
            }),
        )?;
        tx.commit()?;
        self.get_memory_item(&memory_id)?
            .ok_or_else(|| CoreError::NotFound(format!("memory {memory_id}")))
    }

    /// Saves explicit user memory ("기억해") after scanning for secrets/sensitive values.
    /// If sensitive info is detected, refuses persistence and returns `ask_user`.
    pub fn remember_explicit(
        &mut self,
        input: ExplicitMemoryInput,
    ) -> CoreResult<ExplicitMemoryResult> {
        if let Some(reason) = detect_sensitive_secret(&input.content)
            .or_else(|| detect_sensitive_secret(&input.source_message))
        {
            let event_ref = new_id();
            let tx = self.immediate_transaction()?;
            append_event(
                &tx,
                "memory",
                &event_ref,
                None,
                None,
                "memory_secret_blocked",
                &input.actor,
                json!({
                    "scope": input.scope,
                    "policy_state": "ask_user",
                    "reason": reason
                }),
            )?;
            tx.commit()?;
            return Ok(ExplicitMemoryResult {
                saved: false,
                policy_state: "ask_user".to_string(),
                warning: Some(format!(
                    "민감정보가 감지되어 자동 저장하지 않았습니다 ({reason}). 비밀값을 제거한 뒤 다시 확인해 주세요."
                )),
                item: None,
            });
        }

        let memory_id = new_id();
        let timestamp = now();
        let source_hash = hash_text(&input.source_message);
        let tx = self.immediate_transaction()?;
        let event_id = append_event(
            &tx,
            "memory",
            &memory_id,
            None,
            None,
            "memory_explicit_saved",
            &input.actor,
            json!({
                "scope": input.scope,
                "project_id": input.project_id,
                "source_hash": source_hash,
                "content_hash": hash_text(&input.content),
                "provenance": "explicit_user",
                "expires_at": input.expires_at
            }),
        )?;
        tx.execute(
            "INSERT INTO memory_items (memory_id, kind, content, scope, project_id, source_event_ids_json, source_hashes_json, confidence, verification_status, provenance, verified_by, supersedes_memory_id, created_at, updated_at, expires_at) VALUES (?, 'explicit_memory', ?, ?, ?, ?, ?, 'high', 'confirmed', 'explicit_user', ?, NULL, ?, ?, ?)",
            params![
                memory_id,
                input.content,
                input.scope,
                input.project_id,
                canonical(&vec![event_id])?,
                canonical(&vec![source_hash])?,
                input.actor,
                timestamp,
                timestamp,
                input.expires_at
            ],
        )?;
        tx.commit()?;
        let item = self
            .get_memory_item(&memory_id)?
            .ok_or_else(|| CoreError::NotFound(format!("memory {memory_id}")))?;
        Ok(ExplicitMemoryResult {
            saved: true,
            policy_state: "auto_allowed".to_string(),
            warning: None,
            item: Some(item),
        })
    }

    /// Creates a new memory revision superseding an older item without overwriting its body.
    pub fn revise_memory(&mut self, input: MemoryReviseInput) -> CoreResult<MemoryItemRecord> {
        validate_verification(&input.verification_status)?;
        if let Some(reason) = detect_sensitive_secret(&input.new_content) {
            return Err(CoreError::PolicyBlocked(format!(
                "refused to persist secret in memory revision: {reason}"
            )));
        }
        let prior = self
            .get_memory_item(&input.supersedes_memory_id)?
            .ok_or_else(|| CoreError::NotFound(format!("memory {}", input.supersedes_memory_id)))?;
        let new_memory_id = new_id();
        let timestamp = now();
        let content_hash = hash_text(&input.new_content);
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE memory_items SET verification_status = 'stale', updated_at = ? WHERE memory_id = ?",
            params![timestamp, prior.memory_id],
        )?;
        let event_id = append_event(
            &tx,
            "memory",
            &new_memory_id,
            None,
            None,
            "memory_revised",
            &input.actor,
            json!({
                "supersedes_memory_id": prior.memory_id,
                "content_hash": content_hash,
                "verification_status": input.verification_status
            }),
        )?;
        let mut sources = prior.source_event_ids.clone();
        sources.push(event_id);
        let mut hashes = prior.source_hashes.clone();
        hashes.push(content_hash);
        tx.execute(
            "INSERT INTO memory_items (memory_id, kind, content, scope, project_id, source_event_ids_json, source_hashes_json, confidence, verification_status, provenance, verified_by, supersedes_memory_id, created_at, updated_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                new_memory_id,
                prior.kind,
                input.new_content,
                prior.scope,
                prior.project_id,
                canonical(&sources)?,
                canonical(&hashes)?,
                prior.confidence,
                input.verification_status,
                prior.provenance,
                input.actor,
                prior.memory_id,
                timestamp,
                timestamp,
                prior.expires_at
            ],
        )?;
        tx.commit()?;
        self.get_memory_item(&new_memory_id)?
            .ok_or_else(|| CoreError::NotFound(format!("memory {new_memory_id}")))
    }

    pub fn get_memory_item(&self, memory_id: &str) -> CoreResult<Option<MemoryItemRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT memory_id, kind, content, scope, project_id, source_event_ids_json, source_hashes_json, confidence, verification_status, provenance, verified_by, supersedes_memory_id, created_at, updated_at, expires_at FROM memory_items WHERE memory_id = ?",
                [memory_id],
                memory_from_row,
            )
            .optional()?)
    }

    pub fn query_memory(
        &self,
        scope: Option<&str>,
        project_id: Option<&str>,
        include_stale: bool,
    ) -> CoreResult<Vec<MemoryItemRecord>> {
        let mut statement = self.conn().prepare(
            "SELECT memory_id, kind, content, scope, project_id, source_event_ids_json, source_hashes_json, confidence, verification_status, provenance, verified_by, supersedes_memory_id, created_at, updated_at, expires_at FROM memory_items WHERE (?1 IS NULL OR scope = ?1) AND (?2 IS NULL OR project_id = ?2) AND (?3 = 1 OR verification_status NOT IN ('stale', 'contradicted')) ORDER BY created_at DESC, memory_id",
        )?;
        let rows = statement.query_map(
            params![scope, project_id, i64::from(include_stale)],
            memory_from_row,
        )?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }
}

fn memory_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryItemRecord> {
    let verification_status: String = row.get(8)?;
    let warning = match verification_status.as_str() {
        "stale" => Some(
            "stale memory: superseded or outdated, do not treat as active instruction".to_string(),
        ),
        "contradicted" => {
            Some("contradicted memory: conflicts with verified facts, warn Council".to_string())
        }
        _ => None,
    };
    Ok(MemoryItemRecord {
        memory_id: row.get(0)?,
        kind: row.get(1)?,
        content: row.get(2)?,
        scope: row.get(3)?,
        project_id: row.get(4)?,
        source_event_ids: parse_json(row.get(5)?)?,
        source_hashes: parse_json(row.get(6)?)?,
        confidence: row.get(7)?,
        verification_status,
        provenance: row.get(9)?,
        verified_by: row.get(10)?,
        supersedes_memory_id: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
        expires_at: row.get(14)?,
        warning,
    })
}

fn validate_kind(kind: &str) -> CoreResult<()> {
    if ALLOWED_KINDS.contains(&kind) {
        Ok(())
    } else {
        Err(CoreError::InvalidState(format!(
            "unsupported memory kind {kind}"
        )))
    }
}

fn validate_confidence(value: &str) -> CoreResult<()> {
    if ALLOWED_CONFIDENCE.contains(&value) {
        Ok(())
    } else {
        Err(CoreError::InvalidState(format!(
            "unsupported memory confidence {value}"
        )))
    }
}

fn validate_verification(value: &str) -> CoreResult<()> {
    if ALLOWED_VERIFICATION.contains(&value) {
        Ok(())
    } else {
        Err(CoreError::InvalidState(format!(
            "unsupported memory verification_status {value}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{ProjectInput, TaskInput};

    #[test]
    fn explicit_memory_blocks_secrets_with_ask_user_and_persists_clean_items() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");

        let blocked = ledger
            .remember_explicit(ExplicitMemoryInput {
                content: "Use sk-live-secret-token-987654 for deploy".to_string(),
                scope: "global".to_string(),
                project_id: None,
                actor: "operator".to_string(),
                source_message: "기억해: sk-live-secret-token-987654".to_string(),
                expires_at: None,
            })
            .expect("result");
        assert!(!blocked.saved);
        assert_eq!(blocked.policy_state, "ask_user");
        assert!(blocked.item.is_none());
        assert!(ledger
            .query_memory(Some("global"), None, true)
            .expect("query")
            .is_empty());

        let saved = ledger
            .remember_explicit(ExplicitMemoryInput {
                content: "Always keep main merge behind human approval gate".to_string(),
                scope: "global".to_string(),
                project_id: None,
                actor: "operator".to_string(),
                source_message: "다음부터 기억해: main 병합은 반드시 사람 승인 후 진행".to_string(),
                expires_at: None,
            })
            .expect("saved");
        assert!(saved.saved);
        assert_eq!(saved.policy_state, "auto_allowed");
        let item = saved.item.expect("item");
        assert_eq!(item.provenance, "explicit_user");
        assert_eq!(item.verification_status, "confirmed");
        assert!(!item.source_event_ids.is_empty());
        assert!(!item.source_hashes.is_empty());

        // Revision creates a new memory item and marks the prior item stale without overwriting it
        let revised = ledger
            .revise_memory(MemoryReviseInput {
                supersedes_memory_id: item.memory_id.clone(),
                new_content: "Main merge requires human approval plus merge commit receipt"
                    .to_string(),
                actor: "operator".to_string(),
                verification_status: "confirmed".to_string(),
            })
            .expect("revised");
        assert_ne!(revised.memory_id, item.memory_id);
        assert_eq!(
            revised.supersedes_memory_id.as_deref(),
            Some(item.memory_id.as_str())
        );

        let old = ledger
            .get_memory_item(&item.memory_id)
            .expect("old")
            .expect("exists");
        assert_eq!(old.content, item.content);
        assert_eq!(old.verification_status, "stale");
        assert!(old.warning.is_some());
    }

    #[test]
    fn auto_memory_enforces_verified_event_allowlist_and_blocks_working_notes() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("mem-proj".to_string()),
                name: "Memory Project".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/mem".to_string(),
                summary: "mem test".to_string(),
                objective: "verify allowlist".to_string(),
                scope: vec!["v2/**".to_string()],
                prohibited_scope: vec!["main".to_string()],
                constraints: vec!["SQLite".to_string()],
                acceptance: vec!["cargo test".to_string()],
            })
            .expect("project");
        let task = ledger
            .create_task(TaskInput {
                project_id: project.id.clone(),
                goal_version_id: None,
                origin: "cli".to_string(),
                request_hash: Some("mem-task-1".to_string()),
                title: "Mem Task".to_string(),
                description: "Non-allowlist event".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        let events = ledger.list_events(None, 50).expect("events");
        let task_ev = events
            .iter()
            .find(|e| e.event_type == "task_created" && e.aggregate_id == task.id)
            .expect("task_created");
        let goal_ev = events
            .iter()
            .find(|e| e.event_type == "goal_version_created")
            .expect("goal_version_created");

        // Non-allowlisted event blocked
        assert!(matches!(
            ledger.promote_event_memory(AutoMemoryInput {
                source_event_id: task_ev.event_id.clone(),
                kind: "project_memory".to_string(),
                content: "unverified task note".to_string(),
                scope: "project:mem-proj".to_string(),
                project_id: Some(project.id.clone()),
                confidence: "medium".to_string(),
                verified_by: "elvin".to_string(),
            }),
            Err(CoreError::PolicyBlocked(_))
        ));

        // Working note auto-promotion blocked
        assert!(matches!(
            ledger.promote_event_memory(AutoMemoryInput {
                source_event_id: goal_ev.event_id.clone(),
                kind: "working_note".to_string(),
                content: "temporary scratchpad".to_string(),
                scope: "project:mem-proj".to_string(),
                project_id: Some(project.id.clone()),
                confidence: "low".to_string(),
                verified_by: "elvin".to_string(),
            }),
            Err(CoreError::PolicyBlocked(_))
        ));

        // Allowlisted verified event succeeds
        let promoted = ledger
            .promote_event_memory(AutoMemoryInput {
                source_event_id: goal_ev.event_id.clone(),
                kind: "project_memory".to_string(),
                content: "Project mem-proj enforces SQLite-only ledger inside v2/**".to_string(),
                scope: "project:mem-proj".to_string(),
                project_id: Some(project.id.clone()),
                confidence: "high".to_string(),
                verified_by: "elvin".to_string(),
            })
            .expect("promoted");
        assert_eq!(promoted.verification_status, "confirmed");
        assert_eq!(promoted.source_event_ids, vec![goal_ev.event_id.clone()]);
    }
}
