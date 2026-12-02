//! Deterministic, metadata-only model probes.
//!
//! The provider adapter intentionally uses the host `curl` command instead of
//! adding a network crate to this first Rust skeleton. Its stdout and stderr
//! are consumed in memory, classified, and never forwarded verbatim.

use crate::errors::ErrorType;
use crate::providers::codex::{build_codex_args, CodexOutputMode, CODEX_ENV_ALLOWLIST};
use crate::providers::{
    command_basename, normalize_exact_observed_model, normalize_inferhub_observed_model,
    redact_bearer_tokens, redact_diagnostic_text, resolve_timeout_from_env, ModelIdentityStatus,
    SubprocessDiagnostic, Usage,
};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CODEX_MODEL_ID: &str = "gpt-6.1-sol";
const CHAT_COMPLETIONS_SUFFIX: &str = "/chat/completions";
const CURL_MARKER: &str = "__V2_PROBE_HTTP_STATUS__:";
const INFERHUB_PROBE_MAX_TOKENS: u32 = 256;
const PROBE_PROMPT: &str = "Reply with exactly OK.";
const CURL_ENV_ALLOWLIST: &[&str] = &[
    "PATH",
    "HOME",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
    "SystemRoot",
    "ComSpec",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeStatus {
    Succeeded,
    Blocked,
    AuthFailed,
    PermissionDenied,
    ModelNotFound,
    Timeout,
    NetworkFailed,
    EndpointError,
    ProviderError,
    InvalidResponse,
}

impl ProbeStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "SUCCEEDED",
            Self::Blocked => "BLOCKED",
            Self::AuthFailed => "AUTH_FAILED",
            Self::PermissionDenied => "PERMISSION_DENIED",
            Self::ModelNotFound => "MODEL_NOT_FOUND",
            Self::Timeout => "TIMEOUT",
            Self::NetworkFailed => "NETWORK_FAILED",
            Self::EndpointError => "ENDPOINT_ERROR",
            Self::ProviderError => "PROVIDER_ERROR",
            Self::InvalidResponse => "INVALID_RESPONSE",
        }
    }

    pub const fn is_success(self) -> bool {
        matches!(self, Self::Succeeded)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeResult {
    pub provider_id: String,
    pub model_display_name: String,
    pub requested_model_id: Option<String>,
    pub observed_model_id: Option<String>,
    pub normalized_observed_model_id: Option<String>,
    pub served_upstream: Option<String>,
    pub model_identity_status: ModelIdentityStatus,
    pub model_drift: Option<bool>,
    pub status: ProbeStatus,
    pub latency_ms: Option<u128>,
    pub request_id: Option<String>,
    pub usage: Option<Usage>,
    pub error_type: Option<ErrorType>,
    pub error_message: Option<String>,
    pub diagnostic: Option<SubprocessDiagnostic>,
}

impl ProbeResult {
    pub fn to_json(&self) -> String {
        let diagnostic_json = self
            .diagnostic
            .as_ref()
            .and_then(|value| serde_json::to_string(value).ok())
            .unwrap_or_else(|| "null".to_string());
        let drift_json = match self.model_drift {
            Some(true) => "true",
            Some(false) => "false",
            None => "null",
        };
        format!(
            "{{\"provider_id\":{},\"model_display_name\":{},\"requested_model_id\":{},\"observed_model_id\":{},\"normalized_observed_model_id\":{},\"served_upstream\":{},\"model_identity_status\":{},\"model_drift\":{},\"status\":{},\"latency_ms\":{},\"request_id\":{},\"usage\":{},\"error_type\":{},\"error_message\":{},\"diagnostic\":{}}}",
            json_string(&self.provider_id),
            json_string(&self.model_display_name),
            optional_json_string(self.requested_model_id.as_deref()),
            optional_json_string(self.observed_model_id.as_deref()),
            optional_json_string(self.normalized_observed_model_id.as_deref()),
            optional_json_string(self.served_upstream.as_deref()),
            json_string(self.model_identity_status.as_str()),
            drift_json,
            json_string(self.status.as_str()),
            optional_json_u128(self.latency_ms),
            optional_json_string(self.request_id.as_deref()),
            usage_json(self.usage.as_ref()),
            self.error_type
                .map(|value| json_string(value.as_str()))
                .unwrap_or_else(|| "null".to_string()),
            optional_json_string(self.error_message.as_deref()),
            diagnostic_json,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeSelection {
    All,
    Codex,
    DeepSeek,
    Kimi,
}

impl ProbeSelection {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "codex" => Some(Self::Codex),
            "deepseek" => Some(Self::DeepSeek),
            "kimi" => Some(Self::Kimi),
            _ => None,
        }
    }
}

#[derive(Clone)]
struct InferHubConfig {
    base_url: Option<String>,
    api_key: Option<String>,
    deepseek_model_id: Option<String>,
    kimi_model_id: Option<String>,
    timeout_seconds: u64,
}

impl fmt::Debug for InferHubConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InferHubConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("deepseek_model_id", &self.deepseek_model_id)
            .field("kimi_model_id", &self.kimi_model_id)
            .field("timeout_seconds", &self.timeout_seconds)
            .finish()
    }
}

impl InferHubConfig {
    fn from_env(model_id: Option<&str>) -> Self {
        Self {
            base_url: first_env(&["V2_INFERHUB_BASE_URL", "INFERHUB_BASE_URL"]),
            api_key: first_env(&[
                "V2_INFERHUB_API_KEY",
                "INFERHUB_API_KEY",
                "DSH_INFERHUB_API_KEY",
            ]),
            deepseek_model_id: first_env(&["V2_INFERHUB_DEEPSEEK_MODEL_ID"]),
            kimi_model_id: first_env(&["V2_INFERHUB_KIMI_MODEL_ID"]),
            timeout_seconds: resolve_timeout_from_env("inferhub", model_id),
        }
    }
}

