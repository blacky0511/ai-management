//! Stage 4 (`D-046`) Single-Orchestrator Blueprint System & Parallel Shared-File Ownership.
//!
//! Covers:
//! 1. **Binding vs Advisory Blueprint Schema (`TaskBlueprintRecord`)**:
//!    - **구속 (Binding)**:
//!      - `대표 원문`: Exact verbatim CEO text pinned by Core (`extract_ceo_raw_text`), highest authority.
//!      - `목표와 합격 기준`: Observable before/after behavior criteria (no code-edit recipes).
//!      - `금지 범위`: Out-of-scope files/modules/actions.
//!    - **참고 (Advisory)**:
//!      - `위치 힌트`: File / symbol hints, every single line tagged `읽음(<커밋 해시>)` or `추정`.
//! 2. **Path A (`path_a_chat`) & Path B (`path_b_readonly`, 30-45s cap)**:
//!    - Path A writes the blueprint during chat intake with zero extra LLM wait.
//!    - Path B runs read-only with a 30-45s upper bound (`V2_BLUEPRINT_TIMEOUT_SECONDS`, default 40s);
//!      if it fails or times out, records `"도면 없음"` (`no_blueprint`), forces cross-family
//!      independent review (`require_cross_family_review = true`), and proceeds immediately with
//!      the CEO's raw text.
//! 3. **Core Mechanical File & Symbol Verification (`"미확인 도면"`, Zero Model Calls)**:
//!    - Checks every `위치 힌트` file and symbol against `base_commit` via `git cat-file` / `git show`.
//!    - Missing file or symbol marks `verification_status = "unverified_blueprint"` (`"미확인 도면"`).
//! 4. **Worker Mismatch Return (`[[V2_BLUEPRINT_MISMATCH]]`, Zero Failure Penalty)**:
//!    - Worker follows real code over advisory hints and reports `도면과 다른 점`.
//!    - When a blueprint is fundamentally wrong, Worker makes 0 edits and returns
//!      `[[V2_BLUEPRINT_MISMATCH]]`; Core does not count this against repair/failure budgets and
//!      returns to Elvin to revise the blueprint.
//! 5. **Same-Repository Shared Coordination File Ownership (`SharedFileOwnershipLease`)**:
//!    - Grants exclusive write ownership of shared files (`Cargo.toml`, `mod.rs`, route registration
//!      files, lockfiles/manifests) to at most one active parallel Worker per repository.

use crate::core::{append_event, new_id, now, Ledger};
use crate::errors::{CoreError, CoreResult};
use crate::providers::redact_secrets_in_text;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

pub const SOURCE_PATH_A_CHAT: &str = "path_a_chat";
pub const SOURCE_PATH_B_READONLY: &str = "path_b_readonly";
pub const SOURCE_MISMATCH_REVISION: &str = "mismatch_revision";
pub const SOURCE_NO_BLUEPRINT: &str = "no_blueprint";

pub const STATUS_VERIFIED: &str = "verified";
pub const STATUS_UNVERIFIED_BLUEPRINT: &str = "unverified_blueprint";
pub const STATUS_NO_BLUEPRINT: &str = "no_blueprint";

pub const BLUEPRINT_MISMATCH_MARKER: &str = "[[V2_BLUEPRINT_MISMATCH]]";
pub const BLUEPRINT_MISMATCH_FAILURE_PREFIX: &str = "blueprint_mismatch:";
pub const SHARED_FILE_VIOLATION_PREFIX: &str = "shared_file_ownership_violation:";

pub const DEFAULT_BLUEPRINT_TIMEOUT_SECONDS: u64 = 40;
pub const MIN_BLUEPRINT_TIMEOUT_SECONDS: u64 = 30;
pub const MAX_BLUEPRINT_TIMEOUT_SECONDS: u64 = 45;

pub const WORKER_BLUEPRINT_CONTRACT_RULE: &str = "\
Blueprint contract (D-046): Your task instructions separate [구속 (Binding)] from [참고 (Advisory 위치 힌트)]. \
Always obey [구속] (대표 원문 verbatim is highest authority, before/after acceptance behavior, prohibited scope). \
If actual repository code differs from [참고] location hints or notes, ACTUAL CODE IS RIGHT: follow the binding goal \
and include a `도면과 다른 점:` line in your completion summary explaining what differed in real code. \
ONLY if the blueprint's premise itself is fundamentally wrong for the real codebase (so implementing it would edit \
the wrong architecture or break behavior), leave ZERO file changes in the worktree and start the very first line \
of your response with `[[V2_BLUEPRINT_MISMATCH]]` followed by the exact files/symbols you verified in the code; \
this does NOT count as a worker failure and returns the blueprint to Elvin for revision.";

