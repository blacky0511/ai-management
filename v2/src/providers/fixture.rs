#![allow(dead_code)]

use super::{
    ready_readiness, success_response, ModelProvider, ModelRequest, ModelResponse,
    ProviderCapability, Readiness,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct FixtureProvider;

impl ModelProvider for FixtureProvider {
    fn provider_id(&self) -> &str {
        "fixture"
    }

    fn model_id(&self) -> Option<&str> {
        Some("fixture-model")
    }

    fn capability(&self) -> ProviderCapability {
        ProviderCapability {
            supports_structured_json: true,
            supports_tools: false,
            transport: "deterministic".to_string(),
        }
    }

    fn complete(&self, request: &ModelRequest) -> ModelResponse {
        success_response(
            self.provider_id(),
            &request.model_id,
            self.model_id().map(str::to_string),
            "fixture-ok".to_string(),
            Some(serde_json::json!({ "fixture": true })),
            Some("fixture-request".to_string()),
            None,
            0,
        )
    }

    fn readiness(&self) -> Readiness {
        ready_readiness(self.provider_id(), "Deterministic Fixture", self.model_id())
    }
}