pub fn run_all() -> Vec<ProbeResult> {
    vec![
        run_codex(),
        run_inferhub_model("DeepSeek 4.1 Flash", InferHubModel::DeepSeek),
        run_inferhub_model("Kimi 3.1 Pro", InferHubModel::Kimi),
    ]
}

pub fn run_selected(selection: ProbeSelection) -> ProbeResult {
    match selection {
        ProbeSelection::All => unreachable!("all is handled by run_all"),
        ProbeSelection::Codex => run_codex(),
        ProbeSelection::DeepSeek => {
            run_inferhub_model("DeepSeek 4.1 Flash", InferHubModel::DeepSeek)
        }
        ProbeSelection::Kimi => run_inferhub_model("Kimi 3.1 Pro", InferHubModel::Kimi),
    }
}

pub fn strict_exit_code<I>(statuses: I) -> i32
where
    I: IntoIterator<Item = ProbeStatus>,
{
    if statuses.into_iter().all(ProbeStatus::is_success) {
        0
    } else {
        1
    }
}

fn run_codex() -> ProbeResult {
    let started = Instant::now();
    let Some(command_name) = first_env(&["V2_CODEX_COMMAND"]) else {
        return blocked_result(
            "openai-codex",
            "Codex GPT-6.1 Sol",
            Some(CODEX_MODEL_ID.to_string()),
            Some(ErrorType::MissingConfiguration),
            "V2_CODEX_COMMAND is not configured",
            started,
        );
    };
    let Some(requested_model) = first_env(&["V2_CODEX_MODEL_ID"]) else {
        return blocked_result(
            "openai-codex",
            "Codex GPT-6.1 Sol",
            Some(CODEX_MODEL_ID.to_string()),
            Some(ErrorType::MissingConfiguration),
            "V2_CODEX_MODEL_ID is not configured",
            started,
        );
    };
    if requested_model != CODEX_MODEL_ID {
        return blocked_result(
            "openai-codex",
            "Codex GPT-6.1 Sol",
            Some(requested_model),
            Some(ErrorType::ModelNotFound),
            "requested model is not the fixed gpt-6.1-sol target",
            started,
        );
    }

    let args = build_codex_args(CODEX_MODEL_ID, PROBE_PROMPT, CodexOutputMode::JsonLines);
    let mut command = Command::new(&command_name);
    command
        .args(&args)
        .env_clear()
        .envs(allowlisted_environment())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());

    let timeout_seconds = resolve_timeout_from_env("openai-codex", Some(CODEX_MODEL_ID));
    let run = match run_command_with_timeout(command, timeout_seconds) {
        Ok(value) => value,
        Err(_) => {
            let mut result = result_with_error(
                "openai-codex",
                "Codex GPT-6.1 Sol",
                Some(CODEX_MODEL_ID.to_string()),
                ProbeStatus::NetworkFailed,
                Some(ErrorType::NetworkFailed),
                "Codex command could not be started",
                started,
            );
            result.diagnostic = Some(SubprocessDiagnostic {
                command_basename: command_basename(&command_name),
                exit_code: None,
                timed_out: false,
                stderr_summary: None,
                stdout_summary: None,
            });
            return result;
        }
    };

    let codex_stdout = String::from_utf8_lossy(&run.stdout);
    let codex_stderr = String::from_utf8_lossy(&run.stderr);
    if run.timed_out {
        let mut result = result_with_error(
            "openai-codex",
            "Codex GPT-6.1 Sol",
            Some(CODEX_MODEL_ID.to_string()),
            ProbeStatus::Timeout,
            Some(ErrorType::Timeout),
            "Codex command timed out",
            started,
        );
        result.diagnostic = Some(probe_diagnostic(
            &command_name,
            &run,
            codex_stdout.as_ref(),
            codex_stderr.as_ref(),
        ));
        return result;
    }

    if !run.exit_success {
        let (status, error_type, message) =
            classify_codex_failure(codex_stdout.as_ref(), codex_stderr.as_ref());
        let mut result = result_with_error(
            "openai-codex",
            "Codex GPT-6.1 Sol",
            Some(CODEX_MODEL_ID.to_string()),
            status,
            Some(error_type),
            message,
            started,
        );
        result.diagnostic = Some(probe_diagnostic(
            &command_name,
            &run,
            codex_stdout.as_ref(),
            codex_stderr.as_ref(),
        ));
        return result;
    }
    if codex_stdout.trim().is_empty() {
        return result_with_error(
            "openai-codex",
            "Codex GPT-6.1 Sol",
            Some(CODEX_MODEL_ID.to_string()),
            ProbeStatus::InvalidResponse,
            Some(ErrorType::InvalidResponse),
            "Codex stdout was empty",
            started,
        );
    }
    if !codex_output_is_structured(codex_stdout.as_ref()) {
        return result_with_error(
            "openai-codex",
            "Codex GPT-6.1 Sol",
            Some(CODEX_MODEL_ID.to_string()),
            ProbeStatus::InvalidResponse,
            Some(ErrorType::InvalidResponse),
            "Codex stdout did not contain the expected JSON events",
            started,
        );
    }

    success_result(
        "openai-codex",
        "Codex GPT-6.1 Sol",
        Some(CODEX_MODEL_ID.to_string()),
        extract_codex_observed_model(codex_stdout.as_ref()),
        started,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InferHubModel {
    DeepSeek,
    Kimi,
}

impl InferHubModel {
    fn unconfirmed_model_message(self) -> &'static str {
        match self {
            Self::DeepSeek => {
                "V2_INFERHUB_DEEPSEEK_MODEL_ID is not confirmed from provider catalog"
            }
            Self::Kimi => "V2_INFERHUB_KIMI_MODEL_ID is not confirmed from provider catalog",
        }
    }
}

