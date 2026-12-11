//! Diff-based mechanical guardrails and post-review manual-merge policies (D-045 Stage 3).
//!
//! Pre-coding keyword matching misses tasks whose prompt sounds harmless ("설정 파일 조금 손봐 줘")
//! while the Worker actually edits migrations, destructive SQL, payment modules, CI/deploy scripts,
//! or secret files. Conversely, tasks whose prompt mentions "인증" or "구조 개편" were previously
//! forced into a slow 3-way pre-coding Council before a single line of code existed.
//!
//! Stage 3 moves both guards onto real evidence:
//! 1. **Mechanical Diff Guardrails (`run_diff_guardrails`)**: Scans the actual git diff
//!    (`base_commit..recorded_commit`) for 5 risk categories (migration files, destructive SQL
//!    `DROP` / `ALTER` / `TRUNCATE` / `DELETE FROM`, per-project or default payment/billing paths,
//!    deploy/CI configs, and secret files/material). Findings never fail a verified Run and are
//!    always recorded with a plain-Korean explanation for the CEO. Which findings refuse automatic
//!    merge approvers (`ceo-standing-approval`, models, workers, system; D-031
//!    `Ledger::is_person_actor` rule) depends on `AutoMergeHoldMode`: under the default
//!    `critical_only` (D-046) only `secret_file`, `DROP` / `TRUNCATE` SQL and `scan_incomplete`
//!    do; under `strict` all 5 categories do.
//! 2. **Post-Review Gate (`task_post_review_policies`)**: Tasks classified as `security` or
//!    `architecture` skip the 3-way pre-coding Council and instead enforce mandatory cross-family
//!    independent review. Since D-046 (`V2_AUTO_PRE_COUNCIL=off`) the `payments`, `database` and
//!    `deployment` keyword groups are registered here the same way. These tasks are excluded from
//!    automatic merge only under `strict`; under `critical_only` they merge automatically once
//!    the mandatory review passes.

use crate::core::{append_event, new_id, normalize_allowed_path, now, path_is_allowed, Ledger};
use crate::errors::{CoreError, CoreResult};
use crate::providers::redact_secrets_in_text;
use crate::weakening::is_test_path;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

pub const KIND_MIGRATION_FILE: &str = "migration_file";
pub const KIND_DESTRUCTIVE_SQL: &str = "destructive_sql";
pub const KIND_PAYMENT_MODULE: &str = "payment_module";
pub const KIND_DEPLOY_OR_CI_CONFIG: &str = "deploy_or_ci_config";
pub const KIND_SECRET_FILE: &str = "secret_file";
pub const KIND_SCAN_INCOMPLETE: &str = "scan_incomplete";

pub const DIFF_GUARDRAIL_NOTE_MAX_CHARS: usize = 1_000;
const MAX_DIFF_BYTES_PER_FILE: usize = 1_500_000;
const MAX_EVIDENCE_ITEMS: usize = 6;
const MAX_EVIDENCE_CHARS: usize = 160;
const MAX_FINDINGS: usize = 100;

const PROSE_DOC_EXTENSIONS: &[&str] = &["md", "mdx", "markdown", "txt", "rst", "adoc"];

const DEFAULT_PAYMENT_TOKENS: &[&str] = &[
    "payment",
    "payments",
    "billing",
    "checkout",
    "refund",
    "refunds",
    "subscription",
    "subscriptions",
    "stripe",
    "tosspayments",
    "iamport",
    "portone",
    "kakaopay",
    "naverpay",
    "paygate",
];

const DROP_OBJECT_KEYWORDS: &[&str] = &[
    "table",
    "index",
    "column",
    "database",
    "schema",
    "view",
    "trigger",
    "constraint",
    "type",
    "sequence",
    "function",
    "procedure",
    "materialized",
    "domain",
    "extension",
    "policy",
    "role",
    "user",
];

const ALTER_OBJECT_KEYWORDS: &[&str] = &[
    "table",
    "column",
    "index",
    "database",
    "schema",
    "view",
    "type",
    "sequence",
    "role",
    "user",
    "system",
    "domain",
    "policy",
    "publication",
    "subscription",
    "trigger",
];

const ENGLISH_PROSE_DETERMINERS: &[&str] = &[
    "a", "an", "the", "this", "that", "these", "those", "any", "all", "each", "every", "its",
    "our", "their", "your", "my", "his", "her", "to", "at", "by", "in", "on", "for", "with",
    "from", "if", "when",
];

/// Automatic-merge hold sensitivity for Stage 3/4 diff guardrails & post-review policies (D-045 / D-046):
/// - `CriticalOnly` (`"critical_only"`, default — CEO Option 1): Once mechanical tests and cross-family
///   AI review pass, routine migrations, payment paths, deploy/CI configs, non-wiping SQL (`ALTER` /
///   `DELETE FROM`), and `security`/`architecture` tasks auto-merge unattended. Auto-merge holds ONLY on
///   catastrophic diff hazards (`secret_file`, `DROP`/`TRUNCATE` destructive SQL, `scan_incomplete`),
///   missing/non-passing required cross-family review, D-031 test weakening, or unresolved Git conflicts.
/// - `Strict` (`"strict"`): Holds automatic merge on all 5 diff guardrail categories and excludes
///   `security`/`architecture` tasks from automatic merge even after `REVIEW_PASS`.
/// - `Off` (`"off"`): Disables diff-guardrail and `exclude_auto_merge` holds (D-031 weakening and
///   D-036 non-passing/missing mandatory review gates still apply).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoMergeHoldMode {
    CriticalOnly,
    Strict,
    Off,
}

impl AutoMergeHoldMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "strict" | "all" | "conservative" | "option3" => Self::Strict,
            "off" | "0" | "false" | "no" | "none" => Self::Off,
            _ => Self::CriticalOnly,
        }
    }
}

/// Reads `V2_AUTO_MERGE_HOLD_MODE` (default `critical_only`, D-046 Option 1).
pub fn auto_merge_hold_mode_from_env() -> AutoMergeHoldMode {
    if !diff_guardrails_enabled_from_env() {
        return AutoMergeHoldMode::Off;
    }
    std::env::var("V2_AUTO_MERGE_HOLD_MODE")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| AutoMergeHoldMode::parse(&v))
        .unwrap_or(AutoMergeHoldMode::CriticalOnly)
}

/// Returns `true` when a destructive SQL detail/explanation contains data-wiping `DROP` or `TRUNCATE` clauses.
pub fn has_drop_or_truncate_sql_clause(detail: &str, explanation_ko: &str) -> bool {
    let upper_detail = detail.to_ascii_uppercase();
    let upper_ko = explanation_ko.to_ascii_uppercase();
    upper_detail.contains("DROP ")
        || upper_detail.contains("TRUNCATE")
        || upper_ko.contains("DROP ")
        || upper_ko.contains("TRUNCATE")
}

/// Returns `true` when a diff guardrail finding blocks `ceo-standing-approval` under `hold_mode`.
pub fn finding_blocks_auto_merge(
    kind: &str,
    detail: &str,
    explanation_ko: &str,
    hold_mode: AutoMergeHoldMode,
) -> bool {
    match hold_mode {
        AutoMergeHoldMode::Off => false,
        AutoMergeHoldMode::Strict => true,
        AutoMergeHoldMode::CriticalOnly => match kind {
            KIND_SECRET_FILE | KIND_SCAN_INCOMPLETE => true,
            KIND_DESTRUCTIVE_SQL => has_drop_or_truncate_sql_clause(detail, explanation_ko),
            _ => false,
        },
    }
}

/// Parses an environment switch that defaults to `true` (`on`).
pub fn parse_stage3_switch_default_true(raw: &str) -> bool {
    !matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

/// Whether mechanical diff-based guardrail scanning and automatic-merge blocking are active
/// (`V2_DIFF_GUARDRAILS`, default `on` / `true`, D-045).
pub fn diff_guardrails_enabled_from_env() -> bool {
    std::env::var("V2_DIFF_GUARDRAILS")
        .ok()
        .map(|v| parse_stage3_switch_default_true(&v))
        .unwrap_or(true)
}

/// Whether `security` and `architecture` tasks skip the 3-way pre-coding Council and instead
/// enforce mandatory cross-family independent review (`V2_SECURITY_ARCH_POST_REVIEW_GATE`,
/// default `on` / `true`, D-045 / D-046).
pub fn security_arch_post_review_gate_enabled_from_env() -> bool {
    std::env::var("V2_SECURITY_ARCH_POST_REVIEW_GATE")
        .ok()
        .map(|v| parse_stage3_switch_default_true(&v))
        .unwrap_or(true)
}

/// Runtime policy toggles for Stage 3/4 (`D-045` / `D-046`), injectable in tests without mutating env vars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stage3RuntimePolicy {
    pub diff_guardrails_enabled: bool,
    pub security_arch_post_review_gate: bool,
    pub auto_merge_hold_mode: AutoMergeHoldMode,
}

impl Stage3RuntimePolicy {
    pub fn from_env() -> Self {
        Self {
            diff_guardrails_enabled: diff_guardrails_enabled_from_env(),
            security_arch_post_review_gate: security_arch_post_review_gate_enabled_from_env(),
            auto_merge_hold_mode: auto_merge_hold_mode_from_env(),
        }
    }
}

/// Per-project diff guardrail configuration stored in `project_guardrail_settings`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectGuardrailSettings {
    pub project_id: String,
    /// Repository-relative paths or directory prefixes that hold payment/billing modules.
    pub payment_paths: Vec<String>,
    /// When `true` (default), built-in payment/billing path patterns also apply alongside
    /// `payment_paths`. Set to `false` when a repository wants only `payment_paths` to match.
    pub include_default_payment_paths: bool,
    pub updated_at: String,
}

/// One diff-based risk finding detected between `base_commit` and `recorded_commit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffGuardrailFinding {
    pub kind: String,
    pub path: String,
    /// Plain-Korean explanation written for a non-developer CEO.
    pub explanation_ko: String,
    pub detail: String,
    /// Up to six short, secret-masked lines illustrating what matched.
    pub evidence: Vec<String>,
}

