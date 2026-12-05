#![allow(dead_code)]

use super::{
    blocked_readiness, blocked_response, failed_response, first_env, ready_readiness,
    resolve_timeout_from_env, strip_leaked_tool_markup, success_response, ModelProvider,
    ModelRequest, ModelResponse, ProviderCapability, ProviderError, Readiness, TimeoutOverrides,
    TimeoutPolicy, Usage,
};
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::fmt;
use std::time::{Duration, Instant};

const PROVIDER_ID: &str = "inferhub";
const CHAT_COMPLETIONS_SUFFIX: &str = "/chat/completions";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InferHubModel {
    DeepSeek,
    Kimi,
}

impl InferHubModel {
    fn display_name(self) -> &'static str {
        match self {
            Self::DeepSeek => "InferHub DeepSeek 4.1 Flash",
            Self::Kimi => "InferHub Kimi 3.1 Pro",
        }
    }

    fn model_id_env(self) -> &'static str {
        match self {
            Self::DeepSeek => "V2_INFERHUB_DEEPSEEK_MODEL_ID",
            Self::Kimi => "V2_INFERHUB_KIMI_MODEL_ID",
        }
    }

    fn timeout_profile_model_id(self) -> &'static str {
        match self {
            Self::DeepSeek => "deepseek-v4.1-flash",
            Self::Kimi => "kimi-k3.1-pro",
        }
    }

    fn unconfirmed_model_message(self) -> &'static str {
        match self {
            Self::DeepSeek => {
                "V2_INFERHUB_DEEPSEEK_MODEL_ID is not confirmed from provider catalog"
            }
            Self::Kimi => "V2_INFERHUB_KIMI_MODEL_ID is not confirmed from provider catalog",
        }
    }
}

pub struct InferHubConfig {
    base_url: Option<String>,
    api_key: Option<String>,
    model_id: Option<String>,
    timeout_seconds: u64,
}

impl fmt::Debug for InferHubConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InferHubConfig")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("model_id", &self.model_id)
            .field("timeout_seconds", &self.timeout_seconds)
            .finish()
    }
}

impl InferHubConfig {
    pub fn from_env(model: InferHubModel) -> Self {
        let model_id = first_env(&[model.model_id_env()]);
        let profile_model = model_id
            .as_deref()
            .unwrap_or_else(|| model.timeout_profile_model_id());
        let timeout_seconds = resolve_timeout_from_env(PROVIDER_ID, Some(profile_model));
        Self {
            base_url: first_env(&["V2_INFERHUB_BASE_URL", "INFERHUB_BASE_URL"]),
            api_key: first_env(&[
                "V2_INFERHUB_API_KEY",
                "INFERHUB_API_KEY",
                "DSH_INFERHUB_API_KEY",
            ]),
            model_id,
            timeout_seconds,
        }
    }

    pub fn from_env_with_model(model_id: &str) -> Self {
        let trimmed = model_id.trim();
        let kind = if trimmed.to_ascii_lowercase().contains("kimi") {
            InferHubModel::Kimi
        } else {
            InferHubModel::DeepSeek
        };
        let resolved_model = if trimmed.is_empty() {
            first_env(&[kind.model_id_env()])
        } else {
            Some(trimmed.to_string())
        };
        let profile_model = resolved_model
            .as_deref()
            .unwrap_or_else(|| kind.timeout_profile_model_id());
        let timeout_seconds = resolve_timeout_from_env(PROVIDER_ID, Some(profile_model));
        Self {
            base_url: first_env(&["V2_INFERHUB_BASE_URL", "INFERHUB_BASE_URL"]),
            api_key: first_env(&[
                "V2_INFERHUB_API_KEY",
                "INFERHUB_API_KEY",
                "DSH_INFERHUB_API_KEY",
            ]),
            model_id: resolved_model,
            timeout_seconds,
        }
    }

