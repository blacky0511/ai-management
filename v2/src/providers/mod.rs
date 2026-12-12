//! Provider contracts and adapters used by the later model-backed gates.
//!
//! The Core Council depends only on the types and trait in this module. Each
//! adapter owns its provider-specific transport and response parsing.

#![allow(dead_code)]

pub mod cli_agents;
pub mod codex;
pub mod codex_app_server;
pub mod fixture;
pub mod inferhub;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use std::path::Path;

#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderError {
    MissingConfiguration,
    UnconfirmedModelId,
    AuthenticationFailed,
    PermissionDenied,
    EndpointError,
    ModelNotFound,
    Timeout,
    NetworkFailed,
    ProviderError,
    InvalidResponse,
    ToolUnavailable,
}

impl ProviderError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MissingConfiguration => "missing_configuration",
            Self::UnconfirmedModelId => "unconfirmed_model_id",
            Self::AuthenticationFailed => "authentication_failed",
            Self::PermissionDenied => "permission_denied",
            Self::EndpointError => "endpoint_error",
            Self::ModelNotFound => "model_not_found",
            Self::Timeout => "timeout",
            Self::NetworkFailed => "network_failed",
            Self::ProviderError => "provider_error",
            Self::InvalidResponse => "invalid_response",
            Self::ToolUnavailable => "tool_unavailable",
        }
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelResponseStatus {
    Succeeded,
    Blocked,
    Failed,
    Drift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessStatus {
    Ready,
    Blocked,
}

/// Normalized provider token usage metadata.
///
/// Recording rules:
/// - Provider-reported `total_tokens` is preserved verbatim and never overwritten.
/// - `reasoning_tokens` may be a subset of `completion_tokens` (for example under
///   `completion_tokens_details.reasoning_tokens`), so callers must never synthesize
///   `total_tokens` by naively summing `prompt_tokens + completion_tokens + reasoning_tokens`.
/// - Raw provider responses, raw reasoning text, API keys, OAuth tokens, and
///   Authorization headers are never stored here.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Usage {
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub unattributed_tokens: Option<u64>,
}

impl Usage {
    pub fn from_json_value(value: &Value) -> Option<Self> {
        let usage = value.get("usage")?.as_object()?;
        let prompt_tokens = usage
            .get("prompt_tokens")
            .or_else(|| usage.get("input_tokens"))
            .and_then(Value::as_u64);
        let completion_tokens = usage
            .get("completion_tokens")
            .or_else(|| usage.get("output_tokens"))
            .and_then(Value::as_u64);
        let reasoning_tokens = usage
            .get("reasoning_tokens")
            .or_else(|| {
                usage
                    .get("completion_tokens_details")
                    .and_then(|details| details.get("reasoning_tokens"))
            })
            .or_else(|| {
                usage
                    .get("output_tokens_details")
                    .and_then(|details| details.get("reasoning_tokens"))
            })
            .and_then(Value::as_u64);
        let total_tokens = usage.get("total_tokens").and_then(Value::as_u64);
        let unattributed_tokens = match (prompt_tokens, completion_tokens, total_tokens) {
            (Some(prompt), Some(completion), Some(total)) => {
                let base = prompt.saturating_add(completion);
                if total <= base {
                    Some(0)
                } else if let Some(reasoning) = reasoning_tokens {
                    let with_reasoning = base.saturating_add(reasoning);
                    if with_reasoning <= total {
                        Some(total - with_reasoning)
                    } else {
                        Some(total.saturating_sub(base))
                    }
                } else {
                    Some(total - base)
                }
            }
            _ => None,
        };
        let parsed = Self {
            prompt_tokens,
            completion_tokens,
            reasoning_tokens,
            total_tokens,
            unattributed_tokens,
        };
        (parsed.prompt_tokens.is_some()
            || parsed.completion_tokens.is_some()
            || parsed.reasoning_tokens.is_some()
            || parsed.total_tokens.is_some())
        .then_some(parsed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    CouncilReview,
    #[default]
    WorkerRun,
    WorkerExecution,
}

impl ExecutionMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CouncilReview => "council_review",
            Self::WorkerRun => "worker_run",
            Self::WorkerExecution => "worker_execution",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelRequest {
    pub provider_id: String,
    pub model_id: String,
    pub system_prompt: String,
    pub user_prompt: String,
    pub frozen_packet_hash: String,
    pub timeout_seconds: u64,
    #[serde(default)]
    pub execution_mode: ExecutionMode,
    pub metadata: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubprocessDiagnostic {
    pub command_basename: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub stderr_summary: Option<String>,
    pub stdout_summary: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelIdentityStatus {
    Verified,
    Mismatch,
    Unobserved,
}

impl ModelIdentityStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Mismatch => "mismatch",
            Self::Unobserved => "unobserved",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedObservedModel {
    pub normalized_observed_model_id: Option<String>,
    pub served_upstream: Option<String>,
    pub model_identity_status: ModelIdentityStatus,
    pub model_drift: Option<bool>,
}

pub fn normalize_exact_observed_model(
    requested_model_id: &str,
    observed_model_id: Option<&str>,
) -> NormalizedObservedModel {
    let Some(observed) = observed_model_id else {
        return NormalizedObservedModel {
            normalized_observed_model_id: None,
            served_upstream: None,
            model_identity_status: ModelIdentityStatus::Unobserved,
            model_drift: None,
        };
    };
    let matches = observed == requested_model_id;
    NormalizedObservedModel {
        normalized_observed_model_id: Some(observed.to_string()),
        served_upstream: None,
        model_identity_status: if matches {
            ModelIdentityStatus::Verified
        } else {
            ModelIdentityStatus::Mismatch
        },
        model_drift: Some(!matches),
    }
}

pub fn normalize_inferhub_observed_model(
    requested_model_id: &str,
    observed_model_id: Option<&str>,
) -> NormalizedObservedModel {
    let Some(raw) = observed_model_id else {
        return NormalizedObservedModel {
            normalized_observed_model_id: None,
            served_upstream: None,
            model_identity_status: ModelIdentityStatus::Unobserved,
            model_drift: None,
        };
    };

    if raw.is_empty()
        || raw != raw.trim()
        || raw.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        || raw.split('/').any(str::is_empty)
    {
        return NormalizedObservedModel {
            normalized_observed_model_id: None,
            served_upstream: None,
            model_identity_status: ModelIdentityStatus::Mismatch,
            model_drift: Some(true),
        };
    }

    if raw == requested_model_id {
        let served_upstream = raw
            .rsplit_once('/')
            .map(|(prefix, _)| prefix.to_string())
            .filter(|prefix| !prefix.is_empty());
        return NormalizedObservedModel {
            normalized_observed_model_id: Some(raw.to_string()),
            served_upstream,
            model_identity_status: ModelIdentityStatus::Verified,
            model_drift: Some(false),
        };
    }

    let suffix_pattern = format!("/{requested_model_id}");
    if let Some(upstream) = raw.strip_suffix(&suffix_pattern) {
        if !upstream.is_empty() {
            return NormalizedObservedModel {
                normalized_observed_model_id: Some(requested_model_id.to_string()),
                served_upstream: Some(upstream.to_string()),
                model_identity_status: ModelIdentityStatus::Verified,
                model_drift: Some(false),
            };
        }
    }

    if let Some((upstream, model_part)) = raw.rsplit_once('/') {
        let matches = model_part == requested_model_id;
        return NormalizedObservedModel {
            normalized_observed_model_id: Some(model_part.to_string()),
            served_upstream: Some(upstream.to_string()),
            model_identity_status: if matches {
                ModelIdentityStatus::Verified
            } else {
                ModelIdentityStatus::Mismatch
            },
            model_drift: Some(!matches),
        };
    }

    NormalizedObservedModel {
        normalized_observed_model_id: Some(raw.to_string()),
        served_upstream: None,
        model_identity_status: ModelIdentityStatus::Mismatch,
        model_drift: Some(true),
    }
}

pub fn command_basename(command: &str) -> String {
    Path::new(command)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| command.to_string())
}

/// Error message used when a model responds exclusively with raw internal tool-call / reasoning
/// markup (for example DeepSeek `<｜｜DSML｜｜ calls>` or `<tool_call>`) and produces no user-facing
/// answer after sanitization.
pub const RAW_TOOL_MARKUP_ONLY_ERROR: &str =
    "model emitted raw internal tool-call markup without an answer";

/// Strips leaked model-internal tool-call and reasoning markup (DeepSeek DSML blocks, DeepSeek/Kimi
/// pipe special tokens, `<tool_call>`, `<function_calls>`, `<think>`, etc.) from any model output
/// so raw machine markup never leaks into web chat, Telegram, council decisions, reviews, or logs.
pub fn strip_leaked_tool_markup(raw: &str) -> String {
    const PAIRED_SPECIAL_BLOCKS: [(&str, &str); 7] = [
        ("<｜tool▁calls▁begin｜>", "<｜tool▁calls▁end｜>"),
        ("<｜tool▁call▁begin｜>", "<｜tool▁call▁end｜>"),
        ("<|tool_calls_section_begin|>", "<|tool_calls_section_end|>"),
        ("<|tool_call_begin|>", "<|tool_call_end|>"),
        ("<|tool_call|>", "<|/tool_call|>"),
        ("<|call|>", "<|/call|>"),
        ("<|thought|>", "<|/thought|>"),
    ];
    const SINGLE_SPECIAL_TOKENS: [&str; 13] = [
        "<｜begin▁of▁sentence｜>",
        "<｜end▁of▁sentence｜>",
        "<｜User｜>",
        "<｜Assistant｜>",
        "<｜tool▁sep｜>",
        "<｜tool▁outputs▁begin｜>",
        "<｜tool▁outputs▁end｜>",
        "<｜tool▁output▁begin｜>",
        "<｜tool▁output▁end｜>",
        "<|im_start|>",
        "<|im_end|>",
        "<|endoftext|>",
        "<|eot_id|>",
    ];

    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;

    while !rest.is_empty() {
        let Some(lt_pos) = rest.find('<') else {
            out.push_str(rest);
            break;
        };
        if lt_pos > 0 {
            out.push_str(&rest[..lt_pos]);
            rest = &rest[lt_pos..];
        }

        // 1. DeepSeek DSML tags/blocks (e.g. `<｜｜DSML｜｜ calls>...</｜｜DSML｜｜ calls>`).
        if let Some((is_close, tag_name, tag_len)) = parse_dsml_tag(rest) {
            if is_close {
                rest = &rest[tag_len..];
            } else {
                rest = skip_dsml_block(&rest[tag_len..], &tag_name);
            }
            continue;
        }

        // 2. Paired special tool/thought tokens (`<｜tool▁calls▁begin｜>...`, `<|tool_call|>...`).
        if let Some((open_tok, close_tok)) = PAIRED_SPECIAL_BLOCKS
            .iter()
            .find(|(open_tok, _)| rest.starts_with(*open_tok))
        {
            let after_open = &rest[open_tok.len()..];
            rest = match after_open.find(close_tok) {
                Some(end_pos) => &after_open[end_pos + close_tok.len()..],
                None => "",
            };
            continue;
        }

        // 3. Standalone model control tokens (`<｜begin▁of▁sentence｜>`, `<|im_end|>`, etc.).
        if let Some(tok) = SINGLE_SPECIAL_TOKENS
            .iter()
            .find(|tok| rest.starts_with(**tok))
        {
            rest = &rest[tok.len()..];
            continue;
        }

        // 4. XML-style leaked internal tool-call & reasoning blocks (`<tool_call>`, `<think>`, etc.).
        if let Some((is_close, tag_name, self_closing, tag_len)) = parse_leaked_xml_tag(rest) {
            if is_close || self_closing {
                rest = &rest[tag_len..];
            } else {
                rest = skip_leaked_xml_block(&rest[tag_len..], tag_name);
            }
            continue;
        }

        // Normal `<` character (HTML, comparison operator, generic type, etc.): preserve verbatim.
        out.push('<');
        rest = &rest[1..];
    }

    // Collapse runs of 3+ blank lines left behind by removed blocks.
    let mut normalized = String::with_capacity(out.len());
    let mut newline_run = 0usize;
    for ch in out.chars() {
        if ch == '\r' {
            continue;
        }
        if ch == '\n' {
            newline_run += 1;
            if newline_run <= 2 {
                normalized.push('\n');
            }
        } else {
            newline_run = 0;
            normalized.push(ch);
        }
    }
    normalized.trim().to_string()
}

fn consume_ascii_ws(s: &str, mut idx: usize) -> usize {
    while let Some(ch) = s[idx..].chars().next() {
        if ch == ' ' || ch == '\t' {
            idx += ch.len_utf8();
        } else {
            break;
        }
    }
    idx
}

fn consume_pipes(s: &str, mut idx: usize) -> (usize, usize) {
    let mut count = 0usize;
    while let Some(ch) = s[idx..].chars().next() {
        if ch == '|' || ch == '｜' {
            idx += ch.len_utf8();
            count += 1;
        } else {
            break;
        }
    }
    (idx, count)
}

/// Parses a DeepSeek DSML tag at the start of `s`, such as `<｜｜DSML｜｜ calls>` or
/// `</｜DSML｜function_calls>`, returning `(is_close, lowercase_tag_name, total_byte_len)`.
fn parse_dsml_tag(s: &str) -> Option<(bool, String, usize)> {
    if !s.starts_with('<') {
        return None;
    }
    let mut idx = 1;
    let is_close = if s[idx..].starts_with('/') {
        idx += 1;
        true
    } else {
        false
    };
    idx = consume_ascii_ws(s, idx);
    let (next_idx, left_pipes) = consume_pipes(s, idx);
    if left_pipes == 0 {
        return None;
    }
    idx = consume_ascii_ws(s, next_idx);
    let after_left = s.get(idx..idx + 4)?;
    if !after_left.eq_ignore_ascii_case("dsml") {
        return None;
    }
    idx += 4;
    idx = consume_ascii_ws(s, idx);
    let (after_right, right_pipes) = consume_pipes(s, idx);
    if right_pipes == 0 {
        return None;
    }
    idx = consume_ascii_ws(s, after_right);
    let name_start = idx;
    while let Some(ch) = s[idx..].chars().next() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            idx += ch.len_utf8();
        } else {
            break;
        }
    }
    let tag_name = s[name_start..idx].to_ascii_lowercase();
    let close_rel = s[idx..].find('>')?;
    Some((is_close, tag_name, idx + close_rel + 1))
}

fn skip_dsml_block<'a>(mut rest: &'a str, open_tag_name: &str) -> &'a str {
    let mut depth = 1usize;
    while !rest.is_empty() {
        let Some(lt_pos) = rest.find('<') else {
            return "";
        };
        rest = &rest[lt_pos..];
        if let Some((is_close, tag_name, tag_len)) = parse_dsml_tag(rest) {
            rest = &rest[tag_len..];
            if !open_tag_name.is_empty() && tag_name == open_tag_name {
                if is_close {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return rest;
                    }
                } else {
                    depth += 1;
                }
            }
        } else {
            rest = &rest[1..];
        }
    }
    ""
}