/// Stored diff guardrail finding row for a Run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffGuardrailRecord {
    pub id: String,
    pub run_id: String,
    pub project_id: String,
    pub task_id: String,
    pub kind: String,
    pub path: String,
    pub explanation_ko: String,
    pub detail: String,
    pub evidence: Vec<String>,
    pub created_at: String,
}

/// Stored human confirmation for a Run's diff guardrail findings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffGuardrailAck {
    pub run_id: String,
    pub actor: String,
    pub note: String,
    pub finding_count: i64,
    pub acknowledged_at: String,
}

/// Aggregated diff guardrail status for a Run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffGuardrailStatus {
    pub run_id: String,
    pub scanned: bool,
    pub scanned_at: Option<String>,
    pub findings: Vec<DiffGuardrailRecord>,
    pub acknowledgement: Option<DiffGuardrailAck>,
    /// `true` while automatic approvers (`ceo-standing-approval`, models, workers) are refused.
    pub auto_approval_blocked: bool,
    /// Plain-Korean summary for the CEO when findings are present.
    pub summary_ko: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TaskPostReviewPolicyInput {
    pub task_id: String,
    pub project_id: String,
    pub risk_group: String,
    pub matched_keyword: String,
    pub matched_source: String,
    pub require_cross_family_review: bool,
    pub exclude_auto_merge: bool,
    pub explanation_ko: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskPostReviewPolicyRecord {
    pub task_id: String,
    pub project_id: String,
    pub risk_group: String,
    pub matched_keyword: String,
    pub matched_source: String,
    pub require_cross_family_review: bool,
    pub exclude_auto_merge: bool,
    pub explanation_ko: String,
    pub created_at: String,
}

/// Synthetic diff entry used by both live git commit scanning and deterministic unit tests.
#[derive(Debug, Clone)]
pub struct ScannedDiffFile {
    pub path: String,
    pub old_path: Option<String>,
    /// `'A'`, `'M'`, `'D'`, `'R'`, `'C'`.
    pub status: char,
    /// Added `+` lines from `git diff --unified=0` (empty for binary/unreadable/deleted files).
    pub added_lines: Vec<String>,
}

pub fn guardrail_kind_label_ko(kind: &str) -> &'static str {
    match kind {
        KIND_MIGRATION_FILE => "DB 마이그레이션 파일 변경",
        KIND_DESTRUCTIVE_SQL => "위험 SQL 구문(DROP·ALTER·TRUNCATE·DELETE)",
        KIND_PAYMENT_MODULE => "결제·과금 모듈 변경",
        KIND_DEPLOY_OR_CI_CONFIG => "배포 스크립트·CI 설정 변경",
        KIND_SECRET_FILE => "비밀값·인증키 파일 변경",
        KIND_SCAN_INCOMPLETE => "변경분 일부 미판독",
        _ => "변경분 위험 흔적",
    }
}

#[cfg(test)]
pub fn build_security_arch_policy_explanation_ko(risk_group: &str, keyword: &str) -> String {
    build_security_arch_policy_explanation_ko_for_mode(
        risk_group,
        keyword,
        auto_merge_hold_mode_from_env(),
    )
}

pub fn build_security_arch_policy_explanation_ko_for_mode(
    risk_group: &str,
    keyword: &str,
    hold_mode: AutoMergeHoldMode,
) -> String {
    let label_ko = match risk_group {
        "payments" => "결제·과금",
        "database" => "DB 스키마·삭제",
        "deployment" => "운영 배포·교체",
        "security" => "보안·인증",
        "architecture" => "아키텍처·구조 개편",
        _ => "고주의",
    };
    let safe_kw = mask_secret_text(keyword, 40);
    if hold_mode == AutoMergeHoldMode::Strict {
        format!(
            "{label_ko} 관련 과제('{safe_kw}')로 분류되어 사전 3인 원탁회의 대기 없이 바로 작업한 뒤, 다른 계열 AI의 독립 검수를 필수로 거치고 자동 합병에서 제외했습니다. 검수 요약과 바뀐 파일을 확인한 뒤 직접 합병해 주세요."
        )
    } else {
        format!(
            "{label_ko} 관련 과제('{safe_kw}')로 분류되어 사전 3인 원탁회의 대기 없이 바로 작업한 뒤, 다른 계열 AI의 독립 검수를 필수로 통과할 때만 자동 합병합니다."
        )
    }
}

pub fn build_diff_guardrail_summary_ko(findings: &[DiffGuardrailRecord]) -> Option<String> {
    if findings.is_empty() {
        return None;
    }
    let mut kinds: Vec<&'static str> = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    for f in findings {
        let label = guardrail_kind_label_ko(&f.kind);
        if !kinds.contains(&label) {
            kinds.push(label);
        }
        if !f.path.is_empty() && paths.len() < 3 && !paths.contains(&f.path) {
            paths.push(mask_secret_text(&f.path, 60));
        }
    }
    let files_part = if paths.is_empty() {
        String::new()
    } else if findings.len() > paths.len() {
        format!(" ({} 외)", paths.join(", "))
    } else {
        format!(" ({})", paths.join(", "))
    };
    Some(format!(
        "실제 변경분에서 민감한 변경 흔적 {}건 [{}]{}이 감지되어 자동 합병을 멈췄습니다. 대표님이 직접 확인한 뒤 합병을 승인해 주세요.",
        findings.len(),
        kinds.join(" · "),
        files_part
    ))
}

fn normalize_rel_path(path: &str) -> String {
    let forward = path.trim().replace('\\', "/");
    forward.trim_start_matches("./").to_string()
}

fn file_name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn extension_lower_of(path: &str) -> Option<String> {
    let name = file_name_of(path).to_ascii_lowercase();
    name.rsplit_once('.').map(|(_, ext)| ext.to_string())
}

fn directories_lower_of(lower_path: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = lower_path.split('/').collect();
    parts.pop();
    parts
}

/// Masks both provider env keys (`redact_secrets_in_text`) and inline high-entropy tokens so raw
/// secret material is never stored in findings, events, or explanations.
fn mask_secret_text(raw: &str, max_chars: usize) -> String {
    let base = redact_secrets_in_text(raw).unwrap_or_default();
    let mut tokens_out: Vec<String> = Vec::new();
    for tok in base.split_whitespace() {
        tokens_out.push(mask_inline_secret_token(tok));
    }
    let joined = tokens_out.join(" ");
    if joined.chars().count() <= max_chars {
        joined
    } else {
        let kept: String = joined.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{kept}…")
    }
}

fn mask_inline_secret_token(token: &str) -> String {
    // Handle `KEY=VALUE` or `KEY:VALUE` assignments on `.env` / config lines.
    if let Some((lhs, rhs)) = token.split_once('=') {
        let lhs_low = lhs
            .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .to_ascii_lowercase();
        if is_sensitive_assignment_key(&lhs_low) && !rhs.trim().is_empty() {
            return format!("{lhs}=[REDACTED]");
        }
        let masked_rhs = mask_bare_secret_value(rhs);
        if masked_rhs != rhs {
            return format!("{lhs}={masked_rhs}");
        }
    }
    mask_bare_secret_value(token)
}

fn is_sensitive_assignment_key(lower_key: &str) -> bool {
    [
        "secret",
        "password",
        "passwd",
        "pwd",
        "token",
        "api_key",
        "apikey",
        "private_key",
        "access_key",
        "client_secret",
        "database_url",
        "webhook_secret",
    ]
    .iter()
    .any(|needle| lower_key.contains(needle))
}

fn mask_bare_secret_value(raw: &str) -> String {
    let trimmed = raw.trim_matches(|c: char| {
        matches!(
            c,
            '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'
        )
    });
    if looks_like_live_secret_token(trimmed) {
        let prefix: String = trimmed.chars().take(4).collect();
        return format!("{prefix}***[REDACTED]");
    }
    raw.to_string()
}

fn looks_like_live_secret_token(candidate: &str) -> bool {
    if candidate.len() < 16 {
        return false;
    }
    if candidate.starts_with("sk-proj-")
        || candidate.starts_with("sk-ant-")
        || candidate.starts_with("sk-live-")
        || candidate.starts_with("rk_live_")
        || candidate.starts_with("ghp_")
        || candidate.starts_with("github_pat_")
        || candidate.starts_with("xoxb-")
    {
        return true;
    }
    if candidate.starts_with("AKIA")
        && candidate.len() == 20
        && candidate
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return true;
    }
    if candidate.starts_with("AIza")
        && candidate.len() >= 35
        && candidate
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return true;
    }
    false
}

fn clip_evidence_lines(lines: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        if out.len() >= MAX_EVIDENCE_ITEMS {
            break;
        }
        let masked = mask_secret_text(line, MAX_EVIDENCE_CHARS);
        if !masked.is_empty() && !out.contains(&masked) {
            out.push(masked);
        }
    }
    out
}

/// Category 1: Migration file added, modified, renamed, or deleted.
pub fn is_migration_file_path(path: &str) -> bool {
    let normalized = normalize_rel_path(path);
    let lower = normalized.to_ascii_lowercase();
    let dirs = directories_lower_of(&lower);
    if dirs.iter().any(|d| {
        matches!(
            *d,
            "migrations" | "migration" | "alembic" | "flyway" | "liquibase"
        )
    }) {
        return true;
    }
    if dirs.windows(2).any(|pair| {
        matches!(
            (pair[0], pair[1]),
            ("db", "migrate")
                | ("prisma", "migrations")
                | ("supabase", "migrations")
                | ("drizzle", "meta")
        )
    }) {
        return true;
    }
    let name = file_name_of(&lower);
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    if dirs.contains(&"drizzle") && name.ends_with(".sql") {
        return true;
    }
    if name.contains(".migration.")
        || stem.ends_with("_migration")
        || stem.starts_with("migration_")
        || stem.contains("_migration_")
    {
        return true;
    }
    // Flyway versioned SQL migration: `V1__init.sql`, `V2026_01__users.sql`, `U1__undo.sql`.
    let orig_name = file_name_of(&normalized);
    if name.ends_with(".sql") {
        if let Some(rest) = orig_name
            .strip_prefix('V')
            .or_else(|| orig_name.strip_prefix('U'))
            .or_else(|| orig_name.strip_prefix('R'))
        {
            if let Some((ver, tail)) = rest.split_once("__") {
                if !tail.is_empty()
                    && !ver.is_empty()
                    && ver
                        .chars()
                        .all(|c| c.is_ascii_digit() || c == '_' || c == '.')
                {
                    return true;
                }
            }
        }
        // Numbered SQL file under `db/`, `sql/`, `database/`, or `schema/`: `0001_init.sql`.
        if dirs
            .iter()
            .any(|d| matches!(*d, "db" | "sql" | "database" | "schema"))
        {
            let leading_digits = stem.chars().take_while(|c| c.is_ascii_digit()).count();
            let sep = stem.chars().nth(leading_digits);
            if leading_digits >= 3 && matches!(sep, Some('_' | '-')) {
                return true;
            }
        }
    }
    false
}

