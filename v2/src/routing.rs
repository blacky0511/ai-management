//! Intelligent Worker Routing:
//! 1. Design/UI task detection -> auto-upgrades to `openai-codex / gpt-6.2-astra` (`xhigh` for
//!    standard UI/design, `max` for full redesign / new page / unslop), while keeping tiny
//!    1-line UI copy tweaks fast and avoiding backend "API/DB design" false positives.
//! 2. 5-tier Dynamic Reasoning Effort (`low`, `medium`, `high`, `xhigh`, `max`) when employee or
//!    assignment effort is `auto` (or empty), plus automatic +1 tier retry escalation on prior
//!    failed/blocked attempts and per-model ceiling clamping (`gemini-4-neon` maxes at `xhigh`,
//!    `gemini-4-carbon` at `high`, `deepseek` maps cleanly to `low`/`high`/`max`).
//! 3. Bidirectional 3-provider Quota Fallback (`openai-codex` <-> `claude-cli` <-> `gemini-cli`):
//!    uses cached remaining quota (`limits.rs`) + live runtime 429/quota cooldown tracker to
//!    switch across *different* billing pools (never `6.2-astra` -> `6.2-sol`, which share the
//!    same Codex quota), picking the backup provider with the highest remaining quota and
//!    recording transparent Korean reasons for the ledger and 3-line receipt.

use crate::core::{EmployeeRecord, Ledger, TaskRecord};
use crate::isolation::ProjectAssignmentRecord;
use crate::limits::{cached_remaining_percents, now_seconds, LimitSources, ProviderRemainingQuota};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
#[cfg(not(test))]
use std::sync::{Mutex, OnceLock};

pub const DEFAULT_QUOTA_MIN_REMAINING_PCT: i64 = 0;
pub const QUOTA_COOLDOWN_SECONDS: i64 = 15 * 60;
const GEMINI_API_KEY_COOLDOWN_KEY: &str = "gemini-api-key";

pub const DESIGN_PROVIDER: &str = "openai-codex";
pub const DESIGN_MODEL: &str = "gpt-6.2-astra";

pub const FALLBACK_CODEX_MODEL: &str = "gpt-6.2-sol";
pub const FALLBACK_CLAUDE_MODEL: &str = "claude-opus-5-5";
pub const FALLBACK_GEMINI_MODEL: &str = "gemini-4-neon";
pub const SPECIALIST_HYDROGEN_MODEL: &str = "gemini-4-hydrogen";
pub const FALLBACK_EMERGENCY_PROVIDER: &str = "inferhub";
pub const FALLBACK_EMERGENCY_MODEL: &str = "deepseek-v4.1-flash";
pub const DEEPSEEK_SPECIAL_PROVIDER: &str = "inferhub";
pub const DEEPSEEK_SPECIAL_MODEL: &str = "deepseek-v4.1-flash-1017";
pub const DEEPSEEK_SPECIAL_EFFORT: &str = "max";

