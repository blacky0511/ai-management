//! Memory, rejection, revert and handover reinjection for Worker Runs (D-038).
//!
//! Between Runs, verified knowledge already lives in the ledger (`handovers`, `interventions`,
//! `run_independent_reviews`, `merge_reverts`, `memory_items`) but was never fed into the next
//! Worker's prompt. This module collects strictly verified, non-expired, secret-free records for
//! the current project and task into a bounded reference block (`REINJECT_MAX_CHARS` = 2,400).
//!
//! Safety boundaries:
//! - Never injects `working_note`, `stale`, `contradicted`, `unverified`, or expired memories.
//! - Drops any candidate text matching `detect_sensitive_secret` and masks remaining text via
//!   `redact_secrets_in_text`.
//! - Never injects `HandoverPackage::next_command` (Workers cannot run shell commands).
//! - Marks the block explicitly as historical reference data: core rules, project guide, and the
//!   current task/Council plan always take precedence.
//! - Switchable off via `V2_MEMORY_REINJECT=0|false|off|no` for A/B measurement (item 6).

use crate::core::{append_event, hash_text, now_micros, Ledger};
use crate::errors::{CoreError, CoreResult};
use crate::isolation::HandoverPackage;
use crate::memory::detect_sensitive_secret;
use crate::providers::redact_secrets_in_text;
use crate::review::ReviewFinding;
use rusqlite::params;
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, HashSet};

/// Maximum characters of the rendered reinjection block inside `user_prompt` (D-038).
pub const REINJECT_MAX_CHARS: usize = 2_400;
const ITEM_LINE_MAX_CHARS: usize = 220;
const MAX_HANDOVERS: usize = 2;
const MAX_HANDOVER_PENDING: usize = 5;
const MAX_INTERVENTIONS: usize = 5;
const MAX_REVIEW_FINDINGS: usize = 3;
const MAX_REVERTS: usize = 2;
const MAX_PROJECT_MEMORIES: usize = 5;
const MAX_GLOBAL_MEMORIES: usize = 3;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReinjectedItem {
    /// One of `handover`, `rejection`, `human_intervention`, `review_blocking`, `merge_revert`,
    /// `project_memory`, `global_memory`.
    pub source_kind: String,
    pub source_id: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WorkerReinjectionPacket {
    pub project_id: String,
    pub task_id: Option<String>,
    pub items: Vec<ReinjectedItem>,
    pub counts_by_kind: BTreeMap<String, usize>,
    pub rendered_text: String,
    pub rendered_chars: usize,
    pub sha256: String,
    pub truncated: bool,
    pub dropped_secret_count: usize,
}

impl WorkerReinjectionPacket {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() || self.rendered_text.trim().is_empty()
    }
}

pub fn reinject_enabled_from_env() -> bool {
    std::env::var("V2_MEMORY_REINJECT")
        .map(|raw| switch_is_on(&raw))
        .unwrap_or(true)
}

