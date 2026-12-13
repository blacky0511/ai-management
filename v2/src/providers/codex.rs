#![allow(dead_code)]

use super::{
    blocked_readiness, blocked_response, command_basename, failed_response, first_env,
    normalize_exact_observed_model, ready_readiness, redact_diagnostic_text,
    resolve_timeout_from_env, success_response, ExecutionMode, ModelProvider, ModelRequest,
    ModelResponse, ProviderCapability, ProviderError, Readiness, SubprocessDiagnostic,
    TimeoutOverrides, TimeoutPolicy, Usage,
};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use uuid::Uuid;

const PROVIDER_ID: &str = "openai-codex";
const DISPLAY_NAME: &str = "Codex GPT-6.1 Sol";
const TARGET_MODEL_ID: &str = "gpt-6.1-sol";

pub const CODEX_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USERPROFILE",
    "CODEX_HOME",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
    "SystemRoot",
    "ComSpec",
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexCommandResult {
    pub exit_success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

pub fn build_codex_args(model_id: &str, prompt: &str) -> Vec<String> {
    build_codex_args_for_mode(model_id, prompt, ExecutionMode::CouncilReview, None)
}

pub fn build_codex_args_for_mode(
    model_id: &str,
    prompt: &str,
    execution_mode: ExecutionMode,
    working_dir: Option<&Path>,
) -> Vec<String> {
    let mut args = vec![
        "--ask-for-approval".to_string(),
        "never".to_string(),
        "exec".to_string(),
        "--json".to_string(),
    ];
    let sandbox = match execution_mode {
        ExecutionMode::WorkerExecution => "workspace-write",
        ExecutionMode::CouncilReview | ExecutionMode::WorkerRun => "read-only",
    };
    args.extend([
        "--ephemeral".to_string(),
        "--skip-git-repo-check".to_string(),
        "--sandbox".to_string(),
        sandbox.to_string(),
    ]);
    if let Some(dir) = working_dir {
        args.push("--cd".to_string());
        args.push(dir.to_string_lossy().into_owned());
    }
    args.extend([
        "--model".to_string(),
        model_id.to_string(),
        prompt.to_string(),
    ]);
    args
}

struct IsolatedWorkingDir {
    path: PathBuf,
}

impl IsolatedWorkingDir {
    fn create() -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!("v2-council-isolated-{}", Uuid::new_v4()));
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for IsolatedWorkingDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub trait CodexRunner: Send + Sync {
    fn run(
        &self,
        command: &str,
        args: &[String],
        environment: &HashMap<String, String>,
        working_dir: Option<&Path>,
        timeout: Duration,
    ) -> Result<CodexCommandResult, ProviderError>;

    fn run_with_stream(
        &self,
        command: &str,
        args: &[String],
        environment: &HashMap<String, String>,
        working_dir: Option<&Path>,
        timeout: Duration,
        _live_stream_key: Option<&str>,
    ) -> Result<CodexCommandResult, ProviderError> {
        self.run(command, args, environment, working_dir, timeout)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ProcessRunner;

impl CodexRunner for ProcessRunner {
    fn run(
        &self,
        command_name: &str,
        args: &[String],
        environment: &HashMap<String, String>,
        working_dir: Option<&Path>,
        timeout: Duration,
    ) -> Result<CodexCommandResult, ProviderError> {
        self.run_with_stream(command_name, args, environment, working_dir, timeout, None)
    }

    fn run_with_stream(
        &self,
        command_name: &str,
        args: &[String],
        environment: &HashMap<String, String>,
        working_dir: Option<&Path>,
        timeout: Duration,
        live_stream_key: Option<&str>,
    ) -> Result<CodexCommandResult, ProviderError> {
        let mut command = Command::new(command_name);
        if let Some(dir) = working_dir {
            command.current_dir(dir);
        }
        command
            .args(args)
            .env_clear()
            .envs(environment)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let child = command
            .spawn()
            .map_err(|_| ProviderError::ToolUnavailable)?;
        collect_child(
            child,
            timeout,
            live_stream_key
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
        )
    }
}

fn collect_child(
    mut child: Child,
    timeout: Duration,
    live_stream_key: Option<String>,
) -> Result<CodexCommandResult, ProviderError> {
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let loop_stream_key = live_stream_key.clone();

    let stdout_handle = thread::spawn(move || -> io::Result<Vec<u8>> {
        let mut buffer = Vec::new();
        let mut line_buf = Vec::new();
        let mut last_tool = String::new();
        let mut chunk = [0u8; 4096];
        if let Some(mut pipe) = stdout_pipe {
            loop {
                let n = pipe.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                let slice = &chunk[..n];
                buffer.extend_from_slice(slice);
                if let Some(ref key) = live_stream_key {
                    line_buf.extend_from_slice(slice);
                    while let Some(pos) = line_buf.iter().position(|&b| b == b'\n') {
                        let line_bytes: Vec<u8> = line_buf.drain(..=pos).collect();
                        let line = String::from_utf8_lossy(&line_bytes);
                        crate::providers::cli_agents::publish_cli_stream_line(
                            key,
                            &line,
                            true,
                            &mut last_tool,
                        );
                    }
                    if line_buf.len() > 131_072 {
                        line_buf.clear();
                    }
                }
            }
        }
        Ok(buffer)
    });
    let stderr_handle = thread::spawn(move || -> io::Result<Vec<u8>> {
        let mut buffer = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            pipe.read_to_end(&mut buffer)?;
        }
        Ok(buffer)
    });

    let started = Instant::now();
    let mut timed_out = false;
    let mut long_running_warned = false;
    let warn_secs = crate::providers::cli_agents::WORKER_LONG_RUNNING_WARN_SECONDS;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|_| ProviderError::ProviderError)? {
            break status;
        }
        if crate::autopilot::is_current_task_cancelled() {
            crate::autopilot::kill_child_tree(&mut child);
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return Err(ProviderError::ProviderError);
        }
        let elapsed = started.elapsed();
        if !long_running_warned
            && elapsed >= Duration::from_secs(warn_secs)
            && timeout > Duration::from_secs(warn_secs)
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
            if let Some(status) = crate::autopilot::kill_child_tree(&mut child) {
                break status;
            }
            return Err(ProviderError::Timeout);
        }
        thread::sleep(Duration::from_millis(10));
    };

    let stdout_bytes = stdout_handle
        .join()
        .map_err(|_| ProviderError::ProviderError)?
        .map_err(|_| ProviderError::ProviderError)?;
    let stderr_bytes = stderr_handle
        .join()
        .map_err(|_| ProviderError::ProviderError)?
        .map_err(|_| ProviderError::ProviderError)?;

    Ok(CodexCommandResult {
        exit_success: !timed_out && status.success(),
        exit_code: status.code(),
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        timed_out,
    })
}

