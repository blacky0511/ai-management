#![allow(dead_code)]

use super::codex::{allowlisted_environment, CODEX_ENV_ALLOWLIST};
use super::{
    blocked_readiness, blocked_response, command_basename, failed_response, first_env,
    ready_readiness, redact_diagnostic_text, resolve_timeout_from_env, success_response,
    ModelProvider, ModelRequest, ModelResponse, ModelResponseStatus, ProviderCapability,
    ProviderError, Readiness, ReadinessStatus, SubprocessDiagnostic, TimeoutOverrides,
    TimeoutPolicy, Usage,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const PROVIDER_ID: &str = "openai-codex";
const DISPLAY_NAME: &str = "Codex GPT-6.1 Sol (app-server)";
pub const TARGET_MODEL_ID: &str = "gpt-6.1-sol";
const DEFAULT_LISTEN_URL: &str = "stdio://";

#[derive(Clone)]
pub struct CodexAppServerConfig {
    command: Option<String>,
    endpoint: String,
    model_id: Option<String>,
    oauth_token: Option<String>,
    auth_configured: bool,
    verified_inference: bool,
    timeout_seconds: u64,
}

impl fmt::Debug for CodexAppServerConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CodexAppServerConfig")
            .field("command", &self.command.as_deref().map(command_basename))
            .field("endpoint", &self.endpoint)
            .field("model_id", &self.model_id)
            .field(
                "oauth_token",
                &self.oauth_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("auth_configured", &self.auth_configured)
            .field("verified_inference", &self.verified_inference)
            .field("timeout_seconds", &self.timeout_seconds)
            .finish()
    }
}

impl CodexAppServerConfig {
    pub fn from_env() -> Self {
        let oauth_token = first_env(&["V2_CODEX_OAUTH_TOKEN"]);
        let auth_configured = oauth_token.is_some() || official_codex_auth_configured();
        let model_id = first_env(&["V2_CODEX_MODEL_ID"]);
        let timeout_seconds = resolve_timeout_from_env(PROVIDER_ID, model_id.as_deref());
        Self {
            command: first_env(&["V2_CODEX_APP_SERVER_COMMAND", "V2_CODEX_COMMAND"]),
            endpoint: first_env(&["V2_CODEX_APP_SERVER_ENDPOINT"])
                .unwrap_or_else(|| DEFAULT_LISTEN_URL.to_string()),
            model_id,
            oauth_token,
            auth_configured,
            verified_inference: false,
            timeout_seconds,
        }
    }

    pub fn for_test(
        command: Option<String>,
        model_id: Option<String>,
        auth_configured: bool,
        verified_inference: bool,
    ) -> Self {
        let timeout_seconds = TimeoutPolicy::default().resolve(
            PROVIDER_ID,
            model_id.as_deref(),
            &TimeoutOverrides::default(),
        );
        Self {
            command,
            endpoint: DEFAULT_LISTEN_URL.to_string(),
            model_id,
            oauth_token: None,
            auth_configured,
            verified_inference,
            timeout_seconds,
        }
    }