fn validate_inferhub_model_id(
    model: InferHubModel,
    model_id: &str,
) -> Result<(), (ErrorType, &'static str)> {
    if model == InferHubModel::DeepSeek && model_id == "combo/ds1017" {
        return Err((
            ErrorType::ModelNotFound,
            "combo/ds1017 is not accepted as DeepSeek 4.1 Flash",
        ));
    }
    Ok(())
}

fn run_inferhub_model(display_name: &str, model: InferHubModel) -> ProbeResult {
    let started = Instant::now();
    let profile_model_id = match model {
        InferHubModel::DeepSeek => "deepseek-v4.1-flash",
        InferHubModel::Kimi => "kimi-k3.1-pro",
    };
    let config = InferHubConfig::from_env(Some(profile_model_id));
    let model_id = match model {
        InferHubModel::DeepSeek => config.deepseek_model_id.clone(),
        InferHubModel::Kimi => config.kimi_model_id.clone(),
    };
    if config.base_url.is_none() || config.api_key.is_none() {
        return blocked_result(
            "inferhub",
            display_name,
            model_id,
            Some(ErrorType::MissingConfiguration),
            "required InferHub configuration is missing",
            started,
        );
    }
    let Some(model_id_value) = model_id.as_deref() else {
        return blocked_result(
            "inferhub",
            display_name,
            None,
            Some(ErrorType::UnconfirmedModelId),
            model.unconfirmed_model_message(),
            started,
        );
    };
    if let Err((error_type, message)) = validate_inferhub_model_id(model, model_id_value) {
        return blocked_result(
            "inferhub",
            display_name,
            model_id,
            Some(error_type),
            message,
            started,
        );
    }
    let base_url = config.base_url.as_deref().unwrap_or_default();
    if !is_supported_url(base_url) {
        return result_with_error(
            "inferhub",
            display_name,
            model_id,
            ProbeStatus::EndpointError,
            Some(ErrorType::EndpointError),
            "InferHub base URL is not an HTTP(S) endpoint",
            started,
        );
    }
    let api_key = config.api_key.as_deref().unwrap_or_default();
    let payload = build_inferhub_probe_payload(model_id_value);
    let endpoint = chat_completions_url(base_url);

    let curl_config = match build_curl_config(&endpoint, api_key, &payload, config.timeout_seconds)
    {
        Ok(value) => value,
        Err(message) => {
            return blocked_result(
                "inferhub",
                display_name,
                model_id,
                Some(ErrorType::MissingConfiguration),
                message,
                started,
            );
        }
    };
    let command = build_curl_command();

    let run = match run_command_with_timeout_and_input(
        command,
        curl_config.as_bytes(),
        config.timeout_seconds,
    ) {
        Ok(value) => value,
        Err(_) => {
            return result_with_error(
                "inferhub",
                display_name,
                model_id,
                ProbeStatus::NetworkFailed,
                Some(ErrorType::NetworkFailed),
                "InferHub command could not be started",
                started,
            )
        }
    };
    if run.timed_out {
        return result_with_error(
            "inferhub",
            display_name,
            model_id,
            ProbeStatus::Timeout,
            Some(ErrorType::Timeout),
            "InferHub request timed out",
            started,
        );
    }

    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    let stderr_lower = stderr.to_ascii_lowercase();
    if stderr_lower.contains("timed out") || stderr_lower.contains("timeout") {
        return result_with_error(
            "inferhub",
            display_name,
            model_id,
            ProbeStatus::Timeout,
            Some(ErrorType::Timeout),
            "InferHub request timed out",
            started,
        );
    }
    let (body, status_code) = split_curl_output(stdout.as_ref());
    let classification = classify_inferhub_response(status_code, body);
    let normalized = normalize_inferhub_observed_model(
        model_id_value,
        classification.observed_model_id.as_deref(),
    );
    ProbeResult {
        provider_id: "inferhub".to_string(),
        model_display_name: display_name.to_string(),
        requested_model_id: model_id,
        observed_model_id: classification.observed_model_id,
        normalized_observed_model_id: normalized.normalized_observed_model_id,
        served_upstream: normalized.served_upstream,
        model_identity_status: normalized.model_identity_status,
        model_drift: normalized.model_drift,
        status: classification.status,
        latency_ms: Some(started.elapsed().as_millis()),
        request_id: classification.request_id,
        usage: classification.usage,
        error_type: classification.error_type,
        error_message: classification.error_message,
        diagnostic: None,
    }
}

fn build_inferhub_probe_payload(model_id: &str) -> String {
    format!(
        "{{\"model\":{},\"messages\":[{{\"role\":\"user\",\"content\":{}}}],\"max_tokens\":{}}}",
        json_string(model_id),
        json_string(PROBE_PROMPT),
        INFERHUB_PROBE_MAX_TOKENS,
    )
}

fn probe_diagnostic(
    command_name: &str,
    run: &CommandRun,
    stdout: &str,
    stderr: &str,
) -> SubprocessDiagnostic {
    SubprocessDiagnostic {
        command_basename: command_basename(command_name),
        exit_code: run.exit_code,
        timed_out: run.timed_out,
        stderr_summary: redact_diagnostic_text(stderr),
        stdout_summary: redact_diagnostic_text(stdout),
    }
}

#[derive(Debug)]
struct ResponseClassification {
    status: ProbeStatus,
    observed_model_id: Option<String>,
    request_id: Option<String>,
    usage: Option<Usage>,
    error_type: Option<ErrorType>,
    error_message: Option<String>,
}

