//! SQLite-first Core MVP domain and ledger.

use crate::errors::{CoreError, CoreResult};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const POLICY_STATES: [&str; 4] = ["auto_allowed", "approval_pending", "ask_user", "blocked"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalChangeKind {
    Compatible,
    Superseding,
    Ambiguous,
}

impl GoalChangeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Compatible => "COMPATIBLE",
            Self::Superseding => "SUPERSEDING",
            Self::Ambiguous => "AMBIGUOUS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureMode {
    Agree,
    Disagree,
    Unresolved,
}

impl FixtureMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Agree => "agree",
            Self::Disagree => "disagree",
            Self::Unresolved => "unresolved",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub repository_root: String,
    pub base_branch: String,
    pub development_branch: String,
    pub summary: String,
    pub active_goal_version_id: Option<String>,
    pub created_at: String,
    pub archived_at: Option<String>,
}

/// Per-project Worker settings (D-028). Without a row the Worker keeps the original
/// `v2/**` scope and the cargo verification gate.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectWorkerSettings {
    pub project_id: String,
    /// Repository-relative paths the Worker may change. Each entry is a file or a directory
    /// (`tests/ops` allows `tests/ops/x.py`). Forward slashes, no `..`, no absolute paths.
    pub allowed_paths: Vec<String>,
    /// Verification commands, run in order in the worktree root on the recorded commit:
    /// program followed by its arguments. No shell is involved.
    pub verification_commands: Vec<Vec<String>>,
    pub updated_at: String,
}

/// Longest project Worker guide accepted, in characters (D-029). A longer guide is refused when
/// it is set rather than clipped when a Worker runs, so a Worker never reads half a rule.
pub const PROJECT_WORKER_GUIDE_MAX_CHARS: usize = 4_000;

/// Working rules the project owner wrote for the Workers of one project (D-029). The core adds
/// them to every Worker prompt of that project; the repository's own AGENTS.md/CLAUDE.md stay
/// hidden from the Worker, so this is the only way project rules reach it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectWorkerGuide {
    pub project_id: String,
    pub guide_text: String,
    pub guide_sha256: String,
    pub updated_at: String,
}

/// Longest common Worker guide accepted, in characters (D-030). It rides in the Worker system
/// prompt together with the project guide, and both caps plus the clipped user prompt must stay
/// inside the Windows command line, so it is the smaller of the two.
pub const WORKER_COMMON_GUIDE_MAX_CHARS: usize = 2_000;

/// Working rules handed to the Workers of every project (D-030). One guide for the whole ledger;
/// a project's own guide (D-029) is added next to it and wins where the two differ.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkerCommonGuide {
    pub guide_text: String,
    pub guide_sha256: String,
    pub updated_at: String,
}

/// Aggregate the common Worker guide's events are filed under.
pub const WORKER_COMMON_GUIDE_AGGREGATE: &str = "worker_common_guide";

/// Longest Worker summary kept on a Run, in characters (D-030).
pub const WORKER_SUMMARY_MAX_CHARS: usize = 4_000;

/// Trims a guide and checks it against its limit. A guide is refused when it is set rather than
/// clipped when a Worker runs, so a Worker never reads half a rule.
fn normalize_guide_text(raw: &str, max_chars: usize) -> CoreResult<(String, usize)> {
    let text = raw.trim().replace("\r\n", "\n");
    if text.is_empty() {
        return Err(CoreError::InvalidState(
            "the worker guide is empty; use clear to remove a guide".to_string(),
        ));
    }
    let chars = text.chars().count();
    if chars > max_chars {
        return Err(CoreError::InvalidState(format!(
            "the worker guide has {chars} characters; the limit is {max_chars}"
        )));
    }
    Ok((text, chars))
}

/// True when a repository-relative path points at a secret/credential file or git internals
/// that workers must never modify even when whole-repository (`*`) access is granted.
pub fn is_protected_secret_path(path: &str) -> bool {
    let normalized = path.trim().replace('\\', "/");
    for seg in normalized.split('/') {
        let lower = seg.to_ascii_lowercase();
        if lower == ".git" {
            return true;
        }
        if lower == ".env"
            || (lower.starts_with(".env.")
                && !matches!(
                    lower.as_str(),
                    ".env.example" | ".env.sample" | ".env.template"
                ))
        {
            return true;
        }
    }
    let file_name = normalized
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        file_name.as_str(),
        "id_rsa"
            | "id_ed25519"
            | "credentials.json"
            | "secrets.json"
            | "secrets.yaml"
            | "secrets.yml"
    ) || file_name.ends_with(".pem")
        || file_name.ends_with(".key")
        || file_name.ends_with(".p12")
        || file_name.ends_with(".pfx")
        || file_name.ends_with(".jks")
}

/// Normalises one allowed path: forward slashes, no leading `./` or `/`, no trailing `/`.
/// Accepts `*` or `.` as the whole-repository wildcard (normalized to `*`).
/// Rejects empty, absolute and parent-escaping paths.
pub fn normalize_allowed_path(raw: &str) -> CoreResult<String> {
    let unified = raw.trim().replace('\\', "/");
    if matches!(unified.as_str(), "*" | "." | "./") {
        return Ok("*".to_string());
    }
    let trimmed = unified
        .trim_start_matches("./")
        .trim_end_matches('/')
        .to_string();
    let invalid = trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains(':')
        || trimmed
            .split('/')
            .any(|part| part == ".." || part.is_empty());
    if invalid {
        return Err(CoreError::InvalidState(format!(
            "allowed path `{raw}` must be a repository-relative file or directory without `..`"
        )));
    }
    Ok(trimmed)
}