    pub fn with_oauth_token(mut self, token: Option<String>) -> Self {
        self.auth_configured = self.auth_configured || token.is_some();
        self.oauth_token = token;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppServerExchangeResult {
    pub exit_success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

pub trait AppServerTransport: Send + Sync {
    fn execute_jsonrpc(
        &self,
        command: &str,
        args: &[String],
        environment: &HashMap<String, String>,
        stdin_messages: &[Value],
        timeout: Duration,
    ) -> Result<AppServerExchangeResult, ProviderError>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct StdioAppServerTransport;

impl AppServerTransport for StdioAppServerTransport {
    fn execute_jsonrpc(
        &self,
        command_name: &str,
        args: &[String],
        environment: &HashMap<String, String>,
        stdin_messages: &[Value],
        timeout: Duration,
    ) -> Result<AppServerExchangeResult, ProviderError> {
        let mut command = Command::new(command_name);
        command
            .args(args)
            .env_clear()
            .envs(environment)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|_| ProviderError::ToolUnavailable)?;
        let stdout_handle = spawn_reader(child.stdout.take());
        let stderr_handle = spawn_reader(child.stderr.take());

        if let Some(mut stdin) = child.stdin.take() {
            for message in stdin_messages {
                let line =
                    serde_json::to_string(message).map_err(|_| ProviderError::InvalidResponse)?;
                stdin
                    .write_all(line.as_bytes())
                    .and_then(|_| stdin.write_all(b"\n"))
                    .map_err(|_| ProviderError::ProviderError)?;
            }
            let _ = stdin.flush();
        }

        collect_app_server_child(child, stdout_handle, stderr_handle, timeout)
    }
}

fn spawn_reader<R: Read + Send + 'static>(
    pipe: Option<R>,
) -> thread::JoinHandle<io::Result<Vec<u8>>> {
    thread::spawn(move || -> io::Result<Vec<u8>> {
        let mut buffer = Vec::new();
        if let Some(mut pipe) = pipe {
            pipe.read_to_end(&mut buffer)?;
        }
        Ok(buffer)
    })
}

fn collect_app_server_child(
    mut child: Child,
    stdout_handle: thread::JoinHandle<io::Result<Vec<u8>>>,
    stderr_handle: thread::JoinHandle<io::Result<Vec<u8>>>,
    timeout: Duration,
) -> Result<AppServerExchangeResult, ProviderError> {
    let started = Instant::now();
    let mut timed_out = false;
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
        if started.elapsed() >= timeout {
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

    Ok(AppServerExchangeResult {
        exit_success: !timed_out && status.success(),
        exit_code: status.code(),
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        timed_out,
    })
}

pub struct CodexAppServerAdapter<T: AppServerTransport = StdioAppServerTransport> {
    config: CodexAppServerConfig,
    transport: T,
}

impl CodexAppServerAdapter<StdioAppServerTransport> {
    pub fn from_env() -> Self {
        Self {
            config: CodexAppServerConfig::from_env(),
            transport: StdioAppServerTransport,
        }
    }
}

impl<T: AppServerTransport> CodexAppServerAdapter<T> {
    pub fn with_transport(config: CodexAppServerConfig, transport: T) -> Self {
        Self { config, transport }
    }

    pub fn build_args(&self) -> Vec<String> {
        vec![
            "app-server".to_string(),
            "--listen".to_string(),
            self.config.endpoint.clone(),
        ]
    }

    pub fn evaluate_readiness_with_evidence(
        &self,
        catalog_models: &[String],
        inference_response: Option<&ModelResponse>,
    ) -> Readiness {
        let base = self.config_readiness_check();
        if base.status == ReadinessStatus::Blocked {
            return base;
        }
        if let Some(response) = inference_response {
            if response.requested_model_id != TARGET_MODEL_ID {
                return blocked_readiness(
                    PROVIDER_ID,
                    DISPLAY_NAME,
                    Some(&response.requested_model_id),
                    ProviderError::ModelNotFound,
                    "requested model is not the fixed gpt-6.1-sol target",
                );
            }
            if response.status == ModelResponseStatus::Succeeded
                && response.model_drift != Some(true)
            {
                return ready_readiness(PROVIDER_ID, DISPLAY_NAME, Some(TARGET_MODEL_ID));
            }
            let error_type = if response.model_drift == Some(true) {
                ProviderError::ModelNotFound
            } else {
                response.error_type.unwrap_or(ProviderError::ProviderError)
            };
            let message = response
                .error_message
                .as_deref()
                .unwrap_or("Codex app-server inference for gpt-6.1-sol did not succeed");
            return blocked_readiness(
                PROVIDER_ID,
                DISPLAY_NAME,
                Some(TARGET_MODEL_ID),
                error_type,
                message,
            );
        }

        let message = if catalog_models.iter().any(|model| model == TARGET_MODEL_ID) {
            "gpt-6.1-sol appears in model/list catalog, but live inference has not succeeded yet"
        } else {
            "gpt-6.1-sol live inference has not been verified on Codex app-server"
        };
        blocked_readiness(
            PROVIDER_ID,
            DISPLAY_NAME,
            Some(TARGET_MODEL_ID),
            ProviderError::MissingConfiguration,
            message,
        )
    }

    fn config_readiness_check(&self) -> Readiness {
        let reported_model_id = self.config.model_id.as_deref().unwrap_or(TARGET_MODEL_ID);
        let Some(command) = self.config.command.as_deref() else {
            return blocked_readiness(
                PROVIDER_ID,
                DISPLAY_NAME,
                Some(reported_model_id),
                ProviderError::MissingConfiguration,
                "V2_CODEX_APP_SERVER_COMMAND or V2_CODEX_COMMAND is not configured",
            );
        };
        if command.trim().is_empty() {
            return blocked_readiness(
                PROVIDER_ID,
                DISPLAY_NAME,
                Some(reported_model_id),
                ProviderError::MissingConfiguration,
                "Codex app-server command is empty",
            );
        }
        let Some(model_id) = self.config.model_id.as_deref() else {
            return blocked_readiness(
                PROVIDER_ID,
                DISPLAY_NAME,
                Some(TARGET_MODEL_ID),
                ProviderError::MissingConfiguration,
                "V2_CODEX_MODEL_ID is not configured",
            );
        };
        if model_id != TARGET_MODEL_ID {
            return blocked_readiness(
                PROVIDER_ID,
                DISPLAY_NAME,
                Some(model_id),
                ProviderError::ModelNotFound,
                "requested model is not the fixed gpt-6.1-sol target",
            );
        }
        if !self.config.auth_configured {
            return blocked_readiness(
                PROVIDER_ID,
                DISPLAY_NAME,
                Some(TARGET_MODEL_ID),
                ProviderError::AuthenticationFailed,
                "Codex app-server authentication is not configured",
            );
        }
        ready_readiness(PROVIDER_ID, DISPLAY_NAME, Some(TARGET_MODEL_ID))
    }

    fn blocked_for_readiness(&self, requested_model_id: &str, started: Instant) -> ModelResponse {
        let readiness = self.config_readiness_check();
        blocked_response(
            PROVIDER_ID,
            requested_model_id,
            readiness
                .error_type
                .unwrap_or(ProviderError::MissingConfiguration),
            readiness
                .message
                .as_deref()
                .unwrap_or("Codex app-server is not ready"),
            started.elapsed().as_millis(),
        )
    }

    fn sanitized_diagnostic(
        &self,
        command_name: &str,
        result: &AppServerExchangeResult,
    ) -> SubprocessDiagnostic {
        let strip_oauth = |text: &str| -> String {
            match self.config.oauth_token.as_deref() {
                Some(token) if !token.trim().is_empty() => text.replace(token.trim(), "[REDACTED]"),
                _ => text.to_string(),
            }
        };
        SubprocessDiagnostic {
            command_basename: command_basename(command_name),
            exit_code: result.exit_code,
            timed_out: result.timed_out,
            stderr_summary: redact_diagnostic_text(&strip_oauth(&result.stderr)),
            stdout_summary: redact_diagnostic_text(&strip_oauth(&result.stdout)),
        }
    }
}

impl<T: AppServerTransport> ModelProvider for CodexAppServerAdapter<T> {
    fn provider_id(&self) -> &str {
        PROVIDER_ID
    }

    fn model_id(&self) -> Option<&str> {
        self.config.model_id.as_deref()
    }

    fn capability(&self) -> ProviderCapability {
        ProviderCapability {
            supports_structured_json: true,
            supports_tools: true,
            transport: "codex_app_server".to_string(),
        }
    }

    fn readiness(&self) -> Readiness {
        let base = self.config_readiness_check();
        if base.status == ReadinessStatus::Blocked {
            return base;
        }
        if !self.config.verified_inference {
            return blocked_readiness(
                PROVIDER_ID,
                DISPLAY_NAME,
                Some(TARGET_MODEL_ID),
                ProviderError::MissingConfiguration,
                "gpt-6.1-sol live inference has not succeeded yet on Codex app-server",
            );
        }
        ready_readiness(PROVIDER_ID, DISPLAY_NAME, Some(TARGET_MODEL_ID))
    }

    fn complete(&self, request: &ModelRequest) -> ModelResponse {
        let started = Instant::now();
        if request.provider_id != PROVIDER_ID {
            return failed_response(
                PROVIDER_ID,
                &request.model_id,
                ProviderError::InvalidResponse,
                "request provider does not match Codex app-server adapter",
                started.elapsed().as_millis(),
            );
        }
        if request.model_id != TARGET_MODEL_ID {
            return failed_response(
                PROVIDER_ID,
                &request.model_id,
                ProviderError::ModelNotFound,
                "requested model is not the fixed gpt-6.1-sol target",
                started.elapsed().as_millis(),
            );
        }
        if self.config_readiness_check().status != ReadinessStatus::Ready {
            return self.blocked_for_readiness(&request.model_id, started);
        }

        let command_name = self.config.command.as_deref().unwrap_or_default();
        let args = self.build_args();
        let messages = build_turn_jsonrpc_messages(request);
        let timeout_seconds = if request.timeout_seconds == 0 {
            self.config.timeout_seconds
        } else {
            request.timeout_seconds
        };
        let env = allowlisted_environment();
        let exchange = match self.transport.execute_jsonrpc(
            command_name,
            &args,
            &env,
            &messages,
            Duration::from_secs(timeout_seconds.max(1)),
        ) {
            Ok(exchange) => exchange,
            Err(error) => {
                let mut response = failed_response(
                    PROVIDER_ID,
                    &request.model_id,
                    error,
                    "Codex app-server could not be started",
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

        if exchange.timed_out {
            let mut response = failed_response(
                PROVIDER_ID,
                &request.model_id,
                ProviderError::Timeout,
                "Codex app-server request timed out",
                started.elapsed().as_millis(),
            );
            response.diagnostic = Some(self.sanitized_diagnostic(command_name, &exchange));
            return response;
        }

        match parse_app_server_events(&exchange.stdout) {
            Ok(parsed) => {
                if parsed.approval_requested {
                    let mut response = failed_response(
                        PROVIDER_ID,
                        &request.model_id,
                        ProviderError::PermissionDenied,
                        "Codex app-server requested tool approval during read-only execution",
                        started.elapsed().as_millis(),
                    );
                    response.diagnostic = Some(self.sanitized_diagnostic(command_name, &exchange));
                    return response;
                }
                if parsed.interrupted {
                    let mut response = failed_response(
                        PROVIDER_ID,
                        &request.model_id,
                        ProviderError::ProviderError,
                        "Codex app-server turn was interrupted",
                        started.elapsed().as_millis(),
                    );
                    response.diagnostic = Some(self.sanitized_diagnostic(command_name, &exchange));
                    return response;
                }
                if let Some((error, message)) = parsed.failure {
                    let mut response = failed_response(
                        PROVIDER_ID,
                        &request.model_id,
                        error,
                        message,
                        started.elapsed().as_millis(),
                    );
                    response.diagnostic = Some(self.sanitized_diagnostic(command_name, &exchange));
                    return response;
                }
                if !exchange.exit_success && !parsed.turn_completed {
                    let (error, message) = classify_app_server_error(&exchange.stderr);
                    let mut response = failed_response(
                        PROVIDER_ID,
                        &request.model_id,
                        error,
                        message,
                        started.elapsed().as_millis(),
                    );
                    response.diagnostic = Some(self.sanitized_diagnostic(command_name, &exchange));
                    return response;
                }
                if !parsed.turn_completed || parsed.text.trim().is_empty() {
                    let mut response = failed_response(
                        PROVIDER_ID,
                        &request.model_id,
                        ProviderError::InvalidResponse,
                        "Codex app-server did not return a completed non-empty turn",
                        started.elapsed().as_millis(),
                    );
                    response.diagnostic = Some(self.sanitized_diagnostic(command_name, &exchange));
                    return response;
                }
                let structured_json = serde_json::from_str::<Value>(parsed.text.trim())
                    .ok()
                    .filter(|value| value.is_object() || value.is_array());
                success_response(
                    PROVIDER_ID,
                    &request.model_id,
                    parsed.observed_model_id,
                    parsed.text,
                    structured_json,
                    parsed.request_id,
                    parsed.usage,
                    started.elapsed().as_millis(),
                )
            }
            Err(error) => {
                let mut response = failed_response(
                    PROVIDER_ID,
                    &request.model_id,
                    error,
                    "Codex app-server returned invalid JSON-RPC output",
                    started.elapsed().as_millis(),
                );
                response.diagnostic = Some(self.sanitized_diagnostic(command_name, &exchange));
                response
            }
        }
    }
}

pub fn build_turn_jsonrpc_messages(request: &ModelRequest) -> Vec<Value> {
    let prompt = format!("{}\n\n{}", request.system_prompt, request.user_prompt);
    vec![
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": {
                    "name": "v2-core",
                    "version": "0.1.0"
                }
            }
        }),
        json!({
            "jsonrpc": "2.0",
            "method": "initialized",
            "params": {}
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "thread/start",
            "params": {
                "model": TARGET_MODEL_ID,
                "approvalPolicy": "never",
                "sandbox": "read-only"
            }
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "turn/start",
            "params": {
                "model": TARGET_MODEL_ID,
                "input": [{ "type": "text", "text": prompt }]
            }
        }),
    ]
}

#[derive(Default)]
struct ParsedAppServerEvents {
    text: String,
    observed_model_id: Option<String>,
    request_id: Option<String>,
    usage: Option<Usage>,
    turn_completed: bool,
    interrupted: bool,
    approval_requested: bool,
    failure: Option<(ProviderError, &'static str)>,
}

fn parse_app_server_events(stdout: &str) -> Result<ParsedAppServerEvents, ProviderError> {
    if stdout.trim().is_empty() {
        return Err(ProviderError::InvalidResponse);
    }
    let mut parsed = ParsedAppServerEvents::default();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let value =
            serde_json::from_str::<Value>(trimmed).map_err(|_| ProviderError::InvalidResponse)?;
        let Some(object) = value.as_object() else {
            return Err(ProviderError::InvalidResponse);
        };

        if let Some(error_obj) = object.get("error") {
            parsed.failure = Some(classify_app_server_error(&error_obj.to_string()));
            continue;
        }

        if let Some(method) = object.get("method").and_then(Value::as_str) {
            let params = object.get("params");
            match method {
                "item/agentMessage/delta" => {
                    if let Some(delta) = params.and_then(|p| p.get("delta")).and_then(Value::as_str)
                    {
                        parsed.text.push_str(delta);
                    }
                }
                "model/rerouted" => {
                    if let Some(to_model) = params
                        .and_then(|p| p.get("toModel").or_else(|| p.get("model")))
                        .and_then(Value::as_str)
                    {
                        parsed.observed_model_id = Some(to_model.to_string());
                    }
                }
                "thread/tokenUsage/updated" => {
                    if let Some(p) = params {
                        parsed.usage = Usage::from_json_value(p).or(parsed.usage);
                    }
                }
                "item/commandExecution/requestApproval"
                | "item/fileChange/requestApproval"
                | "item/permissions/requestApproval"
                | "execCommandApproval"
                | "applyPatchApproval" => {
                    parsed.approval_requested = true;
                }
                "turn/completed" => {
                    let status = params
                        .and_then(|p| {
                            p.get("turn")
                                .and_then(|t| t.get("status"))
                                .or_else(|| p.get("status"))
                        })
                        .and_then(Value::as_str)
                        .unwrap_or("completed");
                    match status {
                        "completed" => parsed.turn_completed = true,
                        "interrupted" => parsed.interrupted = true,
                        "failed" => {
                            let err_text = params.map(Value::to_string).unwrap_or_default();
                            parsed.failure = Some(classify_app_server_error(&err_text));
                        }
                        _ => {}
                    }
                    if let Some(model) = params
                        .and_then(|p| {
                            p.get("model")
                                .or_else(|| p.get("turn").and_then(|t| t.get("model")))
                        })
                        .and_then(Value::as_str)
                    {
                        if parsed.observed_model_id.is_none() {
                            parsed.observed_model_id = Some(model.to_string());
                        }
                    }
                    if let Some(turn_id) = params
                        .and_then(|p| {
                            p.get("turn")
                                .and_then(|t| t.get("id"))
                                .or_else(|| p.get("turnId"))
                        })
                        .and_then(Value::as_str)
                    {
                        parsed.request_id = Some(turn_id.to_string());
                    }
                }
                "error" => {
                    let err_text = params.map(Value::to_string).unwrap_or_default();
                    parsed.failure = Some(classify_app_server_error(&err_text));
                }
                _ => {}
            }
        } else if let Some(result) = object.get("result") {
            if parsed.observed_model_id.is_none() {
                parsed.observed_model_id = result
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
            if parsed.request_id.is_none() {
                parsed.request_id = result
                    .get("turn")
                    .and_then(|t| t.get("id"))
                    .or_else(|| result.get("thread").and_then(|t| t.get("id")))
                    .and_then(Value::as_str)
                    .map(str::to_string);
            }
        }
    }
    Ok(parsed)
}

fn classify_app_server_error(text: &str) -> (ProviderError, &'static str) {
    let lower = text.to_ascii_lowercase();
    if lower.contains("model_not_found")
        || lower.contains("model not found")
        || lower.contains("model_not_in_accessible_catalog")
    {
        return (ProviderError::ModelNotFound, "provider model was not found");
    }
    if lower.contains("401") || lower.contains("authentication") || lower.contains("unauthorized") {
        return (
            ProviderError::AuthenticationFailed,
            "provider authentication failed",
        );
    }
    if lower.contains("403") || lower.contains("permission denied") || lower.contains("forbidden") {
        return (
            ProviderError::PermissionDenied,
            "provider permission was denied",
        );
    }
    (
        ProviderError::ProviderError,
        "Codex app-server returned an error",
    )
}

fn official_codex_auth_configured() -> bool {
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

pub fn app_server_allowlist() -> &'static [&'static str] {
    CODEX_ENV_ALLOWLIST
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct FakeAppServerTransport {
        result: Result<AppServerExchangeResult, ProviderError>,
    }

    impl AppServerTransport for FakeAppServerTransport {
        fn execute_jsonrpc(
            &self,
            _command: &str,
            _args: &[String],
            environment: &HashMap<String, String>,
            stdin_messages: &[Value],
            _timeout: Duration,
        ) -> Result<AppServerExchangeResult, ProviderError> {
            assert!(environment
                .keys()
                .all(|key| app_server_allowlist().contains(&key.as_str())));
            assert_eq!(stdin_messages[0]["method"], "initialize");
            assert_eq!(stdin_messages[1]["method"], "initialized");
            assert_eq!(stdin_messages[2]["method"], "thread/start");
            assert_eq!(stdin_messages[2]["params"]["model"], TARGET_MODEL_ID);
            assert_eq!(stdin_messages[3]["method"], "turn/start");
            assert_eq!(stdin_messages[3]["params"]["model"], TARGET_MODEL_ID);
            self.result.clone()
        }
    }

    fn request(model_id: &str) -> ModelRequest {
        ModelRequest {
            provider_id: PROVIDER_ID.to_string(),
            model_id: model_id.to_string(),
            system_prompt: "system".to_string(),
            user_prompt: "Reply with exactly OK.".to_string(),
            frozen_packet_hash: "packet-hash".to_string(),
            timeout_seconds: 5,
            execution_mode: super::super::ExecutionMode::WorkerRun,
            metadata: json!({}),
        }
    }

    fn ready_config() -> CodexAppServerConfig {
        CodexAppServerConfig::for_test(
            Some(r"C:\Tools\codex.cmd".to_string()),
            Some(TARGET_MODEL_ID.to_string()),
            true,
            false,
        )
    }

    #[test]
    fn model_list_alone_never_marks_elvin_ready_until_inference_succeeds() {
        let adapter = CodexAppServerAdapter::with_transport(
            ready_config(),
            FakeAppServerTransport {
                result: Ok(AppServerExchangeResult {
                    exit_success: true,
                    exit_code: Some(0),
                    stdout: concat!(
                        r#"{"jsonrpc":"2.0","id":1,"result":{"userAgent":"codex"}}"#,
                        "\n",
                        r#"{"jsonrpc":"2.0","id":2,"result":{"thread":{"id":"thr-1"},"model":"gpt-6.1-sol"}}"#,
                        "\n",
                        r#"{"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"delta":"OK"}}"#,
                        "\n",
                        r#"{"jsonrpc":"2.0","method":"thread/tokenUsage/updated","params":{"usage":{"prompt_tokens":10,"completion_tokens":2,"reasoning_tokens":18,"total_tokens":30}}}"#,
                        "\n",
                        r#"{"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"turn-1","status":"completed","model":"gpt-6.1-sol"}}}"#
                    )
                    .to_string(),
                    stderr: String::new(),
                    timed_out: false,
                }),
            },
        );

        let catalog_only =
            adapter.evaluate_readiness_with_evidence(&[TARGET_MODEL_ID.to_string()], None);
        assert_eq!(catalog_only.provider_id, "openai-codex");
        assert_eq!(
            catalog_only.requested_model_id.as_deref(),
            Some("gpt-6.1-sol")
        );
        assert_eq!(catalog_only.status, ReadinessStatus::Blocked);
        assert_eq!(
            catalog_only.error_type,
            Some(ProviderError::MissingConfiguration)
        );

        let inference = adapter.complete(&request(TARGET_MODEL_ID));
        assert_eq!(inference.status, ModelResponseStatus::Succeeded);
        assert_eq!(inference.text, "OK");
        assert_eq!(inference.requested_model_id, "gpt-6.1-sol");
        assert_eq!(inference.observed_model_id.as_deref(), Some("gpt-6.1-sol"));
        assert_eq!(
            inference.model_identity_status,
            super::super::ModelIdentityStatus::Verified
        );
        assert_eq!(inference.model_drift, Some(false));
        assert_eq!(
            inference.usage.as_ref().and_then(|u| u.reasoning_tokens),
            Some(18)
        );
        assert_eq!(
            inference.usage.as_ref().and_then(|u| u.total_tokens),
            Some(30)
        );

        let after_inference = adapter
            .evaluate_readiness_with_evidence(&[TARGET_MODEL_ID.to_string()], Some(&inference));
        assert_eq!(after_inference.status, ReadinessStatus::Ready);
        assert_eq!(after_inference.error_type, None);
    }

    #[test]
    fn non_gpt_6_1_sol_is_rejected_without_fallback() {
        let adapter = CodexAppServerAdapter::with_transport(
            ready_config(),
            FakeAppServerTransport {
                result: Err(ProviderError::ProviderError),
            },
        );
        let response = adapter.complete(&request("gpt-6.2-astra"));
        assert_eq!(response.status, ModelResponseStatus::Failed);
        assert_eq!(response.error_type, Some(ProviderError::ModelNotFound));
        assert_eq!(response.requested_model_id, "gpt-6.2-astra");
    }

    #[test]
    fn approval_request_and_interrupted_turn_fail_closed() {
        let approval_adapter = CodexAppServerAdapter::with_transport(
            ready_config(),
            FakeAppServerTransport {
                result: Ok(AppServerExchangeResult {
                    exit_success: true,
                    exit_code: Some(0),
                    stdout: r#"{"jsonrpc":"2.0","id":9,"method":"item/commandExecution/requestApproval","params":{"command":"rm -rf"}}"#.to_string(),
                    stderr: String::new(),
                    timed_out: false,
                }),
            },
        );
        let approval_resp = approval_adapter.complete(&request(TARGET_MODEL_ID));
        assert_eq!(approval_resp.status, ModelResponseStatus::Failed);
        assert_eq!(
            approval_resp.error_type,
            Some(ProviderError::PermissionDenied)
        );

        let interrupted_adapter = CodexAppServerAdapter::with_transport(
            ready_config(),
            FakeAppServerTransport {
                result: Ok(AppServerExchangeResult {
                    exit_success: true,
                    exit_code: Some(0),
                    stdout: r#"{"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"turn-2","status":"interrupted"}}}"#.to_string(),
                    stderr: String::new(),
                    timed_out: false,
                }),
            },
        );
        let interrupted_resp = interrupted_adapter.complete(&request(TARGET_MODEL_ID));
        assert_eq!(interrupted_resp.status, ModelResponseStatus::Failed);
        assert_eq!(
            interrupted_resp.error_type,
            Some(ProviderError::ProviderError)
        );
    }

    #[test]
    fn oauth_token_is_never_logged_in_debug_or_diagnostics() {
        let secret = "oauth-super-secret-token-99999";
        let config = ready_config().with_oauth_token(Some(secret.to_string()));
        let debug = format!("{config:?}");
        assert!(!debug.contains(secret));
        assert!(debug.contains("[REDACTED]"));

        let adapter = CodexAppServerAdapter::with_transport(
            config,
            FakeAppServerTransport {
                result: Ok(AppServerExchangeResult {
                    exit_success: false,
                    exit_code: Some(1),
                    stdout: format!(
                        r#"{{"jsonrpc":"2.0","method":"turn/completed","params":{{"turn":{{"status":"failed","error":{{"message":"401 authentication failed for {secret}"}}}}}}}}"#
                    ),
                    stderr: format!("Authorization: Bearer {secret}"),
                    timed_out: false,
                }),
            },
        );
        let response = adapter.complete(&request(TARGET_MODEL_ID));
        assert_eq!(response.status, ModelResponseStatus::Failed);
        assert_eq!(
            response.error_type,
            Some(ProviderError::AuthenticationFailed)
        );
        let serialized = serde_json::to_string(&response).expect("serialize response");
        assert!(!serialized.contains(secret));

        let readiness = adapter.evaluate_readiness_with_evidence(&[], Some(&response));
        assert_eq!(readiness.status, ReadinessStatus::Blocked);
        assert_eq!(
            readiness.error_type,
            Some(ProviderError::AuthenticationFailed)
        );
        assert!(!serde_json::to_string(&readiness)
            .expect("serialize readiness")
            .contains(secret));
    }

    #[test]
    fn model_rerouted_records_drift_and_blocks_readiness() {
        let adapter = CodexAppServerAdapter::with_transport(
            ready_config(),
            FakeAppServerTransport {
                result: Ok(AppServerExchangeResult {
                    exit_success: true,
                    exit_code: Some(0),
                    stdout: concat!(
                        r#"{"jsonrpc":"2.0","method":"model/rerouted","params":{"toModel":"gpt-6.2-astra"}}"#,
                        "\n",
                        r#"{"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"delta":"OK"}}"#,
                        "\n",
                        r#"{"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"turn-3","status":"completed"}}}"#
                    )
                    .to_string(),
                    stderr: String::new(),
                    timed_out: false,
                }),
            },
        );
        let response = adapter.complete(&request(TARGET_MODEL_ID));
        assert_eq!(response.status, ModelResponseStatus::Drift);
        assert_eq!(
            response.model_identity_status,
            super::super::ModelIdentityStatus::Mismatch
        );
        assert_eq!(response.model_drift, Some(true));
        assert_eq!(response.observed_model_id.as_deref(), Some("gpt-6.2-astra"));

        let readiness = adapter
            .evaluate_readiness_with_evidence(&[TARGET_MODEL_ID.to_string()], Some(&response));
        assert_eq!(readiness.status, ReadinessStatus::Blocked);
        assert_eq!(readiness.error_type, Some(ProviderError::ModelNotFound));
    }
}