fn classify_inferhub_response(status_code: Option<u16>, body: &str) -> ResponseClassification {
    let status_code = status_code.unwrap_or(0);
    let trimmed = body.trim();
    let json_value = serde_json::from_str::<Value>(trimmed).ok();
    let observed_model_id = json_value
        .as_ref()
        .and_then(|value| value.get("model"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let request_id = extract_json_string(trimmed, "id");
    let usage = json_value.as_ref().and_then(Usage::from_json_value);

    if status_code == 401 {
        return classified(
            ProbeStatus::AuthFailed,
            observed_model_id,
            Some(ErrorType::AuthenticationFailed),
            "provider authentication failed",
            request_id,
            usage,
        );
    }
    if status_code == 403 {
        return classified(
            ProbeStatus::PermissionDenied,
            observed_model_id,
            Some(ErrorType::PermissionDenied),
            "provider permission was denied",
            request_id,
            usage,
        );
    }
    if status_code == 404 {
        if is_html(trimmed)
            || !json_value
                .as_ref()
                .is_some_and(has_json_model_not_found_error)
        {
            return classified(
                ProbeStatus::EndpointError,
                observed_model_id,
                Some(ErrorType::EndpointError),
                "provider endpoint returned 404",
                request_id,
                usage,
            );
        }
        return classified(
            ProbeStatus::ModelNotFound,
            observed_model_id,
            Some(ErrorType::ModelNotFound),
            "provider model was not found",
            request_id,
            usage,
        );
    }
    if status_code == 429 || status_code >= 500 {
        return classified(
            ProbeStatus::ProviderError,
            observed_model_id,
            Some(ErrorType::ProviderError),
            "provider returned a retryable or server error",
            request_id,
            usage,
        );
    }
    if status_code >= 400 {
        if json_value
            .as_ref()
            .is_some_and(has_json_model_not_found_error)
        {
            return classified(
                ProbeStatus::ModelNotFound,
                observed_model_id,
                Some(ErrorType::ModelNotFound),
                "provider model was not found",
                request_id,
                usage,
            );
        }
        return classified(
            ProbeStatus::ProviderError,
            observed_model_id,
            Some(ErrorType::ProviderError),
            "provider returned an HTTP error",
            request_id,
            usage,
        );
    }
    if status_code == 0 {
        return classified(
            ProbeStatus::NetworkFailed,
            observed_model_id,
            Some(ErrorType::NetworkFailed),
            "provider response did not contain an HTTP status",
            request_id,
            usage,
        );
    }
    let Some(value) = json_value else {
        return classified(
            ProbeStatus::InvalidResponse,
            None,
            Some(ErrorType::InvalidResponse),
            "provider response was not JSON",
            request_id,
            usage,
        );
    };
    if !value.is_object() {
        return classified(
            ProbeStatus::InvalidResponse,
            None,
            Some(ErrorType::InvalidResponse),
            "provider response was not JSON",
            request_id,
            usage,
        );
    }
    if has_json_model_not_found_error(&value) {
        return classified(
            ProbeStatus::ModelNotFound,
            observed_model_id,
            Some(ErrorType::ModelNotFound),
            "provider model was not found",
            request_id,
            usage,
        );
    }
    let Some(choices) = value.get("choices").and_then(Value::as_array) else {
        return classified(
            ProbeStatus::InvalidResponse,
            observed_model_id,
            Some(ErrorType::InvalidResponse),
            "provider response contained no choices",
            request_id,
            usage,
        );
    };
    if choices.is_empty() {
        return classified(
            ProbeStatus::InvalidResponse,
            observed_model_id,
            Some(ErrorType::InvalidResponse),
            "provider response contained no choices",
            request_id,
            usage,
        );
    }
    let assistant_empty = choices
        .first()
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .map(|content| content.trim().is_empty())
        .unwrap_or(true);
    if assistant_empty {
        return classified(
            ProbeStatus::InvalidResponse,
            observed_model_id,
            Some(ErrorType::InvalidResponse),
            "assistant text was empty",
            request_id,
            usage,
        );
    }
    classified(
        ProbeStatus::Succeeded,
        observed_model_id,
        None,
        "",
        request_id,
        usage,
    )
}

fn classified(
    status: ProbeStatus,
    observed_model_id: Option<String>,
    error_type: Option<ErrorType>,
    error_message: &str,
    request_id: Option<String>,
    usage: Option<Usage>,
) -> ResponseClassification {
    ResponseClassification {
        status,
        observed_model_id,
        request_id,
        usage,
        error_type,
        error_message: (!error_message.is_empty()).then(|| error_message.to_string()),
    }
}

fn success_result(
    provider_id: &str,
    display_name: &str,
    requested_model_id: Option<String>,
    observed_model_id: Option<String>,
    started: Instant,
) -> ProbeResult {
    let normalized = match requested_model_id.as_deref() {
        Some(requested) => normalize_exact_observed_model(requested, observed_model_id.as_deref()),
        None => normalize_exact_observed_model("", None),
    };
    ProbeResult {
        provider_id: provider_id.to_string(),
        model_display_name: display_name.to_string(),
        requested_model_id,
        observed_model_id,
        normalized_observed_model_id: normalized.normalized_observed_model_id,
        served_upstream: normalized.served_upstream,
        model_identity_status: normalized.model_identity_status,
        model_drift: normalized.model_drift,
        status: ProbeStatus::Succeeded,
        latency_ms: Some(started.elapsed().as_millis()),
        request_id: None,
        usage: None,
        error_type: None,
        error_message: None,
        diagnostic: None,
    }
}

fn blocked_result(
    provider_id: &str,
    display_name: &str,
    requested_model_id: Option<String>,
    error_type: Option<ErrorType>,
    error_message: &str,
    started: Instant,
) -> ProbeResult {
    result_with_error(
        provider_id,
        display_name,
        requested_model_id,
        ProbeStatus::Blocked,
        error_type,
        error_message,
        started,
    )
}

fn result_with_error(
    provider_id: &str,
    display_name: &str,
    requested_model_id: Option<String>,
    status: ProbeStatus,
    error_type: Option<ErrorType>,
    error_message: &str,
    started: Instant,
) -> ProbeResult {
    ProbeResult {
        provider_id: provider_id.to_string(),
        model_display_name: display_name.to_string(),
        requested_model_id,
        observed_model_id: None,
        normalized_observed_model_id: None,
        served_upstream: None,
        model_identity_status: ModelIdentityStatus::Unobserved,
        model_drift: None,
        status,
        latency_ms: Some(started.elapsed().as_millis()),
        request_id: None,
        usage: None,
        error_type,
        error_message: Some(sanitize_message(error_message, None)),
        diagnostic: None,
    }
}

fn first_env(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.trim().is_empty())
    })
}