fn parse_switch_default_true(raw: &str) -> bool {
    !matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

/// Master switch for Stage 4 blueprints (`V2_STAGE4_BLUEPRINT`, default `true` / `on`).
pub fn stage4_blueprint_enabled_from_env() -> bool {
    std::env::var("V2_STAGE4_BLUEPRINT")
        .ok()
        .map(|v| parse_switch_default_true(&v))
        .unwrap_or(true)
}

/// Mechanical file & symbol verification switch (`V2_BLUEPRINT_VERIFY_SYMBOLS`, default `true` / `on`).
pub fn blueprint_verify_symbols_enabled_from_env() -> bool {
    std::env::var("V2_BLUEPRINT_VERIFY_SYMBOLS")
        .ok()
        .map(|v| parse_switch_default_true(&v))
        .unwrap_or(true)
}

/// Path B read-only blueprint timeout (`V2_BLUEPRINT_TIMEOUT_SECONDS`, default `40`, clamped `30..=45`).
pub fn blueprint_timeout_seconds_from_env() -> u64 {
    std::env::var("V2_BLUEPRINT_TIMEOUT_SECONDS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(|secs| secs.clamp(MIN_BLUEPRINT_TIMEOUT_SECONDS, MAX_BLUEPRINT_TIMEOUT_SECONDS))
        .unwrap_or(DEFAULT_BLUEPRINT_TIMEOUT_SECONDS)
}

/// Zero-penalty Worker `[[V2_BLUEPRINT_MISMATCH]]` return switch (`V2_BLUEPRINT_MISMATCH_RETURN`, default `true` / `on`).
pub fn blueprint_mismatch_return_enabled_from_env() -> bool {
    std::env::var("V2_BLUEPRINT_MISMATCH_RETURN")
        .ok()
        .map(|v| parse_switch_default_true(&v))
        .unwrap_or(true)
}

/// Maximum Elvin blueprint-revision rounds on `[[V2_BLUEPRINT_MISMATCH]]` (`V2_BLUEPRINT_MISMATCH_MAX_ROUNDS`, default `1`).
pub fn blueprint_mismatch_max_rounds_from_env() -> usize {
    std::env::var("V2_BLUEPRINT_MISMATCH_MAX_ROUNDS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map(|n| n.min(3))
        .unwrap_or(1)
}

/// Exclusive ownership of shared coordination files across concurrent same-repo Runs (`V2_SHARED_FILE_OWNERSHIP`, default `true` / `on`).
pub fn shared_file_ownership_enabled_from_env() -> bool {
    std::env::var("V2_SHARED_FILE_OWNERSHIP")
        .ok()
        .map(|v| parse_switch_default_true(&v))
        .unwrap_or(true)
}

/// Re-run verification gate on merged/rebased result when base branch advanced (`V2_POST_MERGE_GATE_REVERIFY`, default `true` / `on`).
pub fn post_merge_gate_reverify_enabled_from_env() -> bool {
    std::env::var("V2_POST_MERGE_GATE_REVERIFY")
        .ok()
        .map(|v| parse_switch_default_true(&v))
        .unwrap_or(true)
}

/// Provenance tag required on every single advisory location hint line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "commit", rename_all = "snake_case")]
pub enum BlueprintHintBasis {
    ReadAtCommit(String),
    Estimated,
}

impl BlueprintHintBasis {
    pub fn parse_tag(raw: &str, fallback_read_commit: Option<&str>) -> Self {
        let trimmed = raw.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(start) = trimmed.find('(') {
            if let Some(end) = trimmed[start + 1..].find(')') {
                let inner = trimmed[start + 1..start + 1 + end].trim();
                let prefix = trimmed[..start].trim();
                if (prefix.contains("읽음") || lower.starts_with("read"))
                    && is_plausible_commit_hash(inner)
                {
                    return Self::ReadAtCommit(short_commit(inner));
                }
            }
        }
        if (trimmed.contains("읽음") || lower == "read")
            && fallback_read_commit.is_some_and(is_plausible_commit_hash)
        {
            return Self::ReadAtCommit(short_commit(fallback_read_commit.unwrap_or_default()));
        }
        Self::Estimated
    }

    pub fn label_ko(&self) -> String {
        match self {
            Self::ReadAtCommit(sha) => format!("읽음({})", short_commit(sha)),
            Self::Estimated => "추정".to_string(),
        }
    }
}

fn is_plausible_commit_hash(s: &str) -> bool {
    let t = s.trim();
    t.len() >= 6 && t.len() <= 40 && t.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn short_commit(sha: &str) -> String {
    let t = sha.trim();
    t.chars().take(7).collect()
}

/// One advisory location hint (`참고: 위치 힌트`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlueprintLocationHint {
    pub path: String,
    #[serde(default)]
    pub symbol: Option<String>,
    pub basis: BlueprintHintBasis,
    #[serde(default)]
    pub note: Option<String>,
}

impl BlueprintLocationHint {
    pub fn render_line(&self) -> String {
        let target = match self
            .symbol
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(sym) => format!("`{}` :: `{sym}`", self.path.trim()),
            None => format!("`{}`", self.path.trim()),
        };
        let note_part = self
            .note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|n| format!(" — {n}"))
            .unwrap_or_default();
        format!("- [{}] {target}{note_part}", self.basis.label_ko())
    }
}

/// Loose JSON input accepted from Elvin's Path A chat tag (`V2_ELVIN_SOLO_TASK` / `V2_ELVIN_DISPATCH_MULTI`)
/// or Path B read-only blueprint generator.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawBlueprintHintInput {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub symbol: Option<String>,
    #[serde(default)]
    pub basis: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskBlueprintDraft {
    #[serde(default, alias = "goals_and_acceptance")]
    pub goals: Vec<String>,
    #[serde(default, alias = "prohibited_scope")]
    pub prohibited: Vec<String>,
    #[serde(default, alias = "location_hints")]
    pub hints: Vec<RawBlueprintHintInput>,
}

impl TaskBlueprintDraft {
    pub fn is_meaningful(&self) -> bool {
        !self.goals.is_empty() || !self.hints.is_empty() || !self.prohibited.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnverifiedBlueprintItem {
    pub path: String,
    pub symbol: Option<String>,
    pub reason: String,
}

impl UnverifiedBlueprintItem {
    pub fn summary_ko(&self) -> String {
        match (&self.symbol, self.reason.as_str()) {
            (_, "file_not_found_at_base_commit") => format!("파일 없음: `{}`", self.path),
            (Some(sym), "symbol_not_found_at_base_commit") => {
                format!("심볼 없음: `{}` :: `{sym}`", self.path)
            }
            (_, "base_commit_unavailable") => format!("기준 커밋 미확인: `{}`", self.path),
            (Some(sym), _) => format!("미확인: `{}` :: `{sym}`", self.path),
            (None, _) => format!("미확인: `{}`", self.path),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskBlueprintRecord {
    pub id: String,
    pub task_id: String,
    pub project_id: String,
    pub revision: i64,
    pub source_path: String,
    pub base_commit: Option<String>,
    pub ceo_raw_text: String,
    pub goals_and_acceptance: Vec<String>,
    pub prohibited_scope: Vec<String>,
    pub location_hints: Vec<BlueprintLocationHint>,
    pub verification_status: String,
    pub unverified_items: Vec<UnverifiedBlueprintItem>,
    pub rendered_markdown: String,
    pub require_cross_family_review: bool,
    pub actor: String,
    pub created_at: String,
}

fn mask_clean(raw: &str, max_chars: usize) -> String {
    let redacted = redact_secrets_in_text(raw.trim()).unwrap_or_default();
    let trimmed = redacted.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let kept: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{kept}…")
    }
}

/// Sanitizes binding goal/acceptance lines so they express observable before/after behavior
/// and NEVER contain fenced code snippets or low-level code replacement recipes.
pub fn sanitize_binding_goals(raw_goals: &[String], fallback_goal: &str) -> Vec<String> {
    let mut out = Vec::new();
    for g in raw_goals {
        let mut without_fences = String::new();
        let mut inside_fence = false;
        for line in g.lines() {
            if line.trim_start().starts_with("```") {
                inside_fence = !inside_fence;
                continue;
            }
            if !inside_fence {
                if !without_fences.is_empty() {
                    without_fences.push(' ');
                }
                without_fences.push_str(line.trim());
            }
        }
        let cleaned = mask_clean(&without_fences, 360);
        if !cleaned.is_empty() && !out.contains(&cleaned) {
            out.push(cleaned);
        }
        if out.len() >= 8 {
            break;
        }
    }
    if out.is_empty() && !fallback_goal.trim().is_empty() {
        out.push(mask_clean(fallback_goal, 360));
    }
    out
}

pub fn sanitize_prohibited_scope(raw_prohibited: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in raw_prohibited {
        let cleaned = mask_clean(item, 240);
        if !cleaned.is_empty() && !out.contains(&cleaned) {
            out.push(cleaned);
        }
        if out.len() >= 10 {
            break;
        }
    }
    if out.is_empty() {
        out.push("기존 테스트·검사 약화 및 요청 범위 밖 무관한 파일 수정 금지".to_string());
    }
    out
}

pub fn normalize_hint_path(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_matches('`')
        .trim_matches('"')
        .trim_matches('\'')
        .replace('\\', "/");
    let stripped = trimmed.trim_start_matches("./").trim_start_matches('/');
    if stripped.is_empty() || stripped.contains("..") {
        return None;
    }
    Some(stripped.to_string())
}

pub fn normalize_location_hints(
    raw_hints: &[RawBlueprintHintInput],
    fallback_read_commit: Option<&str>,
) -> Vec<BlueprintLocationHint> {
    let mut out = Vec::new();
    for h in raw_hints {
        let Some(path) = normalize_hint_path(&h.path) else {
            continue;
        };
        let symbol = h
            .symbol
            .as_deref()
            .map(|s| {
                s.trim()
                    .trim_matches('`')
                    .trim_end_matches("()")
                    .trim()
                    .to_string()
            })
            .filter(|s| !s.is_empty());
        let basis = BlueprintHintBasis::parse_tag(&h.basis, fallback_read_commit);
        let note = h
            .note
            .as_deref()
            .map(|n| mask_clean(n, 180))
            .filter(|n| !n.is_empty());
        out.push(BlueprintLocationHint {
            path,
            symbol,
            basis,
            note,
        });
        if out.len() >= 16 {
            break;
        }
    }
    out
}

fn run_git_bytes(repo_root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo_root).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Resolves the current commit SHA of `base_branch` (or `HEAD` fallback) in `repo_root`, if `repo_root` is a git repository.
pub fn resolve_repo_base_commit_opt(repo_root: &Path, base_branch: &str) -> Option<String> {
    if !repo_root.exists() {
        return None;
    }
    let branch_ref = format!("refs/heads/{}^{{commit}}", base_branch.trim());
    if let Ok(bytes) = run_git_bytes(repo_root, &["rev-parse", "--verify", &branch_ref]) {
        let sha = String::from_utf8_lossy(&bytes).trim().to_string();
        if is_plausible_commit_hash(&sha) {
            return Some(sha);
        }
    }
    if let Ok(bytes) = run_git_bytes(repo_root, &["rev-parse", "--verify", "HEAD^{commit}"]) {
        let sha = String::from_utf8_lossy(&bytes).trim().to_string();
        if is_plausible_commit_hash(&sha) {
            return Some(sha);
        }
    }
    None
}

/// Core mechanical verification of blueprint files and symbols against `base_commit` (ZERO LLM calls).
/// Any missing file or missing symbol marks the blueprint `"unverified_blueprint"` (`"미확인 도면"`).
pub fn verify_blueprint_against_commit(
    repo_root: &Path,
    base_commit: Option<&str>,
    hints: &[BlueprintLocationHint],
) -> (String, Vec<UnverifiedBlueprintItem>) {
    if !blueprint_verify_symbols_enabled_from_env() || hints.is_empty() {
        return (STATUS_VERIFIED.to_string(), Vec::new());
    }
    let Some(commit) = base_commit.map(str::trim).filter(|s| !s.is_empty()) else {
        // Non-git or uninitialized repo: if hints were claimed, mark unverified conservatively.
        let unverified = hints
            .iter()
            .map(|h| UnverifiedBlueprintItem {
                path: h.path.clone(),
                symbol: h.symbol.clone(),
                reason: "base_commit_unavailable".to_string(),
            })
            .collect();
        return (STATUS_UNVERIFIED_BLUEPRINT.to_string(), unverified);
    };

    let mut unverified = Vec::new();
    for hint in hints {
        let spec = format!("{commit}:{}", hint.path);
        let Ok(blob) = run_git_bytes(repo_root, &["show", &spec]) else {
            unverified.push(UnverifiedBlueprintItem {
                path: hint.path.clone(),
                symbol: hint.symbol.clone(),
                reason: "file_not_found_at_base_commit".to_string(),
            });
            continue;
        };
        if let Some(ref sym) = hint.symbol {
            let clean_sym = sym.trim();
            if !clean_sym.is_empty() {
                let content = String::from_utf8_lossy(&blob);
                if !contains_symbol_token(&content, clean_sym) {
                    unverified.push(UnverifiedBlueprintItem {
                        path: hint.path.clone(),
                        symbol: Some(clean_sym.to_string()),
                        reason: "symbol_not_found_at_base_commit".to_string(),
                    });
                }
            }
        }
    }

    if unverified.is_empty() {
        (STATUS_VERIFIED.to_string(), Vec::new())
    } else {
        (STATUS_UNVERIFIED_BLUEPRINT.to_string(), unverified)
    }
}

fn contains_symbol_token(haystack: &str, symbol: &str) -> bool {
    if symbol.is_empty() {
        return true;
    }
    // If symbol includes `::` or `.`, take the leaf identifier as well as exact substring.
    let target = symbol
        .rsplit("::")
        .next()
        .unwrap_or(symbol)
        .rsplit('.')
        .next()
        .unwrap_or(symbol)
        .trim();
    if target.is_empty() {
        return true;
    }
    let is_ident_char = |c: char| c.is_alphanumeric() || c == '_';
    let mut start_idx = 0usize;
    while let Some(rel) = haystack[start_idx..].find(target) {
        let abs = start_idx + rel;
        let end = abs + target.len();
        let before_ok = haystack[..abs]
            .chars()
            .next_back()
            .map(|c| !is_ident_char(c))
            .unwrap_or(true);
        let after_ok = haystack[end..]
            .chars()
            .next()
            .map(|c| !is_ident_char(c))
            .unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
        start_idx = end;
    }
    false
}

/// Renders the strict 2-section (`구속` / `참고`) blueprint Markdown delivered to the Worker.
#[allow(clippy::too_many_arguments)]
pub fn render_blueprint_markdown(
    source_path: &str,
    base_commit: Option<&str>,
    ceo_raw_text: &str,
    goals_and_acceptance: &[String],
    prohibited_scope: &[String],
    location_hints: &[BlueprintLocationHint],
    verification_status: &str,
    unverified_items: &[UnverifiedBlueprintItem],
) -> String {
    if verification_status == STATUS_NO_BLUEPRINT || source_path == SOURCE_NO_BLUEPRINT {
        return format!(
            "## [도면 상태: 도면 없음 (no_blueprint — 독립 검수 필수)]\n\
             사전 도면 없이 대표님 원문으로 직행합니다. 실제 저장소 코드를 직접 확인해 구현하고, 완료 후 다른 계열 AI의 독립 검수를 반드시 거칩니다.\n\n\
             ### [구속 — 최우선 준수]\n\
             - **대표 원문 (글자 그대로)**:\n{}\n\
             - **금지 범위**:\n  - 기존 테스트·검사 약화 및 요청 범위 밖 무관한 수정 금지",
            ceo_raw_text.trim()
        );
    }

    let commit_badge = base_commit
        .map(short_commit)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let status_banner = if verification_status == STATUS_UNVERIFIED_BLUEPRINT {
        let items: Vec<String> = unverified_items.iter().map(|i| i.summary_ko()).collect();
        format!(
            "## [도면 검증 상태: 미확인 도면 (unverified_blueprint · 기준 커밋 `{commit_badge}`)]\n\
             > ⚠️ **코어 기계 검증 경고**: 아래 참고 위치 힌트가 워크트리 기준 커밋(`{commit_badge}`)에서 확인되지 않았습니다: {}\n\
             > 참고 위치 힌트를 그대로 믿지 말고 실제 코드를 직접 검색해 확인하세요. 코드와 도면이 다르면 **실제 코드가 맞습니다**.\n\n",
            items.join(", ")
        )
    } else {
        format!(
            "## [도면 검증 상태: 기준 커밋 `{commit_badge}` 실존 확인 완료 (source: `{source_path}`)]\n\n"
        )
    };

    let goals_lines = if goals_and_acceptance.is_empty() {
        "  - 대표 원문의 요구 동작을 충족하고 기존 테스트가 모두 통과할 것".to_string()
    } else {
        goals_and_acceptance
            .iter()
            .map(|g| format!("  - {g}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let prohibited_lines = prohibited_scope
        .iter()
        .map(|p| format!("  - {p}"))
        .collect::<Vec<_>>()
        .join("\n");
    let hints_lines = if location_hints.is_empty() {
        "- [추정] (지정된 위치 힌트 없음 — 저장소에서 직접 검색)".to_string()
    } else {
        location_hints
            .iter()
            .map(BlueprintLocationHint::render_line)
            .collect::<Vec<_>>()
            .join("\n")
    };

    format!(
        "{status_banner}### 1. [구속 (Binding — 반드시 지켜야 할 기준)]\n\
         - **대표 원문 (글자 그대로 · 최우선 기준)**:\n{}\n\n\
         - **목표와 합격 기준 (전·후 동작 기준)**:\n{goals_lines}\n\n\
         - **금지 범위**:\n{prohibited_lines}\n\n\
         ### 2. [참고 (Advisory — 위치 힌트, 실제 코드와 다르면 실제 코드 우선)]\n\
         {hints_lines}",
        ceo_raw_text.trim()
    )
}

/// Parses a `TaskBlueprintDraft` from Elvin's read-only Path B / Mismatch-Revision response.
/// Accepts either pure JSON (`{"goals":[...],"prohibited":[...],"hints":[...]}`) or fenced JSON.
pub fn parse_blueprint_draft_from_model_output(raw: &str) -> Option<TaskBlueprintDraft> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = serde_json::from_str::<TaskBlueprintDraft>(trimmed) {
        if parsed.is_meaningful() {
            return Some(parsed);
        }
    }
    // Extract outermost `{ ... }` JSON object if wrapped in markdown prose or code fences.
    if let (Some(first), Some(last)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if last > first {
            if let Ok(parsed) = serde_json::from_str::<TaskBlueprintDraft>(&trimmed[first..=last]) {
                if parsed.is_meaningful() {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

/// Detects whether a Worker's 0-file-change summary is a zero-penalty `[[V2_BLUEPRINT_MISMATCH]]` return.
pub fn is_worker_blueprint_mismatch_note(note: &str) -> bool {
    let trimmed = note.trim();
    if trimmed.is_empty() {
        return false;
    }
    trimmed.contains(BLUEPRINT_MISMATCH_MARKER)
        || trimmed.starts_with("도면 불일치:")
        || trimmed.starts_with("[도면 불일치]")
}

pub fn is_blueprint_mismatch_failure_reason(reason: Option<&str>) -> bool {
    reason.is_some_and(|r| {
        let t = r.trim();
        t.starts_with(BLUEPRINT_MISMATCH_FAILURE_PREFIX) || t.contains(BLUEPRINT_MISMATCH_MARKER)
    })
}

pub fn extract_blueprint_mismatch_detail(reason: Option<&str>) -> String {
    let raw = reason.unwrap_or_default().trim();
    let stripped = raw
        .strip_prefix(BLUEPRINT_MISMATCH_FAILURE_PREFIX)
        .unwrap_or(raw)
        .trim();
    mask_clean(stripped, 1_600)
}

/// Classifies shared coordination files (`Cargo.toml`, `mod.rs`, route registration files,
/// package manifests/lockfiles) that only ONE concurrent parallel Worker per repository may edit.
pub fn is_shared_coordination_file(rel_path: &str) -> bool {
    let normalized = rel_path
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_ascii_lowercase();
    if normalized.is_empty() {
        return false;
    }
    let basename = normalized.rsplit('/').next().unwrap_or(&normalized);

    if matches!(
        basename,
        "cargo.toml"
            | "cargo.lock"
            | "mod.rs"
            | "lib.rs"
            | "main.rs"
            | "server.rs"
            | "routes.rs"
            | "router.rs"
            | "routes.ts"
            | "router.ts"
            | "routes.tsx"
            | "router.tsx"
            | "routes.js"
            | "router.js"
            | "urls.py"
            | "app.py"
            | "app.ts"
            | "package.json"
            | "pnpm-lock.yaml"
            | "package-lock.json"
            | "yarn.lock"
            | "pyproject.toml"
            | "poetry.lock"
            | "uv.lock"
            | "go.mod"
            | "go.sum"
            | "__init__.py"
    ) {
        return true;
    }

    if let Ok(extra) = std::env::var("V2_EXTRA_SHARED_FILES") {
        for item in extra.split(',') {
            let pat = item
                .trim()
                .replace('\\', "/")
                .trim_start_matches("./")
                .to_ascii_lowercase();
            if !pat.is_empty() && (normalized == pat || basename == pat) {
                return true;
            }
        }
    }

    false
}

#[derive(Debug, Clone)]
pub struct SharedFileOwnerInfo {
    pub run_id: String,
    pub task_id: String,
    pub employee_id: String,
}

fn shared_owners_map() -> &'static Mutex<HashMap<String, SharedFileOwnerInfo>> {
    static OWNERS: OnceLock<Mutex<HashMap<String, SharedFileOwnerInfo>>> = OnceLock::new();
    OWNERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn canonical_repo_key(project_id: &str, repo_root: &Path) -> String {
    if let Ok(canon) = fs::canonicalize(repo_root) {
        canon.to_string_lossy().to_ascii_lowercase()
    } else {
        format!("project:{project_id}")
    }
}

/// RAII lease representing whether a Worker Run holds exclusive write ownership of shared
/// coordination files (`Cargo.toml`, `mod.rs`, route registration files, etc.) on its repository.
pub struct SharedFileOwnershipLease {
    repo_key: String,
    run_id: String,
    pub is_owner: bool,
    pub current_owner: Option<SharedFileOwnerInfo>,
    active_enforcement: bool,
}

impl SharedFileOwnershipLease {
    pub fn acquire(
        project_id: &str,
        repo_root: &Path,
        run_id: &str,
        task_id: &str,
        employee_id: &str,
        enabled: bool,
    ) -> Self {
        let repo_key = canonical_repo_key(project_id, repo_root);
        if !enabled {
            return Self {
                repo_key,
                run_id: run_id.to_string(),
                is_owner: true,
                current_owner: None,
                active_enforcement: false,
            };
        }
        let mut map = shared_owners_map()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = map.get(&repo_key) {
            if existing.run_id != run_id {
                return Self {
                    repo_key,
                    run_id: run_id.to_string(),
                    is_owner: false,
                    current_owner: Some(existing.clone()),
                    active_enforcement: true,
                };
            }
        }
        let info = SharedFileOwnerInfo {
            run_id: run_id.to_string(),
            task_id: task_id.to_string(),
            employee_id: employee_id.to_string(),
        };
        map.insert(repo_key.clone(), info);
        Self {
            repo_key,
            run_id: run_id.to_string(),
            is_owner: true,
            current_owner: None,
            active_enforcement: true,
        }
    }

    pub fn non_owner_prohibited_clause(&self) -> Option<String> {
        if self.is_owner || !self.active_enforcement {
            return None;
        }
        let holder = self
            .current_owner
            .as_ref()
            .map(|o| {
                format!(
                    "Run `{}` (Task `{}`, {})",
                    short_commit(&o.run_id),
                    short_commit(&o.task_id),
                    o.employee_id
                )
            })
            .unwrap_or_else(|| "다른 병렬 워커".to_string());
        Some(format!(
            "동일 저장소 병렬 공유 파일 잠금: 현재 {holder}가 공유 조율 파일(Cargo.toml, Cargo.lock, mod.rs, lib.rs, main.rs, server.rs/routes/라우트 등록 파일, package.json, pyproject.toml 등)의 단독 수정 소유권을 보유 중입니다. 이 Run에서는 해당 공유 파일을 절대 수정하지 마세요."
        ))
    }
}

impl Drop for SharedFileOwnershipLease {
    fn drop(&mut self) {
        if !self.active_enforcement || !self.is_owner {
            return;
        }
        let mut map = shared_owners_map()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if map
            .get(&self.repo_key)
            .is_some_and(|info| info.run_id == self.run_id)
        {
            map.remove(&self.repo_key);
        }
    }
}

impl Ledger {
    /// Records a mechanically verified `TaskBlueprintRecord` (`path_a_chat`, `path_b_readonly`, or `mismatch_revision`).
    /// Always pins `ceo_raw_text` verbatim from the Task record in the ledger so no LLM can alter a single character.
    #[allow(clippy::too_many_arguments)]
    pub fn record_verified_task_blueprint(
        &mut self,
        task_id: &str,
        source_path: &str,
        draft: &TaskBlueprintDraft,
        fallback_read_commit: Option<&str>,
        actor: &str,
    ) -> CoreResult<TaskBlueprintRecord> {
        if !matches!(
            source_path,
            SOURCE_PATH_A_CHAT | SOURCE_PATH_B_READONLY | SOURCE_MISMATCH_REVISION
        ) {
            return Err(CoreError::InvalidState(format!(
                "unsupported blueprint source_path `{source_path}`"
            )));
        }
        let task = self
            .get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        let project = self
            .get_project(&task.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
        let repo_root = Path::new(&project.repository_root);
        let base_commit = resolve_repo_base_commit_opt(repo_root, &project.base_branch)
            .or_else(|| fallback_read_commit.map(str::to_string));

        let extracted_raw = crate::autopilot::extract_ceo_raw_text(&task.description);
        let ceo_raw_text = if extracted_raw.trim().is_empty() {
            task.title.trim().to_string()
        } else {
            extracted_raw.to_string()
        };

        let goals_and_acceptance = sanitize_binding_goals(&draft.goals, &task.title);
        let prohibited_scope = sanitize_prohibited_scope(&draft.prohibited);
        let location_hints = normalize_location_hints(
            &draft.hints,
            base_commit.as_deref().or(fallback_read_commit),
        );
        let (verification_status, unverified_items) =
            verify_blueprint_against_commit(repo_root, base_commit.as_deref(), &location_hints);
        let rendered_markdown = render_blueprint_markdown(
            source_path,
            base_commit.as_deref(),
            &ceo_raw_text,
            &goals_and_acceptance,
            &prohibited_scope,
            &location_hints,
            &verification_status,
            &unverified_items,
        );

        self.insert_task_blueprint_row(
            &task.id,
            &project.id,
            source_path,
            base_commit.as_deref(),
            &ceo_raw_text,
            &goals_and_acceptance,
            &prohibited_scope,
            &location_hints,
            &verification_status,
            &unverified_items,
            &rendered_markdown,
            false,
            actor,
        )
    }

    /// Records the Stage 4 `"도면 없음"` (`no_blueprint`) fallback when Path B times out or fails,
    /// forcing mandatory cross-family independent review (`require_cross_family_review = true`).
    pub fn record_no_blueprint_fallback(
        &mut self,
        task_id: &str,
        failure_note: &str,
        actor: &str,
    ) -> CoreResult<TaskBlueprintRecord> {
        let task = self
            .get_task(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task {task_id}")))?;
        let project = self
            .get_project(&task.project_id)?
            .ok_or_else(|| CoreError::NotFound(format!("project {}", task.project_id)))?;
        let repo_root = Path::new(&project.repository_root);
        let base_commit = resolve_repo_base_commit_opt(repo_root, &project.base_branch);
        let extracted_raw = crate::autopilot::extract_ceo_raw_text(&task.description);
        let ceo_raw_text = if extracted_raw.trim().is_empty() {
            task.title.trim().to_string()
        } else {
            extracted_raw.to_string()
        };
        let goals = vec![mask_clean(&task.title, 300)];
        let prohibited =
            vec!["기존 테스트·검사 약화 및 요청 범위 밖 무관한 파일 수정 금지".to_string()];
        let mut rendered = render_blueprint_markdown(
            SOURCE_NO_BLUEPRINT,
            base_commit.as_deref(),
            &ceo_raw_text,
            &goals,
            &prohibited,
            &[],
            STATUS_NO_BLUEPRINT,
            &[],
        );
        let clean_reason = mask_clean(failure_note, 240);
        if !clean_reason.is_empty() {
            rendered.push_str(&format!("\n\n(도면 생략 사유: {clean_reason})"));
        }

        self.insert_task_blueprint_row(
            &task.id,
            &project.id,
            SOURCE_NO_BLUEPRINT,
            base_commit.as_deref(),
            &ceo_raw_text,
            &goals,
            &prohibited,
            &[],
            STATUS_NO_BLUEPRINT,
            &[],
            &rendered,
            true,
            actor,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_task_blueprint_row(
        &mut self,
        task_id: &str,
        project_id: &str,
        source_path: &str,
        base_commit: Option<&str>,
        ceo_raw_text: &str,
        goals_and_acceptance: &[String],
        prohibited_scope: &[String],
        location_hints: &[BlueprintLocationHint],
        verification_status: &str,
        unverified_items: &[UnverifiedBlueprintItem],
        rendered_markdown: &str,
        require_cross_family_review: bool,
        actor: &str,
    ) -> CoreResult<TaskBlueprintRecord> {
        let id = new_id();
        let timestamp = now();
        let clean_actor = if actor.trim().is_empty() {
            "elvin"
        } else {
            actor.trim()
        };
        let safe_ceo_raw = redact_secrets_in_text(ceo_raw_text).unwrap_or_default();
        let safe_markdown = redact_secrets_in_text(rendered_markdown).unwrap_or_default();
        let goals_json = serde_json::to_string(goals_and_acceptance)?;
        let prohibited_json = serde_json::to_string(prohibited_scope)?;
        let hints_json = serde_json::to_string(location_hints)?;
        let unverified_json = serde_json::to_string(unverified_items)?;

        let tx = self.immediate_transaction()?;
        let next_revision: i64 = tx.query_row(
            "SELECT COALESCE(MAX(revision), 0) + 1 FROM task_blueprints WHERE task_id = ?",
            [task_id],
            |row| row.get(0),
        )?;
        tx.execute(
            "INSERT INTO task_blueprints (id, task_id, project_id, revision, source_path, base_commit, ceo_raw_text, goals_json, prohibited_scope_json, location_hints_json, verification_status, unverified_items_json, rendered_markdown, require_cross_family_review, actor, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                task_id,
                project_id,
                next_revision,
                source_path,
                base_commit,
                safe_ceo_raw,
                goals_json,
                prohibited_json,
                hints_json,
                verification_status,
                unverified_json,
                safe_markdown,
                i64::from(require_cross_family_review),
                clean_actor,
                timestamp
            ],
        )?;
        append_event(
            &tx,
            "task",
            task_id,
            Some(task_id),
            None,
            "task_blueprint_recorded",
            clean_actor,
            json!({
                "blueprint_id": id,
                "project_id": project_id,
                "revision": next_revision,
                "source_path": source_path,
                "base_commit": base_commit,
                "verification_status": verification_status,
                "unverified_count": unverified_items.len(),
                "unverified_items": unverified_items,
                "hint_count": location_hints.len(),
                "require_cross_family_review": require_cross_family_review,
            }),
        )?;
        tx.commit()?;

        self.get_latest_task_blueprint(task_id)?
            .ok_or_else(|| CoreError::NotFound(format!("task blueprint for {task_id}")))
    }

    pub fn get_latest_task_blueprint(
        &self,
        task_id: &str,
    ) -> CoreResult<Option<TaskBlueprintRecord>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, task_id, project_id, revision, source_path, base_commit, ceo_raw_text, goals_json, prohibited_scope_json, location_hints_json, verification_status, unverified_items_json, rendered_markdown, require_cross_family_review, actor, created_at \
                 FROM task_blueprints WHERE task_id = ? ORDER BY revision DESC, created_at DESC LIMIT 1",
                [task_id],
                |row| {
                    let goals_json: String = row.get(7)?;
                    let prohibited_json: String = row.get(8)?;
                    let hints_json: String = row.get(9)?;
                    let unverified_json: String = row.get(11)?;
                    Ok(TaskBlueprintRecord {
                        id: row.get(0)?,
                        task_id: row.get(1)?,
                        project_id: row.get(2)?,
                        revision: row.get(3)?,
                        source_path: row.get(4)?,
                        base_commit: row.get(5)?,
                        ceo_raw_text: row.get(6)?,
                        goals_and_acceptance: serde_json::from_str(&goals_json).unwrap_or_default(),
                        prohibited_scope: serde_json::from_str(&prohibited_json).unwrap_or_default(),
                        location_hints: serde_json::from_str(&hints_json).unwrap_or_default(),
                        verification_status: row.get(10)?,
                        unverified_items: serde_json::from_str(&unverified_json).unwrap_or_default(),
                        rendered_markdown: row.get(12)?,
                        require_cross_family_review: row.get::<_, i64>(13)? != 0,
                        actor: row.get(14)?,
                        created_at: row.get(15)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn task_requires_blueprint_cross_family_review(&self, task_id: &str) -> CoreResult<bool> {
        Ok(self
            .get_latest_task_blueprint(task_id)?
            .is_some_and(|bp| bp.require_cross_family_review))
    }

    /// Counts prior Runs on `task_id` that exited with zero file changes due to `[[V2_BLUEPRINT_MISMATCH]]`
    /// so they are never counted against the Worker's automated self-repair budget (D-046).
    pub fn count_blueprint_mismatch_runs_for_task(&self, task_id: &str) -> CoreResult<usize> {
        let count: i64 = self.conn().query_row(
            "SELECT COUNT(DISTINCT run_id) FROM events WHERE task_id = ? AND event_type = 'worker_blueprint_mismatch_reported' AND run_id IS NOT NULL",
            [task_id],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Appends the audit event marking `run_id` as a zero-penalty `[[V2_BLUEPRINT_MISMATCH]]` return.
    pub fn record_worker_blueprint_mismatch_event(
        &mut self,
        project_id: &str,
        task_id: &str,
        run_id: &str,
        employee_id: &str,
        worker_note: &str,
    ) -> CoreResult<()> {
        let safe_note = mask_clean(worker_note, 1_500);
        let tx = self.immediate_transaction()?;
        append_event(
            &tx,
            "run",
            run_id,
            Some(task_id),
            Some(run_id),
            "worker_blueprint_mismatch_reported",
            employee_id,
            json!({
                "project_id": project_id,
                "task_id": task_id,
                "run_id": run_id,
                "employee_id": employee_id,
                "counts_toward_failure_budget": false,
                "worker_note": safe_note,
            }),
        )?;
        tx.commit()?;
        Ok(())
    }
}

/// Builds the read-only Path B / Mismatch-Revision prompts for Elvin (`30-45s` upper bound).
#[allow(clippy::too_many_arguments)]
pub fn build_readonly_blueprint_prompts(
    project_id: &str,
    project_name: &str,
    repo_root: &str,
    base_commit: Option<&str>,
    task_title: &str,
    ceo_raw_text: &str,
    allowed_paths: &[String],
    mismatch_feedback: Option<&str>,
) -> (String, String) {
    let sha_hint = base_commit
        .map(short_commit)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "HEAD".to_string());
    let revision_clause = if mismatch_feedback.is_some() {
        "The coding Worker inspected the worktree and returned `[[V2_BLUEPRINT_MISMATCH]]` with real code facts below. Correct the blueprint based strictly on the real repository code.\n"
    } else {
        "Inspect key target files read-only (keep reconnaissance fast and focused within 20-35 seconds) and output the structured blueprint JSON.\n"
    };

    let system_prompt = format!(
        "You are 'Elvin', the single orchestrator of Survey Corps V2 (Stage 4 Blueprint Mode).\n\
         {revision_clause}\
         Rules:\n\
         1. Separate binding behavioral goals from advisory location hints.\n\
         2. `goals`: 1 to 4 observable BEFORE -> AFTER behavioral acceptance criteria in plain Korean. NEVER prescribe low-level code edits, diffs, or code blocks inside `goals`.\n\
         3. `prohibited`: Explicit out-of-scope files/modules not to touch.\n\
         4. `hints`: File and function/type hints. Mark `basis` as `\"읽음({sha_hint})\"` ONLY for files/symbols you actually read in this repository, and `\"추정\"` for any unverified estimate.\n\
         5. Never open `.env`, `*.pem`, `*.key`, or secrets, and never edit files.\n\
         6. Output ONLY one valid JSON object matching this exact schema (no markdown commentary):\n\
         {{\"goals\":[\"전: ... -> 후: ...\"],\"prohibited\":[\"...\"],\"hints\":[{{\"path\":\"relative/path.rs\",\"symbol\":\"fn_or_type\",\"basis\":\"읽음({sha_hint})\",\"note\":\"short context\"}}]}}"
    );

    let allowed_line = if allowed_paths.is_empty() {
        "(전역 허용)".to_string()
    } else {
        allowed_paths.join(", ")
    };
    let mut user_prompt = format!(
        "프로젝트: {project_name} ({project_id})\n\
         저장소 경로: {repo_root}\n\
         기준 커밋: {sha_hint}\n\
         수정 허용 경로: {allowed_line}\n\n\
         [과제 제목]\n{}\n\n\
         [대표님 원문 (최우선 구속 기준)]\n{}",
        task_title.trim(),
        ceo_raw_text.trim()
    );
    if let Some(mismatch) = mismatch_feedback.map(str::trim).filter(|s| !s.is_empty()) {
        user_prompt.push_str(&format!(
            "\n\n[워커 도면 불일치 보고 (실제 코드 확인 근거)]\n{mismatch}"
        ));
    }
    (system_prompt, user_prompt)
}

/// Converts an optional JSON `Value` (`blueprint` field inside `V2_ELVIN_SOLO_TASK` or `V2_ELVIN_DISPATCH_MULTI`)
/// into a `TaskBlueprintDraft` if present and meaningful.
pub fn draft_from_json_value(val: Option<&Value>) -> Option<TaskBlueprintDraft> {
    let v = val?;
    serde_json::from_value::<TaskBlueprintDraft>(v.clone())
        .ok()
        .filter(TaskBlueprintDraft::is_meaningful)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{ProjectInput, TaskInput};
    use std::fs;
    use tempfile::tempdir;

    fn init_git_repo_with_code(dir: &Path) -> String {
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(dir)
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
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "tester"]);
        git(&["config", "user.email", "tester@example.com"]);
        git(&["config", "core.autocrlf", "false"]);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(
            dir.join("src/pricing.rs"),
            "pub fn calculate_discount(total: i64) -> i64 {\n    total - 100\n}\n",
        )
        .unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "initial"]);
        git(&["rev-parse", "HEAD"])
    }

    #[test]
    fn blueprint_pins_ceo_raw_verbatim_formats_read_vs_estimated_and_verifies_git_symbols() {
        let repo = tempdir().unwrap();
        let head_sha = init_git_repo_with_code(repo.path());
        let mut ledger = Ledger::open_in_memory().unwrap();
        ledger
            .init_project(ProjectInput {
                project_id: Some("shop".to_string()),
                name: "Shop".to_string(),
                repository_root: repo.path().display().to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: String::new(),
                objective: "Accurate discount".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec![],
            })
            .unwrap();
        let ceo_exact = "할인 금액이 0원 아래로 내려가지 않게 막아 줘!! (특수기호 그대로 보존)";
        let task = ledger
            .create_task(TaskInput {
                project_id: "shop".to_string(),
                goal_version_id: None,
                origin: "pwa".to_string(),
                request_hash: None,
                title: "할인 하한 보정".to_string(),
                description: format!("엘빈 요약 서문\n\n[대표님 원문]\n{ceo_exact}"),
                policy_state: "auto_allowed".to_string(),
            })
            .unwrap();

        // 1) Verified blueprint: real file + real symbol at `base_commit`.
        let verified_draft = TaskBlueprintDraft {
            goals: vec![
                "전: 총액보다 할인이 크면 음수가 반환됨 -> 후: 최소 0원으로 하한 고정됨\n```rust\nlet bad_recipe = 1;\n```"
                    .to_string(),
            ],
            prohibited: vec!["결제 게이트웨이 외부 API 변경 금지".to_string()],
            hints: vec![RawBlueprintHintInput {
                path: "src/pricing.rs".to_string(),
                symbol: Some("calculate_discount".to_string()),
                basis: format!("읽음({})", short_commit(&head_sha)),
                note: Some("할인 차감 함수".to_string()),
            }],
        };
        let bp_ok = ledger
            .record_verified_task_blueprint(
                &task.id,
                SOURCE_PATH_A_CHAT,
                &verified_draft,
                None,
                "elvin",
            )
            .unwrap();
        assert_eq!(bp_ok.verification_status, STATUS_VERIFIED);
        assert!(bp_ok.unverified_items.is_empty());
        assert_eq!(bp_ok.ceo_raw_text, ceo_exact);
        assert!(!bp_ok.goals_and_acceptance[0].contains("let bad_recipe"));
        assert!(bp_ok
            .rendered_markdown
            .contains(&format!("[읽음({})]", short_commit(&head_sha))));

        // 2) Unverified blueprint: ghost symbol or ghost file -> marked `unverified_blueprint` ("미확인 도면").
        let ghost_draft = TaskBlueprintDraft {
            goals: vec!["전: 음수 할인 -> 후: 0원 하한".to_string()],
            prohibited: vec![],
            hints: vec![
                RawBlueprintHintInput {
                    path: "src/pricing.rs".to_string(),
                    symbol: Some("non_existent_fn".to_string()),
                    basis: "추정".to_string(),
                    note: None,
                },
                RawBlueprintHintInput {
                    path: "src/ghost_module.rs".to_string(),
                    symbol: None,
                    basis: "추정".to_string(),
                    note: None,
                },
            ],
        };
        let bp_unverified = ledger
            .record_verified_task_blueprint(
                &task.id,
                SOURCE_PATH_B_READONLY,
                &ghost_draft,
                None,
                "elvin",
            )
            .unwrap();
        assert_eq!(bp_unverified.revision, 2);
        assert_eq!(
            bp_unverified.verification_status,
            STATUS_UNVERIFIED_BLUEPRINT
        );
        assert_eq!(bp_unverified.unverified_items.len(), 2);
        assert!(bp_unverified.rendered_markdown.contains("미확인 도면"));
        assert!(bp_unverified.rendered_markdown.contains("[추정]"));

        // Append-only triggers block UPDATE and DELETE on `task_blueprints`.
        assert!(ledger
            .conn()
            .execute("DELETE FROM task_blueprints", [])
            .is_err());
        assert!(ledger
            .conn()
            .execute(
                "UPDATE task_blueprints SET verification_status = 'verified'",
                []
            )
            .is_err());
    }

    #[test]
    fn shared_file_ownership_grants_single_owner_per_repo_and_releases_on_drop() {
        let dir = tempdir().unwrap();
        assert!(is_shared_coordination_file("v2/Cargo.toml"));
        assert!(is_shared_coordination_file("src/api/mod.rs"));
        assert!(is_shared_coordination_file("v2/src/server.rs"));
        assert!(is_shared_coordination_file("src/routes.ts"));
        assert!(!is_shared_coordination_file("v2/src/pricing_logic.rs"));

        let lease1 =
            SharedFileOwnershipLease::acquire("p1", dir.path(), "run-1", "task-1", "sasha", true);
        assert!(lease1.is_owner);
        assert!(lease1.non_owner_prohibited_clause().is_none());

        let lease2 =
            SharedFileOwnershipLease::acquire("p1", dir.path(), "run-2", "task-2", "armin", true);
        assert!(!lease2.is_owner);
        assert_eq!(
            lease2.current_owner.as_ref().map(|o| o.run_id.as_str()),
            Some("run-1")
        );
        assert!(lease2
            .non_owner_prohibited_clause()
            .unwrap_or_default()
            .contains("단독 수정 소유권"));

        drop(lease1);
        let lease3 =
            SharedFileOwnershipLease::acquire("p1", dir.path(), "run-3", "task-3", "jean", true);
        assert!(lease3.is_owner);
    }
}