#[derive(Clone)]
pub struct CodexConfig {
    command: Option<String>,
    model_id: Option<String>,
    timeout_seconds: u64,
    auth_configured: bool,
}

impl CodexConfig {
    pub fn from_env() -> Self {
        let model_id = first_env(&["V2_CODEX_MODEL_ID"]);
        let timeout_seconds = resolve_timeout_from_env(PROVIDER_ID, model_id.as_deref());
        Self {
            command: first_env(&["V2_CODEX_COMMAND"]),
            model_id,
            timeout_seconds,
            auth_configured: codex_auth_configured(),
        }
    }

    pub fn from_env_with_model(model_id: &str) -> Self {
        let resolved_model = if model_id.trim().is_empty() {
            first_env(&["V2_CODEX_MODEL_ID"]).or_else(|| Some(TARGET_MODEL_ID.to_string()))
        } else {
            Some(model_id.trim().to_string())
        };
        let command = first_env(&["V2_CODEX_COMMAND"]).or_else(|| {
            super::cli_agents::find_executable_in_path(&["codex.exe", "codex.cmd", "codex"])
        });
        let timeout_seconds = resolve_timeout_from_env(PROVIDER_ID, resolved_model.as_deref());
        Self {
            command,
            model_id: resolved_model,
            timeout_seconds,
            auth_configured: codex_auth_configured(),
        }
    }

    pub fn for_test(command: Option<String>, model_id: Option<String>) -> Self {
        let timeout_seconds = TimeoutPolicy::default().resolve(
            PROVIDER_ID,
            model_id.as_deref(),
            &TimeoutOverrides::default(),
        );
        Self {
            command,
            model_id,
            timeout_seconds,
            auth_configured: true,
        }
    }

    pub fn with_timeout_seconds(mut self, timeout_seconds: u64) -> Self {
        self.timeout_seconds = timeout_seconds.max(1);
        self
    }

    pub fn timeout_seconds(&self) -> u64 {
        self.timeout_seconds
    }
}

pub struct CodexAdapter<R: CodexRunner = ProcessRunner> {
    config: CodexConfig,
    runner: R,
}

pub type CodexExecAdapter<R = ProcessRunner> = CodexAdapter<R>;

impl CodexAdapter<ProcessRunner> {
    pub fn from_env() -> Self {
        Self {
            config: CodexConfig::from_env(),
            runner: ProcessRunner,
        }
    }

    pub fn from_env_with_model(model_id: &str) -> Self {
        Self {
            config: CodexConfig::from_env_with_model(model_id),
            runner: ProcessRunner,
        }
    }
}

impl<R: CodexRunner> CodexAdapter<R> {
    pub fn with_runner(config: CodexConfig, runner: R) -> Self {
        Self { config, runner }
    }

    fn configured_model_id(&self) -> Option<&str> {
        self.config.model_id.as_deref()
    }

    fn blocked_for_readiness(&self, requested_model_id: &str, started: Instant) -> ModelResponse {
        let readiness = self.readiness();
        blocked_response(
            self.provider_id(),
            requested_model_id,
            readiness
                .error_type
                .unwrap_or(ProviderError::MissingConfiguration),
            readiness.message.as_deref().unwrap_or("Codex is not ready"),
            started.elapsed().as_millis(),
        )
    }
}

impl<R: CodexRunner> ModelProvider for CodexAdapter<R> {
    fn provider_id(&self) -> &str {
        PROVIDER_ID
    }

    fn model_id(&self) -> Option<&str> {
        self.configured_model_id()
    }

    fn capability(&self) -> ProviderCapability {
        ProviderCapability {
            supports_structured_json: true,
            supports_tools: true,
            transport: "codex_exec".to_string(),
        }
    }

    fn readiness(&self) -> Readiness {
        let reported_model_id = self.model_id().unwrap_or(TARGET_MODEL_ID);
        let Some(command) = self.config.command.as_deref() else {
            return blocked_readiness(
                self.provider_id(),
                DISPLAY_NAME,
                Some(reported_model_id),
                ProviderError::MissingConfiguration,
                "V2_CODEX_COMMAND is not configured",
            );
        };
        if command.trim().is_empty() {
            return blocked_readiness(
                self.provider_id(),
                DISPLAY_NAME,
                Some(reported_model_id),
                ProviderError::MissingConfiguration,
                "V2_CODEX_COMMAND is empty",
            );
        }
        let Some(model_id) = self.model_id() else {
            return blocked_readiness(
                self.provider_id(),
                DISPLAY_NAME,
                Some(TARGET_MODEL_ID),
                ProviderError::MissingConfiguration,
                "V2_CODEX_MODEL_ID is not configured",
            );
        };
        if !self.config.auth_configured {
            return blocked_readiness(
                self.provider_id(),
                DISPLAY_NAME,
                Some(model_id),
                ProviderError::MissingConfiguration,
                "Codex authentication is not configured",
            );
        }
        ready_readiness(self.provider_id(), DISPLAY_NAME, Some(model_id))
    }