fn is_prose_doc_path(path: &str) -> bool {
    extension_lower_of(path).is_some_and(|ext| PROSE_DOC_EXTENSIONS.contains(&ext.as_str()))
}

fn strip_code_or_sql_comment(trimmed: &str, is_sql_file: bool) -> Option<&str> {
    if trimmed.is_empty()
        || trimmed.starts_with("--")
        || trimmed.starts_with("//")
        || trimmed.starts_with("# ")
        || (trimmed.starts_with('#') && !trimmed.starts_with("#[") && !trimmed.starts_with("#!["))
        || trimmed.starts_with('*')
        || trimmed.starts_with("*/")
    {
        return None;
    }
    if trimmed.starts_with("/*") {
        if let Some((_, after)) = trimmed.split_once("*/") {
            let rest = after.trim();
            if rest.is_empty() {
                return None;
            }
            return Some(rest);
        }
        return None;
    }
    // Strip trailing `--` or `//` outside quotes.
    let bytes = trimmed.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' && (in_single || in_double) {
            i += 2;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
        } else if b == b'"' && !in_single {
            in_double = !in_double;
        } else if !in_single && !in_double && i + 1 < bytes.len() {
            if bytes[i] == b'-' && bytes[i + 1] == b'-' && is_sql_file {
                let head = trimmed[..i].trim();
                return (!head.is_empty()).then_some(head);
            }
            if bytes[i] == b'/' && bytes[i + 1] == b'/' && !is_sql_file {
                let head = trimmed[..i].trim();
                return (!head.is_empty()).then_some(head);
            }
        }
        i += 1;
    }
    Some(trimmed)
}

#[derive(Debug, Clone)]
struct WordSpan<'a> {
    raw: &'a str,
    lower: String,
    start: usize,
    end: usize,
}

fn extract_ascii_words(line: &str) -> Vec<WordSpan<'_>> {
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let raw = &line[start..i];
            spans.push(WordSpan {
                raw,
                lower: raw.to_ascii_lowercase(),
                start,
                end: i,
            });
        } else {
            i += 1;
        }
    }
    spans
}

fn only_whitespace_between(line: &str, left_end: usize, right_start: usize) -> bool {
    right_start > left_end
        && line[left_end..right_start]
            .chars()
            .all(|c| c.is_whitespace())
}

fn sql_table_gap_valid(line: &str, left_end: usize, right_start: usize) -> bool {
    if right_start <= left_end {
        return false;
    }
    let gap = &line[left_end..right_start];
    gap.chars().any(char::is_whitespace)
        && gap
            .chars()
            .all(|c| c.is_whitespace() || matches!(c, '"' | '`' | '['))
}

/// Category 2: Destructive SQL (`DROP`, `ALTER`, `TRUNCATE`, `DELETE FROM`) in added lines.
pub fn detect_destructive_sql_in_added_lines(
    path: &str,
    added_lines: &[String],
) -> Option<(Vec<String>, Vec<String>)> {
    if is_prose_doc_path(path) || added_lines.is_empty() {
        return None;
    }
    let lower_path = normalize_rel_path(path).to_ascii_lowercase();
    let is_sql_file = lower_path.ends_with(".sql");
    let mut matched_clauses: Vec<String> = Vec::new();
    let mut evidence_lines: Vec<String> = Vec::new();

    for raw_line in added_lines {
        let Some(code) = strip_code_or_sql_comment(raw_line.trim(), is_sql_file) else {
            continue;
        };
        let words = extract_ascii_words(code);
        if words.len() < 2 {
            continue;
        }
        let mut line_matched = false;
        for idx in 0..words.len() - 1 {
            let w1 = &words[idx];
            let w2 = &words[idx + 1];
            if !only_whitespace_between(code, w1.start + w1.raw.len(), w2.start) {
                continue;
            }
            let prev_byte = (w1.start > 0).then(|| code.as_bytes()[w1.start - 1]);
            // Method call `.drop(...)` / `.truncate(...)` is never a SQL statement.
            if prev_byte == Some(b'.') {
                continue;
            }

            if w1.lower == "drop" && DROP_OBJECT_KEYWORDS.contains(&w2.lower.as_str()) {
                let clause = format!("DROP {}", w2.lower.to_ascii_uppercase());
                if !matched_clauses.contains(&clause) {
                    matched_clauses.push(clause);
                }
                line_matched = true;
            } else if w1.lower == "alter" && ALTER_OBJECT_KEYWORDS.contains(&w2.lower.as_str()) {
                let clause = format!("ALTER {}", w2.lower.to_ascii_uppercase());
                if !matched_clauses.contains(&clause) {
                    matched_clauses.push(clause);
                }
                line_matched = true;
            } else if w1.lower == "truncate" {
                let after_w2 = code.as_bytes().get(w2.end).copied();
                if w2.lower == "table" || w2.lower == "only" {
                    let clause = "TRUNCATE TABLE".to_string();
                    if !matched_clauses.contains(&clause) {
                        matched_clauses.push(clause);
                    }
                    line_matched = true;
                } else {
                    // Bare `TRUNCATE users;` in `.sql` or inside SQL quotes (`"TRUNCATE users"`),
                    // excluding function definitions (`fn truncate ...`) and English prose.
                    let at_stmt_start = w1.start == 0
                        || matches!(prev_byte, Some(b'"' | b'\'' | b'`' | b';' | b'('));
                    let looks_like_table = !ENGLISH_PROSE_DETERMINERS.contains(&w2.lower.as_str())
                        && after_w2 != Some(b'(')
                        && (is_sql_file || w1.raw == "TRUNCATE");
                    if at_stmt_start && looks_like_table {
                        let clause = "TRUNCATE".to_string();
                        if !matched_clauses.contains(&clause) {
                            matched_clauses.push(clause);
                        }
                        line_matched = true;
                    }
                }
            } else if w1.lower == "delete" && w2.lower == "from" {
                if let Some(w3) = words.get(idx + 2) {
                    if sql_table_gap_valid(code, w2.end, w3.start) {
                        let is_uppercase_sql = w1.raw == "DELETE" && w2.raw == "FROM";
                        let not_english_prose =
                            !ENGLISH_PROSE_DETERMINERS.contains(&w3.lower.as_str());
                        if is_sql_file || is_uppercase_sql || not_english_prose {
                            let clause = "DELETE FROM".to_string();
                            if !matched_clauses.contains(&clause) {
                                matched_clauses.push(clause);
                            }
                            line_matched = true;
                        }
                    }
                }
            }
        }
        if line_matched {
            evidence_lines.push(code.to_string());
        }
    }

    if matched_clauses.is_empty() {
        None
    } else {
        Some((matched_clauses, clip_evidence_lines(&evidence_lines)))
    }
}

/// Category 3: Payment / billing module path (per-project configured paths + optional defaults).
pub fn match_payment_module_path(
    path: &str,
    project_settings: Option<&ProjectGuardrailSettings>,
) -> Option<String> {
    let normalized = normalize_rel_path(path);
    if let Some(settings) = project_settings {
        if !settings.payment_paths.is_empty()
            && path_is_allowed(&normalized, &settings.payment_paths)
        {
            return Some("프로젝트 설정에 등록된 결제·과금 보호 경로".to_string());
        }
        if !settings.include_default_payment_paths {
            return None;
        }
    }

    let lower = normalized.to_ascii_lowercase();
    for segment in lower.split('/') {
        let stem = segment.rsplit_once('.').map(|(s, _)| s).unwrap_or(segment);
        if DEFAULT_PAYMENT_TOKENS.contains(&stem) {
            return Some(format!("기본 결제·과금 모듈 경로 패턴('{stem}')"));
        }
        for sub in stem.split(['_', '-', '.']) {
            if DEFAULT_PAYMENT_TOKENS.contains(&sub) {
                return Some(format!("기본 결제·과금 모듈 경로 패턴('{sub}')"));
            }
        }
    }
    None
}