fn switch_is_on(raw: &str) -> bool {
    !matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

fn clip_single_line(raw: &str, max_chars: usize) -> String {
    let flat = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max_chars {
        flat
    } else {
        let kept: String = flat.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{kept}…")
    }
}

/// Converts a civil date `(year, month, day)` to days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

fn parse_iso_utc_micros(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (hour, min, sec) = if s.len() >= 19 && (bytes[10] == b'T' || bytes[10] == b' ') {
        let h: i64 = s.get(11..13)?.parse().ok()?;
        let m: i64 = s.get(14..16)?.parse().ok()?;
        let sc: i64 = s.get(17..19)?.parse().ok()?;
        (h, m, sc)
    } else {
        (0, 0, 0)
    };
    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + hour * 3_600 + min * 60 + sec;
    secs.checked_mul(1_000_000)
}

fn is_expired(expires_at: Option<&str>, now_us: i64) -> bool {
    let Some(raw) = expires_at.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    if let Ok(num) = raw.parse::<i64>() {
        let exp_us = if num < 10_000_000_000 {
            num.saturating_mul(1_000_000)
        } else if num < 10_000_000_000_000 {
            num.saturating_mul(1_000)
        } else {
            num
        };
        return exp_us <= now_us;
    }
    match parse_iso_utc_micros(raw) {
        Some(exp_us) => exp_us <= now_us,
        None => true,
    }
}

/// Filters and masks one candidate line. Returns `Ok(None)` if empty after cleaning, or `Err(())`
/// if a secret was detected and the entire item must be dropped.
fn sanitize_candidate(raw: &str, max_chars: usize) -> Result<Option<String>, ()> {
    if detect_sensitive_secret(raw).is_some() {
        return Err(());
    }
    let Some(masked) = redact_secrets_in_text(raw) else {
        return Ok(None);
    };
    let clipped = clip_single_line(&masked, max_chars);
    if clipped.is_empty() {
        Ok(None)
    } else {
        Ok(Some(clipped))
    }
}

fn section_heading(kind: &str) -> &'static str {
    match kind {
        "handover" => "[Handover from prior Run]",
        "rejection" | "human_intervention" => "[Prior rejections & interventions]",
        "review_blocking" => "[Prior independent review blocking findings]",
        "merge_revert" => "[Prior reverted merges]",
        "project_memory" => "[Verified project memory]",
        "global_memory" => "[Verified global memory]",
        _ => "[Reference]",
    }
}