    fn complete(&self, request: &ModelRequest) -> ModelResponse {
        let started = Instant::now();
        if request.provider_id != self.provider_id() {
            return failed_response(
                self.provider_id(),
                &request.model_id,
                ProviderError::InvalidResponse,
                "request provider does not match Codex adapter",
                started.elapsed().as_millis(),
            );
        }
        let Some(model_id) = self.model_id() else {
            return self.blocked_for_readiness(&request.model_id, started);
        };
        if request.model_id != model_id {
            return failed_response(
                self.provider_id(),
                &request.model_id,
                ProviderError::ModelNotFound,
                "requested model does not match the configured Codex model",
                started.elapsed().as_millis(),
            );
        }
        if self.readiness().status != super::ReadinessStatus::Ready {
            return self.blocked_for_readiness(&request.model_id, started);
        }

        let isolated_dir = if request.execution_mode == ExecutionMode::CouncilReview {
            match IsolatedWorkingDir::create() {
                Ok(dir) => Some(dir),
                Err(_) => {
                    return failed_response(
                        self.provider_id(),
                        &request.model_id,
                        ProviderError::ToolUnavailable,
                        "failed to create isolated empty working directory for Council review",
                        started.elapsed().as_millis(),
                    );
                }
            }
        } else {
            None
        };
        let worker_dir = if matches!(
            request.execution_mode,
            ExecutionMode::WorkerRun | ExecutionMode::WorkerExecution
        ) {
            request
                .metadata
                .get("working_dir")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
        } else {
            None
        };
        let working_dir = isolated_dir
            .as_ref()
            .map(IsolatedWorkingDir::path)
            .or(worker_dir.as_deref());

        let prompt = format!("{}\n\n{}", request.system_prompt, request.user_prompt);
        let args =
            build_codex_args_for_mode(model_id, &prompt, request.execution_mode, working_dir);
        let command_name = self.config.command.as_deref().unwrap_or_default();
        let timeout_seconds = if request.timeout_seconds == 0 {
            self.config.timeout_seconds
        } else {
            request.timeout_seconds
        };
        let live_stream_key = request
            .metadata
            .get(crate::providers::cli_agents::LIVE_STREAM_KEY_METADATA_KEY)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let result = match self.runner.run_with_stream(
            command_name,
            &args,
            &allowlisted_environment(),
            working_dir,
            Duration::from_secs(timeout_seconds.max(1)),
            live_stream_key,
        ) {
            Ok(result) => result,
            Err(error) => {
                let mut response = failed_response(
                    self.provider_id(),
                    &request.model_id,
                    error,
                    "Codex command could not be started",
                    started.elapsed().as_millis(),
                );
                response.diagnostic = Some(SubprocessDiagnostic {
                    command_basename: command_basename(command_name),
                    exit_code: None,
                    timed_out: false,
                    stderr_summary: None,
                    stdout_summary: None,
                });
                return response;
            }
        };
        if result.timed_out {
            let mut response = failed_response(
                self.provider_id(),
                &request.model_id,
                ProviderError::Timeout,
                "Codex command timed out",
                started.elapsed().as_millis(),
            );
            attach_partial_metadata(&mut response, &result.stdout);
            response.diagnostic = Some(build_diagnostic(command_name, &result));
            return response;
        }
        if !result.exit_success {
            let (error, message) = classify_process_error(&result.stdout, &result.stderr);
            let mut response = failed_response(
                self.provider_id(),
                &request.model_id,
                error,
                message,
                started.elapsed().as_millis(),
            );
            attach_partial_metadata(&mut response, &result.stdout);
            response.diagnostic = Some(build_diagnostic(command_name, &result));
            return response;
        }
        if result.stdout.trim().is_empty() {
            return failed_response(
                self.provider_id(),
                &request.model_id,
                ProviderError::InvalidResponse,
                "Codex stdout was empty",
                started.elapsed().as_millis(),
            );
        }
        let parsed = match parse_codex_stdout(&result.stdout) {
            Ok(parsed) => parsed,
            Err(error) => {
                return failed_response(
                    self.provider_id(),
                    &request.model_id,
                    error,
                    "Codex stdout contained invalid or empty output",
                    started.elapsed().as_millis(),
                );
            }
        };
        if parsed.text.trim().is_empty() {
            return failed_response(
                self.provider_id(),
                &request.model_id,
                ProviderError::InvalidResponse,
                "Codex assistant output was empty",
                started.elapsed().as_millis(),
            );
        }
        success_response(
            self.provider_id(),
            &request.model_id,
            parsed.observed_model_id,
            parsed.text,
            parsed.structured_json,
            parsed.request_id,
            parsed.usage,
            started.elapsed().as_millis(),
        )
    }
}

pub fn allowlisted_environment() -> HashMap<String, String> {
    CODEX_ENV_ALLOWLIST
        .iter()
        .filter_map(|name| {
            std::env::var(name)
                .ok()
                .map(|value| ((*name).to_string(), value))
        })
        .collect()
}

fn build_diagnostic(command_name: &str, result: &CodexCommandResult) -> SubprocessDiagnostic {
    SubprocessDiagnostic {
        command_basename: command_basename(command_name),
        exit_code: result.exit_code,
        timed_out: result.timed_out,
        stderr_summary: redact_diagnostic_text(&result.stderr),
        stdout_summary: redact_diagnostic_text(&result.stdout),
    }
}