    pub fn for_test(
        base_url: Option<String>,
        api_key: Option<String>,
        model_id: Option<String>,
    ) -> Self {
        let timeout_seconds = TimeoutPolicy::default().resolve(
            PROVIDER_ID,
            model_id.as_deref(),
            &TimeoutOverrides::default(),
        );
        Self {
            base_url,
            api_key,
            model_id,
            timeout_seconds,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportError {
    Timeout,
    Network,
}

pub trait HttpTransport: Send + Sync {
    fn post_json(
        &self,
        url: &str,
        api_key: &str,
        payload: &Value,
        timeout: Duration,
    ) -> Result<HttpResponse, TransportError>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ReqwestTransport;

impl HttpTransport for ReqwestTransport {
    fn post_json(
        &self,
        url: &str,
        api_key: &str,
        payload: &Value,
        timeout: Duration,
    ) -> Result<HttpResponse, TransportError> {
        let client = Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|_| TransportError::Network)?;
        let response = client
            .post(url)
            .bearer_auth(api_key)
            .json(payload)
            .send()
            .map_err(|error| map_reqwest_error(&error))?;
        let status = response.status().as_u16();
        let body = response.text().map_err(|error| map_reqwest_error(&error))?;
        Ok(HttpResponse { status, body })
    }
}

fn map_reqwest_error(error: &reqwest::Error) -> TransportError {
    if error.is_timeout() {
        TransportError::Timeout
    } else {
        TransportError::Network
    }
}

pub struct InferHubAdapter<T: HttpTransport = ReqwestTransport> {
    model: InferHubModel,
    config: InferHubConfig,
    transport: T,
}

impl InferHubAdapter<ReqwestTransport> {
    pub fn deepseek_from_env() -> Self {
        Self::new(
            InferHubModel::DeepSeek,
            InferHubConfig::from_env(InferHubModel::DeepSeek),
            ReqwestTransport,
        )
    }

    pub fn kimi_from_env() -> Self {
        Self::new(
            InferHubModel::Kimi,
            InferHubConfig::from_env(InferHubModel::Kimi),
            ReqwestTransport,
        )
    }

    pub fn from_env_with_model(model_id: &str) -> Self {
        let kind = if model_id.to_ascii_lowercase().contains("kimi") {
            InferHubModel::Kimi
        } else {
            InferHubModel::DeepSeek
        };
        Self::new(
            kind,
            InferHubConfig::from_env_with_model(model_id),
            ReqwestTransport,
        )
    }
}

impl<T: HttpTransport> InferHubAdapter<T> {
    pub fn new(model: InferHubModel, config: InferHubConfig, transport: T) -> Self {
        Self {
            model,
            config,
            transport,
        }
    }

    fn display_name(&self) -> &'static str {
        self.model.display_name()
    }

    fn configured_model_id(&self) -> Option<&str> {
        self.config.model_id.as_deref()
    }

    fn blocked_for_readiness(&self, requested_model_id: &str, started: Instant) -> ModelResponse {
        let readiness = self.readiness();
        blocked_response(
            PROVIDER_ID,
            requested_model_id,
            readiness
                .error_type
                .unwrap_or(ProviderError::MissingConfiguration),
            readiness
                .message
                .as_deref()
                .unwrap_or("InferHub is not ready"),
            started.elapsed().as_millis(),
        )
    }
}

impl<T: HttpTransport> ModelProvider for InferHubAdapter<T> {
    fn provider_id(&self) -> &str {
        PROVIDER_ID
    }

    fn model_id(&self) -> Option<&str> {
        self.configured_model_id()
    }

    fn capability(&self) -> ProviderCapability {
        ProviderCapability {
            supports_structured_json: true,
            supports_tools: false,
            transport: "inferhub_http".to_string(),
        }
    }

    fn readiness(&self) -> Readiness {
        let Some(base_url) = self.config.base_url.as_deref() else {
            return blocked_readiness(
                PROVIDER_ID,
                self.display_name(),
                self.model_id(),
                ProviderError::MissingConfiguration,
                "InferHub base URL is not configured",
            );
        };
        if !is_supported_url(base_url) {
            return blocked_readiness(
                PROVIDER_ID,
                self.display_name(),
                self.model_id(),
                ProviderError::EndpointError,
                "InferHub base URL is not an HTTP(S) endpoint",
            );
        }
        let Some(api_key) = self.config.api_key.as_deref() else {
            return blocked_readiness(
                PROVIDER_ID,
                self.display_name(),
                self.model_id(),
                ProviderError::MissingConfiguration,
                "InferHub API key is not configured",
            );
        };
        if api_key.chars().any(char::is_control) {
            return blocked_readiness(
                PROVIDER_ID,
                self.display_name(),
                self.model_id(),
                ProviderError::MissingConfiguration,
                "InferHub API key contains invalid control characters",
            );
        }
        let Some(model_id) = self.model_id() else {
            return blocked_readiness(
                PROVIDER_ID,
                self.display_name(),
                None,
                ProviderError::UnconfirmedModelId,
                self.model.unconfirmed_model_message(),
            );
        };
        if self.model == InferHubModel::DeepSeek && model_id == "combo/ds1017" {
            return blocked_readiness(
                PROVIDER_ID,
                self.display_name(),
                Some(model_id),
                ProviderError::ModelNotFound,
                "combo/ds1017 is not accepted as DeepSeek 4.1 Flash",
            );
        }
        ready_readiness(PROVIDER_ID, self.display_name(), Some(model_id))
    }

    fn complete(&self, request: &ModelRequest) -> ModelResponse {
        let started = Instant::now();
        if request.provider_id != PROVIDER_ID {
            return failed_response(
                PROVIDER_ID,
                &request.model_id,
                ProviderError::InvalidResponse,
                "request provider does not match InferHub adapter",
                started.elapsed().as_millis(),
            );
        }
        let Some(model_id) = self.model_id() else {
            return self.blocked_for_readiness(&request.model_id, started);
        };
        if request.model_id != model_id {
            return failed_response(
                PROVIDER_ID,
                &request.model_id,
                ProviderError::ModelNotFound,
                "requested model does not match the configured InferHub model",
                started.elapsed().as_millis(),
            );
        }
        if self.readiness().status != super::ReadinessStatus::Ready {
            return self.blocked_for_readiness(&request.model_id, started);
        }
        let Some(base_url) = self.config.base_url.as_deref() else {
            return self.blocked_for_readiness(&request.model_id, started);
        };
        let Some(api_key) = self.config.api_key.as_deref() else {
            return self.blocked_for_readiness(&request.model_id, started);
        };
        let payload = json!({
            "model": model_id,
            "messages": [
                { "role": "system", "content": request.system_prompt },
                { "role": "user", "content": request.user_prompt }
            ]
        });
        let timeout_seconds = if request.timeout_seconds == 0 {
            self.config.timeout_seconds
        } else {
            request.timeout_seconds
        };
        let response = match self.transport.post_json(
            &chat_completions_url(base_url),
            api_key,
            &payload,
            Duration::from_secs(timeout_seconds.max(1)),
        ) {
            Ok(response) => response,
            Err(TransportError::Timeout) => {
                return failed_response(
                    PROVIDER_ID,
                    &request.model_id,
                    ProviderError::Timeout,
                    "InferHub request timed out",
                    started.elapsed().as_millis(),
                )
            }
            Err(TransportError::Network) => {
                return failed_response(
                    PROVIDER_ID,
                    &request.model_id,
                    ProviderError::NetworkFailed,
                    "InferHub network request failed",
                    started.elapsed().as_millis(),
                )
            }
        };
        parse_inferhub_response(
            &request.model_id,
            response.status,
            &response.body,
            started.elapsed().as_millis(),
        )
    }
}

fn parse_inferhub_response(
    requested_model_id: &str,
    status: u16,
    body: &str,
    latency_ms: u128,
) -> ModelResponse {
    let json_value = serde_json::from_str::<Value>(body).ok();
    let request_id = json_value
        .as_ref()
        .and_then(|value| value.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let usage = json_value.as_ref().and_then(parse_usage);

    let error = if status == 401 {
        Some((
            ProviderError::AuthenticationFailed,
            "provider authentication failed",
        ))
    } else if status == 403 {
        Some((
            ProviderError::PermissionDenied,
            "provider permission was denied",
        ))
    } else if status == 404 {
        if is_html(body)
            || !json_value
                .as_ref()
                .is_some_and(has_json_model_not_found_error)
        {
            Some((
                ProviderError::EndpointError,
                "provider endpoint returned 404",
            ))
        } else {
            Some((ProviderError::ModelNotFound, "provider model was not found"))
        }
    } else if status == 429 || status >= 500 {
        Some((
            ProviderError::ProviderError,
            "provider returned a retryable or server error",
        ))
    } else if status >= 400 {
        if json_value
            .as_ref()
            .is_some_and(has_json_model_not_found_error)
        {
            Some((ProviderError::ModelNotFound, "provider model was not found"))
        } else {
            Some((
                ProviderError::ProviderError,
                "provider returned an HTTP error",
            ))
        }
    } else {
        None
    };

    if let Some((error, message)) = error {
        let mut response =
            failed_response(PROVIDER_ID, requested_model_id, error, message, latency_ms);
        response.request_id = request_id;
        response.usage = usage;
        return response;
    }
    let Some(value) = json_value else {
        return failed_response(
            PROVIDER_ID,
            requested_model_id,
            ProviderError::InvalidResponse,
            "provider response was not JSON",
            latency_ms,
        );
    };
    if !value.is_object() {
        return failed_response(
            PROVIDER_ID,
            requested_model_id,
            ProviderError::InvalidResponse,
            "provider response was not a JSON object",
            latency_ms,
        );
    }
    if has_json_model_not_found_error(&value) {
        return failed_response(
            PROVIDER_ID,
            requested_model_id,
            ProviderError::ModelNotFound,
            "provider model was not found",
            latency_ms,
        );
    }
    let Some(choices) = value.get("choices").and_then(Value::as_array) else {
        return failed_response(
            PROVIDER_ID,
            requested_model_id,
            ProviderError::InvalidResponse,
            "provider response contained no choices",
            latency_ms,
        );
    };
    if choices.is_empty() {
        return failed_response(
            PROVIDER_ID,
            requested_model_id,
            ProviderError::InvalidResponse,
            "provider response contained no choices",
            latency_ms,
        );
    }
    let Some(content) = choices
        .first()
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
    else {
        return failed_response(
            PROVIDER_ID,
            requested_model_id,
            ProviderError::InvalidResponse,
            "assistant content was empty",
            latency_ms,
        );
    };
    let Some(text) = content_text(content) else {
        return failed_response(
            PROVIDER_ID,
            requested_model_id,
            ProviderError::InvalidResponse,
            "assistant content was empty",
            latency_ms,
        );
    };
    if text.trim().is_empty() {
        return failed_response(
            PROVIDER_ID,
            requested_model_id,
            ProviderError::InvalidResponse,
            "assistant content was empty",
            latency_ms,
        );
    }
    let observed_model_id = value
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_string);
    let cleaned_for_json = strip_leaked_tool_markup(&text);
    let structured_json = serde_json::from_str::<Value>(cleaned_for_json.trim())
        .ok()
        .filter(|structured| structured.is_object() || structured.is_array());
    success_response(
        PROVIDER_ID,
        requested_model_id,
        observed_model_id,
        text,
        structured_json,
        request_id,
        usage,
        latency_ms,
    )
}

fn parse_usage(value: &Value) -> Option<Usage> {
    Usage::from_json_value(value)
}

fn content_text(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_string());
    }
    let values = value.as_array()?;
    let text = values
        .iter()
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("");
    Some(text)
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

fn is_html(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.starts_with('<') || lower.contains("<!doctype html") || lower.contains("<html")
}

fn has_explicit_model_not_found(value: &str) -> bool {
    value.contains("model_not_found")
        || value.contains("model not found")
        || value.contains("model-not-found")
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ModelProvider, ModelRequest, ModelResponseStatus, ReadinessStatus};