fn allowlisted_environment() -> HashMap<String, String> {
    allowlisted_environment_for(CODEX_ENV_ALLOWLIST)
}

fn curl_allowlisted_environment() -> HashMap<String, String> {
    allowlisted_environment_for(CURL_ENV_ALLOWLIST)
}

fn allowlisted_environment_for(allowlist: &[&str]) -> HashMap<String, String> {
    allowlist
        .iter()
        .filter_map(|name| {
            std::env::var(name)
                .ok()
                .map(|value| ((*name).to_string(), value))
        })
        .collect()
}

fn run_command_with_timeout(mut command: Command, timeout_seconds: u64) -> io::Result<CommandRun> {
    let child = command.spawn()?;
    collect_child(child, Duration::from_secs(timeout_seconds.max(1)))
}

fn run_command_with_timeout_and_input(
    mut command: Command,
    input: &[u8],
    timeout_seconds: u64,
) -> io::Result<CommandRun> {
    let mut child = command.spawn()?;
    let stdout_handle = spawn_pipe_reader(child.stdout.take());
    let stderr_handle = spawn_pipe_reader(child.stderr.take());
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input)?;
    }
    collect_child_with_readers(
        child,
        stdout_handle,
        stderr_handle,
        Duration::from_secs(timeout_seconds.max(1)),
    )
}

#[derive(Debug)]
struct CommandRun {
    exit_success: bool,
    exit_code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    timed_out: bool,
}

fn spawn_pipe_reader<R: Read + Send + 'static>(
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

fn collect_child(mut child: Child, timeout: Duration) -> io::Result<CommandRun> {
    let stdout_handle = spawn_pipe_reader(child.stdout.take());
    let stderr_handle = spawn_pipe_reader(child.stderr.take());
    collect_child_with_readers(child, stdout_handle, stderr_handle, timeout)
}

fn collect_child_with_readers(
    mut child: Child,
    stdout_handle: thread::JoinHandle<io::Result<Vec<u8>>>,
    stderr_handle: thread::JoinHandle<io::Result<Vec<u8>>>,
    timeout: Duration,
) -> io::Result<CommandRun> {
    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= timeout {
            timed_out = true;
            let _ = child.kill();
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(10));
    };

    let stdout = stdout_handle
        .join()
        .map_err(|_| io::Error::other("stdout reader thread panicked"))??;
    let stderr = stderr_handle
        .join()
        .map_err(|_| io::Error::other("stderr reader thread panicked"))??;

    Ok(CommandRun {
        exit_success: !timed_out && status.success(),
        exit_code: status.code(),
        stdout,
        stderr,
        timed_out,
    })
}

fn split_curl_output(stdout: &str) -> (&str, Option<u16>) {
    let Some(marker_start) = stdout.rfind(CURL_MARKER) else {
        return (stdout, None);
    };
    let body = stdout[..marker_start].trim_end();
    let status_text = stdout[marker_start + CURL_MARKER.len()..]
        .lines()
        .next()
        .unwrap_or_default()
        .trim();
    (body, status_text.parse::<u16>().ok())
}

fn is_supported_url(value: &str) -> bool {
    (value.starts_with("https://") || value.starts_with("http://"))
        && !value.chars().any(char::is_whitespace)
}

fn chat_completions_url(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with(CHAT_COMPLETIONS_SUFFIX) {
        trimmed.to_string()
    } else {
        format!("{trimmed}{CHAT_COMPLETIONS_SUFFIX}")
    }
}

fn extract_codex_observed_model(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if let Some(model) = value
            .get("model_id")
            .or_else(|| value.get("model"))
            .and_then(Value::as_str)
        {
            return Some(model.to_string());
        }
    }
    None
}

fn build_curl_command() -> Command {
    let mut command = Command::new("curl");
    command
        .arg("--config")
        .arg("-")
        .env_clear()
        .envs(curl_allowlisted_environment())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn build_curl_config(
    endpoint: &str,
    api_key: &str,
    payload: &str,
    timeout_seconds: u64,
) -> Result<String, &'static str> {
    if api_key.chars().any(char::is_control) {
        return Err("InferHub API key contains invalid control characters");
    }
    if endpoint.chars().any(char::is_control) {
        return Err("InferHub base URL contains invalid control characters");
    }
    let auth_header = format!("Authorization: Bearer {api_key}");
    let write_out = format!("\\n{CURL_MARKER}%{{http_code}}\\n");
    Ok(format!(
        "silent\nshow-error\nrequest = \"POST\"\nheader = \"{}\"\nheader = \"{}\"\ndata-binary = \"{}\"\nmax-time = {}\nwrite-out = \"{}\"\nurl = \"{}\"\n",
        curl_config_string("Content-Type: application/json"),
        curl_config_string(&auth_header),
        curl_config_string(payload),
        timeout_seconds,
        curl_config_string(&write_out),
        curl_config_string(endpoint),
    ))
}

fn curl_config_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn is_html(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.starts_with("<") || lower.contains("<!doctype html") || lower.contains("<html")
}

fn has_explicit_model_not_found(value: &str) -> bool {
    value.contains("model_not_found")
        || value.contains("model not found")
        || value.contains("model-not-found")
        || value.contains("model_not_in_accessible_catalog")
}

fn has_json_model_not_found_error(value: &Value) -> bool {
    let Some(error_obj) = value.get("error").and_then(Value::as_object) else {
        return false;
    };
    error_obj
        .get("code")
        .and_then(Value::as_str)
        .map(|code| has_explicit_model_not_found(&code.to_ascii_lowercase()))
        .unwrap_or(false)
}