fn attach_partial_metadata(response: &mut ModelResponse, stdout: &str) {
    let mut request_id: Option<String> = None;
    let mut observed_model_id: Option<String> = None;
    for line in stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if request_id.is_none() {
            request_id = value
                .get("thread_id")
                .or_else(|| value.get("request_id"))
                .or_else(|| value.get("id"))
                .and_then(Value::as_str)
                .and_then(redact_diagnostic_text);
        }
        if observed_model_id.is_none() {
            observed_model_id = value
                .get("model")
                .and_then(Value::as_str)
                .and_then(redact_diagnostic_text);
        }
    }
    if response.request_id.is_none() {
        response.request_id = request_id;
    }
    if let Some(observed) = observed_model_id {
        let normalized =
            normalize_exact_observed_model(&response.requested_model_id, Some(&observed));
        response.observed_model_id = Some(observed);
        response.normalized_observed_model_id = normalized.normalized_observed_model_id;
        response.served_upstream = normalized.served_upstream;
        response.model_identity_status = normalized.model_identity_status;
        response.model_drift = normalized.model_drift;
    }
}

fn codex_auth_configured() -> bool {
    if first_env(&["OPENAI_API_KEY", "CODEX_API_KEY"]).is_some() {
        return true;
    }
    if let Some(codex_home) = first_env(&["CODEX_HOME"]) {
        if Path::new(&codex_home).exists() {
            return true;
        }
    }
    first_env(&["USERPROFILE", "HOME"])
        .map(|profile| Path::new(&profile).join(".codex").exists())
        .unwrap_or(false)
}

fn classify_process_error(stdout: &str, stderr: &str) -> (ProviderError, &'static str) {
    let structured_errors = extract_structured_error_text(stdout);
    let combined = format!("{stderr}\n{structured_errors}").to_ascii_lowercase();
    if combined.contains("model_not_found")
        || combined.contains("model not found")
        || combined.contains("model-not-found")
        || combined.contains("model_not_in_accessible_catalog")
    {
        return (ProviderError::ModelNotFound, "provider model was not found");
    }
    if combined.contains("401")
        || combined.contains("authentication")
        || combined.contains("unauthorized")
    {
        return (
            ProviderError::AuthenticationFailed,
            "provider authentication failed",
        );
    }
    if combined.contains("403")
        || combined.contains("permission denied")
        || combined.contains("forbidden")
    {
        return (
            ProviderError::PermissionDenied,
            "provider permission was denied",
        );
    }
    (
        ProviderError::ProviderError,
        "Codex command returned a non-zero exit status",
    )
}

fn extract_structured_error_text(stdout: &str) -> String {
    let mut parts = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(object) = value.as_object() else {
            continue;
        };
        let is_error_event = object
            .get("type")
            .and_then(Value::as_str)
            .map(|value| {
                let lower = value.to_ascii_lowercase();
                lower.contains("error") || lower.contains("failed")
            })
            .unwrap_or(false);
        if let Some(error_value) = object.get("error") {
            parts.push(error_value.to_string());
        } else if is_error_event {
            if let Some(code) = object.get("code").and_then(Value::as_str) {
                parts.push(code.to_string());
            }
            if let Some(message) = object.get("message").and_then(Value::as_str) {
                parts.push(message.to_string());
            }
        }
    }
    parts.join("\n")
}

#[derive(Default)]
struct ParsedCodexOutput {
    text: String,
    observed_model_id: Option<String>,
    request_id: Option<String>,
    structured_json: Option<Value>,
    usage: Option<Usage>,
}