    #[derive(Clone)]
    struct FakeTransport {
        result: Result<HttpResponse, TransportError>,
    }

    impl HttpTransport for FakeTransport {
        fn post_json(
            &self,
            _url: &str,
            _api_key: &str,
            _payload: &Value,
            _timeout: Duration,
        ) -> Result<HttpResponse, TransportError> {
            self.result.clone()
        }
    }

    fn request(model_id: &str) -> ModelRequest {
        ModelRequest {
            provider_id: PROVIDER_ID.to_string(),
            model_id: model_id.to_string(),
            system_prompt: "system".to_string(),
            user_prompt: "user".to_string(),
            frozen_packet_hash: "packet-hash".to_string(),
            timeout_seconds: 1,
            execution_mode: super::super::ExecutionMode::WorkerRun,
            metadata: json!({}),
        }
    }

    fn adapter(status: u16, body: &str) -> InferHubAdapter<FakeTransport> {
        InferHubAdapter::new(
            InferHubModel::DeepSeek,
            InferHubConfig::for_test(
                Some("https://inferhub.example/v1".to_string()),
                Some("secret-value".to_string()),
                Some("deepseek/flash-4.1".to_string()),
            ),
            FakeTransport {
                result: Ok(HttpResponse {
                    status,
                    body: body.to_string(),
                }),
            },
        )
    }