/// Category 4: Deployment script or CI/CD configuration file.
pub fn match_deploy_or_ci_path(path: &str) -> Option<&'static str> {
    let normalized = normalize_rel_path(path);
    let lower = normalized.to_ascii_lowercase();
    let name = file_name_of(&lower);
    let dirs = directories_lower_of(&lower);

    if lower.starts_with(".github/workflows/")
        || lower.starts_with(".github/actions/")
        || lower == ".gitlab-ci.yml"
        || lower == ".gitlab-ci.yaml"
        || lower.starts_with(".gitlab/ci/")
        || name == "jenkinsfile"
        || lower == "azure-pipelines.yml"
        || lower == "azure-pipelines.yaml"
        || lower.starts_with(".circleci/")
        || lower == ".travis.yml"
        || lower == "bitbucket-pipelines.yml"
        || name == "cloudbuild.yaml"
        || name == "cloudbuild.yml"
        || name == "buildspec.yml"
        || name == "appveyor.yml"
    {
        return Some("자동 빌드·배포 파이프라인(CI) 설정 파일");
    }

    if name == "dockerfile"
        || name.starts_with("dockerfile.")
        || name.ends_with(".dockerfile")
        || ((name.starts_with("docker-compose")
            || name == "compose.yml"
            || name == "compose.yaml"
            || name.starts_with("compose."))
            && (name.ends_with(".yml") || name.ends_with(".yaml")))
        || matches!(
            name,
            "fly.toml"
                | "vercel.json"
                | "netlify.toml"
                | "wrangler.toml"
                | "wrangler.json"
                | "wrangler.jsonc"
                | "railway.json"
                | "railway.toml"
                | "render.yaml"
                | "procfile"
                | "heroku.yml"
                | "serverless.yml"
                | "serverless.yaml"
                | "samconfig.toml"
                | "ecosystem.config.js"
                | "ecosystem.config.cjs"
        )
        || name.ends_with(".service")
        || name.ends_with(".tf")
        || name.ends_with(".tfvars")
    {
        return Some("컨테이너·클라우드 운영 배포 설정 파일");
    }

    if dirs.iter().any(|d| {
        matches!(
            *d,
            "deploy" | "deployment" | ".deploy" | "k8s" | "kubernetes" | "helm" | "terraform"
        )
    }) {
        return Some("배포·인프라 전용 폴더 파일");
    }

    let is_script_ext = extension_lower_of(&lower).is_some_and(|ext| {
        matches!(
            ext.as_str(),
            "sh" | "bash" | "ps1" | "cmd" | "bat" | "py" | "mjs" | "js"
        )
    });
    if is_script_ext && dirs.iter().any(|d| matches!(*d, "ops" | "scripts" | "bin")) {
        let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
        let hits_deploy_script = stem.starts_with("start-")
            || stem.starts_with("start_")
            || stem.starts_with("restart-")
            || stem.starts_with("restart_")
            || stem.starts_with("install-service")
            || stem
                .split(['_', '-', '.'])
                .any(|tok| matches!(tok, "deploy" | "release" | "publish" | "systemd"));
        if hits_deploy_script {
            return Some("운영 서버 기동·배포 스크립트");
        }
    }

    None
}

fn is_safe_env_template_name(lower_name: &str) -> bool {
    matches!(
        lower_name,
        ".env.example"
            | ".env.sample"
            | ".env.template"
            | ".env.defaults"
            | ".env.dist"
            | "example.env"
            | "sample.env"
            | "template.env"
    ) || lower_name.ends_with(".env.example")
        || lower_name.ends_with(".env.sample")
        || lower_name.ends_with(".env.template")
}

/// Category 5: Secret / credential file path or high-confidence live secret material in added lines.
pub fn detect_secret_file_or_material(
    path: &str,
    is_deleted: bool,
    added_lines: &[String],
) -> Option<(String, Vec<String>)> {
    let normalized = normalize_rel_path(path);
    let lower = normalized.to_ascii_lowercase();
    let name = file_name_of(&lower);
    let ext = extension_lower_of(&lower);

    if !is_deleted {
        if !is_safe_env_template_name(name)
            && (name == ".env" || name.starts_with(".env.") || name.ends_with(".env"))
        {
            return Some((
                "환경변수 비밀값 파일(.env)".to_string(),
                clip_evidence_lines(added_lines),
            ));
        }

        if matches!(
            ext.as_deref(),
            Some(
                "pem"
                    | "key"
                    | "pfx"
                    | "p12"
                    | "jks"
                    | "keystore"
                    | "kdbx"
                    | "ovpn"
                    | "secret"
                    | "secrets"
            )
        ) {
            return Some((
                "개인키·인증서 보관 파일".to_string(),
                clip_evidence_lines(added_lines),
            ));
        }

        let is_ssh_private_key = !name.ends_with(".pub")
            && (name == "id_rsa"
                || name.starts_with("id_rsa.")
                || name == "id_ed25519"
                || name.starts_with("id_ed25519.")
                || name == "id_ecdsa"
                || name.starts_with("id_ecdsa.")
                || name == "id_dsa"
                || name.starts_with("id_dsa."));
        if is_ssh_private_key || matches!(name, ".npmrc" | ".pypirc" | ".netrc" | ".pgpass") {
            return Some((
                "SSH 개인키 또는 패키지·DB 인증 설정 파일".to_string(),
                clip_evidence_lines(added_lines),
            ));
        }

        let is_credential_data_file = lower == ".aws/credentials"
            || lower.ends_with("/.aws/credentials")
            || matches!(
                name,
                "credentials.json"
                    | "secrets.json"
                    | "secrets.yaml"
                    | "secrets.yml"
                    | "secrets.toml"
                    | "secret.json"
                    | "secret.yaml"
                    | "secret.yml"
                    | "secret.toml"
            )
            || (name.ends_with(".json")
                && (name.starts_with("client_secret")
                    || name.starts_with("service-account")
                    || name.starts_with("service_account")
                    || name.contains("firebase-adminsdk")));
        if is_credential_data_file {
            return Some((
                "외부 서비스 인증 자격증명 데이터 파일".to_string(),
                clip_evidence_lines(added_lines),
            ));
        }
    }

    // Secondary check: hardcoded private key header or live API token in added lines of non-test files.
    if !is_deleted && !is_test_path(&normalized) && !is_prose_doc_path(&normalized) {
        let mut matched_lines = Vec::new();
        for line in added_lines {
            let trimmed = line.trim();
            let low = trimmed.to_ascii_lowercase();
            let has_priv_key = low.contains("-----begin") && low.contains("private key-----");
            let has_live_token = trimmed.split_whitespace().any(|tok| {
                let bare = tok
                    .split_once('=')
                    .map(|(_, r)| r)
                    .unwrap_or(tok)
                    .trim_matches(|c: char| {
                        matches!(
                            c,
                            '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'
                        )
                    });
                looks_like_live_secret_token(bare)
            });
            if has_priv_key || has_live_token {
                matched_lines.push(trimmed.to_string());
            }
        }
        if !matched_lines.is_empty() {
            return Some((
                "코드·설정 줄에 직접 적힌 개인키 또는 실서비스 API 토큰(자동 가림 처리됨)"
                    .to_string(),
                clip_evidence_lines(&matched_lines),
            ));
        }
    }

    None
}

/// Pure deterministic scan over already-loaded diff file entries.
pub fn scan_diff_entries(
    entries: &[ScannedDiffFile],
    project_settings: Option<&ProjectGuardrailSettings>,
) -> Vec<DiffGuardrailFinding> {
    let mut findings: Vec<DiffGuardrailFinding> = Vec::new();

    for entry in entries {
        let path = normalize_rel_path(&entry.path);
        let old_path = entry.old_path.as_deref().map(normalize_rel_path);
        let is_deleted = entry.status == 'D';
        let action_ko = match entry.status {
            'A' | 'C' => "추가",
            'D' => "삭제",
            'R' => "이름·경로 변경",
            _ => "수정",
        };

        // 1. Migration file added / modified / renamed / deleted.
        if is_migration_file_path(&path) || old_path.as_deref().is_some_and(is_migration_file_path)
        {
            findings.push(DiffGuardrailFinding {
                kind: KIND_MIGRATION_FILE.to_string(),
                path: path.clone(),
                explanation_ko: format!(
                    "DB 구조를 바꾸는 마이그레이션 파일({path})이 {action_ko}되었습니다. 한 번 적용되면 되돌리기 어려우므로 대표님이 직접 확인한 뒤 합병해 주세요."
                ),
                detail: format!("migration file {} ({})", path, entry.status),
                evidence: clip_evidence_lines(&entry.added_lines),
            });
        }

        // 2. Destructive SQL in added lines.
        if !is_deleted {
            if let Some((clauses, evidence)) =
                detect_destructive_sql_in_added_lines(&path, &entry.added_lines)
            {
                let clause_list = clauses.join(", ");
                findings.push(DiffGuardrailFinding {
                    kind: KIND_DESTRUCTIVE_SQL.to_string(),
                    path: path.clone(),
                    explanation_ko: format!(
                        "변경된 파일({path})에 데이터를 지우거나 테이블 구조를 바꾸는 SQL 구문({clause_list})이 포함되어 있습니다. 데이터 손실 위험이 없는지 대표님이 확인한 뒤 합병해 주세요."
                    ),
                    detail: format!("destructive SQL in {path}: {clause_list}"),
                    evidence,
                });
            }
        }

        // 3. Payment / billing module path.
        let payment_match = match_payment_module_path(&path, project_settings).or_else(|| {
            old_path
                .as_deref()
                .and_then(|old| match_payment_module_path(old, project_settings))
        });
        if let Some(reason_ko) = payment_match {
            findings.push(DiffGuardrailFinding {
                kind: KIND_PAYMENT_MODULE.to_string(),
                path: path.clone(),
                explanation_ko: format!(
                    "결제·과금 모듈 파일({path}, {reason_ko})이 {action_ko}되었습니다. 금액 계산이나 결제 처리 사고를 막기 위해 대표님이 직접 확인한 뒤 합병해 주세요."
                ),
                detail: format!("payment/billing module path {} ({})", path, entry.status),
                evidence: clip_evidence_lines(&entry.added_lines),
            });
        }

        // 4. Deployment script or CI configuration.
        let deploy_match = match_deploy_or_ci_path(&path)
            .or_else(|| old_path.as_deref().and_then(match_deploy_or_ci_path));
        if let Some(kind_ko) = deploy_match {
            findings.push(DiffGuardrailFinding {
                kind: KIND_DEPLOY_OR_CI_CONFIG.to_string(),
                path: path.clone(),
                explanation_ko: format!(
                    "{kind_ko}({path})이 {action_ko}되었습니다. 운영 서버나 배포 파이프라인에 영향을 줄 수 있으므로 대표님이 직접 확인한 뒤 합병해 주세요."
                ),
                detail: format!("deploy/CI configuration {} ({})", path, entry.status),
                evidence: clip_evidence_lines(&entry.added_lines),
            });
        }

        // 5. Secret file or hardcoded live secret material.
        if let Some((secret_kind_ko, evidence)) =
            detect_secret_file_or_material(&path, is_deleted, &entry.added_lines)
        {
            findings.push(DiffGuardrailFinding {
                kind: KIND_SECRET_FILE.to_string(),
                path: path.clone(),
                explanation_ko: format!(
                    "{secret_kind_ko}({path}) 변경이 감지되었습니다. 민감 정보 노출이나 인증 사고를 막기 위해 대표님이 직접 확인한 뒤 합병해 주세요."
                ),
                detail: format!("secret file or credential material in {path}"),
                evidence,
            });
        }
    }

    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.kind.cmp(&b.kind)));
    if findings.len() > MAX_FINDINGS {
        let hidden = findings.len() - MAX_FINDINGS;
        findings.truncate(MAX_FINDINGS);
        findings.push(DiffGuardrailFinding {
            kind: KIND_SCAN_INCOMPLETE.to_string(),
            path: String::new(),
            explanation_ko: format!(
                "변경분 위험 흔적이 너무 많아 {hidden}건은 목록에서 생략되었습니다. 대표님이 전체 변경분을 직접 확인한 뒤 합병해 주세요."
            ),
            detail: format!("{hidden} additional diff guardrail findings omitted"),
            evidence: Vec::new(),
        });
    }
    findings
}