fn parse_codex_stdout(stdout: &str) -> Result<ParsedCodexOutput, ProviderError> {
    if stdout.trim().is_empty() {
        return Err(ProviderError::InvalidResponse);
    }

    let mut parsed = ParsedCodexOutput::default();
    let mut parsed_any_line = false;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let value =
            serde_json::from_str::<Value>(trimmed).map_err(|_| ProviderError::InvalidResponse)?;
        if !value.is_object() {
            return Err(ProviderError::InvalidResponse);
        }
        parsed_any_line = true;
        if parsed.observed_model_id.is_none() {
            parsed.observed_model_id = value
                .get("model_id")
                .or_else(|| value.get("model"))
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        if parsed.request_id.is_none() {
            parsed.request_id = value
                .get("id")
                .or_else(|| value.get("thread_id"))
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        if parsed.structured_json.is_none() {
            parsed.structured_json = value.get("structured_json").cloned();
        }
        if let Some(usage) = Usage::from_json_value(&value) {
            parsed.usage = Some(usage);
        }
        if let Some(text) = codex_text(&value) {
            if !parsed.text.is_empty() {
                parsed.text.push('\n');
            }
            parsed.text.push_str(&text);
        }
    }
    if !parsed_any_line || parsed.text.trim().is_empty() {
        return Err(ProviderError::InvalidResponse);
    }
    Ok(parsed)
}

fn codex_text(value: &Value) -> Option<String> {
    let object = value.as_object()?;
    if let Some(item) = object.get("item").and_then(Value::as_object) {
        let item_type = item.get("type").and_then(Value::as_str).unwrap_or_default();
        if item_type == "agent_message" {
            for key in ["text", "content", "output_text"] {
                if let Some(candidate) = item.get(key) {
                    if let Some(text) = text_value(candidate) {
                        if !text.trim().is_empty() {
                            return Some(text);
                        }
                    }
                }
            }
        }
        return None;
    }
    for key in ["output_text", "text", "content", "delta", "message"] {
        if let Some(candidate) = object.get(key) {
            if let Some(text) = text_value(candidate) {
                if !text.trim().is_empty() {
                    return Some(text);
                }
            }
        }
    }
    None
}

fn text_value(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_string());
    }
    if let Some(values) = value.as_array() {
        let text = values
            .iter()
            .filter_map(text_value)
            .collect::<Vec<_>>()
            .join("");
        return (!text.is_empty()).then_some(text);
    }
    if let Some(object) = value.as_object() {
        for key in ["text", "content", "output_text", "delta"] {
            if let Some(candidate) = object.get(key) {
                if let Some(text) = text_value(candidate) {
                    return Some(text);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ModelProvider, ModelRequest, ModelResponseStatus};
    use serde_json::json;

    #[derive(Clone)]
    struct FakeRunner {
        result: Result<CodexCommandResult, ProviderError>,
    }

    impl CodexRunner for FakeRunner {
        fn run(
            &self,
            _command: &str,
            _args: &[String],
            environment: &HashMap<String, String>,
            _working_dir: Option<&Path>,
            _timeout: Duration,
        ) -> Result<CodexCommandResult, ProviderError> {
            assert!(environment
                .keys()
                .all(|key| CODEX_ENV_ALLOWLIST.contains(&key.as_str())));
            self.result.clone()
        }
    }

    fn request() -> ModelRequest {
        ModelRequest {
            provider_id: PROVIDER_ID.to_string(),
            model_id: TARGET_MODEL_ID.to_string(),
            system_prompt: "system".to_string(),
            user_prompt: "user".to_string(),
            frozen_packet_hash: "packet-hash".to_string(),
            timeout_seconds: 1,
            execution_mode: ExecutionMode::WorkerRun,
            metadata: json!({}),
        }
    }

    fn adapter(result: Result<CodexCommandResult, ProviderError>) -> CodexAdapter<FakeRunner> {
        CodexAdapter::with_runner(
            CodexConfig::for_test(
                Some(r"C:\Tools\codex.cmd".to_string()),
                Some(TARGET_MODEL_ID.to_string()),
            ),
            FakeRunner { result },
        )
    }

    fn cmd_result(
        exit_success: bool,
        exit_code: Option<i32>,
        stdout: &str,
        stderr: &str,
        timed_out: bool,
    ) -> CodexCommandResult {
        CodexCommandResult {
            exit_success,
            exit_code,
            stdout: stdout.to_string(),
            stderr: stderr.to_string(),
            timed_out,
        }
    }

    #[test]
    fn build_codex_args_places_approval_before_exec_and_preserves_gpt_6_1_sol() {
        let args = build_codex_args(TARGET_MODEL_ID, "Reply with exactly OK.");
        assert_eq!(
            args,
            vec![
                "--ask-for-approval",
                "never",
                "exec",
                "--json",
                "--ephemeral",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                "--model",
                "gpt-6.1-sol",
                "Reply with exactly OK.",
            ]
        );
    }

    #[test]
    fn missing_configuration_blocks_readiness() {
        let adapter = CodexAdapter::with_runner(
            CodexConfig::for_test(None, None),
            FakeRunner {
                result: Ok(cmd_result(true, Some(0), "", "", false)),
            },
        );
        let readiness = adapter.readiness();
        assert_eq!(readiness.provider_id, "openai-codex");
        assert_eq!(readiness.requested_model_id.as_deref(), Some("gpt-6.1-sol"));
        assert_eq!(readiness.observed_model_id, None);
        assert_eq!(readiness.status, super::super::ReadinessStatus::Blocked);
        assert_eq!(
            readiness.error_type,
            Some(ProviderError::MissingConfiguration)
        );
    }

    #[test]
    fn empty_stdout_is_invalid_response() {
        let response = adapter(Ok(cmd_result(true, Some(0), "", "", false))).complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Failed);
        assert_eq!(response.error_type, Some(ProviderError::InvalidResponse));
    }

    #[test]
    fn non_zero_exit_is_provider_error_with_redacted_diagnostic() {
        let response = adapter(Ok(cmd_result(
            false,
            Some(2),
            r#"{"type":"reasoning","reasoning":"hidden thought"}"#,
            "Authorization: Bearer sk-secret123456789\nerror: unexpected flag --bad",
            false,
        )))
        .complete(&request());
        assert_eq!(response.error_type, Some(ProviderError::ProviderError));
        let diagnostic = response.diagnostic.as_ref().expect("diagnostic summary");
        assert_eq!(diagnostic.command_basename, "codex.cmd");
        assert_eq!(diagnostic.exit_code, Some(2));
        assert!(!diagnostic.timed_out);
        assert_eq!(diagnostic.stdout_summary, None);
        let stderr = diagnostic.stderr_summary.as_deref().unwrap_or_default();
        assert!(stderr.contains("unexpected flag --bad"));
        assert!(!stderr.contains("sk-secret123456789"));
        assert!(!stderr.contains("hidden thought"));
    }

    #[test]
    fn timeout_is_normalized() {
        let response = adapter(Ok(cmd_result(false, None, "", "", true))).complete(&request());
        assert_eq!(response.error_type, Some(ProviderError::Timeout));
        let diagnostic = response.diagnostic.as_ref().expect("timeout diagnostic");
        assert!(diagnostic.timed_out);
        assert_eq!(diagnostic.command_basename, "codex.cmd");
    }

    #[test]
    fn structured_codex_output_is_parsed_and_secret_is_not_returned() {
        let response = adapter(Ok(cmd_result(
            true,
            Some(0),
            r#"{"type":"message","model":"gpt-6.1-sol","id":"req-1","content":"ok"}"#,
            "Bearer secret-value",
            false,
        )))
        .complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Succeeded);
        assert_eq!(response.text, "ok");
        assert_eq!(response.request_id.as_deref(), Some("req-1"));
        assert_eq!(response.diagnostic, None);
        assert!(!serde_json::to_string(&response)
            .expect("response json")
            .contains("secret-value"));
    }

    #[test]
    fn allowlist_excludes_unrelated_environment_values() {
        let environment = allowlisted_environment();
        assert!(environment
            .keys()
            .all(|key| CODEX_ENV_ALLOWLIST.contains(&key.as_str())));
        assert!(!environment.contains_key("V2_INFERHUB_API_KEY"));
        assert!(!environment.contains_key("DSH_INFERHUB_API_KEY"));
    }

    #[test]
    fn exit_success_with_authentication_text_succeeds() {
        let response = adapter(Ok(cmd_result(
            true,
            Some(0),
            r#"{"type":"message","model":"gpt-6.1-sol","id":"req-auth","content":"Check HTTP 401 authentication and 403 permission denied handlers."}"#,
            "",
            false,
        )))
        .complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Succeeded);
        assert_eq!(response.error_type, None);
        assert!(response.text.contains("authentication"));
    }

    #[test]
    fn exit_success_with_model_not_found_text_succeeds() {
        let response = adapter(Ok(cmd_result(
            true,
            Some(0),
            r#"{"type":"message","model":"gpt-6.1-sol","id":"req-mnf","content":"Document the model not found error path."}"#,
            "",
            false,
        )))
        .complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Succeeded);
        assert_eq!(response.error_type, None);
        assert!(response.text.contains("model not found"));
    }

    #[test]
    fn exit_failure_with_auth_stderr_is_authentication_failed() {
        let response = adapter(Ok(cmd_result(
            false,
            Some(1),
            "",
            "HTTP 401 authentication failed",
            false,
        )))
        .complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Failed);
        assert_eq!(
            response.error_type,
            Some(ProviderError::AuthenticationFailed)
        );
    }

    #[test]
    fn exit_failure_with_model_not_found_stderr_is_model_not_found() {
        let response = adapter(Ok(cmd_result(
            false,
            Some(1),
            "",
            "error: model not found",
            false,
        )))
        .complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Failed);
        assert_eq!(response.error_type, Some(ProviderError::ModelNotFound));
    }

    #[test]
    fn jsonl_mode_succeeds_when_all_lines_are_valid_json() {
        let stdout = concat!(
            r#"{"type":"response.started","model":"gpt-6.1-sol","id":"req-2"}"#,
            "\n",
            r#"{"type":"message","content":"line one"}"#,
            "\n",
            r#"{"type":"message","content":"line two"}"#
        );
        let response =
            adapter(Ok(cmd_result(true, Some(0), stdout, "", false))).complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Succeeded);
        assert_eq!(response.text, "line one\nline two");
        assert_eq!(response.request_id.as_deref(), Some("req-2"));
    }

    #[test]
    fn jsonl_mode_rejects_malformed_json_line() {
        let stdout = concat!(
            r#"{"type":"message","model":"gpt-6.1-sol","id":"req-3","content":"valid line"}"#,
            "\n",
            r#"{"type":"message","content":"broken"#
        );
        let response =
            adapter(Ok(cmd_result(true, Some(0), stdout, "", false))).complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Failed);
        assert_eq!(response.error_type, Some(ProviderError::InvalidResponse));
    }

    #[test]
    fn newer_codex_models_pass_readiness() {
        for model in ["gpt-6.2-sol", "gpt-6.3-astra"] {
            let adapter = CodexAdapter::with_runner(
                CodexConfig::for_test(Some("codex".to_string()), Some(model.to_string())),
                FakeRunner {
                    result: Ok(cmd_result(true, Some(0), "", "", false)),
                },
            );
            let readiness = adapter.readiness();
            assert_eq!(readiness.status, super::super::ReadinessStatus::Ready);
            assert_eq!(readiness.requested_model_id.as_deref(), Some(model));
        }
    }

    #[test]
    fn distinguishes_direct_cli_catalog_failure_from_adapter_transport_failure() {
        let cli_catalog_failure = CodexExecAdapter::with_runner(
            CodexConfig::for_test(
                Some(r"C:\Tools\codex.cmd".to_string()),
                Some(TARGET_MODEL_ID.to_string()),
            ),
            FakeRunner {
                result: Ok(cmd_result(
                    false,
                    Some(1),
                    r#"{"type":"turn.failed","error":{"message":"{\"status\":400,\"error\":{\"code\":\"model_not_found\",\"subreason\":\"model_not_in_accessible_catalog\"}}"}}"#,
                    "",
                    false,
                )),
            },
        )
        .complete(&request());
        assert_eq!(cli_catalog_failure.status, ModelResponseStatus::Failed);
        assert_eq!(
            cli_catalog_failure.error_type,
            Some(ProviderError::ModelNotFound)
        );
        assert_eq!(cli_catalog_failure.requested_model_id, "gpt-6.1-sol");
        assert_eq!(
            cli_catalog_failure
                .diagnostic
                .as_ref()
                .and_then(|d| d.exit_code),
            Some(1)
        );

        let adapter_start_failure = CodexExecAdapter::with_runner(
            CodexConfig::for_test(
                Some(r"C:\Tools\codex.cmd".to_string()),
                Some(TARGET_MODEL_ID.to_string()),
            ),
            FakeRunner {
                result: Err(ProviderError::ToolUnavailable),
            },
        )
        .complete(&request());
        assert_eq!(adapter_start_failure.status, ModelResponseStatus::Failed);
        assert_eq!(
            adapter_start_failure.error_type,
            Some(ProviderError::ToolUnavailable)
        );
        assert_eq!(adapter_start_failure.requested_model_id, "gpt-6.1-sol");
        assert_eq!(
            adapter_start_failure
                .diagnostic
                .as_ref()
                .and_then(|d| d.exit_code),
            None
        );
    }

    #[test]
    fn parses_codex_0171_agent_message_item_and_skips_reasoning_item() {
        let stdout = concat!(
            r#"{"type":"thread.started","thread_id":"thr-0171"}"#,
            "\n",
            r#"{"type":"turn.started"}"#,
            "\n",
            r#"{"type":"item.completed","item":{"id":"item_r","type":"reasoning","text":"hidden reasoning"}}"#,
            "\n",
            r#"{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"OK"}}"#,
            "\n",
            r#"{"type":"turn.completed","usage":{"input_tokens":12,"output_tokens":2,"reasoning_tokens":10,"total_tokens":24}}"#
        );
        let response =
            adapter(Ok(cmd_result(true, Some(0), stdout, "", false))).complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Succeeded);
        assert_eq!(
            response.model_identity_status,
            super::super::ModelIdentityStatus::Unobserved
        );
        assert_eq!(response.model_drift, None);
        assert_eq!(response.observed_model_id, None);
        assert_eq!(response.text, "OK");
        assert!(!response.text.contains("hidden reasoning"));
        assert_eq!(response.request_id.as_deref(), Some("thr-0171"));
        let usage = response.usage.expect("turn usage");
        assert_eq!(usage.prompt_tokens, Some(12));
        assert_eq!(usage.completion_tokens, Some(2));
        assert_eq!(usage.reasoning_tokens, Some(10));
        assert_eq!(usage.total_tokens, Some(24));
        assert_eq!(usage.unattributed_tokens, Some(0));
    }

    #[test]
    fn records_codex_model_drift() {
        let response = adapter(Ok(cmd_result(
            true,
            Some(0),
            r#"{"type":"message","model":"gpt-other","id":"req-drift","content":"ok"}"#,
            "",
            false,
        )))
        .complete(&request());
        assert_eq!(response.status, ModelResponseStatus::Drift);
        assert_eq!(
            response.model_identity_status,
            super::super::ModelIdentityStatus::Mismatch
        );
        assert_eq!(response.model_drift, Some(true));
        assert_eq!(response.observed_model_id.as_deref(), Some("gpt-other"));
    }

    #[test]
    fn process_runner_drains_large_stdout_and_stderr_without_deadlock() {
        let env = allowlisted_environment();
        let runner = ProcessRunner;
        let payload = "X".repeat(120);
        #[cfg(windows)]
        let (command, args) = (
            "cmd",
            vec![
                "/C".to_string(),
                format!("for /L %i in (1,1,600) do @(echo O{payload} & echo E{payload} 1>&2)"),
            ],
        );
        #[cfg(not(windows))]
        let (command, args) = (
            "sh",
            vec![
                "-c".to_string(),
                format!(
                    "i=0; while [ $i -lt 600 ]; do printf 'O{payload}\\n'; printf 'E{payload}\\n' >&2; i=$((i+1)); done"
                ),
            ],
        );
        let result = runner
            .run(command, &args, &env, None, Duration::from_secs(10))
            .expect("large output subprocess");
        assert!(result.exit_success);
        assert!(!result.timed_out);
        assert!(result.stdout.len() > 65_536);
        assert!(result.stderr.len() > 65_536);
    }

    #[test]
    fn process_runner_kills_timed_out_subprocess() {
        let env = allowlisted_environment();
        let runner = ProcessRunner;
        #[cfg(windows)]
        let (command, args) = (
            "ping",
            vec!["-n".to_string(), "10".to_string(), "127.0.0.1".to_string()],
        );
        #[cfg(not(windows))]
        let (command, args) = ("sleep", vec!["10".to_string()]);
        let result = runner
            .run(command, &args, &env, None, Duration::from_millis(150))
            .expect("timed out subprocess");
        assert!(result.timed_out);
        assert!(!result.exit_success);
    }

    #[test]
    fn council_review_mode_uses_isolated_empty_working_dir_while_worker_mode_keeps_workspace() {
        use std::sync::{Arc, Mutex};

        #[derive(Clone, Default)]
        struct CaptureRunner {
            captured_args: Arc<Mutex<Vec<Vec<String>>>>,
            captured_dirs: Arc<Mutex<Vec<Option<PathBuf>>>>,
            dir_was_empty: Arc<Mutex<Vec<bool>>>,
        }

        impl CodexRunner for CaptureRunner {
            fn run(
                &self,
                _command: &str,
                args: &[String],
                _environment: &HashMap<String, String>,
                working_dir: Option<&Path>,
                _timeout: Duration,
            ) -> Result<CodexCommandResult, ProviderError> {
                self.captured_args
                    .lock()
                    .expect("args lock")
                    .push(args.to_vec());
                self.captured_dirs
                    .lock()
                    .expect("dirs lock")
                    .push(working_dir.map(Path::to_path_buf));
                if let Some(dir) = working_dir {
                    let is_empty = fs::read_dir(dir)
                        .expect("read isolated dir")
                        .next()
                        .is_none();
                    self.dir_was_empty
                        .lock()
                        .expect("empty lock")
                        .push(is_empty);
                }
                Ok(cmd_result(
                    true,
                    Some(0),
                    r#"{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"OK"}}"#,
                    "",
                    false,
                ))
            }
        }

        let runner = CaptureRunner::default();
        let adapter = CodexAdapter::with_runner(
            CodexConfig::for_test(
                Some(r"C:\Tools\codex.exe".to_string()),
                Some(TARGET_MODEL_ID.to_string()),
            ),
            runner.clone(),
        );

        let mut council_req = request();
        council_req.execution_mode = ExecutionMode::CouncilReview;
        let council_resp = adapter.complete(&council_req);
        assert_eq!(council_resp.status, ModelResponseStatus::Succeeded);

        let mut worker_req = request();
        worker_req.execution_mode = ExecutionMode::WorkerRun;
        let worker_resp = adapter.complete(&worker_req);
        assert_eq!(worker_resp.status, ModelResponseStatus::Succeeded);

        let dirs = runner.captured_dirs.lock().expect("dirs lock");
        let args = runner.captured_args.lock().expect("args lock");
        let empties = runner.dir_was_empty.lock().expect("empty lock");

        // CouncilReview runs in a freshly created empty temp dir with --cd, --skip-git-repo-check, --sandbox read-only.
        let council_dir = dirs[0].as_ref().expect("council isolated working dir");
        assert_ne!(
            council_dir,
            &std::env::current_dir().expect("current workspace dir")
        );
        assert!(
            empties[0],
            "council isolated working directory must be empty"
        );
        assert!(
            !council_dir.exists(),
            "isolated temp dir should be cleaned up after completion"
        );
        let cd_pos = args[0]
            .iter()
            .position(|arg| arg == "--cd")
            .expect("council args must pass --cd");
        assert_eq!(args[0][cd_pos + 1], council_dir.to_string_lossy());
        assert!(args[0].contains(&"--skip-git-repo-check".to_string()));
        assert!(args[0].contains(&"--sandbox".to_string()));
        assert!(args[0].contains(&"read-only".to_string()));

        // WorkerRun preserves workspace/worktree access path without injecting isolated temp dir.
        assert_eq!(dirs[1], None);
        assert!(!args[1].contains(&"--cd".to_string()));
    }

    #[test]
    fn worker_execution_binds_worktree_while_council_review_ignores_metadata_working_dir() {
        use std::sync::{Arc, Mutex};

        #[derive(Clone, Default)]
        struct CaptureRunner {
            captured_args: Arc<Mutex<Vec<Vec<String>>>>,
            captured_dirs: Arc<Mutex<Vec<Option<PathBuf>>>>,
        }

        impl CodexRunner for CaptureRunner {
            fn run(
                &self,
                _command: &str,
                args: &[String],
                _environment: &HashMap<String, String>,
                working_dir: Option<&Path>,
                _timeout: Duration,
            ) -> Result<CodexCommandResult, ProviderError> {
                self.captured_args
                    .lock()
                    .expect("args lock")
                    .push(args.to_vec());
                self.captured_dirs
                    .lock()
                    .expect("dirs lock")
                    .push(working_dir.map(Path::to_path_buf));
                Ok(cmd_result(
                    true,
                    Some(0),
                    r#"{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"OK"}}"#,
                    "",
                    false,
                ))
            }
        }

        let runner = CaptureRunner::default();
        let adapter = CodexAdapter::with_runner(
            CodexConfig::for_test(
                Some(r"C:\Tools\codex.exe".to_string()),
                Some(TARGET_MODEL_ID.to_string()),
            ),
            runner.clone(),
        );

        let fake_worktree = std::env::temp_dir().join("v2-fake-worker-wt");
        let mut council_req = request();
        council_req.execution_mode = ExecutionMode::CouncilReview;
        council_req.metadata = json!({ "working_dir": fake_worktree.to_string_lossy() });
        assert_eq!(
            adapter.complete(&council_req).status,
            ModelResponseStatus::Succeeded
        );

        let mut worker_req = request();
        worker_req.execution_mode = ExecutionMode::WorkerExecution;
        worker_req.metadata = json!({ "working_dir": fake_worktree.to_string_lossy() });
        assert_eq!(
            adapter.complete(&worker_req).status,
            ModelResponseStatus::Succeeded
        );

        let dirs = runner.captured_dirs.lock().expect("dirs lock");
        let args = runner.captured_args.lock().expect("args lock");
        assert_ne!(dirs[0].as_deref(), Some(fake_worktree.as_path()));
        assert!(args[0].contains(&"read-only".to_string()));
        assert_eq!(dirs[1].as_deref(), Some(fake_worktree.as_path()));
        assert!(args[1].contains(&"workspace-write".to_string()));
    }

    #[test]
    fn timeout_preserves_request_id_without_leaking_raw_reasoning_or_secrets() {
        let stdout = concat!(
            r#"{"type":"thread.started","thread_id":"thr-timeout-audit"}"#,
            "\n",
            r#"{"type":"item.completed","item":{"id":"item_r","type":"reasoning","text":"SECRET_REASONING_NEVER_STORE"}}"#,
            "\n",
            "Authorization: Bearer sk-secret-timeout-999"
        );
        let response = adapter(Ok(cmd_result(
            false,
            None,
            stdout,
            "api_key=stderr_secret_123",
            true,
        )))
        .complete(&request());
        assert_eq!(response.error_type, Some(ProviderError::Timeout));
        assert_eq!(response.request_id.as_deref(), Some("thr-timeout-audit"));
        assert_eq!(response.observed_model_id, None);
        assert_eq!(
            response.model_identity_status,
            super::super::ModelIdentityStatus::Unobserved
        );
        assert_eq!(response.model_drift, None);
        let serialized = serde_json::to_string(&response).expect("serialize response");
        assert!(!serialized.contains("SECRET_REASONING_NEVER_STORE"));
        assert!(!serialized.contains("sk-secret-timeout-999"));
        assert!(!serialized.contains("stderr_secret_123"));
    }
}