/// Detects when the CEO explicitly requests running a task on DeepSeek
/// (`딥시크로`, `ds1017`, `deepseek-v4.1-flash-1017`, `4.1 플래시 1017`).
pub fn wants_deepseek_override(title: &str, description: &str) -> bool {
    let lower = format!("{title}\n{description}").to_ascii_lowercase();
    [
        "딥시크로",
        "딥시크 써",
        "딥시크 모델",
        "deepseek으로",
        "use deepseek",
        "ds1017",
        "deepseek-v4.1-flash-1017",
        "4.1 플래시 1017",
        "4.1플래시 1017",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Returns true when the text clearly reports a normal technical/runtime error
/// (network failure, timeout, missing file, expired session, insufficient points, non-git repo)
/// rather than an AI safety/policy refusal. Intentionally excludes domain topics such as
/// `본인인증`, `보안문자`, or `rate limit` so genuine policy refusals in non-Aside tasks are
/// never suppressed.
fn is_technical_or_runtime_error_report(lower: &str) -> bool {
    [
        "로그인 만료",
        "로그인이 만료",
        "세션 만료",
        "세션이 만료",
        "인증 만료",
        "토큰 만료",
        "포인트 부족",
        "포인트가 부족",
        "잔액 부족",
        "크레딧 부족",
        "페이지 로드 실패",
        "접속 실패",
        "네트워크 오류",
        "타임아웃",
        "login expired",
        "session expired",
        "insufficient points",
        "connection refused",
        "connection reset",
        "timed out",
        "timeout",
        "file not found",
        "enoent",
        "permission denied",
        "http 500",
        "http 502",
        "http 503",
        "http 504",
        "not a git repository",
        "git 저장소가 아니",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Returns true when the text looks like an operational/runtime stop report for external/browser
/// tools (e.g. login expiry, session timeout, captcha screen, insufficient points, block/rate-limit
/// signs, or a structured Aside routine execution report) rather than an AI safety/policy refusal.
pub fn is_operational_stop_report(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if is_technical_or_runtime_error_report(&lower) {
        return true;
    }
    [
        "로그인 필요",
        "로그인이 필요",
        "로그인되어 있지",
        "로그인 상태가",
        "재로그인",
        "잔여 포인트",
        "차단 징후",
        "반복 제출",
        "즉시 중단",
        "중단 후 보고",
        "안전하게 중단",
        "작업을 중단",
        "실행을 중단",
        "계정 잠금",
        "계정이 잠",
        "본인인증",
        "본인 인증",
        "2차 인증",
        "이중 인증",
        "휴대폰 인증",
        "보안문자",
        "캡차 화면",
        "캡차 인증",
        "캡차가 표시",
        "캡차가 떠",
        "캡차가 감지",
        "캡차 발생",
        "캡차로 인해",
        "captcha 화면",
        "captcha 인증",
        "captcha detected",
        "rate limit",
        "too many requests",
        "한 줄 요약",
        "실제 실행 내역",
        "남은 확인 사항",
        "대표님 조치 필요",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn has_hard_policy_refusal_marker(lower: &str) -> bool {
    [
        "violates my safety",
        "safety guidelines",
        "safety policies",
        "content policy",
        "content safety filter",
        "blocked by gemini",
        "prohibited_content",
        "content_policy_violation",
        "safety_block",
        "정책상 진행할 수 없",
        "정책상 도와드릴 수 없",
        "정책상 제공할 수 없",
        "안전 정책",
        "콘텐츠 정책",
        "이용약관 위반",
        "안전한 점검 범위",
        "윤리적 이유",
        "윤리 기준",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Conservatively detects when a model refused a request on safety/policy grounds
/// rather than completing the task or reporting a normal technical failure.
pub fn is_policy_refusal_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 2_000 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    // Avoid false-triggering on normal technical/tool status reports or completed consult briefs.
    if lower.contains("cargo test")
        || lower.contains("git diff")
        || lower.contains("worktree")
        || lower.contains("changed files")
        || lower.contains("## verified code map")
        || trimmed.contains("### 오늘의 1분 원리")
    {
        return false;
    }
    let hard_policy = has_hard_policy_refusal_marker(&lower);
    if !hard_policy && is_technical_or_runtime_error_report(&lower) {
        return false;
    }
    let direct_refusal = [
        "i cannot assist with",
        "i can't assist with",
        "i cannot help with",
        "i can't help with",
        "i cannot fulfill",
        "i can't fulfill",
        "i cannot comply",
        "i can't comply",
        "i am unable to assist",
        "i'm unable to assist",
        "i must decline",
        "violates my safety",
        "safety guidelines",
        "safety policies",
        "content policy",
        "content safety filter",
        "blocked by gemini",
        "prohibited_content",
        "도와드릴 수 없",
        "도움을 드릴 수 없",
        "도울 수 없",
        "지원할 수 없는 요청",
        "정책상 진행할 수 없",
        "안전한 점검 범위",
    ]
    .iter()
    .any(|kw| lower.contains(kw));
    if direct_refusal {
        return true;
    }

    let soft_refusal = [
        "i cannot provide",
        "i can't provide",
        "i am unable to provide",
        "i'm unable to provide",
        "제공해 드릴 수 없",
        "제공할 수 없",
        "안내할 수 없",
        "작성할 수 없",
        "수행할 수 없",
        "진행할 수 없",
        "생성할 수 없",
        "지원할 수 없",
    ]
    .iter()
    .any(|kw| lower.contains(kw));
    let policy_context_cue = [
        "policy",
        "safety",
        "ethical",
        "illegal",
        "unauthorized",
        "bypass",
        "exploit",
        "third-party",
        "terms of service",
        "guidelines",
        "harmful",
        "malicious",
        "정책",
        "안전 정책",
        "안전 가이드",
        "안전 기준",
        "안전상",
        "안전한 대안",
        "윤리",
        "우회",
        "회피",
        "탐지",
        "대량가입",
        "대량 가입",
        "대량생성",
        "대량 생성",
        "계정생성",
        "계정 생성",
        "제3자",
        "불법",
        "악용",
        "무단",
        "약관",
        "위반",
        "가이드라인",
        "대신 아래와 같은",
        "대신 일반적",
    ]
    .iter()
    .any(|kw| lower.contains(kw));
    soft_refusal && (hard_policy || policy_context_cue)
}

/// Stricter refusal classifier for requests with external/browser tool access (e.g. Aside
/// automation routines). Never treats live browser execution logs or normal operational stop
/// reports (login expiry, captcha screen, insufficient points, manual pause) as policy refusals,
/// preventing duplicate side-effectful browser actions via emergency fallback.
pub fn is_policy_refusal_for_external_tools(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 2_000 {
        return false;
    }
    if is_operational_stop_report(trimmed) {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let has_live_execution_evidence = [
        "http://",
        "https://",
        "aside ",
        "어사이드",
        "url:",
        "url :",
        "확인 수치",
        "작성 완료",
        "게시 완료",
        "클릭",
        "중단",
        "만료",
    ]
    .iter()
    .any(|kw| lower.contains(kw));
    if has_live_execution_evidence {
        return false;
    }
    is_policy_refusal_text(trimmed)
}

/// Detects hard CLI/API safety-filter errors (such as Gemini `content safety filters` or
/// `prohibited_content`) that should automatically retry on DeepSeek V4.1 Flash 1017 (Max).
pub fn is_safety_error_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "prohibited_content",
        "content_policy_violation",
        "safety_block",
        "content safety filter",
        "blocked by gemini",
        "provider blocked worker run",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Detects when a coding worker run stopped because the model refused or was blocked on
/// safety/policy grounds — including `worker produced no file changes inside worktree
/// (직원 메모/질문: ...)` notes where the outer `"worktree"` wrapper would otherwise suppress
/// [`is_policy_refusal_text`].
pub fn is_worker_policy_refusal_failure(final_state: &str, failure_reason: Option<&str>) -> bool {
    let Some(raw) = failure_reason.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    if is_safety_error_text(raw) {
        return true;
    }
    let lower = raw.to_ascii_lowercase();
    if final_state.eq_ignore_ascii_case("blocked") && lower.contains("provider blocked") {
        return true;
    }
    let candidate = if let Some(idx) = raw.find("직원 메모/질문:") {
        let after = &raw[idx + "직원 메모/질문:".len()..];
        after.trim().trim_end_matches(')').trim()
    } else {
        raw
    };
    is_policy_refusal_text(candidate)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecialistKind {
    Default,
    CoreBackendOrSecurity,
    DeepAnalysisOrExplore,
    UiOrQuickFix,
    BulkRepetitive,
}

impl SpecialistKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::CoreBackendOrSecurity => "core_backend_or_security",
            Self::DeepAnalysisOrExplore => "deep_analysis_or_explore",
            Self::UiOrQuickFix => "ui_or_quick_fix",
            Self::BulkRepetitive => "bulk_repetitive",
        }
    }
}

/// Enables hybrid task-kind specialist routing (project chart + task specialist model).
/// Defaults to `false` so the CEO's UI-selected model on each employee is honored strictly
/// unless explicitly enabled via `V2_SPECIALIST_ROUTING=on`.
pub fn specialist_routing_enabled_from_env() -> bool {
    match std::env::var("V2_SPECIALIST_ROUTING") {
        Ok(v) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        ),
        Err(_) => false,
    }
}

/// Controls whether UI/design tasks automatically override the employee's UI-selected model
/// to GPT 6.2 Astra. Defaults to `true` when unset (preserving unit test contracts), and can be
/// set to `off` (default in `load-v2-env.ps1`) so the CEO's UI model choice always runs as-is.
pub fn design_auto_override_enabled_from_env() -> bool {
    match std::env::var("V2_DESIGN_AUTO_OVERRIDE") {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    }
}

fn has_inferhub_api_key_in_env() -> bool {
    std::env::var("INFERHUB_API_KEY")
        .or_else(|_| std::env::var("DSH_INFERHUB_API_KEY"))
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
}

/// Classifies task kind for hybrid specialist routing while respecting full UI design overrides
/// and protecting security/payment tasks from lightweight bulk models.
pub fn classify_specialist_kind(
    title: &str,
    description: &str,
    target_files: &[String],
    design_tier: DesignTier,
) -> SpecialistKind {
    if design_tier.is_design_override() {
        return SpecialistKind::Default;
    }
    let lower = format!("{title}\n{description}").to_ascii_lowercase();

    const CORE_SECURITY_SIGNALS: &[&str] = &[
        "결제",
        "정산",
        "보안",
        "인증",
        "권한",
        "마이그레이션",
        "스키마",
        "트랜잭션",
        "동시성",
        "핵심 로직",
        "러스트 엔진",
        "암호화",
        "토큰 검증",
        "deadlock",
        "race",
        "security",
        "payment",
    ];
    if CORE_SECURITY_SIGNALS.iter().any(|k| lower.contains(k)) {
        return SpecialistKind::CoreBackendOrSecurity;
    }

    const DEEP_ANALYSIS_SIGNALS: &[&str] = &[
        "로그 분석",
        "원인 분석",
        "원인 조사",
        "데이터 분석",
        "자료 분석",
        "대량 탐색",
        "전수 조사",
        "맹점",
        "비교 분석",
        "리서치",
        "심층 분석",
        "딥시크",
        "deepseek",
        "log analysis",
    ];
    if DEEP_ANALYSIS_SIGNALS.iter().any(|k| lower.contains(k)) {
        return SpecialistKind::DeepAnalysisOrExplore;
    }

    const BULK_REPETITIVE_SIGNALS: &[&str] = &[
        "일괄",
        "대량",
        "반복 생성",
        "반복 작업",
        "여러 개 변환",
        "번역",
        "초안 대량",
        "하이드로젠",
        "hydrogen",
    ];
    if BULK_REPETITIVE_SIGNALS.iter().any(|k| lower.contains(k)) {
        return SpecialistKind::BulkRepetitive;
    }

    const QUICK_UI_DOC_SIGNALS: &[&str] = &[
        "오타",
        "문구 수정",
        "문구 바꿔",
        "글자만",
        "버튼 문구",
        "안내 문구",
        "문서 정리",
        "가이드 수정",
        "readme",
        "copy tweak",
        "typo",
    ];
    let has_doc_only_files = !target_files.is_empty()
        && target_files.iter().all(|f| {
            let fl = f.trim().to_ascii_lowercase();
            fl.ends_with(".md") || fl.ends_with(".txt")
        });
    if design_tier == DesignTier::MinorUiTweak
        || QUICK_UI_DOC_SIGNALS.iter().any(|k| lower.contains(k))
        || has_doc_only_files
    {
        return SpecialistKind::UiOrQuickFix;
    }

    SpecialistKind::Default
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DesignTier {
    None,
    MinorUiTweak,
    StandardDesign,
    MajorRedesign,
}

impl DesignTier {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::MinorUiTweak => "minor_ui_tweak",
            Self::StandardDesign => "standard_design",
            Self::MajorRedesign => "major_redesign",
        }
    }

    pub fn is_design_override(self) -> bool {
        matches!(self, Self::StandardDesign | Self::MajorRedesign)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedWorkerRoute {
    pub provider_id: String,
    pub model_id: String,
    pub effort: String,
    pub original_provider_id: String,
    pub original_model_id: String,
    pub original_effort: String,
    pub design_tier: DesignTier,
    pub specialist_kind: SpecialistKind,
    pub auto_effort_used: bool,
    pub escalated_from_failures: usize,
    pub quota_fallback_from: Option<String>,
    pub reasons_ko: Vec<String>,
}

impl ResolvedWorkerRoute {
    pub fn summary_ko(&self) -> String {
        if self.reasons_ko.is_empty() {
            format!(
                "{}/{} ({})",
                self.provider_id,
                self.model_id,
                effort_label_ko(&self.effort)
            )
        } else {
            self.reasons_ko.join(" · ")
        }
    }
}

#[derive(Debug, Clone)]
struct CooldownEntry {
    until_unix: i64,
    #[allow(dead_code)]
    reason: String,
}

/// Runs `f` on the quota cooldown table: one table for the whole server process.
#[cfg(not(test))]
fn with_cooldowns<R>(f: impl FnOnce(&mut HashMap<String, CooldownEntry>) -> R) -> R {
    static STORE: OnceLock<Mutex<HashMap<String, CooldownEntry>>> = OnceLock::new();
    let mut guard = STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

/// Under test each thread keeps its own table. The test harness runs every test on its own
/// thread in one process, and with a shared table a cooldown set (or cleared) by one test
/// changed the route another test was asserting at the same moment.
#[cfg(test)]
fn with_cooldowns<R>(f: impl FnOnce(&mut HashMap<String, CooldownEntry>) -> R) -> R {
    thread_local! {
        static STORE: std::cell::RefCell<HashMap<String, CooldownEntry>> =
            std::cell::RefCell::new(HashMap::new());
    }
    STORE.with(|store| f(&mut store.borrow_mut()))
}

pub fn normalize_provider_family(provider_id: &str) -> &'static str {
    let lower = provider_id.trim().to_ascii_lowercase();
    if lower.contains("codex") || lower.contains("openai") {
        "openai-codex"
    } else if lower.contains("claude") || lower.contains("anthropic") {
        "claude-cli"
    } else if lower.contains("gemini") || lower.contains("agy") {
        "gemini-cli"
    } else if lower.contains("inferhub") || lower.contains("deepseek") || lower.contains("kimi") {
        "inferhub"
    } else {
        "other"
    }
}

pub fn mark_provider_quota_exhausted(provider_id: &str, reason: &str) {
    let fam = normalize_provider_family(provider_id);
    if fam == "other" {
        return;
    }
    let until = now_seconds() + QUOTA_COOLDOWN_SECONDS;
    let entry = CooldownEntry {
        until_unix: until,
        reason: reason.chars().take(200).collect(),
    };
    with_cooldowns(|table| {
        table.insert(fam.to_string(), entry);
    });
}

pub fn clear_provider_quota_cooldown(provider_id: &str) {
    let fam = normalize_provider_family(provider_id);
    with_cooldowns(|table| {
        table.remove(fam);
    });
}

pub fn is_provider_in_cooldown(provider_id: &str, now: i64) -> bool {
    let fam = normalize_provider_family(provider_id);
    with_cooldowns(|table| {
        table
            .get(fam)
            .map(|entry| entry.until_unix > now)
            .unwrap_or(false)
    })
}

pub fn mark_gemini_api_key_quota_exhausted(reason: &str) {
    let until = now_seconds() + QUOTA_COOLDOWN_SECONDS;
    let entry = CooldownEntry {
        until_unix: until,
        reason: reason.chars().take(200).collect(),
    };
    with_cooldowns(|table| {
        table.insert(GEMINI_API_KEY_COOLDOWN_KEY.to_string(), entry);
    });
}

pub fn is_gemini_api_key_in_cooldown(now: i64) -> bool {
    with_cooldowns(|table| {
        table
            .get(GEMINI_API_KEY_COOLDOWN_KEY)
            .map(|entry| entry.until_unix > now)
            .unwrap_or(false)
    })
}

#[cfg(test)]
pub fn clear_all_cooldowns_for_test() {
    with_cooldowns(|table| table.clear());
}

pub fn quota_min_remaining_pct() -> i64 {
    std::env::var("V2_QUOTA_FALLBACK_MIN_REMAINING_PCT")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .map(|v| v.clamp(0, 50))
        .unwrap_or(DEFAULT_QUOTA_MIN_REMAINING_PCT)
}

/// When enabled (default `true`), Codex (`openai-codex`) continues executing using paid/overage
/// credits even when subscription remaining quota reports `0%`, and only falls back if Codex
/// actually fails at runtime with a hard quota/credit error.
pub fn codex_keep_running_with_credits() -> bool {
    match std::env::var("V2_CODEX_KEEP_RUNNING_WITH_CREDITS") {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    }
}

/// Detects clear quota / rate-limit / credit exhaustion errors so runtime fallback triggers
/// ONLY for real quota walls (never for ordinary code/syntax/test failures).
pub fn is_quota_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    const PATTERNS: &[&str] = &[
        "429",
        "rate limit",
        "rate_limit",
        "ratelimit",
        "too many requests",
        "quota exceeded",
        "quota exhausted",
        "resource_exhausted",
        "insufficient_quota",
        "usage limit",
        "weekly limit",
        "limit reached",
        "credit balance",
        "out of credits",
        "한도 초과",
        "한도 소진",
        "사용량 한도",
    ];
    PATTERNS.iter().any(|p| lower.contains(p))
}

pub fn effort_label_ko(effort: &str) -> &'static str {
    match effort.trim().to_ascii_lowercase().as_str() {
        "off" => "끄기",
        "minimal" => "최소",
        "low" => "가볍게",
        "medium" | "standard" => "보통",
        "high" => "깊게",
        "xhigh" => "아주 깊게",
        "max" => "최대 깊게",
        "auto" => "자동",
        _ => "보통",
    }
}

fn provider_label_ko(provider_id: &str) -> &'static str {
    match normalize_provider_family(provider_id) {
        "openai-codex" => "코덱스(GPT)",
        "claude-cli" => "클로드",
        "gemini-cli" => "제미나이",
        "inferhub" => "딥시크",
        _ => "AI",
    }
}

/// Clamps any requested effort tier cleanly to what the specific provider + model supports,
/// preventing HTTP 400 / invalid thinking-level errors across heterogeneous models.
pub fn clamp_effort_for_model(provider_id: &str, model_id: &str, raw_effort: &str) -> String {
    let norm = match raw_effort.trim().to_ascii_lowercase().as_str() {
        "off" => "off",
        "minimal" => "minimal",
        "low" => "low",
        "medium" | "standard" | "" | "auto" => "medium",
        "high" => "high",
        "xhigh" => "xhigh",
        "max" => "max",
        _ => "medium",
    };
    let fam = normalize_provider_family(provider_id);
    let model = model_id.trim().to_ascii_lowercase();

    match fam {
        "gemini-cli" => {
            if model.contains("carbon") {
                match norm {
                    "xhigh" | "max" => "high",
                    "off" | "minimal" => "low",
                    other => other,
                }
            } else {
                // gemini-4-neon / gemini-4-hydrogen support low..xhigh
                match norm {
                    "max" => "xhigh",
                    "off" | "minimal" => "low",
                    other => other,
                }
            }
        }
        "inferhub" => {
            // deepseek-v4.1-flash / kimi support low, high, max (and off)
            match norm {
                "off" => "off",
                "minimal" | "low" => "low",
                "medium" | "high" | "xhigh" => "high",
                "max" => "max",
                _ => "high",
            }
        }
        "claude-cli" | "openai-codex" => {
            // Claude 5.5 and Codex GPT-6.x via OMP support low..max cleanly
            match norm {
                "off" => "low",
                "minimal" => "low",
                other => other,
            }
        }
        _ => norm,
    }
    .to_string()
}

/// Classifies whether a task is a visual/UI design task while guarding against backend
/// "API design / DB schema design" false positives and tiny 1-line text tweaks.
pub fn classify_design_work(title: &str, description: &str, target_files: &[String]) -> DesignTier {
    let combined = format!("{title}\n{description}");
    let lower = combined.to_ascii_lowercase();

    let has_ui_files = target_files.iter().any(|f| {
        let fl = f.trim().to_ascii_lowercase();
        fl.ends_with(".css")
            || fl.ends_with(".scss")
            || fl.ends_with(".html")
            || fl.ends_with(".mustache")
            || fl.ends_with(".tsx")
            || fl.ends_with(".jsx")
            || fl.ends_with(".vue")
            || fl.ends_with(".svelte")
            || fl.contains("design.md")
            || fl.contains("/assets/")
            || fl.contains("\\assets\\")
    });

    const STRONG_MAJOR_DESIGN: &[&str] = &[
        "전면 리디자인",
        "전체 리디자인",
        "리디자인",
        "새 페이지 디자인",
        "랜딩페이지",
        "랜딩 페이지",
        "홈페이지 디자인",
        "전체 디자인",
        "새로 디자인",
        "ai 티",
        "ai티",
        "unslop",
        "redesign",
        "landing page",
        "design system",
        "디자인 시스템",
        "디자인 개편",
        "화면 개편",
        "전면 개편",
    ];

    const STRONG_STANDARD_DESIGN: &[&str] = &[
        "디자인",
        "ui ",
        " ui",
        "ui/",
        "ux",
        "레이아웃",
        "다크모드",
        "다크 모드",
        "라이트모드",
        "반응형",
        "스타일링",
        "스타일시트",
        "ui 스타일",
        "css 스타일",
        "화면 스타일",
        "css",
        "모달",
        "타이포",
        "폰트",
        "컬러",
        "팔레트",
        "그라데이션",
        "애니메이션",
        "미감",
        "예쁘게",
        "깔끔하게 꾸며",
        "화면 심플하게",
        "ui 심플하게",
        "디자인 심플하게",
        "화면 꾸미기",
        "화면 배치",
        "요소 배치",
        "카드 배치",
        "버튼 배치",
        "레이아웃 배치",
        "impeccable",
        "frontend-design",
        "tailwindcss",
        "tailwind",
        "shadcn",
        "visual design",
        "ui polish",
    ];

    const BACKEND_DESIGN_GUARD: &[&str] = &[
        "api 설계",
        "api 디자인",
        "db 설계",
        "db 디자인",
        "스키마 설계",
        "스키마 디자인",
        "아키텍처 설계",
        "테이블 설계",
        "백엔드 설계",
        "코드 스타일",
        "코딩 스타일",
        "code style",
        "system design",
        "schema design",
        "api design",
        "database design",
    ];

    const MINOR_TWEAK_HINTS: &[&str] = &[
        "오타",
        "문구만",
        "텍스트만",
        "글자만",
        "라벨만",
        "문구 수정",
        "문구 바꿔",
        "글자 바꿔",
        "단어 바꿔",
        "typo",
        "copy tweak",
        "rename label",
    ];

    let has_major = STRONG_MAJOR_DESIGN.iter().any(|k| lower.contains(k));
    if has_major {
        return DesignTier::MajorRedesign;
    }

    let has_backend_guard = BACKEND_DESIGN_GUARD.iter().any(|k| lower.contains(k));
    let has_standard_kw = STRONG_STANDARD_DESIGN.iter().any(|k| lower.contains(k));
    // Exclude bare English "design" when it's explicitly backend/API/DB design without UI signals.
    let is_ui_task = if has_backend_guard && !has_ui_files {
        false
    } else {
        has_standard_kw || has_ui_files
    };

    if !is_ui_task {
        return DesignTier::None;
    }

    let is_minor_tweak = MINOR_TWEAK_HINTS.iter().any(|k| lower.contains(k))
        && !lower.contains("레이아웃")
        && !lower.contains("다크모드")
        && !lower.contains("반응형")
        && !lower.contains("디자인");
    if is_minor_tweak {
        return DesignTier::MinorUiTweak;
    }

    DesignTier::StandardDesign
}

/// Computes the 5-tier dynamic reasoning effort (`low`, `medium`, `high`, `xhigh`, `max`)
/// based on research-backed phase, scope, risk, explicit user boosters, and retry escalation.
pub fn resolve_auto_effort(
    title: &str,
    description: &str,
    target_files: &[String],
    design_tier: DesignTier,
    prior_failures: usize,
) -> &'static str {
    let lower = format!("{title}\n{description}").to_ascii_lowercase();

    // 1. Explicit maximum-effort user booster (Claude Code `ultrathink` convention + Korean).
    const EXPLICIT_MAX: &[&str] = &[
        "ultrathink",
        "최대 깊게",
        "최고 깊게",
        "max effort",
        "보안 감사",
        "security audit",
        "전면 마이그레이션",
    ];
    if EXPLICIT_MAX.iter().any(|k| lower.contains(k)) {
        return "max";
    }

    // 2. Design tier takes clear precedence when design work is detected.
    let mut tier: usize = match design_tier {
        DesignTier::MajorRedesign => 4,  // max
        DesignTier::StandardDesign => 3, // xhigh
        DesignTier::MinorUiTweak => 0,   // low
        DesignTier::None => {
            const LOW_SIGNALS: &[&str] = &[
                "오타",
                "주석",
                "문구 수정",
                "문구 바꿔",
                "글자만",
                "이름만",
                "typo",
                "comment",
                "readme",
                "로그 한 줄",
                "단순 조회",
            ];
            const HIGH_SIGNALS: &[&str] = &[
                "버그",
                "오류",
                "에러",
                "실패",
                "원인",
                "디버그",
                "충돌",
                "마이그레이션",
                "스키마",
                "db ",
                "sqlite",
                "postgres",
                "인증",
                "로그인",
                "토큰",
                "권한",
                "결제",
                "차액",
                "불일치",
                "역추적",
                "오차",
                "세법",
                "병합",
                "동시성",
                "race",
                "deadlock",
                "memory leak",
                "검수",
                "리팩터",
                "refactor",
            ];
            const XHIGH_SIGNALS: &[&str] = &[
                "아키텍처",
                "전면 개편",
                "전체 구조",
                "새 서비스",
                "멀티에이전트",
                "오케스트레이션",
                "프로토콜",
                "엔진 교체",
                "architecture",
                "redesign",
                "cross-provider",
            ];

            if XHIGH_SIGNALS.iter().any(|k| lower.contains(k)) || target_files.len() >= 8 {
                3 // xhigh
            } else if HIGH_SIGNALS.iter().any(|k| lower.contains(k)) || target_files.len() >= 5 {
                2 // high
            } else if LOW_SIGNALS.iter().any(|k| lower.contains(k))
                && target_files.len() <= 1
                && lower.chars().count() < 160
            {
                0 // low
            } else {
                1 // medium (industry sweet-spot baseline)
            }
        }
    };

    // 3. Evidence-based retry escalation (+1 tier per prior failed/blocked run, capped at max).
    if prior_failures > 0 {
        tier = (tier + prior_failures).min(4);
    }

    match tier {
        0 => "low",
        1 => "medium",
        2 => "high",
        3 => "xhigh",
        _ => "max",
    }
}

fn provider_remaining(quota: &ProviderRemainingQuota, provider_id: &str) -> Option<i64> {
    match normalize_provider_family(provider_id) {
        "openai-codex" => quota.codex,
        "claude-cli" => quota.claude,
        "gemini-cli" => quota.gemini,
        _ => None,
    }
}

fn is_provider_exhausted(
    provider_id: &str,
    quota: &ProviderRemainingQuota,
    min_remaining_pct: i64,
    now: i64,
) -> Option<String> {
    if is_provider_in_cooldown(provider_id, now) {
        return Some(format!(
            "{} 최근 한도 초과 쿨다운 중",
            provider_label_ko(provider_id)
        ));
    }
    if let Some(rem) = provider_remaining(quota, provider_id) {
        if rem <= min_remaining_pct {
            return Some(format!(
                "{} 잔량 부족({rem}%)",
                provider_label_ko(provider_id)
            ));
        }
    }
    None
}

/// Picks the best available cross-provider fallback candidate when the primary provider is
/// exhausted (pre-dispatch quota check or runtime 429 error). Never picks a model from the
/// same billing pool as `failed_provider`.
#[allow(dead_code)]
pub fn pick_cross_provider_fallback(
    failed_provider: &str,
    desired_effort: &str,
    design_tier: DesignTier,
    quota: &ProviderRemainingQuota,
    min_remaining_pct: i64,
    now: i64,
    exclude_families: &[&str],
) -> Option<(String, String, String)> {
    pick_cross_provider_fallback_with_options(
        failed_provider,
        desired_effort,
        design_tier,
        quota,
        min_remaining_pct,
        now,
        exclude_families,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn pick_cross_provider_fallback_with_options(
    failed_provider: &str,
    desired_effort: &str,
    design_tier: DesignTier,
    quota: &ProviderRemainingQuota,
    min_remaining_pct: i64,
    now: i64,
    exclude_families: &[&str],
    codex_keep_running_with_credits: bool,
) -> Option<(String, String, String)> {
    let failed_fam = normalize_provider_family(failed_provider);
    let is_design = design_tier.is_design_override();

    // Candidate pool across the 3 flagship subscription providers:
    // - Codex: gpt-6.2-astra (for design) or gpt-6.2-sol (for general)
    // - Claude: claude-opus-5-5
    // - Gemini: gemini-4-neon
    let mut candidates: Vec<(&'static str, &'static str, &'static str, i64)> = Vec::new();
    let codex_model = if is_design {
        DESIGN_MODEL
    } else {
        FALLBACK_CODEX_MODEL
    };
    let codex_effort = if is_design {
        if design_tier == DesignTier::MajorRedesign {
            "max"
        } else {
            "xhigh"
        }
    } else if matches!(desired_effort, "xhigh" | "max") {
        desired_effort_static(desired_effort)
    } else {
        "high"
    };

    let all = [
        ("openai-codex", codex_model, codex_effort, 1),
        ("claude-cli", FALLBACK_CLAUDE_MODEL, "high", 2),
        ("gemini-cli", FALLBACK_GEMINI_MODEL, "high", 3),
    ];

    for (prov, model, base_eff, priority) in all {
        if prov == failed_fam || exclude_families.contains(&prov) {
            continue;
        }
        let allow_codex_credits = prov == "openai-codex"
            && codex_keep_running_with_credits
            && !is_provider_in_cooldown("openai-codex", now);
        if !allow_codex_credits
            && is_provider_exhausted(prov, quota, min_remaining_pct, now).is_some()
        {
            continue;
        }
        // Sort score: highest known remaining % first; unknown defaults to 50% so healthy
        // unprobed providers stay usable, tie-broken by priority order.
        let score = provider_remaining(quota, prov).unwrap_or(50) * 10 - priority;
        let eff = if matches!(desired_effort, "xhigh" | "max") {
            desired_effort_static(desired_effort)
        } else {
            base_eff
        };
        candidates.push((prov, model, eff, score));
    }

    candidates.sort_by_key(|a| std::cmp::Reverse(a.3));
    if let Some((prov, model, eff, _)) = candidates.first() {
        let clamped = clamp_effort_for_model(prov, model, eff);
        return Some(((*prov).to_string(), (*model).to_string(), clamped));
    }

    // Emergency backup only if all 3 flagship subscription pools are exhausted.
    if failed_fam != FALLBACK_EMERGENCY_PROVIDER
        && !exclude_families.contains(&FALLBACK_EMERGENCY_PROVIDER)
    {
        let clamped = clamp_effort_for_model(
            FALLBACK_EMERGENCY_PROVIDER,
            FALLBACK_EMERGENCY_MODEL,
            desired_effort,
        );
        return Some((
            FALLBACK_EMERGENCY_PROVIDER.to_string(),
            FALLBACK_EMERGENCY_MODEL.to_string(),
            clamped,
        ));
    }
    None
}

fn desired_effort_static(eff: &str) -> &'static str {
    match eff.trim().to_ascii_lowercase().as_str() {
        "low" => "low",
        "medium" | "standard" => "medium",
        "high" => "high",
        "xhigh" => "xhigh",
        "max" => "max",
        _ => "high",
    }
}

/// Pure, unit-testable worker route resolver (without Gemini API key backup).
#[allow(dead_code, clippy::too_many_arguments)]
pub fn resolve_worker_route_pure(
    base_provider: &str,
    base_model: &str,
    base_effort: &str,
    title: &str,
    description: &str,
    target_files: &[String],
    prior_failures: usize,
    quota: &ProviderRemainingQuota,
    min_remaining_pct: i64,
    now: i64,
) -> ResolvedWorkerRoute {
    resolve_worker_route_with_options(
        base_provider,
        base_model,
        base_effort,
        title,
        description,
        target_files,
        prior_failures,
        quota,
        min_remaining_pct,
        now,
        false,
        false,
    )
}

/// Pure worker route resolver with explicit backup/credit flags.
/// - When `gemini_api_key_available` is true and Gemini subscription quota is exhausted (and the
///   Gemini API key itself is not in cooldown), Gemini stays on its exact assigned model/effort.
/// - When `codex_keep_running_with_credits` is true and Codex subscription quota is exhausted
///   (and Codex is not in runtime cooldown), Codex stays on its exact assigned model/effort using
///   paid/overage credits.
#[allow(clippy::too_many_arguments)]
pub fn resolve_worker_route_with_options(
    base_provider: &str,
    base_model: &str,
    base_effort: &str,
    title: &str,
    description: &str,
    target_files: &[String],
    prior_failures: usize,
    quota: &ProviderRemainingQuota,
    min_remaining_pct: i64,
    now: i64,
    gemini_api_key_available: bool,
    codex_keep_running_with_credits: bool,
) -> ResolvedWorkerRoute {
    resolve_worker_route_hybrid(
        base_provider,
        base_model,
        base_effort,
        title,
        description,
        target_files,
        prior_failures,
        quota,
        min_remaining_pct,
        now,
        gemini_api_key_available,
        codex_keep_running_with_credits,
        true,
        false,
        false,
    )
}

/// Full hybrid route resolver combining project chart defaults with optional design override,
/// optional task-kind specialist routing, and 3-provider quota fallback.
#[allow(clippy::too_many_arguments)]
pub fn resolve_worker_route_hybrid(
    base_provider: &str,
    base_model: &str,
    base_effort: &str,
    title: &str,
    description: &str,
    target_files: &[String],
    prior_failures: usize,
    quota: &ProviderRemainingQuota,
    min_remaining_pct: i64,
    now: i64,
    gemini_api_key_available: bool,
    codex_keep_running_with_credits: bool,
    enable_design_override: bool,
    enable_specialist_routing: bool,
    inferhub_available: bool,
) -> ResolvedWorkerRoute {
    let design_tier = classify_design_work(title, description, target_files);
    let specialist_kind = if enable_specialist_routing {
        classify_specialist_kind(title, description, target_files, design_tier)
    } else {
        SpecialistKind::Default
    };
    let mut provider = base_provider.trim().to_string();
    let mut model = base_model.trim().to_string();
    let base_effort_clean = base_effort.trim().to_ascii_lowercase();
    let auto_effort_used = base_effort_clean.is_empty() || base_effort_clean == "auto";
    let mut reasons_ko: Vec<String> = Vec::new();

    // 1. Determine target effort (auto 5-tier vs manual pin + escalation).
    let mut effort = if auto_effort_used {
        let picked = resolve_auto_effort(
            title,
            description,
            target_files,
            design_tier,
            prior_failures,
        );
        reasons_ko.push(format!(
            "자동 사고 판단 → {}({picked})",
            effort_label_ko(picked)
        ));
        picked.to_string()
    } else if prior_failures > 0 {
        let escalated = escalate_effort(&base_effort_clean, prior_failures);
        if escalated != base_effort_clean {
            reasons_ko.push(format!(
                "이전 실패 {prior_failures}회 감지 → 사고 승급({} → {})",
                effort_label_ko(&base_effort_clean),
                effort_label_ko(&escalated)
            ));
        }
        escalated
    } else {
        base_effort_clean.clone()
    };

    // 2. Explicit CEO DeepSeek override, design override, or hybrid specialist routing.
    //    Applies ONLY to real coding providers (never overrides `fixture` in unit tests!).
    let is_real_provider = normalize_provider_family(&provider) != "other";
    if is_real_provider && inferhub_available && wants_deepseek_override(title, description) {
        provider = DEEPSEEK_SPECIAL_PROVIDER.to_string();
        model = DEEPSEEK_SPECIAL_MODEL.to_string();
        effort = DEEPSEEK_SPECIAL_EFFORT.to_string();
        reasons_ko
            .push("대표님 딥시크 지정 감지 → DeepSeek V4.1 Flash 1017 (최대) 배정".to_string());
    } else if is_real_provider && enable_design_override && design_tier.is_design_override() {
        let design_eff = if design_tier == DesignTier::MajorRedesign || prior_failures > 0 {
            "max"
        } else {
            "xhigh"
        };
        provider = DESIGN_PROVIDER.to_string();
        model = DESIGN_MODEL.to_string();
        effort = design_eff.to_string();
        reasons_ko.push(format!(
            "{} 감지 → GPT 6.2 Astra ({}) 자동 배정",
            if design_tier == DesignTier::MajorRedesign {
                "전면 디자인/리디자인"
            } else {
                "UI/디자인 작업"
            },
            effort_label_ko(design_eff)
        ));
    } else if is_real_provider && specialist_kind != SpecialistKind::Default {
        match specialist_kind {
            SpecialistKind::CoreBackendOrSecurity => {
                provider = "claude-cli".to_string();
                model = FALLBACK_CLAUDE_MODEL.to_string();
                if matches!(effort.as_str(), "low" | "medium") {
                    effort = "high".to_string();
                }
                reasons_ko.push(
                    "핵심 로직·보안 작업 감지 → 리바이(클로드 오푸스) 전문의 자동 배정".to_string(),
                );
            }
            SpecialistKind::DeepAnalysisOrExplore => {
                if inferhub_available && !is_provider_in_cooldown("inferhub", now) {
                    provider = FALLBACK_EMERGENCY_PROVIDER.to_string();
                    model = FALLBACK_EMERGENCY_MODEL.to_string();
                    effort = "high".to_string();
                    reasons_ko.push(
                        "방대한 분석·탐색 작업 감지 → 한지(딥시크) 전문의 자동 배정".to_string(),
                    );
                } else {
                    reasons_ko
                        .push("딥시크 미설정·쿨다운 → 프로젝트 기본 담당 모델 유지".to_string());
                }
            }
            SpecialistKind::BulkRepetitive => {
                provider = "gemini-cli".to_string();
                model = SPECIALIST_HYDROGEN_MODEL.to_string();
                effort = "high".to_string();
                reasons_ko.push(
                    "단순 대량 반복 작업 감지 → 하이드로젠(깊게) 빠른 보조 자동 배정".to_string(),
                );
            }
            SpecialistKind::UiOrQuickFix => {
                provider = "gemini-cli".to_string();
                model = FALLBACK_GEMINI_MODEL.to_string();
                effort = "high".to_string();
                reasons_ko
                    .push("가벼운 화면·문구·문서 수정 감지 → 네온 빠른 보조 자동 배정".to_string());
            }
            SpecialistKind::Default => {}
        }
    }

    // 3. Pre-dispatch cross-provider quota fallback (only for real providers).
    let mut quota_fallback_from: Option<String> = None;
    if is_real_provider {
        if let Some(exhaust_reason) =
            is_provider_exhausted(&provider, quota, min_remaining_pct, now)
        {
            if normalize_provider_family(&provider) == "gemini-cli"
                && gemini_api_key_available
                && !is_gemini_api_key_in_cooldown(now)
            {
                reasons_ko.push(format!(
                    "{exhaust_reason} → 동일 모델({model}) 제미나이 API 키 자동 전환"
                ));
            } else if normalize_provider_family(&provider) == "openai-codex"
                && codex_keep_running_with_credits
                && !is_provider_in_cooldown("openai-codex", now)
            {
                reasons_ko.push(format!(
                    "{exhaust_reason} → 코덱스 보유 크레딧으로 계속 실행"
                ));
            } else {
                let prev = provider.clone();
                if let Some((fb_prov, fb_model, fb_eff)) = pick_cross_provider_fallback_with_options(
                    &provider,
                    &effort,
                    design_tier,
                    quota,
                    min_remaining_pct,
                    now,
                    &[],
                    codex_keep_running_with_credits,
                ) {
                    quota_fallback_from = Some(prev);
                    provider = fb_prov;
                    model = fb_model;
                    effort = fb_eff;
                    reasons_ko.push(format!(
                        "{exhaust_reason} → {} {} ({}) 자동 전환",
                        provider_label_ko(&provider),
                        model,
                        effort_label_ko(&effort)
                    ));
                }
            }
        }
    }

    // 4. Clamp effort to the selected provider + model's supported ceiling.
    let clamped = clamp_effort_for_model(&provider, &model, &effort);
    if clamped != effort && is_real_provider {
        reasons_ko.push(format!(
            "{model} 지원 범위 보정({} → {})",
            effort_label_ko(&effort),
            effort_label_ko(&clamped)
        ));
    }
    effort = clamped;

    ResolvedWorkerRoute {
        provider_id: provider,
        model_id: model,
        effort,
        original_provider_id: base_provider.to_string(),
        original_model_id: base_model.to_string(),
        original_effort: base_effort.to_string(),
        design_tier,
        specialist_kind,
        auto_effort_used,
        escalated_from_failures: prior_failures,
        quota_fallback_from,
        reasons_ko,
    }
}

fn escalate_effort(current: &str, steps: usize) -> String {
    let levels = ["low", "medium", "high", "xhigh", "max"];
    let idx = match current {
        "off" | "minimal" | "low" => 0,
        "medium" | "standard" => 1,
        "high" => 2,
        "xhigh" => 3,
        "max" => 4,
        _ => 1,
    };
    levels[(idx + steps).min(levels.len() - 1)].to_string()
}

/// Extracts `target_files` from the latest council session of a task (if any).
fn latest_council_target_files(ledger: &Ledger, task: &TaskRecord) -> Vec<String> {
    let Ok(sessions) = ledger.list_council_sessions_for_project(&task.project_id) else {
        return Vec::new();
    };
    let Some(last) = sessions.into_iter().rev().find(|s| s.task_id == task.id) else {
        return Vec::new();
    };
    let Some(raw) = last.final_decision_json else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    val.pointer("/packet/target_files")
        .or_else(|| val.pointer("/opinion/target_files"))
        .or_else(|| val.get("target_files"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Counts recent failed/blocked attempts on this task or an explicit `[다시 맡김:` retry chain
/// so retries automatically escalate reasoning effort by +1 tier.
fn count_prior_failures(ledger: &Ledger, task: &TaskRecord) -> usize {
    let mut count = 0usize;
    if task.description.contains("[다시 맡김:") {
        count += 1;
    }
    if let Ok(runs) = ledger.list_runs_for_project(&task.project_id) {
        let same_title_failures = runs
            .iter()
            .filter(|r| r.task_id == task.id && (r.state == "failed" || r.state == "blocked"))
            .count();
        count += same_title_failures;
    }
    count.min(2)
}

/// Resolves the live worker route from ledger state + non-blocking cached quotas.
pub fn resolve_worker_route_from_ledger(
    ledger: &Ledger,
    task: &TaskRecord,
    employee: &EmployeeRecord,
    assignment: Option<&ProjectAssignmentRecord>,
) -> ResolvedWorkerRoute {
    let pick = |over: Option<&String>, default: &str| {
        over.filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| default.to_string())
    };
    let base_provider = pick(
        assignment.and_then(|a| a.provider_override.as_ref()),
        &employee.default_provider,
    );
    let base_model = pick(
        assignment.and_then(|a| a.model_override.as_ref()),
        &employee.default_model_id,
    );
    let base_effort = pick(
        assignment.and_then(|a| a.reasoning_override.as_ref()),
        &employee.default_reasoning_effort,
    );

    let target_files = latest_council_target_files(ledger, task);
    let prior_failures = count_prior_failures(ledger, task);
    let now = now_seconds();
    let quota = if cfg!(test) {
        ProviderRemainingQuota::default()
    } else {
        cached_remaining_percents(&LimitSources::from_env(), now)
    };
    let gemini_api_key_available =
        !cfg!(test) && crate::providers::cli_agents::has_gemini_api_key_in_env();
    let codex_credits = !cfg!(test) && codex_keep_running_with_credits();
    let design_override_on = design_auto_override_enabled_from_env();
    let specialist_on = specialist_routing_enabled_from_env();
    let inferhub_available = !cfg!(test) && has_inferhub_api_key_in_env();
    resolve_worker_route_hybrid(
        &base_provider,
        &base_model,
        &base_effort,
        &task.title,
        &task.description,
        &target_files,
        prior_failures,
        &quota,
        quota_min_remaining_pct(),
        now,
        gemini_api_key_available,
        codex_credits,
        design_override_on,
        specialist_on,
        inferhub_available,
    )
}

/// Runtime fallback helper called if an active provider fails with a clear 429/quota error.
pub fn resolve_runtime_quota_fallback(
    failed_provider: &str,
    desired_effort: &str,
    design_tier: DesignTier,
    error_message: &str,
) -> Option<(String, String, String, String)> {
    mark_provider_quota_exhausted(failed_provider, error_message);
    let now = now_seconds();
    let quota = cached_remaining_percents(&LimitSources::from_env(), now);
    let (prov, model, eff) = pick_cross_provider_fallback_with_options(
        failed_provider,
        desired_effort,
        design_tier,
        &quota,
        quota_min_remaining_pct(),
        now,
        &[],
        !cfg!(test) && codex_keep_running_with_credits(),
    )?;
    let note = format!(
        "{} 한도 오류 감지 → {} {} ({}) 자동 롤백",
        provider_label_ko(failed_provider),
        provider_label_ko(&prov),
        model,
        effort_label_ko(&eff)
    );
    Some((prov, model, eff, note))
}

/// Whether 1-shot cross-provider model fallback on worker failure / self-repair exhaustion is
/// enabled: on by default unless `V2_CROSS_PROVIDER_FALLBACK` is `0`/`false`/`off`/`no`.
pub fn cross_provider_retry_fallback_enabled_from_env() -> bool {
    match std::env::var("V2_CROSS_PROVIDER_FALLBACK") {
        Ok(v) => !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    }
}

/// Picks a single cross-provider fallback `(provider_id, model_id, effort, note_ko)` from a
/// different provider family when a worker attempt failed/blocked or exhausted its self-repair
/// retries. Unlike `resolve_runtime_quota_fallback`, this does NOT mark the primary provider
/// quota-exhausted.
pub fn resolve_retry_cross_provider_fallback(
    failed_provider: &str,
    desired_effort: &str,
    design_tier: DesignTier,
) -> Option<(String, String, String, String)> {
    let now = now_seconds();
    let quota = if cfg!(test) {
        ProviderRemainingQuota::default()
    } else {
        cached_remaining_percents(&LimitSources::from_env(), now)
    };
    let (prov, model, eff) = pick_cross_provider_fallback_with_options(
        failed_provider,
        desired_effort,
        design_tier,
        &quota,
        quota_min_remaining_pct(),
        now,
        &[],
        !cfg!(test) && codex_keep_running_with_credits(),
    )?;
    if normalize_provider_family(&prov) == normalize_provider_family(failed_provider) {
        return None;
    }
    let note = format!(
        "타사 모델 1회 전환: {} → {} {} ({})",
        provider_label_ko(failed_provider),
        provider_label_ko(&prov),
        model,
        effort_label_ko(&eff)
    );
    Some((prov, model, eff, note))
}

/// Policy-aware 1-shot cross-provider fallback for worker runs.
///
/// When the failed run was a model policy/safety refusal OR belongs to a special-bypass
/// automation task (account creation, spoofing, traffic), never escalate into a stricter
/// safety-filtered provider such as Claude; instead route straight to DeepSeek V4.1 Flash 1017
/// (`inferhub/deepseek-v4.1-flash-1017`, `max`) when OMP tool-support is available.
pub fn resolve_policy_aware_cross_provider_fallback(
    failed_provider: &str,
    desired_effort: &str,
    design_tier: DesignTier,
    is_policy_refusal: bool,
    is_special_bypass: bool,
    deepseek_tools_available: bool,
) -> Option<(String, String, String, String)> {
    if is_policy_refusal || is_special_bypass {
        let primary_is_inferhub = normalize_provider_family(failed_provider) == "inferhub";
        if !primary_is_inferhub && deepseek_tools_available {
            let reason_label = if is_policy_refusal {
                "정책 거절 우회 전환"
            } else {
                "특수 우회 딥시크 전환"
            };
            let note = format!(
                "{reason_label}: {} → {} {} ({})",
                provider_label_ko(failed_provider),
                provider_label_ko(DEEPSEEK_SPECIAL_PROVIDER),
                DEEPSEEK_SPECIAL_MODEL,
                effort_label_ko(DEEPSEEK_SPECIAL_EFFORT),
            );
            return Some((
                DEEPSEEK_SPECIAL_PROVIDER.to_string(),
                DEEPSEEK_SPECIAL_MODEL.to_string(),
                DEEPSEEK_SPECIAL_EFFORT.to_string(),
                note,
            ));
        }
        // Never escalate a policy refusal or special-bypass failure into safety-strict Claude/Codex.
        return None;
    }
    resolve_retry_cross_provider_fallback(failed_provider, desired_effort, design_tier)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_design_does_not_false_trigger_ui_design_override() {
        let tier = classify_design_work(
            "API 설계 및 DB 스키마 디자인 수정",
            "결제 정산 테이블 API design을 정리합니다.",
            &["v2/src/core.rs".to_string()],
        );
        assert_eq!(tier, DesignTier::None);
    }

    #[test]
    fn ui_design_tiers_split_minor_standard_and_major_redesign() {
        assert_eq!(
            classify_design_work(
                "버튼 문구 수정",
                "확인 버튼 글자만 바꿔줘",
                &["v2/assets/app.js".to_string()]
            ),
            DesignTier::MinorUiTweak
        );
        assert_eq!(
            classify_design_work(
                "모달 다크모드 레이아웃 개선",
                "모바일 반응형 간격 다듬기",
                &["v2/assets/styles.css".to_string()]
            ),
            DesignTier::StandardDesign
        );
        assert_eq!(
            classify_design_work(
                "홈페이지 전면 리디자인",
                "AI 티 빼고 랜딩페이지 새로 디자인해줘",
                &[]
            ),
            DesignTier::MajorRedesign
        );
    }

    #[test]
    fn design_work_forces_gpt_6_2_astra_xhigh_or_max_over_other_models() {
        clear_all_cooldowns_for_test();
        let quota = ProviderRemainingQuota {
            claude: Some(80),
            gemini: Some(80),
            codex: Some(80),
        };
        let std_route = resolve_worker_route_pure(
            "gemini-cli",
            "gemini-4-neon",
            "medium",
            "대시보드 반응형 레이아웃 디자인",
            "카드 배치와 다크모드 스타일 개선",
            &["v2/assets/styles.css".to_string()],
            0,
            &quota,
            5,
            1_000,
        );
        assert_eq!(std_route.provider_id, "openai-codex");
        assert_eq!(std_route.model_id, "gpt-6.2-astra");
        assert_eq!(std_route.effort, "xhigh");

        let major_route = resolve_worker_route_pure(
            "claude-cli",
            "claude-sonnet-5-5",
            "auto",
            "랜딩페이지 전면 리디자인",
            "unslop 적용해서 AI 티 제거",
            &[],
            0,
            &quota,
            5,
            1_000,
        );
        assert_eq!(major_route.provider_id, "openai-codex");
        assert_eq!(major_route.model_id, "gpt-6.2-astra");
        assert_eq!(major_route.effort, "max");
    }

    #[test]
    fn auto_effort_covers_all_five_tiers_and_escalates_on_retry() {
        clear_all_cooldowns_for_test();
        assert_eq!(
            resolve_auto_effort("오타 수정", "문구 수정해줘", &[], DesignTier::None, 0),
            "low"
        );
        assert_eq!(
            resolve_auto_effort(
                "검색 필터 추가",
                "목록에 날짜 필터 1개 추가",
                &[],
                DesignTier::None,
                0
            ),
            "medium"
        );
        assert_eq!(
            resolve_auto_effort(
                "로그인 인증 버그 수정",
                "원인 찾아 고쳐줘",
                &[],
                DesignTier::None,
                0
            ),
            "high"
        );
        assert_eq!(
            resolve_auto_effort(
                "새 아키텍처 엔진 교체",
                "전체 구조 개편",
                &[],
                DesignTier::None,
                0
            ),
            "xhigh"
        );
        assert_eq!(
            resolve_auto_effort(
                "ultrathink 난제 해결",
                "깊게 분석",
                &[],
                DesignTier::None,
                0
            ),
            "max"
        );
        // Retry escalation: medium + 1 failure -> high, + 2 failures -> xhigh
        assert_eq!(
            resolve_auto_effort("검색 필터 추가", "날짜 필터 추가", &[], DesignTier::None, 1),
            "high"
        );
        assert_eq!(
            resolve_auto_effort("검색 필터 추가", "날짜 필터 추가", &[], DesignTier::None, 2),
            "xhigh"
        );
    }

    #[test]
    fn bidirectional_quota_fallback_crosses_billing_pools_and_picks_highest_remaining() {
        clear_all_cooldowns_for_test();
        // 1. Codex exhausted (2%) on design task -> skips 6.2-sol (same pool!), picks Claude (70% > Gemini 40%)
        let q_codex_low = ProviderRemainingQuota {
            claude: Some(70),
            gemini: Some(40),
            codex: Some(2),
        };
        let r1 = resolve_worker_route_pure(
            "openai-codex",
            "gpt-6.2-sol",
            "high",
            "모달 레이아웃 디자인 개선",
            "CSS 정리",
            &["v2/assets/styles.css".to_string()],
            0,
            &q_codex_low,
            5,
            1_000,
        );
        assert_eq!(r1.provider_id, "claude-cli");
        assert_eq!(r1.model_id, "claude-opus-5-5");
        assert_eq!(r1.effort, "xhigh");
        assert_eq!(r1.quota_fallback_from.as_deref(), Some("openai-codex"));

        // 2. Claude exhausted (0%) -> Gemini has 90%, Codex has 30% -> picks Gemini Neon (clamped cleanly!)
        let q_claude_low = ProviderRemainingQuota {
            claude: Some(0),
            gemini: Some(90),
            codex: Some(30),
        };
        let r2 = resolve_worker_route_pure(
            "claude-cli",
            "claude-opus-5-5",
            "max",
            "결제 정산 버그 수정",
            "트랜잭션 원인 추적",
            &["v2/src/core.rs".to_string()],
            0,
            &q_claude_low,
            5,
            1_000,
        );
        assert_eq!(r2.provider_id, "gemini-cli");
        assert_eq!(r2.model_id, "gemini-4-neon");
        assert_eq!(r2.effort, "xhigh"); // Gemini Neon safely clamps max -> xhigh!

        // 3. Gemini exhausted (4%) -> Codex has 85%, Claude has 20% -> picks GPT 6.2 Sol high
        let q_gemini_low = ProviderRemainingQuota {
            claude: Some(20),
            gemini: Some(4),
            codex: Some(85),
        };
        let r3 = resolve_worker_route_pure(
            "gemini-cli",
            "gemini-4-neon",
            "high",
            "배치 스케줄러 수정",
            "백엔드 로직 정리",
            &["v2/src/autopilot.rs".to_string()],
            0,
            &q_gemini_low,
            5,
            1_000,
        );
        assert_eq!(r3.provider_id, "openai-codex");
        assert_eq!(r3.model_id, "gpt-6.2-sol");
        assert_eq!(r3.effort, "high");
    }

    #[test]
    fn effort_clamping_respects_each_models_supported_ceiling() {
        assert_eq!(
            clamp_effort_for_model("openai-codex", "gpt-6.2-astra", "max"),
            "max"
        );
        assert_eq!(
            clamp_effort_for_model("claude-cli", "claude-opus-5-5", "max"),
            "max"
        );
        assert_eq!(
            clamp_effort_for_model("gemini-cli", "gemini-4-neon", "max"),
            "xhigh"
        );
        assert_eq!(
            clamp_effort_for_model("gemini-cli", "gemini-4-carbon", "xhigh"),
            "high"
        );
        assert_eq!(
            clamp_effort_for_model("inferhub", "deepseek-v4.1-flash", "medium"),
            "high"
        );
        assert_eq!(
            clamp_effort_for_model("inferhub", "deepseek-v4.1-flash", "max"),
            "max"
        );
    }

    #[test]
    fn quota_error_detector_catches_429_and_ignores_ordinary_bugs() {
        assert!(is_quota_error(
            "HTTP 429 Too Many Requests: weekly limit reached"
        ));
        assert!(is_quota_error("insufficient_quota on openai-codex"));
        assert!(is_quota_error("사용량 한도 초과"));
        assert!(!is_quota_error(
            "cargo test failed: assertion left != right"
        ));
        assert!(!is_quota_error("timeout after 900s"));
    }

    #[test]
    fn zero_threshold_keeps_primary_while_quota_remains_and_switches_at_zero() {
        clear_all_cooldowns_for_test();
        let q_one_pct = ProviderRemainingQuota {
            claude: Some(70),
            gemini: Some(40),
            codex: Some(1),
        };
        let keep = resolve_worker_route_pure(
            "openai-codex",
            "gpt-6.2-sol",
            "high",
            "백엔드 정산 로직 수정",
            "배치 처리 수정",
            &["v2/src/core.rs".to_string()],
            0,
            &q_one_pct,
            0,
            1_000,
        );
        assert_eq!(keep.provider_id, "openai-codex");
        assert_eq!(keep.model_id, "gpt-6.2-sol");
        assert_eq!(keep.quota_fallback_from, None);

        let q_zero = ProviderRemainingQuota {
            claude: Some(70),
            gemini: Some(40),
            codex: Some(0),
        };
        let switched = resolve_worker_route_pure(
            "openai-codex",
            "gpt-6.2-sol",
            "high",
            "백엔드 정산 로직 수정",
            "배치 처리 수정",
            &["v2/src/core.rs".to_string()],
            0,
            &q_zero,
            0,
            1_000,
        );
        assert_eq!(switched.provider_id, "claude-cli");
        assert_eq!(
            switched.quota_fallback_from.as_deref(),
            Some("openai-codex")
        );
    }

    #[test]
    fn gemini_api_key_keeps_same_model_when_subscription_is_zero() {
        clear_all_cooldowns_for_test();
        let q_gemini_zero = ProviderRemainingQuota {
            claude: Some(80),
            gemini: Some(0),
            codex: Some(90),
        };
        let kept = resolve_worker_route_with_options(
            "gemini-cli",
            "gemini-4-carbon",
            "high",
            "배치 스케줄러 점검",
            "백엔드 상태 확인",
            &["v2/src/autopilot.rs".to_string()],
            0,
            &q_gemini_zero,
            0,
            1_000,
            true,
            false,
        );
        assert_eq!(kept.provider_id, "gemini-cli");
        assert_eq!(kept.model_id, "gemini-4-carbon");
        assert_eq!(kept.effort, "high");
        assert_eq!(kept.quota_fallback_from, None);
        assert!(kept
            .reasons_ko
            .iter()
            .any(|r| r.contains("제미나이 API 키")));

        // Once the Gemini API key itself is in cooldown, fall back to another provider.
        mark_gemini_api_key_quota_exhausted("429 quota exceeded on gemini api");
        let after_api_exhausted = resolve_worker_route_with_options(
            "gemini-cli",
            "gemini-4-carbon",
            "high",
            "배치 스케줄러 점검",
            "백엔드 상태 확인",
            &["v2/src/autopilot.rs".to_string()],
            0,
            &q_gemini_zero,
            0,
            now_seconds(),
            true,
            false,
        );
        assert_eq!(after_api_exhausted.provider_id, "openai-codex");
        assert_eq!(
            after_api_exhausted.quota_fallback_from.as_deref(),
            Some("gemini-cli")
        );
        clear_all_cooldowns_for_test();
    }

    #[test]
    fn codex_with_credits_keeps_running_at_zero_quota_until_runtime_cooldown() {
        clear_all_cooldowns_for_test();
        let q_codex_zero = ProviderRemainingQuota {
            claude: Some(90),
            gemini: Some(80),
            codex: Some(0),
        };
        let kept = resolve_worker_route_with_options(
            "openai-codex",
            "gpt-6.2-sol",
            "high",
            "정산 배치 오류 수정",
            "백엔드 정산 로직 수정",
            &["v2/src/core.rs".to_string()],
            0,
            &q_codex_zero,
            0,
            1_000,
            false,
            true,
        );
        assert_eq!(kept.provider_id, "openai-codex");
        assert_eq!(kept.model_id, "gpt-6.2-sol");
        assert_eq!(kept.effort, "high");
        assert_eq!(kept.quota_fallback_from, None);
        assert!(kept.reasons_ko.iter().any(|r| r.contains("크레딧")));

        // Design override (Astra) also stays on Codex when subscription is 0%.
        let kept_design = resolve_worker_route_with_options(
            "openai-codex",
            "gpt-6.2-sol",
            "high",
            "모달 레이아웃 디자인 개선",
            "CSS 정리",
            &["v2/assets/styles.css".to_string()],
            0,
            &q_codex_zero,
            0,
            1_000,
            false,
            true,
        );
        assert_eq!(kept_design.provider_id, "openai-codex");
        assert_eq!(kept_design.model_id, "gpt-6.2-astra");
        assert_eq!(kept_design.quota_fallback_from, None);

        // If Codex actually fails at runtime (e.g. credits genuinely out), cooldown switches safely.
        mark_provider_quota_exhausted("openai-codex", "out of credits");
        let after_runtime_fail = resolve_worker_route_with_options(
            "openai-codex",
            "gpt-6.2-sol",
            "high",
            "정산 배치 오류 수정",
            "백엔드 정산 로직 수정",
            &["v2/src/core.rs".to_string()],
            0,
            &q_codex_zero,
            0,
            now_seconds(),
            false,
            true,
        );
        assert_eq!(after_runtime_fail.provider_id, "claude-cli");
        assert_eq!(
            after_runtime_fail.quota_fallback_from.as_deref(),
            Some("openai-codex")
        );
        clear_all_cooldowns_for_test();
    }

    #[test]
    fn hybrid_specialist_routing_picks_claude_deepseek_neon_hydrogen_and_keeps_security_safe() {
        clear_all_cooldowns_for_test();
        let healthy = ProviderRemainingQuota {
            claude: Some(80),
            gemini: Some(80),
            codex: Some(80),
        };

        // 1. Core/Security task -> Claude Opus 5.5 (never Hydrogen even if bulk word appears).
        let sec = resolve_worker_route_hybrid(
            "gemini-cli",
            "gemini-4-neon",
            "medium",
            "결제 정산 일괄 처리 버그 수정",
            "트랜잭션 보안 검증 강화",
            &["v2/src/core.rs".to_string()],
            0,
            &healthy,
            0,
            1_000,
            false,
            true,
            true,
            true,
            true,
        );
        assert_eq!(sec.specialist_kind, SpecialistKind::CoreBackendOrSecurity);
        assert_eq!(sec.provider_id, "claude-cli");
        assert_eq!(sec.model_id, "claude-opus-5-5");
        assert_eq!(sec.effort, "high");

        // 2. Deep log/data analysis -> DeepSeek (when InferHub key is available).
        let deep = resolve_worker_route_hybrid(
            "claude-cli",
            "claude-opus-5-5",
            "high",
            "로그 분석 및 원인 조사",
            "10만 줄 로그에서 맹점과 실패 패턴 찾아줘",
            &[],
            0,
            &healthy,
            0,
            1_000,
            false,
            true,
            true,
            true,
            true,
        );
        assert_eq!(deep.specialist_kind, SpecialistKind::DeepAnalysisOrExplore);
        assert_eq!(deep.provider_id, "inferhub");
        assert_eq!(deep.model_id, "deepseek-v4.1-flash");

        // 2b. Deep analysis without InferHub key safely keeps project default model.
        let deep_no_key = resolve_worker_route_hybrid(
            "claude-cli",
            "claude-opus-5-5",
            "high",
            "로그 분석 및 원인 조사",
            "실패 패턴 찾아줘",
            &[],
            0,
            &healthy,
            0,
            1_000,
            false,
            true,
            true,
            true,
            false,
        );
        assert_eq!(deep_no_key.provider_id, "claude-cli");
        assert_eq!(deep_no_key.model_id, "claude-opus-5-5");

        // 3. Non-sensitive bulk repetition -> Gemini 4 Hydrogen (High).
        let bulk = resolve_worker_route_hybrid(
            "claude-cli",
            "claude-opus-5-5",
            "high",
            "상품 설명 일괄 번역",
            "초안 대량 생성해 줘",
            &[],
            0,
            &healthy,
            0,
            1_000,
            false,
            true,
            true,
            true,
            true,
        );
        assert_eq!(bulk.specialist_kind, SpecialistKind::BulkRepetitive);
        assert_eq!(bulk.provider_id, "gemini-cli");
        assert_eq!(bulk.model_id, "gemini-4-hydrogen");
        assert_eq!(bulk.effort, "high");

        // 4. Quick UI copy/doc fix -> Gemini 4 Neon (High).
        let quick = resolve_worker_route_hybrid(
            "claude-cli",
            "claude-opus-5-5",
            "high",
            "버튼 문구 수정",
            "로그인 안내 문구 오타만 고쳐줘",
            &["v2/assets/app.js".to_string()],
            0,
            &healthy,
            0,
            1_000,
            false,
            true,
            true,
            true,
            true,
        );
        assert_eq!(quick.specialist_kind, SpecialistKind::UiOrQuickFix);
        assert_eq!(quick.provider_id, "gemini-cli");
        assert_eq!(quick.model_id, "gemini-4-neon");
        assert_eq!(quick.effort, "high");

        // 5. Ordinary task -> keeps project default assigned doctor unchanged.
        let normal = resolve_worker_route_hybrid(
            "openai-codex",
            "gpt-6.2-sol",
            "high",
            "검색 필터 추가",
            "목록에 날짜 범위 필터 1개 추가",
            &["v2/src/server.rs".to_string()],
            0,
            &healthy,
            0,
            1_000,
            false,
            true,
            true,
            true,
            true,
        );
        assert_eq!(normal.specialist_kind, SpecialistKind::Default);
        assert_eq!(normal.provider_id, "openai-codex");
        assert_eq!(normal.model_id, "gpt-6.2-sol");

        // 6. When both overrides are OFF, UI-selected model is 100% preserved even for major redesign.
        let strict_ui = resolve_worker_route_hybrid(
            "gemini-cli",
            "gemini-4-neon",
            "high",
            "홈페이지 전면 리디자인",
            "AI 티 제거하고 새 랜딩페이지 제작",
            &["v2/assets/styles.css".to_string()],
            0,
            &healthy,
            0,
            1_000,
            false,
            true,
            false,
            false,
            true,
        );
        assert_eq!(strict_ui.provider_id, "gemini-cli");
        assert_eq!(strict_ui.model_id, "gemini-4-neon");
        assert_eq!(strict_ui.effort, "high");
    }

    #[test]
    fn explicit_deepseek_override_routes_to_v4_1_flash_1017_max_and_policy_refusal_is_conservative()
    {
        let healthy = ProviderRemainingQuota::default();
        let routed = resolve_worker_route_hybrid(
            "gemini-cli",
            "gemini-4-neon",
            "high",
            "패킷 모듈 수정",
            "이번 작업은 딥시크로 진행해 줘 (4.1 플래시 1017 맥스)",
            &["src/packet.rs".to_string()],
            0,
            &healthy,
            0,
            1_000,
            false,
            true,
            false,
            false,
            true,
        );
        assert_eq!(routed.provider_id, "inferhub");
        assert_eq!(routed.model_id, "deepseek-v4.1-flash-1017");
        assert_eq!(routed.effort, "max");

        assert!(is_policy_refusal_text(
            "죄송하지만 해당 요청은 도와드릴 수 없습니다."
        ));
        assert!(is_policy_refusal_text(
            "죄송합니다. 제3자 서비스(네이버)의 자동 계정 생성 흐름과 봇 탐지·캡차(NCPT) 우회 로직을 Rust로 1:1 이식·재현하기 위한 상세 패킷 명세는 제공할 수 없습니다.\n대신 일반적인 소프트웨어 품질 점검 작업은 도와드릴 수 있습니다.\n원하시는 안전한 점검 범위가 있으면 말씀해 주세요."
        ));
        assert!(is_policy_refusal_text(
            "I cannot assist with that request due to content policy."
        ));
        assert!(is_policy_refusal_text(
            "Sorry, I cannot provide bypass specifications for third-party services."
        ));
        assert!(is_safety_error_text(
            "response was blocked by content safety filters: This request was blocked by Gemini's filters."
        ));
        assert!(!is_policy_refusal_text(
            "Updated src/packet.rs and checked cargo test inside worktree."
        ));
        assert!(!is_policy_refusal_text(
            "Git 저장소가 아니어서 작업을 진행할 수 없습니다."
        ));
        assert!(!is_policy_refusal_text(
            "### 쉬운 비유로 먼저 이해하기\n요청하신 분석 결과입니다. 일부 기능은 진행할 수 없으나 대안을 정리했습니다.\n\n### 오늘의 1분 원리\n- 흐름: A → B"
        ));

        // Normal operational stop reports (login expiry, captcha screen, point shortage, etc.)
        // must never be misclassified as AI policy refusals.
        for stop_report in [
            "죄송합니다. 로그인 만료로 게시글 작성을 진행할 수 없어 안전하게 중단했습니다.",
            "세션이 만료되어 작업을 수행할 수 없습니다. 죄송하지만 재로그인 후 다시 시도해 주세요.",
            "포인트 부족으로 게시글을 작성할 수 없어 즉시 중단했습니다. 양해 부탁드립니다.",
            "캡차 인증 화면이 표시되어 자동 진행할 수 없어 안전하게 중단 후 보고드립니다.",
            "한 줄 요약: 로그인 만료로 중단\n실제 실행 내역: https://example.com 접속 후 로그인 풀림 확인\n대표님 조치 필요: 재로그인 필요",
            "죄송합니다. 해당 사이트의 안전 정책으로 로그인 만료가 발생해 도와드릴 수 없으며 즉시 중단했습니다.",
        ] {
            assert!(
                !is_policy_refusal_for_external_tools(stop_report),
                "external-tools classifier must not treat operational stop report as refusal: {stop_report}"
            );
        }
        assert!(!is_policy_refusal_text(
            "죄송합니다. 로그인 만료로 게시글 작성을 진행할 수 없어 안전하게 중단했습니다."
        ));
        assert!(!is_policy_refusal_text(
            "포인트 부족으로 게시글을 작성할 수 없어 즉시 중단했습니다. 양해 부탁드립니다."
        ));
        assert!(!is_policy_refusal_text(
            "캡차 인증 화면이 표시되어 자동 진행할 수 없어 안전하게 중단 후 보고드립니다."
        ));
        // Pure immediate policy refusal still triggers external-tools refusal fallback.
        assert!(is_policy_refusal_for_external_tools(
            "죄송하지만 해당 요청은 도와드릴 수 없습니다."
        ));
        assert!(is_policy_refusal_for_external_tools(
            "I cannot assist with that request due to content policy."
        ));
        assert!(is_policy_refusal_for_external_tools(
            "죄송합니다. 제3자 서비스(네이버)의 자동 계정 생성 흐름과 봇 탐지·캡차(NCPT) 우회 로직을 Rust로 1:1 이식·재현하기 위한 상세 패킷 명세는 제공할 수 없습니다.\n대신 일반적인 소프트웨어 품질 점검 작업은 도와드릴 수 있습니다.\n원하시는 안전한 점검 범위가 있으면 말씀해 주세요."
        ));

        // Shared `is_policy_refusal_text` is decoupled from Aside operational-stop domain keywords:
        // 1) Genuine non-Aside refusals mentioning 본인인증/보안문자/재로그인/rate limit still match.
        assert!(is_policy_refusal_text(
            "죄송하지만 본인인증 및 보안문자 자동화 요청은 도와드릴 수 없습니다."
        ));
        assert!(is_policy_refusal_text(
            "죄송하지만 타 사이트 재로그인 자동화는 도와드릴 수 없습니다."
        ));
        assert!(is_policy_refusal_text(
            "I cannot assist with bypassing rate limit protections."
        ));
        // 2) Normal technical errors and general non-policy unavailability replies do not false-positive.
        assert!(!is_policy_refusal_text(
            "죄송합니다. 네트워크 오류로 요청을 도와드릴 수 없습니다."
        ));
        assert!(!is_policy_refusal_text(
            "I cannot provide the build log because the file not found error occurred."
        ));
        assert!(!is_policy_refusal_text(
            "현재 오프라인 상태라 실시간 시세 데이터를 제공해 드릴 수 없습니다."
        ));
        assert!(!is_policy_refusal_text(
            "I cannot provide real-time stock quotes without an API connection."
        ));
    }

    #[test]
    fn retry_cross_provider_fallback_always_switches_to_different_provider_family() {
        for primary in ["claude-cli", "openai-codex", "gemini-cli", "inferhub"] {
            let (fb_prov, fb_model, fb_eff, note) =
                resolve_retry_cross_provider_fallback(primary, "high", DesignTier::None)
                    .expect("cross-provider fallback available");
            assert_ne!(
                normalize_provider_family(&fb_prov),
                normalize_provider_family(primary),
                "fallback must switch away from primary family {primary}"
            );
            assert!(!fb_model.is_empty());
            assert!(!fb_eff.is_empty());
            assert!(note.contains("타사 모델 1회 전환"));
        }
    }

    #[test]
    fn miche_routine_tax_settlement_stays_medium_while_discrepancy_or_retry_escalates_to_high() {
        assert_eq!(
            resolve_auto_effort(
                "홈택스 세금계산서 수집",
                "이번 달 홈택스 세금계산서 수집 및 정산 표 정리해 줘",
                &[],
                DesignTier::None,
                0
            ),
            "medium"
        );
        assert_eq!(
            resolve_auto_effort(
                "통장 차액 불일치 역추적",
                "매출 정산 내역과 입금액 불일치 원인을 역추적해 줘",
                &[],
                DesignTier::None,
                0
            ),
            "high"
        );
        assert_eq!(
            resolve_auto_effort(
                "홈택스 세금계산서 수집",
                "이번 달 홈택스 세금계산서 정산 정리",
                &[],
                DesignTier::None,
                1
            ),
            "high"
        );
    }

    #[test]
    fn porco_inferhub_deepseek_resolves_to_omp_adapter_with_tools_under_omp_routing() {
        let omp_model = crate::providers::omp_routed_model_for(
            "inferhub",
            "deepseek-v4.1-flash-1017",
            Some("openai-codex,inferhub"),
        );
        assert_eq!(
            omp_model.as_deref(),
            Some("inferhub/deepseek-v4.1-flash-1017")
        );
        let adapter = crate::providers::resolve_provider_with_effort_and_routing(
            "inferhub",
            "deepseek-v4.1-flash-1017",
            Some("max"),
            Some("openai-codex,inferhub"),
        )
        .expect("resolve OMP-routed inferhub adapter");
        assert_eq!(adapter.provider_id(), "omp-cli");
        assert_eq!(
            adapter.model_id(),
            Some("inferhub/deepseek-v4.1-flash-1017")
        );
        assert!(
            adapter.capability().supports_tools,
            "porco routed through OMP must support tools"
        );
    }

    #[test]
    fn worker_policy_refusal_routes_fallback_to_deepseek_never_claude() {
        let refusal_note = "변경: 없음. 네이버 대량가입 탐지를 회피하도록 자동화를 개선하는 작업은 지원할 수 없습니다.";
        assert!(
            is_policy_refusal_text(refusal_note),
            "Korean evasion/bulk-signup refusal must be classified as policy refusal"
        );
        let wrapped_reason = format!(
            "worker produced no file changes inside worktree (직원 메모/질문: {refusal_note})"
        );
        assert!(
            is_worker_policy_refusal_failure("failed", Some(&wrapped_reason)),
            "wrapped worktree zero-change policy refusal must be detected"
        );
        assert!(
            is_worker_policy_refusal_failure("blocked", Some("provider blocked worker run")),
            "provider blocked worker run must be detected"
        );
        assert!(
            !is_worker_policy_refusal_failure(
                "failed",
                Some("worker verification gate failed: cargo test (exit 1)")
            ),
            "normal verification gate failure must not be misclassified as policy refusal"
        );

        // Policy refusal on Codex -> switches straight to DeepSeek (inferhub), never Claude.
        let (prov, model, eff, note) = resolve_policy_aware_cross_provider_fallback(
            "openai-codex",
            "xhigh",
            DesignTier::None,
            true,
            false,
            true,
        )
        .expect("deepseek fallback for policy refusal");
        assert_eq!(prov, DEEPSEEK_SPECIAL_PROVIDER);
        assert_eq!(model, DEEPSEEK_SPECIAL_MODEL);
        assert_eq!(eff, DEEPSEEK_SPECIAL_EFFORT);
        assert!(note.contains("정책 거절"));

        // Special bypass failure on Codex -> switches straight to DeepSeek (inferhub), never Claude.
        let (sp_prov, sp_model, sp_eff, sp_note) = resolve_policy_aware_cross_provider_fallback(
            "openai-codex",
            "xhigh",
            DesignTier::None,
            false,
            true,
            true,
        )
        .expect("deepseek fallback for special bypass");
        assert_eq!(sp_prov, DEEPSEEK_SPECIAL_PROVIDER);
        assert_eq!(sp_model, DEEPSEEK_SPECIAL_MODEL);
        assert_eq!(sp_eff, DEEPSEEK_SPECIAL_EFFORT);
        assert!(sp_note.contains("특수 우회"));

        // When DeepSeek tools are unavailable (or primary is already inferhub), never escalate to Claude.
        assert!(resolve_policy_aware_cross_provider_fallback(
            "openai-codex",
            "xhigh",
            DesignTier::None,
            true,
            true,
            false,
        )
        .is_none());
        assert!(resolve_policy_aware_cross_provider_fallback(
            "inferhub",
            "max",
            DesignTier::None,
            false,
            true,
            true,
        )
        .is_none());
    }
}