    #[test]
    fn missing_configuration_blocks_readiness() {
        let adapter = InferHubAdapter::new(
            InferHubModel::Kimi,
            InferHubConfig::for_test(None, None, None),
            FakeTransport {
                result: Err(TransportError::Network),
            },
        );
        let readiness = adapter.readiness();
        assert_eq!(readiness.provider_id, "inferhub");
        assert_eq!(readiness.requested_model_id, None);
        assert_eq!(readiness.observed_model_id, None);
        assert_eq!(readiness.status, ReadinessStatus::Blocked);
        assert_eq!(
            readiness.error_type,
            Some(ProviderError::MissingConfiguration)
        );
    }

    #[test]
    fn unconfirmed_model_id_is_distinct_from_missing_env_vars() {
        let missing_url_with_model = InferHubAdapter::new(
            InferHubModel::DeepSeek,
            InferHubConfig::for_test(
                None,
                Some("secret-value".to_string()),
                Some("deepseek/flash-4.1".to_string()),
            ),
            FakeTransport {
                result: Err(TransportError::Network),
            },
        )
        .readiness();
        assert_eq!(missing_url_with_model.status, ReadinessStatus::Blocked);
        assert_eq!(
            missing_url_with_model.error_type,
            Some(ProviderError::MissingConfiguration)
        );
        assert_eq!(
            missing_url_with_model.requested_model_id.as_deref(),
            Some("deepseek/flash-4.1")
        );

        let unconfirmed_model = InferHubAdapter::new(
            InferHubModel::Kimi,
            InferHubConfig::for_test(
                Some("https://api.inferhub.dev/v1".to_string()),
                Some("secret-value".to_string()),
                None,
            ),
            FakeTransport {
                result: Err(TransportError::Network),
            },
        )
        .readiness();
        assert_eq!(unconfirmed_model.status, ReadinessStatus::Blocked);
        assert_eq!(
            unconfirmed_model.error_type,
            Some(ProviderError::UnconfirmedModelId)
        );
        assert_eq!(unconfirmed_model.requested_model_id, None);
    }

