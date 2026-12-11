//! Phase 5 (Gate F) Authenticated local HTTP/1.1 JSON API and Survey Corps themed PWA server.
//!
//! Zero external HTTP crate dependencies (`std::net::TcpListener`), keeping `Cargo.lock`
//! offline-locked. Design code (`v2/assets/**`) never calls business logic directly — all reads
//! and mutations pass through authenticated `/api/v1/**` endpoints.

use crate::attachments;
use crate::autopilot;
use crate::channels::{
    apply_dispatch_thread_id, compute_elvin_dispatch_content_hash, ElvinDispatchClaim,
    ElvinDispatchPayload, ElvinDispatchRecord, ReqwestTelegramTransport, TelegramBotConfig,
    TelegramIngressInput,
};
use crate::core::{
    ArtifactInput, EmployeeInput, EmployeeUpdateInput, FixtureMode, GoalChangeKind,
    GoalRevisionInput, Ledger, ProjectInput, ReviewInput, RunInput, TaskInput,
};
use crate::council::run_dynamic_live_council;
use crate::errors::{CoreError, CoreResult};
use crate::isolation::{HandoverAcceptInput, HandoverCreateInput, ProjectAssignmentInput};
use crate::limits;
use crate::memory::{ExplicitMemoryInput, MemoryReviseInput};
use crate::probe::{run_all as run_all_probes, run_selected as run_selected_probe, ProbeSelection};
use crate::providers::{
    cli_agents::{
        ClaudeCliAdapter, GeminiCliAdapter, ALLOW_EXTERNAL_TOOLS_METADATA_KEY,
        READ_ONLY_REPO_DIR_METADATA_KEY,
    },
    codex::CodexExecAdapter,
    inferhub::InferHubAdapter,
    provider_catalog, redact_secrets_preserving_newlines, resolve_provider,
    resolve_provider_with_effort, strip_leaked_tool_markup, ExecutionMode, ModelProvider,
    ModelRequest, ModelResponseStatus, TimeoutPolicy,
};
use crate::worker::{
    execute_single_worker_run, ProviderContractTestWorker, ProviderWorkerExecutor, WorkerRunRequest,
};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const ASSET_INDEX_HTML: &str = include_str!("../assets/index.html");
const ASSET_STYLES_CSS: &str = include_str!("../assets/styles.css");
const ASSET_APP_JS: &str = include_str!("../assets/app.js");
const ASSET_USAGE_CSS: &str = include_str!("../assets/usage.css");
const ASSET_USAGE_JS: &str = include_str!("../assets/usage.js");
const ASSET_ROUTINES_CSS: &str = include_str!("../assets/routines.css");
const ASSET_ROUTINES_JS: &str = include_str!("../assets/routines.js");
const ASSET_MANIFEST: &str = include_str!("../assets/manifest.webmanifest");
const ASSET_SW_JS: &str = include_str!("../assets/sw.js");
const ASSET_CREST_SVG: &str = include_str!("../assets/crest.svg");
const ASSET_CONCEPTS_HTML: &str = include_str!("../assets/concepts.html");
const SPRITE_ERWIN: &[u8] = include_bytes!("../assets/sprites/erwin.png");
const SPRITE_LEVI: &[u8] = include_bytes!("../assets/sprites/levi.png");
const SPRITE_PETRA: &[u8] = include_bytes!("../assets/sprites/petra.png");
const SPRITE_JEAN: &[u8] = include_bytes!("../assets/sprites/jean.png");
const SPRITE_SASHA: &[u8] = include_bytes!("../assets/sprites/sasha.png");
const SPRITE_MOBLIT: &[u8] = include_bytes!("../assets/sprites/moblit.png");
const SPRITE_EREN: &[u8] = include_bytes!("../assets/sprites/eren.png");
const SPRITE_MIKASA: &[u8] = include_bytes!("../assets/sprites/mikasa.png");
const SPRITE_CONNIE: &[u8] = include_bytes!("../assets/sprites/connie.png");
const SPRITE_HISTORIA: &[u8] = include_bytes!("../assets/sprites/historia.png");
const SPRITE_REINER: &[u8] = include_bytes!("../assets/sprites/reiner.png");
const SPRITE_YMIR: &[u8] = include_bytes!("../assets/sprites/ymir.png");
const SPRITE_HANGE: &[u8] = include_bytes!("../assets/sprites/hange.png");
const SPRITE_ARMIN: &[u8] = include_bytes!("../assets/sprites/armin.png");
const SPRITE_ELD: &[u8] = include_bytes!("../assets/sprites/eld.png");
const SPRITE_MICHE: &[u8] = include_bytes!("../assets/sprites/miche.png");
const SPRITE_OLUO: &[u8] = include_bytes!("../assets/sprites/oluo.png");
const BG_VILLAGE: &[u8] = include_bytes!("../assets/sprites/village.webp");
const BG_FOREST: &[u8] = include_bytes!("../assets/sprites/forest.png");
const BG_SCOUT_YARD: &[u8] = include_bytes!("../assets/sprites/scout-yard.webp");
const BG_CADET_FIELD: &[u8] = include_bytes!("../assets/sprites/cadet-field.webp");
const BG_PLAZA_EMPTY: &[u8] = include_bytes!("../assets/sprites/plaza-empty.webp");
const BG_FOREST_OUTPOST: &[u8] = include_bytes!("../assets/sprites/forest-outpost.webp");
const BG_STAGE_VILLAGE: &[u8] = include_bytes!("../assets/sprites/bg-village.webp");
const BG_STAGE_BATTLE: &[u8] = include_bytes!("../assets/sprites/bg-battle.webp");
const CAST_ATLAS: &[u8] = include_bytes!("../assets/sprites/cast.webp");
const TITAN_ATLAS: &[u8] = include_bytes!("../assets/sprites/titans.webp");
const FONT_PAPERLOGY_REGULAR: &[u8] = include_bytes!("../assets/fonts/Paperlogy-4Regular.ttf");
const FONT_PAPERLOGY_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Paperlogy-6SemiBold.ttf");
const FONT_PAPERLOGY_BOLD: &[u8] = include_bytes!("../assets/fonts/Paperlogy-7Bold.ttf");

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind_addr: String,
    pub db_path: PathBuf,
    pub api_token: String,
    pub local_auto_auth: bool,
    pub admin_username: Option<String>,
    pub admin_password_hash: Option<[u8; 32]>,
    pub session_secret: [u8; 32],
}

impl ServerConfig {
    pub fn from_args(bind_addr: String, db_path: PathBuf, token_arg: Option<String>) -> Self {
        let api_token = token_arg
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                std::env::var("V2_API_TOKEN")
                    .ok()
                    .filter(|t| !t.trim().is_empty())
            })
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let require_local_auth = std::env::var("V2_REQUIRE_LOCAL_AUTH")
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        let admin_password_hash = std::env::var("V2_ADMIN_PASSWORD_SHA256")
            .ok()
            .and_then(|hex| parse_hex_32(hex.trim()))
            .or_else(|| {
                std::env::var("V2_ADMIN_PASSWORD")
                    .ok()
                    .filter(|p| !p.is_empty())
                    .map(|p| sha256_bytes(p.as_bytes()))
            });
        let admin_username = if admin_password_hash.is_some() {
            Some(
                std::env::var("V2_ADMIN_USERNAME")
                    .ok()
                    .map(|u| u.trim().to_string())
                    .filter(|u| !u.is_empty())
                    .unwrap_or_else(|| "admin".to_string()),
            )
        } else {
            None
        };
        let session_secret = std::env::var("V2_SESSION_SECRET")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| sha256_bytes(s.trim().as_bytes()))
            .unwrap_or_else(|| derive_session_secret(&api_token, admin_password_hash.as_ref()));
        Self {
            bind_addr,
            db_path,
            api_token,
            local_auto_auth: !require_local_auth,
            admin_username,
            admin_password_hash,
            session_secret,
        }
    }

    #[cfg(test)]
    pub fn for_test(api_token: &str) -> Self {
        Self {
            bind_addr: "127.0.0.1:0".to_string(),
            db_path: PathBuf::from(":memory:"),
            api_token: api_token.to_string(),
            local_auto_auth: false,
            admin_username: None,
            admin_password_hash: None,
            session_secret: derive_session_secret(api_token, None),
        }
    }

    #[cfg(test)]
    pub fn with_admin_credentials(mut self, username: &str, password: &str) -> Self {
        let hash = sha256_bytes(password.as_bytes());
        self.admin_username = Some(username.trim().to_string());
        self.admin_password_hash = Some(hash);
        self.session_secret = derive_session_secret(&self.api_token, Some(&hash));
        self
    }
}

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    pub extra_headers: Vec<(String, String)>,
}

impl HttpResponse {
    fn ok_static(content_type: &'static str, body: &'static str) -> Self {
        Self {
            status: 200,
            content_type,
            body: body.as_bytes().to_vec(),
            extra_headers: vec![("Cache-Control".to_string(), "no-cache".to_string())],
        }
    }

    fn ok_bytes(content_type: &'static str, body: &'static [u8]) -> Self {
        Self {
            status: 200,
            content_type,
            body: body.to_vec(),
            extra_headers: Vec::new(),
        }
    }

    fn json(status: u16, value: &Value) -> Self {
        let bytes = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            body: bytes,
            extra_headers: Vec::new(),
        }
    }

    fn error(status: u16, message: impl Into<String>) -> Self {
        Self::json(status, &json!({ "error": message.into() }))
    }

    fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra_headers.push((name.into(), value.into()));
        self
    }

    fn status_text(code: u16) -> &'static str {
        match code {
            200 => "OK",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            405 => "Method Not Allowed",
            429 => "Too Many Requests",
            _ => "Internal Server Error",
        }
    }
}

#[derive(Debug, Deserialize)]
struct ApproveBody {
    #[serde(default = "default_actor")]
    actor: String,
}

/// No default actor here: an acknowledgement must name the person who looked (D-031). A
/// missing field arrives empty and is refused by the ledger with a readable message.
#[derive(Debug, Deserialize)]
struct AcknowledgeWeakeningBody {
    #[serde(default)]
    actor: String,
    #[serde(default)]
    note: String,
}

/// No default actor here: reverting a merge requires a named person (D-037, D-031 actor rules).
#[derive(Debug, Deserialize)]
struct RevertMergeBody {
    #[serde(default)]
    actor: String,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RecordMergedBody {
    merge_commit: String,
    #[serde(default = "default_actor")]
    actor: String,
}

#[derive(Debug, Deserialize)]
struct AcceptHandoverBody {
    #[serde(default = "default_actor")]
    actor: String,
    #[serde(default = "default_accept_note")]
    note: String,
    provider_override: Option<String>,
    model_override: Option<String>,
    reasoning_override: Option<String>,
}

fn default_accept_note() -> String {
    "accepted via PWA".to_string()
}

#[derive(Debug, Deserialize)]
struct RememberBody {
    content: String,
    #[serde(default = "default_scope")]
    scope: String,
    project_id: Option<String>,
    #[serde(default = "default_actor")]
    actor: String,
}

fn default_scope() -> String {
    "global".to_string()
}

fn inspect_live_worktree_progress(run: &crate::core::RunRecord) -> Option<Value> {
    if !matches!(
        run.state.as_str(),
        "queued" | "running" | "in_progress" | "verifying"
    ) {
        return None;
    }
    let meta: Value = serde_json::from_str(&run.workspace_metadata_json).ok()?;
    let wt_path = meta
        .get("worktree_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let path = std::path::Path::new(wt_path);
    if !path.is_dir() {
        return None;
    }
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["status", "--porcelain", "-uall"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut files: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim_end();
            if trimmed.len() < 4 {
                return None;
            }
            let file = trimmed[3..].trim();
            if file.is_empty() {
                None
            } else {
                Some(file.to_string())
            }
        })
        .collect();
    let count = files.len();
    files.truncate(3);
    Some(json!({
        "changed_files_count": count,
        "changed_files_sample": files,
    }))
}

fn query_param(query: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix(&prefix))
        .map(attachments::percent_decode)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn default_actor() -> String {
    "operator".to_string()
}

#[derive(Debug, Deserialize)]
struct GoalReviseBody {
    change_type: String,
    objective: Option<String>,
    scope: Option<Vec<String>>,
    prohibited_scope: Option<Vec<String>>,
    constraints: Option<Vec<String>>,
    acceptance: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct ProjectCreateBody {
    project_id: Option<String>,
    name: String,
    #[serde(default = "default_repo_root")]
    repository_root: String,
    /// Read from the repository when left out (`main`, `master`, or the checked-out branch).
    #[serde(default)]
    base_branch: Option<String>,
    #[serde(default = "default_dev_branch")]
    development_branch: String,
    #[serde(default)]
    summary: String,
    objective: String,
    #[serde(default)]
    scope: Vec<String>,
    #[serde(default)]
    prohibited_scope: Vec<String>,
    #[serde(default)]
    constraints: Vec<String>,
    #[serde(default)]
    acceptance: Vec<String>,
}

fn default_repo_root() -> String {
    ".".to_string()
}
fn default_base_branch() -> String {
    "main".to_string()
}
fn default_dev_branch() -> String {
    "development".to_string()
}

#[derive(Debug, Deserialize)]
struct TaskCreateBody {
    title: String,
    #[serde(default)]
    description: String,
    goal_version_id: Option<String>,
    #[serde(default = "default_pwa_origin")]
    origin: String,
    request_hash: Option<String>,
    #[serde(default = "default_policy_state")]
    policy_state: String,
    /// Hand the task to the autopilot (Elvin approves and dispatches -> employee works ->
    /// verification and independent review -> merge; a council sits only for `[회의]`). On by
    /// default; it only runs when the server started the autopilot runner (D-032).
    #[serde(default = "default_true")]
    autopilot: bool,
    /// The CEO named an employee directly instead of leaving the choice to Elvin.
    assign_to: Option<String>,
    /// Skip Levi/Hange council and execute solo directly with the assigned employee (e.g. Elvin).
    #[serde(default)]
    solo: bool,
    /// Optional parent Master Order task id when delegating a child task under a master bundle.
    #[serde(default)]
    parent_task_id: Option<String>,
    /// Optional task kind (`standard`, `master`, `child`).
    #[serde(default)]
    task_kind: Option<String>,
    /// Optional conversation thread id so follow-up turns stay inside the same fixed room.
    #[serde(default)]
    thread_id: Option<String>,
    /// Optional Stage 4 Path A blueprint payload attached at chat intake (`D-046`).
    #[serde(default)]
    blueprint: Option<Value>,
}

fn default_pwa_origin() -> String {
    "pwa".to_string()
}
fn default_policy_state() -> String {
    "auto_allowed".to_string()
}

#[derive(Debug, Deserialize)]
struct CouncilRunBody {
    #[serde(default = "default_council_mode")]
    mode: String,
}

fn default_council_mode() -> String {
    "agree".to_string()
}

#[derive(Debug, Deserialize)]
struct EmployeeCreateBody {
    employee_id: String,
    display_name: String,
    default_provider: String,
    default_model_id: String,
    #[serde(default = "default_reasoning")]
    default_reasoning_effort: String,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default = "default_availability")]
    availability: String,
}

fn default_reasoning() -> String {
    "medium".to_string()
}
fn default_availability() -> String {
    "available".to_string()
}

#[derive(Debug, Deserialize)]
struct EmployeeUpdateBody {
    display_name: Option<String>,
    default_provider: Option<String>,
    default_model_id: Option<String>,
    default_reasoning_effort: Option<String>,
    availability: Option<String>,
    #[serde(default = "default_actor")]
    actor: String,
}

#[derive(Debug, Deserialize)]
struct AssignmentCreateBody {
    #[serde(default)]
    project_id: String,
    employee_id: String,
    task_id: Option<String>,
    #[serde(default = "default_reviewer")]
    reviewer: String,
    #[serde(default)]
    scope: Vec<String>,
    provider_override: Option<String>,
    model_override: Option<String>,
    reasoning_override: Option<String>,
}

fn default_reviewer() -> String {
    "levi".to_string()
}

#[derive(Debug, Deserialize)]
struct RunCreateBody {
    employee_id: String,
    parent_run_id: Option<String>,
    provider_override: Option<String>,
    model_override: Option<String>,
    reasoning_override: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WorkerExecuteBody {
    employee_id: Option<String>,
    #[serde(default = "default_executor_kind")]
    executor: String,
    #[serde(default)]
    instruction: String,
    provider_override: Option<String>,
    model_override: Option<String>,
    reasoning_override: Option<String>,
    #[serde(default = "default_reviewer")]
    reviewer: String,
    #[serde(default = "default_true")]
    enqueue_merge_queue: bool,
    #[serde(default = "default_true")]
    cleanup_worktree: bool,
    #[serde(default = "default_true")]
    run_cargo_checks: bool,
}

fn default_executor_kind() -> String {
    "deterministic".to_string()
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct ArtifactCreateBody {
    #[serde(default = "default_test_command")]
    test_command: String,
    #[serde(default)]
    test_exit_code: i64,
    #[serde(default = "default_test_output")]
    test_output: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    fixture_payload: Value,
}

fn default_test_command() -> String {
    "cargo test --locked".to_string()
}
fn default_test_output() -> String {
    "ok".to_string()
}

#[derive(Debug, Deserialize)]
struct ReviewCreateBody {
    artifact_id: String,
    verdict: String,
    #[serde(default = "default_reviewer")]
    reviewer: String,
    checked_artifact_hash: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HandoverCreateBody {
    from_run_id: String,
    to_employee_id: String,
    #[serde(default)]
    pending_items: Vec<String>,
    failure_reason: Option<String>,
    #[serde(default = "default_next_command")]
    next_command: String,
}

fn default_next_command() -> String {
    "cargo test --locked".to_string()
}

#[derive(Debug, Deserialize)]
struct TelegramIngestBody {
    #[serde(default = "default_chat_id")]
    chat_id: String,
    #[serde(alias = "message_id")]
    origin_message_id: String,
    #[serde(default = "default_actor")]
    actor: String,
    text: String,
}

fn default_chat_id() -> String {
    "pwa-console".to_string()
}

#[derive(Debug, Deserialize)]
struct TelegramSentBody {
    receipt_id: String,
}

#[derive(Debug, Deserialize)]
struct LeaseAcquireBody {
    #[serde(default = "default_holder_id")]
    holder_id: String,
    #[serde(default = "default_lease_ttl")]
    ttl_seconds: u64,
}

fn default_holder_id() -> String {
    "pwa-worker".to_string()
}

fn default_lease_ttl() -> u64 {
    300
}

#[derive(Debug, Deserialize)]
struct RecoverRunBody {
    #[serde(default = "default_actor")]
    actor: String,
}

#[derive(Debug, Deserialize)]
struct MemoryReviseBody {
    #[serde(alias = "content")]
    new_content: String,
    #[serde(default = "default_actor")]
    actor: String,
    #[serde(default = "default_verified")]
    verification_status: String,
}

fn default_verified() -> String {
    "confirmed".to_string()
}

#[derive(Debug, Deserialize)]
struct ProbeBody {
    #[serde(default = "default_probe_only")]
    only: String,
}

fn default_probe_only() -> String {
    "all".to_string()
}

pub fn run_server(config: ServerConfig) -> CoreResult<()> {
    let listener = TcpListener::bind(&config.bind_addr)?;
    println!("v2-core PWA & API listening on http://{}", config.bind_addr);
    println!("V2_API_TOKEN configured (value hidden)");
    if config.local_auto_auth {
        println!(
            "LOCAL_AUTO_AUTH=enabled (127.0.0.1/::1 auto-authenticated; external requests require Bearer token)"
        );
    }
    match crate::worker::fast_gate_mode_from_env() {
        crate::worker::FastGateMode::Tests => {
            println!(
                "FAST_GATE=tests (fmt and clippy skipped; compile + project test suites, D-031 test-weakening guard, zero-change check, and 0-tests state distinction ON)"
            );
        }
        crate::worker::FastGateMode::CompileOnly => {
            println!(
                "FAST_GATE=compile_only (fmt, clippy, and test suites skipped; fast compile/syntax check, D-031 test-weakening guard, and zero-change check ON)"
            );
        }
        crate::worker::FastGateMode::NoGate => {
            println!(
                "FAST_GATE=no_gate (verification commands and test-weakening blocks bypassed; zero-change check follows V2_ALLOW_FAST_ZERO_CHANGES)"
            );
        }
        crate::worker::FastGateMode::Strict => {}
    }
    if autopilot::enabled_from_env() {
        autopilot::start(config.db_path.clone())?;
        println!(
            "AUTOPILOT=on (tasks go to Elvin and the assigned employee by themselves; a council sits only when the task carries the council tag)"
        );
    } else {
        println!("AUTOPILOT=off (V2_AUTOPILOT)");
    }
    if crate::routines::scheduler_enabled_from_env() {
        crate::routines::start_scheduler(config.db_path.clone());
        println!("ROUTINES_SCHEDULER=on (KST scheduled analysis & reporting routines active)");
    }
    for stream in listener.incoming().flatten() {
        let cfg = config.clone();
        std::thread::spawn(move || {
            let _ = handle_connection(stream, &cfg);
        });
    }
    Ok(())
}

fn handle_connection(mut stream: TcpStream, config: &ServerConfig) -> CoreResult<()> {
    let peer_is_loopback = stream
        .peer_addr()
        .map(|addr| addr.ip().is_loopback())
        .unwrap_or(false);
    let Some(req) = read_http_request(&mut stream)? else {
        return Ok(());
    };
    let allow_loopback_bypass =
        peer_is_loopback && config.local_auto_auth && !is_proxied_or_remote_host(&req);
    let authorized = allow_loopback_bypass || is_authorized_with_config(&req, config);
    if let Some(resp) = handle_attachment_request(&req, &config.db_path, authorized) {
        write_http_response(&mut stream, &resp)?;
        return Ok(());
    }
    if handle_aside_direct_connection(&mut stream, &req, authorized)? {
        return Ok(());
    }
    if let Some(resp) = handle_local_exec_direct(&req, &config.db_path, authorized) {
        write_http_response(&mut stream, &resp)?;
        return Ok(());
    }
    let mut ledger = Ledger::open(&config.db_path)?;
    let resp = route_request_with_config(&mut ledger, &req, config, allow_loopback_bypass);
    write_http_response(&mut stream, &resp)?;
    Ok(())
}

/// 첨부 파일 올리기·내려받기. 원장을 쓰지 않고 DB 옆 폴더에 파일로 둔다 (`attachments.rs`).
///   POST /api/v1/attachments?name=<파일명>   본문 = 파일 내용 그대로
///   GET  /api/v1/attachments/<id>/<파일명>
/// 이 주소가 아니면 `None` 을 돌려 평소 경로로 넘긴다.
pub fn handle_attachment_request(
    req: &HttpRequest,
    db_path: &std::path::Path,
    authorized: bool,
) -> Option<HttpResponse> {
    let (path, query) = req.path.split_once('?').unwrap_or((req.path.as_str(), ""));
    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    let resp = match (req.method.as_str(), segs.as_slice()) {
        ("POST", ["api", "v1", "attachments"]) => {
            if !authorized {
                return Some(HttpResponse::error(401, "missing or invalid bearer token"));
            }
            if req.headers.contains_key(BODY_TOO_LARGE_HEADER) {
                return Some(HttpResponse::error(
                    400,
                    format!(
                        "파일이 너무 큽니다 (최대 {}MB)",
                        attachments::MAX_ATTACHMENT_BYTES / 1024 / 1024
                    ),
                ));
            }
            let raw_name = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("name="))
                .map(attachments::percent_decode)
                .unwrap_or_default();
            match attachments::store(db_path, &raw_name, &req.body) {
                Ok(saved) => HttpResponse::json(
                    200,
                    &json!({
                        "id": saved.id,
                        "name": saved.name,
                        "size": saved.size,
                        "content_type": saved.content_type,
                        "path": saved.path.to_string_lossy(),
                    }),
                ),
                Err(CoreError::InvalidState(msg)) => HttpResponse::error(400, msg),
                Err(err) => HttpResponse::error(500, err.to_string()),
            }
        }
        ("GET", ["api", "v1", "attachments", id, name]) => {
            if !authorized {
                return Some(HttpResponse::error(401, "missing or invalid bearer token"));
            }
            match attachments::load(db_path, id, &attachments::percent_decode(name)) {
                Ok((body, content_type)) => HttpResponse {
                    status: 200,
                    content_type,
                    body,
                    extra_headers: Vec::new(),
                },
                Err(_) => HttpResponse::error(404, "attachment not found"),
            }
        }
        _ => return None,
    };
    Some(resp)
}

#[cfg(test)]
pub fn route_request(ledger: &mut Ledger, req: &HttpRequest, api_token: &str) -> HttpResponse {
    route_request_with_auth(ledger, req, api_token, false)
}

#[cfg(test)]
pub fn route_request_with_auth(
    ledger: &mut Ledger,
    req: &HttpRequest,
    api_token: &str,
    allow_loopback_bypass: bool,
) -> HttpResponse {
    let mut cfg = ServerConfig::for_test(api_token);
    cfg.local_auto_auth = allow_loopback_bypass;
    route_request_with_config(ledger, req, &cfg, allow_loopback_bypass)
}

pub fn route_request_with_config(
    ledger: &mut Ledger,
    req: &HttpRequest,
    config: &ServerConfig,
    allow_loopback_bypass: bool,
) -> HttpResponse {
    let (path, query) = req.path.split_once('?').unwrap_or((req.path.as_str(), ""));
    match (req.method.as_str(), path) {
        ("GET", "/") | ("GET", "/index.html") => {
            return HttpResponse::ok_static("text/html; charset=utf-8", ASSET_INDEX_HTML);
        }
        ("GET", "/styles.css") => {
            return HttpResponse::ok_static("text/css; charset=utf-8", ASSET_STYLES_CSS);
        }
        ("GET", "/app.js") => {
            return HttpResponse::ok_static("application/javascript; charset=utf-8", ASSET_APP_JS);
        }
        ("GET", "/usage.css") => {
            return HttpResponse::ok_static("text/css; charset=utf-8", ASSET_USAGE_CSS);
        }
        ("GET", "/usage.js") => {
            return HttpResponse::ok_static(
                "application/javascript; charset=utf-8",
                ASSET_USAGE_JS,
            );
        }
        ("GET", "/routines.css") => {
            return HttpResponse::ok_static("text/css; charset=utf-8", ASSET_ROUTINES_CSS);
        }
        ("GET", "/routines.js") => {
            return HttpResponse::ok_static(
                "application/javascript; charset=utf-8",
                ASSET_ROUTINES_JS,
            );
        }
        ("GET", "/manifest.webmanifest") => {
            return HttpResponse::ok_static(
                "application/manifest+json; charset=utf-8",
                ASSET_MANIFEST,
            );
        }
        ("GET", "/sw.js") => {
            return HttpResponse::ok_static("application/javascript; charset=utf-8", ASSET_SW_JS);
        }
        ("GET", "/crest.svg") => {
            return HttpResponse::ok_static("image/svg+xml; charset=utf-8", ASSET_CREST_SVG);
        }
        ("GET", "/concepts") | ("GET", "/concepts.html") => {
            return HttpResponse::ok_static("text/html; charset=utf-8", ASSET_CONCEPTS_HTML);
        }
        ("GET", "/sprites/erwin.png") => return HttpResponse::ok_bytes("image/png", SPRITE_ERWIN),
        ("GET", "/sprites/levi.png") => return HttpResponse::ok_bytes("image/png", SPRITE_LEVI),
        ("GET", "/sprites/petra.png") => return HttpResponse::ok_bytes("image/png", SPRITE_PETRA),
        ("GET", "/sprites/jean.png") => return HttpResponse::ok_bytes("image/png", SPRITE_JEAN),
        ("GET", "/sprites/sasha.png") => return HttpResponse::ok_bytes("image/png", SPRITE_SASHA),
        ("GET", "/sprites/moblit.png") => {
            return HttpResponse::ok_bytes("image/png", SPRITE_MOBLIT)
        }
        ("GET", "/sprites/eren.png") => return HttpResponse::ok_bytes("image/png", SPRITE_EREN),
        ("GET", "/sprites/mikasa.png") => {
            return HttpResponse::ok_bytes("image/png", SPRITE_MIKASA)
        }
        ("GET", "/sprites/connie.png") => {
            return HttpResponse::ok_bytes("image/png", SPRITE_CONNIE)
        }
        ("GET", "/sprites/historia.png") => {
            return HttpResponse::ok_bytes("image/png", SPRITE_HISTORIA)
        }
        ("GET", "/sprites/reiner.png") => {
            return HttpResponse::ok_bytes("image/png", SPRITE_REINER)
        }
        ("GET", "/sprites/ymir.png") => return HttpResponse::ok_bytes("image/png", SPRITE_YMIR),
        ("GET", "/sprites/hange.png") => return HttpResponse::ok_bytes("image/png", SPRITE_HANGE),
        ("GET", "/sprites/armin.png") => return HttpResponse::ok_bytes("image/png", SPRITE_ARMIN),
        ("GET", "/sprites/eld.png") => return HttpResponse::ok_bytes("image/png", SPRITE_ELD),
        ("GET", "/sprites/miche.png") => return HttpResponse::ok_bytes("image/png", SPRITE_MICHE),
        ("GET", "/sprites/oluo.png") => return HttpResponse::ok_bytes("image/png", SPRITE_OLUO),
        ("GET", "/sprites/village.webp") => {
            return HttpResponse::ok_bytes("image/webp", BG_VILLAGE);
        }
        ("GET", "/sprites/forest.png") => return HttpResponse::ok_bytes("image/png", BG_FOREST),
        ("GET", "/sprites/scout-yard.webp") => {
            return HttpResponse::ok_bytes("image/webp", BG_SCOUT_YARD);
        }
        ("GET", "/sprites/cadet-field.webp") => {
            return HttpResponse::ok_bytes("image/webp", BG_CADET_FIELD);
        }
        ("GET", "/sprites/plaza-empty.webp") => {
            return HttpResponse::ok_bytes("image/webp", BG_PLAZA_EMPTY);
        }
        ("GET", "/sprites/forest-outpost.webp") => {
            return HttpResponse::ok_bytes("image/webp", BG_FOREST_OUTPOST);
        }
        ("GET", "/sprites/bg-village.webp") => {
            return HttpResponse::ok_bytes("image/webp", BG_STAGE_VILLAGE);
        }
        ("GET", "/sprites/bg-battle.webp") => {
            return HttpResponse::ok_bytes("image/webp", BG_STAGE_BATTLE);
        }
        ("GET", "/sprites/cast.webp") => return HttpResponse::ok_bytes("image/webp", CAST_ATLAS),
        ("GET", "/sprites/titans.webp") => {
            return HttpResponse::ok_bytes("image/webp", TITAN_ATLAS);
        }
        ("GET", "/fonts/Paperlogy-4Regular.ttf") => {
            return HttpResponse::ok_bytes("font/ttf", FONT_PAPERLOGY_REGULAR);
        }
        ("GET", "/fonts/Paperlogy-6SemiBold.ttf") => {
            return HttpResponse::ok_bytes("font/ttf", FONT_PAPERLOGY_SEMIBOLD);
        }
        ("GET", "/fonts/Paperlogy-7Bold.ttf") => {
            return HttpResponse::ok_bytes("font/ttf", FONT_PAPERLOGY_BOLD);
        }
        ("GET", "/health") => {
            return HttpResponse::json(200, &json!({ "status": "ok", "service": "v2-core" }));
        }
        _ => {}
    }

    if path.starts_with("/api/v1/") {
        if let Some(auth_resp) = handle_auth_routes(req, path, config, allow_loopback_bypass) {
            return auth_resp;
        }
        if !allow_loopback_bypass && !is_authorized_with_config(req, config) {
            return HttpResponse::error(401, "missing or invalid bearer token");
        }
        if req.method == "GET" && path == "/api/v1/browser/status" {
            return handle_browser_status_route();
        }
        if req.method == "POST" && path == "/api/v1/browser/open" {
            return handle_browser_open_route(req);
        }
        if path.starts_with("/api/v1/ego/") {
            return handle_ego_remote_route(req, path, query);
        }
        if path.starts_with("/api/v1/aside/") {
            return handle_aside_remote_route(req, path, query);
        }
        if path.starts_with("/api/v1/local/exec") {
            return handle_local_exec_dispatch(req, path, query, &config.db_path);
        }
        return match dispatch_api(
            ledger,
            &req.method,
            path,
            query,
            &req.body,
            &req.headers,
            &config.db_path,
        ) {
            Ok(resp) => resp,
            Err(CoreError::NotFound(msg)) => HttpResponse::error(404, msg),
            Err(CoreError::PolicyBlocked(msg)) => HttpResponse::error(403, msg),
            Err(CoreError::InvalidState(msg)) => HttpResponse::error(400, msg),
            Err(err) => HttpResponse::error(500, err.to_string()),
        };
    }

    HttpResponse::error(404, format!("route not found: {path}"))
}

#[derive(Debug, Deserialize)]
struct LoginBody {
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
}

const SESSION_COOKIE_NAME: &str = "v2_session";
const SESSION_TTL_SECS: u64 = 30 * 24 * 3600;

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(input);
    hasher.finalize().into()
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn parse_hex_32(raw: &str) -> Option<[u8; 32]> {
    if raw.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in raw.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let hi = (chunk[0] as char).to_digit(16)?;
        let lo = (chunk[1] as char).to_digit(16)?;
        out[i] = ((hi << 4) | lo) as u8;
    }
    Some(out)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn derive_session_secret(api_token: &str, password_hash: Option<&[u8; 32]>) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"v2-session-secret:");
    hasher.update(api_token.as_bytes());
    if let Some(pw) = password_hash {
        hasher.update(b":");
        hasher.update(pw);
    }
    hasher.finalize().into()
}

fn sign_session_value(secret: &[u8; 32], username: &str, exp_unix: u64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"v2-session-v1:");
    hasher.update(secret);
    hasher.update(b":");
    hasher.update(username.as_bytes());
    hasher.update(b":");
    hasher.update(exp_unix.to_string().as_bytes());
    let mac: [u8; 32] = hasher.finalize().into();
    format!("{exp_unix}.{}", hex_encode(&mac))
}

fn verify_session_cookie(cookie_val: &str, config: &ServerConfig) -> bool {
    let Some(username) = config.admin_username.as_deref() else {
        return false;
    };
    let Some((exp_raw, sig_hex)) = cookie_val.trim().split_once('.') else {
        return false;
    };
    let Ok(exp_unix) = exp_raw.parse::<u64>() else {
        return false;
    };
    if exp_unix <= now_unix_secs() {
        return false;
    }
    let Some(sig_bytes) = parse_hex_32(sig_hex) else {
        return false;
    };
    let expected = sign_session_value(&config.session_secret, username, exp_unix);
    let Some((_, expected_hex)) = expected.split_once('.') else {
        return false;
    };
    let Some(expected_bytes) = parse_hex_32(expected_hex) else {
        return false;
    };
    constant_time_eq(&sig_bytes, &expected_bytes)
}

fn extract_cookie<'a>(req: &'a HttpRequest, name: &str) -> Option<&'a str> {
    let header = req.headers.get("cookie")?;
    for part in header.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            if k.trim() == name {
                return Some(v.trim());
            }
        }
    }
    None
}

fn is_https_request(req: &HttpRequest) -> bool {
    if req
        .headers
        .get("x-forwarded-proto")
        .map(|v| v.trim().eq_ignore_ascii_case("https"))
        .unwrap_or(false)
    {
        return true;
    }
    req.headers
        .get("cf-visitor")
        .map(|v| v.contains("https"))
        .unwrap_or(false)
}

/// Returns true when a loopback TCP peer is actually forwarding an external/proxied HTTP
/// request (such as `cloudflared` on localhost), so local auto-auth never bypasses login.
fn is_proxied_or_remote_host(req: &HttpRequest) -> bool {
    const PROXY_HEADERS: [&str; 7] = [
        "cf-connecting-ip",
        "cf-ray",
        "x-forwarded-for",
        "x-forwarded-host",
        "x-forwarded-proto",
        "forwarded",
        "x-real-ip",
    ];
    if PROXY_HEADERS.iter().any(|h| req.headers.contains_key(*h)) {
        return true;
    }
    if let Some(host_raw) = req.headers.get("host") {
        let host = host_raw.trim().to_ascii_lowercase();
        let hostname = if host.starts_with('[') {
            host.split(']')
                .next()
                .map(|s| s.trim_start_matches('['))
                .unwrap_or("")
        } else {
            host.split(':').next().unwrap_or("")
        };
        if !matches!(hostname, "127.0.0.1" | "localhost" | "::1") {
            return true;
        }
    }
    false
}

const DEFAULT_EGO_LITE_PROFILE: &str = "Profile 1";

fn default_browser_dock_true() -> bool {
    true
}

#[derive(Debug, Deserialize, Default)]
struct OpenBrowserBody {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    profile: Option<String>,
    #[serde(default)]
    focus_only: bool,
    #[serde(default = "default_browser_dock_true")]
    dock: bool,
}

/// Computes the "in-app feel" side-dock rectangle for Ego Lite:
/// sits over the left/center stage of the 지휘소 window while leaving the top bar and the
/// right-hand Elvin chat dock uncovered so the user can operate Ego Lite and chat side-by-side.
fn compute_ego_dock_rect(
    hq_rect: Option<(i32, i32, i32, i32)>,
    work_area: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    let (wa_l, wa_t, wa_r, wa_b) = work_area;
    let wa_w = (wa_r - wa_l).max(640);
    let wa_h = (wa_b - wa_t).max(480);

    let (raw_x, raw_y, raw_w, raw_h) = if let Some((hl, ht, hr, hb)) = hq_rect {
        let hq_w = hr - hl;
        let hq_h = hb - ht;
        if hq_w >= 1060 && hq_h >= 580 {
            let chat_reserve = ((hq_w * 28) / 100).clamp(380, 740);
            let x = hl + 12;
            let y = ht + 54;
            let w = (hq_w - chat_reserve - 20).max(620);
            let h = (hq_h - 66).max(520);
            (x, y, w, h)
        } else {
            let w = ((wa_w * 68) / 100).clamp(720, 1780).min(wa_w - 24);
            let h = (wa_h - 48).max(520);
            (wa_l + 16, wa_t + 24, w, h)
        }
    } else {
        let w = ((wa_w * 68) / 100).clamp(720, 1780).min(wa_w - 24);
        let h = (wa_h - 48).max(520);
        (wa_l + 16, wa_t + 24, w, h)
    };

    let w = raw_w.min(wa_w.max(400));
    let h = raw_h.min(wa_h.max(360));
    let x = raw_x.clamp(wa_l, (wa_r - w).max(wa_l));
    let y = raw_y.clamp(wa_t, (wa_b - h).max(wa_t));
    (x, y, w, h)
}

#[cfg(target_os = "windows")]
mod win_ego_dock {
    use super::compute_ego_dock_rect;
    use serde::Serialize;

    type Hwnd = isize;
    type Hmonitor = isize;
    type Handle = isize;
    type Bool = i32;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
    }

    impl Default for MonitorInfo {
        fn default() -> Self {
            Self {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: Rect::default(),
                rc_work: Rect::default(),
                dw_flags: 0,
            }
        }
    }

    const GW_OWNER: u32 = 4;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;
    const HWND_TOP: Hwnd = 0;
    const HWND_TOPMOST: Hwnd = -1;
    const HWND_NOTOPMOST: Hwnd = -2;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const SPI_GETWORKAREA: u32 = 0x0030;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const PM_NOREMOVE: u32 = 0x0000;
    const DWMWA_CLOAKED: u32 = 14;
    const VK_MENU: u8 = 0x12;
    const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            lp_enum_func: unsafe extern "system" fn(Hwnd, isize) -> Bool,
            l_param: isize,
        ) -> Bool;
        fn IsWindowVisible(hwnd: Hwnd) -> Bool;
        fn IsIconic(hwnd: Hwnd) -> Bool;
        fn IsZoomed(hwnd: Hwnd) -> Bool;
        fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn GetClassNameW(hwnd: Hwnd, buf: *mut u16, max_count: i32) -> i32;
        fn GetWindowTextW(hwnd: Hwnd, buf: *mut u16, max_count: i32) -> i32;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> Bool;
        fn ShowWindow(hwnd: Hwnd, cmd: i32) -> Bool;
        fn SetWindowPos(
            hwnd: Hwnd,
            insert_after: Hwnd,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> Bool;
        fn BringWindowToTop(hwnd: Hwnd) -> Bool;
        fn GetForegroundWindow() -> Hwnd;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: Bool) -> Bool;
        fn SetForegroundWindow(hwnd: Hwnd) -> Bool;
        fn SetActiveWindow(hwnd: Hwnd) -> Hwnd;
        fn AllowSetForegroundWindow(process_id: u32) -> Bool;
        fn SwitchToThisWindow(hwnd: Hwnd, alt_tab: Bool);
        fn PeekMessageW(
            lp_msg: *mut Msg,
            hwnd: Hwnd,
            msg_filter_min: u32,
            msg_filter_max: u32,
            remove_msg: u32,
        ) -> Bool;
        fn keybd_event(vk: u8, scan: u8, flags: u32, extra_info: usize);
        fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> Hmonitor;
        fn GetMonitorInfoW(monitor: Hmonitor, info: *mut MonitorInfo) -> Bool;
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            pv_param: *mut Rect,
            win_ini: u32,
        ) -> Bool;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: Hwnd,
            attribute: u32,
            pv_attribute: *mut u32,
            cb_attribute: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn OpenProcess(desired_access: u32, inherit: Bool, pid: u32) -> Handle;
        fn QueryFullProcessImageNameW(
            process: Handle,
            flags: u32,
            exe_name: *mut u16,
            size: *mut u32,
        ) -> Bool;
        fn CloseHandle(object: Handle) -> Bool;
    }

    fn read_window_text(hwnd: Hwnd) -> String {
        let mut buf = [0u16; 256];
        // SAFETY: `buf` is valid writable memory with its exact element count.
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn read_class_name(hwnd: Hwnd) -> String {
        let mut buf = [0u16; 128];
        // SAFETY: `buf` is valid writable memory with its exact element count.
        let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn read_window_cloaked(hwnd: Hwnd) -> u32 {
        let mut cloaked: u32 = 0;
        // SAFETY: `cloaked` is a valid u32 buffer with size 4 bytes for DWMWA_CLOAKED.
        let hr = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32,
                std::mem::size_of::<u32>() as u32,
            )
        };
        if hr == 0 {
            cloaked
        } else {
            0
        }
    }

    fn process_is_ego_exe(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        // SAFETY: Win32 handle opened with query-only access and always closed before return.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle == 0 {
            return false;
        }
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        // SAFETY: `buf` and `size` match allocated capacity; handle is valid and closed next.
        let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) };
        unsafe {
            CloseHandle(handle);
        }
        if ok == 0 || size == 0 {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..size as usize]).to_ascii_lowercase();
        path.ends_with("\\ego.exe")
    }

    pub type WindowRect = (i32, i32, i32, i32);

    #[derive(Debug, Clone, Serialize)]
    pub struct WindowProbe {
        pub hwnd: isize,
        pub pid: u32,
        pub class_name: String,
        pub title: String,
        pub rect: WindowRect,
        pub visible: bool,
        pub iconic: bool,
        pub zoomed: bool,
        pub cloaked: u32,
        pub eligible: bool,
    }

    #[derive(Debug, Clone, Serialize)]
    pub struct DesktopWindowStatus {
        pub foreground_hwnd: isize,
        pub foreground_title: String,
        pub primary_work_area: WindowRect,
        pub hq_work_area: Option<WindowRect>,
        pub hq_window: Option<WindowProbe>,
        pub ego_windows: Vec<WindowProbe>,
    }

    struct EnumState {
        hq_window: Option<WindowProbe>,
        ego_windows: Vec<WindowProbe>,
    }

    unsafe extern "system" fn enum_windows_cb(hwnd: Hwnd, l_param: isize) -> Bool {
        let state = &mut *(l_param as *mut EnumState);
        if GetWindow(hwnd, GW_OWNER) != 0 {
            return 1;
        }
        let visible = IsWindowVisible(hwnd) != 0;
        let class_name = read_class_name(hwnd);
        let title = read_window_text(hwnd);

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let iconic = IsIconic(hwnd) != 0;
        let zoomed = IsZoomed(hwnd) != 0;
        let cloaked = read_window_cloaked(hwnd);
        let mut r = Rect::default();
        let rect = if GetWindowRect(hwnd, &mut r) != 0 {
            (r.left, r.top, r.right, r.bottom)
        } else {
            (0, 0, 0, 0)
        };
        let w = rect.2 - rect.0;
        let h = rect.3 - rect.1;

        if state.hq_window.is_none()
            && visible
            && !iconic
            && cloaked == 0
            && (title.contains("조사병단") || title.contains("지휘소"))
            && w >= 600
        {
            state.hq_window = Some(WindowProbe {
                hwnd,
                pid,
                class_name: class_name.clone(),
                title: title.clone(),
                rect,
                visible,
                iconic,
                zoomed,
                cloaked,
                eligible: true,
            });
        }

        if class_name == "Chrome_WidgetWin_1" && !title.is_empty() && process_is_ego_exe(pid) {
            let real_size = w >= 300 && h >= 220;
            let eligible = visible && cloaked == 0 && (iconic || real_size);
            state.ego_windows.push(WindowProbe {
                hwnd,
                pid,
                class_name,
                title,
                rect,
                visible,
                iconic,
                zoomed,
                cloaked,
                eligible,
            });
        }
        1
    }

    fn scan_windows() -> EnumState {
        let mut state = EnumState {
            hq_window: None,
            ego_windows: Vec::new(),
        };
        let ptr = (&mut state as *mut EnumState) as isize;
        // SAFETY: `ptr` points to stack `state` alive for the entire synchronous EnumWindows call.
        unsafe {
            EnumWindows(enum_windows_cb, ptr);
        }
        state
    }

    fn primary_work_area_rect() -> WindowRect {
        let mut r = Rect::default();
        // SAFETY: `r` is a valid Rect struct for SPI_GETWORKAREA.
        let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r, 0) };
        if ok != 0 && r.right > r.left && r.bottom > r.top {
            (r.left, r.top, r.right, r.bottom)
        } else {
            (0, 0, 1920, 1040)
        }
    }

    fn work_area_for_window(hwnd: Option<Hwnd>) -> WindowRect {
        if let Some(h) = hwnd {
            // SAFETY: `MonitorFromWindow` and `GetMonitorInfoW` operate on valid stack structs.
            unsafe {
                let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                if mon != 0 {
                    let mut info = MonitorInfo::default();
                    if GetMonitorInfoW(mon, &mut info) != 0
                        && info.rc_work.right > info.rc_work.left
                        && info.rc_work.bottom > info.rc_work.top
                    {
                        return (
                            info.rc_work.left,
                            info.rc_work.top,
                            info.rc_work.right,
                            info.rc_work.bottom,
                        );
                    }
                }
            }
        }
        primary_work_area_rect()
    }

    pub fn inspect_windows() -> DesktopWindowStatus {
        let state = scan_windows();
        // SAFETY: `GetForegroundWindow` is a side-effect-free Win32 query.
        let fg_hwnd = unsafe { GetForegroundWindow() };
        let fg_title = if fg_hwnd != 0 {
            read_window_text(fg_hwnd)
        } else {
            String::new()
        };
        let hq_work_area = state
            .hq_window
            .as_ref()
            .map(|w| work_area_for_window(Some(w.hwnd)));
        DesktopWindowStatus {
            foreground_hwnd: fg_hwnd,
            foreground_title: fg_title,
            primary_work_area: primary_work_area_rect(),
            hq_work_area,
            hq_window: state.hq_window,
            ego_windows: state.ego_windows,
        }
    }

    fn pick_best_ego_window(windows: &[WindowProbe]) -> Option<&WindowProbe> {
        windows.iter().filter(|w| w.eligible).max_by_key(|w| {
            let not_iconic = if w.iconic { 0i64 } else { 1i64 };
            let area =
                ((w.rect.2 - w.rect.0).max(0) as i64) * ((w.rect.3 - w.rect.1).max(0) as i64);
            (not_iconic, area)
        })
    }

    fn apply_dock_and_focus(
        target: &WindowProbe,
        hq_window: Option<&WindowProbe>,
        dock: bool,
    ) -> FocusedEgoWindow {
        let hwnd = target.hwnd;
        let hq_hwnd = hq_window.map(|w| w.hwnd);
        let hq_rect = hq_window.map(|w| w.rect);
        let work_area = work_area_for_window(hq_hwnd);

        // SAFETY: `hwnd` was discovered by EnumWindows as an eligible Ego Lite top-level window.
        unsafe {
            // Ensure this worker thread owns a Win32 message queue so AttachThreadInput succeeds.
            let mut msg = Msg::default();
            PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE);

            let fg_hwnd = GetForegroundWindow();
            let fg_tid = if fg_hwnd != 0 {
                GetWindowThreadProcessId(fg_hwnd, std::ptr::null_mut())
            } else {
                0
            };
            let mut target_pid: u32 = 0;
            let target_tid = GetWindowThreadProcessId(hwnd, &mut target_pid);
            let cur_tid = GetCurrentThreadId();
            if target_pid != 0 {
                AllowSetForegroundWindow(target_pid);
            }
            let attached_fg =
                fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            let attached_target = target_tid != 0
                && target_tid != cur_tid
                && AttachThreadInput(cur_tid, target_tid, 1) != 0;
            let attached_pair = fg_tid != 0
                && target_tid != 0
                && fg_tid != target_tid
                && AttachThreadInput(fg_tid, target_tid, 1) != 0;

            if IsIconic(hwnd) != 0 || (dock && IsZoomed(hwnd) != 0) {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }

            let (applied_rect, set_pos_ok) = if dock {
                let (x, y, w, h) = compute_ego_dock_rect(hq_rect, work_area);
                let ok1 = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW) != 0;
                let ok2 = SetWindowPos(
                    hwnd,
                    HWND_NOTOPMOST,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                ) != 0;
                (Some((x, y, w, h)), ok1 && ok2)
            } else {
                let ok1 = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                ) != 0;
                let ok2 = SetWindowPos(
                    hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                ) != 0;
                (None, ok1 && ok2)
            };

            BringWindowToTop(hwnd);
            let mut set_fg_ok = SetForegroundWindow(hwnd) != 0;
            SetActiveWindow(hwnd);

            if GetForegroundWindow() != hwnd {
                // Fallback 1: SwitchToThisWindow simulates Alt-Tab activation and restores/raises.
                SwitchToThisWindow(hwnd, 1);
                if let Some((x, y, w, h)) = applied_rect {
                    SetWindowPos(hwnd, HWND_TOP, x, y, w, h, SWP_SHOWWINDOW);
                }
                set_fg_ok = SetForegroundWindow(hwnd) != 0 || set_fg_ok;
            }

            if GetForegroundWindow() != hwnd {
                // Fallback 2: brief Alt key tap unlocks Windows foreground lock for background servers.
                keybd_event(VK_MENU, 0, KEYEVENTF_EXTENDEDKEY, 0);
                keybd_event(VK_MENU, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
                if let Some((x, y, w, h)) = applied_rect {
                    SetWindowPos(hwnd, HWND_TOP, x, y, w, h, SWP_SHOWWINDOW);
                }
                BringWindowToTop(hwnd);
                set_fg_ok = SetForegroundWindow(hwnd) != 0 || set_fg_ok;
                SetActiveWindow(hwnd);
            }

            if attached_pair {
                AttachThreadInput(fg_tid, target_tid, 0);
            }
            if attached_target {
                AttachThreadInput(cur_tid, target_tid, 0);
            }
            if attached_fg {
                AttachThreadInput(cur_tid, fg_tid, 0);
            }

            let fg_after = GetForegroundWindow();
            let mut actual_r = Rect::default();
            let actual_rect = if GetWindowRect(hwnd, &mut actual_r) != 0 {
                Some((actual_r.left, actual_r.top, actual_r.right, actual_r.bottom))
            } else {
                None
            };
            FocusedEgoWindow {
                title: target.title.clone(),
                dock_rect: applied_rect,
                actual_rect,
                hq_rect,
                set_pos_ok,
                set_fg_ok,
                foreground_verified: fg_after == hwnd
                    && read_window_cloaked(hwnd) == 0
                    && IsIconic(hwnd) == 0,
            }
        }
    }

    pub struct FocusedEgoWindow {
        pub title: String,
        pub dock_rect: Option<WindowRect>,
        pub actual_rect: Option<WindowRect>,
        pub hq_rect: Option<WindowRect>,
        pub set_pos_ok: bool,
        pub set_fg_ok: bool,
        pub foreground_verified: bool,
    }

    /// Brings an already-visible (or taskbar-minimized) Ego Lite window to the foreground and
    /// optionally docks it right alongside the 지휘소 chat pane.
    pub fn try_focus_existing(dock: bool) -> Option<FocusedEgoWindow> {
        let state = scan_windows();
        let target = pick_best_ego_window(&state.ego_windows)?;
        Some(apply_dock_and_focus(target, state.hq_window.as_ref(), dock))
    }

    /// Polls briefly in the background after spawning `ego.exe` so the newly created/restored
    /// browser window is docked alongside the 지휘소 chat pane and raised to the foreground.
    pub fn schedule_dock_and_focus(dock: bool) {
        std::thread::spawn(move || {
            for _ in 0..45 {
                std::thread::sleep(std::time::Duration::from_millis(80));
                let state = scan_windows();
                if let Some(target) = pick_best_ego_window(&state.ego_windows) {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    let _ = apply_dock_and_focus(target, state.hq_window.as_ref(), dock);
                    break;
                }
            }
        });
    }
}

#[cfg(not(target_os = "windows"))]
mod win_ego_dock {
    use serde::Serialize;

    pub type WindowRect = (i32, i32, i32, i32);

    #[derive(Debug, Clone, Serialize)]
    pub struct DesktopWindowStatus {
        pub foreground_hwnd: isize,
        pub foreground_title: String,
        pub primary_work_area: WindowRect,
        pub hq_work_area: Option<WindowRect>,
        pub hq_window: Option<()>,
        pub ego_windows: Vec<()>,
    }

    pub struct FocusedEgoWindow {
        pub title: String,
        pub dock_rect: Option<WindowRect>,
        pub actual_rect: Option<WindowRect>,
        pub hq_rect: Option<WindowRect>,
        pub set_pos_ok: bool,
        pub set_fg_ok: bool,
        pub foreground_verified: bool,
    }

    pub fn inspect_windows() -> DesktopWindowStatus {
        DesktopWindowStatus {
            foreground_hwnd: 0,
            foreground_title: String::new(),
            primary_work_area: (0, 0, 0, 0),
            hq_work_area: None,
            hq_window: None,
            ego_windows: Vec::new(),
        }
    }

    pub fn try_focus_existing(_dock: bool) -> Option<FocusedEgoWindow> {
        None
    }
    pub fn schedule_dock_and_focus(_dock: bool) {}
}

fn validate_browser_open_url(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if text.len() > 2048 {
        return Err("열려는 웹 주소가 너무 깁니다 (최대 2048자).".to_string());
    }
    if text.chars().any(char::is_control) {
        return Err("웹 주소에 허용되지 않는 제어 문자가 들어 있습니다.".to_string());
    }
    let lower = text.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err("http:// 또는 https:// 주소만 에고라이트로 열 수 있습니다.".to_string());
    }
    Ok(Some(text.to_string()))
}

fn validate_browser_profile_dir(raw: Option<&str>) -> Result<String, String> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(DEFAULT_EGO_LITE_PROFILE.to_string());
    };
    if text.len() > 64 {
        return Err("브라우저 프로필 이름이 너무 깁니다.".to_string());
    }
    if !text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
    {
        return Err("허용되지 않는 브라우저 프로필 이름입니다.".to_string());
    }
    Ok(text.to_string())
}

fn find_ego_lite_executable() -> Option<std::path::PathBuf> {
    if let Ok(explicit) = std::env::var("V2_EGO_LITE_BIN") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            let candidate = std::path::PathBuf::from(trimmed);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let base = std::path::PathBuf::from(local_app_data)
                .join("Citro Labs")
                .join("ego lite")
                .join("Application");
            for rel in ["ego.exe", "Current\\ego.exe"] {
                let candidate = base.join(rel);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Automatically surfaces and side-docks Ego Lite whenever Elvin's finished report hands off
/// a live browser page (e.g. Hometax login) to the CEO so it never stays hidden behind windows.
pub fn auto_focus_ego_lite_if_handoff(report_md: &str) {
    if cfg!(test) {
        return;
    }
    let lower = report_md.to_ascii_lowercase();
    let mentions_ego = report_md.contains("에고라이트")
        || lower.contains("ego-browser")
        || lower.contains("ego lite");
    let mentions_handoff = [
        "띄워",
        "열려 있는",
        "로그인",
        "넘겨드렸",
        "직접 진행",
        "완료해 주세요",
    ]
    .iter()
    .any(|kw| report_md.contains(kw));
    if !mentions_ego || !mentions_handoff {
        return;
    }
    if win_ego_dock::try_focus_existing(true).is_some_and(|f| f.foreground_verified) {
        return;
    }
    if let Some(exe) = find_ego_lite_executable() {
        let mut cmd = std::process::Command::new(&exe);
        cmd.arg(format!("--profile-directory={DEFAULT_EGO_LITE_PROFILE}"))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if cmd.spawn().is_ok() {
            win_ego_dock::schedule_dock_and_focus(true);
        }
    }
}

fn handle_browser_status_route() -> HttpResponse {
    let status = win_ego_dock::inspect_windows();
    HttpResponse::json(200, &json!(status))
}

fn handle_browser_open_route(req: &HttpRequest) -> HttpResponse {
    let parsed: OpenBrowserBody = if req.body.is_empty() {
        OpenBrowserBody::default()
    } else {
        match serde_json::from_slice(&req.body) {
            Ok(v) => v,
            Err(err) => return HttpResponse::error(400, format!("잘못된 요청 형식입니다: {err}")),
        }
    };
    let url = match validate_browser_open_url(parsed.url.as_deref()) {
        Ok(u) => u,
        Err(msg) => return HttpResponse::error(400, msg),
    };
    let profile = match validate_browser_profile_dir(parsed.profile.as_deref()) {
        Ok(p) => p,
        Err(msg) => return HttpResponse::error(400, msg),
    };
    let mut focus_fallback_reason: Option<String> = None;
    if parsed.focus_only {
        if let Some(focused) = win_ego_dock::try_focus_existing(parsed.dock) {
            if focused.foreground_verified {
                return HttpResponse::json(
                    200,
                    &json!({
                        "ok": true,
                        "browser": "ego-lite",
                        "profile": profile,
                        "url": url,
                        "action": "focused_existing",
                        "docked": parsed.dock,
                        "window_title": focused.title,
                        "dock_rect": focused.dock_rect,
                        "actual_rect": focused.actual_rect,
                        "hq_rect": focused.hq_rect,
                        "set_pos_ok": focused.set_pos_ok,
                        "set_fg_ok": focused.set_fg_ok,
                        "foreground_verified": focused.foreground_verified,
                    }),
                );
            }
            focus_fallback_reason = Some(format!(
                "existing window '{}' did not become foreground (set_pos_ok={}, set_fg_ok={})",
                focused.title, focused.set_pos_ok, focused.set_fg_ok
            ));
        }
    }
    let Some(exe) = find_ego_lite_executable() else {
        return HttpResponse::error(
            404,
            "에고라이트(ego.exe)를 찾지 못했습니다. 설치 상태를 확인해 주세요.",
        );
    };
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg(format!("--profile-directory={profile}"));
    if focus_fallback_reason.is_some() && url.is_none() {
        cmd.arg("--new-window");
    }
    if let Some(ref target_url) = url {
        cmd.arg(target_url);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Err(err) = cmd.spawn() {
        return HttpResponse::error(500, format!("에고라이트 실행에 실패했습니다: {err}"));
    }
    win_ego_dock::schedule_dock_and_focus(parsed.dock);
    HttpResponse::json(
        200,
        &json!({
            "ok": true,
            "browser": "ego-lite",
            "profile": profile,
            "url": url,
            "action": "launched",
            "docked": parsed.dock,
            "fallback_reason": focus_fallback_reason,
        }),
    )
}

mod ego_bridge {
    use super::HttpResponse;
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    const EGO_BRIDGE_SCRIPT: &str = include_str!("../ops/ego-bridge.mjs");
    static TOKEN_SEQ: AtomicU64 = AtomicU64::new(1);

    struct BridgeProcess {
        child: Option<Child>,
        port: u16,
        token: String,
    }

    fn bridge_state() -> &'static Mutex<BridgeProcess> {
        static STATE: OnceLock<Mutex<BridgeProcess>> = OnceLock::new();
        STATE.get_or_init(|| {
            Mutex::new(BridgeProcess {
                child: None,
                port: 0,
                token: String::new(),
            })
        })
    }

    fn find_ego_browser_cli() -> Option<PathBuf> {
        if let Ok(explicit) = std::env::var("V2_EGO_BROWSER_CLI") {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                let base = PathBuf::from(local_app_data)
                    .join("Citro Labs")
                    .join("ego lite")
                    .join("Application");

                // Match the exact version of the currently running ego.exe named pipe first so
                // staged background updates (e.g. Current=0.6.4.33 while running ego.exe=0.6.4.31)
                // never break ego_cli bootstrap.
                if let Ok(entries) = std::fs::read_dir(r"\\.\pipe\") {
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if let Some(ver) = name.strip_prefix("mojo.CitroLabs.egolite.") {
                            if !ver.is_empty()
                                && ver.chars().all(|c| c.is_ascii_digit() || c == '.')
                            {
                                let matched = base.join(ver).join("ego-browser.exe");
                                if matched.is_file() {
                                    return Some(matched);
                                }
                            }
                        }
                    }
                }

                for rel in ["Current\\ego-browser.exe", "ego-browser.exe"] {
                    let candidate = base.join(rel);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }

    fn make_bridge_token() -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = TOKEN_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let mut h = Sha256::new();
        h.update(format!("v2-ego-bridge:{pid}:{nanos}:{seq}").as_bytes());
        let digest = h.finalize();
        digest.iter().take(16).map(|b| format!("{b:02x}")).collect()
    }

    struct RawBridgeResponse {
        status: u16,
        content_type: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    fn send_http(
        port: u16,
        token: &str,
        method: &str,
        path_and_query: &str,
        body: &[u8],
        timeout: Duration,
    ) -> Result<RawBridgeResponse, String> {
        let mut stream = TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            Duration::from_secs(2),
        )
        .map_err(|e| format!("bridge connect failed: {e}"))?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

        let mut req_head = format!(
            "{method} {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Ego-Bridge-Token: {token}\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        if !body.is_empty() {
            req_head.push_str("Content-Type: application/json; charset=utf-8\r\n");
        }
        req_head.push_str("\r\n");
        stream
            .write_all(req_head.as_bytes())
            .and_then(|_| {
                if !body.is_empty() {
                    stream.write_all(body)?;
                }
                stream.flush()
            })
            .map_err(|e| format!("bridge write failed: {e}"))?;

        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|e| format!("bridge read failed: {e}"))?;

        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| "invalid HTTP response from ego bridge".to_string())?;
        let head_str = String::from_utf8_lossy(&raw[..split]);
        let body_bytes = raw[split + 4..].to_vec();

        let mut lines = head_str.lines();
        let status_line = lines.next().unwrap_or("");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(502);

        let mut content_type = "application/json; charset=utf-8".to_string();
        let mut headers = Vec::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                if key.eq_ignore_ascii_case("content-type") {
                    content_type = val.to_string();
                } else if key.to_ascii_lowercase().starts_with("x-ego-") {
                    headers.push((key.to_string(), val.to_string()));
                }
            }
        }
        Ok(RawBridgeResponse {
            status,
            content_type,
            headers,
            body: body_bytes,
        })
    }

    fn is_healthy(port: u16, token: &str) -> bool {
        if port == 0 || token.is_empty() {
            return false;
        }
        send_http(port, token, "GET", "/health", &[], Duration::from_secs(2))
            .map(|r| r.status == 200)
            .unwrap_or(false)
    }

    fn ensure_running() -> Result<(u16, String), String> {
        let mut guard = bridge_state()
            .lock()
            .map_err(|_| "ego bridge lock poisoned".to_string())?;

        let existing_port = guard.port;
        let existing_token = guard.token.clone();
        if let Some(ref mut child) = guard.child {
            if matches!(child.try_wait(), Ok(None)) && is_healthy(existing_port, &existing_token) {
                return Ok((existing_port, existing_token));
            }
            let _ = child.kill();
            let _ = child.wait();
            guard.child = None;
        }

        let cli = find_ego_browser_cli().ok_or_else(|| {
            "에고라이트 CLI(ego-browser.exe)를 찾지 못했습니다. 서버 PC에 에고라이트가 설치돼 있는지 확인해 주세요.".to_string()
        })?;

        let port = {
            let listener = TcpListener::bind("127.0.0.1:0")
                .map_err(|e| format!("failed to pick bridge port: {e}"))?;
            listener
                .local_addr()
                .map_err(|e| format!("failed to read bridge port: {e}"))?
                .port()
        };
        let token = make_bridge_token();

        let log_path = std::env::temp_dir().join("v2-ego-bridge.log");
        let log_out = std::fs::File::create(&log_path).ok();
        let log_err = log_out.as_ref().and_then(|f| f.try_clone().ok());

        let mut cmd = Command::new(&cli);
        cmd.arg("nodejs")
            .stdin(Stdio::piped())
            .stdout(log_out.map(Stdio::from).unwrap_or_else(Stdio::null))
            .stderr(log_err.map(Stdio::from).unwrap_or_else(Stdio::null));
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("에고라이트 브리지 실행 실패: {e}"))?;

        if let Some(mut stdin) = child.stdin.take() {
            let payload = format!(
                "const BRIDGE_PORT = {port};\nconst BRIDGE_TOKEN = {token:?};\n{EGO_BRIDGE_SCRIPT}"
            );
            stdin
                .write_all(payload.as_bytes())
                .map_err(|e| format!("에고라이트 브리지 스크립트 전달 실패: {e}"))?;
        }

        for _ in 0..80 {
            std::thread::sleep(Duration::from_millis(150));
            if let Ok(Some(exit)) = child.try_wait() {
                let tail = std::fs::read_to_string(&log_path)
                    .unwrap_or_default()
                    .trim()
                    .chars()
                    .take(400)
                    .collect::<String>();
                return Err(format!(
                    "에고라이트 브리지가 연결 전 종료되었습니다 (exit={exit}): {tail}"
                ));
            }
            if is_healthy(port, &token) {
                guard.child = Some(child);
                guard.port = port;
                guard.token = token.clone();
                return Ok((port, token));
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        let tail = std::fs::read_to_string(&log_path)
            .unwrap_or_default()
            .trim()
            .chars()
            .take(400)
            .collect::<String>();
        Err(format!(
            "에고라이트 브리지 연결 시간이 초과되었습니다: {tail}"
        ))
    }

    pub fn proxy(method: &str, bridge_path: &str, body: &[u8]) -> HttpResponse {
        let (port, token) = match ensure_running() {
            Ok(v) => v,
            Err(msg) => return HttpResponse::error(503, msg),
        };
        let timeout = if bridge_path.starts_with("/action") || bridge_path.starts_with("/select") {
            Duration::from_secs(30)
        } else {
            Duration::from_secs(18)
        };
        match send_http(port, &token, method, bridge_path, body, timeout) {
            Ok(raw) => {
                let ct: &'static str = if raw.content_type.starts_with("image/jpeg") {
                    "image/jpeg"
                } else if raw.content_type.starts_with("image/png") {
                    "image/png"
                } else {
                    "application/json; charset=utf-8"
                };
                let mut extra_headers = vec![("Cache-Control".to_string(), "no-store".to_string())];
                extra_headers.extend(raw.headers);
                HttpResponse {
                    status: raw.status,
                    content_type: ct,
                    body: raw.body,
                    extra_headers,
                }
            }
            Err(err) => HttpResponse::error(502, format!("에고라이트 원격 통신 오류: {err}")),
        }
    }
}

fn handle_ego_remote_route(req: &HttpRequest, path: &str, query: &str) -> HttpResponse {
    match (req.method.as_str(), path) {
        ("GET", "/api/v1/ego/spaces") => ego_bridge::proxy("GET", "/spaces", &[]),
        ("POST", "/api/v1/ego/select") => ego_bridge::proxy("POST", "/select", &req.body),
        ("GET", "/api/v1/ego/frame") => {
            let target = if query.is_empty() {
                "/frame".to_string()
            } else {
                format!("/frame?{query}")
            };
            ego_bridge::proxy("GET", &target, &[])
        }
        ("POST", "/api/v1/ego/action") => ego_bridge::proxy("POST", "/action", &req.body),
        _ => HttpResponse::error(404, format!("unknown ego route: {path}")),
    }
}

#[cfg(target_os = "windows")]
mod win_aside_remote {
    use serde::Serialize;
    use std::ffi::c_void;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};

    type Hwnd = isize;
    type Hdc = isize;
    type Hbitmap = isize;
    type Hgdiobj = isize;
    type Handle = isize;
    type Bool = i32;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    struct GdiplusStartupInput {
        gdiplus_version: u32,
        debug_event_callback: usize,
        suppress_background_thread: Bool,
        suppress_external_codecs: Bool,
    }

    #[repr(C)]
    struct EncoderParameter {
        guid: Guid,
        number_of_values: u32,
        value_type: u32,
        value: *const u32,
    }

    #[repr(C)]
    struct EncoderParameters {
        count: u32,
        parameter: [EncoderParameter; 1],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    union InputUnion {
        mi: MouseInput,
        ki: KeybdInput,
        _pad: [u64; 4],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Input {
        r#type: u32,
        u: InputUnion,
    }

    const GW_OWNER: u32 = 4;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;
    const PM_NOREMOVE: u32 = 0;
    const DWMWA_CLOAKED: u32 = 14;
    const PW_RENDERFULLCONTENT: u32 = 2;
    const SRCCOPY: u32 = 0x00CC_0020;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const INPUT_MOUSE: u32 = 0;
    const INPUT_KEYBOARD: u32 = 1;
    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
    const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
    const MOUSEEVENTF_WHEEL: u32 = 0x0800;
    const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const KEYEVENTF_UNICODE: u32 = 0x0004;
    const VK_MENU: u8 = 0x12;

    const CLSID_JPEG: Guid = Guid {
        data1: 0x557C_F401,
        data2: 0x1A04,
        data3: 0x11D3,
        data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
    };
    const ENCODER_QUALITY: Guid = Guid {
        data1: 0x1D5B_E4B5,
        data2: 0xFA4A,
        data3: 0x452D,
        data4: [0x9C, 0xDD, 0x5D, 0xB3, 0x51, 0x05, 0xE7, 0xEB],
    };

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            lp_enum_func: unsafe extern "system" fn(Hwnd, isize) -> Bool,
            l_param: isize,
        ) -> Bool;
        fn IsWindowVisible(hwnd: Hwnd) -> Bool;
        fn IsIconic(hwnd: Hwnd) -> Bool;
        fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn GetClassNameW(hwnd: Hwnd, buf: *mut u16, max_count: i32) -> i32;
        fn GetWindowTextW(hwnd: Hwnd, buf: *mut u16, max_count: i32) -> i32;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> Bool;
        fn ShowWindow(hwnd: Hwnd, cmd: i32) -> Bool;
        fn BringWindowToTop(hwnd: Hwnd) -> Bool;
        fn GetForegroundWindow() -> Hwnd;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: Bool) -> Bool;
        fn SetForegroundWindow(hwnd: Hwnd) -> Bool;
        fn SetActiveWindow(hwnd: Hwnd) -> Hwnd;
        fn AllowSetForegroundWindow(process_id: u32) -> Bool;
        fn SwitchToThisWindow(hwnd: Hwnd, alt_tab: Bool);
        fn PeekMessageW(
            lp_msg: *mut Msg,
            hwnd: Hwnd,
            msg_filter_min: u32,
            msg_filter_max: u32,
            remove_msg: u32,
        ) -> Bool;
        fn keybd_event(vk: u8, scan: u8, flags: u32, extra_info: usize);
        fn GetWindowDC(hwnd: Hwnd) -> Hdc;
        fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
        fn PrintWindow(hwnd: Hwnd, hdc_blt: Hdc, flags: u32) -> Bool;
        fn SetCursorPos(x: i32, y: i32) -> Bool;
        fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
        fn DeleteDC(hdc: Hdc) -> Bool;
        fn CreateCompatibleBitmap(hdc: Hdc, cx: i32, cy: i32) -> Hbitmap;
        fn SelectObject(hdc: Hdc, h: Hgdiobj) -> Hgdiobj;
        fn DeleteObject(ho: Hgdiobj) -> Bool;
        fn BitBlt(
            hdc: Hdc,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            hdc_src: Hdc,
            x1: i32,
            y1: i32,
            rop: u32,
        ) -> Bool;
        fn SetStretchBltMode(hdc: Hdc, mode: i32) -> i32;
        fn StretchBlt(
            hdc_dest: Hdc,
            x_dest: i32,
            y_dest: i32,
            w_dest: i32,
            h_dest: i32,
            hdc_src: Hdc,
            x_src: i32,
            y_src: i32,
            w_src: i32,
            h_src: i32,
            rop: u32,
        ) -> Bool;
    }

    #[link(name = "gdiplus")]
    extern "system" {
        fn GdiplusStartup(
            token: *mut usize,
            input: *const GdiplusStartupInput,
            output: *mut c_void,
        ) -> i32;
        fn GdipCreateBitmapFromHBITMAP(hbm: Hbitmap, hpal: isize, bitmap: *mut *mut c_void) -> i32;
        fn GdipSaveImageToStream(
            image: *mut c_void,
            stream: *mut c_void,
            clsid_encoder: *const Guid,
            encoder_params: *const EncoderParameters,
        ) -> i32;
        fn GdipDisposeImage(image: *mut c_void) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CreateStreamOnHGlobal(
            hglobal: Handle,
            delete_on_release: Bool,
            ppstm: *mut *mut c_void,
        ) -> i32;
        fn GetHGlobalFromStream(pstm: *mut c_void, phglobal: *mut Handle) -> i32;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmGetWindowAttribute(
            hwnd: Hwnd,
            attribute: u32,
            pv_attribute: *mut u32,
            cb_attribute: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn OpenProcess(desired_access: u32, inherit: Bool, pid: u32) -> Handle;
        fn QueryFullProcessImageNameW(
            process: Handle,
            flags: u32,
            exe_name: *mut u16,
            size: *mut u32,
        ) -> Bool;
        fn CloseHandle(object: Handle) -> Bool;
        fn GlobalSize(hmem: Handle) -> usize;
        fn GlobalLock(hmem: Handle) -> *const u8;
        fn GlobalUnlock(hmem: Handle) -> Bool;
    }

    fn ensure_gdiplus() -> Result<(), String> {
        static GP_TOKEN: OnceLock<Result<usize, String>> = OnceLock::new();
        let res = GP_TOKEN.get_or_init(|| {
            let input = GdiplusStartupInput {
                gdiplus_version: 1,
                debug_event_callback: 0,
                suppress_background_thread: 0,
                suppress_external_codecs: 0,
            };
            let mut token: usize = 0;
            // SAFETY: valid stack input struct and writable token pointer.
            let st = unsafe { GdiplusStartup(&mut token, &input, std::ptr::null_mut()) };
            if st == 0 {
                Ok(token)
            } else {
                Err(format!("GdiplusStartup failed (status={st})"))
            }
        });
        res.as_ref().map(|_| ()).map_err(Clone::clone)
    }

    fn input_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    fn frame_wake() -> &'static (Mutex<u64>, std::sync::Condvar) {
        static WAKE: OnceLock<(Mutex<u64>, std::sync::Condvar)> = OnceLock::new();
        WAKE.get_or_init(|| (Mutex::new(0), std::sync::Condvar::new()))
    }

    pub fn notify_frame_changed() {
        let (lock, cv) = frame_wake();
        if let Ok(mut seq) = lock.lock() {
            *seq = seq.wrapping_add(1);
            cv.notify_all();
        }
    }

    pub fn wait_frame_tick(last_seq: &mut u64, timeout: std::time::Duration) {
        let (lock, cv) = frame_wake();
        if let Ok(guard) = lock.lock() {
            if *guard != *last_seq {
                *last_seq = *guard;
                return;
            }
            if let Ok((after, _)) = cv.wait_timeout(guard, timeout) {
                *last_seq = *after;
            }
        }
    }

    #[derive(Debug, Clone, Serialize)]
    pub struct AsideWindowInfo {
        pub hwnd: isize,
        pub pid: u32,
        pub title: String,
        pub left: i32,
        pub top: i32,
        pub width: i32,
        pub height: i32,
        pub iconic: bool,
    }

    fn read_window_text(hwnd: Hwnd) -> String {
        let mut buf = [0u16; 256];
        let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn read_class_name(hwnd: Hwnd) -> String {
        let mut buf = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    fn read_cloaked(hwnd: Hwnd) -> u32 {
        let mut cloaked: u32 = 0;
        let hr = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32,
                std::mem::size_of::<u32>() as u32,
            )
        };
        if hr == 0 {
            cloaked
        } else {
            0
        }
    }

    fn process_is_aside_exe(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle == 0 {
            return false;
        }
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) };
        unsafe {
            CloseHandle(handle);
        }
        if ok == 0 || size == 0 {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..size as usize]).to_ascii_lowercase();
        path.ends_with("\\aside.exe") && !path.contains("\\cli\\")
    }

    struct ScanState {
        windows: Vec<AsideWindowInfo>,
    }

    unsafe extern "system" fn enum_aside_cb(hwnd: Hwnd, l_param: isize) -> Bool {
        let state = &mut *(l_param as *mut ScanState);
        if IsWindowVisible(hwnd) == 0 || GetWindow(hwnd, GW_OWNER) != 0 {
            return 1;
        }
        if read_cloaked(hwnd) != 0 || read_class_name(hwnd) != "Chrome_WidgetWin_1" {
            return 1;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if !process_is_aside_exe(pid) {
            return 1;
        }
        let title = read_window_text(hwnd);
        if title.is_empty() {
            return 1;
        }
        let iconic = IsIconic(hwnd) != 0;
        let mut r = Rect::default();
        if GetWindowRect(hwnd, &mut r) == 0 {
            return 1;
        }
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if iconic || (w >= 400 && h >= 300) {
            state.windows.push(AsideWindowInfo {
                hwnd,
                pid,
                title,
                left: r.left,
                top: r.top,
                width: w.max(0),
                height: h.max(0),
                iconic,
            });
        }
        1
    }

    pub fn find_aside_window() -> Option<AsideWindowInfo> {
        let mut state = ScanState {
            windows: Vec::new(),
        };
        let ptr = (&mut state as *mut ScanState) as isize;
        unsafe {
            EnumWindows(enum_aside_cb, ptr);
        }
        state.windows.into_iter().max_by_key(|w| {
            let not_iconic = if w.iconic { 0i64 } else { 1i64 };
            let area = (w.width as i64) * (w.height as i64);
            (not_iconic, area)
        })
    }

    pub fn find_aside_executable() -> Option<PathBuf> {
        if let Ok(explicit) = std::env::var("V2_ASIDE_BIN") {
            let t = explicit.trim();
            if !t.is_empty() {
                let p = PathBuf::from(t);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        for candidate in [
            r"C:\Program Files\Aside\Application\Aside.exe",
            r"C:\Program Files (x86)\Aside\Application\Aside.exe",
        ] {
            let p = PathBuf::from(candidate);
            if p.is_file() {
                return Some(p);
            }
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let p = PathBuf::from(local)
                .join("Aside")
                .join("Application")
                .join("Aside.exe");
            if p.is_file() {
                return Some(p);
            }
        }
        None
    }

    pub fn launch_aside(url: Option<&str>) -> Result<(), String> {
        let exe = find_aside_executable()
            .ok_or_else(|| "서버 PC에서 Aside.exe를 찾지 못했습니다.".to_string())?;
        let mut cmd = std::process::Command::new(&exe);
        if let Some(u) = url {
            cmd.arg(u);
        }
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        cmd.spawn()
            .map_err(|e| format!("Aside.exe 실행 실패: {e}"))?;
        Ok(())
    }

    fn bring_foreground(hwnd: Hwnd) {
        unsafe {
            let mut msg = Msg::default();
            PeekMessageW(&mut msg, 0, 0, 0, PM_NOREMOVE);

            let fg_hwnd = GetForegroundWindow();
            let fg_tid = if fg_hwnd != 0 {
                GetWindowThreadProcessId(fg_hwnd, std::ptr::null_mut())
            } else {
                0
            };
            let mut target_pid: u32 = 0;
            let target_tid = GetWindowThreadProcessId(hwnd, &mut target_pid);
            let cur_tid = GetCurrentThreadId();
            if target_pid != 0 {
                AllowSetForegroundWindow(target_pid);
            }
            let attached_fg =
                fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            let attached_target = target_tid != 0
                && target_tid != cur_tid
                && AttachThreadInput(cur_tid, target_tid, 1) != 0;

            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            } else {
                ShowWindow(hwnd, SW_SHOW);
            }
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
            SetActiveWindow(hwnd);
            if GetForegroundWindow() != hwnd {
                SwitchToThisWindow(hwnd, 1);
                SetForegroundWindow(hwnd);
            }
            if GetForegroundWindow() != hwnd {
                keybd_event(VK_MENU, 0, KEYEVENTF_EXTENDEDKEY, 0);
                keybd_event(VK_MENU, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
                BringWindowToTop(hwnd);
                SetForegroundWindow(hwnd);
            }

            if attached_target {
                AttachThreadInput(cur_tid, target_tid, 0);
            }
            if attached_fg {
                AttachThreadInput(cur_tid, fg_tid, 0);
            }
        }
    }

    pub struct CapturedFrame {
        pub jpeg: Vec<u8>,
        pub info: AsideWindowInfo,
    }

    pub fn capture_aside_jpeg(quality: u32, max_width: u32) -> Result<CapturedFrame, String> {
        ensure_gdiplus()?;
        let mut info = match find_aside_window() {
            Some(w) => w,
            None => {
                launch_aside(None)?;
                let mut found = None;
                for _ in 0..25 {
                    std::thread::sleep(std::time::Duration::from_millis(160));
                    if let Some(w) = find_aside_window() {
                        found = Some(w);
                        break;
                    }
                }
                found.ok_or_else(|| {
                    "Aside 브라우저 창을 찾지 못했습니다. 서버 PC에서 Aside가 실행 중인지 확인해 주세요.".to_string()
                })?
            }
        };

        if info.iconic {
            bring_foreground(info.hwnd);
            std::thread::sleep(std::time::Duration::from_millis(160));
            if let Some(fresh) = find_aside_window() {
                info = fresh;
            }
        }

        let w = info.width;
        let h = info.height;
        if w < 64 || h < 64 {
            return Err("Aside 창 크기가 너무 작거나 최소화 상태입니다.".to_string());
        }

        let q = quality.clamp(40, 92);
        let cap_w = max_width.clamp(640, 2560) as i32;
        let (out_w, out_h) = if w > cap_w {
            let scaled_h = ((h as i64 * cap_w as i64) / (w as i64)).max(64) as i32;
            (cap_w, scaled_h)
        } else {
            (w, h)
        };
        // SAFETY: All Win32 GDI/GDI+/COM resources are verified non-null and released before return.
        unsafe {
            let hdc_win = GetWindowDC(info.hwnd);
            if hdc_win == 0 {
                return Err("GetWindowDC failed for Aside window".to_string());
            }
            let hdc_mem = CreateCompatibleDC(hdc_win);
            if hdc_mem == 0 {
                ReleaseDC(info.hwnd, hdc_win);
                return Err("CreateCompatibleDC failed".to_string());
            }
            let hbmp = CreateCompatibleBitmap(hdc_win, w, h);
            if hbmp == 0 {
                DeleteDC(hdc_mem);
                ReleaseDC(info.hwnd, hdc_win);
                return Err("CreateCompatibleBitmap failed".to_string());
            }
            let old_obj = SelectObject(hdc_mem, hbmp);
            let printed = PrintWindow(info.hwnd, hdc_mem, PW_RENDERFULLCONTENT) != 0;
            if !printed {
                let _ = BitBlt(hdc_mem, 0, 0, w, h, hdc_win, 0, 0, SRCCOPY);
            }

            let encode_hbmp = if out_w != w || out_h != h {
                let hdc_scaled = CreateCompatibleDC(hdc_win);
                let hbmp_scaled = if hdc_scaled != 0 {
                    CreateCompatibleBitmap(hdc_win, out_w, out_h)
                } else {
                    0
                };
                if hdc_scaled != 0 && hbmp_scaled != 0 {
                    let old_s = SelectObject(hdc_scaled, hbmp_scaled);
                    SetStretchBltMode(hdc_scaled, 4); // HALFTONE
                    let _ =
                        StretchBlt(hdc_scaled, 0, 0, out_w, out_h, hdc_mem, 0, 0, w, h, SRCCOPY);
                    SelectObject(hdc_scaled, old_s);
                    DeleteDC(hdc_scaled);
                    SelectObject(hdc_mem, old_obj);
                    DeleteObject(hbmp);
                    hbmp_scaled
                } else {
                    if hdc_scaled != 0 {
                        DeleteDC(hdc_scaled);
                    }
                    SelectObject(hdc_mem, old_obj);
                    hbmp
                }
            } else {
                SelectObject(hdc_mem, old_obj);
                hbmp
            };

            let mut gp_bitmap: *mut c_void = std::ptr::null_mut();
            let st_bmp = GdipCreateBitmapFromHBITMAP(encode_hbmp, 0, &mut gp_bitmap);
            DeleteObject(encode_hbmp);
            DeleteDC(hdc_mem);
            ReleaseDC(info.hwnd, hdc_win);
            if st_bmp != 0 || gp_bitmap.is_null() {
                return Err(format!(
                    "GdipCreateBitmapFromHBITMAP failed (status={st_bmp})"
                ));
            }

            let mut istream: *mut c_void = std::ptr::null_mut();
            let hr_stream = CreateStreamOnHGlobal(0, 1, &mut istream);
            if hr_stream != 0 || istream.is_null() {
                GdipDisposeImage(gp_bitmap);
                return Err(format!("CreateStreamOnHGlobal failed (hr={hr_stream})"));
            }

            let params = EncoderParameters {
                count: 1,
                parameter: [EncoderParameter {
                    guid: ENCODER_QUALITY,
                    number_of_values: 1,
                    value_type: 4, // EncoderParameterValueTypeLong
                    value: &q as *const u32,
                }],
            };
            let st_save = GdipSaveImageToStream(gp_bitmap, istream, &CLSID_JPEG, &params);
            GdipDisposeImage(gp_bitmap);

            let mut result_bytes = Vec::new();
            let mut save_err: Option<String> = None;
            if st_save == 0 {
                let mut hglobal: Handle = 0;
                if GetHGlobalFromStream(istream, &mut hglobal) == 0 && hglobal != 0 {
                    let size = GlobalSize(hglobal);
                    let ptr = GlobalLock(hglobal);
                    if !ptr.is_null() && size > 0 {
                        result_bytes.extend_from_slice(std::slice::from_raw_parts(ptr, size));
                        GlobalUnlock(hglobal);
                        if let Some(eoi) = result_bytes.windows(2).rposition(|w| w == [0xFF, 0xD9])
                        {
                            result_bytes.truncate(eoi + 2);
                        }
                    } else {
                        save_err = Some("GlobalLock returned null for JPEG buffer".to_string());
                    }
                } else {
                    save_err = Some("GetHGlobalFromStream failed".to_string());
                }
            } else {
                save_err = Some(format!("GdipSaveImageToStream failed (status={st_save})"));
            }

            // Release COM IStream (IUnknown::Release is vtable slot 2).
            let vtbl = *(istream as *const *const usize);
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtbl.add(2));
            release(istream);

            if let Some(err) = save_err {
                return Err(err);
            }
            Ok(CapturedFrame {
                jpeg: result_bytes,
                info,
            })
        }
    }

    fn send_inputs(inputs: &[Input]) {
        if inputs.is_empty() {
            return;
        }
        unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<Input>() as i32,
            );
        }
    }

    fn key_input(vk: u16, flags: u32) -> Input {
        Input {
            r#type: INPUT_KEYBOARD,
            u: InputUnion {
                ki: KeybdInput {
                    w_vk: vk,
                    w_scan: 0,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        }
    }

    fn mouse_input(flags: u32, mouse_data: u32) -> Input {
        Input {
            r#type: INPUT_MOUSE,
            u: InputUnion {
                mi: MouseInput {
                    dx: 0,
                    dy: 0,
                    mouse_data,
                    dw_flags: flags,
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        }
    }

    fn vk_for_key_name(name: &str) -> Option<(Option<u16>, u16)> {
        if let Some(rest) = name
            .strip_prefix("ControlOrMeta+")
            .or_else(|| name.strip_prefix("Ctrl+"))
        {
            let ch = rest.chars().next()?.to_ascii_uppercase();
            if ch.is_ascii_alphanumeric() {
                return Some((Some(0x11), ch as u16)); // VK_CONTROL
            }
            return None;
        }
        if let Some(rest) = name.strip_prefix("Alt+") {
            let vk = match rest {
                "ArrowLeft" => 0x25,
                "ArrowRight" => 0x27,
                _ => return None,
            };
            return Some((Some(0x12), vk)); // VK_MENU
        }
        let vk = match name {
            "Enter" => 0x0D,
            "Tab" => 0x09,
            "Backspace" => 0x08,
            "Escape" => 0x1B,
            "Delete" => 0x2E,
            "Space" | " " => 0x20,
            "ArrowLeft" => 0x25,
            "ArrowUp" => 0x26,
            "ArrowRight" => 0x27,
            "ArrowDown" => 0x28,
            "Home" => 0x24,
            "End" => 0x23,
            "PageUp" => 0x21,
            "PageDown" => 0x22,
            "F5" => 0x74,
            _ => return None,
        };
        Some((None, vk))
    }

    pub fn perform_action(
        action_type: &str,
        x: Option<i32>,
        y: Option<i32>,
        delta_y: Option<i32>,
        text: Option<&str>,
        key: Option<&str>,
        url: Option<&str>,
    ) -> Result<AsideWindowInfo, String> {
        let _guard = input_lock()
            .lock()
            .map_err(|_| "aside input lock poisoned".to_string())?;

        if action_type == "launch" || action_type == "goto" {
            let target_url = url.map(str::trim).filter(|s| !s.is_empty());
            if action_type == "goto" {
                let raw_u = target_url.ok_or_else(|| "이동할 주소가 비어 있습니다.".to_string())?;
                let normalized = if raw_u.starts_with("http://") || raw_u.starts_with("https://") {
                    raw_u.to_string()
                } else {
                    format!("https://{raw_u}")
                };
                if normalized.chars().any(char::is_control) || normalized.len() > 2048 {
                    return Err("허용되지 않는 웹 주소입니다.".to_string());
                }
                launch_aside(Some(&normalized))?;
                std::thread::sleep(std::time::Duration::from_millis(220));
                if let Some(w) = find_aside_window() {
                    bring_foreground(w.hwnd);
                    return Ok(w);
                }
            } else {
                if find_aside_window().is_none() {
                    launch_aside(target_url)?;
                    std::thread::sleep(std::time::Duration::from_millis(350));
                }
            }
        }

        let mut info = find_aside_window().ok_or_else(|| {
            "Aside 창을 찾지 못했습니다. '어사이드 실행'을 눌러 먼저 켜 주세요.".to_string()
        })?;
        let already_fg = unsafe { GetForegroundWindow() == info.hwnd } && !info.iconic;
        if !already_fg {
            bring_foreground(info.hwnd);
            if info.iconic {
                std::thread::sleep(std::time::Duration::from_millis(120));
                if let Some(fresh) = find_aside_window() {
                    info = fresh;
                }
            }
        }

        match action_type {
            "focus" | "launch" | "goto" => {}
            "click" | "dblclick" | "rclick" => {
                let rx = x.unwrap_or(0).clamp(0, info.width.saturating_sub(1));
                let ry = y.unwrap_or(0).clamp(0, info.height.saturating_sub(1));
                let sx = info.left + rx;
                let sy = info.top + ry;
                unsafe {
                    SetCursorPos(sx, sy);
                }
                if !already_fg {
                    std::thread::sleep(std::time::Duration::from_millis(12));
                }
                match action_type {
                    "click" => send_inputs(&[
                        mouse_input(MOUSEEVENTF_LEFTDOWN, 0),
                        mouse_input(MOUSEEVENTF_LEFTUP, 0),
                    ]),
                    "dblclick" => send_inputs(&[
                        mouse_input(MOUSEEVENTF_LEFTDOWN, 0),
                        mouse_input(MOUSEEVENTF_LEFTUP, 0),
                        mouse_input(MOUSEEVENTF_LEFTDOWN, 0),
                        mouse_input(MOUSEEVENTF_LEFTUP, 0),
                    ]),
                    "rclick" => send_inputs(&[
                        mouse_input(MOUSEEVENTF_RIGHTDOWN, 0),
                        mouse_input(MOUSEEVENTF_RIGHTUP, 0),
                    ]),
                    _ => {}
                }
            }
            "wheel" => {
                let rx = x
                    .unwrap_or(info.width / 2)
                    .clamp(0, info.width.saturating_sub(1));
                let ry = y
                    .unwrap_or(info.height / 2)
                    .clamp(0, info.height.saturating_sub(1));
                unsafe {
                    SetCursorPos(info.left + rx, info.top + ry);
                }
                let dy = delta_y.unwrap_or(0).clamp(-1200, 1200);
                // Convert browser deltaY (positive = scroll down) into Win32 WHEEL_DELTA units.
                let notches = ((-dy) * 120 / 100).clamp(-1200, 1200);
                if notches != 0 {
                    send_inputs(&[mouse_input(MOUSEEVENTF_WHEEL, notches as u32)]);
                }
            }
            "type" => {
                let s = text.unwrap_or("");
                if !s.is_empty() {
                    let mut batch = Vec::with_capacity(s.len() * 2);
                    for unit in s.encode_utf16() {
                        batch.push(Input {
                            r#type: INPUT_KEYBOARD,
                            u: InputUnion {
                                ki: KeybdInput {
                                    w_vk: 0,
                                    w_scan: unit,
                                    dw_flags: KEYEVENTF_UNICODE,
                                    time: 0,
                                    dw_extra_info: 0,
                                },
                            },
                        });
                        batch.push(Input {
                            r#type: INPUT_KEYBOARD,
                            u: InputUnion {
                                ki: KeybdInput {
                                    w_vk: 0,
                                    w_scan: unit,
                                    dw_flags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                                    time: 0,
                                    dw_extra_info: 0,
                                },
                            },
                        });
                    }
                    send_inputs(&batch);
                }
            }
            "key" => {
                let k = key.unwrap_or("").trim();
                let (modifier, vk) = vk_for_key_name(k)
                    .ok_or_else(|| format!("지원하지 않는 키 입력입니다: {k}"))?;
                let mut seq = Vec::with_capacity(4);
                if let Some(m) = modifier {
                    seq.push(key_input(m, 0));
                }
                seq.push(key_input(vk, 0));
                seq.push(key_input(vk, KEYEVENTF_KEYUP));
                if let Some(m) = modifier {
                    seq.push(key_input(m, KEYEVENTF_KEYUP));
                }
                send_inputs(&seq);
            }
            other => return Err(format!("지원하지 않는 어사이드 동작입니다: {other}")),
        }

        notify_frame_changed();
        Ok(info)
    }
}

#[cfg(not(target_os = "windows"))]
mod win_aside_remote {
    use serde::Serialize;

    #[derive(Debug, Clone, Serialize)]
    pub struct AsideWindowInfo {
        pub hwnd: isize,
        pub pid: u32,
        pub title: String,
        pub left: i32,
        pub top: i32,
        pub width: i32,
        pub height: i32,
        pub iconic: bool,
    }

    pub struct CapturedFrame {
        pub jpeg: Vec<u8>,
        pub info: AsideWindowInfo,
    }

    pub fn notify_frame_changed() {}
    pub fn wait_frame_tick(_last_seq: &mut u64, timeout: std::time::Duration) {
        std::thread::sleep(timeout);
    }
    pub fn find_aside_window() -> Option<AsideWindowInfo> {
        None
    }
    pub fn capture_aside_jpeg(_quality: u32, _max_width: u32) -> Result<CapturedFrame, String> {
        Err("Windows 환경에서만 지원됩니다.".to_string())
    }
    pub fn perform_action(
        _action_type: &str,
        _x: Option<i32>,
        _y: Option<i32>,
        _delta_y: Option<i32>,
        _text: Option<&str>,
        _key: Option<&str>,
        _url: Option<&str>,
    ) -> Result<AsideWindowInfo, String> {
        Err("Windows 환경에서만 지원됩니다.".to_string())
    }
}

#[derive(Debug, Default, Deserialize)]
struct AsideActionBody {
    #[serde(default, rename = "type")]
    action_type: String,
    #[serde(default)]
    x: Option<i32>,
    #[serde(default)]
    y: Option<i32>,
    #[serde(default, rename = "deltaY")]
    delta_y: Option<i32>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

fn percent_encode_header(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.as_bytes() {
        let ch = *b as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn fast_frame_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let step = (bytes.len() / 256).max(1);
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
        i += step;
    }
    h ^ (bytes.len() as u64)
}

/// Handles `/api/v1/aside/*` directly before opening SQLite so live MJPEG streaming and mouse/key
/// actions have near-zero server overhead.
fn handle_aside_direct_connection(
    stream: &mut TcpStream,
    req: &HttpRequest,
    authorized: bool,
) -> CoreResult<bool> {
    let (path, query) = req.path.split_once('?').unwrap_or((req.path.as_str(), ""));
    if !path.starts_with("/api/v1/aside/") {
        return Ok(false);
    }
    if !authorized {
        write_http_response(
            stream,
            &HttpResponse::error(401, "missing or invalid bearer token"),
        )?;
        return Ok(true);
    }
    if req.method == "GET" && path == "/api/v1/aside/stream" {
        let quality = query_param(query, "quality")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(62);
        let max_w = query_param(query, "max_w")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(1280);
        let _ = stream.set_nodelay(true);
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(5)));
        let head = "HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=asideframe\r\nCache-Control: no-cache, no-store, must-revalidate\r\nPragma: no-cache\r\nX-Accel-Buffering: no\r\nConnection: close\r\n\r\n";
        if stream.write_all(head.as_bytes()).is_err() || stream.flush().is_err() {
            return Ok(true);
        }
        let mut last_hash: u64 = 0;
        let mut idle_skips: u32 = 0;
        let mut wake_seq: u64 = 0;
        for _ in 0..18000 {
            match win_aside_remote::capture_aside_jpeg(quality, max_w) {
                Ok(frame) => {
                    let hash = fast_frame_hash(&frame.jpeg);
                    if hash != last_hash || idle_skips >= 15 {
                        last_hash = hash;
                        idle_skips = 0;
                        let part = format!(
                            "--asideframe\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                            frame.jpeg.len()
                        );
                        if stream.write_all(part.as_bytes()).is_err()
                            || stream.write_all(&frame.jpeg).is_err()
                            || stream.write_all(b"\r\n").is_err()
                            || stream.flush().is_err()
                        {
                            break;
                        }
                    } else {
                        idle_skips += 1;
                    }
                }
                Err(_) => {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
            }
            win_aside_remote::wait_frame_tick(&mut wake_seq, std::time::Duration::from_millis(90));
        }
        return Ok(true);
    }
    let resp = handle_aside_remote_route(req, path, query);
    write_http_response(stream, &resp)?;
    Ok(true)
}

fn handle_aside_remote_route(req: &HttpRequest, path: &str, query: &str) -> HttpResponse {
    match (req.method.as_str(), path) {
        ("GET", "/api/v1/aside/status") => {
            let queue = autopilot::aside_queue_status();
            match win_aside_remote::find_aside_window() {
                Some(info) => HttpResponse::json(
                    200,
                    &json!({ "ok": true, "running": true, "window": info, "queue": queue }),
                ),
                None => HttpResponse::json(
                    200,
                    &json!({ "ok": true, "running": false, "window": null, "queue": queue }),
                ),
            }
        }
        ("GET", "/api/v1/aside/frame") => {
            let quality = query_param(query, "quality")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(64);
            let max_w = query_param(query, "max_w")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(1280);
            match win_aside_remote::capture_aside_jpeg(quality, max_w) {
                Ok(frame) => HttpResponse {
                    status: 200,
                    content_type: "image/jpeg",
                    body: frame.jpeg,
                    extra_headers: vec![
                        ("Cache-Control".to_string(), "no-store".to_string()),
                        ("X-Aside-Hwnd".to_string(), frame.info.hwnd.to_string()),
                        ("X-Aside-Width".to_string(), frame.info.width.to_string()),
                        ("X-Aside-Height".to_string(), frame.info.height.to_string()),
                        (
                            "X-Aside-Title".to_string(),
                            percent_encode_header(&frame.info.title),
                        ),
                    ],
                },
                Err(msg) => HttpResponse::error(503, msg),
            }
        }
        ("POST", "/api/v1/aside/action") => {
            let parsed: AsideActionBody = if req.body.is_empty() {
                AsideActionBody::default()
            } else {
                match serde_json::from_slice(&req.body) {
                    Ok(v) => v,
                    Err(err) => {
                        return HttpResponse::error(400, format!("잘못된 요청 형식입니다: {err}"));
                    }
                }
            };
            match win_aside_remote::perform_action(
                parsed.action_type.trim(),
                parsed.x,
                parsed.y,
                parsed.delta_y,
                parsed.text.as_deref(),
                parsed.key.as_deref(),
                parsed.url.as_deref(),
            ) {
                Ok(info) => HttpResponse::json(200, &json!({ "ok": true, "window": info })),
                Err(msg) => HttpResponse::error(400, msg),
            }
        }
        _ => HttpResponse::error(404, format!("unknown aside route: {path}")),
    }
}

#[derive(Debug, Deserialize, Default)]
struct LocalExecBody {
    #[serde(default)]
    command: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    timeout_sec: Option<u64>,
    /// When true, starts asynchronously and returns `job_id` immediately so long builds/runs
    /// never hit Cloudflare Tunnel's 100s HTTP timeout.
    #[serde(default)]
    r#async: bool,
}

#[derive(Debug, Clone)]
struct LocalExecJobState {
    job_id: String,
    cwd: String,
    status: String, // "running" | "done"
    ok: bool,
    exit_code: i32,
    timed_out: bool,
    cancelled: bool,
    started_at: std::time::Instant,
    duration_ms: u64,
    output: String,
    pid: Option<u32>,
}

fn local_exec_jobs() -> &'static std::sync::Mutex<HashMap<String, LocalExecJobState>> {
    static JOBS: std::sync::OnceLock<std::sync::Mutex<HashMap<String, LocalExecJobState>>> =
        std::sync::OnceLock::new();
    JOBS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn append_job_output(job_id: &str, chunk: &str) {
    if chunk.is_empty() {
        return;
    }
    if let Ok(mut map) = local_exec_jobs().lock() {
        if let Some(job) = map.get_mut(job_id) {
            job.output.push_str(chunk);
            if job.output.len() > LOCAL_EXEC_MAX_OUTPUT_CHARS * 2 {
                let keep_from = job
                    .output
                    .char_indices()
                    .rev()
                    .nth(LOCAL_EXEC_MAX_OUTPUT_CHARS)
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                job.output = format!("... [앞부분 생략]\n{}", &job.output[keep_from..]);
            }
        }
    }
}

fn handle_local_exec_dispatch(
    req: &HttpRequest,
    path: &str,
    query: &str,
    db_path: &std::path::Path,
) -> HttpResponse {
    match (req.method.as_str(), path) {
        ("POST", "/api/v1/local/exec") => handle_local_exec_route(req, db_path),
        ("GET", "/api/v1/local/exec/status") => {
            let job_id = query_param(query, "id").unwrap_or_default();
            if job_id.is_empty() {
                return HttpResponse::error(400, "missing id");
            }
            let Ok(map) = local_exec_jobs().lock() else {
                return HttpResponse::error(500, "job table lock failed");
            };
            let Some(job) = map.get(&job_id) else {
                return HttpResponse::error(404, "실행 작업을 찾을 수 없습니다.");
            };
            let duration_ms = if job.status == "running" {
                job.started_at.elapsed().as_millis() as u64
            } else {
                job.duration_ms
            };
            let safe_out = clip_local_exec_text(&job.output, LOCAL_EXEC_MAX_OUTPUT_CHARS);
            HttpResponse::json(
                200,
                &json!({
                    "job_id": job.job_id,
                    "status": job.status,
                    "ok": job.ok,
                    "exit_code": job.exit_code,
                    "timed_out": job.timed_out,
                    "cancelled": job.cancelled,
                    "duration_ms": duration_ms,
                    "cwd": job.cwd,
                    "output": if safe_out.is_empty() && job.status != "running" { "(출력 없음)".to_string() } else { safe_out },
                }),
            )
        }
        ("POST", "/api/v1/local/exec/kill") => {
            let job_id = query_param(query, "id").unwrap_or_default();
            if job_id.is_empty() {
                return HttpResponse::error(400, "missing id");
            }
            let pid_to_kill = {
                let Ok(mut map) = local_exec_jobs().lock() else {
                    return HttpResponse::error(500, "job table lock failed");
                };
                let Some(job) = map.get_mut(&job_id) else {
                    return HttpResponse::error(404, "실행 작업을 찾을 수 없습니다.");
                };
                job.cancelled = true;
                job.pid
            };
            if let Some(pid) = pid_to_kill {
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("taskkill")
                        .args(["/PID", &pid.to_string(), "/T", "/F"])
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status();
                }
                #[cfg(not(windows))]
                {
                    let _ = std::process::Command::new("kill")
                        .args(["-9", &pid.to_string()])
                        .status();
                }
            }
            HttpResponse::json(200, &json!({ "ok": true, "job_id": job_id }))
        }
        _ => HttpResponse::error(404, format!("unknown local exec route: {path}")),
    }
}

const LOCAL_EXEC_MAX_COMMAND_CHARS: usize = 32_000;
const LOCAL_EXEC_MAX_OUTPUT_CHARS: usize = 24_000;

fn is_catastrophic_local_command(command: &str) -> Option<&'static str> {
    let lower = command.to_ascii_lowercase();
    let checks: [(&str, &str); 6] = [
        (
            "format-volume",
            "디스크 포맷 명령(Format-Volume)은 안전상 차단됩니다.",
        ),
        (
            "clear-disk",
            "디스크 초기화 명령(Clear-Disk)은 안전상 차단됩니다.",
        ),
        (
            "rm -rf /",
            "루트 전체 삭제 명령(rm -rf /)은 안전상 차단됩니다.",
        ),
        (
            "git push --force",
            "원격 강제 푸시(git push --force)는 1클릭 실행에서 차단됩니다.",
        ),
        (
            "git push -f",
            "원격 강제 푸시(git push -f)는 1클릭 실행에서 차단됩니다.",
        ),
        (
            "drop database",
            "데이터베이스 삭제 명령(DROP DATABASE)은 안전상 차단됩니다.",
        ),
    ];
    for (needle, reason) in checks {
        if lower.contains(needle) {
            return Some(reason);
        }
    }
    None
}

fn clip_local_exec_text(raw: &str, max_chars: usize) -> String {
    let redacted = crate::providers::redact_secrets_in_text(raw).unwrap_or_else(|| raw.to_string());
    let trimmed = redacted.trim_end();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let clipped: String = trimmed.chars().take(max_chars).collect();
    format!("{clipped}\n... [출력이 길어 뒷부분을 줄였습니다]")
}

fn handle_local_exec_direct(
    req: &HttpRequest,
    db_path: &std::path::Path,
    authorized: bool,
) -> Option<HttpResponse> {
    let (path, query) = req.path.split_once('?').unwrap_or((req.path.as_str(), ""));
    if !path.starts_with("/api/v1/local/exec") {
        return None;
    }
    if !authorized {
        return Some(HttpResponse::error(401, "missing or invalid bearer token"));
    }
    Some(handle_local_exec_dispatch(req, path, query, db_path))
}

fn resolve_local_exec_cwd(
    cwd_override: Option<&str>,
    project_id: Option<&str>,
    db_path: &std::path::Path,
) -> std::path::PathBuf {
    if let Some(raw) = cwd_override.map(str::trim).filter(|s| !s.is_empty()) {
        let p = std::path::PathBuf::from(raw);
        if p.is_dir() {
            return p;
        }
    }
    if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(ledger) = Ledger::open(db_path) {
            if let Ok(Some(proj)) = ledger.get_project(pid) {
                let p = std::path::PathBuf::from(proj.repository_root);
                if p.is_dir() {
                    return p;
                }
            }
        }
    }
    if let Some(parent) = db_path.parent().and_then(|p| p.parent()) {
        if parent.is_dir() {
            return parent.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
}

struct TempScriptGuard(std::path::PathBuf);
impl Drop for TempScriptGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn handle_local_exec_route(req: &HttpRequest, db_path: &std::path::Path) -> HttpResponse {
    let parsed: LocalExecBody = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(err) => return HttpResponse::error(400, format!("잘못된 요청 형식입니다: {err}")),
    };
    let command = parsed.command.trim();
    if command.is_empty() {
        return HttpResponse::error(400, "실행할 명령이 비어 있습니다.");
    }
    if command.chars().count() > LOCAL_EXEC_MAX_COMMAND_CHARS {
        return HttpResponse::error(400, "명령 길이가 허용 한도(32,000자)를 초과했습니다.");
    }
    if command.contains("[REDACTED]") {
        return HttpResponse::error(
            400,
            "명령 안에 가림 처리([REDACTED])된 항목이 있어 그대로 실행할 수 없습니다. 엘빈에게 '.env 파일을 직접 읽어 실행하는 1클릭 명령으로 다시 작성해 줘'라고 요청해 주세요.",
        );
    }
    if let Some(reason) = is_catastrophic_local_command(command) {
        return HttpResponse::error(403, reason);
    }

    let cwd = resolve_local_exec_cwd(parsed.cwd.as_deref(), parsed.project_id.as_deref(), db_path);
    let timeout_secs = parsed.timeout_sec.unwrap_or(300).clamp(5, 600);
    let started = std::time::Instant::now();

    if parsed.r#async {
        let job_id = format!("lexec_{}", uuid::Uuid::new_v4().simple());
        let cwd_str = cwd.display().to_string();
        let cmd_owned = command.to_string();
        if let Ok(mut map) = local_exec_jobs().lock() {
            // Keep memory bounded: prune completed jobs if over 40 entries
            if map.len() > 40 {
                let done_keys: Vec<String> = map
                    .iter()
                    .filter(|(_, v)| v.status != "running")
                    .map(|(k, _)| k.clone())
                    .take(20)
                    .collect();
                for k in done_keys {
                    map.remove(&k);
                }
            }
            map.insert(
                job_id.clone(),
                LocalExecJobState {
                    job_id: job_id.clone(),
                    cwd: cwd_str.clone(),
                    status: "running".to_string(),
                    ok: false,
                    exit_code: -1,
                    timed_out: false,
                    cancelled: false,
                    started_at: started,
                    duration_ms: 0,
                    output: String::new(),
                    pid: None,
                },
            );
        }
        let job_id_bg = job_id.clone();
        let cwd_bg = cwd.clone();
        std::thread::spawn(move || {
            run_local_exec_job_bg(&job_id_bg, &cmd_owned, &cwd_bg, timeout_secs);
        });
        return HttpResponse::json(
            200,
            &json!({
                "ok": true,
                "async": true,
                "job_id": job_id,
                "status": "running",
                "cwd": cwd_str,
            }),
        );
    }

    let (mut child, _guard) = if cfg!(windows) {
        let tmp_path = std::env::temp_dir().join(format!(
            "v2_local_exec_{}.ps1",
            uuid::Uuid::new_v4().simple()
        ));
        let script_text = format!(
            "\u{FEFF}[Console]::InputEncoding = [System.Text.Encoding]::UTF8\r\n\
             [Console]::OutputEncoding = [System.Text.Encoding]::UTF8\r\n\
             $OutputEncoding = [System.Text.Encoding]::UTF8\r\n\
             $ErrorActionPreference = 'Continue'\r\n\
             {}\r\n",
            command
        );
        if let Err(err) = std::fs::write(&tmp_path, script_text.as_bytes()) {
            return HttpResponse::error(500, format!("임시 실행 스크립트 생성 실패: {err}"));
        }
        let guard = TempScriptGuard(tmp_path.clone());
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&tmp_path)
        .current_dir(&cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
        match cmd.spawn() {
            Ok(ch) => (ch, Some(guard)),
            Err(err) => return HttpResponse::error(500, format!("PowerShell 실행 실패: {err}")),
        }
    } else {
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", command])
            .current_dir(&cwd)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        match cmd.spawn() {
            Ok(ch) => (ch, None),
            Err(err) => return HttpResponse::error(500, format!("Shell 실행 실패: {err}")),
        }
    };

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_handle = std::thread::spawn(move || -> String {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let stderr_handle = std::thread::spawn(move || -> String {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = started + std::time::Duration::from_secs(timeout_secs);
    let mut timed_out = false;
    let exit_code: i32 = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(1),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break 124;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => break 1,
        }
    };

    let raw_stdout = stdout_handle.join().unwrap_or_default();
    let raw_stderr = stderr_handle.join().unwrap_or_default();
    let stdout = clip_local_exec_text(&raw_stdout, LOCAL_EXEC_MAX_OUTPUT_CHARS);
    let stderr = clip_local_exec_text(&raw_stderr, LOCAL_EXEC_MAX_OUTPUT_CHARS);
    let combined = match (stdout.is_empty(), stderr.is_empty()) {
        (false, false) => format!("{stdout}\n\n[stderr]\n{stderr}"),
        (false, true) => stdout.clone(),
        (true, false) => stderr.clone(),
        (true, true) => "(출력 없음)".to_string(),
    };
    let output = clip_local_exec_text(&combined, LOCAL_EXEC_MAX_OUTPUT_CHARS);
    let duration_ms = started.elapsed().as_millis() as u64;

    HttpResponse::json(
        200,
        &json!({
            "ok": !timed_out && exit_code == 0,
            "exit_code": exit_code,
            "timed_out": timed_out,
            "duration_ms": duration_ms,
            "cwd": cwd.display().to_string(),
            "stdout": stdout,
            "stderr": stderr,
            "output": output,
        }),
    )
}

fn run_local_exec_job_bg(job_id: &str, command: &str, cwd: &std::path::Path, timeout_secs: u64) {
    let started = std::time::Instant::now();
    let finish = |ok: bool, exit_code: i32, timed_out: bool, err_note: Option<String>| {
        if let Ok(mut map) = local_exec_jobs().lock() {
            if let Some(job) = map.get_mut(job_id) {
                if let Some(note) = err_note {
                    if !job.output.is_empty() {
                        job.output.push('\n');
                    }
                    job.output.push_str(&note);
                }
                job.status = "done".to_string();
                job.ok = ok && !job.cancelled;
                job.exit_code = exit_code;
                job.timed_out = timed_out;
                job.duration_ms = started.elapsed().as_millis() as u64;
                job.pid = None;
            }
        }
    };

    let (mut child, _guard) = if cfg!(windows) {
        let tmp_path = std::env::temp_dir().join(format!(
            "v2_local_exec_{}.ps1",
            uuid::Uuid::new_v4().simple()
        ));
        let script_text = format!(
            "\u{FEFF}[Console]::InputEncoding = [System.Text.Encoding]::UTF8\r\n\
             [Console]::OutputEncoding = [System.Text.Encoding]::UTF8\r\n\
             $OutputEncoding = [System.Text.Encoding]::UTF8\r\n\
             $ErrorActionPreference = 'Continue'\r\n\
             {}\r\n",
            command
        );
        if let Err(err) = std::fs::write(&tmp_path, script_text.as_bytes()) {
            finish(
                false,
                1,
                false,
                Some(format!("임시 스크립트 생성 실패: {err}")),
            );
            return;
        }
        let guard = TempScriptGuard(tmp_path.clone());
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&tmp_path)
        .current_dir(cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
        match cmd.spawn() {
            Ok(ch) => (ch, Some(guard)),
            Err(err) => {
                finish(
                    false,
                    1,
                    false,
                    Some(format!("PowerShell 실행 실패: {err}")),
                );
                return;
            }
        }
    } else {
        let mut cmd = std::process::Command::new("sh");
        cmd.args(["-c", command])
            .current_dir(cwd)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        match cmd.spawn() {
            Ok(ch) => (ch, None),
            Err(err) => {
                finish(false, 1, false, Some(format!("Shell 실행 실패: {err}")));
                return;
            }
        }
    };

    let child_pid = child.id();
    if let Ok(mut map) = local_exec_jobs().lock() {
        if let Some(job) = map.get_mut(job_id) {
            job.pid = Some(child_pid);
        }
    }

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let jid_out = job_id.to_string();
    let stdout_handle = std::thread::spawn(move || {
        use std::io::Read;
        if let Some(mut r) = stdout_pipe {
            let mut buf = [0u8; 2048];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&buf[..n]);
                append_job_output(&jid_out, &text);
            }
        }
    });
    let jid_err = job_id.to_string();
    let stderr_handle = std::thread::spawn(move || {
        use std::io::Read;
        if let Some(mut r) = stderr_pipe {
            let mut buf = [0u8; 2048];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&buf[..n]);
                append_job_output(&jid_err, &text);
            }
        }
    });

    let deadline = started + std::time::Duration::from_secs(timeout_secs);
    let mut timed_out = false;
    let exit_code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(1),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    timed_out = true;
                    #[cfg(windows)]
                    {
                        let _ = std::process::Command::new("taskkill")
                            .args(["/PID", &child_pid.to_string(), "/T", "/F"])
                            .stdin(std::process::Stdio::null())
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .status();
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    break 124;
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
            Err(_) => break 1,
        }
    };

    let _ = stdout_handle.join();
    let _ = stderr_handle.join();
    let timeout_note = if timed_out {
        Some(format!(
            "[시간 초과: {timeout_secs}초가 지나 작업을 안전하게 종료했습니다]"
        ))
    } else {
        None
    };
    finish(
        !timed_out && exit_code == 0,
        exit_code,
        timed_out,
        timeout_note,
    );
}

const LOGIN_RATE_LIMIT_WINDOW_SECS: u64 = 300;
const LOGIN_RATE_LIMIT_MAX_FAILURES: usize = 10;

fn login_rate_limit_table() -> &'static std::sync::Mutex<HashMap<String, Vec<u64>>> {
    static TABLE: std::sync::OnceLock<std::sync::Mutex<HashMap<String, Vec<u64>>>> =
        std::sync::OnceLock::new();
    TABLE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn login_client_key(req: &HttpRequest) -> String {
    for header in ["cf-connecting-ip", "x-forwarded-for", "x-real-ip"] {
        if let Some(raw) = req.headers.get(header) {
            if let Some(first) = raw
                .split(',')
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return first.to_string();
            }
        }
    }
    "direct".to_string()
}

fn check_login_rate_limited(client_key: &str, now_secs: u64) -> Option<u64> {
    let mut guard = login_rate_limit_table().lock().ok()?;
    let entries = guard.entry(client_key.to_string()).or_default();
    let cutoff = now_secs.saturating_sub(LOGIN_RATE_LIMIT_WINDOW_SECS);
    entries.retain(|ts| *ts >= cutoff);
    if entries.len() >= LOGIN_RATE_LIMIT_MAX_FAILURES {
        let oldest = entries.first().copied().unwrap_or(now_secs);
        let retry_after = oldest
            .saturating_add(LOGIN_RATE_LIMIT_WINDOW_SECS)
            .saturating_sub(now_secs)
            .max(1);
        return Some(retry_after);
    }
    None
}

fn record_login_failure(client_key: &str, now_secs: u64) {
    if let Ok(mut guard) = login_rate_limit_table().lock() {
        let cutoff = now_secs.saturating_sub(LOGIN_RATE_LIMIT_WINDOW_SECS);
        let entries = guard.entry(client_key.to_string()).or_default();
        entries.retain(|ts| *ts >= cutoff);
        entries.push(now_secs);
    }
}

fn clear_login_failures(client_key: &str) {
    if let Ok(mut guard) = login_rate_limit_table().lock() {
        guard.remove(client_key);
    }
}

fn handle_auth_routes(
    req: &HttpRequest,
    path: &str,
    config: &ServerConfig,
    allow_loopback_bypass: bool,
) -> Option<HttpResponse> {
    match (req.method.as_str(), path) {
        ("GET", "/api/v1/auth/status") => {
            let authed = allow_loopback_bypass || is_authorized_with_config(req, config);
            let username = if authed {
                config
                    .admin_username
                    .clone()
                    .or_else(|| allow_loopback_bypass.then(|| "local".to_string()))
            } else {
                None
            };
            Some(HttpResponse::json(
                200,
                &json!({
                    "authenticated": authed,
                    "local_auto_auth": allow_loopback_bypass,
                    "password_login_enabled": config.admin_password_hash.is_some(),
                    "username": username,
                }),
            ))
        }
        ("POST", "/api/v1/auth/login") => {
            let (Some(expected_user), Some(expected_hash)) = (
                config.admin_username.as_deref(),
                config.admin_password_hash.as_ref(),
            ) else {
                return Some(HttpResponse::error(
                    400,
                    "어드민 비밀번호가 아직 설정되지 않았습니다.",
                ));
            };
            let client_key = login_client_key(req);
            let now_secs = now_unix_secs();
            if let Some(retry_after) = check_login_rate_limited(&client_key, now_secs) {
                return Some(
                    HttpResponse::error(
                        429,
                        format!(
                            "로그인 시도가 너무 많습니다. {retry_after}초 뒤에 다시 시도해 주세요."
                        ),
                    )
                    .with_header("Retry-After", retry_after.to_string()),
                );
            }
            let body: LoginBody = match serde_json::from_slice(&req.body) {
                Ok(parsed) => parsed,
                Err(_) => return Some(HttpResponse::error(400, "잘못된 로그인 요청입니다.")),
            };
            let user_ok =
                constant_time_eq(body.username.trim().as_bytes(), expected_user.as_bytes());
            let pass_hash = sha256_bytes(body.password.as_bytes());
            let pass_ok = constant_time_eq(&pass_hash, expected_hash);
            if !(user_ok && pass_ok) {
                record_login_failure(&client_key, now_secs);
                return Some(HttpResponse::error(
                    401,
                    "아이디 또는 비밀번호가 올바르지 않습니다.",
                ));
            }
            clear_login_failures(&client_key);
            let exp_unix = now_secs.saturating_add(SESSION_TTL_SECS);
            let session_val = sign_session_value(&config.session_secret, expected_user, exp_unix);
            let secure_attr = if is_https_request(req) {
                "; Secure"
            } else {
                ""
            };
            let cookie = format!(
                "{SESSION_COOKIE_NAME}={session_val}; Path=/; HttpOnly; SameSite=Lax; Max-Age={SESSION_TTL_SECS}{secure_attr}"
            );
            Some(
                HttpResponse::json(
                    200,
                    &json!({
                        "ok": true,
                        "username": expected_user,
                    }),
                )
                .with_header("Set-Cookie", cookie),
            )
        }
        ("POST", "/api/v1/auth/logout") => {
            let secure_attr = if is_https_request(req) {
                "; Secure"
            } else {
                ""
            };
            let cookie = format!(
                "{SESSION_COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure_attr}"
            );
            Some(HttpResponse::json(200, &json!({ "ok": true })).with_header("Set-Cookie", cookie))
        }
        _ => None,
    }
}

fn is_authorized_with_config(req: &HttpRequest, config: &ServerConfig) -> bool {
    if let Some(auth) = req.headers.get("authorization") {
        if let Some(bearer) = auth.strip_prefix("Bearer ") {
            if constant_time_eq(bearer.trim().as_bytes(), config.api_token.as_bytes()) {
                return true;
            }
        }
    }
    if let Some(custom) = req.headers.get("x-v2-token") {
        if constant_time_eq(custom.trim().as_bytes(), config.api_token.as_bytes()) {
            return true;
        }
    }
    if let Some(cookie_val) = extract_cookie(req, SESSION_COOKIE_NAME) {
        if verify_session_cookie(cookie_val, config) {
            return true;
        }
    }
    false
}

fn dispatch_api(
    ledger: &mut Ledger,
    method: &str,
    path: &str,
    query: &str,
    body: &[u8],
    headers: &HashMap<String, String>,
    db_path: &std::path::Path,
) -> CoreResult<HttpResponse> {
    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (method, segs.as_slice()) {
        ("GET", ["api", "v1", "dashboard"]) => {
            let projects = ledger.list_projects()?;
            let employees: Vec<_> = ledger
                .list_employees()?
                .into_iter()
                .filter(|e| !crate::routines::is_legacy_ghost_employee_id(&e.id))
                .collect();
            let merge_queue = ledger.list_merge_queue(None)?;
            let outbox = ledger.list_telegram_outbox(50)?;
            let handovers = ledger.list_handovers(None)?;
            let acked_tasks: std::collections::HashSet<String> =
                ledger.list_acked_task_ids()?.into_iter().collect();
            let mut blocked_runs = Vec::new();
            let mut total_tasks = 0usize;
            let mut total_runs = 0usize;
            for p in &projects {
                total_tasks += ledger.list_tasks_for_project(&p.id)?.len();
                for r in ledger.list_runs_for_project(&p.id)? {
                    total_runs += 1;
                    if (r.state == "blocked" || r.policy_state == "blocked")
                        && !acked_tasks.contains(&r.task_id)
                    {
                        blocked_runs.push(r);
                    }
                }
            }
            let pending_outbox_count = outbox
                .iter()
                .filter(|o| o.status == "pending_approval")
                .count();
            let pending_handovers_count = handovers
                .iter()
                .filter(|h| h.status == "pending_acceptance")
                .count();
            let pending_model_proposals_count = ledger.count_pending_model_change_proposals()?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "default_concept": "shiganshina",
                    "projects": projects,
                    "employee_count": employees.len(),
                    "task_count": total_tasks,
                    "run_count": total_runs,
                    "merge_queue_count": merge_queue.len(),
                    "pending_outbox_count": pending_outbox_count,
                    "pending_handovers_count": pending_handovers_count,
                    "pending_model_proposals_count": pending_model_proposals_count,
                    "blocked_runs": blocked_runs
                }),
            ))
        }
        ("GET", ["api", "v1", "stage"]) => {
            let projects = ledger.list_projects()?;
            let employees: Vec<_> = ledger
                .list_employees()?
                .into_iter()
                .filter(|e| !crate::routines::is_legacy_ghost_employee_id(&e.id))
                .collect();
            let assignments = ledger.list_project_assignments(None)?;
            let merge_queue = ledger.list_merge_queue(None)?;
            let outbox = ledger.list_telegram_outbox(50)?;
            let handovers = ledger.list_handovers(None)?;
            let acked_task_ids = ledger.list_acked_task_ids()?;
            let acked_tasks: std::collections::HashSet<&str> =
                acked_task_ids.iter().map(String::as_str).collect();
            let mut blocked_runs = Vec::new();
            let mut total_tasks = 0usize;
            let mut total_runs = 0usize;
            let mut tasks_by_project = serde_json::Map::with_capacity(projects.len());
            let mut runs_by_project = serde_json::Map::with_capacity(projects.len());
            let mut active_run_details = serde_json::Map::new();
            for p in &projects {
                let tasks = ledger.list_tasks_for_project(&p.id)?;
                let runs = ledger.list_runs_for_project(&p.id)?;
                total_tasks += tasks.len();
                total_runs += runs.len();
                for r in &runs {
                    if (r.state == "blocked" || r.policy_state == "blocked")
                        && !acked_tasks.contains(r.task_id.as_str())
                    {
                        blocked_runs.push(r.clone());
                    }
                    if r.state == "queued" || r.state == "running" {
                        let artifacts = ledger.list_artifacts_for_run(&r.id)?;
                        let reviews = ledger.list_reviews_for_run(&r.id)?;
                        let tool_executions = ledger.list_tool_executions(Some(&r.id), 50)?;
                        let merge_item = ledger.get_merge_queue_by_run(&r.id)?;
                        let independent_review = ledger.independent_review_status(&r.id)?;
                        let live_worktree = inspect_live_worktree_progress(r);
                        active_run_details.insert(
                            r.id.clone(),
                            json!({
                                "run": { "id": r.id, "created_at": r.created_at, "state": r.state },
                                "artifacts": artifacts,
                                "reviews": reviews,
                                "tool_executions": tool_executions,
                                "merge_queue_item": merge_item,
                                "independent_review": independent_review,
                                "live_worktree": live_worktree
                            }),
                        );
                    }
                }
                tasks_by_project.insert(p.id.clone(), json!(tasks));
                runs_by_project.insert(p.id.clone(), json!(runs));
            }
            let mut enriched_employees = Vec::with_capacity(employees.len());
            for emp in &employees {
                let emp_runs = ledger.list_runs_for_employee(&emp.id)?;
                enriched_employees.push(json!({
                    "id": emp.id,
                    "display_name": emp.display_name,
                    "default_provider": emp.default_provider,
                    "default_model_id": emp.default_model_id,
                    "default_reasoning_effort": emp.default_reasoning_effort,
                    "capabilities": emp.capabilities,
                    "availability": emp.availability,
                    "active_run_count": emp_runs.iter().filter(|r| r.state == "running" || r.state == "queued").count(),
                    "total_run_count": emp_runs.len()
                }));
            }
            let mut autopilot_out = json!(autopilot::status());
            autopilot_out["auto_merge"] = json!(autopilot::effective_auto_merge(ledger));
            autopilot_out["recent"] = json!(autopilot::latest_by_task(ledger)?);
            let pending_outbox_count = outbox
                .iter()
                .filter(|o| o.status == "pending_approval")
                .count();
            let pending_handovers_count = handovers
                .iter()
                .filter(|h| h.status == "pending_acceptance")
                .count();
            let pending_model_proposals_count = ledger.count_pending_model_change_proposals()?;
            let server_time_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let today_automations = ledger.today_automations_now()?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "server_time_ms": server_time_ms,
                    "dashboard": {
                        "default_concept": "shiganshina",
                        "projects": projects,
                        "employee_count": employees.len(),
                        "task_count": total_tasks,
                        "run_count": total_runs,
                        "merge_queue_count": merge_queue.len(),
                        "pending_outbox_count": pending_outbox_count,
                        "pending_handovers_count": pending_handovers_count,
                        "pending_model_proposals_count": pending_model_proposals_count,
                        "blocked_runs": blocked_runs
                    },
                    "employees": enriched_employees,
                    "assignments": assignments,
                    "autopilot": autopilot_out,
                    "acked_task_ids": acked_task_ids,
                    "tasks_by_project": tasks_by_project,
                    "runs_by_project": runs_by_project,
                    "active_run_details": active_run_details,
                    "today_automations": today_automations
                }),
            ))
        }
        ("GET", ["api", "v1", "projects"]) => {
            Ok(HttpResponse::json(200, &json!(ledger.list_projects()?)))
        }
        ("GET", ["api", "v1", "projects", "archived"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_archived_projects()?),
        )),
        ("POST", ["api", "v1", "projects", project_id, "archive"]) => {
            let project = ledger.archive_project(project_id, "ceo")?;
            Ok(HttpResponse::json(200, &json!(project)))
        }
        ("POST", ["api", "v1", "projects", project_id, "restore"]) => {
            let project = ledger.restore_project(project_id, "ceo")?;
            Ok(HttpResponse::json(200, &json!(project)))
        }
        ("POST", ["api", "v1", "projects"]) => {
            let parsed: ProjectCreateBody = serde_json::from_slice(body)?;
            let project = ledger.init_project(ProjectInput {
                project_id: parsed.project_id.filter(|s| !s.trim().is_empty()),
                name: parsed.name,
                base_branch: parsed
                    .base_branch
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        crate::project_admin::detect_base_branch(std::path::Path::new(
                            parsed.repository_root.trim(),
                        ))
                    })
                    .unwrap_or_else(default_base_branch),
                repository_root: parsed.repository_root,
                development_branch: parsed.development_branch,
                summary: parsed.summary,
                objective: parsed.objective,
                scope: parsed.scope,
                prohibited_scope: parsed.prohibited_scope,
                constraints: parsed.constraints,
                acceptance: parsed.acceptance,
            })?;
            Ok(HttpResponse::json(200, &json!(project)))
        }
        ("GET", ["api", "v1", "projects", project_id, "summary"]) => {
            let project = ledger
                .get_project(project_id)?
                .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
            let active_goal = ledger.get_active_goal(project_id).ok();
            let goals = ledger.list_goals(project_id)?;
            let tasks = ledger.list_tasks_for_project(project_id)?;
            let runs = ledger.list_runs_for_project(project_id)?;
            let worktrees = ledger.list_worktrees(Some(project_id))?;
            let merge_queue = ledger.list_merge_queue(Some(project_id))?;
            let assignments = ledger.list_project_assignments(Some(project_id))?;
            let handovers = ledger.list_handovers(Some(project_id))?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "project": project,
                    "active_goal": active_goal,
                    "goals": goals,
                    "tasks": tasks,
                    "runs": runs,
                    "worktrees": worktrees,
                    "merge_queue": merge_queue,
                    "assignments": assignments,
                    "handovers": handovers
                }),
            ))
        }
        ("GET", ["api", "v1", "projects", project_id, "goals"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_goals(project_id)?),
        )),
        ("POST", ["api", "v1", "projects", project_id, "goals", "revise"]) => {
            let parsed: GoalReviseBody = serde_json::from_slice(body)?;
            let change_type = match parsed.change_type.to_ascii_lowercase().as_str() {
                "compatible" => GoalChangeKind::Compatible,
                "superseding" => GoalChangeKind::Superseding,
                "ambiguous" => GoalChangeKind::Ambiguous,
                other => {
                    return Err(CoreError::InvalidState(format!(
                        "unsupported change_type {other}"
                    )))
                }
            };
            let goal = ledger.revise_goal(GoalRevisionInput {
                project_id: (*project_id).to_string(),
                change_type,
                objective: parsed.objective.filter(|s| !s.trim().is_empty()),
                scope: parsed.scope.filter(|v| !v.is_empty()),
                prohibited_scope: parsed.prohibited_scope.filter(|v| !v.is_empty()),
                constraints: parsed.constraints.filter(|v| !v.is_empty()),
                acceptance: parsed.acceptance.filter(|v| !v.is_empty()),
            })?;
            Ok(HttpResponse::json(200, &json!(goal)))
        }
        ("GET", ["api", "v1", "projects", project_id, "tasks"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_tasks_for_project(project_id)?),
        )),
        ("POST", ["api", "v1", "projects", project_id, "tasks"]) => {
            let parsed: TaskCreateBody = serde_json::from_slice(body)?;
            let parent_id = parsed
                .parent_task_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let kind = parsed
                .task_kind
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(if parent_id.is_some() {
                    "child"
                } else {
                    "standard"
                });
            let thread_id = parsed
                .thread_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let task = ledger.create_task_with_hierarchy_and_thread(
                TaskInput {
                    project_id: (*project_id).to_string(),
                    goal_version_id: parsed.goal_version_id.filter(|s| !s.trim().is_empty()),
                    origin: parsed.origin,
                    request_hash: parsed.request_hash.filter(|s| !s.trim().is_empty()),
                    title: parsed.title,
                    description: parsed.description,
                    policy_state: parsed.policy_state,
                },
                parent_id,
                kind,
                thread_id,
            )?;
            if parent_id.is_some() {
                let _ = ledger.set_task_acked(&task.id, true);
            }
            if crate::blueprint::stage4_blueprint_enabled_from_env() {
                if let Some(draft) =
                    crate::blueprint::draft_from_json_value(parsed.blueprint.as_ref())
                {
                    let _ = ledger.record_verified_task_blueprint(
                        &task.id,
                        crate::blueprint::SOURCE_PATH_A_CHAT,
                        &draft,
                        None,
                        "elvin",
                    );
                }
            }
            let is_oneshot_desc =
                crate::autopilot::task_is_oneshot_execution(&task.title, &task.description);
            let is_consult_desc = task.description.contains("기획·상담·체크리스트 전용");
            let is_plan_only_desc = is_consult_desc || is_oneshot_desc;
            let queued = parsed.autopilot
                && autopilot::enqueue(
                    ledger,
                    autopilot::AutopilotJob {
                        task_id: task.id.clone(),
                        assign_to: parsed
                            .assign_to
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| is_consult_desc.then(|| "elvin".to_string())),
                        solo: parsed.solo,
                        plan_only: is_plan_only_desc,
                    },
                )?;
            let mut out = json!(task);
            out["autopilot"] = json!(if queued { "queued" } else { "off" });
            Ok(HttpResponse::json(200, &out))
        }
        // Send a stopped task through the autopilot again (after fixing what stopped it).
        ("POST", ["api", "v1", "tasks", task_id, "autopilot"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                assign_to: Option<String>,
                #[serde(default)]
                solo: bool,
                plan_only: Option<bool>,
            }
            let parsed: Body = if body.is_empty() {
                Body::default()
            } else {
                serde_json::from_slice(body)?
            };
            let job = autopilot::resolve_retry_job_options(
                ledger,
                task_id,
                parsed.assign_to,
                parsed.solo,
                parsed.plan_only,
            );
            let queued = autopilot::enqueue(ledger, job)?;
            if !queued {
                return Err(CoreError::InvalidState(
                    "autopilot is off on this server (V2_AUTOPILOT)".to_string(),
                ));
            }
            Ok(HttpResponse::json(200, &json!({ "autopilot": "queued" })))
        }
        ("POST", ["api", "v1", "tasks", task_id, "cancel"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                reason: Option<String>,
            }
            let parsed: Body = if body.is_empty() {
                Body::default()
            } else {
                serde_json::from_slice(body)?
            };
            let outcome = autopilot::cancel_task(ledger, task_id, parsed.reason.as_deref())?;
            Ok(HttpResponse::json(200, &json!(outcome)))
        }
        ("GET", ["api", "v1", "tasks", task_id, "blueprint"]) => {
            let blueprint = ledger.get_latest_task_blueprint(task_id)?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "task_id": task_id,
                    "blueprint": blueprint,
                }),
            ))
        }
        ("GET", ["api", "v1", "tasks", task_id, "master"]) => {
            let view = autopilot::build_master_task_view(ledger, task_id)?;
            Ok(HttpResponse::json(200, &json!(view)))
        }
        ("POST", ["api", "v1", "tasks", task_id, "retry-failed"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                child_task_id: Option<String>,
                instruction: Option<String>,
                #[serde(default = "default_true")]
                autopilot: bool,
            }
            let parsed: Body = if body.is_empty() {
                Body {
                    child_task_id: None,
                    instruction: None,
                    autopilot: true,
                }
            } else {
                serde_json::from_slice(body)?
            };
            let outcome = autopilot::retry_master_failed_children(
                ledger,
                task_id,
                parsed.child_task_id.as_deref(),
                parsed.instruction.as_deref(),
                parsed.autopilot,
            )?;
            Ok(HttpResponse::json(200, &json!(outcome)))
        }
        ("POST", ["api", "v1", "tasks", task_id, "resolve-conflict"]) => {
            let outcome = autopilot::enqueue_conflict_rebase(ledger, task_id)?;
            Ok(HttpResponse::json(200, &outcome))
        }
        ("GET", ["api", "v1", "tasks", task_id, "elvin-suggestions"]) => {
            let _ = ledger
                .get_task(task_id)?
                .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
            let suggestions = ledger.get_task_elvin_suggestions(task_id)?;
            let expected_fp = autopilot::compute_task_suggestion_fingerprint(ledger, task_id);
            let fresh = suggestions
                .as_ref()
                .map(|s| s.fingerprint == expected_fp)
                .unwrap_or(false);
            Ok(HttpResponse::json(
                200,
                &json!({
                    "task_id": task_id,
                    "fresh": fresh,
                    "in_flight": autopilot::is_elvin_suggestions_in_flight(task_id),
                    "suggestions": suggestions
                }),
            ))
        }
        ("POST", ["api", "v1", "tasks", task_id, "elvin-suggestions"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                #[serde(default)]
                refresh: bool,
            }
            let parsed: Body = if body.is_empty() {
                Body::default()
            } else {
                serde_json::from_slice(body)?
            };
            let _ = ledger
                .get_task(task_id)?
                .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
            let before = ledger.get_task_elvin_suggestions(task_id)?;
            let expected_fp = autopilot::compute_task_suggestion_fingerprint(ledger, task_id);
            let was_fresh = !parsed.refresh
                && before
                    .as_ref()
                    .map(|s| s.fingerprint == expected_fp)
                    .unwrap_or(false);
            let suggestions = autopilot::generate_or_get_task_elvin_suggestions(
                ledger,
                task_id,
                parsed.refresh,
                !cfg!(test),
            )?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "task_id": task_id,
                    "cached": was_fresh,
                    "in_flight": autopilot::is_elvin_suggestions_in_flight(task_id),
                    "suggestions": suggestions
                }),
            ))
        }
        ("GET", ["api", "v1", "tasks", task_id, "study"]) => {
            let _ = ledger
                .get_task(task_id)?
                .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
            let messages = ledger.list_task_study_messages(task_id)?;
            Ok(HttpResponse::json(
                200,
                &json!({ "task_id": task_id, "messages": messages }),
            ))
        }
        ("POST", ["api", "v1", "tasks", task_id, "study"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                question: Option<String>,
                #[serde(default)]
                regenerate: bool,
            }
            let parsed: Body = if body.is_empty() {
                Body::default()
            } else {
                serde_json::from_slice(body)?
            };
            let out = run_inline_task_study(
                ledger,
                task_id,
                parsed.question.as_deref(),
                parsed.regenerate,
            )?;
            Ok(HttpResponse::json(200, &out))
        }
        ("GET", ["api", "v1", "autopilot"]) => {
            let mut out = json!(autopilot::status());
            out["auto_merge"] = json!(autopilot::effective_auto_merge(ledger));
            out["recent"] = json!(autopilot::latest_by_task(ledger)?);
            Ok(HttpResponse::json(200, &out))
        }
        ("POST", ["api", "v1", "autopilot", "auto-merge"]) => {
            #[derive(Deserialize)]
            struct Body {
                enabled: bool,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let enabled = autopilot::set_auto_merge_setting(ledger, parsed.enabled)?;
            Ok(HttpResponse::json(
                200,
                &json!({ "auto_merge": enabled, "source": "runtime_setting" }),
            ))
        }
        ("GET", ["api", "v1", "ui", "acked-tasks"]) => {
            let ids = ledger.list_acked_task_ids()?;
            Ok(HttpResponse::json(200, &json!({ "task_ids": ids })))
        }
        ("POST", ["api", "v1", "ui", "acked-tasks"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                task_id: Option<String>,
                acked: Option<bool>,
                #[serde(default)]
                merge_task_ids: Vec<String>,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let ids = if !parsed.merge_task_ids.is_empty() {
                ledger.merge_acked_task_ids(&parsed.merge_task_ids)?
            } else if let Some(tid) = parsed.task_id.filter(|s| !s.trim().is_empty()) {
                let flag = parsed.acked.unwrap_or(true);
                if flag {
                    if let Ok(children) = ledger.list_child_tasks(&tid) {
                        for child in children {
                            let _ = ledger.set_task_acked(&child.id, true);
                        }
                    }
                }
                ledger.set_task_acked(&tid, flag)?
            } else {
                ledger.list_acked_task_ids()?
            };
            Ok(HttpResponse::json(200, &json!({ "task_ids": ids })))
        }
        ("GET", ["api", "v1", "elvin", "chat"]) => {
            let limit = query_param(query, "limit")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(50);
            let _ = ledger.sync_telegram_chats_into_shared();
            let mut messages = ledger.list_elvin_chat_messages(limit)?;
            for msg in &mut messages {
                if msg.role != "ceo" {
                    let had_text = !msg.body_text.trim().is_empty();
                    let cleaned = strip_leaked_tool_markup(&msg.body_text);
                    if cleaned.is_empty() && had_text {
                        msg.body_text =
                            "(이전 모델 응답의 내부 도구 호출 태그를 숨겼습니다. 다시 질문해 주세요.)"
                                .to_string();
                    } else {
                        msg.body_text = cleaned;
                    }
                }
            }
            Ok(HttpResponse::json(200, &json!({ "messages": messages })))
        }
        ("POST", ["api", "v1", "elvin", "chat"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                #[serde(default)]
                text: String,
                project_id: Option<String>,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let reply =
                ledger.run_elvin_web_direct_chat(&parsed.text, parsed.project_id.as_deref())?;
            Ok(HttpResponse::json(200, &json!(reply)))
        }
        ("GET", ["api", "v1", "elvin", "auto-dispatch", dispatch_id]) => {
            let rec = ledger
                .get_elvin_dispatch(dispatch_id)?
                .ok_or_else(|| CoreError::NotFound(format!("dispatch {dispatch_id}")))?;
            Ok(HttpResponse::json(
                200,
                &elvin_dispatch_record_to_json(&rec, false),
            ))
        }
        ("POST", ["api", "v1", "elvin", "auto-dispatch", dispatch_id, "cancel"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                reason: Option<String>,
            }
            let parsed: Body = if body.is_empty() {
                Body::default()
            } else {
                serde_json::from_slice(body)?
            };
            let rec = ledger
                .cancel_elvin_dispatch(dispatch_id, parsed.reason.as_deref())?
                .ok_or_else(|| CoreError::NotFound(format!("dispatch {dispatch_id}")))?;
            Ok(HttpResponse::json(
                200,
                &elvin_dispatch_record_to_json(&rec, false),
            ))
        }
        ("POST", ["api", "v1", "elvin", "auto-dispatch"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                #[serde(default)]
                text: String,
                #[serde(default)]
                origin: String,
                project_id: Option<String>,
                assign_to: Option<String>,
                attachments_block: Option<String>,
                #[serde(default = "default_true_flag")]
                autopilot: bool,
                #[serde(default)]
                dry_run: bool,
                idempotency_key: Option<String>,
                #[serde(default)]
                async_dispatch: bool,
                #[serde(default)]
                thread_id: Option<String>,
            }
            fn default_true_flag() -> bool {
                true
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let clean_origin = if parsed.origin.trim().is_empty() {
                "pwa"
            } else {
                parsed.origin.trim()
            };
            if parsed.dry_run {
                let result = ledger.run_elvin_auto_dispatch_with_project(
                    &parsed.text,
                    clean_origin,
                    parsed.project_id.as_deref(),
                    parsed.assign_to.as_deref(),
                    parsed.attachments_block.as_deref(),
                    parsed.autopilot,
                    true,
                )?;
                return Ok(HttpResponse::json(200, &json!(result)));
            }
            let cleaned_text = parsed.text.trim();
            let cleaned_att = parsed
                .attachments_block
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if cleaned_text.is_empty() && cleaned_att.is_none() {
                return Err(CoreError::InvalidState(
                    "지시 내용을 입력해 주세요.".to_string(),
                ));
            }
            let explicit_key = parsed
                .idempotency_key
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    headers
                        .get("idempotency-key")
                        .map(String::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                });
            let content_hash = compute_elvin_dispatch_content_hash(
                clean_origin,
                parsed.project_id.as_deref(),
                parsed.assign_to.as_deref(),
                &parsed.text,
                parsed.attachments_block.as_deref(),
            );
            let is_memory_db = db_path == std::path::Path::new(":memory:");
            match ledger.claim_elvin_dispatch(explicit_key, &content_hash)? {
                ElvinDispatchClaim::Existing(mut rec) => {
                    if !parsed.async_dispatch && rec.status == "processing" && !is_memory_db {
                        let deadline =
                            std::time::Instant::now() + std::time::Duration::from_secs(90);
                        while std::time::Instant::now() < deadline {
                            std::thread::sleep(std::time::Duration::from_millis(250));
                            if let Ok(Some(latest)) =
                                ledger.get_elvin_dispatch(&rec.idempotency_key)
                            {
                                rec = latest;
                                if rec.status != "processing" {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    Ok(HttpResponse::json(
                        200,
                        &elvin_dispatch_record_to_json(&rec, true),
                    ))
                }
                ElvinDispatchClaim::Claimed(rec) => {
                    let dispatch_id = rec.idempotency_key.clone();
                    let clean_thread_id = parsed
                        .thread_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let saved_payload = ElvinDispatchPayload {
                        text: parsed.text.clone(),
                        origin: clean_origin.to_string(),
                        project_id: parsed.project_id.clone(),
                        assign_to: parsed.assign_to.clone(),
                        attachments_block: parsed.attachments_block.clone(),
                        autopilot: parsed.autopilot,
                        thread_id: clean_thread_id.clone(),
                    };
                    let _ = ledger.save_elvin_dispatch_payload(&dispatch_id, &saved_payload);
                    if parsed.async_dispatch && !is_memory_db {
                        let bg_db = db_path.to_path_buf();
                        let bg_id = dispatch_id.clone();
                        let bg_text = parsed.text.clone();
                        let bg_origin = clean_origin.to_string();
                        let bg_proj = parsed.project_id.clone();
                        let bg_assign = parsed.assign_to.clone();
                        let bg_att = parsed.attachments_block.clone();
                        let bg_autopilot = parsed.autopilot;
                        let bg_thread_id = clean_thread_id.clone();
                        let short_name: String = bg_id.chars().take(12).collect();
                        let spawn_res = std::thread::Builder::new()
                            .name(format!("elvin-dispatch-{short_name}"))
                            .spawn(move || match Ledger::open(&bg_db) {
                                Ok(mut bg_ledger) => {
                                    if bg_ledger
                                        .is_elvin_dispatch_cancelled(&bg_id)
                                        .unwrap_or(false)
                                    {
                                        return;
                                    }
                                    match bg_ledger.run_elvin_auto_dispatch_with_key(
                                        &bg_text,
                                        &bg_origin,
                                        bg_proj.as_deref(),
                                        bg_assign.as_deref(),
                                        bg_att.as_deref(),
                                        bg_autopilot,
                                        false,
                                        Some(&bg_id),
                                    ) {
                                        Ok(res) => {
                                            if res.status != "cancelled" {
                                                if let Some(ref tid) = bg_thread_id {
                                                    apply_dispatch_thread_id(
                                                        &mut bg_ledger,
                                                        tid,
                                                        &res,
                                                    );
                                                }
                                                let _ =
                                                    bg_ledger.complete_elvin_dispatch(&bg_id, &res);
                                            }
                                        }
                                        Err(err) => {
                                            let _ = bg_ledger
                                                .fail_elvin_dispatch(&bg_id, &err.to_string());
                                        }
                                    }
                                }
                                Err(err) => {
                                    eprintln!(
                                        "elvin-dispatch background open failed ({bg_id}): {err}"
                                    );
                                }
                            });
                        if let Err(err) = spawn_res {
                            let _ = ledger.fail_elvin_dispatch(&dispatch_id, &err.to_string());
                            return Err(CoreError::InvalidState(format!(
                                "failed to spawn background dispatch thread: {err}"
                            )));
                        }
                        return Ok(HttpResponse::json(
                            200,
                            &json!({
                                "status": "accepted",
                                "dispatch_id": dispatch_id,
                                "deduplicated": false,
                                "tasks": [],
                                "summary_ko": "엘빈에게 접수했습니다. 분류가 끝나면 담당자에게 자동 배정됩니다."
                            }),
                        ));
                    }

                    match ledger.run_elvin_auto_dispatch_with_key(
                        &parsed.text,
                        clean_origin,
                        parsed.project_id.as_deref(),
                        parsed.assign_to.as_deref(),
                        parsed.attachments_block.as_deref(),
                        parsed.autopilot,
                        false,
                        Some(&dispatch_id),
                    ) {
                        Ok(result) => {
                            if let Some(ref tid) = clean_thread_id {
                                apply_dispatch_thread_id(ledger, tid, &result);
                            }
                            let _ = ledger.complete_elvin_dispatch(&dispatch_id, &result);
                            let mut out = json!(result);
                            out["dispatch_id"] = json!(dispatch_id);
                            out["deduplicated"] = json!(false);
                            if let Some(ref tid) = clean_thread_id {
                                out["thread_id"] = json!(tid);
                            }
                            Ok(HttpResponse::json(200, &out))
                        }
                        Err(err) => {
                            let _ = ledger.fail_elvin_dispatch(&dispatch_id, &err.to_string());
                            Err(err)
                        }
                    }
                }
            }
        }
        // Project page (D-035): rename, move folder, worker guide.
        ("PUT", ["api", "v1", "projects", project_id, "tech-tier"]) => {
            #[derive(Deserialize)]
            struct TechTierBody {
                tier_code: String,
            }
            let parsed: TechTierBody = serde_json::from_slice(body)?;
            let tiers = ledger.set_project_tech_tier(project_id, &parsed.tier_code)?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "ok": true,
                    "project_id": project_id,
                    "tier_code": parsed.tier_code.trim(),
                    "project_tech_tiers": tiers,
                }),
            ))
        }
        ("POST", ["api", "v1", "projects", project_id, "update"]) => {
            #[derive(Deserialize)]
            struct Body {
                name: Option<String>,
                repository_root: Option<String>,
                #[serde(default = "default_actor")]
                actor: String,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let project = ledger.update_project_identity(
                project_id,
                parsed.name.as_deref(),
                parsed.repository_root.as_deref(),
                &parsed.actor,
            )?;
            Ok(HttpResponse::json(200, &json!(project)))
        }
        ("GET", ["api", "v1", "projects", project_id, "worker"]) => {
            ledger
                .get_project(project_id)?
                .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "settings": ledger.get_project_worker_settings(project_id)?,
                    "guardrails": ledger.get_project_guardrail_settings(project_id)?,
                    "guide": ledger.get_project_worker_guide(project_id)?,
                    "guide_max_chars": crate::core::PROJECT_WORKER_GUIDE_MAX_CHARS
                }),
            ))
        }
        ("GET", ["api", "v1", "projects", project_id, "guardrails"]) => {
            ledger
                .get_project(project_id)?
                .ok_or_else(|| CoreError::NotFound(format!("project {project_id}")))?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "project_id": project_id,
                    "guardrails": ledger.get_project_guardrail_settings(project_id)?,
                }),
            ))
        }
        ("POST", ["api", "v1", "projects", project_id, "guardrails"]) => {
            #[derive(Deserialize)]
            struct GuardrailBody {
                #[serde(default)]
                payment_paths: Vec<String>,
                #[serde(default = "default_true")]
                include_default_payment_paths: bool,
                #[serde(default = "default_actor")]
                actor: String,
            }
            fn default_true() -> bool {
                true
            }
            let parsed: GuardrailBody = serde_json::from_slice(body)?;
            let saved = ledger.set_project_guardrail_settings(
                project_id,
                &parsed.payment_paths,
                parsed.include_default_payment_paths,
                &parsed.actor,
            )?;
            Ok(HttpResponse::json(200, &json!(saved)))
        }
        ("GET", ["api", "v1", "projects", project_id, "worker-context"]) => {
            let task_id = query_param(query, "task_id");
            let packet =
                ledger.build_worker_reinjection_packet(project_id, task_id.as_deref(), None)?;
            Ok(HttpResponse::json(200, &json!(packet)))
        }
        ("GET", ["api", "v1", "metrics", "models"]) => {
            let project_id = query_param(query, "project_id");
            let employee_id = query_param(query, "employee_id");
            let days = match query_param(query, "days") {
                Some(raw) => Some(raw.parse::<u32>().map_err(|_| {
                    CoreError::InvalidState(format!("invalid days query parameter: {raw}"))
                })?),
                None => None,
            };
            let scorecard = ledger.build_model_performance_scorecard(
                project_id.as_deref(),
                employee_id.as_deref(),
                days,
            )?;
            Ok(HttpResponse::json(200, &json!(scorecard)))
        }
        ("GET", ["api", "v1", "metrics", "scorecard"]) => {
            let project_id = query_param(query, "project_id");
            let days = match query_param(query, "days") {
                Some(raw) => Some(raw.parse::<u32>().map_err(|_| {
                    CoreError::InvalidState(format!("invalid days query parameter: {raw}"))
                })?),
                None => None,
            };
            let scorecard = ledger.build_metrics_scorecard(project_id.as_deref(), days)?;
            Ok(HttpResponse::json(200, &json!(scorecard)))
        }
        ("GET", ["api", "v1", "metrics", "compare"]) => {
            let baseline = query_param(query, "baseline_run_id").ok_or_else(|| {
                CoreError::InvalidState("baseline_run_id query parameter is required".to_string())
            })?;
            let candidate = query_param(query, "candidate_run_id").ok_or_else(|| {
                CoreError::InvalidState("candidate_run_id query parameter is required".to_string())
            })?;
            let label = query_param(query, "label");
            let report = ledger.compare_runs(&baseline, &candidate, label.as_deref())?;
            Ok(HttpResponse::json(200, &json!(report)))
        }
        ("GET", ["api", "v1", "metrics", "comparisons"]) => {
            let project_id = query_param(query, "project_id");
            let summary = ledger.list_measurement_comparisons(project_id.as_deref())?;
            Ok(HttpResponse::json(200, &json!(summary)))
        }
        ("POST", ["api", "v1", "metrics", "comparisons"]) => {
            #[derive(Deserialize)]
            struct Body {
                baseline_run_id: String,
                candidate_run_id: String,
                #[serde(default)]
                label: Option<String>,
                #[serde(default = "default_actor")]
                actor: String,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let recorded = ledger.record_measurement_comparison(
                &parsed.baseline_run_id,
                &parsed.candidate_run_id,
                parsed.label.as_deref(),
                &parsed.actor,
            )?;
            Ok(HttpResponse::json(201, &json!(recorded)))
        }
        ("GET", ["api", "v1", "guide", "overview"]) => {
            let overview = ledger.build_guide_overview()?;
            Ok(HttpResponse::json(200, &json!(overview)))
        }
        ("GET", ["api", "v1", "routines", "today"]) => {
            let today = ledger.today_automations_now()?;
            Ok(HttpResponse::json(200, &json!(today)))
        }
        ("GET", ["api", "v1", "routines"]) => {
            let routines = ledger.list_routines()?;
            let runs = ledger.list_recent_routine_runs(30)?;
            let elvin_rules = ledger.list_elvin_dispatch_rules()?;
            let employees: Vec<_> = ledger
                .list_employees()?
                .into_iter()
                .filter(|e| !crate::routines::is_legacy_ghost_employee_id(&e.id))
                .collect();
            let projects = ledger.list_projects()?;
            let today = ledger.today_automations_now()?;
            let kst_now = today.kst_now.clone();
            Ok(HttpResponse::json(
                200,
                &json!({
                    "routines": routines,
                    "runs": runs,
                    "elvin_rules": elvin_rules,
                    "employees": employees,
                    "projects": projects,
                    "today": today,
                    "kst_now": kst_now,
                }),
            ))
        }
        ("GET", ["api", "v1", "elvin", "rules"]) => {
            let rules = ledger.list_elvin_dispatch_rules()?;
            Ok(HttpResponse::json(200, &json!({ "rules": rules })))
        }
        ("POST", ["api", "v1", "elvin", "rules"]) => {
            let input: crate::routines::ElvinRuleCreateInput = serde_json::from_slice(body)?;
            let created = ledger.create_elvin_dispatch_rule(input)?;
            Ok(HttpResponse::json(201, &json!(created)))
        }
        ("PATCH", ["api", "v1", "elvin", "rules", rule_id]) => {
            let input: crate::routines::ElvinRuleUpdateInput = serde_json::from_slice(body)?;
            let updated = ledger.update_elvin_dispatch_rule(rule_id, input)?;
            Ok(HttpResponse::json(200, &json!(updated)))
        }
        ("DELETE", ["api", "v1", "elvin", "rules", rule_id]) => {
            let deleted = ledger.delete_elvin_dispatch_rule(rule_id)?;
            if !deleted {
                return Err(CoreError::NotFound(format!(
                    "elvin_dispatch_rule {rule_id}"
                )));
            }
            Ok(HttpResponse::json(
                200,
                &json!({ "deleted": true, "id": rule_id }),
            ))
        }
        ("POST", ["api", "v1", "routines"]) => {
            let input: crate::routines::RoutineCreateInput = serde_json::from_slice(body)?;
            let created = ledger.create_routine(input)?;
            Ok(HttpResponse::json(201, &json!(created)))
        }
        ("PATCH", ["api", "v1", "routines", routine_id]) => {
            let val: Value = serde_json::from_slice(body)?;
            let project_id = if val
                .as_object()
                .is_some_and(|m| m.contains_key("project_id"))
            {
                Some(
                    val.get("project_id")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                )
            } else {
                None
            };
            let input = crate::routines::RoutineUpdateInput {
                title: val.get("title").and_then(Value::as_str).map(str::to_string),
                employee_id: val
                    .get("employee_id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                project_id,
                prompt: val
                    .get("prompt")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                schedule_time: val
                    .get("schedule_time")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                schedule_days: val
                    .get("schedule_days")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                notify_telegram: val.get("notify_telegram").and_then(Value::as_bool),
                enabled: val.get("enabled").and_then(Value::as_bool),
                execution_mode: val
                    .get("execution_mode")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            };
            let updated = ledger.update_routine(routine_id, input)?;
            Ok(HttpResponse::json(200, &json!(updated)))
        }
        ("DELETE", ["api", "v1", "routines", routine_id]) => {
            let deleted = ledger.delete_routine(routine_id)?;
            if !deleted {
                return Err(CoreError::NotFound(format!("routine {routine_id}")));
            }
            Ok(HttpResponse::json(
                200,
                &json!({ "deleted": true, "id": routine_id }),
            ))
        }
        ("POST", ["api", "v1", "routines", routine_id, "run"]) => {
            let run = ledger.execute_routine(routine_id, "manual")?;
            Ok(HttpResponse::json(200, &json!(run)))
        }
        ("GET", ["api", "v1", "evolve", "analyze"]) => {
            let project_id = query_param(query, "project_id");
            let min_count = match query_param(query, "min_count") {
                Some(raw) => Some(raw.parse::<usize>().map_err(|_| {
                    CoreError::InvalidState(format!("invalid min_count query parameter: {raw}"))
                })?),
                None => None,
            };
            let report = ledger.analyze_rule_proposals(project_id.as_deref(), min_count)?;
            Ok(HttpResponse::json(200, &json!(report)))
        }
        ("GET", ["api", "v1", "evolve", "proposals"]) => {
            let project_id = query_param(query, "project_id");
            let status = query_param(query, "status");
            let proposals = ledger.list_rule_proposals(project_id.as_deref(), status.as_deref())?;
            Ok(HttpResponse::json(200, &json!({ "proposals": proposals })))
        }
        ("POST", ["api", "v1", "evolve", "proposals"]) => {
            #[derive(Deserialize)]
            struct Body {
                #[serde(default)]
                project_id: Option<String>,
                #[serde(default)]
                min_count: Option<usize>,
                #[serde(default = "default_actor")]
                actor: String,
            }
            let parsed: Body = if body.is_empty() {
                Body {
                    project_id: None,
                    min_count: None,
                    actor: default_actor(),
                }
            } else {
                serde_json::from_slice(body)?
            };
            let report = ledger.create_rule_proposals_from_analysis(
                parsed.project_id.as_deref(),
                parsed.min_count,
                &parsed.actor,
            )?;
            Ok(HttpResponse::json(201, &json!(report)))
        }
        ("POST", ["api", "v1", "evolve", "proposals", proposal_id, "decision"]) => {
            #[derive(Deserialize)]
            struct Body {
                decision: String,
                actor: String,
                #[serde(default)]
                note: Option<String>,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let updated = ledger.decide_rule_proposal(
                proposal_id,
                &parsed.decision,
                &parsed.actor,
                parsed.note.as_deref(),
            )?;
            Ok(HttpResponse::json(200, &json!(updated)))
        }
        ("POST", ["api", "v1", "evolve", "proposals", proposal_id, "apply"]) => {
            #[derive(Deserialize)]
            struct Body {
                actor: String,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let applied = ledger.apply_rule_proposal(proposal_id, &parsed.actor)?;
            Ok(HttpResponse::json(200, &json!(applied)))
        }
        ("GET", ["api", "v1", "evolve", "model-proposals", "analyze"]) => {
            let project_id = query_param(query, "project_id");
            let employee_id = query_param(query, "employee_id");
            let days = match query_param(query, "days") {
                Some(raw) => Some(raw.parse::<u32>().map_err(|_| {
                    CoreError::InvalidState(format!("invalid days query parameter: {raw}"))
                })?),
                None => None,
            };
            let min_samples = match query_param(query, "min_samples") {
                Some(raw) => Some(raw.parse::<usize>().map_err(|_| {
                    CoreError::InvalidState(format!("invalid min_samples query parameter: {raw}"))
                })?),
                None => None,
            };
            let include_council_leads = query_param(query, "include_council_leads")
                .map(|v| {
                    matches!(
                        v.trim().to_ascii_lowercase().as_str(),
                        "1" | "true" | "yes" | "on"
                    )
                })
                .unwrap_or(false);
            let opts = crate::model_feedback::ModelProposalAnalysisOptions {
                project_id,
                employee_id,
                days,
                min_samples,
                include_council_leads,
            };
            let report = ledger.analyze_model_change_proposals(&opts)?;
            Ok(HttpResponse::json(200, &json!(report)))
        }
        ("GET", ["api", "v1", "evolve", "model-proposals"]) => {
            let status = query_param(query, "status");
            let employee_id = query_param(query, "employee_id");
            let proposals =
                ledger.list_model_change_proposals(status.as_deref(), employee_id.as_deref())?;
            Ok(HttpResponse::json(200, &json!({ "proposals": proposals })))
        }
        ("POST", ["api", "v1", "evolve", "model-proposals"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                #[serde(default)]
                project_id: Option<String>,
                #[serde(default)]
                employee_id: Option<String>,
                #[serde(default)]
                days: Option<u32>,
                #[serde(default)]
                min_samples: Option<usize>,
                #[serde(default)]
                include_council_leads: bool,
                #[serde(default = "default_actor")]
                actor: String,
            }
            let parsed: Body = if body.is_empty() {
                Body {
                    actor: default_actor(),
                    ..Body::default()
                }
            } else {
                serde_json::from_slice(body)?
            };
            let opts = crate::model_feedback::ModelProposalAnalysisOptions {
                project_id: parsed.project_id,
                employee_id: parsed.employee_id,
                days: parsed.days,
                min_samples: parsed.min_samples,
                include_council_leads: parsed.include_council_leads,
            };
            let created =
                ledger.create_model_change_proposals_from_analysis(&opts, &parsed.actor)?;
            Ok(HttpResponse::json(201, &json!(created)))
        }
        ("POST", ["api", "v1", "evolve", "model-proposals", proposal_id, "approve-apply"]) => {
            #[derive(Deserialize)]
            struct Body {
                actor: String,
                #[serde(default)]
                note: Option<String>,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let applied = ledger.approve_and_apply_model_change_proposal(
                proposal_id,
                &parsed.actor,
                parsed.note.as_deref(),
            )?;
            Ok(HttpResponse::json(200, &json!(applied)))
        }
        ("POST", ["api", "v1", "evolve", "model-proposals", proposal_id, "reject"]) => {
            #[derive(Deserialize)]
            struct Body {
                actor: String,
                #[serde(default)]
                note: Option<String>,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let rejected = ledger.reject_model_change_proposal(
                proposal_id,
                &parsed.actor,
                parsed.note.as_deref(),
            )?;
            Ok(HttpResponse::json(200, &json!(rejected)))
        }
        ("POST", ["api", "v1", "evolve", "model-proposals", proposal_id, "rollback"]) => {
            #[derive(Deserialize)]
            struct Body {
                actor: String,
                #[serde(default)]
                note: Option<String>,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            let rolled = ledger.rollback_model_change_proposal(
                proposal_id,
                &parsed.actor,
                parsed.note.as_deref(),
            )?;
            Ok(HttpResponse::json(200, &json!(rolled)))
        }
        ("POST", ["api", "v1", "projects", project_id, "worker-guide"]) => {
            #[derive(Deserialize)]
            struct Body {
                #[serde(default)]
                guide_text: String,
                #[serde(default = "default_actor")]
                actor: String,
            }
            let parsed: Body = serde_json::from_slice(body)?;
            if parsed.guide_text.trim().is_empty() {
                let cleared = ledger.clear_project_worker_guide(project_id, &parsed.actor)?;
                return Ok(HttpResponse::json(200, &json!({ "cleared": cleared })));
            }
            let guide =
                ledger.set_project_worker_guide(project_id, &parsed.guide_text, &parsed.actor)?;
            Ok(HttpResponse::json(200, &json!({ "guide": guide })))
        }
        ("GET", ["api", "v1", "projects", project_id, "councils"]) => {
            let sessions = ledger.list_council_sessions_for_project(project_id)?;
            let mut enriched = Vec::with_capacity(sessions.len());
            for s in sessions {
                let opinions = ledger.list_council_opinions(&s.id)?;
                let attempts = ledger.list_council_provider_attempts(&s.id)?;
                enriched.push(json!({
                    "id": s.id,
                    "task_id": s.task_id,
                    "packet_hash": s.packet_hash,
                    "mode": s.mode,
                    "hange_called": s.hange_called,
                    "hange_rounds": s.hange_rounds,
                    "final_decision_json": s.final_decision_json,
                    "opinions": opinions,
                    "attempts": attempts
                }));
            }
            Ok(HttpResponse::json(200, &json!(enriched)))
        }
        ("POST", ["api", "v1", "tasks", task_id, "council", "dry-run"]) => {
            let (elvin, levi, hange) = resolve_council_providers_from_ledger(ledger)?;
            let report = run_dynamic_live_council(
                ledger,
                task_id,
                elvin.as_ref(),
                levi.as_ref(),
                hange.as_ref(),
            )?;
            Ok(HttpResponse::json(200, &json!(report)))
        }
        ("POST", ["api", "v1", "tasks", task_id, "council"]) => {
            let parsed: CouncilRunBody = serde_json::from_slice(body)?;
            match parsed.mode.to_ascii_lowercase().as_str() {
                "agree" => {
                    let session = ledger.run_council(task_id, FixtureMode::Agree)?;
                    Ok(HttpResponse::json(200, &json!(session)))
                }
                "disagree" => {
                    let session = ledger.run_council(task_id, FixtureMode::Disagree)?;
                    Ok(HttpResponse::json(200, &json!(session)))
                }
                "live" => {
                    let (elvin, levi, hange) = resolve_council_providers_from_ledger(ledger)?;
                    let report = run_dynamic_live_council(
                        ledger,
                        task_id,
                        elvin.as_ref(),
                        levi.as_ref(),
                        hange.as_ref(),
                    )?;
                    Ok(HttpResponse::json(200, &json!(report)))
                }
                other => Err(CoreError::InvalidState(format!(
                    "unsupported council mode {other} (use agree, disagree, or live)"
                ))),
            }
        }
        ("POST", ["api", "v1", "council", "classify"]) => {
            #[derive(Deserialize, Default)]
            struct Body {
                #[serde(default)]
                project_id: Option<String>,
                #[serde(default)]
                title: String,
                #[serde(default)]
                description: String,
            }
            let parsed: Body = if body.is_empty() {
                Body::default()
            } else {
                serde_json::from_slice(body)?
            };
            let bypass_projects = autopilot::load_special_bypass_projects(ledger);
            let decision = autopilot::classify_council_tier_for_project(
                parsed.project_id.as_deref(),
                &parsed.title,
                &parsed.description,
                &bypass_projects,
            );
            Ok(HttpResponse::json(200, &json!(decision)))
        }
        ("GET", ["api", "v1", "organization", "roster"]) => Ok(HttpResponse::json(
            200,
            &json!(crate::core::organization_roster_overview_for_ledger(
                ledger
            )?),
        )),
        ("GET", ["api", "v1", "providers", "catalog"]) => {
            Ok(HttpResponse::json(200, &json!(provider_catalog())))
        }
        ("POST", ["api", "v1", "employees", "seed-council"]) => {
            let leads = ledger.ensure_council_leads_seeded()?;
            Ok(HttpResponse::json(200, &json!(leads)))
        }
        ("POST", ["api", "v1", "employees", "seed-roster"]) => {
            let seats = ledger.ensure_final_roster_seeded()?;
            Ok(HttpResponse::json(200, &json!(seats)))
        }
        ("GET", ["api", "v1", "employees"]) => {
            let employees: Vec<_> = ledger
                .list_employees()?
                .into_iter()
                .filter(|e| !crate::routines::is_legacy_ghost_employee_id(&e.id))
                .collect();
            let mut enriched = Vec::with_capacity(employees.len());
            for emp in employees {
                let runs = ledger.list_runs_for_employee(&emp.id)?;
                enriched.push(json!({
                    "id": emp.id,
                    "display_name": emp.display_name,
                    "default_provider": emp.default_provider,
                    "default_model_id": emp.default_model_id,
                    "default_reasoning_effort": emp.default_reasoning_effort,
                    "capabilities": emp.capabilities,
                    "availability": emp.availability,
                    "active_run_count": runs.iter().filter(|r| r.state == "running" || r.state == "queued").count(),
                    "total_run_count": runs.len()
                }));
            }
            Ok(HttpResponse::json(200, &json!(enriched)))
        }
        ("POST", ["api", "v1", "employees"]) => {
            let parsed: EmployeeCreateBody = serde_json::from_slice(body)?;
            let emp = ledger.seed_employee(EmployeeInput {
                employee_id: parsed.employee_id,
                display_name: parsed.display_name,
                default_provider: parsed.default_provider,
                default_model_id: parsed.default_model_id,
                default_reasoning_effort: parsed.default_reasoning_effort,
                capabilities: parsed.capabilities,
                availability: parsed.availability,
            })?;
            Ok(HttpResponse::json(200, &json!(emp)))
        }
        ("GET", ["api", "v1", "employees", "archived"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_archived_employees()?),
        )),
        ("POST", ["api", "v1", "employees", employee_id, "archive"]) => {
            let emp = ledger.archive_employee(employee_id, "ceo")?;
            Ok(HttpResponse::json(200, &json!(emp)))
        }
        ("POST", ["api", "v1", "employees", employee_id, "restore"]) => {
            let emp = ledger.restore_employee(employee_id, "ceo")?;
            Ok(HttpResponse::json(200, &json!(emp)))
        }
        ("POST", ["api", "v1", "employees", employee_id, "update"]) => {
            let parsed: EmployeeUpdateBody = serde_json::from_slice(body)?;
            let emp = ledger.update_employee_defaults(EmployeeUpdateInput {
                employee_id: (*employee_id).to_string(),
                display_name: parsed.display_name.filter(|s| !s.trim().is_empty()),
                default_provider: parsed.default_provider.filter(|s| !s.trim().is_empty()),
                default_model_id: parsed.default_model_id.filter(|s| !s.trim().is_empty()),
                default_reasoning_effort: parsed
                    .default_reasoning_effort
                    .filter(|s| !s.trim().is_empty()),
                availability: parsed.availability.filter(|s| !s.trim().is_empty()),
                actor: parsed.actor,
            })?;
            Ok(HttpResponse::json(200, &json!(emp)))
        }
        ("GET", ["api", "v1", "assignments"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_project_assignments(None)?),
        )),
        ("GET", ["api", "v1", "projects", project_id, "assignments"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_project_assignments(Some(project_id))?),
        )),
        ("POST", ["api", "v1", "assignments"]) => {
            let parsed: AssignmentCreateBody = serde_json::from_slice(body)?;
            let record = ledger.create_project_assignment(ProjectAssignmentInput {
                project_id: parsed.project_id,
                task_id: parsed.task_id.filter(|s| !s.trim().is_empty()),
                employee_id: parsed.employee_id,
                reviewer: parsed.reviewer,
                scope: parsed.scope,
                provider_override: parsed.provider_override.filter(|s| !s.trim().is_empty()),
                model_override: parsed.model_override.filter(|s| !s.trim().is_empty()),
                reasoning_override: parsed.reasoning_override.filter(|s| !s.trim().is_empty()),
            })?;
            Ok(HttpResponse::json(200, &json!(record)))
        }
        ("POST", ["api", "v1", "projects", project_id, "assignments"]) => {
            let parsed: AssignmentCreateBody = serde_json::from_slice(body)?;
            let record = ledger.create_project_assignment(ProjectAssignmentInput {
                project_id: (*project_id).to_string(),
                task_id: parsed.task_id.filter(|s| !s.trim().is_empty()),
                employee_id: parsed.employee_id,
                reviewer: parsed.reviewer,
                scope: parsed.scope,
                provider_override: parsed.provider_override.filter(|s| !s.trim().is_empty()),
                model_override: parsed.model_override.filter(|s| !s.trim().is_empty()),
                reasoning_override: parsed.reasoning_override.filter(|s| !s.trim().is_empty()),
            })?;
            Ok(HttpResponse::json(200, &json!(record)))
        }
        ("POST", ["api", "v1", "projects", project_id, "assignments", "clear"]) => {
            let cleared = ledger.clear_project_assignment(project_id, "ceo")?;
            Ok(HttpResponse::json(
                200,
                &json!({ "project_id": project_id, "cleared": cleared }),
            ))
        }
        ("POST", ["api", "v1", "assignments", "clear-all"]) => {
            let cleared = ledger.clear_all_project_assignments("ceo")?;
            Ok(HttpResponse::json(200, &json!({ "cleared": cleared })))
        }
        ("GET", ["api", "v1", "projects", project_id, "runs"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_runs_for_project(project_id)?),
        )),
        ("POST", ["api", "v1", "tasks", task_id, "runs"]) => {
            let parsed: RunCreateBody = serde_json::from_slice(body)?;
            let run = ledger.create_run(RunInput {
                task_id: (*task_id).to_string(),
                employee_id: parsed.employee_id,
                parent_run_id: parsed.parent_run_id.filter(|s| !s.trim().is_empty()),
                provider_override: parsed.provider_override.filter(|s| !s.trim().is_empty()),
                model_override: parsed.model_override.filter(|s| !s.trim().is_empty()),
                reasoning_override: parsed.reasoning_override.filter(|s| !s.trim().is_empty()),
            })?;
            Ok(HttpResponse::json(200, &json!(run)))
        }
        ("POST", ["api", "v1", "tasks", task_id, "execute"]) => {
            let parsed: WorkerExecuteBody = serde_json::from_slice(body)?;
            let mut req = WorkerRunRequest::for_task(*task_id);
            req.employee_id = parsed.employee_id.filter(|s| !s.trim().is_empty());
            req.provider_override = parsed.provider_override.filter(|s| !s.trim().is_empty());
            req.model_override = parsed.model_override.filter(|s| !s.trim().is_empty());
            req.reasoning_override = parsed.reasoning_override.filter(|s| !s.trim().is_empty());
            req.reviewer = parsed.reviewer;
            req.run_cargo_checks = parsed.run_cargo_checks;
            req.cleanup_worktree = parsed.cleanup_worktree;
            req.enqueue_merge_queue = parsed.enqueue_merge_queue;
            let report = match parsed.executor.to_ascii_lowercase().as_str() {
                "deterministic" => {
                    execute_single_worker_run(ledger, &req, &ProviderContractTestWorker)?
                }
                "provider" | "auto" | "codex" | "openai-codex" | "claude" | "claude-cli"
                | "gemini" | "gemini-cli" | "omp" | "omp-cli" | "deepseek" | "inferhub" => {
                    let (emp_provider, emp_model) = req
                        .employee_id
                        .as_deref()
                        .and_then(|id| ledger.get_employee(id).ok().flatten())
                        .map(|e| (e.default_provider, e.default_model_id))
                        .unwrap_or_else(|| {
                            ("openai-codex".to_string(), "gpt-6.1-sol".to_string())
                        });
                    let chosen_provider = if matches!(
                        parsed.executor.to_ascii_lowercase().as_str(),
                        "provider" | "auto"
                    ) {
                        req.provider_override.clone().unwrap_or(emp_provider)
                    } else {
                        parsed.executor.clone()
                    };
                    let chosen_model = req.model_override.clone().unwrap_or(emp_model);
                    let adapter = resolve_provider(&chosen_provider, &chosen_model)
                        .map_err(CoreError::InvalidState)?;
                    // A coding worker must be able to read and edit files. Text-only
                    // transports (InferHub: DeepSeek/Kimi) are rejected before a Run is created.
                    if !adapter.capability().supports_tools {
                        return Err(CoreError::InvalidState(format!(
                            "provider {chosen_provider} is text-only and cannot run as a coding worker (use codex, claude, or gemini)"
                        )));
                    }
                    // A real model's work is always verified. Only the built-in deterministic
                    // fixture may run with the gate switched off.
                    req.run_cargo_checks = true;
                    // An empty instruction is filled in by `build_worker_prompts`; the default
                    // must not name `v2/**` for projects with their own allowed paths (D-028).
                    let executor =
                        ProviderWorkerExecutor::new(adapter.as_ref(), parsed.instruction);
                    execute_single_worker_run(ledger, &req, &executor)?
                }
                other => {
                    return Err(CoreError::InvalidState(format!(
                        "unsupported executor {other} (use deterministic, provider, codex, claude, gemini, or deepseek)"
                    )))
                }
            };
            Ok(HttpResponse::json(200, &json!(report)))
        }
        ("GET", ["api", "v1", "runs", run_id]) => {
            let run = ledger
                .get_run(run_id)?
                .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
            let artifacts = ledger.list_artifacts_for_run(run_id)?;
            let reviews = ledger.list_reviews_for_run(run_id)?;
            let tool_executions = ledger.list_tool_executions(Some(run_id), 50)?;
            let lease = ledger.get_run_lease(run_id)?;
            let merge_item = ledger.get_merge_queue_by_run(run_id)?;
            let check_weakenings = ledger.check_weakening_status(run_id)?;
            let independent_review = ledger.independent_review_status(run_id)?;
            let elvin_suggestions = ledger.get_task_elvin_suggestions(&run.task_id)?;
            let receipt = ledger.build_run_receipt(run_id)?;
            let failure_reason = ledger.latest_run_failure_reason(run_id);
            let raw_worker_summary =
                crate::autopilot::latest_worker_summary_for_run(ledger, &run.task_id, run_id, None);
            let worker_summary = {
                let clean =
                    crate::worker::strip_worker_summary_metadata_prefix(&raw_worker_summary).trim();
                if clean.is_empty() {
                    None
                } else {
                    Some(clean.to_string())
                }
            };
            let live_worktree = inspect_live_worktree_progress(&run);
            let diff_guardrails = ledger.diff_guardrail_status(run_id)?;
            let post_review_policy = ledger.get_task_post_review_policy(&run.task_id)?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "run": run,
                    "artifacts": artifacts,
                    "reviews": reviews,
                    "tool_executions": tool_executions,
                    "lease": lease,
                    "merge_queue_item": merge_item,
                    "check_weakenings": check_weakenings,
                    "diff_guardrails": diff_guardrails,
                    "post_review_policy": post_review_policy,
                    "independent_review": independent_review,
                    "elvin_suggestions": elvin_suggestions,
                    "receipt": receipt,
                    "failure_reason": failure_reason,
                    "worker_summary": worker_summary,
                    "live_worktree": live_worktree
                }),
            ))
        }
        ("GET", ["api", "v1", "runs", run_id, "receipt"]) => {
            let receipt = ledger.build_run_receipt(run_id)?;
            Ok(HttpResponse::json(200, &json!(receipt)))
        }
        ("POST", ["api", "v1", "runs", run_id, "acknowledge-weakening"]) => {
            let parsed: AcknowledgeWeakeningBody = serde_json::from_slice(body)?;
            let ack = ledger.acknowledge_check_weakenings(run_id, &parsed.actor, &parsed.note)?;
            Ok(HttpResponse::json(200, &json!(ack)))
        }
        ("POST", ["api", "v1", "runs", run_id, "acknowledge-diff-guardrail"]) => {
            let parsed: AcknowledgeWeakeningBody = serde_json::from_slice(body)?;
            let ack = ledger.acknowledge_diff_guardrails(run_id, &parsed.actor, &parsed.note)?;
            Ok(HttpResponse::json(200, &json!(ack)))
        }
        ("POST", ["api", "v1", "runs", run_id, "artifacts"]) => {
            let parsed: ArtifactCreateBody = serde_json::from_slice(body)?;
            let payload = if parsed.fixture_payload.is_null() {
                json!({ "summary": parsed.summary })
            } else {
                parsed.fixture_payload
            };
            let artifact = ledger.create_artifact(ArtifactInput {
                run_id: (*run_id).to_string(),
                fixture_payload: payload,
                test_command: parsed.test_command,
                test_exit_code: parsed.test_exit_code,
                test_output: parsed.test_output,
            })?;
            Ok(HttpResponse::json(200, &json!(artifact)))
        }
        ("POST", ["api", "v1", "runs", run_id, "reviews"]) => {
            let parsed: ReviewCreateBody = serde_json::from_slice(body)?;
            let review = ledger.create_review(ReviewInput {
                run_id: (*run_id).to_string(),
                artifact_id: parsed.artifact_id,
                verdict: parsed.verdict,
                reviewer: parsed.reviewer,
                checked_artifact_hash: parsed
                    .checked_artifact_hash
                    .filter(|s| !s.trim().is_empty()),
            })?;
            Ok(HttpResponse::json(200, &json!(review)))
        }
        ("POST", ["api", "v1", "runs", run_id, "enqueue-merge"]) => {
            let item = ledger.enqueue_for_merge(run_id)?;
            Ok(HttpResponse::json(200, &json!(item)))
        }
        ("POST", ["api", "v1", "runs", run_id, "lease"]) => {
            let parsed: LeaseAcquireBody = serde_json::from_slice(body)?;
            let lease = ledger.acquire_run_lease(run_id, &parsed.holder_id, parsed.ttl_seconds)?;
            Ok(HttpResponse::json(200, &json!(lease)))
        }
        ("POST", ["api", "v1", "runs", run_id, "recover"]) => {
            let parsed: RecoverRunBody = serde_json::from_slice(body)?;
            let report = ledger.recover_run(run_id, &parsed.actor)?;
            Ok(HttpResponse::json(200, &json!(report)))
        }
        ("POST", ["api", "v1", "recovery", "reap-leases"]) => {
            let report = ledger.reap_expired_leases()?;
            Ok(HttpResponse::json(200, &json!(report)))
        }
        ("GET", ["api", "v1", "events"]) => {
            let mut events = ledger.list_events(None, 200)?;
            events.reverse();
            Ok(HttpResponse::json(200, &json!(events)))
        }
        ("GET", ["api", "v1", "merge-queue"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_merge_queue(None)?),
        )),
        ("POST", ["api", "v1", "merge-queue", queue_id, "approve"]) => {
            let parsed: ApproveBody = serde_json::from_slice(body)?;
            let item = ledger.approve_merge_queue_item(queue_id, &parsed.actor)?;
            Ok(HttpResponse::json(200, &json!(item)))
        }
        // The CEO answers "merge?" with yes: approve, merge into the base branch, delete the
        // work branch (D-033). Never pushes.
        ("POST", ["api", "v1", "merge-queue", queue_id, "merge"]) => {
            let parsed: ApproveBody = serde_json::from_slice(body)?;
            let outcome = crate::merge::approve_and_merge(ledger, queue_id, &parsed.actor)?;
            Ok(HttpResponse::json(200, &json!(outcome)))
        }
        // Revert one already-merged item by adding a new `git revert` commit on the base branch
        // (D-037). Person actors only; never resets, forces or pushes.
        ("POST", ["api", "v1", "merge-queue", queue_id, "revert"]) => {
            let parsed: RevertMergeBody = if body.is_empty() {
                RevertMergeBody {
                    actor: String::new(),
                    reason: None,
                }
            } else {
                serde_json::from_slice(body)?
            };
            let outcome = crate::merge::revert_merge(
                ledger,
                queue_id,
                &parsed.actor,
                parsed.reason.as_deref(),
            )?;
            Ok(HttpResponse::json(200, &json!(outcome)))
        }
        ("POST", ["api", "v1", "merge-queue", queue_id, "record-merged"]) => {
            let parsed: RecordMergedBody = serde_json::from_slice(body)?;
            let item = ledger.record_human_merge(queue_id, &parsed.merge_commit, &parsed.actor)?;
            Ok(HttpResponse::json(200, &json!(item)))
        }
        // Officially reject/discard a stale merge queue item (person actors only; records audit
        // event in the same transaction and never touches main or deletes DB rows).
        ("POST", ["api", "v1", "merge-queue", queue_id, "reject"])
        | ("POST", ["api", "v1", "merge-queue", queue_id, "discard"]) => {
            let parsed: RevertMergeBody = if body.is_empty() {
                RevertMergeBody {
                    actor: String::new(),
                    reason: None,
                }
            } else {
                serde_json::from_slice(body)?
            };
            let item = ledger.reject_merge_queue_item(
                queue_id,
                &parsed.actor,
                parsed.reason.as_deref(),
            )?;
            Ok(HttpResponse::json(200, &json!(item)))
        }
        ("GET", ["api", "v1", "handovers"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_handovers(None)?),
        )),
        ("POST", ["api", "v1", "handovers"]) => {
            let parsed: HandoverCreateBody = serde_json::from_slice(body)?;
            let record = ledger.create_handover(HandoverCreateInput {
                from_run_id: parsed.from_run_id,
                to_employee_id: parsed.to_employee_id,
                pending_items: parsed.pending_items,
                failure_reason: parsed.failure_reason.filter(|s| !s.trim().is_empty()),
                next_command: parsed.next_command,
            })?;
            Ok(HttpResponse::json(200, &json!(record)))
        }
        ("POST", ["api", "v1", "handovers", handover_id, "accept"]) => {
            let parsed: AcceptHandoverBody = serde_json::from_slice(body)?;
            let res = ledger.accept_handover(HandoverAcceptInput {
                handover_id: (*handover_id).to_string(),
                actor: parsed.actor,
                acceptance_note: parsed.note,
                provider_override: parsed.provider_override.filter(|s| !s.trim().is_empty()),
                model_override: parsed.model_override.filter(|s| !s.trim().is_empty()),
                reasoning_override: parsed.reasoning_override.filter(|s| !s.trim().is_empty()),
            })?;
            Ok(HttpResponse::json(200, &json!(res)))
        }
        ("GET", ["api", "v1", "telegram", "outbox"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.list_telegram_outbox(50)?),
        )),
        ("GET", ["api", "v1", "telegram", "readiness"]) => {
            let cfg = TelegramBotConfig::from_env();
            let last_update_id = ledger.get_telegram_last_update_id(&cfg.bot_key())?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "readiness": cfg.readiness(),
                    "last_update_id": last_update_id
                }),
            ))
        }
        ("POST", ["api", "v1", "telegram", "sync-once"]) => {
            let cfg = TelegramBotConfig::from_env();
            let report = ledger.sync_telegram_once(&cfg, &ReqwestTelegramTransport, 20)?;
            Ok(HttpResponse::json(200, &json!(report)))
        }
        ("POST", ["api", "v1", "telegram", "ingest"]) => {
            let parsed: TelegramIngestBody = serde_json::from_slice(body)?;
            let report = ledger.ingest_telegram_command(TelegramIngressInput {
                chat_id: parsed.chat_id,
                origin_message_id: parsed.origin_message_id,
                actor: parsed.actor,
                text: parsed.text,
            })?;
            Ok(HttpResponse::json(200, &json!(report)))
        }
        ("POST", ["api", "v1", "telegram", "outbox", outbox_id, "approve"]) => {
            let parsed: ApproveBody = serde_json::from_slice(body)?;
            let item = ledger.approve_telegram_outbox(outbox_id, &parsed.actor)?;
            Ok(HttpResponse::json(200, &json!(item)))
        }
        ("POST", ["api", "v1", "telegram", "outbox", outbox_id, "sent"]) => {
            let parsed: TelegramSentBody = serde_json::from_slice(body)?;
            let item = ledger.record_telegram_outbox_sent(outbox_id, &parsed.receipt_id)?;
            Ok(HttpResponse::json(200, &json!(item)))
        }
        ("GET", ["api", "v1", "memory"]) => Ok(HttpResponse::json(
            200,
            &json!(ledger.query_memory(None, None, true)?),
        )),
        ("POST", ["api", "v1", "memory", "remember"]) => {
            let parsed: RememberBody = serde_json::from_slice(body)?;
            let res = ledger.remember_explicit(ExplicitMemoryInput {
                source_message: format!("기억해: {}", parsed.content),
                content: parsed.content,
                scope: parsed.scope,
                project_id: parsed.project_id.filter(|s| !s.trim().is_empty()),
                actor: parsed.actor,
                expires_at: None,
            })?;
            Ok(HttpResponse::json(200, &json!(res)))
        }
        ("POST", ["api", "v1", "memory", memory_id, "revise"]) => {
            let parsed: MemoryReviseBody = serde_json::from_slice(body)?;
            let item = ledger.revise_memory(MemoryReviseInput {
                supersedes_memory_id: (*memory_id).to_string(),
                new_content: parsed.new_content,
                actor: parsed.actor,
                verification_status: parsed.verification_status,
            })?;
            Ok(HttpResponse::json(200, &json!(item)))
        }
        // 구독형 AI의 주간 한도 남은 양 (로그인 정보는 읽지 않고, PC에 남은 사용량 숫자만 읽는다)
        ("GET", ["api", "v1", "limits"]) => Ok(HttpResponse::json(
            200,
            &limits::snapshot(&limits::LimitSources::from_env(), limits::now_seconds()),
        )),
        ("GET", ["api", "v1", "probe"]) => {
            let results: Vec<Value> = run_all_probes()
                .into_iter()
                .map(|r| serde_json::from_str(&r.to_json()).unwrap_or_else(|_| json!({})))
                .collect();
            Ok(HttpResponse::json(200, &json!(results)))
        }
        ("POST", ["api", "v1", "probe"]) => {
            let parsed: ProbeBody = if body.is_empty() {
                ProbeBody {
                    only: default_probe_only(),
                }
            } else {
                serde_json::from_slice(body)?
            };
            let selection = ProbeSelection::parse(&parsed.only).ok_or_else(|| {
                CoreError::InvalidState(format!("unknown probe selection {}", parsed.only))
            })?;
            let raw_results = if selection == ProbeSelection::All {
                run_all_probes()
            } else {
                vec![run_selected_probe(selection)]
            };
            let results: Vec<Value> = raw_results
                .into_iter()
                .map(|r| serde_json::from_str(&r.to_json()).unwrap_or_else(|_| json!({})))
                .collect();
            Ok(HttpResponse::json(200, &json!(results)))
        }
        ("GET", ["api", "v1", "settings"]) => {
            let readiness = vec![
                CodexExecAdapter::from_env_with_model("gpt-6.1-sol").readiness(),
                ClaudeCliAdapter::claude_from_env().readiness(),
                GeminiCliAdapter::gemini_from_env().readiness(),
                InferHubAdapter::deepseek_from_env().readiness(),
                InferHubAdapter::kimi_from_env().readiness(),
            ];
            let catalog = provider_catalog();
            let council_leads: Vec<Value> = ["elvin", "levi", "hange"]
                .iter()
                .filter_map(|id| ledger.get_employee(id).ok().flatten())
                .map(|emp| json!(emp))
                .collect();
            let policy = TimeoutPolicy::default();
            let outbox = ledger.list_telegram_outbox(20)?;
            let telegram_cfg = TelegramBotConfig::from_env();
            let telegram_last_update_id =
                ledger.get_telegram_last_update_id(&telegram_cfg.bot_key())?;
            Ok(HttpResponse::json(
                200,
                &json!({
                    "default_concept": "shiganshina",
                    "readiness": readiness,
                    "provider_catalog": catalog,
                    "council_leads": council_leads,
                    "timeout_defaults_seconds": {
                        "elvin_gpt_6_1_sol": policy.resolve("openai-codex", Some("gpt-6.1-sol"), &Default::default()),
                        "levi_deepseek_v4_1_flash": policy.resolve("inferhub", Some("deepseek-v4.1-flash"), &Default::default()),
                        "hange_kimi_k3_1_pro": policy.resolve("inferhub", Some("kimi-k3.1-pro"), &Default::default())
                    },
                    "telegram_bot_readiness": telegram_cfg.readiness(),
                    "telegram_last_update_id": telegram_last_update_id,
                    "telegram_outbox_recent": outbox
                }),
            ))
        }
        _ => Ok(HttpResponse::error(
            404,
            format!("unknown API route {path}"),
        )),
    }
}

pub(crate) type CouncilProviderTriplet = (
    Box<dyn ModelProvider>,
    Box<dyn ModelProvider>,
    Box<dyn ModelProvider>,
);

pub(crate) fn resolve_council_providers_from_ledger(
    ledger: &Ledger,
) -> CoreResult<CouncilProviderTriplet> {
    let pick = |id: &str,
                fallback_provider: &str,
                fallback_model: &str,
                fallback_effort: &str|
     -> CoreResult<Box<dyn ModelProvider>> {
        let (provider_id, model_id, effort) = match ledger.get_employee(id)? {
            Some(emp) => (
                emp.default_provider,
                emp.default_model_id,
                emp.default_reasoning_effort,
            ),
            None => (
                fallback_provider.to_string(),
                fallback_model.to_string(),
                fallback_effort.to_string(),
            ),
        };
        resolve_provider_with_effort(&provider_id, &model_id, Some(&effort))
            .map_err(CoreError::InvalidState)
    };
    let elvin = pick("elvin", "openai-codex", "gpt-6.1-sol", "high")?;
    let levi = pick("levi", "claude-cli", "claude-sonnet-4-6", "high")?;
    let hange = pick("hange", "inferhub", "deepseek-v4.1-flash", "medium")?;
    Ok((elvin, levi, hange))
}

/// 서버가 내부에서만 붙이는 표시: 올린 파일이 허용 크기를 넘어 본문을 읽지 않았다.
const BODY_TOO_LARGE_HEADER: &str = "x-v2-internal-body-too-large";

fn read_http_request(stream: &mut TcpStream) -> CoreResult<Option<HttpRequest>> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(None);
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(None);
    }
    let method = parts[0].to_string();
    let path = parts[1].to_string();
    let mut headers = HashMap::new();
    let mut content_length = 0usize;
    // 평소 요청은 1MB 까지만 읽는다. 첨부 파일 올리기만 더 크게 받는다.
    let is_upload = method == "POST" && path.starts_with("/api/v1/attachments");
    let mut too_large = false;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                let declared: usize = val.parse().unwrap_or(0);
                if is_upload {
                    too_large = declared > attachments::MAX_ATTACHMENT_BYTES;
                    content_length = if too_large { 0 } else { declared };
                } else {
                    content_length = declared.min(1_048_576);
                }
            }
            if key == "cookie" {
                headers
                    .entry(key)
                    .and_modify(|existing: &mut String| {
                        existing.push_str("; ");
                        existing.push_str(&val);
                    })
                    .or_insert(val);
            } else {
                headers.insert(key, val);
            }
        }
    }
    if too_large {
        headers.insert(BODY_TOO_LARGE_HEADER.to_string(), "1".to_string());
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }
    Ok(Some(HttpRequest {
        method,
        path,
        headers,
        body,
    }))
}

fn write_http_response(stream: &mut TcpStream, resp: &HttpResponse) -> CoreResult<()> {
    let mut header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n",
        resp.status,
        HttpResponse::status_text(resp.status),
        resp.content_type,
        resp.body.len()
    );
    for (name, value) in &resp.extra_headers {
        header.push_str(&format!("{name}: {value}\r\n"));
    }
    header.push_str("\r\n");
    stream.write_all(header.as_bytes())?;
    stream.write_all(&resp.body)?;
    stream.flush()?;
    Ok(())
}

fn elvin_dispatch_record_to_json(rec: &ElvinDispatchRecord, deduplicated: bool) -> Value {
    match rec.status.as_str() {
        "dispatched" | "clarify" => {
            if let Some(ref res) = rec.result {
                let mut out = json!(res);
                out["dispatch_id"] = json!(rec.idempotency_key);
                out["deduplicated"] = json!(deduplicated);
                return out;
            }
            json!({
                "status": rec.status,
                "dispatch_id": rec.idempotency_key,
                "deduplicated": deduplicated,
                "tasks": [],
                "summary_ko": "엘빈 분류가 완료되었습니다.",
            })
        }
        "cancelled" => json!({
            "status": "cancelled",
            "dispatch_id": rec.idempotency_key,
            "deduplicated": deduplicated,
            "tasks": [],
            "summary_ko": "대표님이 접수 중 작업을 취소했습니다.",
        }),
        "failed" => json!({
            "status": "failed",
            "dispatch_id": rec.idempotency_key,
            "deduplicated": deduplicated,
            "tasks": [],
            "error": rec.error.clone().unwrap_or_else(|| "자동 분류에 실패했습니다.".to_string()),
        }),
        _ => json!({
            "status": "accepted",
            "dispatch_id": rec.idempotency_key,
            "deduplicated": deduplicated,
            "tasks": [],
            "summary_ko": "이미 접수되어 엘빈이 분류 중입니다.",
        }),
    }
}

/// Runs read-only 3-minute engineering study Q&A directly inside a task modal (no new task card,
/// no file edits, persisted per task in `task_study_messages` for instant reopen & multi-turn Q&A).
fn run_inline_task_study(
    ledger: &mut Ledger,
    task_id: &str,
    question: Option<&str>,
    regenerate: bool,
) -> CoreResult<Value> {
    let task = ledger
        .get_task(task_id)?
        .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
    let project = ledger
        .get_project(&task.project_id)?
        .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
    let trimmed_q = question.map(str::trim).filter(|s| !s.is_empty());
    let history = ledger.list_task_study_messages(task_id)?;

    if trimmed_q.is_none() && !regenerate && !history.is_empty() {
        let last_md = history
            .iter()
            .rev()
            .find(|m| m.role == "elvin")
            .map(|m| m.body_text.clone())
            .unwrap_or_default();
        return Ok(json!({
            "task_id": task_id,
            "cached": true,
            "reply_md": last_md,
            "messages": history,
        }));
    }

    let is_followup = trimmed_q.is_some();
    let is_rederive = trimmed_q
        .is_some_and(|q| q.contains("역질문") || q.to_ascii_lowercase().contains("rederive"));
    let study_effort = "low";

    let elvin_emp = ledger
        .get_employee("elvin")?
        .ok_or_else(|| CoreError::InvalidState("elvin employee record is missing".to_string()))?;
    let fast_model_id =
        resolve_fast_study_model(&elvin_emp.default_provider, &elvin_emp.default_model_id);
    let adapter = resolve_provider_with_effort(
        &elvin_emp.default_provider,
        &fast_model_id,
        Some(study_effort),
    )
    .map_err(CoreError::InvalidState)?;

    let runs = ledger.list_runs_for_task(task_id).unwrap_or_default();
    let latest_run = runs.last();
    let worker_summary = latest_run
        .and_then(|r| ledger.latest_worker_summary(&r.id).ok().flatten())
        .unwrap_or_default();

    let consult_report = ledger
        .list_events(Some(task_id), 80)
        .unwrap_or_default()
        .into_iter()
        .rev()
        .find_map(|ev| {
            let v: Value = serde_json::from_str(&ev.payload_json).ok()?;
            v.pointer("/detail/report_ko")
                .or_else(|| v.get("report_ko"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default();

    let system_prompt = if is_rederive {
        "\
당신은 비개발자 대표님 전담 CTO 튜터 '엘빈'입니다. 현재 모달 안의 '원리 3분 공부방'에서 **원탁회의 없이 1:1 직통으로 `rederive (설계 역도출)` 훈련**을 진행 중입니다.\n\
\n\
## 규칙 (설명 먼저 하지 말고, 대표님이 직접 원리를 발명하게 유도)\n\
1. **읽기 전용**: 파일을 절대 수정·삭제하지 마세요. 실제 코드 확인이 필요하면 읽기 전용으로만 확인하세요.\n\
2. **정답·전문 용어를 먼저 말하지 마세요**: 이 작업의 핵심 설계 문제 딱 1개를 골라, 기술 용어 없이 현실 상황 2~3줄로 던지고 \"대표님이라면 처음에 어떻게 푸시겠어요?\"라고 물어보세요.\n\
3. 대표님이 답하면: 맞은 점 1줄 칭찬 → 현실 제약 조건 1개 추가(\"만약 동시에 2명이 누르면 ~ 문제가 생겨요. 어떻게 보완할까요?\"). 막히면 쉬운 선택지 2~3개를 제시하세요.\n\
4. 대표님이 실제 구조에 도달하면 즉시 축하하며 **정식 영문 용어 = 1줄 비유**, 우리 실제 파일 위치, 그리고 `다음에 이렇게 시켜 보세요:` 주문 문장 1줄을 알려 주세요.\n\
5. 한 문단 3줄 이하, 자연스러운 한국어 문장, 장황한 서론·JSON 태그·`[[V2_NEXT_CHOICES:...]]` 출력 금지."
    } else if is_followup {
        "\
당신은 비개발자 대표님 전담 CTO 튜터 '엘빈'입니다. 현재 모달 안의 '원리 3분 공부방'에서 원탁회의 없이 대표님의 30초 퀴즈 답변이나 꼬리 질문('왜?')에 1:1 직통으로 답하고 있습니다.\n\
\n\
## 규칙 (CTO 오케스트레이터 1:1 직통 튜터)\n\
1. **읽기 전용**: 파일을 절대 수정·삭제하지 마세요. 실제 코드 확인이 필요하면 읽기 전용으로만 확인하세요.\n\
2. 대표님이 퀴즈·역질문에 답했으면: 맞은 부분과 놓친 부분을 구체적으로 짚어 칭찬·교정하고, 자연스럽게 다음 1단계(또는 정식 영문 용어)로 이어 주세요.\n\
3. 대표님이 꼬리 질문('왜?', '없으면 어떡해?')을 했으면: 일상 비유 1~2줄 + **5층 지도(1층 UI / 2층 API / 3층 로직 / 4층 DB / 5층 환경)** 중 어느 층 문제인지 + 실제 중간 과정 2~3단계 + 우리 사업에서 왜 중요한지 짧고 명확하게 설명하세요.\n\
4. 처음 나오는 핵심 개발 용어는 반드시 `정식 영문 용어 = 1줄 비유` 형식으로 쓰고, 한 문단 3줄 이하로 간결하게 답하세요. 장황한 서론·JSON 태그·`[[V2_NEXT_CHOICES:...]]` 출력 금지."
    } else {
        "\
당신은 비개발자 대표님 전담 CTO 튜터 '엘빈'입니다. 대표님이 방금 보고 있는 작업 창 안에서 바로 읽는 **'원리 3분 공부 노트'**를 작성하세요.\n\
\n\
## 규칙 (CTO 오케스트레이터 실전 학습 — 문법 암기 금지, 시스템 감각 집중)\n\
1. **실제 코드 기반 (읽기 전용)**: 파일을 수정하지 말고, 필요하면 프로젝트 폴더에서 관련 파일만 읽기 전용으로 확인해 우리 실제 사업 코드 기준으로 설명하세요. (`.env`·비밀키는 절대 열거나 출력 금지)\n\
2. **정확히 4단 구성으로 3분 안에 읽히게 작성 (컨셉 예산 = 딱 1개)**:\n\
   - `### 1. 쉬운 비유 2줄`: 이 작업이 하는 일을 일상 비유 2줄로 요약\n\
   - `### 2. 5층 지도 위치 & 중간 과정 흐름`: 먼저 `1층 UI / 2층 API / 3층 로직 / 4층 DB / 5층 환경` 중 어느 층을 건드렸는지 1줄로 찍고, 데이터가 어디서 들어와 → 어떤 중간 단계를 거쳐 → 어디서 바뀌었는지(또는 막혔는지) 3~5단계 화살표로 구체적으로 표시\n\
   - `### 3. 오늘의 핵심 개발 개념 1개`: 이 작업에서 대표님이 꼭 알면 좋은 핵심 개념 **딱 1개**만 골라 첫 줄에 `- **오늘의 핵심 개념:** `정식 영문 용어` = 쉬운 1줄 비유` 형식으로 적고, 아래에 ① 없으면 우리 사업에서 나는 사고 ② `Blast Radius (폭발 반경)` 또는 대안 트레이드오프 1줄 ③ `- **다음에 이렇게 시켜 보세요:** \"...\"` 실전 주문 문장 1줄을 정리\n\
   - `### 4. 30초 확인 질문 1개`: 대표님이 아래 입력창에 한 줄로 바로 답해볼 수 있는 쉽고 구체적인 질문 1개 (원탁회의 없이 바로 1:1 피드백)\n\
3. **금지**: 조사 생략·번역투 명사 나열, 코드 문법 암기식 설명, 긴 코드 덤프, `[[V2_NEXT_CHOICES:...]]`, JSON 껍데기, 내부 도구 태그."
    };

    let mut ctx_parts = vec![
        format!("프로젝트: {} ({})", project.name, project.id),
        format!("프로젝트 폴더: {}", project.repository_root),
        format!("작업 제목: {}", task.title.trim()),
    ];
    let desc_clip: String = task.description.trim().chars().take(1500).collect();
    if !desc_clip.is_empty() {
        ctx_parts.push(format!("[작업 요청 내용]\n{desc_clip}"));
    }
    if let Some(run) = latest_run {
        ctx_parts.push(format!(
            "[최근 실행 상태] state={}, model={}/{}",
            run.state, run.resolved_provider, run.resolved_model_id
        ));
    }
    if !worker_summary.trim().is_empty() {
        let clip: String = worker_summary.trim().chars().take(1500).collect();
        ctx_parts.push(format!("[작업 완료 요약]\n{clip}"));
    }
    if !consult_report.is_empty() {
        let clip: String = consult_report.chars().take(2000).collect();
        ctx_parts.push(format!("[직전 엘빈 보고서]\n{clip}"));
    }
    if !history.is_empty() {
        let hist_lines: Vec<String> = history
            .iter()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| {
                let who = if m.role == "ceo" {
                    "대표님"
                } else {
                    "엘빈"
                };
                let body: String = m.body_text.chars().take(900).collect();
                format!("[{who}]\n{body}")
            })
            .collect();
        ctx_parts.push(format!(
            "[지금까지의 공부 대화]\n{}",
            hist_lines.join("\n\n")
        ));
    }
    if let Some(q) = trimmed_q {
        ctx_parts.push(format!("[대표님의 답변 / 꼬리 질문]\n{q}"));
    } else {
        ctx_parts.push(
            "위 작업을 바탕으로 대표님용 '원리 3분 공부 노트' 4단 구성을 작성해 주세요."
                .to_string(),
        );
    }

    let timeout_seconds = std::env::var("V2_ELVIN_STUDY_TIMEOUT_SECONDS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v >= 30)
        .unwrap_or(180);

    let mut used_model_id = fast_model_id.clone();
    let mut req = ModelRequest {
        provider_id: elvin_emp.default_provider.clone(),
        model_id: fast_model_id.clone(),
        system_prompt: system_prompt.to_string(),
        user_prompt: ctx_parts.join("\n\n"),
        frozen_packet_hash: crate::core::hash_text(&format!(
            "task-study|{task_id}|{}|{}",
            history.len(),
            trimmed_q.unwrap_or("init")
        )),
        timeout_seconds,
        execution_mode: ExecutionMode::CouncilReview,
        metadata: json!({
            "actor": "elvin",
            "channel": "task_study",
            READ_ONLY_REPO_DIR_METADATA_KEY: project.repository_root,
            ALLOW_EXTERNAL_TOOLS_METADATA_KEY: false,
            "reasoning_effort": study_effort,
        }),
    };

    let mut resp = adapter.complete(&req);
    if resp.status != ModelResponseStatus::Succeeded && fast_model_id != elvin_emp.default_model_id
    {
        if let Ok(fallback_adapter) = resolve_provider_with_effort(
            &elvin_emp.default_provider,
            &elvin_emp.default_model_id,
            Some("low"),
        ) {
            used_model_id = elvin_emp.default_model_id.clone();
            req.model_id = used_model_id.clone();
            resp = fallback_adapter.complete(&req);
        }
    }
    if resp.status != ModelResponseStatus::Succeeded {
        let err_msg = resp
            .error_message
            .unwrap_or_else(|| format!("엘빈 3분 공부 응답 실패 ({:?})", resp.status));
        return Err(CoreError::InvalidState(err_msg));
    }
    let cleaned = strip_leaked_tool_markup(&resp.text);
    let safe_reply = redact_secrets_preserving_newlines(cleaned.trim());
    if safe_reply.is_empty() {
        return Err(CoreError::InvalidState(
            "엘빈이 빈 공부 노트를 반환했습니다.".to_string(),
        ));
    }

    if let Some(q) = trimmed_q {
        ledger.append_task_study_message(task_id, "ceo", q)?;
    }
    ledger.append_task_study_message(task_id, "elvin", &safe_reply)?;
    let _ = record_learning_journal_from_markdown(&project.id, &safe_reply);
    let updated = ledger.list_task_study_messages(task_id)?;
    Ok(json!({
        "task_id": task_id,
        "cached": false,
        "model_used": used_model_id,
        "reply_md": safe_reply,
        "messages": updated,
    }))
}

fn resolve_fast_study_model(provider_id: &str, default_model_id: &str) -> String {
    if let Ok(explicit) = std::env::var("V2_ELVIN_STUDY_MODEL") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    match provider_id.trim() {
        "gemini-cli" => "gemini-4-hydrogen".to_string(),
        "claude-cli" => "claude-haiku-4-5".to_string(),
        "openai-codex" => "gpt-6-luna".to_string(),
        "inferhub" => "deepseek-v4.1-flash".to_string(),
        _ => default_model_id.to_string(),
    }
}

fn default_learning_journal_path() -> Option<std::path::PathBuf> {
    if let Ok(custom) = std::env::var("V2_LEARNING_JOURNAL_PATH") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Some(std::path::PathBuf::from(trimmed));
        }
    }
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()?;
    let trimmed = home.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(
        std::path::PathBuf::from(trimmed)
            .join(".gemini")
            .join("config")
            .join("LEARNING_JOURNAL.md"),
    )
}

fn sanitize_md_cell(raw: &str, max_chars: usize) -> String {
    raw.replace('|', "/")
        .replace(['\r', '\n'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max_chars)
        .collect()
}

fn extract_learning_journal_entry(markdown: &str) -> Option<(String, String, String)> {
    let mut concept_line: Option<String> = None;
    let mut next_prompt = String::new();
    for raw_line in markdown.lines() {
        let trimmed = raw_line.trim().trim_start_matches(['-', '*', '•', ' ']);
        if concept_line.is_none()
            && (trimmed.contains("오늘의 핵심 개념") || trimmed.contains("핵심 개발 개념"))
        {
            if let Some((_, after)) = trimmed.split_once(':') {
                let candidate = after.trim().trim_matches('*').trim();
                if candidate.chars().count() >= 4 {
                    concept_line = Some(candidate.to_string());
                }
            }
        }
        if next_prompt.is_empty()
            && (trimmed.contains("다음에 이렇게 시켜 보세요") || trimmed.contains("다음 주문 문장"))
        {
            if let Some((_, after)) = trimmed.split_once(':') {
                let candidate = after.trim().trim_matches(['*', '"', '\'']).trim();
                if !candidate.is_empty() {
                    next_prompt = candidate.to_string();
                }
            }
        }
    }
    let raw_concept = concept_line?;
    // Split into term + analogy/summary by `=`, `—`, or ` - `
    let (term_raw, summary_raw) = if let Some((lhs, rhs)) = raw_concept.split_once('=') {
        (lhs, rhs)
    } else if let Some((lhs, rhs)) = raw_concept.split_once('—') {
        (lhs, rhs)
    } else if let Some((lhs, rhs)) = raw_concept.split_once(" - ") {
        (lhs, rhs)
    } else if let Some(idx) = raw_concept.find('(') {
        (&raw_concept[..idx], &raw_concept[idx..])
    } else {
        (raw_concept.as_str(), raw_concept.as_str())
    };
    let term = sanitize_md_cell(term_raw.trim().trim_matches(['*', '`', ' ']), 72);
    if term.chars().count() < 2 {
        return None;
    }
    let summary = sanitize_md_cell(summary_raw.trim().trim_matches(['*', ' ']), 140);
    let prompt = if next_prompt.is_empty() {
        "-".to_string()
    } else {
        sanitize_md_cell(&next_prompt, 120)
    };
    Some((term, summary, prompt))
}

pub(crate) fn record_learning_journal_to_path(
    journal_path: &std::path::Path,
    project_id: &str,
    markdown: &str,
) -> bool {
    let Some((term, summary, next_prompt)) = extract_learning_journal_entry(markdown) else {
        return false;
    };
    if !journal_path.exists() {
        return false;
    }
    let Ok(existing) = std::fs::read_to_string(journal_path) else {
        return false;
    };
    let norm_term = term.to_ascii_lowercase();
    if existing
        .to_ascii_lowercase()
        .contains(&format!("`{norm_term}`"))
        || existing
            .to_ascii_lowercase()
            .contains(&format!("| {norm_term} "))
    {
        return false;
    }
    let day = today_kst_ymd();
    let proj = sanitize_md_cell(project_id, 40);
    let row = format!("| {day} | {proj} | `{term}` | {summary} | {next_prompt} |\n");
    let mut updated = existing;
    if !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(&row);
    std::fs::write(journal_path, updated).is_ok()
}

fn today_kst_ymd() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
        + 9 * 3600;
    let z = secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

pub(crate) fn record_learning_journal_from_markdown(project_id: &str, markdown: &str) -> bool {
    if cfg!(test) {
        return false;
    }
    let Some(path) = default_learning_journal_path() else {
        return false;
    };
    record_learning_journal_to_path(&path, project_id, markdown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EmployeeInput, ProjectInput};

    fn make_req(method: &str, path: &str, token: Option<&str>, body: &[u8]) -> HttpRequest {
        let mut headers = HashMap::new();
        if let Some(t) = token {
            headers.insert("authorization".to_string(), format!("Bearer {t}"));
        }
        HttpRequest {
            method: method.to_string(),
            path: path.to_string(),
            headers,
            body: body.to_vec(),
        }
    }

    #[test]
    fn api_requires_auth_and_serves_scout_pwa_and_projections() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .init_project(ProjectInput {
                project_id: Some("wall-maria".to_string()),
                name: "Wall Maria".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "codex/maria".to_string(),
                summary: "PWA API test".to_string(),
                objective: "Serve authenticated Scout HQ".to_string(),
                scope: vec!["v2/**".to_string()],
                prohibited_scope: vec!["main".to_string()],
                constraints: vec!["SQLite".to_string()],
                acceptance: vec!["tests".to_string()],
            })
            .expect("project");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "scout-01".to_string(),
                display_name: "Scout 01".to_string(),
                default_provider: "openai-codex".to_string(),
                default_model_id: "gpt-6.1-sol".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec!["rust".to_string()],
                availability: "available".to_string(),
            })
            .expect("emp");

        let token = "test-session-token-123";

        // Public PWA shell assets serve 200
        let html = route_request(&mut ledger, &make_req("GET", "/", None, &[]), token);
        assert_eq!(html.status, 200);
        assert!(String::from_utf8_lossy(&html.body).contains("조사병단 에이전트"));

        let svg = route_request(
            &mut ledger,
            &make_req("GET", "/crest.svg", None, &[]),
            token,
        );
        assert_eq!(svg.status, 200);

        // Unauthenticated API is rejected 401
        let unauth = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/dashboard", None, &[]),
            token,
        );
        assert_eq!(unauth.status, 401);

        // Authenticated dashboard & summary & settings work
        let dash = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/dashboard", Some(token), &[]),
            token,
        );
        assert_eq!(dash.status, 200);
        let dash_json: Value = serde_json::from_slice(&dash.body).expect("json");
        assert_eq!(dash_json["employee_count"], 1);
        assert_eq!(dash_json["projects"][0]["id"], "wall-maria");

        let settings = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/settings", Some(token), &[]),
            token,
        );
        assert_eq!(settings.status, 200);
        let settings_text = String::from_utf8_lossy(&settings.body);
        assert!(!settings_text.contains(token));
        assert!(settings_text.contains("gpt-6.1-sol"));

        // Memory secret guard works over authenticated API too
        let secret_mem = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/memory/remember",
                Some(token),
                br#"{"content":"Bearer sk-secret-9999999","scope":"global","actor":"operator"}"#,
            ),
            token,
        );
        assert_eq!(secret_mem.status, 200);
        let mem_json: Value = serde_json::from_slice(&secret_mem.body).expect("mem json");
        assert_eq!(mem_json["saved"], false);
        assert_eq!(mem_json["policy_state"], "ask_user");
    }

    #[test]
    fn full_lifecycle_api_endpoints_work_end_to_end() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let token = "e2e-full-token";

        // 1. Create project & employee & update employee
        let proj_res = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/projects",
                Some(token),
                br#"{"project_id":"shiganshina","name":"Shiganshina Ops","objective":"Ship full V2 features"}"#,
            ),
            token,
        );
        assert_eq!(proj_res.status, 200);

        let emp_res = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/employees",
                Some(token),
                br#"{"employee_id":"jean","display_name":"Jean","default_provider":"fixture","default_model_id":"fixture-v1"}"#,
            ),
            token,
        );
        assert_eq!(emp_res.status, 200);

        let emp_upd = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/employees/jean/update",
                Some(token),
                br#"{"default_model_id":"fixture-v2","availability":"available","actor":"operator"}"#,
            ),
            token,
        );
        assert_eq!(emp_upd.status, 200);
        let emp_json: Value = serde_json::from_slice(&emp_upd.body).expect("emp");
        assert_eq!(emp_json["default_model_id"], "fixture-v2");

        // 2. Create task & run council (disagree -> hange called)
        let task_res = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/projects/shiganshina/tasks",
                Some(token),
                br#"{"title":"Verify full flow","description":"End-to-end API flow"}"#,
            ),
            token,
        );
        assert_eq!(task_res.status, 200);
        let task_json: Value = serde_json::from_slice(&task_res.body).expect("task");
        let task_id = task_json["id"].as_str().expect("task_id");

        let council_res = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/tasks/{task_id}/council"),
                Some(token),
                br#"{"mode":"disagree"}"#,
            ),
            token,
        );
        assert_eq!(council_res.status, 200);
        let council_json: Value = serde_json::from_slice(&council_res.body).expect("council");
        assert_eq!(council_json["hange_called"], true);

        // 3. Create project assignment, run, artifact, review, merge-queue approve & record-merged
        let assign_res = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/projects/shiganshina/assignments",
                Some(token),
                br#"{"employee_id":"jean","reviewer":"levi","scope":["v2/**"]}"#,
            ),
            token,
        );
        assert_eq!(assign_res.status, 200);

        let run_res = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/tasks/{task_id}/runs"),
                Some(token),
                br#"{"employee_id":"jean"}"#,
            ),
            token,
        );
        assert_eq!(run_res.status, 200);
        let run_json: Value = serde_json::from_slice(&run_res.body).expect("run");
        let run_id = run_json["id"].as_str().expect("run_id");

        let art_res = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/runs/{run_id}/artifacts"),
                Some(token),
                br#"{"summary":"implemented feature","test_command":"cargo test","test_exit_code":0,"test_output":"ok"}"#,
            ),
            token,
        );
        assert_eq!(art_res.status, 200);
        let art_json: Value = serde_json::from_slice(&art_res.body).expect("art");
        let art_id = art_json["id"].as_str().expect("art_id");

        let rev_res = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/runs/{run_id}/reviews"),
                Some(token),
                format!(r#"{{"artifact_id":"{art_id}","verdict":"pass","reviewer":"levi"}}"#)
                    .as_bytes(),
            ),
            token,
        );
        assert_eq!(rev_res.status, 200);

        let mq_enq = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/runs/{run_id}/enqueue-merge"),
                Some(token),
                b"{}",
            ),
            token,
        );
        assert_eq!(mq_enq.status, 200);
        let mq_json: Value = serde_json::from_slice(&mq_enq.body).expect("mq");
        let mq_id = mq_json["id"].as_str().expect("mq_id");
        assert_eq!(mq_json["check_weakening_count"], 0);

        // D-031: a Run whose change weakened a test waits for a person before approval.
        ledger
            .record_check_weakenings(
                "shiganshina",
                task_id,
                run_id,
                &[crate::weakening::WeakeningFinding {
                    kind: crate::weakening::KIND_TEST_CASES_REMOVED.to_string(),
                    path: "v2/src/lib.rs".to_string(),
                    detail: "1 of the 2 test cases at the base commit are gone".to_string(),
                    evidence: vec!["empty_is_zero".to_string()],
                }],
            )
            .expect("findings");
        let run_detail = route_request(
            &mut ledger,
            &make_req("GET", &format!("/api/v1/runs/{run_id}"), Some(token), b""),
            token,
        );
        assert_eq!(run_detail.status, 200);
        let detail_json: Value = serde_json::from_slice(&run_detail.body).expect("detail");
        assert_eq!(detail_json["check_weakenings"]["approval_blocked"], true);
        assert_eq!(
            detail_json["check_weakenings"]["findings"][0]["evidence"][0],
            "empty_is_zero"
        );
        assert_eq!(detail_json["merge_queue_item"]["check_weakening_count"], 1);

        let approve_path = format!("/api/v1/merge-queue/{mq_id}/approve");
        let blocked = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &approve_path,
                Some(token),
                br#"{"actor":"operator"}"#,
            ),
            token,
        );
        assert_eq!(blocked.status, 403);
        assert!(String::from_utf8_lossy(&blocked.body).contains("acknowledge"));
        // The automatic merge names this refusal for the screen by its words.
        assert_eq!(
            crate::autopilot::merge_problem_kind(&String::from_utf8_lossy(&blocked.body)),
            "weakening"
        );

        let ack_path = format!("/api/v1/runs/{run_id}/acknowledge-weakening");
        let no_actor = route_request(
            &mut ledger,
            &make_req("POST", &ack_path, Some(token), br#"{"note":"fine"}"#),
            token,
        );
        assert_eq!(no_actor.status, 403);
        let no_note = route_request(
            &mut ledger,
            &make_req("POST", &ack_path, Some(token), br#"{"actor":"ceo"}"#),
            token,
        );
        assert_eq!(no_note.status, 400);
        let acked = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &ack_path,
                Some(token),
                br#"{"actor":"ceo","note":"the removed case is covered by a new table test"}"#,
            ),
            token,
        );
        assert_eq!(acked.status, 200);
        let ack_json: Value = serde_json::from_slice(&acked.body).expect("ack");
        assert_eq!(ack_json["actor"], "ceo");
        assert_eq!(ack_json["finding_count"], 1);

        // D-036: an independent review that did not pass shows on the Run and on its queue
        // item, and an automatic approval is refused while a person's goes through.
        ledger
            .record_independent_review(crate::review::IndependentReviewInput {
                run_id: run_id.to_string(),
                project_id: "shiganshina".to_string(),
                task_id: task_id.to_string(),
                status: crate::review::REVIEW_FAIL.to_string(),
                reviewer: "elvin".to_string(),
                reviewer_provider: "gemini-cli".to_string(),
                reviewer_model: "gemini-4-neon".to_string(),
                summary_ko: "요청한 기능 중 하나가 빠졌습니다.".to_string(),
                ..crate::review::IndependentReviewInput::default()
            })
            .expect("independent review");
        let run_detail = route_request(
            &mut ledger,
            &make_req("GET", &format!("/api/v1/runs/{run_id}"), Some(token), b""),
            token,
        );
        let detail_json: Value = serde_json::from_slice(&run_detail.body).expect("detail");
        assert_eq!(detail_json["independent_review"]["reviewed"], true);
        assert_eq!(
            detail_json["independent_review"]["automatic_approval_blocked"],
            true
        );
        assert_eq!(
            detail_json["independent_review"]["latest"]["status"],
            "fail"
        );
        assert_eq!(
            detail_json["independent_review"]["latest"]["summary_ko"],
            "요청한 기능 중 하나가 빠졌습니다."
        );
        assert_eq!(
            detail_json["merge_queue_item"]["independent_review_status"],
            "fail"
        );
        assert_eq!(
            detail_json["merge_queue_item"]["automatic_approval_blocked"],
            true
        );
        let automatic = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &approve_path,
                Some(token),
                br#"{"actor":"ceo-standing-approval"}"#,
            ),
            token,
        );
        assert_eq!(automatic.status, 403);
        assert!(
            String::from_utf8_lossy(&automatic.body).contains("independent review did not pass")
        );
        assert_eq!(
            crate::autopilot::merge_problem_kind(&String::from_utf8_lossy(&automatic.body)),
            "review_failed"
        );

        let mq_app = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/merge-queue/{mq_id}/approve"),
                Some(token),
                br#"{"actor":"operator"}"#,
            ),
            token,
        );
        assert_eq!(mq_app.status, 200);

        let mq_merged = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/merge-queue/{mq_id}/record-merged"),
                Some(token),
                br#"{"merge_commit":"abc1234def","actor":"operator"}"#,
            ),
            token,
        );
        assert_eq!(mq_merged.status, 200);
        let merged_json: Value = serde_json::from_slice(&mq_merged.body).expect("merged");
        assert_eq!(merged_json["status"], "merged");

        // 4. Telegram ingest + outbox approve + sent
        let tg_in = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/telegram/ingest",
                Some(token),
                br#"{"chat_id":"chat-1","message_id":"msg-1","actor":"operator","text":"/summary shiganshina"}"#,
            ),
            token,
        );
        assert_eq!(tg_in.status, 200);
        let tg_json: Value = serde_json::from_slice(&tg_in.body).expect("tg");
        let outbox_id = tg_json["outbox"]["id"].as_str().expect("outbox_id");

        let tg_app = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/telegram/outbox/{outbox_id}/approve"),
                Some(token),
                br#"{"actor":"operator"}"#,
            ),
            token,
        );
        assert_eq!(tg_app.status, 200);

        let tg_sent = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/telegram/outbox/{outbox_id}/sent"),
                Some(token),
                br#"{"receipt_id":"rcpt-001"}"#,
            ),
            token,
        );
        assert_eq!(tg_sent.status, 200);

        // 5. Memory remember + revise
        let mem_save = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/memory/remember",
                Some(token),
                br#"{"content":"Default stage uses Shiganshina plaza (Concept 2)","scope":"global","actor":"operator"}"#,
            ),
            token,
        );
        assert_eq!(mem_save.status, 200);
        let mem_id = serde_json::from_slice::<Value>(&mem_save.body).expect("m")["item"]
            ["memory_id"]
            .as_str()
            .expect("mem_id")
            .to_string();

        let mem_rev = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/memory/{mem_id}/revise"),
                Some(token),
                br#"{"content":"Default stage confirmed: Shiganshina plaza v2","actor":"operator","verification_status":"confirmed"}"#,
            ),
            token,
        );
        assert_eq!(mem_rev.status, 200);
        let rev_m: Value = serde_json::from_slice(&mem_rev.body).expect("rev_m");
        assert_eq!(rev_m["supersedes_memory_id"], mem_id);
    }

    #[test]
    fn attachments_upload_and_download_require_auth_and_round_trip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("v2.sqlite3");
        let upload = make_req(
            "POST",
            "/api/v1/attachments?name=%EC%BA%A1%EC%B3%90.png",
            None,
            b"fake-png",
        );
        let denied = handle_attachment_request(&upload, &db, false).expect("handled");
        assert_eq!(denied.status, 401);

        let saved = handle_attachment_request(&upload, &db, true).expect("handled");
        assert_eq!(saved.status, 200);
        let meta: Value = serde_json::from_slice(&saved.body).expect("json");
        assert_eq!(meta["name"], "캡쳐.png");
        assert_eq!(meta["size"], 8);
        let id = meta["id"].as_str().expect("id");

        let get = make_req(
            "GET",
            &format!("/api/v1/attachments/{id}/%EC%BA%A1%EC%B3%90.png"),
            None,
            &[],
        );
        assert_eq!(
            handle_attachment_request(&get, &db, false)
                .expect("handled")
                .status,
            401
        );
        let got = handle_attachment_request(&get, &db, true).expect("handled");
        assert_eq!(got.status, 200);
        assert_eq!(got.content_type, "image/png");
        assert_eq!(got.body, b"fake-png");

        let missing = make_req("GET", "/api/v1/attachments/zz/nope.png", None, &[]);
        assert_eq!(
            handle_attachment_request(&missing, &db, true)
                .expect("handled")
                .status,
            404
        );
        // 다른 주소는 건드리지 않는다
        let other = make_req("GET", "/api/v1/dashboard", None, &[]);
        assert!(handle_attachment_request(&other, &db, true).is_none());
    }

    #[test]
    fn concepts_and_sw_assets_include_live_api_wiring() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let token = "test-secret";

        let concepts_resp =
            route_request(&mut ledger, &make_req("GET", "/concepts", None, &[]), token);
        assert_eq!(concepts_resp.status, 200);
        let concepts_html = String::from_utf8_lossy(&concepts_resp.body);
        assert!(concepts_html.contains("/api/v1/dashboard"));
        assert!(concepts_html.contains("/api/v1/projects"));
        assert!(concepts_html.contains("v2-live-api-panel"));

        let app_resp = route_request(&mut ledger, &make_req("GET", "/app.js", None, &[]), token);
        assert_eq!(app_resp.status, 200);
        let app_js = String::from_utf8_lossy(&app_resp.body);
        // The project page revises goals and the village reads the autopilot (D-035) and
        // renders the 3-line receipt and one-click revert (D-037).
        assert!(app_js.contains("/goals/revise`"));
        assert!(app_js.contains("/api/v1/autopilot"));
        assert!(app_js.contains("st-receipt"));
        assert!(app_js.contains("/revert`"));

        let sw_resp = route_request(&mut ledger, &make_req("GET", "/sw.js", None, &[]), token);
        assert_eq!(sw_resp.status, 200);
        let sw_js = String::from_utf8_lossy(&sw_resp.body);
        assert!(sw_js.contains("v2-scout-hq-"));

        let tg_ready = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/telegram/readiness", Some(token), &[]),
            token,
        );
        assert_eq!(tg_ready.status, 200);
        let ready_json: Value = serde_json::from_slice(&tg_ready.body).expect("ready_json");
        assert!(ready_json["readiness"]["status"].is_string());
    }

    #[test]
    fn loopback_auto_auth_bypasses_token_while_remote_still_requires_bearer() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let token = "secret-remote-token";
        let req = make_req("GET", "/api/v1/dashboard", None, &[]);

        // Remote request (allow_loopback_bypass = false) must be blocked with 401
        let remote_resp = route_request_with_auth(&mut ledger, &req, token, false);
        assert_eq!(remote_resp.status, 401);

        // Local loopback request (allow_loopback_bypass = true) succeeds with 200 without token
        let local_resp = route_request_with_auth(&mut ledger, &req, token, true);
        assert_eq!(local_resp.status, 200);
    }

    #[test]
    fn council_leads_can_be_seeded_and_switched_across_all_four_providers() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let token = "test-token";

        // Catalog must expose Codex, Claude, Gemini, and DeepSeek/InferHub
        let cat_resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/providers/catalog", Some(token), &[]),
            token,
        );
        assert_eq!(cat_resp.status, 200);
        let catalog: Value = serde_json::from_slice(&cat_resp.body).expect("catalog");
        let ids: Vec<&str> = catalog
            .as_array()
            .expect("array")
            .iter()
            .filter_map(|e| e["provider_id"].as_str())
            .collect();
        assert!(ids.contains(&"openai-codex"));
        assert!(ids.contains(&"claude-cli"));
        assert!(ids.contains(&"gemini-cli"));
        assert!(ids.contains(&"inferhub"));

        // Seed Elvin, Levi, Hange into employees roster
        let seed_resp = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/employees/seed-council", Some(token), b"{}"),
            token,
        );
        assert_eq!(seed_resp.status, 200);
        let leads: Value = serde_json::from_slice(&seed_resp.body).expect("leads");
        assert_eq!(leads.as_array().expect("leads arr").len(), 3);

        // Reassign Hange to Gemini CLI freely
        let upd_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/employees/hange/update",
                Some(token),
                br#"{"default_provider":"gemini-cli","default_model_id":"gemini-2.5-pro","actor":"operator"}"#,
            ),
            token,
        );
        assert_eq!(upd_resp.status, 200);
        let hange: Value = serde_json::from_slice(&upd_resp.body).expect("hange");
        assert_eq!(hange["default_provider"], "gemini-cli");
        assert_eq!(hange["default_model_id"], "gemini-2.5-pro");

        // Dynamic council resolver picks up the Plan 1 seeded defaults and updated provider/model
        let (elvin, levi, hange_p) = resolve_council_providers_from_ledger(&ledger).expect("res");
        assert_eq!(elvin.provider_id(), "gemini-cli");
        assert_eq!(elvin.model_id(), Some("gemini-4-neon"));
        assert_eq!(levi.provider_id(), "claude-cli");
        assert_eq!(hange_p.provider_id(), "gemini-cli");
        assert_eq!(hange_p.model_id(), Some("gemini-2.5-pro"));
    }

    #[test]
    fn receipt_and_revert_api_endpoints_work_end_to_end_on_temp_repo() {
        let repo = tempfile::tempdir().unwrap();
        let sh = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(repo.path())
                .args(args)
                .output()
                .expect("git");
            assert!(
                out.status.success(),
                "git {:?} failed: {}",
                args,
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        sh(&["init", "-q", "-b", "main"]);
        sh(&["config", "user.name", "tester"]);
        sh(&["config", "user.email", "tester@example.com"]);
        sh(&["config", "core.autocrlf", "false"]);
        std::fs::write(repo.path().join("hello.txt"), "before\n").unwrap();
        sh(&["add", "."]);
        sh(&["commit", "-q", "-m", "base"]);
        sh(&["checkout", "-q", "-b", "tmp-work", "main"]);
        std::fs::write(repo.path().join("hello.txt"), "after\n").unwrap();
        sh(&["add", "hello.txt"]);
        sh(&["commit", "-q", "-m", "work"]);
        let sha = sh(&["rev-parse", "HEAD"]);
        sh(&["checkout", "-q", "main"]);

        let mut ledger = Ledger::open_in_memory().unwrap();
        let token = "tok-d037";
        ledger
            .init_project(ProjectInput {
                project_id: Some("p-rev".into()),
                name: "Revert Demo".into(),
                repository_root: repo.path().display().to_string(),
                base_branch: "main".into(),
                development_branch: "dev".into(),
                summary: String::new(),
                objective: "Test receipt and revert".into(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".into()],
            })
            .unwrap();
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "jean".into(),
                display_name: "Jean".into(),
                default_provider: "claude-cli".into(),
                default_model_id: "claude-sonnet-4-6".into(),
                default_reasoning_effort: "medium".into(),
                capabilities: vec![],
                availability: "available".into(),
            })
            .unwrap();
        let task = ledger
            .create_task(TaskInput {
                project_id: "p-rev".into(),
                goal_version_id: None,
                origin: "pwa".into(),
                request_hash: None,
                title: "인사말 고치기".into(),
                description: String::new(),
                policy_state: "auto_allowed".into(),
            })
            .unwrap();
        ledger.run_council(&task.id, FixtureMode::Agree).unwrap();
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
                fixture_payload: json!({
                    "preserved_commit": sha,
                    "changed_files": ["hello.txt"],
                    "verification_checks": [
                        { "command": "check", "exit_code": 0, "passed": true }
                    ]
                }),
                test_command: "check".into(),
                test_exit_code: 0,
                test_output: "ok".into(),
            })
            .unwrap();
        ledger
            .record_check_weakenings("p-rev", &task.id, &run.id, &[])
            .unwrap();
        ledger
            .create_review(ReviewInput {
                run_id: run.id.clone(),
                artifact_id: art.id,
                verdict: "pass".into(),
                reviewer: "gate-c-verifier".into(),
                checked_artifact_hash: None,
            })
            .unwrap();
        let item = ledger.enqueue_for_merge(&run.id).unwrap();
        sh(&["branch", "-m", "tmp-work", &item.branch_name]);

        // 1. Receipt endpoint and run detail include 3-line receipt.
        let rcpt_resp = route_request(
            &mut ledger,
            &make_req(
                "GET",
                &format!("/api/v1/runs/{}/receipt", run.id),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(rcpt_resp.status, 200);
        let rcpt: Value = serde_json::from_slice(&rcpt_resp.body).unwrap();
        assert_eq!(rcpt["lines"].as_array().unwrap().len(), 3);
        let detail_resp = route_request(
            &mut ledger,
            &make_req("GET", &format!("/api/v1/runs/{}", run.id), Some(token), &[]),
            token,
        );
        assert_eq!(detail_resp.status, 200);
        let detail: Value = serde_json::from_slice(&detail_resp.body).unwrap();
        assert_eq!(detail["receipt"]["lines"].as_array().unwrap().len(), 3);

        // 2. Merge via API.
        let merge_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/merge-queue/{}/merge", item.id),
                Some(token),
                br#"{"actor":"ceo"}"#,
            ),
            token,
        );
        assert_eq!(merge_resp.status, 200);
        assert_eq!(
            std::fs::read_to_string(repo.path().join("hello.txt")).unwrap(),
            "after\n"
        );

        // 3. Revert rejects missing or non-person actor (403).
        let no_actor = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/merge-queue/{}/revert", item.id),
                Some(token),
                br#"{}"#,
            ),
            token,
        );
        assert_eq!(no_actor.status, 403);
        let bot_actor = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/merge-queue/{}/revert", item.id),
                Some(token),
                br#"{"actor":"ceo-standing-approval"}"#,
            ),
            token,
        );
        assert_eq!(bot_actor.status, 403);

        // 4. Person actor reverts cleanly via API and receipt updates to reflect revert.
        let rev_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/merge-queue/{}/revert", item.id),
                Some(token),
                r#"{"actor":"ceo","reason":"이전 동작 유지"}"#.as_bytes(),
            ),
            token,
        );
        assert_eq!(rev_resp.status, 200);
        let rev_json: Value = serde_json::from_slice(&rev_resp.body).unwrap();
        assert_eq!(rev_json["item"]["status"], "reverted");
        assert_eq!(
            std::fs::read_to_string(repo.path().join("hello.txt")).unwrap(),
            "before\n"
        );
        let rcpt_after = route_request(
            &mut ledger,
            &make_req(
                "GET",
                &format!("/api/v1/runs/{}/receipt", run.id),
                Some(token),
                &[],
            ),
            token,
        );
        let rcpt_after_json: Value = serde_json::from_slice(&rcpt_after.body).unwrap();
        assert!(rcpt_after_json["line1_what"]
            .as_str()
            .unwrap()
            .contains("되돌림"));

        // 5. D-038 worker-context preview endpoint requires auth and returns revert + memories.
        let unauth_ctx = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/projects/p-rev/worker-context", None, &[]),
            token,
        );
        assert_eq!(unauth_ctx.status, 401);
        let ctx_resp = route_request(
            &mut ledger,
            &make_req(
                "GET",
                &format!("/api/v1/projects/p-rev/worker-context?task_id={}", task.id),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(ctx_resp.status, 200);
        let ctx_json: Value = serde_json::from_slice(&ctx_resp.body).unwrap();
        assert!(ctx_json["rendered_text"]
            .as_str()
            .unwrap()
            .contains("이전 동작 유지"));

        // 6. D-039 metrics scorecard & comparisons endpoints enforce auth and reflect the reverted run.
        let unauth_sc = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/metrics/scorecard", None, &[]),
            token,
        );
        assert_eq!(unauth_sc.status, 401);
        let sc_resp = route_request(
            &mut ledger,
            &make_req(
                "GET",
                "/api/v1/metrics/scorecard?project_id=p-rev",
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(sc_resp.status, 200);
        let sc_json: Value = serde_json::from_slice(&sc_resp.body).unwrap();
        assert_eq!(sc_json["overall"]["run_count"].as_u64(), Some(1));
        assert_eq!(sc_json["overall"]["reverted_count"].as_u64(), Some(1));
        assert!(sc_json["summary_ko"].as_str().unwrap().contains("① 성적"));

        let cmp_list = route_request(
            &mut ledger,
            &make_req(
                "GET",
                "/api/v1/metrics/comparisons?project_id=p-rev",
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(cmp_list.status, 200);
        let cmp_json: Value = serde_json::from_slice(&cmp_list.body).unwrap();
        assert_eq!(cmp_json["total_pairs"].as_u64(), Some(0));

        // 7. D-040 evolve analyze & proposals endpoints enforce auth and return structured payloads.
        let unauth_evo = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/evolve/analyze", None, &[]),
            token,
        );
        assert_eq!(unauth_evo.status, 401);
        let evo_an = route_request(
            &mut ledger,
            &make_req(
                "GET",
                "/api/v1/evolve/analyze?project_id=p-rev",
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(evo_an.status, 200);
        let evo_json: Value = serde_json::from_slice(&evo_an.body).unwrap();
        assert!(evo_json["summary_ko"]
            .as_str()
            .unwrap()
            .contains("신규 규칙 제안"));

        let evo_list = route_request(
            &mut ledger,
            &make_req(
                "GET",
                "/api/v1/evolve/proposals?status=pending",
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(evo_list.status, 200);
        let evo_list_json: Value = serde_json::from_slice(&evo_list.body).unwrap();
        assert_eq!(evo_list_json["proposals"].as_array().unwrap().len(), 0);

        // 8. D-041 Usage tab static assets and read-only guide overview API.
        let usage_css = route_request(
            &mut ledger,
            &make_req("GET", "/usage.css", None, &[]),
            token,
        );
        assert_eq!(usage_css.status, 200);
        let usage_js = route_request(&mut ledger, &make_req("GET", "/usage.js", None, &[]), token);
        assert_eq!(usage_js.status, 200);
        let unauth_guide = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/guide/overview", None, &[]),
            token,
        );
        assert_eq!(unauth_guide.status, 401);
        let guide_resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/guide/overview", Some(token), &[]),
            token,
        );
        assert_eq!(guide_resp.status, 200);
        let guide_json: Value = serde_json::from_slice(&guide_resp.body).unwrap();
        assert_eq!(guide_json["engine_steps"].as_array().unwrap().len(), 5);
        assert!(!guide_json["quick_prompts"].as_array().unwrap().is_empty());
        assert!(!guide_json["telegram_commands"]
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn admin_password_login_issues_session_cookie_and_blocks_proxied_bypass() {
        let mut ledger = Ledger::open_in_memory().unwrap();
        let cfg = ServerConfig::for_test("api-secret").with_admin_credentials("boss", "s3cr3t-pw!");

        // 1. Unauthenticated status reports password_login_enabled without leaking username.
        let status_unauth = route_request_with_config(
            &mut ledger,
            &make_req("GET", "/api/v1/auth/status", None, &[]),
            &cfg,
            false,
        );
        assert_eq!(status_unauth.status, 200);
        let status_json: Value = serde_json::from_slice(&status_unauth.body).unwrap();
        assert_eq!(status_json["authenticated"], false);
        assert_eq!(status_json["password_login_enabled"], true);
        assert!(status_json["username"].is_null());

        // 2. Wrong password returns 401 and sets no cookie.
        let bad_login = route_request_with_config(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/auth/login",
                None,
                br#"{"username":"boss","password":"wrong"}"#,
            ),
            &cfg,
            false,
        );
        assert_eq!(bad_login.status, 401);
        assert!(bad_login.extra_headers.is_empty());

        // 3. Correct credentials issue an HttpOnly v2_session cookie.
        let mut login_req = make_req(
            "POST",
            "/api/v1/auth/login",
            None,
            br#"{"username":"boss","password":"s3cr3t-pw!"}"#,
        );
        login_req
            .headers
            .insert("x-forwarded-proto".to_string(), "https".to_string());
        let ok_login = route_request_with_config(&mut ledger, &login_req, &cfg, false);
        assert_eq!(ok_login.status, 200);
        let set_cookie = ok_login
            .extra_headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("Set-Cookie"))
            .map(|(_, v)| v.as_str())
            .expect("Set-Cookie header");
        assert!(set_cookie.contains("v2_session="));
        assert!(set_cookie.contains("HttpOnly"));
        assert!(set_cookie.contains("Secure"));
        let cookie_kv = set_cookie.split(';').next().unwrap().to_string();

        // 4. Session cookie authenticates protected API routes without Bearer header.
        let mut dash_req = make_req("GET", "/api/v1/dashboard", None, &[]);
        dash_req.headers.insert("cookie".to_string(), cookie_kv);
        let dash_resp = route_request_with_config(&mut ledger, &dash_req, &cfg, false);
        assert_eq!(dash_resp.status, 200);

        // 5. Tampered cookie is rejected.
        let mut bad_cookie_req = make_req("GET", "/api/v1/dashboard", None, &[]);
        bad_cookie_req.headers.insert(
            "cookie".to_string(),
            "v2_session=9999999999.0000000000000000000000000000000000000000000000000000000000000000"
                .to_string(),
        );
        let tampered_resp = route_request_with_config(&mut ledger, &bad_cookie_req, &cfg, false);
        assert_eq!(tampered_resp.status, 401);

        // 6. Logout clears session cookie.
        let logout_resp = route_request_with_config(
            &mut ledger,
            &make_req("POST", "/api/v1/auth/logout", None, &[]),
            &cfg,
            false,
        );
        assert_eq!(logout_resp.status, 200);
        let clear_cookie = &logout_resp.extra_headers[0].1;
        assert!(clear_cookie.contains("Max-Age=0"));

        // 7. Reverse-proxy or external Host headers must disable loopback auto-auth bypass.
        let mut direct_local = make_req("GET", "/api/v1/dashboard", None, &[]);
        direct_local
            .headers
            .insert("host".to_string(), "127.0.0.1:8787".to_string());
        assert!(!is_proxied_or_remote_host(&direct_local));

        let mut cf_proxied = direct_local.clone();
        cf_proxied
            .headers
            .insert("cf-connecting-ip".to_string(), "203.0.113.10".to_string());
        assert!(is_proxied_or_remote_host(&cf_proxied));

        let mut remote_host = make_req("GET", "/api/v1/dashboard", None, &[]);
        remote_host
            .headers
            .insert("host".to_string(), "scout.andgivemarketing.com".to_string());
        assert!(is_proxied_or_remote_host(&remote_host));
    }

    #[test]
    fn ui_acked_tasks_sync_persists_across_devices() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut ledger = Ledger::open(dir.path().join("sync.sqlite3")).expect("ledger");
        let token = "tok";

        // 1. Merge legacy localStorage acks from mobile.
        let merge_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/ui/acked-tasks",
                Some(token),
                br#"{"merge_task_ids":["t-1","t-2"]}"#,
            ),
            token,
        );
        assert_eq!(merge_resp.status, 200);
        let merged: Value = serde_json::from_slice(&merge_resp.body).expect("json");
        assert_eq!(merged["task_ids"], json!(["t-1", "t-2"]));

        // 2. Toggle one off and verify GET reflects it for another device (PC).
        let unack_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/ui/acked-tasks",
                Some(token),
                br#"{"task_id":"t-1","acked":false}"#,
            ),
            token,
        );
        assert_eq!(unack_resp.status, 200);
        let get_resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/ui/acked-tasks", Some(token), &[]),
            token,
        );
        assert_eq!(get_resp.status, 200);
        let got: Value = serde_json::from_slice(&get_resp.body).expect("json");
        assert_eq!(got["task_ids"], json!(["t-2"]));
    }

    #[test]
    fn elvin_chat_shared_sync_with_telegram() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut ledger = Ledger::open(dir.path().join("chat.sqlite3")).expect("ledger");
        let token = "tok";

        // 1. Ingest a Telegram natural chat (offline/non-live mode writes both inbound & outbox).
        ledger
            .ingest_telegram_command(TelegramIngressInput {
                chat_id: "999".to_string(),
                origin_message_id: "m1".to_string(),
                actor: "ceo".to_string(),
                text: "지금 상태 알려줘".to_string(),
            })
            .expect("ingest tg chat");

        // 2. Append a Web chat message afterwards.
        ledger
            .append_elvin_chat_message(
                None,
                "web",
                "ceo",
                "웹에서 이어서 물어볼게",
                None,
                None,
                None,
            )
            .expect("web ceo msg");
        ledger
            .append_elvin_chat_message(
                None,
                "web",
                "elvin",
                "네, 웹에서도 바로 답변드립니다.",
                None,
                None,
                None,
            )
            .expect("web elvin msg");

        // 3. GET /api/v1/elvin/chat returns both Telegram & Web messages in order without duplicates.
        let resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/elvin/chat?limit=20", Some(token), &[]),
            token,
        );
        assert_eq!(resp.status, 200);
        let body: Value = serde_json::from_slice(&resp.body).expect("json");
        let msgs = body["messages"].as_array().expect("messages array");
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[0]["source"], "telegram");
        assert_eq!(msgs[0]["role"], "ceo");
        assert_eq!(msgs[0]["body_text"], "지금 상태 알려줘");
        assert_eq!(msgs[1]["source"], "telegram");
        assert_eq!(msgs[1]["role"], "elvin");
        assert_eq!(msgs[2]["source"], "web");
        assert_eq!(msgs[2]["role"], "ceo");
        assert_eq!(msgs[3]["source"], "web");
        assert_eq!(msgs[3]["role"], "elvin");

        // 4. Empty POST /api/v1/elvin/chat is cleanly rejected with 400.
        let empty_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/elvin/chat",
                Some(token),
                br#"{"text":"   "}"#,
            ),
            token,
        );
        assert_eq!(empty_resp.status, 400);
    }

    #[test]
    fn dashboard_blocked_runs_excludes_acked_tasks() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut ledger = Ledger::open(dir.path().join("blocked.sqlite3")).expect("ledger");
        ledger.ensure_council_leads_seeded().expect("seed leads");
        let token = "tok";
        let proj = ledger
            .init_project(ProjectInput {
                project_id: Some("p-blk".to_string()),
                name: "Blocked Test".to_string(),
                base_branch: "main".to_string(),
                repository_root: ".".to_string(),
                development_branch: "dev".to_string(),
                summary: "s".to_string(),
                objective: "o".to_string(),
                scope: vec!["v2/".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("project");
        let task = ledger
            .create_task(TaskInput {
                project_id: proj.id.clone(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "blocked task".to_string(),
                description: "desc".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        ledger
            .run_council(&task.id, FixtureMode::Agree)
            .expect("council");
        let run = ledger
            .create_run(RunInput {
                task_id: task.id.clone(),
                employee_id: "elvin".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        ledger
            .fail_or_block_run(&run.id, "blocked", "timeout")
            .expect("block run");

        // Before ack: appears in dashboard.blocked_runs
        let dash1 = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/dashboard", Some(token), &[]),
            token,
        );
        let j1: Value = serde_json::from_slice(&dash1.body).expect("json");
        assert_eq!(j1["blocked_runs"].as_array().unwrap().len(), 1);

        // After ack: excluded from dashboard.blocked_runs
        ledger.set_task_acked(&task.id, true).expect("ack");
        let dash2 = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/dashboard", Some(token), &[]),
            token,
        );
        let j2: Value = serde_json::from_slice(&dash2.body).expect("json");
        assert_eq!(j2["blocked_runs"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn elvin_chat_hides_historical_dsml_markup_from_db() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut ledger = Ledger::open(dir.path().join("dsml.sqlite3")).expect("ledger");
        let token = "tok";
        ledger
            .append_elvin_chat_message(
                None,
                "web",
                "elvin",
                "<｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke name=\"bash\">ls</｜｜DSML｜｜ invoke>\n</｜｜DSML｜｜ calls>",
                None,
                None,
                None,
            )
            .expect("append dsml");

        let resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/elvin/chat?limit=10", Some(token), &[]),
            token,
        );
        assert_eq!(resp.status, 200);
        let body: Value = serde_json::from_slice(&resp.body).expect("json");
        let msg = body["messages"][0]["body_text"]
            .as_str()
            .expect("body_text");
        assert!(!msg.contains("DSML"));
        assert!(msg.contains("숨겼습니다"));
    }

    #[test]
    fn login_rate_limit_blocks_repeated_failures_per_client() {
        let cfg = ServerConfig::for_test("tok").with_admin_credentials("admin", "secret-pass");
        let bad_body = br#"{"username":"admin","password":"wrong"}"#;
        let good_body = br#"{"username":"admin","password":"secret-pass"}"#;
        let client_a = "203.0.113.77";
        let client_b = "203.0.113.88";

        let make_login = |ip: &str, payload: &[u8]| {
            let mut req = make_req("POST", "/api/v1/auth/login", None, payload);
            req.headers
                .insert("x-forwarded-for".to_string(), ip.to_string());
            req
        };

        for _ in 0..LOGIN_RATE_LIMIT_MAX_FAILURES {
            let resp = handle_auth_routes(
                &make_login(client_a, bad_body),
                "/api/v1/auth/login",
                &cfg,
                false,
            )
            .expect("login resp");
            assert_eq!(resp.status, 401);
        }
        // Next attempt from the same IP is rate-limited with 429
        let blocked = handle_auth_routes(
            &make_login(client_a, good_body),
            "/api/v1/auth/login",
            &cfg,
            false,
        )
        .expect("blocked resp");
        assert_eq!(blocked.status, 429);

        // Another IP can still log in cleanly
        let ok = handle_auth_routes(
            &make_login(client_b, good_body),
            "/api/v1/auth/login",
            &cfg,
            false,
        )
        .expect("ok resp");
        assert_eq!(ok.status, 200);
        clear_login_failures(client_a);
    }

    #[test]
    fn routines_assets_and_crud_api_work_end_to_end() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut ledger = Ledger::open(dir.path().join("routines-api.sqlite3")).expect("ledger");
        let token = "tok";
        ledger
            .seed_employee(crate::core::EmployeeInput {
                employee_id: "elvin".to_string(),
                display_name: "엘빈 단장".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-model".to_string(),
                default_reasoning_effort: "standard".to_string(),
                capabilities: vec!["analysis".to_string()],
                availability: "available".to_string(),
            })
            .expect("seed");

        assert_eq!(
            route_request(
                &mut ledger,
                &make_req("GET", "/routines.css", None, &[]),
                token
            )
            .status,
            200
        );
        assert_eq!(
            route_request(
                &mut ledger,
                &make_req("GET", "/routines.js", None, &[]),
                token
            )
            .status,
            200
        );

        let create_body = r#"{"title":"매일 아침 보고","employee_id":"elvin","project_id":null,"prompt":"현황 요약","schedule_time":"09:00","schedule_days":"daily","notify_telegram":true}"#.as_bytes();
        let created = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/routines", Some(token), create_body),
            token,
        );
        assert_eq!(created.status, 201);
        let created_json: Value = serde_json::from_slice(&created.body).expect("json");
        let rid = created_json["id"].as_str().expect("id");

        let listed = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/routines", Some(token), &[]),
            token,
        );
        assert_eq!(listed.status, 200);
        let listed_json: Value = serde_json::from_slice(&listed.body).expect("json");
        assert_eq!(listed_json["routines"].as_array().unwrap().len(), 1);

        let patched = route_request(
            &mut ledger,
            &make_req(
                "PATCH",
                &format!("/api/v1/routines/{rid}"),
                Some(token),
                br#"{"enabled":false,"schedule_time":"08:30"}"#,
            ),
            token,
        );
        assert_eq!(patched.status, 200);
        let patched_json: Value = serde_json::from_slice(&patched.body).expect("json");
        assert_eq!(patched_json["enabled"], false);
        assert_eq!(patched_json["schedule_time"], "08:30");

        let deleted = route_request(
            &mut ledger,
            &make_req(
                "DELETE",
                &format!("/api/v1/routines/{rid}"),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(deleted.status, 200);

        // Elvin permanent dispatch rules CRUD API
        let rule_body = r#"{"title":"플레이스 세팅 분담","rule_text":"리워드는 셀프마케팅연구소, 블로그는 셀프배포 담당자가 맡는다."}"#.as_bytes();
        let r_created = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/elvin/rules", Some(token), rule_body),
            token,
        );
        assert_eq!(r_created.status, 201);
        let r_json: Value = serde_json::from_slice(&r_created.body).expect("json");
        let rule_id = r_json["id"].as_str().expect("rule id");

        let r_list = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/elvin/rules", Some(token), &[]),
            token,
        );
        assert_eq!(r_list.status, 200);
        let r_list_json: Value = serde_json::from_slice(&r_list.body).expect("json");
        assert_eq!(r_list_json["rules"].as_array().unwrap().len(), 1);

        let r_patch = route_request(
            &mut ledger,
            &make_req(
                "PATCH",
                &format!("/api/v1/elvin/rules/{rule_id}"),
                Some(token),
                br#"{"enabled":false}"#,
            ),
            token,
        );
        assert_eq!(r_patch.status, 200);
        let r_del = route_request(
            &mut ledger,
            &make_req(
                "DELETE",
                &format!("/api/v1/elvin/rules/{rule_id}"),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(r_del.status, 200);
    }

    #[test]
    fn task_study_get_and_cached_post_return_persisted_messages_without_model_call() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let proj = ledger
            .init_project(ProjectInput {
                project_id: Some("study-proj".to_string()),
                name: "Study Proj".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "study test".to_string(),
                objective: "obj".to_string(),
                scope: vec!["v2".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("proj");
        let task = ledger
            .create_task(TaskInput {
                project_id: proj.id,
                goal_version_id: None,
                origin: "web".to_string(),
                title: "샘플 작업".to_string(),
                description: "테스트용 작업".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("task");
        let token = "test-tok";

        let r0 = route_request(
            &mut ledger,
            &make_req(
                "GET",
                &format!("/api/v1/tasks/{}/study", task.id),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(r0.status, 200);
        let j0: Value = serde_json::from_slice(&r0.body).expect("json");
        assert!(j0["messages"].as_array().unwrap().is_empty());

        ledger
            .append_task_study_message(&task.id, "elvin", "### 쉬운 비유\n테스트 원리입니다.")
            .expect("seed study");

        let r1 = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/tasks/{}/study", task.id),
                Some(token),
                br#"{}"#,
            ),
            token,
        );
        assert_eq!(r1.status, 200);
        let j1: Value = serde_json::from_slice(&r1.body).expect("json");
        assert_eq!(j1["cached"], true);
        assert_eq!(j1["messages"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn stage_snapshot_endpoint_aggregates_dashboard_tasks_runs_and_active_details() {
        let mut ledger = Ledger::open_in_memory().expect("mem");
        let proj = ledger
            .init_project(ProjectInput {
                project_id: Some("stage-proj".to_string()),
                name: "무대 프로젝트".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "stage test".to_string(),
                objective: "obj".to_string(),
                scope: vec!["v2".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("proj");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "sasha".to_string(),
                display_name: "사샤".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-model".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec!["implement".to_string()],
                availability: "available".to_string(),
            })
            .expect("emp");
        let task = ledger
            .create_task(TaskInput {
                project_id: proj.id.clone(),
                goal_version_id: None,
                origin: "web".to_string(),
                title: "실시간 스냅샷 작업".to_string(),
                description: "단일 API 테스트".to_string(),
                policy_state: "auto_allowed".to_string(),
                request_hash: None,
            })
            .expect("task");
        let run = ledger
            .create_run(RunInput {
                task_id: task.id.clone(),
                employee_id: "sasha".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        let token = "stage-tok";

        let unauth = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/stage", None, &[]),
            token,
        );
        assert_eq!(unauth.status, 401);

        let ok = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/stage", Some(token), &[]),
            token,
        );
        assert_eq!(ok.status, 200);
        let body: Value = serde_json::from_slice(&ok.body).expect("json");
        assert_eq!(body["dashboard"]["task_count"].as_u64(), Some(1));
        assert_eq!(body["dashboard"]["run_count"].as_u64(), Some(1));
        assert_eq!(body["employees"].as_array().unwrap().len(), 1);
        assert_eq!(body["employees"][0]["active_run_count"].as_u64(), Some(1));
        assert_eq!(
            body["tasks_by_project"][&proj.id].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            body["runs_by_project"][&proj.id].as_array().unwrap().len(),
            1
        );
        assert!(body["active_run_details"][&run.id].is_object());
        assert_eq!(
            body["active_run_details"][&run.id]["run"]["state"].as_str(),
            Some("queued")
        );
        assert!(body["autopilot"].is_object());
        assert!(body["acked_task_ids"].is_array());
    }

    fn seed_auto_dispatch_fixture(ledger: &mut Ledger) -> String {
        let proj = ledger
            .init_project(ProjectInput {
                project_id: Some("naver-kit".to_string()),
                name: "네이버키트".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "네이버키트 테스트".to_string(),
                objective: "자동 분류 중복 방지 검증".to_string(),
                scope: vec!["src/**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("project");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "elvin".to_string(),
                display_name: "엘빈 단장".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-model".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec!["orchestrate".to_string()],
                availability: "available".to_string(),
            })
            .expect("elvin");
        proj.id
    }

    #[test]
    fn elvin_auto_dispatch_idempotency_key_and_legacy_hash_prevent_duplicates() {
        let mut ledger = Ledger::open_in_memory().expect("db");
        let proj_id = seed_auto_dispatch_fixture(&mut ledger);
        let token = "idem-tok";

        // 1. Explicit idempotency_key deduplicates identical retries.
        let body = serde_json::to_vec(&json!({
            "text": "네이버키트 프록시 1단계 반영해 줘",
            "origin": "pwa",
            "project_id": proj_id,
            "autopilot": false,
            "idempotency_key": "mobile-click-key-1"
        }))
        .unwrap();
        let first = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/elvin/auto-dispatch", Some(token), &body),
            token,
        );
        assert_eq!(first.status, 200);
        let first_json: Value = serde_json::from_slice(&first.body).unwrap();
        assert_eq!(first_json["status"].as_str(), Some("dispatched"));
        assert_eq!(first_json["deduplicated"].as_bool(), Some(false));
        let first_task_id = first_json["tasks"][0]["id"].as_str().unwrap().to_string();

        let second = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/elvin/auto-dispatch", Some(token), &body),
            token,
        );
        assert_eq!(second.status, 200);
        let second_json: Value = serde_json::from_slice(&second.body).unwrap();
        assert_eq!(second_json["status"].as_str(), Some("dispatched"));
        assert_eq!(second_json["deduplicated"].as_bool(), Some(true));
        assert_eq!(
            second_json["tasks"][0]["id"].as_str(),
            Some(first_task_id.as_str())
        );
        assert_eq!(ledger.list_tasks_for_project(&proj_id).unwrap().len(), 1);

        // 2. Legacy client without idempotency_key is still deduplicated via content_hash window.
        let legacy_body = serde_json::to_vec(&json!({
            "text": "네이버키트 SMS 단가 0.06달러 제한 넣어 줘",
            "origin": "pwa",
            "project_id": proj_id,
            "autopilot": false
        }))
        .unwrap();
        let l1 = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/elvin/auto-dispatch",
                Some(token),
                &legacy_body,
            ),
            token,
        );
        assert_eq!(l1.status, 200);
        let l1_json: Value = serde_json::from_slice(&l1.body).unwrap();
        assert_eq!(l1_json["deduplicated"].as_bool(), Some(false));
        let l1_task_id = l1_json["tasks"][0]["id"].as_str().unwrap().to_string();

        let l2 = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/elvin/auto-dispatch",
                Some(token),
                &legacy_body,
            ),
            token,
        );
        assert_eq!(l2.status, 200);
        let l2_json: Value = serde_json::from_slice(&l2.body).unwrap();
        assert_eq!(l2_json["deduplicated"].as_bool(), Some(true));
        assert_eq!(
            l2_json["tasks"][0]["id"].as_str(),
            Some(l1_task_id.as_str())
        );
        assert_eq!(ledger.list_tasks_for_project(&proj_id).unwrap().len(), 2);
    }

    #[test]
    fn elvin_auto_dispatch_async_accepts_immediately_polls_and_cancels() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db_path = dir.path().join("async-dispatch.sqlite3");
        let mut ledger = Ledger::open(&db_path).expect("db");
        let proj_id = seed_auto_dispatch_fixture(&mut ledger);
        let token = "async-tok";
        let mut cfg = ServerConfig::for_test(token);
        cfg.db_path = db_path.clone();

        let body = serde_json::to_vec(&json!({
            "text": "네이버키트 비동기 접수 테스트 진행해 줘",
            "origin": "pwa",
            "project_id": proj_id,
            "autopilot": false,
            "idempotency_key": "async-key-001",
            "async_dispatch": true
        }))
        .unwrap();

        let accepted = route_request_with_config(
            &mut ledger,
            &make_req("POST", "/api/v1/elvin/auto-dispatch", Some(token), &body),
            &cfg,
            false,
        );
        assert_eq!(accepted.status, 200);
        let acc_json: Value = serde_json::from_slice(&accepted.body).unwrap();
        assert_eq!(acc_json["status"].as_str(), Some("accepted"));
        assert_eq!(acc_json["dispatch_id"].as_str(), Some("async-key-001"));
        assert_eq!(acc_json["deduplicated"].as_bool(), Some(false));

        // Duplicate POST with same key immediately deduplicates without creating a 2nd task.
        let dup = route_request_with_config(
            &mut ledger,
            &make_req("POST", "/api/v1/elvin/auto-dispatch", Some(token), &body),
            &cfg,
            false,
        );
        assert_eq!(dup.status, 200);
        let dup_json: Value = serde_json::from_slice(&dup.body).unwrap();
        assert_eq!(dup_json["deduplicated"].as_bool(), Some(true));

        // Poll GET /api/v1/elvin/auto-dispatch/async-key-001 until dispatched.
        let mut final_json = Value::Null;
        for _ in 0..80 {
            let poll = route_request_with_config(
                &mut ledger,
                &make_req(
                    "GET",
                    "/api/v1/elvin/auto-dispatch/async-key-001",
                    Some(token),
                    &[],
                ),
                &cfg,
                false,
            );
            assert_eq!(poll.status, 200);
            let parsed: Value = serde_json::from_slice(&poll.body).unwrap();
            if parsed["status"].as_str() != Some("accepted") {
                final_json = parsed;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert_eq!(final_json["status"].as_str(), Some("dispatched"));
        assert_eq!(final_json["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(ledger.list_tasks_for_project(&proj_id).unwrap().len(), 1);

        // Cancel endpoint transitions an existing dispatch cleanly to cancelled.
        let cancel = route_request_with_config(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/elvin/auto-dispatch/async-key-001/cancel",
                Some(token),
                b"{\"reason\":\"test cancel\"}",
            ),
            &cfg,
            false,
        );
        assert_eq!(cancel.status, 200);
        let cancel_json: Value = serde_json::from_slice(&cancel.body).unwrap();
        assert_eq!(cancel_json["status"].as_str(), Some("cancelled"));
    }

    #[test]
    fn elvin_auto_dispatch_blocks_misrouting_archived_project_to_similar_active_project() {
        let mut ledger = Ledger::open_in_memory().expect("db");
        let naver_kit_id = seed_auto_dispatch_fixture(&mut ledger);
        let web_proj = ledger
            .init_project(ProjectInput {
                project_id: Some("naver-website".to_string()),
                name: "네이버웹사이트".to_string(),
                repository_root: "andgivemarketing_website".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "네이버웹사이트".to_string(),
                objective: "정적 빌드 및 프리뷰".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("web proj");
        ledger
            .archive_project(&web_proj.id, "ceo")
            .expect("archive");
        let token = "misroute-tok";

        // Even if naver-kit is selected as preferred project, mentioning archived naver-website
        // must NEVER misroute to naver-kit.
        let body = serde_json::to_vec(&json!({
            "text": "naver-website 막힘 원인 점검하고 체크리스트 2~4단계 진행해 줘",
            "origin": "pwa",
            "project_id": naver_kit_id,
            "autopilot": false,
            "idempotency_key": "archived-guard-1"
        }))
        .unwrap();
        let resp = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/elvin/auto-dispatch", Some(token), &body),
            token,
        );
        assert_eq!(resp.status, 200);
        let parsed: Value = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(parsed["status"].as_str(), Some("clarify"));
        assert!(parsed["tasks"].as_array().unwrap().is_empty());
        assert!(parsed["question_ko"]
            .as_str()
            .unwrap_or("")
            .contains("네이버웹사이트"));
        assert_eq!(
            ledger.list_tasks_for_project(&naver_kit_id).unwrap().len(),
            0
        );

        // After restoring naver-website, a fresh request routes cleanly to naver-website.
        ledger
            .restore_project(&web_proj.id, "ceo")
            .expect("restore");
        let body2 = serde_json::to_vec(&json!({
            "text": "naver-website 체크리스트 2~4단계 진행해 줘",
            "origin": "pwa",
            "project_id": naver_kit_id,
            "autopilot": false,
            "idempotency_key": "archived-guard-2"
        }))
        .unwrap();
        let resp2 = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/elvin/auto-dispatch", Some(token), &body2),
            token,
        );
        assert_eq!(resp2.status, 200);
        let parsed2: Value = serde_json::from_slice(&resp2.body).unwrap();
        assert_eq!(parsed2["status"].as_str(), Some("dispatched"));
        assert_eq!(
            parsed2["tasks"][0]["project_id"].as_str(),
            Some("naver-website")
        );
        assert_eq!(
            ledger.list_tasks_for_project(&naver_kit_id).unwrap().len(),
            0
        );
        assert_eq!(
            ledger.list_tasks_for_project(&web_proj.id).unwrap().len(),
            1
        );
    }

    #[test]
    fn multi_project_auto_dispatch_creates_master_order_and_master_api_retries_failed_only() {
        let mut ledger = Ledger::open_in_memory().expect("db");
        let proj_a_id = seed_auto_dispatch_fixture(&mut ledger);
        let proj_b = ledger
            .init_project(ProjectInput {
                project_id: Some("selfpost-py".to_string()),
                name: "셀프배포".to_string(),
                repository_root: "selfpost_py".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "셀프배포".to_string(),
                objective: "자동 발행".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("proj b");
        let token = "master-tok";

        // 1. Multi-project prompt spawns 1 Master Order + 2 Child Tasks.
        let body = serde_json::to_vec(&json!({
            "text": "네이버키트와 셀프배포 둘 다 안전 차단기 적용해 줘",
            "origin": "pwa",
            "autopilot": false,
            "idempotency_key": "multi-master-1"
        }))
        .unwrap();
        let resp = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/elvin/auto-dispatch", Some(token), &body),
            token,
        );
        assert_eq!(resp.status, 200);
        let parsed: Value = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(parsed["status"].as_str(), Some("dispatched"));
        let master_id = parsed["master_task_id"]
            .as_str()
            .expect("master_task_id must be created for multi-task dispatch")
            .to_string();
        let tasks_arr = parsed["tasks"].as_array().expect("tasks");
        assert_eq!(tasks_arr.len(), 2);

        let child1_id = tasks_arr[0]["id"].as_str().unwrap().to_string();
        let child2_id = tasks_arr[1]["id"].as_str().unwrap().to_string();
        assert_eq!(
            ledger
                .get_task(&child1_id)
                .unwrap()
                .unwrap()
                .parent_task_id
                .as_deref(),
            Some(master_id.as_str())
        );
        assert_eq!(
            ledger
                .get_task(&child2_id)
                .unwrap()
                .unwrap()
                .parent_task_id
                .as_deref(),
            Some(master_id.as_str())
        );

        // Simulate child1 completed, child2 stopped with error -> triggers aggregation.
        let c1_proj = ledger.get_task(&child1_id).unwrap().unwrap().project_id;
        let c2_proj = ledger.get_task(&child2_id).unwrap().unwrap().project_id;
        assert_ne!(c1_proj, c2_proj);
        assert!(c1_proj == proj_a_id || c1_proj == proj_b.id);
        autopilot::record(
            &mut ledger,
            &child1_id,
            &c1_proj,
            None,
            autopilot::EVENT_FINISHED,
            json!({ "employee_id": "armin", "final_state": "completed", "merge": { "status": "merged" } }),
        )
        .unwrap();
        autopilot::record(
            &mut ledger,
            &child2_id,
            &c2_proj,
            None,
            autopilot::EVENT_STOPPED,
            json!({ "stage": "work", "reason": "빌드 테스트 실패" }),
        )
        .unwrap();
        assert!(autopilot::maybe_aggregate_master_task(&mut ledger, &master_id, false).unwrap());

        // 2. GET /api/v1/tasks/{master_id}/master returns unified master view.
        let view_resp = route_request(
            &mut ledger,
            &make_req(
                "GET",
                &format!("/api/v1/tasks/{master_id}/master"),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(view_resp.status, 200);
        let view_json: Value = serde_json::from_slice(&view_resp.body).unwrap();
        assert_eq!(view_json["total_count"], 2);
        assert_eq!(view_json["succeeded_count"], 1);
        assert_eq!(view_json["failed_count"], 1);
        assert!(view_json["report_ko"]
            .as_str()
            .unwrap_or("")
            .contains("빌드 테스트 실패"));

        // 3. POST /api/v1/tasks/{master_id}/retry-failed retries ONLY child2.
        let retry_body = serde_json::to_vec(&json!({
            "instruction": "Cargo.toml 경로 수정해서 다시 돌려줘",
            "autopilot": false
        }))
        .unwrap();
        let retry_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/tasks/{master_id}/retry-failed"),
                Some(token),
                &retry_body,
            ),
            token,
        );
        assert_eq!(retry_resp.status, 200);
        let retry_json: Value = serde_json::from_slice(&retry_resp.body).unwrap();
        assert_eq!(retry_json["retried_count"], 1);
        assert_eq!(
            retry_json["retried"][0]["old_task_id"].as_str(),
            Some(child2_id.as_str())
        );

        // 4. Embedded UI assets include the new master tabs and retry-failed endpoint.
        let app_js = String::from_utf8_lossy(
            &route_request(&mut ledger, &make_req("GET", "/app.js", None, &[]), token).body,
        )
        .to_string();
        assert!(app_js.contains("st-master-tabs"));
        assert!(app_js.contains("/retry-failed"));
    }

    #[test]
    fn auto_merge_runtime_toggle_endpoint_persists_and_reflects_in_autopilot_api() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = Ledger::open(dir.path().join("ledger.sqlite3")).unwrap();
        let token = "tok-automerge";

        let off_body = serde_json::to_vec(&json!({ "enabled": false })).unwrap();
        let off_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/autopilot/auto-merge",
                Some(token),
                &off_body,
            ),
            token,
        );
        assert_eq!(off_resp.status, 200);
        let off_json: Value = serde_json::from_slice(&off_resp.body).unwrap();
        assert_eq!(off_json["auto_merge"], false);

        let get1 = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/autopilot", Some(token), &[]),
            token,
        );
        assert_eq!(get1.status, 200);
        let g1: Value = serde_json::from_slice(&get1.body).unwrap();
        assert_eq!(g1["auto_merge"], false);

        let on_body = serde_json::to_vec(&json!({ "enabled": true })).unwrap();
        let on_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/autopilot/auto-merge",
                Some(token),
                &on_body,
            ),
            token,
        );
        assert_eq!(on_resp.status, 200);
        let get2 = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/autopilot", Some(token), &[]),
            token,
        );
        let g2: Value = serde_json::from_slice(&get2.body).unwrap();
        assert_eq!(g2["auto_merge"], true);

        let app_js = String::from_utf8_lossy(
            &route_request(&mut ledger, &make_req("GET", "/app.js", None, &[]), token).body,
        )
        .to_string();
        assert!(app_js.contains("auto-merge-toggle"));
        assert!(app_js.contains("/resolve-conflict"));
        assert!(app_js.contains("/elvin-suggestions"));
        assert!(app_js.contains("refresh-elvin-suggestions"));
    }

    #[test]
    fn elvin_suggestions_endpoints_serve_cached_task_recommendations() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = Ledger::open(dir.path().join("ledger.sqlite3")).unwrap();
        let token = "tok-elvin-chips";
        ledger
            .init_project(ProjectInput {
                project_id: Some("proj-chips".to_string()),
                name: "칩테스트".to_string(),
                repository_root: dir.path().display().to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: String::new(),
                objective: "obj".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec![],
            })
            .unwrap();
        let task = ledger
            .create_task(TaskInput {
                project_id: "proj-chips".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "로그인 헤더 수정".to_string(),
                description: "헤더 점검".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();
        autopilot::record(
            &mut ledger,
            &task.id,
            "proj-chips",
            None,
            autopilot::EVENT_STOPPED,
            json!({ "stage": "work", "reason": "test failed" }),
        )
        .unwrap();
        let fp = autopilot::compute_task_suggestion_fingerprint(&ledger, &task.id);
        ledger
            .upsert_task_elvin_suggestions(&crate::core::TaskElvinSuggestionsRecord {
                task_id: task.id.clone(),
                fingerprint: fp,
                ceo_request_ko: "로그인 헤더 테스트 실패 원인을 바로 고칠지 선택해 주세요."
                    .to_string(),
                suggested_replies: vec![crate::core::ElvinSuggestedReply {
                    label: "헤더 테스트 수정 (추천)".to_string(),
                    text: "실패한 로그인 헤더 테스트 원인을 고쳐서 다시 검증해 줘".to_string(),
                }],
                source_model: "gemini-cli/gemini-4-neon".to_string(),
                created_at: String::new(),
            })
            .unwrap();

        let get_resp = route_request(
            &mut ledger,
            &make_req(
                "GET",
                &format!("/api/v1/tasks/{}/elvin-suggestions", task.id),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(get_resp.status, 200);
        let get_json: Value = serde_json::from_slice(&get_resp.body).unwrap();
        assert_eq!(get_json["fresh"], true);
        assert_eq!(
            get_json["suggestions"]["suggested_replies"][0]["label"],
            "헤더 테스트 수정 (추천)"
        );

        let post_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/tasks/{}/elvin-suggestions", task.id),
                Some(token),
                b"{}",
            ),
            token,
        );
        assert_eq!(post_resp.status, 200);
        let post_json: Value = serde_json::from_slice(&post_resp.body).unwrap();
        assert_eq!(post_json["cached"], true);
        assert_eq!(
            post_json["suggestions"]["ceo_request_ko"],
            "로그인 헤더 테스트 실패 원인을 바로 고칠지 선택해 주세요."
        );
    }

    #[test]
    fn learning_journal_recorder_extracts_and_deduplicates_concepts() {
        let dir =
            std::env::temp_dir().join(format!("v2-learning-journal-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("LEARNING_JOURNAL.md");
        std::fs::write(
            &path,
            "# CTO 교과서\n\n| 날짜 | 프로젝트 | 정식 용어 · 개념 | 1줄 비유 | 다음 주문 |\n| :--- | :--- | :--- | :--- | :--- |\n",
        )
        .unwrap();

        let md = "\
### 오늘의 1분 원리
- **전체 흐름:** `브라우저 요청 → API → DB`
- **오늘의 핵심 개념:** `Idempotency Key` = 같은 버튼을 두 번 눌러도 결제가 한 번만 되게 막는 번호표
- **다음에 이렇게 시켜 보세요:** \"결제 요청에 Idempotency Key를 넣어서 중복 결제를 막아 줘.\"
";
        assert!(record_learning_journal_to_path(&path, "ai-management", md));
        // Duplicate insert must be skipped
        assert!(!record_learning_journal_to_path(&path, "ai-management", md));

        let content = std::fs::read_to_string(&path).unwrap();
        assert!(content.contains("`Idempotency Key`"));
        assert!(content.contains("중복 결제를 막아 줘."));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn today_automations_endpoints_expose_board_across_stage_routines_and_today() {
        let dir = tempfile::tempdir().unwrap();
        let mut ledger = Ledger::open(dir.path().join("ledger.sqlite3")).unwrap();
        let token = "tok-today-auto";
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "connie".to_string(),
                display_name: "코니 스프링거".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-model".to_string(),
                default_reasoning_effort: "standard".to_string(),
                capabilities: vec!["analysis".to_string()],
                availability: "available".to_string(),
            })
            .unwrap();
        ledger
            .create_routine(crate::routines::RoutineCreateInput {
                title: "매일 밤 요약".to_string(),
                employee_id: "connie".to_string(),
                project_id: None,
                prompt: "오늘 현황 요약".to_string(),
                schedule_time: "23:55".to_string(),
                schedule_days: "daily".to_string(),
                notify_telegram: true,
                enabled: true,
                execution_mode: crate::routines::ROUTINE_EXEC_MODE_READ_ONLY.to_string(),
                created_by: "ceo".to_string(),
            })
            .unwrap();

        let unauth = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/routines/today", None, &[]),
            token,
        );
        assert_eq!(unauth.status, 401);

        let today_resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/routines/today", Some(token), &[]),
            token,
        );
        assert_eq!(today_resp.status, 200);
        let today_json: Value = serde_json::from_slice(&today_resp.body).unwrap();
        assert_eq!(today_json["items"].as_array().unwrap().len(), 1);
        assert_eq!(today_json["items"][0]["order"], 1);
        assert_eq!(today_json["items"][0]["title"], "매일 밤 요약");

        let stage_resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/stage", Some(token), &[]),
            token,
        );
        assert_eq!(stage_resp.status, 200);
        let stage_json: Value = serde_json::from_slice(&stage_resp.body).unwrap();
        assert_eq!(
            stage_json["today_automations"]["items"][0]["title"],
            "매일 밤 요약"
        );

        let routines_resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/routines", Some(token), &[]),
            token,
        );
        assert_eq!(routines_resp.status, 200);
        let routines_json: Value = serde_json::from_slice(&routines_resp.body).unwrap();
        assert_eq!(routines_json["today"]["items"][0]["title"], "매일 밤 요약");
    }

    #[test]
    fn thread_id_persists_and_backfills_existing_followups_and_children() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("ledger.sqlite3");
        let token = "tok-thread";
        let (root_id, child_id, followup_id);
        {
            let mut ledger = Ledger::open(&db_path).unwrap();
            let proj_id = seed_auto_dispatch_fixture(&mut ledger);
            let root = ledger
                .create_master_task(TaskInput {
                    project_id: proj_id.clone(),
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "네이버키트 합병 충돌 점검".to_string(),
                    description: "충돌 점검해줘".to_string(),
                    policy_state: "auto_allowed".to_string(),
                })
                .unwrap();
            root_id = root.id.clone();
            assert_eq!(root.thread_id.as_deref(), Some(root_id.as_str()));

            let child = ledger
                .create_task_with_hierarchy(
                    TaskInput {
                        project_id: proj_id.clone(),
                        goal_version_id: None,
                        origin: "pwa".to_string(),
                        request_hash: None,
                        title: "하위 작업".to_string(),
                        description: "분담 작업".to_string(),
                        policy_state: "auto_allowed".to_string(),
                    },
                    Some(&root_id),
                    "child",
                )
                .unwrap();
            child_id = child.id.clone();
            assert_eq!(child.thread_id.as_deref(), Some(root_id.as_str()));

            // POST with explicit thread_id keeps follow-up inside the same room
            let body = serde_json::to_vec(&json!({
                "title": "방금 제안해 준 추천 방향 그대로 진행해 줘.",
                "description": "[대표님 답변·추가 지시]\n진행해 줘",
                "autopilot": false,
                "thread_id": root_id
            }))
            .unwrap();
            let resp = route_request(
                &mut ledger,
                &make_req(
                    "POST",
                    &format!("/api/v1/projects/{proj_id}/tasks"),
                    Some(token),
                    &body,
                ),
                token,
            );
            assert_eq!(resp.status, 200);
            let created: Value = serde_json::from_slice(&resp.body).unwrap();
            followup_id = created["id"].as_str().unwrap().to_string();
            assert_eq!(created["thread_id"].as_str(), Some(root_id.as_str()));

            // Simulate legacy rows with NULL thread_id + [이전 작업 ID: ...] reference and re-open DB
            let legacy = ledger
                .create_task(TaskInput {
                    project_id: proj_id,
                    goal_version_id: None,
                    origin: "pwa".to_string(),
                    request_hash: None,
                    title: "후속 확인".to_string(),
                    description: format!("[이전 작업 ID: {root_id}]\n추가 확인해줘"),
                    policy_state: "auto_allowed".to_string(),
                })
                .unwrap();
            assert_eq!(legacy.thread_id.as_deref(), Some(root_id.as_str()));
            ledger
                .conn()
                .execute(
                    "UPDATE tasks SET thread_id = NULL WHERE id IN (?, ?, ?)",
                    rusqlite::params![root_id, child_id, legacy.id],
                )
                .unwrap();
        }
        // Re-opening runs automatic backfill
        let reopened = Ledger::open(&db_path).unwrap();
        let r = reopened.get_task(&root_id).unwrap().unwrap();
        let c = reopened.get_task(&child_id).unwrap().unwrap();
        let f = reopened.get_task(&followup_id).unwrap().unwrap();
        assert_eq!(r.thread_id.as_deref(), Some(root_id.as_str()));
        assert_eq!(c.thread_id.as_deref(), Some(root_id.as_str()));
        assert_eq!(f.thread_id.as_deref(), Some(root_id.as_str()));
    }

    #[test]
    fn browser_open_route_validates_url_profile_and_blocks_remote_hosts() {
        assert_eq!(
            validate_browser_open_url(Some("https://hometax.go.kr/websquare/websquare.html"))
                .unwrap()
                .as_deref(),
            Some("https://hometax.go.kr/websquare/websquare.html")
        );
        assert_eq!(validate_browser_open_url(Some("   ")).unwrap(), None);
        assert!(validate_browser_open_url(Some("javascript:alert(1)")).is_err());
        assert!(validate_browser_open_url(Some("file:///C:/Windows/win.ini")).is_err());
        assert!(validate_browser_open_url(Some("https://example.com/\nfoo")).is_err());

        assert_eq!(validate_browser_profile_dir(None).unwrap(), "Profile 1");
        assert_eq!(
            validate_browser_profile_dir(Some("Default")).unwrap(),
            "Default"
        );
        assert!(validate_browser_profile_dir(Some("../escape")).is_err());

        let mut ledger = Ledger::open_in_memory().unwrap();
        let token = "test-tok";

        let mut unauth_remote_req = make_req(
            "POST",
            "/api/v1/browser/open",
            None,
            br#"{"url":"https://example.com"}"#,
        );
        unauth_remote_req
            .headers
            .insert("cf-connecting-ip".to_string(), "1.2.3.4".to_string());
        let unauth_resp = route_request(&mut ledger, &unauth_remote_req, token);
        assert_eq!(unauth_resp.status, 401);

        let mut unauth_ego_req = make_req("GET", "/api/v1/ego/spaces", None, &[]);
        unauth_ego_req
            .headers
            .insert("cf-connecting-ip".to_string(), "1.2.3.4".to_string());
        let unauth_ego_resp = route_request(&mut ledger, &unauth_ego_req, token);
        assert_eq!(unauth_ego_resp.status, 401);

        let mut bad_url_req = make_req(
            "POST",
            "/api/v1/browser/open",
            Some(token),
            br#"{"url":"javascript:alert(1)"}"#,
        );
        bad_url_req
            .headers
            .insert("cf-connecting-ip".to_string(), "1.2.3.4".to_string());
        let bad_url_resp = route_request(&mut ledger, &bad_url_req, token);
        assert_eq!(bad_url_resp.status, 400);

        let mut unauth_aside_req = make_req("GET", "/api/v1/aside/status", None, &[]);
        unauth_aside_req
            .headers
            .insert("cf-connecting-ip".to_string(), "1.2.3.4".to_string());
        let unauth_aside_resp = route_request(&mut ledger, &unauth_aside_req, token);
        assert_eq!(unauth_aside_resp.status, 401);

        let app_js = include_str!("../assets/app.js");
        assert!(app_js.contains("/api/v1/aside/frame"));
        assert!(app_js.contains("/api/v1/aside/action"));
        assert!(app_js.contains("data-st=\"open-ego\""));
        assert!(app_js.contains("data-st=\"open-ego-focus\""));

        // Verify side-dock geometry leaves top bar + right Elvin chat dock uncovered.
        let (dx, dy, dw, dh) =
            compute_ego_dock_rect(Some((100, 40, 1700, 1000)), (0, 0, 1920, 1040));
        assert_eq!(dx, 112);
        assert_eq!(dy, 94);
        assert!(dw >= 900 && dx + dw < 1700 - 350);
        assert_eq!(dh, 894);

        // Verify QHD (2560x1392 at 150% DPI) leaves enough width for the right Elvin chat dock.
        let (qx, qy, qw, qh) = compute_ego_dock_rect(Some((0, 0, 2560, 1392)), (0, 0, 2560, 1392));
        assert_eq!(qx, 12);
        assert_eq!(qy, 54);
        assert!(qw >= 1700 && qx + qw <= 2560 - 700);
        assert_eq!(qh, 1326);
    }

    #[test]
    fn local_exec_route_enforces_auth_validation_redacted_guard_and_runs_safe_command() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let token = "tok-local-exec-test";

        // 1. Unauthorized external call is rejected (401)
        let mut unauth_req = make_req(
            "POST",
            "/api/v1/local/exec",
            None,
            br#"{"command":"Write-Output 'hi'"}"#,
        );
        unauth_req
            .headers
            .insert("cf-connecting-ip".to_string(), "1.2.3.4".to_string());
        let unauth_resp = route_request(&mut ledger, &unauth_req, token);
        assert_eq!(unauth_resp.status, 401);

        // 2. Redacted placeholder is rejected with clear Korean guidance (400)
        let red_req = make_req(
            "POST",
            "/api/v1/local/exec",
            Some(token),
            br#"{"command":"$env:DATABASE_URL='postgres://u:[REDACTED]@127.0.0.1/db'"}"#,
        );
        let red_resp = route_request(&mut ledger, &red_req, token);
        assert_eq!(red_resp.status, 400);

        // 3. Catastrophic command is blocked (403)
        let bad_req = make_req(
            "POST",
            "/api/v1/local/exec",
            Some(token),
            br#"{"command":"git push --force origin main"}"#,
        );
        let bad_resp = route_request(&mut ledger, &bad_req, token);
        assert_eq!(bad_resp.status, 403);

        // 4. Safe local command executes cleanly and returns UTF-8 output
        let ok_cmd = if cfg!(windows) {
            r#"{"command":"Write-Output '로컬실행OK-123'","timeout_sec":15}"#
        } else {
            r#"{"command":"echo '로컬실행OK-123'","timeout_sec":15}"#
        };
        let ok_req = make_req("POST", "/api/v1/local/exec", Some(token), ok_cmd.as_bytes());
        let ok_resp = route_request(&mut ledger, &ok_req, token);
        assert_eq!(ok_resp.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&ok_resp.body).expect("json");
        assert_eq!(body["ok"], true);
        assert_eq!(body["exit_code"], 0);
        assert!(
            body["output"]
                .as_str()
                .unwrap_or("")
                .contains("로컬실행OK-123"),
            "unexpected output: {}",
            body["output"]
        );

        // 5. Async job mode returns job_id immediately (<1s, Cloudflare 100s timeout proof) and streams to done
        let async_cmd = if cfg!(windows) {
            r#"{"command":"Write-Output '비동기스트림OK-456'","async":true,"timeout_sec":15}"#
        } else {
            r#"{"command":"echo '비동기스트림OK-456'","async":true,"timeout_sec":15}"#
        };
        let async_req = make_req(
            "POST",
            "/api/v1/local/exec",
            Some(token),
            async_cmd.as_bytes(),
        );
        let async_resp = route_request(&mut ledger, &async_req, token);
        assert_eq!(async_resp.status, 200);
        let start_body: serde_json::Value = serde_json::from_slice(&async_resp.body).expect("json");
        let job_id = start_body["job_id"].as_str().expect("job_id").to_string();
        assert_eq!(start_body["status"], "running");

        let mut final_body = serde_json::Value::Null;
        for _ in 0..80 {
            let poll_req = make_req(
                "GET",
                &format!("/api/v1/local/exec/status?id={job_id}"),
                Some(token),
                &[],
            );
            let poll_resp = route_request(&mut ledger, &poll_req, token);
            assert_eq!(poll_resp.status, 200);
            let pb: serde_json::Value = serde_json::from_slice(&poll_resp.body).expect("poll json");
            if pb["status"] != "running" {
                final_body = pb;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert_eq!(final_body["status"], "done");
        assert_eq!(final_body["ok"], true);
        assert!(
            final_body["output"]
                .as_str()
                .unwrap_or("")
                .contains("비동기스트림OK-456"),
            "unexpected async output: {final_body}"
        );
    }

    #[test]
    fn run_detail_route_exposes_worker_summary_for_artifact_and_no_change_runs() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let token = "tok-run-detail-capture";
        ledger
            .init_project(ProjectInput {
                project_id: Some("tax-proj".to_string()),
                name: "홈택스".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "tax".to_string(),
                objective: "obj".to_string(),
                scope: vec!["**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("proj");
        ledger
            .seed_employee(crate::core::EmployeeInput {
                employee_id: "sasha".to_string(),
                display_name: "사샤".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-v1".to_string(),
                default_reasoning_effort: "medium".to_string(),
                capabilities: vec![],
                availability: "available".to_string(),
            })
            .expect("emp");

        // 1) Run with `worker_summary_recorded` (even without `summary` in artifact fixture_payload_json).
        let task1 = ledger
            .create_task(crate::core::TaskInput {
                project_id: "tax-proj".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "홈택스 출력 캡처".to_string(),
                description: "캡처 확인".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task1");
        let run1 = ledger
            .create_run(crate::core::RunInput {
                task_id: task1.id.clone(),
                employee_id: "sasha".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run1");
        let img1 = "/api/v1/attachments/0123456789abcdef0123456789abcdef/invoice_1.png";
        ledger
            .record_worker_summary(
                &task1.id,
                &run1.id,
                &format!(
                    "codex worker execution completed on isolated worktree (exit_code=0)\n\n발행 완료.\n![출력 화면]({img1})"
                ),
            )
            .expect("record summary");
        let resp1 = route_request(
            &mut ledger,
            &make_req(
                "GET",
                &format!("/api/v1/runs/{}", run1.id),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(resp1.status, 200);
        let body1: Value = serde_json::from_slice(&resp1.body).expect("json1");
        let ws1 = body1["worker_summary"]
            .as_str()
            .expect("worker_summary present");
        assert!(ws1.contains(img1), "worker_summary missing image: {ws1}");
        assert!(
            !ws1.contains("codex worker execution completed"),
            "metadata prefix should be stripped: {ws1}"
        );

        // 2) No-change completed run (`run_completed_no_changes`, artifact = None, no `worker_summary_recorded`).
        let task2 = ledger
            .create_task(crate::core::TaskInput {
                project_id: "tax-proj".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "사전 점검 무변경".to_string(),
                description: "점검".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task2");
        let run2 = ledger
            .create_run(crate::core::RunInput {
                task_id: task2.id.clone(),
                employee_id: "sasha".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run2");
        let img2 = "/api/v1/attachments/fedcba9876543210fedcba9876543210/check_2.png";
        ledger
            .complete_run_verified_no_changes(
                &run2.id,
                json!([{ "command": "ok", "passed": true, "exit_code": 0 }]),
                &format!("무변경 점검 완료.\n![점검 캡처]({img2})"),
            )
            .expect("complete no changes");
        let resp2 = route_request(
            &mut ledger,
            &make_req(
                "GET",
                &format!("/api/v1/runs/{}", run2.id),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(resp2.status, 200);
        let body2: Value = serde_json::from_slice(&resp2.body).expect("json2");
        let ws2 = body2["worker_summary"]
            .as_str()
            .expect("no-change worker_summary present");
        assert!(
            ws2.contains(img2),
            "no-change worker_summary missing image: {ws2}"
        );
    }

    #[test]
    fn phase1_engine_routes_expose_roster_three_tier_classifier_and_aside_queue() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let token = "phase1-test-token";

        // 1) GET /api/v1/organization/roster returns 23 seats + 3-tier tech stack guidelines.
        let r_roster = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/organization/roster", Some(token), &[]),
            token,
        );
        assert_eq!(r_roster.status, 200);
        let roster_json: Value = serde_json::from_slice(&r_roster.body).expect("roster json");
        assert_eq!(roster_json["total_seats"], 23);
        assert_eq!(roster_json["division1_seats"], 11);
        assert_eq!(roster_json["python_maintenance_restored"], true);
        assert_eq!(roster_json["java_seat_created"], false);
        assert_eq!(roster_json["design_specialist_active"], true);
        assert_eq!(roster_json["tech_stack_tiers"].as_array().unwrap().len(), 3);

        // 2) POST /api/v1/employees/seed-roster seeds all 23 seats idempotently.
        let r_seed = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/employees/seed-roster", Some(token), &[]),
            token,
        );
        assert_eq!(r_seed.status, 200);
        let seeded_json: Value = serde_json::from_slice(&r_seed.body).expect("seeded json");
        assert_eq!(seeded_json.as_array().unwrap().len(), 23);

        // 3) POST /api/v1/council/classify returns single-orchestrator post-review gate decisions
        //    by default (`V2_AUTO_PRE_COUNCIL=off`) and Tier 3 Full Council on explicit `[회의]`.
        let req_pay = serde_json::to_vec(&json!({
            "title": "결제 정산 로직 수정",
            "description": "환불 금액 검증 보강"
        }))
        .unwrap();
        let r_cls_pay = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/council/classify", Some(token), &req_pay),
            token,
        );
        assert_eq!(r_cls_pay.status, 200);
        let cls_pay_json: Value = serde_json::from_slice(&r_cls_pay.body).expect("cls pay json");
        assert_eq!(cls_pay_json["tier"], "tier1_direct");
        assert_eq!(cls_pay_json["tier_number"], 1);
        assert_eq!(cls_pay_json["stage"], "high_risk_post_review_gate");
        assert_eq!(cls_pay_json["mandatory_cross_family_review"], true);
        assert_eq!(cls_pay_json["post_review_risk_group"], "payments");

        let req_t3 = serde_json::to_vec(&json!({
            "title": "[회의] 결제 정산 로직 수정",
            "description": "환불 금액 검증 보강"
        }))
        .unwrap();
        let r_cls = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/council/classify", Some(token), &req_t3),
            token,
        );
        assert_eq!(r_cls.status, 200);
        let cls_json: Value = serde_json::from_slice(&r_cls.body).expect("cls json");
        assert_eq!(cls_json["tier"], "tier3_full_council");
        assert_eq!(cls_json["tier_number"], 3);
        assert_eq!(cls_json["stage"], "manual_council");

        // 4) GET /api/v1/autopilot exposes `aside_queue` snapshot.
        let r_auto = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/autopilot", Some(token), &[]),
            token,
        );
        assert_eq!(r_auto.status, 200);
        let auto_json: Value = serde_json::from_slice(&r_auto.body).expect("auto json");
        assert!(auto_json["aside_queue"].is_object());
        assert_eq!(auto_json["aside_queue"]["waiting_count"], 0);

        // 5) PUT /api/v1/projects/{id}/tech-tier persists per-project 3-tier tag in roster overview.
        ledger
            .init_project(ProjectInput {
                project_id: Some("adspower-packet".to_string()),
                name: "국비실".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "v2/adspower-packet".to_string(),
                summary: "국비실".to_string(),
                objective: "유지보수".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec![],
            })
            .expect("init project");
        let r_roster2 = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/organization/roster", Some(token), &[]),
            token,
        );
        let roster2: Value = serde_json::from_slice(&r_roster2.body).unwrap();
        assert_eq!(
            roster2["project_tech_tiers"]["adspower-packet"],
            "active_maintenance_migration"
        );

        let put_body = serde_json::to_vec(&json!({ "tier_code": "standard_new" })).unwrap();
        let r_put = route_request(
            &mut ledger,
            &make_req(
                "PUT",
                "/api/v1/projects/adspower-packet/tech-tier",
                Some(token),
                &put_body,
            ),
            token,
        );
        assert_eq!(r_put.status, 200);
        let put_json: Value = serde_json::from_slice(&r_put.body).unwrap();
        assert_eq!(put_json["tier_code"], "standard_new");
        assert_eq!(
            put_json["project_tech_tiers"]["adspower-packet"],
            "standard_new"
        );

        let bad_body = serde_json::to_vec(&json!({ "tier_code": "invalid_tier" })).unwrap();
        let r_bad = route_request(
            &mut ledger,
            &make_req(
                "PUT",
                "/api/v1/projects/adspower-packet/tech-tier",
                Some(token),
                &bad_body,
            ),
            token,
        );
        assert_eq!(r_bad.status, 400);
    }

    #[test]
    fn routine_api_and_embedded_modal_guard_against_ghost_employees_and_aside_mismatch() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let token = "tok-routine-guards";
        for (id, name, prov, avail) in [
            ("div1-legacy-ghost", "구형 유령", "gemini-cli", "available"),
            ("falco", "팔코", "gemini-cli", "standby"),
            ("codex-only", "코덱스 직원", "openai-codex", "available"),
            ("archived-staff", "숨김 직원", "gemini-cli", "available"),
            ("reiner", "라이너", "gemini-cli", "available"),
        ] {
            ledger
                .seed_employee(EmployeeInput {
                    employee_id: id.into(),
                    display_name: name.into(),
                    default_provider: prov.into(),
                    default_model_id: "test-model".into(),
                    default_reasoning_effort: "medium".into(),
                    capabilities: vec![],
                    availability: avail.into(),
                })
                .expect("seed emp");
        }
        ledger
            .archive_employee("archived-staff", "ceo")
            .expect("archive");

        // Ghost, standby, and archived employees are rejected on POST /api/v1/routines.
        for bad_emp in ["div1-legacy-ghost", "falco", "archived-staff"] {
            let body = serde_json::to_vec(&json!({
                "title": "점검 루틴",
                "employee_id": bad_emp,
                "prompt": "점검",
                "schedule_time": "09:00",
                "schedule_days": "daily",
                "execution_mode": "read_only"
            }))
            .unwrap();
            let resp = route_request(
                &mut ledger,
                &make_req("POST", "/api/v1/routines", Some(token), &body),
                token,
            );
            assert_eq!(resp.status, 400, "expected 400 for {bad_emp}");
        }

        // Aside mode rejects unsupported provider (`openai-codex`) and accepts `gemini-cli`.
        let bad_aside = serde_json::to_vec(&json!({
            "title": "셀클럽 구인글",
            "employee_id": "codex-only",
            "prompt": "셀클럽 확인",
            "schedule_time": "09:00",
            "schedule_days": "daily",
            "execution_mode": "aside"
        }))
        .unwrap();
        let bad_aside_resp = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/routines", Some(token), &bad_aside),
            token,
        );
        assert_eq!(bad_aside_resp.status, 400);

        let ok_aside = serde_json::to_vec(&json!({
            "title": "셀클럽 구인글",
            "employee_id": "reiner",
            "prompt": "셀클럽 확인",
            "schedule_time": "09:00",
            "schedule_days": "daily",
            "execution_mode": "aside"
        }))
        .unwrap();
        let ok_aside_resp = route_request(
            &mut ledger,
            &make_req("POST", "/api/v1/routines", Some(token), &ok_aside),
            token,
        );
        assert_eq!(ok_aside_resp.status, 201);

        // Main roster API & stage snapshot exclude legacy ghost IDs (div1..divN, unassigned-dev).
        for ghost_id in ["div4-legacy-ghost", "unassigned-dev"] {
            ledger
                .seed_employee(EmployeeInput {
                    employee_id: ghost_id.into(),
                    display_name: "유령 자리".into(),
                    default_provider: "gemini-cli".into(),
                    default_model_id: "test-model".into(),
                    default_reasoning_effort: "medium".into(),
                    capabilities: vec![],
                    availability: "available".into(),
                })
                .expect("seed extra ghost");
        }
        let emps_resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/employees", Some(token), &[]),
            token,
        );
        assert_eq!(emps_resp.status, 200);
        let emps_json: Value = serde_json::from_slice(&emps_resp.body).expect("emps json");
        let emp_ids: Vec<&str> = emps_json
            .as_array()
            .expect("emps array")
            .iter()
            .filter_map(|e| e["id"].as_str())
            .collect();
        assert!(emp_ids.contains(&"reiner"));
        assert!(!emp_ids.contains(&"div1-legacy-ghost"));
        assert!(!emp_ids.contains(&"div4-legacy-ghost"));
        assert!(!emp_ids.contains(&"unassigned-dev"));
        assert!(!emp_ids.contains(&"archived-staff"));

        // Project assignment API rejects ghost, standby, and archived employees with 400.
        ledger
            .init_project(ProjectInput {
                project_id: Some("proj-ghost-guard".to_string()),
                name: "유령 차단 프로젝트".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "s".to_string(),
                objective: "o".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec![],
            })
            .expect("proj");
        for bad_emp in [
            "div1-legacy-ghost",
            "div4-legacy-ghost",
            "unassigned-dev",
            "falco",
            "archived-staff",
        ] {
            let assign_body = serde_json::to_vec(&json!({
                "project_id": "proj-ghost-guard",
                "employee_id": bad_emp,
                "reviewer": "elvin",
                "scope": ["**"]
            }))
            .unwrap();
            let assign_resp = route_request(
                &mut ledger,
                &make_req("POST", "/api/v1/assignments", Some(token), &assign_body),
                token,
            );
            assert_eq!(
                assign_resp.status, 400,
                "expected 400 when assigning {bad_emp}"
            );
        }

        // Embedded frontend assets include ghost-employee filtering, Aside provider sync, and
        // 1:1 matching versioned offline SW cache URLs against index.html.
        let routines_js = include_str!("../assets/routines.js");
        assert!(routines_js.contains("isGhostOrHiddenEmployee"));
        assert!(routines_js.contains("providerSupportsAside"));
        assert!(routines_js.contains("syncRoutineEmployeeSelect"));
        assert!(routines_js.contains("rtAsideEmpHint"));

        let app_js = include_str!("../assets/app.js");
        assert!(app_js.contains("/^div\\d+(?:[-_]|$)/"));
        assert!(app_js.contains("isSelectableActiveEmployee"));

        let index_html = include_str!("../assets/index.html");
        let sw_js = include_str!("../assets/sw.js");
        let mut checked_versioned = 0usize;
        for attr in ["href=\"/", "src=\"/"] {
            let mut rest = index_html;
            while let Some(pos) = rest.find(attr) {
                let after = &rest[pos + attr.len() - 1..];
                if let Some(end) = after.find('"') {
                    let url = &after[..end];
                    if url.contains("?v=") {
                        assert!(
                            sw_js.contains(url),
                            "sw.js SHELL_ASSETS missing versioned asset from index.html: {url}"
                        );
                        checked_versioned += 1;
                    }
                    rest = &after[end + 1..];
                } else {
                    break;
                }
            }
        }
        assert!(
            checked_versioned >= 6,
            "expected at least 6 versioned assets synced between index.html and sw.js, got {checked_versioned}"
        );
        for prefix in [
            "/styles.css?v=",
            "/app.js?v=",
            "/routines.js?v=",
            "/routines.css?v=",
        ] {
            let start = index_html
                .find(prefix)
                .unwrap_or_else(|| panic!("index.html missing required versioned asset {prefix}"));
            let rest = &index_html[start..];
            let end = rest
                .find('"')
                .unwrap_or_else(|| panic!("unterminated asset attribute for {prefix}"));
            let url = &rest[..end];
            assert!(
                url.len() > prefix.len(),
                "empty cache version query in index.html for {prefix}"
            );
            assert!(
                sw_js.contains(url),
                "sw.js SHELL_ASSETS missing exact versioned URL from index.html: {url}"
            );
        }
    }

    #[test]
    fn model_feedback_and_change_proposal_http_api_e2e_flow() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let token = "mf-test-token";
        ledger.ensure_council_leads_seeded().expect("leads");
        ledger.ensure_final_roster_seeded().expect("roster");
        let project = ledger
            .init_project(ProjectInput {
                project_id: Some("p-mf-api".to_string()),
                name: "Model Feedback API".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "s".to_string(),
                objective: "o".to_string(),
                scope: vec!["v2/**".to_string()],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("project");
        let goal = ledger.get_active_goal(&project.id).expect("goal");
        let jean = ledger.get_employee("jean").expect("get").expect("jean");

        // Seed 5 failed terminal runs for jean so analysis produces a replacement proposal.
        for i in 0..5 {
            let task = ledger
                .create_task(TaskInput {
                    project_id: project.id.clone(),
                    goal_version_id: None,
                    origin: "test".to_string(),
                    request_hash: Some(format!("mf-api-task-{i}")),
                    title: format!("Failed run {i}"),
                    description: "Synthetic failure".to_string(),
                    policy_state: "auto_allowed".to_string(),
                })
                .expect("task");
            let run_id = format!("mf-api-run-{i}");
            let ts = crate::core::now_micros().to_string();
            let tx = ledger.immediate_transaction().expect("tx");
            tx.execute(
                "INSERT INTO runs (id, task_id, goal_version_id, employee_id, parent_run_id, state, policy_state, resolved_provider, resolved_model_id, resolved_reasoning_effort, workspace_metadata_json, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, 'jean', NULL, 'failed', 'auto_allowed', ?4, ?5, ?6, '{}', ?7, ?7)",
                rusqlite::params![
                    run_id,
                    task.id,
                    goal.id,
                    jean.default_provider,
                    jean.default_model_id,
                    jean.default_reasoning_effort,
                    ts
                ],
            )
            .expect("insert run");
            tx.commit().expect("commit");
        }

        // 1) Auth check + GET /api/v1/metrics/models
        let unauth = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/metrics/models", None, &[]),
            token,
        );
        assert_eq!(unauth.status, 401);
        let metrics_resp = route_request(
            &mut ledger,
            &make_req(
                "GET",
                "/api/v1/metrics/models?employee_id=jean",
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(metrics_resp.status, 200);
        let metrics_json: Value = serde_json::from_slice(&metrics_resp.body).expect("metrics json");
        assert_eq!(metrics_json["total_runs"], 5);
        assert_eq!(metrics_json["rows"][0]["employee_id"], "jean");
        assert_eq!(metrics_json["rows"][0]["grade_ko"], "교체 검토");

        // 2) GET analyze (read-only) + POST create proposal
        let analyze_resp = route_request(
            &mut ledger,
            &make_req(
                "GET",
                "/api/v1/evolve/model-proposals/analyze?employee_id=jean",
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(analyze_resp.status, 200);
        let analyze_json: Value = serde_json::from_slice(&analyze_resp.body).expect("analyze json");
        assert_eq!(
            analyze_json["actionable_candidates"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        let create_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/evolve/model-proposals",
                Some(token),
                br#"{"employee_id":"jean","actor":"ceo"}"#,
            ),
            token,
        );
        assert_eq!(create_resp.status, 201);
        let create_json: Value = serde_json::from_slice(&create_resp.body).expect("create json");
        let prop_id = create_json["created"][0]["id"]
            .as_str()
            .expect("proposal id")
            .to_string();

        // 3) Dashboard includes pending_model_proposals_count == 1
        let dash_resp = route_request(
            &mut ledger,
            &make_req("GET", "/api/v1/dashboard", Some(token), &[]),
            token,
        );
        assert_eq!(dash_resp.status, 200);
        let dash_json: Value = serde_json::from_slice(&dash_resp.body).expect("dash json");
        assert_eq!(dash_json["pending_model_proposals_count"], 1);

        // 4) Non-human approve-apply returns 403 PolicyBlocked
        let blocked_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/evolve/model-proposals/{prop_id}/approve-apply"),
                Some(token),
                br#"{"actor":"elvin"}"#,
            ),
            token,
        );
        assert_eq!(blocked_resp.status, 403);

        // 5) Human 1-click approve-apply succeeds and mutates employee default
        let apply_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/evolve/model-proposals/{prop_id}/approve-apply"),
                Some(token),
                r#"{"actor":"ceo","note":"1클릭 승인"}"#.as_bytes(),
            ),
            token,
        );
        assert_eq!(apply_resp.status, 200);
        let apply_json: Value = serde_json::from_slice(&apply_resp.body).expect("apply json");
        assert_eq!(apply_json["proposal"]["status"], "applied");
        assert_ne!(
            apply_json["employee"]["default_provider"],
            jean.default_provider
        );

        // 6) Human rollback restores exact previous defaults
        let rb_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/evolve/model-proposals/{prop_id}/rollback"),
                Some(token),
                r#"{"actor":"ceo","note":"원복"}"#.as_bytes(),
            ),
            token,
        );
        assert_eq!(rb_resp.status, 200);
        let rb_json: Value = serde_json::from_slice(&rb_resp.body).expect("rb json");
        assert_eq!(rb_json["proposal"]["status"], "rolled_back");
        assert_eq!(
            rb_json["employee"]["default_provider"],
            jean.default_provider
        );
        assert_eq!(
            rb_json["employee"]["default_model_id"],
            jean.default_model_id
        );
        assert_eq!(
            rb_json["employee"]["default_reasoning_effort"],
            jean.default_reasoning_effort
        );

        // 7) List endpoint filters by status cleanly
        let list_resp = route_request(
            &mut ledger,
            &make_req(
                "GET",
                "/api/v1/evolve/model-proposals?status=rolled_back",
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(list_resp.status, 200);
        let list_json: Value = serde_json::from_slice(&list_resp.body).expect("list json");
        assert_eq!(list_json["proposals"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn stage3_project_guardrails_and_diff_guardrail_merge_gate_work_over_http() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let token = "stage3-tok";

        let init_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/projects",
                Some(token),
                br#"{"project_id":"shop-api","name":"Shop API","repository_root":".","base_branch":"main","development_branch":"dev","summary":"shop","objective":"safe billing"}"#,
            ),
            token,
        );
        assert_eq!(init_resp.status, 200);

        // 1) Configure per-project payment module guardrail path via HTTP API.
        let set_gr = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/projects/shop-api/guardrails",
                Some(token),
                br#"{"payment_paths":["src/custom_billing"],"include_default_payment_paths":true,"actor":"ceo"}"#,
            ),
            token,
        );
        assert_eq!(set_gr.status, 200);
        let get_gr = route_request(
            &mut ledger,
            &make_req(
                "GET",
                "/api/v1/projects/shop-api/guardrails",
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(get_gr.status, 200);
        let gr_json: Value = serde_json::from_slice(&get_gr.body).expect("gr json");
        assert_eq!(
            gr_json["guardrails"]["payment_paths"],
            json!(["src/custom_billing"])
        );

        // 2) Seed employee, task, run, artifact, review, and enqueue for merge with a diff guardrail finding.
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "sasha".to_string(),
                display_name: "Sasha".to_string(),
                default_provider: "openai-codex".to_string(),
                default_model_id: "gpt-6.2-astra".to_string(),
                default_reasoning_effort: "high".to_string(),
                capabilities: vec!["rust".to_string()],
                availability: "available".to_string(),
            })
            .expect("emp");
        let task = ledger
            .create_task(TaskInput {
                project_id: "shop-api".to_string(),
                goal_version_id: None,
                origin: "web".to_string(),
                request_hash: None,
                title: "정산 반올림 보정".to_string(),
                description: "소수점 처리".to_string(),
                policy_state: "auto_allowed".to_string(),
            })
            .expect("task");
        ledger
            .run_council(&task.id, FixtureMode::Agree)
            .expect("council");
        let run = ledger
            .create_run(RunInput {
                task_id: task.id.clone(),
                employee_id: "sasha".to_string(),
                parent_run_id: None,
                provider_override: None,
                model_override: None,
                reasoning_override: None,
            })
            .expect("run");
        ledger
            .record_diff_guardrails(
                "shop-api",
                &task.id,
                &run.id,
                &[
                    crate::diff_guardrail::DiffGuardrailFinding {
                        kind: crate::diff_guardrail::KIND_PAYMENT_MODULE.to_string(),
                        path: "src/custom_billing/charge.rs".to_string(),
                        explanation_ko: "결제·과금 모듈 파일이 수정되었습니다.".to_string(),
                        detail: "custom billing edited".to_string(),
                        evidence: vec!["pub fn charge() {}".to_string()],
                    },
                    crate::diff_guardrail::DiffGuardrailFinding {
                        kind: crate::diff_guardrail::KIND_DESTRUCTIVE_SQL.to_string(),
                        path: "migrations/002_drop.sql".to_string(),
                        explanation_ko: "위험 SQL 구문(DROP TABLE)이 감지되었습니다.".to_string(),
                        detail: "destructive SQL in migrations/002_drop.sql: DROP TABLE"
                            .to_string(),
                        evidence: vec!["DROP TABLE billing_archive;".to_string()],
                    },
                ],
            )
            .expect("record diff guardrail");
        let art = ledger
            .create_artifact(ArtifactInput {
                run_id: run.id.clone(),
                fixture_payload: json!({"preserved_commit":"abc1234","changed_files":["src/custom_billing/charge.rs"]}),
                test_command: "cargo test".to_string(),
                test_exit_code: 0,
                test_output: "ok".to_string(),
            })
            .expect("art");
        ledger
            .create_review(ReviewInput {
                run_id: run.id.clone(),
                artifact_id: art.id.clone(),
                verdict: "pass".to_string(),
                reviewer: "gate-c-verifier".to_string(),
                checked_artifact_hash: Some(art.diff_hash.clone()),
            })
            .expect("review");
        let mq = ledger.enqueue_for_merge(&run.id).expect("enqueue");

        // 3) GET /api/v1/runs/{id} exposes `diff_guardrails` with Korean summary.
        let run_detail = route_request(
            &mut ledger,
            &make_req("GET", &format!("/api/v1/runs/{}", run.id), Some(token), &[]),
            token,
        );
        assert_eq!(run_detail.status, 200);
        let detail_json: Value = serde_json::from_slice(&run_detail.body).expect("detail json");
        assert_eq!(
            detail_json["diff_guardrails"]["auto_approval_blocked"],
            true
        );

        // 4) Standing approval (`ceo-standing-approval`) is refused with 403 Forbidden.
        let auto_approve = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/merge-queue/{}/approve", mq.id),
                Some(token),
                br#"{"actor":"ceo-standing-approval"}"#,
            ),
            token,
        );
        assert_eq!(auto_approve.status, 403);

        // 5) Explicit human acknowledgement + approval succeeds (200 OK).
        let ack_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/runs/{}/acknowledge-diff-guardrail", run.id),
                Some(token),
                r#"{"actor":"ceo","note":"과금 계산 로직 정상 확인"}"#.as_bytes(),
            ),
            token,
        );
        assert_eq!(ack_resp.status, 200);

        let human_approve = route_request(
            &mut ledger,
            &make_req(
                "POST",
                &format!("/api/v1/merge-queue/{}/approve", mq.id),
                Some(token),
                br#"{"actor":"ceo"}"#,
            ),
            token,
        );
        assert_eq!(human_approve.status, 200);
    }

    #[test]
    fn stage4_http_task_creation_persists_path_a_blueprint_and_serves_blueprint_endpoint() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        let token = "stage4-tok";

        let init_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/projects",
                Some(token),
                br#"{"project_id":"bp-demo","name":"Blueprint Demo","repository_root":".","base_branch":"main","development_branch":"dev","summary":"demo","objective":"fast blueprint"}"#,
            ),
            token,
        );
        assert_eq!(init_resp.status, 200);

        let create_body = json!({
            "title": "검색창 엔터 입력 지원",
            "description": "검색창 입력 처리 개선\n\n[대표님 원문]\n검색창에서 엔터 치면 바로 검색되게 해 줘!",
            "origin": "telegram",
            "autopilot": false,
            "blueprint": {
                "goals": ["전: 버튼 클릭만 동작 -> 후: Enter 키 입력 시 동일 검색 실행"],
                "prohibited": ["백엔드 DB 스키마 변경 금지"],
                "hints": [
                    {
                        "path": "src/search_box.tsx",
                        "symbol": "onKeyDown",
                        "basis": "추정",
                        "note": "입력 이벤트 핸들러"
                    }
                ]
            }
        });
        let create_resp = route_request(
            &mut ledger,
            &make_req(
                "POST",
                "/api/v1/projects/bp-demo/tasks",
                Some(token),
                serde_json::to_vec(&create_body).unwrap().as_slice(),
            ),
            token,
        );
        assert_eq!(create_resp.status, 200);
        let created_json: Value = serde_json::from_slice(&create_resp.body).unwrap();
        let task_id = created_json["id"].as_str().expect("task id");

        let get_bp = route_request(
            &mut ledger,
            &make_req(
                "GET",
                &format!("/api/v1/tasks/{task_id}/blueprint"),
                Some(token),
                &[],
            ),
            token,
        );
        assert_eq!(get_bp.status, 200);
        let bp_json: Value = serde_json::from_slice(&get_bp.body).unwrap();
        assert_eq!(bp_json["blueprint"]["source_path"], "path_a_chat");
        assert_eq!(
            bp_json["blueprint"]["ceo_raw_text"],
            "검색창에서 엔터 치면 바로 검색되게 해 줘!"
        );
        assert!(bp_json["blueprint"]["rendered_markdown"]
            .as_str()
            .unwrap_or("")
            .contains("[추정]"));
    }
}