fn parse_leaked_xml_tag(s: &str) -> Option<(bool, &'static str, bool, usize)> {
    const LEAKED_XML_TAGS: [&str; 10] = [
        "antml:function_calls",
        "antml:invoke",
        "function_calls",
        "function_call",
        "tool_calls",
        "tool_call",
        "thinking",
        "thought",
        "reasoning",
        "think",
    ];
    if !s.starts_with('<') {
        return None;
    }
    let mut idx = 1;
    let is_close = if s[idx..].starts_with('/') {
        idx += 1;
        true
    } else {
        false
    };
    let tail = &s[idx..];
    let matched_tag = LEAKED_XML_TAGS.iter().copied().find(|tag| {
        if tail.len() < tag.len() || !tail.is_char_boundary(tag.len()) {
            return false;
        }
        if !tail[..tag.len()].eq_ignore_ascii_case(tag) {
            return false;
        }
        matches!(
            tail[tag.len()..].chars().next(),
            Some('>') | Some('/') | Some(' ') | Some('\t') | Some('\n') | Some('\r')
        )
    })?;
    let after_name = idx + matched_tag.len();
    let close_rel = s[after_name..].find('>')?;
    let close_pos = after_name + close_rel;
    let self_closing = !is_close && s[after_name..close_pos].trim_end().ends_with('/');
    Some((is_close, matched_tag, self_closing, close_pos + 1))
}

fn skip_leaked_xml_block<'a>(mut rest: &'a str, open_tag: &str) -> &'a str {
    let mut depth = 1usize;
    while !rest.is_empty() {
        let Some(lt_pos) = rest.find('<') else {
            return "";
        };
        rest = &rest[lt_pos..];
        if let Some((is_close, tag_name, self_closing, tag_len)) = parse_leaked_xml_tag(rest) {
            rest = &rest[tag_len..];
            if tag_name == open_tag && !self_closing {
                if is_close {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return rest;
                    }
                } else {
                    depth += 1;
                }
            }
        } else {
            rest = &rest[1..];
        }
    }
    ""
}

/// Secret-redacted, single-line form of a diagnostic, clipped to 200 characters for logs and
/// error fields. Do not use it for content that must reach a model whole: see
/// `redact_secrets_in_text`.
pub fn redact_diagnostic_text(raw: &str) -> Option<String> {
    redact_secrets_in_text(raw).map(|text| text.chars().take(200).collect())
}

/// Same redaction as `redact_diagnostic_text` (reasoning lines dropped, credentials and
/// secret key/values masked, lines joined with " | ", whitespace collapsed) without the
/// 200-character clip. Callers bound the length themselves and can report that they did.
/// The Council used the clipped form for task text, so every description reached the
/// models cut at 200 characters with no truncation flag (D-027 step 3 fix).
pub fn redact_secrets_in_text(raw: &str) -> Option<String> {
    let stripped = strip_leaked_tool_markup(raw);
    let mut filtered_lines = Vec::new();
    for line in stripped.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_reasoning_json_line(trimmed) {
            continue;
        }
        filtered_lines.push(trimmed);
    }
    if filtered_lines.is_empty() {
        return None;
    }

    let mut sanitized = filtered_lines.join(" | ");
    for secret_env in [
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
        "V2_INFERHUB_API_KEY",
        "INFERHUB_API_KEY",
        "DSH_INFERHUB_API_KEY",
        "V2_GEMINI_API_KEY",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
    ] {
        if let Ok(secret) = std::env::var(secret_env) {
            let secret = secret.trim();
            if !secret.is_empty() {
                sanitized = sanitized.replace(secret, "[REDACTED]");
            }
        }
    }

    sanitized = redact_header_values(&sanitized, "authorization");
    sanitized = redact_header_values(&sanitized, "cookie");
    sanitized = redact_header_values(&sanitized, "set-cookie");
    sanitized = redact_bearer_tokens(&sanitized);
    sanitized = redact_key_value_secrets(&sanitized);
    sanitized = redact_secret_prefixes(&sanitized);
    sanitized = redact_named_secret_assignments(&sanitized);
    sanitized = redact_embedded_secret_prefixes(&sanitized);
    sanitized = redact_url_credentials(&sanitized);
    sanitized = redact_private_key_blocks(&sanitized);

    let collapsed = sanitized.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        None
    } else {
        Some(collapsed)
    }
}