    #[test]
    fn kimi_candidate_model_id_is_never_rewritten_automatically() {
        let adapter = InferHubAdapter::new(
            InferHubModel::Kimi,
            InferHubConfig::for_test(
                Some("https://api.inferhub.dev/v1".to_string()),
                Some("secret-value".to_string()),
                Some("combo/kimi-3-1-pro".to_string()),
            ),
            FakeTransport {
                result: Ok(HttpResponse {
                    status: 404,
                    body: r#"{"error":{"code":"model_not_found"}}"#.to_string(),
                }),
            },
        );
        let readiness = adapter.readiness();
        assert_eq!(
            readiness.requested_model_id.as_deref(),
            Some("combo/kimi-3-1-pro")
        );
        assert_ne!(
            readiness.requested_model_id.as_deref(),
            Some("kimi-k3.1-pro")
        );

        let response = adapter.complete(&request("combo/kimi-3-1-pro"));
        assert_eq!(response.requested_model_id, "combo/kimi-3-1-pro");
        assert_eq!(response.status, ModelResponseStatus::Failed);
        assert_eq!(response.error_type, Some(ProviderError::ModelNotFound));
    }

    #[test]
    fn chat_completions_url_never_duplicates_v1_or_suffix() {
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
    fn maps_401_to_authentication_failed() {
        let response = adapter(401, r#"{"error":{}}"#).complete(&request("deepseek/flash-4.1"));
        assert_eq!(
            response.error_type,
            Some(ProviderError::AuthenticationFailed)
        );
    }

    #[test]
    fn maps_403_to_permission_denied() {
        let response = adapter(403, r#"{"error":{}}"#).complete(&request("deepseek/flash-4.1"));
        assert_eq!(response.error_type, Some(ProviderError::PermissionDenied));
    }

    #[test]
    fn maps_html_404_to_endpoint_error() {
        let response =
            adapter(404, "<!doctype html><html></html>").complete(&request("deepseek/flash-4.1"));
        assert_eq!(response.error_type, Some(ProviderError::EndpointError));
    }

    #[test]
    fn maps_json_model_not_found() {
        let response = adapter(404, r#"{"error":{"code":"model_not_found"}}"#)
            .complete(&request("deepseek/flash-4.1"));
        assert_eq!(response.error_type, Some(ProviderError::ModelNotFound));
    }

    #[test]
    fn maps_429_and_5xx_to_provider_error() {
        let too_many = adapter(429, r#"{"error":{}}"#).complete(&request("deepseek/flash-4.1"));
        let server = adapter(503, r#"{"error":{}}"#).complete(&request("deepseek/flash-4.1"));
        assert_eq!(too_many.error_type, Some(ProviderError::ProviderError));
        assert_eq!(server.error_type, Some(ProviderError::ProviderError));
    }

    #[test]
    fn maps_transport_timeout() {
        let adapter = InferHubAdapter::new(
            InferHubModel::Kimi,
            InferHubConfig::for_test(
                Some("https://inferhub.example/v1".to_string()),
                Some("secret-value".to_string()),
                Some("kimi/pro".to_string()),
            ),
            FakeTransport {
                result: Err(TransportError::Timeout),
            },
        );
        let response = adapter.complete(&request("kimi/pro"));
        assert_eq!(response.error_type, Some(ProviderError::Timeout));
    }

    #[test]
    fn missing_api_key_blocks_before_transport() {
        #[derive(Clone)]
        struct PanicTransport;

        impl HttpTransport for PanicTransport {
            fn post_json(
                &self,
                _url: &str,
                _api_key: &str,
                _payload: &Value,
                _timeout: Duration,
            ) -> Result<HttpResponse, TransportError> {
                panic!("transport must not be called without an API key");
            }
        }

        let adapter = InferHubAdapter::new(
            InferHubModel::Kimi,
            InferHubConfig::for_test(
                Some("https://inferhub.example/v1".to_string()),
                None,
                Some("kimi/pro".to_string()),
            ),
            PanicTransport,
        );
        let response = adapter.complete(&request("kimi/pro"));
        assert_eq!(response.status, super::super::ModelResponseStatus::Blocked);
        assert_eq!(
            response.error_type,
            Some(ProviderError::MissingConfiguration)
        );
    }

    #[test]
    fn rejects_empty_choices_and_empty_assistant_content() {
        let empty_choices =
            adapter(200, r#"{"choices":[]}"#).complete(&request("deepseek/flash-4.1"));
        let empty_content = adapter(
            200,
            r#"{"choices":[{"message":{"role":"assistant","content":""}}]}"#,
        )
        .complete(&request("deepseek/flash-4.1"));
        assert_eq!(
            empty_choices.error_type,
            Some(ProviderError::InvalidResponse)
        );
        assert_eq!(
            empty_content.error_type,
            Some(ProviderError::InvalidResponse)
        );
    }

    #[test]
    fn preserves_total_tokens_and_reasoning_or_unattributed_tokens() {
        let deepseek_body = r#"{"id":"req-u1","model":"cb/deepseek-v4.1-flash","usage":{"prompt_tokens":26,"completion_tokens":2,"total_tokens":87},"choices":[{"message":{"role":"assistant","content":"OK"}}]}"#;
        let ds_adapter = InferHubAdapter::new(
            InferHubModel::DeepSeek,
            InferHubConfig::for_test(
                Some("https://api.inferhub.dev/v1".to_string()),
                Some("secret-value".to_string()),
                Some("deepseek-v4.1-flash".to_string()),
            ),
            FakeTransport {
                result: Ok(HttpResponse {
                    status: 200,
                    body: deepseek_body.to_string(),
                }),
            },
        );
        let ds_resp = ds_adapter.complete(&request("deepseek-v4.1-flash"));
        let ds_usage = ds_resp.usage.expect("deepseek usage");
        assert_eq!(ds_usage.prompt_tokens, Some(26));
        assert_eq!(ds_usage.completion_tokens, Some(2));
        assert_eq!(ds_usage.reasoning_tokens, None);
        assert_eq!(ds_usage.total_tokens, Some(87));
        assert_eq!(ds_usage.unattributed_tokens, Some(59));

        let kimi_body = r#"{"id":"req-u2","model":"cbcn/kimi-k3.1-pro","usage":{"prompt_tokens":91,"completion_tokens":33,"reasoning_tokens":59,"total_tokens":183},"choices":[{"message":{"role":"assistant","content":"OK"}}]}"#;
        let kimi_adapter = InferHubAdapter::new(
            InferHubModel::Kimi,
            InferHubConfig::for_test(
                Some("https://api.inferhub.dev/v1".to_string()),
                Some("secret-value".to_string()),
                Some("kimi-k3.1-pro".to_string()),
            ),
            FakeTransport {
                result: Ok(HttpResponse {
                    status: 200,
                    body: kimi_body.to_string(),
                }),
            },
        );
        let kimi_resp = kimi_adapter.complete(&request("kimi-k3.1-pro"));
        let kimi_usage = kimi_resp.usage.expect("kimi usage");
        assert_eq!(kimi_usage.prompt_tokens, Some(91));
        assert_eq!(kimi_usage.completion_tokens, Some(33));
        assert_eq!(kimi_usage.reasoning_tokens, Some(59));
        assert_eq!(kimi_usage.total_tokens, Some(183));
        assert_eq!(kimi_usage.unattributed_tokens, Some(0));
    }

    #[test]
    fn parses_request_id_usage_and_records_model_drift() {
        let body = r#"{"id":"req-1","model":"deepseek/other","usage":{"prompt_tokens":2,"completion_tokens":3,"total_tokens":5},"choices":[{"message":{"role":"assistant","content":"ok"}}]}"#;
        let response = adapter(200, body).complete(&request("deepseek/flash-4.1"));
        assert_eq!(response.status, ModelResponseStatus::Drift);
        assert_eq!(
            response.model_identity_status,
            super::super::ModelIdentityStatus::Mismatch
        );
        assert_eq!(response.model_drift, Some(true));
        assert_eq!(
            response.observed_model_id.as_deref(),
            Some("deepseek/other")
        );
        assert_eq!(
            response.normalized_observed_model_id.as_deref(),
            Some("other")
        );
        assert_eq!(response.served_upstream.as_deref(), Some("deepseek"));
        assert_eq!(response.request_id.as_deref(), Some("req-1"));
        assert_eq!(
            response.usage.as_ref().and_then(|usage| usage.total_tokens),
            Some(5)
        );
    }

    #[test]
    fn deepseek_upstream_prefix_normalizes_without_drift_and_preserves_raw() {
        let deepseek = InferHubAdapter::new(
            InferHubModel::DeepSeek,
            InferHubConfig::for_test(
                Some("https://api.inferhub.dev/v1".to_string()),
                Some("secret-value".to_string()),
                Some("deepseek-v4.1-flash".to_string()),
            ),
            FakeTransport {
                result: Ok(HttpResponse {
                    status: 200,
                    body: r#"{"id":"req-ds","model":"cb/deepseek-v4.1-flash","choices":[{"message":{"role":"assistant","content":"OK"}}]}"#.to_string(),
                }),
            },
        );
        let response = deepseek.complete(&request("deepseek-v4.1-flash"));
        assert_eq!(response.status, ModelResponseStatus::Succeeded);
        assert_eq!(
            response.model_identity_status,
            super::super::ModelIdentityStatus::Verified
        );
        assert_eq!(response.model_drift, Some(false));
        assert_eq!(response.requested_model_id, "deepseek-v4.1-flash");
        assert_eq!(
            response.observed_model_id.as_deref(),
            Some("cb/deepseek-v4.1-flash")
        );
        assert_eq!(
            response.normalized_observed_model_id.as_deref(),
            Some("deepseek-v4.1-flash")
        );
        assert_eq!(response.served_upstream.as_deref(), Some("cb"));
    }

    #[test]
    fn kimi_upstream_prefix_normalizes_without_drift_and_detects_real_drift() {
        let kimi_match = InferHubAdapter::new(
            InferHubModel::Kimi,
            InferHubConfig::for_test(
                Some("https://api.inferhub.dev/v1".to_string()),
                Some("secret-value".to_string()),
                Some("kimi-k3.1-pro".to_string()),
            ),
            FakeTransport {
                result: Ok(HttpResponse {
                    status: 200,
                    body: r#"{"id":"req-kimi","model":"alicn/kimi-k3.1-pro","choices":[{"message":{"role":"assistant","content":"OK"}}]}"#.to_string(),
                }),
            },
        );
        let response = kimi_match.complete(&request("kimi-k3.1-pro"));
        assert_eq!(response.status, ModelResponseStatus::Succeeded);
        assert_eq!(
            response.model_identity_status,
            super::super::ModelIdentityStatus::Verified
        );
        assert_eq!(response.model_drift, Some(false));
        assert_eq!(response.requested_model_id, "kimi-k3.1-pro");
        assert_eq!(
            response.observed_model_id.as_deref(),
            Some("alicn/kimi-k3.1-pro")
        );
        assert_eq!(
            response.normalized_observed_model_id.as_deref(),
            Some("kimi-k3.1-pro")
        );
        assert_eq!(response.served_upstream.as_deref(), Some("alicn"));

        let kimi_drift = InferHubAdapter::new(
            InferHubModel::Kimi,
            InferHubConfig::for_test(
                Some("https://api.inferhub.dev/v1".to_string()),
                Some("secret-value".to_string()),
                Some("kimi-k3.1-pro".to_string()),
            ),
            FakeTransport {
                result: Ok(HttpResponse {
                    status: 200,
                    body: r#"{"id":"req-kimi-2","model":"alicn/kimi-k3","choices":[{"message":{"role":"assistant","content":"OK"}}]}"#.to_string(),
                }),
            },
        );
        let drift_response = kimi_drift.complete(&request("kimi-k3.1-pro"));
        assert_eq!(drift_response.status, ModelResponseStatus::Drift);
        assert_eq!(
            drift_response.model_identity_status,
            super::super::ModelIdentityStatus::Mismatch
        );
        assert_eq!(drift_response.model_drift, Some(true));
        assert_eq!(
            drift_response.observed_model_id.as_deref(),
            Some("alicn/kimi-k3")
        );
        assert_eq!(
            drift_response.normalized_observed_model_id.as_deref(),
            Some("kimi-k3")
        );
        assert_eq!(drift_response.served_upstream.as_deref(), Some("alicn"));

        let kimi_malformed = InferHubAdapter::new(
            InferHubModel::Kimi,
            InferHubConfig::for_test(
                Some("https://api.inferhub.dev/v1".to_string()),
                Some("secret-value".to_string()),
                Some("kimi-k3.1-pro".to_string()),
            ),
            FakeTransport {
                result: Ok(HttpResponse {
                    status: 200,
                    body: r#"{"id":"req-kimi-3","model":"alicn/","choices":[{"message":{"role":"assistant","content":"OK"}}]}"#.to_string(),
                }),
            },
        );
        let malformed_response = kimi_malformed.complete(&request("kimi-k3.1-pro"));
        assert_eq!(malformed_response.status, ModelResponseStatus::Drift);
        assert_eq!(
            malformed_response.model_identity_status,
            super::super::ModelIdentityStatus::Mismatch
        );
        assert_eq!(malformed_response.model_drift, Some(true));
        assert_eq!(malformed_response.normalized_observed_model_id, None);
    }

    #[test]
    fn response_does_not_retain_secret_or_raw_error_body() {
        let response = adapter(
            500,
            r#"{"error":{"message":"Bearer secret-value raw-response"}}"#,
        )
        .complete(&request("deepseek/flash-4.1"));
        let serialized = serde_json::to_string(&response).expect("response json");
        assert!(!serialized.contains("secret-value"));
        assert!(!serialized.contains("raw-response"));
    }

    #[test]
    fn deepseek_reference_model_is_blocked() {
        let adapter = InferHubAdapter::new(
            InferHubModel::DeepSeek,
            InferHubConfig::for_test(
                Some("https://inferhub.example/v1".to_string()),
                Some("secret-value".to_string()),
                Some("combo/ds1017".to_string()),
            ),
            FakeTransport {
                result: Err(TransportError::Network),
            },
        );
        let readiness = adapter.readiness();
        assert_eq!(readiness.status, ReadinessStatus::Blocked);
        assert_eq!(readiness.error_type, Some(ProviderError::ModelNotFound));
    }

    #[test]
    fn http_200_assistant_content_with_model_not_found_succeeds() {
        let body = r#"{"id":"req-mnf","model":"deepseek/flash-4.1","choices":[{"message":{"role":"assistant","content":"The service handles model not found and model_not_found errors."}}]}"#;
        let response = adapter(200, body).complete(&request("deepseek/flash-4.1"));
        assert_eq!(response.status, ModelResponseStatus::Succeeded);
        assert_eq!(response.error_type, None);
        assert!(response.text.contains("model not found"));
    }

    #[test]
    fn http_200_explicit_error_object_with_code_maps_to_model_not_found() {
        let body = r#"{"error":{"code":"model_not_found","message":"unknown model"}}"#;
        let response = adapter(200, body).complete(&request("deepseek/flash-4.1"));
        assert_eq!(response.status, ModelResponseStatus::Failed);
        assert_eq!(response.error_type, Some(ProviderError::ModelNotFound));
    }

    #[test]
    fn http_200_empty_and_malformed_json_are_invalid_response() {
        let empty = adapter(200, "").complete(&request("deepseek/flash-4.1"));
        let malformed = adapter(200, "{broken").complete(&request("deepseek/flash-4.1"));
        assert_eq!(empty.status, ModelResponseStatus::Failed);
        assert_eq!(empty.error_type, Some(ProviderError::InvalidResponse));
        assert_eq!(malformed.status, ModelResponseStatus::Failed);
        assert_eq!(malformed.error_type, Some(ProviderError::InvalidResponse));
    }

    #[test]
    fn body_read_timeout_maps_to_timeout_error() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        use std::thread;

        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let address = listener.local_addr().expect("local addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_server = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request_buf = [0u8; 1024];
                let _ = stream.read(&mut request_buf);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{\"id\":\"partial",
                );
                let _ = stream.flush();
                let started = Instant::now();
                while !stop_server.load(Ordering::Relaxed)
                    && started.elapsed() < Duration::from_secs(2)
                {
                    thread::sleep(Duration::from_millis(20));
                }
            }
        });

        let result = ReqwestTransport.post_json(
            &format!("http://{address}/chat/completions"),
            "test-only-local-key",
            &json!({"model":"deepseek/flash-4.1","messages":[]}),
            Duration::from_millis(200),
        );
        stop.store(true, Ordering::Relaxed);
        let _ = handle.join();

        assert_eq!(result, Err(TransportError::Timeout));
    }

    #[test]
    fn config_debug_redacts_api_key() {
        let config = InferHubConfig::for_test(
            Some("https://inferhub.example".to_string()),
            Some("secret-inferhub-key".to_string()),
            Some("deepseek/flash-4.1".to_string()),
        );
        let debug = format!("{config:?}");
        assert!(!debug.contains("secret-inferhub-key"));
        assert!(debug.contains("[REDACTED]"));
    }

    #[test]
    fn control_chars_in_api_key_block_before_transport_without_leak() {
        #[derive(Clone)]
        struct PanicTransport;

        impl HttpTransport for PanicTransport {
            fn post_json(
                &self,
                _url: &str,
                _api_key: &str,
                _payload: &Value,
                _timeout: Duration,
            ) -> Result<HttpResponse, TransportError> {
                panic!("transport must not be called with an invalid API key");
            }
        }

        let adapter = InferHubAdapter::new(
            InferHubModel::DeepSeek,
            InferHubConfig::for_test(
                Some("https://inferhub.example".to_string()),
                Some("secret-value\r\nX-Injected: 1".to_string()),
                Some("deepseek/flash-4.1".to_string()),
            ),
            PanicTransport,
        );
        let readiness = adapter.readiness();
        assert_eq!(readiness.status, ReadinessStatus::Blocked);
        assert_eq!(
            readiness.error_type,
            Some(ProviderError::MissingConfiguration)
        );
        assert!(!serde_json::to_string(&readiness)
            .expect("readiness json")
            .contains("secret-value"));

        let response = adapter.complete(&request("deepseek/flash-4.1"));
        assert_eq!(response.status, ModelResponseStatus::Blocked);
        assert_eq!(
            response.error_type,
            Some(ProviderError::MissingConfiguration)
        );
        assert!(!serde_json::to_string(&response)
            .expect("response json")
            .contains("secret-value"));
    }
}