impl Ledger {
    /// Collects strictly verified, non-expired, secret-free prior context for a Worker Run
    /// (D-038), ordered by priority and capped at `REINJECT_MAX_CHARS`.
    pub fn build_worker_reinjection_packet(
        &self,
        project_id: &str,
        task_id: Option<&str>,
        parent_run_id: Option<&str>,
    ) -> CoreResult<WorkerReinjectionPacket> {
        let _project = self
            .get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
        let now_us = now_micros();
        let mut candidates: Vec<ReinjectedItem> = Vec::new();
        let mut dropped_secret_count = 0usize;

        // 1. Handovers for the same task or linked parent run (never includes `next_command`).
        if task_id.is_some() || parent_run_id.is_some() {
            let mut stmt = self.conn().prepare(
                "SELECT id, from_employee_id, package_json, acceptance_note
                 FROM handovers
                 WHERE project_id = ?1
                   AND status IN ('accepted', 'pending_acceptance')
                   AND ((?2 IS NOT NULL AND task_id = ?2) OR (?3 IS NOT NULL AND from_run_id = ?3))
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?4",
            )?;
            let rows = stmt.query_map(
                params![project_id, task_id, parent_run_id, MAX_HANDOVERS as i64],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?,
                    ))
                },
            )?;
            for row in rows {
                let (id, from_emp, pkg_json, acc_note) = row?;
                let pkg = serde_json::from_str::<HandoverPackage>(&pkg_json).ok();
                let mut parts: Vec<String> = Vec::new();
                if let Some(pkg) = pkg {
                    if let Some(reason) = pkg
                        .failure_reason
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                    {
                        parts.push(format!("failure: {}", reason.trim()));
                    }
                    let pending: Vec<String> = pkg
                        .pending_items
                        .into_iter()
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .take(MAX_HANDOVER_PENDING)
                        .collect();
                    if !pending.is_empty() {
                        parts.push(format!("pending: {}", pending.join("; ")));
                    }
                }
                if let Some(note) = acc_note.as_deref().filter(|s| !s.trim().is_empty()) {
                    parts.push(format!("note: {}", note.trim()));
                }
                if parts.is_empty() {
                    continue;
                }
                let raw = format!("from {from_emp}: {}", parts.join(" | "));
                match sanitize_candidate(&raw, ITEM_LINE_MAX_CHARS) {
                    Ok(Some(summary)) => candidates.push(ReinjectedItem {
                        source_kind: "handover".to_string(),
                        source_id: id,
                        summary,
                    }),
                    Ok(None) => {}
                    Err(()) => dropped_secret_count += 1,
                }
            }
        }

        // 2. Prior rejections & human interventions on the same project (deduplicated).
        {
            let mut stmt = self.conn().prepare(
                "SELECT id, kind, issue_key, reason
                 FROM interventions
                 WHERE project_id = ?1 AND kind IN ('rejection', 'human_intervention')
                 ORDER BY created_at DESC, id DESC
                 LIMIT 30",
            )?;
            let rows = stmt.query_map([project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?;
            let mut seen_keys: HashSet<(String, String)> = HashSet::new();
            let mut kept = 0usize;
            for row in rows {
                if kept >= MAX_INTERVENTIONS {
                    break;
                }
                let (id, kind, issue_key, reason) = row?;
                let raw = format!("[{issue_key}] {reason}");
                match sanitize_candidate(&raw, ITEM_LINE_MAX_CHARS) {
                    Ok(Some(summary)) => {
                        let dedup = (issue_key.to_ascii_lowercase(), summary.to_ascii_lowercase());
                        if seen_keys.insert(dedup) {
                            candidates.push(ReinjectedItem {
                                source_kind: kind,
                                source_id: id,
                                summary,
                            });
                            kept += 1;
                        }
                    }
                    Ok(None) => {}
                    Err(()) => dropped_secret_count += 1,
                }
            }
        }

        // 3. Verified blocking findings from prior failed/needs_human independent reviews.
        {
            let mut stmt = self.conn().prepare(
                "SELECT id, findings_json
                 FROM run_independent_reviews
                 WHERE project_id = ?1 AND status IN ('fail', 'needs_human')
                 ORDER BY rowid DESC
                 LIMIT 10",
            )?;
            let rows = stmt.query_map([project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut seen_findings: HashSet<String> = HashSet::new();
            let mut kept = 0usize;
            for row in rows {
                if kept >= MAX_REVIEW_FINDINGS {
                    break;
                }
                let (rev_id, findings_json) = row?;
                let findings: Vec<ReviewFinding> =
                    serde_json::from_str(&findings_json).unwrap_or_default();
                for f in findings {
                    if kept >= MAX_REVIEW_FINDINGS {
                        break;
                    }
                    if f.severity != "blocking" || !f.quote_verified {
                        continue;
                    }
                    let raw = if f.path.trim().is_empty() {
                        f.problem_ko.clone()
                    } else {
                        format!("{}: {}", f.path.trim(), f.problem_ko)
                    };
                    match sanitize_candidate(&raw, ITEM_LINE_MAX_CHARS) {
                        Ok(Some(summary)) => {
                            if seen_findings.insert(summary.to_ascii_lowercase()) {
                                candidates.push(ReinjectedItem {
                                    source_kind: "review_blocking".to_string(),
                                    source_id: rev_id.clone(),
                                    summary,
                                });
                                kept += 1;
                            }
                        }
                        Ok(None) => {}
                        Err(()) => dropped_secret_count += 1,
                    }
                }
            }
        }

        // 4. Recent reverted merges with an explicit reason on the same project.
        {
            let mut stmt = self.conn().prepare(
                "SELECT id, reason
                 FROM merge_reverts
                 WHERE project_id = ?1 AND reason IS NOT NULL AND trim(reason) <> ''
                 ORDER BY created_at DESC, id DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![project_id, MAX_REVERTS as i64], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (id, reason) = row?;
                match sanitize_candidate(&reason, ITEM_LINE_MAX_CHARS) {
                    Ok(Some(summary)) => candidates.push(ReinjectedItem {
                        source_kind: "merge_revert".to_string(),
                        source_id: id,
                        summary,
                    }),
                    Ok(None) => {}
                    Err(()) => dropped_secret_count += 1,
                }
            }
        }

        // 5. Verified, non-expired project memories and global memories (never working_note).
        for (scope_kind, scope_val, proj_filter, limit) in [
            (
                "project_memory",
                "project",
                Some(project_id),
                MAX_PROJECT_MEMORIES,
            ),
            ("global_memory", "global", None, MAX_GLOBAL_MEMORIES),
        ] {
            let mut stmt = self.conn().prepare(
                "SELECT memory_id, content, expires_at
                 FROM memory_items
                 WHERE scope = ?1
                   AND ((?2 IS NULL AND project_id IS NULL) OR project_id = ?2)
                   AND kind <> 'working_note'
                   AND verification_status IN ('confirmed', 'checked')
                 ORDER BY created_at DESC, memory_id DESC
                 LIMIT 25",
            )?;
            let rows = stmt.query_map(params![scope_val, proj_filter], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })?;
            let mut kept = 0usize;
            for row in rows {
                if kept >= limit {
                    break;
                }
                let (mem_id, content, expires_at) = row?;
                if is_expired(expires_at.as_deref(), now_us) {
                    continue;
                }
                match sanitize_candidate(&content, ITEM_LINE_MAX_CHARS) {
                    Ok(Some(summary)) => {
                        candidates.push(ReinjectedItem {
                            source_kind: scope_kind.to_string(),
                            source_id: mem_id,
                            summary,
                        });
                        kept += 1;
                    }
                    Ok(None) => {}
                    Err(()) => dropped_secret_count += 1,
                }
            }
        }

        // Render in priority order within `REINJECT_MAX_CHARS`, grouping consecutive headings.
        let mut kept_items: Vec<ReinjectedItem> = Vec::new();
        let mut counts_by_kind: BTreeMap<String, usize> = BTreeMap::new();
        let mut rendered = String::new();
        let mut current_heading: Option<&str> = None;
        let mut truncated = false;

        for item in candidates {
            let heading = section_heading(&item.source_kind);
            let mut chunk = String::new();
            if current_heading != Some(heading) {
                if !rendered.is_empty() {
                    chunk.push('\n');
                }
                chunk.push_str(heading);
                chunk.push('\n');
            }
            chunk.push_str("- ");
            chunk.push_str(&item.summary);
            chunk.push('\n');

            let candidate_len = rendered.chars().count() + chunk.chars().count();
            if candidate_len > REINJECT_MAX_CHARS {
                truncated = true;
                break;
            }
            rendered.push_str(&chunk);
            current_heading = Some(heading);
            *counts_by_kind.entry(item.source_kind.clone()).or_insert(0) += 1;
            kept_items.push(item);
        }

        let rendered_text = rendered.trim_end().to_string();
        let rendered_chars = rendered_text.chars().count();
        let sha256 = if rendered_text.is_empty() {
            String::new()
        } else {
            hash_text(&rendered_text)
        };

        Ok(WorkerReinjectionPacket {
            project_id: project_id.to_string(),
            task_id: task_id.map(str::to_string),
            items: kept_items,
            counts_by_kind,
            rendered_text,
            rendered_chars,
            sha256,
            truncated,
            dropped_secret_count,
        })
    }

    /// Records that a reinjection packet was supplied to a Worker Run. Stores only IDs, counts,
    /// hash and size — never duplicates raw memory bodies in the event log (D-019, D-038).
    pub fn record_worker_context_reinjected(
        &mut self,
        task_id: &str,
        run_id: &str,
        packet: &WorkerReinjectionPacket,
    ) -> CoreResult<()> {
        if packet.is_empty() {
            return Ok(());
        }
        let item_refs: Vec<serde_json::Value> = packet
            .items
            .iter()
            .map(|item| {
                json!({
                    "kind": item.source_kind,
                    "id": item.source_id
                })
            })
            .collect();
        let tx = self.immediate_transaction()?;
        append_event(
            &tx,
            "run",
            run_id,
            Some(task_id),
            Some(run_id),
            "worker_context_reinjected",
            "v2-core",
            json!({
                "project_id": packet.project_id,
                "item_count": packet.items.len(),
                "counts_by_kind": packet.counts_by_kind,
                "items": item_refs,
                "rendered_chars": packet.rendered_chars,
                "sha256": packet.sha256,
                "truncated": packet.truncated,
                "dropped_secret_count": packet.dropped_secret_count
            }),
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        ArtifactInput, EmployeeInput, FixtureMode, InterventionInput, ProjectInput, ReviewInput,
        RunInput, TaskInput,
    };
    use crate::isolation::{HandoverCreateInput, ProjectAssignmentInput};
    use crate::memory::{ExplicitMemoryInput, MemoryReviseInput};
    use crate::review::{IndependentReviewInput, ReviewFinding, REVIEW_FAIL};

    fn seed_two_projects(ledger: &mut Ledger) -> (String, String, String) {
        for (pid, name) in [("p-main", "Main Shop"), ("p-other", "Other Shop")] {
            ledger
                .init_project(ProjectInput {
                    project_id: Some(pid.into()),
                    name: name.into(),
                    repository_root: ".".into(),
                    base_branch: "main".into(),
                    development_branch: "dev".into(),
                    summary: String::new(),
                    objective: "obj".into(),
                    scope: vec![],
                    prohibited_scope: vec![],
                    constraints: vec![],
                    acceptance: vec!["ok".into()],
                })
                .unwrap();
        }
        for (eid, name) in [("jean", "Jean"), ("mikasa", "Mikasa")] {
            ledger
                .seed_employee(EmployeeInput {
                    employee_id: eid.into(),
                    display_name: name.into(),
                    default_provider: "claude-cli".into(),
                    default_model_id: "claude-sonnet-4-6".into(),
                    default_reasoning_effort: "medium".into(),
                    capabilities: vec![],
                    availability: "available".into(),
                })
                .unwrap();
        }
        let task = ledger
            .create_task(TaskInput {
                project_id: "p-main".into(),
                goal_version_id: None,
                origin: "pwa".into(),
                request_hash: None,
                title: "할인 오류 수정".into(),
                description: String::new(),
                policy_state: "auto_allowed".into(),
            })
            .unwrap();
        ledger.run_council(&task.id, FixtureMode::Agree).unwrap();
        ledger
            .create_project_assignment(ProjectAssignmentInput {
                project_id: "p-main".into(),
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
        ("p-main".into(), task.id, run.id)
    }

    #[test]
    fn empty_project_produces_empty_packet() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (pid, tid, _rid) = seed_two_projects(&mut ledger);
        let pkt = ledger
            .build_worker_reinjection_packet(&pid, Some(&tid), None)
            .unwrap();
        assert!(pkt.is_empty());
        assert!(pkt.items.is_empty());
        assert!(pkt.rendered_text.is_empty());
        assert_eq!(pkt.rendered_chars, 0);
        assert!(!pkt.truncated);
    }

    #[test]
    fn collects_handover_rejections_review_findings_reverts_and_verified_memories_in_order() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (pid, tid, rid) = seed_two_projects(&mut ledger);

        // 1. Handover (note: next_command must NOT be injected because Workers cannot run shell).
        ledger
            .create_handover(HandoverCreateInput {
                from_run_id: rid.clone(),
                to_employee_id: "mikasa".into(),
                pending_items: vec!["음수 수량 경계 테스트 추가".into()],
                failure_reason: Some("100개 경계 조건 누락".into()),
                next_command: "pytest --secret-shell-cmd".into(),
            })
            .unwrap();

        // 2. Rejections (one for p-main, one duplicate, one for p-other that must not leak).
        ledger
            .record_intervention(InterventionInput {
                project_id: pid.clone(),
                task_id: Some(tid.clone()),
                run_id: Some(rid.clone()),
                kind: "rejection".into(),
                issue_key: "pricing.boundary".into(),
                reason: "할인 기준은 초과가 아니라 이상(>=)이어야 함".into(),
                actor: "elvin".into(),
            })
            .unwrap();
        ledger
            .record_intervention(InterventionInput {
                project_id: pid.clone(),
                task_id: Some(tid.clone()),
                run_id: Some(rid.clone()),
                kind: "rejection".into(),
                issue_key: "pricing.boundary".into(),
                reason: "할인 기준은 초과가 아니라 이상(>=)이어야 함".into(),
                actor: "elvin".into(),
            })
            .unwrap();
        ledger
            .record_intervention(InterventionInput {
                project_id: "p-other".into(),
                task_id: None,
                run_id: None,
                kind: "rejection".into(),
                issue_key: "other.issue".into(),
                reason: "OTHER_PROJECT_SHOULD_NOT_LEAK".into(),
                actor: "elvin".into(),
            })
            .unwrap();

        // 3. Independent review blocking verified finding vs unverified finding.
        ledger
            .record_independent_review(IndependentReviewInput {
                run_id: rid.clone(),
                project_id: pid.clone(),
                task_id: tid.clone(),
                status: REVIEW_FAIL.into(),
                reviewer: "elvin".into(),
                reviewer_provider: "gemini-cli".into(),
                reviewer_model: "gemini-4-neon".into(),
                summary_ko: "경계 조건 오류".into(),
                findings: vec![
                    ReviewFinding {
                        severity: "blocking".into(),
                        path: "shop/pricing.py".into(),
                        quote: "qty > 10".into(),
                        problem_ko: "10개 이상 조건을 > 로 잘못 작성함".into(),
                        quote_verified: true,
                    },
                    ReviewFinding {
                        severity: "blocking".into(),
                        path: "shop/pricing.py".into(),
                        quote: "fake".into(),
                        problem_ko: "UNVERIFIED_QUOTE_MUST_NOT_INJECT".into(),
                        quote_verified: false,
                    },
                ],
                ..IndependentReviewInput::default()
            })
            .unwrap();

        // 4. Merge revert reason on same project.
        let art = ledger
            .create_artifact(ArtifactInput {
                run_id: rid.clone(),
                fixture_payload: json!({"preserved_commit": "abcdef1234567"}),
                test_command: "pytest".into(),
                test_exit_code: 0,
                test_output: "ok".into(),
            })
            .unwrap();
        ledger
            .create_review(ReviewInput {
                run_id: rid.clone(),
                artifact_id: art.id,
                verdict: "pass".into(),
                reviewer: "gate-c-verifier".into(),
                checked_artifact_hash: None,
            })
            .unwrap();
        let mq = ledger.enqueue_for_merge(&rid).unwrap();
        ledger.approve_merge_queue_item(&mq.id, "ceo").unwrap();
        ledger
            .record_human_merge(&mq.id, "1111111aaaaaaa", "ceo")
            .unwrap();
        ledger
            .record_merge_revert(
                &mq.id,
                "1111111aaaaaaa",
                "2222222bbbbbbb",
                "ceo",
                Some("소수점 반올림 회귀로 되돌림"),
                "checkout",
            )
            .unwrap();

        // 5. Verified project + global memories (and excluded stale/working_note/expired/other).
        let proj_mem = ledger
            .remember_explicit(ExplicitMemoryInput {
                source_message: "기억해".into(),
                content: "가격 계산은 원 단위 정수로 유지한다".into(),
                scope: "project".into(),
                project_id: Some(pid.clone()),
                actor: "ceo".into(),
                expires_at: None,
            })
            .unwrap()
            .item
            .unwrap();
        // Revise once -> old one becomes `stale` and must be excluded; new one stays!
        ledger
            .revise_memory(MemoryReviseInput {
                supersedes_memory_id: proj_mem.memory_id,
                new_content: "가격 계산은 원 단위 정수(Decimal 반올림)로 유지한다".into(),
                actor: "ceo".into(),
                verification_status: "confirmed".into(),
            })
            .unwrap();
        ledger
            .remember_explicit(ExplicitMemoryInput {
                source_message: "기억해".into(),
                content: "전역 규칙: 새 외부 라이브러리는 넣지 않는다".into(),
                scope: "global".into(),
                project_id: None,
                actor: "ceo".into(),
                expires_at: None,
            })
            .unwrap();
        // Expired memory (past date) -> must be excluded.
        ledger
            .remember_explicit(ExplicitMemoryInput {
                source_message: "기억해".into(),
                content: "EXPIRED_MEMORY_SHOULD_NOT_INJECT".into(),
                scope: "project".into(),
                project_id: Some(pid.clone()),
                actor: "ceo".into(),
                expires_at: Some("2020-01-01T00:00:00Z".into()),
            })
            .unwrap();
        // Other project memory -> must be excluded.
        ledger
            .remember_explicit(ExplicitMemoryInput {
                source_message: "기억해".into(),
                content: "OTHER_PROJECT_MEMORY_MUST_NOT_LEAK".into(),
                scope: "project".into(),
                project_id: Some("p-other".into()),
                actor: "ceo".into(),
                expires_at: None,
            })
            .unwrap();
        // Directly insert a working_note and a contradicted memory to verify filtering.
        ledger
            .conn()
            .execute(
                "INSERT INTO memory_items (memory_id, kind, content, scope, project_id, source_event_ids_json, source_hashes_json, confidence, verification_status, provenance, verified_by, supersedes_memory_id, created_at, updated_at, expires_at) VALUES ('wn-1', 'working_note', 'WORKING_NOTE_NO_INJECT', 'project', ?1, '[]', '[]', 'low', 'confirmed', 'test', 'dev', NULL, '9999999999999999', '9999999999999999', NULL)",
                [&pid],
            )
            .unwrap();
        ledger
            .conn()
            .execute(
                "INSERT INTO memory_items (memory_id, kind, content, scope, project_id, source_event_ids_json, source_hashes_json, confidence, verification_status, provenance, verified_by, supersedes_memory_id, created_at, updated_at, expires_at) VALUES ('ct-1', 'project_memory', 'CONTRADICTED_NO_INJECT', 'project', ?1, '[]', '[]', 'low', 'contradicted', 'test', 'dev', NULL, '9999999999999999', '9999999999999999', NULL)",
                [&pid],
            )
            .unwrap();

        let pkt = ledger
            .build_worker_reinjection_packet(&pid, Some(&tid), Some(&rid))
            .unwrap();
        assert!(!pkt.is_empty());
        assert!(pkt.rendered_chars <= REINJECT_MAX_CHARS);
        // Priority order: handover comes before project_memory and global_memory.
        let kinds: Vec<&str> = pkt.items.iter().map(|i| i.source_kind.as_str()).collect();
        let pos = |k: &str| kinds.iter().position(|x| *x == k).expect(k);
        assert!(pos("handover") < pos("rejection"));
        assert!(pos("rejection") < pos("review_blocking"));
        assert!(pos("review_blocking") < pos("merge_revert"));
        assert!(pos("merge_revert") < pos("project_memory"));
        assert!(pos("project_memory") < pos("global_memory"));

        // Duplicate rejection was deduplicated to 1.
        assert_eq!(pkt.counts_by_kind.get("rejection").copied(), Some(1));

        // Included expected facts:
        assert!(pkt.rendered_text.contains("음수 수량 경계 테스트 추가"));
        assert!(pkt.rendered_text.contains("100개 경계 조건 누락"));
        assert!(pkt.rendered_text.contains("할인 기준은 초과가 아니라 이상"));
        assert!(pkt
            .rendered_text
            .contains("10개 이상 조건을 > 로 잘못 작성함"));
        assert!(pkt.rendered_text.contains("소수점 반올림 회귀로 되돌림"));
        assert!(pkt.rendered_text.contains("Decimal 반올림"));
        assert!(pkt
            .rendered_text
            .contains("새 외부 라이브러리는 넣지 않는다"));

        // Excluded unsafe / noisy / other-project items:
        assert!(!pkt.rendered_text.contains("pytest --secret-shell-cmd"));
        assert!(!pkt.rendered_text.contains("OTHER_PROJECT_SHOULD_NOT_LEAK"));
        assert!(!pkt
            .rendered_text
            .contains("UNVERIFIED_QUOTE_MUST_NOT_INJECT"));
        assert!(!pkt
            .rendered_text
            .contains("EXPIRED_MEMORY_SHOULD_NOT_INJECT"));
        assert!(!pkt
            .rendered_text
            .contains("OTHER_PROJECT_MEMORY_MUST_NOT_LEAK"));
        assert!(!pkt.rendered_text.contains("WORKING_NOTE_NO_INJECT"));
        assert!(!pkt.rendered_text.contains("CONTRADICTED_NO_INJECT"));
        // Stale superseded body must not appear alongside the revised body.
        assert!(!pkt.rendered_text.contains("원 단위 정수로 유지한다"));
    }

    #[test]
    fn drops_secret_bearing_items_and_enforces_2400_char_cap() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (pid, tid, rid) = seed_two_projects(&mut ledger);
        // Inject a secret directly in DB to simulate legacy/tampered row: must be dropped!
        ledger
            .conn()
            .execute(
                "INSERT INTO memory_items (memory_id, kind, content, scope, project_id, source_event_ids_json, source_hashes_json, confidence, verification_status, provenance, verified_by, supersedes_memory_id, created_at, updated_at, expires_at) VALUES ('sec-1', 'project_memory', 'use Authorization: Bearer sk-live-9999999999', 'project', ?1, '[]', '[]', 'high', 'confirmed', 'test', 'ceo', NULL, '9999999999999999', '9999999999999999', NULL)",
                [&pid],
            )
            .unwrap();
        // Add many long items to force truncation under REINJECT_MAX_CHARS.
        for i in 0..8 {
            ledger
                .remember_explicit(ExplicitMemoryInput {
                    source_message: "기억해".into(),
                    content: format!("메모{i} {}", "가".repeat(250)),
                    scope: if i < 5 { "project" } else { "global" }.into(),
                    project_id: if i < 5 { Some(pid.clone()) } else { None },
                    actor: "ceo".into(),
                    expires_at: None,
                })
                .unwrap();
        }
        for i in 0..5 {
            ledger
                .record_intervention(InterventionInput {
                    project_id: pid.clone(),
                    task_id: Some(tid.clone()),
                    run_id: Some(rid.clone()),
                    kind: "rejection".into(),
                    issue_key: format!("key.{i}"),
                    reason: format!("반려{i} {}", "나".repeat(250)),
                    actor: "elvin".into(),
                })
                .unwrap();
        }

        let pkt = ledger
            .build_worker_reinjection_packet(&pid, Some(&tid), Some(&rid))
            .unwrap();
        assert_eq!(pkt.dropped_secret_count, 1);
        assert!(!pkt.rendered_text.contains("sk-live-9999999999"));
        assert!(pkt.rendered_chars <= REINJECT_MAX_CHARS);
        assert_eq!(pkt.rendered_text.chars().count(), pkt.rendered_chars);
        assert!(pkt.truncated);

        // Audit event records metadata and hash, never raw item text.
        ledger
            .record_worker_context_reinjected(&tid, &rid, &pkt)
            .unwrap();
        let events = ledger.list_events(Some(&rid), 20).unwrap();
        let ev = events
            .iter()
            .find(|e| e.event_type == "worker_context_reinjected")
            .expect("audit event");
        assert!(ev.payload_json.contains(&pkt.sha256));
        assert!(!ev.payload_json.contains("메모0"));
        assert!(!ev.payload_json.contains("반려0"));
    }

    #[test]
    fn switch_defaults_on_and_turns_off_by_word() {
        assert!(switch_is_on("1"));
        assert!(switch_is_on("true"));
        assert!(!switch_is_on("0"));
        assert!(!switch_is_on("false"));
        assert!(!switch_is_on("OFF"));
        assert!(!switch_is_on("no"));
    }
}
