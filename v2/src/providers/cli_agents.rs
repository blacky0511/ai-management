//! Subscription CLI adapters for Claude Code CLI (`claude-cli`), Gemini CLI (`gemini-cli`),
//! and Oh My Pi CLI (`omp-cli`).
//!
//! All adapters follow the common `ModelProvider` contract:
//! - `CouncilReview` executes in an isolated empty temporary directory with no workspace write tools.
//! - `WorkerExecution` executes inside the isolated Git Worktree path provided via `metadata["working_dir"]`.
//! - No automatic fallback, no automatic retry, and no raw reasoning or secret retention.

#![allow(dead_code)]

use super::{
    blocked_readiness, blocked_response, command_basename, failed_response, first_env,
    ready_readiness, redact_diagnostic_text, resolve_timeout_from_env, strip_leaked_tool_markup,
    success_response, ExecutionMode, ModelProvider, ModelRequest, ModelResponse,
    ProviderCapability, ProviderError, Readiness, SubprocessDiagnostic, TimeoutOverrides,
    TimeoutPolicy, Usage,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const CLAUDE_PROVIDER_ID: &str = "claude-cli";
pub const GEMINI_PROVIDER_ID: &str = "gemini-cli";
pub const OMP_PROVIDER_ID: &str = "omp-cli";

pub const DEFAULT_CLAUDE_MODEL_ID: &str = "claude-sonnet-4-6";
pub const DEFAULT_GEMINI_MODEL_ID: &str = "gemini-4-neon";
pub const DEFAULT_OMP_MODEL_ID: &str = "openai-codex/gpt-6.2-sol";

const CLI_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "PATHEXT",
    "HOME",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "USERNAME",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMFILES",
    "PROGRAMDATA",
    "PYTHONUTF8",
    "TEMP",
    "TMP",
    "SystemRoot",
    "ComSpec",
    "RUSTUP_HOME",
    "CARGO_HOME",
    "CARGO_TARGET_DIR",
    "ANTHROPIC_API_KEY",
    "CLAUDE_CONFIG_DIR",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_CLOUD_PROJECT",
    "INFERHUB_API_KEY",
    "OPENAI_API_KEY",
    "PI_CODING_AGENT_DIR",
    "OMP_WORKTREE_DIR",
    "PI_AGY_PATH",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubscriptionCliKind {
    Claude,
    Gemini,
    Omp,
}

impl SubscriptionCliKind {
    pub const fn provider_id(self) -> &'static str {
        match self {
            Self::Claude => CLAUDE_PROVIDER_ID,
            Self::Gemini => GEMINI_PROVIDER_ID,
            Self::Omp => OMP_PROVIDER_ID,
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code CLI",
            Self::Gemini => "Gemini CLI",
            Self::Omp => "Oh My Pi CLI",
        }
    }

    pub const fn default_model_id(self) -> &'static str {
        match self {
            Self::Claude => DEFAULT_CLAUDE_MODEL_ID,
            Self::Gemini => DEFAULT_GEMINI_MODEL_ID,
            Self::Omp => DEFAULT_OMP_MODEL_ID,
        }
    }

    pub const fn command_env(self) -> &'static str {
        match self {
            Self::Claude => "V2_CLAUDE_COMMAND",
            Self::Gemini => "V2_GEMINI_COMMAND",
            Self::Omp => "V2_OMP_COMMAND",
        }
    }

    pub const fn model_env(self) -> &'static str {
        match self {
            Self::Claude => "V2_CLAUDE_MODEL_ID",
            Self::Gemini => "V2_GEMINI_MODEL_ID",
            Self::Omp => "V2_OMP_MODEL_ID",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliCommandResult {
    pub exit_success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

/// Longest command line `CreateProcessW` accepts, in UTF-16 units, terminator included.
pub const WINDOWS_COMMAND_LINE_MAX_UNITS: usize = 32_767;

/// Upper bound, in UTF-16 units, of the command line Windows gets for this program and these
/// arguments. Rust wraps an argument in quotes and puts a backslash before each `"` in it; a
/// backslash is at most doubled. Characters outside the BMP (emoji) take two units. A prompt
/// is one argument, so pasted JSON or logs full of quotes can pass a character-count limit and
/// still be refused by the OS.
pub fn windows_command_line_units(command: &str, args: &[String]) -> usize {
    std::iter::once(command)
        .chain(args.iter().map(String::as_str))
        .map(|arg| {
            let escapes = arg.chars().filter(|ch| matches!(ch, '"' | '\\')).count();
            // Two quotes and the separating space (or the terminator after the last one).
            arg.encode_utf16().count() + escapes + 3
        })
        .sum()
}

pub trait CliProcessRunner: Send + Sync {
    fn run(
        &self,
        command: &str,
        args: &[String],
        environment: &HashMap<String, String>,
        working_dir: Option<&Path>,
        timeout: Duration,
    ) -> Result<CliCommandResult, ProviderError>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct OsCliRunner;

const INTERNAL_DISABLE_IDLE_TIMEOUT_ENV: &str = "V2_INTERNAL_DISABLE_IDLE_TIMEOUT";
const INTERNAL_LIVE_STREAM_KEY_ENV: &str = "V2_INTERNAL_LIVE_STREAM_KEY";
const INTERNAL_LIVE_STREAM_WORKER_ENV: &str = "V2_INTERNAL_LIVE_STREAM_WORKER";
/// Elapsed threshold (1 hour) after which long-running workers emit a visible UI warning
/// instead of being forcibly killed.
pub const WORKER_LONG_RUNNING_WARN_SECONDS: u64 = 3_600;

impl CliProcessRunner for OsCliRunner {
    fn run(
        &self,
        command: &str,
        args: &[String],
        environment: &HashMap<String, String>,
        working_dir: Option<&Path>,
        timeout: Duration,
    ) -> Result<CliCommandResult, ProviderError> {
        let disable_idle_timeout = environment
            .get(INTERNAL_DISABLE_IDLE_TIMEOUT_ENV)
            .is_some_and(|v| v == "1");
        let live_stream_key = environment
            .get(INTERNAL_LIVE_STREAM_KEY_ENV)
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let live_stream_worker = environment
            .get(INTERNAL_LIVE_STREAM_WORKER_ENV)
            .is_some_and(|v| v == "1");
        let mut cmd = if cfg!(windows)
            && (command.to_ascii_lowercase().ends_with(".cmd")
                || command.to_ascii_lowercase().ends_with(".bat"))
        {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(command);
            c
        } else {
            Command::new(command)
        };
        cmd.args(args)
            .env_clear()
            .envs(environment.iter().filter(|(k, _)| {
                k.as_str() != INTERNAL_DISABLE_IDLE_TIMEOUT_ENV
                    && k.as_str() != INTERNAL_LIVE_STREAM_KEY_ENV
                    && k.as_str() != INTERNAL_LIVE_STREAM_WORKER_ENV
            }))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = working_dir {
            cmd.current_dir(dir);
        }
        let child = cmd.spawn().map_err(|err| {
            if err.kind() == io::ErrorKind::NotFound {
                ProviderError::ToolUnavailable
            } else {
                ProviderError::ProviderError
            }
        })?;
        let agy_guard = if is_agy_command_name(command) {
            environment
                .get("USERPROFILE")
                .or_else(|| environment.get("HOME"))
                .map(String::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|home| AgyOrphanGuardConfig {
                    user_home: PathBuf::from(home),
                    sentinel_grace: Duration::from_secs(AGY_ORPHAN_BG_SENTINEL_GRACE_SECONDS),
                })
        } else {
            None
        };
        collect_child(
            child,
            timeout,
            working_dir,
            disable_idle_timeout,
            agy_guard.as_ref(),
            live_stream_key,
            live_stream_worker,
        )
    }
}

/// Default worker idle-timeout (15 minutes): stops a hung CLI early when it produces zero
/// stdout/stderr bytes AND zero worktree file changes, without cutting off long active runs.
pub const DEFAULT_WORKER_IDLE_TIMEOUT_SECONDS: u64 = 900;
const IDLE_TIMEOUT_MARKER_PREFIX: &str = "[v2-idle-timeout:";
const AGY_IDLE_WAITING_BG_MARKER: &str = "root agent idle; waiting for ";
const AGY_ORPHAN_BG_SENTINEL_GRACE_SECONDS: u64 = 10;
const AGY_ORPHAN_BG_RECOVERED_MARKER: &str = "[v2-orphan-bg-recovered]";
const AGY_ORPHAN_BG_TIMEOUT_MIN_CHARS: usize = 200;

fn is_agy_command_name(command: &str) -> bool {
    matches!(
        command_basename(command).to_ascii_lowercase().as_str(),
        "agy" | "agy.exe" | "agy.cmd"
    )
}

/// `agy --output-format stream-json` echoes the composed `--model` (e.g. `gemini-4-neon-xhigh`)
/// inside its `init` event even when the caller requested base model `gemini-4-neon` with
/// `reasoning_effort = "xhigh"`. Normalize that exact composed match back to the requested base
/// model so valid effort-suffixed runs pass identity verification without masking genuine drift.
fn normalize_agy_observed_model_id(
    requested_model_id: &str,
    reasoning_effort: Option<&str>,
    observed_model_id: Option<String>,
) -> Option<String> {
    let obs = observed_model_id?;
    let expected_composed = compose_agy_model_id(requested_model_id, reasoning_effort);
    if obs.trim().eq_ignore_ascii_case(expected_composed.trim()) {
        Some(requested_model_id.trim().to_string())
    } else {
        Some(obs)
    }
}

struct AgyOrphanGuardConfig {
    user_home: PathBuf,
    sentinel_grace: Duration,
}

#[derive(Default)]
struct AgyStreamMonitor {
    conversation_id: Option<String>,
    init_model: Option<String>,
    idle_waiting_bg_since_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AgyRecoveredReply {
    content: String,
    model: Option<String>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    has_final_sentinel: bool,
}

fn extract_agy_init_fields_from_line(line: &str) -> Option<(Option<String>, Option<String>)> {
    if !line.contains("\"conversation_id\"") {
        return None;
    }
    let val = serde_json::from_str::<Value>(line.trim()).ok()?;
    let cid = val
        .get("conversation_id")
        .and_then(Value::as_str)
        .or_else(|| {
            val.get("step_update")
                .and_then(|s| s.get("conversation_id"))
                .and_then(Value::as_str)
        })
        .or_else(|| {
            val.get("result")
                .and_then(|r| r.get("conversation_id"))
                .and_then(Value::as_str)
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let model = val
        .get("init")
        .and_then(|i| i.get("model"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    if cid.is_some() || model.is_some() {
        Some((cid, model))
    } else {
        None
    }
}

/// Reads the latest entry of an `agy` conversation transcript and returns it only when the agent
/// has already finished a final `PLANNER_RESPONSE` (`status == "DONE"`, zero `tool_calls`, non-empty
/// `content`). Used to cleanly recover completed responses when `agy.exe` stalls waiting on an
/// orphaned background command.
fn read_agy_completed_final_reply(
    user_home: &Path,
    conversation_id: &str,
) -> Option<AgyRecoveredReply> {
    let cid = conversation_id.trim();
    if cid.is_empty() || cid.contains('/') || cid.contains('\\') || cid.contains("..") {
        return None;
    }
    let logs_dir = user_home
        .join(".gemini")
        .join("antigravity-cli")
        .join("brain")
        .join(cid)
        .join(".system_generated")
        .join("logs");
    let full_path = logs_dir.join("transcript_full.jsonl");
    let compact_path = logs_dir.join("transcript.jsonl");
    let transcript_path = if full_path.is_file() {
        full_path
    } else if compact_path.is_file() {
        compact_path
    } else {
        return None;
    };
    let raw = fs::read_to_string(&transcript_path).ok()?;
    let last_line = raw.lines().rev().map(str::trim).find(|l| !l.is_empty())?;
    let val = serde_json::from_str::<Value>(last_line).ok()?;
    if val.get("type").and_then(Value::as_str) != Some("PLANNER_RESPONSE") {
        return None;
    }
    if val.get("status").and_then(Value::as_str) != Some("DONE") {
        return None;
    }
    let has_tool_calls = val
        .get("tool_calls")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    if has_tool_calls {
        return None;
    }
    let content = val
        .get("content")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let has_final_sentinel =
        content.contains("[[V2_NEXT_CHOICES:") || content.contains("[[V2_CEO_SUMMARY_END]]");
    let model = val
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let input_tokens = val.get("input_tokens").and_then(Value::as_u64);
    let output_tokens = val.get("output_tokens").and_then(Value::as_u64);
    Some(AgyRecoveredReply {
        content,
        model,
        input_tokens,
        output_tokens,
        has_final_sentinel,
    })
}

fn build_synthetic_agy_result_line(
    conversation_id: &str,
    reply: &AgyRecoveredReply,
    fallback_model: Option<&str>,
) -> String {
    let model = reply.model.as_deref().or(fallback_model);
    let usage = match (reply.input_tokens, reply.output_tokens) {
        (Some(inp), Some(out)) => Some(json!({
            "input_tokens": inp,
            "output_tokens": out,
            "total_tokens": inp.saturating_add(out),
        })),
        (Some(inp), None) => Some(json!({ "input_tokens": inp })),
        (None, Some(out)) => Some(json!({ "output_tokens": out })),
        (None, None) => None,
    };
    let mut result_obj = serde_json::Map::new();
    result_obj.insert("conversation_id".to_string(), json!(conversation_id));
    result_obj.insert("status".to_string(), json!("SUCCESS"));
    result_obj.insert("response".to_string(), json!(reply.content));
    if let Some(m) = model {
        result_obj.insert("model".to_string(), json!(m));
    }
    if let Some(u) = usage {
        result_obj.insert("usage".to_string(), u);
    }
    json!({
        "event": "result",
        "result": Value::Object(result_obj),
    })
    .to_string()
}

fn resolve_worker_idle_timeout_from_str(
    raw: Option<&str>,
    total_timeout: Duration,
) -> Option<Duration> {
    let secs = match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v)
            if matches!(
                v.to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no"
            ) =>
        {
            return None;
        }
        Some(v) => v.parse::<u64>().ok().filter(|&n| n > 0)?,
        None => DEFAULT_WORKER_IDLE_TIMEOUT_SECONDS,
    };
    let idle = Duration::from_secs(secs);
    // Only engage idle timeout when the overall wall-clock budget exceeds it (e.g. 3600s worker runs).
    if total_timeout > idle {
        Some(idle)
    } else {
        None
    }
}

fn resolve_worker_idle_timeout(total_timeout: Duration) -> Option<Duration> {
    let raw = std::env::var("V2_WORKER_IDLE_TIMEOUT_SECONDS").ok();
    resolve_worker_idle_timeout_from_str(raw.as_deref(), total_timeout)
}

fn worktree_activity_fingerprint(dir: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["status", "--porcelain"])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn format_cli_timeout_message(display_name: &str, timeout_secs: u64, stderr: &str) -> String {
    if let Some(pos) = stderr.rfind(IDLE_TIMEOUT_MARKER_PREFIX) {
        let rest = &stderr[pos + IDLE_TIMEOUT_MARKER_PREFIX.len()..];
        if let Some(end) = rest.find("s]") {
            if let Ok(idle_secs) = rest[..end].parse::<u64>() {
                return format!(
                    "{display_name} idle timeout after {idle_secs}s (no output or file changes)"
                );
            }
        }
    }
    format!("{display_name} timed out after {timeout_secs}s")
}

fn collect_child(
    mut child: Child,
    timeout: Duration,
    working_dir: Option<&Path>,
    disable_idle_timeout: bool,
    agy_guard: Option<&AgyOrphanGuardConfig>,
    live_stream_key: Option<String>,
    live_stream_worker: bool,
) -> Result<CliCommandResult, ProviderError> {
    let started = Instant::now();
    let last_activity_ms = Arc::new(AtomicU64::new(0));
    let agy_monitor = agy_guard.map(|_| Arc::new(Mutex::new(AgyStreamMonitor::default())));
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_act = Arc::clone(&last_activity_ms);
    let err_act = Arc::clone(&last_activity_ms);
    let out_mon = agy_monitor.as_ref().map(Arc::clone);
    let err_mon = agy_monitor.as_ref().map(Arc::clone);
    let loop_stream_key = live_stream_key.clone();
    let stdout_handle = thread::spawn(move || {
        read_pipe_tracking_activity(
            stdout_pipe,
            started,
            out_act,
            out_mon,
            false,
            live_stream_key,
            live_stream_worker,
        )
    });
    let stderr_handle = thread::spawn(move || {
        read_pipe_tracking_activity(stderr_pipe, started, err_act, err_mon, true, None, false)
    });

    let idle_timeout = if disable_idle_timeout {
        None
    } else {
        resolve_worker_idle_timeout(timeout)
    };
    let mut last_wt_probe = Instant::now();
    let mut last_wt_fingerprint = idle_timeout
        .and(working_dir)
        .and_then(worktree_activity_fingerprint);
    let mut last_orphan_probe = Instant::now();
    let mut long_running_warned = false;

    let mut timed_out = false;
    let mut idle_timed_out_secs: Option<u64> = None;
    let mut recovered_orphan_reply: Option<(String, Option<String>, AgyRecoveredReply)> = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if crate::autopilot::is_current_task_cancelled() {
                    crate::autopilot::kill_child_tree(&mut child);
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err(ProviderError::ProviderError);
                }
                let elapsed = started.elapsed();
                if !long_running_warned
                    && elapsed >= Duration::from_secs(WORKER_LONG_RUNNING_WARN_SECONDS)
                    && timeout > Duration::from_secs(WORKER_LONG_RUNNING_WARN_SECONDS)
                {
                    long_running_warned = true;
                    if let Some(ref key) = loop_stream_key {
                        crate::live_stream::publish_status(
                            key,
                            "long_running",
                            "1시간 초과 실행 중 · 계속 진행 (이상 시 취소)",
                        );
                        crate::live_stream::publish_log(
                            key,
                            "실행 1시간 경과 — 강제 중단 없이 계속 진행 중입니다. 반복 오류가 보이면 [작업 취소]를 눌러 주세요.",
                        );
                    }
                }
                if elapsed >= timeout {
                    timed_out = true;
                    crate::autopilot::kill_child_tree(&mut child);
                    break None;
                }
                if let (Some(guard), Some(mon)) = (agy_guard, agy_monitor.as_ref()) {
                    if last_orphan_probe.elapsed() >= Duration::from_secs(2) {
                        last_orphan_probe = Instant::now();
                        let snapshot = mon.lock().ok().map(|m| {
                            (
                                m.conversation_id.clone(),
                                m.init_model.clone(),
                                m.idle_waiting_bg_since_ms,
                            )
                        });
                        if let Some((Some(cid), init_model, Some(idle_since_ms))) = snapshot {
                            let elapsed_ms = elapsed.as_millis() as u64;
                            let grace_ms = guard.sentinel_grace.as_millis() as u64;
                            let last_ms = last_activity_ms.load(Ordering::Relaxed);
                            if elapsed_ms.saturating_sub(idle_since_ms) >= grace_ms
                                && elapsed_ms.saturating_sub(last_ms) >= grace_ms
                            {
                                if let Some(reply) =
                                    read_agy_completed_final_reply(&guard.user_home, &cid)
                                {
                                    if reply.has_final_sentinel
                                        && matches!(child.try_wait(), Ok(None))
                                    {
                                        crate::autopilot::kill_child_tree(&mut child);
                                        recovered_orphan_reply = Some((cid, init_model, reply));
                                        break None;
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(idle_limit) = idle_timeout {
                    if let Some(dir) = working_dir {
                        if last_wt_probe.elapsed() >= Duration::from_secs(15) {
                            last_wt_probe = Instant::now();
                            let current_fp = worktree_activity_fingerprint(dir);
                            if current_fp.is_some() && current_fp != last_wt_fingerprint {
                                last_wt_fingerprint = current_fp;
                                last_activity_ms
                                    .store(elapsed.as_millis() as u64, Ordering::Relaxed);
                            }
                        }
                    }
                    let last_ms = last_activity_ms.load(Ordering::Relaxed);
                    let idle_elapsed_ms = (elapsed.as_millis() as u64).saturating_sub(last_ms);
                    if idle_elapsed_ms >= idle_limit.as_millis() as u64 {
                        timed_out = true;
                        idle_timed_out_secs = Some(idle_limit.as_secs());
                        crate::autopilot::kill_child_tree(&mut child);
                        break None;
                    }
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                crate::autopilot::kill_child_tree(&mut child);
                break None;
            }
        }
    };

    let mut stdout = stdout_handle.join().unwrap_or_default();
    let mut stderr = stderr_handle.join().unwrap_or_default();
    if timed_out && recovered_orphan_reply.is_none() {
        if let (Some(guard), Some(mon)) = (agy_guard, agy_monitor.as_ref()) {
            let snapshot = mon.lock().ok().map(|m| {
                (
                    m.conversation_id.clone(),
                    m.init_model.clone(),
                    m.idle_waiting_bg_since_ms,
                )
            });
            if let Some((Some(cid), init_model, Some(_))) = snapshot {
                if let Some(reply) = read_agy_completed_final_reply(&guard.user_home, &cid) {
                    if reply.has_final_sentinel
                        || reply.content.chars().count() >= AGY_ORPHAN_BG_TIMEOUT_MIN_CHARS
                    {
                        recovered_orphan_reply = Some((cid, init_model, reply));
                        timed_out = false;
                        idle_timed_out_secs = None;
                    }
                }
            }
        }
    }
    if let Some((cid, init_model, reply)) = recovered_orphan_reply {
        let synthetic = build_synthetic_agy_result_line(&cid, &reply, init_model.as_deref());
        if !stdout.is_empty() && !stdout.ends_with('\n') {
            stdout.push('\n');
        }
        stdout.push_str(&synthetic);
        stdout.push('\n');
        if !stderr.is_empty() && !stderr.ends_with('\n') {
            stderr.push('\n');
        }
        stderr.push_str(AGY_ORPHAN_BG_RECOVERED_MARKER);
        return Ok(CliCommandResult {
            exit_success: true,
            exit_code: Some(0),
            stdout,
            stderr,
            timed_out: false,
        });
    }
    if let Some(idle_secs) = idle_timed_out_secs {
        if !stderr.is_empty() && !stderr.ends_with('\n') {
            stderr.push('\n');
        }
        stderr.push_str(&format!("{IDLE_TIMEOUT_MARKER_PREFIX}{idle_secs}s]"));
    }
    Ok(CliCommandResult {
        exit_success: status.map(|s| s.success()).unwrap_or(false),
        exit_code: status.and_then(|s| s.code()),
        stdout,
        stderr,
        timed_out,
    })
}

fn compact_stream_target(raw: &str) -> String {
    let normalized = raw.trim().replace('\\', "/");
    let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
    let short = if parts.len() > 2 {
        format!("…/{}/{}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        normalized
    };
    let single_line = short.replace(['\r', '\n'], " ");
    single_line.chars().take(72).collect()
}

fn format_worker_tool_label(tool_name: &str, target: Option<&str>) -> String {
    let lower = tool_name.to_ascii_lowercase();
    let verb = if lower.contains("edit")
        || lower.contains("write")
        || lower.contains("patch")
        || lower.contains("replace")
        || lower.contains("file_change")
    {
        "파일 수정"
    } else if lower.contains("read") || lower.contains("view") || lower.contains("list") {
        "파일 읽기"
    } else if lower.contains("search")
        || lower.contains("grep")
        || lower.contains("glob")
        || lower.contains("find")
    {
        "코드 검색"
    } else if lower.contains("command")
        || lower.contains("shell")
        || lower.contains("bash")
        || lower.contains("exec")
    {
        "명령 실행"
    } else if lower.contains("web") || lower.contains("browser") {
        "외부 확인"
    } else if lower.contains("think") || lower.contains("plan") {
        "설계·정리"
    } else {
        "도구 실행"
    };
    match target.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => format!("{verb}: {}", compact_stream_target(t)),
        None => format!("{verb} 중..."),
    }
}

fn extract_tool_target_from_value(obj: &Value) -> Option<String> {
    for key in [
        "file_path",
        "path",
        "Path",
        "TargetFile",
        "command",
        "CommandLine",
        "pattern",
        "query",
        "url",
    ] {
        if let Some(s) = obj
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(s.to_string());
        }
    }
    None
}

pub(crate) fn publish_cli_stream_line(
    key: &str,
    line: &str,
    is_worker_mode: bool,
    last_tool_label: &mut String,
) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
    if !trimmed.starts_with('{') {
        if is_worker_mode {
            let short: String = trimmed.chars().take(160).collect();
            if *last_tool_label != short {
                *last_tool_label = short.clone();
                crate::live_stream::publish_log(key, short);
            }
        }
        return;
    }
    let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
        return;
    };

    // 1) Antigravity CLI (`agy --output-format stream-json`)
    let ev_name = val.get("event").and_then(Value::as_str).unwrap_or("");
    if ev_name == "init" {
        if let Some(cid) = val
            .get("conversation_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            crate::live_stream::publish_session(key, cid);
        }
        crate::live_stream::publish_status(
            key,
            "thinking",
            if is_worker_mode {
                "대원 연결됨 · 코드 살펴보는 중..."
            } else {
                "엘빈 연결됨 · 생각 중..."
            },
        );
        return;
    }
    if ev_name == "step_update" {
        let Some(su) = val.get("step_update") else {
            return;
        };
        let step_type = su.get("step_type").and_then(Value::as_str).unwrap_or("");
        if step_type == "agent_response" {
            if let Some(delta) = su.get("text_delta").and_then(Value::as_str) {
                if !delta.is_empty() && !is_worker_mode {
                    crate::live_stream::publish_delta(key, delta);
                }
            }
            return;
        }
        let target = extract_tool_target_from_value(su).or_else(|| {
            su.get("args")
                .or_else(|| su.get("input"))
                .and_then(extract_tool_target_from_value)
        });
        let label = if is_worker_mode {
            format_worker_tool_label(step_type, target.as_deref())
        } else {
            let lower = step_type.to_ascii_lowercase();
            if lower.contains("read") || lower.contains("view") || lower.contains("list") {
                "파일·문서 읽는 중...".to_string()
            } else if lower.contains("search") || lower.contains("grep") || lower.contains("find") {
                "코드·기록 검색 중...".to_string()
            } else if lower.contains("command") || lower.contains("shell") || lower.contains("exec")
            {
                "상태·명령 확인 중...".to_string()
            } else if lower.contains("web") || lower.contains("browser") {
                "외부 자료 확인 중...".to_string()
            } else if lower.contains("think") || lower.contains("plan") {
                "내용 정리·판단 중...".to_string()
            } else {
                String::new()
            }
        };
        if !label.is_empty() && *last_tool_label != label {
            *last_tool_label = label.clone();
            crate::live_stream::publish_tool(key, &label);
            if is_worker_mode {
                crate::live_stream::publish_log(key, label);
            }
        }
        return;
    }

    if !is_worker_mode {
        return;
    }

    // 2) OMP (`--mode json`), Claude (`stream-json`), and Codex (`--json`) worker streams
    let ev_type = val.get("type").and_then(Value::as_str).unwrap_or("");
    match ev_type {
        // OMP tool execution events
        "tool_execution_start" | "tool_call" => {
            let tool = val
                .get("toolName")
                .or_else(|| val.get("tool"))
                .or_else(|| val.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("tool");
            let target = val
                .get("args")
                .or_else(|| val.get("input"))
                .and_then(extract_tool_target_from_value)
                .or_else(|| extract_tool_target_from_value(&val));
            let label = format_worker_tool_label(tool, target.as_deref());
            if *last_tool_label != label {
                *last_tool_label = label.clone();
                crate::live_stream::publish_tool(key, &label);
                crate::live_stream::publish_log(key, label);
            }
        }
        // Claude / OMP assistant message blocks (`tool_use` / `toolCall` / short `text`)
        "assistant" | "message_end" | "turn_end" => {
            let msg = val.get("message").unwrap_or(&val);
            if let Some(content) = msg.get("content").and_then(Value::as_array) {
                for block in content {
                    let btype = block.get("type").and_then(Value::as_str).unwrap_or("");
                    if btype == "tool_use" || btype == "toolCall" || btype == "tool_call" {
                        let tool = block
                            .get("name")
                            .or_else(|| block.get("toolName"))
                            .and_then(Value::as_str)
                            .unwrap_or("tool");
                        let target = block
                            .get("input")
                            .or_else(|| block.get("arguments"))
                            .or_else(|| block.get("args"))
                            .and_then(extract_tool_target_from_value);
                        let label = format_worker_tool_label(tool, target.as_deref());
                        if *last_tool_label != label {
                            *last_tool_label = label.clone();
                            crate::live_stream::publish_tool(key, &label);
                            crate::live_stream::publish_log(key, label);
                        }
                    } else if btype == "text" {
                        if let Some(txt) = block
                            .get("text")
                            .and_then(Value::as_str)
                            .and_then(|s| s.lines().find(|l| !l.trim().is_empty()))
                            .map(str::trim)
                        {
                            let note: String =
                                format!("진행 메모: {txt}").chars().take(160).collect();
                            if *last_tool_label != note {
                                *last_tool_label = note.clone();
                                crate::live_stream::publish_log(key, note);
                            }
                        }
                    }
                }
            }
        }
        // Codex `--json` events
        "item.started" | "item.completed" => {
            if let Some(item) = val.get("item") {
                let itype = item.get("type").and_then(Value::as_str).unwrap_or("");
                let label = if itype == "command_execution" {
                    let cmd = item.get("command").and_then(Value::as_str);
                    format_worker_tool_label("command", cmd)
                } else if itype == "file_change" {
                    let first_path = item
                        .get("changes")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(|c| c.get("path").and_then(Value::as_str));
                    format_worker_tool_label("file_change", first_path)
                } else if itype == "agent_message" {
                    item.get("text")
                        .and_then(Value::as_str)
                        .and_then(|s| s.lines().find(|l| !l.trim().is_empty()))
                        .map(|l| format!("진행 메모: {}", l.trim()))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                if !label.is_empty() && *last_tool_label != label {
                    *last_tool_label = label.clone();
                    if !label.starts_with("진행 메모:") {
                        crate::live_stream::publish_tool(key, &label);
                    }
                    crate::live_stream::publish_log(key, label);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
fn publish_agy_stream_line(key: &str, line: &str, last_tool_label: &mut String) {
    publish_cli_stream_line(key, line, false, last_tool_label);
}

fn read_pipe_tracking_activity<R: Read>(
    pipe: Option<R>,
    started: Instant,
    last_activity_ms: Arc<AtomicU64>,
    agy_monitor: Option<Arc<Mutex<AgyStreamMonitor>>>,
    is_stderr: bool,
    live_stream_key: Option<String>,
    live_stream_worker: bool,
) -> String {
    let Some(mut reader) = pipe else {
        return String::new();
    };
    let mut buf = Vec::new();
    let mut line_buf = Vec::new();
    let mut last_tool_label = String::new();
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let slice = &chunk[..n];
                buf.extend_from_slice(slice);
                let now_ms = started.elapsed().as_millis() as u64;
                last_activity_ms.store(now_ms, Ordering::Relaxed);
                if is_stderr {
                    if let Some(mon) = agy_monitor.as_ref() {
                        let text = String::from_utf8_lossy(slice);
                        if text.contains(AGY_IDLE_WAITING_BG_MARKER) {
                            if let Ok(mut guard) = mon.lock() {
                                guard.idle_waiting_bg_since_ms = Some(now_ms);
                            }
                        } else {
                            // Handle marker split across chunk boundaries.
                            line_buf.extend_from_slice(slice);
                            if line_buf.len() > 2048 {
                                let drain = line_buf.len() - 512;
                                line_buf.drain(..drain);
                            }
                            if String::from_utf8_lossy(&line_buf)
                                .contains(AGY_IDLE_WAITING_BG_MARKER)
                            {
                                if let Ok(mut guard) = mon.lock() {
                                    guard.idle_waiting_bg_since_ms = Some(now_ms);
                                }
                                line_buf.clear();
                            }
                        }
                    }
                } else {
                    let needs_init = agy_monitor
                        .as_ref()
                        .and_then(|mon| mon.lock().ok())
                        .is_some_and(|g| g.conversation_id.is_none());
                    if needs_init || live_stream_key.is_some() {
                        line_buf.extend_from_slice(slice);
                        while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
                            let line_bytes: Vec<u8> = line_buf.drain(..=pos).collect();
                            let line = String::from_utf8_lossy(&line_bytes);
                            if let Some(mon) = agy_monitor.as_ref() {
                                let still_needs_init =
                                    mon.lock().ok().is_some_and(|g| g.conversation_id.is_none());
                                if still_needs_init {
                                    if let Some((cid, model)) =
                                        extract_agy_init_fields_from_line(&line)
                                    {
                                        if let Ok(mut guard) = mon.lock() {
                                            if guard.conversation_id.is_none() {
                                                guard.conversation_id = cid;
                                            }
                                            if guard.init_model.is_none() {
                                                guard.init_model = model;
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(ref stream_key) = live_stream_key {
                                publish_cli_stream_line(
                                    stream_key,
                                    &line,
                                    live_stream_worker,
                                    &mut last_tool_label,
                                );
                            }
                        }
                        if line_buf.len() > 131_072 {
                            line_buf.clear();
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

pub fn find_executable_in_path(candidates: &[&str]) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for candidate in candidates {
            let full = dir.join(candidate);
            if full.is_file() {
                return Some(full.to_string_lossy().into_owned());
            }
        }
    }
    None
}

pub fn discover_cli_command(kind: SubscriptionCliKind) -> Option<String> {
    if let Some(explicit) = first_env(&[kind.command_env()]) {
        return Some(explicit);
    }
    match kind {
        SubscriptionCliKind::Claude => {
            if let Some(found) = find_executable_in_path(&["claude.exe", "claude.cmd", "claude"]) {
                return Some(found);
            }
            if let Ok(profile) = std::env::var("USERPROFILE") {
                let local_bin = PathBuf::from(profile)
                    .join(".local")
                    .join("bin")
                    .join("claude.exe");
                if local_bin.is_file() {
                    return Some(local_bin.to_string_lossy().into_owned());
                }
            }
            None
        }
        SubscriptionCliKind::Gemini => {
            if let Some(explicit) = first_env(&["V2_AGY_COMMAND"]) {
                return Some(explicit);
            }
            if let Some(found) = find_executable_in_path(&["agy.exe", "agy.cmd", "agy"]) {
                return Some(found);
            }
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                let agy_bin = PathBuf::from(local_app_data)
                    .join("agy")
                    .join("bin")
                    .join("agy.exe");
                if agy_bin.is_file() {
                    return Some(agy_bin.to_string_lossy().into_owned());
                }
            }
            find_executable_in_path(&["gemini.exe", "gemini.cmd", "gemini"])
        }
        SubscriptionCliKind::Omp => find_executable_in_path(&["omp.exe", "omp.cmd", "omp"]),
    }
}

pub fn command_exists_on_host(command: &str) -> bool {
    let path = Path::new(command);
    if path.components().count() > 1 {
        return path.is_file();
    }
    let lower = command.to_ascii_lowercase();
    let candidates: Vec<String> =
        if cfg!(windows) && !lower.ends_with(".exe") && !lower.ends_with(".cmd") {
            vec![
                format!("{command}.exe"),
                format!("{command}.cmd"),
                format!("{command}.bat"),
                command.to_string(),
            ]
        } else {
            vec![command.to_string()]
        };
    let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
    find_executable_in_path(&refs).is_some()
}

pub fn compose_agy_model_id(base_model: &str, reasoning_effort: Option<&str>) -> String {
    let trimmed = base_model.trim();
    if trimmed.ends_with("-low")
        || trimmed.ends_with("-medium")
        || trimmed.ends_with("-high")
        || trimmed.ends_with("-xhigh")
    {
        return trimmed.to_string();
    }
    let supports_xhigh = matches!(trimmed, "gemini-4-neon" | "gemini-4-hydrogen");
    let supports_effort_suffix = matches!(
        trimmed,
        "gemini-4-neon"
            | "gemini-4-carbon"
            | "gemini-4-hydrogen"
            | "claude-opus-5-5"
            | "claude-sonnet-5-5"
    );
    if !supports_effort_suffix {
        return trimmed.to_string();
    }
    let raw_effort = reasoning_effort
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "high".to_string());
    let suffix = match raw_effort.as_str() {
        "low" => "low",
        "medium" | "standard" => "medium",
        "xhigh" | "max" if supports_xhigh => "xhigh",
        _ => "high",
    };
    format!("{trimmed}-{suffix}")
}

pub fn build_cli_args(
    kind: SubscriptionCliKind,
    model_id: &str,
    prompt: &str,
    execution_mode: ExecutionMode,
) -> Vec<String> {
    build_cli_args_for_command(kind, "", model_id, prompt, execution_mode, None)
}

pub fn build_cli_args_for_command(
    kind: SubscriptionCliKind,
    command: &str,
    model_id: &str,
    prompt: &str,
    execution_mode: ExecutionMode,
    reasoning_effort: Option<&str>,
) -> Vec<String> {
    match kind {
        SubscriptionCliKind::Claude => {
            let mut args = vec![
                "-p".to_string(),
                prompt.to_string(),
                "--output-format".to_string(),
                "json".to_string(),
                "--model".to_string(),
                model_id.to_string(),
            ];
            if let Some(eff) = reasoning_effort.map(str::trim).filter(|s| !s.is_empty()) {
                let mapped = match eff.to_ascii_lowercase().as_str() {
                    "low" => Some("low"),
                    "medium" | "standard" => Some("medium"),
                    "high" => Some("high"),
                    "xhigh" | "max" => Some("max"),
                    _ => None,
                };
                if let Some(level) = mapped {
                    args.extend(["--effort".to_string(), level.to_string()]);
                }
            }
            match execution_mode {
                ExecutionMode::WorkerExecution => {
                    args.extend(["--permission-mode".to_string(), "acceptEdits".to_string()]);
                }
                ExecutionMode::CouncilReview | ExecutionMode::WorkerRun => {
                    args.extend(["--tools".to_string(), String::new()]);
                }
            }
            args
        }
        SubscriptionCliKind::Gemini => {
            let base = command_basename(command).to_ascii_lowercase();
            if base == "agy" || base == "agy.exe" || base == "agy.cmd" {
                let resolved_model = compose_agy_model_id(model_id, reasoning_effort);
                // agy ignores `--mode` while `--disable-slash-commands` is set (it warns
                // "--mode plan has no effect while slash command expansion is disabled").
                // Measured 2026-12-02 (agy 1.5.21, D-027 step 1):
                // - Council: `--disable-slash-commands` stays. The mode is ignored, but headless
                //   print mode auto-denies write_file and command, so the review stays read-only.
                // - Worker: `--mode accept-edits` must take effect, otherwise every edit is
                //   auto-denied and the Worker cannot change anything. Shell commands are still
                //   auto-denied in headless mode; the core runs verification itself.
                let mut args = vec![
                    "-p".to_string(),
                    prompt.to_string(),
                    "--output-format".to_string(),
                    "stream-json".to_string(),
                    "--model".to_string(),
                    resolved_model,
                ];
                match execution_mode {
                    ExecutionMode::WorkerExecution => {
                        args.extend(["--mode".to_string(), "accept-edits".to_string()]);
                    }
                    ExecutionMode::CouncilReview | ExecutionMode::WorkerRun => {
                        args.extend([
                            "--mode".to_string(),
                            "plan".to_string(),
                            "--disable-slash-commands".to_string(),
                        ]);
                    }
                }
                return args;
            }
            let mut args = vec![
                "-p".to_string(),
                prompt.to_string(),
                "--output-format".to_string(),
                "json".to_string(),
                "--skip-trust".to_string(),
                "-m".to_string(),
                model_id.to_string(),
            ];
            if execution_mode == ExecutionMode::WorkerExecution {
                args.push("--yolo".to_string());
            }
            args
        }
        SubscriptionCliKind::Omp => {
            // Oh My Pi (OMP) CLI runs non-interactively with strict isolation:
            // - `--no-extensions`, `--no-context-files`, `--no-session` prevent user plugins,
            //   repo AGENTS.md/CLAUDE.md leaks, and cross-run session coupling.
            // - `--no-tools` disables MCP, LSP, memory, eval, bash, and web tools.
            // - WorkerExecution enables only file tools (`read,edit,write,grep,glob`);
            //   shell commands stay blocked and verification runs in the V2 core.
            // - CouncilReview/WorkerRun leave tools empty unless an evidence file is placed.
            let mut args = vec![
                "--model".to_string(),
                model_id.to_string(),
                "--no-extensions".to_string(),
                "--no-context-files".to_string(),
                "--no-session".to_string(),
                "--mode".to_string(),
                "json".to_string(),
            ];
            if let Some(eff) = reasoning_effort.map(str::trim).filter(|s| !s.is_empty()) {
                let mapped = match eff.to_ascii_lowercase().as_str() {
                    "off" => Some("off"),
                    "minimal" => Some("minimal"),
                    "low" => Some("low"),
                    "medium" | "standard" => Some("medium"),
                    "high" => Some("high"),
                    "xhigh" => Some("xhigh"),
                    "max" => Some("max"),
                    "auto" => Some("auto"),
                    _ => None,
                };
                if let Some(level) = mapped {
                    args.extend(["--thinking".to_string(), level.to_string()]);
                }
            }
            args.push("--no-tools".to_string());
            if execution_mode == ExecutionMode::WorkerExecution {
                args.extend([
                    "--tools".to_string(),
                    "read,edit,write,grep,glob".to_string(),
                ]);
            }
            args.extend(["-p".to_string(), prompt.to_string()]);
            args
        }
    }
}

/// `ModelRequest.metadata` key of a file to place in the review's working directory:
/// `{"name": "<plain file name>", "content": "<text>"}`.
pub const EVIDENCE_FILE_METADATA_KEY: &str = "evidence_file";

/// Writes the evidence file of a review into the model's isolated working directory. The name
/// must be a plain file name: nothing is ever written outside that directory.
fn place_evidence_file(dir: &Path, file: &Value) -> Result<(), String> {
    let name = file
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let content = file.get("content").and_then(Value::as_str);
    // Windows opens a device, not a file, for these names with any extension, and drops a
    // trailing dot or space from a name.
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device_name = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.ends_with(|ch: char| ch.is_ascii_digit()));
    let plain_name = !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.ends_with(['.', ' '])
        && !device_name
        && Path::new(name).file_name().and_then(|n| n.to_str()) == Some(name);
    let (true, Some(content)) = (plain_name, content) else {
        return Err("the evidence file needs a plain file name and text content".to_string());
    };
    fs::write(dir.join(name), content)
        .map_err(|_| "failed to write the evidence file into the isolated directory".to_string())
}

/// Metadata key to run a read-only consultation/planning call directly inside a project's
/// repository root with read-only file inspection tools (`Read/Grep/Glob` or `read,grep,glob`),
/// never enabling write/edit/shell tools.
pub const READ_ONLY_REPO_DIR_METADATA_KEY: &str = "read_only_repo_dir";

/// Metadata key (`true`) to allow Elvin's direct-chat, consult, and solo-briefing calls to use
/// internet search, external URLs, installed skills, MCP servers, and local research CLIs
/// (`yt-dlp`, `ffmpeg`, `aside`, etc.) without lifting isolation on automated code-review calls.
pub const ALLOW_EXTERNAL_TOOLS_METADATA_KEY: &str = "allow_external_tools";

/// Metadata key carrying a `live_stream` channel key (`dispatch_id` or `task_id`) so `agy`
/// NDJSON token deltas and tool activity stream live to the UI over SSE while running.
pub const LIVE_STREAM_KEY_METADATA_KEY: &str = "live_stream_key";

/// Metadata key carrying a persisted `agy` conversation ID to pass via `--resume <id>` so
/// consecutive chat turns in the same thread keep real stateful session memory.
pub const RESUME_CONVERSATION_ID_METADATA_KEY: &str = "resume_conversation_id";

fn safe_agy_resume_id(raw: Option<&str>) -> Option<String> {
    let s = raw?.trim();
    if s.len() < 4 || s.len() > 128 {
        return None;
    }
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Some(s.to_string())
    } else {
        None
    }
}

/// Returns whether the request explicitly opted into external research / browser (`aside`) tools.
fn request_allows_external_tools(request: &ModelRequest) -> bool {
    request
        .metadata
        .get(ALLOW_EXTERNAL_TOOLS_METADATA_KEY)
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// Applies the request's tool permission tier (`allow_external_tools` > `read_only_repo_mode` >
/// `evidence_file_placed`) uniformly across primary CLI calls and emergency OMP fallback paths.
fn apply_cli_tool_permissions(
    kind: SubscriptionCliKind,
    command: &str,
    allow_external_tools: bool,
    read_only_repo_mode: bool,
    evidence_file_placed: bool,
    args: &mut Vec<String>,
) {
    if allow_external_tools {
        allow_external_research_tools(kind, command, args);
    } else if read_only_repo_mode {
        allow_read_only_repo_inspection(kind, args);
    } else if evidence_file_placed {
        allow_reading_the_evidence_file(kind, args);
    }
}

/// Unlocks web search, skills, MCP, and external research tools for Elvin's orchestrator calls.
fn allow_external_research_tools(kind: SubscriptionCliKind, command: &str, args: &mut Vec<String>) {
    let base = Path::new(command)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(command)
        .to_ascii_lowercase();
    match kind {
        SubscriptionCliKind::Gemini => {
            if base == "agy" || base == "agy.exe" || base == "agy.cmd" {
                args.retain(|a| a != "--disable-slash-commands");
                // Strip `--mode <value>` (e.g. `--mode plan`) so agy runs cleanly in its
                // default mode without emitting `warning: --mode auto is not available for
                // this account; continuing in the default mode.` on stderr.
                while let Some(index) = args.iter().position(|arg| arg == "--mode") {
                    args.remove(index);
                    if index < args.len() {
                        args.remove(index);
                    }
                }
                if !args.iter().any(|a| a == "--dangerously-skip-permissions") {
                    args.push("--dangerously-skip-permissions".to_string());
                }
            } else if !args.iter().any(|a| a == "--yolo") {
                args.push("--yolo".to_string());
            }
        }
        SubscriptionCliKind::Claude => {
            if let Some(index) = args.iter().position(|arg| arg == "--tools") {
                if let Some(value) = args.get_mut(index + 1) {
                    *value = "Read,Grep,Glob,WebSearch,WebFetch,Bash".to_string();
                }
            }
        }
        SubscriptionCliKind::Omp => {
            args.retain(|a| a != "--no-tools");
            if let Some(index) = args.iter().position(|arg| arg == "--tools") {
                if let Some(value) = args.get_mut(index + 1) {
                    *value = "read,grep,glob,bash,web_search".to_string();
                }
            } else if let Some(p_idx) = args.iter().position(|arg| arg == "-p") {
                args.insert(p_idx, "read,grep,glob,bash,web_search".to_string());
                args.insert(p_idx, "--tools".to_string());
            }
        }
    }
}

/// Enables read-only repository inspection tools (file read, grep, glob — never write/edit/shell)
/// for consultation, planning, and checklist generation inside a project directory.
fn allow_read_only_repo_inspection(kind: SubscriptionCliKind, args: &mut Vec<String>) {
    match kind {
        SubscriptionCliKind::Claude => {
            if let Some(index) = args.iter().position(|arg| arg == "--tools") {
                if let Some(value) = args.get_mut(index + 1) {
                    *value = "Read,Grep,Glob".to_string();
                }
            }
        }
        SubscriptionCliKind::Omp => {
            if let Some(index) = args.iter().position(|arg| arg == "--tools") {
                if let Some(value) = args.get_mut(index + 1) {
                    *value = "read,grep,glob".to_string();
                }
            } else if let Some(p_idx) = args.iter().position(|arg| arg == "-p") {
                args.insert(p_idx, "read,grep,glob".to_string());
                args.insert(p_idx, "--tools".to_string());
            }
        }
        SubscriptionCliKind::Gemini => {}
    }
}

/// A review that reads its evidence from a file needs the read tool and nothing else. Claude
/// runs reviews with no tools at all, so the read tool is switched on for this call (reads
/// outside the working directory stay refused: measured 2026-12-03, claude 2.1.285). agy reads
/// files inside its working directory with the review flags as they are (measured the same
/// day, agy 1.5.22).
fn allow_reading_the_evidence_file(kind: SubscriptionCliKind, args: &mut Vec<String>) {
    match kind {
        SubscriptionCliKind::Claude => {
            if let Some(index) = args.iter().position(|arg| arg == "--tools") {
                if let Some(value) = args.get_mut(index + 1) {
                    *value = "Read".to_string();
                }
            }
        }
        SubscriptionCliKind::Omp => {
            if let Some(index) = args.iter().position(|arg| arg == "--tools") {
                if let Some(value) = args.get_mut(index + 1) {
                    *value = "read".to_string();
                }
            } else if let Some(p_idx) = args.iter().position(|arg| arg == "-p") {
                args.insert(p_idx, "read".to_string());
                args.insert(p_idx, "--tools".to_string());
            }
        }
        SubscriptionCliKind::Gemini => {}
    }
}

/// The same directory with Windows short names (`USERNA~1`) written out. Where `%TEMP%` is
/// in the short form, Claude refuses to read a file of its own working directory: it compares
/// the path it is asked for with the directory it was started in, and the two are spelled
/// differently (measured 2026-12-03, claude 2.1.285: both spellings of the evidence file were
/// refused from a short-form directory, the read went through from the long form). A path that
/// cannot be resolved is returned as it is.
fn long_form_of(path: &Path) -> PathBuf {
    let Ok(resolved) = fs::canonicalize(path) else {
        return path.to_path_buf();
    };
    // `canonicalize` answers in the `\\?\C:\...` form on Windows, which some programs do not
    // take as a working directory. Only the plain drive form is unwrapped.
    match resolved
        .to_str()
        .and_then(|text| text.strip_prefix(r"\\?\"))
    {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => resolved,
    }
}

struct IsolatedTempDir {
    path: PathBuf,
}

impl IsolatedTempDir {
    fn create(prefix: &str) -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!("v2-{prefix}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }
}

impl Drop for IsolatedTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Debug, Clone)]
pub struct SubscriptionCliConfig {
    pub kind: SubscriptionCliKind,
    pub command: Option<String>,
    pub model_id: Option<String>,
    pub reasoning_effort: Option<String>,
    pub timeout_seconds: u64,
    pub verify_command_exists: bool,
}

impl SubscriptionCliConfig {
    pub fn from_env(kind: SubscriptionCliKind, override_model_id: Option<&str>) -> Self {
        Self::from_env_with_effort(kind, override_model_id, None)
    }

    pub fn from_env_with_effort(
        kind: SubscriptionCliKind,
        override_model_id: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> Self {
        let model_id = override_model_id
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(ToString::to_string)
            .or_else(|| first_env(&[kind.model_env()]))
            .or_else(|| Some(kind.default_model_id().to_string()));
        let timeout_seconds = resolve_timeout_from_env(kind.provider_id(), model_id.as_deref());
        Self {
            kind,
            command: discover_cli_command(kind),
            model_id,
            reasoning_effort: reasoning_effort
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            timeout_seconds,
            verify_command_exists: true,
        }
    }

    pub fn for_test(
        kind: SubscriptionCliKind,
        command: Option<String>,
        model_id: Option<String>,
    ) -> Self {
        let timeout_seconds = TimeoutPolicy::default().resolve(
            kind.provider_id(),
            model_id.as_deref(),
            &TimeoutOverrides::default(),
        );
        Self {
            kind,
            command,
            model_id,
            reasoning_effort: None,
            timeout_seconds,
            verify_command_exists: false,
        }
    }
}

pub struct SubscriptionCliAdapter<R: CliProcessRunner = OsCliRunner> {
    config: SubscriptionCliConfig,
    runner: R,
}

pub type ClaudeCliAdapter<R = OsCliRunner> = SubscriptionCliAdapter<R>;
pub type GeminiCliAdapter<R = OsCliRunner> = SubscriptionCliAdapter<R>;
pub type OmpCliAdapter<R = OsCliRunner> = SubscriptionCliAdapter<R>;

impl SubscriptionCliAdapter<OsCliRunner> {
    pub fn claude_from_env() -> Self {
        Self {
            config: SubscriptionCliConfig::from_env(SubscriptionCliKind::Claude, None),
            runner: OsCliRunner,
        }
    }

    pub fn claude_from_env_with_model_and_effort(
        model_id: &str,
        reasoning_effort: Option<&str>,
    ) -> Self {
        Self {
            config: SubscriptionCliConfig::from_env_with_effort(
                SubscriptionCliKind::Claude,
                Some(model_id),
                reasoning_effort,
            ),
            runner: OsCliRunner,
        }
    }

    pub fn gemini_from_env() -> Self {
        Self {
            config: SubscriptionCliConfig::from_env(SubscriptionCliKind::Gemini, None),
            runner: OsCliRunner,
        }
    }

    pub fn gemini_from_env_with_model_and_effort(
        model_id: &str,
        reasoning_effort: Option<&str>,
    ) -> Self {
        Self {
            config: SubscriptionCliConfig::from_env_with_effort(
                SubscriptionCliKind::Gemini,
                Some(model_id),
                reasoning_effort,
            ),
            runner: OsCliRunner,
        }
    }

    pub fn omp_from_env() -> Self {
        Self {
            config: SubscriptionCliConfig::from_env(SubscriptionCliKind::Omp, None),
            runner: OsCliRunner,
        }
    }

    pub fn omp_from_env_with_model_and_effort(
        model_id: &str,
        reasoning_effort: Option<&str>,
    ) -> Self {
        Self {
            config: SubscriptionCliConfig::from_env_with_effort(
                SubscriptionCliKind::Omp,
                Some(model_id),
                reasoning_effort,
            ),
            runner: OsCliRunner,
        }
    }
}

impl<R: CliProcessRunner> SubscriptionCliAdapter<R> {
    pub fn with_runner(config: SubscriptionCliConfig, runner: R) -> Self {
        Self { config, runner }
    }

    fn build_environment(&self) -> HashMap<String, String> {
        let mut env = HashMap::new();
        for key in CLI_ENV_ALLOWLIST {
            if let Ok(value) = std::env::var(key) {
                if !value.trim().is_empty() {
                    env.insert((*key).to_string(), value);
                }
            }
        }
        if self.config.kind == SubscriptionCliKind::Gemini {
            apply_gemini_home_override(&mut env, first_env(&[GEMINI_HOME_ENV]).as_deref());
        } else if self.config.kind == SubscriptionCliKind::Omp {
            apply_omp_home_override(&mut env, first_env(&[OMP_HOME_ENV]).as_deref());
        }
        env
    }

    fn build_base_environment() -> HashMap<String, String> {
        let mut env = HashMap::new();
        for key in CLI_ENV_ALLOWLIST {
            if let Ok(value) = std::env::var(key) {
                if !value.trim().is_empty() {
                    env.insert((*key).to_string(), value);
                }
            }
        }
        env
    }

    #[allow(clippy::too_many_arguments)]
    fn try_gemini_api_key_fallback(
        &self,
        request: &ModelRequest,
        requested_model_id: &str,
        prompt: &str,
        reasoning_effort: Option<&str>,
        working_dir: Option<&Path>,
        read_only_repo_mode: bool,
        evidence_file_placed: bool,
        timeout_secs: u64,
        started: Instant,
    ) -> Option<ModelResponse> {
        let api_key = first_env(&[GEMINI_API_KEY_ENV])?;
        let omp_command = discover_cli_command(SubscriptionCliKind::Omp)?;
        if self.config.verify_command_exists && !command_exists_on_host(&omp_command) {
            return None;
        }
        let google_home = prepare_omp_google_api_home()?;
        let omp_model = normalize_gemini_api_omp_model(requested_model_id);
        let bare_model = omp_model.strip_prefix("google/").unwrap_or(&omp_model);
        let clamped_effort = reasoning_effort
            .map(|eff| crate::routing::clamp_effort_for_model(GEMINI_PROVIDER_ID, bare_model, eff));
        let mut args = build_cli_args_for_command(
            SubscriptionCliKind::Omp,
            &omp_command,
            &omp_model,
            prompt,
            request.execution_mode,
            clamped_effort.as_deref(),
        );
        apply_cli_tool_permissions(
            SubscriptionCliKind::Omp,
            &omp_command,
            request_allows_external_tools(request),
            read_only_repo_mode,
            evidence_file_placed,
            &mut args,
        );
        let command_line_units = windows_command_line_units(&omp_command, &args);
        if cfg!(windows) && command_line_units > WINDOWS_COMMAND_LINE_MAX_UNITS {
            let msg = format!(
                "the prompt does not fit in one Windows command line: it needs up to {command_line_units} UTF-16 units and the limit is {WINDOWS_COMMAND_LINE_MAX_UNITS}; shorten the task text (quotes, backslashes and emoji count double)"
            );
            return Some(failed_response(
                self.provider_id(),
                requested_model_id,
                ProviderError::ProviderError,
                &msg,
                started.elapsed().as_millis(),
            ));
        }

        let mut env = Self::build_base_environment();
        env.insert(
            "PI_CODING_AGENT_DIR".to_string(),
            google_home.to_string_lossy().into_owned(),
        );
        env.insert("GEMINI_API_KEY".to_string(), api_key.clone());
        env.insert("GOOGLE_API_KEY".to_string(), api_key);
        if request_is_aside_or_external_tools(request) {
            env.insert(
                INTERNAL_DISABLE_IDLE_TIMEOUT_ENV.to_string(),
                "1".to_string(),
            );
        }

        let result = match self.runner.run(
            &omp_command,
            &args,
            &env,
            working_dir,
            Duration::from_secs(timeout_secs.max(1)),
        ) {
            Ok(res) => res,
            Err(err) => {
                return Some(failed_response(
                    self.provider_id(),
                    requested_model_id,
                    err,
                    "Gemini API key (OMP) subprocess launch failed",
                    started.elapsed().as_millis(),
                ));
            }
        };

        let diag = SubprocessDiagnostic {
            command_basename: command_basename(&omp_command),
            exit_code: result.exit_code,
            timed_out: result.timed_out,
            stderr_summary: redact_diagnostic_text(&result.stderr),
            stdout_summary: redact_diagnostic_text(&result.stdout),
        };

        if result.timed_out {
            let msg =
                format_cli_timeout_message("Gemini API key (OMP)", timeout_secs, &result.stderr);
            let mut resp = failed_response(
                self.provider_id(),
                requested_model_id,
                ProviderError::Timeout,
                &msg,
                started.elapsed().as_millis(),
            );
            resp.diagnostic = Some(diag);
            return Some(resp);
        }

        if !result.exit_success {
            let msg = extract_cli_failure_message(
                SubscriptionCliKind::Omp,
                &result.stderr,
                &result.stdout,
                result.exit_code,
                &diag,
            );
            if crate::routing::is_quota_error(&msg) {
                crate::routing::mark_gemini_api_key_quota_exhausted(&msg);
            }
            let lower = format!("{}\n{}", result.stderr, result.stdout).to_ascii_lowercase();
            let err = if lower.contains("unauthorized")
                || lower.contains("api key not valid")
                || lower.contains("authentication")
            {
                ProviderError::AuthenticationFailed
            } else if lower.contains("model") && lower.contains("not found") {
                ProviderError::ModelNotFound
            } else {
                ProviderError::ProviderError
            };
            let mut resp = failed_response(
                self.provider_id(),
                requested_model_id,
                err,
                &msg,
                started.elapsed().as_millis(),
            );
            resp.diagnostic = Some(diag);
            return Some(resp);
        }

        let trimmed = result.stdout.trim();
        if trimmed.is_empty() {
            let mut resp = failed_response(
                self.provider_id(),
                requested_model_id,
                ProviderError::InvalidResponse,
                "Gemini API key (OMP) returned empty stdout",
                started.elapsed().as_millis(),
            );
            resp.diagnostic = Some(diag);
            return Some(resp);
        }

        let (output_text, observed_model_id, request_id, usage) =
            parse_cli_output(SubscriptionCliKind::Omp, trimmed);
        if output_text.trim().is_empty() {
            let err_msg = extract_cli_failure_message(
                SubscriptionCliKind::Omp,
                &result.stderr,
                &result.stdout,
                result.exit_code,
                &diag,
            );
            if crate::routing::is_quota_error(&err_msg) {
                crate::routing::mark_gemini_api_key_quota_exhausted(&err_msg);
            }
            let mut resp = failed_response(
                self.provider_id(),
                requested_model_id,
                ProviderError::InvalidResponse,
                &err_msg,
                started.elapsed().as_millis(),
            );
            resp.diagnostic = Some(diag);
            return Some(resp);
        }

        if !cfg!(test)
            && should_trigger_deepseek_refusal_fallback(
                request,
                requested_model_id,
                Some(&output_text),
                false,
            )
        {
            if let Some(resp) = self.try_deepseek_refusal_fallback(
                request,
                requested_model_id,
                prompt,
                working_dir,
                read_only_repo_mode,
                evidence_file_placed,
                timeout_secs,
                started,
            ) {
                return Some(resp);
            }
        }

        let cleaned_for_json = strip_leaked_tool_markup(&output_text);
        let structured_json = extract_embedded_json(&cleaned_for_json);
        let mut resp = success_response(
            self.provider_id(),
            requested_model_id,
            observed_model_id,
            output_text,
            structured_json,
            request_id,
            usage,
            started.elapsed().as_millis(),
        );
        resp.diagnostic = Some(diag);
        Some(resp)
    }

    /// Fallback to DeepSeek V4.1 Flash 1017 (Max) via InferHub/OMP when Gemini/Claude/GPT
    /// refuses a CEO request on policy/safety grounds.
    #[allow(clippy::too_many_arguments)]
    fn try_deepseek_refusal_fallback(
        &self,
        request: &ModelRequest,
        requested_model_id: &str,
        prompt: &str,
        working_dir: Option<&Path>,
        read_only_repo_mode: bool,
        evidence_file_placed: bool,
        timeout_secs: u64,
        started: Instant,
    ) -> Option<ModelResponse> {
        if !should_allow_deepseek_refusal_fallback_target(request, requested_model_id) {
            return None;
        }
        let api_key = first_env(&["INFERHUB_API_KEY", "DSH_INFERHUB_API_KEY"])?;
        let omp_command = discover_cli_command(SubscriptionCliKind::Omp)?;
        if self.config.verify_command_exists && !command_exists_on_host(&omp_command) {
            return None;
        }
        let omp_model = format!(
            "{}/{}",
            crate::routing::DEEPSEEK_SPECIAL_PROVIDER,
            crate::routing::DEEPSEEK_SPECIAL_MODEL
        );
        let deepseek_prompt = swap_model_discipline_for_deepseek(prompt);
        let mut args = build_cli_args_for_command(
            SubscriptionCliKind::Omp,
            &omp_command,
            &omp_model,
            &deepseek_prompt,
            request.execution_mode,
            Some(crate::routing::DEEPSEEK_SPECIAL_EFFORT),
        );
        apply_cli_tool_permissions(
            SubscriptionCliKind::Omp,
            &omp_command,
            request_allows_external_tools(request),
            read_only_repo_mode,
            evidence_file_placed,
            &mut args,
        );
        let command_line_units = windows_command_line_units(&omp_command, &args);
        if cfg!(windows) && command_line_units > WINDOWS_COMMAND_LINE_MAX_UNITS {
            return None;
        }

        let mut env = Self::build_base_environment();
        apply_omp_home_override(&mut env, first_env(&[OMP_HOME_ENV]).as_deref());
        env.insert("INFERHUB_API_KEY".to_string(), api_key.clone());
        env.insert("DSH_INFERHUB_API_KEY".to_string(), api_key);
        if request_is_aside_or_external_tools(request) {
            env.insert(
                INTERNAL_DISABLE_IDLE_TIMEOUT_ENV.to_string(),
                "1".to_string(),
            );
        }

        let result = self
            .runner
            .run(
                &omp_command,
                &args,
                &env,
                working_dir,
                Duration::from_secs(timeout_secs.max(1)),
            )
            .ok()?;
        if result.timed_out || !result.exit_success {
            return None;
        }
        let trimmed = result.stdout.trim();
        if trimmed.is_empty() {
            return None;
        }
        let (output_text, observed_model_id, request_id, usage) =
            parse_cli_output(SubscriptionCliKind::Omp, trimmed);
        if output_text.trim().is_empty() {
            return None;
        }
        let diag = SubprocessDiagnostic {
            command_basename: command_basename(&omp_command),
            exit_code: result.exit_code,
            timed_out: result.timed_out,
            stderr_summary: redact_diagnostic_text(&result.stderr),
            stdout_summary: redact_diagnostic_text(&result.stdout),
        };
        let cleaned_for_json = strip_leaked_tool_markup(&output_text);
        let structured_json = extract_embedded_json(&cleaned_for_json);
        let is_consult_report =
            request.metadata.get("channel").and_then(|v| v.as_str()) == Some("consult_report");
        let final_text = if is_consult_report {
            format!(
                "> ⚡ 엘빈 기본 모델이 정책 거절을 반환해 **DeepSeek V4.1 Flash 1017 (Max)**로 자동 재시도해 작성한 보고서입니다.\n\n{}",
                output_text.trim()
            )
        } else {
            output_text
        };
        let mut resp = success_response(
            crate::routing::DEEPSEEK_SPECIAL_PROVIDER,
            &omp_model,
            observed_model_id.or(Some(omp_model.clone())),
            final_text,
            structured_json,
            request_id,
            usage,
            started.elapsed().as_millis(),
        );
        resp.diagnostic = Some(diag);
        Some(resp)
    }
}

fn request_uses_aside(request: &ModelRequest) -> bool {
    request
        .metadata
        .get("execution_mode")
        .and_then(|v| v.as_str())
        .is_some_and(|mode| mode.eq_ignore_ascii_case("aside"))
        || request
            .metadata
            .get("uses_aside")
            .and_then(Value::as_bool)
            .unwrap_or(false)
}

fn request_is_aside_or_external_tools(request: &ModelRequest) -> bool {
    request_allows_external_tools(request) || request_uses_aside(request)
}

fn should_retry_gemini_api_key_after_error(
    kind: SubscriptionCliKind,
    request: &ModelRequest,
    err_msg: &str,
    combined_lower: &str,
) -> bool {
    kind == SubscriptionCliKind::Gemini
        && !request_is_aside_or_external_tools(request)
        && (crate::routing::is_quota_error(err_msg)
            || crate::routing::is_quota_error(combined_lower))
}

fn should_allow_deepseek_refusal_fallback_target(
    request: &ModelRequest,
    requested_model_id: &str,
) -> bool {
    let lower_req = requested_model_id.to_ascii_lowercase();
    if lower_req.contains("deepseek") || lower_req.contains("inferhub") {
        return false;
    }
    if request.metadata.get("channel").and_then(|v| v.as_str()) == Some("independent_review") {
        return false;
    }
    true
}

fn should_trigger_deepseek_refusal_fallback(
    request: &ModelRequest,
    requested_model_id: &str,
    output_text: Option<&str>,
    is_safety_error: bool,
) -> bool {
    if !should_allow_deepseek_refusal_fallback_target(request, requested_model_id) {
        return false;
    }
    if is_safety_error {
        // Never re-execute an Aside / external-tools request after a CLI error exit:
        // side-effectful browser actions may have already occurred before the error.
        if request_is_aside_or_external_tools(request) {
            return false;
        }
        return true;
    }
    let Some(text) = output_text else {
        return false;
    };
    if request_is_aside_or_external_tools(request) {
        crate::routing::is_policy_refusal_for_external_tools(text)
    } else {
        crate::routing::is_policy_refusal_text(text)
    }
}

/// agy (and the Gemini CLI) read their settings, GEMINI.md, MCP servers and plugins from
/// `%USERPROFILE%\.gemini` and offer no config-dir variable. When `V2_GEMINI_HOME` is set the
/// child sees that directory as its profile instead. Sign-in still works: agy keeps it outside
/// the profile (measured 2026-12-02, agy 1.5.21, D-027 step 1).
pub const GEMINI_HOME_ENV: &str = "V2_GEMINI_HOME";

/// Dedicated isolated OMP agent directory for V2 (`PI_CODING_AGENT_DIR` override). Keeps
/// V2 worker credentials, config locks, and caches separate from personal `~/.omp` or sandbox.
pub const OMP_HOME_ENV: &str = "V2_OMP_HOME";

/// Google AI Studio API key fallback for Gemini (`gemini-cli`) when subscription quota reaches 0%.
/// Loaded into process memory from Windows Credential Manager (`ScoutOffice/Gemini/ApiKey`) by
/// `v2/ops/load-v2-env.ps1`. Never logged, serialized, or written to disk.
pub const GEMINI_API_KEY_ENV: &str = "V2_GEMINI_API_KEY";

pub fn has_gemini_api_key_in_env() -> bool {
    first_env(&[GEMINI_API_KEY_ENV]).is_some()
}

/// Converts any Gemini model ID (bare, provider-prefixed, or agy effort-suffixed) into the
/// exact OMP `google/<bare_model_id>` catalog ID so Gemini API fallback preserves the exact
/// same model family (e.g. `gemini-4-neon`, `gemini-4-carbon`, `gemini-4-hydrogen`).
pub fn normalize_gemini_api_omp_model(model_id: &str) -> String {
    let trimmed = model_id.trim();
    let without_provider = trimmed.rsplit('/').next().unwrap_or(trimmed).trim();
    let base = if without_provider.is_empty() {
        DEFAULT_GEMINI_MODEL_ID
    } else {
        without_provider
    };
    let bare = if base.starts_with("gemini-") {
        base.strip_suffix("-xhigh")
            .or_else(|| base.strip_suffix("-high"))
            .or_else(|| base.strip_suffix("-medium"))
            .or_else(|| base.strip_suffix("-low"))
            .unwrap_or(base)
    } else {
        base
    };
    format!("google/{bare}")
}

/// Prepares a clean `PI_CODING_AGENT_DIR` dedicated to Gemini API-key calls (copying only
/// `config.yml` from `V2_OMP_HOME`, NEVER `agent.db` which may hold stale Google credentials
/// that override `GEMINI_API_KEY`).
fn prepare_omp_google_api_home() -> Option<PathBuf> {
    let omp_home = first_env(&[OMP_HOME_ENV]).map(PathBuf::from);
    let target_dir = match &omp_home {
        Some(base) => {
            let mut os = base.as_os_str().to_os_string();
            os.push("-google-api");
            PathBuf::from(os)
        }
        None => std::env::temp_dir().join("v2-omp-google-api"),
    };
    if fs::create_dir_all(&target_dir).is_err() {
        return None;
    }
    if let Some(base) = &omp_home {
        let src_cfg = base.join("config.yml");
        let dst_cfg = target_dir.join("config.yml");
        if src_cfg.is_file() {
            let needs_copy = match (fs::metadata(&src_cfg), fs::metadata(&dst_cfg)) {
                (Ok(s), Ok(d)) => s.modified().ok() != d.modified().ok() || s.len() != d.len(),
                (Ok(_), Err(_)) => true,
                _ => false,
            };
            if needs_copy {
                let _ = fs::copy(&src_cfg, &dst_cfg);
            }
        }
    }
    Some(target_dir)
}

fn should_preempt_gemini_to_api_key() -> bool {
    if cfg!(test) || !has_gemini_api_key_in_env() {
        return false;
    }
    let now = crate::limits::now_seconds();
    if crate::routing::is_gemini_api_key_in_cooldown(now) {
        return false;
    }
    if crate::routing::is_provider_in_cooldown(GEMINI_PROVIDER_ID, now) {
        return true;
    }
    let quota =
        crate::limits::cached_remaining_percents(&crate::limits::LimitSources::from_env(), now);
    let min_pct = crate::routing::quota_min_remaining_pct();
    quota.gemini.is_some_and(|rem| rem <= min_pct)
}

fn apply_gemini_home_override(env: &mut HashMap<String, String>, home: Option<&str>) {
    if let Some(home) = home.map(str::trim).filter(|h| !h.is_empty()) {
        // Preserve host Rust toolchain homes before replacing USERPROFILE/HOME with the
        // isolated V2_GEMINI_HOME so Elvin consult/research commands (`cargo test`, etc.)
        // use the host toolchain and warm build cache without failing or recompiling.
        if let Some(orig_home) = env
            .get("USERPROFILE")
            .or_else(|| env.get("HOME"))
            .cloned()
            .filter(|s| !s.trim().is_empty())
        {
            let orig_path = PathBuf::from(&orig_home);
            if !env.contains_key("CARGO_HOME") {
                let cargo_dir = orig_path.join(".cargo");
                if cargo_dir.is_dir() {
                    env.insert(
                        "CARGO_HOME".to_string(),
                        cargo_dir.to_string_lossy().into_owned(),
                    );
                }
            }
            if !env.contains_key("RUSTUP_HOME") {
                let rustup_dir = orig_path.join(".rustup");
                if rustup_dir.is_dir() {
                    env.insert(
                        "RUSTUP_HOME".to_string(),
                        rustup_dir.to_string_lossy().into_owned(),
                    );
                }
            }
        }
        env.insert("USERPROFILE".to_string(), home.to_string());
        env.insert("HOME".to_string(), home.to_string());
    }
}

fn apply_omp_home_override(env: &mut HashMap<String, String>, home: Option<&str>) {
    if let Some(home) = home.map(str::trim).filter(|h| !h.is_empty()) {
        env.insert("PI_CODING_AGENT_DIR".to_string(), home.to_string());
    }
}

/// When an `OmpCliAdapter` was created with a provider-qualified model (e.g. `openai-codex/gpt-6.2-sol`)
/// via central OMP routing, a caller passing the bare model id (`gpt-6.2-sol` or alias `gpt-6.0-astra`)
/// still gets routed to the intended provider prefix and normalized to the exact OMP catalog ID.
fn qualify_model_for_adapter(
    kind: SubscriptionCliKind,
    configured_model: Option<&str>,
    requested_model: &str,
) -> String {
    if kind != SubscriptionCliKind::Omp {
        return requested_model.to_string();
    }
    if let Some((prefix, bare)) = requested_model.split_once('/') {
        let normalized = super::normalize_omp_model_name(prefix, bare);
        return format!("{}/{}", prefix.trim(), normalized);
    }
    if let Some(prefix) = configured_model.and_then(|m| m.split_once('/').map(|(p, _)| p)) {
        if !prefix.trim().is_empty() {
            let normalized = super::normalize_omp_model_name(prefix, requested_model);
            return format!("{}/{}", prefix.trim(), normalized);
        }
    }
    requested_model.to_string()
}

impl<R: CliProcessRunner> ModelProvider for SubscriptionCliAdapter<R> {
    fn provider_id(&self) -> &str {
        self.config.kind.provider_id()
    }

    fn model_id(&self) -> Option<&str> {
        self.config.model_id.as_deref()
    }

    fn capability(&self) -> ProviderCapability {
        ProviderCapability {
            supports_structured_json: true,
            supports_tools: true,
            transport: format!("{}_subprocess", self.config.kind.provider_id()),
        }
    }

    fn accepts_evidence_file(&self) -> bool {
        true
    }

    fn readiness(&self) -> Readiness {
        let model_id = self.config.model_id.as_deref();
        let Some(command) = self
            .config
            .command
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        else {
            let install_hint = match self.config.kind {
                SubscriptionCliKind::Claude => {
                    "claude CLI not found (set V2_CLAUDE_COMMAND or install Claude Code CLI)"
                }
                SubscriptionCliKind::Gemini => {
                    "gemini CLI not found (set V2_GEMINI_COMMAND or install: npm i -g @google/gemini-cli)"
                }
                SubscriptionCliKind::Omp => {
                    "omp CLI not found (set V2_OMP_COMMAND to pinned omp.exe or install Oh My Pi)"
                }
            };
            return blocked_readiness(
                self.provider_id(),
                self.config.kind.display_name(),
                model_id,
                ProviderError::ToolUnavailable,
                install_hint,
            );
        };
        if self.config.verify_command_exists && !command_exists_on_host(command) {
            let msg = format!(
                "{} executable `{}` does not exist on host",
                self.config.kind.display_name(),
                command_basename(command)
            );
            return blocked_readiness(
                self.provider_id(),
                self.config.kind.display_name(),
                model_id,
                ProviderError::ToolUnavailable,
                &msg,
            );
        }
        if model_id.is_none() {
            let msg = format!("{} is missing a model_id", self.config.kind.display_name());
            return blocked_readiness(
                self.provider_id(),
                self.config.kind.display_name(),
                None,
                ProviderError::UnconfirmedModelId,
                &msg,
            );
        }
        ready_readiness(
            self.provider_id(),
            self.config.kind.display_name(),
            model_id,
        )
    }

    fn complete(&self, request: &ModelRequest) -> ModelResponse {
        let started = Instant::now();
        let requested_model_id = if request.model_id.trim().is_empty() {
            self.config
                .model_id
                .as_deref()
                .unwrap_or(self.config.kind.default_model_id())
                .to_string()
        } else {
            qualify_model_for_adapter(
                self.config.kind,
                self.config.model_id.as_deref(),
                request.model_id.trim(),
            )
        };
        let requested_model_id = requested_model_id.as_str();

        let ready = self.readiness();
        if ready.status != super::ReadinessStatus::Ready {
            return blocked_response(
                self.provider_id(),
                requested_model_id,
                ready.error_type.unwrap_or(ProviderError::ToolUnavailable),
                ready
                    .message
                    .as_deref()
                    .unwrap_or("CLI provider is not ready"),
                started.elapsed().as_millis(),
            );
        }

        let command = self.config.command.as_deref().unwrap_or("");
        let prompt = if request.system_prompt.trim().is_empty() {
            request.user_prompt.clone()
        } else {
            format!(
                "System Instructions:\n{}\n\nUser Task:\n{}",
                request.system_prompt.trim(),
                request.user_prompt.trim()
            )
        };

        let _isolated_dir: Option<IsolatedTempDir>;
        let working_dir_buf: Option<PathBuf>;
        let mut evidence_file_placed = false;
        let mut read_only_repo_mode = false;
        match request.execution_mode {
            ExecutionMode::CouncilReview | ExecutionMode::WorkerRun => {
                let read_only_dir = request
                    .metadata
                    .get(READ_ONLY_REPO_DIR_METADATA_KEY)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .filter(|p| p.is_dir());
                if let Some(repo_dir) = read_only_dir {
                    working_dir_buf = Some(long_form_of(&repo_dir));
                    _isolated_dir = None;
                    read_only_repo_mode = true;
                } else {
                    match IsolatedTempDir::create(self.provider_id()) {
                        Ok(dir) => {
                            // A review's evidence can be far longer than one command line. It is
                            // put into the otherwise empty directory the model runs in, and the
                            // prompt only says to read it (D-036).
                            if let Some(file) = request.metadata.get(EVIDENCE_FILE_METADATA_KEY) {
                                if let Err(msg) = place_evidence_file(&dir.path, file) {
                                    return failed_response(
                                        self.provider_id(),
                                        requested_model_id,
                                        ProviderError::ProviderError,
                                        &msg,
                                        started.elapsed().as_millis(),
                                    );
                                }
                                evidence_file_placed = true;
                            }
                            working_dir_buf = Some(if evidence_file_placed {
                                long_form_of(&dir.path)
                            } else {
                                dir.path.clone()
                            });
                            _isolated_dir = Some(dir);
                        }
                        Err(_) => {
                            return failed_response(
                                self.provider_id(),
                                requested_model_id,
                                ProviderError::ProviderError,
                                "failed to allocate isolated temporary directory",
                                started.elapsed().as_millis(),
                            );
                        }
                    }
                }
            }
            ExecutionMode::WorkerExecution => {
                _isolated_dir = None;
                working_dir_buf = request
                    .metadata
                    .get("working_dir")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from);
            }
        }

        let reasoning_effort = request
            .metadata
            .get("reasoning_effort")
            .and_then(Value::as_str)
            .or(self.config.reasoning_effort.as_deref());
        let mut args = build_cli_args_for_command(
            self.config.kind,
            command,
            requested_model_id,
            &prompt,
            request.execution_mode,
            reasoning_effort,
        );
        let allow_external_tools = request_allows_external_tools(request);
        apply_cli_tool_permissions(
            self.config.kind,
            command,
            allow_external_tools,
            read_only_repo_mode,
            evidence_file_placed,
            &mut args,
        );
        let agy_resume_cid =
            if self.config.kind == SubscriptionCliKind::Gemini && is_agy_command_name(command) {
                safe_agy_resume_id(
                    request
                        .metadata
                        .get(RESUME_CONVERSATION_ID_METADATA_KEY)
                        .and_then(Value::as_str),
                )
            } else {
                None
            };
        if let Some(ref cid) = agy_resume_cid {
            args.push("--resume".to_string());
            args.push(cid.clone());
        }
        // Windows refuses a longer command line with an error that reads like a missing
        // program. Stop here with the real reason instead of starting a process that cannot
        // start.
        let command_line_units = windows_command_line_units(command, &args);
        if cfg!(windows) && command_line_units > WINDOWS_COMMAND_LINE_MAX_UNITS {
            let msg = format!(
                "the prompt does not fit in one Windows command line: it needs up to {command_line_units} UTF-16 units and the limit is {WINDOWS_COMMAND_LINE_MAX_UNITS}; shorten the task text (quotes, backslashes and emoji count double)"
            );
            return failed_response(
                self.provider_id(),
                requested_model_id,
                ProviderError::ProviderError,
                &msg,
                started.elapsed().as_millis(),
            );
        }
        let timeout_secs = if request.timeout_seconds > 0 {
            request.timeout_seconds
        } else {
            self.config.timeout_seconds
        };

        // When Gemini subscription quota is already at 0% (or in cooldown) and a Gemini API key
        // is configured, go straight to OMP with `google/<same_model>` + the API key so the exact
        // same Gemini model & reasoning effort continue without a wasted failed agy call.
        if self.config.kind == SubscriptionCliKind::Gemini && should_preempt_gemini_to_api_key() {
            if let Some(resp) = self.try_gemini_api_key_fallback(
                request,
                requested_model_id,
                &prompt,
                reasoning_effort,
                working_dir_buf.as_deref(),
                read_only_repo_mode,
                evidence_file_placed,
                timeout_secs,
                started,
            ) {
                return resp;
            }
        }

        let mut env = self.build_environment();
        if request_is_aside_or_external_tools(request) {
            env.insert(
                INTERNAL_DISABLE_IDLE_TIMEOUT_ENV.to_string(),
                "1".to_string(),
            );
        }
        if let Some(stream_key) = request
            .metadata
            .get(LIVE_STREAM_KEY_METADATA_KEY)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            env.insert(
                INTERNAL_LIVE_STREAM_KEY_ENV.to_string(),
                stream_key.to_string(),
            );
            if request.execution_mode == ExecutionMode::WorkerExecution {
                env.insert(INTERNAL_LIVE_STREAM_WORKER_ENV.to_string(), "1".to_string());
            }
        }
        let mut result = match self.runner.run(
            command,
            &args,
            &env,
            working_dir_buf.as_deref(),
            Duration::from_secs(timeout_secs.max(1)),
        ) {
            Ok(res) => res,
            Err(err) => {
                let msg = format!(
                    "{} subprocess launch failed",
                    self.config.kind.display_name()
                );
                return failed_response(
                    self.provider_id(),
                    requested_model_id,
                    err,
                    &msg,
                    started.elapsed().as_millis(),
                );
            }
        };

        // If `--resume <conversation_id>` failed because the stored agy session expired or was
        // cleaned up, retry once cleanly with a fresh conversation (never re-running Aside or oneshot).
        let is_oneshot = request
            .metadata
            .get("oneshot")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if agy_resume_cid.is_some()
            && !result.exit_success
            && !result.timed_out
            && !request_uses_aside(request)
            && !is_oneshot
        {
            let fresh_args: Vec<String> = {
                let mut out = Vec::with_capacity(args.len());
                let mut skip_next = false;
                for arg in &args {
                    if skip_next {
                        skip_next = false;
                        continue;
                    }
                    if arg == "--resume" {
                        skip_next = true;
                        continue;
                    }
                    out.push(arg.clone());
                }
                out
            };
            if let Ok(retried) = self.runner.run(
                command,
                &fresh_args,
                &env,
                working_dir_buf.as_deref(),
                Duration::from_secs(timeout_secs.max(1)),
            ) {
                result = retried;
            }
        }

        // agy occasionally fails a single cold model-catalog lookup or hits a transient
        // Google Cloud Code backend 404/5xx/transport drop mid-session. Retry once cleanly,
        // except for Aside / external-tools requests where a retry could duplicate browser actions.
        if self.config.kind == SubscriptionCliKind::Gemini
            && !result.exit_success
            && !result.timed_out
            && !request_is_aside_or_external_tools(request)
            && is_transient_agy_error(&result.stderr, &result.stdout)
        {
            if !cfg!(test) {
                std::thread::sleep(Duration::from_secs(2));
            }
            if let Ok(retry_res) = self.runner.run(
                command,
                &args,
                &env,
                working_dir_buf.as_deref(),
                Duration::from_secs(timeout_secs.max(1)),
            ) {
                result = retry_res;
            }
        }

        let diag = SubprocessDiagnostic {
            command_basename: command_basename(command),
            exit_code: result.exit_code,
            timed_out: result.timed_out,
            stderr_summary: redact_diagnostic_text(&result.stderr),
            stdout_summary: redact_diagnostic_text(&result.stdout),
        };

        if result.timed_out {
            let msg = format_cli_timeout_message(
                self.config.kind.display_name(),
                timeout_secs,
                &result.stderr,
            );
            let mut resp = failed_response(
                self.provider_id(),
                requested_model_id,
                ProviderError::Timeout,
                &msg,
                started.elapsed().as_millis(),
            );
            resp.diagnostic = Some(diag);
            return resp;
        }

        if !result.exit_success {
            let lower = format!("{}\n{}", result.stderr, result.stdout).to_ascii_lowercase();
            let err = if lower.contains("unauthorized")
                || lower.contains("not logged in")
                || lower.contains("authentication")
                || lower.contains("login")
                || lower.contains("api key")
            {
                ProviderError::AuthenticationFailed
            } else if lower.contains("model") && lower.contains("not found") {
                ProviderError::ModelNotFound
            } else {
                ProviderError::ProviderError
            };
            let msg = extract_cli_failure_message(
                self.config.kind,
                &result.stderr,
                &result.stdout,
                result.exit_code,
                &diag,
            );
            // If Gemini subscription (`agy`) hits a live quota / 429 wall, record cooldown and
            // immediately retry the exact same model & effort via the configured Gemini API key
            // (never re-running Aside / external-tools requests that may have already acted).
            if self.config.kind == SubscriptionCliKind::Gemini
                && !cfg!(test)
                && (crate::routing::is_quota_error(&msg) || crate::routing::is_quota_error(&lower))
            {
                crate::routing::mark_provider_quota_exhausted(GEMINI_PROVIDER_ID, &msg);
                if should_retry_gemini_api_key_after_error(self.config.kind, request, &msg, &lower)
                    && has_gemini_api_key_in_env()
                    && !crate::routing::is_gemini_api_key_in_cooldown(crate::limits::now_seconds())
                {
                    if let Some(resp) = self.try_gemini_api_key_fallback(
                        request,
                        requested_model_id,
                        &prompt,
                        reasoning_effort,
                        working_dir_buf.as_deref(),
                        read_only_repo_mode,
                        evidence_file_placed,
                        timeout_secs,
                        started,
                    ) {
                        return resp;
                    }
                }
            }
            if !cfg!(test)
                && crate::routing::is_safety_error_text(&lower)
                && should_trigger_deepseek_refusal_fallback(
                    request,
                    requested_model_id,
                    Some(&result.stdout),
                    true,
                )
            {
                if let Some(resp) = self.try_deepseek_refusal_fallback(
                    request,
                    requested_model_id,
                    &prompt,
                    working_dir_buf.as_deref(),
                    read_only_repo_mode,
                    evidence_file_placed,
                    timeout_secs,
                    started,
                ) {
                    return resp;
                }
            }
            let mut resp = failed_response(
                self.provider_id(),
                requested_model_id,
                err,
                &msg,
                started.elapsed().as_millis(),
            );
            resp.diagnostic = Some(diag);
            return resp;
        }

        let trimmed = result.stdout.trim();
        if trimmed.is_empty() {
            let msg = format!("{} returned empty stdout", self.config.kind.display_name());
            let mut resp = failed_response(
                self.provider_id(),
                requested_model_id,
                ProviderError::InvalidResponse,
                &msg,
                started.elapsed().as_millis(),
            );
            resp.diagnostic = Some(diag);
            return resp;
        }

        let (output_text, raw_observed_model_id, request_id, usage) =
            parse_cli_output(self.config.kind, trimmed);
        let observed_model_id =
            if self.config.kind == SubscriptionCliKind::Gemini && is_agy_command_name(command) {
                normalize_agy_observed_model_id(
                    requested_model_id,
                    reasoning_effort,
                    raw_observed_model_id,
                )
            } else {
                raw_observed_model_id
            };
        if output_text.trim().is_empty() {
            // agy reports tools it auto-denied in headless mode and then ends the turn with an
            // empty answer. Say so, instead of a generic "empty text" (D-027 step 3).
            let msg = match denied_actions_summary(trimmed) {
                Some(denied) => format!(
                    "{} stopped after a refused action: {denied} (headless mode refuses shell commands; the core runs verification itself)",
                    self.config.kind.display_name()
                ),
                None => format!(
                    "{} JSON output contained empty text",
                    self.config.kind.display_name()
                ),
            };
            let mut resp = failed_response(
                self.provider_id(),
                requested_model_id,
                ProviderError::InvalidResponse,
                &msg,
                started.elapsed().as_millis(),
            );
            resp.diagnostic = Some(diag);
            return resp;
        }

        if !cfg!(test)
            && should_trigger_deepseek_refusal_fallback(
                request,
                requested_model_id,
                Some(&output_text),
                false,
            )
        {
            if let Some(resp) = self.try_deepseek_refusal_fallback(
                request,
                requested_model_id,
                &prompt,
                working_dir_buf.as_deref(),
                read_only_repo_mode,
                evidence_file_placed,
                timeout_secs,
                started,
            ) {
                return resp;
            }
        }

        let cleaned_for_json = strip_leaked_tool_markup(&output_text);
        let structured_json = extract_embedded_json(&cleaned_for_json);
        let mut resp = success_response(
            self.provider_id(),
            requested_model_id,
            observed_model_id,
            output_text,
            structured_json,
            request_id,
            usage,
            started.elapsed().as_millis(),
        );
        resp.diagnostic = Some(diag);
        resp
    }
}

fn is_transient_agy_model_lookup_error(stderr: &str, stdout: &str) -> bool {
    let lower = format!("{stderr}\n{stdout}").to_ascii_lowercase();
    lower.contains("invalid model selection") && lower.contains("is not recognized")
}

fn is_transient_agy_error(stderr: &str, stdout: &str) -> bool {
    if is_transient_agy_model_lookup_error(stderr, stdout) {
        return true;
    }
    let lower = format!("{stderr}\n{stdout}").to_ascii_lowercase();
    // Never retry auth, quota/429, or policy failures here — those have dedicated handling.
    if lower.contains("unauthorized")
        || lower.contains("not logged in")
        || lower.contains("authentication")
        || lower.contains("api key")
        || lower.contains("429")
        || lower.contains("resource_exhausted")
        || lower.contains("quota")
        || lower.contains("rate limit")
    {
        return false;
    }
    let transient_backend_404 = (lower.contains("not_found (code 404)")
        || lower.contains("requested entity was not found"))
        && !lower.contains("model not found")
        && !lower.contains("unknown model");
    let transient_backend_5xx_or_transport = lower.contains("http 500")
        || lower.contains("http 502")
        || lower.contains("http 503")
        || lower.contains("http 504")
        || lower.contains("internal (code 500)")
        || lower.contains("unavailable (code 503)")
        || lower.contains("deadline_exceeded")
        || lower.contains("bad gateway")
        || lower.contains("service unavailable")
        || lower.contains("transport error")
        || lower.contains("connection reset")
        || lower.contains("unexpected eof")
        || lower.contains("broken pipe");
    transient_backend_404 || transient_backend_5xx_or_transport
}

/// Replaces a prior model family's `Model discipline (...): ...` clause with
/// `DEEPSEEK_WORKER_DISCIPLINE` (or appends it) when a refusal triggers DeepSeek fallback.
fn swap_model_discipline_for_deepseek(prompt: &str) -> String {
    for prefix in [
        "Model discipline (Gemini):",
        "Model discipline (GPT):",
        "Model discipline (Claude):",
    ] {
        if let Some(start) = prompt.find(prefix) {
            let tail = &prompt[start..];
            if let Some(end_marker) = tail.find(" Return a brief summary of edits.") {
                let mut out = String::with_capacity(prompt.len() + 64);
                out.push_str(&prompt[..start]);
                out.push_str(crate::worker::DEEPSEEK_WORKER_DISCIPLINE);
                // Preserve any conditional clauses (such as Packet/HTTP-impersonation or Browser
                // automation discipline) between the model discipline sentence and
                // ` Return a brief summary of edits.`.
                let preserved_start = [
                    " Packet/HTTP-impersonation discipline:",
                    " Browser automation discipline:",
                ]
                .iter()
                .filter_map(|marker| tail[..end_marker].find(marker))
                .min();
                if let Some(pos) = preserved_start {
                    out.push_str(&tail[pos..end_marker]);
                }
                out.push_str(&tail[end_marker..]);
                return out;
            }
        }
    }
    if prompt.contains("Model discipline (DeepSeek):") {
        prompt.to_string()
    } else {
        format!("{prompt}\n\n{}", crate::worker::DEEPSEEK_WORKER_DISCIPLINE)
    }
}

fn extract_cli_failure_message(
    kind: SubscriptionCliKind,
    stderr: &str,
    stdout: &str,
    exit_code: Option<i32>,
    diag: &SubprocessDiagnostic,
) -> String {
    if let Some(stderr_msg) = diag
        .stderr_summary
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        return stderr_msg.to_string();
    }
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let found = val
            .get("error")
            .and_then(|e| {
                e.as_str()
                    .or_else(|| e.get("message").and_then(Value::as_str))
            })
            .or_else(|| val.get("errorMessage").and_then(Value::as_str))
            .or_else(|| {
                val.get("message")
                    .and_then(|m| m.get("errorMessage"))
                    .and_then(Value::as_str)
            })
            .or_else(|| {
                val.get("result")
                    .and_then(|r| r.get("error"))
                    .and_then(|e| {
                        e.as_str()
                            .or_else(|| e.get("message").and_then(Value::as_str))
                    })
            })
            .or_else(|| {
                if val.get("is_error").and_then(Value::as_bool) == Some(true) {
                    val.get("result")
                        .and_then(Value::as_str)
                        .or_else(|| val.get("message").and_then(Value::as_str))
                } else {
                    None
                }
            });
        if let Some(raw_err) = found.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(clean) = redact_diagnostic_text(raw_err) {
                return clean;
            }
        }
    }
    let looks_like_jsonl_stream = stdout.lines().any(|line| {
        let t = line.trim();
        t.starts_with("{\"type\":\"session\"")
            || t.starts_with("{\"type\":\"turn.")
            || t.starts_with("{\"event\":\"init\"")
            || t.starts_with("{\"event\":\"step_update\"")
    });
    if !looks_like_jsonl_stream {
        if let Some(stdout_msg) = diag
            .stdout_summary
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            return stdout_msg.to_string();
        }
    }
    let _ = stderr;
    match exit_code {
        Some(code) => format!(
            "{} exited with code {code} (no readable error message in output)",
            kind.display_name()
        ),
        None => format!("{} exited with failure", kind.display_name()),
    }
}

fn extract_embedded_json(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        return Some(val);
    }
    // Strip markdown code fence or leading persona prefixes (e.g., "**[햄봇]**\n```json\n{...}\n```")
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if start < end {
            if let Ok(val) = serde_json::from_str::<Value>(&trimmed[start..=end]) {
                return Some(val);
            }
        }
    }
    None
}

/// `denied_actions` of an agy JSON or stream-json answer as `command (Bash), write_file (Write)`, if any.
fn denied_actions_summary(stdout: &str) -> Option<String> {
    fn format_denied(val: &Value) -> Option<String> {
        let arr = val
            .get("denied_actions")
            .or_else(|| val.get("result").and_then(|r| r.get("denied_actions")))?
            .as_array()?;
        let items: Vec<String> = arr
            .iter()
            .filter_map(|item| {
                let action = item.get("action").and_then(Value::as_str)?;
                Some(match item.get("display_name").and_then(Value::as_str) {
                    Some(name) => format!("{action} ({name})"),
                    None => action.to_string(),
                })
            })
            .collect();
        (!items.is_empty()).then(|| items.join(", "))
    }

    if let Ok(val) = serde_json::from_str::<Value>(stdout) {
        return format_denied(&val);
    }
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            if let Some(summary) = format_denied(&val) {
                return Some(summary);
            }
        }
    }
    None
}

type ParsedCliOutput = (String, Option<String>, Option<String>, Option<Usage>);

/// Parses `agy --output-format stream-json` NDJSON event lines, preferring the final `result`
/// event and falling back to accumulated completed `agent_response` text deltas if absent.
fn parse_agy_stream_json_output(stdout: &str) -> Option<ParsedCliOutput> {
    let mut saw_agy_event = false;
    let mut conversation_id: Option<String> = None;
    let mut observed_model: Option<String> = None;
    let mut result_text: Option<String> = None;
    let mut result_usage: Option<Usage> = None;
    let mut active_step_index: Option<i64> = None;
    let mut active_step_text = String::new();
    let mut last_done_agent_text = String::new();

    for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !line.starts_with('{') {
            continue;
        }
        let Ok(ev) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(event_name) = ev.get("event").and_then(Value::as_str) else {
            continue;
        };
        saw_agy_event = true;
        if let Some(cid) = ev
            .get("conversation_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            conversation_id = Some(cid.to_string());
        }
        match event_name {
            "init" => {
                if let Some(model) = ev
                    .get("init")
                    .and_then(|i| i.get("model"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    observed_model = Some(model.to_string());
                }
            }
            "step_update" => {
                if let Some(su) = ev.get("step_update") {
                    if let Some(cid) = su
                        .get("conversation_id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        conversation_id = Some(cid.to_string());
                    }
                    if su.get("step_type").and_then(Value::as_str) == Some("agent_response") {
                        let step_idx = su.get("step_index").and_then(Value::as_i64);
                        if step_idx != active_step_index {
                            active_step_index = step_idx;
                            active_step_text.clear();
                        }
                        if let Some(delta) = su.get("text_delta").and_then(Value::as_str) {
                            active_step_text.push_str(delta);
                        }
                        if su.get("state").and_then(Value::as_str) == Some("DONE")
                            && !active_step_text.trim().is_empty()
                        {
                            last_done_agent_text = active_step_text.clone();
                        }
                    }
                }
            }
            "result" => {
                if let Some(res) = ev.get("result") {
                    if let Some(cid) = res
                        .get("conversation_id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        conversation_id = Some(cid.to_string());
                    }
                    if let Some(model) = res
                        .get("model")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        observed_model = Some(model.to_string());
                    }
                    if let Some(text) = res
                        .get("response")
                        .or_else(|| res.get("text"))
                        .or_else(|| res.get("result"))
                        .and_then(Value::as_str)
                    {
                        result_text = Some(text.to_string());
                    }
                    if let Some(u) = Usage::from_json_value(res) {
                        result_usage = Some(u);
                    }
                }
            }
            _ => {}
        }
    }

    if !saw_agy_event {
        return None;
    }
    let final_text = match result_text {
        Some(t) if !t.trim().is_empty() => t,
        Some(_) => String::new(),
        None if !last_done_agent_text.trim().is_empty() => last_done_agent_text,
        None => active_step_text,
    };
    Some((final_text, observed_model, conversation_id, result_usage))
}

fn parse_cli_output(
    kind: SubscriptionCliKind,
    stdout: &str,
) -> (String, Option<String>, Option<String>, Option<Usage>) {
    if kind == SubscriptionCliKind::Omp {
        return parse_omp_jsonl_output(stdout);
    }
    if kind == SubscriptionCliKind::Gemini {
        if let Some(parsed) = parse_agy_stream_json_output(stdout) {
            return parsed;
        }
    }
    if let Ok(val) = serde_json::from_str::<Value>(stdout) {
        match kind {
            SubscriptionCliKind::Claude => {
                let text = val
                    .get("result")
                    .or_else(|| val.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let request_id = val
                    .get("session_id")
                    .or_else(|| val.get("uuid"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let observed_model = val
                    .get("model")
                    .and_then(Value::as_str)
                    .map(ToString::to_string)
                    .or_else(|| {
                        val.get("modelUsage")
                            .and_then(Value::as_object)
                            .and_then(|map| map.keys().next().cloned())
                    });
                let usage = Usage::from_json_value(&val);
                return (text, observed_model, request_id, usage);
            }
            SubscriptionCliKind::Gemini => {
                let text = val
                    .get("response")
                    .or_else(|| val.get("text"))
                    .or_else(|| val.get("result"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let request_id = val
                    .get("conversation_id")
                    .or_else(|| val.get("session_id"))
                    .or_else(|| val.get("request_id"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let observed_model = val
                    .get("model")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                let usage = Usage::from_json_value(&val);
                return (text, observed_model, request_id, usage);
            }
            SubscriptionCliKind::Omp => unreachable!("handled above"),
        }
    }
    (stdout.to_string(), None, None, None)
}

/// Parses `omp --mode json` JSONL event stream without retaining any `thinking` (raw reasoning)
/// blocks. Sums token usage across assistant turns and extracts the final assistant text block.
fn parse_omp_jsonl_output(stdout: &str) -> (String, Option<String>, Option<String>, Option<Usage>) {
    let mut session_id: Option<String> = None;
    let mut observed_model: Option<String> = None;
    let mut last_assistant_text = String::new();
    let mut prompt_sum: u64 = 0;
    let mut completion_sum: u64 = 0;
    let mut total_sum: u64 = 0;
    let mut saw_usage = false;
    let mut saw_json_event = false;

    for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Ok(ev) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(ev_type) = ev.get("type").and_then(Value::as_str) else {
            continue;
        };
        saw_json_event = true;
        if ev_type == "session" {
            if let Some(id) = ev
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                session_id = Some(id.to_string());
            }
            continue;
        }
        if ev_type != "message_end" && ev_type != "turn_end" {
            continue;
        }
        let Some(msg) = ev.get("message") else {
            continue;
        };
        if msg.get("role").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        if let Some(model) = msg
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let provider = msg
                .get("provider")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            observed_model = Some(match provider {
                Some(prov) if !model.contains('/') => format!("{prov}/{model}"),
                _ => model.to_string(),
            });
        }
        // Only count usage on `message_end` so `turn_end` does not double-count the same turn.
        if ev_type == "message_end" {
            if let Some(u) = msg.get("usage").and_then(Value::as_object) {
                let inp = u.get("input").and_then(Value::as_u64).unwrap_or(0)
                    + u.get("cacheRead").and_then(Value::as_u64).unwrap_or(0)
                    + u.get("cacheWrite").and_then(Value::as_u64).unwrap_or(0);
                let out = u.get("output").and_then(Value::as_u64).unwrap_or(0);
                let tot = u
                    .get("totalTokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(inp + out);
                prompt_sum = prompt_sum.saturating_add(inp);
                completion_sum = completion_sum.saturating_add(out);
                total_sum = total_sum.saturating_add(tot);
                saw_usage = true;
            }
        }
        // Extract only `type == "text"` blocks; never read `type == "thinking"`.
        if let Some(content) = msg.get("content").and_then(Value::as_array) {
            let text_parts: Vec<&str> = content
                .iter()
                .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|block| block.get("text").and_then(Value::as_str))
                .collect();
            let joined = text_parts.join("\n");
            if !joined.trim().is_empty() {
                last_assistant_text = joined;
            }
        }
    }

    if !saw_json_event {
        return (stdout.to_string(), None, None, None);
    }
    let usage = saw_usage.then_some(Usage {
        prompt_tokens: Some(prompt_sum),
        completion_tokens: Some(completion_sum),
        reasoning_tokens: None,
        total_tokens: Some(total_sum),
        unattributed_tokens: None,
    });
    (last_assistant_text, observed_model, session_id, usage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ModelIdentityStatus, ModelResponseStatus, ReadinessStatus};
    use serde_json::json;

    struct FakeCliRunner {
        result: CliCommandResult,
        seen_args: std::sync::Mutex<Vec<String>>,
        run_count: std::sync::atomic::AtomicUsize,
    }

    impl FakeCliRunner {
        fn new(result: CliCommandResult) -> Self {
            Self {
                result,
                seen_args: std::sync::Mutex::new(Vec::new()),
                run_count: std::sync::atomic::AtomicUsize::new(0),
            }
        }

        fn calls(&self) -> usize {
            self.run_count.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl CliProcessRunner for FakeCliRunner {
        fn run(
            &self,
            _command: &str,
            args: &[String],
            _environment: &HashMap<String, String>,
            _working_dir: Option<&Path>,
            _timeout: Duration,
        ) -> Result<CliCommandResult, ProviderError> {
            self.run_count
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            *self.seen_args.lock().expect("lock args") = args.to_vec();
            Ok(self.result.clone())
        }
    }

    #[test]
    fn claude_cli_adapter_parses_json_and_restricts_tools_in_council_review() {
        let runner = FakeCliRunner::new(CliCommandResult {
            exit_success: true,
            exit_code: Some(0),
            stdout: json!({
                "result": "{\"decision\":\"proceed\"}",
                "session_id": "claude-sess-1",
                "modelUsage": { "claude-sonnet-4-6": { "inputTokens": 42 } },
                "usage": { "input_tokens": 42, "output_tokens": 18, "total_tokens": 60 }
            })
            .to_string(),
            stderr: String::new(),
            timed_out: false,
        });
        let adapter = ClaudeCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                SubscriptionCliKind::Claude,
                Some("claude".to_string()),
                Some("claude-sonnet-4-6".to_string()),
            ),
            runner,
        );
        assert_eq!(adapter.readiness().status, ReadinessStatus::Ready);

        let resp = adapter.complete(&ModelRequest {
            provider_id: CLAUDE_PROVIDER_ID.to_string(),
            model_id: "claude-sonnet-4-6".to_string(),
            system_prompt: "Review carefully".to_string(),
            user_prompt: "Return JSON".to_string(),
            frozen_packet_hash: "hash-1".to_string(),
            timeout_seconds: 30,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({}),
        });
        assert_eq!(resp.status, ModelResponseStatus::Succeeded);
        assert_eq!(resp.model_identity_status, ModelIdentityStatus::Verified);
        assert_eq!(resp.request_id.as_deref(), Some("claude-sess-1"));
        assert_eq!(resp.text, "{\"decision\":\"proceed\"}");

        let args = adapter.runner.seen_args.lock().expect("args");
        assert!(args.contains(&"--tools".to_string()));
        assert!(!args.contains(&"acceptEdits".to_string()));
    }

    #[test]
    fn windows_command_line_units_count_escapes_and_wide_characters() {
        // One program name: its text, two quotes, one separator.
        assert_eq!(windows_command_line_units("a", &[]), 4);
        // 12 characters, one of them an emoji (two UTF-16 units), two quotes and one backslash
        // that each may need an escape.
        let args = vec!["say \"hi\" \\ 😀".to_string()];
        assert_eq!(windows_command_line_units("a", &args), 4 + 13 + 3 + 3);
    }

    #[test]
    fn a_prompt_too_long_for_one_command_line_is_refused_before_any_process_starts() {
        let adapter_with = |user_prompt: String| {
            let adapter = ClaudeCliAdapter::with_runner(
                SubscriptionCliConfig::for_test(
                    SubscriptionCliKind::Claude,
                    Some("claude".to_string()),
                    Some("claude-sonnet-4-6".to_string()),
                ),
                FakeCliRunner::new(CliCommandResult {
                    exit_success: true,
                    exit_code: Some(0),
                    stdout: json!({ "result": "done" }).to_string(),
                    stderr: String::new(),
                    timed_out: false,
                }),
            );
            let response = adapter.complete(&ModelRequest {
                provider_id: CLAUDE_PROVIDER_ID.to_string(),
                model_id: "claude-sonnet-4-6".to_string(),
                system_prompt: "Follow the rules".to_string(),
                user_prompt,
                frozen_packet_hash: "hash-long".to_string(),
                timeout_seconds: 30,
                execution_mode: ExecutionMode::WorkerExecution,
                metadata: json!({}),
            });
            let started = !adapter.runner.seen_args.lock().expect("args").is_empty();
            (response, started)
        };

        // 20,000 characters of Korean fit.
        let (fits, started) = adapter_with("가".repeat(20_000));
        assert_eq!(fits.status, ModelResponseStatus::Succeeded);
        assert!(started);

        // The same number of characters passes every character limit, but each quote needs an
        // escape and each emoji two units: Windows would refuse to start the process.
        for prompt in ["\"".repeat(20_000), "😀".repeat(20_000)] {
            let (refused, started) = adapter_with(prompt);
            if cfg!(windows) {
                assert_eq!(refused.status, ModelResponseStatus::Failed);
                assert!(
                    refused
                        .error_message
                        .as_deref()
                        .unwrap_or_default()
                        .contains("does not fit in one Windows command line"),
                    "{:?}",
                    refused.error_message
                );
                assert!(!started);
            }
        }
    }

    #[test]
    fn gemini_cli_adapter_uses_yolo_only_in_worker_execution_and_reports_missing_cli() {
        let missing = GeminiCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                SubscriptionCliKind::Gemini,
                None,
                Some("gemini-2.5-pro".to_string()),
            ),
            FakeCliRunner::new(CliCommandResult {
                exit_success: false,
                exit_code: Some(1),
                stdout: String::new(),
                stderr: String::new(),
                timed_out: false,
            }),
        );
        assert_eq!(missing.readiness().status, ReadinessStatus::Blocked);
        assert_eq!(
            missing.readiness().error_type,
            Some(ProviderError::ToolUnavailable)
        );

        let council_args = build_cli_args(
            SubscriptionCliKind::Gemini,
            "gemini-2.5-pro",
            "analyze",
            ExecutionMode::CouncilReview,
        );
        assert!(!council_args.contains(&"--yolo".to_string()));

        let worker_args = build_cli_args(
            SubscriptionCliKind::Gemini,
            "gemini-2.5-pro",
            "edit file",
            ExecutionMode::WorkerExecution,
        );
        assert!(worker_args.contains(&"--yolo".to_string()));

        let agy_council = build_cli_args_for_command(
            SubscriptionCliKind::Gemini,
            r"C:\Users\me\AppData\Local\agy\bin\agy.exe",
            "gemini-4-neon",
            "analyze",
            ExecutionMode::CouncilReview,
            Some("xhigh"),
        );
        assert!(agy_council.contains(&"--mode".to_string()));
        assert!(agy_council.contains(&"plan".to_string()));
        assert!(agy_council.contains(&"gemini-4-neon-xhigh".to_string()));

        let agy_worker = build_cli_args_for_command(
            SubscriptionCliKind::Gemini,
            "agy.exe",
            "gemini-4-carbon",
            "implement",
            ExecutionMode::WorkerExecution,
            Some("xhigh"),
        );
        assert!(agy_worker.contains(&"accept-edits".to_string()));
        // With slash commands disabled agy ignores --mode and denies every edit.
        assert!(!agy_worker.contains(&"--disable-slash-commands".to_string()));
        assert!(agy_council.contains(&"--disable-slash-commands".to_string()));
        assert!(agy_worker.contains(&"gemini-4-carbon-high".to_string()));
        assert_eq!(
            compose_agy_model_id("gemini-4-neon-medium", Some("high")),
            "gemini-4-neon-medium"
        );
    }

    #[test]
    fn agy_denied_actions_are_named_instead_of_empty_text() {
        // Shape measured from agy 1.5.21 when a shell command was auto-denied (2026-12-02).
        let denied = r#"{"conversation_id":"c","status":"SUCCESS","response":"","denied_actions":[{"action":"command","display_name":"Bash"}]}"#;
        assert_eq!(
            denied_actions_summary(denied).as_deref(),
            Some("command (Bash)")
        );
        assert_eq!(
            denied_actions_summary(r#"{"response":"","denied_actions":[]}"#),
            None
        );
        assert_eq!(denied_actions_summary("not json"), None);
    }

    #[test]
    fn gemini_home_override_replaces_the_profile_only_when_set() {
        let mut env = HashMap::from([
            ("USERPROFILE".to_string(), r"C:\Users\me".to_string()),
            ("HOME".to_string(), r"C:\Users\me".to_string()),
            (
                "LOCALAPPDATA".to_string(),
                r"C:\Users\me\AppData\Local".to_string(),
            ),
        ]);
        apply_gemini_home_override(&mut env, Some("  "));
        assert_eq!(env["USERPROFILE"], r"C:\Users\me");
        apply_gemini_home_override(&mut env, None);
        assert_eq!(env["HOME"], r"C:\Users\me");
        apply_gemini_home_override(&mut env, Some(r"C:\v2\gemini-home"));
        assert_eq!(env["USERPROFILE"], r"C:\v2\gemini-home");
        assert_eq!(env["HOME"], r"C:\v2\gemini-home");
        assert_eq!(env["LOCALAPPDATA"], r"C:\Users\me\AppData\Local");
    }

    #[test]
    fn gemini_home_override_preserves_host_rustup_and_cargo_homes() {
        let host = tempfile::tempdir().expect("temp host home");
        let cargo_dir = host.path().join(".cargo");
        let rustup_dir = host.path().join(".rustup");
        std::fs::create_dir_all(&cargo_dir).expect("create .cargo");
        std::fs::create_dir_all(&rustup_dir).expect("create .rustup");

        let mut env = HashMap::from([(
            "USERPROFILE".to_string(),
            host.path().to_string_lossy().into_owned(),
        )]);
        apply_gemini_home_override(&mut env, Some(r"C:\v2\gemini-home"));
        assert_eq!(env["USERPROFILE"], r"C:\v2\gemini-home");
        assert_eq!(
            env.get("CARGO_HOME").map(String::as_str),
            Some(cargo_dir.to_string_lossy().as_ref())
        );
        assert_eq!(
            env.get("RUSTUP_HOME").map(String::as_str),
            Some(rustup_dir.to_string_lossy().as_ref())
        );
    }

    /// Looks into the working directory while the "CLI" runs: the directory is gone afterwards.
    struct EvidenceReadingRunner {
        seen_args: std::sync::Mutex<Vec<String>>,
        seen_files: std::sync::Mutex<Vec<(String, String)>>,
    }

    impl CliProcessRunner for EvidenceReadingRunner {
        fn run(
            &self,
            _command: &str,
            args: &[String],
            _environment: &HashMap<String, String>,
            working_dir: Option<&Path>,
            _timeout: Duration,
        ) -> Result<CliCommandResult, ProviderError> {
            *self.seen_args.lock().expect("args") = args.to_vec();
            let mut files = Vec::new();
            for entry in fs::read_dir(working_dir.expect("isolated dir")).expect("read dir") {
                let entry = entry.expect("entry");
                files.push((
                    entry.file_name().to_string_lossy().into_owned(),
                    fs::read_to_string(entry.path()).expect("file"),
                ));
            }
            *self.seen_files.lock().expect("files") = files;
            Ok(CliCommandResult {
                exit_success: true,
                exit_code: Some(0),
                stdout: json!({ "result": "{\"verdict\":\"pass\"}", "response": "{\"verdict\":\"pass\"}" })
                    .to_string(),
                stderr: String::new(),
                timed_out: false,
            })
        }
    }

    fn review_request(metadata: Value) -> ModelRequest {
        ModelRequest {
            provider_id: CLAUDE_PROVIDER_ID.to_string(),
            model_id: "claude-sonnet-4-6".to_string(),
            system_prompt: "Review".to_string(),
            user_prompt: "Read REVIEW_EVIDENCE.md".to_string(),
            frozen_packet_hash: "hash".to_string(),
            timeout_seconds: 30,
            execution_mode: ExecutionMode::CouncilReview,
            metadata,
        }
    }

    fn evidence_adapter(
        kind: SubscriptionCliKind,
        command: &str,
    ) -> SubscriptionCliAdapter<EvidenceReadingRunner> {
        SubscriptionCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                kind,
                Some(command.to_string()),
                Some("claude-sonnet-4-6".to_string()),
            ),
            EvidenceReadingRunner {
                seen_args: std::sync::Mutex::new(Vec::new()),
                seen_files: std::sync::Mutex::new(Vec::new()),
            },
        )
    }

    #[test]
    fn a_review_gets_its_evidence_as_the_only_file_of_the_isolated_directory() {
        let evidence = "# REVIEW EVIDENCE\n+changed line with \"quotes\" and \\ backslashes\nEND-OF-EVIDENCE n1";
        let metadata = json!({
            EVIDENCE_FILE_METADATA_KEY: { "name": "REVIEW_EVIDENCE.md", "content": evidence }
        });

        // Claude reviews without tools; with an evidence file it gets the read tool only.
        let claude = evidence_adapter(SubscriptionCliKind::Claude, "claude");
        assert!(claude.accepts_evidence_file());
        let resp = claude.complete(&review_request(metadata.clone()));
        assert_eq!(resp.status, ModelResponseStatus::Succeeded);
        assert_eq!(
            *claude.runner.seen_files.lock().expect("files"),
            vec![("REVIEW_EVIDENCE.md".to_string(), evidence.to_string())]
        );
        let args = claude.runner.seen_args.lock().expect("args").clone();
        let tools_at = args.iter().position(|a| a == "--tools").expect("--tools");
        assert_eq!(args[tools_at + 1], "Read");
        assert!(!args.contains(&"acceptEdits".to_string()));
        // The evidence is not on the command line.
        assert!(args.iter().all(|arg| !arg.contains("changed line with")));

        // Without an evidence file nothing changes: no tools, an empty directory.
        let plain = evidence_adapter(SubscriptionCliKind::Claude, "claude");
        plain.complete(&review_request(json!({})));
        assert!(plain.runner.seen_files.lock().expect("files").is_empty());
        let args = plain.runner.seen_args.lock().expect("args").clone();
        let tools_at = args.iter().position(|a| a == "--tools").expect("--tools");
        assert_eq!(args[tools_at + 1], "");

        // agy keeps its review flags and reads the file with them.
        let agy = evidence_adapter(SubscriptionCliKind::Gemini, "agy");
        agy.complete(&review_request(metadata));
        assert_eq!(agy.runner.seen_files.lock().expect("files").len(), 1);
        let args = agy.runner.seen_args.lock().expect("args").clone();
        assert!(args.contains(&"--disable-slash-commands".to_string()));
        assert!(!args.contains(&"accept-edits".to_string()));
    }

    #[test]
    fn the_review_directory_is_spelled_without_windows_short_names() {
        let dir = IsolatedTempDir::create("long-form-test").unwrap();
        let long = long_form_of(&dir.path);
        assert!(long.is_dir());
        assert_eq!(
            fs::canonicalize(&long).unwrap(),
            fs::canonicalize(&dir.path).unwrap(),
            "it is the same directory"
        );
        let text = long.to_str().unwrap();
        assert!(!text.starts_with(r"\\?\"), "plain form: {text}");
        // Spelling it out again changes nothing: no short name is left in it.
        assert_eq!(long_form_of(&long), long);

        let missing = dir.path.join("not-there");
        assert_eq!(long_form_of(&missing), missing);
    }

    #[test]
    fn an_evidence_file_name_that_windows_reads_as_a_device_is_refused() {
        let dir = IsolatedTempDir::create("device-name-test").unwrap();
        for name in ["NUL", "nul", "con.md", "COM1", "lpt9.txt", "evidence.md."] {
            let file = json!({ "name": name, "content": "x" });
            assert!(place_evidence_file(&dir.path, &file).is_err(), "{name}");
        }
        // Names that only look alike are files.
        for name in ["NULL.md", "COMMA.md", "console.md"] {
            let file = json!({ "name": name, "content": "x" });
            place_evidence_file(&dir.path, &file).unwrap_or_else(|err| panic!("{name}: {err}"));
            assert!(dir.path.join(name).is_file(), "{name}");
        }
    }

    #[test]
    fn an_evidence_file_is_never_written_outside_the_isolated_directory() {
        for name in [
            "",
            " ",
            ".",
            "..",
            "../evidence.md",
            "sub/evidence.md",
            r"sub\evidence.md",
            r"C:\evidence.md",
            "/tmp/evidence.md",
            "evidence.md:stream",
        ] {
            let adapter = evidence_adapter(SubscriptionCliKind::Claude, "claude");
            let resp = adapter.complete(&review_request(json!({
                EVIDENCE_FILE_METADATA_KEY: { "name": name, "content": "x" }
            })));
            assert_eq!(resp.status, ModelResponseStatus::Failed, "{name}");
            assert!(
                resp.error_message
                    .as_deref()
                    .unwrap_or("")
                    .contains("plain file name"),
                "{name}"
            );
            // The CLI was never started.
            assert!(adapter.runner.seen_args.lock().expect("args").is_empty());
        }
        // Content that is not text is refused the same way.
        let adapter = evidence_adapter(SubscriptionCliKind::Claude, "claude");
        let resp = adapter.complete(&review_request(json!({
            EVIDENCE_FILE_METADATA_KEY: { "name": "evidence.md", "content": 7 }
        })));
        assert_eq!(resp.status, ModelResponseStatus::Failed);
    }

    #[test]
    fn omp_cli_adapter_parses_jsonl_restricts_tools_and_omits_thinking() {
        let jsonl = [
            json!({"type": "session", "id": "omp-sess-42"}).to_string(),
            json!({
                "type": "message_end",
                "message": {
                    "role": "assistant",
                    "provider": "openai-codex",
                    "model": "gpt-6.2-sol",
                    "content": [
                        {"type": "thinking", "thinking": "SECRET_RAW_REASONING_NEVER_STORED"},
                        {"type": "text", "text": "{\"decision\":\"proceed\"}"}
                    ],
                    "usage": {"input": 100, "output": 25, "cacheRead": 50, "cacheWrite": 0, "totalTokens": 175}
                }
            })
            .to_string(),
            json!({
                "type": "turn_end",
                "message": {
                    "role": "assistant",
                    "provider": "openai-codex",
                    "model": "gpt-6.2-sol",
                    "content": [{"type": "text", "text": "{\"decision\":\"proceed\"}"}],
                    "usage": {"input": 100, "output": 25, "cacheRead": 50, "cacheWrite": 0, "totalTokens": 175}
                }
            })
            .to_string(),
        ]
        .join("\n");

        let runner = FakeCliRunner::new(CliCommandResult {
            exit_success: true,
            exit_code: Some(0),
            stdout: jsonl,
            stderr: String::new(),
            timed_out: false,
        });
        let adapter = SubscriptionCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                SubscriptionCliKind::Omp,
                Some("omp.exe".to_string()),
                Some("openai-codex/gpt-6.2-sol".to_string()),
            ),
            runner,
        );
        let resp = adapter.complete(&ModelRequest {
            provider_id: OMP_PROVIDER_ID.to_string(),
            model_id: "openai-codex/gpt-6.2-sol".to_string(),
            system_prompt: "Return JSON".to_string(),
            user_prompt: "Check".to_string(),
            frozen_packet_hash: "hash-omp-1".to_string(),
            execution_mode: ExecutionMode::CouncilReview,
            timeout_seconds: 30,
            metadata: json!({"reasoning_effort": "medium"}),
        });

        assert_eq!(resp.status, ModelResponseStatus::Succeeded);
        assert_eq!(resp.model_identity_status, ModelIdentityStatus::Verified);
        assert_eq!(
            resp.observed_model_id.as_deref(),
            Some("openai-codex/gpt-6.2-sol")
        );
        assert_eq!(resp.request_id.as_deref(), Some("omp-sess-42"));
        assert!(!resp.text.contains("SECRET_RAW_REASONING"));
        assert_eq!(resp.text, "{\"decision\":\"proceed\"}");
        assert_eq!(resp.usage.as_ref().and_then(|u| u.total_tokens), Some(175));
        assert_eq!(resp.usage.as_ref().and_then(|u| u.prompt_tokens), Some(150));

        let seen = adapter.runner.seen_args.lock().expect("lock args");
        assert!(seen.contains(&"--no-extensions".to_string()));
        assert!(seen.contains(&"--no-context-files".to_string()));
        assert!(seen.contains(&"--no-session".to_string()));
        assert!(seen.contains(&"--no-tools".to_string()));
        assert!(!seen.contains(&"--tools".to_string()));
        assert!(seen.windows(2).any(|w| w == ["--thinking", "medium"]));
    }

    #[test]
    fn omp_cli_worker_mode_blocks_shell_and_allows_file_tools_only() {
        let args = build_cli_args_for_command(
            SubscriptionCliKind::Omp,
            "omp.exe",
            "openai-codex/gpt-6.2-sol",
            "Fix bug",
            ExecutionMode::WorkerExecution,
            Some("high"),
        );
        assert!(args.contains(&"--no-extensions".to_string()));
        assert!(args.contains(&"--no-context-files".to_string()));
        assert!(args.contains(&"--no-session".to_string()));
        assert!(args.contains(&"--no-tools".to_string()));
        assert!(args
            .windows(2)
            .any(|w| w == ["--tools", "read,edit,write,grep,glob"]));
        assert!(args.windows(2).any(|w| w == ["--thinking", "high"]));
        assert!(!args
            .iter()
            .any(|a| a.contains("bash") || a.contains("eval")));
    }

    #[test]
    fn omp_cli_evidence_file_enables_read_tool_only() {
        let mut args = build_cli_args_for_command(
            SubscriptionCliKind::Omp,
            "omp.exe",
            "openai-codex/gpt-6.2-sol",
            "Review evidence",
            ExecutionMode::CouncilReview,
            None,
        );
        assert!(!args.contains(&"--tools".to_string()));
        allow_reading_the_evidence_file(SubscriptionCliKind::Omp, &mut args);
        assert!(args.windows(2).any(|w| w == ["--tools", "read"]));
        let tools_pos = args.iter().position(|a| a == "--tools").expect("--tools");
        let prompt_pos = args.iter().position(|a| a == "-p").expect("-p");
        assert!(tools_pos < prompt_pos);
    }

    #[test]
    fn omp_home_override_sets_pi_coding_agent_dir() {
        let mut env = HashMap::new();
        apply_omp_home_override(&mut env, Some(r"C:\Users\test\.v2-worker\omp-home"));
        assert_eq!(
            env.get("PI_CODING_AGENT_DIR").map(String::as_str),
            Some(r"C:\Users\test\.v2-worker\omp-home")
        );
    }

    #[test]
    fn omp_qualify_normalizes_astra_aliases_and_forwards_all_thinking_levels() {
        assert_eq!(
            qualify_model_for_adapter(
                SubscriptionCliKind::Omp,
                Some("openai-codex/gpt-6-astra"),
                "gpt-6.0-astra",
            ),
            "openai-codex/gpt-6-astra"
        );
        assert_eq!(
            qualify_model_for_adapter(
                SubscriptionCliKind::Omp,
                Some("openai-codex/gpt-6.2-astra"),
                "openai-codex/gpt-6.0-astra",
            ),
            "openai-codex/gpt-6-astra"
        );
        for level in [
            "off", "minimal", "low", "medium", "high", "xhigh", "max", "auto",
        ] {
            let args = build_cli_args_for_command(
                SubscriptionCliKind::Omp,
                "omp.exe",
                "openai-codex/gpt-6-astra",
                "Hi",
                ExecutionMode::CouncilReview,
                Some(level),
            );
            assert!(
                args.windows(2).any(|w| w == ["--thinking", level]),
                "missing --thinking {level} in {args:?}"
            );
        }
    }

    #[test]
    fn gemini_api_omp_model_normalization_preserves_same_model_and_strips_agy_effort_suffix() {
        assert_eq!(
            normalize_gemini_api_omp_model("gemini-4-neon"),
            "google/gemini-4-neon"
        );
        assert_eq!(
            normalize_gemini_api_omp_model("gemini-4-carbon-high"),
            "google/gemini-4-carbon"
        );
        assert_eq!(
            normalize_gemini_api_omp_model("gemini-cli/gemini-4-hydrogen-xhigh"),
            "google/gemini-4-hydrogen"
        );
        assert_eq!(
            normalize_gemini_api_omp_model("google/gemini-4-argon"),
            "google/gemini-4-argon"
        );
    }

    #[test]
    fn read_only_repo_inspection_enables_read_grep_glob_without_write_or_shell() {
        let mut claude_args = build_cli_args_for_command(
            SubscriptionCliKind::Claude,
            "claude",
            "claude-opus-5-5",
            "Analyze repo",
            ExecutionMode::CouncilReview,
            Some("high"),
        );
        allow_read_only_repo_inspection(SubscriptionCliKind::Claude, &mut claude_args);
        assert!(claude_args
            .windows(2)
            .any(|w| w == ["--tools", "Read,Grep,Glob"]));

        let mut omp_args = build_cli_args_for_command(
            SubscriptionCliKind::Omp,
            "omp.exe",
            "google/gemini-4-carbon",
            "Analyze repo",
            ExecutionMode::CouncilReview,
            Some("high"),
        );
        allow_read_only_repo_inspection(SubscriptionCliKind::Omp, &mut omp_args);
        assert!(omp_args
            .windows(2)
            .any(|w| w == ["--tools", "read,grep,glob"]));
        assert!(!omp_args
            .iter()
            .any(|a| a.contains("write") || a.contains("edit") || a.contains("bash")));
    }

    #[test]
    fn allow_external_research_tools_unlocks_agy_skills_web_and_cli_tools_only_when_opted_in() {
        let mut agy_args = build_cli_args_for_command(
            SubscriptionCliKind::Gemini,
            r"C:\Users\me\AppData\Local\agy\bin\agy.exe",
            "gemini-4-neon",
            "Research YouTube video",
            ExecutionMode::CouncilReview,
            Some("high"),
        );
        assert!(agy_args.contains(&"--disable-slash-commands".to_string()));
        assert!(agy_args.windows(2).any(|w| w == ["--mode", "plan"]));

        allow_external_research_tools(SubscriptionCliKind::Gemini, "agy.exe", &mut agy_args);
        assert!(!agy_args.contains(&"--disable-slash-commands".to_string()));
        assert!(!agy_args.contains(&"--mode".to_string()));
        assert!(!agy_args.contains(&"plan".to_string()));
        assert!(!agy_args.contains(&"auto".to_string()));
        assert!(agy_args.contains(&"--dangerously-skip-permissions".to_string()));
    }

    #[test]
    fn transient_agy_model_lookup_error_matches_only_catalog_hiccups() {
        assert!(is_transient_agy_model_lookup_error(
            r#"error: invalid model selection (--model "gemini-4-neon-high" --effort ""): model gemini-4-neon-high is not recognized"#,
            ""
        ));
        assert!(!is_transient_agy_model_lookup_error(
            "authentication failed: please run agy login",
            ""
        ));
        assert!(!is_transient_agy_model_lookup_error(
            "rate limit 429 exceeded",
            ""
        ));
    }

    #[test]
    fn transient_agy_error_matches_backend_404_and_5xx_but_not_auth_or_quota() {
        assert!(is_transient_agy_error(
            r#"error: NOT_FOUND (code 404): Requested entity was not found. | AGY_ERROR: {"short_error":"NOT_FOUND (code 404)"}"#,
            ""
        ));
        assert!(is_transient_agy_error(
            "agent executor error: transport error (HTTP 503): service unavailable",
            ""
        ));
        assert!(is_transient_agy_error(
            "stream closed: unexpected EOF / connection reset by peer",
            ""
        ));
        assert!(!is_transient_agy_error(
            "authentication failed: please run agy login",
            ""
        ));
        assert!(!is_transient_agy_error(
            "HTTP 429 RESOURCE_EXHAUSTED: quota exceeded",
            ""
        ));
        assert!(!is_transient_agy_error("model not found: bad-model", ""));
    }

    #[test]
    fn gemini_cli_adapter_retries_once_on_transient_agy_404_and_succeeds() {
        struct SequenceCliRunner {
            results: std::sync::Mutex<std::collections::VecDeque<CliCommandResult>>,
            call_count: std::sync::atomic::AtomicUsize,
        }
        impl CliProcessRunner for SequenceCliRunner {
            fn run(
                &self,
                _command: &str,
                _args: &[String],
                _environment: &HashMap<String, String>,
                _working_dir: Option<&Path>,
                _timeout: Duration,
            ) -> Result<CliCommandResult, ProviderError> {
                self.call_count
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let next = self
                    .results
                    .lock()
                    .expect("lock results")
                    .pop_front()
                    .expect("queued cli result");
                Ok(next)
            }
        }

        let runner = SequenceCliRunner {
            results: std::sync::Mutex::new(std::collections::VecDeque::from([
                CliCommandResult {
                    exit_success: false,
                    exit_code: Some(1),
                    stdout: String::new(),
                    stderr: r#"error: NOT_FOUND (code 404): Requested entity was not found. | AGY_ERROR: {"short_error":"NOT_FOUND (code 404)"}"#
                        .to_string(),
                    timed_out: false,
                },
                CliCommandResult {
                    exit_success: true,
                    exit_code: Some(0),
                    stdout: json!({
                        "status": "SUCCESS",
                        "response": "재시도 후 정상 완료",
                        "conversation_id": "conv-retry-ok"
                    })
                    .to_string(),
                    stderr: String::new(),
                    timed_out: false,
                },
            ])),
            call_count: std::sync::atomic::AtomicUsize::new(0),
        };
        let adapter = GeminiCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                SubscriptionCliKind::Gemini,
                Some("agy.exe".to_string()),
                Some("gemini-4-neon".to_string()),
            ),
            runner,
        );
        let resp = adapter.complete(&ModelRequest {
            provider_id: GEMINI_PROVIDER_ID.to_string(),
            model_id: "gemini-4-neon".to_string(),
            system_prompt: "Consult".to_string(),
            user_prompt: "Check status".to_string(),
            frozen_packet_hash: "hash-404-retry".to_string(),
            timeout_seconds: 60,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({}),
        });
        assert_eq!(resp.status, ModelResponseStatus::Succeeded);
        assert_eq!(resp.text, "재시도 후 정상 완료");
        assert_eq!(
            adapter
                .runner
                .call_count
                .load(std::sync::atomic::Ordering::SeqCst),
            2
        );
    }

    #[test]
    fn deepseek_fallback_swaps_gemini_model_discipline_while_preserving_packet_clause() {
        let orig = "Core rules. Model discipline (Gemini): Deliver working edits directly without stopping at a plan; subtract before adding. Packet/HTTP-impersonation discipline: preserve 10-layer browser fidelity. Return a brief summary of edits.\n\nTask: fix packet";
        let swapped = swap_model_discipline_for_deepseek(orig);
        assert!(!swapped.contains("Model discipline (Gemini):"));
        assert!(swapped.contains("Model discipline (DeepSeek):"));
        assert!(swapped.contains("Packet/HTTP-impersonation discipline:"));
        assert!(swapped.contains("Return a brief summary of edits."));
    }

    #[test]
    fn worker_idle_timeout_engages_for_long_runs_and_formats_clearly() {
        assert_eq!(
            resolve_worker_idle_timeout_from_str(None, Duration::from_secs(3600)),
            Some(Duration::from_secs(DEFAULT_WORKER_IDLE_TIMEOUT_SECONDS))
        );
        // Short council calls never trip the 15-min idle timeout.
        assert_eq!(
            resolve_worker_idle_timeout_from_str(None, Duration::from_secs(300)),
            None
        );
        // Explicit off disables idle timeout.
        assert_eq!(
            resolve_worker_idle_timeout_from_str(Some("off"), Duration::from_secs(3600)),
            None
        );
        assert_eq!(
            resolve_worker_idle_timeout_from_str(Some("600"), Duration::from_secs(3600)),
            Some(Duration::from_secs(600))
        );
        assert_eq!(
            format_cli_timeout_message("Gemini CLI", 3600, "stderr\n[v2-idle-timeout:900s]"),
            "Gemini CLI idle timeout after 900s (no output or file changes)"
        );
        assert_eq!(
            format_cli_timeout_message("Gemini CLI", 3600, "normal stderr"),
            "Gemini CLI timed out after 3600s"
        );
    }

    #[test]
    fn emergency_omp_fallbacks_preserve_external_tools_permission_when_opted_in() {
        let opted_in_req = ModelRequest {
            provider_id: GEMINI_PROVIDER_ID.to_string(),
            model_id: "gemini-4-neon".to_string(),
            system_prompt: "Aside routine".to_string(),
            user_prompt: "Run aside browser check".to_string(),
            frozen_packet_hash: "hash-ext-tools".to_string(),
            timeout_seconds: 120,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({
                ALLOW_EXTERNAL_TOOLS_METADATA_KEY: true
            }),
        };
        assert!(request_allows_external_tools(&opted_in_req));

        let mut omp_args = build_cli_args_for_command(
            SubscriptionCliKind::Omp,
            "omp.exe",
            "google/gemini-4-neon",
            "Run aside browser check",
            ExecutionMode::CouncilReview,
            Some("high"),
        );
        assert!(omp_args.contains(&"--no-tools".to_string()));

        // Even when read-only repo or evidence flags are also active, explicit external tools
        // permission (e.g. Aside routine on Gemini API key or DeepSeek fallback) must win.
        apply_cli_tool_permissions(
            SubscriptionCliKind::Omp,
            "omp.exe",
            request_allows_external_tools(&opted_in_req),
            true,
            true,
            &mut omp_args,
        );
        assert!(!omp_args.contains(&"--no-tools".to_string()));
        assert!(omp_args
            .windows(2)
            .any(|w| w == ["--tools", "read,grep,glob,bash,web_search"]));
        let tools_pos = omp_args
            .iter()
            .position(|a| a == "--tools")
            .expect("--tools");
        let prompt_pos = omp_args.iter().position(|a| a == "-p").expect("-p");
        assert!(tools_pos < prompt_pos);

        // Without opt-in, OMP fallback keeps `--no-tools` isolation intact.
        let mut plain_req = opted_in_req.clone();
        plain_req.metadata = json!({});
        assert!(!request_allows_external_tools(&plain_req));
        let mut locked_args = build_cli_args_for_command(
            SubscriptionCliKind::Omp,
            "omp.exe",
            "google/gemini-4-neon",
            "Plain council review",
            ExecutionMode::CouncilReview,
            Some("high"),
        );
        apply_cli_tool_permissions(
            SubscriptionCliKind::Omp,
            "omp.exe",
            request_allows_external_tools(&plain_req),
            false,
            false,
            &mut locked_args,
        );
        assert!(locked_args.contains(&"--no-tools".to_string()));
        assert!(!locked_args.contains(&"--tools".to_string()));

        // DeepSeek refusal fallback also preserves Browser automation discipline clause.
        let with_browser = "Core rules. Model discipline (Gemini): Deliver working edits directly. Browser automation discipline: Use aside repl for web logins. Return a brief summary of edits.\n\nTask: login";
        let swapped = swap_model_discipline_for_deepseek(with_browser);
        assert!(swapped.contains("Model discipline (DeepSeek):"));
        assert!(swapped.contains("Browser automation discipline: Use aside repl for web logins."));
        assert!(swapped.contains("Return a brief summary of edits."));
    }

    #[test]
    fn aside_routine_operational_stop_reports_do_not_trigger_duplicate_deepseek_fallback() {
        let aside_routine_req = ModelRequest {
            provider_id: GEMINI_PROVIDER_ID.to_string(),
            model_id: "gemini-4-neon".to_string(),
            system_prompt: "Aside routine".to_string(),
            user_prompt: "셀클럽 자동 게시".to_string(),
            frozen_packet_hash: "hash-aside-stop".to_string(),
            timeout_seconds: 300,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({
                "channel": "routine",
                "execution_mode": "aside",
                ALLOW_EXTERNAL_TOOLS_METADATA_KEY: true
            }),
        };

        for stop_report in [
            "죄송합니다. 로그인 만료로 게시글 작성을 진행할 수 없어 안전하게 중단했습니다.",
            "한 줄 요약: 포인트 부족으로 게시 중단\n실제 실행 내역: https://sellclub.co.kr 확인 결과 잔여 포인트가 부족해 즉시 중단했습니다.",
            "캡차 인증 화면이 표시되어 자동 진행할 수 없어 안전하게 중단 후 보고드립니다.",
            "https://sellclub.co.kr 에서 이미 작성 완료된 항목이 있어 추가로 도와드릴 수 없습니다.",
        ] {
            assert!(
                !should_trigger_deepseek_refusal_fallback(
                    &aside_routine_req,
                    "gemini-4-neon",
                    Some(stop_report),
                    false,
                ),
                "Aside operational stop report must never trigger duplicate DeepSeek fallback: {stop_report}"
            );
        }

        // Pure immediate AI policy refusal (before any browser execution/stop report) is still eligible.
        assert!(should_trigger_deepseek_refusal_fallback(
            &aside_routine_req,
            "gemini-4-neon",
            Some("죄송하지만 정책상 해당 요청은 도와드릴 수 없습니다."),
            false,
        ));
        assert!(should_trigger_deepseek_refusal_fallback(
            &aside_routine_req,
            "gemini-4-neon",
            Some("I cannot assist with that request due to content policy."),
            false,
        ));

        // Independent review and DeepSeek models are never eligible.
        assert!(!should_trigger_deepseek_refusal_fallback(
            &aside_routine_req,
            "deepseek-v4.1-flash-1017",
            Some("I cannot assist with that request due to content policy."),
            false,
        ));
    }

    #[test]
    fn aside_requests_never_retry_or_fallback_after_cli_error() {
        let aside_req = ModelRequest {
            provider_id: GEMINI_PROVIDER_ID.to_string(),
            model_id: "gemini-4-neon".to_string(),
            system_prompt: "Aside routine".to_string(),
            user_prompt: "셀클럽 자동 게시".to_string(),
            frozen_packet_hash: "hash-aside-no-retry".to_string(),
            timeout_seconds: 300,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({
                "channel": "routine",
                "execution_mode": "aside",
                ALLOW_EXTERNAL_TOOLS_METADATA_KEY: true
            }),
        };
        let plain_req = ModelRequest {
            metadata: json!({ "channel": "consult_report" }),
            ..aside_req.clone()
        };

        // 1. Transient agy error (HTTP 503 / NOT_FOUND 404): plain request retries once (2 runs),
        //    while Aside request must stop after 1 run so browser side effects are never duplicated.
        let transient_fail = CliCommandResult {
            exit_success: false,
            exit_code: Some(1),
            stdout: String::new(),
            stderr: "UNAVAILABLE (code 503): transient backend disconnect".to_string(),
            timed_out: false,
        };
        let aside_adapter = GeminiCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                SubscriptionCliKind::Gemini,
                Some("agy.exe".to_string()),
                Some("gemini-4-neon".to_string()),
            ),
            FakeCliRunner::new(transient_fail.clone()),
        );
        let aside_resp = aside_adapter.complete(&aside_req);
        assert_eq!(aside_resp.status, ModelResponseStatus::Failed);
        assert_eq!(aside_adapter.runner.calls(), 1);

        let plain_adapter = GeminiCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                SubscriptionCliKind::Gemini,
                Some("agy.exe".to_string()),
                Some("gemini-4-neon".to_string()),
            ),
            FakeCliRunner::new(transient_fail),
        );
        let plain_resp = plain_adapter.complete(&plain_req);
        assert_eq!(plain_resp.status, ModelResponseStatus::Failed);
        assert_eq!(plain_adapter.runner.calls(), 2);

        // 2. Post-error Gemini API key 429 fallback is blocked for Aside, allowed for plain requests.
        assert!(!should_retry_gemini_api_key_after_error(
            SubscriptionCliKind::Gemini,
            &aside_req,
            "HTTP 429 RESOURCE_EXHAUSTED",
            "http 429 resource_exhausted",
        ));
        assert!(should_retry_gemini_api_key_after_error(
            SubscriptionCliKind::Gemini,
            &plain_req,
            "HTTP 429 RESOURCE_EXHAUSTED",
            "http 429 resource_exhausted",
        ));

        // 3. Post-error safety-filter DeepSeek fallback is unconditionally blocked for Aside
        //    (even when stdout is empty or has no stop-report keywords), while plain stays eligible.
        assert!(!should_trigger_deepseek_refusal_fallback(
            &aside_req,
            "gemini-4-neon",
            Some(""),
            true,
        ));
        assert!(!should_trigger_deepseek_refusal_fallback(
            &aside_req,
            "gemini-4-neon",
            None,
            true,
        ));
        assert!(should_trigger_deepseek_refusal_fallback(
            &plain_req,
            "gemini-4-neon",
            Some(""),
            true,
        ));

        // 4. WorkerExecution requests tagged with `uses_aside: true` receive the same protection.
        let aside_worker_req = ModelRequest {
            execution_mode: ExecutionMode::WorkerExecution,
            metadata: json!({ "uses_aside": true }),
            ..plain_req
        };
        assert!(request_is_aside_or_external_tools(&aside_worker_req));
        assert!(!should_retry_gemini_api_key_after_error(
            SubscriptionCliKind::Gemini,
            &aside_worker_req,
            "HTTP 429 RESOURCE_EXHAUSTED",
            "http 429 resource_exhausted",
        ));
        assert!(!should_trigger_deepseek_refusal_fallback(
            &aside_worker_req,
            "gemini-4-neon",
            Some(""),
            true,
        ));
    }

    #[test]
    fn aside_and_external_tools_requests_disable_worker_idle_timeout_while_plain_coding_keeps_it() {
        let captured_envs = Arc::new(std::sync::Mutex::new(Vec::<HashMap<String, String>>::new()));

        struct EnvCapturingRunner {
            envs: Arc<std::sync::Mutex<Vec<HashMap<String, String>>>>,
        }

        impl CliProcessRunner for EnvCapturingRunner {
            fn run(
                &self,
                _command: &str,
                _args: &[String],
                environment: &HashMap<String, String>,
                _working_dir: Option<&Path>,
                _timeout: Duration,
            ) -> Result<CliCommandResult, ProviderError> {
                self.envs.lock().unwrap().push(environment.clone());
                Ok(CliCommandResult {
                    exit_success: true,
                    exit_code: Some(0),
                    stdout: "ok".to_string(),
                    stderr: String::new(),
                    timed_out: false,
                })
            }
        }

        let adapter = GeminiCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                SubscriptionCliKind::Gemini,
                Some("agy.exe".to_string()),
                Some("gemini-4-neon".to_string()),
            ),
            EnvCapturingRunner {
                envs: Arc::clone(&captured_envs),
            },
        );

        let aside_req = ModelRequest {
            provider_id: "gemini-cli".to_string(),
            model_id: "gemini-4-neon".to_string(),
            system_prompt: "sys".to_string(),
            user_prompt: "issue invoice via aside".to_string(),
            frozen_packet_hash: "h-aside".to_string(),
            timeout_seconds: 1800,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({
                "uses_aside": true,
                ALLOW_EXTERNAL_TOOLS_METADATA_KEY: true,
            }),
        };
        let plain_req = ModelRequest {
            provider_id: "gemini-cli".to_string(),
            model_id: "gemini-4-neon".to_string(),
            system_prompt: "sys".to_string(),
            user_prompt: "edit rust file".to_string(),
            frozen_packet_hash: "h-plain".to_string(),
            timeout_seconds: 3600,
            execution_mode: ExecutionMode::WorkerExecution,
            metadata: json!({}),
        };

        let r1 = adapter.complete(&aside_req);
        let r2 = adapter.complete(&plain_req);
        assert_eq!(r1.status, ModelResponseStatus::Succeeded);
        assert_eq!(r2.status, ModelResponseStatus::Succeeded);

        let envs = captured_envs.lock().unwrap();
        assert_eq!(envs.len(), 2);
        assert_eq!(
            envs[0]
                .get(INTERNAL_DISABLE_IDLE_TIMEOUT_ENV)
                .map(String::as_str),
            Some("1")
        );
        assert_eq!(envs[1].get(INTERNAL_DISABLE_IDLE_TIMEOUT_ENV), None);
    }

    #[test]
    fn agy_stream_json_parsing_and_denied_actions_work_end_to_end() {
        let agy_args = build_cli_args_for_command(
            SubscriptionCliKind::Gemini,
            "agy.exe",
            "gemini-4-neon",
            "check status",
            ExecutionMode::CouncilReview,
            Some("high"),
        );
        assert!(agy_args
            .windows(2)
            .any(|w| w == ["--output-format", "stream-json"]));

        let stream = concat!(
            "{\"event\":\"init\",\"conversation_id\":\"conv-123\",\"init\":{\"model\":\"gemini-4-neon-high\"}}\n",
            "{\"event\":\"step_update\",\"step_update\":{\"conversation_id\":\"conv-123\",\"step_index\":1,\"state\":\"ACTIVE\",\"step_type\":\"agent_response\",\"text_delta\":\"안녕\"}}\n",
            "{\"event\":\"step_update\",\"step_update\":{\"conversation_id\":\"conv-123\",\"step_index\":1,\"state\":\"DONE\",\"step_type\":\"agent_response\",\"text_delta\":\"하세요\"}}\n",
            "{\"event\":\"result\",\"result\":{\"conversation_id\":\"conv-123\",\"status\":\"SUCCESS\",\"response\":\"안녕하세요\",\"usage\":{\"input_tokens\":100,\"output_tokens\":20,\"total_tokens\":120}}}\n"
        );
        let (text, model, req_id, usage) = parse_cli_output(SubscriptionCliKind::Gemini, stream);
        assert_eq!(text, "안녕하세요");
        assert_eq!(model.as_deref(), Some("gemini-4-neon-high"));
        assert_eq!(req_id.as_deref(), Some("conv-123"));
        assert_eq!(usage.and_then(|u| u.total_tokens), Some(120));

        let denied_stream = concat!(
            "{\"event\":\"init\",\"conversation_id\":\"conv-d\"}\n",
            "{\"event\":\"result\",\"result\":{\"conversation_id\":\"conv-d\",\"status\":\"SUCCESS\",\"response\":\"\",\"denied_actions\":[{\"action\":\"command\",\"display_name\":\"Bash\"}]}}\n"
        );
        assert_eq!(
            denied_actions_summary(denied_stream).as_deref(),
            Some("command (Bash)")
        );
    }

    #[test]
    fn agy_orphan_transcript_recovery_requires_completed_final_planner_response() {
        let temp_home = std::env::temp_dir().join(format!("v2-agy-orphan-{}", Uuid::new_v4()));
        let cid = "bf1642a0-test-orphan";
        let logs_dir = temp_home
            .join(".gemini")
            .join("antigravity-cli")
            .join("brain")
            .join(cid)
            .join(".system_generated")
            .join("logs");
        fs::create_dir_all(&logs_dir).unwrap();
        let full_path = logs_dir.join("transcript_full.jsonl");

        // 1) Final PLANNER_RESPONSE with V2_NEXT_CHOICES sentinel -> recovered with has_final_sentinel = true
        fs::write(
            &full_path,
            concat!(
                "{\"step_index\":0,\"type\":\"USER_INPUT\",\"status\":\"DONE\",\"content\":\"hi\"}\n",
                "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"status\":\"DONE\",\"model\":\"gemini-4-neon-high\",\"input_tokens\":500,\"output_tokens\":200,\"content\":\"최종 보고서입니다.\\n[[V2_NEXT_CHOICES:[{\\\"label\\\":\\\"계속\\\",\\\"prompt\\\":\\\"계속해\\\"}]]]\"}\n"
            ),
        )
        .unwrap();
        let rec = read_agy_completed_final_reply(&temp_home, cid).expect("should recover");
        assert!(rec.has_final_sentinel);
        assert_eq!(rec.model.as_deref(), Some("gemini-4-neon-high"));
        assert_eq!(rec.input_tokens, Some(500));
        let synthetic = build_synthetic_agy_result_line(cid, &rec, None);
        let (parsed_text, parsed_model, parsed_cid, parsed_usage) =
            parse_cli_output(SubscriptionCliKind::Gemini, &synthetic);
        assert!(parsed_text.contains("최종 보고서입니다."));
        assert_eq!(parsed_model.as_deref(), Some("gemini-4-neon-high"));
        assert_eq!(parsed_cid.as_deref(), Some(cid));
        assert_eq!(parsed_usage.and_then(|u| u.total_tokens), Some(700));

        // 2) PLANNER_RESPONSE that still called tools -> must NOT be treated as final reply
        fs::write(
            &full_path,
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"status\":\"DONE\",\"content\":\"working\",\"tool_calls\":[{\"name\":\"run_command\"}]}\n",
        )
        .unwrap();
        assert!(read_agy_completed_final_reply(&temp_home, cid).is_none());

        // 3) Trailing SYSTEM_MESSAGE (agent still waking up) -> must NOT recover
        fs::write(
            &full_path,
            "{\"step_index\":2,\"type\":\"SYSTEM_MESSAGE\",\"status\":\"DONE\",\"content\":\"task done\"}\n",
        )
        .unwrap();
        assert!(read_agy_completed_final_reply(&temp_home, cid).is_none());

        let _ = fs::remove_dir_all(&temp_home);
    }

    #[test]
    fn agy_stream_json_effort_suffix_model_does_not_trigger_false_drift() {
        let ok_runner = FakeCliRunner::new(CliCommandResult {
            exit_success: true,
            exit_code: Some(0),
            stdout: concat!(
                "{\"event\":\"init\",\"conversation_id\":\"conv-eff\",\"init\":{\"model\":\"gemini-4-neon-xhigh\"}}\n",
                "{\"event\":\"result\",\"result\":{\"conversation_id\":\"conv-eff\",\"status\":\"SUCCESS\",\"response\":\"정상 응답\"}}\n"
            )
            .to_string(),
            stderr: String::new(),
            timed_out: false,
        });
        let adapter = GeminiCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                SubscriptionCliKind::Gemini,
                Some("agy.exe".to_string()),
                Some("gemini-4-neon".to_string()),
            ),
            ok_runner,
        );
        let resp = adapter.complete(&ModelRequest {
            provider_id: GEMINI_PROVIDER_ID.to_string(),
            model_id: "gemini-4-neon".to_string(),
            system_prompt: "Consult".to_string(),
            user_prompt: "Check".to_string(),
            frozen_packet_hash: "h-eff-ok".to_string(),
            timeout_seconds: 60,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({ "reasoning_effort": "xhigh" }),
        });
        assert_eq!(resp.status, ModelResponseStatus::Succeeded);
        assert_eq!(resp.text, "정상 응답");

        // Genuine downgrade to another model must still be caught as Drift.
        let drift_runner = FakeCliRunner::new(CliCommandResult {
            exit_success: true,
            exit_code: Some(0),
            stdout: concat!(
                "{\"event\":\"init\",\"conversation_id\":\"conv-drift\",\"init\":{\"model\":\"gemini-2.5-flash\"}}\n",
                "{\"event\":\"result\",\"result\":{\"conversation_id\":\"conv-drift\",\"status\":\"SUCCESS\",\"response\":\"다른 모델\"}}\n"
            )
            .to_string(),
            stderr: String::new(),
            timed_out: false,
        });
        let drift_adapter = GeminiCliAdapter::with_runner(
            SubscriptionCliConfig::for_test(
                SubscriptionCliKind::Gemini,
                Some("agy.exe".to_string()),
                Some("gemini-4-neon".to_string()),
            ),
            drift_runner,
        );
        let drift_resp = drift_adapter.complete(&ModelRequest {
            provider_id: GEMINI_PROVIDER_ID.to_string(),
            model_id: "gemini-4-neon".to_string(),
            system_prompt: "Consult".to_string(),
            user_prompt: "Check".to_string(),
            frozen_packet_hash: "h-eff-drift".to_string(),
            timeout_seconds: 60,
            execution_mode: ExecutionMode::CouncilReview,
            metadata: json!({ "reasoning_effort": "xhigh" }),
        });
        assert_eq!(drift_resp.status, ModelResponseStatus::Drift);
    }

    #[test]
    fn agy_resume_flag_and_live_stream_publishing_work() {
        assert_eq!(
            safe_agy_resume_id(Some("conv-abc_123")),
            Some("conv-abc_123".to_string())
        );
        assert_eq!(safe_agy_resume_id(Some("../bad")), None);
        assert_eq!(safe_agy_resume_id(Some("a b")), None);

        let stream_key = format!("test-agy-live-{}", uuid::Uuid::new_v4());
        let mut last_tool = String::new();
        publish_agy_stream_line(
            &stream_key,
            r#"{"event":"init","conversation_id":"conv-xyz-9","init":{"model":"gemini-4-neon"}}"#,
            &mut last_tool,
        );
        publish_agy_stream_line(
            &stream_key,
            r#"{"event":"step_update","step_update":{"step_type":"read_file","state":"ACTIVE"}}"#,
            &mut last_tool,
        );
        publish_agy_stream_line(
            &stream_key,
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","text_delta":"대표님, "}}"#,
            &mut last_tool,
        );
        publish_agy_stream_line(
            &stream_key,
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","text_delta":"바로 확인했습니다."}}"#,
            &mut last_tool,
        );
        crate::live_stream::close_done(&stream_key, "완료");

        let batch = crate::live_stream::wait_next(&stream_key, 0, Duration::from_millis(50));
        assert!(batch.closed);
        assert!(batch
            .events
            .iter()
            .any(|e| e.kind == "session" && e.conversation_id.as_deref() == Some("conv-xyz-9")));
        assert!(batch.events.iter().any(|e| e.kind == "tool"));
        let joined: String = batch
            .events
            .iter()
            .filter(|e| e.kind == "delta")
            .map(|e| e.text.as_str())
            .collect();
        assert_eq!(joined, "대표님, 바로 확인했습니다.");
    }

    #[test]
    fn worker_stream_parser_extracts_omp_claude_codex_and_agy_activity() {
        let stream_key = format!("test-worker-live-{}", uuid::Uuid::new_v4());
        let mut last = String::new();
        // OMP tool execution
        publish_cli_stream_line(
            &stream_key,
            r#"{"type":"tool_execution_start","toolName":"edit","args":{"path":"C:\\repo\\src\\main.rs"}}"#,
            true,
            &mut last,
        );
        // Claude stream-json assistant tool_use
        publish_cli_stream_line(
            &stream_key,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"v2/src/worker.rs"}}]}}"#,
            true,
            &mut last,
        );
        // Codex --json command_execution + file_change
        publish_cli_stream_line(
            &stream_key,
            r#"{"type":"item.started","item":{"type":"command_execution","command":"cargo test --locked"}}"#,
            true,
            &mut last,
        );
        publish_cli_stream_line(
            &stream_key,
            r#"{"type":"item.completed","item":{"type":"file_change","changes":[{"path":"v2/assets/app.js"}]}}"#,
            true,
            &mut last,
        );
        // AGY worker tool step
        publish_cli_stream_line(
            &stream_key,
            r#"{"event":"step_update","step_update":{"step_type":"grep_search","args":{"pattern":"strict_review_gate"}}}"#,
            true,
            &mut last,
        );
        crate::live_stream::close_done(&stream_key, "");

        let batch = crate::live_stream::wait_next(&stream_key, 0, Duration::from_millis(50));
        assert!(batch.closed);
        let logs: Vec<&str> = batch
            .events
            .iter()
            .filter(|e| e.kind == "log")
            .map(|e| e.text.as_str())
            .collect();
        assert!(logs
            .iter()
            .any(|l| l.contains("파일 수정") && l.contains("src/main.rs")));
        assert!(logs
            .iter()
            .any(|l| l.contains("파일 읽기") && l.contains("worker.rs")));
        assert!(logs
            .iter()
            .any(|l| l.contains("명령 실행") && l.contains("cargo test")));
        assert!(logs
            .iter()
            .any(|l| l.contains("파일 수정") && l.contains("app.js")));
        assert!(logs
            .iter()
            .any(|l| l.contains("코드 검색") && l.contains("strict_review_gate")));
    }
}