fn git_bytes(repo_dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo_dir).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd
        .output()
        .map_err(|err| format!("git could not start: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "git {} failed: {}",
            args.first().copied().unwrap_or_default(),
            stderr.trim()
        ));
    }
    Ok(output.stdout)
}

fn load_added_lines_for_file(
    repo_dir: &Path,
    base_commit: &str,
    commit: &str,
    path: &str,
) -> Result<Vec<String>, String> {
    let bytes = git_bytes(
        repo_dir,
        &[
            "-c",
            "core.quotepath=false",
            "diff",
            "--unified=0",
            "--no-color",
            base_commit,
            commit,
            "--",
            path,
        ],
    )?;
    if bytes.len() > MAX_DIFF_BYTES_PER_FILE || bytes.contains(&0) {
        // Binary or huge file: path-based checks still run cleanly without text lines.
        return Ok(Vec::new());
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut added = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix('+') {
            if !line.starts_with("+++ ") {
                added.push(rest.to_string());
            }
        }
    }
    Ok(added)
}

/// Scans `base_commit..commit` in `repo_dir` for all 5 mechanical diff guardrail categories.
/// Never fails: if git cannot compare the commits, returns a `scan_incomplete` finding so
/// automatic merge approval still waits for a person.
pub fn scan_commit_diff_guardrails(
    repo_dir: &Path,
    base_commit: &str,
    commit: &str,
    project_settings: Option<&ProjectGuardrailSettings>,
) -> Vec<DiffGuardrailFinding> {
    let raw = match git_bytes(
        repo_dir,
        &[
            "-c",
            "core.quotepath=false",
            "diff",
            "--name-status",
            "-M",
            "-z",
            base_commit,
            commit,
        ],
    ) {
        Ok(bytes) => bytes,
        Err(err) => {
            return vec![DiffGuardrailFinding {
                kind: KIND_SCAN_INCOMPLETE.to_string(),
                path: String::new(),
                explanation_ko: "보존된 커밋과 기준 커밋의 변경분을 비교하지 못해 자동 합병을 보류했습니다. 대표님이 변경분을 직접 확인한 뒤 합병해 주세요.".to_string(),
                detail: format!(
                    "could not compare commit with base for diff guardrails: {}",
                    mask_secret_text(&err, 160)
                ),
                evidence: Vec::new(),
            }];
        }
    };

    let listing = String::from_utf8_lossy(&raw);
    let mut tokens = listing.split('\0').filter(|t| !t.is_empty());
    let mut entries: Vec<ScannedDiffFile> = Vec::new();
    let mut extra_findings: Vec<DiffGuardrailFinding> = Vec::new();

    while let Some(status_tok) = tokens.next() {
        let Some(first) = tokens.next() else {
            extra_findings.push(DiffGuardrailFinding {
                kind: KIND_SCAN_INCOMPLETE.to_string(),
                path: String::new(),
                explanation_ko: "변경 파일 목록 일부를 읽지 못해 자동 합병을 보류했습니다. 대표님이 직접 확인한 뒤 합병해 주세요.".to_string(),
                detail: format!("git diff status `{status_tok}` missing path"),
                evidence: Vec::new(),
            });
            break;
        };
        let letter = status_tok.chars().next().unwrap_or('M');
        let (old_path, path) = if letter == 'R' || letter == 'C' {
            let Some(second) = tokens.next() else {
                extra_findings.push(DiffGuardrailFinding {
                    kind: KIND_SCAN_INCOMPLETE.to_string(),
                    path: normalize_rel_path(first),
                    explanation_ko: "이름이 바뀐 변경 파일 경로를 끝까지 읽지 못해 자동 합병을 보류했습니다. 대표님이 직접 확인한 뒤 합병해 주세요.".to_string(),
                    detail: format!("git diff rename `{first}` missing target"),
                    evidence: Vec::new(),
                });
                break;
            };
            (Some(normalize_rel_path(first)), normalize_rel_path(second))
        } else {
            (None, normalize_rel_path(first))
        };
        let old_path = old_path.filter(|_| letter == 'R');
        let added_lines = if letter == 'D' {
            Vec::new()
        } else {
            match load_added_lines_for_file(repo_dir, base_commit, commit, &path) {
                Ok(lines) => lines,
                Err(err) => {
                    extra_findings.push(DiffGuardrailFinding {
                        kind: KIND_SCAN_INCOMPLETE.to_string(),
                        path: path.clone(),
                        explanation_ko: format!(
                            "변경된 파일({path})의 세부 줄을 읽지 못해 자동 합병을 보류했습니다. 대표님이 직접 확인한 뒤 합병해 주세요."
                        ),
                        detail: format!(
                            "could not read diff lines of {path}: {}",
                            mask_secret_text(&err, 140)
                        ),
                        evidence: Vec::new(),
                    });
                    Vec::new()
                }
            }
        };
        entries.push(ScannedDiffFile {
            path,
            old_path,
            status: letter,
            added_lines,
        });
    }

    let mut findings = scan_diff_entries(&entries, project_settings);
    findings.extend(extra_findings);
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.kind.cmp(&b.kind)));
    findings
}