/// Redacts secrets from multi-line Markdown/text content while preserving line breaks,
/// indentation, and full length (no 200-character clip, no `" | "` flattening).
pub fn redact_secrets_preserving_newlines(raw: &str) -> String {
    let stripped = strip_leaked_tool_markup(raw);
    let mut sanitized = redact_private_key_blocks(&stripped);
    for secret_env in [
        "OPENAI_API_KEY",
        "CODEX_API_KEY",
        "V2_INFERHUB_API_KEY",
        "INFERHUB_API_KEY",
        "DSH_INFERHUB_API_KEY",
        "V2_GEMINI_API_KEY",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
    ] {
        if let Ok(secret) = std::env::var(secret_env) {
            let secret = secret.trim();
            if !secret.is_empty() {
                sanitized = sanitized.replace(secret, "[REDACTED]");
            }
        }
    }

    let mut out_lines = Vec::new();
    for line in sanitized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out_lines.push(String::new());
            continue;
        }
        if is_reasoning_json_line(trimmed) {
            continue;
        }
        let mut s = redact_header_values(line, "authorization");
        s = redact_header_values(&s, "cookie");
        s = redact_header_values(&s, "set-cookie");
        s = redact_bearer_tokens(&s);
        s = redact_key_value_secrets(&s);
        s = redact_named_secret_assignments(&s);
        s = redact_embedded_secret_prefixes(&s);
        s = redact_url_credentials(&s);
        out_lines.push(s);
    }
    out_lines.join("\n").trim().to_string()
}

fn is_reasoning_json_line(line: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return false;
    };
    json_value_contains_reasoning(&value)
}

fn json_value_contains_reasoning(value: &Value) -> bool {
    match value {
        Value::Object(object) => {
            if object.contains_key("reasoning")
                || object.contains_key("reasoning_content")
                || object.contains_key("thinking")
                || object.contains_key("thought")
            {
                return true;
            }
            if object
                .get("type")
                .and_then(Value::as_str)
                .map(|kind| {
                    let lower = kind.to_ascii_lowercase();
                    lower.contains("reasoning") || lower.contains("thinking")
                })
                .unwrap_or(false)
            {
                return true;
            }
            object.values().any(json_value_contains_reasoning)
        }
        Value::Array(items) => items.iter().any(json_value_contains_reasoning),
        _ => false,
    }
}

pub fn redact_bearer_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;

    while cursor < input.len() {
        if let Some(rel_pos) = lower[cursor..].find("bearer") {
            let pos = cursor + rel_pos;
            let boundary_before = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
            let after_keyword = pos + "bearer".len();
            let ws_len: usize = input[after_keyword..]
                .chars()
                .take_while(|ch| ch.is_whitespace())
                .map(char::len_utf8)
                .sum();

            if boundary_before && ws_len > 0 {
                let token_start = after_keyword + ws_len;
                let token_len: usize = input[token_start..]
                    .chars()
                    .take_while(|ch| {
                        !ch.is_whitespace() && !matches!(ch, '"' | '\'' | ',' | ';' | ')' | '}')
                    })
                    .map(char::len_utf8)
                    .sum();
                if token_len > 0 {
                    output.push_str(&input[cursor..pos]);
                    output.push_str("Bearer [REDACTED]");
                    cursor = token_start + token_len;
                    continue;
                }
            }
            output.push_str(&input[cursor..after_keyword]);
            cursor = after_keyword;
        } else {
            output.push_str(&input[cursor..]);
            break;
        }
    }

    output
}

fn redact_header_values(input: &str, header_name: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let needle = format!("{header_name}:");
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;

    while cursor < input.len() {
        if let Some(rel_pos) = lower[cursor..].find(&needle) {
            let pos = cursor + rel_pos;
            let boundary_before =
                pos == 0 || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'-');
            let after_colon = pos + needle.len();
            if boundary_before {
                let val_end = input[after_colon..]
                    .find(['|', '\n', '\r', ';', '"', '}'])
                    .map(|offset| after_colon + offset)
                    .unwrap_or(input.len());
                output.push_str(&input[cursor..after_colon]);
                output.push_str(" [REDACTED]");
                cursor = val_end;
                continue;
            }
            output.push_str(&input[cursor..after_colon]);
            cursor = after_colon;
        } else {
            output.push_str(&input[cursor..]);
            break;
        }
    }

    output
}

fn redact_key_value_secrets(input: &str) -> String {
    let mut result = input.to_string();
    for key in [
        "api_key",
        "apikey",
        "access_token",
        "refresh_token",
        "token",
        "secret",
        "password",
    ] {
        result = redact_kv_key(&result, key);
    }
    result
}

fn redact_kv_key(input: &str, key: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;

    while cursor < input.len() {
        if let Some(rel_pos) = lower[cursor..].find(key) {
            let pos = cursor + rel_pos;
            let boundary_before =
                pos == 0 || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_');
            let after_key = pos + key.len();
            let rest = &input[after_key..];
            let sep_len = if rest.starts_with('=') || rest.starts_with(':') {
                1
            } else if rest.starts_with("\":") {
                2
            } else {
                0
            };
            if boundary_before && sep_len > 0 {
                let mut val_start = after_key + sep_len;
                let ws_and_quote: usize = input[val_start..]
                    .chars()
                    .take_while(|ch| ch.is_whitespace() || *ch == '"' || *ch == '\'')
                    .map(char::len_utf8)
                    .sum();
                val_start += ws_and_quote;
                let val_len: usize = input[val_start..]
                    .chars()
                    .take_while(|ch| {
                        !ch.is_whitespace()
                            && !matches!(ch, '"' | '\'' | ',' | ';' | ')' | '}' | '|')
                    })
                    .map(char::len_utf8)
                    .sum();
                if val_len > 0 {
                    output.push_str(&input[cursor..val_start]);
                    output.push_str("[REDACTED]");
                    cursor = val_start + val_len;
                    continue;
                }
            }
            output.push_str(&input[cursor..after_key]);
            cursor = after_key;
        } else {
            output.push_str(&input[cursor..]);
            break;
        }
    }

    output
}

fn redact_secret_prefixes(input: &str) -> String {
    input
        .split_whitespace()
        .map(|word| {
            let trimmed = word.trim_matches(|ch: char| {
                matches!(
                    ch,
                    '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'
                )
            });
            let looks_secret = (trimmed.starts_with("sk-") && trimmed.len() > 8)
                || (trimmed.starts_with("ghp_") && trimmed.len() > 8)
                || (trimmed.starts_with("xoxb-") && trimmed.len() > 8)
                || (trimmed.starts_with("AQ.") && trimmed.len() > 14)
                || (trimmed.starts_with("eyJ") && trimmed.matches('.').count() >= 2);
            if looks_secret {
                "[REDACTED]".to_string()
            } else {
                word.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// True for a name whose value is a credential: `DB_PASSWORD`, `client_secret`, `GITHUB_TOKEN`,
/// `ANTHROPIC_API_KEY`, `비밀번호`. `redact_kv_key` only matches such a word when no letter, digit
/// or `_` precedes it, so `DB_PASSWORD=...` went through unmasked.
fn is_secret_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if ["비밀번호", "패스워드", "암호", "비번"]
        .iter()
        .any(|word| lower.ends_with(word))
    {
        return true;
    }
    if [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "api_key",
        "apikey",
        "private_key",
        "secret_key",
        "access_key",
    ]
    .iter()
    .any(|suffix| lower.ends_with(suffix))
    {
        return true;
    }
    // `SOME_KEY` in environment-variable style. Lower-case `primary_key: id` is left alone.
    name.len() > 4
        && name.ends_with("_KEY")
        && name
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
}

fn is_secret_value_end(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '"' | '\'' | '`' | ',' | ';' | ')' | '}' | '|')
}

/// Masks the value of `NAME=value` and `NAME: value` when `NAME` reads as a credential name.
fn redact_named_secret_assignments(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let is_name_char = |ch: char| ch.is_alphanumeric() || ch == '_';
    let is_quote_or_space = |ch: char| matches!(ch, '"' | '\'' | '`' | ' ');
    let mut output = String::with_capacity(input.len());
    let mut index = 0;
    while index < chars.len() {
        if !is_name_char(chars[index]) {
            output.push(chars[index]);
            index += 1;
            continue;
        }
        let name_start = index;
        while index < chars.len() && is_name_char(chars[index]) {
            index += 1;
        }
        let name: String = chars[name_start..index].iter().collect();
        output.push_str(&name);
        if !is_secret_name(&name) {
            continue;
        }
        // An optional closing quote of the name, `=` or `:`, then spaces and an opening quote.
        let mut cursor = index;
        while cursor < chars.len() && is_quote_or_space(chars[cursor]) {
            cursor += 1;
        }
        if cursor >= chars.len() || !matches!(chars[cursor], '=' | ':') {
            continue;
        }
        cursor += 1;
        while cursor < chars.len() && is_quote_or_space(chars[cursor]) {
            cursor += 1;
        }
        let value_start = cursor;
        while cursor < chars.len() && !is_secret_value_end(chars[cursor]) {
            cursor += 1;
        }
        if cursor == value_start {
            continue;
        }
        output.extend(&chars[index..value_start]);
        output.push_str("[REDACTED]");
        index = cursor;
    }
    output
}

/// Masks a token that starts with a known credential prefix wherever a word can start, not only
/// after whitespace: inside backticks, after `=` or `:`, in a URL query.
fn redact_embedded_secret_prefixes(input: &str) -> String {
    const PREFIXES: [&str; 10] = [
        "sk-",
        "ghp_",
        "ghs_",
        "gho_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "AKIA",
        "AIza",
        "AQ.",
    ];
    let is_token_char = |ch: char| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-';
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    let mut previous: Option<char> = None;
    while let Some(first) = rest.chars().next() {
        let at_word_start = !previous.is_some_and(is_token_char);
        let matched = if at_word_start {
            PREFIXES.iter().find(|prefix| rest.starts_with(**prefix))
        } else {
            None
        };
        if let Some(prefix) = matched {
            let tail_len: usize = rest[prefix.len()..]
                .chars()
                .take_while(|ch| is_token_char(*ch))
                .map(char::len_utf8)
                .sum();
            let token_len = prefix.len() + tail_len;
            let token = &rest[..token_len];
            // A real key is long and carries digits; `sk-learn` and `AKIA` alone are words.
            if token_len >= prefix.len() + 12 && token.chars().any(|ch| ch.is_ascii_digit()) {
                output.push_str("[REDACTED]");
                previous = Some(']');
                rest = &rest[token_len..];
                continue;
            }
        }
        output.push(first);
        previous = Some(first);
        rest = &rest[first.len_utf8()..];
    }
    output
}

/// Masks the password of `scheme://user:password@host`.
fn redact_url_credentials(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(scheme_at) = rest.find("://") {
        let authority_start = scheme_at + "://".len();
        output.push_str(&rest[..authority_start]);
        rest = &rest[authority_start..];
        let authority_len = rest
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '/' | '"' | '\'' | '`' | '|'))
            .unwrap_or(rest.len());
        let authority = &rest[..authority_len];
        let password = authority
            .rfind('@')
            .and_then(|at| authority[..at].find(':').map(|colon| (colon, at)));
        if let Some((colon, at)) = password {
            output.push_str(&authority[..=colon]);
            output.push_str("[REDACTED]");
            output.push_str(&authority[at..]);
        } else {
            output.push_str(authority);
        }
        rest = &rest[authority_len..];
    }
    output.push_str(rest);
    output
}

