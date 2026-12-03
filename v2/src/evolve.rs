//! Light self-improvement: analyze recurring ledger mistakes and propose rules for human approval (D-040).
//!
//! Safety boundaries:
//! - Deterministic, ledger-grounded analysis only — never auto-installs external tools, never runs
//!   daily web scraping, and never silently mutates code or Worker guides.
//! - Filters out known issue keys already enforced by V2 core machine checks (D-027) so resolved
//!   issues are not re-proposed.
//! - Drops secret-bearing snippets (`detect_sensitive_secret`) and masks remaining text via
//!   `redact_secrets_in_text`.
//! - Decisions (`approved` / `rejected`) and explicit guide applications (`apply`) require a human
//!   actor (`Ledger::is_person_actor`, identical to D-031/D-037). `approved` alone changes nothing.
//! - Both `rule_proposals` and `rule_proposal_decisions` are strictly append-only.

use crate::core::{append_event, now_micros, Ledger};
use crate::errors::{CoreError, CoreResult};
use crate::memory::detect_sensitive_secret;
use crate::providers::redact_secrets_in_text;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use uuid::Uuid;

pub const DEFAULT_MIN_RECURRENCE: usize = 2;
const MAX_RULE_REASON_CHARS: usize = 160;

/// Issue keys already enforced by deterministic V2 core machine checks (D-027 step 3 & follow-up).
const ALREADY_MITIGATED_KEYS: &[(&str, &str)] = &[
    (
        "worker.instruction_files_leak",
        "D-027 1단계 코어 지시 파일 숨김/복원으로 차단됨",
    ),
    (
        "worker.shell_command_refused",
        "D-027 3단계 agy denied_actions 기계 감지 및 지시문 금지로 처리됨",
    ),
    (
        "ledger.base_branch_missing",
        "D-027 3단계 후속 resolve_base_commit 사전 거부로 차단됨",
    ),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleProposalCandidate {
    pub project_id: Option<String>,
    pub proposal_kind: String,
    pub evidence_key: String,
    pub evidence_count: usize,
    pub evidence_ids: Vec<String>,
    pub title_ko: String,
    pub proposed_rule_text: String,
    pub rationale_ko: String,
    pub already_mitigated: bool,
    pub mitigation_note_ko: Option<String>,
    pub already_proposed_status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EvolveAnalysisReport {
    pub project_id: Option<String>,
    pub min_count: usize,
    pub actionable_candidates: Vec<RuleProposalCandidate>,
    pub mitigated_or_existing: Vec<RuleProposalCandidate>,
    pub summary_ko: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleProposalDecisionRecord {
    pub id: String,
    pub proposal_id: String,
    pub decision: String,
    pub actor: String,
    pub note: Option<String>,
    pub applied_guide_sha256: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleProposalRecord {
    pub id: String,
    pub project_id: Option<String>,
    pub proposal_kind: String,
    pub evidence_key: String,
    pub evidence_count: usize,
    pub evidence_ids: Vec<String>,
    pub title_ko: String,
    pub proposed_rule_text: String,
    pub rationale_ko: String,
    pub status: String,
    pub latest_decision: Option<RuleProposalDecisionRecord>,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleProposalCreationReport {
    pub created: Vec<RuleProposalRecord>,
    pub skipped_count: usize,
    pub summary_ko: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleProposalApplyReport {
    pub proposal: RuleProposalRecord,
    pub decision: RuleProposalDecisionRecord,
    pub target_kind: String,
    pub applied_guide_sha256: String,
    pub note_ko: String,
}

struct InterventionBucket {
    ids: Vec<String>,
    projects: BTreeSet<String>,
    kinds: HashMap<String, usize>,
    clean_reasons: Vec<String>,
}

struct WeakeningBucket {
    ids: Vec<String>,
    projects: BTreeSet<String>,
    paths: BTreeSet<String>,
}

struct RevertBucket {
    ids: Vec<String>,
    reasons: Vec<String>,
}

impl Ledger {
    /// Analyzes recurring ledger mistakes without mutating any state (read-only preview, D-040).
    pub fn analyze_rule_proposals(
        &self,
        project_id: Option<&str>,
        min_count: Option<usize>,
    ) -> CoreResult<EvolveAnalysisReport> {
        let project_filter = project_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(pid) = project_filter.as_deref() {
            if self.get_project(pid)?.is_none() {
                return Err(CoreError::NotFound(format!("project {pid}")));
            }
        }
        let threshold = min_count.unwrap_or(DEFAULT_MIN_RECURRENCE).max(1);

        let existing = self.list_rule_proposals(None, None)?;
        let mut raw_candidates = Vec::new();

        // 1. Recurring interventions (`rejection`, `human_intervention`, `defect`)
        let iv_buckets = self.collect_intervention_buckets(project_filter.as_deref())?;
        for (issue_key, bucket) in iv_buckets {
            if bucket.ids.len() < threshold {
                continue;
            }
            let count = bucket.ids.len();
            let mitigated = ALREADY_MITIGATED_KEYS
                .iter()
                .find(|(k, _)| *k == issue_key.as_str())
                .map(|(_, note)| (*note).to_string());

            let defect_count = bucket.kinds.get("defect").copied().unwrap_or(0);
            let is_structural_key = issue_key.starts_with("worker.")
                || issue_key.starts_with("ledger.")
                || issue_key.starts_with("council.")
                || issue_key.starts_with("codex.");
            let (proposal_kind, target_project) = if defect_count * 2 >= count || is_structural_key
            {
                let pid = if bucket.projects.len() == 1 {
                    bucket.projects.iter().next().cloned()
                } else {
                    None
                };
                ("machine_check_proposal".to_string(), pid)
            } else if bucket.projects.len() == 1 {
                (
                    "project_guide_rule".to_string(),
                    bucket.projects.iter().next().cloned(),
                )
            } else {
                ("common_guide_rule".to_string(), None)
            };

            let sample_reason = bucket
                .clean_reasons
                .last()
                .cloned()
                .unwrap_or_else(|| format!("반복 이슈 `{issue_key}`"));

            let title_ko = match proposal_kind.as_str() {
                "machine_check_proposal" => {
                    format!("기계 검사 후보: `{issue_key}` ({count}회 반복)")
                }
                "project_guide_rule" => {
                    format!("프로젝트 지침 규칙 제안: `{issue_key}` ({count}회 반복)")
                }
                _ => format!("공통 지침 규칙 제안: `{issue_key}` ({count}회 반복)"),
            };
            let proposed_rule_text = match proposal_kind.as_str() {
                "machine_check_proposal" => {
                    format!(
                        "[기계 검사 후보] `{issue_key}` 재발 방지를 위한 코어 자동 차단·검증 규칙 검토 (근거: {sample_reason})"
                    )
                }
                _ => format!("- `{issue_key}` 재발 방지: {sample_reason}"),
            };
            let rationale_ko = format!(
                "장부에 `{issue_key}`가 {}회 누적됨(프로젝트 {}곳). 최근 근거: {}",
                count,
                bucket.projects.len(),
                sample_reason
            );

            let already_proposed_status = find_existing_proposal_status(
                &existing,
                target_project.as_deref(),
                &issue_key,
                count,
            );

            raw_candidates.push(RuleProposalCandidate {
                project_id: target_project,
                proposal_kind,
                evidence_key: issue_key,
                evidence_count: count,
                evidence_ids: bucket.ids,
                title_ko,
                proposed_rule_text,
                rationale_ko,
                already_mitigated: mitigated.is_some(),
                mitigation_note_ko: mitigated,
                already_proposed_status,
            });
        }

        // 2. Recurring test/check weakenings (`run_check_weakenings`)
        let weak_buckets = self.collect_weakening_buckets(project_filter.as_deref())?;
        for (weak_kind, bucket) in weak_buckets {
            if bucket.ids.len() < threshold {
                continue;
            }
            let count = bucket.ids.len();
            let evidence_key = format!("weakening.{weak_kind}");
            let (proposal_kind, target_project) = if bucket.projects.len() == 1 {
                (
                    "project_guide_rule".to_string(),
                    bucket.projects.iter().next().cloned(),
                )
            } else {
                ("common_guide_rule".to_string(), None)
            };
            let sample_paths: Vec<String> = bucket.paths.into_iter().take(3).collect();
            let path_hint = if sample_paths.is_empty() {
                String::new()
            } else {
                format!(" (예: {})", sample_paths.join(", "))
            };
            let title_ko = format!("테스트·검사 약화 방지 제안: `{weak_kind}` ({count}회 반복)");
            let proposed_rule_text = format!(
                "- 테스트·검사 약화(`{weak_kind}`) 금지: 통과를 위해 기존 검사·단언을 약하게 바꾸지 않는다{path_hint}."
            );
            let rationale_ko = format!(
                "코어 약화 감지에 `{weak_kind}`가 {count}회 반복 적발됨(프로젝트 {}곳).",
                bucket.projects.len()
            );
            let already_proposed_status = find_existing_proposal_status(
                &existing,
                target_project.as_deref(),
                &evidence_key,
                count,
            );
            raw_candidates.push(RuleProposalCandidate {
                project_id: target_project,
                proposal_kind,
                evidence_key,
                evidence_count: count,
                evidence_ids: bucket.ids,
                title_ko,
                proposed_rule_text,
                rationale_ko,
                already_mitigated: false,
                mitigation_note_ko: None,
                already_proposed_status,
            });
        }

        // 3. Recurring merge reverts per project (`merge_reverts` with non-empty reason)
        let revert_buckets = self.collect_revert_buckets(project_filter.as_deref())?;
        for (pid, bucket) in revert_buckets {
            if bucket.ids.len() < threshold {
                continue;
            }
            let count = bucket.ids.len();
            let evidence_key = format!("merge_revert.{pid}");
            let latest_reason = bucket
                .reasons
                .last()
                .cloned()
                .unwrap_or_else(|| "합병 후 회귀 발생".to_string());
            let title_ko = format!("합병 되돌림 재발 방지 제안: `{pid}` ({count}회)");
            let proposed_rule_text = format!(
                "- 합병 전 회귀 점검 필수: 최근 되돌림 사유({latest_reason}) 재발 여부를 확인한다."
            );
            let rationale_ko = format!(
                "프로젝트 `{pid}`에서 합병 후 되돌림(git revert)이 {count}회 누적됨. 최근 사유: {latest_reason}"
            );
            let already_proposed_status =
                find_existing_proposal_status(&existing, Some(&pid), &evidence_key, count);
            raw_candidates.push(RuleProposalCandidate {
                project_id: Some(pid),
                proposal_kind: "project_guide_rule".to_string(),
                evidence_key,
                evidence_count: count,
                evidence_ids: bucket.ids,
                title_ko,
                proposed_rule_text,
                rationale_ko,
                already_mitigated: false,
                mitigation_note_ko: None,
                already_proposed_status,
            });
        }

        raw_candidates.sort_by(|a, b| {
            b.evidence_count
                .cmp(&a.evidence_count)
                .then_with(|| a.evidence_key.cmp(&b.evidence_key))
        });

        let mut actionable_candidates = Vec::new();
        let mut mitigated_or_existing = Vec::new();
        for c in raw_candidates {
            if c.already_mitigated || c.already_proposed_status.is_some() {
                mitigated_or_existing.push(c);
            } else {
                actionable_candidates.push(c);
            }
        }

        let summary_ko = if actionable_candidates.is_empty() {
            format!(
                "반복 기준({}회 이상) 신규 규칙 제안 후보 0건 (이미 처리됨·기제안 {}건)",
                threshold,
                mitigated_or_existing.len()
            )
        } else {
            let names: Vec<String> = actionable_candidates
                .iter()
                .take(3)
                .map(|c| format!("`{}`({}회)", c.evidence_key, c.evidence_count))
                .collect();
            format!(
                "반복 기준({}회 이상) 신규 규칙 제안 후보 {}건: {} (이미 처리됨·기제안 {}건)",
                threshold,
                actionable_candidates.len(),
                names.join(", "),
                mitigated_or_existing.len()
            )
        };

        Ok(EvolveAnalysisReport {
            project_id: project_filter,
            min_count: threshold,
            actionable_candidates,
            mitigated_or_existing,
            summary_ko,
        })
    }

    /// Runs analysis and persists every actionable new candidate into `rule_proposals` (never modifies guides).
    pub fn create_rule_proposals_from_analysis(
        &mut self,
        project_id: Option<&str>,
        min_count: Option<usize>,
        actor: &str,
    ) -> CoreResult<RuleProposalCreationReport> {
        let clean_actor = actor.trim();
        if clean_actor.is_empty() {
            return Err(CoreError::InvalidState(
                "actor must not be empty".to_string(),
            ));
        }
        let analysis = self.analyze_rule_proposals(project_id, min_count)?;
        let mut created = Vec::new();
        let skipped_count = analysis.mitigated_or_existing.len();

        for cand in analysis.actionable_candidates {
            let id = Uuid::new_v4().to_string();
            let created_at = now_micros().to_string();
            let evidence_ids_json = serde_json::to_string(&cand.evidence_ids)?;
            let tx = self.immediate_transaction()?;
            tx.execute(
                "INSERT INTO rule_proposals (
                    id, project_id, proposal_kind, evidence_key, evidence_count,
                    evidence_ids_json, title_ko, proposed_rule_text, rationale_ko,
                    created_by, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    id,
                    cand.project_id,
                    cand.proposal_kind,
                    cand.evidence_key,
                    i64::try_from(cand.evidence_count).unwrap_or(1),
                    evidence_ids_json,
                    cand.title_ko,
                    cand.proposed_rule_text,
                    cand.rationale_ko,
                    clean_actor,
                    created_at,
                ],
            )?;
            let agg_id = cand.project_id.as_deref().unwrap_or("global");
            append_event(
                &tx,
                "rule_proposal",
                &id,
                None,
                None,
                "rule_proposal_created",
                clean_actor,
                json!({
                    "proposal_id": id,
                    "project_id": cand.project_id,
                    "scope": agg_id,
                    "proposal_kind": cand.proposal_kind,
                    "evidence_key": cand.evidence_key,
                    "evidence_count": cand.evidence_count,
                }),
            )?;
            tx.commit()?;

            created.push(RuleProposalRecord {
                id,
                project_id: cand.project_id,
                proposal_kind: cand.proposal_kind,
                evidence_key: cand.evidence_key,
                evidence_count: cand.evidence_count,
                evidence_ids: cand.evidence_ids,
                title_ko: cand.title_ko,
                proposed_rule_text: cand.proposed_rule_text,
                rationale_ko: cand.rationale_ko,
                status: "pending".to_string(),
                latest_decision: None,
                created_by: clean_actor.to_string(),
                created_at,
            });
        }

        let summary_ko = format!(
            "새 규칙 제안 {}건 등록 완료 (이미 처리됨·기제안 {}건 건너뜀; 사람 승인 전까지 지침·코드 미변경)",
            created.len(),
            skipped_count
        );

        Ok(RuleProposalCreationReport {
            created,
            skipped_count,
            summary_ko,
        })
    }

    /// Lists recorded rule proposals with their latest human decision status.
    pub fn list_rule_proposals(
        &self,
        project_id: Option<&str>,
        status_filter: Option<&str>,
    ) -> CoreResult<Vec<RuleProposalRecord>> {
        let project_filter = project_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let status_clean = status_filter
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        if let Some(st) = status_clean.as_deref() {
            if !matches!(st, "pending" | "approved" | "rejected" | "applied") {
                return Err(CoreError::InvalidState(format!(
                    "invalid proposal status filter: {st}"
                )));
            }
        }

        let decisions = self.load_latest_proposal_decisions()?;
        let mut rows_out = Vec::new();
        if let Some(pid) = project_filter.as_deref() {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, proposal_kind, evidence_key, evidence_count,
                        evidence_ids_json, title_ko, proposed_rule_text, rationale_ko,
                        created_by, created_at
                 FROM rule_proposals
                 WHERE project_id = ?1
                 ORDER BY created_at DESC, rowid DESC",
            )?;
            let rows = stmt.query_map([pid], parse_proposal_base)?;
            for r in rows {
                rows_out.push(r?);
            }
        } else {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, proposal_kind, evidence_key, evidence_count,
                        evidence_ids_json, title_ko, proposed_rule_text, rationale_ko,
                        created_by, created_at
                 FROM rule_proposals
                 ORDER BY created_at DESC, rowid DESC",
            )?;
            let rows = stmt.query_map([], parse_proposal_base)?;
            for r in rows {
                rows_out.push(r?);
            }
        }

        let mut results = Vec::new();
        for mut rec in rows_out {
            if let Some(dec) = decisions.get(&rec.id).cloned() {
                rec.status = dec.decision.clone();
                rec.latest_decision = Some(dec);
            }
            if let Some(st) = status_clean.as_deref() {
                if rec.status != st {
                    continue;
                }
            }
            results.push(rec);
        }
        Ok(results)
    }

    /// Gets a single rule proposal with its latest status.
    pub fn get_rule_proposal(&self, proposal_id: &str) -> CoreResult<Option<RuleProposalRecord>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, project_id, proposal_kind, evidence_key, evidence_count,
                    evidence_ids_json, title_ko, proposed_rule_text, rationale_ko,
                    created_by, created_at
             FROM rule_proposals
             WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map([proposal_id], parse_proposal_base)?;
        let Some(first) = rows.next() else {
            return Ok(None);
        };
        let mut rec = first?;
        let decisions = self.load_latest_proposal_decisions()?;
        if let Some(dec) = decisions.get(&rec.id).cloned() {
            rec.status = dec.decision.clone();
            rec.latest_decision = Some(dec);
        }
        Ok(Some(rec))
    }

    /// Records a human-only `approved` or `rejected` decision on a proposal (never mutates guides).
    pub fn decide_rule_proposal(
        &mut self,
        proposal_id: &str,
        decision: &str,
        actor: &str,
        note: Option<&str>,
    ) -> CoreResult<RuleProposalRecord> {
        let clean_actor = actor.trim();
        if !self.is_person_actor(clean_actor)? {
            return Err(CoreError::PolicyBlocked(format!(
                "only a person may approve or reject a rule proposal (actor `{clean_actor}` refused)"
            )));
        }
        let clean_decision = decision.trim().to_ascii_lowercase();
        if !matches!(clean_decision.as_str(), "approved" | "rejected") {
            return Err(CoreError::InvalidState(format!(
                "decision must be 'approved' or 'rejected', got '{decision}'"
            )));
        }
        let proposal = self
            .get_rule_proposal(proposal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("rule proposal {proposal_id}")))?;
        if proposal.status == "applied" {
            return Err(CoreError::InvalidState(format!(
                "rule proposal {proposal_id} was already applied"
            )));
        }

        let clean_note = note
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(redact_secrets_in_text);
        let dec_id = Uuid::new_v4().to_string();
        let created_at = now_micros().to_string();

        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO rule_proposal_decisions (
                id, proposal_id, decision, actor, note, applied_guide_sha256, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)",
            params![
                dec_id,
                proposal.id,
                clean_decision,
                clean_actor,
                clean_note,
                created_at
            ],
        )?;
        append_event(
            &tx,
            "rule_proposal",
            &proposal.id,
            None,
            None,
            "rule_proposal_decided",
            clean_actor,
            json!({
                "proposal_id": proposal.id,
                "decision_id": dec_id,
                "decision": clean_decision,
                "note": clean_note,
            }),
        )?;
        tx.commit()?;

        self.get_rule_proposal(&proposal.id)?
            .ok_or_else(|| CoreError::NotFound(format!("rule proposal {}", proposal.id)))
    }

    /// Explicitly applies a human-approved guide rule proposal to `project_worker_guides` or
    /// `worker_common_guide`. Refuses non-human actors, unapproved proposals, and machine-check proposals.
    pub fn apply_rule_proposal(
        &mut self,
        proposal_id: &str,
        actor: &str,
    ) -> CoreResult<RuleProposalApplyReport> {
        let clean_actor = actor.trim();
        if !self.is_person_actor(clean_actor)? {
            return Err(CoreError::PolicyBlocked(format!(
                "only a person may apply a rule proposal (actor `{clean_actor}` refused)"
            )));
        }
        let proposal = self
            .get_rule_proposal(proposal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("rule proposal {proposal_id}")))?;
        if proposal.status == "applied" {
            return Err(CoreError::InvalidState(format!(
                "rule proposal {proposal_id} was already applied"
            )));
        }
        if proposal.status != "approved" {
            return Err(CoreError::PolicyBlocked(format!(
                "rule proposal {proposal_id} must be approved by a person before apply (current status: {})",
                proposal.status
            )));
        }

        let rule_line = proposal.proposed_rule_text.trim();
        if rule_line.is_empty() {
            return Err(CoreError::InvalidState(
                "proposed_rule_text is empty".to_string(),
            ));
        }

        let (target_kind, applied_sha) = match proposal.proposal_kind.as_str() {
            "project_guide_rule" => {
                let pid = proposal.project_id.as_deref().ok_or_else(|| {
                    CoreError::InvalidState(
                        "project_guide_rule proposal is missing project_id".to_string(),
                    )
                })?;
                let existing_text = self
                    .get_project_worker_guide(pid)?
                    .map(|g| g.guide_text)
                    .unwrap_or_default();
                let next_text = append_rule_line(&existing_text, rule_line);
                let saved = self.set_project_worker_guide(pid, &next_text, clean_actor)?;
                (format!("project_worker_guide:{pid}"), saved.guide_sha256)
            }
            "common_guide_rule" => {
                let existing_text = self
                    .get_worker_common_guide()?
                    .map(|g| g.guide_text)
                    .unwrap_or_default();
                let next_text = append_rule_line(&existing_text, rule_line);
                let saved = self.set_worker_common_guide(&next_text, clean_actor)?;
                ("worker_common_guide".to_string(), saved.guide_sha256)
            }
            "machine_check_proposal" => {
                return Err(CoreError::PolicyBlocked(
                    "machine_check_proposal requires a code change and cannot be auto-applied; create a development task instead".to_string(),
                ));
            }
            other => {
                return Err(CoreError::InvalidState(format!(
                    "unknown proposal_kind: {other}"
                )));
            }
        };

        let dec_id = Uuid::new_v4().to_string();
        let created_at = now_micros().to_string();
        let note = Some(format!("applied to {target_kind}"));

        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO rule_proposal_decisions (
                id, proposal_id, decision, actor, note, applied_guide_sha256, created_at
             ) VALUES (?1, ?2, 'applied', ?3, ?4, ?5, ?6)",
            params![
                dec_id,
                proposal.id,
                clean_actor,
                note,
                applied_sha,
                created_at
            ],
        )?;
        append_event(
            &tx,
            "rule_proposal",
            &proposal.id,
            None,
            None,
            "rule_proposal_applied",
            clean_actor,
            json!({
                "proposal_id": proposal.id,
                "decision_id": dec_id,
                "target_kind": target_kind,
                "applied_guide_sha256": applied_sha,
            }),
        )?;
        tx.commit()?;

        let updated = self
            .get_rule_proposal(&proposal.id)?
            .ok_or_else(|| CoreError::NotFound(format!("rule proposal {}", proposal.id)))?;
        let decision = updated
            .latest_decision
            .clone()
            .ok_or_else(|| CoreError::InvalidState("missing applied decision".to_string()))?;

        let note_ko = format!(
            "제안 `{}`을 `{}`에 1줄 추가 반영 완료(SHA-256: {}).",
            updated.evidence_key,
            target_kind,
            &applied_sha[..applied_sha.len().min(12)]
        );

        Ok(RuleProposalApplyReport {
            proposal: updated,
            decision,
            target_kind,
            applied_guide_sha256: applied_sha,
            note_ko,
        })
    }

    fn collect_intervention_buckets(
        &self,
        project_id: Option<&str>,
    ) -> CoreResult<BTreeMap<String, InterventionBucket>> {
        let mut map: BTreeMap<String, InterventionBucket> = BTreeMap::new();
        let mut push_row = |id: String, pid: String, kind: String, key: String, reason: String| {
            let bucket = map.entry(key).or_insert_with(|| InterventionBucket {
                ids: Vec::new(),
                projects: BTreeSet::new(),
                kinds: HashMap::new(),
                clean_reasons: Vec::new(),
            });
            bucket.ids.push(id);
            bucket.projects.insert(pid);
            *bucket.kinds.entry(kind).or_insert(0) += 1;
            if let Some(clean) = sanitize_proposal_snippet(&reason) {
                bucket.clean_reasons.push(clean);
            }
        };

        if let Some(pid) = project_id {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, kind, issue_key, reason
                 FROM interventions
                 WHERE project_id = ?1
                 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map([pid], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?;
            for r in rows {
                let (id, pid, kind, key, reason) = r?;
                push_row(id, pid, kind, key, reason);
            }
        } else {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, kind, issue_key, reason
                 FROM interventions
                 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?;
            for r in rows {
                let (id, pid, kind, key, reason) = r?;
                push_row(id, pid, kind, key, reason);
            }
        }
        Ok(map)
    }

    fn collect_weakening_buckets(
        &self,
        project_id: Option<&str>,
    ) -> CoreResult<BTreeMap<String, WeakeningBucket>> {
        let mut map: BTreeMap<String, WeakeningBucket> = BTreeMap::new();
        let mut push_row = |id: String, pid: String, kind: String, path: String| {
            let bucket = map.entry(kind).or_insert_with(|| WeakeningBucket {
                ids: Vec::new(),
                projects: BTreeSet::new(),
                paths: BTreeSet::new(),
            });
            bucket.ids.push(id);
            bucket.projects.insert(pid);
            if let Some(clean_p) = sanitize_proposal_snippet(&path) {
                bucket.paths.insert(clean_p);
            }
        };

        if let Some(pid) = project_id {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, kind, path
                 FROM run_check_weakenings
                 WHERE project_id = ?1
                 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map([pid], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            for r in rows {
                let (id, pid, kind, path) = r?;
                push_row(id, pid, kind, path);
            }
        } else {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, kind, path
                 FROM run_check_weakenings
                 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            for r in rows {
                let (id, pid, kind, path) = r?;
                push_row(id, pid, kind, path);
            }
        }
        Ok(map)
    }

    fn collect_revert_buckets(
        &self,
        project_id: Option<&str>,
    ) -> CoreResult<BTreeMap<String, RevertBucket>> {
        let mut map: BTreeMap<String, RevertBucket> = BTreeMap::new();
        let mut push_row = |id: String, pid: String, reason: Option<String>| {
            let entry = map.entry(pid).or_insert_with(|| RevertBucket {
                ids: Vec::new(),
                reasons: Vec::new(),
            });
            entry.ids.push(id);
            if let Some(clean) = reason.as_deref().and_then(sanitize_proposal_snippet) {
                entry.reasons.push(clean);
            }
        };

        if let Some(pid) = project_id {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, reason
                 FROM merge_reverts
                 WHERE project_id = ?1
                 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map([pid], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            for r in rows {
                let (id, pid, reason) = r?;
                push_row(id, pid, reason);
            }
        } else {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, reason
                 FROM merge_reverts
                 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            for r in rows {
                let (id, pid, reason) = r?;
                push_row(id, pid, reason);
            }
        }
        Ok(map)
    }

    fn load_latest_proposal_decisions(
        &self,
    ) -> CoreResult<HashMap<String, RuleProposalDecisionRecord>> {
        let mut map = HashMap::new();
        let mut stmt = self.conn().prepare(
            "SELECT id, proposal_id, decision, actor, note, applied_guide_sha256, created_at
             FROM rule_proposal_decisions
             ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(RuleProposalDecisionRecord {
                id: r.get(0)?,
                proposal_id: r.get(1)?,
                decision: r.get(2)?,
                actor: r.get(3)?,
                note: r.get(4)?,
                applied_guide_sha256: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        for r in rows {
            let dec = r?;
            map.insert(dec.proposal_id.clone(), dec);
        }
        Ok(map)
    }
}

fn parse_proposal_base(r: &rusqlite::Row<'_>) -> rusqlite::Result<RuleProposalRecord> {
    let ids_raw: String = r.get(5)?;
    let evidence_ids: Vec<String> = serde_json::from_str(&ids_raw).unwrap_or_default();
    let count_i64: i64 = r.get(4)?;
    Ok(RuleProposalRecord {
        id: r.get(0)?,
        project_id: r.get(1)?,
        proposal_kind: r.get(2)?,
        evidence_key: r.get(3)?,
        evidence_count: usize::try_from(count_i64.max(0)).unwrap_or(0),
        evidence_ids,
        title_ko: r.get(6)?,
        proposed_rule_text: r.get(7)?,
        rationale_ko: r.get(8)?,
        status: "pending".to_string(),
        latest_decision: None,
        created_by: r.get(9)?,
        created_at: r.get(10)?,
    })
}

fn find_existing_proposal_status(
    existing: &[RuleProposalRecord],
    project_id: Option<&str>,
    evidence_key: &str,
    current_count: usize,
) -> Option<String> {
    for p in existing {
        if p.evidence_key != evidence_key || p.project_id.as_deref() != project_id {
            continue;
        }
        match p.status.as_str() {
            "pending" | "approved" | "applied" => return Some(p.status.clone()),
            "rejected" if p.evidence_count >= current_count => return Some("rejected".to_string()),
            _ => {}
        }
    }
    None
}

fn sanitize_proposal_snippet(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || detect_sensitive_secret(trimmed).is_some() {
        return None;
    }
    let redacted = redact_secrets_in_text(trimmed)?;
    let one_line: String = redacted.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (idx, ch) in one_line.chars().enumerate() {
        if idx >= MAX_RULE_REASON_CHARS {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    Some(out)
}

fn append_rule_line(existing: &str, rule_line: &str) -> String {
    let trimmed_existing = existing.trim();
    let trimmed_rule = rule_line.trim();
    if trimmed_existing.is_empty() {
        return trimmed_rule.to_string();
    }
    if trimmed_existing
        .lines()
        .any(|line| line.trim() == trimmed_rule)
    {
        return trimmed_existing.to_string();
    }
    format!("{trimmed_existing}\n{trimmed_rule}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        EmployeeInput, FixtureMode, InterventionInput, ProjectInput, RunInput, TaskInput,
    };

    fn seed_project(ledger: &mut Ledger, pid: &str) -> (String, String) {
        ledger
            .init_project(ProjectInput {
                project_id: Some(pid.to_string()),
                name: format!("Project {pid}"),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: String::new(),
                objective: "obj".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .unwrap();
        let emp_id = format!("emp-{pid}");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: emp_id.clone(),
                display_name: format!("Worker {pid}"),
                default_provider: "claude-cli".to_string(),
                default_model_id: "claude-sonnet-4-6".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec![],
                availability: "available".to_string(),
            })
            .unwrap();
        let task = ledger
            .create_task(TaskInput {
                project_id: pid.to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: Some(format!("req-{pid}-{}", Uuid::new_v4())),
                title: "Task".to_string(),
                description: "Desc".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        ledger.run_council(&task.id, FixtureMode::Agree).unwrap();
        (emp_id, task.id)
    }

    #[test]
    fn analysis_filters_mitigated_keys_drops_secrets_and_proposes_new_recurring_issues() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (_e1, _t1) = seed_project(&mut ledger, "p-one");
        let (_e2, _t2) = seed_project(&mut ledger, "p-two");

        // Already mitigated key (3x) -> should appear in mitigated_or_existing, NOT actionable
        for i in 0..3 {
            ledger
                .record_intervention(InterventionInput {
                    project_id: "p-one".into(),
                    task_id: None,
                    run_id: None,
                    kind: "defect".into(),
                    issue_key: "worker.instruction_files_leak".into(),
                    reason: format!("old leak {i}"),
                    actor: "v2-core".into(),
                })
                .unwrap();
        }

        // Single-project recurring rejection (2x), one with a secret -> secret dropped, clean kept
        ledger
            .record_intervention(InterventionInput {
                project_id: "p-one".into(),
                task_id: None,
                run_id: None,
                kind: "rejection".into(),
                issue_key: "pricing.floor_rounding".into(),
                reason: "Authorization: Bearer sk-live-9999999999999999".into(),
                actor: "ceo".into(),
            })
            .unwrap();
        ledger
            .record_intervention(InterventionInput {
                project_id: "p-one".into(),
                task_id: None,
                run_id: None,
                kind: "rejection".into(),
                issue_key: "pricing.floor_rounding".into(),
                reason: "원 단위 할인은 항상 내림(floor) 처리해야 함".into(),
                actor: "ceo".into(),
            })
            .unwrap();

        // Cross-project recurring human_intervention (2 projects) -> common_guide_rule
        for pid in ["p-one", "p-two"] {
            ledger
                .record_intervention(InterventionInput {
                    project_id: pid.into(),
                    task_id: None,
                    run_id: None,
                    kind: "human_intervention".into(),
                    issue_key: "style.missing_korean_error".into(),
                    reason: "사용자 노출 오류 메시지는 한국어로 작성".into(),
                    actor: "ceo".into(),
                })
                .unwrap();
        }

        // New structural defect (2x) -> machine_check_proposal
        for i in 0..2 {
            ledger
                .record_intervention(InterventionInput {
                    project_id: "p-one".into(),
                    task_id: None,
                    run_id: None,
                    kind: "defect".into(),
                    issue_key: "worker.new_unhandled_exit".into(),
                    reason: format!("unexpected exit {i}"),
                    actor: "v2-core".into(),
                })
                .unwrap();
        }

        let report = ledger.analyze_rule_proposals(None, Some(2)).unwrap();
        assert_eq!(report.mitigated_or_existing.len(), 1);
        assert!(report.mitigated_or_existing[0].already_mitigated);
        assert_eq!(report.actionable_candidates.len(), 3);

        let proj = report
            .actionable_candidates
            .iter()
            .find(|c| c.evidence_key == "pricing.floor_rounding")
            .unwrap();
        assert_eq!(proj.proposal_kind, "project_guide_rule");
        assert_eq!(proj.project_id.as_deref(), Some("p-one"));
        assert!(!proj.proposed_rule_text.contains("sk-live"));
        assert!(proj.proposed_rule_text.contains("내림(floor)"));

        let common = report
            .actionable_candidates
            .iter()
            .find(|c| c.evidence_key == "style.missing_korean_error")
            .unwrap();
        assert_eq!(common.proposal_kind, "common_guide_rule");
        assert!(common.project_id.is_none());

        let mc = report
            .actionable_candidates
            .iter()
            .find(|c| c.evidence_key == "worker.new_unhandled_exit")
            .unwrap();
        assert_eq!(mc.proposal_kind, "machine_check_proposal");
    }

    #[test]
    fn proposals_enforce_person_only_approval_explicit_apply_dedup_and_append_only() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (emp_id, task_id) = seed_project(&mut ledger, "p-evo");
        ledger
            .set_project_worker_guide("p-evo", "- 기존 규칙 1", "ceo")
            .unwrap();

        for i in 0..2 {
            ledger
                .record_intervention(InterventionInput {
                    project_id: "p-evo".into(),
                    task_id: Some(task_id.clone()),
                    run_id: None,
                    kind: "rejection".into(),
                    issue_key: "api.missing_timeout".into(),
                    reason: format!("외부 HTTP 요청에는 반드시 timeout을 지정({i})"),
                    actor: "ceo".into(),
                })
                .unwrap();
        }
        // Also seed a machine_check_proposal via defect
        for i in 0..2 {
            ledger
                .record_intervention(InterventionInput {
                    project_id: "p-evo".into(),
                    task_id: None,
                    run_id: None,
                    kind: "defect".into(),
                    issue_key: "worker.custom_crash".into(),
                    reason: format!("crash {i}"),
                    actor: "v2-core".into(),
                })
                .unwrap();
        }
        let _ = ledger.create_run(RunInput {
            task_id: task_id.clone(),
            employee_id: emp_id.clone(),
            parent_run_id: None,
            provider_override: None,
            model_override: None,
            reasoning_override: None,
        });

        let created = ledger
            .create_rule_proposals_from_analysis(Some("p-evo"), Some(2), "v2-core")
            .unwrap();
        assert_eq!(created.created.len(), 2);

        // Second creation run deduplicates everything
        let second = ledger
            .create_rule_proposals_from_analysis(Some("p-evo"), Some(2), "v2-core")
            .unwrap();
        assert!(second.created.is_empty());
        assert_eq!(second.skipped_count, 2);

        let guide_prop = created
            .created
            .iter()
            .find(|p| p.proposal_kind == "project_guide_rule")
            .unwrap();
        let mc_prop = created
            .created
            .iter()
            .find(|p| p.proposal_kind == "machine_check_proposal")
            .unwrap();

        // Non-human actors are refused on decide & apply
        assert!(matches!(
            ledger.decide_rule_proposal(&guide_prop.id, "approved", "v2-core", None),
            Err(CoreError::PolicyBlocked(_))
        ));
        assert!(matches!(
            ledger.decide_rule_proposal(&guide_prop.id, "approved", &emp_id, None),
            Err(CoreError::PolicyBlocked(_))
        ));

        // Apply before approval is refused
        assert!(matches!(
            ledger.apply_rule_proposal(&guide_prop.id, "ceo"),
            Err(CoreError::PolicyBlocked(_))
        ));

        // Human approves -> guide is STILL unchanged until explicit apply!
        let approved = ledger
            .decide_rule_proposal(&guide_prop.id, "approved", "ceo", Some("좋은 규칙"))
            .unwrap();
        assert_eq!(approved.status, "approved");
        assert_eq!(
            ledger
                .get_project_worker_guide("p-evo")
                .unwrap()
                .unwrap()
                .guide_text,
            "- 기존 규칙 1"
        );

        // Human explicitly applies -> appends 1 line and records SHA-256
        let applied = ledger.apply_rule_proposal(&guide_prop.id, "ceo").unwrap();
        assert_eq!(applied.proposal.status, "applied");
        let after_guide = ledger.get_project_worker_guide("p-evo").unwrap().unwrap();
        assert!(after_guide.guide_text.contains("- 기존 규칙 1"));
        assert!(after_guide.guide_text.contains("api.missing_timeout"));
        assert_eq!(after_guide.guide_sha256, applied.applied_guide_sha256);

        // Double-apply is refused
        assert!(ledger.apply_rule_proposal(&guide_prop.id, "ceo").is_err());

        // machine_check_proposal can be approved by a person, but apply is refused (requires code)
        ledger
            .decide_rule_proposal(&mc_prop.id, "approved", "ceo", Some("별도 과제로 구현"))
            .unwrap();
        assert!(matches!(
            ledger.apply_rule_proposal(&mc_prop.id, "ceo"),
            Err(CoreError::PolicyBlocked(_))
        ));

        // Append-only triggers block UPDATE and DELETE on both tables
        assert!(ledger
            .conn()
            .execute(
                "UPDATE rule_proposals SET title_ko = 'x' WHERE id = ?1",
                [&guide_prop.id],
            )
            .is_err());
        assert!(ledger
            .conn()
            .execute("DELETE FROM rule_proposals WHERE id = ?1", [&guide_prop.id],)
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "UPDATE rule_proposal_decisions SET decision = 'rejected' WHERE proposal_id = ?1",
                [&guide_prop.id],
            )
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "DELETE FROM rule_proposal_decisions WHERE proposal_id = ?1",
                [&guide_prop.id],
            )
            .is_err());
    }

    #[test]
    fn rejected_proposal_stays_skipped_until_new_evidence_arrives() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (_e, _t) = seed_project(&mut ledger, "p-rej");
        for i in 0..2 {
            ledger
                .record_intervention(InterventionInput {
                    project_id: "p-rej".into(),
                    task_id: None,
                    run_id: None,
                    kind: "rejection".into(),
                    issue_key: "naming.snake_case".into(),
                    reason: format!("snake_case 사용({i})"),
                    actor: "ceo".into(),
                })
                .unwrap();
        }
        let first = ledger
            .create_rule_proposals_from_analysis(Some("p-rej"), Some(2), "v2-core")
            .unwrap();
        assert_eq!(first.created.len(), 1);
        ledger
            .decide_rule_proposal(&first.created[0].id, "rejected", "ceo", Some("보류"))
            .unwrap();

        // Still 2 incidents -> stays skipped as rejected
        let check1 = ledger
            .analyze_rule_proposals(Some("p-rej"), Some(2))
            .unwrap();
        assert!(check1.actionable_candidates.is_empty());
        assert_eq!(
            check1.mitigated_or_existing[0]
                .already_proposed_status
                .as_deref(),
            Some("rejected")
        );

        // A 3rd incident occurs -> now re-proposed with evidence_count = 3!
        ledger
            .record_intervention(InterventionInput {
                project_id: "p-rej".into(),
                task_id: None,
                run_id: None,
                kind: "rejection".into(),
                issue_key: "naming.snake_case".into(),
                reason: "snake_case 사용(3번째 재발)".into(),
                actor: "ceo".into(),
            })
            .unwrap();
        let check2 = ledger
            .analyze_rule_proposals(Some("p-rej"), Some(2))
            .unwrap();
        assert_eq!(check2.actionable_candidates.len(), 1);
        assert_eq!(check2.actionable_candidates[0].evidence_count, 3);
    }
}