fn classify_codex_failure(stdout: &str, stderr: &str) -> (ProbeStatus, ErrorType, &'static str) {
    let structured_errors = extract_structured_codex_errors(stdout);
    let lower = format!("{stderr}\n{structured_errors}").to_ascii_lowercase();
    if has_explicit_model_not_found(&lower) {
        return (
            ProbeStatus::ModelNotFound,
            ErrorType::ModelNotFound,
            "provider model was not found",
        );
    }
    if lower.contains("401") || lower.contains("authentication") || lower.contains("unauthorized") {
        return (
            ProbeStatus::AuthFailed,
            ErrorType::AuthenticationFailed,
            "provider authentication failed",
        );
    }
    if lower.contains("403") || lower.contains("permission denied") || lower.contains("forbidden") {
        return (
            ProbeStatus::PermissionDenied,
            ErrorType::PermissionDenied,
            "provider permission was denied",
        );
    }
    (
        ProbeStatus::ProviderError,
        ErrorType::ProviderError,
        "Codex command returned a non-zero exit status",
    )
}

fn extract_structured_codex_errors(stdout: &str) -> String {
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
            .map(|value| value.to_ascii_lowercase().contains("error"))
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

fn codex_output_is_structured(value: &str) -> bool {
    value.lines().any(|line| {
        let line = line.trim();
        line.starts_with('{')
            && line.ends_with('}')
            && (line.contains("\"type\"")
                || line.contains("\"message\"")
                || line.contains("\"output\""))
    })
}

fn extract_json_string(value: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = value.find(&needle)? + needle.len();
    let remainder = value[start..].strip_prefix(':')?.trim_start();
    let mut chars = remainder.chars();
    if chars.next()? != '"' {
        return None;
    }
    let mut escaped = false;
    let mut output = String::new();
    for ch in chars {
        if escaped {
            output.push(match ch {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            });
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(output);
        } else {
            output.push(ch);
        }
    }
    None
}

fn sanitize_message(value: &str, secret: Option<&str>) -> String {
    let mut result = value.to_string();
    if let Some(secret) = secret.filter(|value| !value.is_empty()) {
        result = result.replace(secret, "[REDACTED]");
    }
    result = redact_bearer_tokens(&result);
    result.chars().take(240).collect()
}

fn json_string(value: &str) -> String {
    let mut output = String::from("\"");
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            ch if ch.is_control() => output.push('?'),
            ch => output.push(ch),
        }
    }
    output.push('"');
    output
}

fn optional_json_string(value: Option<&str>) -> String {
    value.map(json_string).unwrap_or_else(|| "null".to_string())
}

fn optional_json_u128(value: Option<u128>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "null".to_string())
}