/// Masks a PEM private key block. A block without its end line is masked to the end of the text.
fn redact_private_key_blocks(input: &str) -> String {
    const BEGIN: &str = "-----BEGIN ";
    const END: &str = "-----END ";
    const DASHES: &str = "-----";
    let mut output = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(begin) = rest.find(BEGIN) {
        let label_start = begin + BEGIN.len();
        let header_end = rest[label_start..]
            .find(DASHES)
            .filter(|label_len| rest[label_start..label_start + label_len].contains("PRIVATE KEY"))
            .map(|label_len| label_start + label_len + DASHES.len());
        let Some(header_end) = header_end else {
            output.push_str(&rest[..label_start]);
            rest = &rest[label_start..];
            continue;
        };
        output.push_str(&rest[..begin]);
        output.push_str("[REDACTED]");
        let body = &rest[header_end..];
        rest = body
            .find(END)
            .and_then(|end| {
                let footer = &body[end + END.len()..];
                footer
                    .find(DASHES)
                    .map(|close| &footer[close + DASHES.len()..])
            })
            .unwrap_or("");
    }
    output.push_str(rest);
    output
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelResponse {
    pub provider_id: String,
    pub requested_model_id: String,
    pub observed_model_id: Option<String>,
    pub normalized_observed_model_id: Option<String>,
    pub served_upstream: Option<String>,
    pub model_identity_status: ModelIdentityStatus,
    pub text: String,
    pub structured_json: Option<Value>,
    pub request_id: Option<String>,
    pub usage: Option<Usage>,
    pub latency_ms: u128,
    pub status: ModelResponseStatus,
    pub error_type: Option<ProviderError>,
    pub error_message: Option<String>,
    pub model_drift: Option<bool>,
    pub diagnostic: Option<SubprocessDiagnostic>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderCapability {
    pub supports_structured_json: bool,
    pub supports_tools: bool,
    pub transport: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Readiness {
    pub provider_id: String,
    pub model_display_name: String,
    pub requested_model_id: Option<String>,
    pub observed_model_id: Option<String>,
    pub status: ReadinessStatus,
    pub error_type: Option<ProviderError>,
    pub message: Option<String>,
}

pub trait ModelProvider: Send + Sync {
    fn provider_id(&self) -> &str;
    fn model_id(&self) -> Option<&str>;
    fn capability(&self) -> ProviderCapability;
    fn complete(&self, request: &ModelRequest) -> ModelResponse;
    fn readiness(&self) -> Readiness;
    /// True when the adapter can put a file into the model's working directory for a review
    /// (`metadata["evidence_file"]` = `{"name", "content"}`) and let the model read it. Used
    /// for evidence that does not fit in one command-line argument (D-036).
    fn accepts_evidence_file(&self) -> bool {
        false
    }
}

pub(crate) fn ready_readiness(
    provider_id: &str,
    model_display_name: &str,
    requested_model_id: Option<&str>,
) -> Readiness {
    Readiness {
        provider_id: provider_id.to_string(),
        model_display_name: model_display_name.to_string(),
        requested_model_id: requested_model_id.map(str::to_string),
        observed_model_id: None,
        status: ReadinessStatus::Ready,
        error_type: None,
        message: None,
    }
}

pub(crate) fn blocked_readiness(
    provider_id: &str,
    model_display_name: &str,
    requested_model_id: Option<&str>,
    error_type: ProviderError,
    message: &str,
) -> Readiness {
    Readiness {
        provider_id: provider_id.to_string(),
        model_display_name: model_display_name.to_string(),
        requested_model_id: requested_model_id.map(str::to_string),
        observed_model_id: None,
        status: ReadinessStatus::Blocked,
        error_type: Some(error_type),
        message: Some(message.to_string()),
    }
}

pub(crate) fn blocked_response(
    provider_id: &str,
    requested_model_id: &str,
    error_type: ProviderError,
    message: &str,
    latency_ms: u128,
) -> ModelResponse {
    ModelResponse {
        provider_id: provider_id.to_string(),
        requested_model_id: requested_model_id.to_string(),
        observed_model_id: None,
        normalized_observed_model_id: None,
        served_upstream: None,
        model_identity_status: ModelIdentityStatus::Unobserved,
        text: String::new(),
        structured_json: None,
        request_id: None,
        usage: None,
        latency_ms,
        status: ModelResponseStatus::Blocked,
        error_type: Some(error_type),
        error_message: Some(message.to_string()),
        model_drift: None,
        diagnostic: None,
    }
}

pub(crate) fn failed_response(
    provider_id: &str,
    requested_model_id: &str,
    error_type: ProviderError,
    message: &str,
    latency_ms: u128,
) -> ModelResponse {
    ModelResponse {
        provider_id: provider_id.to_string(),
        requested_model_id: requested_model_id.to_string(),
        observed_model_id: None,
        normalized_observed_model_id: None,
        served_upstream: None,
        model_identity_status: ModelIdentityStatus::Unobserved,
        text: String::new(),
        structured_json: None,
        request_id: None,
        usage: None,
        latency_ms,
        status: ModelResponseStatus::Failed,
        error_type: Some(error_type),
        error_message: Some(message.to_string()),
        model_drift: None,
        diagnostic: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn success_response(
    provider_id: &str,
    requested_model_id: &str,
    observed_model_id: Option<String>,
    text: String,
    structured_json: Option<Value>,
    request_id: Option<String>,
    usage: Option<Usage>,
    latency_ms: u128,
) -> ModelResponse {
    let raw_had_text = !text.trim().is_empty();
    let cleaned_text = strip_leaked_tool_markup(&text);
    if raw_had_text && cleaned_text.trim().is_empty() {
        let mut resp = failed_response(
            provider_id,
            requested_model_id,
            ProviderError::InvalidResponse,
            RAW_TOOL_MARKUP_ONLY_ERROR,
            latency_ms,
        );
        resp.observed_model_id = observed_model_id;
        resp.request_id = request_id;
        resp.usage = usage;
        return resp;
    }
    let structured_json = structured_json.or_else(|| {
        serde_json::from_str::<Value>(cleaned_text.trim())
            .ok()
            .filter(|v| v.is_object() || v.is_array())
    });
    let normalized = if provider_id == "inferhub" {
        normalize_inferhub_observed_model(requested_model_id, observed_model_id.as_deref())
    } else {
        normalize_exact_observed_model(requested_model_id, observed_model_id.as_deref())
    };
    ModelResponse {
        provider_id: provider_id.to_string(),
        requested_model_id: requested_model_id.to_string(),
        observed_model_id,
        normalized_observed_model_id: normalized.normalized_observed_model_id,
        served_upstream: normalized.served_upstream,
        model_identity_status: normalized.model_identity_status,
        text: cleaned_text,
        structured_json,
        request_id,
        usage,
        latency_ms,
        status: if normalized.model_drift == Some(true) {
            ModelResponseStatus::Drift
        } else {
            ModelResponseStatus::Succeeded
        },
        error_type: None,
        error_message: None,
        model_drift: normalized.model_drift,
        diagnostic: None,
    }
}

pub(crate) fn first_env(names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        std::env::var(name)
            .ok()
            .filter(|value| !value.trim().is_empty())
    })
}

pub const INITIAL_CODEX_TIMEOUT_SECONDS: u64 = 90;
pub const INITIAL_DEEPSEEK_TIMEOUT_SECONDS: u64 = 60;
pub const INITIAL_KIMI_TIMEOUT_SECONDS: u64 = 120;
pub const INITIAL_GLOBAL_TIMEOUT_SECONDS: u64 = 60;

/// Explicit layered timeout overrides evaluated in strict precedence order:
/// 1. `run_override_seconds` (Run override)
/// 2. `project_override_seconds` (Project override)
/// 3. `profile_timeout_seconds` / `TimeoutPolicy` Employee/Provider profile default
/// 4. `global_default_seconds` / `TimeoutPolicy` global default
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TimeoutOverrides {
    pub run_override_seconds: Option<u64>,
    pub project_override_seconds: Option<u64>,
    pub profile_timeout_seconds: Option<u64>,
    pub global_default_seconds: Option<u64>,
}

impl TimeoutOverrides {
    pub fn from_env() -> Self {
        Self {
            run_override_seconds: first_positive_u64_env(&[
                "V2_RUN_TIMEOUT_SECONDS",
                "V2_COUNCIL_TIMEOUT_SECONDS",
                "V2_PROBE_TIMEOUT_SECONDS",
            ]),
            project_override_seconds: first_positive_u64_env(&["V2_PROJECT_TIMEOUT_SECONDS"]),
            profile_timeout_seconds: None,
            global_default_seconds: None,
        }
    }
}

/// Configurable timeout defaults per Employee/Provider profile plus a global fallback.
///
/// Initial defaults:
/// - `openai-codex` / `gpt-6.1-sol`: 90s
/// - `inferhub` / `deepseek-v4.1-flash`: 60s
/// - `inferhub` / `kimi-k3.1-pro`: 120s
/// - global default: 60s
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeoutPolicy {
    pub codex_gpt_6_1_sol_seconds: u64,
    pub inferhub_deepseek_v4_1_flash_seconds: u64,
    pub inferhub_kimi_k3_1_pro_seconds: u64,
    pub global_default_seconds: u64,
}

impl Default for TimeoutPolicy {
    fn default() -> Self {
        Self {
            codex_gpt_6_1_sol_seconds: INITIAL_CODEX_TIMEOUT_SECONDS,
            inferhub_deepseek_v4_1_flash_seconds: INITIAL_DEEPSEEK_TIMEOUT_SECONDS,
            inferhub_kimi_k3_1_pro_seconds: INITIAL_KIMI_TIMEOUT_SECONDS,
            global_default_seconds: INITIAL_GLOBAL_TIMEOUT_SECONDS,
        }
    }
}

impl TimeoutPolicy {
    pub fn from_env() -> Self {
        let defaults = Self::default();
        Self {
            codex_gpt_6_1_sol_seconds: first_positive_u64_env(&[
                "V2_ELVIN_TIMEOUT_SECONDS",
                "V2_CODEX_TIMEOUT_SECONDS",
            ])
            .unwrap_or(defaults.codex_gpt_6_1_sol_seconds),
            inferhub_deepseek_v4_1_flash_seconds: first_positive_u64_env(&[
                "V2_LEVI_TIMEOUT_SECONDS",
                "V2_DEEPSEEK_TIMEOUT_SECONDS",
            ])
            .unwrap_or(defaults.inferhub_deepseek_v4_1_flash_seconds),
            inferhub_kimi_k3_1_pro_seconds: first_positive_u64_env(&[
                "V2_HANGE_TIMEOUT_SECONDS",
                "V2_KIMI_TIMEOUT_SECONDS",
            ])
            .unwrap_or(defaults.inferhub_kimi_k3_1_pro_seconds),
            global_default_seconds: first_positive_u64_env(&[
                "V2_GLOBAL_TIMEOUT_SECONDS",
                "V2_TIMEOUT_SECONDS",
            ])
            .unwrap_or(defaults.global_default_seconds),
        }
    }

    pub fn profile_default(&self, provider_id: &str, model_id: Option<&str>) -> Option<u64> {
        match (provider_id, model_id) {
            ("openai-codex", Some("gpt-6.1-sol")) | ("openai-codex", None) => {
                Some(self.codex_gpt_6_1_sol_seconds)
            }
            ("inferhub", Some("deepseek-v4.1-flash")) => {
                Some(self.inferhub_deepseek_v4_1_flash_seconds)
            }
            ("inferhub", Some("kimi-k3.1-pro")) => Some(self.inferhub_kimi_k3_1_pro_seconds),
            ("gemini-cli", _) | ("claude-cli", _) | ("omp-cli", _) => Some(120),
            _ => None,
        }
        .filter(|value| *value > 0)
    }

    pub fn resolve(
        &self,
        provider_id: &str,
        model_id: Option<&str>,
        overrides: &TimeoutOverrides,
    ) -> u64 {
        if let Some(run_override) = overrides.run_override_seconds.filter(|value| *value > 0) {
            return run_override;
        }
        if let Some(project_override) = overrides
            .project_override_seconds
            .filter(|value| *value > 0)
        {
            return project_override;
        }
        if let Some(profile_override) = overrides.profile_timeout_seconds.filter(|value| *value > 0)
        {
            return profile_override;
        }
        if let Some(profile_default) = self.profile_default(provider_id, model_id) {
            return profile_default;
        }
        overrides
            .global_default_seconds
            .filter(|value| *value > 0)
            .unwrap_or(self.global_default_seconds.max(1))
    }
}

pub fn resolve_timeout_from_env(provider_id: &str, model_id: Option<&str>) -> u64 {
    let policy = TimeoutPolicy::from_env();
    let overrides = TimeoutOverrides::from_env();
    policy.resolve(provider_id, model_id, &overrides)
}

/// Default time limit for one coding Worker run (`ExecutionMode::WorkerExecution`).
///
/// Kept separate from the Council/Probe `TimeoutPolicy` (60~120s): a Council call is a
/// single short answer, while a coding Worker reads files, edits and runs commands.
/// D-027 step 0.
pub const INITIAL_WORKER_TIMEOUT_SECONDS: u64 = 900;

/// Worker time limit: `V2_WORKER_TIMEOUT_SECONDS` when set, otherwise
/// `INITIAL_WORKER_TIMEOUT_SECONDS`. Council/Probe overrides
/// (`V2_RUN_TIMEOUT_SECONDS`, `V2_COUNCIL_TIMEOUT_SECONDS`, ...) do not apply here.
pub fn resolve_worker_timeout_from_env() -> u64 {
    worker_timeout_or_default(first_positive_u64_env(&["V2_WORKER_TIMEOUT_SECONDS"]))
}

fn worker_timeout_or_default(configured_seconds: Option<u64>) -> u64 {
    configured_seconds
        .filter(|value| *value > 0)
        .unwrap_or(INITIAL_WORKER_TIMEOUT_SECONDS)
}

fn first_positive_u64_env(names: &[&str]) -> Option<u64> {
    first_env(names)
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value > 0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderCatalogEntry {
    pub provider_id: String,
    pub label: String,
    pub transport: String,
    pub recommended_models: Vec<String>,
    pub readiness: Readiness,
}

pub fn normalize_provider_id(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "openai-codex" | "codex" | "codex-cli" => "openai-codex",
        "claude-cli" | "claude" | "anthropic-claude" => "claude-cli",
        "gemini-cli" | "gemini" | "google-gemini" => "gemini-cli",
        "omp-cli" | "omp" | "oh-my-pi" => "omp-cli",
        "inferhub" | "deepseek" | "deepseek-api" | "kimi" => "inferhub",
        "fixture" => "fixture",
        _ => "unknown",
    }
}

/// Central engine-routing switch (`V2_OMP_ROUTING`): comma-separated normalized provider IDs
/// (e.g. `openai-codex,claude-cli,inferhub`) whose calls should execute through `OmpCliAdapter`
/// without rewriting employee records. Any provider absent from the switch (such as `gemini-cli`)
/// stays on its native CLI adapter.
pub const OMP_ROUTING_ENV: &str = "V2_OMP_ROUTING";

/// Normalizes friendly/short model aliases (e.g. `gpt-6.0-astra` -> `gpt-6-astra`) to exact OMP
/// catalog IDs so operators never hit `model not found` on common naming variants.
pub fn normalize_omp_model_name(omp_prefix: &str, raw_model: &str) -> String {
    let trimmed = raw_model.trim();
    match (
        omp_prefix.trim().to_ascii_lowercase().as_str(),
        trimmed.to_ascii_lowercase().as_str(),
    ) {
        ("openai-codex", "gpt-6.0-astra" | "astra-6.0" | "astra-6") => "gpt-6-astra".to_string(),
        ("openai-codex", "astra-6.2") => "gpt-6.2-astra".to_string(),
        ("openai-codex", "astra-6.3") => "gpt-6.3-astra".to_string(),
        ("openai-codex", "gpt-6.0-sol" | "sol-6.0" | "sol-6") => "gpt-6-sol".to_string(),
        ("openai-codex", "sol-6.1") => "gpt-6.1-sol".to_string(),
        ("openai-codex", "sol-6.2") => "gpt-6.2-sol".to_string(),
        ("openai-codex", "gpt-6.0-luna" | "luna-6.0") => "gpt-6-luna".to_string(),
        ("openai-codex", "gpt-5.6-sol") => "gpt-5.6-luna".to_string(),
        ("anthropic", "fable") => "claude-fable-5-1[1m]".to_string(),
        ("anthropic", "sonnet") => "claude-sonnet-5-5".to_string(),
        ("anthropic", "opus") => "claude-opus-5-5".to_string(),
        ("anthropic", "haiku") => "claude-haiku-5-5".to_string(),
        _ => trimmed.to_string(),
    }
}

pub fn omp_routed_model_for(
    provider_id: &str,
    model_id: &str,
    routing_spec: Option<&str>,
) -> Option<String> {
    let normalized = normalize_provider_id(provider_id);
    if matches!(normalized, "omp-cli" | "fixture" | "unknown") {
        return None;
    }
    let spec = routing_spec?.trim();
    if spec.is_empty() {
        return None;
    }
    let matched = spec
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .any(|entry| {
            entry.eq_ignore_ascii_case("all") || normalize_provider_id(entry) == normalized
        });
    if !matched {
        return None;
    }
    let trimmed_model = model_id.trim();
    if trimmed_model.is_empty() {
        return None;
    }
    if let Some((prefix, bare)) = trimmed_model.split_once('/') {
        let resolved_name = normalize_omp_model_name(prefix, bare);
        return Some(format!("{}/{}", prefix.trim(), resolved_name));
    }
    let omp_prefix = match normalized {
        "openai-codex" => "openai-codex",
        "claude-cli" => "anthropic",
        "inferhub" => "inferhub",
        "gemini-cli" => "google",
        _ => return None,
    };
    let resolved_name = normalize_omp_model_name(omp_prefix, trimmed_model);
    Some(format!("{omp_prefix}/{resolved_name}"))
}

pub fn resolve_provider(
    provider_id: &str,
    model_id: &str,
) -> Result<Box<dyn ModelProvider>, String> {
    resolve_provider_with_effort(provider_id, model_id, None)
}

pub fn resolve_provider_with_effort(
    provider_id: &str,
    model_id: &str,
    reasoning_effort: Option<&str>,
) -> Result<Box<dyn ModelProvider>, String> {
    let routing_spec = first_env(&[OMP_ROUTING_ENV]);
    resolve_provider_with_effort_and_routing(
        provider_id,
        model_id,
        reasoning_effort,
        routing_spec.as_deref(),
    )
}

pub fn resolve_provider_with_effort_and_routing(
    provider_id: &str,
    model_id: &str,
    reasoning_effort: Option<&str>,
    routing_spec: Option<&str>,
) -> Result<Box<dyn ModelProvider>, String> {
    // Non-task callers (council leads, independent reviewers, manual CLI) pass raw employee
    // effort ("auto") without task-level 5-tier classification. Resolve "auto" to the
    // model-clamped "high" tier so OMP does not call `--thinking auto` without TYPESAFE_API_KEY.
    let resolved_auto = reasoning_effort
        .map(str::trim)
        .filter(|s| s.eq_ignore_ascii_case("auto"))
        .map(|_| crate::routing::clamp_effort_for_model(provider_id, model_id, "high"));
    let effective_effort = resolved_auto.as_deref().or(reasoning_effort);

    if let Some(omp_model) = omp_routed_model_for(provider_id, model_id, routing_spec) {
        return Ok(Box::new(
            cli_agents::OmpCliAdapter::omp_from_env_with_model_and_effort(
                &omp_model,
                effective_effort,
            ),
        ));
    }
    match normalize_provider_id(provider_id) {
        "openai-codex" => Ok(Box::new(codex::CodexExecAdapter::from_env_with_model(
            model_id,
        ))),
        "claude-cli" => Ok(Box::new(
            cli_agents::ClaudeCliAdapter::claude_from_env_with_model_and_effort(
                model_id,
                effective_effort,
            ),
        )),
        "gemini-cli" => Ok(Box::new(
            cli_agents::GeminiCliAdapter::gemini_from_env_with_model_and_effort(
                model_id,
                effective_effort,
            ),
        )),
        "omp-cli" => Ok(Box::new(
            cli_agents::OmpCliAdapter::omp_from_env_with_model_and_effort(
                model_id,
                effective_effort,
            ),
        )),
        "inferhub" => Ok(Box::new(inferhub::InferHubAdapter::from_env_with_model(
            model_id,
        ))),
        "fixture" => Ok(Box::new(fixture::FixtureProvider)),
        _ => Err(format!(
            "unsupported provider `{provider_id}` (supported: openai-codex, claude-cli, gemini-cli, omp-cli, inferhub, fixture)"
        )),
    }
}

pub fn provider_catalog() -> Vec<ProviderCatalogEntry> {
    let codex_adapter = codex::CodexExecAdapter::from_env_with_model("gpt-6.1-sol");
    let claude_adapter = cli_agents::ClaudeCliAdapter::claude_from_env();
    let gemini_adapter = cli_agents::GeminiCliAdapter::gemini_from_env();
    let omp_adapter = cli_agents::OmpCliAdapter::omp_from_env();
    let deepseek_adapter = inferhub::InferHubAdapter::from_env_with_model("deepseek-v4.1-flash");

    vec![
        ProviderCatalogEntry {
            provider_id: "openai-codex".to_string(),
            label: "Codex CLI (GPT 구독)".to_string(),
            transport: "codex_cli".to_string(),
            recommended_models: vec![
                "gpt-6.3-astra".to_string(),
                "gpt-6.2-sol".to_string(),
                "gpt-6.2-astra".to_string(),
                "gpt-6.1-sol".to_string(),
                "gpt-6.1-terra".to_string(),
                "gpt-6-sol".to_string(),
                "gpt-6-astra".to_string(),
                "gpt-6-luna".to_string(),
                "gpt-5.6-luna".to_string(),
            ],
            readiness: codex_adapter.readiness(),
        },
        ProviderCatalogEntry {
            provider_id: "claude-cli".to_string(),
            label: "Claude Code CLI (Claude 구독)".to_string(),
            transport: "claude_cli".to_string(),
            recommended_models: vec![
                "claude-fable-5-2".to_string(),
                "claude-fable-5-1[1m]".to_string(),
                "claude-fable-5-1".to_string(),
                "claude-opus-5-5".to_string(),
                "claude-sonnet-5-5".to_string(),
                "claude-opus-4-6".to_string(),
                "claude-sonnet-4-6".to_string(),
                "claude-haiku-4-5".to_string(),
                "fable".to_string(),
                "opus".to_string(),
                "sonnet".to_string(),
                "haiku".to_string(),
            ],
            readiness: claude_adapter.readiness(),
        },
        ProviderCatalogEntry {
            provider_id: "gemini-cli".to_string(),
            label: "Antigravity / Gemini CLI (Google Ultra 구독)".to_string(),
            transport: "agy_cli".to_string(),
            recommended_models: vec![
                "gemini-4-neon".to_string(),
                "gemini-4-carbon".to_string(),
                "gemini-4-hydrogen".to_string(),
                "claude-opus-5-5".to_string(),
                "claude-sonnet-5-5".to_string(),
            ],
            readiness: gemini_adapter.readiness(),
        },
        ProviderCatalogEntry {
            provider_id: "omp-cli".to_string(),
            label: "Oh My Pi CLI (OMP 통합 하네스)".to_string(),
            transport: "omp_cli".to_string(),
            recommended_models: vec![
                "openai-codex/gpt-6.3-astra".to_string(),
                "openai-codex/gpt-6.2-sol".to_string(),
                "openai-codex/gpt-6.2-astra".to_string(),
                "openai-codex/gpt-6.1-sol".to_string(),
                "openai-codex/gpt-6-astra".to_string(),
                "anthropic/claude-sonnet-5-5".to_string(),
                "anthropic/claude-opus-5-5".to_string(),
                "inferhub/deepseek-v4.1-flash".to_string(),
                "inferhub/kimi-k3.1-pro".to_string(),
            ],
            readiness: omp_adapter.readiness(),
        },
        ProviderCatalogEntry {
            provider_id: "inferhub".to_string(),
            label: "DeepSeek / Kimi / Qwen (InferHub API)".to_string(),
            transport: "inferhub_http".to_string(),
            recommended_models: vec![
                "combo/ds1017".to_string(),
                "deepseek-v4.1-flash".to_string(),
                "ali/deepseek-v4.1-flash-1017".to_string(),
                "ali/deepseek-v4-pro-0813".to_string(),
                "kimi-k3.1-pro".to_string(),
                "combo/kimi-3-1-pro".to_string(),
                "ali/kimi-k3".to_string(),
                "ali/qwen4-max".to_string(),
                "ali/glm-5.3".to_string(),
            ],
            readiness: deepseek_adapter.readiness(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_time_limit_is_separate_from_the_council_profile_defaults() {
        // Default: long enough for a coding run, and not the 60~120s Council values.
        assert_eq!(
            worker_timeout_or_default(None),
            INITIAL_WORKER_TIMEOUT_SECONDS
        );
        assert_eq!(worker_timeout_or_default(None), 900);
        let council_longest = TimeoutPolicy::default().inferhub_kimi_k3_1_pro_seconds;
        assert!(worker_timeout_or_default(None) > council_longest);
        // Explicit override wins; zero is not a valid limit.
        assert_eq!(worker_timeout_or_default(Some(1_800)), 1_800);
        assert_eq!(
            worker_timeout_or_default(Some(0)),
            INITIAL_WORKER_TIMEOUT_SECONDS
        );
    }
    use crate::providers::codex::CodexAdapter;
    use crate::providers::fixture::FixtureProvider;
    use crate::providers::inferhub::InferHubAdapter;

    fn accepts_provider<P: ModelProvider>(_provider: &P) {}

    #[test]
    fn provider_adapters_use_the_common_contract() {
        accepts_provider(&FixtureProvider);
        accepts_provider(&CodexAdapter::from_env());
        accepts_provider(&codex_app_server::CodexAppServerAdapter::from_env());
        accepts_provider(&InferHubAdapter::deepseek_from_env());
    }

    #[test]
    fn usage_preserves_total_reasoning_and_unattributed_tokens() {
        let implicit_gap = serde_json::json!({
            "usage": {
                "prompt_tokens": 26,
                "completion_tokens": 2,
                "total_tokens": 87
            }
        });
        let parsed_gap = Usage::from_json_value(&implicit_gap).expect("gap usage");
        assert_eq!(parsed_gap.prompt_tokens, Some(26));
        assert_eq!(parsed_gap.completion_tokens, Some(2));
        assert_eq!(parsed_gap.reasoning_tokens, None);
        assert_eq!(parsed_gap.total_tokens, Some(87));
        assert_eq!(parsed_gap.unattributed_tokens, Some(59));

        let explicit_reasoning = serde_json::json!({
            "usage": {
                "prompt_tokens": 26,
                "completion_tokens": 2,
                "reasoning_tokens": 59,
                "total_tokens": 87
            }
        });
        let parsed_reasoning =
            Usage::from_json_value(&explicit_reasoning).expect("reasoning usage");
        assert_eq!(parsed_reasoning.reasoning_tokens, Some(59));
        assert_eq!(parsed_reasoning.total_tokens, Some(87));
        assert_eq!(parsed_reasoning.unattributed_tokens, Some(0));

        let nested_details = serde_json::json!({
            "usage": {
                "prompt_tokens": 20,
                "completion_tokens": 50,
                "completion_tokens_details": { "reasoning_tokens": 30 },
                "total_tokens": 70
            }
        });
        let parsed_nested = Usage::from_json_value(&nested_details).expect("nested usage");
        assert_eq!(parsed_nested.reasoning_tokens, Some(30));
        assert_eq!(parsed_nested.total_tokens, Some(70));
        assert_eq!(parsed_nested.unattributed_tokens, Some(0));
    }

    #[test]
    fn drift_is_recorded_without_fallback() {
        let response = success_response(
            "fixture",
            "requested-model",
            Some("observed-model".to_string()),
            "ok".to_string(),
            None,
            None,
            None,
            1,
        );
        assert_eq!(response.status, ModelResponseStatus::Drift);
        assert_eq!(
            response.model_identity_status,
            ModelIdentityStatus::Mismatch
        );
        assert_eq!(response.model_drift, Some(true));
        assert_eq!(response.requested_model_id, "requested-model");
        assert_eq!(
            response.observed_model_id.as_deref(),
            Some("observed-model")
        );

        let unobserved = success_response(
            "openai-codex",
            "gpt-6.1-sol",
            None,
            "OK".to_string(),
            None,
            None,
            None,
            1,
        );
        assert_eq!(unobserved.status, ModelResponseStatus::Succeeded);
        assert_eq!(
            unobserved.model_identity_status,
            ModelIdentityStatus::Unobserved
        );
        assert_eq!(unobserved.model_drift, None);
    }

    #[test]
    fn inferhub_prefix_normalization_handles_match_mismatch_and_malformed() {
        let ds = normalize_inferhub_observed_model(
            "deepseek-v4.1-flash",
            Some("cb/deepseek-v4.1-flash"),
        );
        assert_eq!(
            ds.normalized_observed_model_id.as_deref(),
            Some("deepseek-v4.1-flash")
        );
        assert_eq!(ds.served_upstream.as_deref(), Some("cb"));
        assert_eq!(ds.model_identity_status, ModelIdentityStatus::Verified);
        assert_eq!(ds.model_drift, Some(false));

        let kimi = normalize_inferhub_observed_model("kimi-k3.1-pro", Some("alicn/kimi-k3.1-pro"));
        assert_eq!(
            kimi.normalized_observed_model_id.as_deref(),
            Some("kimi-k3.1-pro")
        );
        assert_eq!(kimi.served_upstream.as_deref(), Some("alicn"));
        assert_eq!(kimi.model_identity_status, ModelIdentityStatus::Verified);
        assert_eq!(kimi.model_drift, Some(false));

        let mismatch =
            normalize_inferhub_observed_model("deepseek-v4.1-flash", Some("cb/deepseek-v4-pro"));
        assert_eq!(
            mismatch.normalized_observed_model_id.as_deref(),
            Some("deepseek-v4-pro")
        );
        assert_eq!(mismatch.served_upstream.as_deref(), Some("cb"));
        assert_eq!(
            mismatch.model_identity_status,
            ModelIdentityStatus::Mismatch
        );
        assert_eq!(mismatch.model_drift, Some(true));

        let malformed = normalize_inferhub_observed_model("kimi-k3.1-pro", Some("alicn/"));
        assert_eq!(malformed.normalized_observed_model_id, None);
        assert_eq!(malformed.served_upstream, None);
        assert_eq!(
            malformed.model_identity_status,
            ModelIdentityStatus::Mismatch
        );
        assert_eq!(malformed.model_drift, Some(true));

        let unobserved = normalize_inferhub_observed_model("kimi-k3.1-pro", None);
        assert_eq!(
            unobserved.model_identity_status,
            ModelIdentityStatus::Unobserved
        );
        assert_eq!(unobserved.model_drift, None);
    }

    #[test]
    fn diagnostic_redaction_strips_secrets_and_raw_reasoning() {
        let raw = concat!(
            r#"{"type":"reasoning","reasoning":"internal chain of thought"}"#,
            "\n",
            "Authorization: Bearer sk-live1234567890 | Cookie: session=abc123 | api_key=mysecret | eyJhbGciOiJIUzI1NiJ9.payload.sig\n",
            "error: unexpected argument"
        );
        let summary = redact_diagnostic_text(raw).expect("redacted summary");
        assert!(!summary.contains("internal chain of thought"));
        assert!(!summary.contains("sk-live1234567890"));
        assert!(!summary.contains("session=abc123"));
        assert!(!summary.contains("mysecret"));
        assert!(!summary.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(summary.contains("[REDACTED]"));
        assert!(summary.contains("unexpected argument"));
    }

    #[test]
    fn redaction_masks_named_credentials_embedded_keys_url_passwords_and_private_keys() {
        let raw = concat!(
            "NAVER_PASSWORD=hunter2-not-real | DB_PASSWORD: pg-not-real | client_secret=cs-not-real\n",
            "ANTHROPIC_API_KEY=sk-ant-not-real-000000000000 | GITHUB_TOKEN=ghs_notreal0000000000000000\n",
            "키는 `sk-notareal0123456789key` 입니다 | 비밀번호: korean-not-real\n",
            "postgres://app:url-not-real@db.internal:5432/main\n",
            "-----BEGIN RSA PRIVATE KEY----- MIIEnot-real-key-body -----END RSA PRIVATE KEY----- 뒤 문장\n",
            "{\"password\": \"json-not-real\"}"
        );
        let masked = redact_secrets_in_text(raw).expect("masked");
        for secret in [
            "hunter2-not-real",
            "pg-not-real",
            "cs-not-real",
            "sk-ant-not-real-000000000000",
            "ghs_notreal0000000000000000",
            "sk-notareal0123456789key",
            "korean-not-real",
            "url-not-real",
            "MIIEnot-real-key-body",
            "json-not-real",
        ] {
            assert!(!masked.contains(secret), "{secret} in {masked}");
        }
        // The names and everything that is not a credential stay readable.
        assert!(masked.contains("NAVER_PASSWORD=[REDACTED]"), "{masked}");
        assert!(
            masked.contains("postgres://app:[REDACTED]@db.internal:5432/main"),
            "{masked}"
        );
        assert!(masked.contains("뒤 문장"), "{masked}");
    }

    #[test]
    fn redaction_leaves_ordinary_words_alone_and_is_stable_when_applied_twice() {
        let plain = "primary_key: user_id | sk-learn 기반 | https://example.com/a?b=1 | AKIA 지역 | -----BEGIN CERTIFICATE----- abc -----END CERTIFICATE-----";
        assert_eq!(redact_secrets_in_text(plain).as_deref(), Some(plain));

        let once = redact_secrets_in_text("DB_PASSWORD=not-real-1 Bearer abc.def api_key=zzz")
            .expect("once");
        assert_eq!(
            redact_secrets_in_text(&once).as_deref(),
            Some(once.as_str())
        );
    }

    #[test]
    fn timeout_policy_resolves_run_project_profile_then_global_precedence() {
        let policy = TimeoutPolicy::default();
        let none = TimeoutOverrides::default();

        // Configurable initial profile defaults.
        assert_eq!(
            policy.resolve("openai-codex", Some("gpt-6.1-sol"), &none),
            90
        );
        assert_eq!(
            policy.resolve("inferhub", Some("deepseek-v4.1-flash"), &none),
            60
        );
        assert_eq!(
            policy.resolve("inferhub", Some("kimi-k3.1-pro"), &none),
            120
        );
        // Unknown profile falls back to global default.
        assert_eq!(policy.resolve("custom", Some("model-x"), &none), 60);

        // Profile override beats policy profile default; global override applies only when no profile exists.
        let with_profile_and_global = TimeoutOverrides {
            run_override_seconds: None,
            project_override_seconds: None,
            profile_timeout_seconds: Some(150),
            global_default_seconds: Some(45),
        };
        assert_eq!(
            policy.resolve(
                "openai-codex",
                Some("gpt-6.1-sol"),
                &with_profile_and_global
            ),
            150
        );
        let global_only = TimeoutOverrides {
            global_default_seconds: Some(45),
            ..TimeoutOverrides::default()
        };
        assert_eq!(policy.resolve("custom", Some("model-x"), &global_only), 45);
        assert_eq!(
            policy.resolve("openai-codex", Some("gpt-6.1-sol"), &global_only),
            90
        );

        // Project override beats profile default/override.
        let with_project = TimeoutOverrides {
            run_override_seconds: None,
            project_override_seconds: Some(75),
            profile_timeout_seconds: Some(150),
            global_default_seconds: Some(45),
        };
        assert_eq!(
            policy.resolve("inferhub", Some("kimi-k3.1-pro"), &with_project),
            75
        );

        // Run override has highest precedence.
        let with_run = TimeoutOverrides {
            run_override_seconds: Some(180),
            project_override_seconds: Some(75),
            profile_timeout_seconds: Some(150),
            global_default_seconds: Some(45),
        };
        assert_eq!(
            policy.resolve("inferhub", Some("deepseek-v4.1-flash"), &with_run),
            180
        );

        // Policy defaults themselves are configurable, not rigid constants.
        let custom_policy = TimeoutPolicy {
            codex_gpt_6_1_sol_seconds: 105,
            inferhub_deepseek_v4_1_flash_seconds: 70,
            inferhub_kimi_k3_1_pro_seconds: 140,
            global_default_seconds: 50,
        };
        assert_eq!(
            custom_policy.resolve("openai-codex", Some("gpt-6.1-sol"), &none),
            105
        );
        assert_eq!(
            custom_policy.resolve("inferhub", Some("kimi-k3.1-pro"), &none),
            140
        );
    }

    #[test]
    fn usage_never_overwrites_provider_total_or_naively_sums_reasoning_tokens() {
        // Mirrors Kimi 3.1 Pro where reasoning_tokens is a subset of completion_tokens.
        let kimi_usage = serde_json::json!({
            "usage": {
                "prompt_tokens": 1181,
                "completion_tokens": 3082,
                "completion_tokens_details": { "reasoning_tokens": 2744 },
                "total_tokens": 4322
            }
        });
        let parsed = Usage::from_json_value(&kimi_usage).expect("kimi usage");
        assert_eq!(parsed.prompt_tokens, Some(1181));
        assert_eq!(parsed.completion_tokens, Some(3082));
        assert_eq!(parsed.reasoning_tokens, Some(2744));
        assert_eq!(parsed.total_tokens, Some(4322));
        assert_eq!(parsed.unattributed_tokens, Some(59));

        // When provider omits total_tokens (e.g. Codex turn.completed), do not synthesize sum.
        let codex_usage = serde_json::json!({
            "usage": {
                "input_tokens": 21003,
                "output_tokens": 704,
                "output_tokens_details": { "reasoning_tokens": 400 }
            }
        });
        let parsed_codex = Usage::from_json_value(&codex_usage).expect("codex usage");
        assert_eq!(parsed_codex.prompt_tokens, Some(21003));
        assert_eq!(parsed_codex.completion_tokens, Some(704));
        assert_eq!(parsed_codex.reasoning_tokens, Some(400));
        assert_eq!(parsed_codex.total_tokens, None);
        assert_eq!(parsed_codex.unattributed_tokens, None);
    }

    #[test]
    fn omp_central_routing_maps_listed_providers_and_preserves_unlisted_gemini() {
        let spec = Some("openai-codex,claude-cli,inferhub");
        assert_eq!(
            omp_routed_model_for("openai-codex", "gpt-6.2-sol", spec).as_deref(),
            Some("openai-codex/gpt-6.2-sol")
        );
        assert_eq!(
            omp_routed_model_for("claude-cli", "claude-sonnet-5-5", spec).as_deref(),
            Some("anthropic/claude-sonnet-5-5")
        );
        assert_eq!(
            omp_routed_model_for("claude-cli", "opus", spec).as_deref(),
            Some("anthropic/claude-opus-5-5")
        );
        assert_eq!(
            omp_routed_model_for("inferhub", "deepseek-v4.1-flash", spec).as_deref(),
            Some("inferhub/deepseek-v4.1-flash")
        );
        // Gemini is intentionally omitted from the switch so it stays on official agy CLI.
        assert_eq!(
            omp_routed_model_for("gemini-cli", "gemini-4-neon", spec),
            None
        );
        // Already provider-qualified models are never double-prefixed.
        assert_eq!(
            omp_routed_model_for("openai-codex", "openai-codex/gpt-6.2-sol", spec).as_deref(),
            Some("openai-codex/gpt-6.2-sol")
        );
        // Friendly 6.0/short aliases normalize to exact OMP catalog model IDs.
        assert_eq!(
            omp_routed_model_for("openai-codex", "gpt-6.0-astra", spec).as_deref(),
            Some("openai-codex/gpt-6-astra")
        );
        assert_eq!(
            omp_routed_model_for("openai-codex", "openai-codex/gpt-6.0-astra", spec).as_deref(),
            Some("openai-codex/gpt-6-astra")
        );
        assert_eq!(
            omp_routed_model_for("openai-codex", "astra-6.2", spec).as_deref(),
            Some("openai-codex/gpt-6.2-astra")
        );
        assert_eq!(
            omp_routed_model_for("openai-codex", "astra-6.3", spec).as_deref(),
            Some("openai-codex/gpt-6.3-astra")
        );
        assert_eq!(
            omp_routed_model_for("openai-codex", "gpt-6.0-sol", spec).as_deref(),
            Some("openai-codex/gpt-6-sol")
        );
        // Empty or unset switch preserves all native providers unchanged.
        assert_eq!(
            omp_routed_model_for("openai-codex", "gpt-6.2-sol", None),
            None
        );
        assert_eq!(
            omp_routed_model_for("claude-cli", "claude-sonnet-5-5", Some("")),
            None
        );
    }

    #[test]
    fn strip_leaked_tool_markup_removes_deepseek_dsml_and_other_raw_blocks() {
        let exact_dsml = "<｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke name=\"bash\">\n<｜｜DSML｜｜ parameter name=\"command\" string=\"true\">pwd; ls -a</｜｜DSML｜｜ parameter>\n</｜｜DSML｜｜ invoke>\n</｜｜DSML｜｜ calls>";
        assert_eq!(strip_leaked_tool_markup(exact_dsml), "");

        let mixed = format!("대표님, 확인했습니다.\n\n{exact_dsml}\n\n문제 없습니다.");
        assert_eq!(
            strip_leaked_tool_markup(&mixed),
            "대표님, 확인했습니다.\n\n문제 없습니다."
        );

        let truncated_dsml =
            "앞부분 안내\n<｜DSML｜function_calls>\n<｜DSML｜invoke name=\"read\">unclosed";
        assert_eq!(strip_leaked_tool_markup(truncated_dsml), "앞부분 안내");

        let special_tokens = "<｜tool▁calls▁begin｜>{\"name\":\"bash\"}<｜tool▁calls▁end｜><|tool_calls_section_begin|>x<|tool_calls_section_end|><｜Assistant｜>정상 답변";
        assert_eq!(strip_leaked_tool_markup(special_tokens), "정상 답변");

        let xml_blocks = "<think>내부 추론</think>\n<tool_call>{\"cmd\":\"ls\"}</tool_call>\n<function_calls><invoke name=\"x\"/></function_calls>\n실제 답변 <b>유지</b> a < b";
        assert_eq!(
            strip_leaked_tool_markup(xml_blocks),
            "실제 답변 <b>유지</b> a < b"
        );
    }

    #[test]
    fn success_response_rejects_raw_tool_markup_only_output() {
        let exact_dsml = "<｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke name=\"bash\"></｜｜DSML｜｜ invoke>\n</｜｜DSML｜｜ calls>";
        let resp = success_response(
            "omp-cli",
            "inferhub/combo/ds1017",
            Some("inferhub/combo/ds1017".to_string()),
            exact_dsml.to_string(),
            None,
            Some("req-1".to_string()),
            None,
            42,
        );
        assert_eq!(resp.status, ModelResponseStatus::Failed);
        assert_eq!(resp.error_type, Some(ProviderError::InvalidResponse));
        assert_eq!(
            resp.error_message.as_deref(),
            Some(RAW_TOOL_MARKUP_ONLY_ERROR)
        );
        assert!(resp.text.is_empty());

        let with_think = success_response(
            "inferhub",
            "deepseek-v4.1-flash",
            Some("deepseek-v4.1-flash".to_string()),
            "<think>checking</think>\n{\"decision\":\"proceed\"}".to_string(),
            None,
            None,
            None,
            10,
        );
        assert_eq!(with_think.status, ModelResponseStatus::Succeeded);
        assert_eq!(with_think.text, "{\"decision\":\"proceed\"}");
        assert!(with_think.structured_json.is_some());
    }

    #[test]
    fn redact_secrets_preserving_newlines_keeps_long_markdown_and_masks_aq_keys() {
        let fake_aq = "AQ.FakeSample1234567890_abcDEF-987654";
        let md = format!(
            "## 1. 쉬운 비유\n{}\n\n- 키 예시: `{fake_aq}`\n- 정상 텍스트 유지",
            "가나다라마바사아자차카타파하 ".repeat(30)
        );
        let cleaned = redact_secrets_preserving_newlines(&md);
        assert!(cleaned.len() > 300, "should not clip at 200 chars");
        assert!(cleaned.contains("## 1. 쉬운 비유\n"));
        assert!(cleaned.contains("\n\n- 키 예시: `[REDACTED]`\n- 정상 텍스트 유지"));
        assert!(!cleaned.contains("FakeSample1234567890"));
    }
}