impl Ledger {
    /// Configures per-project diff guardrail settings (payment/billing module paths, D-045).
    pub fn set_project_guardrail_settings(
        &mut self,
        project_id: &str,
        payment_paths: &[String],
        include_default_payment_paths: bool,
        actor: &str,
    ) -> CoreResult<ProjectGuardrailSettings> {
        if self.get_project(project_id)?.is_none() {
            return Err(CoreError::NotFound(format!("project {project_id}")));
        }
        let clean_actor = actor.trim();
        if clean_actor.is_empty() {
            return Err(CoreError::InvalidState(
                "actor is required when updating project guardrail settings".to_string(),
            ));
        }
        let mut normalized = Vec::with_capacity(payment_paths.len());
        for raw in payment_paths {
            if raw.trim().is_empty() {
                continue;
            }
            let path = normalize_allowed_path(raw)?;
            if !normalized.contains(&path) {
                normalized.push(path);
            }
        }
        let updated_at = now();
        let paths_json = serde_json::to_string(&normalized)?;
        let include_defaults_int = i64::from(include_default_payment_paths);
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO project_guardrail_settings (project_id, payment_paths_json, include_default_payment_paths, updated_at) VALUES (?, ?, ?, ?) \
             ON CONFLICT(project_id) DO UPDATE SET payment_paths_json = excluded.payment_paths_json, include_default_payment_paths = excluded.include_default_payment_paths, updated_at = excluded.updated_at",
            params![project_id, paths_json, include_defaults_int, updated_at],
        )?;
        append_event(
            &tx,
            "project",
            project_id,
            None,
            None,
            "project_guardrail_settings_updated",
            clean_actor,
            json!({
                "payment_paths": normalized,
                "include_default_payment_paths": include_default_payment_paths,
            }),
        )?;
        tx.commit()?;
        Ok(ProjectGuardrailSettings {
            project_id: project_id.to_string(),
            payment_paths: normalized,
            include_default_payment_paths,
            updated_at,
        })
    }

    pub fn get_project_guardrail_settings(
        &self,
        project_id: &str,
    ) -> CoreResult<Option<ProjectGuardrailSettings>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT project_id, payment_paths_json, include_default_payment_paths, updated_at FROM project_guardrail_settings WHERE project_id = ?",
                [project_id],
                |row| {
                    let paths_json: String = row.get(1)?;
                    let include_int: i64 = row.get(2)?;
                    Ok(ProjectGuardrailSettings {
                        project_id: row.get(0)?,
                        payment_paths: serde_json::from_str(&paths_json).unwrap_or_default(),
                        include_default_payment_paths: include_int != 0,
                        updated_at: row.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn clear_project_guardrail_settings(
        &mut self,
        project_id: &str,
        actor: &str,
    ) -> CoreResult<bool> {
        if self.get_project(project_id)?.is_none() {
            return Err(CoreError::NotFound(format!("project {project_id}")));
        }
        let clean_actor = actor.trim();
        if clean_actor.is_empty() {
            return Err(CoreError::InvalidState(
                "actor is required when clearing project guardrail settings".to_string(),
            ));
        }
        let tx = self.immediate_transaction()?;
        let removed = tx.execute(
            "DELETE FROM project_guardrail_settings WHERE project_id = ?",
            [project_id],
        )?;
        if removed > 0 {
            append_event(
                &tx,
                "project",
                project_id,
                None,
                None,
                "project_guardrail_settings_cleared",
                clean_actor,
                json!({ "project_id": project_id }),
            )?;
        }
        tx.commit()?;
        Ok(removed > 0)
    }

    /// Records the diff guardrail scan outcome of a Run (append-only scan row + findings + event).
    /// Idempotent if the Run was already scanned.
    pub fn record_diff_guardrails(
        &mut self,
        project_id: &str,
        task_id: &str,
        run_id: &str,
        findings: &[DiffGuardrailFinding],
    ) -> CoreResult<()> {
        let timestamp = now();
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for found in findings {
            *kinds.entry(found.kind.as_str()).or_insert(0) += 1;
        }
        let tx = self.immediate_transaction()?;
        let scanned_before: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM run_diff_guardrail_scans WHERE run_id = ?)",
            [run_id],
            |row| row.get(0),
        )?;
        if scanned_before {
            tx.commit()?;
            return Ok(());
        }
        tx.execute(
            "INSERT INTO run_diff_guardrail_scans (run_id, project_id, task_id, finding_count, scanned_at) VALUES (?, ?, ?, ?, ?)",
            params![run_id, project_id, task_id, findings.len() as i64, timestamp],
        )?;
        if findings.is_empty() {
            tx.commit()?;
            return Ok(());
        }
        let mut event_findings = Vec::with_capacity(findings.len());
        for found in findings {
            let safe_path = mask_secret_text(&found.path, 300);
            let safe_ko = mask_secret_text(&found.explanation_ko, 500);
            let safe_detail = mask_secret_text(&found.detail, 400);
            let safe_evidence = clip_evidence_lines(&found.evidence);
            tx.execute(
                "INSERT INTO run_diff_guardrails (id, run_id, project_id, task_id, kind, path, explanation_ko, detail, evidence_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    new_id(),
                    run_id,
                    project_id,
                    task_id,
                    found.kind,
                    safe_path,
                    safe_ko,
                    safe_detail,
                    serde_json::to_string(&safe_evidence)?,
                    timestamp
                ],
            )?;
            event_findings.push(json!({
                "kind": found.kind,
                "path": safe_path,
                "explanation_ko": safe_ko,
                "detail": safe_detail,
            }));
        }
        append_event(
            &tx,
            "run",
            run_id,
            Some(task_id),
            Some(run_id),
            "diff_guardrail_detected",
            "v2-core",
            json!({
                "finding_count": findings.len(),
                "kinds": kinds,
                "findings": event_findings,
                "auto_merge_approval": "refused_until_person_confirms"
            }),
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_diff_guardrails(&self, run_id: &str) -> CoreResult<Vec<DiffGuardrailRecord>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, run_id, project_id, task_id, kind, path, explanation_ko, detail, evidence_json, created_at \
             FROM run_diff_guardrails WHERE run_id = ? ORDER BY path, kind, id",
        )?;
        let rows = stmt.query_map([run_id], |row| {
            let evidence_json: String = row.get(8)?;
            Ok(DiffGuardrailRecord {
                id: row.get(0)?,
                run_id: row.get(1)?,
                project_id: row.get(2)?,
                task_id: row.get(3)?,
                kind: row.get(4)?,
                path: row.get(5)?,
                explanation_ko: row.get(6)?,
                detail: row.get(7)?,
                evidence: serde_json::from_str(&evidence_json).unwrap_or_default(),
                created_at: row.get(9)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_diff_guardrail_ack(&self, run_id: &str) -> CoreResult<Option<DiffGuardrailAck>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT run_id, actor, note, finding_count, acknowledged_at FROM run_diff_guardrail_acks WHERE run_id = ?",
                [run_id],
                |row| {
                    Ok(DiffGuardrailAck {
                        run_id: row.get(0)?,
                        actor: row.get(1)?,
                        note: row.get(2)?,
                        finding_count: row.get(3)?,
                        acknowledged_at: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn diff_guardrail_status(&self, run_id: &str) -> CoreResult<DiffGuardrailStatus> {
        self.diff_guardrail_status_with_mode(run_id, auto_merge_hold_mode_from_env())
    }

    pub fn diff_guardrail_status_with_mode(
        &self,
        run_id: &str,
        hold_mode: AutoMergeHoldMode,
    ) -> CoreResult<DiffGuardrailStatus> {
        let findings = self.list_diff_guardrails(run_id)?;
        let acknowledgement = self.get_diff_guardrail_ack(run_id)?;
        let blocking_findings: Vec<DiffGuardrailRecord> = findings
            .iter()
            .filter(|f| finding_blocks_auto_merge(&f.kind, &f.detail, &f.explanation_ko, hold_mode))
            .cloned()
            .collect();
        let auto_approval_blocked = !blocking_findings.is_empty() && acknowledgement.is_none();
        let scanned_at: Option<String> = self
            .conn()
            .query_row(
                "SELECT scanned_at FROM run_diff_guardrail_scans WHERE run_id = ?",
                [run_id],
                |row| row.get(0),
            )
            .optional()?;
        let summary_ko = if !blocking_findings.is_empty() {
            build_diff_guardrail_summary_ko(&blocking_findings)
        } else {
            None
        };
        Ok(DiffGuardrailStatus {
            run_id: run_id.to_string(),
            scanned: scanned_at.is_some(),
            scanned_at,
            findings,
            acknowledgement,
            auto_approval_blocked,
            summary_ko,
        })
    }

    /// Checks D-031 `is_person_actor` AND always rejects built-in V2 AI council/roster agent IDs
    /// (`elvin`, `levi`, `hange`, and canonical 23-seat + 5-reserve agent IDs) even on a fresh
    /// ledger where `ensure_council_leads_seeded` has not been called yet.
    fn is_verified_human_actor(&self, actor: &str) -> CoreResult<bool> {
        if !self.is_person_actor(actor)? {
            return Ok(false);
        }
        const BUILTIN_AI_IDS: &[&str] = &[
            "elvin",
            "levi",
            "hange",
            "엘빈",
            "리바이",
            "한지",
            "porco",
            "kenny",
            "yelena",
            "floch",
            "nile",
        ];
        let trimmed = actor.trim().to_lowercase();
        let words: Vec<String> = trimmed
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect();
        if BUILTIN_AI_IDS
            .iter()
            .any(|id| trimmed == *id || words.iter().any(|w| w == id))
        {
            return Ok(false);
        }
        if crate::core::final_23_seat_roster().into_iter().any(|seat| {
            let sid = seat.employee_id.to_ascii_lowercase();
            let sname = seat.character_name_ko.to_lowercase();
            trimmed == sid || trimmed == sname || words.iter().any(|w| w == &sid || w == &sname)
        }) {
            return Ok(false);
        }
        Ok(true)
    }

    /// Records explicit human confirmation for a Run's diff guardrail findings (D-031 person rule).
    pub fn acknowledge_diff_guardrails(
        &mut self,
        run_id: &str,
        actor: &str,
        note: &str,
    ) -> CoreResult<DiffGuardrailAck> {
        let run = self
            .get_run(run_id)?
            .ok_or_else(|| CoreError::NotFound(format!("run {run_id}")))?;
        if !self.is_verified_human_actor(actor)? {
            return Err(CoreError::PolicyBlocked(
                "변경분 위험 흔적 확인은 시스템·모델·등록 직원이 아닌 실제 사람(대표님)만 수행할 수 있습니다."
                    .to_string(),
            ));
        }
        let raw_note = note.trim();
        let stored_note = mask_secret_text(raw_note, DIFF_GUARDRAIL_NOTE_MAX_CHARS);
        if stored_note.trim().is_empty() {
            return Err(CoreError::InvalidState(
                "변경분 위험 흔적을 확인한 사유 메모가 비어 있습니다.".to_string(),
            ));
        }
        if raw_note.chars().count() > DIFF_GUARDRAIL_NOTE_MAX_CHARS {
            return Err(CoreError::InvalidState(format!(
                "사유 메모는 최대 {DIFF_GUARDRAIL_NOTE_MAX_CHARS}자까지 입력할 수 있습니다."
            )));
        }
        if let Some(existing) = self.get_diff_guardrail_ack(&run.id)? {
            return Ok(existing);
        }
        let findings = self.list_diff_guardrails(&run.id)?;
        if findings.is_empty() {
            return Err(CoreError::InvalidState(format!(
                "run {}에는 확인 대기 중인 변경분 위험 흔적이 없습니다.",
                run.id
            )));
        }
        let timestamp = now();
        let clean_actor = actor.trim();
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO run_diff_guardrail_acks (run_id, actor, note, finding_count, acknowledged_at) VALUES (?, ?, ?, ?, ?)",
            params![run.id, clean_actor, stored_note, findings.len() as i64, timestamp],
        )?;
        append_event(
            &tx,
            "run",
            &run.id,
            Some(&run.task_id),
            Some(&run.id),
            "diff_guardrail_acknowledged",
            clean_actor,
            json!({
                "finding_count": findings.len(),
                "note": stored_note,
            }),
        )?;
        tx.commit()?;
        self.get_diff_guardrail_ack(&run.id)?.ok_or_else(|| {
            CoreError::NotFound(format!("diff guardrail acknowledgement for run {}", run.id))
        })
    }

    /// Enforces the D-045 / D-046 diff guardrail gate during merge approval:
    /// - Under `AutoMergeHoldMode::CriticalOnly` (default, Option 1), only critical catastrophic
    ///   findings (`secret_file`, `DROP`/`TRUNCATE` SQL, `scan_incomplete`) refuse automatic approvers.
    /// - Under `AutoMergeHoldMode::Strict`, all 5 diff guardrail categories refuse automatic approvers.
    /// - Verified human actors (`is_verified_human_actor(actor) == true`) are permitted and return
    ///   `Ok(Some(finding_count))` so `approve_merge_queue_item` records their confirmation atomically.
    pub(crate) fn require_person_or_ack_for_diff_guardrails(
        &self,
        run_id: &str,
        actor: &str,
    ) -> CoreResult<Option<usize>> {
        self.require_person_or_ack_for_diff_guardrails_with_mode(
            run_id,
            actor,
            auto_merge_hold_mode_from_env(),
        )
    }

    pub(crate) fn require_person_or_ack_for_diff_guardrails_with_mode(
        &self,
        run_id: &str,
        actor: &str,
        hold_mode: AutoMergeHoldMode,
    ) -> CoreResult<Option<usize>> {
        if !diff_guardrails_enabled_from_env() || hold_mode == AutoMergeHoldMode::Off {
            return Ok(None);
        }
        let status = self.diff_guardrail_status_with_mode(run_id, hold_mode)?;
        if !status.auto_approval_blocked {
            return Ok(None);
        }
        if self.is_verified_human_actor(actor)? {
            return Ok(Some(status.findings.len()));
        }
        let blocking_details: Vec<String> = status
            .findings
            .iter()
            .filter(|f| finding_blocks_auto_merge(&f.kind, &f.detail, &f.explanation_ko, hold_mode))
            .take(3)
            .map(|f| format!("- {}", f.explanation_ko))
            .collect();
        let summary_ko = status.summary_ko.unwrap_or_else(|| {
            "변경분에서 위험 흔적이 감지되어 대표님 직접 확인이 필요합니다.".to_string()
        });
        Err(CoreError::PolicyBlocked(format!(
            "diff guardrail blocked automatic merge for run {run_id}: {summary_ko}\n{}",
            blocking_details.join("\n")
        )))
    }

    /// Records the implicit human acknowledgement row inside an active merge-approval transaction
    /// when a verified person approves a Run with unacknowledged diff guardrail findings.
    pub(crate) fn record_implicit_diff_guardrail_ack_in_tx(
        tx: &Transaction<'_>,
        task_id: &str,
        run_id: &str,
        actor: &str,
        finding_count: usize,
        timestamp: &str,
    ) -> CoreResult<()> {
        let exists: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM run_diff_guardrail_acks WHERE run_id = ?)",
            [run_id],
            |row| row.get(0),
        )?;
        if exists {
            return Ok(());
        }
        let clean_actor = actor.trim();
        let note = "대표님(사람) 직접 병합 승인으로 변경분 가드레일 확인 완료";
        tx.execute(
            "INSERT INTO run_diff_guardrail_acks (run_id, actor, note, finding_count, acknowledged_at) VALUES (?, ?, ?, ?, ?)",
            params![run_id, clean_actor, note, finding_count as i64, timestamp],
        )?;
        append_event(
            tx,
            "run",
            run_id,
            Some(task_id),
            Some(run_id),
            "diff_guardrail_acknowledged",
            clean_actor,
            json!({
                "finding_count": finding_count,
                "note": note,
                "via_direct_human_merge_approval": true,
            }),
        )?;
        Ok(())
    }

    /// Persists the Stage 3 (`D-045`) post-review & auto-merge-exclusion policy for a `security`
    /// or `architecture` task (append-only, idempotent per `task_id`).
    pub fn record_task_post_review_policy(
        &mut self,
        input: TaskPostReviewPolicyInput,
    ) -> CoreResult<TaskPostReviewPolicyRecord> {
        if let Some(existing) = self.get_task_post_review_policy(&input.task_id)? {
            return Ok(existing);
        }
        if !matches!(
            input.risk_group.as_str(),
            "security" | "architecture" | "payments" | "database" | "deployment"
        ) {
            return Err(CoreError::InvalidState(format!(
                "invalid post-review risk_group `{}`",
                input.risk_group
            )));
        }
        let timestamp = now();
        let safe_kw = mask_secret_text(&input.matched_keyword, 80);
        let safe_ko = mask_secret_text(&input.explanation_ko, 500);
        let tx = self.immediate_transaction()?;
        tx.execute(
            "INSERT INTO task_post_review_policies (task_id, project_id, risk_group, matched_keyword, matched_source, require_cross_family_review, exclude_auto_merge, explanation_ko, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                input.task_id,
                input.project_id,
                input.risk_group,
                safe_kw,
                input.matched_source,
                i64::from(input.require_cross_family_review),
                i64::from(input.exclude_auto_merge),
                safe_ko,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "task",
            &input.task_id,
            Some(&input.task_id),
            None,
            "task_post_review_policy_recorded",
            "v2-core",
            json!({
                "project_id": input.project_id,
                "risk_group": input.risk_group,
                "matched_keyword": safe_kw,
                "matched_source": input.matched_source,
                "require_cross_family_review": input.require_cross_family_review,
                "exclude_auto_merge": input.exclude_auto_merge,
                "explanation_ko": safe_ko,
            }),
        )?;
        tx.commit()?;
        self.get_task_post_review_policy(&input.task_id)?
            .ok_or_else(|| {
                CoreError::NotFound(format!("task post-review policy for {}", input.task_id))
            })
    }

    pub fn get_task_post_review_policy(
        &self,
        task_id: &str,
    ) -> CoreResult<Option<TaskPostReviewPolicyRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT task_id, project_id, risk_group, matched_keyword, matched_source, require_cross_family_review, exclude_auto_merge, explanation_ko, created_at \
                 FROM task_post_review_policies WHERE task_id = ?",
                [task_id],
                |row| {
                    Ok(TaskPostReviewPolicyRecord {
                        task_id: row.get(0)?,
                        project_id: row.get(1)?,
                        risk_group: row.get(2)?,
                        matched_keyword: row.get(3)?,
                        matched_source: row.get(4)?,
                        require_cross_family_review: row.get::<_, i64>(5)? != 0,
                        exclude_auto_merge: row.get::<_, i64>(6)? != 0,
                        explanation_ko: row.get(7)?,
                        created_at: row.get(8)?,
                    })
                },
            )
            .optional()?)
    }

    /// Returns `true` when `run_id` has a passing cross-family independent review record matching
    /// its latest submitted artifact.
    pub(crate) fn run_has_passing_independent_review(&self, run_id: &str) -> CoreResult<bool> {
        let latest_artifact_id: Option<String> = self
            .conn()
            .query_row(
                "SELECT id FROM artifacts WHERE run_id = ? ORDER BY rowid DESC LIMIT 1",
                [run_id],
                |row| row.get(0),
            )
            .optional()?;
        let latest_review: Option<(String, Option<String>)> = self
            .conn()
            .query_row(
                "SELECT status, artifact_id FROM run_independent_reviews WHERE run_id = ? ORDER BY rowid DESC LIMIT 1",
                [run_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((status, review_art_id)) = latest_review else {
            return Ok(false);
        };
        if status != crate::review::REVIEW_PASS {
            return Ok(false);
        }
        if let Some(expected_art) = latest_artifact_id {
            return Ok(review_art_id.as_deref() == Some(expected_art.as_str()));
        }
        Ok(true)
    }

    /// Enforces mandatory cross-family review passage and optional `exclude_auto_merge` on
    /// `security`, `architecture`, and `no_blueprint` tasks during merge approval (D-045 / D-046).
    pub(crate) fn require_person_for_task_post_review_policy(
        &self,
        task_id: &str,
        run_id: &str,
        actor: &str,
    ) -> CoreResult<bool> {
        let hold_mode = auto_merge_hold_mode_from_env();
        let blueprint_requires_review: bool = self
            .conn()
            .query_row(
                "SELECT COALESCE((SELECT require_cross_family_review FROM task_blueprints WHERE task_id = ? ORDER BY revision DESC, created_at DESC LIMIT 1), 0) <> 0",
                [task_id],
                |row| row.get(0),
            )
            .unwrap_or(false);
        let policy_opt = if security_arch_post_review_gate_enabled_from_env() {
            self.get_task_post_review_policy(task_id)?
        } else {
            None
        };

        let requires_cross_review = blueprint_requires_review
            || policy_opt
                .as_ref()
                .is_some_and(|p| p.require_cross_family_review);
        let is_human = self.is_verified_human_actor(actor)?;

        if requires_cross_review && !is_human && !self.run_has_passing_independent_review(run_id)? {
            let reason_ko = policy_opt
                .as_ref()
                .map(|p| p.explanation_ko.clone())
                .unwrap_or_else(|| {
                    "사전 도면 없이 직행한 과제이므로 다른 계열 AI의 독립 검수(통과)가 확인되기 전에는 자동 합병할 수 없습니다."
                        .to_string()
                });
            return Err(CoreError::PolicyBlocked(format!(
                "mandatory cross-family review missing or not passed for run {run_id}: {reason_ko}"
            )));
        }

        let Some(policy) = policy_opt else {
            return Ok(false);
        };
        let strict_manual_hold = hold_mode != AutoMergeHoldMode::Off
            && (policy.exclude_auto_merge || hold_mode == AutoMergeHoldMode::Strict);
        if !strict_manual_hold {
            return Ok(false);
        }
        if is_human {
            return Ok(true);
        }
        Err(CoreError::PolicyBlocked(format!(
            "security/architecture manual merge required for run {run_id}: {}",
            policy.explanation_ko
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EmployeeInput, FixtureMode, ProjectInput, RunInput, TaskInput};

    fn added_file(path: &str, lines: &[&str]) -> ScannedDiffFile {
        ScannedDiffFile {
            path: path.to_string(),
            old_path: None,
            status: 'A',
            added_lines: lines.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    fn modified_file(path: &str, lines: &[&str]) -> ScannedDiffFile {
        ScannedDiffFile {
            path: path.to_string(),
            old_path: None,
            status: 'M',
            added_lines: lines.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    #[test]
    fn scanner_detects_all_five_risk_categories_and_avoids_false_positives() {
        let custom_settings = ProjectGuardrailSettings {
            project_id: "p1".to_string(),
            payment_paths: vec!["src/cashier_engine".to_string()],
            include_default_payment_paths: true,
            updated_at: "2026-12-11T00:00:00Z".to_string(),
        };

        let entries = vec![
            // 1. Migration file
            added_file(
                "prisma/migrations/20261211_add_users/migration.sql",
                &["CREATE TABLE t(id INT);"],
            ),
            // 2. Destructive SQL in code (and non-matching Rust `drop` / `.truncate`)
            modified_file(
                "src/repo.rs",
                &[
                    "drop(guard);",
                    "items.truncate(5);",
                    "// DROP TABLE should_ignore_comment;",
                    r#"sqlx::query("ALTER TABLE accounts DROP COLUMN legacy_flag").execute(pool);"#,
                    r#"conn.execute("DELETE FROM sessions WHERE expired = 1", [])?;"#,
                    r#"conn.execute("TRUNCATE TABLE audit_staging", [])?;"#,
                ],
            ),
            // 2b. Markdown prose mentioning SQL keywords must NOT false-positive
            modified_file(
                "docs/DECISIONS.md",
                &["SQL 의 DROP TABLE / ALTER TABLE / TRUNCATE / DELETE FROM 설명 문서"],
            ),
            // 3. Per-project custom payment module path
            modified_file(
                "src/cashier_engine/settle.rs",
                &["pub fn charge() -> i64 { 100 }"],
            ),
            // 4. CI & deploy script
            modified_file(
                ".github/workflows/release.yml",
                &["run: cargo build --release"],
            ),
            added_file("ops/deploy-prod.ps1", &["Write-Host 'deploying'"]),
            // 5. Secret `.env` (must flag & mask) vs `.env.example` without live secrets (must NOT flag)
            added_file(
                ".env.production",
                &["STRIPE_SECRET_KEY=sk-live-1234567890abcdefghij"],
            ),
            added_file(".env.example", &["STRIPE_SECRET_KEY=your_key_here"]),
        ];

        let findings = scan_diff_entries(&entries, Some(&custom_settings));
        let by_kind_path: Vec<(&str, &str)> = findings
            .iter()
            .map(|f| (f.kind.as_str(), f.path.as_str()))
            .collect();

        assert!(by_kind_path.contains(&(
            KIND_MIGRATION_FILE,
            "prisma/migrations/20261211_add_users/migration.sql"
        )));
        assert!(by_kind_path.contains(&(KIND_DESTRUCTIVE_SQL, "src/repo.rs")));
        assert!(!by_kind_path
            .iter()
            .any(|(k, p)| *k == KIND_DESTRUCTIVE_SQL && *p == "docs/DECISIONS.md"));
        assert!(by_kind_path.contains(&(KIND_PAYMENT_MODULE, "src/cashier_engine/settle.rs")));
        assert!(by_kind_path.contains(&(KIND_DEPLOY_OR_CI_CONFIG, ".github/workflows/release.yml")));
        assert!(by_kind_path.contains(&(KIND_DEPLOY_OR_CI_CONFIG, "ops/deploy-prod.ps1")));
        assert!(by_kind_path.contains(&(KIND_SECRET_FILE, ".env.production")));
        assert!(!by_kind_path.iter().any(|(_, p)| *p == ".env.example"));

        // Verify SQL finding captured ALTER, DROP, DELETE FROM, TRUNCATE without leaking comments
        let sql_finding = findings
            .iter()
            .find(|f| f.kind == KIND_DESTRUCTIVE_SQL && f.path == "src/repo.rs")
            .expect("sql finding");
        assert!(sql_finding.explanation_ko.contains("ALTER TABLE"));
        assert!(sql_finding.explanation_ko.contains("DELETE FROM"));
        assert!(sql_finding.explanation_ko.contains("TRUNCATE TABLE"));

        // Verify raw secret value was masked in stored evidence
        let secret_finding = findings
            .iter()
            .find(|f| f.kind == KIND_SECRET_FILE && f.path == ".env.production")
            .expect("secret finding");
        let joined_ev = secret_finding.evidence.join(" ");
        assert!(!joined_ev.contains("sk-live-1234567890abcdefghij"));
        assert!(joined_ev.contains("[REDACTED]"));
    }

    #[test]
    fn project_payment_paths_can_override_defaults_when_include_defaults_is_false() {
        let strict_custom = ProjectGuardrailSettings {
            project_id: "p1".to_string(),
            payment_paths: vec!["modules/custom_pay".to_string()],
            include_default_payment_paths: false,
            updated_at: "2026-12-11T00:00:00Z".to_string(),
        };
        assert!(
            match_payment_module_path("modules/custom_pay/core.rs", Some(&strict_custom)).is_some()
        );
        assert!(
            match_payment_module_path("src/billing_notes/ui.tsx", Some(&strict_custom)).is_none()
        );
        assert!(match_payment_module_path("src/billing_notes/ui.tsx", None).is_some());
    }

    #[test]
    fn stage3_tables_enforce_append_only_triggers_and_person_only_acknowledgement() {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .init_project(ProjectInput {
                project_id: Some("p-dg".to_string()),
                name: "Diff Guardrail Repo".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: String::new(),
                objective: "Test Stage 3".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec![],
            })
            .expect("project");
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
                project_id: "p-dg".to_string(),
                goal_version_id: None,
                origin: "cli".to_string(),
                request_hash: None,
                title: "인증 토큰 검증 강화".to_string(),
                description: "만료 토큰 차단".to_string(),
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

        let saved_cfg = ledger
            .set_project_guardrail_settings("p-dg", &["src/pay_core".to_string()], true, "ceo")
            .expect("set guardrails");
        assert_eq!(saved_cfg.payment_paths, vec!["src/pay_core".to_string()]);

        let pay_finding = DiffGuardrailFinding {
            kind: KIND_PAYMENT_MODULE.to_string(),
            path: "src/pay_core/charge.rs".to_string(),
            explanation_ko: "결제 모듈 변경 확인 필요".to_string(),
            detail: "payment module edited".to_string(),
            evidence: vec!["API_SECRET=supersecretvalue123".to_string()],
        };
        let drop_finding = DiffGuardrailFinding {
            kind: KIND_DESTRUCTIVE_SQL.to_string(),
            path: "migrations/009_drop_old.sql".to_string(),
            explanation_ko: "위험 SQL 구문(DROP TABLE) 감지".to_string(),
            detail: "destructive SQL in migrations/009_drop_old.sql: DROP TABLE".to_string(),
            evidence: vec!["DROP TABLE old_invoices;".to_string()],
        };
        ledger
            .record_diff_guardrails("p-dg", &task.id, &run.id, &[pay_finding, drop_finding])
            .expect("record guardrails");

        let status = ledger.diff_guardrail_status(&run.id).expect("status");
        assert!(status.scanned);
        assert!(status.auto_approval_blocked);
        assert_eq!(status.findings.len(), 2);
        let pay_rec = status
            .findings
            .iter()
            .find(|f| f.kind == KIND_PAYMENT_MODULE)
            .expect("pay finding");
        assert!(!pay_rec.evidence[0].contains("supersecretvalue123"));
        // Under Strict mode, even non-critical `payment_module` alone blocks auto-approval,
        // whereas under CriticalOnly (Option 1 default) only critical hazards (`DROP`/`TRUNCATE`/`secret_file`) block.
        assert!(!finding_blocks_auto_merge(
            KIND_PAYMENT_MODULE,
            "payment module edited",
            "결제 모듈",
            AutoMergeHoldMode::CriticalOnly
        ));
        assert!(finding_blocks_auto_merge(
            KIND_PAYMENT_MODULE,
            "payment module edited",
            "결제 모듈",
            AutoMergeHoldMode::Strict
        ));
        assert!(finding_blocks_auto_merge(
            KIND_DESTRUCTIVE_SQL,
            "destructive SQL: DROP TABLE",
            "DROP TABLE",
            AutoMergeHoldMode::CriticalOnly
        ));
        assert!(!finding_blocks_auto_merge(
            KIND_DESTRUCTIVE_SQL,
            "destructive SQL: ALTER TABLE",
            "ALTER TABLE",
            AutoMergeHoldMode::CriticalOnly
        ));

        // Append-only triggers block UPDATE and DELETE on `run_diff_guardrails` and `task_post_review_policies`.
        assert!(ledger
            .conn()
            .execute("DELETE FROM run_diff_guardrails", [])
            .is_err());
        assert!(ledger
            .conn()
            .execute("UPDATE run_diff_guardrails SET kind = 'secret_file'", [])
            .is_err());

        let policy = ledger
            .record_task_post_review_policy(TaskPostReviewPolicyInput {
                task_id: task.id.clone(),
                project_id: "p-dg".to_string(),
                risk_group: "security".to_string(),
                matched_keyword: "인증".to_string(),
                matched_source: "title".to_string(),
                require_cross_family_review: true,
                exclude_auto_merge: true,
                explanation_ko: build_security_arch_policy_explanation_ko("security", "인증"),
            })
            .expect("policy");
        assert!(policy.exclude_auto_merge);
        assert!(ledger
            .conn()
            .execute("DELETE FROM task_post_review_policies", [])
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "UPDATE task_post_review_policies SET exclude_auto_merge = 0",
                []
            )
            .is_err());

        // Non-human actors are strictly blocked from acknowledging or auto-approving.
        for non_person in ["ceo-standing-approval", "v2-core", "sasha", "worker", ""] {
            assert!(ledger
                .acknowledge_diff_guardrails(&run.id, non_person, "자동 확인 시도")
                .is_err());
            assert!(ledger
                .require_person_or_ack_for_diff_guardrails(&run.id, non_person)
                .is_err());
            assert!(ledger
                .require_person_for_task_post_review_policy(&task.id, &run.id, non_person)
                .is_err());
        }

        // Verified human actor succeeds.
        let ack = ledger
            .acknowledge_diff_guardrails(&run.id, "ceo", "결제 금액 영향 없음 직접 확인")
            .expect("human ack");
        assert_eq!(ack.actor, "ceo");
        assert!(ledger
            .conn()
            .execute("DELETE FROM run_diff_guardrail_acks", [])
            .is_err());
        assert!(
            !ledger
                .diff_guardrail_status(&run.id)
                .expect("after ack")
                .auto_approval_blocked
        );
        assert!(ledger
            .require_person_for_task_post_review_policy(&task.id, &run.id, "ceo")
            .expect("person allowed on security task"));
    }

    #[test]
    fn env_switch_parser_defaults_on_and_recognizes_off_values() {
        assert!(parse_stage3_switch_default_true("on"));
        assert!(parse_stage3_switch_default_true("1"));
        assert!(parse_stage3_switch_default_true("true"));
        assert!(parse_stage3_switch_default_true(""));
        assert!(!parse_stage3_switch_default_true("off"));
        assert!(!parse_stage3_switch_default_true("0"));
        assert!(!parse_stage3_switch_default_true("false"));
        assert!(!parse_stage3_switch_default_true("NO"));
    }
}