fn usage_json(value: Option<&Usage>) -> String {
    let Some(value) = value else {
        return "null".to_string();
    };
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_401_to_authentication_failed() {
        let result = classify_inferhub_response(Some(401), "{\"error\":{}}");
        assert_eq!(result.status, ProbeStatus::AuthFailed);
        assert_eq!(result.error_type, Some(ErrorType::AuthenticationFailed));
    }

    #[test]
    fn maps_403_to_permission_denied() {
        let result = classify_inferhub_response(Some(403), "{\"error\":{}}");
        assert_eq!(result.status, ProbeStatus::PermissionDenied);
        assert_eq!(result.error_type, Some(ErrorType::PermissionDenied));
    }

    #[test]
    fn maps_html_404_to_endpoint_error() {
        let result = classify_inferhub_response(Some(404), "<!doctype html><html></html>");
        assert_eq!(result.status, ProbeStatus::EndpointError);
        assert_eq!(result.error_type, Some(ErrorType::EndpointError));
    }

    #[test]
    fn maps_explicit_model_not_found() {
        let result =
            classify_inferhub_response(Some(200), "{\"error\":{\"code\":\"model_not_found\"}}");
        assert_eq!(result.status, ProbeStatus::ModelNotFound);
        assert_eq!(result.error_type, Some(ErrorType::ModelNotFound));
    }

    #[test]
    fn rejects_empty_choices() {
        let result = classify_inferhub_response(Some(200), "{\"choices\":[]}");
        assert_eq!(result.status, ProbeStatus::InvalidResponse);
        assert_eq!(result.error_type, Some(ErrorType::InvalidResponse));
    }

    #[test]
    fn rejects_empty_codex_output() {
        assert_eq!(
            classify_codex_output("", true),
            ProbeStatus::InvalidResponse
        );
    }

    #[test]
    fn rejects_unstructured_codex_output() {
        assert_eq!(
            classify_codex_output("plain text", true),
            ProbeStatus::InvalidResponse
        );
    }

    #[test]
    fn strict_exit_is_non_zero_for_failure_or_blocked() {
        assert_eq!(strict_exit_code([ProbeStatus::Succeeded]), 0);
        assert_eq!(strict_exit_code([ProbeStatus::Blocked]), 1);
        assert_eq!(strict_exit_code([ProbeStatus::ProviderError]), 1);
    }

    #[test]
    fn codex_environment_is_allowlisted() {
        let env = allowlisted_environment();
        assert!(!env.contains_key("V2_INFERHUB_API_KEY"));
        assert!(!env.contains_key("DSH_INFERHUB_API_KEY"));
        assert!(env
            .keys()
            .all(|key| CODEX_ENV_ALLOWLIST.contains(&key.as_str())));
    }

    #[test]
    fn result_json_redacts_sensitive_values() {
        let message = sanitize_message(
            "Authorization: Bearer fixture-sensitive-value",
            Some("fixture-sensitive-value"),
        );
        assert!(!message.contains("fixture-sensitive-value"));
        assert!(message.contains("[REDACTED]"));
        let result = result_with_error(
            "inferhub",
            "DeepSeek 4.1 Flash",
            Some("model-id".to_string()),
            ProbeStatus::ProviderError,
            Some(ErrorType::ProviderError),
            &message,
            Instant::now(),
        );
        assert!(!result.to_json().contains("fixture-sensitive-value"));
    }

    #[test]
    fn sanitize_message_redacts_bearer_tokens_without_secret_arg() {
        let cases = [
            ("Bearer secret-token", "secret-token"),
            ("bearer another-token", "another-token"),
            ("Authorization: Bearer long-token", "long-token"),
            ("  Bearer   spaced-token  ", "spaced-token"),
        ];
        for (input, token) in cases {
            let redacted = sanitize_message(input, None);
            assert!(
                !redacted.contains(token),
                "token leaked in sanitized output: {redacted}"
            );
            assert!(
                redacted.contains("Bearer [REDACTED]"),
                "expected Bearer [REDACTED] in: {redacted}"
            );
        }
    }

    #[test]
    fn deepseek_probe_blocks_combo_ds1017_before_request() {
        let result = validate_inferhub_model_id(InferHubModel::DeepSeek, "combo/ds1017");
        assert_eq!(
            result,
            Err((
                ErrorType::ModelNotFound,
                "combo/ds1017 is not accepted as DeepSeek 4.1 Flash",
            ))
        );
        assert!(validate_inferhub_model_id(InferHubModel::DeepSeek, "deepseek/flash-4.1").is_ok());
    }

    #[test]
    fn inferhub_200_assistant_content_with_model_not_found_succeeds() {
        let body = r#"{"id":"req-1","choices":[{"message":{"role":"assistant","content":"Handle model not found gracefully."}}]}"#;
        let result = classify_inferhub_response(Some(200), body);
        assert_eq!(result.status, ProbeStatus::Succeeded);
        assert_eq!(result.error_type, None);
    }

    #[test]
    fn inferhub_config_debug_redacts_api_key() {
        let config = InferHubConfig {
            base_url: Some("https://inferhub.example".to_string()),
            api_key: Some("super-secret-probe-key".to_string()),
            deepseek_model_id: Some("deepseek/flash-4.1".to_string()),
            kimi_model_id: None,
            timeout_seconds: 20,
        };
        let debug = format!("{config:?}");
        assert!(!debug.contains("super-secret-probe-key"));
        assert!(debug.contains("[REDACTED]"));
    }

    #[test]
    fn curl_environment_excludes_api_keys() {
        let env = curl_allowlisted_environment();
        assert!(!env.contains_key("OPENAI_API_KEY"));
        assert!(!env.contains_key("CODEX_API_KEY"));
        assert!(!env.contains_key("V2_INFERHUB_API_KEY"));
        assert!(env
            .keys()
            .all(|key| CURL_ENV_ALLOWLIST.contains(&key.as_str())));
    }

    #[test]
    fn curl_command_never_includes_api_key_or_auth_header_in_args() {
        let command = build_curl_command();
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, vec!["--config", "-"]);
        assert!(args.iter().all(|arg| !arg.contains("Authorization")));
        assert!(args.iter().all(|arg| !arg.contains("Bearer")));
    }

    #[test]
    fn curl_config_rejects_control_characters_in_api_key() {
        let injected = build_curl_config(
            "https://inferhub.example/v1/chat/completions",
            "secret\nverbose",
            r#"{"model":"deepseek/flash-4.1"}"#,
            20,
        );
        assert_eq!(
            injected,
            Err("InferHub API key contains invalid control characters")
        );
    }

    #[test]
    fn probe_chat_completions_url_never_duplicates_v1_or_suffix() {
        let cases = [
            (
                "https://api.inferhub.dev/v1",
                "https://api.inferhub.dev/v1/chat/completions",
            ),
            (
                "https://api.inferhub.dev/v1/",
                "https://api.inferhub.dev/v1/chat/completions",
            ),
            (
                "https://api.inferhub.dev/v1/chat/completions",
                "https://api.inferhub.dev/v1/chat/completions",
            ),
            (
                "https://api.inferhub.dev/v1/chat/completions/",
                "https://api.inferhub.dev/v1/chat/completions",
            ),
        ];
        for (base_url, expected) in cases {
            let built = chat_completions_url(base_url);
            assert_eq!(built, expected);
            assert!(!built.contains("/v1/v1"));
        }
    }

    #[test]
    fn probe_result_json_uses_unified_contract_fields() {
        let result = blocked_result(
            "openai-codex",
            "Codex GPT-6.1 Sol",
            Some("gpt-6.1-sol".to_string()),
            Some(ErrorType::MissingConfiguration),
            "V2_CODEX_COMMAND is not configured",
            Instant::now(),
        );
        let parsed: Value = serde_json::from_str(&result.to_json()).expect("valid probe json");
        assert_eq!(parsed["provider_id"], "openai-codex");
        assert_eq!(parsed["requested_model_id"], "gpt-6.1-sol");
        assert!(parsed["observed_model_id"].is_null());
        assert!(parsed["normalized_observed_model_id"].is_null());
        assert!(parsed["served_upstream"].is_null());
        assert_eq!(parsed["model_identity_status"], "unobserved");
        assert!(parsed["model_drift"].is_null());
        assert_eq!(parsed["status"], "BLOCKED");
        assert_eq!(parsed["error_type"], "missing_configuration");
        assert!(parsed["diagnostic"].is_null());
    }

    #[test]
    fn codex_probe_success_without_observed_model_is_unobserved_with_null_drift() {
        let result = success_result(
            "openai-codex",
            "Codex GPT-6.1 Sol",
            Some("gpt-6.1-sol".to_string()),
            None,
            Instant::now(),
        );
        let parsed: Value = serde_json::from_str(&result.to_json()).expect("valid probe json");
        assert_eq!(parsed["status"], "SUCCEEDED");
        assert_eq!(parsed["requested_model_id"], "gpt-6.1-sol");
        assert!(parsed["observed_model_id"].is_null());
        assert_eq!(parsed["model_identity_status"], "unobserved");
        assert!(parsed["model_drift"].is_null());
    }

    #[test]
    fn inferhub_probe_payload_uses_budget_and_short_ok_prompt() {
        let payload = build_inferhub_probe_payload("kimi-k3.1-pro");
        let parsed: Value = serde_json::from_str(&payload).expect("valid payload json");
        assert_eq!(parsed["model"], "kimi-k3.1-pro");
        assert_eq!(parsed["messages"][0]["content"], "Reply with exactly OK.");
        assert_eq!(parsed["max_tokens"], 256);
    }

    #[test]
    fn inferhub_probe_fixture_normalizes_kimi_and_deepseek_prefixes() {
        let kimi_body = r#"{"id":"req-k","model":"alicn/kimi-k3.1-pro","choices":[{"message":{"role":"assistant","content":"OK"}}]}"#;
        let kimi_classified = classify_inferhub_response(Some(200), kimi_body);
        assert_eq!(kimi_classified.status, ProbeStatus::Succeeded);
        let kimi_norm = normalize_inferhub_observed_model(
            "kimi-k3.1-pro",
            kimi_classified.observed_model_id.as_deref(),
        );
        assert_eq!(
            kimi_classified.observed_model_id.as_deref(),
            Some("alicn/kimi-k3.1-pro")
        );
        assert_eq!(
            kimi_norm.normalized_observed_model_id.as_deref(),
            Some("kimi-k3.1-pro")
        );
        assert_eq!(kimi_norm.served_upstream.as_deref(), Some("alicn"));
        assert_eq!(
            kimi_norm.model_identity_status,
            ModelIdentityStatus::Verified
        );
        assert_eq!(kimi_norm.model_drift, Some(false));

        let ds_body = r#"{"id":"req-d","model":"cb/deepseek-v4.1-flash","choices":[{"message":{"role":"assistant","content":"OK"}}]}"#;
        let ds_classified = classify_inferhub_response(Some(200), ds_body);
        assert_eq!(ds_classified.status, ProbeStatus::Succeeded);
        let ds_norm = normalize_inferhub_observed_model(
            "deepseek-v4.1-flash",
            ds_classified.observed_model_id.as_deref(),
        );
        assert_eq!(
            ds_norm.normalized_observed_model_id.as_deref(),
            Some("deepseek-v4.1-flash")
        );
        assert_eq!(ds_norm.served_upstream.as_deref(), Some("cb"));
        assert_eq!(ds_norm.model_identity_status, ModelIdentityStatus::Verified);
        assert_eq!(ds_norm.model_drift, Some(false));

        let mismatch_body = r#"{"id":"req-m","model":"cb/deepseek-v4-pro","choices":[{"message":{"role":"assistant","content":"OK"}}]}"#;
        let mismatch_classified = classify_inferhub_response(Some(200), mismatch_body);
        assert_eq!(mismatch_classified.status, ProbeStatus::Succeeded);
        let mismatch_norm = normalize_inferhub_observed_model(
            "deepseek-v4.1-flash",
            mismatch_classified.observed_model_id.as_deref(),
        );
        assert_eq!(
            mismatch_norm.model_identity_status,
            ModelIdentityStatus::Mismatch
        );
        assert_eq!(mismatch_norm.model_drift, Some(true));
    }

    #[test]
    fn probe_codex_diagnostic_redacts_secrets_and_keeps_metadata() {
        let run = CommandRun {
            exit_success: false,
            exit_code: Some(2),
            stdout: Vec::new(),
            stderr: Vec::new(),
            timed_out: false,
        };
        let diag = probe_diagnostic(
            r"C:\Users\example\AppData\Roaming\npm\codex.cmd",
            &run,
            r#"{"type":"reasoning","reasoning":"secret chain"}"#,
            "Cookie: sid=xyz | Authorization: Bearer sk-1234567890 | error: invalid option",
        );
        assert_eq!(diag.command_basename, "codex.cmd");
        assert_eq!(diag.exit_code, Some(2));
        assert!(!diag.timed_out);
        assert_eq!(diag.stdout_summary, None);
        let stderr = diag.stderr_summary.as_deref().unwrap_or_default();
        assert!(stderr.contains("invalid option"));
        assert!(!stderr.contains("sk-1234567890"));
        assert!(!stderr.contains("sid=xyz"));
    }

    #[test]
    fn probe_collect_child_drains_large_output_without_deadlock() {
        let payload = "P".repeat(120);
        #[cfg(windows)]
        let mut command = {
            let mut cmd = Command::new("cmd");
            cmd.args([
                "/C",
                &format!("for /L %i in (1,1,600) do @(echo O{payload} & echo E{payload} 1>&2)"),
            ]);
            cmd
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut cmd = Command::new("sh");
            cmd.args([
                "-c",
                &format!(
                    "i=0; while [ $i -lt 600 ]; do printf 'O{payload}\\n'; printf 'E{payload}\\n' >&2; i=$((i+1)); done"
                ),
            ]);
            cmd
        };
        command
            .env_clear()
            .envs(curl_allowlisted_environment())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let run = run_command_with_timeout(command, 10).expect("probe subprocess");
        assert!(run.exit_success);
        assert!(!run.timed_out);
        assert!(run.stdout.len() > 65_536);
        assert!(run.stderr.len() > 65_536);
    }

    fn classify_codex_output(stdout: &str, exit_success: bool) -> ProbeStatus {
        if stdout.trim().is_empty() || !codex_output_is_structured(stdout) {
            ProbeStatus::InvalidResponse
        } else if exit_success {
            ProbeStatus::Succeeded
        } else {
            ProbeStatus::ProviderError
        }
    }
}
