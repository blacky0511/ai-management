//! Workcraft measurement: ledger scorecard, intervention trends, and paired A/B Run comparison (D-039).
//!
//! Measures real core-verified quality outcomes (verification pass rate, independent review pass rate,
//! check weakening rate, merge revert rate, intervention trends and recurring issue keys) rather than
//! procedure checklist counts or worker self-reports.
//!
//! Safety boundaries:
//! - Read-only over existing tables (`runs`, `events`, `interventions`, `run_independent_reviews`,
//!   `run_check_weakenings`, `merge_queue`, `merge_reverts`).
//! - Uses a single additive append-only table (`measurement_comparisons`) for recorded A/B pairs.
//! - Enforces a minimum sample guard (`MIN_COHORT_SAMPLE_SIZE = 5` per group) before claiming a
//!   cohort-level directional difference.

use crate::core::{append_event, now_micros, Ledger};
use crate::errors::{CoreError, CoreResult};
use crate::providers::redact_secrets_in_text;
use crate::review::ReviewFinding;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// Minimum Runs required in both baseline and candidate cohorts before claiming a directional effect.
pub const MIN_COHORT_SAMPLE_SIZE: usize = 5;
const MAX_RECURRING_ISSUES: usize = 15;
const MICROS_PER_DAY: i64 = 86_400_i64 * 1_000_000_i64;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CohortStats {
    pub label: String,
    pub run_count: usize,
    pub verified_count: usize,
    pub verified_rate_pct: Option<f64>,
    pub failed_or_blocked_count: usize,
    pub independent_review_checked: usize,
    pub independent_review_pass: usize,
    pub independent_review_pass_rate_pct: Option<f64>,
    pub weakening_runs: usize,
    pub weakening_rate_pct: Option<f64>,
    pub merged_count: usize,
    pub reverted_count: usize,
    pub revert_rate_pct: Option<f64>,
    pub linked_interventions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CohortComparison {
    pub axis: String,
    pub baseline: CohortStats,
    pub candidate: CohortStats,
    pub min_sample_per_group: usize,
    pub sample_sufficient: bool,
    pub note_ko: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DailyInterventionCount {
    pub date: String,
    pub total: usize,
    pub rejections: usize,
    pub human_interventions: usize,
    pub defects: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InterventionTrend7d {
    pub recent_7d_count: usize,
    pub previous_7d_count: usize,
    pub delta: i64,
    pub direction: String,
    pub note_ko: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecurringIssueSummary {
    pub issue_key: String,
    pub count: usize,
    pub machine_check_candidate: bool,
    pub latest_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InterventionOverview {
    pub total: usize,
    pub rejections: usize,
    pub human_interventions: usize,
    pub defects: usize,
    pub trend_7d: InterventionTrend7d,
    pub daily_counts: Vec<DailyInterventionCount>,
    pub top_recurring_issues: Vec<RecurringIssueSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct IndependentReviewTotals {
    pub pass: usize,
    pub fail: usize,
    pub needs_human: usize,
    pub unavailable: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MetricsScorecard {
    pub project_id: Option<String>,
    pub days: Option<u32>,
    pub generated_at: String,
    pub overall: CohortStats,
    pub independent_reviews: IndependentReviewTotals,
    pub interventions: InterventionOverview,
    pub guide_comparison: CohortComparison,
    pub reinjection_comparison: CohortComparison,
    pub detailed_cohorts: Vec<CohortStats>,
    pub recorded_comparisons_count: usize,
    pub summary_ko: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunMeasurementSnapshot {
    pub run_id: String,
    pub project_id: String,
    pub task_id: String,
    pub state: String,
    pub verified: bool,
    pub failed_or_blocked: bool,
    pub merged: bool,
    pub reverted: bool,
    pub independent_review_status: Option<String>,
    pub blocking_findings: usize,
    pub weakening_findings: usize,
    pub linked_interventions: usize,
    pub project_guide_sha: Option<String>,
    pub common_guide_sha: Option<String>,
    pub reinjected_items: usize,
    pub resolved_provider: String,
    pub resolved_model_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunComparisonReport {
    pub project_id: String,
    pub label: String,
    pub baseline: RunMeasurementSnapshot,
    pub candidate: RunMeasurementSnapshot,
    pub condition_diff_ko: String,
    pub decisive_dimension: String,
    pub verdict: String,
    pub summary_ko: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecordedComparison {
    pub id: String,
    pub project_id: String,
    pub label: String,
    pub baseline_run_id: String,
    pub candidate_run_id: String,
    pub verdict: String,
    pub dimensions: Value,
    pub summary_ko: String,
    pub actor: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComparisonListSummary {
    pub project_id: Option<String>,
    pub total_pairs: usize,
    pub candidate_better: usize,
    pub baseline_better: usize,
    pub tie: usize,
    pub inconclusive: usize,
    pub items: Vec<RecordedComparison>,
}

#[derive(Debug, Clone)]
struct RunRow {
    id: String,
    project_id: String,
    task_id: String,
    state: String,
    resolved_provider: String,
    resolved_model_id: String,
    created_at: String,
}

#[derive(Debug, Clone, Default)]
struct RunCondition {
    project_guide_sha: Option<String>,
    common_guide_sha: Option<String>,
    reinjected_items: usize,
}

impl RunCondition {
    fn detailed_label(&self) -> &'static str {
        match (
            self.project_guide_sha.is_some(),
            self.common_guide_sha.is_some(),
            self.reinjected_items > 0,
        ) {
            (false, false, false) => "none",
            (true, false, false) => "project_guide_only",
            (false, true, false) => "common_guide_only",
            (true, true, false) => "both_guides_no_reinject",
            (false, false, true) => "reinject_only",
            (true, false, true) => "project_guide_and_reinject",
            (false, true, true) => "common_guide_and_reinject",
            (true, true, true) => "both_guides_and_reinject",
        }
    }
}

#[derive(Debug, Clone)]
struct ReviewOutcome {
    status: String,
    blocking_findings: usize,
}

#[derive(Debug, Clone)]
struct InterventionRow {
    run_id: Option<String>,
    kind: String,
    issue_key: String,
    reason: String,
    created_at: String,
}

impl Ledger {
    /// Builds an objective scorecard from core-verified ledger records (D-039).
    pub fn build_metrics_scorecard(
        &self,
        project_id: Option<&str>,
        days: Option<u32>,
    ) -> CoreResult<MetricsScorecard> {
        let project_filter = project_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(pid) = project_filter.as_deref() {
            if self.get_project(pid)?.is_none() {
                return Err(CoreError::NotFound(format!("project {pid}")));
            }
        }
        if let Some(0) = days {
            return Err(CoreError::InvalidState(
                "days must be greater than zero".to_string(),
            ));
        }

        let now_us = now_micros();
        let cutoff_us = days.map(|d| now_us.saturating_sub(i64::from(d) * MICROS_PER_DAY));

        let all_runs = self.load_run_rows(project_filter.as_deref())?;
        let runs: Vec<RunRow> = all_runs
            .into_iter()
            .filter(|r| match cutoff_us {
                None => true,
                Some(cutoff) => parse_timestamp_micros(&r.created_at)
                    .map(|ts| ts >= cutoff)
                    .unwrap_or(false),
            })
            .collect();

        let conditions = self.load_run_conditions()?;
        let reviews = self.load_latest_independent_reviews()?;
        let weakenings = self.load_weakening_counts()?;
        let (queued_runs, merged_runs) = self.load_merge_queue_run_sets()?;
        let reverted_runs = self.load_reverted_run_set()?;

        let all_interventions = self.load_intervention_rows(project_filter.as_deref())?;
        let filtered_interventions: Vec<&InterventionRow> = all_interventions
            .iter()
            .filter(|iv| match cutoff_us {
                None => true,
                Some(cutoff) => parse_timestamp_micros(&iv.created_at)
                    .map(|ts| ts >= cutoff)
                    .unwrap_or(false),
            })
            .collect();

        let mut interventions_by_run: HashMap<&str, usize> = HashMap::new();
        for iv in &all_interventions {
            if let Some(rid) = iv.run_id.as_deref() {
                *interventions_by_run.entry(rid).or_insert(0) += 1;
            }
        }

        let snapshots: Vec<RunMeasurementSnapshot> = runs
            .iter()
            .map(|r| {
                let cond = conditions.get(&r.id).cloned().unwrap_or_default();
                let rev = reviews.get(&r.id);
                let is_reverted = reverted_runs.contains(&r.id);
                let is_merged = merged_runs.contains(&r.id) || is_reverted;
                let is_verified = is_merged
                    || queued_runs.contains(&r.id)
                    || matches!(
                        r.state.as_str(),
                        "ready_for_human_merge" | "merged" | "approved" | "reverted"
                    );
                let is_failed = !is_verified && matches!(r.state.as_str(), "failed" | "blocked");
                RunMeasurementSnapshot {
                    run_id: r.id.clone(),
                    project_id: r.project_id.clone(),
                    task_id: r.task_id.clone(),
                    state: r.state.clone(),
                    verified: is_verified,
                    failed_or_blocked: is_failed,
                    merged: is_merged,
                    reverted: is_reverted,
                    independent_review_status: rev.map(|o| o.status.clone()),
                    blocking_findings: rev.map(|o| o.blocking_findings).unwrap_or(0),
                    weakening_findings: weakenings.get(&r.id).copied().unwrap_or(0),
                    linked_interventions: interventions_by_run
                        .get(r.id.as_str())
                        .copied()
                        .unwrap_or(0),
                    project_guide_sha: cond.project_guide_sha,
                    common_guide_sha: cond.common_guide_sha,
                    reinjected_items: cond.reinjected_items,
                    resolved_provider: r.resolved_provider.clone(),
                    resolved_model_id: r.resolved_model_id.clone(),
                }
            })
            .collect();

        let overall = summarize_cohort("overall", &snapshots.iter().collect::<Vec<_>>());
        let mut ir_totals = IndependentReviewTotals {
            pass: 0,
            fail: 0,
            needs_human: 0,
            unavailable: 0,
        };
        for s in &snapshots {
            match s.independent_review_status.as_deref() {
                Some("pass") => ir_totals.pass += 1,
                Some("fail") => ir_totals.fail += 1,
                Some("needs_human") => ir_totals.needs_human += 1,
                Some("unavailable") => ir_totals.unavailable += 1,
                _ => {}
            }
        }

        let guide_none: Vec<&RunMeasurementSnapshot> = snapshots
            .iter()
            .filter(|s| s.project_guide_sha.is_none() && s.common_guide_sha.is_none())
            .collect();
        let guide_any: Vec<&RunMeasurementSnapshot> = snapshots
            .iter()
            .filter(|s| s.project_guide_sha.is_some() || s.common_guide_sha.is_some())
            .collect();
        let guide_comparison = build_cohort_comparison(
            "guide",
            summarize_cohort("guide_none", &guide_none),
            summarize_cohort("guide_any", &guide_any),
            "지침 없음",
            "지침 있음",
        );

        let reinject_off: Vec<&RunMeasurementSnapshot> = snapshots
            .iter()
            .filter(|s| s.reinjected_items == 0)
            .collect();
        let reinject_on: Vec<&RunMeasurementSnapshot> = snapshots
            .iter()
            .filter(|s| s.reinjected_items > 0)
            .collect();
        let reinjection_comparison = build_cohort_comparison(
            "reinjection",
            summarize_cohort("reinject_off", &reinject_off),
            summarize_cohort("reinject_on", &reinject_on),
            "재주입 없음",
            "재주입 있음",
        );

        let mut detailed_groups: BTreeMap<&'static str, Vec<&RunMeasurementSnapshot>> =
            BTreeMap::new();
        for s in &snapshots {
            let cond = RunCondition {
                project_guide_sha: s.project_guide_sha.clone(),
                common_guide_sha: s.common_guide_sha.clone(),
                reinjected_items: s.reinjected_items,
            };
            detailed_groups
                .entry(cond.detailed_label())
                .or_default()
                .push(s);
        }
        let detailed_cohorts: Vec<CohortStats> = detailed_groups
            .into_iter()
            .map(|(label, list)| summarize_cohort(label, &list))
            .collect();

        let interventions =
            build_intervention_overview(&filtered_interventions, &all_interventions, now_us);
        let recorded_comparisons_count =
            self.count_measurement_comparisons(project_filter.as_deref())?;

        let summary_ko = format_scorecard_summary_ko(
            project_filter.as_deref(),
            days,
            &overall,
            &interventions,
            &guide_comparison,
            &reinjection_comparison,
            recorded_comparisons_count,
        );

        Ok(MetricsScorecard {
            project_id: project_filter,
            days,
            generated_at: now_us.to_string(),
            overall,
            independent_reviews: ir_totals,
            interventions,
            guide_comparison,
            reinjection_comparison,
            detailed_cohorts,
            recorded_comparisons_count,
            summary_ko,
        })
    }

    /// Compares two Runs in the same project using strictly core-verified outcomes (D-039).
    pub fn compare_runs(
        &self,
        baseline_run_id: &str,
        candidate_run_id: &str,
        label: Option<&str>,
    ) -> CoreResult<RunComparisonReport> {
        let base_id = baseline_run_id.trim();
        let cand_id = candidate_run_id.trim();
        if base_id.is_empty() || cand_id.is_empty() {
            return Err(CoreError::InvalidState(
                "baseline_run_id and candidate_run_id are required".to_string(),
            ));
        }
        if base_id == cand_id {
            return Err(CoreError::InvalidState(
                "baseline_run_id and candidate_run_id must be different runs".to_string(),
            ));
        }

        let baseline = self.load_single_run_snapshot(base_id)?;
        let candidate = self.load_single_run_snapshot(cand_id)?;
        if baseline.project_id != candidate.project_id {
            return Err(CoreError::InvalidState(format!(
                "cannot compare runs from different projects ({} vs {})",
                baseline.project_id, candidate.project_id
            )));
        }

        let clean_label = label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(redact_secrets_in_text)
            .unwrap_or_else(|| "paired-comparison".to_string());

        let (verdict, decisive_dimension, reason_ko) = judge_run_pair(&baseline, &candidate);
        let condition_diff_ko = describe_condition_diff(&baseline, &candidate);
        let verdict_ko = match verdict {
            "candidate_better" => "후보 우세",
            "baseline_better" => "기준 우세",
            "tie" => "동점",
            _ => "판단 보류",
        };
        let summary_ko = format!(
            "[{}] {} ({}) — 조건: {}",
            clean_label, verdict_ko, reason_ko, condition_diff_ko
        );

        Ok(RunComparisonReport {
            project_id: baseline.project_id.clone(),
            label: clean_label,
            baseline,
            candidate,
            condition_diff_ko,
            decisive_dimension: decisive_dimension.to_string(),
            verdict: verdict.to_string(),
            summary_ko,
        })
    }

    /// Evaluates and permanently records an A/B Run comparison into `measurement_comparisons`.
    pub fn record_measurement_comparison(
        &mut self,
        baseline_run_id: &str,
        candidate_run_id: &str,
        label: Option<&str>,
        actor: &str,
    ) -> CoreResult<RecordedComparison> {
        let clean_actor = actor.trim();
        if clean_actor.is_empty() {
            return Err(CoreError::InvalidState(
                "actor must not be empty".to_string(),
            ));
        }
        let report = self.compare_runs(baseline_run_id, candidate_run_id, label)?;
        let id = Uuid::new_v4().to_string();
        let created_at = now_micros().to_string();
        let dimensions = json!({
            "baseline": report.baseline,
            "candidate": report.candidate,
            "condition_diff_ko": report.condition_diff_ko,
            "decisive_dimension": report.decisive_dimension,
        });
        let dimensions_json = serde_json::to_string(&dimensions)?;

        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO measurement_comparisons (
                id, project_id, label, baseline_run_id, candidate_run_id,
                verdict, dimensions_json, summary_ko, actor, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                report.project_id,
                report.label,
                report.baseline.run_id,
                report.candidate.run_id,
                report.verdict,
                dimensions_json,
                report.summary_ko,
                clean_actor,
                created_at,
            ],
        )?;

        append_event(
            &tx,
            "project",
            &report.project_id,
            None,
            Some(&report.candidate.run_id),
            "measurement_comparison_recorded",
            clean_actor,
            json!({
                "comparison_id": id,
                "label": report.label,
                "baseline_run_id": report.baseline.run_id,
                "candidate_run_id": report.candidate.run_id,
                "verdict": report.verdict,
                "decisive_dimension": report.decisive_dimension,
            }),
        )?;
        tx.commit()?;

        Ok(RecordedComparison {
            id,
            project_id: report.project_id,
            label: report.label,
            baseline_run_id: report.baseline.run_id,
            candidate_run_id: report.candidate.run_id,
            verdict: report.verdict,
            dimensions,
            summary_ko: report.summary_ko,
            actor: clean_actor.to_string(),
            created_at,
        })
    }

    /// Lists recorded A/B Run comparisons with win/loss/tie totals.
    pub fn list_measurement_comparisons(
        &self,
        project_id: Option<&str>,
    ) -> CoreResult<ComparisonListSummary> {
        let project_filter = project_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(pid) = project_filter.as_deref() {
            if self.get_project(pid)?.is_none() {
                return Err(CoreError::NotFound(format!("project {pid}")));
            }
        }

        let mut items = Vec::new();
        if let Some(pid) = project_filter.as_deref() {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, label, baseline_run_id, candidate_run_id,
                        verdict, dimensions_json, summary_ko, actor, created_at
                 FROM measurement_comparisons
                 WHERE project_id = ?1
                 ORDER BY created_at DESC, rowid DESC",
            )?;
            let rows = stmt.query_map([pid], parse_recorded_comparison)?;
            for row in rows {
                items.push(row?);
            }
        } else {
            let mut stmt = self.conn().prepare(
                "SELECT id, project_id, label, baseline_run_id, candidate_run_id,
                        verdict, dimensions_json, summary_ko, actor, created_at
                 FROM measurement_comparisons
                 ORDER BY created_at DESC, rowid DESC",
            )?;
            let rows = stmt.query_map([], parse_recorded_comparison)?;
            for row in rows {
                items.push(row?);
            }
        }

        let mut candidate_better = 0;
        let mut baseline_better = 0;
        let mut tie = 0;
        let mut inconclusive = 0;
        for item in &items {
            match item.verdict.as_str() {
                "candidate_better" => candidate_better += 1,
                "baseline_better" => baseline_better += 1,
                "tie" => tie += 1,
                _ => inconclusive += 1,
            }
        }

        Ok(ComparisonListSummary {
            project_id: project_filter,
            total_pairs: items.len(),
            candidate_better,
            baseline_better,
            tie,
            inconclusive,
            items,
        })
    }

    fn load_single_run_snapshot(&self, run_id: &str) -> CoreResult<RunMeasurementSnapshot> {
        let row: Option<RunRow> = self
            .conn()
            .query_row(
                "SELECT r.id, t.project_id, r.task_id, r.state,
                        r.resolved_provider, r.resolved_model_id, r.created_at
                 FROM runs r
                 JOIN tasks t ON t.id = r.task_id
                 WHERE r.id = ?1",
                [run_id],
                |r| {
                    Ok(RunRow {
                        id: r.get(0)?,
                        project_id: r.get(1)?,
                        task_id: r.get(2)?,
                        state: r.get(3)?,
                        resolved_provider: r.get(4)?,
                        resolved_model_id: r.get(5)?,
                        created_at: r.get(6)?,
                    })
                },
            )
            .ok();
        let run = row.ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;

        let conditions = self.load_run_conditions()?;
        let reviews = self.load_latest_independent_reviews()?;
        let weakenings = self.load_weakening_counts()?;
        let (queued_runs, merged_runs) = self.load_merge_queue_run_sets()?;
        let reverted_runs = self.load_reverted_run_set()?;
        let linked_interventions: i64 = self.conn().query_row(
            "SELECT COUNT(*) FROM interventions WHERE run_id = ?1",
            [run_id],
            |r| r.get(0),
        )?;

        let cond = conditions.get(&run.id).cloned().unwrap_or_default();
        let rev = reviews.get(&run.id);
        let is_reverted = reverted_runs.contains(&run.id);
        let is_merged = merged_runs.contains(&run.id) || is_reverted;
        let is_verified = is_merged
            || queued_runs.contains(&run.id)
            || matches!(
                run.state.as_str(),
                "ready_for_human_merge" | "merged" | "approved" | "reverted"
            );
        let is_failed = !is_verified && matches!(run.state.as_str(), "failed" | "blocked");

        Ok(RunMeasurementSnapshot {
            run_id: run.id,
            project_id: run.project_id,
            task_id: run.task_id,
            state: run.state,
            verified: is_verified,
            failed_or_blocked: is_failed,
            merged: is_merged,
            reverted: is_reverted,
            independent_review_status: rev.map(|o| o.status.clone()),
            blocking_findings: rev.map(|o| o.blocking_findings).unwrap_or(0),
            weakening_findings: weakenings.get(run_id).copied().unwrap_or(0),
            linked_interventions: usize::try_from(linked_interventions.max(0)).unwrap_or(0),
            project_guide_sha: cond.project_guide_sha,
            common_guide_sha: cond.common_guide_sha,
            reinjected_items: cond.reinjected_items,
            resolved_provider: run.resolved_provider,
            resolved_model_id: run.resolved_model_id,
        })
    }

    fn load_run_rows(&self, project_id: Option<&str>) -> CoreResult<Vec<RunRow>> {
        let mut out = Vec::new();
        if let Some(pid) = project_id {
            let mut stmt = self.conn().prepare(
                "SELECT r.id, t.project_id, r.task_id, r.state,
                        r.resolved_provider, r.resolved_model_id, r.created_at
                 FROM runs r
                 JOIN tasks t ON t.id = r.task_id
                 WHERE t.project_id = ?1
                 ORDER BY r.created_at ASC, r.rowid ASC",
            )?;
            let rows = stmt.query_map([pid], parse_run_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = self.conn().prepare(
                "SELECT r.id, t.project_id, r.task_id, r.state,
                        r.resolved_provider, r.resolved_model_id, r.created_at
                 FROM runs r
                 JOIN tasks t ON t.id = r.task_id
                 ORDER BY r.created_at ASC, r.rowid ASC",
            )?;
            let rows = stmt.query_map([], parse_run_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    fn load_run_conditions(&self) -> CoreResult<HashMap<String, RunCondition>> {
        let mut map: HashMap<String, RunCondition> = HashMap::new();
        let mut stmt = self.conn().prepare(
            "SELECT run_id, event_type, payload_json
             FROM events
             WHERE run_id IS NOT NULL
               AND event_type IN (
                   'worker_project_guide_supplied',
                   'worker_common_guide_supplied',
                   'worker_context_reinjected'
               )
             ORDER BY rowid ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (run_id, event_type, payload_json) = row?;
            let payload: Value = serde_json::from_str(&payload_json).unwrap_or(Value::Null);
            let entry = map.entry(run_id).or_default();
            match event_type.as_str() {
                "worker_project_guide_supplied" => {
                    let sha = payload
                        .get("guide_sha256")
                        .and_then(Value::as_str)
                        .unwrap_or("present")
                        .to_string();
                    entry.project_guide_sha = Some(sha);
                }
                "worker_common_guide_supplied" => {
                    let sha = payload
                        .get("guide_sha256")
                        .and_then(Value::as_str)
                        .unwrap_or("present")
                        .to_string();
                    entry.common_guide_sha = Some(sha);
                }
                "worker_context_reinjected" => {
                    let count = payload
                        .get("item_count")
                        .and_then(Value::as_u64)
                        .map(|n| usize::try_from(n).unwrap_or(1))
                        .unwrap_or(1);
                    entry.reinjected_items = count.max(1);
                }
                _ => {}
            }
        }
        Ok(map)
    }

    fn load_latest_independent_reviews(&self) -> CoreResult<HashMap<String, ReviewOutcome>> {
        let mut map: HashMap<String, ReviewOutcome> = HashMap::new();
        let mut stmt = self.conn().prepare(
            "SELECT run_id, status, findings_json
             FROM run_independent_reviews
             WHERE status <> 'started'
             ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (run_id, status, findings_json) = row?;
            let findings: Vec<ReviewFinding> =
                serde_json::from_str(&findings_json).unwrap_or_default();
            let blocking = findings.iter().filter(|f| f.severity == "blocking").count();
            map.insert(
                run_id,
                ReviewOutcome {
                    status,
                    blocking_findings: blocking,
                },
            );
        }
        Ok(map)
    }

    fn load_weakening_counts(&self) -> CoreResult<HashMap<String, usize>> {
        let mut map = HashMap::new();
        let mut stmt = self
            .conn()
            .prepare("SELECT run_id, COUNT(*) FROM run_check_weakenings GROUP BY run_id")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (run_id, cnt) = row?;
            map.insert(run_id, usize::try_from(cnt.max(0)).unwrap_or(0));
        }
        Ok(map)
    }

    fn load_merge_queue_run_sets(&self) -> CoreResult<(HashSet<String>, HashSet<String>)> {
        let mut queued = HashSet::new();
        let mut merged = HashSet::new();
        let mut stmt = self
            .conn()
            .prepare("SELECT run_id, status, merge_commit FROM merge_queue")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (run_id, status, merge_commit) = row?;
            queued.insert(run_id.clone());
            if status == "merged" || merge_commit.is_some() {
                merged.insert(run_id);
            }
        }
        Ok((queued, merged))
    }

    fn load_reverted_run_set(&self) -> CoreResult<HashSet<String>> {
        let mut set = HashSet::new();
        let mut stmt = self.conn().prepare("SELECT run_id FROM merge_reverts")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for row in rows {
            set.insert(row?);
        }
        Ok(set)
    }

    fn load_intervention_rows(&self, project_id: Option<&str>) -> CoreResult<Vec<InterventionRow>> {
        let mut out = Vec::new();
        if let Some(pid) = project_id {
            let mut stmt = self.conn().prepare(
                "SELECT run_id, kind, issue_key, reason, created_at
                 FROM interventions
                 WHERE project_id = ?1
                 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map([pid], parse_intervention_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = self.conn().prepare(
                "SELECT run_id, kind, issue_key, reason, created_at
                 FROM interventions
                 ORDER BY created_at ASC, rowid ASC",
            )?;
            let rows = stmt.query_map([], parse_intervention_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    fn count_measurement_comparisons(&self, project_id: Option<&str>) -> CoreResult<usize> {
        let count: i64 = if let Some(pid) = project_id {
            self.conn().query_row(
                "SELECT COUNT(*) FROM measurement_comparisons WHERE project_id = ?1",
                [pid],
                |r| r.get(0),
            )?
        } else {
            self.conn()
                .query_row("SELECT COUNT(*) FROM measurement_comparisons", [], |r| {
                    r.get(0)
                })?
        };
        Ok(usize::try_from(count.max(0)).unwrap_or(0))
    }
}

fn parse_run_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RunRow> {
    Ok(RunRow {
        id: r.get(0)?,
        project_id: r.get(1)?,
        task_id: r.get(2)?,
        state: r.get(3)?,
        resolved_provider: r.get(4)?,
        resolved_model_id: r.get(5)?,
        created_at: r.get(6)?,
    })
}

fn parse_intervention_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<InterventionRow> {
    Ok(InterventionRow {
        run_id: r.get(0)?,
        kind: r.get(1)?,
        issue_key: r.get(2)?,
        reason: r.get(3)?,
        created_at: r.get(4)?,
    })
}

fn parse_recorded_comparison(r: &rusqlite::Row<'_>) -> rusqlite::Result<RecordedComparison> {
    let dim_raw: String = r.get(6)?;
    let dimensions = serde_json::from_str(&dim_raw).unwrap_or(Value::Null);
    Ok(RecordedComparison {
        id: r.get(0)?,
        project_id: r.get(1)?,
        label: r.get(2)?,
        baseline_run_id: r.get(3)?,
        candidate_run_id: r.get(4)?,
        verdict: r.get(5)?,
        dimensions,
        summary_ko: r.get(7)?,
        actor: r.get(8)?,
        created_at: r.get(9)?,
    })
}

fn pct(numerator: usize, denominator: usize) -> Option<f64> {
    if denominator == 0 {
        None
    } else {
        Some(((numerator as f64) * 1000.0 / (denominator as f64)).round() / 10.0)
    }
}

fn summarize_cohort(label: &str, runs: &[&RunMeasurementSnapshot]) -> CohortStats {
    let run_count = runs.len();
    let verified_count = runs.iter().filter(|r| r.verified).count();
    let failed_or_blocked_count = runs.iter().filter(|r| r.failed_or_blocked).count();
    let independent_review_checked = runs
        .iter()
        .filter(|r| {
            matches!(
                r.independent_review_status.as_deref(),
                Some("pass" | "fail" | "needs_human")
            )
        })
        .count();
    let independent_review_pass = runs
        .iter()
        .filter(|r| r.independent_review_status.as_deref() == Some("pass"))
        .count();
    let weakening_runs = runs.iter().filter(|r| r.weakening_findings > 0).count();
    let merged_count = runs.iter().filter(|r| r.merged).count();
    let reverted_count = runs.iter().filter(|r| r.reverted).count();
    let linked_interventions = runs.iter().map(|r| r.linked_interventions).sum();

    CohortStats {
        label: label.to_string(),
        run_count,
        verified_count,
        verified_rate_pct: pct(verified_count, run_count),
        failed_or_blocked_count,
        independent_review_checked,
        independent_review_pass,
        independent_review_pass_rate_pct: pct(independent_review_pass, independent_review_checked),
        weakening_runs,
        weakening_rate_pct: pct(weakening_runs, run_count),
        merged_count,
        reverted_count,
        revert_rate_pct: pct(reverted_count, merged_count),
        linked_interventions,
    }
}

fn build_cohort_comparison(
    axis: &str,
    baseline: CohortStats,
    candidate: CohortStats,
    base_name_ko: &str,
    cand_name_ko: &str,
) -> CohortComparison {
    let sample_sufficient = baseline.run_count >= MIN_COHORT_SAMPLE_SIZE
        && candidate.run_count >= MIN_COHORT_SAMPLE_SIZE;
    let note_ko = if !sample_sufficient {
        format!(
            "표본 부족(그룹당 최소 {}건 필요: {} {}건 vs {} {}건) — 아직 효과 판단 보류",
            MIN_COHORT_SAMPLE_SIZE,
            base_name_ko,
            baseline.run_count,
            cand_name_ko,
            candidate.run_count
        )
    } else {
        let base_v = baseline.verified_rate_pct.unwrap_or(0.0);
        let cand_v = candidate.verified_rate_pct.unwrap_or(0.0);
        let base_w = baseline.weakening_rate_pct.unwrap_or(0.0);
        let cand_w = candidate.weakening_rate_pct.unwrap_or(0.0);
        format!(
            "{}({}건, 검증통과 {:.1}%, 약화 {:.1}%) vs {}({}건, 검증통과 {:.1}%, 약화 {:.1}%)",
            base_name_ko,
            baseline.run_count,
            base_v,
            base_w,
            cand_name_ko,
            candidate.run_count,
            cand_v,
            cand_w,
        )
    };

    CohortComparison {
        axis: axis.to_string(),
        baseline,
        candidate,
        min_sample_per_group: MIN_COHORT_SAMPLE_SIZE,
        sample_sufficient,
        note_ko,
    }
}

fn build_intervention_overview(
    filtered: &[&InterventionRow],
    all: &[InterventionRow],
    now_us: i64,
) -> InterventionOverview {
    let mut rejections = 0;
    let mut human_interventions = 0;
    let mut defects = 0;
    let mut daily_map: BTreeMap<String, DailyInterventionCount> = BTreeMap::new();
    let mut issue_map: HashMap<String, (usize, String)> = HashMap::new();

    for iv in filtered {
        match iv.kind.as_str() {
            "rejection" => rejections += 1,
            "human_intervention" => human_interventions += 1,
            "defect" => defects += 1,
            _ => {}
        }
        let day = parse_timestamp_micros(&iv.created_at)
            .map(micros_to_utc_date)
            .unwrap_or_else(|| "unknown".to_string());
        let bucket = daily_map
            .entry(day.clone())
            .or_insert_with(|| DailyInterventionCount {
                date: day,
                total: 0,
                rejections: 0,
                human_interventions: 0,
                defects: 0,
            });
        bucket.total += 1;
        match iv.kind.as_str() {
            "rejection" => bucket.rejections += 1,
            "human_intervention" => bucket.human_interventions += 1,
            "defect" => bucket.defects += 1,
            _ => {}
        }

        let entry = issue_map
            .entry(iv.issue_key.clone())
            .or_insert_with(|| (0, String::new()));
        entry.0 += 1;
        entry.1 = redact_secrets_in_text(&iv.reason).unwrap_or_default();
    }

    let cutoff_7d = now_us.saturating_sub(7 * MICROS_PER_DAY);
    let cutoff_14d = now_us.saturating_sub(14 * MICROS_PER_DAY);
    let mut recent_7d_count = 0usize;
    let mut previous_7d_count = 0usize;
    for iv in all {
        if let Some(ts) = parse_timestamp_micros(&iv.created_at) {
            if ts >= cutoff_7d {
                recent_7d_count += 1;
            } else if ts >= cutoff_14d {
                previous_7d_count += 1;
            }
        }
    }
    let delta = (recent_7d_count as i64) - (previous_7d_count as i64);
    let (direction, note_ko) = if recent_7d_count + previous_7d_count < 2 || previous_7d_count == 0
    {
        (
            "insufficient_data".to_string(),
            format!(
                "최근 7일 {}건 / 직전 7일 {}건 (비교 표본 부족)",
                recent_7d_count, previous_7d_count
            ),
        )
    } else if delta < 0 {
        (
            "improving".to_string(),
            format!(
                "최근 7일 {}건으로 직전 7일({}건)보다 {}건 감소",
                recent_7d_count,
                previous_7d_count,
                delta.abs()
            ),
        )
    } else if delta > 0 {
        (
            "worsening".to_string(),
            format!(
                "최근 7일 {}건으로 직전 7일({}건)보다 {}건 증가",
                recent_7d_count, previous_7d_count, delta
            ),
        )
    } else {
        (
            "steady".to_string(),
            format!("최근 7일과 직전 7일 모두 {}건으로 동일", recent_7d_count),
        )
    };

    let mut top_recurring_issues: Vec<RecurringIssueSummary> = issue_map
        .into_iter()
        .map(
            |(issue_key, (count, latest_reason))| RecurringIssueSummary {
                issue_key,
                count,
                machine_check_candidate: count >= 2,
                latest_reason,
            },
        )
        .collect();
    top_recurring_issues.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.issue_key.cmp(&b.issue_key))
    });
    top_recurring_issues.truncate(MAX_RECURRING_ISSUES);

    InterventionOverview {
        total: filtered.len(),
        rejections,
        human_interventions,
        defects,
        trend_7d: InterventionTrend7d {
            recent_7d_count,
            previous_7d_count,
            delta,
            direction,
            note_ko,
        },
        daily_counts: daily_map.into_values().collect(),
        top_recurring_issues,
    }
}

fn format_scorecard_summary_ko(
    project_id: Option<&str>,
    days: Option<u32>,
    overall: &CohortStats,
    interventions: &InterventionOverview,
    guide_cmp: &CohortComparison,
    reinject_cmp: &CohortComparison,
    recorded_pairs: usize,
) -> String {
    let scope = match (project_id, days) {
        (Some(p), Some(d)) => format!("프로젝트 `{p}` · 최근 {d}일"),
        (Some(p), None) => format!("프로젝트 `{p}` · 전체 기간"),
        (None, Some(d)) => format!("전체 프로젝트 · 최근 {d}일"),
        (None, None) => "전체 프로젝트 · 전체 기간".to_string(),
    };
    let line1 = if overall.run_count == 0 {
        format!("① 성적({scope}): 완료된 작업(Run) 0건")
    } else {
        format!(
            "① 성적({scope}): 총 {}건 중 검증 통과 {}건({:.1}%), 독립 검수 통과 {}/{}, 약화 {}건, 합병 {}건(되돌림 {}건)",
            overall.run_count,
            overall.verified_count,
            overall.verified_rate_pct.unwrap_or(0.0),
            overall.independent_review_pass,
            overall.independent_review_checked,
            overall.weakening_runs,
            overall.merged_count,
            overall.reverted_count,
        )
    };
    let top_issue = interventions
        .top_recurring_issues
        .first()
        .map(|i| format!("최다 반복 `{}`({}회)", i.issue_key, i.count))
        .unwrap_or_else(|| "반복 문제 없음".to_string());
    let line2 = format!(
        "② 반려·결함 추이: 총 {}건(반려 {}·개입 {}·결함 {}) · {} · {}",
        interventions.total,
        interventions.rejections,
        interventions.human_interventions,
        interventions.defects,
        interventions.trend_7d.note_ko,
        top_issue,
    );
    let line3 = format!(
        "③ 전후 비교: 지침 [{}] | 재주입 [{}] | 기록된 1:1 비교 {}쌍",
        guide_cmp.note_ko, reinject_cmp.note_ko, recorded_pairs
    );
    format!("{line1}\n{line2}\n{line3}")
}

fn review_rank(status: Option<&str>) -> Option<u8> {
    match status {
        Some("pass") => Some(3),
        Some("needs_human") => Some(2),
        Some("fail") => Some(1),
        _ => None,
    }
}

fn judge_run_pair(
    base: &RunMeasurementSnapshot,
    cand: &RunMeasurementSnapshot,
) -> (&'static str, &'static str, String) {
    let base_finished = base.verified || base.failed_or_blocked;
    let cand_finished = cand.verified || cand.failed_or_blocked;
    if !base_finished || !cand_finished {
        return (
            "inconclusive",
            "incomplete_run",
            format!("미완료 Run 포함(기준={}, 후보={})", base.state, cand.state),
        );
    }

    // 1. Core verification pass
    if cand.verified != base.verified {
        return if cand.verified {
            (
                "candidate_better",
                "verification",
                "후보만 코어 검증 통과".to_string(),
            )
        } else {
            (
                "baseline_better",
                "verification",
                "기준만 코어 검증 통과".to_string(),
            )
        };
    }

    // 2. Post-merge revert
    if cand.reverted != base.reverted {
        return if !cand.reverted {
            (
                "candidate_better",
                "merge_revert",
                "기준은 합병 후 되돌려졌고 후보는 유지됨".to_string(),
            )
        } else {
            (
                "baseline_better",
                "merge_revert",
                "후보가 합병 후 되돌려짐".to_string(),
            )
        };
    }

    // 3. Independent review verdict & blocking findings
    if let (Some(br), Some(cr)) = (
        review_rank(base.independent_review_status.as_deref()),
        review_rank(cand.independent_review_status.as_deref()),
    ) {
        if cr != br {
            return if cr > br {
                (
                    "candidate_better",
                    "independent_review",
                    format!(
                        "독립 검수 판정 개선({} → {})",
                        base.independent_review_status.as_deref().unwrap_or("-"),
                        cand.independent_review_status.as_deref().unwrap_or("-"),
                    ),
                )
            } else {
                (
                    "baseline_better",
                    "independent_review",
                    format!(
                        "독립 검수 판정 하락({} → {})",
                        base.independent_review_status.as_deref().unwrap_or("-"),
                        cand.independent_review_status.as_deref().unwrap_or("-"),
                    ),
                )
            };
        }
        if cand.blocking_findings != base.blocking_findings {
            return if cand.blocking_findings < base.blocking_findings {
                (
                    "candidate_better",
                    "blocking_findings",
                    format!(
                        "독립 검수 막는 지적 감소({}건 → {}건)",
                        base.blocking_findings, cand.blocking_findings
                    ),
                )
            } else {
                (
                    "baseline_better",
                    "blocking_findings",
                    format!(
                        "독립 검수 막는 지적 증가({}건 → {}건)",
                        base.blocking_findings, cand.blocking_findings
                    ),
                )
            };
        }
    }

    // 4. Test/check weakening findings
    if cand.weakening_findings != base.weakening_findings {
        return if cand.weakening_findings < base.weakening_findings {
            (
                "candidate_better",
                "check_weakening",
                format!(
                    "테스트·검사 약화 발견 감소({}건 → {}건)",
                    base.weakening_findings, cand.weakening_findings
                ),
            )
        } else {
            (
                "baseline_better",
                "check_weakening",
                format!(
                    "테스트·검사 약화 발견 증가({}건 → {}건)",
                    base.weakening_findings, cand.weakening_findings
                ),
            )
        };
    }

    // 5. Linked rejections/interventions/defects
    if cand.linked_interventions != base.linked_interventions {
        return if cand.linked_interventions < base.linked_interventions {
            (
                "candidate_better",
                "interventions",
                format!(
                    "연결된 반려·결함 감소({}건 → {}건)",
                    base.linked_interventions, cand.linked_interventions
                ),
            )
        } else {
            (
                "baseline_better",
                "interventions",
                format!(
                    "연결된 반려·결함 증가({}건 → {}건)",
                    base.linked_interventions, cand.linked_interventions
                ),
            )
        };
    }

    (
        "tie",
        "all_equal",
        "검증·되돌림·독립검수·약화·반려 5개 지표 모두 동일".to_string(),
    )
}

fn describe_condition_diff(base: &RunMeasurementSnapshot, cand: &RunMeasurementSnapshot) -> String {
    let mut parts = Vec::new();
    let b_pg = base.project_guide_sha.is_some();
    let c_pg = cand.project_guide_sha.is_some();
    if b_pg != c_pg || base.project_guide_sha != cand.project_guide_sha {
        parts.push(format!(
            "프로젝트지침 {}→{}",
            if b_pg { "ON" } else { "OFF" },
            if c_pg { "ON" } else { "OFF" }
        ));
    }
    let b_cg = base.common_guide_sha.is_some();
    let c_cg = cand.common_guide_sha.is_some();
    if b_cg != c_cg || base.common_guide_sha != cand.common_guide_sha {
        parts.push(format!(
            "공통지침 {}→{}",
            if b_cg { "ON" } else { "OFF" },
            if c_cg { "ON" } else { "OFF" }
        ));
    }
    let b_re = base.reinjected_items > 0;
    let c_re = cand.reinjected_items > 0;
    if b_re != c_re || base.reinjected_items != cand.reinjected_items {
        parts.push(format!(
            "재주입 {}건→{}건",
            base.reinjected_items, cand.reinjected_items
        ));
    }
    if base.resolved_model_id != cand.resolved_model_id {
        parts.push(format!(
            "모델 {}→{}",
            base.resolved_model_id, cand.resolved_model_id
        ));
    }
    if parts.is_empty() {
        "동일 조건".to_string()
    } else {
        parts.join(", ")
    }
}

/// Parses epoch timestamps (micros, millis, seconds) or ISO-8601 UTC dates into epoch microseconds.
pub(crate) fn parse_timestamp_micros(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<i64>() {
        if n >= 100_000_000_000_000 {
            return Some(n);
        }
        if n >= 100_000_000_000 {
            return Some(n.saturating_mul(1_000));
        }
        return Some(n.saturating_mul(1_000_000));
    }
    // ISO-8601: YYYY-MM-DD or YYYY-MM-DDTHH:MM:SS[Z]
    if s.len() >= 10 && s.as_bytes().get(4) == Some(&b'-') && s.as_bytes().get(7) == Some(&b'-') {
        let y: i64 = s[0..4].parse().ok()?;
        let m: u32 = s[5..7].parse().ok()?;
        let d: u32 = s[8..10].parse().ok()?;
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        let days = days_from_civil(y, m, d);
        let (hh, mm, ss) = if s.len() >= 19
            && matches!(s.as_bytes().get(10), Some(b'T' | b' '))
            && s.as_bytes().get(13) == Some(&b':')
            && s.as_bytes().get(16) == Some(&b':')
        {
            (
                s[11..13].parse::<i64>().ok()?,
                s[14..16].parse::<i64>().ok()?,
                s[17..19].parse::<i64>().ok()?,
            )
        } else {
            (0, 0, 0)
        };
        let secs = days * 86_400 + hh * 3_600 + mm * 60 + ss;
        return Some(secs.saturating_mul(1_000_000));
    }
    None
}

/// Howard Hinnant's civil-to-days algorithm (days since 1970-01-01).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + u64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Howard Hinnant's days-to-civil algorithm (`YYYY-MM-DD` UTC).
fn micros_to_utc_date(micros: i64) -> String {
    let secs = micros.div_euclid(1_000_000);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        append_event, EmployeeInput, FixtureMode, InterventionInput, ProjectInput, RunInput,
        TaskInput,
    };

    fn seed_project_and_task(ledger: &mut Ledger, pid: &str) -> (String, String) {
        ledger
            .init_project(ProjectInput {
                project_id: Some(pid.to_string()),
                name: format!("Project {pid}"),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: String::new(),
                objective: "Objective".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["Pass".to_string()],
            })
            .unwrap();
        let emp_id = format!("emp-{pid}");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: emp_id.clone(),
                display_name: "Worker".to_string(),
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

    fn seed_run(
        ledger: &mut Ledger,
        task_id: &str,
        emp_id: &str,
        state: &str,
        with_guide: bool,
        with_reinject: bool,
    ) -> String {
        let run = ledger
            .create_run(RunInput {
                task_id: task_id.to_string(),
                employee_id: emp_id.to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .unwrap();
        ledger
            .conn()
            .execute(
                "UPDATE runs SET state = ?1 WHERE id = ?2",
                params![state, run.id],
            )
            .unwrap();
        if with_guide {
            let tx = ledger.immediate_transaction().unwrap();
            append_event(
                &tx,
                "run",
                &run.id,
                Some(task_id),
                Some(&run.id),
                "worker_common_guide_supplied",
                "v2-core",
                json!({ "guide_sha256": "abc123" }),
            )
            .unwrap();
            tx.commit().unwrap();
        }
        if with_reinject {
            let tx = ledger.immediate_transaction().unwrap();
            append_event(
                &tx,
                "run",
                &run.id,
                Some(task_id),
                Some(&run.id),
                "worker_context_reinjected",
                "v2-core",
                json!({ "item_count": 3, "rendered_chars": 400 }),
            )
            .unwrap();
            tx.commit().unwrap();
        }
        run.id
    }

    #[test]
    fn empty_ledger_scorecard_handles_zero_safely_and_flags_insufficient_sample() {
        let ledger = Ledger::open_in_memory().unwrap();
        let sc = ledger.build_metrics_scorecard(None, None).unwrap();
        assert_eq!(sc.overall.run_count, 0);
        assert_eq!(sc.overall.verified_rate_pct, None);
        assert!(!sc.guide_comparison.sample_sufficient);
        assert!(!sc.reinjection_comparison.sample_sufficient);
        assert!(sc.guide_comparison.note_ko.contains("표본 부족"));
        assert!(sc.summary_ko.contains("① 성적"));
        assert!(sc.summary_ko.contains("② 반려·결함 추이"));
        assert!(sc.summary_ko.contains("③ 전후 비교"));
    }

    #[test]
    fn scorecard_classifies_cohorts_enforces_5_sample_guard_and_tracks_7d_intervention_trend() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (emp_id, task_id) = seed_project_and_task(&mut ledger, "p-score");

        for i in 0..5 {
            let state = if i < 3 {
                "ready_for_human_merge"
            } else {
                "failed"
            };
            seed_run(&mut ledger, &task_id, &emp_id, state, false, false);
        }
        for _ in 0..5 {
            seed_run(
                &mut ledger,
                &task_id,
                &emp_id,
                "ready_for_human_merge",
                true,
                true,
            );
        }

        let now_us = now_micros();
        let prev_ts = (now_us - 10 * MICROS_PER_DAY).to_string();
        for idx in 0..3 {
            ledger
                .record_intervention(InterventionInput {
                    project_id: "p-score".to_string(),
                    task_id: Some(task_id.clone()),
                    run_id: None,
                    kind: "rejection".to_string(),
                    issue_key: "rounding.bug".to_string(),
                    reason: format!("recent reject {idx}"),
                    actor: "ceo".to_string(),
                })
                .unwrap();
        }
        for idx in 0..4 {
            ledger
                .conn()
                .execute(
                    "INSERT INTO interventions (id, project_id, task_id, run_id, kind, issue_key, reason, actor, created_at)
                     VALUES (?1, 'p-score', ?2, NULL, 'defect', 'old.defect', ?3, 'v2-core', ?4)",
                    params![format!("iv-old-{idx}"), task_id, format!("prev {idx}"), prev_ts],
                )
                .unwrap();
        }

        let sc = ledger
            .build_metrics_scorecard(Some("p-score"), None)
            .unwrap();
        assert_eq!(sc.overall.run_count, 10);
        assert_eq!(sc.overall.verified_count, 8);
        assert_eq!(sc.overall.verified_rate_pct, Some(80.0));
        assert!(sc.guide_comparison.sample_sufficient);
        assert_eq!(sc.guide_comparison.baseline.verified_rate_pct, Some(60.0));
        assert_eq!(sc.guide_comparison.candidate.verified_rate_pct, Some(100.0));
        assert!(sc.reinjection_comparison.sample_sufficient);
        assert_eq!(sc.interventions.total, 7);
        assert_eq!(sc.interventions.trend_7d.recent_7d_count, 3);
        assert_eq!(sc.interventions.trend_7d.previous_7d_count, 4);
        assert_eq!(sc.interventions.trend_7d.direction, "improving");
        assert_eq!(
            sc.interventions.top_recurring_issues[0].issue_key,
            "old.defect"
        );
        assert!(sc.interventions.top_recurring_issues[0].machine_check_candidate);
    }

    #[test]
    fn compare_runs_ranks_by_objective_dimensions_and_records_append_only_rows() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let (emp_id, task_id) = seed_project_and_task(&mut ledger, "p-cmp");
        let (emp2, task2) = seed_project_and_task(&mut ledger, "p-other");

        let r_base = seed_run(
            &mut ledger,
            &task_id,
            &emp_id,
            "ready_for_human_merge",
            false,
            false,
        );
        let r_cand = seed_run(
            &mut ledger,
            &task_id,
            &emp_id,
            "ready_for_human_merge",
            true,
            true,
        );
        let r_other = seed_run(
            &mut ledger,
            &task2,
            &emp2,
            "ready_for_human_merge",
            false,
            false,
        );

        assert!(ledger.compare_runs(&r_base, &r_base, None).is_err());
        assert!(ledger.compare_runs(&r_base, &r_other, None).is_err());

        let tie = ledger.compare_runs(&r_base, &r_cand, Some("ab-1")).unwrap();
        assert_eq!(tie.verdict, "tie");
        assert!(tie.condition_diff_ko.contains("공통지침 OFF→ON"));
        assert!(tie.condition_diff_ko.contains("재주입 0건→3건"));

        ledger
            .conn()
            .execute(
                "INSERT INTO run_check_weakenings (id, run_id, project_id, task_id, kind, path, detail, evidence_json, created_at)
                 VALUES ('w-1', ?1, 'p-cmp', ?2, 'skipped_test', 'tests/a.py', 'added skip', '{}', '1000')",
                params![r_base, task_id],
            )
            .unwrap();
        let better = ledger
            .record_measurement_comparison(&r_base, &r_cand, Some("ab-guide-reinject"), "ceo")
            .unwrap();
        assert_eq!(better.verdict, "candidate_better");
        assert!(better.summary_ko.contains("약화 발견 감소"));

        let upd = ledger.conn().execute(
            "UPDATE measurement_comparisons SET verdict = 'tie' WHERE id = ?1",
            [&better.id],
        );
        assert!(upd.is_err());
        let del = ledger.conn().execute(
            "DELETE FROM measurement_comparisons WHERE id = ?1",
            [&better.id],
        );
        assert!(del.is_err());

        let list = ledger.list_measurement_comparisons(Some("p-cmp")).unwrap();
        assert_eq!(list.total_pairs, 1);
        assert_eq!(list.candidate_better, 1);
        assert_eq!(list.items[0].id, better.id);
    }

    #[test]
    fn timestamp_parsers_handle_micros_millis_secs_and_iso8601() {
        let iso = parse_timestamp_micros("2026-12-03T00:00:00Z").unwrap();
        assert_eq!(micros_to_utc_date(iso), "2026-12-03");
        let secs = parse_timestamp_micros("1796256000").unwrap();
        assert_eq!(micros_to_utc_date(secs), "2026-12-03");
        let ms = parse_timestamp_micros("1796256000000").unwrap();
        assert_eq!(micros_to_utc_date(ms), "2026-12-03");
        let us = parse_timestamp_micros("1796256000000000").unwrap();
        assert_eq!(micros_to_utc_date(us), "2026-12-03");
    }
}