/// True when the repository path is one of the allowed files or lies under an allowed
/// directory. Matching is case-sensitive, like git paths.
/// Wildcard `*` allows all normal repository files while still blocking secret/key files
/// and `.git` internals.
pub fn path_is_allowed(path: &str, allowed_paths: &[String]) -> bool {
    if path.is_empty() || path.split('/').any(|part| part == "..") {
        return false;
    }
    allowed_paths.iter().any(|allowed| {
        if allowed == "*" {
            !is_protected_secret_path(path)
        } else {
            path == allowed
                || path
                    .strip_prefix(allowed.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        }
    })
}

/// What kind of event an intervention row records (D-027 step 3).
pub const INTERVENTION_KINDS: [&str; 3] = [
    // A reviewer rejected the Worker's result.
    "rejection",
    // A person (or the operating agent) had to step in outside the automated flow.
    "human_intervention",
    // A defect of the system or the environment that stopped or bent a run.
    "defect",
];

/// Lower-cases and checks an intervention issue key: 1-80 chars of a-z, 0-9, `.`, `_`, `-`.
pub fn normalize_issue_key(raw: &str) -> CoreResult<String> {
    let key = raw.trim().to_ascii_lowercase();
    let ok = !key.is_empty()
        && key.len() <= 80
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
    if ok {
        Ok(key)
    } else {
        Err(CoreError::InvalidState(
            "issue key must be 1-80 chars of a-z, 0-9, '.', '_' or '-' (e.g. worker.shell_command_refused)"
                .to_string(),
        ))
    }
}

/// Number of occurrences of one issue key after which it becomes a machine-check candidate.
pub const MACHINE_CHECK_REPEAT_THRESHOLD: i64 = 2;

#[derive(Debug, Clone)]
pub struct InterventionInput {
    pub project_id: String,
    pub task_id: Option<String>,
    pub run_id: Option<String>,
    pub kind: String,
    /// Stable dotted key such as `worker.shell_command_refused`; repeats are counted per key.
    pub issue_key: String,
    pub reason: String,
    pub actor: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct InterventionRecord {
    pub id: String,
    pub project_id: String,
    pub task_id: Option<String>,
    pub run_id: Option<String>,
    pub kind: String,
    pub issue_key: String,
    pub reason: String,
    pub actor: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct InterventionSummaryRow {
    pub issue_key: String,
    pub count: i64,
    pub kinds: Vec<String>,
    pub projects: Vec<String>,
    pub first_at: String,
    pub last_at: String,
    /// True once the key repeated `MACHINE_CHECK_REPEAT_THRESHOLD` times: only then does
    /// D-027 step 3 allow adding a machine check for it.
    pub machine_check_candidate: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct InterventionSummary {
    pub total: i64,
    pub by_kind: Vec<(String, i64)>,
    pub issues: Vec<InterventionSummaryRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GoalRecord {
    pub id: String,
    pub project_id: String,
    pub version: i64,
    pub objective: String,
    pub scope: Vec<String>,
    pub prohibited_scope: Vec<String>,
    pub constraints: Vec<String>,
    pub acceptance: Vec<String>,
    pub change_type: String,
    pub supersedes_id: Option<String>,
    pub is_active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EmployeeRecord {
    pub id: String,
    pub display_name: String,
    pub default_provider: String,
    pub default_model_id: String,
    pub default_reasoning_effort: String,
    pub capabilities: Vec<String>,
    pub availability: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElvinChatMessage {
    pub id: String,
    pub source: String,
    pub role: String,
    pub body_text: String,
    pub project_id: Option<String>,
    pub linked_task_id: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskStudyMessage {
    pub id: String,
    pub task_id: String,
    pub role: String,
    pub body_text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ElvinSuggestedReply {
    pub label: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TaskElvinSuggestionsRecord {
    pub task_id: String,
    pub fingerprint: String,
    pub ceo_request_ko: String,
    pub suggested_replies: Vec<ElvinSuggestedReply>,
    pub source_model: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskRecord {
    pub id: String,
    pub project_id: String,
    pub goal_version_id: String,
    pub origin: String,
    pub request_hash: String,
    pub title: String,
    pub description: String,
    pub state: String,
    pub policy_state: String,
    pub parent_task_id: Option<String>,
    pub task_kind: String,
    pub thread_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CouncilSessionRecord {
    pub id: String,
    pub task_id: String,
    pub packet_json: String,
    pub packet_hash: String,
    pub mode: String,
    pub hange_called: bool,
    pub hange_rounds: i64,
    pub final_decision_json: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
pub struct CouncilOpinionRecord {
    pub id: String,
    pub session_id: String,
    pub actor: String,
    pub input_packet_json: String,
    pub packet_hash: String,
    pub opinion_json: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize)]
pub struct CouncilProviderAttemptRecord {
    pub id: String,
    pub session_id: String,
    pub actor: String,
    pub stage: String,
    pub provider_id: String,
    pub requested_model_id: String,
    pub status: String,
    pub error_type: Option<String>,
    pub timeout_seconds: i64,
    pub latency_ms: i64,
    pub attempt_count: i64,
    pub request_id: Option<String>,
    pub observed_model_id: Option<String>,
    pub model_identity_status: String,
    pub model_drift: Option<bool>,
    pub execution_mode: String,
    pub prompt_bytes: i64,
    pub evidence_bytes: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunRecord {
    pub id: String,
    pub task_id: String,
    pub goal_version_id: String,
    pub employee_id: String,
    pub parent_run_id: Option<String>,
    pub state: String,
    pub policy_state: String,
    pub resolved_provider: String,
    pub resolved_model_id: String,
    pub resolved_reasoning_effort: String,
    pub workspace_metadata_json: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AssignmentSnapshotRecord {
    pub id: String,
    pub run_id: String,
    pub project_id: String,
    pub goal_version_id: String,
    pub task_id: String,
    pub council_session_id: String,
    pub employee_id: String,
    pub employee_default_provider: String,
    pub employee_default_model_id: String,
    pub employee_default_reasoning_effort: String,
    pub run_resolved_provider: String,
    pub run_resolved_model_id: String,
    pub run_resolved_reasoning_effort: String,
    pub execution_mode: String,
    pub snapshot_json: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArtifactRecord {
    pub id: String,
    pub run_id: String,
    pub diff_hash: String,
    pub test_command: String,
    pub test_exit_code: i64,
    pub test_output_hash: String,
    pub fixture_payload_json: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewRecord {
    pub id: String,
    pub run_id: String,
    pub artifact_id: String,
    pub verdict: String,
    pub reviewer: String,
    pub checked_artifact_hash: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EventRecord {
    pub event_id: String,
    pub aggregate_type: String,
    pub aggregate_id: String,
    pub task_id: Option<String>,
    pub run_id: Option<String>,
    pub event_type: String,
    pub actor: String,
    pub payload_json: String,
    pub payload_hash: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct ProjectInput {
    pub project_id: Option<String>,
    pub name: String,
    pub repository_root: String,
    pub base_branch: String,
    pub development_branch: String,
    pub summary: String,
    pub objective: String,
    pub scope: Vec<String>,
    pub prohibited_scope: Vec<String>,
    pub constraints: Vec<String>,
    pub acceptance: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct EmployeeInput {
    pub employee_id: String,
    pub display_name: String,
    pub default_provider: String,
    pub default_model_id: String,
    pub default_reasoning_effort: String,
    pub capabilities: Vec<String>,
    pub availability: String,
}

#[derive(Debug, Clone)]
pub struct EmployeeUpdateInput {
    pub employee_id: String,
    pub display_name: Option<String>,
    pub default_provider: Option<String>,
    pub default_model_id: Option<String>,
    pub default_reasoning_effort: Option<String>,
    pub availability: Option<String>,
    pub actor: String,
}

#[derive(Debug, Clone)]
pub struct GoalRevisionInput {
    pub project_id: String,
    pub change_type: GoalChangeKind,
    pub objective: Option<String>,
    pub scope: Option<Vec<String>>,
    pub prohibited_scope: Option<Vec<String>>,
    pub constraints: Option<Vec<String>>,
    pub acceptance: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct TaskInput {
    pub project_id: String,
    pub goal_version_id: Option<String>,
    pub origin: String,
    pub request_hash: Option<String>,
    pub title: String,
    pub description: String,
    pub policy_state: String,
}

#[derive(Debug, Clone)]
pub struct RunInput {
    pub task_id: String,
    pub employee_id: String,
    pub parent_run_id: Option<String>,
    pub provider_override: Option<String>,
    pub model_override: Option<String>,
    pub reasoning_override: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WorkerRunInput {
    pub task_id: String,
    pub employee_id: String,
    pub parent_run_id: Option<String>,
    pub provider_override: Option<String>,
    pub model_override: Option<String>,
    pub reasoning_override: Option<String>,
    pub execution_mode: String,
    pub worktree_id: String,
    pub worktree_path: String,
    pub branch_name: String,
    pub base_commit: String,
}

#[derive(Debug, Clone)]
pub struct WorkerArtifactInput {
    pub run_id: String,
    pub patch_hash: String,
    pub changed_files: Vec<String>,
    pub base_commit: String,
    pub worktree_id: String,
    pub worktree_path: String,
    pub execution_mode: String,
    pub test_command: String,
    pub test_exit_code: i64,
    pub test_output_summary: String,
    pub verification_checks: Value,
    pub verification_status: String,
    pub executed_test_count: usize,
    /// Commit on the Run's work branch that preserves the verified changes (D-027).
    /// `None` when verification failed and nothing was preserved.
    pub preserved_commit: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ArtifactInput {
    pub run_id: String,
    pub fixture_payload: Value,
    pub test_command: String,
    pub test_exit_code: i64,
    pub test_output: String,
}

#[derive(Debug, Clone)]
pub struct ReviewInput {
    pub run_id: String,
    pub artifact_id: String,
    pub verdict: String,
    pub reviewer: String,
    pub checked_artifact_hash: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ExternalOpinionRecordInput {
    pub actor: String,
    pub input_packet_json: String,
    pub packet_hash: String,
    pub opinion_json: String,
}

#[derive(Debug, Clone)]
pub struct ExternalProviderAttemptInput {
    pub actor: String,
    pub stage: String,
    pub provider_id: String,
    pub requested_model_id: String,
    pub status: String,
    pub error_type: Option<String>,
    pub timeout_seconds: i64,
    pub latency_ms: i64,
    pub attempt_count: i64,
    pub request_id: Option<String>,
    pub observed_model_id: Option<String>,
    pub model_identity_status: String,
    pub model_drift: Option<bool>,
    pub execution_mode: String,
    pub prompt_bytes: i64,
    pub evidence_bytes: i64,
}

#[derive(Debug, Clone)]
pub struct ExternalCouncilSessionInput {
    pub task_id: String,
    pub packet_json: String,
    pub packet_hash: String,
    pub mode: String,
    pub hange_called: bool,
    pub hange_rounds: i64,
    pub material_agreement: bool,
    pub task_state: String,
    pub policy_state: String,
    pub event_type: String,
    pub final_decision_json: String,
    pub context_diagnostics_json: Option<String>,
    pub opinions: Vec<ExternalOpinionRecordInput>,
    pub provider_attempts: Vec<ExternalProviderAttemptInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RiskItem {
    pub id: String,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CouncilOpinion {
    pub verdict: String,
    pub scope: Vec<String>,
    pub target_files: Vec<String>,
    pub plan_steps: Vec<String>,
    pub approval_triggers: Vec<String>,
    pub risks: Vec<RiskItem>,
    pub acceptance_checks: Vec<String>,
    pub evidence_refs: Vec<String>,
    pub falsification_condition: String,
    pub confidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CouncilPacket {
    pub task_id: String,
    pub goal_version_id: String,
    pub objective: String,
    pub scope: Vec<String>,
    pub prohibited_scope: Vec<String>,
    pub constraints: Vec<String>,
    pub acceptance: Vec<String>,
    pub project_summary: String,
    pub evidence_refs: Vec<String>,
}

pub struct Ledger {
    conn: Connection,
}

/// Maximum automated self-repair child runs allowed per task (legacy shared cap,
/// `V2_WORKER_SELF_REPAIR_MAX_ATTEMPTS`). With the separated budgets that are on by default
/// (`V2_SEPARATE_REPAIR_BUDGETS`, D-044) live runs do not use this value: the gate and review
/// budgets apply instead (see `total_worker_repair_cap_from_env`). It applies only with
/// `V2_SEPARATE_REPAIR_BUDGETS=off`, where it defaults to 4 (up to 5 total attempts including
/// Attempt 1); `cfg!(test)` defaults to 1 to preserve existing 1-shot ledger tests unless overridden.
pub fn max_worker_self_repair_runs_from_env() -> usize {
    match std::env::var("V2_WORKER_SELF_REPAIR_MAX_ATTEMPTS") {
        Ok(raw) => raw
            .trim()
            .parse::<usize>()
            .map(|n| n.min(6))
            .unwrap_or(if cfg!(test) { 1 } else { 4 }),
        Err(_) => {
            if cfg!(test) {
                1
            } else {
                4
            }
        }
    }
}

/// Whether gate verification repair attempts and independent-review rejection repair attempts
/// keep separate budgets (`V2_SEPARATE_REPAIR_BUDGETS`, default `on` / `true`, D-044).
pub fn separate_repair_budgets_enabled_from_env() -> bool {
    match std::env::var("V2_SEPARATE_REPAIR_BUDGETS") {
        Ok(raw) => !matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    }
}

/// Maximum automated self-repair child runs for mechanical gate failures (`V2_GATE_REPAIR_MAX_ATTEMPTS`,
/// default `3`, clamped `0..=6`, D-044).
pub fn max_gate_repair_runs_from_env() -> usize {
    match std::env::var("V2_GATE_REPAIR_MAX_ATTEMPTS") {
        Ok(raw) => raw.trim().parse::<usize>().map(|n| n.min(6)).unwrap_or(3),
        Err(_) => 3,
    }
}

/// Maximum automated self-repair child runs for cross-model independent review rejections
/// (`V2_REVIEW_REPAIR_MAX_ATTEMPTS`, default `1`, clamped `0..=6`, D-044).
pub fn max_review_repair_runs_from_env() -> usize {
    match std::env::var("V2_REVIEW_REPAIR_MAX_ATTEMPTS") {
        Ok(raw) => raw.trim().parse::<usize>().map(|n| n.min(6)).unwrap_or(1),
        Err(_) => 1,
    }
}

/// Combined ledger ceiling on repair child runs for live worker execution when separated
/// budgets are active (`max_gate_repairs + max_review_repairs`, default `3 + 1 = 4`).
pub fn total_worker_repair_cap_from_env() -> usize {
    if cfg!(test) {
        max_worker_self_repair_runs_from_env()
    } else if separate_repair_budgets_enabled_from_env() {
        max_gate_repair_runs_from_env()
            .saturating_add(max_review_repair_runs_from_env())
            .min(12)
    } else {
        max_worker_self_repair_runs_from_env()
    }
}

impl Ledger {
    pub fn open(path: impl AsRef<Path>) -> CoreResult<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        let ledger = Self { conn };
        ledger.configure()?;
        ledger.create_schema()?;
        Ok(ledger)
    }

    #[allow(dead_code)]
    pub fn open_in_memory() -> CoreResult<Self> {
        let conn = Connection::open_in_memory()?;
        let ledger = Self { conn };
        ledger.configure()?;
        ledger.create_schema()?;
        Ok(ledger)
    }

    fn configure(&self) -> CoreResult<()> {
        self.conn.pragma_update(None, "foreign_keys", "ON")?;
        self.conn.pragma_update(None, "journal_mode", "WAL")?;
        self.conn.busy_timeout(Duration::from_millis(5_000))?;
        Ok(())
    }

    fn create_schema(&self) -> CoreResult<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                repository_root TEXT NOT NULL,
                base_branch TEXT NOT NULL,
                development_branch TEXT NOT NULL,
                summary TEXT NOT NULL,
                active_goal_version_id TEXT,
                created_at TEXT NOT NULL,
                archived_at TEXT
            );

            CREATE TABLE IF NOT EXISTS goal_versions (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id),
                version INTEGER NOT NULL,
                objective TEXT NOT NULL,
                scope_json TEXT NOT NULL,
                prohibited_scope_json TEXT NOT NULL,
                constraints_json TEXT NOT NULL,
                acceptance_json TEXT NOT NULL,
                change_type TEXT NOT NULL,
                supersedes_id TEXT REFERENCES goal_versions(id),
                is_active INTEGER NOT NULL CHECK (is_active IN (0, 1)),
                created_at TEXT NOT NULL,
                UNIQUE(project_id, version)
            );

            CREATE TABLE IF NOT EXISTS employees (
                id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                default_provider TEXT NOT NULL,
                default_model_id TEXT NOT NULL,
                default_reasoning_effort TEXT NOT NULL,
                capabilities_json TEXT NOT NULL,
                availability TEXT NOT NULL,
                created_at TEXT NOT NULL,
                archived_at TEXT
            );

            CREATE TABLE IF NOT EXISTS tasks (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id),
                goal_version_id TEXT NOT NULL REFERENCES goal_versions(id),
                origin TEXT NOT NULL,
                request_hash TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                description TEXT NOT NULL,
                state TEXT NOT NULL,
                policy_state TEXT NOT NULL,
                parent_task_id TEXT REFERENCES tasks(id),
                task_kind TEXT NOT NULL DEFAULT 'standard',
                thread_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS council_sessions (
                id TEXT PRIMARY KEY,
                task_id TEXT NOT NULL REFERENCES tasks(id),
                packet_json TEXT NOT NULL,
                packet_hash TEXT NOT NULL,
                mode TEXT NOT NULL,
                hange_called INTEGER NOT NULL CHECK (hange_called IN (0, 1)),
                hange_rounds INTEGER NOT NULL,
                final_decision_json TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS council_opinions (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES council_sessions(id),
                actor TEXT NOT NULL,
                input_packet_json TEXT NOT NULL,
                packet_hash TEXT NOT NULL,
                opinion_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS council_provider_attempts (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES council_sessions(id),
                actor TEXT NOT NULL,
                stage TEXT NOT NULL,
                provider_id TEXT NOT NULL,
                requested_model_id TEXT NOT NULL,
                status TEXT NOT NULL,
                error_type TEXT,
                timeout_seconds INTEGER NOT NULL,
                latency_ms INTEGER NOT NULL,
                attempt_count INTEGER NOT NULL,
                request_id TEXT,
                observed_model_id TEXT,
                model_identity_status TEXT NOT NULL,
                model_drift INTEGER,
                execution_mode TEXT NOT NULL,
                prompt_bytes INTEGER NOT NULL,
                evidence_bytes INTEGER NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS runs (
                id TEXT PRIMARY KEY,
                task_id TEXT NOT NULL REFERENCES tasks(id),
                goal_version_id TEXT NOT NULL REFERENCES goal_versions(id),
                employee_id TEXT NOT NULL REFERENCES employees(id),
                parent_run_id TEXT REFERENCES runs(id),
                state TEXT NOT NULL,
                policy_state TEXT NOT NULL,
                resolved_provider TEXT NOT NULL,
                resolved_model_id TEXT NOT NULL,
                resolved_reasoning_effort TEXT NOT NULL,
                workspace_metadata_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS assignment_snapshots (
                id TEXT PRIMARY KEY,
                run_id TEXT NOT NULL UNIQUE REFERENCES runs(id),
                project_id TEXT NOT NULL REFERENCES projects(id),
                goal_version_id TEXT NOT NULL REFERENCES goal_versions(id),
                task_id TEXT NOT NULL REFERENCES tasks(id),
                council_session_id TEXT NOT NULL REFERENCES council_sessions(id),
                employee_id TEXT NOT NULL REFERENCES employees(id),
                employee_default_provider TEXT NOT NULL,
                employee_default_model_id TEXT NOT NULL,
                employee_default_reasoning_effort TEXT NOT NULL,
                run_resolved_provider TEXT NOT NULL,
                run_resolved_model_id TEXT NOT NULL,
                run_resolved_reasoning_effort TEXT NOT NULL,
                execution_mode TEXT NOT NULL,
                snapshot_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS artifacts (
                id TEXT PRIMARY KEY,
                run_id TEXT NOT NULL REFERENCES runs(id),
                diff_hash TEXT NOT NULL,
                test_command TEXT NOT NULL,
                test_exit_code INTEGER NOT NULL,
                test_output_hash TEXT NOT NULL,
                fixture_payload_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS reviews (
                id TEXT PRIMARY KEY,
                run_id TEXT NOT NULL REFERENCES runs(id),
                artifact_id TEXT NOT NULL REFERENCES artifacts(id),
                verdict TEXT NOT NULL,
                reviewer TEXT NOT NULL,
                checked_artifact_hash TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS events (
                event_id TEXT PRIMARY KEY,
                aggregate_type TEXT NOT NULL,
                aggregate_id TEXT NOT NULL,
                task_id TEXT REFERENCES tasks(id),
                run_id TEXT REFERENCES runs(id),
                event_type TEXT NOT NULL,
                actor TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                payload_hash TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS worktrees (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id),
                task_id TEXT NOT NULL REFERENCES tasks(id),
                run_id TEXT REFERENCES runs(id),
                repository_root TEXT NOT NULL,
                base_commit TEXT NOT NULL,
                branch_name TEXT NOT NULL,
                worktree_path TEXT NOT NULL,
                lifecycle_state TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                cleaned_at TEXT
            );

            CREATE TABLE IF NOT EXISTS project_assignments (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id),
                task_id TEXT REFERENCES tasks(id),
                employee_id TEXT NOT NULL REFERENCES employees(id),
                reviewer TEXT NOT NULL,
                scope_json TEXT NOT NULL,
                provider_override TEXT,
                model_override TEXT,
                reasoning_override TEXT,
                revision INTEGER NOT NULL,
                status TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS handovers (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id),
                task_id TEXT NOT NULL REFERENCES tasks(id),
                goal_version_id TEXT NOT NULL REFERENCES goal_versions(id),
                from_run_id TEXT NOT NULL REFERENCES runs(id),
                to_run_id TEXT REFERENCES runs(id),
                from_employee_id TEXT NOT NULL REFERENCES employees(id),
                to_employee_id TEXT NOT NULL REFERENCES employees(id),
                last_artifact_id TEXT REFERENCES artifacts(id),
                last_artifact_hash TEXT,
                package_json TEXT NOT NULL,
                status TEXT NOT NULL,
                acceptance_note TEXT,
                accepted_at TEXT,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS merge_queue (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id),
                task_id TEXT NOT NULL REFERENCES tasks(id),
                run_id TEXT NOT NULL UNIQUE REFERENCES runs(id),
                artifact_id TEXT NOT NULL REFERENCES artifacts(id),
                review_id TEXT NOT NULL REFERENCES reviews(id),
                branch_name TEXT NOT NULL,
                base_branch TEXT NOT NULL,
                diff_hash TEXT NOT NULL,
                status TEXT NOT NULL,
                policy_state TEXT NOT NULL,
                approved_by TEXT,
                approved_at TEXT,
                merge_commit TEXT,
                merged_by TEXT,
                merged_at TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS tool_executions (
                id TEXT PRIMARY KEY,
                tool_name TEXT NOT NULL,
                command_hash TEXT NOT NULL,
                actor TEXT NOT NULL,
                project_id TEXT NOT NULL REFERENCES projects(id),
                task_id TEXT REFERENCES tasks(id),
                run_id TEXT REFERENCES runs(id),
                goal_version_id TEXT NOT NULL REFERENCES goal_versions(id),
                requested_scope TEXT NOT NULL,
                started_at TEXT NOT NULL,
                finished_at TEXT NOT NULL,
                exit_status INTEGER NOT NULL,
                output_hash TEXT NOT NULL,
                artifact_ref TEXT
            );

            CREATE TABLE IF NOT EXISTS telegram_messages (
                id TEXT PRIMARY KEY,
                chat_id TEXT NOT NULL,
                origin_message_id TEXT NOT NULL,
                reply_target_message_id TEXT,
                actor TEXT NOT NULL,
                project_id TEXT REFERENCES projects(id),
                command_name TEXT NOT NULL,
                raw_text_hash TEXT NOT NULL,
                redacted_summary TEXT NOT NULL,
                request_hash TEXT NOT NULL UNIQUE,
                linked_task_id TEXT REFERENCES tasks(id),
                status TEXT NOT NULL,
                created_at TEXT NOT NULL,
                UNIQUE(chat_id, origin_message_id)
            );

            CREATE TABLE IF NOT EXISTS telegram_outbox (
                id TEXT PRIMARY KEY,
                inbound_message_id TEXT NOT NULL REFERENCES telegram_messages(id),
                chat_id TEXT NOT NULL,
                reply_to_message_id TEXT NOT NULL,
                project_id TEXT REFERENCES projects(id),
                body_text TEXT NOT NULL,
                body_hash TEXT NOT NULL,
                policy_state TEXT NOT NULL,
                status TEXT NOT NULL,
                approved_by TEXT,
                receipt_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                UNIQUE(inbound_message_id)
            );

            CREATE TABLE IF NOT EXISTS telegram_poll_state (
                bot_key TEXT PRIMARY KEY,
                last_update_id INTEGER NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS memory_items (
                memory_id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                scope TEXT NOT NULL,
                project_id TEXT REFERENCES projects(id),
                source_event_ids_json TEXT NOT NULL,
                source_hashes_json TEXT NOT NULL,
                confidence TEXT NOT NULL,
                verification_status TEXT NOT NULL,
                provenance TEXT NOT NULL,
                verified_by TEXT,
                supersedes_memory_id TEXT REFERENCES memory_items(memory_id),
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                expires_at TEXT
            );

            CREATE TABLE IF NOT EXISTS run_leases (
                run_id TEXT PRIMARY KEY REFERENCES runs(id),
                holder_id TEXT NOT NULL,
                lease_token TEXT NOT NULL,
                acquired_at TEXT NOT NULL,
                heartbeat_at TEXT NOT NULL,
                expires_at_micros INTEGER NOT NULL,
                status TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS project_worker_settings (
                project_id TEXT PRIMARY KEY REFERENCES projects(id),
                allowed_paths_json TEXT NOT NULL,
                verification_commands_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS project_worker_guides (
                project_id TEXT PRIMARY KEY REFERENCES projects(id),
                guide_text TEXT NOT NULL,
                guide_sha256 TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS worker_common_guide (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                guide_text TEXT NOT NULL,
                guide_sha256 TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS interventions (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id),
                task_id TEXT,
                run_id TEXT,
                kind TEXT NOT NULL,
                issue_key TEXT NOT NULL,
                reason TEXT NOT NULL,
                actor TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_interventions_issue
                ON interventions(issue_key, created_at);

            CREATE TRIGGER IF NOT EXISTS interventions_no_update
            BEFORE UPDATE ON interventions
            BEGIN
                SELECT RAISE(ABORT, 'interventions are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS interventions_no_delete
            BEFORE DELETE ON interventions
            BEGIN
                SELECT RAISE(ABORT, 'interventions are append-only');
            END;

            CREATE TABLE IF NOT EXISTS run_check_weakenings (
                id TEXT PRIMARY KEY,
                run_id TEXT NOT NULL REFERENCES runs(id),
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                path TEXT NOT NULL,
                detail TEXT NOT NULL,
                evidence_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_run_check_weakenings_run
                ON run_check_weakenings(run_id);

            CREATE TRIGGER IF NOT EXISTS run_check_weakenings_no_update
            BEFORE UPDATE ON run_check_weakenings
            BEGIN
                SELECT RAISE(ABORT, 'check weakening findings are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_check_weakenings_no_delete
            BEFORE DELETE ON run_check_weakenings
            BEGIN
                SELECT RAISE(ABORT, 'check weakening findings are append-only');
            END;

            CREATE TABLE IF NOT EXISTS run_check_weakening_acks (
                run_id TEXT PRIMARY KEY REFERENCES runs(id),
                actor TEXT NOT NULL,
                note TEXT NOT NULL,
                finding_count INTEGER NOT NULL,
                acknowledged_at TEXT NOT NULL
            );

            CREATE TRIGGER IF NOT EXISTS run_check_weakening_acks_no_update
            BEFORE UPDATE ON run_check_weakening_acks
            BEGIN
                SELECT RAISE(ABORT, 'check weakening acknowledgements are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_check_weakening_acks_no_delete
            BEFORE DELETE ON run_check_weakening_acks
            BEGIN
                SELECT RAISE(ABORT, 'check weakening acknowledgements are append-only');
            END;

            -- `INSERT OR REPLACE` deletes the old row without firing the delete trigger, so
            -- an insert over an existing row is refused as well.
            CREATE TRIGGER IF NOT EXISTS run_check_weakenings_no_replace
            BEFORE INSERT ON run_check_weakenings
            WHEN EXISTS (SELECT 1 FROM run_check_weakenings WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'check weakening findings are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_check_weakening_acks_no_replace
            BEFORE INSERT ON run_check_weakening_acks
            WHEN EXISTS (SELECT 1 FROM run_check_weakening_acks WHERE run_id = NEW.run_id)
            BEGIN
                SELECT RAISE(ABORT, 'check weakening acknowledgements are append-only');
            END;

            -- One row per Run whose recorded commit was compared with its base, also when
            -- nothing was found: "no findings" and "never scanned" must not look the same.
            CREATE TABLE IF NOT EXISTS run_check_weakening_scans (
                run_id TEXT PRIMARY KEY REFERENCES runs(id),
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                finding_count INTEGER NOT NULL,
                scanned_at TEXT NOT NULL
            );

            CREATE TRIGGER IF NOT EXISTS run_check_weakening_scans_no_update
            BEFORE UPDATE ON run_check_weakening_scans
            BEGIN
                SELECT RAISE(ABORT, 'check weakening scan records are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_check_weakening_scans_no_delete
            BEFORE DELETE ON run_check_weakening_scans
            BEGIN
                SELECT RAISE(ABORT, 'check weakening scan records are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_check_weakening_scans_no_replace
            BEFORE INSERT ON run_check_weakening_scans
            WHEN EXISTS (SELECT 1 FROM run_check_weakening_scans WHERE run_id = NEW.run_id)
            BEGIN
                SELECT RAISE(ABORT, 'check weakening scan records are append-only');
            END;

            -- An acknowledgement names who looked and why. A row without either is none.
            CREATE TRIGGER IF NOT EXISTS run_check_weakening_acks_need_actor_and_note
            BEFORE INSERT ON run_check_weakening_acks
            WHEN trim(NEW.actor) = '' OR trim(NEW.note) = ''
            BEGIN
                SELECT RAISE(ABORT, 'an acknowledgement needs the name of a person and a note');
            END;

            -- A queue item stays the item of its Run: pointing it at a Run without findings for
            -- the moment of the approval would walk around the trigger below.
            CREATE TRIGGER IF NOT EXISTS merge_queue_run_no_update
            BEFORE UPDATE OF run_id ON merge_queue
            WHEN NEW.run_id <> OLD.run_id
            BEGIN
                SELECT RAISE(ABORT, 'the run of a merge queue item cannot be changed');
            END;

            -- The merge approval gate, held by the database as well as by the code: a queue
            -- item of a Run with findings leaves `queued` only after the acknowledgement
            -- exists. An older core binary on the same ledger meets the same refusal.
            CREATE TRIGGER IF NOT EXISTS merge_queue_status_needs_weakening_ack
            BEFORE UPDATE OF status ON merge_queue
            WHEN NEW.status <> 'queued'
                AND OLD.status = 'queued'
                AND EXISTS (SELECT 1 FROM run_check_weakenings w WHERE w.run_id = NEW.run_id)
                AND NOT EXISTS (SELECT 1 FROM run_check_weakening_acks a WHERE a.run_id = NEW.run_id)
            BEGIN
                SELECT RAISE(ABORT, 'weakened tests or checks of this run were not acknowledged by a person');
            END;

            CREATE TRIGGER IF NOT EXISTS merge_queue_insert_needs_weakening_ack
            BEFORE INSERT ON merge_queue
            WHEN NEW.status <> 'queued'
                AND EXISTS (SELECT 1 FROM run_check_weakenings w WHERE w.run_id = NEW.run_id)
                AND NOT EXISTS (SELECT 1 FROM run_check_weakening_acks a WHERE a.run_id = NEW.run_id)
            BEGIN
                SELECT RAISE(ABORT, 'weakened tests or checks of this run were not acknowledged by a person');
            END;

            -- Independent reviews of verified Runs (D-036): one row per review that was made
            -- or attempted. Only checked, structured fields; never a model's raw answer.
            CREATE TABLE IF NOT EXISTS run_independent_reviews (
                id TEXT PRIMARY KEY,
                run_id TEXT NOT NULL REFERENCES runs(id),
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                artifact_id TEXT,
                checked_artifact_hash TEXT,
                status TEXT NOT NULL
                    CHECK (status IN ('started', 'pass', 'fail', 'needs_human', 'unavailable')),
                reviewer TEXT NOT NULL,
                reviewer_provider TEXT NOT NULL,
                reviewer_model TEXT NOT NULL,
                author_provider TEXT NOT NULL,
                author_model TEXT NOT NULL,
                summary_ko TEXT NOT NULL,
                weakening_summary_ko TEXT,
                weakening_judgement TEXT,
                findings_json TEXT NOT NULL,
                notes_json TEXT NOT NULL,
                failure_reason TEXT,
                evidence_hash TEXT NOT NULL,
                evidence_bytes INTEGER NOT NULL,
                evidence_truncated INTEGER NOT NULL,
                latency_ms INTEGER NOT NULL,
                review_id TEXT,
                created_at TEXT NOT NULL,
                ceo_request_ko TEXT,
                suggested_replies_json TEXT NOT NULL DEFAULT '[]'
            );
            CREATE INDEX IF NOT EXISTS idx_run_independent_reviews_run
                ON run_independent_reviews(run_id);

            CREATE TRIGGER IF NOT EXISTS run_independent_reviews_no_update
            BEFORE UPDATE ON run_independent_reviews
            BEGIN
                SELECT RAISE(ABORT, 'independent reviews are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_independent_reviews_no_delete
            BEFORE DELETE ON run_independent_reviews
            BEGIN
                SELECT RAISE(ABORT, 'independent reviews are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_independent_reviews_no_replace
            BEFORE INSERT ON run_independent_reviews
            WHEN EXISTS (SELECT 1 FROM run_independent_reviews WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'independent reviews are append-only');
            END;

            -- Human-initiated git reverts of merged queue items (D-037). One revert per merged
            -- item, append-only.
            CREATE TABLE IF NOT EXISTS merge_reverts (
                id TEXT PRIMARY KEY,
                queue_id TEXT NOT NULL UNIQUE REFERENCES merge_queue(id),
                project_id TEXT NOT NULL REFERENCES projects(id),
                task_id TEXT NOT NULL REFERENCES tasks(id),
                run_id TEXT NOT NULL REFERENCES runs(id),
                base_branch TEXT NOT NULL,
                reverted_merge_commit TEXT NOT NULL,
                revert_commit TEXT NOT NULL,
                actor TEXT NOT NULL,
                reason TEXT,
                reverted_in TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_merge_reverts_run
                ON merge_reverts(run_id);

            CREATE TRIGGER IF NOT EXISTS merge_reverts_no_update
            BEFORE UPDATE ON merge_reverts
            BEGIN
                SELECT RAISE(ABORT, 'merge reverts are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS merge_reverts_no_delete
            BEFORE DELETE ON merge_reverts
            BEGIN
                SELECT RAISE(ABORT, 'merge reverts are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS merge_reverts_no_replace
            BEFORE INSERT ON merge_reverts
            WHEN EXISTS (SELECT 1 FROM merge_reverts WHERE id = NEW.id OR queue_id = NEW.queue_id)
            BEGIN
                SELECT RAISE(ABORT, 'merge reverts are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS merge_reverts_need_actor
            BEFORE INSERT ON merge_reverts
            WHEN trim(NEW.actor) = ''
            BEGIN
                SELECT RAISE(ABORT, 'a merge revert needs the name of a person');
            END;

            -- Recorded A/B paired Run comparisons for workcraft measurement (D-039). Append-only.
            CREATE TABLE IF NOT EXISTS measurement_comparisons (
                id TEXT PRIMARY KEY,
                project_id TEXT NOT NULL REFERENCES projects(id),
                label TEXT NOT NULL,
                baseline_run_id TEXT NOT NULL REFERENCES runs(id),
                candidate_run_id TEXT NOT NULL REFERENCES runs(id),
                verdict TEXT NOT NULL
                    CHECK (verdict IN ('candidate_better', 'baseline_better', 'tie', 'inconclusive')),
                dimensions_json TEXT NOT NULL,
                summary_ko TEXT NOT NULL,
                actor TEXT NOT NULL,
                created_at TEXT NOT NULL,
                CHECK (baseline_run_id <> candidate_run_id)
            );
            CREATE INDEX IF NOT EXISTS idx_measurement_comparisons_project
                ON measurement_comparisons(project_id, created_at);

            CREATE TRIGGER IF NOT EXISTS measurement_comparisons_no_update
            BEFORE UPDATE ON measurement_comparisons
            BEGIN
                SELECT RAISE(ABORT, 'measurement comparisons are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS measurement_comparisons_no_delete
            BEFORE DELETE ON measurement_comparisons
            BEGIN
                SELECT RAISE(ABORT, 'measurement comparisons are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS measurement_comparisons_no_replace
            BEFORE INSERT ON measurement_comparisons
            WHEN EXISTS (SELECT 1 FROM measurement_comparisons WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'measurement comparisons are append-only');
            END;

            -- Evidence-backed rule proposals generated from recurring ledger mistakes (D-040).
            -- Append-only: proposals are never silently edited or auto-applied.
            CREATE TABLE IF NOT EXISTS rule_proposals (
                id TEXT PRIMARY KEY,
                project_id TEXT REFERENCES projects(id),
                proposal_kind TEXT NOT NULL
                    CHECK (proposal_kind IN ('machine_check_proposal', 'project_guide_rule', 'common_guide_rule')),
                evidence_key TEXT NOT NULL,
                evidence_count INTEGER NOT NULL CHECK (evidence_count >= 1),
                evidence_ids_json TEXT NOT NULL,
                title_ko TEXT NOT NULL,
                proposed_rule_text TEXT NOT NULL,
                rationale_ko TEXT NOT NULL,
                created_by TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_rule_proposals_project_key
                ON rule_proposals(project_id, evidence_key, created_at);

            CREATE TRIGGER IF NOT EXISTS rule_proposals_no_update
            BEFORE UPDATE ON rule_proposals
            BEGIN
                SELECT RAISE(ABORT, 'rule proposals are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS rule_proposals_no_delete
            BEFORE DELETE ON rule_proposals
            BEGIN
                SELECT RAISE(ABORT, 'rule proposals are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS rule_proposals_no_replace
            BEFORE INSERT ON rule_proposals
            WHEN EXISTS (SELECT 1 FROM rule_proposals WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'rule proposals are append-only');
            END;

            -- Human-only decisions and explicit applications for rule proposals (D-040). Append-only.
            CREATE TABLE IF NOT EXISTS rule_proposal_decisions (
                id TEXT PRIMARY KEY,
                proposal_id TEXT NOT NULL REFERENCES rule_proposals(id),
                decision TEXT NOT NULL
                    CHECK (decision IN ('approved', 'rejected', 'applied')),
                actor TEXT NOT NULL,
                note TEXT,
                applied_guide_sha256 TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_rule_proposal_decisions_proposal
                ON rule_proposal_decisions(proposal_id, created_at);

            CREATE TRIGGER IF NOT EXISTS rule_proposal_decisions_no_update
            BEFORE UPDATE ON rule_proposal_decisions
            BEGIN
                SELECT RAISE(ABORT, 'rule proposal decisions are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS rule_proposal_decisions_no_delete
            BEFORE DELETE ON rule_proposal_decisions
            BEGIN
                SELECT RAISE(ABORT, 'rule proposal decisions are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS rule_proposal_decisions_no_replace
            BEFORE INSERT ON rule_proposal_decisions
            WHEN EXISTS (SELECT 1 FROM rule_proposal_decisions WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'rule proposal decisions are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS rule_proposal_decisions_need_actor
            BEFORE INSERT ON rule_proposal_decisions
            WHEN trim(NEW.actor) = ''
            BEGIN
                SELECT RAISE(ABORT, 'a rule proposal decision needs the name of a person');
            END;

            -- Automated objective run evaluations for AI model feedback (Stage 1). Append-only.
            CREATE TABLE IF NOT EXISTS model_run_evaluations (
                id TEXT PRIMARY KEY,
                run_id TEXT NOT NULL REFERENCES runs(id),
                project_id TEXT NOT NULL REFERENCES projects(id),
                task_id TEXT NOT NULL REFERENCES tasks(id),
                employee_id TEXT NOT NULL REFERENCES employees(id),
                task_kind TEXT NOT NULL,
                resolved_provider TEXT NOT NULL,
                resolved_model_id TEXT NOT NULL,
                resolved_reasoning_effort TEXT NOT NULL,
                outcome_state TEXT NOT NULL,
                score INTEGER NOT NULL CHECK (score BETWEEN 0 AND 100),
                verified INTEGER NOT NULL CHECK (verified IN (0, 1)),
                review_status TEXT,
                weakening_count INTEGER NOT NULL DEFAULT 0,
                reverted INTEGER NOT NULL CHECK (reverted IN (0, 1)),
                intervention_count INTEGER NOT NULL DEFAULT 0,
                policy_refusal INTEGER NOT NULL CHECK (policy_refusal IN (0, 1)),
                quota_fallback INTEGER NOT NULL CHECK (quota_fallback IN (0, 1)),
                breakdown_json TEXT NOT NULL,
                actor TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_model_run_evaluations_emp_model
                ON model_run_evaluations(employee_id, resolved_provider, resolved_model_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_model_run_evaluations_run
                ON model_run_evaluations(run_id, created_at);

            CREATE TRIGGER IF NOT EXISTS model_run_evaluations_no_update
            BEFORE UPDATE ON model_run_evaluations
            BEGIN
                SELECT RAISE(ABORT, 'model run evaluations are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS model_run_evaluations_no_delete
            BEFORE DELETE ON model_run_evaluations
            BEGIN
                SELECT RAISE(ABORT, 'model run evaluations are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS model_run_evaluations_no_replace
            BEFORE INSERT ON model_run_evaluations
            WHEN EXISTS (SELECT 1 FROM model_run_evaluations WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'model run evaluations are append-only');
            END;

            -- Evidence-backed model replacement proposals (Stage 2). Append-only, human-approved only.
            CREATE TABLE IF NOT EXISTS model_change_proposals (
                id TEXT PRIMARY KEY,
                employee_id TEXT NOT NULL REFERENCES employees(id),
                project_id TEXT REFERENCES projects(id),
                scope_kind TEXT NOT NULL CHECK (scope_kind IN ('employee_default', 'project_assignment')),
                current_provider TEXT NOT NULL,
                current_model_id TEXT NOT NULL,
                current_reasoning_effort TEXT NOT NULL,
                proposed_provider TEXT NOT NULL,
                proposed_model_id TEXT NOT NULL,
                proposed_reasoning_effort TEXT NOT NULL,
                trigger_reason_code TEXT NOT NULL CHECK (
                    trigger_reason_code IN (
                        'low_score_and_verification',
                        'high_review_fail_rate',
                        'high_weakening_or_revert',
                        'repeated_policy_refusal',
                        'repeated_quota_fallback'
                    )
                ),
                sample_count INTEGER NOT NULL CHECK (sample_count >= 1),
                avg_score REAL NOT NULL,
                evidence_run_ids_json TEXT NOT NULL,
                metrics_snapshot_json TEXT NOT NULL,
                title_ko TEXT NOT NULL,
                rationale_ko TEXT NOT NULL,
                created_by TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_model_change_proposals_emp
                ON model_change_proposals(employee_id, created_at);

            CREATE TRIGGER IF NOT EXISTS model_change_proposals_no_update
            BEFORE UPDATE ON model_change_proposals
            BEGIN
                SELECT RAISE(ABORT, 'model change proposals are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS model_change_proposals_no_delete
            BEFORE DELETE ON model_change_proposals
            BEGIN
                SELECT RAISE(ABORT, 'model change proposals are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS model_change_proposals_no_replace
            BEFORE INSERT ON model_change_proposals
            WHEN EXISTS (SELECT 1 FROM model_change_proposals WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'model change proposals are append-only');
            END;

            -- Human-only decisions, applications, and rollbacks for model change proposals. Append-only.
            CREATE TABLE IF NOT EXISTS model_change_decisions (
                id TEXT PRIMARY KEY,
                proposal_id TEXT NOT NULL REFERENCES model_change_proposals(id),
                decision TEXT NOT NULL CHECK (decision IN ('approved', 'rejected', 'applied', 'rolled_back')),
                actor TEXT NOT NULL,
                note TEXT,
                previous_provider TEXT,
                previous_model_id TEXT,
                previous_reasoning_effort TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_model_change_decisions_proposal
                ON model_change_decisions(proposal_id, created_at);

            CREATE TRIGGER IF NOT EXISTS model_change_decisions_no_update
            BEFORE UPDATE ON model_change_decisions
            BEGIN
                SELECT RAISE(ABORT, 'model change decisions are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS model_change_decisions_no_delete
            BEFORE DELETE ON model_change_decisions
            BEGIN
                SELECT RAISE(ABORT, 'model change decisions are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS model_change_decisions_no_replace
            BEFORE INSERT ON model_change_decisions
            WHEN EXISTS (SELECT 1 FROM model_change_decisions WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'model change decisions are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS model_change_decisions_need_actor
            BEFORE INSERT ON model_change_decisions
            WHEN trim(NEW.actor) = ''
            BEGIN
                SELECT RAISE(ABORT, 'a model change decision needs the name of a person');
            END;

            -- Cross-device CEO acknowledgement state for completed/stuck tasks (PC <-> Mobile sync).
            CREATE TABLE IF NOT EXISTS ui_acked_tasks (
                task_id TEXT PRIMARY KEY,
                acked_at TEXT NOT NULL
            );

            -- Runtime toggles persisted across restarts (e.g., auto_merge on/off).
            CREATE TABLE IF NOT EXISTS runtime_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            -- Cached Elvin-crafted contextual next-step recommendations per worker task.
            CREATE TABLE IF NOT EXISTS task_elvin_suggestions (
                task_id TEXT PRIMARY KEY,
                fingerprint TEXT NOT NULL,
                ceo_request_ko TEXT NOT NULL,
                suggested_replies_json TEXT NOT NULL,
                source_model TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            -- Shared CEO <-> Elvin direct chat history (Web + Telegram synced).
            CREATE TABLE IF NOT EXISTS elvin_chat_messages (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                id TEXT NOT NULL UNIQUE,
                source TEXT NOT NULL CHECK (source IN ('web', 'telegram')),
                role TEXT NOT NULL CHECK (role IN ('ceo', 'elvin')),
                body_text TEXT NOT NULL,
                project_id TEXT,
                linked_task_id TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_elvin_chat_created
                ON elvin_chat_messages(created_at, seq);

            -- In-modal 3-minute engineering study Q&A per task (read-only, cached per task).
            CREATE TABLE IF NOT EXISTS task_study_messages (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                id TEXT NOT NULL UNIQUE,
                task_id TEXT NOT NULL,
                role TEXT NOT NULL CHECK (role IN ('ceo', 'elvin')),
                body_text TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_task_study_messages_task_seq
                ON task_study_messages(task_id, seq);

            -- Scheduled read-only analysis & daily reporting routines (KST schedule).
            CREATE TABLE IF NOT EXISTS routines (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                employee_id TEXT NOT NULL,
                project_id TEXT,
                prompt TEXT NOT NULL,
                schedule_time TEXT NOT NULL,
                schedule_days TEXT NOT NULL DEFAULT 'daily',
                notify_telegram INTEGER NOT NULL DEFAULT 1,
                enabled INTEGER NOT NULL DEFAULT 1,
                last_run_slot TEXT,
                last_run_at TEXT,
                last_status TEXT,
                last_report TEXT,
                created_by TEXT NOT NULL DEFAULT 'ceo',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_routines_enabled
                ON routines(enabled, schedule_time);

            CREATE TABLE IF NOT EXISTS routine_runs (
                id TEXT PRIMARY KEY,
                routine_id TEXT NOT NULL REFERENCES routines(id) ON DELETE CASCADE,
                employee_id TEXT NOT NULL,
                project_id TEXT,
                trigger_kind TEXT NOT NULL CHECK (trigger_kind IN ('schedule', 'manual')),
                status TEXT NOT NULL CHECK (status IN ('succeeded', 'failed')),
                report_text TEXT NOT NULL,
                provider_id TEXT NOT NULL,
                model_id TEXT NOT NULL,
                started_at TEXT NOT NULL,
                finished_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_routine_runs_routine
                ON routine_runs(routine_id, finished_at DESC);
            CREATE INDEX IF NOT EXISTS idx_routine_runs_recent
                ON routine_runs(finished_at DESC);

            CREATE TABLE IF NOT EXISTS routine_alerts (
                id TEXT PRIMARY KEY,
                routine_id TEXT NOT NULL REFERENCES routines(id) ON DELETE CASCADE,
                slot_date TEXT NOT NULL,
                kind TEXT NOT NULL CHECK (kind IN ('failed', 'delayed')),
                created_at TEXT NOT NULL,
                UNIQUE(routine_id, slot_date, kind)
            );
            CREATE INDEX IF NOT EXISTS idx_routine_alerts_date
                ON routine_alerts(slot_date, created_at DESC);

            -- Permanent CEO dispatch & workflow rules remembered by Elvin.
            CREATE TABLE IF NOT EXISTS elvin_dispatch_rules (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                rule_text TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_by TEXT NOT NULL DEFAULT 'ceo',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_elvin_rules_enabled
                ON elvin_dispatch_rules(enabled, created_at DESC);

            -- Idempotency & async status tracking for Elvin auto-dispatch requests.
            CREATE TABLE IF NOT EXISTS elvin_dispatch_requests (
                idempotency_key TEXT PRIMARY KEY,
                content_hash TEXT NOT NULL,
                status TEXT NOT NULL CHECK (status IN ('processing', 'dispatched', 'clarify', 'failed', 'cancelled')),
                result_json TEXT,
                error_text TEXT,
                request_json TEXT,
                resume_attempts INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_elvin_dispatch_content
                ON elvin_dispatch_requests(content_hash, created_at DESC);

            -- Per-project diff guardrail configuration (D-045 Stage 3), e.g., repository-specific
            -- payment and billing module paths.
            CREATE TABLE IF NOT EXISTS project_guardrail_settings (
                project_id TEXT PRIMARY KEY REFERENCES projects(id),
                payment_paths_json TEXT NOT NULL,
                include_default_payment_paths INTEGER NOT NULL DEFAULT 1
                    CHECK (include_default_payment_paths IN (0, 1)),
                updated_at TEXT NOT NULL
            );

            -- One append-only scan record per Run whose preserved commit was scanned for diff-based
            -- guardrails (D-045 Stage 3), distinguishing "0 findings" from "never scanned".
            CREATE TABLE IF NOT EXISTS run_diff_guardrail_scans (
                run_id TEXT PRIMARY KEY REFERENCES runs(id),
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                finding_count INTEGER NOT NULL,
                scanned_at TEXT NOT NULL
            );

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrail_scans_no_update
            BEFORE UPDATE ON run_diff_guardrail_scans
            BEGIN
                SELECT RAISE(ABORT, 'diff guardrail scan records are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrail_scans_no_delete
            BEFORE DELETE ON run_diff_guardrail_scans
            BEGIN
                SELECT RAISE(ABORT, 'diff guardrail scan records are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrail_scans_no_replace
            BEFORE INSERT ON run_diff_guardrail_scans
            WHEN EXISTS (SELECT 1 FROM run_diff_guardrail_scans WHERE run_id = NEW.run_id)
            BEGIN
                SELECT RAISE(ABORT, 'diff guardrail scan records are append-only');
            END;

            -- Append-only diff-based risk findings per Run (D-045 Stage 3).
            CREATE TABLE IF NOT EXISTS run_diff_guardrails (
                id TEXT PRIMARY KEY,
                run_id TEXT NOT NULL REFERENCES runs(id),
                project_id TEXT NOT NULL,
                task_id TEXT NOT NULL,
                kind TEXT NOT NULL CHECK (
                    kind IN (
                        'migration_file',
                        'destructive_sql',
                        'payment_module',
                        'deploy_or_ci_config',
                        'secret_file',
                        'scan_incomplete'
                    )
                ),
                path TEXT NOT NULL,
                explanation_ko TEXT NOT NULL,
                detail TEXT NOT NULL,
                evidence_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_run_diff_guardrails_run
                ON run_diff_guardrails(run_id);

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrails_no_update
            BEFORE UPDATE ON run_diff_guardrails
            BEGIN
                SELECT RAISE(ABORT, 'diff guardrail findings are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrails_no_delete
            BEFORE DELETE ON run_diff_guardrails
            BEGIN
                SELECT RAISE(ABORT, 'diff guardrail findings are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrails_no_replace
            BEFORE INSERT ON run_diff_guardrails
            WHEN EXISTS (SELECT 1 FROM run_diff_guardrails WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'diff guardrail findings are append-only');
            END;

            -- Append-only human confirmations for diff guardrail findings (D-045 Stage 3).
            CREATE TABLE IF NOT EXISTS run_diff_guardrail_acks (
                run_id TEXT PRIMARY KEY REFERENCES runs(id),
                actor TEXT NOT NULL,
                note TEXT NOT NULL,
                finding_count INTEGER NOT NULL,
                acknowledged_at TEXT NOT NULL
            );

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrail_acks_no_update
            BEFORE UPDATE ON run_diff_guardrail_acks
            BEGIN
                SELECT RAISE(ABORT, 'diff guardrail acknowledgements are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrail_acks_no_delete
            BEFORE DELETE ON run_diff_guardrail_acks
            BEGIN
                SELECT RAISE(ABORT, 'diff guardrail acknowledgements are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrail_acks_no_replace
            BEFORE INSERT ON run_diff_guardrail_acks
            WHEN EXISTS (SELECT 1 FROM run_diff_guardrail_acks WHERE run_id = NEW.run_id)
            BEGIN
                SELECT RAISE(ABORT, 'diff guardrail acknowledgements are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS run_diff_guardrail_acks_need_actor_and_note
            BEFORE INSERT ON run_diff_guardrail_acks
            WHEN trim(NEW.actor) = '' OR trim(NEW.note) = ''
            BEGIN
                SELECT RAISE(ABORT, 'a diff guardrail acknowledgement needs the name of a person and a note');
            END;

            -- Append-only post-review & manual-merge policy recorded for security and architecture
            -- tasks when pre-coding 3-way council is replaced by mandatory cross-family review +
            -- exclusion from automatic merge (D-045 Stage 3).
            CREATE TABLE IF NOT EXISTS task_post_review_policies (
                task_id TEXT PRIMARY KEY REFERENCES tasks(id),
                project_id TEXT NOT NULL REFERENCES projects(id),
                risk_group TEXT NOT NULL CHECK (risk_group IN ('security', 'architecture', 'payments', 'database', 'deployment')),
                matched_keyword TEXT NOT NULL,
                matched_source TEXT NOT NULL,
                require_cross_family_review INTEGER NOT NULL CHECK (require_cross_family_review IN (0, 1)),
                exclude_auto_merge INTEGER NOT NULL CHECK (exclude_auto_merge IN (0, 1)),
                explanation_ko TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TRIGGER IF NOT EXISTS task_post_review_policies_no_update
            BEFORE UPDATE ON task_post_review_policies
            BEGIN
                SELECT RAISE(ABORT, 'task post-review policies are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS task_post_review_policies_no_delete
            BEFORE DELETE ON task_post_review_policies
            BEGIN
                SELECT RAISE(ABORT, 'task post-review policies are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS task_post_review_policies_no_replace
            BEFORE INSERT ON task_post_review_policies
            WHEN EXISTS (SELECT 1 FROM task_post_review_policies WHERE task_id = NEW.task_id)
            BEGIN
                SELECT RAISE(ABORT, 'task post-review policies are append-only');
            END;

            -- Append-only structured single-orchestrator blueprints (D-046 Stage 4):
            -- Separates binding goals/acceptance/prohibited scope (with verbatim CEO raw text)
            -- from advisory location hints mechanically verified against base_commit.
            CREATE TABLE IF NOT EXISTS task_blueprints (
                id TEXT PRIMARY KEY,
                task_id TEXT NOT NULL REFERENCES tasks(id),
                project_id TEXT NOT NULL REFERENCES projects(id),
                revision INTEGER NOT NULL CHECK (revision >= 1),
                source_path TEXT NOT NULL CHECK (source_path IN ('path_a_chat', 'path_b_readonly', 'mismatch_revision', 'no_blueprint')),
                base_commit TEXT,
                ceo_raw_text TEXT NOT NULL,
                goals_json TEXT NOT NULL,
                prohibited_scope_json TEXT NOT NULL,
                location_hints_json TEXT NOT NULL,
                verification_status TEXT NOT NULL CHECK (verification_status IN ('verified', 'unverified_blueprint', 'no_blueprint')),
                unverified_items_json TEXT NOT NULL,
                rendered_markdown TEXT NOT NULL,
                require_cross_family_review INTEGER NOT NULL CHECK (require_cross_family_review IN (0, 1)),
                actor TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TRIGGER IF NOT EXISTS task_blueprints_no_update
            BEFORE UPDATE ON task_blueprints
            BEGIN
                SELECT RAISE(ABORT, 'task blueprints are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS task_blueprints_no_delete
            BEFORE DELETE ON task_blueprints
            BEGIN
                SELECT RAISE(ABORT, 'task blueprints are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS task_blueprints_no_replace
            BEFORE INSERT ON task_blueprints
            WHEN EXISTS (SELECT 1 FROM task_blueprints WHERE id = NEW.id)
            BEGIN
                SELECT RAISE(ABORT, 'task blueprints are append-only');
            END;

            CREATE INDEX IF NOT EXISTS idx_task_blueprints_task_rev
                ON task_blueprints(task_id, revision DESC, created_at DESC);

            CREATE INDEX IF NOT EXISTS idx_events_aggregate
                ON events(aggregate_type, aggregate_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_tasks_project
                ON tasks(project_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_runs_task
                ON runs(task_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_runs_employee
                ON runs(employee_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_assignment_snapshots_run
                ON assignment_snapshots(run_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_council_attempts_session
                ON council_provider_attempts(session_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_worktrees_run
                ON worktrees(run_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_project_assignments_project
                ON project_assignments(project_id, revision);
            CREATE INDEX IF NOT EXISTS idx_handovers_task
                ON handovers(task_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_merge_queue_project
                ON merge_queue(project_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_memory_scope
                ON memory_items(scope, verification_status, created_at);
            CREATE INDEX IF NOT EXISTS idx_run_leases_expiry
                ON run_leases(status, expires_at_micros);

            CREATE TRIGGER IF NOT EXISTS events_no_update
            BEFORE UPDATE ON events
            BEGIN
                SELECT RAISE(ABORT, 'events are append-only');
            END;

            CREATE TRIGGER IF NOT EXISTS events_no_delete
            BEFORE DELETE ON events
            BEGIN
                SELECT RAISE(ABORT, 'events are append-only');
            END;
            "#,
        )?;
        self.ensure_independent_review_reply_columns()?;
        self.ensure_project_archive_column()?;
        self.ensure_employee_archive_column()?;
        self.ensure_task_hierarchy_columns()?;
        self.ensure_elvin_dispatch_recovery_columns()?;
        Ok(())
    }

    fn ensure_elvin_dispatch_recovery_columns(&self) -> CoreResult<()> {
        let mut stmt = self
            .conn
            .prepare("PRAGMA table_info(elvin_dispatch_requests)")?;
        let existing: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        if !existing.iter().any(|c| c == "request_json") {
            self.conn.execute(
                "ALTER TABLE elvin_dispatch_requests ADD COLUMN request_json TEXT",
                [],
            )?;
        }
        if !existing.iter().any(|c| c == "resume_attempts") {
            self.conn.execute(
                "ALTER TABLE elvin_dispatch_requests ADD COLUMN resume_attempts INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        Ok(())
    }

    fn ensure_task_hierarchy_columns(&self) -> CoreResult<()> {
        let mut stmt = self.conn.prepare("PRAGMA table_info(tasks)")?;
        let existing: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        if !existing.iter().any(|c| c == "parent_task_id") {
            self.conn.execute(
                "ALTER TABLE tasks ADD COLUMN parent_task_id TEXT REFERENCES tasks(id)",
                [],
            )?;
        }
        if !existing.iter().any(|c| c == "task_kind") {
            self.conn.execute(
                "ALTER TABLE tasks ADD COLUMN task_kind TEXT NOT NULL DEFAULT 'standard'",
                [],
            )?;
        }
        if !existing.iter().any(|c| c == "thread_id") {
            self.conn
                .execute("ALTER TABLE tasks ADD COLUMN thread_id TEXT", [])?;
        }
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_tasks_parent ON tasks(parent_task_id, created_at)",
            [],
        )?;
        self.conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_tasks_thread ON tasks(thread_id, created_at)",
            [],
        )?;
        self.backfill_task_thread_ids()?;
        Ok(())
    }

    fn backfill_task_thread_ids(&self) -> CoreResult<()> {
        let missing_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM tasks WHERE thread_id IS NULL OR TRIM(thread_id) = ''",
            [],
            |row| row.get(0),
        )?;
        if missing_count == 0 {
            return Ok(());
        }
        struct RowInfo {
            id: String,
            project_id: String,
            title: String,
            description: String,
            parent_task_id: Option<String>,
            thread_id: Option<String>,
        }
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, title, description, parent_task_id, thread_id
             FROM tasks
             ORDER BY created_at ASC, id ASC",
        )?;
        let rows: Vec<RowInfo> = stmt
            .query_map([], |row| {
                Ok(RowInfo {
                    id: row.get(0)?,
                    project_id: row.get(1)?,
                    title: row.get(2)?,
                    description: row.get(3)?,
                    parent_task_id: row.get(4)?,
                    thread_id: row.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        drop(stmt);

        let mut resolved_by_id: std::collections::HashMap<String, String> =
            std::collections::HashMap::with_capacity(rows.len());
        let mut seen: Vec<(String, String, String)> = Vec::with_capacity(rows.len());
        let mut updates: Vec<(String, String)> = Vec::new();

        for row in &rows {
            let existing_tid = row
                .thread_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let tid = if let Some(t) = existing_tid {
                t
            } else {
                let mut found: Option<String> = None;
                if let Some(ref pid) = row.parent_task_id {
                    if let Some(pt) = resolved_by_id.get(pid) {
                        found = Some(pt.clone());
                    }
                }
                if found.is_none() {
                    if let Some(explicit_tid) = extract_explicit_thread_id(&row.description) {
                        found = Some(explicit_tid);
                    }
                }
                if found.is_none() {
                    if let Some(prev_id) = extract_prev_task_uuid(&row.description) {
                        if let Some(pt) = resolved_by_id.get(&prev_id) {
                            found = Some(pt.clone());
                        }
                    }
                }
                if found.is_none() {
                    if let Some(pref8) = extract_prev_task_prefix8(&row.description) {
                        if let Some((mid, _, _)) = seen
                            .iter()
                            .rev()
                            .find(|(id, _, _)| id.to_ascii_lowercase().starts_with(&pref8))
                        {
                            if let Some(pt) = resolved_by_id.get(mid) {
                                found = Some(pt.clone());
                            }
                        }
                    }
                }
                if found.is_none() {
                    if let Some(ref_title) = extract_prev_context_title(&row.description) {
                        let same_proj = seen.iter().rev().find(|(_, pid, t)| {
                            pid == &row.project_id && normalize_thread_title(t) == ref_title
                        });
                        let any_proj = same_proj.or_else(|| {
                            seen.iter()
                                .rev()
                                .find(|(_, _, t)| normalize_thread_title(t) == ref_title)
                        });
                        if let Some((mid, _, _)) = any_proj {
                            if let Some(pt) = resolved_by_id.get(mid) {
                                found = Some(pt.clone());
                            }
                        }
                    }
                }
                let chosen = found.unwrap_or_else(|| row.id.clone());
                updates.push((row.id.clone(), chosen.clone()));
                chosen
            };
            resolved_by_id.insert(row.id.clone(), tid);
            seen.push((row.id.clone(), row.project_id.clone(), row.title.clone()));
        }

        if !updates.is_empty() {
            let mut up_stmt = self
                .conn
                .prepare("UPDATE tasks SET thread_id = ? WHERE id = ?")?;
            for (id, tid) in updates {
                up_stmt.execute(params![tid, id])?;
            }
        }
        Ok(())
    }

    fn ensure_employee_archive_column(&self) -> CoreResult<()> {
        let mut stmt = self.conn.prepare("PRAGMA table_info(employees)")?;
        let existing: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        if !existing.iter().any(|c| c == "archived_at") {
            self.conn
                .execute("ALTER TABLE employees ADD COLUMN archived_at TEXT", [])?;
        }
        Ok(())
    }

    fn ensure_project_archive_column(&self) -> CoreResult<()> {
        let mut stmt = self.conn.prepare("PRAGMA table_info(projects)")?;
        let existing: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        if !existing.iter().any(|c| c == "archived_at") {
            self.conn
                .execute("ALTER TABLE projects ADD COLUMN archived_at TEXT", [])?;
        }
        Ok(())
    }

    fn ensure_independent_review_reply_columns(&self) -> CoreResult<()> {
        let mut stmt = self
            .conn
            .prepare("PRAGMA table_info(run_independent_reviews)")?;
        let existing: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<_, _>>()?;
        if !existing.iter().any(|c| c == "ceo_request_ko") {
            self.conn.execute(
                "ALTER TABLE run_independent_reviews ADD COLUMN ceo_request_ko TEXT",
                [],
            )?;
        }
        if !existing.iter().any(|c| c == "suggested_replies_json") {
            self.conn.execute(
                "ALTER TABLE run_independent_reviews ADD COLUMN suggested_replies_json TEXT NOT NULL DEFAULT '[]'",
                [],
            )?;
        }
        Ok(())
    }

    pub fn init_project(&mut self, input: ProjectInput) -> CoreResult<ProjectRecord> {
        let project_id = input.project_id.clone().unwrap_or_else(new_id);
        if let Some(existing) = self.get_project(&project_id)? {
            return Ok(existing);
        }

        let now = now();
        let goal_id = new_id();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO projects (id, name, repository_root, base_branch, development_branch, summary, active_goal_version_id, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                project_id,
                input.name,
                input.repository_root,
                input.base_branch,
                input.development_branch,
                input.summary,
                goal_id,
                now
            ],
        )?;
        tx.execute(
            "INSERT INTO goal_versions (id, project_id, version, objective, scope_json, prohibited_scope_json, constraints_json, acceptance_json, change_type, supersedes_id, is_active, created_at) VALUES (?, ?, 1, ?, ?, ?, ?, ?, 'INITIAL', NULL, 1, ?)",
            params![
                goal_id,
                project_id,
                input.objective,
                canonical(&input.scope)?,
                canonical(&input.prohibited_scope)?,
                canonical(&input.constraints)?,
                canonical(&input.acceptance)?,
                now
            ],
        )?;
        append_event(
            &tx,
            "project",
            &project_id,
            None,
            None,
            "project_created",
            "system",
            json!({ "goal_version_id": goal_id }),
        )?;
        append_event(
            &tx,
            "goal_version",
            &goal_id,
            None,
            None,
            "goal_version_created",
            "system",
            json!({ "project_id": project_id, "version": 1 }),
        )?;
        tx.commit()?;
        self.get_project(&project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id} after creation")))
    }

    pub fn seed_employee(&mut self, input: EmployeeInput) -> CoreResult<EmployeeRecord> {
        if let Some(existing) = self.get_employee(&input.employee_id)? {
            return Ok(existing);
        }
        let now = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO employees (id, display_name, default_provider, default_model_id, default_reasoning_effort, capabilities_json, availability, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                input.employee_id,
                input.display_name,
                input.default_provider,
                input.default_model_id,
                input.default_reasoning_effort,
                canonical(&input.capabilities)?,
                input.availability,
                now
            ],
        )?;
        append_event(
            &tx,
            "employee",
            &input.employee_id,
            None,
            None,
            "employee_seeded",
            "system",
            json!({ "display_name": input.display_name }),
        )?;
        tx.commit()?;
        self.get_employee(&input.employee_id)?.ok_or_else(|| {
            CoreError::NotFound(format!("employee {} after creation", input.employee_id))
        })
    }

    pub fn update_employee_defaults(
        &mut self,
        input: EmployeeUpdateInput,
    ) -> CoreResult<EmployeeRecord> {
        let current = self
            .get_employee(&input.employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", input.employee_id)))?;
        let display_name = input
            .display_name
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(current.display_name);
        let default_provider = input
            .default_provider
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(current.default_provider);
        let default_model_id = input
            .default_model_id
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(current.default_model_id);
        let default_reasoning_effort = input
            .default_reasoning_effort
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(current.default_reasoning_effort);
        let availability = input
            .availability
            .filter(|v| !v.trim().is_empty())
            .unwrap_or(current.availability);
        let actor = if input.actor.trim().is_empty() {
            "operator".to_string()
        } else {
            input.actor
        };
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE employees SET display_name = ?, default_provider = ?, default_model_id = ?, default_reasoning_effort = ?, availability = ? WHERE id = ?",
            params![
                display_name,
                default_provider,
                default_model_id,
                default_reasoning_effort,
                availability,
                input.employee_id
            ],
        )?;
        append_event(
            &tx,
            "employee",
            &input.employee_id,
            None,
            None,
            "employee_defaults_updated",
            &actor,
            json!({
                "display_name": display_name,
                "default_provider": default_provider,
                "default_model_id": default_model_id,
                "default_reasoning_effort": default_reasoning_effort,
                "availability": availability
            }),
        )?;
        tx.commit()?;
        self.get_employee(&input.employee_id)?.ok_or_else(|| {
            CoreError::NotFound(format!("employee {} after update", input.employee_id))
        })
    }

    pub fn revise_goal(&mut self, input: GoalRevisionInput) -> CoreResult<GoalRecord> {
        let current = self.get_active_goal(&input.project_id)?;
        let next_version: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) + 1 FROM goal_versions WHERE project_id = ?",
            [&input.project_id],
            |row| row.get(0),
        )?;
        let goal_id = new_id();
        let objective = input.objective.unwrap_or_else(|| current.objective.clone());
        let scope = input.scope.unwrap_or_else(|| current.scope.clone());
        let prohibited_scope = input
            .prohibited_scope
            .unwrap_or_else(|| current.prohibited_scope.clone());
        let constraints = input
            .constraints
            .unwrap_or_else(|| current.constraints.clone());
        let acceptance = input
            .acceptance
            .unwrap_or_else(|| current.acceptance.clone());
        let active = matches!(input.change_type, GoalChangeKind::Superseding);
        let now = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO goal_versions (id, project_id, version, objective, scope_json, prohibited_scope_json, constraints_json, acceptance_json, change_type, supersedes_id, is_active, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                goal_id,
                input.project_id,
                next_version,
                objective,
                canonical(&scope)?,
                canonical(&prohibited_scope)?,
                canonical(&constraints)?,
                canonical(&acceptance)?,
                input.change_type.as_str(),
                current.id,
                i64::from(active),
                now
            ],
        )?;
        append_event(
            &tx,
            "goal_version",
            &goal_id,
            None,
            None,
            "goal_change_classified",
            "goal_engine",
            json!({
                "project_id": input.project_id,
                "from_goal_version_id": current.id,
                "to_goal_version_id": goal_id,
                "change_type": input.change_type.as_str()
            }),
        )?;
        if active {
            tx.execute(
                "UPDATE goal_versions SET is_active = 0 WHERE id = ?",
                [&current.id],
            )?;
            tx.execute(
                "UPDATE projects SET active_goal_version_id = ? WHERE id = ?",
                params![goal_id, input.project_id],
            )?;
            let mut statement = tx.prepare(
                "SELECT id FROM tasks WHERE project_id = ? AND goal_version_id = ? AND state IN ('received', 'triaged', 'council_review', 'ready')",
            )?;
            let task_ids: Vec<String> = statement
                .query_map(params![input.project_id, current.id], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()?;
            drop(statement);
            for task_id in task_ids {
                tx.execute(
                    "UPDATE tasks SET goal_version_id = ?, updated_at = ? WHERE id = ?",
                    params![goal_id, now, task_id],
                )?;
                append_event(
                    &tx,
                    "task",
                    &task_id,
                    Some(&task_id),
                    None,
                    "task_replanned",
                    "goal_engine",
                    json!({ "from_goal_version_id": current.id, "to_goal_version_id": goal_id }),
                )?;
            }
        }
        append_event(
            &tx,
            "goal_version",
            &goal_id,
            None,
            None,
            "goal_version_created",
            "goal_engine",
            json!({
                "project_id": input.project_id,
                "version": next_version,
                "change_type": input.change_type.as_str(),
                "supersedes_id": current.id
            }),
        )?;
        tx.commit()?;
        self.get_goal(&goal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("goal version {goal_id} after creation")))
    }

    pub fn create_task(&mut self, input: TaskInput) -> CoreResult<TaskRecord> {
        self.create_task_with_hierarchy(input, None, "standard")
    }

    pub fn create_master_task(&mut self, input: TaskInput) -> CoreResult<TaskRecord> {
        let task = self.create_task_with_hierarchy(input, None, "master")?;
        if task.state == "received" {
            self.set_task_state(&task.id, "active")?;
            return self
                .get_task(&task.id)?
                .ok_or_else(|| CoreError::NotFound(format!("master task {}", task.id)));
        }
        Ok(task)
    }

    pub fn create_task_with_hierarchy(
        &mut self,
        input: TaskInput,
        parent_task_id: Option<&str>,
        task_kind: &str,
    ) -> CoreResult<TaskRecord> {
        self.create_task_with_hierarchy_and_thread(input, parent_task_id, task_kind, None)
    }

    pub fn create_task_with_hierarchy_and_thread(
        &mut self,
        input: TaskInput,
        parent_task_id: Option<&str>,
        task_kind: &str,
        thread_id: Option<&str>,
    ) -> CoreResult<TaskRecord> {
        validate_policy_state(&input.policy_state)?;
        let clean_parent = parent_task_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let parent_record = if let Some(ref pid) = clean_parent {
            let Some(parent) = self.get_task(pid)? else {
                return Err(CoreError::NotFound(format!("parent task {pid}")));
            };
            Some(parent)
        } else {
            None
        };
        let clean_kind = match task_kind.trim().to_ascii_lowercase().as_str() {
            "master" => "master",
            "child" => "child",
            _ if clean_parent.is_some() => "child",
            _ => "standard",
        };
        let goal_version_id = match input.goal_version_id.clone() {
            Some(value) => value,
            None => self.get_active_goal(&input.project_id)?.id,
        };
        let explicit_request_hash = input.request_hash.is_some();
        let mut request_hash = input.request_hash.clone().unwrap_or_else(|| {
            hash_text(&format!(
                "{}|{}|{}|{}|{}",
                input.origin,
                clean_parent.as_deref().unwrap_or(""),
                clean_kind,
                input.title,
                input.description
            ))
        });
        if let Some(existing) = self.get_task_by_request_hash(&request_hash)? {
            let existing_terminal = matches!(
                existing.state.as_str(),
                "completed" | "failed" | "blocked" | "cancelled"
            );
            let existing_has_runs = !self.list_runs_for_task(&existing.id)?.is_empty();
            if explicit_request_hash || (!existing_terminal && !existing_has_runs) {
                return Ok(existing);
            }
            request_hash = hash_text(&format!("{request_hash}|retry|{}", new_id()));
        }
        let id = new_id();
        let resolved_thread_id = self.resolve_thread_id_for_new_task(
            &id,
            &input.description,
            parent_record.as_ref(),
            thread_id,
        )?;
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO tasks (id, project_id, goal_version_id, origin, request_hash, title, description, state, policy_state, parent_task_id, task_kind, thread_id, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, 'received', ?, ?, ?, ?, ?, ?)",
            params![
                id,
                input.project_id,
                goal_version_id,
                input.origin,
                request_hash,
                input.title,
                input.description,
                input.policy_state,
                clean_parent,
                clean_kind,
                resolved_thread_id,
                timestamp,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "task",
            &id,
            Some(&id),
            None,
            "task_created",
            "gateway",
            json!({
                "request_hash": request_hash,
                "parent_task_id": clean_parent,
                "task_kind": clean_kind,
                "thread_id": resolved_thread_id
            }),
        )?;
        tx.commit()?;
        self.get_task(&id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {id} after creation")))
    }

    fn resolve_thread_id_for_new_task(
        &self,
        new_task_id: &str,
        description: &str,
        parent: Option<&TaskRecord>,
        explicit_thread_id: Option<&str>,
    ) -> CoreResult<String> {
        if let Some(tid) = explicit_thread_id.map(str::trim).filter(|s| !s.is_empty()) {
            return Ok(tid.to_string());
        }
        if let Some(p) = parent {
            if let Some(pt) = p
                .thread_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Ok(pt.to_string());
            }
            return Ok(p.id.clone());
        }
        if let Some(tid) = extract_explicit_thread_id(description) {
            return Ok(tid);
        }
        if let Some(prev_id) = extract_prev_task_uuid(description) {
            if let Some(prev) = self.get_task(&prev_id)? {
                return Ok(prev
                    .thread_id
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(prev.id));
            }
        }
        Ok(new_task_id.to_string())
    }

    pub fn set_task_thread_id(&mut self, task_id: &str, thread_id: &str) -> CoreResult<()> {
        let clean = thread_id.trim();
        if clean.is_empty() {
            return Ok(());
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE tasks SET thread_id = ?, updated_at = ? WHERE id = ? OR parent_task_id = ?",
            params![clean, timestamp, task_id, task_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_task_state(&mut self, task_id: &str, state: &str) -> CoreResult<()> {
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE tasks SET state = ?, updated_at = ? WHERE id = ?",
            params![state, timestamp, task_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_child_tasks(&self, parent_task_id: &str) -> CoreResult<Vec<TaskRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, project_id, goal_version_id, origin, request_hash, title, description, state, policy_state, parent_task_id, task_kind, thread_id, created_at, updated_at FROM tasks WHERE parent_task_id = ? ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([parent_task_id], task_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn latest_autopilot_event_for_task(
        &self,
        task_id: &str,
    ) -> CoreResult<Option<(String, String, Value)>> {
        let row = self
            .conn
            .query_row(
                "SELECT event_id, event_type, payload_json FROM events
                 WHERE task_id = ? AND event_type LIKE 'autopilot_%'
                 ORDER BY created_at DESC, rowid DESC
                 LIMIT 1",
                [task_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(|(eid, etype, payload)| {
            let detail = serde_json::from_str::<Value>(&payload)
                .ok()
                .and_then(|v| v.get("detail").cloned())
                .unwrap_or(Value::Null);
            (eid, etype, detail)
        }))
    }

    pub fn list_master_tasks_pending_aggregation(&self) -> CoreResult<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM tasks WHERE task_kind = 'master' ORDER BY created_at, id")?;
        let master_ids: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut pending = Vec::new();
        for mid in master_ids {
            match self.latest_autopilot_event_for_task(&mid)? {
                Some((_, etype, _))
                    if etype == "autopilot_finished" || etype == "autopilot_stopped" => {}
                _ => pending.push(mid),
            }
        }
        Ok(pending)
    }

    pub fn run_council(
        &mut self,
        task_id: &str,
        mode: FixtureMode,
    ) -> CoreResult<CouncilSessionRecord> {
        let task = self
            .get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        let project = self
            .get_project(&task.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
        let goal = self
            .get_goal(&task.goal_version_id)?
            .ok_or_else(|| CoreError::NotFound(format!("goal version {}", task.goal_version_id)))?;
        let packet = CouncilPacket {
            task_id: task.id.clone(),
            goal_version_id: goal.id.clone(),
            objective: goal.objective.clone(),
            scope: goal.scope.clone(),
            prohibited_scope: goal.prohibited_scope.clone(),
            constraints: goal.constraints.clone(),
            acceptance: goal.acceptance.clone(),
            project_summary: format!("{}: {}", project.name, project.summary),
            evidence_refs: vec![format!("task:{}", task.id)],
        };
        let packet_json = canonical(&packet)?;
        let packet_hash = hash_text(&packet_json);
        let elvin = fixture_opinion(&task, false);
        let levi = fixture_opinion(
            &task,
            matches!(mode, FixtureMode::Disagree | FixtureMode::Unresolved),
        );
        let material_agreement = opinions_agree(&elvin, &levi);
        let hange_called = !material_agreement;
        let hange_rounds = i64::from(hange_called);
        let hange = if hange_called {
            Some(fixture_hange_opinion(mode))
        } else {
            None
        };
        let unresolved = matches!(mode, FixtureMode::Unresolved);
        let final_decision = if unresolved {
            json!({ "status": "ask_user", "hange_rounds": hange_rounds })
        } else {
            json!({
                "actor": "elvin",
                "verdict": elvin.verdict,
                "opinion": elvin,
                "hange_rounds": hange_rounds
            })
        };
        let session_id = new_id();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE tasks SET state = 'council_review', updated_at = ? WHERE id = ?",
            params![timestamp, task.id],
        )?;
        tx.execute(
            "INSERT INTO council_sessions (id, task_id, packet_json, packet_hash, mode, hange_called, hange_rounds, final_decision_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                session_id,
                task.id,
                packet_json,
                packet_hash,
                mode.as_str(),
                i64::from(hange_called),
                hange_rounds,
                canonical(&final_decision)?,
                timestamp
            ],
        )?;
        insert_opinion(
            &tx,
            &session_id,
            "elvin",
            &packet_json,
            &packet_hash,
            &elvin,
        )?;
        insert_opinion(&tx, &session_id, "levi", &packet_json, &packet_hash, &levi)?;
        if let Some(hange_opinion) = &hange {
            let hange_input = canonical(&json!({
                "packet": packet,
                "proposal_a": elvin,
                "proposal_b": levi
            }))?;
            insert_opinion(
                &tx,
                &session_id,
                "hange",
                &hange_input,
                &packet_hash,
                hange_opinion,
            )?;
        }
        let (task_state, policy_state, event_type) = if unresolved {
            ("blocked", "ask_user", "council_blocked")
        } else {
            ("ready", "auto_allowed", "council_ready")
        };
        tx.execute(
            "UPDATE tasks SET state = ?, policy_state = ?, updated_at = ? WHERE id = ?",
            params![task_state, policy_state, timestamp, task.id],
        )?;
        append_event(
            &tx,
            "council_session",
            &session_id,
            Some(&task.id),
            None,
            event_type,
            "elvin",
            json!({
                "packet_hash": packet_hash,
                "hange_called": hange_called,
                "hange_rounds": hange_rounds,
                "material_agreement": material_agreement
            }),
        )?;
        tx.commit()?;
        self.get_council_session(&session_id)?.ok_or_else(|| {
            CoreError::NotFound(format!("council session {session_id} after creation"))
        })
    }

    pub fn record_external_council_session(
        &mut self,
        input: ExternalCouncilSessionInput,
    ) -> CoreResult<CouncilSessionRecord> {
        validate_policy_state(&input.policy_state)?;
        let task = self
            .get_task(&input.task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {}", input.task_id)))?;
        let session_id = new_id();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE tasks SET state = 'council_review', updated_at = ? WHERE id = ?",
            params![timestamp, task.id],
        )?;
        tx.execute(
            "INSERT INTO council_sessions (id, task_id, packet_json, packet_hash, mode, hange_called, hange_rounds, final_decision_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                session_id,
                task.id,
                input.packet_json,
                input.packet_hash,
                input.mode,
                i64::from(input.hange_called),
                input.hange_rounds,
                input.final_decision_json,
                timestamp
            ],
        )?;
        for opinion in &input.opinions {
            tx.execute(
                "INSERT INTO council_opinions (id, session_id, actor, input_packet_json, packet_hash, opinion_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![
                    new_id(),
                    session_id,
                    opinion.actor,
                    opinion.input_packet_json,
                    opinion.packet_hash,
                    opinion.opinion_json,
                    now()
                ],
            )?;
        }
        for attempt in &input.provider_attempts {
            let attempt_id = new_id();
            let attempt_timestamp = now();
            tx.execute(
                "INSERT INTO council_provider_attempts (id, session_id, actor, stage, provider_id, requested_model_id, status, error_type, timeout_seconds, latency_ms, attempt_count, request_id, observed_model_id, model_identity_status, model_drift, execution_mode, prompt_bytes, evidence_bytes, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    attempt_id,
                    session_id,
                    attempt.actor,
                    attempt.stage,
                    attempt.provider_id,
                    attempt.requested_model_id,
                    attempt.status,
                    attempt.error_type,
                    attempt.timeout_seconds,
                    attempt.latency_ms,
                    attempt.attempt_count,
                    attempt.request_id,
                    attempt.observed_model_id,
                    attempt.model_identity_status,
                    attempt.model_drift.map(i64::from),
                    attempt.execution_mode,
                    attempt.prompt_bytes,
                    attempt.evidence_bytes,
                    attempt_timestamp
                ],
            )?;
            append_event(
                &tx,
                "council_provider_attempt",
                &attempt_id,
                Some(&task.id),
                None,
                "council_provider_attempt",
                &attempt.actor,
                json!({
                    "session_id": session_id,
                    "actor": attempt.actor,
                    "stage": attempt.stage,
                    "provider_id": attempt.provider_id,
                    "requested_model_id": attempt.requested_model_id,
                    "status": attempt.status,
                    "error_type": attempt.error_type,
                    "timeout_seconds": attempt.timeout_seconds,
                    "latency_ms": attempt.latency_ms,
                    "attempt_count": attempt.attempt_count,
                    "request_id": attempt.request_id,
                    "observed_model_id": attempt.observed_model_id,
                    "model_identity_status": attempt.model_identity_status,
                    "model_drift": attempt.model_drift,
                    "execution_mode": attempt.execution_mode,
                    "prompt_bytes": attempt.prompt_bytes,
                    "evidence_bytes": attempt.evidence_bytes
                }),
            )?;
        }
        tx.execute(
            "UPDATE tasks SET state = ?, policy_state = ?, updated_at = ? WHERE id = ?",
            params![input.task_state, input.policy_state, timestamp, task.id],
        )?;
        let context_diagnostics_value = input
            .context_diagnostics_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .unwrap_or(Value::Null);
        append_event(
            &tx,
            "council_session",
            &session_id,
            Some(&task.id),
            None,
            &input.event_type,
            "elvin",
            json!({
                "packet_hash": input.packet_hash,
                "mode": input.mode,
                "hange_called": input.hange_called,
                "hange_rounds": input.hange_rounds,
                "material_agreement": input.material_agreement,
                "provider_attempt_count": input.provider_attempts.len(),
                "context_diagnostics": context_diagnostics_value
            }),
        )?;
        tx.commit()?;
        self.get_council_session(&session_id)?.ok_or_else(|| {
            CoreError::NotFound(format!("council session {session_id} after creation"))
        })
    }

    pub fn list_acked_task_ids(&self) -> CoreResult<Vec<String>> {
        let mut stmt = self
            .conn()
            .prepare("SELECT task_id FROM ui_acked_tasks ORDER BY acked_at ASC")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn set_task_acked(&mut self, task_id: &str, acked: bool) -> CoreResult<Vec<String>> {
        let trimmed = task_id.trim();
        if !trimmed.is_empty() {
            let tx = self.immediate_transaction()?;
            if acked {
                tx.execute(
                    "INSERT INTO ui_acked_tasks (task_id, acked_at) VALUES (?1, ?2)
                     ON CONFLICT(task_id) DO UPDATE SET acked_at = excluded.acked_at",
                    params![trimmed, now()],
                )?;
            } else {
                tx.execute("DELETE FROM ui_acked_tasks WHERE task_id = ?1", [trimmed])?;
            }
            tx.commit()?;
        }
        self.list_acked_task_ids()
    }

    pub fn merge_acked_task_ids(&mut self, task_ids: &[String]) -> CoreResult<Vec<String>> {
        if !task_ids.is_empty() {
            let timestamp = now();
            let tx = self.immediate_transaction()?;
            for raw in task_ids.iter().take(500) {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    tx.execute(
                        "INSERT OR IGNORE INTO ui_acked_tasks (task_id, acked_at) VALUES (?1, ?2)",
                        params![trimmed, timestamp],
                    )?;
                }
            }
            tx.commit()?;
        }
        self.list_acked_task_ids()
    }

    pub fn get_runtime_setting(&self, key: &str) -> CoreResult<Option<String>> {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let val = self
            .conn()
            .query_row(
                "SELECT value FROM runtime_settings WHERE key = ?1",
                [trimmed],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(val)
    }

    pub fn set_runtime_setting(&mut self, key: &str, value: &str) -> CoreResult<()> {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Err(CoreError::InvalidState(
                "runtime setting key cannot be empty".to_string(),
            ));
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO runtime_settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![trimmed, value.trim(), timestamp],
        )?;
        append_event(
            &tx,
            "runtime_setting",
            trimmed,
            None,
            None,
            "runtime_setting_updated",
            "ceo",
            json!({ "key": trimmed, "value": value.trim() }),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_task_elvin_suggestions(
        &self,
        task_id: &str,
    ) -> CoreResult<Option<TaskElvinSuggestionsRecord>> {
        let trimmed = task_id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let row = self
            .conn()
            .query_row(
                "SELECT task_id, fingerprint, ceo_request_ko, suggested_replies_json, source_model, created_at
                 FROM task_elvin_suggestions
                 WHERE task_id = ?1",
                [trimmed],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((tid, fingerprint, ceo_request_ko, replies_json, source_model, created_at)) = row
        else {
            return Ok(None);
        };
        let suggested_replies: Vec<ElvinSuggestedReply> =
            serde_json::from_str(&replies_json).unwrap_or_default();
        if suggested_replies.is_empty() && ceo_request_ko.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(TaskElvinSuggestionsRecord {
            task_id: tid,
            fingerprint,
            ceo_request_ko,
            suggested_replies,
            source_model,
            created_at,
        }))
    }

    pub fn upsert_task_elvin_suggestions(
        &mut self,
        record: &TaskElvinSuggestionsRecord,
    ) -> CoreResult<()> {
        let replies_json = serde_json::to_string(&record.suggested_replies)?;
        let timestamp = if record.created_at.trim().is_empty() {
            now()
        } else {
            record.created_at.clone()
        };
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO task_elvin_suggestions (
                task_id, fingerprint, ceo_request_ko, suggested_replies_json, source_model, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(task_id) DO UPDATE SET
                fingerprint = excluded.fingerprint,
                ceo_request_ko = excluded.ceo_request_ko,
                suggested_replies_json = excluded.suggested_replies_json,
                source_model = excluded.source_model,
                created_at = excluded.created_at",
            params![
                record.task_id,
                record.fingerprint,
                record.ceo_request_ko,
                replies_json,
                record.source_model,
                timestamp,
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Records a solo Elvin direct-execution approval without invoking Levi or Hange, moving
    /// the task cleanly to `ready` so isolated worker execution and audit invariants stay intact.
    pub fn record_elvin_solo_approval(
        &mut self,
        task_id: &str,
    ) -> CoreResult<CouncilSessionRecord> {
        self.record_elvin_solo_approval_with_briefing(task_id, None)
    }

    /// Records a solo Elvin approval, optionally embedding Elvin's read-only AI-to-AI work order
    /// (`briefing`) into `final_decision_json` so the assigned employee receives grounded direction
    /// and scope guidance automatically.
    pub fn record_elvin_solo_approval_with_briefing(
        &mut self,
        task_id: &str,
        briefing: Option<&str>,
    ) -> CoreResult<CouncilSessionRecord> {
        let task = self
            .get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        let trimmed_briefing = briefing.map(str::trim).filter(|s| !s.is_empty());
        let packet = json!({
            "mode": "elvin_solo",
            "briefing_mode": if trimmed_briefing.is_some() { "elvin_solo_briefing" } else { "elvin_solo" },
            "task_id": task.id,
            "project_id": task.project_id,
            "goal_version_id": task.goal_version_id,
            "title": task.title,
            "origin": task.origin,
        });
        let packet_json = packet.to_string();
        let packet_hash = hash_text(&packet_json);
        let final_decision_json = if let Some(work_order) = trimmed_briefing {
            json!({
                "decision": "proceed",
                "mode": "elvin_solo",
                "briefing_mode": "elvin_solo_briefing",
                "owner": "elvin",
                "rationale": "엘빈 단장이 프로젝트를 사전 점검하고 담당 직원용 작업 지시서를 작성했습니다.",
                "briefing": work_order,
                "title": task.title
            })
            .to_string()
        } else {
            json!({
                "decision": "proceed",
                "mode": "elvin_solo",
                "owner": "elvin",
                "rationale": "Elvin approved this task alone and handed it straight to the assigned employee (the default flow: no Levi/Hange council unless the task carries the [회의] tag).",
                "title": task.title
            })
            .to_string()
        };
        self.record_external_council_session(ExternalCouncilSessionInput {
            task_id: task.id,
            packet_json,
            packet_hash,
            mode: "elvin_solo".to_string(),
            hange_called: false,
            hange_rounds: 0,
            material_agreement: true,
            task_state: "ready".to_string(),
            policy_state: "auto_allowed".to_string(),
            event_type: "council_elvin_solo_approved".to_string(),
            final_decision_json,
            context_diagnostics_json: None,
            opinions: Vec::new(),
            provider_attempts: Vec::new(),
        })
    }

    /// Records a pre-coding Elvin pushback / 1-shot clarification stop (`ask_user`) before
    /// any coding worker mutates files, transitioning the task cleanly to `blocked` / `ask_user`.
    pub fn record_elvin_pre_coding_ask_user(
        &mut self,
        task_id: &str,
        question_ko: &str,
    ) -> CoreResult<CouncilSessionRecord> {
        let task = self
            .get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        let clean_q = question_ko.trim();
        let packet = json!({
            "mode": "elvin_pre_coding_gate",
            "task_id": task.id,
            "project_id": task.project_id,
            "goal_version_id": task.goal_version_id,
            "title": task.title,
            "origin": task.origin,
        });
        let packet_json = packet.to_string();
        let packet_hash = hash_text(&packet_json);
        let final_decision_json = json!({
            "decision": "ask_user",
            "mode": "elvin_pre_coding_gate",
            "owner": "elvin",
            "short_rationale": clean_q,
            "rationale": clean_q,
            "title": task.title,
        })
        .to_string();
        self.record_external_council_session(ExternalCouncilSessionInput {
            task_id: task.id,
            packet_json,
            packet_hash,
            mode: "elvin_pre_coding_gate".to_string(),
            hange_called: false,
            hange_rounds: 0,
            material_agreement: true,
            task_state: "blocked".to_string(),
            policy_state: "ask_user".to_string(),
            event_type: "council_blocked".to_string(),
            final_decision_json,
            context_diagnostics_json: None,
            opinions: Vec::new(),
            provider_attempts: Vec::new(),
        })
    }

    /// Appends Elvin's grounded read-only codebase briefing for a full 3-way Council task
    /// into the append-only event ledger without mutating `council_sessions`.
    pub fn record_task_grounded_briefing(
        &mut self,
        task_id: &str,
        project_id: &str,
        briefing: &str,
    ) -> CoreResult<()> {
        let trimmed = briefing.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let sha = hash_text(trimmed);
        let tx = self.immediate_transaction()?;
        append_event(
            &tx,
            "task",
            task_id,
            Some(task_id),
            None,
            "council_grounded_briefing_recorded",
            "elvin",
            json!({
                "project_id": project_id,
                "sha256": sha,
                "chars": trimmed.chars().count(),
                "briefing": trimmed,
            }),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Reads the most recent grounded codebase briefing recorded for `task_id`, if any.
    pub fn get_latest_task_grounded_briefing(&self, task_id: &str) -> CoreResult<Option<String>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT payload_json FROM events
                 WHERE task_id = ?1 AND event_type = 'council_grounded_briefing_recorded'
                 ORDER BY created_at DESC, event_id DESC
                 LIMIT 1",
                params![task_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        let Some(payload_json) = raw else {
            return Ok(None);
        };
        let Ok(val) = serde_json::from_str::<Value>(&payload_json) else {
            return Ok(None);
        };
        Ok(val
            .get("briefing")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string))
    }

    /// Supersedes an unmerged `queued` Run before an automated self-repair Run starts
    /// (for example, when build/tests passed on Run 1 but independent cross-model review failed).
    /// Never supersedes a Run that has test/check weakening findings (D-031) or an already merged item.
    pub fn supersede_queued_run_for_repair(
        &mut self,
        run_id: &str,
        reason: &str,
    ) -> CoreResult<Option<String>> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        let weakening_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM run_check_weakenings WHERE run_id = ?1",
            params![run_id],
            |row| row.get(0),
        )?;
        if weakening_count > 0 {
            return Err(CoreError::PolicyBlocked(
                "cannot auto-supersede a run with test/check weakening findings; human acknowledgement is required"
                    .to_string(),
            ));
        }
        if let Some(mq) = self.get_merge_queue_by_run(run_id)? {
            if mq.status != "queued" {
                return Err(CoreError::InvalidState(format!(
                    "merge queue item {} for run {} is in state {} (expected queued)",
                    mq.id, run_id, mq.status
                )));
            }
        }
        let clean_reason = reason.trim();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE merge_queue
             SET status = 'superseded', policy_state = 'cancelled', updated_at = ?1
             WHERE run_id = ?2 AND status = 'queued'",
            params![timestamp, run_id],
        )?;
        tx.execute(
            "UPDATE runs
             SET state = 'cancelled_superseded', updated_at = ?1
             WHERE id = ?2",
            params![timestamp, run_id],
        )?;
        append_event(
            &tx,
            "run",
            run_id,
            Some(&run.task_id),
            Some(run_id),
            "run_superseded_for_repair",
            "v2-core",
            json!({
                "state": "cancelled_superseded",
                "reason": clean_reason,
            }),
        )?;
        tx.commit()?;

        let mut deleted_branch = None;
        if let Ok(meta) = serde_json::from_str::<Value>(&run.workspace_metadata_json) {
            let repo_root = meta
                .get("repository_root")
                .and_then(Value::as_str)
                .unwrap_or("");
            let branch = meta
                .get("branch_name")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !repo_root.is_empty()
                && (branch.starts_with("codex/v2-worker/") || branch.starts_with("codex/v2/"))
            {
                let _ = std::process::Command::new("git")
                    .arg("-C")
                    .arg(repo_root)
                    .args(["branch", "-D", branch])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                deleted_branch = Some(branch.to_string());
            }
        }
        Ok(deleted_branch)
    }

    /// Supersedes an unmerged run whose merge conflicted with newer commits on the base branch,
    /// AFTER a fresh conflict-rebased run has already passed verification.
    /// Allows both `queued` and `approved_for_human_merge` queue items (since `approve_and_merge`
    /// approves before attempting git merge), while still refusing `merged` items or runs with
    /// unacknowledged test/check weakening findings (D-031).
    pub fn supersede_run_for_conflict_rebase(
        &mut self,
        run_id: &str,
        reason: &str,
    ) -> CoreResult<Option<String>> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        let weakening_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM run_check_weakenings WHERE run_id = ?1",
            params![run_id],
            |row| row.get(0),
        )?;
        if weakening_count > 0 {
            return Err(CoreError::PolicyBlocked(
                "cannot auto-supersede a run with test/check weakening findings; human acknowledgement is required"
                    .to_string(),
            ));
        }
        let mq_opt = self.get_merge_queue_by_run(run_id)?;
        if let Some(ref mq) = mq_opt {
            if !matches!(mq.status.as_str(), "queued" | "approved_for_human_merge") {
                return Err(CoreError::InvalidState(format!(
                    "merge queue item {} for run {} is in state {} (cannot supersede)",
                    mq.id, run_id, mq.status
                )));
            }
        }
        let clean_reason = reason.trim();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE merge_queue
             SET status = 'superseded', policy_state = 'cancelled', updated_at = ?1
             WHERE run_id = ?2 AND status IN ('queued', 'approved_for_human_merge')",
            params![timestamp, run_id],
        )?;
        tx.execute(
            "UPDATE runs
             SET state = 'cancelled_superseded', updated_at = ?1
             WHERE id = ?2",
            params![timestamp, run_id],
        )?;
        append_event(
            &tx,
            "run",
            run_id,
            Some(&run.task_id),
            Some(run_id),
            "run_superseded_for_conflict_rebase",
            "v2-core",
            json!({
                "state": "cancelled_superseded",
                "reason": clean_reason,
            }),
        )?;
        tx.commit()?;

        let mut deleted_branch = None;
        let meta_val = serde_json::from_str::<Value>(&run.workspace_metadata_json).ok();
        let repo_root = meta_val
            .as_ref()
            .and_then(|m| m.get("repository_root").and_then(Value::as_str))
            .map(str::to_string)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                mq_opt.as_ref().and_then(|mq| {
                    self.get_project(&mq.project_id)
                        .ok()
                        .flatten()
                        .map(|p| p.repository_root)
                })
            })
            .unwrap_or_default();
        let branch = mq_opt
            .as_ref()
            .map(|mq| mq.branch_name.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                meta_val
                    .as_ref()
                    .and_then(|m| m.get("branch_name").and_then(Value::as_str))
                    .map(str::to_string)
            })
            .unwrap_or_default();
        if !repo_root.is_empty()
            && (branch.starts_with("codex/v2-worker/") || branch.starts_with("codex/v2/"))
        {
            let mut cmd = std::process::Command::new("git");
            cmd.arg("-C")
                .arg(&repo_root)
                .args(["branch", "-D", &branch])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            let _ = cmd.status();
            deleted_branch = Some(branch);
        }
        Ok(deleted_branch)
    }

    pub fn create_run(&mut self, input: RunInput) -> CoreResult<RunRecord> {
        let task = self
            .get_task(&input.task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {}", input.task_id)))?;
        let project = self
            .get_project(&task.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
        let employee = self
            .get_employee(&input.employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", input.employee_id)))?;
        let resolved_provider = input.provider_override.unwrap_or(employee.default_provider);
        let resolved_model_id = input.model_override.unwrap_or(employee.default_model_id);
        let resolved_reasoning_effort = input
            .reasoning_override
            .unwrap_or(employee.default_reasoning_effort);
        let workspace_metadata = json!({
            "repository_root": project.repository_root,
            "base_branch": project.base_branch,
            "intended_branch": format!("codex/v2/{}", task.id),
            "actual_worktree_created": false,
            "path": Value::Null
        });
        let id = new_id();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO runs (id, task_id, goal_version_id, employee_id, parent_run_id, state, policy_state, resolved_provider, resolved_model_id, resolved_reasoning_effort, workspace_metadata_json, created_at, updated_at) VALUES (?, ?, ?, ?, ?, 'queued', 'auto_allowed', ?, ?, ?, ?, ?, ?)",
            params![
                id,
                task.id,
                task.goal_version_id,
                input.employee_id,
                input.parent_run_id,
                resolved_provider,
                resolved_model_id,
                resolved_reasoning_effort,
                canonical(&workspace_metadata)?,
                timestamp,
                timestamp
            ],
        )?;
        tx.execute(
            "UPDATE tasks SET state = 'active', updated_at = ? WHERE id = ?",
            params![timestamp, task.id],
        )?;
        append_event(
            &tx,
            "run",
            &id,
            Some(&task.id),
            Some(&id),
            "run_created",
            "elvin",
            json!({ "state": "queued", "goal_version_id": task.goal_version_id }),
        )?;
        append_event(
            &tx,
            "task",
            &task.id,
            Some(&task.id),
            Some(&id),
            "task_activated",
            "elvin",
            json!({ "run_id": id }),
        )?;
        tx.commit()?;
        self.get_run(&id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {id} after creation")))
    }

    pub fn create_artifact(&mut self, input: ArtifactInput) -> CoreResult<ArtifactRecord> {
        let run = self
            .get_run(&input.run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {}", input.run_id)))?;
        let fixture_payload_json = canonical(&input.fixture_payload)?;
        let diff_hash = hash_text(&fixture_payload_json);
        let test_output_hash = hash_text(&input.test_output);
        let id = new_id();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO artifacts (id, run_id, diff_hash, test_command, test_exit_code, test_output_hash, fixture_payload_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                run.id,
                diff_hash,
                input.test_command,
                input.test_exit_code,
                test_output_hash,
                fixture_payload_json,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "artifact",
            &id,
            Some(&run.task_id),
            Some(&run.id),
            "artifact_created",
            &run.employee_id,
            json!({ "diff_hash": diff_hash, "test_exit_code": input.test_exit_code }),
        )?;
        tx.commit()?;
        self.get_artifact(&id)?
            .ok_or_else(|| CoreError::NotFound(format!("artifact {id} after creation")))
    }

    pub fn create_review(&mut self, input: ReviewInput) -> CoreResult<ReviewRecord> {
        let run = self
            .get_run(&input.run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {}", input.run_id)))?;
        let artifact = self
            .get_artifact(&input.artifact_id)?
            .ok_or_else(|| CoreError::NotFound(format!("artifact {}", input.artifact_id)))?;
        if artifact.run_id != run.id {
            return Err(CoreError::InvalidState(
                "artifact and run do not match".to_string(),
            ));
        }
        let checked_hash = input
            .checked_artifact_hash
            .unwrap_or_else(|| artifact.diff_hash.clone());
        if checked_hash != artifact.diff_hash {
            return Err(CoreError::InvalidState(
                "checked artifact hash does not match artifact".to_string(),
            ));
        }
        let verdict = input.verdict.to_ascii_lowercase();
        if verdict != "pass" && verdict != "reject" {
            return Err(CoreError::InvalidState(
                "review verdict must be pass or reject".to_string(),
            ));
        }
        if verdict == "pass" && artifact.test_exit_code != 0 {
            return Err(CoreError::InvalidState(
                "a passing review requires a zero test exit code".to_string(),
            ));
        }
        let (next_run_state, next_policy_state) = if verdict == "pass" {
            ("ready_for_human_merge", "approval_pending")
        } else {
            ("rejected", "blocked")
        };
        let id = new_id();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO reviews (id, run_id, artifact_id, verdict, reviewer, checked_artifact_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                run.id,
                artifact.id,
                verdict,
                input.reviewer,
                checked_hash,
                timestamp
            ],
        )?;
        tx.execute(
            "UPDATE runs SET state = ?, policy_state = ?, updated_at = ? WHERE id = ?",
            params![next_run_state, next_policy_state, timestamp, run.id],
        )?;
        append_event(
            &tx,
            "review",
            &id,
            Some(&run.task_id),
            Some(&run.id),
            "review_created",
            &input.reviewer,
            json!({
                "verdict": verdict,
                "next_run_state": next_run_state,
                "approval_state": next_policy_state,
                "checked_artifact_hash": checked_hash
            }),
        )?;
        tx.commit()?;
        self.get_review(&id)?
            .ok_or_else(|| CoreError::NotFound(format!("review {id} after creation")))
    }

    pub fn select_unassigned_employee(&self) -> CoreResult<Option<EmployeeRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT e.id, e.display_name, e.default_provider, e.default_model_id, e.default_reasoning_effort, e.capabilities_json, e.availability
                 FROM employees e
                 WHERE e.availability = 'available'
                   AND NOT EXISTS (
                       SELECT 1 FROM runs r
                       WHERE r.employee_id = e.id AND r.state IN ('queued', 'running')
                   )
                 ORDER BY e.created_at, e.id
                 LIMIT 1",
                [],
                |row| {
                    Ok(EmployeeRecord {
                        id: row.get(0)?,
                        display_name: row.get(1)?,
                        default_provider: row.get(2)?,
                        default_model_id: row.get(3)?,
                        default_reasoning_effort: row.get(4)?,
                        capabilities: parse_json(row.get(5)?)?,
                        availability: row.get(6)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn get_latest_council_session_for_task(
        &self,
        task_id: &str,
    ) -> CoreResult<Option<CouncilSessionRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, task_id, packet_json, packet_hash, mode, hange_called, hange_rounds, final_decision_json
                 FROM council_sessions
                 WHERE task_id = ?
                 ORDER BY created_at DESC, id DESC
                 LIMIT 1",
                [task_id],
                |row| {
                    Ok(CouncilSessionRecord {
                        id: row.get(0)?,
                        task_id: row.get(1)?,
                        packet_json: row.get(2)?,
                        packet_hash: row.get(3)?,
                        mode: row.get(4)?,
                        hange_called: row.get::<_, i64>(5)? == 1,
                        hange_rounds: row.get(6)?,
                        final_decision_json: row.get(7)?,
                    })
                },
            )
            .optional()?)
    }

    #[cfg(test)]
    pub fn create_worker_run(
        &mut self,
        input: WorkerRunInput,
    ) -> CoreResult<(RunRecord, AssignmentSnapshotRecord)> {
        self.create_worker_run_with_max_repairs(input, max_worker_self_repair_runs_from_env())
    }

    pub fn create_worker_run_with_max_repairs(
        &mut self,
        input: WorkerRunInput,
        max_repairs: usize,
    ) -> CoreResult<(RunRecord, AssignmentSnapshotRecord)> {
        if input.execution_mode != "worker_execution" {
            return Err(CoreError::InvalidState(
                "worker run requires execution_mode = worker_execution".to_string(),
            ));
        }
        let task = self
            .get_task(&input.task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {}", input.task_id)))?;
        let is_repair_child = input.parent_run_id.is_some();
        if is_repair_child {
            if !matches!(
                task.state.as_str(),
                "ready" | "active" | "failed" | "blocked"
            ) {
                return Err(CoreError::InvalidState(format!(
                    "task {} must be in ready/active/failed/blocked state before starting a self-repair worker run (found {})",
                    task.id, task.state
                )));
            }
        } else if task.state != "ready" {
            return Err(CoreError::InvalidState(format!(
                "task {} must be in ready state before starting a worker run (found {})",
                task.id, task.state
            )));
        }
        let council_session = self
            .get_latest_council_session_for_task(&task.id)?
            .filter(|session| {
                session
                    .final_decision_json
                    .as_deref()
                    .map(|raw| !raw.trim().is_empty())
                    .unwrap_or(false)
            })
            .ok_or_else(|| {
                CoreError::InvalidState(format!(
                    "task {} has no recorded council final decision",
                    task.id
                ))
            })?;
        let existing_runs = self.list_runs_for_task(&task.id)?;
        let mismatch_exempt_runs = self
            .count_blueprint_mismatch_runs_for_task(&task.id)
            .unwrap_or(0);
        if let Some(ref parent_id) = input.parent_run_id {
            let countable_existing = existing_runs.len().saturating_sub(mismatch_exempt_runs);
            if existing_runs.is_empty() || countable_existing > max_repairs {
                return Err(CoreError::InvalidState(format!(
                    "task {} allows at most {max_repairs} automated self-repair run(s) (currently has {} countable run(s), {} blueprint-mismatch exempt)",
                    task.id,
                    countable_existing,
                    mismatch_exempt_runs
                )));
            }
            let Some(parent) = existing_runs.iter().find(|r| r.id == *parent_id) else {
                return Err(CoreError::InvalidState(format!(
                    "self-repair parent_run_id {} does not match any existing run for task {}",
                    parent_id, task.id
                )));
            };
            if existing_runs
                .iter()
                .any(|r| r.parent_run_id.as_deref() == Some(parent_id.as_str()))
            {
                return Err(CoreError::InvalidState(format!(
                    "self-repair parent run {} already has a repair child run",
                    parent_id
                )));
            }
            if !matches!(
                parent.state.as_str(),
                "failed" | "blocked" | "cancelled_superseded"
            ) {
                return Err(CoreError::InvalidState(format!(
                    "self-repair parent run {} must be failed, blocked or cancelled_superseded (found {})",
                    parent.id, parent.state
                )));
            }
        } else if !existing_runs.is_empty() {
            return Err(CoreError::InvalidState(format!(
                "task {} already has {} run(s); Gate C allows only a single run",
                task.id,
                existing_runs.len()
            )));
        }
        let project = self
            .get_project(&task.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
        let employee = self
            .get_employee(&input.employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {}", input.employee_id)))?;
        if employee.availability != "available" {
            return Err(CoreError::InvalidState(format!(
                "employee {} is not available (found {})",
                employee.id, employee.availability
            )));
        }

        let resolved_provider = input
            .provider_override
            .clone()
            .unwrap_or_else(|| employee.default_provider.clone());
        let resolved_model_id = input
            .model_override
            .clone()
            .unwrap_or_else(|| employee.default_model_id.clone());
        let resolved_reasoning_effort = input
            .reasoning_override
            .clone()
            .unwrap_or_else(|| employee.default_reasoning_effort.clone());

        let workspace_metadata = json!({
            "execution_mode": input.execution_mode,
            "repository_root": project.repository_root,
            "base_branch": project.base_branch,
            "base_commit": input.base_commit,
            "worktree_id": input.worktree_id,
            "worktree_path": input.worktree_path,
            "branch_name": input.branch_name,
            "actual_worktree_created": true
        });
        let run_id = new_id();
        let snapshot_id = new_id();
        let timestamp = now();
        let snapshot_payload = json!({
            "snapshot_id": snapshot_id,
            "run_id": run_id,
            "project_id": project.id,
            "goal_version_id": task.goal_version_id,
            "task_id": task.id,
            "council_session_id": council_session.id,
            "employee_id": employee.id,
            "employee_display_name": employee.display_name,
            "employee_default_provider": employee.default_provider,
            "employee_default_model_id": employee.default_model_id,
            "employee_default_reasoning_effort": employee.default_reasoning_effort,
            "run_resolved_provider": resolved_provider,
            "run_resolved_model_id": resolved_model_id,
            "run_resolved_reasoning_effort": resolved_reasoning_effort,
            "execution_mode": input.execution_mode,
            "worktree_id": input.worktree_id,
            "branch_name": input.branch_name,
            "base_commit": input.base_commit
        });
        let snapshot_json = canonical(&snapshot_payload)?;

        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO runs (id, task_id, goal_version_id, employee_id, parent_run_id, state, policy_state, resolved_provider, resolved_model_id, resolved_reasoning_effort, workspace_metadata_json, created_at, updated_at) VALUES (?, ?, ?, ?, ?, 'running', 'auto_allowed', ?, ?, ?, ?, ?, ?)",
            params![
                run_id,
                task.id,
                task.goal_version_id,
                employee.id,
                input.parent_run_id,
                resolved_provider,
                resolved_model_id,
                resolved_reasoning_effort,
                canonical(&workspace_metadata)?,
                timestamp,
                timestamp
            ],
        )?;
        tx.execute(
            "INSERT INTO assignment_snapshots (id, run_id, project_id, goal_version_id, task_id, council_session_id, employee_id, employee_default_provider, employee_default_model_id, employee_default_reasoning_effort, run_resolved_provider, run_resolved_model_id, run_resolved_reasoning_effort, execution_mode, snapshot_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                snapshot_id,
                run_id,
                project.id,
                task.goal_version_id,
                task.id,
                council_session.id,
                employee.id,
                employee.default_provider,
                employee.default_model_id,
                employee.default_reasoning_effort,
                resolved_provider,
                resolved_model_id,
                resolved_reasoning_effort,
                input.execution_mode,
                snapshot_json,
                timestamp
            ],
        )?;
        tx.execute(
            "UPDATE tasks SET state = 'active', updated_at = ? WHERE id = ?",
            params![timestamp, task.id],
        )?;
        append_event(
            &tx,
            "assignment_snapshot",
            &snapshot_id,
            Some(&task.id),
            Some(&run_id),
            "assignment_snapshot_created",
            "elvin",
            snapshot_payload,
        )?;
        append_event(
            &tx,
            "run",
            &run_id,
            Some(&task.id),
            Some(&run_id),
            "run_created",
            "elvin",
            json!({
                "state": "running",
                "project_id": project.id,
                "goal_version_id": task.goal_version_id,
                "employee_id": employee.id,
                "provider_id": resolved_provider,
                "model_id": resolved_model_id,
                "execution_mode": input.execution_mode,
                "worktree_id": input.worktree_id,
                "worktree_path": input.worktree_path,
                "base_commit": input.base_commit
            }),
        )?;
        append_event(
            &tx,
            "task",
            &task.id,
            Some(&task.id),
            Some(&run_id),
            "task_activated",
            "elvin",
            json!({ "run_id": run_id, "council_session_id": council_session.id }),
        )?;
        tx.commit()?;

        let run = self
            .get_run(&run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id} after creation")))?;
        let snapshot = self
            .get_assignment_snapshot_by_run(&run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("assignment snapshot for run {run_id}")))?;
        Ok((run, snapshot))
    }

    pub fn create_worker_artifact(
        &mut self,
        input: WorkerArtifactInput,
    ) -> CoreResult<ArtifactRecord> {
        let run = self
            .get_run(&input.run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {}", input.run_id)))?;
        if input.patch_hash.trim().is_empty() {
            return Err(CoreError::InvalidState(
                "worker artifact requires non-empty patch_hash".to_string(),
            ));
        }
        let payload = json!({
            "changed_files": input.changed_files,
            "patch_hash": input.patch_hash,
            "base_commit": input.base_commit,
            "worktree_id": input.worktree_id,
            "worktree_path": input.worktree_path,
            "execution_mode": input.execution_mode,
            "verification_checks": input.verification_checks,
            "verification_status": input.verification_status,
            "executed_test_count": input.executed_test_count,
            "preserved_commit": input.preserved_commit
        });
        let payload_json = canonical(&payload)?;
        let test_output_hash = hash_text(&input.test_output_summary);
        let id = new_id();
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO artifacts (id, run_id, diff_hash, test_command, test_exit_code, test_output_hash, fixture_payload_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                run.id,
                input.patch_hash,
                input.test_command,
                input.test_exit_code,
                test_output_hash,
                payload_json,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "artifact",
            &id,
            Some(&run.task_id),
            Some(&run.id),
            "artifact_created",
            &run.employee_id,
            json!({
                "diff_hash": input.patch_hash,
                "changed_files": input.changed_files,
                "base_commit": input.base_commit,
                "worktree_id": input.worktree_id,
                "test_exit_code": input.test_exit_code,
                "verification_status": input.verification_status,
                "executed_test_count": input.executed_test_count,
                "preserved_commit": input.preserved_commit
            }),
        )?;
        tx.commit()?;
        self.get_artifact(&id)?
            .ok_or_else(|| CoreError::NotFound(format!("artifact {id} after creation")))
    }

    pub fn fail_or_block_run(
        &mut self,
        run_id: &str,
        terminal_state: &str,
        reason: &str,
    ) -> CoreResult<RunRecord> {
        if terminal_state != "failed" && terminal_state != "blocked" {
            return Err(CoreError::InvalidState(format!(
                "terminal failure state must be failed or blocked, got {terminal_state}"
            )));
        }
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        let policy_state = if terminal_state == "blocked" {
            "blocked"
        } else {
            "auto_allowed"
        };
        let event_type = if terminal_state == "blocked" {
            "run_blocked"
        } else {
            "run_failed"
        };
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE runs SET state = ?, policy_state = ?, updated_at = ? WHERE id = ?",
            params![terminal_state, policy_state, timestamp, run.id],
        )?;
        tx.execute(
            "UPDATE tasks SET state = ?, updated_at = ? WHERE id = ? AND state NOT IN ('completed', 'cancelled')",
            params![terminal_state, timestamp, run.task_id],
        )?;
        append_event(
            &tx,
            "run",
            &run.id,
            Some(&run.task_id),
            Some(&run.id),
            event_type,
            &run.employee_id,
            json!({ "state": terminal_state, "policy_state": policy_state, "reason": reason }),
        )?;
        tx.commit()?;
        self.get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id} after failure update")))
    }

    /// Completes a Run when a verification/re-check task confirms zero code changes are needed
    /// AND the core verification gate actually ran and passed on clean HEAD.
    /// Never queues a merge commit (since no files changed) and rejects empty or failing checks.
    pub fn complete_run_verified_no_changes(
        &mut self,
        run_id: &str,
        verification_checks_json: serde_json::Value,
        summary: &str,
    ) -> CoreResult<RunRecord> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        let checks_ok = verification_checks_json.as_array().is_some_and(|arr| {
            !arr.is_empty()
                && arr
                    .iter()
                    .all(|item| item.get("passed").and_then(|v| v.as_bool()) == Some(true))
        });
        if !checks_ok {
            return Err(CoreError::InvalidState(
                "cannot complete no-change run without passing verification checks".to_string(),
            ));
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE runs SET state = 'completed', policy_state = 'auto_allowed', updated_at = ? WHERE id = ?",
            params![timestamp, run.id],
        )?;
        tx.execute(
            "UPDATE tasks SET state = 'completed', updated_at = ? WHERE id = ? AND state NOT IN ('completed', 'cancelled')",
            params![timestamp, run.task_id],
        )?;
        append_event(
            &tx,
            "run",
            &run.id,
            Some(&run.task_id),
            Some(&run.id),
            "run_completed_no_changes",
            &run.employee_id,
            json!({
                "state": "completed",
                "policy_state": "auto_allowed",
                "changed_files": [],
                "verification_checks": verification_checks_json,
                "summary": summary,
            }),
        )?;
        tx.commit()?;
        self.get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id} after completion update")))
    }

    pub fn cancel_run(&mut self, run_id: &str, reason: &str) -> CoreResult<RunRecord> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        if matches!(
            run.state.as_str(),
            "merged" | "reverted" | "completed" | "cancelled" | "failed" | "blocked"
        ) {
            return Ok(run);
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE runs SET state = 'cancelled', policy_state = 'auto_allowed', updated_at = ? WHERE id = ?",
            params![timestamp, run.id],
        )?;
        append_event(
            &tx,
            "run",
            &run.id,
            Some(&run.task_id),
            Some(&run.id),
            "run_cancelled",
            &run.employee_id,
            json!({ "state": "cancelled", "policy_state": "auto_allowed", "reason": reason }),
        )?;
        tx.commit()?;
        self.get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id} after cancel update")))
    }

    #[allow(dead_code)]
    pub fn mark_run_ready_for_human_merge(&mut self, run_id: &str) -> CoreResult<RunRecord> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        let artifacts = self.list_artifacts_for_run(run_id)?;
        let reviews = self.list_reviews_for_run(run_id)?;
        let valid_pair = reviews.iter().any(|review| {
            review.verdict == "pass"
                && artifacts.iter().any(|artifact| {
                    artifact.id == review.artifact_id
                        && artifact.test_exit_code == 0
                        && artifact.diff_hash == review.checked_artifact_hash
                })
        });
        if !valid_pair {
            return Err(CoreError::InvalidState(
                "run cannot enter ready_for_human_merge without passing artifact and matching pass review".to_string(),
            ));
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE runs SET state = 'ready_for_human_merge', policy_state = 'approval_pending', updated_at = ? WHERE id = ?",
            params![timestamp, run.id],
        )?;
        tx.commit()?;
        self.get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))
    }

    pub fn get_assignment_snapshot_by_run(
        &self,
        run_id: &str,
    ) -> CoreResult<Option<AssignmentSnapshotRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, run_id, project_id, goal_version_id, task_id, council_session_id, employee_id, employee_default_provider, employee_default_model_id, employee_default_reasoning_effort, run_resolved_provider, run_resolved_model_id, run_resolved_reasoning_effort, execution_mode, snapshot_json, created_at FROM assignment_snapshots WHERE run_id = ?",
                [run_id],
                |row| {
                    Ok(AssignmentSnapshotRecord {
                        id: row.get(0)?,
                        run_id: row.get(1)?,
                        project_id: row.get(2)?,
                        goal_version_id: row.get(3)?,
                        task_id: row.get(4)?,
                        council_session_id: row.get(5)?,
                        employee_id: row.get(6)?,
                        employee_default_provider: row.get(7)?,
                        employee_default_model_id: row.get(8)?,
                        employee_default_reasoning_effort: row.get(9)?,
                        run_resolved_provider: row.get(10)?,
                        run_resolved_model_id: row.get(11)?,
                        run_resolved_reasoning_effort: row.get(12)?,
                        execution_mode: row.get(13)?,
                        snapshot_json: row.get(14)?,
                        created_at: row.get(15)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn list_runs_for_task(&self, task_id: &str) -> CoreResult<Vec<RunRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, task_id, goal_version_id, employee_id, parent_run_id, state, policy_state, resolved_provider, resolved_model_id, resolved_reasoning_effort, workspace_metadata_json, created_at FROM runs WHERE task_id = ? ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([task_id], |row| {
            Ok(RunRecord {
                id: row.get(0)?,
                task_id: row.get(1)?,
                goal_version_id: row.get(2)?,
                employee_id: row.get(3)?,
                parent_run_id: row.get(4)?,
                state: row.get(5)?,
                policy_state: row.get(6)?,
                resolved_provider: row.get(7)?,
                resolved_model_id: row.get(8)?,
                resolved_reasoning_effort: row.get(9)?,
                workspace_metadata_json: row.get(10)?,
                created_at: row.get(11)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    #[allow(dead_code)]
    pub fn list_artifacts_for_run(&self, run_id: &str) -> CoreResult<Vec<ArtifactRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, run_id, diff_hash, test_command, test_exit_code, test_output_hash, fixture_payload_json FROM artifacts WHERE run_id = ? ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([run_id], |row| {
            Ok(ArtifactRecord {
                id: row.get(0)?,
                run_id: row.get(1)?,
                diff_hash: row.get(2)?,
                test_command: row.get(3)?,
                test_exit_code: row.get(4)?,
                test_output_hash: row.get(5)?,
                fixture_payload_json: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    #[allow(dead_code)]
    pub fn list_reviews_for_run(&self, run_id: &str) -> CoreResult<Vec<ReviewRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, run_id, artifact_id, verdict, reviewer, checked_artifact_hash FROM reviews WHERE run_id = ? ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([run_id], |row| {
            Ok(ReviewRecord {
                id: row.get(0)?,
                run_id: row.get(1)?,
                artifact_id: row.get(2)?,
                verdict: row.get(3)?,
                reviewer: row.get(4)?,
                checked_artifact_hash: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    #[allow(dead_code)]
    pub fn block_main_merge(&mut self, run_id: &str) -> CoreResult<()> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        let tx = self.immediate_transaction()?;
        append_event(
            &tx,
            "run",
            &run.id,
            Some(&run.task_id),
            Some(&run.id),
            "main_merge_blocked",
            "merge_policy",
            json!({ "reason": "human merge required" }),
        )?;
        tx.commit()?;
        Err(CoreError::PolicyBlocked(
            "main automatic merge is disabled".to_string(),
        ))
    }

    /// Corrects the branch Worker Runs start from and humans merge into.
    pub fn set_project_base_branch(
        &mut self,
        project_id: &str,
        base_branch: &str,
        actor: &str,
    ) -> CoreResult<ProjectRecord> {
        let previous = self
            .get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
        let branch = base_branch.trim();
        let valid = !branch.is_empty()
            && !branch.starts_with('-')
            && !branch.contains("..")
            && !branch.contains(char::is_whitespace)
            && !branch.ends_with('/');
        if !valid {
            return Err(CoreError::InvalidState(format!(
                "`{base_branch}` is not a usable branch name"
            )));
        }
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE projects SET base_branch = ? WHERE id = ?",
            params![branch, project_id],
        )?;
        append_event(
            &tx,
            "project",
            project_id,
            None,
            None,
            "project_base_branch_changed",
            actor,
            json!({ "from": previous.base_branch, "to": branch }),
        )?;
        tx.commit()?;
        self.get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))
    }

    pub fn get_project(&self, id: &str) -> CoreResult<Option<ProjectRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, name, repository_root, base_branch, development_branch, summary, active_goal_version_id, created_at, archived_at FROM projects WHERE id = ?",
                [id],
                |row| {
                    Ok(ProjectRecord {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        repository_root: row.get(2)?,
                        base_branch: row.get(3)?,
                        development_branch: row.get(4)?,
                        summary: row.get(5)?,
                        active_goal_version_id: row.get(6)?,
                        created_at: row.get(7)?,
                        archived_at: row.get(8)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn archive_project(&mut self, project_id: &str, actor: &str) -> CoreResult<ProjectRecord> {
        let project = self
            .get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
        if project.archived_at.is_some() {
            return Ok(project);
        }
        let active_runs: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM runs r JOIN tasks t ON r.task_id = t.id WHERE t.project_id = ? AND r.state IN ('queued', 'running')",
            [project_id],
            |row| row.get(0),
        )?;
        if active_runs > 0 {
            return Err(CoreError::InvalidState(format!(
                "실행 중이거나 대기 중인 작업이 {active_runs}건 있어 프로젝트를 삭제할 수 없습니다."
            )));
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        let active_assignments: Vec<(String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT id, employee_id FROM project_assignments WHERE project_id = ? AND task_id IS NULL AND status = 'active'",
            )?;
            let mapped = stmt.query_map([project_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        tx.execute(
            "UPDATE project_assignments SET status = 'cleared' WHERE project_id = ? AND task_id IS NULL AND status = 'active'",
            [project_id],
        )?;
        for (assignment_id, employee_id) in &active_assignments {
            append_event(
                &tx,
                "project_assignment",
                assignment_id,
                None,
                None,
                "project_assignment_cleared",
                actor,
                json!({
                    "project_id": project_id,
                    "employee_id": employee_id,
                    "reason": "project_archived"
                }),
            )?;
        }
        tx.execute(
            "UPDATE projects SET archived_at = ? WHERE id = ?",
            params![timestamp, project_id],
        )?;
        append_event(
            &tx,
            "project",
            project_id,
            None,
            None,
            "project_archived",
            actor,
            json!({
                "project_id": project_id,
                "name": project.name,
                "archived_at": timestamp,
                "cleared_assignments": active_assignments.len()
            }),
        )?;
        tx.commit()?;
        self.get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))
    }

    pub fn restore_project(&mut self, project_id: &str, actor: &str) -> CoreResult<ProjectRecord> {
        let project = self
            .get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
        if project.archived_at.is_none() {
            return Ok(project);
        }
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE projects SET archived_at = NULL WHERE id = ?",
            [project_id],
        )?;
        append_event(
            &tx,
            "project",
            project_id,
            None,
            None,
            "project_restored",
            actor,
            json!({
                "project_id": project_id,
                "name": project.name
            }),
        )?;
        tx.commit()?;
        self.get_project(project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))
    }

    /// Sets the Worker scope and verification commands of a project (D-028).
    pub fn set_project_worker_settings(
        &mut self,
        project_id: &str,
        allowed_paths: &[String],
        verification_commands: &[Vec<String>],
        actor: &str,
    ) -> CoreResult<ProjectWorkerSettings> {
        if self.get_project(project_id)?.is_none() {
            return Err(CoreError::NotFound(format!("project {project_id}")));
        }
        let mut normalized = Vec::with_capacity(allowed_paths.len());
        for raw in allowed_paths {
            let path = normalize_allowed_path(raw)?;
            if !normalized.contains(&path) {
                normalized.push(path);
            }
        }
        if normalized.is_empty() {
            return Err(CoreError::InvalidState(
                "at least one allowed path is required".to_string(),
            ));
        }
        let commands: Vec<Vec<String>> = verification_commands
            .iter()
            .map(|cmd| cmd.iter().map(|part| part.trim().to_string()).collect())
            .collect();
        if commands.is_empty()
            || commands
                .iter()
                .any(|cmd: &Vec<String>| cmd.first().is_none_or(|program| program.is_empty()))
        {
            return Err(CoreError::InvalidState(
                "at least one verification command with a program is required".to_string(),
            ));
        }
        let updated_at = now();
        let allowed_json = canonical(&normalized)?;
        let commands_json = canonical(&commands)?;
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO project_worker_settings (project_id, allowed_paths_json, verification_commands_json, updated_at) VALUES (?, ?, ?, ?) \
             ON CONFLICT(project_id) DO UPDATE SET allowed_paths_json = excluded.allowed_paths_json, verification_commands_json = excluded.verification_commands_json, updated_at = excluded.updated_at",
            params![project_id, allowed_json, commands_json, updated_at],
        )?;
        append_event(
            &tx,
            "project",
            project_id,
            None,
            None,
            "project_worker_settings_updated",
            actor,
            json!({ "allowed_paths": normalized, "verification_commands": commands }),
        )?;
        tx.commit()?;
        Ok(ProjectWorkerSettings {
            project_id: project_id.to_string(),
            allowed_paths: normalized,
            verification_commands: commands,
            updated_at,
        })
    }

    /// Records a rejection reason, a human intervention or a defect (D-027 step 3).
    /// Rows are append-only; a correction is a new row.
    pub fn record_intervention(
        &mut self,
        input: InterventionInput,
    ) -> CoreResult<InterventionRecord> {
        if self.get_project(&input.project_id)?.is_none() {
            return Err(CoreError::NotFound(format!("project {}", input.project_id)));
        }
        let kind = input.kind.trim().to_ascii_lowercase();
        if !INTERVENTION_KINDS.contains(&kind.as_str()) {
            return Err(CoreError::InvalidState(format!(
                "intervention kind must be one of {}",
                INTERVENTION_KINDS.join(", ")
            )));
        }
        let issue_key = normalize_issue_key(&input.issue_key)?;
        let reason = input.reason.trim().to_string();
        if reason.is_empty() {
            return Err(CoreError::InvalidState(
                "an intervention needs a reason".to_string(),
            ));
        }
        let actor = input.actor.trim().to_string();
        if actor.is_empty() {
            return Err(CoreError::InvalidState(
                "an intervention needs an actor".to_string(),
            ));
        }
        let task_id = input.task_id.filter(|v| !v.trim().is_empty());
        let run_id = input.run_id.filter(|v| !v.trim().is_empty());
        if let Some(task_id) = task_id.as_deref() {
            let task = self
                .get_task(task_id)?
                .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
            if task.project_id != input.project_id {
                return Err(CoreError::InvalidState(
                    "task belongs to a different project".to_string(),
                ));
            }
        }
        if let Some(run_id) = run_id.as_deref() {
            let run = self
                .get_run(run_id)?
                .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
            if task_id.as_deref().is_some_and(|t| t != run.task_id) {
                return Err(CoreError::InvalidState(
                    "run belongs to a different task".to_string(),
                ));
            }
        }
        let id = new_id();
        let created_at = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO interventions (id, project_id, task_id, run_id, kind, issue_key, reason, actor, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![id, input.project_id, task_id, run_id, kind, issue_key, reason, actor, created_at],
        )?;
        append_event(
            &tx,
            "intervention",
            &id,
            task_id.as_deref(),
            run_id.as_deref(),
            "intervention_recorded",
            &actor,
            json!({ "project_id": input.project_id, "kind": kind, "issue_key": issue_key }),
        )?;
        tx.commit()?;
        Ok(InterventionRecord {
            id,
            project_id: input.project_id,
            task_id,
            run_id,
            kind,
            issue_key,
            reason,
            actor,
            created_at,
        })
    }

    pub fn list_interventions(
        &self,
        project_id: Option<&str>,
    ) -> CoreResult<Vec<InterventionRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, task_id, run_id, kind, issue_key, reason, actor, created_at FROM interventions \
             WHERE (?1 IS NULL OR project_id = ?1) ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([project_id], |row| {
            Ok(InterventionRecord {
                id: row.get(0)?,
                project_id: row.get(1)?,
                task_id: row.get(2)?,
                run_id: row.get(3)?,
                kind: row.get(4)?,
                issue_key: row.get(5)?,
                reason: row.get(6)?,
                actor: row.get(7)?,
                created_at: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Counts interventions per issue key and flags the keys that repeated often enough to
    /// justify a machine check (D-027 step 3: only mistakes seen twice get one).
    pub fn summarize_interventions(
        &self,
        project_id: Option<&str>,
    ) -> CoreResult<InterventionSummary> {
        let records = self.list_interventions(project_id)?;
        let mut by_kind: Vec<(String, i64)> = Vec::new();
        let mut issues: Vec<InterventionSummaryRow> = Vec::new();
        for record in &records {
            match by_kind.iter_mut().find(|(kind, _)| kind == &record.kind) {
                Some((_, count)) => *count += 1,
                None => by_kind.push((record.kind.clone(), 1)),
            }
            match issues
                .iter_mut()
                .find(|row| row.issue_key == record.issue_key)
            {
                Some(row) => {
                    row.count += 1;
                    if !row.kinds.contains(&record.kind) {
                        row.kinds.push(record.kind.clone());
                    }
                    if !row.projects.contains(&record.project_id) {
                        row.projects.push(record.project_id.clone());
                    }
                    row.last_at = record.created_at.clone();
                }
                None => issues.push(InterventionSummaryRow {
                    issue_key: record.issue_key.clone(),
                    count: 1,
                    kinds: vec![record.kind.clone()],
                    projects: vec![record.project_id.clone()],
                    first_at: record.created_at.clone(),
                    last_at: record.created_at.clone(),
                    machine_check_candidate: false,
                }),
            }
        }
        for row in &mut issues {
            row.machine_check_candidate = row.count >= MACHINE_CHECK_REPEAT_THRESHOLD;
        }
        issues.sort_by(|a, b| b.count.cmp(&a.count).then(a.issue_key.cmp(&b.issue_key)));
        Ok(InterventionSummary {
            total: records.len() as i64,
            by_kind,
            issues,
        })
    }

    /// Sets the Worker guide of a project (D-029). The text is trimmed; an empty guide or one
    /// longer than `PROJECT_WORKER_GUIDE_MAX_CHARS` is refused. The full text and its hash go
    /// into the event log, so earlier guides stay readable after a change.
    pub fn set_project_worker_guide(
        &mut self,
        project_id: &str,
        guide_text: &str,
        actor: &str,
    ) -> CoreResult<ProjectWorkerGuide> {
        if self.get_project(project_id)?.is_none() {
            return Err(CoreError::NotFound(format!("project {project_id}")));
        }
        let (text, chars) = normalize_guide_text(guide_text, PROJECT_WORKER_GUIDE_MAX_CHARS)?;
        let guide_sha256 = hash_text(&text);
        let updated_at = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO project_worker_guides (project_id, guide_text, guide_sha256, updated_at) VALUES (?, ?, ?, ?) \
             ON CONFLICT(project_id) DO UPDATE SET guide_text = excluded.guide_text, guide_sha256 = excluded.guide_sha256, updated_at = excluded.updated_at",
            params![project_id, text, guide_sha256, updated_at],
        )?;
        append_event(
            &tx,
            "project",
            project_id,
            None,
            None,
            "project_worker_guide_updated",
            actor,
            json!({ "guide_sha256": guide_sha256, "chars": chars, "guide_text": text }),
        )?;
        tx.commit()?;
        Ok(ProjectWorkerGuide {
            project_id: project_id.to_string(),
            guide_text: text,
            guide_sha256,
            updated_at,
        })
    }

    /// Removes the Worker guide of a project. Returns whether one was set.
    pub fn clear_project_worker_guide(
        &mut self,
        project_id: &str,
        actor: &str,
    ) -> CoreResult<bool> {
        if self.get_project(project_id)?.is_none() {
            return Err(CoreError::NotFound(format!("project {project_id}")));
        }
        // Read the guide being removed inside the write transaction, so a guide set by another
        // process in between is the one recorded as cleared.
        let tx = self.immediate_transaction()?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT guide_sha256 FROM project_worker_guides WHERE project_id = ?",
                [project_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(previous_sha256) = previous else {
            return Ok(false);
        };
        tx.execute(
            "DELETE FROM project_worker_guides WHERE project_id = ?",
            [project_id],
        )?;
        append_event(
            &tx,
            "project",
            project_id,
            None,
            None,
            "project_worker_guide_cleared",
            actor,
            json!({ "previous_guide_sha256": previous_sha256 }),
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn get_project_worker_guide(
        &self,
        project_id: &str,
    ) -> CoreResult<Option<ProjectWorkerGuide>> {
        Ok(self
            .conn
            .query_row(
                "SELECT guide_text, guide_sha256, updated_at FROM project_worker_guides WHERE project_id = ?",
                [project_id],
                |row| {
                    Ok(ProjectWorkerGuide {
                        project_id: project_id.to_string(),
                        guide_text: row.get(0)?,
                        guide_sha256: row.get(1)?,
                        updated_at: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Marks a consult/plan-only task completed without spawning a coding worker or editing
    /// repository files, and appends an audit event in the same transaction.
    pub fn complete_consult_task(
        &mut self,
        task_id: &str,
        summary: &str,
    ) -> CoreResult<TaskRecord> {
        let task = self
            .get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE tasks SET state = 'completed', updated_at = ? WHERE id = ?",
            params![timestamp, task.id],
        )?;
        append_event(
            &tx,
            "task",
            &task.id,
            Some(&task.id),
            None,
            "task_consult_completed",
            "elvin",
            json!({
                "project_id": task.project_id,
                "summary": summary
            }),
        )?;
        tx.commit()?;
        self.get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))
    }

    /// Appends one line to a project's 3-section guide (`keep` / `remember` / `avoid`), using the
    /// exact same `## 지켜야 할 것 / ## 기억해야 할 것 / ## 하지 말아야 할 것` layout as the PWA modal,
    /// and syncs `constraints` / `prohibited_scope` on the active goal so the Council sees it too.
    pub fn append_project_memory_item(
        &mut self,
        project_id: &str,
        section: &str,
        item: &str,
        actor: &str,
    ) -> CoreResult<ProjectWorkerGuide> {
        let cleaned_item = item
            .trim()
            .trim_start_matches(['-', '•', '*'])
            .trim()
            .replace(['\r', '\n'], " ");
        if cleaned_item.is_empty() {
            return Err(CoreError::InvalidState(
                "추가할 기억/규칙 내용을 입력해 주세요.".to_string(),
            ));
        }
        let sec = match section.trim().to_ascii_lowercase().as_str() {
            "keep" | "지켜야 할 것" | "규칙" => "keep",
            "avoid" | "하지 말아야 할 것" | "금지" => "avoid",
            _ => "remember",
        };
        let existing_text = self
            .get_project_worker_guide(project_id)?
            .map(|g| g.guide_text)
            .unwrap_or_default();

        let (mut keep_lines, mut remember_lines, mut avoid_lines) =
            split_project_guide_sections(&existing_text);

        // If the project has existing goal prohibitions (e.g. `main auto-merge`) and no avoid lines yet,
        // preserve them so appending does not accidentally hide goal prohibitions in the UI.
        if avoid_lines.is_empty() {
            if let Ok(goal) = self.get_active_goal(project_id) {
                for p in goal.prohibited_scope {
                    let trimmed = p.trim().to_string();
                    if !trimmed.is_empty() && !avoid_lines.contains(&trimmed) {
                        avoid_lines.push(trimmed);
                    }
                }
            }
        }

        let target_vec = match sec {
            "keep" => &mut keep_lines,
            "avoid" => &mut avoid_lines,
            _ => &mut remember_lines,
        };
        if !target_vec
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&cleaned_item))
        {
            target_vec.push(cleaned_item);
        }

        let joined = join_project_guide_sections(&keep_lines, &remember_lines, &avoid_lines);
        let saved = self.set_project_worker_guide(project_id, &joined, actor)?;

        // Sync active goal constraints / prohibited_scope for Council visibility (same logic as PWA).
        if self.get_active_goal(project_id).is_ok() {
            let mut constraints: Vec<String> = keep_lines
                .iter()
                .filter(|s| !s.starts_with('#'))
                .cloned()
                .collect();
            for r in &remember_lines {
                constraints.push(format!("기억: {r}"));
            }
            constraints.truncate(30);
            let prohibited = if avoid_lines.is_empty() {
                None
            } else {
                Some(avoid_lines)
            };
            let _ = self.revise_goal(GoalRevisionInput {
                project_id: project_id.to_string(),
                change_type: GoalChangeKind::Superseding,
                objective: None,
                scope: None,
                prohibited_scope: prohibited,
                constraints: if constraints.is_empty() {
                    None
                } else {
                    Some(constraints)
                },
                acceptance: None,
            });
        }

        Ok(saved)
    }

    /// Records on the Run which project guide was handed to its Worker (D-029).
    pub fn record_worker_guide_supplied(
        &mut self,
        task_id: &str,
        run_id: &str,
        guide: &ProjectWorkerGuide,
    ) -> CoreResult<()> {
        let tx = self.immediate_transaction()?;
        append_event(
            &tx,
            "run",
            run_id,
            Some(task_id),
            Some(run_id),
            "worker_project_guide_supplied",
            "v2-core",
            json!({
                "project_id": guide.project_id,
                "guide_sha256": guide.guide_sha256,
                "guide_updated_at": guide.updated_at,
            }),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Sets the common Worker guide (D-030): the rules every project's Workers receive. Same
    /// handling as a project guide: trimmed, refused when empty or over
    /// `WORKER_COMMON_GUIDE_MAX_CHARS`, and every version kept in the event log with its text.
    pub fn set_worker_common_guide(
        &mut self,
        guide_text: &str,
        actor: &str,
    ) -> CoreResult<WorkerCommonGuide> {
        let (text, chars) = normalize_guide_text(guide_text, WORKER_COMMON_GUIDE_MAX_CHARS)?;
        let guide_sha256 = hash_text(&text);
        let updated_at = now();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO worker_common_guide (id, guide_text, guide_sha256, updated_at) VALUES (1, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET guide_text = excluded.guide_text, guide_sha256 = excluded.guide_sha256, updated_at = excluded.updated_at",
            params![text, guide_sha256, updated_at],
        )?;
        append_event(
            &tx,
            WORKER_COMMON_GUIDE_AGGREGATE,
            WORKER_COMMON_GUIDE_AGGREGATE,
            None,
            None,
            "worker_common_guide_updated",
            actor,
            json!({ "guide_sha256": guide_sha256, "chars": chars, "guide_text": text }),
        )?;
        tx.commit()?;
        Ok(WorkerCommonGuide {
            guide_text: text,
            guide_sha256,
            updated_at,
        })
    }

    /// Removes the common Worker guide. Returns whether one was set. The guide being removed is
    /// read inside the write transaction, like the project guide's.
    pub fn clear_worker_common_guide(&mut self, actor: &str) -> CoreResult<bool> {
        let tx = self.immediate_transaction()?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT guide_sha256 FROM worker_common_guide WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let Some(previous_sha256) = previous else {
            return Ok(false);
        };
        tx.execute("DELETE FROM worker_common_guide WHERE id = 1", [])?;
        append_event(
            &tx,
            WORKER_COMMON_GUIDE_AGGREGATE,
            WORKER_COMMON_GUIDE_AGGREGATE,
            None,
            None,
            "worker_common_guide_cleared",
            actor,
            json!({ "previous_guide_sha256": previous_sha256 }),
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn get_worker_common_guide(&self) -> CoreResult<Option<WorkerCommonGuide>> {
        Ok(self
            .conn
            .query_row(
                "SELECT guide_text, guide_sha256, updated_at FROM worker_common_guide WHERE id = 1",
                [],
                |row| {
                    Ok(WorkerCommonGuide {
                        guide_text: row.get(0)?,
                        guide_sha256: row.get(1)?,
                        updated_at: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Records on the Run which common guide was handed to its Worker (D-030).
    pub fn record_worker_common_guide_supplied(
        &mut self,
        task_id: &str,
        run_id: &str,
        guide: &WorkerCommonGuide,
    ) -> CoreResult<()> {
        let tx = self.immediate_transaction()?;
        append_event(
            &tx,
            "run",
            run_id,
            Some(task_id),
            Some(run_id),
            "worker_common_guide_supplied",
            "v2-core",
            json!({
                "guide_sha256": guide.guide_sha256,
                "guide_updated_at": guide.updated_at,
            }),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Keeps what the Worker reported when it finished (D-030). The report used to reach only
    /// the caller's output, clipped to 200 characters, and was dropped when the Run stopped
    /// afterwards, so a Worker that explained why it changed nothing left no trace.
    pub fn record_worker_summary(
        &mut self,
        task_id: &str,
        run_id: &str,
        summary: &str,
    ) -> CoreResult<()> {
        let tx = self.immediate_transaction()?;
        append_event(
            &tx,
            "run",
            run_id,
            Some(task_id),
            Some(run_id),
            "worker_summary_recorded",
            "v2-core",
            json!({ "summary": summary, "chars": summary.chars().count() }),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_project_worker_settings(
        &self,
        project_id: &str,
    ) -> CoreResult<Option<ProjectWorkerSettings>> {
        let row = self
            .conn
            .query_row(
                "SELECT allowed_paths_json, verification_commands_json, updated_at FROM project_worker_settings WHERE project_id = ?",
                [project_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((allowed_json, commands_json, updated_at)) = row else {
            return Ok(None);
        };
        Ok(Some(ProjectWorkerSettings {
            project_id: project_id.to_string(),
            allowed_paths: serde_json::from_str(&allowed_json)?,
            verification_commands: serde_json::from_str(&commands_json)?,
            updated_at,
        }))
    }

    pub fn get_goal(&self, id: &str) -> CoreResult<Option<GoalRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, project_id, version, objective, scope_json, prohibited_scope_json, constraints_json, acceptance_json, change_type, supersedes_id, is_active, created_at FROM goal_versions WHERE id = ?",
                [id],
                goal_from_row,
            )
            .optional()?)
    }

    pub fn list_goals(&self, project_id: &str) -> CoreResult<Vec<GoalRecord>> {
        let mut statement = self.conn.prepare("SELECT id, project_id, version, objective, scope_json, prohibited_scope_json, constraints_json, acceptance_json, change_type, supersedes_id, is_active, created_at FROM goal_versions WHERE project_id = ? ORDER BY version")?;
        let rows = statement.query_map([project_id], goal_from_row)?;
        let goals = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(goals)
    }

    pub fn get_active_goal(&self, project_id: &str) -> CoreResult<GoalRecord> {
        let goal_id: String = self.conn.query_row(
            "SELECT active_goal_version_id FROM projects WHERE id = ?",
            [project_id],
            |row| row.get(0),
        )?;
        self.get_goal(&goal_id)?
            .ok_or_else(|| CoreError::NotFound(format!("active goal version {goal_id}")))
    }

    pub fn get_employee(&self, id: &str) -> CoreResult<Option<EmployeeRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, display_name, default_provider, default_model_id, default_reasoning_effort, capabilities_json, availability FROM employees WHERE id = ?",
                [id],
                |row| {
                    Ok(EmployeeRecord {
                        id: row.get(0)?,
                        display_name: row.get(1)?,
                        default_provider: row.get(2)?,
                        default_model_id: row.get(3)?,
                        default_reasoning_effort: row.get(4)?,
                        capabilities: parse_json(row.get(5)?)?,
                        availability: row.get(6)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn get_task(&self, id: &str) -> CoreResult<Option<TaskRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, project_id, goal_version_id, origin, request_hash, title, description, state, policy_state, parent_task_id, task_kind, thread_id, created_at, updated_at FROM tasks WHERE id = ?",
                [id],
                task_from_row,
            )
            .optional()?)
    }

    pub fn get_council_session(&self, id: &str) -> CoreResult<Option<CouncilSessionRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, task_id, packet_json, packet_hash, mode, hange_called, hange_rounds, final_decision_json FROM council_sessions WHERE id = ?",
                [id],
                |row| {
                    Ok(CouncilSessionRecord {
                        id: row.get(0)?,
                        task_id: row.get(1)?,
                        packet_json: row.get(2)?,
                        packet_hash: row.get(3)?,
                        mode: row.get(4)?,
                        hange_called: row.get::<_, i64>(5)? == 1,
                        hange_rounds: row.get(6)?,
                        final_decision_json: row.get(7)?,
                    })
                },
            )
            .optional()?)
    }

    #[allow(dead_code)]
    pub fn list_council_opinions(&self, session_id: &str) -> CoreResult<Vec<CouncilOpinionRecord>> {
        let mut statement = self.conn.prepare("SELECT id, session_id, actor, input_packet_json, packet_hash, opinion_json FROM council_opinions WHERE session_id = ? ORDER BY created_at, id")?;
        let rows = statement.query_map([session_id], |row| {
            Ok(CouncilOpinionRecord {
                id: row.get(0)?,
                session_id: row.get(1)?,
                actor: row.get(2)?,
                input_packet_json: row.get(3)?,
                packet_hash: row.get(4)?,
                opinion_json: row.get(5)?,
            })
        })?;
        let opinions = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(opinions)
    }

    #[allow(dead_code)]
    pub fn list_council_provider_attempts(
        &self,
        session_id: &str,
    ) -> CoreResult<Vec<CouncilProviderAttemptRecord>> {
        let mut statement = self.conn.prepare("SELECT id, session_id, actor, stage, provider_id, requested_model_id, status, error_type, timeout_seconds, latency_ms, attempt_count, request_id, observed_model_id, model_identity_status, model_drift, execution_mode, prompt_bytes, evidence_bytes, created_at FROM council_provider_attempts WHERE session_id = ? ORDER BY created_at, id")?;
        let rows = statement.query_map([session_id], |row| {
            let drift_raw: Option<i64> = row.get(14)?;
            Ok(CouncilProviderAttemptRecord {
                id: row.get(0)?,
                session_id: row.get(1)?,
                actor: row.get(2)?,
                stage: row.get(3)?,
                provider_id: row.get(4)?,
                requested_model_id: row.get(5)?,
                status: row.get(6)?,
                error_type: row.get(7)?,
                timeout_seconds: row.get(8)?,
                latency_ms: row.get(9)?,
                attempt_count: row.get(10)?,
                request_id: row.get(11)?,
                observed_model_id: row.get(12)?,
                model_identity_status: row.get(13)?,
                model_drift: drift_raw.map(|value| value != 0),
                execution_mode: row.get(15)?,
                prompt_bytes: row.get(16)?,
                evidence_bytes: row.get(17)?,
                created_at: row.get(18)?,
            })
        })?;
        let attempts = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(attempts)
    }

    pub fn get_run(&self, id: &str) -> CoreResult<Option<RunRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, task_id, goal_version_id, employee_id, parent_run_id, state, policy_state, resolved_provider, resolved_model_id, resolved_reasoning_effort, workspace_metadata_json, created_at FROM runs WHERE id = ?",
                [id],
                |row| {
                    Ok(RunRecord {
                        id: row.get(0)?,
                        task_id: row.get(1)?,
                        goal_version_id: row.get(2)?,
                        employee_id: row.get(3)?,
                        parent_run_id: row.get(4)?,
                        state: row.get(5)?,
                        policy_state: row.get(6)?,
                        resolved_provider: row.get(7)?,
                        resolved_model_id: row.get(8)?,
                        resolved_reasoning_effort: row.get(9)?,
                        workspace_metadata_json: row.get(10)?,
                        created_at: row.get(11)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn get_artifact(&self, id: &str) -> CoreResult<Option<ArtifactRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, run_id, diff_hash, test_command, test_exit_code, test_output_hash, fixture_payload_json FROM artifacts WHERE id = ?",
                [id],
                |row| {
                    Ok(ArtifactRecord {
                        id: row.get(0)?,
                        run_id: row.get(1)?,
                        diff_hash: row.get(2)?,
                        test_command: row.get(3)?,
                        test_exit_code: row.get(4)?,
                        test_output_hash: row.get(5)?,
                        fixture_payload_json: row.get(6)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn get_review(&self, id: &str) -> CoreResult<Option<ReviewRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, run_id, artifact_id, verdict, reviewer, checked_artifact_hash FROM reviews WHERE id = ?",
                [id],
                |row| {
                    Ok(ReviewRecord {
                        id: row.get(0)?,
                        run_id: row.get(1)?,
                        artifact_id: row.get(2)?,
                        verdict: row.get(3)?,
                        reviewer: row.get(4)?,
                        checked_artifact_hash: row.get(5)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn list_events(
        &self,
        aggregate_id: Option<&str>,
        limit: usize,
    ) -> CoreResult<Vec<EventRecord>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut statement = self.conn.prepare("SELECT event_id, aggregate_type, aggregate_id, task_id, run_id, event_type, actor, payload_json, payload_hash, created_at FROM events WHERE (?1 IS NULL OR aggregate_id = ?1) ORDER BY created_at, event_id LIMIT ?2")?;
        let rows = statement.query_map(params![aggregate_id, limit], event_from_row)?;
        let events = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(events)
    }

    pub fn list_projects(&self) -> CoreResult<Vec<ProjectRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, name, repository_root, base_branch, development_branch, summary, active_goal_version_id, created_at, archived_at FROM projects WHERE archived_at IS NULL ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ProjectRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                repository_root: row.get(2)?,
                base_branch: row.get(3)?,
                development_branch: row.get(4)?,
                summary: row.get(5)?,
                active_goal_version_id: row.get(6)?,
                created_at: row.get(7)?,
                archived_at: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn list_archived_projects(&self) -> CoreResult<Vec<ProjectRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, name, repository_root, base_branch, development_branch, summary, active_goal_version_id, created_at, archived_at FROM projects WHERE archived_at IS NOT NULL ORDER BY archived_at DESC, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ProjectRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                repository_root: row.get(2)?,
                base_branch: row.get(3)?,
                development_branch: row.get(4)?,
                summary: row.get(5)?,
                active_goal_version_id: row.get(6)?,
                created_at: row.get(7)?,
                archived_at: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn ensure_council_leads_seeded(&mut self) -> CoreResult<Vec<EmployeeRecord>> {
        let leads = [
            EmployeeInput {
                employee_id: "elvin".to_string(),
                display_name: "엘빈 단장 (총괄 지휘)".to_string(),
                default_provider: "gemini-cli".to_string(),
                default_model_id: "gemini-4-neon".to_string(),
                default_reasoning_effort: "high".to_string(),
                capabilities: vec![
                    "council".to_string(),
                    "lead".to_string(),
                    "architecture".to_string(),
                    "decision".to_string(),
                    "aside".to_string(),
                    "special-bypass".to_string(),
                ],
                availability: "available".to_string(),
            },
            EmployeeInput {
                employee_id: "levi".to_string(),
                display_name: "리바이 병장 (코드 검수·정예)".to_string(),
                default_provider: "claude-cli".to_string(),
                default_model_id: "claude-opus-5-5".to_string(),
                default_reasoning_effort: "xhigh".to_string(),
                capabilities: vec![
                    "council".to_string(),
                    "lead".to_string(),
                    "review".to_string(),
                    "implementation".to_string(),
                ],
                availability: "available".to_string(),
            },
            EmployeeInput {
                employee_id: "hange".to_string(),
                display_name: "한지 분대장 (시스템 설계·검수)".to_string(),
                default_provider: "openai-codex".to_string(),
                default_model_id: "gpt-6.2-astra".to_string(),
                default_reasoning_effort: "xhigh".to_string(),
                capabilities: vec![
                    "council".to_string(),
                    "lead".to_string(),
                    "research".to_string(),
                    "arbitration".to_string(),
                    "system-design".to_string(),
                ],
                availability: "available".to_string(),
            },
        ];
        let mut out = Vec::with_capacity(leads.len());
        for lead in leads {
            out.push(self.seed_employee(lead)?);
        }
        Ok(out)
    }

    /// Idempotently seeds all 23 practical seats of the approved Survey Corps V2 final roster
    /// (Division 1: 11 incl. restored Python maintenance/migration seat & zero Java seats,
    /// Division 2: 6 incl. immediately activated brand/UI design specialist paired with frontend,
    /// Division 3: 6). Existing employee rows are preserved as-is so custom model assignments are
    /// never overwritten.
    pub fn ensure_final_roster_seeded(&mut self) -> CoreResult<Vec<EmployeeRecord>> {
        let roster = final_23_seat_roster();
        let mut out = Vec::with_capacity(roster.len());
        for seat in roster {
            if let Some(existing) = self.get_employee(&seat.employee_id)? {
                out.push(existing);
            } else {
                let record = self.seed_employee(EmployeeInput {
                    employee_id: seat.employee_id,
                    display_name: seat.character_name_ko,
                    default_provider: seat.default_provider,
                    default_model_id: seat.default_model_id,
                    default_reasoning_effort: seat.default_reasoning_effort,
                    capabilities: seat.capabilities,
                    availability: if seat.activation_status == "active" {
                        "available".to_string()
                    } else {
                        "standby".to_string()
                    },
                })?;
                out.push(record);
            }
        }
        Ok(out)
    }

    /// Idempotently seeds the 5 canonical reserve/special-specialist seats (Plan 1: porco, kenny,
    /// yelena, floch, nile). Existing employee rows are preserved as-is.
    #[allow(dead_code)]
    pub fn ensure_reserve_roster_seeded(&mut self) -> CoreResult<Vec<EmployeeRecord>> {
        let reserves = reserve_5_seat_roster();
        let mut out = Vec::with_capacity(reserves.len());
        for seat in reserves {
            if let Some(existing) = self.get_employee(&seat.employee_id)? {
                out.push(existing);
            } else {
                out.push(self.seed_employee(seat)?);
            }
        }
        Ok(out)
    }
    /// CEO-configured overrides in `runtime_settings` over the D-042 defaults.
    pub fn get_project_tech_tiers(&self) -> CoreResult<BTreeMap<String, String>> {
        let mut stored: BTreeMap<String, String> = self
            .get_runtime_setting(RUNTIME_KEY_PROJECT_TECH_TIERS)?
            .and_then(|raw| serde_json::from_str::<BTreeMap<String, String>>(&raw).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, v)| is_valid_project_tech_tier(v))
            .collect();
        for project in self.list_projects()? {
            stored
                .entry(project.id.clone())
                .or_insert_with(|| default_project_tech_tier(&project.id).to_string());
        }
        Ok(stored)
    }

    /// Persists the 3-tier technology stack tag (`standard_new` | `active_maintenance_migration` |
    /// `prohibited_legacy`) for a single project in `runtime_settings` without altering SQLite schema.
    pub fn set_project_tech_tier(
        &mut self,
        project_id: &str,
        tier_code: &str,
    ) -> CoreResult<BTreeMap<String, String>> {
        let code = tier_code.trim();
        if !is_valid_project_tech_tier(code) {
            return Err(CoreError::InvalidState(format!(
                "invalid tech tier code `{code}` (expected standard_new, active_maintenance_migration, or prohibited_legacy)"
            )));
        }
        if self.get_project(project_id)?.is_none() {
            return Err(CoreError::NotFound(format!("project {project_id}")));
        }
        let mut map = self.get_project_tech_tiers()?;
        map.insert(project_id.to_string(), code.to_string());
        let encoded = serde_json::to_string(&map)?;
        self.set_runtime_setting(RUNTIME_KEY_PROJECT_TECH_TIERS, &encoded)?;
        Ok(map)
    }

    pub fn list_employees(&self) -> CoreResult<Vec<EmployeeRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, display_name, default_provider, default_model_id, default_reasoning_effort, capabilities_json, availability FROM employees WHERE archived_at IS NULL ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(EmployeeRecord {
                id: row.get(0)?,
                display_name: row.get(1)?,
                default_provider: row.get(2)?,
                default_model_id: row.get(3)?,
                default_reasoning_effort: row.get(4)?,
                capabilities: parse_json(row.get(5)?)?,
                availability: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn list_archived_employees(&self) -> CoreResult<Vec<EmployeeRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, display_name, default_provider, default_model_id, default_reasoning_effort, capabilities_json, availability FROM employees WHERE archived_at IS NOT NULL ORDER BY archived_at DESC, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(EmployeeRecord {
                id: row.get(0)?,
                display_name: row.get(1)?,
                default_provider: row.get(2)?,
                default_model_id: row.get(3)?,
                default_reasoning_effort: row.get(4)?,
                capabilities: parse_json(row.get(5)?)?,
                availability: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn archive_employee(
        &mut self,
        employee_id: &str,
        actor: &str,
    ) -> CoreResult<EmployeeRecord> {
        let trimmed = employee_id.trim();
        if trimmed == "elvin" {
            return Err(CoreError::InvalidState(
                "총괄 오케스트레이터 엘빈은 숨길 수 없습니다.".to_string(),
            ));
        }
        let employee = self
            .get_employee(trimmed)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {trimmed}")))?;
        let active_runs: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM runs WHERE employee_id = ? AND state IN ('queued', 'running')",
            [trimmed],
            |row| row.get(0),
        )?;
        if active_runs > 0 {
            return Err(CoreError::InvalidState(format!(
                "진행 중이거나 대기 중인 작업이 {active_runs}건 있어 직원을 숨길 수 없습니다."
            )));
        }
        let timestamp = now();
        let tx = self.immediate_transaction()?;
        let active_assignments: Vec<(String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT id, project_id FROM project_assignments WHERE employee_id = ? AND task_id IS NULL AND status = 'active'",
            )?;
            let mapped = stmt.query_map([trimmed], |row| Ok((row.get(0)?, row.get(1)?)))?;
            mapped.collect::<Result<Vec<_>, _>>()?
        };
        tx.execute(
            "UPDATE project_assignments SET status = 'cleared' WHERE employee_id = ? AND task_id IS NULL AND status = 'active'",
            [trimmed],
        )?;
        for (assignment_id, project_id) in &active_assignments {
            append_event(
                &tx,
                "project_assignment",
                assignment_id,
                None,
                None,
                "project_assignment_cleared",
                actor,
                json!({
                    "project_id": project_id,
                    "employee_id": trimmed,
                    "reason": "employee_archived"
                }),
            )?;
        }
        tx.execute(
            "UPDATE employees SET archived_at = ? WHERE id = ?",
            params![timestamp, trimmed],
        )?;
        append_event(
            &tx,
            "employee",
            trimmed,
            None,
            None,
            "employee_archived",
            actor,
            json!({
                "employee_id": trimmed,
                "display_name": employee.display_name,
                "archived_at": timestamp,
                "cleared_assignments": active_assignments.len()
            }),
        )?;
        tx.commit()?;
        self.get_employee(trimmed)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {trimmed}")))
    }

    pub fn restore_employee(
        &mut self,
        employee_id: &str,
        actor: &str,
    ) -> CoreResult<EmployeeRecord> {
        let trimmed = employee_id.trim();
        let employee = self
            .get_employee(trimmed)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {trimmed}")))?;
        let tx = self.immediate_transaction()?;
        tx.execute(
            "UPDATE employees SET archived_at = NULL WHERE id = ?",
            [trimmed],
        )?;
        append_event(
            &tx,
            "employee",
            trimmed,
            None,
            None,
            "employee_restored",
            actor,
            json!({
                "employee_id": trimmed,
                "display_name": employee.display_name
            }),
        )?;
        tx.commit()?;
        self.get_employee(trimmed)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {trimmed}")))
    }

    pub fn list_tasks_for_project(&self, project_id: &str) -> CoreResult<Vec<TaskRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, project_id, goal_version_id, origin, request_hash, title, description, state, policy_state, parent_task_id, task_kind, thread_id, created_at, updated_at FROM tasks WHERE project_id = ? ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([project_id], task_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn list_runs_for_project(&self, project_id: &str) -> CoreResult<Vec<RunRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT r.id, r.task_id, r.goal_version_id, r.employee_id, r.parent_run_id, r.state, r.policy_state, r.resolved_provider, r.resolved_model_id, r.resolved_reasoning_effort, r.workspace_metadata_json, r.created_at FROM runs r INNER JOIN tasks t ON r.task_id = t.id WHERE t.project_id = ? ORDER BY r.created_at, r.id",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok(RunRecord {
                id: row.get(0)?,
                task_id: row.get(1)?,
                goal_version_id: row.get(2)?,
                employee_id: row.get(3)?,
                parent_run_id: row.get(4)?,
                state: row.get(5)?,
                policy_state: row.get(6)?,
                resolved_provider: row.get(7)?,
                resolved_model_id: row.get(8)?,
                resolved_reasoning_effort: row.get(9)?,
                workspace_metadata_json: row.get(10)?,
                created_at: row.get(11)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn list_runs_for_employee(&self, employee_id: &str) -> CoreResult<Vec<RunRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT id, task_id, goal_version_id, employee_id, parent_run_id, state, policy_state, resolved_provider, resolved_model_id, resolved_reasoning_effort, workspace_metadata_json, created_at FROM runs WHERE employee_id = ? ORDER BY created_at, id",
        )?;
        let rows = statement.query_map([employee_id], |row| {
            Ok(RunRecord {
                id: row.get(0)?,
                task_id: row.get(1)?,
                goal_version_id: row.get(2)?,
                employee_id: row.get(3)?,
                parent_run_id: row.get(4)?,
                state: row.get(5)?,
                policy_state: row.get(6)?,
                resolved_provider: row.get(7)?,
                resolved_model_id: row.get(8)?,
                resolved_reasoning_effort: row.get(9)?,
                workspace_metadata_json: row.get(10)?,
                created_at: row.get(11)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn list_council_sessions_for_project(
        &self,
        project_id: &str,
    ) -> CoreResult<Vec<CouncilSessionRecord>> {
        let mut statement = self.conn.prepare(
            "SELECT cs.id, cs.task_id, cs.packet_json, cs.packet_hash, cs.mode, cs.hange_called, cs.hange_rounds, cs.final_decision_json FROM council_sessions cs INNER JOIN tasks t ON cs.task_id = t.id WHERE t.project_id = ? ORDER BY cs.created_at, cs.id",
        )?;
        let rows = statement.query_map([project_id], |row| {
            Ok(CouncilSessionRecord {
                id: row.get(0)?,
                task_id: row.get(1)?,
                packet_json: row.get(2)?,
                packet_hash: row.get(3)?,
                mode: row.get(4)?,
                hange_called: row.get::<_, i64>(5)? == 1,
                hange_rounds: row.get(6)?,
                final_decision_json: row.get(7)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn sync_telegram_chats_into_shared(&mut self) -> CoreResult<()> {
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO elvin_chat_messages (id, source, role, body_text, project_id, linked_task_id, created_at)
             SELECT 'tg-u:' || m.id, 'telegram', 'ceo', m.redacted_summary, m.project_id, m.linked_task_id, m.created_at
             FROM telegram_messages m
             WHERE m.command_name = 'chat'
             ORDER BY m.created_at ASC, m.id ASC",
            [],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO elvin_chat_messages (id, source, role, body_text, project_id, linked_task_id, created_at)
             SELECT 'tg-a:' || o.id, 'telegram', 'elvin', o.body_text, o.project_id, m.linked_task_id, o.created_at
             FROM telegram_outbox o
             INNER JOIN telegram_messages m ON m.id = o.inbound_message_id
             WHERE m.command_name = 'chat'
             ORDER BY o.created_at ASC, o.id ASC",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_elvin_chat_message(
        &mut self,
        id: Option<&str>,
        source: &str,
        role: &str,
        body_text: &str,
        project_id: Option<&str>,
        linked_task_id: Option<&str>,
        created_at: Option<&str>,
    ) -> CoreResult<ElvinChatMessage> {
        let msg_id = id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(new_id);
        let ts = created_at
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(now);
        let project_id_clean = project_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let linked_task_clean = linked_task_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO elvin_chat_messages (id, source, role, body_text, project_id, linked_task_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                msg_id,
                source,
                role,
                body_text,
                project_id_clean,
                linked_task_clean,
                ts
            ],
        )?;
        tx.commit()?;
        Ok(ElvinChatMessage {
            id: msg_id,
            source: source.to_string(),
            role: role.to_string(),
            body_text: body_text.to_string(),
            project_id: project_id_clean,
            linked_task_id: linked_task_clean,
            created_at: ts,
        })
    }

    pub fn list_elvin_chat_messages(&self, limit: usize) -> CoreResult<Vec<ElvinChatMessage>> {
        let clamped = i64::try_from(limit.clamp(1, 200)).unwrap_or(50);
        let mut stmt = self.conn.prepare(
            "SELECT id, source, role, body_text, project_id, linked_task_id, created_at
             FROM elvin_chat_messages
             ORDER BY created_at DESC, CASE WHEN role = 'elvin' THEN 1 ELSE 0 END DESC, seq DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map([clamped], |row| {
            Ok(ElvinChatMessage {
                id: row.get(0)?,
                source: row.get(1)?,
                role: row.get(2)?,
                body_text: row.get(3)?,
                project_id: row.get(4)?,
                linked_task_id: row.get(5)?,
                created_at: row.get(6)?,
            })
        })?;
        let mut items: Vec<ElvinChatMessage> = rows.collect::<Result<Vec<_>, _>>()?;
        items.reverse();
        Ok(items)
    }

    pub fn list_task_study_messages(&self, task_id: &str) -> CoreResult<Vec<TaskStudyMessage>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, task_id, role, body_text, created_at
             FROM task_study_messages
             WHERE task_id = ?1
             ORDER BY seq ASC
             LIMIT 60",
        )?;
        let rows = stmt.query_map([task_id], |row| {
            Ok(TaskStudyMessage {
                id: row.get(0)?,
                task_id: row.get(1)?,
                role: row.get(2)?,
                body_text: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn append_task_study_message(
        &mut self,
        task_id: &str,
        role: &str,
        body_text: &str,
    ) -> CoreResult<TaskStudyMessage> {
        if role != "ceo" && role != "elvin" {
            return Err(CoreError::InvalidState(format!(
                "invalid study message role: {role}"
            )));
        }
        let body = body_text.trim();
        if body.is_empty() {
            return Err(CoreError::InvalidState(
                "study message body must not be empty".to_string(),
            ));
        }
        let id = format!("study-{}", Uuid::new_v4());
        let now = now_micros().to_string();
        self.conn.execute(
            "INSERT INTO task_study_messages (id, task_id, role, body_text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, task_id, role, body, now],
        )?;
        Ok(TaskStudyMessage {
            id,
            task_id: task_id.to_string(),
            role: role.to_string(),
            body_text: body.to_string(),
            created_at: now,
        })
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    fn get_task_by_request_hash(&self, request_hash: &str) -> CoreResult<Option<TaskRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, project_id, goal_version_id, origin, request_hash, title, description, state, policy_state, parent_task_id, task_kind, thread_id, created_at, updated_at FROM tasks WHERE request_hash = ?",
                [request_hash],
                task_from_row,
            )
            .optional()?)
    }

    pub(crate) fn immediate_transaction(&mut self) -> CoreResult<Transaction<'_>> {
        Ok(self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn append_event(
    tx: &Transaction<'_>,
    aggregate_type: &str,
    aggregate_id: &str,
    task_id: Option<&str>,
    run_id: Option<&str>,
    event_type: &str,
    actor: &str,
    payload: Value,
) -> CoreResult<String> {
    let event_id = new_id();
    let payload_json = canonical(&payload)?;
    let payload_hash = hash_text(&payload_json);
    tx.execute(
        "INSERT INTO events (event_id, aggregate_type, aggregate_id, task_id, run_id, event_type, actor, payload_json, payload_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            event_id,
            aggregate_type,
            aggregate_id,
            task_id,
            run_id,
            event_type,
            actor,
            payload_json,
            payload_hash,
            now()
        ],
    )?;
    Ok(event_id)
}

fn insert_opinion(
    tx: &Transaction<'_>,
    session_id: &str,
    actor: &str,
    input_packet_json: &str,
    packet_hash: &str,
    opinion: &CouncilOpinion,
) -> CoreResult<()> {
    tx.execute(
        "INSERT INTO council_opinions (id, session_id, actor, input_packet_json, packet_hash, opinion_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![
            new_id(),
            session_id,
            actor,
            input_packet_json,
            packet_hash,
            canonical(opinion)?,
            now()
        ],
    )?;
    Ok(())
}

fn fixture_opinion(task: &TaskRecord, disagreement: bool) -> CouncilOpinion {
    CouncilOpinion {
        verdict: if disagreement { "revise" } else { "proceed" }.to_string(),
        scope: if disagreement {
            vec![format!("fixture://alternative/{}", task.id)]
        } else {
            vec![format!("fixture://task/{}", task.id)]
        },
        target_files: vec!["v2/fixture-artifact.json".to_string()],
        plan_steps: vec![
            "create fixture artifact".to_string(),
            "run fixture test".to_string(),
        ],
        approval_triggers: vec!["main merge".to_string()],
        risks: vec![RiskItem {
            id: "fixture-risk".to_string(),
            severity: "low".to_string(),
        }],
        acceptance_checks: vec!["fixture test exits zero".to_string()],
        evidence_refs: vec![format!("task:{}", task.id)],
        falsification_condition: "fixture test exits non-zero".to_string(),
        confidence: "high".to_string(),
    }
}

fn fixture_hange_opinion(mode: FixtureMode) -> CouncilOpinion {
    CouncilOpinion {
        verdict: if mode == FixtureMode::Unresolved {
            "ask_user".to_string()
        } else {
            "proceed".to_string()
        },
        scope: vec!["fixture council dispute".to_string()],
        target_files: vec!["v2/fixture-artifact.json".to_string()],
        plan_steps: vec!["record the disputed proposals".to_string()],
        approval_triggers: vec!["main merge".to_string()],
        risks: vec![RiskItem {
            id: "fixture-risk".to_string(),
            severity: if mode == FixtureMode::Unresolved {
                "high".to_string()
            } else {
                "low".to_string()
            },
        }],
        acceptance_checks: vec!["Elvin final decision is recorded".to_string()],
        evidence_refs: vec!["fixture:council".to_string()],
        falsification_condition: "proposals cannot be reconciled".to_string(),
        confidence: if mode == FixtureMode::Unresolved {
            "low".to_string()
        } else {
            "high".to_string()
        },
    }
}

fn opinions_agree(elvin: &CouncilOpinion, levi: &CouncilOpinion) -> bool {
    elvin.verdict == levi.verdict
        && elvin.scope == levi.scope
        && elvin.target_files == levi.target_files
        && elvin.approval_triggers == levi.approval_triggers
        && elvin.acceptance_checks == levi.acceptance_checks
        && elvin.confidence != "low"
        && levi.confidence != "low"
        && elvin
            .risks
            .iter()
            .filter(|risk| risk.severity == "high")
            .eq(levi.risks.iter().filter(|risk| risk.severity == "high"))
}

fn goal_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<GoalRecord> {
    Ok(GoalRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        version: row.get(2)?,
        objective: row.get(3)?,
        scope: parse_json(row.get(4)?)?,
        prohibited_scope: parse_json(row.get(5)?)?,
        constraints: parse_json(row.get(6)?)?,
        acceptance: parse_json(row.get(7)?)?,
        change_type: row.get(8)?,
        supersedes_id: row.get(9)?,
        is_active: row.get::<_, i64>(10)? == 1,
        created_at: row.get(11)?,
    })
}

fn task_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TaskRecord> {
    Ok(TaskRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        goal_version_id: row.get(2)?,
        origin: row.get(3)?,
        request_hash: row.get(4)?,
        title: row.get(5)?,
        description: row.get(6)?,
        state: row.get(7)?,
        policy_state: row.get(8)?,
        parent_task_id: row.get(9)?,
        task_kind: row
            .get::<_, Option<String>>(10)?
            .unwrap_or_else(|| "standard".to_string()),
        thread_id: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

fn extract_explicit_thread_id(desc: &str) -> Option<String> {
    let head = desc.split("[원래 지시 내용]").next().unwrap_or(desc);
    for marker in ["[스레드 ID:", "[대화방 ID:"] {
        if let Some(pos) = head.find(marker) {
            let rest = &head[pos + marker.len()..];
            if let Some(end) = rest.find(']') {
                let candidate = rest[..end].trim();
                if candidate.len() >= 8
                    && candidate.len() <= 64
                    && candidate
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                {
                    return Some(candidate.to_string());
                }
            }
        }
    }
    None
}

fn extract_prev_task_uuid(desc: &str) -> Option<String> {
    let head = desc.split("[원래 지시 내용]").next().unwrap_or(desc);
    for marker in [
        "[이전 작업 ID:",
        "이전 작업(ID:",
        "직전 작업(ID:",
        "원본 과제(ID:",
    ] {
        if let Some(pos) = head.find(marker) {
            let rest = head[pos + marker.len()..].trim_start();
            let tok: String = rest
                .chars()
                .take_while(|c| c.is_ascii_hexdigit() || *c == '-')
                .collect();
            if tok.len() >= 20 && tok.len() <= 64 {
                return Some(tok);
            }
        }
    }
    None
}

fn extract_prev_task_prefix8(desc: &str) -> Option<String> {
    let head = desc.split("[원래 지시 내용]").next().unwrap_or(desc);
    for marker in ["이전 작업(", "직전 작업(", "원본 과제("] {
        if let Some(pos) = head.find(marker) {
            let rest = head[pos + marker.len()..].trim_start();
            let rest = rest.strip_prefix("ID:").unwrap_or(rest).trim_start();
            let tok: String = rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            if tok.len() == 8 {
                return Some(tok.to_ascii_lowercase());
            }
        }
    }
    None
}

fn extract_prev_context_title(desc: &str) -> Option<String> {
    let head = desc.split("[원래 지시 내용]").next().unwrap_or(desc);
    for marker in ["이전 대화 맥락 · 「", "이전 대화 맥락(「", "[「"] {
        if let Some(pos) = head.find(marker) {
            let rest = &head[pos + marker.len()..];
            if let Some(end) = rest.find('」') {
                let t = normalize_thread_title(&rest[..end]);
                if !t.is_empty() && t != "[대표님 답변·추가 지시]" {
                    return Some(t);
                }
            }
        }
    }
    None
}

fn normalize_thread_title(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn event_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<EventRecord> {
    Ok(EventRecord {
        event_id: row.get(0)?,
        aggregate_type: row.get(1)?,
        aggregate_id: row.get(2)?,
        task_id: row.get(3)?,
        run_id: row.get(4)?,
        event_type: row.get(5)?,
        actor: row.get(6)?,
        payload_json: row.get(7)?,
        payload_hash: row.get(8)?,
        created_at: row.get(9)?,
    })
}

pub(crate) fn parse_json<T: for<'de> Deserialize<'de>>(value: String) -> rusqlite::Result<T> {
    serde_json::from_str(&value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

pub(crate) fn canonical<T: Serialize>(value: &T) -> CoreResult<String> {
    Ok(serde_json::to_string(value)?)
}

pub(crate) fn hash_text(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    format!("{:x}", hasher.finalize())
}

pub(crate) fn validate_policy_state(value: &str) -> CoreResult<()> {
    if POLICY_STATES.contains(&value) {
        Ok(())
    } else {
        Err(CoreError::InvalidState(format!(
            "unknown policy state {value}"
        )))
    }
}

pub(crate) fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub(crate) fn now() -> String {
    let micros = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros();
    micros.to_string()
}

pub(crate) fn now_micros() -> i64 {
    let micros = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros();
    i64::try_from(micros).unwrap_or(i64::MAX)
}

fn split_project_guide_sections(raw: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut keep = Vec::new();
    let mut remember = Vec::new();
    let mut avoid = Vec::new();
    let has_headers = raw.contains("## 지켜야 할 것")
        || raw.contains("## 기억해야 할 것")
        || raw.contains("## 하지 말아야 할 것");
    let mut cur = if has_headers { "" } else { "keep" };
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == "## 지켜야 할 것" {
            cur = "keep";
            continue;
        }
        if trimmed == "## 기억해야 할 것" {
            cur = "remember";
            continue;
        }
        if trimmed == "## 하지 말아야 할 것" {
            cur = "avoid";
            continue;
        }
        let clean = trimmed.trim_start_matches(['-', '•', '*']).trim();
        if clean.is_empty() {
            continue;
        }
        match cur {
            "keep" => keep.push(clean.to_string()),
            "remember" => remember.push(clean.to_string()),
            "avoid" => avoid.push(clean.to_string()),
            _ => {}
        }
    }
    (keep, remember, avoid)
}

fn join_project_guide_sections(keep: &[String], remember: &[String], avoid: &[String]) -> String {
    let mut blocks = Vec::new();
    if !keep.is_empty() {
        blocks.push(format!("## 지켜야 할 것\n{}", keep.join("\n")));
    }
    if !remember.is_empty() {
        blocks.push(format!("## 기억해야 할 것\n{}", remember.join("\n")));
    }
    if !avoid.is_empty() {
        blocks.push(format!("## 하지 말아야 할 것\n{}", avoid.join("\n")));
    }
    blocks.join("\n\n")
}

/// One practical seat in the approved Survey Corps V2 23-seat organization roster (D-042).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OrganizationSeatSpec {
    pub seat_no: usize,
    pub employee_id: String,
    pub character_name_ko: String,
    pub role_short_ko: String,
    pub division_id: String,
    pub division_name_ko: String,
    pub role_title_ko: String,
    pub summary_ko: String,
    pub activation_status: String,
    pub paired_with: Option<String>,
    pub default_provider: String,
    pub default_model_id: String,
    pub default_reasoning_effort: String,
    pub capabilities: Vec<String>,
}

/// One tier of the 3-tier technology stack status guidelines (D-042).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TechStackTierSpec {
    pub tier: u8,
    pub code: String,
    pub label_ko: String,
    pub policy_ko: String,
    pub stacks: Vec<String>,
    pub examples: Vec<String>,
}

/// Runtime setting key storing per-project 3-tier technology stack codes (D-042).
pub const RUNTIME_KEY_PROJECT_TECH_TIERS: &str = "project_tech_tiers_json";

/// Returns whether `code` is one of the 3 valid D-042 technology stack tier codes.
pub fn is_valid_project_tech_tier(code: &str) -> bool {
    matches!(
        code,
        "standard_new" | "active_maintenance_migration" | "prohibited_legacy"
    )
}

/// Default 3-tier technology stack code for a project per the CEO's D-042 confirmation:
/// stable Python operations (`adspower-packet`, `adspower-global`) stay in Tier 2 maintenance;
/// new/standard and confirmed migration targets are Tier 1 standard.
pub fn default_project_tech_tier(project_id: &str) -> &'static str {
    match project_id {
        "adspower-packet" | "adspower-global" => "active_maintenance_migration",
        _ => "standard_new",
    }
}

/// Read-only overview of the finalized 23-seat roster and 3-tier tech stack policy.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OrganizationRosterOverview {
    pub total_seats: usize,
    pub division1_seats: usize,
    pub division2_seats: usize,
    pub division3_seats: usize,
    pub python_maintenance_restored: bool,
    pub java_seat_created: bool,
    pub design_specialist_active: bool,
    pub seats: Vec<OrganizationSeatSpec>,
    pub tech_stack_tiers: Vec<TechStackTierSpec>,
    pub project_tech_tiers: BTreeMap<String, String>,
}

/// Returns the finalized 23 practical seats across 3 divisions:
/// - Division 1 (개발·엔지니어링 본부): 11 seats (restored Python maintenance/migration seat, zero Java seats).
/// - Division 2 (디자인·콘텐츠·마케팅 본부): 6 seats (brand/UI design specialist immediately active & paired with frontend).
/// - Division 3 (기획·운영·리서치·경영지원 본부): 6 seats.
pub fn final_23_seat_roster() -> Vec<OrganizationSeatSpec> {
    #[allow(clippy::too_many_arguments)]
    fn seat(
        seat_no: usize,
        employee_id: &str,
        character_name_ko: &str,
        role_short_ko: &str,
        division_id: &str,
        division_name_ko: &str,
        role_title_ko: &str,
        summary_ko: &str,
        activation_status: &str,
        paired_with: Option<&str>,
        default_provider: &str,
        default_model_id: &str,
        default_reasoning_effort: &str,
        capabilities: &[&str],
    ) -> OrganizationSeatSpec {
        OrganizationSeatSpec {
            seat_no,
            employee_id: employee_id.to_string(),
            character_name_ko: character_name_ko.to_string(),
            role_short_ko: role_short_ko.to_string(),
            division_id: division_id.to_string(),
            division_name_ko: division_name_ko.to_string(),
            role_title_ko: role_title_ko.to_string(),
            summary_ko: summary_ko.to_string(),
            activation_status: activation_status.to_string(),
            paired_with: paired_with.map(str::to_string),
            default_provider: default_provider.to_string(),
            default_model_id: default_model_id.to_string(),
            default_reasoning_effort: default_reasoning_effort.to_string(),
            capabilities: capabilities.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    const DIV1: &str = "1본부 · 개발·엔지니어링";
    const DIV2: &str = "2본부 · 디자인·콘텐츠·마케팅";
    const DIV3: &str = "3본부 · 기획·운영·리서치·경영지원";

    vec![
        // ---- Division 1: 11 seats (Python maintenance restored, no Java seat) ----
        seat(
            1,
            "sasha",
            "사샤 브라우스",
            "Rust 코어",
            "div1",
            DIV1,
            "Rust 코어·백엔드 전담",
            "V2 코어·axum/tokio/sqlx 신규 표준 백엔드와 CLI 개발 전담",
            "active",
            None,
            "openai-codex",
            "gpt-6.2-astra",
            "high",
            &["rust", "backend", "axum", "tokio", "sqlx"],
        ),
        seat(
            2,
            "armin",
            "아르민 알레르토",
            "Rust 패킷",
            "div1",
            DIV1,
            "Rust 패킷·자동화 엔진 전담",
            "TLS/HTTP2 패킷 1:1 재현·네이버키트·고성능 자동화 엔진 전담",
            "active",
            None,
            "openai-codex",
            "gpt-6.2-astra",
            "high",
            &["rust", "packet", "http2", "tls", "automation"],
        ),
        seat(
            3,
            "jean",
            "장 키르슈타인",
            "Rust 이관",
            "div1",
            DIV1,
            "Rust 이관·리팩터링 전담",
            "셀프배포·셀프마케팅연구소 등 전환 확정 프로젝트의 표준 Rust 스택 단계 이관 전담",
            "active",
            Some("connie"),
            "gemini-cli",
            "gemini-4-neon",
            "high",
            &["rust", "migration", "refactoring"],
        ),
        seat(
            4,
            "connie",
            "코니 스프링거",
            "파이썬 유지",
            "div1",
            DIV1,
            "현행 파이썬 유지보수·스푸핑·트래픽 병행",
            "국비실·해비실 등 안정 운영 중인 기존 Python 서비스 유지보수 및 스푸핑·트래픽 자동화 병행 지원(복원 1자리)",
            "active",
            Some("jean"),
            "openai-codex",
            "gpt-6.1-sol",
            "medium",
            &["python", "maintenance", "migration-support", "spoof", "traffic"],
        ),
        seat(
            5,
            "mikasa",
            "미카사 아커만",
            "프론트엔드",
            "div1",
            DIV1,
            "프론트엔드 화면 개발 전담",
            "Vite·React·TypeScript·Tailwind 구현 및 2본부 디자인 전담(모블릿)과 2인 1조 협업",
            "active",
            Some("moblit"),
            "claude-cli",
            "claude-sonnet-5-5",
            "high",
            &["react", "vite", "typescript", "tailwind", "frontend"],
        ),
        seat(
            6,
            "bertholdt",
            "베르톨트 후버",
            "DB·PG",
            "div1",
            DIV1,
            "데이터베이스·마이그레이션 전담",
            "PostgreSQL 스키마·순번 마이그레이션 및 V2 SQLite 원장 무결성 관리",
            "active",
            None,
            "openai-codex",
            "gpt-6.2-sol",
            "high",
            &["postgresql", "sqlite", "schema", "migration"],
        ),
        seat(
            7,
            "reiner",
            "라이너 브라운",
            "브라우저·어사이드",
            "div1",
            DIV1,
            "브라우저·어사이드 자동화 전담",
            "Aside 2.0 순차 대기줄 기반 브라우저·웹 자동화 도구·셀클럽·햄브라우저 조작 전담",
            "active",
            None,
            "gemini-cli",
            "gemini-4-neon",
            "medium",
            &["aside", "browser", "playwright", "qa"],
        ),
        seat(
            8,
            "eld",
            "엘드 진",
            "QA·테스트",
            "div1",
            DIV1,
            "이기종 테스트·자동 검증 QA 전담",
            "단위·통합·회귀 테스트 보강 및 테스트 약화 방지 이기종 교차 검증 전담",
            "active",
            None,
            "claude-cli",
            "claude-sonnet-5-5",
            "high",
            &["qa", "testing", "regression", "verification"],
        ),
        seat(
            9,
            "onyankopon",
            "오냥코폰",
            "배포·운영",
            "div1",
            DIV1,
            "배포·윈도우 서버 운영·모니터링 전담",
            "Windows 서버·터널·백업·장애 복구 및 릴리스 절차 점검 전담",
            "active",
            None,
            "openai-codex",
            "gpt-6.1-sol",
            "high",
            &["ops", "windows", "backup", "monitoring"],
        ),
        seat(
            10,
            "marlo",
            "마를로 프로이덴베르크",
            "보안·감사",
            "div1",
            DIV1,
            "보안·비밀값·코드 감사 전담",
            "인증·권한·시크릿 유출 차단 및 교차 모델 보안 감사 전담(심층 취약점 보조 시 gemini-4-carbon 옵션 활용 가능)",
            "active",
            None,
            "claude-cli",
            "claude-opus-5-5",
            "xhigh",
            &["security", "audit", "auth", "secret-guard"],
        ),
        seat(
            11,
            "annie",
            "애니 레온하트",
            "데이터 수집",
            "div1",
            DIV1,
            "데이터 수집·ETL 파이프라인 전담",
            "외부 데이터 수집·정제·저장 자동화 파이프라인 구축 및 안정화 전담",
            "active",
            None,
            "gemini-cli",
            "gemini-4-neon",
            "medium",
            &["data", "etl", "scraping", "pipeline"],
        ),
        // ---- Division 2: 6 seats (Brand/UI Design specialist immediately activated) ----
        seat(
            12,
            "moblit",
            "모블릿 베르너",
            "브랜드·디자인",
            "div2",
            DIV2,
            "브랜드·화면 디자인 전담",
            "공식 홈페이지·셀프마케팅연구소 시안·디자인 토큰·레이아웃 총괄(즉시 활성화, 미카사와 2인 1조)",
            "active",
            Some("mikasa"),
            "openai-codex",
            "gpt-6.2-astra",
            "high",
            &["design", "ui-ux", "brand", "design-system", "figma"],
        ),
        seat(
            13,
            "petra",
            "페트라 랄",
            "UX 카피",
            "div2",
            DIV2,
            "UX 카피·상세페이지 기획 전담",
            "랜딩·전환 문구·비개발자 안내 문구 및 화면 마이크로카피 전담",
            "active",
            Some("moblit"),
            "claude-cli",
            "claude-sonnet-5-5",
            "medium",
            &["copywriting", "ux-writing", "landing"],
        ),
        seat(
            14,
            "ymir",
            "유미르",
            "영상·쇼츠",
            "div2",
            DIV2,
            "영상·쇼츠·멀티모달 콘텐츠 분석 전담",
            "유튜브·릴스·틱톡 훅 분석 및 멀티모달 콘텐츠 스크립트 제작 전담",
            "active",
            None,
            "gemini-cli",
            "gemini-4-neon",
            "high",
            &["video", "shorts", "content", "analysis"],
        ),
        seat(
            15,
            "hitch",
            "히치 도리스",
            "SNS·바이럴",
            "div2",
            DIV2,
            "SNS·커뮤니티·바이럴 운영 전담",
            "스레드·X·카페·커뮤니티 여론 분석 및 배포 콘텐츠 운영 전담",
            "active",
            None,
            "claude-cli",
            "claude-sonnet-5-5",
            "medium",
            &["sns", "community", "viral", "social"],
        ),
        seat(
            16,
            "eren",
            "에렌 예거",
            "광고·SEO",
            "div2",
            DIV2,
            "퍼포먼스·광고·SEO·전환 전담",
            "검색 노출(SEO)·광고 소재 테스트·유입 전환 지표 최적화 전담",
            "active",
            None,
            "claude-cli",
            "claude-sonnet-5-5",
            "high",
            &["marketing", "seo", "ads", "conversion"],
        ),
        seat(
            17,
            "falco",
            "팔코 그라이스",
            "CRM·리텐션",
            "div2",
            DIV2,
            "CRM·리텐션·고객 여정 전담",
            "온보딩·재방문·이탈 방지 메시지 및 퍼널 개선 전담",
            "standby",
            None,
            "claude-cli",
            "claude-sonnet-5-5",
            "medium",
            &["crm", "retention", "funnel"],
        ),
        // ---- Division 3: 6 seats ----
        seat(
            18,
            "zeke",
            "지크 예거",
            "서비스 기획",
            "div3",
            DIV3,
            "서비스 기획·명세·요구사항 정리 전담",
            "기능 명세·우선순위·완료 기준(체크리스트) 및 기획 심문 전담",
            "active",
            None,
            "claude-cli",
            "claude-opus-5-5",
            "high",
            &["planning", "pm", "spec", "checklist"],
        ),
        seat(
            19,
            "pieck",
            "피크 핑거",
            "시장 리서치",
            "div3",
            DIV3,
            "시장·경쟁사·트렌드 리서치 전담",
            "경쟁 서비스·시장 동향·커뮤니티 평판 및 최신 도구 검증 전담",
            "active",
            None,
            "gemini-cli",
            "gemini-4-neon",
            "high",
            &["research", "market", "competitor", "trends"],
        ),
        seat(
            20,
            "pixis",
            "도트 픽시스",
            "운영·루틴",
            "div3",
            DIV3,
            "사업 운영·정기 루틴·프로세스 전담",
            "정기 루틴·일일 브리핑·업무 흐름 표준화 및 운영 점검 전담",
            "active",
            None,
            "gemini-cli",
            "gemini-4-neon",
            "medium",
            &["operations", "routines", "workflow"],
        ),
        seat(
            21,
            "miche",
            "미케 자카리아스",
            "정산·세무",
            "div3",
            DIV3,
            "정산·세무·홈택스 정형 업무 전담",
            "홈택스 세금계산서 발행·매입 조회·매출/비용 집계·정산 검산 전담",
            "active",
            Some("reiner"),
            "gemini-cli",
            "gemini-4-neon",
            "medium",
            &["finance", "tax", "hometax", "settlement"],
        ),
        seat(
            22,
            "historia",
            "히스토리아 레이스",
            "고객·VOC",
            "div3",
            DIV3,
            "개인정보 마스킹 단순 문의 분류·VOC 전담",
            "개인정보 마스킹된 단순 고객 문의 분류·반복 불만 집계 및 개선 과제 연결 전담",
            "standby",
            None,
            "gemini-cli",
            "gemini-4-hydrogen",
            "medium",
            &["cs", "voc", "support"],
        ),
        seat(
            23,
            "oluo",
            "오르오 보자드",
            "지식·문서",
            "div3",
            DIV3,
            "사내 지식·기억·문서 정본 전담",
            "프로젝트 지침·결정록(DECISIONS)·반복 실수 예방 규칙 정리 전담",
            "active",
            None,
            "gemini-cli",
            "gemini-4-neon",
            "medium",
            &["knowledge", "docs", "memory", "governance"],
        ),
    ]
}

/// Returns the short Korean role label for any active roster or special-specialist employee ID.
pub fn employee_role_short_ko(employee_id: &str) -> Option<String> {
    let target = employee_id.trim().to_ascii_lowercase();
    if target.is_empty() {
        return None;
    }
    if let Some(seat) = final_23_seat_roster()
        .into_iter()
        .find(|s| s.employee_id.eq_ignore_ascii_case(&target))
    {
        return Some(seat.role_short_ko);
    }
    match target.as_str() {
        "porco" => Some("계정·스푸핑".to_string()),
        _ => None,
    }
}

/// Returns the canonical 5 reserve/special-specialist seats (Plan 1):
/// `porco` (account creation / spoofing / traffic via OMP DeepSeek),
/// `kenny` (emergency engineering), `yelena` (emergency UI/planning/copy),
/// `floch` and `nile` (emergency research/ops/Aside).
#[allow(dead_code)]
pub fn reserve_5_seat_roster() -> Vec<EmployeeInput> {
    vec![
        EmployeeInput {
            employee_id: "porco".to_string(),
            display_name: "포르코 갈리아르드".to_string(),
            default_provider: "inferhub".to_string(),
            default_model_id: "deepseek-v4.1-flash-1017".to_string(),
            default_reasoning_effort: "max".to_string(),
            capabilities: vec![
                "account-creation".to_string(),
                "spoof".to_string(),
                "traffic".to_string(),
                "special-bypass".to_string(),
            ],
            availability: "available".to_string(),
        },
        EmployeeInput {
            employee_id: "kenny".to_string(),
            display_name: "케니 아커만".to_string(),
            default_provider: "openai-codex".to_string(),
            default_model_id: "gpt-6.2-sol".to_string(),
            default_reasoning_effort: "high".to_string(),
            capabilities: vec!["reserve".to_string(), "emergency-dev".to_string()],
            availability: "available".to_string(),
        },
        EmployeeInput {
            employee_id: "yelena".to_string(),
            display_name: "옐레나".to_string(),
            default_provider: "claude-cli".to_string(),
            default_model_id: "claude-sonnet-5-5".to_string(),
            default_reasoning_effort: "high".to_string(),
            capabilities: vec![
                "reserve".to_string(),
                "ui".to_string(),
                "planning".to_string(),
                "copywriting".to_string(),
            ],
            availability: "available".to_string(),
        },
        EmployeeInput {
            employee_id: "floch".to_string(),
            display_name: "플록 포르스터".to_string(),
            default_provider: "gemini-cli".to_string(),
            default_model_id: "gemini-4-neon".to_string(),
            default_reasoning_effort: "medium".to_string(),
            capabilities: vec![
                "reserve".to_string(),
                "research".to_string(),
                "operations".to_string(),
                "aside".to_string(),
            ],
            availability: "available".to_string(),
        },
        EmployeeInput {
            employee_id: "nile".to_string(),
            display_name: "나일 도크".to_string(),
            default_provider: "gemini-cli".to_string(),
            default_model_id: "gemini-4-neon".to_string(),
            default_reasoning_effort: "medium".to_string(),
            capabilities: vec![
                "reserve".to_string(),
                "research".to_string(),
                "operations".to_string(),
                "aside".to_string(),
            ],
            availability: "available".to_string(),
        },
    ]
}

/// Returns the finalized 3-tier technology stack status guidelines (D-042).
pub fn tech_stack_three_tier_guidelines() -> Vec<TechStackTierSpec> {
    vec![
        TechStackTierSpec {
            tier: 1,
            code: "standard_new".to_string(),
            label_ko: "1단계 · 신규·표준 스택".to_string(),
            policy_ko: "새 프로젝트와 독립된 신규 서비스·전환 확정 프로젝트(예: 셀프마케팅연구소)는 표준 스택으로 구축한다.".to_string(),
            stacks: vec![
                "Rust (axum, tokio, sqlx)".to_string(),
                "PostgreSQL (순번 마이그레이션 파일)".to_string(),
                "Vite + React + TypeScript + Tailwind".to_string(),
            ],
            examples: vec![
                "신규 백엔드·워커·CLI".to_string(),
                "셀프마케팅연구소 Rust 전환".to_string(),
                "공식 홈페이지·대시보드 리뉴얼".to_string(),
            ],
        },
        TechStackTierSpec {
            tier: 2,
            code: "active_maintenance_migration".to_string(),
            label_ko: "2단계 · 현행 유지·점진 이관".to_string(),
            policy_ko: "이미 안정적으로 운영 중인 기존 Python 프로젝트는 억지로 재작성하지 않고 1본부 파이썬 유지보수·이관 지원 전담이 유지하며, 대표 확정 시점에만 점진 이관한다.".to_string(),
            stacks: vec![
                "기존 운영 Python 서비스 유지보수".to_string(),
                "기존 저장소 언어·프레임워크·DB 존중".to_string(),
            ],
            examples: vec![
                "국비실 (현행 Python 안정 유지)".to_string(),
                "해비실 (현행 운영 유지 · 필요 시 점진 이관)".to_string(),
            ],
        },
        TechStackTierSpec {
            tier: 3,
            code: "prohibited_legacy".to_string(),
            label_ko: "3단계 · 신규 금지·레거시".to_string(),
            policy_ko: "신규 서비스 도입을 금지하며 별도 전담 자리(예: Java)도 신설하지 않는다. 기존 레거시에서 발견 시 신규 확장을 막고 표준 스택으로 유도한다.".to_string(),
            stacks: vec![
                "Java (전담 미신설) · C#".to_string(),
                "신규 Node 웹서버 · 신규 Python 웹서버".to_string(),
                "MySQL/MariaDB · 서버용 SQLite".to_string(),
                "openssl-sys · diesel · sea-orm".to_string(),
            ],
            examples: vec![
                "신규 백엔드에 Java/Spring/Express/FastAPI 채택 금지".to_string(),
                "서버 DB로 MySQL/SQLite 신규 도입 금지".to_string(),
            ],
        },
    ]
}

/// Builds the full read-only summary of the approved 23-seat roster and 3-tier tech stack policy.
pub fn organization_roster_overview() -> OrganizationRosterOverview {
    let seats = final_23_seat_roster();
    let division1_seats = seats.iter().filter(|s| s.division_id == "div1").count();
    let division2_seats = seats.iter().filter(|s| s.division_id == "div2").count();
    let division3_seats = seats.iter().filter(|s| s.division_id == "div3").count();
    let python_maintenance_restored = seats
        .iter()
        .any(|s| s.division_id == "div1" && s.capabilities.iter().any(|c| c == "python"));
    let java_seat_created = seats
        .iter()
        .any(|s| s.employee_id.contains("java") || s.role_title_ko.contains("자바"));
    let design_specialist_active = seats.iter().any(|s| {
        s.division_id == "div2"
            && s.capabilities.iter().any(|c| c == "design")
            && s.activation_status == "active"
    });
    OrganizationRosterOverview {
        total_seats: seats.len(),
        division1_seats,
        division2_seats,
        division3_seats,
        python_maintenance_restored,
        java_seat_created,
        design_specialist_active,
        seats,
        tech_stack_tiers: tech_stack_three_tier_guidelines(),
        project_tech_tiers: BTreeMap::new(),
    }
}

/// Builds the finalized 23-seat roster overview enriched with each live project's 3-tier tech tag.
pub fn organization_roster_overview_for_ledger(
    ledger: &Ledger,
) -> CoreResult<OrganizationRosterOverview> {
    let mut overview = organization_roster_overview();
    overview.project_tech_tiers = ledger.get_project_tech_tiers()?;
    Ok(overview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use tempfile::tempdir;

    #[test]
    fn a_ledger_file_from_before_the_common_guide_gains_its_table_on_open() {
        let directory = tempdir().expect("temp directory");
        let path = directory.path().join("core.sqlite3");
        drop(Ledger::open(&path).expect("ledger"));
        // What an older binary left behind: every table but this one.
        let conn = rusqlite::Connection::open(&path).expect("raw connection");
        conn.execute("DROP TABLE worker_common_guide", [])
            .expect("drop");
        drop(conn);

        let mut ledger = Ledger::open(&path).expect("reopen");
        assert!(ledger.get_worker_common_guide().expect("get").is_none());
        let saved = ledger
            .set_worker_common_guide("- rule", "test")
            .expect("set");
        assert_eq!(saved.guide_text, "- rule");
    }

    fn test_ledger() -> (tempfile::TempDir, Ledger) {
        let directory = tempdir().expect("temp directory");
        let path = directory.path().join("core.sqlite3");
        let ledger = Ledger::open(path).expect("ledger");
        (directory, ledger)
    }

    fn project(ledger: &mut Ledger) -> ProjectRecord {
        ledger
            .init_project(ProjectInput {
                project_id: Some("test-project".to_string()),
                name: "Test Project".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/test".to_string(),
                summary: "fixture project".to_string(),
                objective: "complete fixture work".to_string(),
                scope: vec!["v2".to_string()],
                prohibited_scope: vec!["main merge".to_string()],
                constraints: vec!["SQLite only".to_string()],
                acceptance: vec!["tests pass".to_string()],
            })
            .expect("project")
    }

    fn employee(ledger: &mut Ledger) {
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "unassigned-dev".to_string(),
                display_name: "Unassigned Developer".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-model".to_string(),
                default_reasoning_effort: "standard".to_string(),
                capabilities: vec!["development".to_string()],
                availability: "available".to_string(),
            })
            .expect("employee");
    }

    fn task(ledger: &mut Ledger) -> TaskRecord {
        let project = project(ledger);
        ledger
            .create_task(TaskInput {
                project_id: project.id,
                goal_version_id: None,
                origin: "test".to_string(),
                request_hash: Some("request-1".to_string()),
                title: "Fixture task".to_string(),
                description: "Run deterministic checks".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task")
    }

    fn intervention(project_id: &str, kind: &str, key: &str) -> InterventionInput {
        InterventionInput {
            project_id: project_id.to_string(),
            task_id: None,
            run_id: None,
            kind: kind.to_string(),
            issue_key: key.to_string(),
            reason: format!("{kind} {key}"),
            actor: "test".to_string(),
        }
    }

    #[test]
    fn interventions_are_validated_counted_per_issue_and_append_only() {
        let (_directory, mut ledger) = test_ledger();
        let project = project(&mut ledger);

        assert!(ledger
            .record_intervention(intervention(&project.id, "complaint", "a.b"))
            .is_err());
        assert!(ledger
            .record_intervention(intervention(&project.id, "defect", "Bad Key!"))
            .is_err());
        let mut no_reason = intervention(&project.id, "defect", "a.b");
        no_reason.reason = "  ".to_string();
        assert!(ledger.record_intervention(no_reason).is_err());
        assert!(ledger
            .record_intervention(intervention("missing-project", "defect", "a.b"))
            .is_err());

        ledger
            .record_intervention(intervention(
                &project.id,
                "defect",
                "Worker.Shell_Command_Refused",
            ))
            .expect("first");
        ledger
            .record_intervention(intervention(
                &project.id,
                "rejection",
                "worker.shell_command_refused",
            ))
            .expect("second");
        ledger
            .record_intervention(intervention(
                &project.id,
                "human_intervention",
                "council.truncated_spec",
            ))
            .expect("third");

        let summary = ledger.summarize_interventions(None).expect("summary");
        assert_eq!(summary.total, 3);
        let repeated = &summary.issues[0];
        assert_eq!(repeated.issue_key, "worker.shell_command_refused");
        assert_eq!(repeated.count, 2);
        assert!(repeated.machine_check_candidate);
        assert_eq!(repeated.kinds, vec!["defect", "rejection"]);
        let once = &summary.issues[1];
        assert_eq!(once.count, 1);
        assert!(!once.machine_check_candidate);
        assert!(ledger
            .summarize_interventions(Some("other-project"))
            .expect("filtered")
            .issues
            .is_empty());

        assert!(ledger
            .conn
            .execute("UPDATE interventions SET reason = 'edited'", [])
            .is_err());
        assert!(ledger
            .conn
            .execute("DELETE FROM interventions", [])
            .is_err());
    }

    #[test]
    fn project_and_goal_v1_are_created() {
        let (_directory, mut ledger) = test_ledger();
        let project = project(&mut ledger);
        let goal = ledger.get_active_goal(&project.id).expect("goal");
        assert_eq!(goal.version, 1);
        assert!(goal.is_active);
    }

    #[test]
    fn sqlite_pragmas_are_configured() {
        let (_directory, ledger) = test_ledger();
        let foreign_keys: i64 = ledger
            .conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .expect("foreign keys pragma");
        let journal_mode: String = ledger
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .expect("journal mode pragma");
        let busy_timeout: i64 = ledger
            .conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .expect("busy timeout pragma");
        assert_eq!(foreign_keys, 1);
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
        assert_eq!(busy_timeout, 5_000);
    }

    #[test]
    fn goal_version_is_immutable_and_ambiguous_is_not_active() {
        let (_directory, mut ledger) = test_ledger();
        let project = project(&mut ledger);
        let v1 = ledger.get_active_goal(&project.id).expect("v1");
        let v2 = ledger
            .revise_goal(GoalRevisionInput {
                project_id: project.id.clone(),
                change_type: GoalChangeKind::Ambiguous,
                objective: Some("unclear change".to_string()),
                scope: None,
                prohibited_scope: None,
                constraints: None,
                acceptance: None,
            })
            .expect("v2");
        assert_eq!(v1.version, 1);
        assert_eq!(v2.version, 2);
        assert!(!v2.is_active);
        assert_eq!(
            ledger.get_active_goal(&project.id).expect("active").id,
            v1.id
        );
    }

    #[test]
    fn goal_compatible_keeps_active_pointer() {
        let (_directory, mut ledger) = test_ledger();
        let project = project(&mut ledger);
        let v1 = ledger.get_active_goal(&project.id).expect("v1");
        let compatible = ledger
            .revise_goal(GoalRevisionInput {
                project_id: project.id.clone(),
                change_type: GoalChangeKind::Compatible,
                objective: Some("compatible detail".to_string()),
                scope: None,
                prohibited_scope: None,
                constraints: None,
                acceptance: None,
            })
            .expect("compatible goal");
        assert_eq!(compatible.change_type, "COMPATIBLE");
        assert!(!compatible.is_active);
        assert_eq!(
            ledger.get_active_goal(&project.id).expect("active").id,
            v1.id
        );
    }

    #[test]
    fn task_and_run_states_are_separate() {
        let (_directory, mut ledger) = test_ledger();
        employee(&mut ledger);
        let task = task(&mut ledger);
        let session = ledger
            .run_council(&task.id, FixtureMode::Agree)
            .expect("council");
        assert!(ledger
            .get_council_session(&session.id)
            .expect("session")
            .is_some());
        let run = ledger
            .create_run(RunInput {
                task_id: task.id.clone(),
                employee_id: "unassigned-dev".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        assert_eq!(
            ledger.get_task(&task.id).expect("task").unwrap().state,
            "active"
        );
        assert_eq!(run.state, "queued");
    }

    #[test]
    fn approval_policy_has_four_states() {
        assert_eq!(POLICY_STATES.len(), 4);
        for policy_state in POLICY_STATES {
            assert!(validate_policy_state(policy_state).is_ok());
        }
        assert!(validate_policy_state("unknown").is_err());
    }

    #[test]
    fn council_agree_skips_hange() {
        let (_directory, mut ledger) = test_ledger();
        let task = task(&mut ledger);
        let session = ledger
            .run_council(&task.id, FixtureMode::Agree)
            .expect("council");
        assert!(!session.hange_called);
        assert_eq!(session.hange_rounds, 0);
        assert_eq!(
            ledger.get_task(&task.id).expect("task").unwrap().state,
            "ready"
        );
        assert_eq!(
            ledger
                .list_council_opinions(&session.id)
                .expect("opinions")
                .len(),
            2
        );
    }

    #[test]
    fn council_disagree_calls_hange_once_and_keeps_packet_hash() {
        let (_directory, mut ledger) = test_ledger();
        let task = task(&mut ledger);
        let session = ledger
            .run_council(&task.id, FixtureMode::Disagree)
            .expect("council");
        let opinions = ledger.list_council_opinions(&session.id).expect("opinions");
        assert!(session.hange_called);
        assert_eq!(session.hange_rounds, 1);
        assert_eq!(opinions.len(), 3);
        let elvin = opinions
            .iter()
            .find(|opinion| opinion.actor == "elvin")
            .unwrap();
        let levi = opinions
            .iter()
            .find(|opinion| opinion.actor == "levi")
            .unwrap();
        let hange = opinions
            .iter()
            .find(|opinion| opinion.actor == "hange")
            .unwrap();
        assert_eq!(elvin.packet_hash, levi.packet_hash);
        assert!(!levi.input_packet_json.contains("proposal_a"));
        assert!(hange.input_packet_json.contains("proposal_a"));
        assert_eq!(
            ledger.get_task(&task.id).expect("task").unwrap().state,
            "ready"
        );
    }

    #[test]
    fn unresolved_council_requires_user() {
        let (_directory, mut ledger) = test_ledger();
        let task = task(&mut ledger);
        let session = ledger
            .run_council(&task.id, FixtureMode::Unresolved)
            .expect("council");
        assert!(session.hange_called);
        let task = ledger.get_task(&task.id).expect("task").unwrap();
        assert_eq!(task.state, "blocked");
        assert_eq!(task.policy_state, "ask_user");
    }

    #[test]
    fn goal_superseding_replans_unstarted_task() {
        let (_directory, mut ledger) = test_ledger();
        let task = task(&mut ledger);
        let old_goal = task.goal_version_id.clone();
        let v2 = ledger
            .revise_goal(GoalRevisionInput {
                project_id: task.project_id.clone(),
                change_type: GoalChangeKind::Superseding,
                objective: Some("new objective".to_string()),
                scope: None,
                prohibited_scope: None,
                constraints: None,
                acceptance: None,
            })
            .expect("v2");
        assert!(v2.is_active);
        assert_ne!(old_goal, v2.id);
        assert_eq!(
            ledger
                .get_task(&task.id)
                .expect("task")
                .unwrap()
                .goal_version_id,
            v2.id
        );
    }

    #[test]
    fn run_model_snapshot_is_immutable_and_parent_can_link() {
        let (_directory, mut ledger) = test_ledger();
        employee(&mut ledger);
        let task = task(&mut ledger);
        ledger
            .run_council(&task.id, FixtureMode::Agree)
            .expect("council");
        let first = ledger
            .create_run(RunInput {
                task_id: task.id.clone(),
                employee_id: "unassigned-dev".to_string(),
                parent_run_id: None,
                provider_override: Some("fixture".to_string()),
                model_override: Some("model-v1".to_string()),
                reasoning_override: Some("low".to_string()),
            })
            .expect("run");
        let second = ledger
            .create_run(RunInput {
                task_id: task.id,
                employee_id: "unassigned-dev".to_string(),
                parent_run_id: Some(first.id.clone()),
                provider_override: Some("fixture".to_string()),
                model_override: Some("model-v2".to_string()),
                reasoning_override: Some("high".to_string()),
            })
            .expect("run");
        assert_eq!(
            ledger
                .get_run(&first.id)
                .expect("run")
                .unwrap()
                .resolved_model_id,
            "model-v1"
        );
        assert_eq!(second.parent_run_id, Some(first.id));
        assert_eq!(second.resolved_model_id, "model-v2");
    }

    #[test]
    fn artifact_review_hash_and_merge_gate() {
        let (_directory, mut ledger) = test_ledger();
        employee(&mut ledger);
        let task = task(&mut ledger);
        ledger
            .run_council(&task.id, FixtureMode::Agree)
            .expect("council");
        let run = ledger
            .create_run(RunInput {
                task_id: task.id,
                employee_id: "unassigned-dev".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        let artifact = ledger
            .create_artifact(ArtifactInput {
                run_id: run.id.clone(),
                fixture_payload: json!({ "changed": ["v2/fixture-artifact.json"] }),
                test_command: "fixture-test".to_string(),
                test_exit_code: 0,
                test_output: "ok".to_string(),
            })
            .expect("artifact");
        let review = ledger
            .create_review(ReviewInput {
                run_id: run.id.clone(),
                artifact_id: artifact.id.clone(),
                verdict: "pass".to_string(),
                reviewer: "fixture-reviewer".to_string(),
                checked_artifact_hash: Some(artifact.diff_hash.clone()),
            })
            .expect("review");
        assert_eq!(review.checked_artifact_hash, artifact.diff_hash);
        assert_eq!(
            ledger.get_run(&run.id).expect("run").unwrap().state,
            "ready_for_human_merge"
        );
        assert!(matches!(
            ledger.block_main_merge(&run.id),
            Err(CoreError::PolicyBlocked(_))
        ));
    }

    #[test]
    fn events_are_append_only() {
        let (_directory, mut ledger) = test_ledger();
        let project = project(&mut ledger);
        let before = ledger.list_events(None, 100).expect("events").len();
        let result = ledger.conn.execute(
            "UPDATE events SET actor = ? WHERE aggregate_id = ?",
            params!["changed", project.id],
        );
        assert!(result.is_err());
        let after = ledger.list_events(None, 100).expect("events").len();
        assert_eq!(before, after);
    }

    #[test]
    fn duplicate_request_hash_is_idempotent() {
        let (_directory, mut ledger) = test_ledger();
        let project = project(&mut ledger);
        let input = || TaskInput {
            project_id: project.id.clone(),
            goal_version_id: None,
            origin: "telegram-fixture".to_string(),
            request_hash: Some("same-request".to_string()),
            title: "same".to_string(),
            description: "same".to_string(),
            policy_state: "auto_allowed".to_string(),
        };
        let first = ledger.create_task(input()).expect("task");
        let second = ledger.create_task(input()).expect("task");
        assert_eq!(first.id, second.id);
        let task_events = ledger
            .list_events(Some(&first.id), 100)
            .expect("events")
            .iter()
            .filter(|event| event.event_type == "task_created")
            .count();
        assert_eq!(task_events, 1);
    }

    #[test]
    fn archive_and_restore_project_hides_clears_assignments_and_blocks_active_runs() {
        let (_directory, mut ledger) = test_ledger();
        let proj = project(&mut ledger);
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "jean".to_string(),
                display_name: "장 키르슈타인".to_string(),
                default_provider: "openai-codex".to_string(),
                default_model_id: "gpt-6.2-sol".to_string(),
                default_reasoning_effort: "high".to_string(),
                capabilities: vec!["rust".to_string()],
                availability: "available".to_string(),
            })
            .expect("jean");
        ledger
            .create_project_assignment(crate::isolation::ProjectAssignmentInput {
                project_id: proj.id.clone(),
                task_id: None,
                employee_id: "jean".to_string(),
                reviewer: "elvin".to_string(),
                scope: vec!["**".to_string()],
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("assign");

        // Running/queued task blocks archiving
        let task = ledger
            .create_task(TaskInput {
                project_id: proj.id.clone(),
                goal_version_id: None,
                origin: "test".to_string(),
                request_hash: None,
                title: "active task".to_string(),
                description: "active".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        let run = ledger
            .create_run(RunInput {
                task_id: task.id.clone(),
                employee_id: "jean".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        assert!(matches!(
            ledger.archive_project(&proj.id, "ceo"),
            Err(CoreError::InvalidState(_))
        ));

        // Finish run so archive can proceed
        ledger
            .conn
            .execute(
                "UPDATE runs SET state = 'completed' WHERE id = ?",
                [&run.id],
            )
            .expect("complete run");
        let archived = ledger.archive_project(&proj.id, "ceo").expect("archive");
        assert!(archived.archived_at.is_some());
        assert!(ledger.list_projects().unwrap().is_empty());
        assert_eq!(ledger.list_archived_projects().unwrap().len(), 1);
        assert!(ledger
            .get_active_assignment(&proj.id, None)
            .unwrap()
            .is_none());

        // Restore brings it back
        let restored = ledger.restore_project(&proj.id, "ceo").expect("restore");
        assert!(restored.archived_at.is_none());
        assert_eq!(ledger.list_projects().unwrap().len(), 1);
        assert!(ledger.list_archived_projects().unwrap().is_empty());
    }

    #[test]
    fn fail_or_block_run_syncs_task_state_and_allows_repeating_same_text() {
        let (_directory, mut ledger) = test_ledger();
        let proj = project(&mut ledger);
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "unassigned-dev".to_string(),
                display_name: "미배정 개발 직원".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-model".to_string(),
                default_reasoning_effort: "standard".to_string(),
                capabilities: vec!["rust".to_string()],
                availability: "available".to_string(),
            })
            .expect("seed employee");
        let first = ledger
            .create_task(TaskInput {
                project_id: proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "repeat me".to_string(),
                description: "same text".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("first task");
        ledger
            .run_council(&first.id, FixtureMode::Agree)
            .expect("council");
        let run = ledger
            .create_run(RunInput {
                task_id: first.id.clone(),
                employee_id: "unassigned-dev".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        ledger
            .fail_or_block_run(&run.id, "blocked", "timeout after 900s")
            .expect("block");
        let updated_first = ledger.get_task(&first.id).expect("get").expect("exists");
        assert_eq!(updated_first.state, "blocked");

        // Sending the exact same text again creates a fresh task instead of reusing the failed one.
        let second = ledger
            .create_task(TaskInput {
                project_id: proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "repeat me".to_string(),
                description: "same text".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("second task");
        assert_ne!(first.id, second.id);
        assert_eq!(second.state, "received");
    }

    #[test]
    fn append_project_memory_item_updates_guide_sections_and_goal_constraints() {
        let (_directory, mut ledger) = test_ledger();
        let proj = project(&mut ledger);

        let g1 = ledger
            .append_project_memory_item(
                &proj.id,
                "remember",
                "운영 서버는 매일 새벽 3시에 재시작된다",
                "elvin",
            )
            .expect("append remember");
        assert!(g1.guide_text.contains("## 기억해야 할 것"));
        assert!(g1
            .guide_text
            .contains("운영 서버는 매일 새벽 3시에 재시작된다"));

        let g2 = ledger
            .append_project_memory_item(
                &proj.id,
                "avoid",
                "기존 로그인 API는 건드리지 않는다",
                "elvin",
            )
            .expect("append avoid");
        assert!(g2.guide_text.contains("## 하지 말아야 할 것"));
        assert!(g2.guide_text.contains("기존 로그인 API는 건드리지 않는다"));

        // Duplicate item should not be added twice.
        let g3 = ledger
            .append_project_memory_item(
                &proj.id,
                "avoid",
                "기존 로그인 API는 건드리지 않는다",
                "elvin",
            )
            .expect("dedup avoid");
        assert_eq!(g2.guide_text, g3.guide_text);

        let goal = ledger.get_active_goal(&proj.id).expect("goal");
        assert!(goal
            .constraints
            .iter()
            .any(|c| c.contains("운영 서버는 매일 새벽 3시에 재시작된다")));
        assert!(goal
            .prohibited_scope
            .iter()
            .any(|p| p.contains("기존 로그인 API는 건드리지 않는다")));
    }

    #[test]
    fn wildcard_allowed_path_permits_normal_files_and_blocks_secrets() {
        assert_eq!(normalize_allowed_path("*").unwrap(), "*");
        assert_eq!(normalize_allowed_path(".").unwrap(), "*");
        assert_eq!(normalize_allowed_path("./").unwrap(), "*");

        let all = vec!["*".to_string()];
        assert!(path_is_allowed("src/app/page.tsx", &all));
        assert!(path_is_allowed("prisma/schema.prisma", &all));
        assert!(path_is_allowed("scripts/verify-multitenant.mjs", &all));
        assert!(path_is_allowed(".env.example", &all));
        assert!(path_is_allowed("config/.env.template", &all));

        assert!(!path_is_allowed(".env", &all));
        assert!(!path_is_allowed(".env.local", &all));
        assert!(!path_is_allowed("deploy/.env.production", &all));
        assert!(!path_is_allowed("certs/server.key", &all));
        assert!(!path_is_allowed("tls/private.pem", &all));
        assert!(!path_is_allowed("secrets/credentials.json", &all));
        assert!(!path_is_allowed(".git/config", &all));
        assert!(!path_is_allowed("../outside.txt", &all));
    }

    #[test]
    fn employee_archive_hides_from_roster_restores_cleanly_and_protects_elvin() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        ledger.ensure_council_leads_seeded().expect("seed leads");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "connie".to_string(),
                display_name: "코니".to_string(),
                default_provider: "gemini-cli".to_string(),
                default_model_id: "gemini-4-neon".to_string(),
                default_reasoning_effort: "high".to_string(),
                capabilities: vec!["ops".to_string()],
                availability: "available".to_string(),
            })
            .expect("seed connie");

        // Elvin cannot be archived.
        assert!(ledger.archive_employee("elvin", "ceo").is_err());

        // Archive connie -> hidden from list_employees, visible in list_archived_employees, still readable via get_employee.
        ledger.archive_employee("connie", "ceo").expect("archive");
        assert!(!ledger
            .list_employees()
            .expect("list")
            .iter()
            .any(|e| e.id == "connie"));
        assert!(ledger
            .list_archived_employees()
            .expect("archived")
            .iter()
            .any(|e| e.id == "connie"));
        assert!(ledger.get_employee("connie").expect("get").is_some());

        // Restore connie -> back in list_employees.
        ledger.restore_employee("connie", "ceo").expect("restore");
        assert!(ledger
            .list_employees()
            .expect("list")
            .iter()
            .any(|e| e.id == "connie"));
        assert!(ledger
            .list_archived_employees()
            .expect("archived")
            .is_empty());
    }

    #[test]
    fn task_study_messages_persist_in_order_per_task() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        assert!(ledger
            .list_task_study_messages("task-1")
            .expect("empty")
            .is_empty());
        ledger
            .append_task_study_message("task-1", "elvin", "1. 쉬운 비유\n2. 흐름")
            .expect("elvin");
        ledger
            .append_task_study_message("task-1", "ceo", "왜 WAL 잠금이 필요해?")
            .expect("ceo");
        ledger
            .append_task_study_message("task-2", "elvin", "다른 작업")
            .expect("other");
        let t1 = ledger.list_task_study_messages("task-1").expect("list");
        assert_eq!(t1.len(), 2);
        assert_eq!(t1[0].role, "elvin");
        assert_eq!(t1[1].role, "ceo");
        assert!(t1[1].body_text.contains("WAL"));
    }

    #[test]
    fn final_23_seat_roster_and_three_tier_tech_stack_match_ceo_spec() {
        let overview = organization_roster_overview();
        assert_eq!(overview.total_seats, 23);
        assert_eq!(overview.division1_seats, 11);
        assert_eq!(overview.division2_seats, 6);
        assert_eq!(overview.division3_seats, 6);
        assert!(overview.python_maintenance_restored);
        assert!(!overview.java_seat_created);
        assert!(overview.design_specialist_active);
        assert_eq!(overview.seats.len(), 23);

        // Division 1 includes restored Python maintenance/migration seat (connie) and zero Java seats.
        let py_seat = overview
            .seats
            .iter()
            .find(|s| s.employee_id == "connie")
            .expect("python maintenance seat restored");
        assert_eq!(py_seat.division_id, "div1");
        assert_eq!(py_seat.activation_status, "active");
        assert!(!overview
            .seats
            .iter()
            .any(|s| s.employee_id.contains("java") || s.role_title_ko.contains("자바")));

        // Division 2 design specialist (moblit) is immediately active and paired with frontend (mikasa).
        let design_seat = overview
            .seats
            .iter()
            .find(|s| s.employee_id == "moblit")
            .expect("division 2 design seat");
        assert_eq!(design_seat.division_id, "div2");
        assert_eq!(design_seat.activation_status, "active");
        assert_eq!(design_seat.paired_with.as_deref(), Some("mikasa"));

        // 3-tier tech stack guidelines cover standard, active maintenance/migration, and legacy/prohibited.
        assert_eq!(overview.tech_stack_tiers.len(), 3);
        assert_eq!(overview.tech_stack_tiers[0].tier, 1);
        assert_eq!(overview.tech_stack_tiers[0].code, "standard_new");
        assert_eq!(overview.tech_stack_tiers[1].tier, 2);
        assert_eq!(
            overview.tech_stack_tiers[1].code,
            "active_maintenance_migration"
        );
        assert_eq!(overview.tech_stack_tiers[2].tier, 3);
        assert_eq!(overview.tech_stack_tiers[2].code, "prohibited_legacy");

        // Idempotent seeding preserves customized rows.
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let seeded = ledger.ensure_final_roster_seeded().expect("seed 23");
        assert_eq!(seeded.len(), 23);
        ledger
            .update_employee_defaults(EmployeeUpdateInput {
                employee_id: "connie".to_string(),
                display_name: None,
                default_provider: Some("openai-codex".to_string()),
                default_model_id: Some("gpt-6.2-sol".to_string()),
                default_reasoning_effort: Some("high".to_string()),
                availability: None,
                actor: "ceo".to_string(),
            })
            .expect("customize python seat");
        let reseeded = ledger.ensure_final_roster_seeded().expect("reseed");
        assert_eq!(reseeded.len(), 23);
        let kept = ledger.get_employee("connie").expect("get").expect("exists");
        assert_eq!(kept.default_provider, "openai-codex");
        assert_eq!(kept.default_model_id, "gpt-6.2-sol");

        // Common worker guide stays within the hard 2,000-char limit and carries the 3-tier guide.
        let common_guide = include_str!("../ops/worker-guides/_common.md");
        assert!(
            common_guide.chars().count() <= WORKER_COMMON_GUIDE_MAX_CHARS,
            "_common.md exceeded WORKER_COMMON_GUIDE_MAX_CHARS ({} > {WORKER_COMMON_GUIDE_MAX_CHARS})",
            common_guide.chars().count()
        );
        assert!(common_guide.contains("3단계 기술 상태 지침"));
        assert!(common_guide.contains("23자리 최종 편제"));
        assert!(common_guide.contains("파이썬 유지보수 1자리 복원"));
        assert!(common_guide.contains("디자인 전담 즉시 활성화"));
    }

    #[test]
    fn plan1_31_seat_roster_defaults_match_specification() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let leads = ledger.ensure_council_leads_seeded().expect("seed leads");
        let seats = ledger.ensure_final_roster_seeded().expect("seed 23");
        let reserves = ledger.ensure_reserve_roster_seeded().expect("seed 5");
        assert_eq!(leads.len(), 3);
        assert_eq!(seats.len(), 23);
        assert_eq!(reserves.len(), 5);

        let expected = [
            ("elvin", "gemini-cli", "gemini-4-neon", "high"),
            ("levi", "claude-cli", "claude-opus-5-5", "xhigh"),
            ("hange", "openai-codex", "gpt-6.2-astra", "xhigh"),
            ("sasha", "openai-codex", "gpt-6.2-astra", "high"),
            ("armin", "openai-codex", "gpt-6.2-astra", "high"),
            ("bertholdt", "openai-codex", "gpt-6.2-sol", "high"),
            ("jean", "gemini-cli", "gemini-4-neon", "high"),
            ("eld", "claude-cli", "claude-sonnet-5-5", "high"),
            ("connie", "openai-codex", "gpt-6.1-sol", "medium"),
            ("onyankopon", "openai-codex", "gpt-6.1-sol", "high"),
            ("mikasa", "claude-cli", "claude-sonnet-5-5", "high"),
            ("marlo", "claude-cli", "claude-opus-5-5", "xhigh"),
            ("reiner", "gemini-cli", "gemini-4-neon", "medium"),
            ("annie", "gemini-cli", "gemini-4-neon", "medium"),
            ("moblit", "openai-codex", "gpt-6.2-astra", "high"),
            ("petra", "claude-cli", "claude-sonnet-5-5", "medium"),
            ("eren", "claude-cli", "claude-sonnet-5-5", "high"),
            ("ymir", "gemini-cli", "gemini-4-neon", "high"),
            ("hitch", "claude-cli", "claude-sonnet-5-5", "medium"),
            ("falco", "claude-cli", "claude-sonnet-5-5", "medium"),
            ("zeke", "claude-cli", "claude-opus-5-5", "high"),
            ("pieck", "gemini-cli", "gemini-4-neon", "high"),
            ("miche", "gemini-cli", "gemini-4-neon", "medium"),
            ("pixis", "gemini-cli", "gemini-4-neon", "medium"),
            ("oluo", "gemini-cli", "gemini-4-neon", "medium"),
            ("historia", "gemini-cli", "gemini-4-hydrogen", "medium"),
            ("porco", "inferhub", "deepseek-v4.1-flash-1017", "max"),
            ("kenny", "openai-codex", "gpt-6.2-sol", "high"),
            ("yelena", "claude-cli", "claude-sonnet-5-5", "high"),
            ("floch", "gemini-cli", "gemini-4-neon", "medium"),
            ("nile", "gemini-cli", "gemini-4-neon", "medium"),
        ];
        assert_eq!(expected.len(), 31);
        for (id, prov, model, eff) in expected {
            let emp = ledger
                .get_employee(id)
                .expect("query")
                .unwrap_or_else(|| panic!("missing seeded employee {id}"));
            assert_eq!(emp.default_provider, prov, "provider mismatch for {id}");
            assert_eq!(emp.default_model_id, model, "model mismatch for {id}");
            assert_eq!(
                emp.default_reasoning_effort, eff,
                "effort mismatch for {id}"
            );
        }
    }
}
