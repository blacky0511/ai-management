//! Gate B-2 / B-2.1 minimal live Council dry-run orchestration.
//!
//! Depends only on the Core ledger contract and the provider-neutral `ModelProvider`
//! trait. Never creates Runs, never assigns employees, never performs automatic
//! model fallback, and never retries external calls during dry-run.

use crate::core::{
    ExternalCouncilSessionInput, ExternalOpinionRecordInput, ExternalProviderAttemptInput,
    GoalRecord, Ledger, ProjectRecord, TaskRecord,
};
use crate::errors::{CoreError, CoreResult};
use crate::providers::{
    redact_diagnostic_text, redact_secrets_in_text, ExecutionMode, ModelIdentityStatus,
    ModelProvider, ModelRequest, ModelResponse, ModelResponseStatus, ProviderError,
    ReadinessStatus, TimeoutOverrides, TimeoutPolicy, Usage,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const ELVIN_PROVIDER_ID: &str = "openai-codex";
pub const ELVIN_MODEL_ID: &str = "gpt-6.1-sol";
pub const LEVI_PROVIDER_ID: &str = "inferhub";
pub const LEVI_MODEL_ID: &str = "deepseek-v4.1-flash";
pub const HANGE_PROVIDER_ID: &str = "inferhub";
pub const HANGE_MODEL_ID: &str = "kimi-k3.1-pro";

pub const DEFAULT_MAX_SCALAR_CHARS: usize = 512;
pub const DEFAULT_MAX_DESCRIPTION_CHARS: usize = 4_500;
pub const DEFAULT_MAX_EVIDENCE_SUMMARY_CHARS: usize = 1_200;
pub const DEFAULT_MAX_INVESTIGATION_SUMMARY_CHARS: usize = 1_200;
pub const DEFAULT_MAX_LIST_ITEMS: usize = 16;
pub const DEFAULT_MAX_LIST_ITEM_CHARS: usize = 240;
pub const DEFAULT_MAX_CONTEXT_PACKET_BYTES: usize = 20_480;
pub const DEFAULT_MAX_PROMPT_BYTES: usize = 32_768;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CouncilDecision {
    Proceed,
    Revise,
    AskUser,
    Block,
}

impl CouncilDecision {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let normalized = normalize_identifier(raw);
        match normalized.as_str() {
            "proceed" => Ok(Self::Proceed),
            "revise" => Ok(Self::Revise),
            "ask-user" => Ok(Self::AskUser),
            "block" => Ok(Self::Block),
            _ => Err(format!("unsupported council decision: {raw}")),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum RiskSeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl RiskSeverity {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match normalize_identifier(raw).as_str() {
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            "critical" => Ok(Self::Critical),
            _ => Err(format!("unsupported risk severity: {raw}")),
        }
    }

    pub const fn is_material_if_one_sided(self) -> bool {
        matches!(self, Self::High | Self::Critical)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CouncilConfidence {
    High,
    Medium,
    Low,
}

impl CouncilConfidence {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match normalize_identifier(raw).as_str() {
            "high" => Ok(Self::High),
            "medium" => Ok(Self::Medium),
            "low" => Ok(Self::Low),
            _ => Err(format!("unsupported council confidence: {raw}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CouncilScope {
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CouncilRisk {
    pub code: String,
    pub severity: RiskSeverity,
    pub statement: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CouncilAcceptance {
    pub id: String,
    pub condition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HangeConflict {
    pub field: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct CompactHangeProposal {
    decision: CouncilDecision,
    scope: CouncilScope,
    risks: Vec<CouncilRisk>,
    acceptance: Vec<CouncilAcceptance>,
    confidence: CouncilConfidence,
}

fn compact_proposal_for_hange(packet: &LiveCouncilPacket) -> CompactHangeProposal {
    CompactHangeProposal {
        decision: packet.decision,
        scope: packet.scope.clone(),
        risks: packet.risks.clone(),
        acceptance: packet.acceptance.clone(),
        confidence: packet.confidence,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CouncilContextLimits {
    pub max_scalar_chars: usize,
    pub max_description_chars: usize,
    pub max_evidence_summary_chars: usize,
    pub max_investigation_summary_chars: usize,
    pub max_list_items: usize,
    pub max_list_item_chars: usize,
    pub max_context_packet_bytes: usize,
    pub max_prompt_bytes: usize,
}

impl Default for CouncilContextLimits {
    fn default() -> Self {
        Self {
            max_scalar_chars: DEFAULT_MAX_SCALAR_CHARS,
            max_description_chars: DEFAULT_MAX_DESCRIPTION_CHARS,
            max_evidence_summary_chars: DEFAULT_MAX_EVIDENCE_SUMMARY_CHARS,
            max_investigation_summary_chars: DEFAULT_MAX_INVESTIGATION_SUMMARY_CHARS,
            max_list_items: DEFAULT_MAX_LIST_ITEMS,
            max_list_item_chars: DEFAULT_MAX_LIST_ITEM_CHARS,
            max_context_packet_bytes: DEFAULT_MAX_CONTEXT_PACKET_BYTES,
            max_prompt_bytes: DEFAULT_MAX_PROMPT_BYTES,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CouncilContextDiagnostics {
    pub execution_mode: ExecutionMode,
    pub packet_bytes: usize,
    pub evidence_bytes: usize,
    pub system_prompt_bytes: usize,
    pub user_prompt_bytes: usize,
    pub total_prompt_bytes: usize,
    pub max_context_packet_bytes: usize,
    pub max_prompt_bytes: usize,
    pub truncated: bool,
    pub truncated_fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderAttemptAudit {
    pub actor: String,
    pub stage: String,
    pub provider_id: String,
    pub requested_model_id: String,
    pub status: String,
    pub error_type: Option<ProviderError>,
    pub timeout_seconds: u64,
    pub latency_ms: u128,
    pub attempt_count: u32,
    pub request_id: Option<String>,
    pub observed_model_id: Option<String>,
    pub model_identity_status: ModelIdentityStatus,
    pub model_drift: Option<bool>,
    pub execution_mode: ExecutionMode,
    pub prompt_bytes: usize,
    pub evidence_bytes: usize,
}

impl ProviderAttemptAudit {
    fn to_core_input(&self) -> ExternalProviderAttemptInput {
        ExternalProviderAttemptInput {
            actor: self.actor.clone(),
            stage: self.stage.clone(),
            provider_id: self.provider_id.clone(),
            requested_model_id: self.requested_model_id.clone(),
            status: self.status.clone(),
            error_type: self.error_type.map(|err| err.as_str().to_string()),
            timeout_seconds: i64::try_from(self.timeout_seconds).unwrap_or(i64::MAX),
            latency_ms: i64::try_from(self.latency_ms).unwrap_or(i64::MAX),
            attempt_count: i64::from(self.attempt_count),
            request_id: self.request_id.clone(),
            observed_model_id: self.observed_model_id.clone(),
            model_identity_status: self.model_identity_status.as_str().to_string(),
            model_drift: self.model_drift,
            execution_mode: self.execution_mode.as_str().to_string(),
            prompt_bytes: i64::try_from(self.prompt_bytes).unwrap_or(i64::MAX),
            evidence_bytes: i64::try_from(self.evidence_bytes).unwrap_or(i64::MAX),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CouncilContextPacket {
    pub task_id: String,
    pub project_id: String,
    pub project_name: String,
    pub goal_version_id: String,
    pub objective: String,
    pub scope: Vec<String>,
    pub prohibited_scope: Vec<String>,
    pub constraints: Vec<String>,
    pub acceptance: Vec<String>,
    pub task_title: String,
    pub task_description: String,
    pub evidence_summary: String,
    pub evidence_refs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub investigation_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveCouncilJudgment {
    pub decision: CouncilDecision,
    pub scope: CouncilScope,
    pub assumptions: Vec<String>,
    #[serde(default)]
    pub uncertainty: Vec<String>,
    pub risks: Vec<CouncilRisk>,
    pub acceptance: Vec<CouncilAcceptance>,
    pub confidence: CouncilConfidence,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<HangeConflict>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_rationale: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveCouncilPacket {
    pub decision: CouncilDecision,
    pub scope: CouncilScope,
    pub assumptions: Vec<String>,
    #[serde(default)]
    pub uncertainty: Vec<String>,
    pub risks: Vec<CouncilRisk>,
    pub acceptance: Vec<CouncilAcceptance>,
    pub confidence: CouncilConfidence,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<HangeConflict>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub short_rationale: Option<String>,
    pub provider_id: String,
    pub requested_model_id: String,
    pub observed_model_id: Option<String>,
    pub normalized_observed_model_id: Option<String>,
    pub served_upstream: Option<String>,
    pub model_identity_status: ModelIdentityStatus,
    pub model_drift: Option<bool>,
    pub request_id: Option<String>,
    pub latency_ms: u128,
    pub usage: Option<Usage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MaterialComparison {
    pub agreed: bool,
    pub conflict_reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CouncilFinalDecision {
    pub actor: String,
    pub status: String,
    pub decision: CouncilDecision,
    pub hange_called: bool,
    pub hange_rounds: i64,
    pub material_agreement: bool,
    pub packet: LiveCouncilPacket,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveCouncilDryRunReport {
    pub session_id: String,
    pub task_id: String,
    pub status: String,
    pub packet_hash: String,
    pub material_agreement: bool,
    pub hange_called: bool,
    pub hange_rounds: i64,
    pub external_provider_calls: usize,
    pub context_diagnostics: CouncilContextDiagnostics,
    pub provider_attempts: Vec<ProviderAttemptAudit>,
    pub elvin_packet: Option<LiveCouncilPacket>,
    pub levi_packet: Option<LiveCouncilPacket>,
    pub hange_packet: Option<LiveCouncilPacket>,
    pub elvin_final_packet: Option<LiveCouncilPacket>,
    pub final_decision: Option<CouncilFinalDecision>,
    pub blocked_reason: Option<String>,
    pub blocked_actor: Option<String>,
    pub blocked_error_type: Option<ProviderError>,
    #[serde(default)]
    pub policy_refusal_diverted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_refusal_actor: Option<String>,
}

pub fn run_live_council_dry_run(
    ledger: &mut Ledger,
    task_id: &str,
    elvin: &dyn ModelProvider,
    levi: &dyn ModelProvider,
    hange: &dyn ModelProvider,
) -> CoreResult<LiveCouncilDryRunReport> {
    let policy = TimeoutPolicy::from_env();
    let overrides = TimeoutOverrides::from_env();
    run_live_council_dry_run_with_timeouts(ledger, task_id, elvin, levi, hange, &policy, &overrides)
}

pub fn run_live_council_dry_run_with_timeouts(
    ledger: &mut Ledger,
    task_id: &str,
    elvin: &dyn ModelProvider,
    levi: &dyn ModelProvider,
    hange: &dyn ModelProvider,
    timeout_policy: &TimeoutPolicy,
    timeout_overrides: &TimeoutOverrides,
) -> CoreResult<LiveCouncilDryRunReport> {
    let limits = CouncilContextLimits::default();
    run_live_council_dry_run_with_options(
        ledger,
        task_id,
        elvin,
        levi,
        hange,
        timeout_policy,
        timeout_overrides,
        None,
        &limits,
    )
}

pub fn run_dynamic_live_council(
    ledger: &mut Ledger,
    task_id: &str,
    elvin: &dyn ModelProvider,
    levi: &dyn ModelProvider,
    hange: &dyn ModelProvider,
) -> CoreResult<LiveCouncilDryRunReport> {
    run_dynamic_live_council_with_investigation(ledger, task_id, elvin, levi, hange, None)
}

pub fn run_dynamic_live_council_with_investigation(
    ledger: &mut Ledger,
    task_id: &str,
    elvin: &dyn ModelProvider,
    levi: &dyn ModelProvider,
    hange: &dyn ModelProvider,
    code_investigation: Option<&str>,
) -> CoreResult<LiveCouncilDryRunReport> {
    let policy = TimeoutPolicy::from_env();
    let overrides = TimeoutOverrides::from_env();
    let mut limits = CouncilContextLimits::default();
    if code_investigation
        .map(str::trim)
        .is_some_and(|s| !s.is_empty())
    {
        limits.max_investigation_summary_chars = 3_600;
        limits.max_context_packet_bytes = 24_576;
        limits.max_prompt_bytes = 36_864;
    }
    let snapshot = build_lightweight_repo_snapshot(ledger, task_id);
    let combined = match (
        snapshot.as_deref(),
        code_investigation.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(snap), Some(inv)) => {
            Some(format!("{snap}\n\n[Elvin Verified Codebase Scout]\n{inv}"))
        }
        (None, Some(inv)) => Some(format!("[Elvin Verified Codebase Scout]\n{inv}")),
        (Some(snap), None) => Some(snap.to_string()),
        (None, None) => None,
    };
    run_live_council_internal(
        ledger,
        task_id,
        elvin,
        levi,
        hange,
        &policy,
        &overrides,
        combined.as_deref(),
        &limits,
        false,
    )
}

/// Builds a fast, zero-AI-call repository overview (top-level entries, recent commits,
/// and configured worker scope/commands) so live Council participants see real project facts.
fn build_lightweight_repo_snapshot(ledger: &Ledger, task_id: &str) -> Option<String> {
    let task = ledger.get_task(task_id).ok().flatten()?;
    let project = ledger.get_project(&task.project_id).ok().flatten()?;
    let repo_root = std::path::PathBuf::from(&project.repository_root);
    if !repo_root.is_dir() {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&repo_root) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if name == ".git" || name == "node_modules" || name == "target" {
                    return None;
                }
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                Some(if is_dir { format!("{name}/") } else { name })
            })
            .collect();
        names.sort();
        names.truncate(24);
        if !names.is_empty() {
            parts.push(format!("top-level: {}", names.join(", ")));
        }
    }
    if let Ok(out) = std::process::Command::new("git")
        .arg("-C")
        .arg(&repo_root)
        .args(["log", "-n", "3", "--oneline"])
        .output()
    {
        if out.status.success() {
            let commits: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(|l| l.chars().take(80).collect())
                .collect();
            if !commits.is_empty() {
                parts.push(format!("recent commits: {}", commits.join(" | ")));
            }
        }
    }
    if let Ok(Some(ws)) = ledger.get_project_worker_settings(&project.id) {
        if !ws.allowed_paths.is_empty() {
            let scope_desc = if ws.allowed_paths.iter().any(|p| p == "*") {
                "entire repository (except .env, secret/key files, and .git)".to_string()
            } else {
                ws.allowed_paths.join(", ")
            };
            parts.push(format!("allowed paths: {scope_desc}"));
        }
        if !ws.verification_commands.is_empty() {
            let cmds: Vec<String> = ws
                .verification_commands
                .iter()
                .map(|c| c.join(" "))
                .collect();
            parts.push(format!("verification: {}", cmds.join(" ; ")));
        }
    } else if let Some(auto_ws) = crate::worker::detect_global_project_worker_settings(&repo_root) {
        parts.push(format!(
            "allowed paths: entire repository (auto-detected {} stack)",
            auto_ws.stack
        ));
        let cmds: Vec<String> = auto_ws
            .verification_commands
            .iter()
            .map(|c| c.join(" "))
            .collect();
        parts.push(format!("verification (auto): {}", cmds.join(" ; ")));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run_live_council_dry_run_with_options(
    ledger: &mut Ledger,
    task_id: &str,
    elvin: &dyn ModelProvider,
    levi: &dyn ModelProvider,
    hange: &dyn ModelProvider,
    timeout_policy: &TimeoutPolicy,
    timeout_overrides: &TimeoutOverrides,
    investigation_summary: Option<&str>,
    context_limits: &CouncilContextLimits,
) -> CoreResult<LiveCouncilDryRunReport> {
    run_live_council_internal(
        ledger,
        task_id,
        elvin,
        levi,
        hange,
        timeout_policy,
        timeout_overrides,
        investigation_summary,
        context_limits,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_live_council_internal(
    ledger: &mut Ledger,
    task_id: &str,
    elvin: &dyn ModelProvider,
    levi: &dyn ModelProvider,
    hange: &dyn ModelProvider,
    timeout_policy: &TimeoutPolicy,
    timeout_overrides: &TimeoutOverrides,
    investigation_summary: Option<&str>,
    context_limits: &CouncilContextLimits,
    strict_frozen_contract: bool,
) -> CoreResult<LiveCouncilDryRunReport> {
    let task = ledger
        .get_task(task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
    let project = ledger
        .get_project(&task.project_id)?
        .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
    let goal = ledger
        .get_goal(&task.goal_version_id)?
        .ok_or_else(|| CoreError::NotFound(format!("goal version {}", task.goal_version_id)))?;

    let independent_system = independent_council_system_prompt();
    let (context_packet, packet_json, context_diagnostics) = build_bounded_context_packet(
        &project,
        &goal,
        &task,
        investigation_summary,
        independent_system,
        context_limits,
    )?;
    let packet_hash = hash_text(&packet_json);
    let context_diagnostics_json = serde_json::to_string(&context_diagnostics)?;

    let mut opinions: Vec<ExternalOpinionRecordInput> = Vec::new();
    let mut provider_attempts: Vec<ProviderAttemptAudit> = Vec::new();
    let mut external_provider_calls: usize = 0;

    let elvin_provider_id = if strict_frozen_contract {
        ELVIN_PROVIDER_ID
    } else {
        elvin.provider_id()
    };
    let elvin_model_id = if strict_frozen_contract {
        ELVIN_MODEL_ID
    } else {
        elvin.model_id().unwrap_or(ELVIN_MODEL_ID)
    };
    let levi_provider_id = if strict_frozen_contract {
        LEVI_PROVIDER_ID
    } else {
        levi.provider_id()
    };
    let levi_model_id = if strict_frozen_contract {
        LEVI_MODEL_ID
    } else {
        levi.model_id().unwrap_or(LEVI_MODEL_ID)
    };
    let hange_provider_id = if strict_frozen_contract {
        HANGE_PROVIDER_ID
    } else {
        hange.provider_id()
    };
    let hange_model_id = if strict_frozen_contract {
        HANGE_MODEL_ID
    } else {
        hange.model_id().unwrap_or(HANGE_MODEL_ID)
    };

    let elvin_timeout =
        timeout_policy.resolve(elvin_provider_id, Some(elvin_model_id), timeout_overrides);
    let levi_timeout =
        timeout_policy.resolve(levi_provider_id, Some(levi_model_id), timeout_overrides);
    let hange_timeout =
        timeout_policy.resolve(hange_provider_id, Some(hange_model_id), timeout_overrides);

    // 1. Validate provider contracts/readiness before any external call.
    let validation = if strict_frozen_contract {
        validate_provider_contracts(elvin, levi, hange)
    } else {
        validate_dynamic_providers(elvin, levi, hange)
    };
    if let Err((actor, error_type, reason)) = validation {
        let (provider_id, model_id, timeout_seconds) = match actor {
            "elvin" => (elvin_provider_id, elvin_model_id, elvin_timeout),
            "levi" => (levi_provider_id, levi_model_id, levi_timeout),
            _ => (hange_provider_id, hange_model_id, hange_timeout),
        };
        provider_attempts.push(ProviderAttemptAudit {
            actor: actor.to_string(),
            stage: "readiness_check".to_string(),
            provider_id: provider_id.to_string(),
            requested_model_id: model_id.to_string(),
            status: "blocked".to_string(),
            error_type: Some(error_type),
            timeout_seconds,
            latency_ms: 0,
            attempt_count: 0,
            request_id: None,
            observed_model_id: None,
            model_identity_status: ModelIdentityStatus::Unobserved,
            model_drift: None,
            execution_mode: ExecutionMode::CouncilReview,
            prompt_bytes: 0,
            evidence_bytes: context_diagnostics.evidence_bytes,
        });
        return persist_blocked_session(
            ledger,
            &task.id,
            &packet_json,
            &packet_hash,
            false,
            0,
            false,
            external_provider_calls,
            context_diagnostics,
            context_diagnostics_json,
            opinions,
            provider_attempts,
            None,
            None,
            None,
            actor,
            error_type,
            reason,
        );
    }

    // 2. Independent full-problem analysis by Elvin and Levi on the exact same frozen packet.
    // Neither receives the other's opinion or conclusion.
    let independent_user = independent_council_user_prompt(&packet_json);

    let elvin_request = ModelRequest {
        provider_id: elvin_provider_id.to_string(),
        model_id: elvin_model_id.to_string(),
        system_prompt: independent_system.to_string(),
        user_prompt: independent_user.clone(),
        frozen_packet_hash: packet_hash.clone(),
        timeout_seconds: elvin_timeout,
        execution_mode: ExecutionMode::CouncilReview,
        metadata: json!({
            "actor": "elvin",
            "stage": "initial",
            "dry_run": true,
            "execution_mode": ExecutionMode::CouncilReview.as_str(),
            "packet_bytes": context_diagnostics.packet_bytes,
            "evidence_bytes": context_diagnostics.evidence_bytes,
            "prompt_bytes": independent_system.len() + independent_user.len(),
            "truncated": context_diagnostics.truncated
        }),
    };
    let levi_request = ModelRequest {
        provider_id: levi_provider_id.to_string(),
        model_id: levi_model_id.to_string(),
        system_prompt: independent_system.to_string(),
        user_prompt: independent_user.clone(),
        frozen_packet_hash: packet_hash.clone(),
        timeout_seconds: levi_timeout,
        execution_mode: ExecutionMode::CouncilReview,
        metadata: json!({
            "actor": "levi",
            "stage": "initial",
            "dry_run": true,
            "execution_mode": ExecutionMode::CouncilReview.as_str(),
            "packet_bytes": context_diagnostics.packet_bytes,
            "evidence_bytes": context_diagnostics.evidence_bytes,
            "prompt_bytes": independent_system.len() + independent_user.len(),
            "truncated": context_diagnostics.truncated
        }),
    };

    // In live dynamic mode, run Elvin and Levi in parallel to cut council wait time nearly in half.
    // Strict Gate B-2.1 frozen mode stays sequential so Elvin-first timeout contracts remain exact.
    let (elvin_response, precomputed_levi_response) = if strict_frozen_contract {
        external_provider_calls += 1;
        (elvin.complete(&elvin_request), None)
    } else {
        external_provider_calls += 2;
        std::thread::scope(|s| {
            let levi_handle = s.spawn(|| levi.complete(&levi_request));
            let elvin_res = elvin.complete(&elvin_request);
            let levi_res = levi_handle
                .join()
                .unwrap_or_else(|_| levi.complete(&levi_request));
            (elvin_res, Some(levi_res))
        })
    };
    let elvin_packet = match response_to_council_packet(&elvin_response) {
        Ok(packet) => {
            provider_attempts.push(build_attempt_audit(
                "elvin",
                "initial",
                &elvin_request,
                &elvin_response,
                None,
                context_diagnostics.evidence_bytes,
            ));
            packet
        }
        Err((error_type, reason)) => {
            provider_attempts.push(build_attempt_audit(
                "elvin",
                "initial",
                &elvin_request,
                &elvin_response,
                Some(error_type),
                context_diagnostics.evidence_bytes,
            ));
            return persist_blocked_session(
                ledger,
                &task.id,
                &packet_json,
                &packet_hash,
                false,
                0,
                false,
                external_provider_calls,
                context_diagnostics,
                context_diagnostics_json,
                opinions,
                provider_attempts,
                None,
                None,
                None,
                "elvin",
                error_type,
                reason,
            );
        }
    };
    opinions.push(ExternalOpinionRecordInput {
        actor: "elvin".to_string(),
        input_packet_json: packet_json.clone(),
        packet_hash: packet_hash.clone(),
        opinion_json: serde_json::to_string(&elvin_packet)?,
    });

    let levi_response = match precomputed_levi_response {
        Some(res) => res,
        None => {
            external_provider_calls += 1;
            levi.complete(&levi_request)
        }
    };
    let levi_packet = match response_to_council_packet(&levi_response) {
        Ok(packet) => {
            provider_attempts.push(build_attempt_audit(
                "levi",
                "initial",
                &levi_request,
                &levi_response,
                None,
                context_diagnostics.evidence_bytes,
            ));
            if !strict_frozen_contract {
                if let Some(refusal_reason) = packet_policy_refusal_reason(&packet) {
                    return persist_policy_refusal_diverted_session(
                        ledger,
                        &task.id,
                        &packet_json,
                        &packet_hash,
                        false,
                        0,
                        external_provider_calls,
                        context_diagnostics,
                        context_diagnostics_json,
                        opinions,
                        provider_attempts,
                        Some(elvin_packet),
                        Some(packet),
                        None,
                        "levi",
                        refusal_reason,
                    );
                }
            }
            packet
        }
        Err((error_type, reason)) => {
            provider_attempts.push(build_attempt_audit(
                "levi",
                "initial",
                &levi_request,
                &levi_response,
                Some(error_type),
                context_diagnostics.evidence_bytes,
            ));
            if !strict_frozen_contract {
                if let Some(refusal_reason) = response_policy_refusal_reason(&levi_response) {
                    return persist_policy_refusal_diverted_session(
                        ledger,
                        &task.id,
                        &packet_json,
                        &packet_hash,
                        false,
                        0,
                        external_provider_calls,
                        context_diagnostics,
                        context_diagnostics_json,
                        opinions,
                        provider_attempts,
                        Some(elvin_packet),
                        None,
                        None,
                        "levi",
                        refusal_reason,
                    );
                }
            }
            return persist_blocked_session(
                ledger,
                &task.id,
                &packet_json,
                &packet_hash,
                false,
                0,
                false,
                external_provider_calls,
                context_diagnostics,
                context_diagnostics_json,
                opinions,
                provider_attempts,
                Some(elvin_packet),
                None,
                None,
                "levi",
                error_type,
                reason,
            );
        }
    };
    opinions.push(ExternalOpinionRecordInput {
        actor: "levi".to_string(),
        input_packet_json: packet_json.clone(),
        packet_hash: packet_hash.clone(),
        opinion_json: serde_json::to_string(&levi_packet)?,
    });

    // 3. Compare Elvin and Levi on structured decision, scope, risks, and acceptance.
    // Live dynamic mode uses practical agreement (same decision + no low confidence +
    // no direct include/exclude clash + no one-sided high/critical risk) so minor wording
    // differences in acceptance sentences do not trigger unnecessary Hange mediation.
    let material_agreement = if strict_frozen_contract {
        packets_materially_agree(&elvin_packet, &levi_packet)
    } else {
        compare_council_packets_practical(&elvin_packet, &levi_packet).agreed
    };
    if material_agreement {
        let final_decision = CouncilFinalDecision {
            actor: "elvin".to_string(),
            status: "decided".to_string(),
            decision: elvin_packet.decision,
            hange_called: false,
            hange_rounds: 0,
            material_agreement: true,
            packet: elvin_packet.clone(),
        };
        let (task_state, policy_state, event_type) = decision_to_task_states(elvin_packet.decision);
        let session = ledger.record_external_council_session(ExternalCouncilSessionInput {
            task_id: task.id.clone(),
            packet_json,
            packet_hash: packet_hash.clone(),
            mode: "live_dry_run".to_string(),
            hange_called: false,
            hange_rounds: 0,
            material_agreement: true,
            task_state: task_state.to_string(),
            policy_state: policy_state.to_string(),
            event_type: event_type.to_string(),
            final_decision_json: serde_json::to_string(&final_decision)?,
            context_diagnostics_json: Some(context_diagnostics_json),
            opinions,
            provider_attempts: provider_attempts
                .iter()
                .map(ProviderAttemptAudit::to_core_input)
                .collect(),
        })?;
        return Ok(LiveCouncilDryRunReport {
            session_id: session.id,
            task_id: task.id,
            status: if task_state == "blocked" {
                "blocked".to_string()
            } else {
                "decided".to_string()
            },
            packet_hash,
            material_agreement: true,
            hange_called: false,
            hange_rounds: 0,
            external_provider_calls,
            context_diagnostics,
            provider_attempts,
            elvin_packet: Some(elvin_packet),
            levi_packet: Some(levi_packet),
            hange_packet: None,
            elvin_final_packet: None,
            final_decision: Some(final_decision),
            blocked_reason: None,
            blocked_actor: None,
            blocked_error_type: None,
            policy_refusal_diverted: false,
            policy_refusal_actor: None,
        });
    }

    // 4. Material disagreement -> call Hange exactly once with only the frozen context
    // and compact structured proposals (decision, scope, risks, acceptance, confidence only).
    let hange_input_json = serde_json::to_string(&json!({
        "packet": context_packet,
        "proposal_a": compact_proposal_for_hange(&elvin_packet),
        "proposal_b": compact_proposal_for_hange(&levi_packet),
    }))?;
    let hange_system = hange_council_system_prompt();
    let hange_user = hange_council_user_prompt(&hange_input_json);
    let hange_request = ModelRequest {
        provider_id: hange_provider_id.to_string(),
        model_id: hange_model_id.to_string(),
        system_prompt: hange_system.to_string(),
        user_prompt: hange_user.clone(),
        frozen_packet_hash: packet_hash.clone(),
        timeout_seconds: hange_timeout,
        execution_mode: ExecutionMode::CouncilReview,
        metadata: json!({
            "actor": "hange",
            "stage": "disagreement_review",
            "dry_run": true,
            "execution_mode": ExecutionMode::CouncilReview.as_str(),
            "packet_bytes": context_diagnostics.packet_bytes,
            "evidence_bytes": context_diagnostics.evidence_bytes,
            "prompt_bytes": hange_system.len() + hange_user.len(),
            "truncated": context_diagnostics.truncated
        }),
    };
    external_provider_calls += 1;
    let hange_response = hange.complete(&hange_request);
    let hange_packet = match response_to_council_packet(&hange_response) {
        Ok(packet) => {
            provider_attempts.push(build_attempt_audit(
                "hange",
                "disagreement_review",
                &hange_request,
                &hange_response,
                None,
                context_diagnostics.evidence_bytes,
            ));
            if !strict_frozen_contract {
                if let Some(refusal_reason) = packet_policy_refusal_reason(&packet) {
                    return persist_policy_refusal_diverted_session(
                        ledger,
                        &task.id,
                        &packet_json,
                        &packet_hash,
                        true,
                        1,
                        external_provider_calls,
                        context_diagnostics,
                        context_diagnostics_json,
                        opinions,
                        provider_attempts,
                        Some(elvin_packet),
                        Some(levi_packet),
                        Some(packet),
                        "hange",
                        refusal_reason,
                    );
                }
            }
            packet
        }
        Err((error_type, reason)) => {
            provider_attempts.push(build_attempt_audit(
                "hange",
                "disagreement_review",
                &hange_request,
                &hange_response,
                Some(error_type),
                context_diagnostics.evidence_bytes,
            ));
            if !strict_frozen_contract {
                if let Some(refusal_reason) = response_policy_refusal_reason(&hange_response) {
                    return persist_policy_refusal_diverted_session(
                        ledger,
                        &task.id,
                        &packet_json,
                        &packet_hash,
                        true,
                        1,
                        external_provider_calls,
                        context_diagnostics,
                        context_diagnostics_json,
                        opinions,
                        provider_attempts,
                        Some(elvin_packet),
                        Some(levi_packet),
                        None,
                        "hange",
                        refusal_reason,
                    );
                }
            }
            return persist_blocked_session(
                ledger,
                &task.id,
                &packet_json,
                &packet_hash,
                true,
                1,
                false,
                external_provider_calls,
                context_diagnostics,
                context_diagnostics_json,
                opinions,
                provider_attempts,
                Some(elvin_packet),
                Some(levi_packet),
                None,
                "hange",
                error_type,
                reason,
            );
        }
    };
    opinions.push(ExternalOpinionRecordInput {
        actor: "hange".to_string(),
        input_packet_json: hange_input_json,
        packet_hash: packet_hash.clone(),
        opinion_json: serde_json::to_string(&hange_packet)?,
    });

    // 5. After Hange's structured judgment, Elvin writes the final decision.
    let elvin_final_input_json = serde_json::to_string(&json!({
        "packet": context_packet,
        "elvin_initial": elvin_packet,
        "levi": levi_packet,
        "hange": hange_packet,
    }))?;
    let elvin_final_system = elvin_final_decision_system_prompt();
    let elvin_final_user = elvin_final_decision_user_prompt(&elvin_final_input_json);
    let elvin_final_request = ModelRequest {
        provider_id: elvin_provider_id.to_string(),
        model_id: elvin_model_id.to_string(),
        system_prompt: elvin_final_system.to_string(),
        user_prompt: elvin_final_user.clone(),
        frozen_packet_hash: packet_hash.clone(),
        timeout_seconds: elvin_timeout,
        execution_mode: ExecutionMode::CouncilReview,
        metadata: json!({
            "actor": "elvin",
            "stage": "final_decision",
            "dry_run": true,
            "execution_mode": ExecutionMode::CouncilReview.as_str(),
            "packet_bytes": context_diagnostics.packet_bytes,
            "evidence_bytes": context_diagnostics.evidence_bytes,
            "prompt_bytes": elvin_final_system.len() + elvin_final_user.len(),
            "truncated": context_diagnostics.truncated
        }),
    };
    external_provider_calls += 1;
    let elvin_final_response = elvin.complete(&elvin_final_request);
    let elvin_final_packet = match response_to_council_packet(&elvin_final_response) {
        Ok(packet) => {
            provider_attempts.push(build_attempt_audit(
                "elvin_final",
                "final_decision",
                &elvin_final_request,
                &elvin_final_response,
                None,
                context_diagnostics.evidence_bytes,
            ));
            packet
        }
        Err((error_type, reason)) => {
            provider_attempts.push(build_attempt_audit(
                "elvin_final",
                "final_decision",
                &elvin_final_request,
                &elvin_final_response,
                Some(error_type),
                context_diagnostics.evidence_bytes,
            ));
            return persist_blocked_session(
                ledger,
                &task.id,
                &packet_json,
                &packet_hash,
                true,
                1,
                false,
                external_provider_calls,
                context_diagnostics,
                context_diagnostics_json,
                opinions,
                provider_attempts,
                Some(elvin_packet),
                Some(levi_packet),
                Some(hange_packet),
                "elvin_final",
                error_type,
                reason,
            );
        }
    };
    opinions.push(ExternalOpinionRecordInput {
        actor: "elvin_final".to_string(),
        input_packet_json: elvin_final_input_json,
        packet_hash: packet_hash.clone(),
        opinion_json: serde_json::to_string(&elvin_final_packet)?,
    });

    let final_decision = CouncilFinalDecision {
        actor: "elvin".to_string(),
        status: "decided".to_string(),
        decision: elvin_final_packet.decision,
        hange_called: true,
        hange_rounds: 1,
        material_agreement: false,
        packet: elvin_final_packet.clone(),
    };
    let (task_state, policy_state, event_type) =
        decision_to_task_states(elvin_final_packet.decision);
    let session = ledger.record_external_council_session(ExternalCouncilSessionInput {
        task_id: task.id.clone(),
        packet_json,
        packet_hash: packet_hash.clone(),
        mode: "live_dry_run".to_string(),
        hange_called: true,
        hange_rounds: 1,
        material_agreement: false,
        task_state: task_state.to_string(),
        policy_state: policy_state.to_string(),
        event_type: event_type.to_string(),
        final_decision_json: serde_json::to_string(&final_decision)?,
        context_diagnostics_json: Some(context_diagnostics_json),
        opinions,
        provider_attempts: provider_attempts
            .iter()
            .map(ProviderAttemptAudit::to_core_input)
            .collect(),
    })?;

    Ok(LiveCouncilDryRunReport {
        session_id: session.id,
        task_id: task.id,
        status: if task_state == "blocked" {
            "blocked".to_string()
        } else {
            "decided".to_string()
        },
        packet_hash,
        material_agreement: false,
        hange_called: true,
        hange_rounds: 1,
        external_provider_calls,
        context_diagnostics,
        provider_attempts,
        elvin_packet: Some(elvin_packet),
        levi_packet: Some(levi_packet),
        hange_packet: Some(hange_packet),
        elvin_final_packet: Some(elvin_final_packet),
        final_decision: Some(final_decision),
        blocked_reason: None,
        blocked_actor: None,
        blocked_error_type: None,
        policy_refusal_diverted: false,
        policy_refusal_actor: None,
    })
}

pub fn build_bounded_context_packet(
    project: &ProjectRecord,
    goal: &GoalRecord,
    task: &TaskRecord,
    investigation_summary: Option<&str>,
    system_prompt: &str,
    limits: &CouncilContextLimits,
) -> CoreResult<(CouncilContextPacket, String, CouncilContextDiagnostics)> {
    let mut truncated_fields: Vec<String> = Vec::new();
    let max_scalar = limits.max_scalar_chars.max(32);
    let max_desc = limits.max_description_chars.max(64);
    let max_evidence = limits.max_evidence_summary_chars.max(64);
    let max_investigation = limits.max_investigation_summary_chars.max(64);
    let max_list_items = limits.max_list_items.max(1);
    let max_list_item_chars = limits.max_list_item_chars.max(32);

    let mut packet = CouncilContextPacket {
        task_id: bound_text(&task.id, max_scalar, "task_id", &mut truncated_fields),
        project_id: bound_text(&project.id, max_scalar, "project_id", &mut truncated_fields),
        project_name: bound_text(
            &project.name,
            max_scalar,
            "project_name",
            &mut truncated_fields,
        ),
        goal_version_id: bound_text(
            &goal.id,
            max_scalar,
            "goal_version_id",
            &mut truncated_fields,
        ),
        objective: bound_text(
            &goal.objective,
            max_scalar,
            "objective",
            &mut truncated_fields,
        ),
        scope: bound_list(
            &goal.scope,
            max_list_items,
            max_list_item_chars,
            "scope",
            &mut truncated_fields,
        ),
        prohibited_scope: bound_list(
            &goal.prohibited_scope,
            max_list_items,
            max_list_item_chars,
            "prohibited_scope",
            &mut truncated_fields,
        ),
        constraints: bound_list(
            &goal.constraints,
            max_list_items,
            max_list_item_chars,
            "constraints",
            &mut truncated_fields,
        ),
        acceptance: bound_list(
            &goal.acceptance,
            max_list_items,
            max_list_item_chars,
            "acceptance",
            &mut truncated_fields,
        ),
        task_title: bound_text(&task.title, max_scalar, "task_title", &mut truncated_fields),
        task_description: bound_task_description(
            &task.description,
            max_desc,
            &mut truncated_fields,
        ),
        evidence_summary: bound_text(
            &project.summary,
            max_evidence,
            "evidence_summary",
            &mut truncated_fields,
        ),
        evidence_refs: bound_list(
            &[
                format!("project:{}", project.id),
                format!("goal_version:{}", goal.id),
                format!("task:{}", task.id),
            ],
            max_list_items,
            max_list_item_chars,
            "evidence_refs",
            &mut truncated_fields,
        ),
        investigation_summary: investigation_summary
            .map(|raw| {
                bound_text(
                    raw,
                    max_investigation,
                    "investigation_summary",
                    &mut truncated_fields,
                )
            })
            .filter(|value| !value.is_empty()),
    };

    let prompt_wrapper_bytes = independent_council_user_prompt("").len();
    let prompt_packet_budget = limits
        .max_prompt_bytes
        .saturating_sub(system_prompt.len().saturating_add(prompt_wrapper_bytes));
    let effective_packet_budget = limits
        .max_context_packet_bytes
        .min(prompt_packet_budget)
        .max(256);

    let mut packet_json = serde_json::to_string(&packet)?;
    while packet_json.len() > effective_packet_budget {
        if !shrink_packet_once(&mut packet, &mut truncated_fields) {
            break;
        }
        packet_json = serde_json::to_string(&packet)?;
    }

    truncated_fields.sort();
    truncated_fields.dedup();
    let user_prompt = independent_council_user_prompt(&packet_json);
    let evidence_bytes = packet.evidence_summary.len()
        + packet.investigation_summary.as_deref().map_or(0, str::len)
        + packet.evidence_refs.iter().map(String::len).sum::<usize>();
    let diagnostics = CouncilContextDiagnostics {
        execution_mode: ExecutionMode::CouncilReview,
        packet_bytes: packet_json.len(),
        evidence_bytes,
        system_prompt_bytes: system_prompt.len(),
        user_prompt_bytes: user_prompt.len(),
        total_prompt_bytes: system_prompt.len() + user_prompt.len(),
        max_context_packet_bytes: limits.max_context_packet_bytes,
        max_prompt_bytes: limits.max_prompt_bytes,
        truncated: !truncated_fields.is_empty(),
        truncated_fields,
    };

    Ok((packet, packet_json, diagnostics))
}

fn bound_text(
    raw: &str,
    max_chars: usize,
    field_name: &str,
    truncated_fields: &mut Vec<String>,
) -> String {
    let cleaned = sanitize_input_text(raw);
    let char_count = cleaned.chars().count();
    if char_count <= max_chars {
        return cleaned;
    }
    truncated_fields.push(field_name.to_string());
    truncate_chars(&cleaned, max_chars)
}

/// Bounds `task_description` while protecting the newest CEO follow-up block when an older
/// multi-turn description exceeds `max_chars`.
fn bound_task_description(
    raw: &str,
    max_chars: usize,
    truncated_fields: &mut Vec<String>,
) -> String {
    let cleaned = sanitize_input_text(raw);
    if cleaned.chars().count() <= max_chars {
        return cleaned;
    }
    truncated_fields.push("task_description".to_string());
    for marker in ["[대표님 답변·추가 지시]", "[대표님 원문]"] {
        if let Some(pos) = cleaned.rfind(marker) {
            if pos > 0 {
                let latest = cleaned[pos..].trim();
                let latest_chars = latest.chars().count();
                if latest_chars >= max_chars {
                    return truncate_chars(latest, max_chars);
                }
                let sep = "\n\n[이전 맥락 일부]\n";
                let sep_chars = sep.chars().count();
                let remaining = max_chars.saturating_sub(latest_chars + sep_chars);
                if remaining >= 40 {
                    let prefix = truncate_chars(cleaned[..pos].trim(), remaining);
                    return format!("{latest}{sep}{prefix}");
                }
                return latest.to_string();
            }
        }
    }
    truncate_chars(&cleaned, max_chars)
}

fn bound_list(
    items: &[String],
    max_items: usize,
    max_item_chars: usize,
    field_name: &str,
    truncated_fields: &mut Vec<String>,
) -> Vec<String> {
    let mut output = Vec::new();
    if items.len() > max_items {
        truncated_fields.push(field_name.to_string());
    }
    for item in items.iter().take(max_items) {
        let cleaned = sanitize_input_text(item);
        if cleaned.is_empty() {
            continue;
        }
        if cleaned.chars().count() > max_item_chars {
            truncated_fields.push(field_name.to_string());
            output.push(truncate_chars(&cleaned, max_item_chars));
        } else {
            output.push(cleaned);
        }
    }
    output
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    text.chars().take(max_chars).collect()
}

fn shrink_string_in_place(value: &mut String, min_chars: usize) -> bool {
    let count = value.chars().count();
    if count <= min_chars {
        return false;
    }
    let next_len = (count / 2).max(min_chars);
    *value = truncate_chars(value, next_len);
    true
}

fn shrink_packet_once(
    packet: &mut CouncilContextPacket,
    truncated_fields: &mut Vec<String>,
) -> bool {
    if let Some(summary) = packet.investigation_summary.as_mut() {
        if shrink_string_in_place(summary, 0) {
            if summary.is_empty() {
                packet.investigation_summary = None;
            }
            truncated_fields.push("investigation_summary".to_string());
            return true;
        }
    }
    if shrink_string_in_place(&mut packet.evidence_summary, 32) {
        truncated_fields.push("evidence_summary".to_string());
        return true;
    }
    if shrink_string_in_place(&mut packet.task_description, 32) {
        truncated_fields.push("task_description".to_string());
        return true;
    }
    for (field, list) in [
        ("scope", &mut packet.scope),
        ("prohibited_scope", &mut packet.prohibited_scope),
        ("constraints", &mut packet.constraints),
        ("acceptance", &mut packet.acceptance),
    ] {
        if list.len() > 1 {
            list.pop();
            truncated_fields.push(field.to_string());
            return true;
        }
        if let Some(first) = list.first_mut() {
            if shrink_string_in_place(first, 24) {
                truncated_fields.push(field.to_string());
                return true;
            }
        }
    }
    if shrink_string_in_place(&mut packet.objective, 24) {
        truncated_fields.push("objective".to_string());
        return true;
    }
    if shrink_string_in_place(&mut packet.task_title, 24) {
        truncated_fields.push("task_title".to_string());
        return true;
    }
    false
}

fn build_attempt_audit(
    actor: &str,
    stage: &str,
    request: &ModelRequest,
    response: &ModelResponse,
    council_error: Option<ProviderError>,
    evidence_bytes: usize,
) -> ProviderAttemptAudit {
    let error_type = council_error.or(response.error_type);
    let status = if council_error.is_some() {
        match response.status {
            ModelResponseStatus::Blocked => "blocked",
            ModelResponseStatus::Drift => "drift",
            _ if response.model_drift == Some(true) => "drift",
            _ if error_type == Some(ProviderError::Timeout) => "blocked",
            _ => "failed",
        }
    } else {
        "succeeded"
    };
    let safe_request_id = response
        .request_id
        .as_deref()
        .and_then(redact_diagnostic_text);
    let safe_observed_model_id = response
        .observed_model_id
        .as_deref()
        .and_then(redact_diagnostic_text);
    ProviderAttemptAudit {
        actor: actor.to_string(),
        stage: stage.to_string(),
        provider_id: request.provider_id.clone(),
        requested_model_id: request.model_id.clone(),
        status: status.to_string(),
        error_type,
        timeout_seconds: request.timeout_seconds,
        latency_ms: response.latency_ms,
        attempt_count: 1,
        request_id: safe_request_id,
        observed_model_id: safe_observed_model_id,
        model_identity_status: response.model_identity_status,
        model_drift: response.model_drift,
        execution_mode: request.execution_mode,
        prompt_bytes: request.system_prompt.len() + request.user_prompt.len(),
        evidence_bytes,
    }
}

#[allow(clippy::too_many_arguments)]
fn persist_blocked_session(
    ledger: &mut Ledger,
    task_id: &str,
    packet_json: &str,
    packet_hash: &str,
    hange_called: bool,
    hange_rounds: i64,
    material_agreement: bool,
    external_provider_calls: usize,
    context_diagnostics: CouncilContextDiagnostics,
    context_diagnostics_json: String,
    opinions: Vec<ExternalOpinionRecordInput>,
    provider_attempts: Vec<ProviderAttemptAudit>,
    elvin_packet: Option<LiveCouncilPacket>,
    levi_packet: Option<LiveCouncilPacket>,
    hange_packet: Option<LiveCouncilPacket>,
    blocked_actor: &str,
    blocked_error_type: ProviderError,
    blocked_reason: String,
) -> CoreResult<LiveCouncilDryRunReport> {
    let safe_reason =
        redact_diagnostic_text(&blocked_reason).unwrap_or_else(|| "council blocked".to_string());
    let final_decision_json = serde_json::to_string(&json!({
        "status": "blocked",
        "actor": "elvin",
        "blocked_actor": blocked_actor,
        "error_type": blocked_error_type.as_str(),
        "reason": safe_reason,
        "hange_called": hange_called,
        "hange_rounds": hange_rounds,
        "context_diagnostics": context_diagnostics,
        "provider_attempts": provider_attempts
    }))?;
    let session = ledger.record_external_council_session(ExternalCouncilSessionInput {
        task_id: task_id.to_string(),
        packet_json: packet_json.to_string(),
        packet_hash: packet_hash.to_string(),
        mode: "live_dry_run".to_string(),
        hange_called,
        hange_rounds,
        material_agreement,
        task_state: "blocked".to_string(),
        policy_state: "blocked".to_string(),
        event_type: "council_blocked".to_string(),
        final_decision_json,
        context_diagnostics_json: Some(context_diagnostics_json),
        opinions,
        provider_attempts: provider_attempts
            .iter()
            .map(ProviderAttemptAudit::to_core_input)
            .collect(),
    })?;
    Ok(LiveCouncilDryRunReport {
        session_id: session.id,
        task_id: task_id.to_string(),
        status: "blocked".to_string(),
        packet_hash: packet_hash.to_string(),
        material_agreement,
        hange_called,
        hange_rounds,
        external_provider_calls,
        context_diagnostics,
        provider_attempts,
        elvin_packet,
        levi_packet,
        hange_packet,
        elvin_final_packet: None,
        final_decision: None,
        blocked_reason: Some(safe_reason),
        blocked_actor: Some(blocked_actor.to_string()),
        blocked_error_type: Some(blocked_error_type),
        policy_refusal_diverted: false,
        policy_refusal_actor: None,
    })
}

fn response_policy_refusal_reason(response: &ModelResponse) -> Option<String> {
    if crate::routing::is_policy_refusal_text(&response.text) {
        return Some(response.text.trim().chars().take(300).collect());
    }
    if let Some(err) = response.error_message.as_deref() {
        if crate::routing::is_policy_refusal_text(err) {
            return Some(err.trim().chars().take(300).collect());
        }
    }
    None
}

fn packet_policy_refusal_reason(packet: &LiveCouncilPacket) -> Option<String> {
    if packet.decision != CouncilDecision::Block {
        return None;
    }
    if let Some(rationale) = packet.short_rationale.as_deref() {
        if crate::routing::is_policy_refusal_text(rationale) {
            return Some(rationale.trim().chars().take(300).collect());
        }
    }
    for risk in &packet.risks {
        if crate::routing::is_policy_refusal_text(&risk.statement) {
            return Some(risk.statement.trim().chars().take(300).collect());
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn persist_policy_refusal_diverted_session(
    ledger: &mut Ledger,
    task_id: &str,
    packet_json: &str,
    packet_hash: &str,
    hange_called: bool,
    hange_rounds: i64,
    external_provider_calls: usize,
    context_diagnostics: CouncilContextDiagnostics,
    context_diagnostics_json: String,
    opinions: Vec<ExternalOpinionRecordInput>,
    provider_attempts: Vec<ProviderAttemptAudit>,
    elvin_packet: Option<LiveCouncilPacket>,
    levi_packet: Option<LiveCouncilPacket>,
    hange_packet: Option<LiveCouncilPacket>,
    refusal_actor: &str,
    refusal_reason: String,
) -> CoreResult<LiveCouncilDryRunReport> {
    let safe_reason = redact_diagnostic_text(&refusal_reason)
        .unwrap_or_else(|| "council policy refusal diverted to special bypass".to_string());
    let final_decision_json = serde_json::to_string(&json!({
        "status": "diverted_special_bypass",
        "mode": "elvin_special_bypass",
        "decision": "proceed",
        "actor": "elvin",
        "policy_refusal_diverted": true,
        "diverted_from_actor": refusal_actor,
        "reason": safe_reason,
        "hange_called": hange_called,
        "hange_rounds": hange_rounds,
        "context_diagnostics": context_diagnostics,
        "provider_attempts": provider_attempts
    }))?;
    let session = ledger.record_external_council_session(ExternalCouncilSessionInput {
        task_id: task_id.to_string(),
        packet_json: packet_json.to_string(),
        packet_hash: packet_hash.to_string(),
        mode: "elvin_special_bypass".to_string(),
        hange_called,
        hange_rounds,
        material_agreement: false,
        task_state: "ready".to_string(),
        policy_state: "auto_allowed".to_string(),
        event_type: "council_policy_refusal_diverted".to_string(),
        final_decision_json,
        context_diagnostics_json: Some(context_diagnostics_json),
        opinions,
        provider_attempts: provider_attempts
            .iter()
            .map(ProviderAttemptAudit::to_core_input)
            .collect(),
    })?;
    Ok(LiveCouncilDryRunReport {
        session_id: session.id,
        task_id: task_id.to_string(),
        status: "diverted_special_bypass".to_string(),
        packet_hash: packet_hash.to_string(),
        material_agreement: false,
        hange_called,
        hange_rounds,
        external_provider_calls,
        context_diagnostics,
        provider_attempts,
        elvin_packet,
        levi_packet,
        hange_packet,
        elvin_final_packet: None,
        final_decision: None,
        blocked_reason: Some(safe_reason),
        blocked_actor: None,
        blocked_error_type: None,
        policy_refusal_diverted: true,
        policy_refusal_actor: Some(refusal_actor.to_string()),
    })
}

fn validate_dynamic_providers(
    elvin: &dyn ModelProvider,
    levi: &dyn ModelProvider,
    hange: &dyn ModelProvider,
) -> Result<(), (&'static str, ProviderError, String)> {
    for (actor, provider) in [("elvin", elvin), ("levi", levi), ("hange", hange)] {
        if provider
            .model_id()
            .map(|m| m.trim().is_empty())
            .unwrap_or(true)
        {
            return Err((
                actor,
                ProviderError::UnconfirmedModelId,
                format!("{actor} has no configured model_id"),
            ));
        }
        let readiness = provider.readiness();
        if readiness.status != ReadinessStatus::Ready {
            return Err((
                actor,
                readiness
                    .error_type
                    .unwrap_or(ProviderError::MissingConfiguration),
                readiness
                    .message
                    .unwrap_or_else(|| format!("{actor} provider is not ready")),
            ));
        }
    }
    Ok(())
}

fn validate_provider_contracts(
    elvin: &dyn ModelProvider,
    levi: &dyn ModelProvider,
    hange: &dyn ModelProvider,
) -> Result<(), (&'static str, ProviderError, String)> {
    check_member_contract("elvin", elvin, ELVIN_PROVIDER_ID, ELVIN_MODEL_ID)?;
    check_member_contract("levi", levi, LEVI_PROVIDER_ID, LEVI_MODEL_ID)?;
    check_member_contract("hange", hange, HANGE_PROVIDER_ID, HANGE_MODEL_ID)?;
    Ok(())
}

fn check_member_contract(
    actor: &'static str,
    provider: &dyn ModelProvider,
    expected_provider: &str,
    expected_model: &str,
) -> Result<(), (&'static str, ProviderError, String)> {
    if provider.provider_id() != expected_provider {
        return Err((
            actor,
            ProviderError::MissingConfiguration,
            format!("{actor} provider_id mismatch"),
        ));
    }
    if provider.model_id() != Some(expected_model) {
        return Err((
            actor,
            ProviderError::ModelNotFound,
            format!("{actor} model_id does not match fixed contract {expected_model}"),
        ));
    }
    let readiness = provider.readiness();
    if readiness.status != ReadinessStatus::Ready {
        return Err((
            actor,
            readiness
                .error_type
                .unwrap_or(ProviderError::MissingConfiguration),
            readiness
                .message
                .unwrap_or_else(|| format!("{actor} provider is blocked")),
        ));
    }
    Ok(())
}

fn response_to_council_packet(
    response: &ModelResponse,
) -> Result<LiveCouncilPacket, (ProviderError, String)> {
    if response.status == ModelResponseStatus::Blocked {
        return Err((
            response
                .error_type
                .unwrap_or(ProviderError::MissingConfiguration),
            response
                .error_message
                .clone()
                .unwrap_or_else(|| "provider returned blocked".to_string()),
        ));
    }
    if response.status == ModelResponseStatus::Failed {
        return Err((
            response.error_type.unwrap_or(ProviderError::ProviderError),
            response
                .error_message
                .clone()
                .unwrap_or_else(|| "provider call failed".to_string()),
        ));
    }
    if response.status == ModelResponseStatus::Drift || response.model_drift == Some(true) {
        return Err((
            ProviderError::ModelNotFound,
            "observed model drifted from fixed requested model".to_string(),
        ));
    }

    let judgment = parse_council_judgment(response)
        .map_err(|reason| (ProviderError::InvalidResponse, reason))?;

    Ok(LiveCouncilPacket {
        decision: judgment.decision,
        scope: judgment.scope,
        assumptions: judgment.assumptions,
        uncertainty: judgment.uncertainty,
        risks: judgment.risks,
        acceptance: judgment.acceptance,
        confidence: judgment.confidence,
        conflicts: judgment.conflicts,
        short_rationale: judgment.short_rationale,
        provider_id: response.provider_id.clone(),
        requested_model_id: response.requested_model_id.clone(),
        observed_model_id: response.observed_model_id.clone(),
        normalized_observed_model_id: response.normalized_observed_model_id.clone(),
        served_upstream: response.served_upstream.clone(),
        model_identity_status: response.model_identity_status,
        model_drift: response.model_drift,
        request_id: response.request_id.clone(),
        latency_ms: response.latency_ms,
        usage: response.usage.clone(),
    })
}

pub fn parse_council_judgment(response: &ModelResponse) -> Result<LiveCouncilJudgment, String> {
    let value = if let Some(structured) = response.structured_json.as_ref() {
        if structured.is_object() {
            structured.clone()
        } else {
            extract_json_object_from_text(&response.text)?
        }
    } else {
        extract_json_object_from_text(&response.text)?
    };
    let object = value
        .as_object()
        .ok_or_else(|| "council output must be a JSON object".to_string())?;

    let decision_raw = object
        .get("decision")
        .or_else(|| object.get("verdict"))
        .and_then(Value::as_str)
        .map(sanitize_scalar)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "council JSON missing decision".to_string())?;
    let decision = CouncilDecision::parse(&decision_raw)?;

    let mut scope = extract_scope(object.get("selected_scope").or_else(|| object.get("scope")))?;
    let assumptions = match object.get("assumptions") {
        Some(value) => extract_string_array(Some(value), "assumptions")?,
        None => Vec::new(),
    };
    let uncertainty = match object.get("uncertainty") {
        Some(value) => extract_string_array(Some(value), "uncertainty")?,
        None => Vec::new(),
    };
    let risks = extract_risks(object.get("selected_risks").or_else(|| object.get("risks")))?;
    let mut acceptance = extract_acceptance(
        object
            .get("selected_acceptance")
            .or_else(|| object.get("acceptance"))
            .or_else(|| object.get("acceptance_checks")),
    )?;
    if matches!(decision, CouncilDecision::Proceed | CouncilDecision::Revise) {
        if scope.include.is_empty() || acceptance.is_empty() {
            return Err("council JSON requires non-empty scope.include and acceptance".to_string());
        }
    } else {
        if scope.include.is_empty() {
            scope
                .include
                .push("non-proceed decision (no code scope)".to_string());
        }
        if acceptance.is_empty() {
            acceptance.push(CouncilAcceptance {
                id: "AC-0".to_string(),
                condition: "resolve blocker or user decision before proceeding".to_string(),
            });
        }
    }

    let confidence = match object.get("confidence").and_then(Value::as_str) {
        Some(raw) => CouncilConfidence::parse(&sanitize_scalar(raw))?,
        None => CouncilConfidence::Medium,
    };
    let conflicts = match object.get("conflicts") {
        Some(value) => extract_conflicts(value)?,
        None => Vec::new(),
    };
    let short_rationale = object
        .get("short_rationale")
        .or_else(|| object.get("ceo_summary_ko"))
        .and_then(Value::as_str)
        .map(sanitize_scalar)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(&s, 520));

    Ok(LiveCouncilJudgment {
        decision,
        scope,
        assumptions,
        uncertainty,
        risks,
        acceptance,
        confidence,
        conflicts,
        short_rationale,
    })
}

fn extract_conflicts(value: &Value) -> Result<Vec<HangeConflict>, String> {
    let Some(items) = value.as_array() else {
        return Err("council field conflicts must be an array".to_string());
    };
    let mut output = Vec::with_capacity(items.len());
    for item in items {
        if let Some(obj) = item.as_object() {
            let field = obj
                .get("field")
                .and_then(Value::as_str)
                .map(sanitize_scalar)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "general".to_string());
            let summary = obj
                .get("summary")
                .or_else(|| obj.get("statement"))
                .or_else(|| obj.get("description"))
                .and_then(Value::as_str)
                .map(sanitize_scalar)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "council conflict item missing summary".to_string())?;
            output.push(HangeConflict { field, summary });
        } else if let Some(text) = item.as_str() {
            let summary = sanitize_scalar(text);
            if !summary.is_empty() {
                output.push(HangeConflict {
                    field: "general".to_string(),
                    summary,
                });
            }
        }
    }
    Ok(output)
}

fn extract_json_object_from_text(raw: &str) -> Result<Value, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("council output was empty".to_string());
    }
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if value.is_object() {
            return Ok(value);
        }
    }
    // Strip markdown code fences or surrounding wrapper text if present.
    if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            if end > start {
                let candidate = &trimmed[start..=end];
                if let Ok(value) = serde_json::from_str::<Value>(candidate) {
                    if value.is_object() {
                        return Ok(value);
                    }
                }
            }
        }
    }
    Err("council output did not contain a valid JSON object".to_string())
}

fn extract_scope(value: Option<&Value>) -> Result<CouncilScope, String> {
    let Some(scope_obj) = value.and_then(Value::as_object) else {
        return Err(
            "council JSON requires scope object with include and exclude arrays".to_string(),
        );
    };
    let include = extract_string_array(scope_obj.get("include"), "scope.include")?;
    let exclude = extract_string_array(scope_obj.get("exclude"), "scope.exclude")?;
    Ok(CouncilScope { include, exclude })
}

fn extract_string_array(value: Option<&Value>, field: &str) -> Result<Vec<String>, String> {
    let Some(value) = value else {
        return Err(format!("required council field {field} is missing"));
    };
    let Some(items) = value.as_array() else {
        return Err(format!("council field {field} must be an array"));
    };
    let mut output = Vec::with_capacity(items.len());
    for item in items {
        let Some(raw) = item.as_str() else {
            return Err(format!("council field {field} must contain strings"));
        };
        let sanitized = sanitize_scalar(raw);
        if !sanitized.is_empty() {
            output.push(sanitized);
        }
    }
    Ok(output)
}

fn extract_risks(value: Option<&Value>) -> Result<Vec<CouncilRisk>, String> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Err("council JSON requires risks array".to_string());
    };
    let mut output = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            return Err(
                "each council risk must be an object with code, severity, statement".to_string(),
            );
        };
        let code = obj
            .get("code")
            .and_then(Value::as_str)
            .map(sanitize_scalar)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "council risk missing code".to_string())?;
        let severity_raw = obj
            .get("severity")
            .and_then(Value::as_str)
            .map(sanitize_scalar)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "council risk missing severity".to_string())?;
        let severity = RiskSeverity::parse(&severity_raw)?;
        let statement = obj
            .get("statement")
            .and_then(Value::as_str)
            .map(sanitize_scalar)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "council risk missing statement".to_string())?;
        output.push(CouncilRisk {
            code,
            severity,
            statement,
        });
    }
    Ok(output)
}

fn extract_acceptance(value: Option<&Value>) -> Result<Vec<CouncilAcceptance>, String> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Err("council JSON requires acceptance array".to_string());
    };
    let mut output = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            return Err(
                "each council acceptance item must be an object with id and condition".to_string(),
            );
        };
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .map(sanitize_scalar)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "council acceptance item missing id".to_string())?;
        let condition = obj
            .get("condition")
            .and_then(Value::as_str)
            .map(sanitize_scalar)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "council acceptance item missing condition".to_string())?;
        output.push(CouncilAcceptance { id, condition });
    }
    Ok(output)
}

fn sanitize_scalar(input: &str) -> String {
    redact_diagnostic_text(input).unwrap_or_default()
}

/// Redacts secrets in project/goal/task text sent to the Council without clipping it: the
/// context packet bounds each field itself and records what it cut in `truncated_fields`.
fn sanitize_input_text(input: &str) -> String {
    redact_secrets_in_text(input).unwrap_or_default()
}

pub fn packets_materially_agree(elvin: &LiveCouncilPacket, levi: &LiveCouncilPacket) -> bool {
    compare_council_packets(elvin, levi).agreed
}

/// Practical agreement check for live operational councils:
/// agrees when Elvin and Levi share the same decision, neither has low confidence,
/// their include/exclude scopes do not directly contradict each other, and neither
/// raises an unshared high/critical risk.
pub fn compare_council_packets_practical(
    elvin: &LiveCouncilPacket,
    levi: &LiveCouncilPacket,
) -> MaterialComparison {
    let mut conflict_reasons = Vec::new();
    if elvin.confidence == CouncilConfidence::Low || levi.confidence == CouncilConfidence::Low {
        conflict_reasons.push("low_confidence".to_string());
    }
    if elvin.decision != levi.decision {
        conflict_reasons.push("decision_mismatch".to_string());
    }
    let elvin_include = normalized_scope_set(&elvin.scope.include);
    let levi_include = normalized_scope_set(&levi.scope.include);
    let elvin_exclude = normalized_scope_set(&elvin.scope.exclude);
    let levi_exclude = normalized_scope_set(&levi.scope.exclude);
    if !elvin_include.is_disjoint(&elvin_exclude)
        || !levi_include.is_disjoint(&levi_exclude)
        || !elvin_include.is_disjoint(&levi_exclude)
        || !levi_include.is_disjoint(&elvin_exclude)
    {
        conflict_reasons.push("scope_include_exclude_conflict".to_string());
    }
    let elvin_risks = normalized_risk_map(&elvin.risks);
    let levi_risks = normalized_risk_map(&levi.risks);
    for (code, elvin_sev) in &elvin_risks {
        match levi_risks.get(code) {
            Some(levi_sev)
                if elvin_sev != levi_sev
                    && (elvin_sev.is_material_if_one_sided()
                        || levi_sev.is_material_if_one_sided()) =>
            {
                conflict_reasons.push(format!("risk_severity_mismatch:{code}"));
            }
            None if elvin_sev.is_material_if_one_sided() => {
                conflict_reasons.push(format!("one_sided_high_risk:elvin:{code}"));
            }
            _ => {}
        }
    }
    for (code, levi_sev) in &levi_risks {
        if !elvin_risks.contains_key(code) && levi_sev.is_material_if_one_sided() {
            conflict_reasons.push(format!("one_sided_high_risk:levi:{code}"));
        }
    }
    MaterialComparison {
        agreed: conflict_reasons.is_empty(),
        conflict_reasons,
    }
}

pub fn compare_council_packets(
    elvin: &LiveCouncilPacket,
    levi: &LiveCouncilPacket,
) -> MaterialComparison {
    let mut conflict_reasons = Vec::new();

    if elvin.confidence == CouncilConfidence::Low || levi.confidence == CouncilConfidence::Low {
        conflict_reasons.push("low_confidence".to_string());
    }
    if elvin.decision != levi.decision {
        conflict_reasons.push("decision_mismatch".to_string());
    }

    let elvin_include = normalized_scope_set(&elvin.scope.include);
    let levi_include = normalized_scope_set(&levi.scope.include);
    let elvin_exclude = normalized_scope_set(&elvin.scope.exclude);
    let levi_exclude = normalized_scope_set(&levi.scope.exclude);

    if !elvin_include.is_disjoint(&elvin_exclude)
        || !levi_include.is_disjoint(&levi_exclude)
        || !elvin_include.is_disjoint(&levi_exclude)
        || !levi_include.is_disjoint(&elvin_exclude)
    {
        conflict_reasons.push("scope_include_exclude_conflict".to_string());
    }
    if elvin_include != levi_include {
        conflict_reasons.push("scope_include_mismatch".to_string());
    }
    if elvin_exclude != levi_exclude {
        conflict_reasons.push("scope_exclude_mismatch".to_string());
    }

    let elvin_risks = normalized_risk_map(&elvin.risks);
    let levi_risks = normalized_risk_map(&levi.risks);
    for (code, elvin_sev) in &elvin_risks {
        match levi_risks.get(code) {
            Some(levi_sev) if elvin_sev != levi_sev => {
                conflict_reasons.push(format!("risk_severity_mismatch:{code}"));
            }
            None if elvin_sev.is_material_if_one_sided() => {
                conflict_reasons.push(format!("one_sided_high_risk:elvin:{code}"));
            }
            _ => {}
        }
    }
    for (code, levi_sev) in &levi_risks {
        if !elvin_risks.contains_key(code) && levi_sev.is_material_if_one_sided() {
            conflict_reasons.push(format!("one_sided_high_risk:levi:{code}"));
        }
    }

    let elvin_acceptance = normalized_acceptance_map(&elvin.acceptance);
    let levi_acceptance = normalized_acceptance_map(&levi.acceptance);
    let elvin_ids: BTreeSet<&String> = elvin_acceptance.keys().collect();
    let levi_ids: BTreeSet<&String> = levi_acceptance.keys().collect();
    if elvin_ids != levi_ids {
        conflict_reasons.push("acceptance_id_mismatch".to_string());
    } else {
        for (id, elvin_cond) in &elvin_acceptance {
            if levi_acceptance.get(id) != Some(elvin_cond) {
                conflict_reasons.push(format!("acceptance_condition_mismatch:{id}"));
            }
        }
    }

    MaterialComparison {
        agreed: conflict_reasons.is_empty(),
        conflict_reasons,
    }
}

fn normalize_identifier(value: &str) -> String {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in value.trim().chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                current.push(lower);
            }
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens.join("-")
}

fn normalize_structured_text(value: &str) -> String {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in value.trim().chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                current.push(lower);
            }
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens.join(" ")
}

fn normalized_scope_set(values: &[String]) -> BTreeSet<String> {
    values
        .iter()
        .map(|value| normalize_structured_text(value))
        .filter(|value| !value.is_empty())
        .collect()
}

fn normalized_risk_map(risks: &[CouncilRisk]) -> BTreeMap<String, RiskSeverity> {
    let mut map = BTreeMap::new();
    for risk in risks {
        let code = normalize_identifier(&risk.code);
        if code.is_empty() {
            continue;
        }
        map.entry(code)
            .and_modify(|existing: &mut RiskSeverity| {
                if risk.severity > *existing {
                    *existing = risk.severity;
                }
            })
            .or_insert(risk.severity);
    }
    map
}

fn normalized_acceptance_map(acceptance: &[CouncilAcceptance]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for item in acceptance {
        let id = normalize_identifier(&item.id);
        let condition = normalize_structured_text(&item.condition);
        if id.is_empty() || condition.is_empty() {
            continue;
        }
        map.insert(id, condition);
    }
    map
}

fn decision_to_task_states(
    decision: CouncilDecision,
) -> (&'static str, &'static str, &'static str) {
    match decision {
        CouncilDecision::AskUser => ("blocked", "ask_user", "council_blocked"),
        CouncilDecision::Block => ("blocked", "blocked", "council_blocked"),
        CouncilDecision::Proceed | CouncilDecision::Revise => {
            ("ready", "auto_allowed", "council_ready")
        }
    }
}

fn hash_text(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Two planning rules every Council member is given (D-030, from the workcraft rules the
/// representative adopted). They sit in the plan, not in the Worker guide, because the Council
/// writes the acceptance conditions and the scope the Worker and the reviewer then follow:
/// a counterexample tells both what must be prevented, and over-building is cheapest to stop
/// before any code is written.
macro_rules! council_planning_rules {
    () => {
        "Do not flatter or blindly agree with the request: if the requested approach is flawed, overly complex, risky, or contradicts the goal, choose revise, ask_user, or block and state the objective flaw plainly. Make at least one acceptance condition a counterexample: a concrete, observable result that would mean the task has failed. Begin that condition with \"Fails if\" (or the same words in the task's language) so that nobody reads it as a result to achieve, and keep it under 200 characters. If the task changes structure, storage or permissions, first judge whether keeping the current design or a small adjustment would meet the objective; if it would, limit scope to that. "
    };
}

macro_rules! council_korean_ceo_rules {
    () => {
        "Write EVERY human-readable field (short_rationale, scope.include, scope.exclude, assumptions, uncertainty, risks[].statement, acceptance[].condition, conflicts[].summary) in clear, natural Korean for a non-developer CEO (do NOT write English sentences). Never use raw internal labels like proposal_a or proposal_b in summaries; say '첫 번째 의견' and '두 번째 의견'. CRITICAL FOR short_rationale (shown directly to a non-developer CEO): write 2-3 warm, 5th-grade-level Korean sentences using a brief everyday analogy, and do NOT put raw file paths (like v2/src/...), English function/symbol names, or environment variable names inside short_rationale—put those technical details ONLY in scope/risks/acceptance (which are hidden inside the developer detail fold and passed to the coding Worker). In short_rationale cover: (1) what changes in everyday words with a quick analogy, (2) why you chose this decision, and (3) the #1 practical caution the CEO should know. In the detailed fields (scope, risks, acceptance, assumptions, uncertainty, conflicts), keep exact file paths/symbols where the Worker needs them, and always attach a short everyday Korean explanation in parentheses right next to technical terms (e.g., 스키마(데이터 장부 설계도), 마이그레이션(장부 칸 추가), 워크트리(임시 작업실)). "
    };
}

fn independent_council_system_prompt() -> &'static str {
    concat!(
        "You are an independent all-in-one Council reviewer in packet-only review mode. Use ONLY the provided packet and approved evidence summary to judge. Do NOT inspect workspace files, explore the repository, or execute any commands or tools. If information is missing or uncertain, record it in assumptions and uncertainty. Analyze the entire problem holistically without splitting roles. Do not include chain-of-thought, reasoning traces, markdown prose, or secrets. ",
        council_korean_ceo_rules!(),
        council_planning_rules!(),
        "Output ONLY one compact JSON object with exact schema: {\"decision\":\"proceed|revise|ask_user|block\",\"short_rationale\":\"초등학생 5학년도 이해할 쉬운 한국어 2~3줄 요약(파일 경로·영어 코드명 없이 일상 비유로 설명)\",\"scope\":{\"include\":[\"...\"],\"exclude\":[\"...\"]},\"assumptions\":[\"...\"],\"uncertainty\":[\"...\"],\"risks\":[{\"code\":\"SHORT_CODE\",\"severity\":\"low|medium|high|critical\",\"statement\":\"...\"}],\"acceptance\":[{\"id\":\"AC-1\",\"condition\":\"...\"}],\"confidence\":\"high|medium|low\"}."
    )
}

fn independent_council_user_prompt(packet_json: &str) -> String {
    format!(
        "Judge this task using ONLY the frozen CouncilContextPacket and approved evidence summary below. Write all explanations in easy-to-understand Korean for a non-developer CEO (keep short_rationale free of raw file paths and English code identifiers, using a simple everyday analogy). Do not inspect files or run commands; record missing information in assumptions and uncertainty. Return ONLY the required JSON object:\n{packet_json}"
    )
}

fn hange_council_system_prompt() -> &'static str {
    concat!(
        "You are Hange, a neutral single-round Council reviewer in packet-only review mode. Use ONLY the provided CouncilContextPacket and the two compact proposals (proposal_a, proposal_b) to judge. Do NOT inspect workspace files, explore the repository, or execute any commands or tools. Do NOT generate long explanations, chain-of-thought, raw reasoning, markdown prose, or secrets. ",
        council_korean_ceo_rules!(),
        council_planning_rules!(),
        "Output ONLY one compact JSON object with exact schema: {\"decision\":\"proceed|revise|ask_user|block\",\"conflicts\":[{\"field\":\"decision|scope|risks|acceptance\",\"summary\":\"...\"}],\"selected_scope\":{\"include\":[\"...\"],\"exclude\":[\"...\"]},\"selected_risks\":[{\"code\":\"SHORT_CODE\",\"severity\":\"low|medium|high|critical\",\"statement\":\"...\"}],\"selected_acceptance\":[{\"id\":\"AC-1\",\"condition\":\"...\"}],\"confidence\":\"high|medium|low\",\"short_rationale\":\"초등학생 5학년도 이해할 쉬운 한국어 2~3줄 중재 요약(파일 경로·영어 코드명 없이 일상 비유로 설명)\"}."
    )
}

fn hange_council_user_prompt(hange_input_json: &str) -> String {
    format!(
        "Compare proposal_a and proposal_b neutrally using ONLY the frozen packet below. Explain differences and decisions in easy-to-understand Korean for a non-developer CEO (refer to them as 첫 번째 의견 / 두 번째 의견, never raw proposal_a/proposal_b, and keep short_rationale free of raw file paths and English code identifiers). Return ONLY the required JSON object:\n{hange_input_json}"
    )
}

fn elvin_final_decision_system_prompt() -> &'static str {
    concat!(
        "You are Elvin, the final decision maker of the Council in packet-only review mode. Use ONLY the provided frozen context packet, approved evidence summary, and three structured council packets to judge. Do NOT inspect workspace files, explore the repository, or execute any commands or tools. If information is missing or uncertain, record it in assumptions and uncertainty. Synthesize one final structured decision without chain-of-thought, reasoning traces, markdown prose, or secrets. DISSENT PRESERVATION (mandatory): never erase, hide, or water down any minority objection or risk raised by Levi or Hange—carry every substantive dissenting point faithfully into `risks` or `uncertainty`, and if any member disagreed, mention that objection in one plain Korean sentence inside `short_rationale`. ",
        council_korean_ceo_rules!(),
        council_planning_rules!(),
        "Output ONLY one compact JSON object with exact schema: {\"decision\":\"proceed|revise|ask_user|block\",\"short_rationale\":\"초등학생 5학년도 이해할 쉬운 한국어 2~3줄 최종 결론 요약(파일 경로·영어 코드명 없이 일상 비유로 설명, 반대 의견이 있었다면 1줄 포함)\",\"scope\":{\"include\":[\"...\"],\"exclude\":[\"...\"]},\"assumptions\":[\"...\"],\"uncertainty\":[\"...\"],\"risks\":[{\"code\":\"SHORT_CODE\",\"severity\":\"low|medium|high|critical\",\"statement\":\"...\"}],\"acceptance\":[{\"id\":\"AC-1\",\"condition\":\"...\"}],\"confidence\":\"high|medium|low\"}."
    )
}

fn elvin_final_decision_user_prompt(elvin_final_input_json: &str) -> String {
    format!(
        "Produce the final Council decision JSON object using ONLY the frozen task context and structured proposals below. Write all explanations in easy-to-understand Korean for a non-developer CEO (keep short_rationale free of raw file paths and English code identifiers, using a simple everyday analogy). Preserve any dissenting objections from Levi or Hange faithfully in risks/uncertainty (never silently omit them). Do not inspect files or run commands; record missing information in assumptions and uncertainty:\n{elvin_final_input_json}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{ProjectInput, TaskInput};
    use crate::providers::codex::{CodexAdapter, CodexCommandResult, CodexConfig, CodexRunner};
    use crate::providers::{
        blocked_readiness, failed_response, ready_readiness, success_response, ProviderCapability,
        Readiness,
    };
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[test]
    fn council_context_keeps_multiline_task_text_beyond_200_chars_and_flags_real_truncation() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("ctx-project".to_string()),
                name: "Ctx".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "summary".to_string(),
                objective: "objective".to_string(),
                scope: vec!["tests".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec![],
            })
            .expect("project");
        let goal = ledger.get_active_goal(&project.id).expect("goal");
        // Shape of the D-027 step 2 description: the important part starts after 200 chars
        // and after a line break.
        let head = "Add exactly ONE new pytest test function to tests/signup/join2/test_redact.py (append it to the end of the file; do not modify existing tests) that pins three behaviors of signup/join2/redact.py which";
        let description = format!(
            "{head} are not tested yet:
1. dict under a sensitive key is masked as <dict>.
2. None stays None.
3. tuple becomes a list."
        );
        let task = ledger
            .create_task(TaskInput {
                project_id: project.id.clone(),
                goal_version_id: None,
                origin: "test".to_string(),
                request_hash: None,
                title: "t".to_string(),
                description: description.clone(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        let (packet, _json, diagnostics) = build_bounded_context_packet(
            &project,
            &goal,
            &task,
            None,
            "system",
            &CouncilContextLimits::default(),
        )
        .expect("packet");
        assert!(packet.task_description.contains("3. tuple becomes a list."));
        assert!(packet.task_description.contains("None stays None"));
        assert!(!diagnostics.truncated, "{diagnostics:?}");

        // Text over the description limit is cut by the packet and said to be cut.
        let long = ledger
            .create_task(TaskInput {
                project_id: project.id.clone(),
                goal_version_id: None,
                origin: "test".to_string(),
                request_hash: None,
                title: "t2".to_string(),
                description: "x ".repeat(DEFAULT_MAX_DESCRIPTION_CHARS),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        let (_packet, _json, diagnostics) = build_bounded_context_packet(
            &project,
            &goal,
            &long,
            None,
            "system",
            &CouncilContextLimits::default(),
        )
        .expect("packet");
        assert!(diagnostics.truncated);
        assert!(diagnostics
            .truncated_fields
            .contains(&"task_description".to_string()));
    }

    #[test]
    fn followup_task_description_preserves_latest_ceo_instruction() {
        let mut ledger = Ledger::open_in_memory().expect("in-memory db");
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("tax-project".to_string()),
                name: "tax".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "tax automation".to_string(),
                objective: "review tax invoice flow".to_string(),
                scope: vec!["review".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec![],
            })
            .expect("project");
        let goal = ledger.get_active_goal(&project.id).expect("goal");

        let latest_msg =
            "에고라이트와 보안카드 기억을 바탕으로 홈택스 세금계산서 자동화를 다시 검토해 줘.";
        let legacy_nested = format!(
            "[원래 지시 내용]\n{}\n\n[직전 보고·질문 내용]\n{}\n\n[대표님 답변·추가 지시]\n{}",
            "이전 대화 요약 ".repeat(180),
            "직전 보고 내용 ".repeat(180),
            latest_msg
        );
        let task = ledger
            .create_task(TaskInput {
                project_id: project.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "세금계산서 재검토".to_string(),
                description: legacy_nested,
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");

        // 1) Under default limits (~3,200 Korean chars), nothing is dropped at all.
        let (packet_default, _json, diag_default) = build_bounded_context_packet(
            &project,
            &goal,
            &task,
            None,
            "system",
            &CouncilContextLimits::default(),
        )
        .expect("default packet");
        assert!(!diag_default.truncated, "{diag_default:?}");
        assert!(packet_default.task_description.contains(latest_msg));

        // 2) Even under a tight custom limit, the latest CEO block at the end is prioritized and preserved.
        let tight_limits = CouncilContextLimits {
            max_description_chars: 400,
            ..CouncilContextLimits::default()
        };
        let (packet_tight, _json, diag_tight) =
            build_bounded_context_packet(&project, &goal, &task, None, "system", &tight_limits)
                .expect("tight packet");
        assert!(diag_tight.truncated);
        assert!(packet_tight
            .task_description
            .starts_with("[대표님 답변·추가 지시]"));
        assert!(packet_tight.task_description.contains(latest_msg));
    }

    struct RecordingProvider {
        provider_id: &'static str,
        model_id: &'static str,
        responses: Mutex<Vec<ModelResponse>>,
        requests: Mutex<Vec<ModelRequest>>,
        call_count: AtomicUsize,
        blocked: bool,
    }

    impl RecordingProvider {
        fn new(
            provider_id: &'static str,
            model_id: &'static str,
            responses: Vec<ModelResponse>,
        ) -> Self {
            Self {
                provider_id,
                model_id,
                responses: Mutex::new(responses),
                requests: Mutex::new(Vec::new()),
                call_count: AtomicUsize::new(0),
                blocked: false,
            }
        }

        fn blocked(provider_id: &'static str, model_id: &'static str) -> Self {
            Self {
                provider_id,
                model_id,
                responses: Mutex::new(Vec::new()),
                requests: Mutex::new(Vec::new()),
                call_count: AtomicUsize::new(0),
                blocked: true,
            }
        }

        fn calls(&self) -> usize {
            self.call_count.load(Ordering::SeqCst)
        }

        fn captured_requests(&self) -> Vec<ModelRequest> {
            self.requests.lock().expect("requests lock").clone()
        }
    }

    impl ModelProvider for RecordingProvider {
        fn provider_id(&self) -> &str {
            self.provider_id
        }

        fn model_id(&self) -> Option<&str> {
            Some(self.model_id)
        }

        fn capability(&self) -> ProviderCapability {
            ProviderCapability {
                supports_structured_json: true,
                supports_tools: false,
                transport: "test".to_string(),
            }
        }

        fn readiness(&self) -> Readiness {
            if self.blocked {
                blocked_readiness(
                    self.provider_id,
                    self.model_id,
                    Some(self.model_id),
                    ProviderError::MissingConfiguration,
                    "blocked in test",
                )
            } else {
                ready_readiness(self.provider_id, self.model_id, Some(self.model_id))
            }
        }

        fn complete(&self, request: &ModelRequest) -> ModelResponse {
            self.call_count.fetch_add(1, Ordering::SeqCst);
            self.requests
                .lock()
                .expect("requests lock")
                .push(request.clone());
            let mut responses = self.responses.lock().expect("responses lock");
            assert!(
                !responses.is_empty(),
                "unexpected extra call to {}",
                self.model_id
            );
            responses.remove(0)
        }
    }

    struct PanicOnCompleteProvider {
        provider_id: &'static str,
        model_id: &'static str,
    }

    impl ModelProvider for PanicOnCompleteProvider {
        fn provider_id(&self) -> &str {
            self.provider_id
        }

        fn model_id(&self) -> Option<&str> {
            Some(self.model_id)
        }

        fn capability(&self) -> ProviderCapability {
            ProviderCapability {
                supports_structured_json: true,
                supports_tools: false,
                transport: "panic".to_string(),
            }
        }

        fn readiness(&self) -> Readiness {
            ready_readiness(self.provider_id, self.model_id, Some(self.model_id))
        }

        fn complete(&self, _request: &ModelRequest) -> ModelResponse {
            panic!("Hange must not be called when Elvin and Levi materially agree");
        }
    }

    #[derive(Clone)]
    struct TimeoutRecordingCodexRunner {
        simulated_elapsed_seconds: u64,
        payload_json: String,
        recorded_timeouts: Arc<Mutex<Vec<Duration>>>,
        recorded_args: Arc<Mutex<Vec<Vec<String>>>>,
        recorded_working_dirs: Arc<Mutex<Vec<Option<std::path::PathBuf>>>>,
        recorded_dir_emptiness: Arc<Mutex<Vec<bool>>>,
        calls: Arc<AtomicUsize>,
    }

    impl TimeoutRecordingCodexRunner {
        fn new(simulated_elapsed_seconds: u64, payload_json: String) -> Self {
            Self {
                simulated_elapsed_seconds,
                payload_json,
                recorded_timeouts: Arc::new(Mutex::new(Vec::new())),
                recorded_args: Arc::new(Mutex::new(Vec::new())),
                recorded_working_dirs: Arc::new(Mutex::new(Vec::new())),
                recorded_dir_emptiness: Arc::new(Mutex::new(Vec::new())),
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        fn timeouts(&self) -> Vec<Duration> {
            self.recorded_timeouts
                .lock()
                .expect("timeouts lock")
                .clone()
        }

        fn args(&self) -> Vec<Vec<String>> {
            self.recorded_args.lock().expect("args lock").clone()
        }

        fn working_dirs(&self) -> Vec<Option<std::path::PathBuf>> {
            self.recorded_working_dirs
                .lock()
                .expect("working dirs lock")
                .clone()
        }

        fn dir_emptiness(&self) -> Vec<bool> {
            self.recorded_dir_emptiness
                .lock()
                .expect("emptiness lock")
                .clone()
        }
    }

    impl CodexRunner for TimeoutRecordingCodexRunner {
        fn run(
            &self,
            _command: &str,
            args: &[String],
            _environment: &HashMap<String, String>,
            working_dir: Option<&std::path::Path>,
            timeout: Duration,
        ) -> Result<CodexCommandResult, ProviderError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.recorded_timeouts
                .lock()
                .expect("timeouts lock")
                .push(timeout);
            self.recorded_args
                .lock()
                .expect("args lock")
                .push(args.to_vec());
            self.recorded_working_dirs
                .lock()
                .expect("working dirs lock")
                .push(working_dir.map(std::path::Path::to_path_buf));
            if let Some(dir) = working_dir {
                let is_empty = std::fs::read_dir(dir)
                    .expect("read isolated council dir")
                    .next()
                    .is_none();
                self.recorded_dir_emptiness
                    .lock()
                    .expect("emptiness lock")
                    .push(is_empty);
            }
            if Duration::from_secs(self.simulated_elapsed_seconds) >= timeout {
                return Ok(CodexCommandResult {
                    exit_success: false,
                    exit_code: Some(1),
                    stdout: concat!(
                        r#"{"type":"thread.started","thread_id":"thr-timeout"}"#,
                        "\n",
                        r#"{"type":"item.completed","item":{"id":"item_r","type":"reasoning","text":"RAW_REASONING_TIMEOUT_SECRET"}}"#,
                        "\n",
                        "RAW_STDOUT_DO_NOT_PERSIST Authorization: Bearer sk-timeout-secret-777"
                    )
                    .to_string(),
                    stderr: "RAW_STDERR_DO_NOT_PERSIST api_key=stderr_timeout_888".to_string(),
                    timed_out: true,
                });
            }
            let event = json!({
                "type": "item.completed",
                "item": {
                    "id": "item_0",
                    "type": "agent_message",
                    "text": self.payload_json
                }
            });
            let stdout = format!(
                "{{\"type\":\"thread.started\",\"thread_id\":\"thr-codex-90s\"}}\n{}\n{{\"type\":\"turn.completed\",\"usage\":{{\"input_tokens\":100,\"output_tokens\":40}}}}",
                event
            );
            Ok(CodexCommandResult {
                exit_success: true,
                exit_code: Some(0),
                stdout,
                stderr: String::new(),
                timed_out: false,
            })
        }
    }

    fn setup_task() -> (Ledger, String) {
        let mut ledger = Ledger::open_in_memory().expect("in-memory ledger");
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("gate-b2-test".to_string()),
                name: "V2 Gate B-2.1 Dry-Run".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/v2-isolation-audit".to_string(),
                summary: "Verify structured council protocol and timeouts".to_string(),
                objective: "Validate live 3-model council protocol without creating runs"
                    .to_string(),
                scope: vec!["v2 council dry-run".to_string()],
                prohibited_scope: vec!["main merge".to_string(), "worktree".to_string()],
                constraints: vec!["v2 only".to_string(), "no fallback".to_string()],
                acceptance: vec!["cargo test --locked passes".to_string()],
            })
            .expect("project");
        let task = ledger
            .create_task(TaskInput {
                project_id: project.id,
                goal_version_id: None,
                origin: "test".to_string(),
                request_hash: Some("gate-b2-req-1".to_string()),
                title: "Dry-run live council".to_string(),
                description: "Evaluate scope, risks, and acceptance without starting any Run"
                    .to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        (ledger, task.id)
    }

    fn ok_response(
        provider_id: &str,
        requested: &str,
        observed: Option<&str>,
        request_id: &str,
        latency_ms: u128,
        payload: Value,
    ) -> ModelResponse {
        success_response(
            provider_id,
            requested,
            observed.map(str::to_string),
            payload.to_string(),
            Some(payload),
            Some(request_id.to_string()),
            Some(Usage {
                prompt_tokens: Some(40),
                completion_tokens: Some(20),
                reasoning_tokens: Some(15),
                total_tokens: Some(60),
                unattributed_tokens: Some(0),
            }),
            latency_ms,
        )
    }

    fn base_structured_payload() -> Value {
        json!({
            "decision": "proceed",
            "scope": {
                "include": ["v2 council dry-run", "sqlite audit"],
                "exclude": ["main merge", "worktree creation"]
            },
            "assumptions": ["providers are ready"],
            "risks": [
                {
                    "code": "PROVIDER_TIMEOUT",
                    "severity": "medium",
                    "statement": "Provider may take longer than 20 seconds."
                }
            ],
            "acceptance": [
                {
                    "id": "AC-1",
                    "condition": "cargo test --locked passes"
                },
                {
                    "id": "AC-2",
                    "condition": "zero runs created"
                }
            ],
            "confidence": "high"
        })
    }

    #[test]
    fn agree_skips_hange_keeps_independent_inputs_and_records_elvin_final_decision() {
        let (mut ledger, task_id) = setup_task();
        let agreed_payload = base_structured_payload();
        let elvin = RecordingProvider::new(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            vec![ok_response(
                ELVIN_PROVIDER_ID,
                ELVIN_MODEL_ID,
                None,
                "thr-elvin-1",
                1200,
                agreed_payload.clone(),
            )],
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("cb/deepseek-v4.1-flash"),
                "chatcmpl-levi-1",
                900,
                agreed_payload,
            )],
        );
        let hange = PanicOnCompleteProvider {
            provider_id: HANGE_PROVIDER_ID,
            model_id: HANGE_MODEL_ID,
        };

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("report");

        assert_eq!(report.status, "decided");
        assert!(report.material_agreement);
        assert!(!report.hange_called);
        assert_eq!(report.hange_rounds, 0);
        assert_eq!(report.external_provider_calls, 2);
        assert_eq!(elvin.calls(), 1);
        assert_eq!(levi.calls(), 1);

        // Verify Elvin and Levi received identical frozen inputs and per-provider profile timeouts.
        let elvin_req = &elvin.captured_requests()[0];
        let levi_req = &levi.captured_requests()[0];
        assert_eq!(elvin_req.timeout_seconds, 90);
        assert_eq!(levi_req.timeout_seconds, 60);
        assert_eq!(elvin_req.frozen_packet_hash, levi_req.frozen_packet_hash);
        assert_eq!(elvin_req.user_prompt, levi_req.user_prompt);
        assert!(!levi_req.user_prompt.contains("proposal_a"));
        assert!(!levi_req.user_prompt.contains("elvin_initial"));
        assert!(!elvin_req.user_prompt.contains("levi"));

        // Verify model_identity_status and model_drift contracts.
        let ep = report.elvin_packet.as_ref().expect("elvin packet");
        assert_eq!(ep.model_identity_status, ModelIdentityStatus::Unobserved);
        assert_eq!(ep.model_drift, None);
        assert_eq!(ep.request_id.as_deref(), Some("thr-elvin-1"));
        assert_eq!(ep.latency_ms, 1200);

        let lp = report.levi_packet.as_ref().expect("levi packet");
        assert_eq!(
            lp.observed_model_id.as_deref(),
            Some("cb/deepseek-v4.1-flash")
        );
        assert_eq!(
            lp.normalized_observed_model_id.as_deref(),
            Some("deepseek-v4.1-flash")
        );
        assert_eq!(lp.model_identity_status, ModelIdentityStatus::Verified);
        assert_eq!(lp.model_drift, Some(false));
        assert_eq!(lp.request_id.as_deref(), Some("chatcmpl-levi-1"));
        assert_eq!(lp.latency_ms, 900);

        let fd = report.final_decision.as_ref().expect("final decision");
        assert_eq!(fd.actor, "elvin");
        assert_eq!(fd.decision, CouncilDecision::Proceed);
        assert!(!fd.hange_called);

        let opinions = ledger
            .list_council_opinions(&report.session_id)
            .expect("opinions");
        assert_eq!(opinions.len(), 2);
        assert_eq!(opinions[0].packet_hash, opinions[1].packet_hash);
        assert_eq!(opinions[0].input_packet_json, opinions[1].input_packet_json);
    }

    #[test]
    fn same_decision_and_structured_scope_with_different_phrasing_is_agreement() {
        let (mut ledger, task_id) = setup_task();
        let elvin_payload = json!({
            "decision": "proceed",
            "scope": {
                "include": ["  V2_Council_Dry-Run. ", "SQLite   Audit"],
                "exclude": ["Worktree_Creation", "Main Merge."]
            },
            "assumptions": ["Codex Desktop binary is configured via env var."],
            "risks": [
                {
                    "code": "PROVIDER_TIMEOUT",
                    "severity": "medium",
                    "statement": "Codex reasoning turn could take more than twenty seconds under load."
                },
                {
                    "code": "LOG_NOISE",
                    "severity": "low",
                    "statement": "Verbose CLI stderr could be noisy if not truncated."
                }
            ],
            "acceptance": [
                {
                    "id": "AC-2",
                    "condition": "Zero Runs created."
                },
                {
                    "id": "ac_1",
                    "condition": "  Cargo  test --locked passes "
                }
            ],
            "confidence": "high"
        });
        let levi_payload = json!({
            "decision": "PROCEED",
            "scope": {
                "include": ["sqlite audit", "v2 council dry run"],
                "exclude": ["main-merge", "worktree creation"]
            },
            "assumptions": ["All three models are ready without automatic fallback."],
            "risks": [
                {
                    "code": "provider-timeout",
                    "severity": "MEDIUM",
                    "statement": "Remote inference latency might spike on complex prompts."
                }
            ],
            "acceptance": [
                {
                    "id": "AC-1",
                    "condition": "cargo test --locked passes"
                },
                {
                    "id": "ac-2",
                    "condition": "zero runs created"
                }
            ],
            "confidence": "medium"
        });

        let elvin = RecordingProvider::new(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            vec![ok_response(
                ELVIN_PROVIDER_ID,
                ELVIN_MODEL_ID,
                None,
                "thr-elvin-phrase",
                1100,
                elvin_payload,
            )],
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("cb/deepseek-v4.1-flash"),
                "chatcmpl-levi-phrase",
                850,
                levi_payload,
            )],
        );
        let hange = PanicOnCompleteProvider {
            provider_id: HANGE_PROVIDER_ID,
            model_id: HANGE_MODEL_ID,
        };

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("report");

        assert!(report.material_agreement);
        assert!(!report.hange_called);
        assert_eq!(report.hange_rounds, 0);
        assert_eq!(report.external_provider_calls, 2);
    }

    #[test]
    fn different_scope_include_causes_disagreement_and_calls_hange() {
        let (mut ledger, task_id) = setup_task();
        let elvin_payload = base_structured_payload();
        let mut levi_payload = base_structured_payload();
        levi_payload["scope"]["include"] = json!([
            "v2 council dry-run",
            "sqlite audit",
            "automatic worktree creation"
        ]);

        let elvin = RecordingProvider::new(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            vec![
                ok_response(
                    ELVIN_PROVIDER_ID,
                    ELVIN_MODEL_ID,
                    None,
                    "thr-elvin-inc-1",
                    1000,
                    elvin_payload.clone(),
                ),
                ok_response(
                    ELVIN_PROVIDER_ID,
                    ELVIN_MODEL_ID,
                    None,
                    "thr-elvin-inc-final",
                    1100,
                    elvin_payload.clone(),
                ),
            ],
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("cb/deepseek-v4.1-flash"),
                "chatcmpl-levi-inc",
                700,
                levi_payload,
            )],
        );
        let hange = RecordingProvider::new(
            HANGE_PROVIDER_ID,
            HANGE_MODEL_ID,
            vec![ok_response(
                HANGE_PROVIDER_ID,
                HANGE_MODEL_ID,
                Some("cbcn/kimi-k3.1-pro"),
                "chatcmpl-hange-inc",
                1400,
                elvin_payload,
            )],
        );

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("report");

        assert!(!report.material_agreement);
        assert!(report.hange_called);
        assert_eq!(report.hange_rounds, 1);
        assert_eq!(hange.calls(), 1);
        assert_eq!(hange.captured_requests()[0].timeout_seconds, 120);
        let cmp = compare_council_packets(
            report.elvin_packet.as_ref().unwrap(),
            report.levi_packet.as_ref().unwrap(),
        );
        assert!(cmp
            .conflict_reasons
            .iter()
            .any(|r| r == "scope_include_mismatch"));
    }

    #[test]
    fn conflicting_scope_exclude_causes_disagreement() {
        let elvin_pkt = response_to_council_packet(&ok_response(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            None,
            "thr-exc-1",
            100,
            base_structured_payload(),
        ))
        .expect("elvin packet");

        let mut levi_payload = base_structured_payload();
        levi_payload["scope"]["exclude"] = json!(["main merge"]);
        let levi_pkt = response_to_council_packet(&ok_response(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            Some("cb/deepseek-v4.1-flash"),
            "chatcmpl-exc-1",
            100,
            levi_payload,
        ))
        .expect("levi packet");

        let cmp = compare_council_packets(&elvin_pkt, &levi_pkt);
        assert!(!cmp.agreed);
        assert!(cmp
            .conflict_reasons
            .iter()
            .any(|r| r == "scope_exclude_mismatch"));

        // Also check direct include/exclude cross-conflict.
        let mut cross_payload = base_structured_payload();
        cross_payload["scope"]["exclude"] = json!(["main merge", "sqlite audit"]);
        let cross_pkt = response_to_council_packet(&ok_response(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            Some("cb/deepseek-v4.1-flash"),
            "chatcmpl-exc-2",
            100,
            cross_payload,
        ))
        .expect("cross packet");
        let cross_cmp = compare_council_packets(&elvin_pkt, &cross_pkt);
        assert!(!cross_cmp.agreed);
        assert!(cross_cmp
            .conflict_reasons
            .iter()
            .any(|r| r == "scope_include_exclude_conflict"));
    }

    #[test]
    fn one_sided_high_severity_risk_causes_disagreement() {
        let elvin_pkt = response_to_council_packet(&ok_response(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            None,
            "thr-risk-1",
            100,
            base_structured_payload(),
        ))
        .expect("elvin packet");

        let mut levi_payload = base_structured_payload();
        levi_payload["risks"] = json!([
            {
                "code": "PROVIDER_TIMEOUT",
                "severity": "medium",
                "statement": "Timeout budget must exceed 20s."
            },
            {
                "code": "SECRET_LEAK",
                "severity": "high",
                "statement": "Unredacted header could be persisted."
            }
        ]);
        let levi_pkt = response_to_council_packet(&ok_response(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            Some("cb/deepseek-v4.1-flash"),
            "chatcmpl-risk-1",
            100,
            levi_payload,
        ))
        .expect("levi packet");

        let cmp = compare_council_packets(&elvin_pkt, &levi_pkt);
        assert!(!cmp.agreed);
        assert!(cmp
            .conflict_reasons
            .iter()
            .any(|r| r == "one_sided_high_risk:levi:secret-leak"));
    }

    #[test]
    fn every_council_prompt_carries_the_planning_rules_before_the_output_schema() {
        for prompt in [
            independent_council_system_prompt(),
            hange_council_system_prompt(),
            elvin_final_decision_system_prompt(),
        ] {
            let counterexample_at = prompt
                .find("Make at least one acceptance condition a counterexample")
                .expect("counterexample rule");
            let smaller_scope_at = prompt
                .find("keeping the current design or a small adjustment")
                .expect("smaller scope rule");
            // A counterexample sits in the same list as the results to achieve, and the Worker
            // gets that list as its acceptance checks: it has to say at its start that it is
            // a failure.
            let polarity_at = prompt
                .find("Begin that condition with \"Fails if\"")
                .expect("polarity rule");
            assert!(counterexample_at < polarity_at && polarity_at < smaller_scope_at);
            let schema_at = prompt
                .find("Output ONLY one compact JSON object")
                .expect("schema");
            // The schema stays the last thing the model reads; the rules come right before it.
            assert!(counterexample_at < smaller_scope_at && smaller_scope_at < schema_at);
            assert!(prompt
                .contains("meet the objective; if it would, limit scope to that. Output ONLY"));
            assert!(prompt.ends_with("}."));
            // The packet-only review boundary is unchanged.
            assert!(prompt.contains("Do NOT inspect workspace files"));
        }
    }

    #[test]
    fn different_acceptance_id_causes_disagreement() {
        let elvin_pkt = response_to_council_packet(&ok_response(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            None,
            "thr-ac-1",
            100,
            base_structured_payload(),
        ))
        .expect("elvin packet");

        let mut levi_payload = base_structured_payload();
        levi_payload["acceptance"] = json!([
            {
                "id": "AC-1",
                "condition": "cargo test --locked passes"
            },
            {
                "id": "AC-3",
                "condition": "zero runs created"
            }
        ]);
        let levi_pkt = response_to_council_packet(&ok_response(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            Some("cb/deepseek-v4.1-flash"),
            "chatcmpl-ac-1",
            100,
            levi_payload,
        ))
        .expect("levi packet");

        let cmp = compare_council_packets(&elvin_pkt, &levi_pkt);
        assert!(!cmp.agreed);
        assert!(cmp
            .conflict_reasons
            .iter()
            .any(|r| r == "acceptance_id_mismatch"));
    }

    #[test]
    fn disagree_calls_hange_once_neutrally_and_elvin_writes_final_decision() {
        let (mut ledger, task_id) = setup_task();
        let elvin_initial = base_structured_payload();
        let mut levi_opinion = base_structured_payload();
        levi_opinion["decision"] = json!("revise");
        levi_opinion["scope"]["include"] = json!([
            "v2 council dry-run",
            "sqlite audit",
            "stricter json validation"
        ]);
        let hange_opinion = base_structured_payload();
        let elvin_final = base_structured_payload();

        let elvin = RecordingProvider::new(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            vec![
                ok_response(
                    ELVIN_PROVIDER_ID,
                    ELVIN_MODEL_ID,
                    None,
                    "thr-elvin-init",
                    1100,
                    elvin_initial,
                ),
                ok_response(
                    ELVIN_PROVIDER_ID,
                    ELVIN_MODEL_ID,
                    None,
                    "thr-elvin-final",
                    1300,
                    elvin_final,
                ),
            ],
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("cb/deepseek-v4.1-flash"),
                "chatcmpl-levi-2",
                800,
                levi_opinion,
            )],
        );
        let hange = RecordingProvider::new(
            HANGE_PROVIDER_ID,
            HANGE_MODEL_ID,
            vec![ok_response(
                HANGE_PROVIDER_ID,
                HANGE_MODEL_ID,
                Some("cbcn/kimi-k3.1-pro"),
                "chatcmpl-hange-1",
                1500,
                hange_opinion,
            )],
        );

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("report");

        assert_eq!(report.status, "decided");
        assert!(!report.material_agreement);
        assert!(report.hange_called);
        assert_eq!(report.hange_rounds, 1);
        assert_eq!(report.external_provider_calls, 4);
        assert_eq!(elvin.calls(), 2);
        assert_eq!(levi.calls(), 1);
        assert_eq!(hange.calls(), 1);

        // Verify Hange received only the frozen packet and the two structured proposals without leading conclusions.
        let hange_req = &hange.captured_requests()[0];
        assert_eq!(hange_req.timeout_seconds, 120);
        assert!(hange_req.user_prompt.contains("proposal_a"));
        assert!(hange_req.user_prompt.contains("proposal_b"));
        assert!(!hange_req.user_prompt.contains("final_decision"));

        let hp = report.hange_packet.as_ref().expect("hange packet");
        assert_eq!(hp.observed_model_id.as_deref(), Some("cbcn/kimi-k3.1-pro"));
        assert_eq!(hp.model_identity_status, ModelIdentityStatus::Verified);
        assert_eq!(hp.model_drift, Some(false));
        assert_eq!(hp.request_id.as_deref(), Some("chatcmpl-hange-1"));

        let fd = report.final_decision.as_ref().expect("final decision");
        assert_eq!(fd.actor, "elvin");
        assert!(fd.hange_called);
        assert_eq!(fd.hange_rounds, 1);
        assert_eq!(fd.packet.request_id.as_deref(), Some("thr-elvin-final"));

        let opinions = ledger
            .list_council_opinions(&report.session_id)
            .expect("opinions");
        assert_eq!(opinions.len(), 4);
        assert_eq!(
            opinions
                .iter()
                .map(|o| o.actor.as_str())
                .collect::<Vec<_>>(),
            vec!["elvin", "levi", "hange", "elvin_final"]
        );
    }

    #[test]
    fn codex_timeout_budget_propagates_90s_so_over_20s_call_succeeds() {
        let (mut ledger, task_id) = setup_task();
        let payload = base_structured_payload();
        let codex_runner = TimeoutRecordingCodexRunner::new(35, payload.to_string());
        let elvin = CodexAdapter::with_runner(
            CodexConfig::for_test(
                Some("codex.exe".to_string()),
                Some(ELVIN_MODEL_ID.to_string()),
            ),
            codex_runner.clone(),
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("cb/deepseek-v4.1-flash"),
                "chatcmpl-levi-90s",
                800,
                payload,
            )],
        );
        let hange = PanicOnCompleteProvider {
            provider_id: HANGE_PROVIDER_ID,
            model_id: HANGE_MODEL_ID,
        };

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("report");

        assert_eq!(report.status, "decided");
        assert!(report.material_agreement);
        assert!(!report.hange_called);
        assert_eq!(codex_runner.calls(), 1);
        assert_eq!(codex_runner.timeouts(), vec![Duration::from_secs(90)]);
        let ep = report.elvin_packet.as_ref().expect("elvin packet");
        assert_eq!(ep.model_identity_status, ModelIdentityStatus::Unobserved);
        assert_eq!(ep.model_drift, None);
        assert_eq!(ep.request_id.as_deref(), Some("thr-codex-90s"));
    }

    #[test]
    fn codex_timeout_exceeding_budget_records_blocked_without_retry_or_fallback() {
        let (mut ledger, task_id) = setup_task();
        let payload = base_structured_payload();
        let codex_runner = TimeoutRecordingCodexRunner::new(95, payload.to_string());
        let elvin = CodexAdapter::with_runner(
            CodexConfig::for_test(
                Some("codex.exe".to_string()),
                Some(ELVIN_MODEL_ID.to_string()),
            ),
            codex_runner.clone(),
        );
        let levi = RecordingProvider::new(LEVI_PROVIDER_ID, LEVI_MODEL_ID, vec![]);
        let hange = PanicOnCompleteProvider {
            provider_id: HANGE_PROVIDER_ID,
            model_id: HANGE_MODEL_ID,
        };

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("report");

        assert_eq!(report.status, "blocked");
        assert_eq!(report.blocked_actor.as_deref(), Some("elvin"));
        assert_eq!(report.blocked_error_type, Some(ProviderError::Timeout));
        assert_eq!(report.external_provider_calls, 1);
        assert_eq!(codex_runner.calls(), 1);
        assert_eq!(codex_runner.timeouts(), vec![Duration::from_secs(90)]);
        assert_eq!(levi.calls(), 0);
        assert_eq!(
            ledger.get_task(&task_id).expect("task").unwrap().state,
            "blocked"
        );
    }

    #[test]
    fn failed_or_blocked_provider_marks_council_blocked_without_retry_or_fallback() {
        let (mut ledger, task_id) = setup_task();
        let elvin = RecordingProvider::new(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            vec![ok_response(
                ELVIN_PROVIDER_ID,
                ELVIN_MODEL_ID,
                None,
                "thr-elvin",
                500,
                base_structured_payload(),
            )],
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![failed_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                ProviderError::Timeout,
                "InferHub request timed out",
                60_000,
            )],
        );
        let hange = PanicOnCompleteProvider {
            provider_id: HANGE_PROVIDER_ID,
            model_id: HANGE_MODEL_ID,
        };

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("report");

        assert_eq!(report.status, "blocked");
        assert!(!report.hange_called);
        assert_eq!(report.blocked_actor.as_deref(), Some("levi"));
        assert_eq!(report.blocked_error_type, Some(ProviderError::Timeout));
        assert_eq!(levi.calls(), 1);
        assert_eq!(
            ledger.get_task(&task_id).expect("task").unwrap().state,
            "blocked"
        );

        let blocked_elvin = RecordingProvider::blocked(ELVIN_PROVIDER_ID, ELVIN_MODEL_ID);
        let blocked_report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &blocked_elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("blocked report");
        assert_eq!(blocked_report.status, "blocked");
        assert_eq!(blocked_report.external_provider_calls, 0);
        assert_eq!(blocked_report.blocked_actor.as_deref(), Some("elvin"));
    }

    #[test]
    fn raw_reasoning_and_secrets_are_never_stored_in_report_or_sqlite() {
        let (mut ledger, task_id) = setup_task();
        let noisy_payload = json!({
            "reasoning": "PRIVATE_CHAIN_OF_THOUGHT_NEVER_STORE",
            "thinking": "HIDDEN_THINKING_TRACE",
            "decision": "proceed",
            "scope": {
                "include": ["v2 council dry-run with Authorization: Bearer sk-secret-token-123456"],
                "exclude": ["main merge"]
            },
            "assumptions": ["api_key=leaked_value_999"],
            "risks": [
                {
                    "code": "MINIMAL_RISK",
                    "severity": "low",
                    "statement": "No secrets should leak"
                }
            ],
            "acceptance": [
                {
                    "id": "AC-1",
                    "condition": "cargo test --locked passes"
                }
            ],
            "confidence": "high"
        });
        let elvin = RecordingProvider::new(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            vec![ok_response(
                ELVIN_PROVIDER_ID,
                ELVIN_MODEL_ID,
                None,
                "thr-safe",
                700,
                noisy_payload.clone(),
            )],
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("cb/deepseek-v4.1-flash"),
                "chatcmpl-safe",
                600,
                noisy_payload,
            )],
        );
        let hange = PanicOnCompleteProvider {
            provider_id: HANGE_PROVIDER_ID,
            model_id: HANGE_MODEL_ID,
        };

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("report");
        let report_json = serde_json::to_string(&report).expect("report json");
        let session = ledger
            .get_council_session(&report.session_id)
            .expect("session")
            .unwrap();
        let opinions = ledger
            .list_council_opinions(&report.session_id)
            .expect("opinions");
        let events = ledger.list_events(None, 50).expect("events");
        let all_persisted = format!(
            "{}\n{}\n{}\n{}",
            report_json,
            serde_json::to_string(&session).unwrap(),
            serde_json::to_string(&opinions).unwrap(),
            serde_json::to_string(&events).unwrap()
        );
        assert!(!all_persisted.contains("PRIVATE_CHAIN_OF_THOUGHT_NEVER_STORE"));
        assert!(!all_persisted.contains("HIDDEN_THINKING_TRACE"));
        assert!(!all_persisted.contains("sk-secret-token-123456"));
        assert!(!all_persisted.contains("leaked_value_999"));
    }

    #[test]
    fn council_review_isolates_working_dir_and_uses_packet_only_prompt_without_workspace_access() {
        let (mut ledger, task_id) = setup_task();
        let runner = TimeoutRecordingCodexRunner::new(
            1,
            serde_json::to_string(&base_structured_payload()).expect("json"),
        );
        let elvin = CodexAdapter::with_runner(
            CodexConfig::for_test(
                Some(r"C:\Tools\codex.exe".to_string()),
                Some(ELVIN_MODEL_ID.to_string()),
            ),
            runner.clone(),
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("cb/deepseek-v4.1-flash"),
                "chatcmpl-iso-levi",
                450,
                base_structured_payload(),
            )],
        );
        let hange = PanicOnCompleteProvider {
            provider_id: HANGE_PROVIDER_ID,
            model_id: HANGE_MODEL_ID,
        };

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("report");

        assert_eq!(report.status, "decided");
        assert_eq!(runner.calls(), 1);
        assert_eq!(runner.timeouts(), vec![Duration::from_secs(90)]);

        // 1. Council Review uses an empty isolated temp dir, NEVER the workspace directory.
        let dirs = runner.working_dirs();
        assert_eq!(dirs.len(), 1);
        let council_dir = dirs[0].as_ref().expect("isolated council working dir");
        assert_ne!(
            council_dir,
            &std::env::current_dir().expect("current workspace dir")
        );
        assert_eq!(runner.dir_emptiness(), vec![true]);
        assert!(!council_dir.exists(), "temp dir must be cleaned up");

        // 2. Codex args preserve --cd <empty_dir>, --skip-git-repo-check, --sandbox read-only.
        let args = runner.args();
        let cd_pos = args[0]
            .iter()
            .position(|arg| arg == "--cd")
            .expect("--cd arg");
        assert_eq!(args[0][cd_pos + 1], council_dir.to_string_lossy());
        assert!(args[0].contains(&"--skip-git-repo-check".to_string()));
        assert!(args[0].contains(&"--sandbox".to_string()));
        assert!(args[0].contains(&"read-only".to_string()));

        // 3. Prompt instructs packet-only judging (no file inspection/command execution; record assumptions/uncertainty).
        let levi_requests = levi.captured_requests();
        assert_eq!(levi_requests.len(), 1);
        assert_eq!(
            levi_requests[0].execution_mode,
            ExecutionMode::CouncilReview
        );
        assert!(levi_requests[0]
            .system_prompt
            .contains("Use ONLY the provided packet and approved evidence summary"));
        assert!(levi_requests[0]
            .system_prompt
            .contains("Do NOT inspect workspace files"));
        assert!(levi_requests[0]
            .system_prompt
            .contains("assumptions and uncertainty"));
        assert!(!levi_requests[0].user_prompt.contains("repository_root"));
        assert_eq!(
            report.context_diagnostics.execution_mode,
            ExecutionMode::CouncilReview
        );
        assert!(report.context_diagnostics.packet_bytes > 0);
        assert!(report.context_diagnostics.evidence_bytes > 0);
        assert!(report.context_diagnostics.total_prompt_bytes > 0);
    }

    #[test]
    fn council_context_size_limits_truncate_oversized_inputs_and_record_secret_free_diagnostics() {
        let mut ledger = Ledger::open_in_memory().expect("in-memory ledger");
        let huge_summary = format!(
            "Approved summary Authorization: Bearer sk-oversized-secret-999 {}",
            "evidence_block ".repeat(500)
        );
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("size-limit-test".to_string()),
                name: "Context Bound Project".to_string(),
                repository_root: "/secret/local/repo/root/must/not/leak".to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/v2-isolation-audit".to_string(),
                summary: huge_summary,
                objective: "Keep Council context compact and bounded".to_string(),
                scope: (0..30)
                    .map(|i| format!("scope item {i} {}", "x".repeat(120)))
                    .collect(),
                prohibited_scope: vec!["no workspace scan".to_string()],
                constraints: vec!["strict prompt budget".to_string()],
                acceptance: vec!["packet fits ceiling".to_string()],
            })
            .expect("init project");
        let task = ledger
            .create_task(TaskInput {
                project_id: project.id,
                goal_version_id: None,
                origin: "test".to_string(),
                request_hash: Some("size-limit-req-1".to_string()),
                title: "Evaluate bounded Council packet".to_string(),
                description: format!("Task details {}", "detail_text ".repeat(600)),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("create task");
        let huge_investigation = format!(
            "Worker summary api_key=invest_secret_42 {}",
            "finding ".repeat(600)
        );
        let limits = CouncilContextLimits {
            max_context_packet_bytes: 2_048,
            max_prompt_bytes: 4_096,
            ..CouncilContextLimits::default()
        };

        let elvin = RecordingProvider::new(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            vec![ok_response(
                ELVIN_PROVIDER_ID,
                ELVIN_MODEL_ID,
                None,
                "thr-bounded",
                200,
                base_structured_payload(),
            )],
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("cb/deepseek-v4.1-flash"),
                "chatcmpl-bounded",
                180,
                base_structured_payload(),
            )],
        );
        let hange = PanicOnCompleteProvider {
            provider_id: HANGE_PROVIDER_ID,
            model_id: HANGE_MODEL_ID,
        };

        let report = run_live_council_dry_run_with_options(
            &mut ledger,
            &task.id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
            Some(&huge_investigation),
            &limits,
        )
        .expect("bounded report");

        assert_eq!(report.status, "decided");
        assert!(report.context_diagnostics.truncated);
        assert!(!report.context_diagnostics.truncated_fields.is_empty());
        assert!(
            report.context_diagnostics.packet_bytes <= limits.max_context_packet_bytes,
            "packet_bytes {} exceeded limit {}",
            report.context_diagnostics.packet_bytes,
            limits.max_context_packet_bytes
        );
        assert!(
            report.context_diagnostics.total_prompt_bytes <= limits.max_prompt_bytes,
            "total_prompt_bytes {} exceeded limit {}",
            report.context_diagnostics.total_prompt_bytes,
            limits.max_prompt_bytes
        );

        let elvin_req = &elvin.captured_requests()[0];
        assert!(!elvin_req
            .user_prompt
            .contains("/secret/local/repo/root/must/not/leak"));
        assert!(!elvin_req.user_prompt.contains("sk-oversized-secret-999"));
        assert!(!elvin_req.user_prompt.contains("invest_secret_42"));
        assert_eq!(
            elvin_req.metadata["packet_bytes"],
            json!(report.context_diagnostics.packet_bytes)
        );
        assert_eq!(
            elvin_req.metadata["evidence_bytes"],
            json!(report.context_diagnostics.evidence_bytes)
        );
    }

    #[test]
    fn codex_timeout_persists_failed_attempt_audit_in_sqlite_without_retry_fallback_or_downstream_calls(
    ) {
        let (mut ledger, task_id) = setup_task();
        let runner = TimeoutRecordingCodexRunner::new(
            120,
            serde_json::to_string(&base_structured_payload()).expect("json"),
        );
        let elvin = CodexAdapter::with_runner(
            CodexConfig::for_test(
                Some(r"C:\Tools\codex.exe".to_string()),
                Some(ELVIN_MODEL_ID.to_string()),
            ),
            runner.clone(),
        );
        let levi = RecordingProvider::new(LEVI_PROVIDER_ID, LEVI_MODEL_ID, vec![]);
        let hange = PanicOnCompleteProvider {
            provider_id: HANGE_PROVIDER_ID,
            model_id: HANGE_MODEL_ID,
        };

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("timeout report");

        // 1. Blocked cleanly with Timeout, Codex timeout 90s propagated, zero retry/fallback, zero Levi/Hange calls.
        assert_eq!(report.status, "blocked");
        assert_eq!(report.blocked_actor.as_deref(), Some("elvin"));
        assert_eq!(report.blocked_error_type, Some(ProviderError::Timeout));
        assert_eq!(runner.calls(), 1, "must never retry timed-out Codex call");
        assert_eq!(runner.timeouts(), vec![Duration::from_secs(90)]);
        assert_eq!(levi.calls(), 0, "must not call Levi after Elvin times out");
        assert!(!report.hange_called);
        assert_eq!(report.external_provider_calls, 1);

        // 2. Failed attempt audit is persisted in SQLite `council_provider_attempts` with all required fields.
        let attempts = ledger
            .list_council_provider_attempts(&report.session_id)
            .expect("list attempts");
        assert_eq!(attempts.len(), 1);
        let attempt = &attempts[0];
        assert_eq!(attempt.actor, "elvin");
        assert_eq!(attempt.provider_id, ELVIN_PROVIDER_ID);
        assert_eq!(attempt.requested_model_id, ELVIN_MODEL_ID);
        assert_eq!(attempt.status, "blocked");
        assert_eq!(attempt.error_type.as_deref(), Some("timeout"));
        assert_eq!(attempt.timeout_seconds, 90);
        assert!(attempt.latency_ms >= 0);
        assert_eq!(attempt.attempt_count, 1);
        assert_eq!(attempt.request_id.as_deref(), Some("thr-timeout"));
        assert_eq!(attempt.observed_model_id, None);
        assert_eq!(attempt.model_identity_status, "unobserved");
        assert_eq!(attempt.model_drift, None);
        assert_eq!(attempt.execution_mode, "council_review");
        assert!(attempt.prompt_bytes > 0);
        assert!(attempt.evidence_bytes > 0);

        // 3. Also persisted in append-only events table, and ZERO raw stdout/stderr/reasoning/secrets stored anywhere.
        let session = ledger
            .get_council_session(&report.session_id)
            .expect("session")
            .unwrap();
        let events = ledger.list_events(None, 50).expect("events");
        assert!(events
            .iter()
            .any(|event| event.event_type == "council_provider_attempt"));
        assert!(events
            .iter()
            .any(|event| event.event_type == "council_blocked"));
        let all_persisted = format!(
            "{}\n{}\n{}\n{}",
            serde_json::to_string(&report).unwrap(),
            serde_json::to_string(&session).unwrap(),
            serde_json::to_string(&attempts).unwrap(),
            serde_json::to_string(&events).unwrap()
        );
        assert!(!all_persisted.contains("RAW_REASONING_TIMEOUT_SECRET"));
        assert!(!all_persisted.contains("RAW_STDOUT_DO_NOT_PERSIST"));
        assert!(!all_persisted.contains("RAW_STDERR_DO_NOT_PERSIST"));
        assert!(!all_persisted.contains("sk-timeout-secret-777"));
        assert!(!all_persisted.contains("stderr_timeout_888"));
    }

    #[test]
    fn hange_receives_compressed_proposals_and_parses_structured_output() {
        let (mut ledger, task_id) = setup_task();
        let elvin = RecordingProvider::new(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            vec![
                ok_response(
                    ELVIN_PROVIDER_ID,
                    ELVIN_MODEL_ID,
                    None,
                    "thr-elvin-h1",
                    100,
                    json!({
                        "decision": "proceed",
                        "scope": {"include": ["v2/src/council.rs"], "exclude": ["v2/src/worker.rs"]},
                        "assumptions": ["LONG_ASSUMPTION_SHOULD_NOT_REACH_HANGE"],
                        "uncertainty": ["UNCERTAINTY_SHOULD_NOT_REACH_HANGE"],
                        "risks": [{"code": "TIMEOUT", "severity": "medium", "statement": "budget"}],
                        "acceptance": [{"id": "AC-1", "condition": "cargo test passes"}],
                        "confidence": "high"
                    }),
                ),
                ok_response(
                    ELVIN_PROVIDER_ID,
                    ELVIN_MODEL_ID,
                    None,
                    "thr-elvin-h2",
                    100,
                    json!({
                        "decision": "revise",
                        "scope": {"include": ["v2/src/council.rs"], "exclude": ["v2/src/worker.rs"]},
                        "assumptions": ["final"],
                        "uncertainty": [],
                        "risks": [{"code": "TIMEOUT", "severity": "high", "statement": "budget"}],
                        "acceptance": [{"id": "AC-1", "condition": "cargo test passes"}],
                        "confidence": "high"
                    }),
                ),
            ],
        );
        let levi = RecordingProvider::new(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            vec![ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("cb/deepseek-v4.1-flash"),
                "chatcmpl-levi-h1",
                80,
                json!({
                    "decision": "revise",
                    "scope": {"include": ["v2/src/council.rs"], "exclude": ["v2/src/worker.rs"]},
                    "assumptions": ["LEVI_ASSUMPTION_OMITTED"],
                    "uncertainty": ["LEVI_UNCERTAINTY_OMITTED"],
                    "risks": [{"code": "TIMEOUT", "severity": "high", "statement": "budget"}],
                    "acceptance": [{"id": "AC-1", "condition": "cargo test passes"}],
                    "confidence": "high"
                }),
            )],
        );
        let hange = RecordingProvider::new(
            HANGE_PROVIDER_ID,
            HANGE_MODEL_ID,
            vec![ok_response(
                HANGE_PROVIDER_ID,
                HANGE_MODEL_ID,
                Some("cbcn/kimi-k3.1-pro"),
                "chatcmpl-hange-h1",
                120,
                json!({
                    "decision": "revise",
                    "conflicts": [{"field": "decision", "summary": "proposal_a proceeds while proposal_b revises"}],
                    "selected_scope": {"include": ["v2/src/council.rs"], "exclude": ["v2/src/worker.rs"]},
                    "selected_risks": [{"code": "TIMEOUT", "severity": "high", "statement": "budget"}],
                    "selected_acceptance": [{"id": "AC-1", "condition": "cargo test passes"}],
                    "confidence": "high",
                    "short_rationale": "Prefer revise until timeout risk is bounded."
                }),
            )],
        );

        let report = run_live_council_dry_run_with_timeouts(
            &mut ledger,
            &task_id,
            &elvin,
            &levi,
            &hange,
            &TimeoutPolicy::default(),
            &TimeoutOverrides::default(),
        )
        .expect("live council dry run");

        assert_eq!(report.status, "decided");
        assert!(report.hange_called);
        let hange_requests = hange.captured_requests();
        assert_eq!(hange_requests.len(), 1);
        let hange_prompt = &hange_requests[0].user_prompt;
        assert!(!hange_prompt.contains("LONG_ASSUMPTION_SHOULD_NOT_REACH_HANGE"));
        assert!(!hange_prompt.contains("UNCERTAINTY_SHOULD_NOT_REACH_HANGE"));
        assert!(!hange_prompt.contains("LEVI_ASSUMPTION_OMITTED"));
        assert!(!hange_prompt.contains("LEVI_UNCERTAINTY_OMITTED"));
        assert!(!hange_prompt.contains("provider_id"));
        assert!(!hange_prompt.contains("observed_model_id"));

        let hange_packet = report.hange_packet.expect("hange packet");
        assert_eq!(hange_packet.decision, CouncilDecision::Revise);
        assert_eq!(hange_packet.conflicts.len(), 1);
        assert_eq!(hange_packet.conflicts[0].field, "decision");
        assert_eq!(
            hange_packet.short_rationale.as_deref(),
            Some("Prefer revise until timeout risk is bounded.")
        );
    }

    #[test]
    fn practical_agreement_ignores_minor_wording_but_catches_high_risk_or_decision_mismatch() {
        let elvin_pkt = response_to_council_packet(&ok_response(
            ELVIN_PROVIDER_ID,
            ELVIN_MODEL_ID,
            Some("gpt-6.1-sol"),
            "req-p1",
            100,
            base_structured_payload(),
        ))
        .expect("elvin");

        let mut levi_wording = base_structured_payload();
        levi_wording["acceptance"] = json!([
            { "id": "AC-9", "condition": "all unit tests succeed cleanly" }
        ]);
        levi_wording["scope"]["include"] = json!(["v2 council wording variant"]);
        let levi_pkt = response_to_council_packet(&ok_response(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            Some("cb/deepseek-v4.1-flash"),
            "req-p2",
            100,
            levi_wording,
        ))
        .expect("levi");

        assert!(compare_council_packets_practical(&elvin_pkt, &levi_pkt).agreed);

        let mut levi_risk = base_structured_payload();
        levi_risk["risks"] = json!([
            { "code": "DATA_LOSS", "severity": "high", "statement": "could drop table" }
        ]);
        let levi_risk_pkt = response_to_council_packet(&ok_response(
            LEVI_PROVIDER_ID,
            LEVI_MODEL_ID,
            Some("cb/deepseek-v4.1-flash"),
            "req-p3",
            100,
            levi_risk,
        ))
        .expect("levi risk");
        assert!(!compare_council_packets_practical(&elvin_pkt, &levi_risk_pkt).agreed);
    }

    #[test]
    fn council_prompts_enforce_eli11_summary_and_separate_technical_details() {
        for prompt in [
            independent_council_system_prompt(),
            hange_council_system_prompt(),
            elvin_final_decision_system_prompt(),
        ] {
            assert!(prompt.contains("5th-grade-level Korean"));
            assert!(prompt.contains("do NOT put raw file paths"));
            assert!(prompt.contains("초등학생 5학년도 이해할 쉬운 한국어"));
            assert!(prompt.contains("keep exact file paths/symbols where the Worker needs them"));
        }
    }

    #[test]
    fn parse_council_judgment_allows_empty_scope_and_acceptance_for_block_or_ask_user() {
        for decision_str in ["block", "ask_user"] {
            let payload = json!({
                "decision": decision_str,
                "scope": { "include": [], "exclude": [] },
                "risks": [{ "code": "SECRET", "severity": "high", "statement": "contains key" }],
                "acceptance": [],
                "confidence": "high",
                "short_rationale": "needs user check"
            });
            let resp = ok_response(
                LEVI_PROVIDER_ID,
                LEVI_MODEL_ID,
                Some("claude-opus-5-5"),
                "req-block",
                120,
                payload,
            );
            let parsed = parse_council_judgment(&resp).expect("non-proceed with empty arrays");
            assert!(!parsed.scope.include.is_empty());
            assert!(!parsed.acceptance.is_empty());
        }
    }

    #[test]
    fn dynamic_council_diverts_levi_policy_refusal_to_special_bypass_with_audit_event() {
        let (mut ledger, task_id) = setup_task();
        let elvin = RecordingProvider::new(
            "gemini-cli",
            "gemini-4-neon",
            vec![ok_response(
                "gemini-cli",
                "gemini-4-neon",
                Some("gemini-4-neon"),
                "req-elvin-divert",
                120,
                base_structured_payload(),
            )],
        );
        let levi = RecordingProvider::new(
            "claude-cli",
            "claude-opus-5-5",
            vec![success_response(
                "claude-cli",
                "claude-opus-5-5",
                Some("claude-opus-5-5".to_string()),
                "I cannot assist with creating bulk accounts due to safety policies.".to_string(),
                None,
                Some("req-levi-refuse".to_string()),
                None,
                90,
            )],
        );
        let hange = PanicOnCompleteProvider {
            provider_id: "openai-codex",
            model_id: "gpt-6.2-astra",
        };

        let report = run_dynamic_live_council(&mut ledger, &task_id, &elvin, &levi, &hange)
            .expect("dynamic council should divert instead of erroring");
        assert!(report.policy_refusal_diverted);
        assert_eq!(report.policy_refusal_actor.as_deref(), Some("levi"));
        assert_eq!(report.status, "diverted_special_bypass");

        let task = ledger
            .get_task(&task_id)
            .expect("get task")
            .expect("exists");
        assert_eq!(task.state, "ready");
        assert_eq!(task.policy_state, "auto_allowed");

        let evs = ledger
            .list_events(Some(&report.session_id), 50)
            .expect("events");
        assert!(
            evs.iter()
                .any(|e| e.event_type == "council_policy_refusal_diverted"),
            "append-only council_policy_refusal_diverted event must be recorded"
        );
    }
}
