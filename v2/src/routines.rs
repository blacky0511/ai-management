//! Scheduled read-only analysis & reporting routines (KST / UTC+9).
//!
//! Each routine binds a schedule (`HH:MM` + day pattern), an assigned employee, an optional
//! target project (`None` = whole HQ overview), and a natural-language analysis/reporting prompt.
//! Routines run strictly in read-only `ExecutionMode::CouncilReview` and never mutate repo files,
//! commits, or external services; they save the report to SQLite and optionally notify Telegram.

use crate::autopilot;
use crate::channels::{
    collect_direct_chat_file_context_pub, redact_multiline_reply_pub, TelegramBotConfig,
};
use crate::core::{append_event, hash_text, new_id, now, Ledger};
use crate::errors::{CoreError, CoreResult};
use crate::providers::{
    redact_diagnostic_text, resolve_provider_with_effort, strip_leaked_tool_markup, ExecutionMode,
    ModelRequest, ModelResponseStatus,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const KST_OFFSET_SECS: i64 = 9 * 3600;
const SCHEDULER_POLL_SECS: u64 = 20;
const ROUTINE_TIMEOUT_SECS: u64 = 120;
const ROUTINE_ASIDE_TIMEOUT_SECS: u64 = 900;
pub const ROUTINE_DELAY_GRACE_SECS: i64 = 300;
const ROUTINE_RUN_GRACE_SECS: i64 = 60;
const ROUTINE_EXEC_MODE_PREFIX: &str = "routine_execution_mode:";

pub const ROUTINE_EXEC_MODE_READ_ONLY: &str = "read_only";
pub const ROUTINE_EXEC_MODE_ASIDE: &str = "aside";

static SCHEDULER_RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElvinDispatchRuleRecord {
    pub id: String,
    pub title: String,
    pub rule_text: String,
    pub enabled: bool,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ElvinRuleCreateInput {
    pub title: String,
    pub rule_text: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_created_by")]
    pub created_by: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ElvinRuleUpdateInput {
    pub title: Option<String>,
    pub rule_text: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutineRecord {
    pub id: String,
    pub title: String,
    pub employee_id: String,
    pub project_id: Option<String>,
    pub prompt: String,
    pub schedule_time: String,
    pub schedule_days: String,
    pub notify_telegram: bool,
    pub enabled: bool,
    #[serde(default = "default_routine_execution_mode")]
    pub execution_mode: String,
    pub last_run_slot: Option<String>,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub last_report: Option<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutineRunRecord {
    pub id: String,
    pub routine_id: String,
    pub routine_title: String,
    pub employee_id: String,
    pub project_id: Option<String>,
    pub trigger_kind: String,
    pub status: String,
    pub report_text: String,
    pub provider_id: String,
    pub model_id: String,
    pub started_at: String,
    pub finished_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodayAutomationItem {
    pub order: usize,
    pub routine_id: String,
    pub title: String,
    pub employee_id: String,
    pub employee_name: String,
    pub project_id: Option<String>,
    pub project_name: String,
    pub schedule_time: String,
    pub schedule_days: String,
    pub notify_telegram: bool,
    #[serde(default = "default_routine_execution_mode")]
    pub execution_mode: String,
    pub status: String,
    pub delayed_minutes: Option<i64>,
    pub last_run_id: Option<String>,
    pub last_run_at: Option<String>,
    pub last_status: Option<String>,
    pub last_report_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodayAutomationBoard {
    pub date_kst: String,
    pub weekday: String,
    pub kst_now: String,
    pub total: usize,
    pub done_count: usize,
    pub running_count: usize,
    pub pending_count: usize,
    pub delayed_count: usize,
    pub failed_count: usize,
    pub alert_count: usize,
    pub items: Vec<TodayAutomationItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RoutineCreateInput {
    pub title: String,
    pub employee_id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    pub prompt: String,
    pub schedule_time: String,
    #[serde(default = "default_schedule_days")]
    pub schedule_days: String,
    #[serde(default = "default_true")]
    pub notify_telegram: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_routine_execution_mode")]
    pub execution_mode: String,
    #[serde(default = "default_created_by")]
    pub created_by: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RoutineUpdateInput {
    pub title: Option<String>,
    pub employee_id: Option<String>,
    /// `Some(None)` clears project_id to whole-HQ; `Some(Some(id))` sets it; `None` leaves unchanged.
    #[serde(default)]
    pub project_id: Option<Option<String>>,
    pub prompt: Option<String>,
    pub schedule_time: Option<String>,
    pub schedule_days: Option<String>,
    pub notify_telegram: Option<bool>,
    pub enabled: Option<bool>,
    pub execution_mode: Option<String>,
}

fn default_routine_execution_mode() -> String {
    ROUTINE_EXEC_MODE_READ_ONLY.to_string()
}

pub fn normalize_routine_execution_mode(raw: &str) -> CoreResult<String> {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "" | "read_only" | "readonly" | "read-only" | "report" | "읽기전용" | "읽기 전용" => {
            Ok(ROUTINE_EXEC_MODE_READ_ONLY.to_string())
        }
        "aside" | "aside_browser" | "aside-browser" | "browser" | "어사이드" => {
            Ok(ROUTINE_EXEC_MODE_ASIDE.to_string())
        }
        other => Err(CoreError::InvalidState(format!(
            "알 수 없는 루틴 실행 모드입니다('{other}'). read_only 또는 aside를 사용해 주세요."
        ))),
    }
}

fn routine_execution_mode_key(routine_id: &str) -> String {
    format!("{ROUTINE_EXEC_MODE_PREFIX}{routine_id}")
}

/// Returns true for legacy division ghost IDs (e.g. `div1-*`, `div4-*`, `div10-*`)
/// or placeholder/empty IDs (`unassigned-dev`) that must never be offered, assigned,
/// or executed in automation routines.
pub fn is_legacy_ghost_employee_id(raw_id: &str) -> bool {
    let id = raw_id.trim().to_ascii_lowercase();
    if id.is_empty() || id == "unassigned-dev" {
        return true;
    }
    if let Some(rest) = id.strip_prefix("div") {
        let digit_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digit_len > 0 {
            let after_digits = &rest[digit_len..];
            if after_digits.is_empty()
                || after_digits.starts_with('-')
                || after_digits.starts_with('_')
            {
                return true;
            }
        }
    }
    false
}

/// Returns true for legacy org-seat ghost IDs, placeholder IDs, or non-active/paused/standby
/// employees that must not be offered or newly assigned in automation routines.
pub fn is_ghost_or_inactive_routine_employee(employee: &crate::core::EmployeeRecord) -> bool {
    if is_legacy_ghost_employee_id(&employee.id) {
        return true;
    }
    matches!(
        employee.availability.trim().to_ascii_lowercase().as_str(),
        "unavailable" | "paused" | "inactive" | "standby" | "archived"
    )
}

/// Returns true only for providers whose CLI adapter unlocks external tools (`aside` CLI)
/// under `ALLOW_EXTERNAL_TOOLS_METADATA_KEY`.
pub fn provider_supports_aside_routine(provider_id: &str) -> bool {
    matches!(
        provider_id.trim().to_ascii_lowercase().as_str(),
        "gemini-cli"
            | "gemini"
            | "google-gemini"
            | "claude-cli"
            | "claude"
            | "anthropic-claude"
            | "omp-cli"
            | "omp"
            | "oh-my-pi"
    )
}

fn validate_aside_routine_employee(employee: &crate::core::EmployeeRecord) -> CoreResult<()> {
    let supported = provider_supports_aside_routine(&employee.default_provider)
        || (cfg!(test)
            && employee
                .default_provider
                .trim()
                .eq_ignore_ascii_case("fixture"));
    if !supported {
        return Err(CoreError::InvalidState(format!(
            "Aside 브라우저 실행 루틴은 외부 CLI 실행을 지원하는 프로바이더(gemini-cli, claude-cli, omp-cli) 담당 대원만 맡을 수 있습니다. 현재 '{}'({})의 프로바이더는 '{}'입니다. 엘빈(elvin)이나 라이너(reiner) 등 지원 대원으로 변경하거나 읽기 전용 모드를 선택해 주세요.",
            employee.display_name, employee.id, employee.default_provider
        )));
    }
    Ok(())
}

fn build_routine_aside_system_prompt(display_name: &str, employee_id: &str) -> String {
    format!(
        "당신은 조사병단 V2 소속 대원 '{}'(id: {})입니다.\n\
         지금은 정기 자동화 루틴(**Aside 브라우저 실행 모드**)을 실행 중입니다.\n\
         규칙:\n\
         1. Aside 브라우저 CLI(`aside`)를 사용할 때는 **`aside exec --permission full-access --speed fast --effort medium --timeout 12m \"<전체 작업 지시>\"`** 명령 1회로 어사이드 내장 브라우저 에이전트에게 통째로 위임해 빠르게 완료하세요. 클릭 1번씩 `aside repl`로 수동 왕복하지 말고(`aside repl`은 특정 DOM 확인이나 예외 보정이 꼭 필요할 때만 보조 사용), 최종 실제 결과(URL·로그인 상태·포인트·작성/게시 여부)를 확인하세요.\n\
         2. 로그인 만료·캡차·포인트 부족 등 차단 징후가 보이면 반복 제출하지 말고 즉시 중단 후 보고하세요. 같은 로그인·접속 시도가 2회 이상 실패해도 반복 탐색으로 시간을 소진하지 말고 즉시 중단 후 원인을 보고하세요.\n\
         3. 요청에 지정된 Windows Credential Manager 자격증명만 메모리로 읽어 로그인에 사용할 수 있으며, 비밀번호·토큰·쿠키·API 키 등 민감값은 절대 출력·로그·보고서에 남기지 마세요.\n\
         4. 로컬 코드 저장소 파일 수정, git 커밋/푸시, 요청 범위 밖의 결제·삭제·외부 발송은 절대 수행하지 마세요.\n\
         5. 작업 결과를 비개발자 대표님이 30초 안에 판단할 수 있게 쉬운 한국어로 보고하세요:\n\
            - 한 줄 요약 (성공/막힘 여부)\n\
            - 실제 실행 내역 및 확인 수치 (3~5줄)\n\
            - 남은 확인 사항 / 대표님 조치 필요 여부 (없으면 '특이사항 없음')\n\
         6. 확인하지 못한 내용은 추측하지 말고, `<｜DSML｜...>`, `<tool_call>`, `<think>` 같은 내부 태그는 절대 출력하지 마세요.",
        display_name, employee_id
    )
}

fn default_schedule_days() -> String {
    "daily".to_string()
}

fn default_true() -> bool {
    true
}

fn default_created_by() -> String {
    "ceo".to_string()
}

fn now_micros_string() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros()
        .to_string()
}

/// Validates and normalizes `HH:MM` (00:00..=23:59).
pub fn normalize_schedule_time(raw: &str) -> CoreResult<String> {
    let trimmed = raw.trim();
    let Some((h_str, m_str)) = trimmed.split_once(':') else {
        return Err(CoreError::InvalidState(format!(
            "시간 형식이 올바르지 않습니다('{trimmed}'). 09:00 같은 HH:MM 형식으로 입력해 주세요."
        )));
    };
    let hour: u32 = h_str.trim().parse().map_err(|_| {
        CoreError::InvalidState(format!(
            "시간(시)이 올바르지 않습니다('{trimmed}'). 00:00~23:59 형식으로 입력해 주세요."
        ))
    })?;
    let minute: u32 = m_str.trim().parse().map_err(|_| {
        CoreError::InvalidState(format!(
            "시간(분)이 올바르지 않습니다('{trimmed}'). 00:00~23:59 형식으로 입력해 주세요."
        ))
    })?;
    if hour > 23 || minute > 59 {
        return Err(CoreError::InvalidState(format!(
            "시간 범위가 올바르지 않습니다('{trimmed}'). 00:00~23:59 사이로 입력해 주세요."
        )));
    }
    Ok(format!("{hour:02}:{minute:02}"))
}

/// Validates and normalizes day schedule (`daily`, `weekdays`, `weekends`, or comma-separated `mon..sun`).
pub fn normalize_schedule_days(raw: &str) -> CoreResult<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() || lower == "daily" || lower == "매일" || lower == "every" || lower == "all"
    {
        return Ok("daily".to_string());
    }
    if lower == "weekdays" || lower == "평일" {
        return Ok("weekdays".to_string());
    }
    if lower == "weekends" || lower == "주말" {
        return Ok("weekends".to_string());
    }
    let valid_order = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let mut picked: Vec<&'static str> = Vec::new();
    for token in lower.split([',', ' ', '/', '·']) {
        let t = token.trim();
        if t.is_empty() {
            continue;
        }
        let mapped = match t {
            "mon" | "월" | "월요일" => "mon",
            "tue" | "화" | "화요일" => "tue",
            "wed" | "수" | "수요일" => "wed",
            "thu" | "목" | "목요일" => "thu",
            "fri" | "금" | "금요일" => "fri",
            "sat" | "토" | "토요일" => "sat",
            "sun" | "일" | "일요일" => "sun",
            other => {
                return Err(CoreError::InvalidState(format!(
                    "알 수 없는 요일 값입니다('{other}'). daily, weekdays, weekends 또는 mon,tue,wed,thu,fri,sat,sun을 사용해 주세요."
                )));
            }
        };
        if !picked.contains(&mapped) {
            picked.push(mapped);
        }
    }
    if picked.is_empty() {
        return Ok("daily".to_string());
    }
    picked.sort_by_key(|d| {
        valid_order
            .iter()
            .position(|x| x == d)
            .unwrap_or(valid_order.len())
    });
    if picked.len() == 7 {
        return Ok("daily".to_string());
    }
    if picked == ["mon", "tue", "wed", "thu", "fri"] {
        return Ok("weekdays".to_string());
    }
    if picked == ["sat", "sun"] {
        return Ok("weekends".to_string());
    }
    Ok(picked.join(","))
}

pub fn schedule_days_label_ko(days: &str) -> String {
    match days.trim() {
        "daily" | "" => "매일".to_string(),
        "weekdays" => "평일(월~금)".to_string(),
        "weekends" => "주말(토·일)".to_string(),
        other => {
            let names: Vec<&str> = other
                .split(',')
                .filter_map(|d| match d.trim() {
                    "mon" => Some("월"),
                    "tue" => Some("화"),
                    "wed" => Some("수"),
                    "thu" => Some("목"),
                    "fri" => Some("금"),
                    "sat" => Some("토"),
                    "sun" => Some("일"),
                    _ => None,
                })
                .collect();
            if names.is_empty() {
                "매일".to_string()
            } else {
                format!("매주 {}", names.join("·"))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KstTimeParts {
    pub date_str: String,
    pub hhmm: String,
    pub weekday: &'static str,
    pub slot_key: String,
}

/// Converts a Unix timestamp (seconds) into KST (UTC+9) date, weekday, and `HH:MM`.
pub fn kst_parts_from_unix_secs(unix_secs: i64) -> KstTimeParts {
    let kst = unix_secs + KST_OFFSET_SECS;
    let days_since_epoch = kst.div_euclid(86_400);
    let secs_of_day = kst.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;

    // Civil date from days since 1970-01-01 (Howard Hinnant algorithm).
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    // 1970-01-01 was Thursday (index 3 when Mon=0..Sun=6).
    let wd_idx = (days_since_epoch + 3).rem_euclid(7);
    let weekday = match wd_idx {
        0 => "mon",
        1 => "tue",
        2 => "wed",
        3 => "thu",
        4 => "fri",
        5 => "sat",
        _ => "sun",
    };
    let date_str = format!("{year:04}-{m:02}-{d:02}");
    let hhmm = format!("{hour:02}:{minute:02}");
    let slot_key = format!("{date_str} {hhmm}");
    KstTimeParts {
        date_str,
        hhmm,
        weekday,
        slot_key,
    }
}

pub fn kst_now_parts() -> KstTimeParts {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    kst_parts_from_unix_secs(secs)
}

pub fn scheduled_on(days: &str, weekday: &str) -> bool {
    match days.trim() {
        "daily" | "" => true,
        "weekdays" => matches!(weekday, "mon" | "tue" | "wed" | "thu" | "fri"),
        "weekends" => matches!(weekday, "sat" | "sun"),
        other => other.split(',').any(|d| d.trim() == weekday),
    }
}

pub fn routine_matches_slot(routine: &RoutineRecord, now: &KstTimeParts) -> bool {
    if !routine.enabled {
        return false;
    }
    if routine.schedule_time.trim() != now.hhmm {
        return false;
    }
    if routine.last_run_slot.as_deref() == Some(now.slot_key.as_str()) {
        return false;
    }
    scheduled_on(&routine.schedule_days, now.weekday)
}

fn kst_secs_of_day_from_unix_secs(unix_secs: i64) -> i64 {
    (unix_secs + KST_OFFSET_SECS).rem_euclid(86_400)
}

fn schedule_time_secs(hhmm: &str) -> Option<i64> {
    let (h_str, m_str) = hhmm.trim().split_once(':')?;
    let hour: i64 = h_str.trim().parse().ok()?;
    let minute: i64 = m_str.trim().parse().ok()?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) {
        return None;
    }
    Some(hour * 3600 + minute * 60)
}

fn parse_micros_to_unix_secs(raw: &str) -> Option<i64> {
    raw.trim()
        .parse::<i64>()
        .ok()
        .map(|us| us.div_euclid(1_000_000))
}

fn summarize_routine_report(report_text: &str) -> Option<String> {
    let first_line = report_text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let clipped: String = first_line.chars().take(140).collect();
    if clipped.is_empty() {
        None
    } else {
        Some(clipped)
    }
}

fn row_to_routine(row: &rusqlite::Row<'_>) -> rusqlite::Result<RoutineRecord> {
    Ok(RoutineRecord {
        id: row.get(0)?,
        title: row.get(1)?,
        employee_id: row.get(2)?,
        project_id: row.get(3)?,
        prompt: row.get(4)?,
        schedule_time: row.get(5)?,
        schedule_days: row.get(6)?,
        notify_telegram: row.get::<_, i64>(7)? != 0,
        enabled: row.get::<_, i64>(8)? != 0,
        execution_mode: ROUTINE_EXEC_MODE_READ_ONLY.to_string(),
        last_run_slot: row.get(9)?,
        last_run_at: row.get(10)?,
        last_status: row.get(11)?,
        last_report: row.get(12)?,
        created_by: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

impl Ledger {
    pub fn get_routine_execution_mode(&self, routine_id: &str) -> String {
        self.get_runtime_setting(&routine_execution_mode_key(routine_id))
            .ok()
            .flatten()
            .and_then(|v| normalize_routine_execution_mode(&v).ok())
            .unwrap_or_else(default_routine_execution_mode)
    }

    pub fn set_routine_execution_mode(
        &mut self,
        routine_id: &str,
        mode: &str,
    ) -> CoreResult<String> {
        let normalized = normalize_routine_execution_mode(mode)?;
        self.set_runtime_setting(&routine_execution_mode_key(routine_id), &normalized)?;
        Ok(normalized)
    }

    pub fn list_routines(&self) -> CoreResult<Vec<RoutineRecord>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, title, employee_id, project_id, prompt, schedule_time, schedule_days,
                    notify_telegram, enabled, last_run_slot, last_run_at, last_status, last_report,
                    created_by, created_at, updated_at
             FROM routines
             ORDER BY enabled DESC, schedule_time ASC, created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_routine)?;
        let mut list = rows.collect::<Result<Vec<_>, _>>()?;
        for rec in &mut list {
            rec.execution_mode = self.get_routine_execution_mode(&rec.id);
        }
        Ok(list)
    }

    pub fn get_routine(&self, id: &str) -> CoreResult<Option<RoutineRecord>> {
        let mut found = self
            .conn()
            .query_row(
                "SELECT id, title, employee_id, project_id, prompt, schedule_time, schedule_days,
                        notify_telegram, enabled, last_run_slot, last_run_at, last_status, last_report,
                        created_by, created_at, updated_at
                 FROM routines
                 WHERE id = ?1",
                [id],
                row_to_routine,
            )
            .optional()?;
        if let Some(ref mut rec) = found {
            rec.execution_mode = self.get_routine_execution_mode(&rec.id);
        }
        Ok(found)
    }

    pub(crate) fn is_employee_archived(&self, employee_id: &str) -> CoreResult<bool> {
        let archived: Option<Option<String>> = self
            .conn()
            .query_row(
                "SELECT archived_at FROM employees WHERE id = ?1",
                [employee_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(matches!(archived, Some(Some(_))))
    }

    fn validate_selectable_routine_employee(
        &self,
        employee: &crate::core::EmployeeRecord,
    ) -> CoreResult<()> {
        if self.is_employee_archived(&employee.id)? {
            return Err(CoreError::InvalidState(format!(
                "숨김(삭제) 처리된 직원 '{}'({})은 루틴 담당자로 배정할 수 없습니다. 활성 직원을 선택해 주세요.",
                employee.display_name, employee.id
            )));
        }
        if is_ghost_or_inactive_routine_employee(employee) {
            return Err(CoreError::InvalidState(format!(
                "비활성·유령 직원 '{}'({})은 루틴 담당자로 배정할 수 없습니다. 활성 직원을 선택해 주세요.",
                employee.display_name, employee.id
            )));
        }
        Ok(())
    }

    pub fn create_routine(&mut self, input: RoutineCreateInput) -> CoreResult<RoutineRecord> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(CoreError::InvalidState(
                "루틴 이름을 입력해 주세요.".to_string(),
            ));
        }
        let prompt = input.prompt.trim();
        if prompt.is_empty() {
            return Err(CoreError::InvalidState(
                "루틴에서 수행할 할 일 요청을 입력해 주세요.".to_string(),
            ));
        }
        let employee_id = input.employee_id.trim();
        let employee = self
            .get_employee(employee_id)?
            .ok_or_else(|| CoreError::NotFound(format!("employee {employee_id}")))?;
        self.validate_selectable_routine_employee(&employee)?;
        let project_id = input
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
            .map(str::to_string);
        if let Some(pid) = project_id.as_deref() {
            if self.get_project(pid)?.is_none() {
                return Err(CoreError::NotFound(format!("project {pid}")));
            }
        }
        let schedule_time = normalize_schedule_time(&input.schedule_time)?;
        let schedule_days = normalize_schedule_days(&input.schedule_days)?;
        let execution_mode = normalize_routine_execution_mode(&input.execution_mode)?;
        if execution_mode == ROUTINE_EXEC_MODE_ASIDE {
            validate_aside_routine_employee(&employee)?;
        }
        let created_by = if input.created_by.trim().is_empty() {
            "ceo"
        } else {
            input.created_by.trim()
        };
        let id = Uuid::new_v4().to_string();
        let ts = now_micros_string();
        let title_clipped: String = title.chars().take(80).collect();
        let prompt_clipped: String = prompt.chars().take(2000).collect();

        self.conn().execute(
            "INSERT INTO routines (
                id, title, employee_id, project_id, prompt, schedule_time, schedule_days,
                notify_telegram, enabled, created_by, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id,
                title_clipped,
                employee_id,
                project_id,
                prompt_clipped,
                schedule_time,
                schedule_days,
                i64::from(input.notify_telegram),
                i64::from(input.enabled),
                created_by,
                ts,
                ts,
            ],
        )?;
        self.set_routine_execution_mode(&id, &execution_mode)?;
        self.get_routine(&id)?
            .ok_or_else(|| CoreError::NotFound(format!("routine {id}")))
    }

    pub fn update_routine(
        &mut self,
        id: &str,
        input: RoutineUpdateInput,
    ) -> CoreResult<RoutineRecord> {
        let existing = self
            .get_routine(id)?
            .ok_or_else(|| CoreError::NotFound(format!("routine {id}")))?;
        let title = match input.title {
            Some(v) => {
                let t = v.trim();
                if t.is_empty() {
                    return Err(CoreError::InvalidState(
                        "루틴 이름은 비워둘 수 없습니다.".to_string(),
                    ));
                }
                t.chars().take(80).collect()
            }
            None => existing.title,
        };
        let employee_changed = input
            .employee_id
            .as_deref()
            .map(str::trim)
            .is_some_and(|emp| !emp.eq_ignore_ascii_case(&existing.employee_id));
        let employee_id = match input.employee_id {
            Some(v) => {
                let emp = v.trim().to_string();
                let emp_rec = self
                    .get_employee(&emp)?
                    .ok_or_else(|| CoreError::NotFound(format!("employee {emp}")))?;
                if employee_changed {
                    self.validate_selectable_routine_employee(&emp_rec)?;
                }
                emp
            }
            None => existing.employee_id.clone(),
        };
        let project_id = match input.project_id {
            Some(opt) => {
                let cleaned = opt
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
                    .map(str::to_string);
                if let Some(pid) = cleaned.as_deref() {
                    if self.get_project(pid)?.is_none() {
                        return Err(CoreError::NotFound(format!("project {pid}")));
                    }
                }
                cleaned
            }
            None => existing.project_id,
        };
        let prompt = match input.prompt {
            Some(v) => {
                let p = v.trim();
                if p.is_empty() {
                    return Err(CoreError::InvalidState(
                        "할 일 요청은 비워둘 수 없습니다.".to_string(),
                    ));
                }
                p.chars().take(2000).collect()
            }
            None => existing.prompt,
        };
        let schedule_time = match input.schedule_time {
            Some(v) => normalize_schedule_time(&v)?,
            None => existing.schedule_time,
        };
        let schedule_days = match input.schedule_days {
            Some(v) => normalize_schedule_days(&v)?,
            None => existing.schedule_days,
        };
        let notify_telegram = input.notify_telegram.unwrap_or(existing.notify_telegram);
        let enabled = input.enabled.unwrap_or(existing.enabled);
        let re_enabling = !existing.enabled && enabled;
        let next_execution_mode = match input.execution_mode {
            Some(v) => Some(normalize_routine_execution_mode(&v)?),
            None => None,
        };
        let effective_mode = next_execution_mode
            .as_deref()
            .unwrap_or(existing.execution_mode.as_str());
        let switching_to_aside = existing.execution_mode != ROUTINE_EXEC_MODE_ASIDE
            && effective_mode == ROUTINE_EXEC_MODE_ASIDE;

        if re_enabling {
            let emp_rec = self
                .get_employee(&employee_id)?
                .ok_or_else(|| CoreError::NotFound(format!("employee {employee_id}")))?;
            self.validate_selectable_routine_employee(&emp_rec)?;
        }
        // Allow pausing (`enabled == false`) or editing paused legacy/downgraded Aside routines
        // without changing employee/mode, while still enforcing Aside provider validation when
        // enabled, re-enabling, changing employee, or switching into Aside mode.
        if effective_mode == ROUTINE_EXEC_MODE_ASIDE
            && (enabled || employee_changed || switching_to_aside)
        {
            let emp_rec = self
                .get_employee(&employee_id)?
                .ok_or_else(|| CoreError::NotFound(format!("employee {employee_id}")))?;
            validate_aside_routine_employee(&emp_rec)?;
        }
        let ts = now_micros_string();

        self.conn().execute(
            "UPDATE routines
             SET title = ?1, employee_id = ?2, project_id = ?3, prompt = ?4,
                 schedule_time = ?5, schedule_days = ?6, notify_telegram = ?7,
                 enabled = ?8, updated_at = ?9
             WHERE id = ?10",
            params![
                title,
                employee_id,
                project_id,
                prompt,
                schedule_time,
                schedule_days,
                i64::from(notify_telegram),
                i64::from(enabled),
                ts,
                id,
            ],
        )?;
        if let Some(mode) = next_execution_mode {
            self.set_routine_execution_mode(id, &mode)?;
        }
        self.get_routine(id)?
            .ok_or_else(|| CoreError::NotFound(format!("routine {id}")))
    }

    pub fn delete_routine(&mut self, id: &str) -> CoreResult<bool> {
        let changed = self
            .conn()
            .execute("DELETE FROM routines WHERE id = ?1", [id])?;
        Ok(changed > 0)
    }

    pub fn list_elvin_dispatch_rules(&self) -> CoreResult<Vec<ElvinDispatchRuleRecord>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, title, rule_text, enabled, created_by, created_at, updated_at
             FROM elvin_dispatch_rules
             ORDER BY enabled DESC, created_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ElvinDispatchRuleRecord {
                id: row.get(0)?,
                title: row.get(1)?,
                rule_text: row.get(2)?,
                enabled: row.get::<_, i64>(3)? != 0,
                created_by: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_elvin_dispatch_rule(&self, id: &str) -> CoreResult<Option<ElvinDispatchRuleRecord>> {
        self.conn()
            .query_row(
                "SELECT id, title, rule_text, enabled, created_by, created_at, updated_at
                 FROM elvin_dispatch_rules
                 WHERE id = ?1",
                [id],
                |row| {
                    Ok(ElvinDispatchRuleRecord {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        rule_text: row.get(2)?,
                        enabled: row.get::<_, i64>(3)? != 0,
                        created_by: row.get(4)?,
                        created_at: row.get(5)?,
                        updated_at: row.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn create_elvin_dispatch_rule(
        &mut self,
        input: ElvinRuleCreateInput,
    ) -> CoreResult<ElvinDispatchRuleRecord> {
        let rule_text = input.rule_text.trim();
        if rule_text.is_empty() {
            return Err(CoreError::InvalidState(
                "기억할 규칙 내용을 입력해 주세요.".to_string(),
            ));
        }
        let title_raw = input.title.trim();
        let title: String = if title_raw.is_empty() {
            rule_text.chars().take(40).collect()
        } else {
            title_raw.chars().take(80).collect()
        };
        let rule_clipped: String = rule_text.chars().take(1200).collect();
        let created_by = if input.created_by.trim().is_empty() {
            "ceo"
        } else {
            input.created_by.trim()
        };
        let id = Uuid::new_v4().to_string();
        let ts = now_micros_string();
        self.conn().execute(
            "INSERT INTO elvin_dispatch_rules (id, title, rule_text, enabled, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, title, rule_clipped, i64::from(input.enabled), created_by, ts, ts],
        )?;
        self.get_elvin_dispatch_rule(&id)?
            .ok_or_else(|| CoreError::NotFound(format!("elvin_dispatch_rule {id}")))
    }

    pub fn update_elvin_dispatch_rule(
        &mut self,
        id: &str,
        input: ElvinRuleUpdateInput,
    ) -> CoreResult<ElvinDispatchRuleRecord> {
        let existing = self
            .get_elvin_dispatch_rule(id)?
            .ok_or_else(|| CoreError::NotFound(format!("elvin_dispatch_rule {id}")))?;
        let title = match input.title {
            Some(v) => {
                let t = v.trim();
                if t.is_empty() {
                    return Err(CoreError::InvalidState(
                        "규칙 제목은 비워둘 수 없습니다.".to_string(),
                    ));
                }
                t.chars().take(80).collect()
            }
            None => existing.title,
        };
        let rule_text = match input.rule_text {
            Some(v) => {
                let r = v.trim();
                if r.is_empty() {
                    return Err(CoreError::InvalidState(
                        "규칙 내용은 비워둘 수 없습니다.".to_string(),
                    ));
                }
                r.chars().take(1200).collect()
            }
            None => existing.rule_text,
        };
        let enabled = input.enabled.unwrap_or(existing.enabled);
        let ts = now_micros_string();
        self.conn().execute(
            "UPDATE elvin_dispatch_rules
             SET title = ?1, rule_text = ?2, enabled = ?3, updated_at = ?4
             WHERE id = ?5",
            params![title, rule_text, i64::from(enabled), ts, id],
        )?;
        self.get_elvin_dispatch_rule(id)?
            .ok_or_else(|| CoreError::NotFound(format!("elvin_dispatch_rule {id}")))
    }

    pub fn delete_elvin_dispatch_rule(&mut self, id: &str) -> CoreResult<bool> {
        let changed = self
            .conn()
            .execute("DELETE FROM elvin_dispatch_rules WHERE id = ?1", [id])?;
        Ok(changed > 0)
    }

    /// Formats enabled CEO dispatch rules for injection into Elvin's direct chat & auto-dispatch prompts.
    pub fn format_active_elvin_rules_prompt_block(&self) -> String {
        let rules = self.list_elvin_dispatch_rules().unwrap_or_default();
        let active: Vec<String> = rules
            .into_iter()
            .filter(|r| r.enabled)
            .take(25)
            .map(|r| format!("- [{}] {}", r.title, r.rule_text))
            .collect();
        if active.is_empty() {
            "(등록된 영구 규칙 없음)".to_string()
        } else {
            active.join("\n")
        }
    }

    pub fn list_recent_routine_runs(&self, limit: usize) -> CoreResult<Vec<RoutineRunRecord>> {
        let capped = limit.clamp(1, 100) as i64;
        let mut stmt = self.conn().prepare(
            "SELECT rr.id, rr.routine_id, COALESCE(r.title, '(삭제된 루틴)'), rr.employee_id,
                    rr.project_id, rr.trigger_kind, rr.status, rr.report_text,
                    rr.provider_id, rr.model_id, rr.started_at, rr.finished_at
             FROM routine_runs rr
             LEFT JOIN routines r ON r.id = rr.routine_id
             ORDER BY rr.finished_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map([capped], |row| {
            Ok(RoutineRunRecord {
                id: row.get(0)?,
                routine_id: row.get(1)?,
                routine_title: row.get(2)?,
                employee_id: row.get(3)?,
                project_id: row.get(4)?,
                trigger_kind: row.get(5)?,
                status: row.get(6)?,
                report_text: row.get(7)?,
                provider_id: row.get(8)?,
                model_id: row.get(9)?,
                started_at: row.get(10)?,
                finished_at: row.get(11)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Atomically claims a scheduled slot for a routine so it runs at most once per minute slot.
    fn claim_routine_slot(&mut self, routine_id: &str, slot_key: &str) -> CoreResult<bool> {
        let ts = now_micros_string();
        let changed = self.conn().execute(
            "UPDATE routines
             SET last_run_slot = ?1, updated_at = ?2
             WHERE id = ?3 AND enabled = 1 AND (last_run_slot IS NULL OR last_run_slot <> ?1)",
            params![slot_key, ts, routine_id],
        )?;
        Ok(changed > 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn persist_routine_run(
        &mut self,
        routine: &RoutineRecord,
        trigger_kind: &str,
        status: &str,
        raw_report: &str,
        provider_id: &str,
        model_id: &str,
        started_at: &str,
    ) -> CoreResult<RoutineRunRecord> {
        let safe_report = redact_multiline_reply_pub(raw_report, 3500);
        let finished_at = now_micros_string();
        let run_id = Uuid::new_v4().to_string();
        let kind_norm = if matches!(trigger_kind, "schedule" | "scheduled") {
            "schedule"
        } else {
            "manual"
        };

        self.conn().execute(
            "INSERT INTO routine_runs (
                id, routine_id, employee_id, project_id, trigger_kind, status,
                report_text, provider_id, model_id, started_at, finished_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                run_id,
                routine.id,
                routine.employee_id,
                routine.project_id,
                kind_norm,
                status,
                safe_report,
                provider_id,
                model_id,
                started_at,
                finished_at,
            ],
        )?;
        self.conn().execute(
            "UPDATE routines
             SET last_run_at = ?1, last_status = ?2, last_report = ?3, updated_at = ?1
             WHERE id = ?4",
            params![finished_at, status, safe_report, routine.id],
        )?;

        if status == "failed" && kind_norm == "schedule" && !cfg!(test) {
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64;
            let _ = self.sweep_routine_alerts_from_env(now_secs);
        }

        Ok(RoutineRunRecord {
            id: run_id,
            routine_id: routine.id.clone(),
            routine_title: routine.title.clone(),
            employee_id: routine.employee_id.clone(),
            project_id: routine.project_id.clone(),
            trigger_kind: kind_norm.to_string(),
            status: status.to_string(),
            report_text: safe_report,
            provider_id: provider_id.to_string(),
            model_id: model_id.to_string(),
            started_at: started_at.to_string(),
            finished_at,
        })
    }

    /// Executes a routine (read-only analysis/reporting or Aside browser mode), persists the report,
    /// and triggers failure alerts cleanly when execution-time employee/provider checks block a run.
    pub fn execute_routine(
        &mut self,
        routine_id: &str,
        trigger_kind: &str,
    ) -> CoreResult<RoutineRunRecord> {
        let routine = self
            .get_routine(routine_id)?
            .ok_or_else(|| CoreError::NotFound(format!("routine {routine_id}")))?;
        let started_at = now_micros_string();
        let is_scheduled = trigger_kind == "schedule";
        let employee = match self.get_employee(&routine.employee_id)? {
            Some(emp) => emp,
            None => {
                if is_scheduled {
                    let err_msg = format!(
                        "루틴 담당 직원('{}')을 찾을 수 없어 실행을 차단했습니다. 활성 직원으로 변경해 주세요.",
                        routine.employee_id
                    );
                    let failed_run = self.persist_routine_run(
                        &routine,
                        trigger_kind,
                        "failed",
                        &err_msg,
                        "",
                        "",
                        &started_at,
                    )?;
                    return Ok(failed_run);
                }
                return Err(CoreError::NotFound(format!(
                    "employee {}",
                    routine.employee_id
                )));
            }
        };

        // Re-validate archived/ghost/inactive status at execution time so retired or hidden
        // employees can never keep running scheduled or manual routines. Only scheduled runs
        // persist a failed run record; blocked manual runs return an error directly without
        // polluting routine_runs or triggering Telegram failure alerts.
        if let Err(err) = self.validate_selectable_routine_employee(&employee) {
            if is_scheduled {
                let failed_run = self.persist_routine_run(
                    &routine,
                    trigger_kind,
                    "failed",
                    &format!("루틴 실행이 차단되었습니다: {err}"),
                    &employee.default_provider,
                    &employee.default_model_id,
                    &started_at,
                )?;
                return Ok(failed_run);
            }
            return Err(err);
        }

        let is_aside_mode = routine.execution_mode == ROUTINE_EXEC_MODE_ASIDE;
        if is_aside_mode {
            if let Err(err) = validate_aside_routine_employee(&employee) {
                if is_scheduled {
                    let failed_run = self.persist_routine_run(
                        &routine,
                        trigger_kind,
                        "failed",
                        &format!("루틴 실행이 차단되었습니다: {err}"),
                        &employee.default_provider,
                        &employee.default_model_id,
                        &started_at,
                    )?;
                    return Ok(failed_run);
                }
                return Err(err);
            }
        }

        let now_kst = kst_now_parts();

        let provider_id = employee.default_provider.clone();
        let model_id = employee.default_model_id.clone();
        let effort = if is_aside_mode
            && employee
                .default_reasoning_effort
                .eq_ignore_ascii_case("high")
        {
            "medium".to_string()
        } else {
            employee.default_reasoning_effort.clone()
        };

        let context_block = self.build_routine_readonly_context(&routine, &now_kst);
        let project_label = routine
            .project_id
            .as_deref()
            .and_then(|pid| self.get_project(pid).ok().flatten().map(|p| p.name))
            .unwrap_or_else(|| "지휘소 전체".to_string());
        let system_prompt = if is_aside_mode {
            build_routine_aside_system_prompt(&employee.display_name, &employee.id)
        } else {
            format!(
                "당신은 조사병단 V2 소속 대원 '{}'(id: {})입니다.\n\
                 지금은 정기 분석·보고 루틴(읽기 전용)을 실행 중입니다.\n\
                 규칙:\n\
                 1. 절대로 파일을 수정하거나, 명령을 실행하거나, 외부에 발송하지 마세요.\n\
                 2. 아래 [실시간 현장 자료]에 있는 사실만 바탕으로, 비개발자인 대표님이 30초 안에 읽고 바로 판단할 수 있게 쉬운 한국어로 보고서를 작성하세요.\n\
                 3. 보고서 형식:\n\
                    - 한 줄 요약\n\
                    - 핵심 발견·현황 (3~5줄)\n\
                    - 주의할 점 / 대표님께 제안 (없으면 '특이사항 없음')\n\
                 4. 없는 사실은 추측하지 말고, `<｜DSML｜...>`, `<tool_call>`, `<think>` 같은 내부 태그는 절대 출력하지 마세요.",
                employee.display_name, employee.id
            )
        };
        let user_prompt = format!(
            "[루틴 정보]\n\
             - 이름: {}\n\
             - 실행 모드: {}\n\
             - 시각(KST): {} ({})\n\
             - 담당 대원: {}\n\
             - 대상: {}\n\n\
             [대표님 요청]\n{}\n\n\
             [실시간 현장 자료]\n{}",
            routine.title,
            if is_aside_mode {
                "Aside 브라우저 실행 (순차 대기줄 보호)"
            } else {
                "읽기 전용 분석·보고"
            },
            now_kst.slot_key,
            schedule_days_label_ko(&routine.schedule_days),
            employee.display_name,
            project_label,
            routine.prompt,
            context_block
        );

        let aside_guard = if is_aside_mode {
            autopilot::global_aside_queue().acquire(
                &format!("routine:{}", routine.id),
                Some(&employee.id),
                "routine_aside",
                |_| {},
            )
        } else {
            None
        };

        let mut req_meta = json!({
            "actor": employee.id,
            "channel": "routine",
            "routine_id": routine.id,
            "execution_mode": routine.execution_mode,
            "trigger_kind": trigger_kind,
            "reasoning_effort": effort,
        });
        if is_aside_mode {
            if let Some(obj) = req_meta.as_object_mut() {
                obj.insert("uses_aside".to_string(), json!(true));
                obj.insert(
                    crate::providers::cli_agents::ALLOW_EXTERNAL_TOOLS_METADATA_KEY.to_string(),
                    json!(true),
                );
            }
        }

        let adapter_res = resolve_provider_with_effort(&provider_id, &model_id, Some(&effort));
        let (status, raw_report) = match adapter_res {
            Ok(adapter) => {
                let req = ModelRequest {
                    provider_id: provider_id.clone(),
                    model_id: model_id.clone(),
                    system_prompt,
                    user_prompt,
                    frozen_packet_hash: hash_text(&format!(
                        "routine|{}|{}|{}",
                        routine.id, trigger_kind, started_at
                    )),
                    timeout_seconds: if is_aside_mode {
                        ROUTINE_ASIDE_TIMEOUT_SECS
                    } else {
                        ROUTINE_TIMEOUT_SECS
                    },
                    execution_mode: ExecutionMode::CouncilReview,
                    metadata: req_meta,
                };
                let resp = adapter.complete(&req);
                if resp.status == ModelResponseStatus::Succeeded && !resp.text.trim().is_empty() {
                    ("succeeded", strip_leaked_tool_markup(resp.text.trim()))
                } else {
                    let err = resp
                        .error_message
                        .as_deref()
                        .and_then(redact_diagnostic_text)
                        .unwrap_or_else(|| "AI 모델 응답을 받지 못했습니다.".to_string());
                    (
                        "failed",
                        format!("루틴 분석 중 AI 호출이 실패했습니다: {err}"),
                    )
                }
            }
            Err(err) => (
                "failed",
                format!(
                    "담당 대원({})의 AI 모델({provider_id}/{model_id})을 준비할 수 없습니다: {err}",
                    employee.display_name
                ),
            ),
        };
        drop(aside_guard);

        self.persist_routine_run(
            &routine,
            trigger_kind,
            status,
            &raw_report,
            &provider_id,
            &model_id,
            &started_at,
        )
    }

    fn build_routine_readonly_context(
        &self,
        routine: &RoutineRecord,
        now_kst: &KstTimeParts,
    ) -> String {
        let projects = self.list_projects().unwrap_or_default();
        let mut sections: Vec<String> = Vec::new();
        sections.push(format!(
            "기준 시각: {} ({})",
            now_kst.slot_key,
            schedule_days_label_ko(&routine.schedule_days)
        ));

        if let Some(pid) = routine.project_id.as_deref() {
            if let Some(proj) = projects.iter().find(|p| p.id == pid) {
                let goal = self
                    .get_active_goal(&proj.id)
                    .ok()
                    .map(|g| g.objective)
                    .unwrap_or_else(|| "-".to_string());
                sections.push(format!(
                    "[대상 프로젝트]\n- 이름: {} ({})\n- 목표: {}\n- 기준 브랜치: {}",
                    proj.name, proj.id, goal, proj.base_branch
                ));
                let repo = PathBuf::from(&proj.repository_root);
                if repo.is_dir() {
                    if let Ok(entries) = std::fs::read_dir(&repo) {
                        let mut names: Vec<String> = entries
                            .flatten()
                            .filter_map(|e| {
                                let n = e.file_name().to_string_lossy().to_string();
                                if n == ".git" || n == "node_modules" || n == "target" {
                                    return None;
                                }
                                Some(if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                                    format!("{n}/")
                                } else {
                                    n
                                })
                            })
                            .collect();
                        names.sort();
                        names.truncate(30);
                        if !names.is_empty() {
                            sections.push(format!("[프로젝트 폴더 구조]\n{}", names.join(", ")));
                        }
                    }
                    if let Ok(out) = std::process::Command::new("git")
                        .arg("-C")
                        .arg(&repo)
                        .args(["log", "-n", "5", "--oneline"])
                        .output()
                    {
                        if out.status.success() {
                            let log = String::from_utf8_lossy(&out.stdout).trim().to_string();
                            if !log.is_empty() {
                                sections.push(format!("[최근 커밋 5건]\n{log}"));
                            }
                        }
                    }
                }
                if let Ok(Some(guide)) = self.get_project_worker_guide(&proj.id) {
                    let gtext: String = guide.guide_text.trim().chars().take(2000).collect();
                    if !gtext.is_empty() {
                        sections.push(format!(
                            "[프로젝트 지켜야 할 것 · 기억해야 할 것 · 하지 말아야 할 것]\n{gtext}"
                        ));
                    }
                }
                if let Ok(Some(receipt)) = self.latest_finished_run_receipt_for_project(&proj.id) {
                    sections.push(format!("[최근 작업 영수증]\n{}", receipt.lines.join("\n")));
                }
            }
        } else {
            let proj_lines: Vec<String> = projects
                .iter()
                .take(15)
                .map(|p| {
                    let goal = self
                        .get_active_goal(&p.id)
                        .ok()
                        .map(|g| g.objective.chars().take(80).collect::<String>())
                        .unwrap_or_else(|| "-".to_string());
                    let receipt = self
                        .latest_finished_run_receipt_for_project(&p.id)
                        .ok()
                        .flatten()
                        .map(|r| format!(" | 최근: {}", r.line1_what))
                        .unwrap_or_default();
                    format!("- {} ({}): {}{}", p.name, p.id, goal, receipt)
                })
                .collect();
            sections.push(format!(
                "[전체 프로젝트 현황 ({}개)]\n{}",
                projects.len(),
                if proj_lines.is_empty() {
                    "(없음)".to_string()
                } else {
                    proj_lines.join("\n")
                }
            ));
            let guide_notes: Vec<String> = projects
                .iter()
                .take(15)
                .filter_map(|p| {
                    let g = self.get_project_worker_guide(&p.id).ok().flatten()?;
                    let trimmed = g.guide_text.trim();
                    if trimmed.is_empty() {
                        return None;
                    }
                    let short: String = trimmed.chars().take(320).collect();
                    Some(format!("- [{}]\n{}", p.name, short))
                })
                .collect();
            if !guide_notes.is_empty() {
                sections.push(format!(
                    "[프로젝트별 지켜야 할 것 · 기억 · 금지]\n{}",
                    guide_notes.join("\n")
                ));
            }
        }

        // Recent tasks & autopilot stops
        let autopilot_map: std::collections::HashMap<String, autopilot::TaskProgress> =
            autopilot::latest_by_task(self)
                .unwrap_or_default()
                .into_iter()
                .map(|p| (p.task_id.clone(), p))
                .collect();
        let sql = if routine.project_id.is_some() {
            "SELECT id, project_id, title, state FROM tasks WHERE project_id = ?1 ORDER BY updated_at DESC LIMIT 8"
        } else {
            "SELECT id, project_id, title, state FROM tasks ORDER BY updated_at DESC LIMIT 10"
        };
        if let Ok(mut stmt) = self.conn().prepare(sql) {
            let map_task = |r: &rusqlite::Row<'_>| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            };
            let rows_vec: Vec<(String, String, String, String)> =
                if let Some(pid) = routine.project_id.as_deref() {
                    stmt.query_map([pid], map_task)
                        .ok()
                        .map(|rows| rows.flatten().collect())
                        .unwrap_or_default()
                } else {
                    stmt.query_map([], map_task)
                        .ok()
                        .map(|rows| rows.flatten().collect())
                        .unwrap_or_default()
                };
            if !rows_vec.is_empty() {
                let mut tlines = Vec::new();
                for (tid, pid, title, state) in rows_vec {
                    let extra = autopilot_map
                        .get(&tid)
                        .and_then(|ap| {
                            ap.detail
                                .get("reason")
                                .or_else(|| ap.detail.get("failure_reason"))
                                .and_then(serde_json::Value::as_str)
                        })
                        .map(|r| {
                            let s: String = r.chars().take(100).collect();
                            format!(" (사유: {s})")
                        })
                        .unwrap_or_default();
                    tlines.push(format!("- [{pid}] {title} -> {state}{extra}"));
                }
                if !tlines.is_empty() {
                    sections.push(format!("[최근 과제 현황]\n{}", tlines.join("\n")));
                }
            }
        }

        // Pending merge queue items
        if let Ok(mut stmt) = self.conn().prepare(
            "SELECT project_id, branch_name, status FROM merge_queue WHERE status = 'queued' ORDER BY created_at DESC LIMIT 10",
        ) {
            if let Ok(rows) = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            }) {
                let mq: Vec<String> = rows
                    .flatten()
                    .filter(|(pid, _, _)| {
                        routine
                            .project_id
                            .as_deref()
                            .map(|target| target == pid)
                            .unwrap_or(true)
                    })
                    .map(|(pid, br, st)| format!("- [{pid}] {br} ({st})"))
                    .collect();
                if !mq.is_empty() {
                    sections.push(format!("[합병 대기열 ({}건)]\n{}", mq.len(), mq.join("\n")));
                }
            }
        }

        // Safe read-only file context if prompt mentions files/folders
        if let Some(file_ctx) = collect_direct_chat_file_context_pub(
            &projects,
            routine.project_id.as_deref(),
            &routine.prompt,
        ) {
            sections.push(file_ctx);
        }

        sections.join("\n\n")
    }

    /// Computes today's KST automation checklist board as a pure read-only view.
    pub fn today_automations(&self, now_unix_secs: i64) -> CoreResult<TodayAutomationBoard> {
        let now_kst = kst_parts_from_unix_secs(now_unix_secs);
        let now_secs_of_day = kst_secs_of_day_from_unix_secs(now_unix_secs);

        let mut stmt = self.conn().prepare(
            "SELECT id, title, employee_id, project_id, prompt, schedule_time, schedule_days,
                    notify_telegram, enabled, last_run_slot, last_run_at, last_status, last_report,
                    created_by, created_at, updated_at
             FROM routines
             WHERE enabled = 1
             ORDER BY schedule_time ASC, created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], row_to_routine)?;
        let mut routines: Vec<RoutineRecord> = rows
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|r| scheduled_on(&r.schedule_days, now_kst.weekday))
            .collect();
        for rec in &mut routines {
            rec.execution_mode = self.get_routine_execution_mode(&rec.id);
        }

        let employee_names: HashMap<String, String> = self
            .list_employees()?
            .into_iter()
            .map(|e| (e.id, e.display_name))
            .collect();
        let project_names: HashMap<String, String> = self
            .list_projects()?
            .into_iter()
            .map(|p| (p.id, p.name))
            .collect();

        let mut today_runs_by_routine: HashMap<String, (String, String, String, String)> =
            HashMap::new();
        {
            let mut run_stmt = self.conn().prepare(
                "SELECT id, routine_id, trigger_kind, status, report_text, started_at, finished_at
                 FROM routine_runs
                 ORDER BY finished_at DESC, id DESC",
            )?;
            let run_rows = run_stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                ))
            })?;
            for row in run_rows {
                let (
                    run_id,
                    routine_id,
                    trigger_kind,
                    status,
                    report_text,
                    started_at,
                    finished_at,
                ) = row?;
                if today_runs_by_routine.contains_key(&routine_id) {
                    continue;
                }
                let is_scheduled_run = matches!(trigger_kind.as_str(), "schedule" | "scheduled");
                // Manual test failures must never pollute today's scheduled automation board,
                // enqueue '[자동화 실패]' Telegram alerts, or pre-claim `routine_alerts`.
                if !is_scheduled_run && status != "succeeded" {
                    continue;
                }
                let Some(started_secs) = parse_micros_to_unix_secs(&started_at) else {
                    continue;
                };
                if kst_parts_from_unix_secs(started_secs).date_str == now_kst.date_str {
                    today_runs_by_routine
                        .insert(routine_id, (run_id, status, report_text, finished_at));
                }
            }
        }

        let mut items = Vec::with_capacity(routines.len());
        let mut total = 0usize;
        let mut done_count = 0usize;
        let mut running_count = 0usize;
        let mut pending_count = 0usize;
        let mut delayed_count = 0usize;
        let mut failed_count = 0usize;

        for (idx, routine) in routines.into_iter().enumerate() {
            let scheduled_secs = schedule_time_secs(&routine.schedule_time).unwrap_or(0);
            let expected_slot = format!("{} {}", now_kst.date_str, routine.schedule_time);
            let mut delayed_minutes = None;
            let mut last_run_id = None;
            let mut last_run_at = routine.last_run_at.clone();
            let mut last_status = routine.last_status.clone();
            let mut last_report_summary = None;

            let status = if let Some((run_id, run_status, report_text, finished_at)) =
                today_runs_by_routine.get(&routine.id)
            {
                last_run_id = Some(run_id.clone());
                last_run_at = Some(finished_at.clone());
                last_status = Some(run_status.clone());
                last_report_summary = summarize_routine_report(report_text);
                if run_status == "succeeded" {
                    "done"
                } else {
                    "failed"
                }
            } else if routine.last_run_slot.as_deref() == Some(expected_slot.as_str()) {
                let run_timeout = if routine.execution_mode == ROUTINE_EXEC_MODE_ASIDE {
                    ROUTINE_ASIDE_TIMEOUT_SECS as i64
                } else {
                    ROUTINE_TIMEOUT_SECS as i64
                };
                let stale_threshold = scheduled_secs + run_timeout + ROUTINE_RUN_GRACE_SECS;
                if now_secs_of_day >= stale_threshold {
                    delayed_minutes = Some(((now_secs_of_day - scheduled_secs) / 60).max(1));
                    "delayed"
                } else {
                    "running"
                }
            } else {
                let created_after_slot_today = parse_micros_to_unix_secs(&routine.created_at)
                    .map(|created_secs| {
                        kst_parts_from_unix_secs(created_secs).date_str == now_kst.date_str
                            && kst_secs_of_day_from_unix_secs(created_secs)
                                > scheduled_secs + ROUTINE_DELAY_GRACE_SECS
                    })
                    .unwrap_or(false);
                if created_after_slot_today {
                    "not_scheduled_today"
                } else if now_secs_of_day >= scheduled_secs + ROUTINE_DELAY_GRACE_SECS {
                    delayed_minutes = Some(((now_secs_of_day - scheduled_secs) / 60).max(1));
                    "delayed"
                } else {
                    "pending"
                }
            };

            if status != "not_scheduled_today" {
                total += 1;
            }
            match status {
                "done" => done_count += 1,
                "running" => running_count += 1,
                "pending" => pending_count += 1,
                "delayed" => delayed_count += 1,
                "failed" => failed_count += 1,
                _ => {}
            }

            let employee_name = employee_names
                .get(&routine.employee_id)
                .cloned()
                .unwrap_or_else(|| routine.employee_id.clone());
            let project_name = routine
                .project_id
                .as_deref()
                .and_then(|pid| project_names.get(pid).cloned())
                .unwrap_or_else(|| "지휘소 전체".to_string());

            items.push(TodayAutomationItem {
                order: idx + 1,
                routine_id: routine.id,
                title: routine.title,
                employee_id: routine.employee_id,
                employee_name,
                project_id: routine.project_id,
                project_name,
                schedule_time: routine.schedule_time,
                schedule_days: routine.schedule_days,
                notify_telegram: routine.notify_telegram,
                execution_mode: routine.execution_mode,
                status: status.to_string(),
                delayed_minutes,
                last_run_id,
                last_run_at,
                last_status,
                last_report_summary,
            });
        }

        Ok(TodayAutomationBoard {
            date_kst: now_kst.date_str,
            weekday: now_kst.weekday.to_string(),
            kst_now: now_kst.slot_key,
            total,
            done_count,
            running_count,
            pending_count,
            delayed_count,
            failed_count,
            alert_count: failed_count + delayed_count,
            items,
        })
    }

    pub fn today_automations_now(&self) -> CoreResult<TodayAutomationBoard> {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        self.today_automations(now_secs)
    }

    /// Deduplicates and emits failure/delay alerts for today's automations inside one transaction
    /// per `(routine_id, slot_date, kind)`. Successful or pending routines remain silent.
    pub fn sweep_routine_alerts_with_chats(
        &mut self,
        now_unix_secs: i64,
        chat_ids: &[String],
    ) -> CoreResult<usize> {
        let board = self.today_automations(now_unix_secs)?;
        let mut triggered = 0usize;

        for item in &board.items {
            if item.status != "failed" && item.status != "delayed" {
                continue;
            }
            let kind = item.status.as_str();
            let alert_id = new_id();
            let ts = now();
            let tx = self.immediate_transaction()?;
            let changed = tx.execute(
                "INSERT OR IGNORE INTO routine_alerts (id, routine_id, slot_date, kind, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![alert_id, item.routine_id, board.date_kst, kind, ts],
            )?;
            if changed == 0 {
                tx.commit()?;
                continue;
            }
            triggered += 1;

            append_event(
                &tx,
                "routine",
                &item.routine_id,
                None,
                None,
                "routine_alert_triggered",
                "v2-core",
                json!({
                    "alert_id": alert_id,
                    "routine_id": item.routine_id,
                    "title": item.title,
                    "slot_date": board.date_kst,
                    "schedule_time": item.schedule_time,
                    "kind": kind,
                    "delayed_minutes": item.delayed_minutes,
                    "last_run_id": item.last_run_id,
                }),
            )?;

            if item.notify_telegram && !chat_ids.is_empty() {
                let (header, detail) = if kind == "failed" {
                    let h = format!(
                        "[자동화 실패] {} {} ({} · {})",
                        item.schedule_time, item.title, item.employee_name, item.project_name
                    );
                    let d = item.last_report_summary.clone().unwrap_or_else(|| {
                        "실행 중 오류가 발생했습니다. 지휘소 '루틴' 탭에서 상세 보고와 재실행을 확인해 주세요."
                            .to_string()
                    });
                    (h, d)
                } else {
                    let h = format!(
                        "[자동화 지연] {} {} ({} · {})",
                        item.schedule_time, item.title, item.employee_name, item.project_name
                    );
                    let mins = item.delayed_minutes.unwrap_or(5);
                    let d = format!(
                        "예정 시각({})보다 {}분 이상 지연되어 아직 완료되지 않았습니다. 지휘소 '루틴' 탭에서 상태를 확인하거나 바로 실행할 수 있습니다.",
                        item.schedule_time, mins
                    );
                    (h, d)
                };
                let full_body = format!(
                    "{header}\n\n{detail}\n\n(상단 '루틴' 탭에서 상태를 확인하거나 다시 실행할 수 있습니다)"
                );
                let safe_body = redact_multiline_reply_pub(&full_body, 3800);
                let body_hash = hash_text(&safe_body);
                let summary =
                    redact_diagnostic_text(&header).unwrap_or_else(|| "routine_alert".into());
                let origin_message_id = format!(
                    "routine-alert:{}:{}:{kind}",
                    item.routine_id, board.date_kst
                );

                for raw_chat in chat_ids {
                    let chat_id = raw_chat.trim();
                    if chat_id.is_empty() {
                        continue;
                    }
                    let msg_id = new_id();
                    let outbox_id = new_id();
                    let request_hash = hash_text(&format!(
                        "telegram-routine-alert|{chat_id}|{}|{}|{kind}",
                        item.routine_id, board.date_kst
                    ));
                    tx.execute(
                        "INSERT INTO telegram_messages (
                            id, chat_id, origin_message_id, reply_target_message_id, actor,
                            project_id, command_name, raw_text_hash, redacted_summary,
                            request_hash, linked_task_id, status, created_at
                         ) VALUES (?, ?, ?, NULL, 'v2-core', ?, 'routine_alert', ?, ?, ?, NULL, 'processed', ?)",
                        params![
                            msg_id,
                            chat_id,
                            origin_message_id,
                            item.project_id,
                            body_hash,
                            summary,
                            request_hash,
                            ts,
                        ],
                    )?;
                    tx.execute(
                        "INSERT INTO telegram_outbox (
                            id, inbound_message_id, chat_id, reply_to_message_id, project_id,
                            body_text, body_hash, policy_state, status, approved_by, receipt_id,
                            created_at, updated_at
                         ) VALUES (?, ?, ?, '', ?, ?, ?, 'approval_pending', 'pending_approval', NULL, NULL, ?, ?)",
                        params![
                            outbox_id,
                            msg_id,
                            chat_id,
                            item.project_id,
                            safe_body,
                            body_hash,
                            ts,
                            ts,
                        ],
                    )?;
                    tx.execute(
                        "INSERT OR IGNORE INTO elvin_chat_messages (
                            id, source, role, body_text, project_id, linked_task_id, created_at
                         ) VALUES (?1, 'telegram', 'elvin', ?2, ?3, NULL, ?4)",
                        params![
                            format!("tg-routine-alert:{outbox_id}"),
                            safe_body,
                            item.project_id,
                            ts,
                        ],
                    )?;
                    append_event(
                        &tx,
                        "telegram_outbox",
                        &outbox_id,
                        None,
                        None,
                        "telegram_routine_alert_enqueued",
                        "v2-core",
                        json!({
                            "chat_id": chat_id,
                            "alert_id": alert_id,
                            "routine_id": item.routine_id,
                            "slot_date": board.date_kst,
                            "kind": kind,
                            "outbox_id": outbox_id,
                            "policy_state": "approval_pending",
                        }),
                    )?;
                }
            }
            tx.commit()?;
        }

        Ok(triggered)
    }

    pub fn sweep_routine_alerts_from_env(&mut self, now_unix_secs: i64) -> CoreResult<usize> {
        let tg_cfg = TelegramBotConfig::from_env();
        self.sweep_routine_alerts_with_chats(now_unix_secs, &tg_cfg.allowed_chat_ids)
    }
}

pub fn scheduler_enabled_from_env() -> bool {
    std::env::var("V2_ROUTINES_SCHEDULER")
        .map(|v| {
            !matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "off" | "no"
            )
        })
        .unwrap_or(true)
}

/// Starts the background KST routine scheduler thread (idempotent per process).
pub fn start_scheduler(db_path: PathBuf) {
    if SCHEDULER_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("v2-routine-scheduler".to_string())
        .spawn(move || loop {
            run_due_routines_once(&db_path);
            std::thread::sleep(Duration::from_secs(SCHEDULER_POLL_SECS));
        });
}

pub fn run_due_routines_once(db_path: &PathBuf) {
    let Ok(mut ledger) = Ledger::open(db_path) else {
        return;
    };
    let Ok(routines) = ledger.list_routines() else {
        return;
    };
    let now = kst_now_parts();
    let due_ids: Vec<String> = routines
        .into_iter()
        .filter(|r| routine_matches_slot(r, &now))
        .map(|r| r.id)
        .collect();
    for rid in due_ids {
        if ledger
            .claim_routine_slot(&rid, &now.slot_key)
            .unwrap_or(false)
        {
            let db_clone = db_path.clone();
            let _ = std::thread::Builder::new()
                .name(format!("v2-routine-{}", &rid[..rid.len().min(8)]))
                .spawn(move || {
                    if let Ok(mut worker_ledger) = Ledger::open(&db_clone) {
                        let _ = worker_ledger.execute_routine(&rid, "schedule");
                    }
                });
        }
    }
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let _ = ledger.sweep_routine_alerts_from_env(now_secs);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{EmployeeInput, ProjectInput};

    fn setup_ledger() -> Ledger {
        let mut ledger = Ledger::open_in_memory().expect("ledger");
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "connie".to_string(),
                display_name: "코니 스프링거".to_string(),
                default_provider: "fixture".to_string(),
                default_model_id: "fixture-model".to_string(),
                default_reasoning_effort: "standard".to_string(),
                capabilities: vec!["analysis".to_string()],
                availability: "available".to_string(),
            })
            .expect("seed");
        ledger
            .init_project(ProjectInput {
                project_id: Some("proj-1".to_string()),
                name: "국비실".to_string(),
                repository_root: ".".to_string(),
                base_branch: "main".to_string(),
                development_branch: "dev".to_string(),
                summary: "summary".to_string(),
                objective: "obj".to_string(),
                scope: vec![],
                prohibited_scope: vec![],
                constraints: vec![],
                acceptance: vec!["ok".to_string()],
            })
            .expect("proj");
        ledger
    }

    #[test]
    fn kst_time_and_schedule_matching_work_accurately() {
        // 2026-12-05 00:00:00 UTC == 2026-12-05 09:00 KST (Saturday)
        // Compute from known epoch: 2026-12-05 is 20427 days after 1970-01-01.
        // Verify with 1970-01-01 00:00 UTC -> 1970-01-01 09:00 KST (Thursday)
        let epoch_kst = kst_parts_from_unix_secs(0);
        assert_eq!(epoch_kst.date_str, "1970-01-01");
        assert_eq!(epoch_kst.hhmm, "09:00");
        assert_eq!(epoch_kst.weekday, "thu");
        assert_eq!(epoch_kst.slot_key, "1970-01-01 09:00");

        let r = RoutineRecord {
            id: "r1".into(),
            title: "아침 보고".into(),
            employee_id: "connie".into(),
            project_id: None,
            prompt: "요약".into(),
            schedule_time: "09:00".into(),
            schedule_days: "weekdays".into(),
            notify_telegram: true,
            enabled: true,
            execution_mode: ROUTINE_EXEC_MODE_READ_ONLY.into(),
            last_run_slot: None,
            last_run_at: None,
            last_status: None,
            last_report: None,
            created_by: "ceo".into(),
            created_at: "0".into(),
            updated_at: "0".into(),
        };
        assert!(routine_matches_slot(&r, &epoch_kst));

        let mut already_ran = r.clone();
        already_ran.last_run_slot = Some("1970-01-01 09:00".into());
        assert!(!routine_matches_slot(&already_ran, &epoch_kst));

        let mut weekend_only = r;
        weekend_only.schedule_days = "weekends".into();
        assert!(!routine_matches_slot(&weekend_only, &epoch_kst));
    }

    #[test]
    fn routine_crud_and_validation_round_trip() {
        let mut ledger = setup_ledger();
        assert_eq!(normalize_schedule_time("9:5").unwrap(), "09:05");
        assert!(normalize_schedule_time("25:00").is_err());
        assert_eq!(normalize_schedule_days("월,수,금").unwrap(), "mon,wed,fri");
        assert_eq!(normalize_schedule_days("평일").unwrap(), "weekdays");

        let created = ledger
            .create_routine(RoutineCreateInput {
                title: "매일 9시 국비실 점검".into(),
                employee_id: "connie".into(),
                project_id: Some("proj-1".into()),
                prompt: "어제 막힌 일과 최근 커밋을 정리해줘".into(),
                schedule_time: "9:00".into(),
                schedule_days: "평일".into(),
                notify_telegram: true,
                enabled: true,
                execution_mode: ROUTINE_EXEC_MODE_READ_ONLY.into(),
                created_by: "elvin".into(),
            })
            .expect("create");
        assert_eq!(created.schedule_time, "09:00");
        assert_eq!(created.schedule_days, "weekdays");

        let updated = ledger
            .update_routine(
                &created.id,
                RoutineUpdateInput {
                    schedule_time: Some("08:30".into()),
                    enabled: Some(false),
                    project_id: Some(None),
                    ..Default::default()
                },
            )
            .expect("update");
        assert_eq!(updated.schedule_time, "08:30");
        assert!(!updated.enabled);
        assert!(updated.project_id.is_none());

        assert!(ledger.delete_routine(&created.id).expect("delete"));
        assert!(ledger.list_routines().expect("list").is_empty());
    }

    fn seed_routine(
        ledger: &mut Ledger,
        title: &str,
        time: &str,
        days: &str,
        notify_telegram: bool,
        enabled: bool,
    ) -> RoutineRecord {
        let yesterday_us = (-86_400_i64 * 1_000_000).to_string();
        let rec = ledger
            .create_routine(RoutineCreateInput {
                title: title.into(),
                employee_id: "connie".into(),
                project_id: Some("proj-1".into()),
                prompt: "점검".into(),
                schedule_time: time.into(),
                schedule_days: days.into(),
                notify_telegram,
                enabled,
                execution_mode: ROUTINE_EXEC_MODE_READ_ONLY.into(),
                created_by: "ceo".into(),
            })
            .expect("create routine");
        ledger
            .conn()
            .execute(
                "UPDATE routines SET created_at = ?1 WHERE id = ?2",
                params![yesterday_us, rec.id],
            )
            .expect("backdate");
        rec
    }

    #[test]
    fn today_automations_computes_all_six_statuses_and_counts() {
        let mut ledger = setup_ledger();
        // 1970-01-01 10:00 KST (Thursday) -> unix_secs = 3600.
        let now_secs: i64 = 3600;
        let today_0805_us = (-3300_i64 * 1_000_000).to_string();
        let today_0835_us = (-1500_i64 * 1_000_000).to_string();
        let today_0950_us = (3000_i64 * 1_000_000).to_string();

        let r_done = seed_routine(&mut ledger, "완료 루틴", "08:00", "daily", true, true);
        let r_failed = seed_routine(&mut ledger, "실패 루틴", "08:30", "daily", true, true);
        let r_stale = seed_routine(&mut ledger, "중단 지연", "09:00", "weekdays", true, true);
        let r_delayed = seed_routine(&mut ledger, "미실행 지연", "09:30", "daily", true, true);
        let r_late_new = seed_routine(&mut ledger, "방금 등록", "09:40", "daily", true, true);
        ledger
            .conn()
            .execute(
                "UPDATE routines SET created_at = ?1 WHERE id = ?2",
                params![today_0950_us, r_late_new.id],
            )
            .expect("set late created_at");
        let r_running = seed_routine(&mut ledger, "실행 중", "09:59", "daily", true, true);
        let r_pending = seed_routine(&mut ledger, "대기 루틴", "11:00", "daily", true, true);
        let _r_weekend = seed_routine(&mut ledger, "주말 전용", "12:00", "weekends", true, true);
        let _r_disabled = seed_routine(&mut ledger, "비활성", "12:30", "daily", true, false);

        // Today succeeded run for r_done
        ledger
            .conn()
            .execute(
                "INSERT INTO routine_runs (
                    id, routine_id, employee_id, project_id, trigger_kind, status,
                    report_text, provider_id, model_id, started_at, finished_at
                 ) VALUES ('run-done', ?1, 'connie', 'proj-1', 'schedule', 'succeeded',
                           '정상 완료 보고\n세부 내용', 'fixture', 'fixture-model', ?2, ?2)",
                params![r_done.id, today_0805_us],
            )
            .expect("insert done run");

        // Today failed run for r_failed
        ledger
            .conn()
            .execute(
                "INSERT INTO routine_runs (
                    id, routine_id, employee_id, project_id, trigger_kind, status,
                    report_text, provider_id, model_id, started_at, finished_at
                 ) VALUES ('run-fail', ?1, 'connie', 'proj-1', 'schedule', 'failed',
                           'AI 응답 타임아웃 발생', 'fixture', 'fixture-model', ?2, ?2)",
                params![r_failed.id, today_0835_us],
            )
            .expect("insert failed run");

        // Stale claimed slot (> 180s elapsed) -> delayed
        ledger
            .claim_routine_slot(&r_stale.id, "1970-01-01 09:00")
            .expect("claim stale");

        // Freshly claimed slot (< 180s elapsed) -> running
        ledger
            .claim_routine_slot(&r_running.id, "1970-01-01 09:59")
            .expect("claim running");

        let board = ledger.today_automations(now_secs).expect("board");
        assert_eq!(board.date_kst, "1970-01-01");
        assert_eq!(board.weekday, "thu");
        assert_eq!(board.items.len(), 7);
        assert_eq!(board.total, 6);
        assert_eq!(board.done_count, 1);
        assert_eq!(board.failed_count, 1);
        assert_eq!(board.delayed_count, 2);
        assert_eq!(board.running_count, 1);
        assert_eq!(board.pending_count, 1);
        assert_eq!(board.alert_count, 3);

        let statuses: Vec<(&str, usize, &str)> = board
            .items
            .iter()
            .map(|i| (i.routine_id.as_str(), i.order, i.status.as_str()))
            .collect();
        assert_eq!(
            statuses,
            vec![
                (r_done.id.as_str(), 1, "done"),
                (r_failed.id.as_str(), 2, "failed"),
                (r_stale.id.as_str(), 3, "delayed"),
                (r_delayed.id.as_str(), 4, "delayed"),
                (r_late_new.id.as_str(), 5, "not_scheduled_today"),
                (r_running.id.as_str(), 6, "running"),
                (r_pending.id.as_str(), 7, "pending"),
            ]
        );
        assert_eq!(
            board.items[0].last_report_summary.as_deref(),
            Some("정상 완료 보고")
        );
        assert!(board.items[2].delayed_minutes.is_some());
        assert!(board.items[3].delayed_minutes.is_some());
    }

    #[test]
    fn sweep_routine_alerts_notifies_only_failed_and_delayed_and_deduplicates() {
        let mut ledger = setup_ledger();
        let now_secs: i64 = 3600; // 1970-01-01 10:00 KST
        let today_0805_us = (-3300_i64 * 1_000_000).to_string();
        let today_0835_us = (-1500_i64 * 1_000_000).to_string();

        let r_done = seed_routine(&mut ledger, "정상 완료", "08:00", "daily", true, true);
        let r_failed = seed_routine(&mut ledger, "실패 건", "08:30", "daily", true, true);
        let _r_delayed_tg = seed_routine(&mut ledger, "지연 알림", "09:00", "daily", true, true);
        let _r_delayed_off = seed_routine(&mut ledger, "지연 무음", "09:10", "daily", false, true);
        let _r_pending = seed_routine(&mut ledger, "대기 건", "11:00", "daily", true, true);

        ledger
            .conn()
            .execute(
                "INSERT INTO routine_runs (
                    id, routine_id, employee_id, project_id, trigger_kind, status,
                    report_text, provider_id, model_id, started_at, finished_at
                 ) VALUES ('r-ok', ?1, 'connie', 'proj-1', 'schedule', 'succeeded',
                           '완료', 'fixture', 'fixture-model', ?2, ?2)",
                params![r_done.id, today_0805_us],
            )
            .expect("done run");
        ledger
            .conn()
            .execute(
                "INSERT INTO routine_runs (
                    id, routine_id, employee_id, project_id, trigger_kind, status,
                    report_text, provider_id, model_id, started_at, finished_at
                 ) VALUES ('r-err', ?1, 'connie', 'proj-1', 'schedule', 'failed',
                           '오류 발생', 'fixture', 'fixture-model', ?2, ?2)",
                params![r_failed.id, today_0835_us],
            )
            .expect("fail run");

        let chats = vec!["777001".to_string()];
        let first = ledger
            .sweep_routine_alerts_with_chats(now_secs, &chats)
            .expect("first sweep");
        assert_eq!(first, 3);

        // Repeat sweep on the same day must be strictly deduplicated.
        let second = ledger
            .sweep_routine_alerts_with_chats(now_secs + 60, &chats)
            .expect("second sweep");
        assert_eq!(second, 0);

        let outbox_count: i64 = ledger
            .conn()
            .query_row("SELECT COUNT(*) FROM telegram_outbox", [], |r| r.get(0))
            .expect("outbox count");
        assert_eq!(outbox_count, 2);

        let alert_cmd_count: i64 = ledger
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM telegram_messages WHERE command_name = 'routine_alert'",
                [],
                |r| r.get(0),
            )
            .expect("msg count");
        assert_eq!(alert_cmd_count, 2);

        let event_count: i64 = ledger
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM events WHERE event_type = 'routine_alert_triggered'",
                [],
                |r| r.get(0),
            )
            .expect("event count");
        assert_eq!(event_count, 3);

        let chat_sync_count: i64 = ledger
            .conn()
            .query_row("SELECT COUNT(*) FROM elvin_chat_messages", [], |r| r.get(0))
            .expect("chat count");
        assert_eq!(chat_sync_count, 2);
    }

    #[test]
    fn routine_execution_mode_persists_validates_and_shares_aside_queue() {
        let mut ledger = setup_ledger();
        assert_eq!(
            normalize_routine_execution_mode("read_only").unwrap(),
            ROUTINE_EXEC_MODE_READ_ONLY
        );
        assert_eq!(
            normalize_routine_execution_mode("aside").unwrap(),
            ROUTINE_EXEC_MODE_ASIDE
        );
        assert_eq!(
            normalize_routine_execution_mode("어사이드").unwrap(),
            ROUTINE_EXEC_MODE_ASIDE
        );
        assert!(normalize_routine_execution_mode("invalid_mode").is_err());

        let created = ledger
            .create_routine(RoutineCreateInput {
                title: "매일 9시 셀클럽 구인글".into(),
                employee_id: "connie".into(),
                project_id: Some("proj-1".into()),
                prompt: "Aside로 셀클럽 request_maket 구인글을 점검하고 등록해 줘".into(),
                schedule_time: "09:00".into(),
                schedule_days: "daily".into(),
                notify_telegram: true,
                enabled: true,
                execution_mode: "aside".into(),
                created_by: "ceo".into(),
            })
            .expect("create aside routine");
        assert_eq!(created.execution_mode, ROUTINE_EXEC_MODE_ASIDE);

        let fetched = ledger.get_routine(&created.id).expect("get").expect("some");
        assert_eq!(fetched.execution_mode, ROUTINE_EXEC_MODE_ASIDE);

        // Executing an aside routine must acquire and release autopilot::global_aside_queue().
        let run = ledger
            .execute_routine(&created.id, "manual")
            .expect("execute aside routine");
        assert_eq!(run.status, "succeeded");
        let aside_snap = autopilot::global_aside_queue().snapshot();
        assert!(aside_snap.active.is_none());
        assert!(aside_snap.waiting.is_empty());

        // Switching back to read_only must persist cleanly.
        let switched = ledger
            .update_routine(
                &created.id,
                RoutineUpdateInput {
                    execution_mode: Some("read_only".into()),
                    ..Default::default()
                },
            )
            .expect("switch mode");
        assert_eq!(switched.execution_mode, ROUTINE_EXEC_MODE_READ_ONLY);

        let board = ledger.today_automations(0).expect("today board");
        let item = board
            .items
            .iter()
            .find(|i| i.routine_id == created.id)
            .expect("item in today board");
        assert_eq!(item.execution_mode, ROUTINE_EXEC_MODE_READ_ONLY);
    }

    #[test]
    fn aside_routine_blocks_unsupported_providers_and_includes_login_point_guard_prompt() {
        assert!(provider_supports_aside_routine("gemini-cli"));
        assert!(provider_supports_aside_routine("claude-cli"));
        assert!(provider_supports_aside_routine("omp-cli"));
        assert!(provider_supports_aside_routine("omp"));
        assert!(!provider_supports_aside_routine("openai-codex"));
        assert!(!provider_supports_aside_routine("inferhub"));

        let mut ledger = setup_ledger();
        for (id, prov, model) in [
            ("codex-emp", "openai-codex", "gpt-6.1-sol"),
            ("infer-emp", "inferhub", "combo/ds1017"),
            ("gemini-emp", "gemini-cli", "gemini-4-neon"),
        ] {
            ledger
                .seed_employee(EmployeeInput {
                    employee_id: id.into(),
                    display_name: id.into(),
                    default_provider: prov.into(),
                    default_model_id: model.into(),
                    default_reasoning_effort: "medium".into(),
                    capabilities: vec![],
                    availability: "available".into(),
                })
                .expect("seed emp");
        }

        // Unsupported providers must be rejected when creating an aside routine.
        for bad_emp in ["codex-emp", "infer-emp"] {
            let err = ledger
                .create_routine(RoutineCreateInput {
                    title: "Aside 테스트".into(),
                    employee_id: bad_emp.into(),
                    project_id: None,
                    prompt: "셀클럽 확인".into(),
                    schedule_time: "09:00".into(),
                    schedule_days: "daily".into(),
                    notify_telegram: true,
                    enabled: true,
                    execution_mode: "aside".into(),
                    created_by: "ceo".into(),
                })
                .expect_err("unsupported provider must fail on create");
            assert!(matches!(err, CoreError::InvalidState(_)));
        }

        // Supported provider succeeds on create, and switching its employee to unsupported fails.
        let ok_rt = ledger
            .create_routine(RoutineCreateInput {
                title: "Aside 지원 대원".into(),
                employee_id: "gemini-emp".into(),
                project_id: None,
                prompt: "셀클럽 확인".into(),
                schedule_time: "09:00".into(),
                schedule_days: "daily".into(),
                notify_telegram: true,
                enabled: true,
                execution_mode: "aside".into(),
                created_by: "ceo".into(),
            })
            .expect("gemini-cli aside routine must succeed");

        let upd_err = ledger
            .update_routine(
                &ok_rt.id,
                RoutineUpdateInput {
                    employee_id: Some("codex-emp".into()),
                    ..Default::default()
                },
            )
            .expect_err("switching aside routine to openai-codex must fail");
        assert!(matches!(upd_err, CoreError::InvalidState(_)));

        // Even if an employee's provider was downgraded later, execute_routine must reject it.
        ledger
            .conn()
            .execute(
                "UPDATE employees SET default_provider = 'inferhub' WHERE id = 'gemini-emp'",
                [],
            )
            .expect("downgrade provider");
        let exec_err = ledger
            .execute_routine(&ok_rt.id, "manual")
            .expect_err("execute_routine must reject downgraded provider");
        assert!(matches!(exec_err, CoreError::InvalidState(_)));

        // Aside system prompt must contain login/captcha/point guard rule.
        let prompt = build_routine_aside_system_prompt("엘빈 스미스", "elvin");
        assert!(prompt.contains("로그인 만료·캡차·포인트 부족 등 차단 징후가 보이면 반복 제출하지 말고 즉시 중단 후 보고하세요."));
    }

    #[test]
    fn routine_rejects_ghost_archived_and_inactive_employees_but_allows_pausing_legacy_routine() {
        let mut ledger = setup_ledger();
        for (id, name, availability) in [
            ("div1-legacy-1", "구형 부서1 유령", "available"),
            ("div2-legacy-2", "구형 부서2 유령", "available"),
            ("unassigned-dev", "미배정 개발자", "available"),
            ("falco", "팔코 (대기)", "standby"),
            ("paused-emp", "쉬는 직원", "paused"),
            ("off-emp", "비활성 직원", "unavailable"),
            ("archived-emp", "숨김 직원", "available"),
        ] {
            ledger
                .seed_employee(EmployeeInput {
                    employee_id: id.into(),
                    display_name: name.into(),
                    default_provider: "gemini-cli".into(),
                    default_model_id: "gemini-4-neon".into(),
                    default_reasoning_effort: "medium".into(),
                    capabilities: vec![],
                    availability: availability.into(),
                })
                .expect("seed emp");
        }
        ledger
            .archive_employee("archived-emp", "ceo")
            .expect("archive emp");

        for bad_id in [
            "div1-legacy-1",
            "div2-legacy-2",
            "unassigned-dev",
            "falco",
            "paused-emp",
            "off-emp",
            "archived-emp",
        ] {
            let err = ledger
                .create_routine(RoutineCreateInput {
                    title: "유령 직원 테스트".into(),
                    employee_id: bad_id.into(),
                    project_id: None,
                    prompt: "현황 점검".into(),
                    schedule_time: "09:00".into(),
                    schedule_days: "daily".into(),
                    notify_telegram: false,
                    enabled: true,
                    execution_mode: ROUTINE_EXEC_MODE_READ_ONLY.into(),
                    created_by: "ceo".into(),
                })
                .expect_err("ghost/inactive/archived employee must be rejected on create");
            assert!(
                matches!(err, CoreError::InvalidState(_)),
                "unexpected error for {bad_id}: {err:?}"
            );
        }

        // Valid active employee succeeds, and switching to a ghost/archived employee fails.
        let rt = ledger
            .create_routine(RoutineCreateInput {
                title: "정상 루틴".into(),
                employee_id: "connie".into(),
                project_id: None,
                prompt: "현황 점검".into(),
                schedule_time: "09:00".into(),
                schedule_days: "daily".into(),
                notify_telegram: false,
                enabled: true,
                execution_mode: ROUTINE_EXEC_MODE_READ_ONLY.into(),
                created_by: "ceo".into(),
            })
            .expect("active employee succeeds");

        assert!(matches!(
            ledger.update_routine(
                &rt.id,
                RoutineUpdateInput {
                    employee_id: Some("archived-emp".into()),
                    ..Default::default()
                },
            ),
            Err(CoreError::InvalidState(_))
        ));
        assert!(matches!(
            ledger.update_routine(
                &rt.id,
                RoutineUpdateInput {
                    employee_id: Some("div1-legacy-1".into()),
                    ..Default::default()
                },
            ),
            Err(CoreError::InvalidState(_))
        ));

        // If the assigned employee is archived later, pausing or updating time without changing
        // employee_id must still succeed cleanly.
        ledger
            .archive_employee("connie", "ceo")
            .expect("archive connie later");
        let paused = ledger
            .update_routine(
                &rt.id,
                RoutineUpdateInput {
                    employee_id: Some("connie".into()),
                    enabled: Some(false),
                    schedule_time: Some("10:00".into()),
                    ..Default::default()
                },
            )
            .expect("updating non-employee fields on legacy routine must succeed");
        assert!(!paused.enabled);
        assert_eq!(paused.schedule_time, "10:00");

        // Re-enabling a routine whose employee is archived must be rejected.
        assert!(matches!(
            ledger.update_routine(
                &rt.id,
                RoutineUpdateInput {
                    enabled: Some(true),
                    ..Default::default()
                },
            ),
            Err(CoreError::InvalidState(_))
        ));
    }

    #[test]
    fn legacy_division_ghost_ids_beyond_div3_are_blocked_and_execution_rechecks_ghost_or_archived()
    {
        for ghost_id in [
            "",
            "unassigned-dev",
            "div1-legacy-1",
            "div2-legacy-2",
            "div3-legacy-3",
            "div4-ops",
            "div9-ghost",
            "div12-seat",
            "DIV7-UPPER",
            "div4_underscore",
            "div4",
        ] {
            assert!(
                is_legacy_ghost_employee_id(ghost_id),
                "expected legacy ghost id to be blocked: {ghost_id}"
            );
        }
        for valid_id in ["sasha", "elvin", "reiner", "connie", "divine"] {
            assert!(
                !is_legacy_ghost_employee_id(valid_id),
                "valid employee id must not be treated as legacy ghost: {valid_id}"
            );
        }

        let mut ledger = setup_ledger();
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "div4-legacy-ops".into(),
                display_name: "옛 4본부 유령".into(),
                default_provider: "gemini-cli".into(),
                default_model_id: "gemini-4-neon".into(),
                default_reasoning_effort: "medium".into(),
                capabilities: vec![],
                availability: "available".into(),
            })
            .expect("seed div4 ghost");

        let err = ledger
            .create_routine(RoutineCreateInput {
                title: "4본부 유령 차단".into(),
                employee_id: "div4-legacy-ops".into(),
                project_id: None,
                prompt: "점검".into(),
                schedule_time: "09:00".into(),
                schedule_days: "daily".into(),
                notify_telegram: false,
                enabled: true,
                execution_mode: ROUTINE_EXEC_MODE_READ_ONLY.into(),
                created_by: "ceo".into(),
            })
            .expect_err("div4 ghost must be rejected on create");
        assert!(matches!(err, CoreError::InvalidState(_)));

        // Create a valid active routine, then archive its employee before scheduled execution.
        let rt = ledger
            .create_routine(RoutineCreateInput {
                title: "퇴사 재검사 루틴".into(),
                employee_id: "connie".into(),
                project_id: None,
                prompt: "현황 점검".into(),
                schedule_time: "00:01".into(),
                schedule_days: "daily".into(),
                notify_telegram: false,
                enabled: true,
                execution_mode: ROUTINE_EXEC_MODE_READ_ONLY.into(),
                created_by: "ceo".into(),
            })
            .expect("create routine");

        ledger
            .archive_employee("connie", "ceo")
            .expect("archive connie after routine creation");

        let now_kst = kst_now_parts();
        let expected_slot = format!("{} 00:01", now_kst.date_str);
        assert!(ledger
            .claim_routine_slot(&rt.id, &expected_slot)
            .expect("claim slot"));

        // Scheduled execution must block archived employee and persist a clear failed run
        // so today_automations reports "failed" rather than looping into "delayed".
        let sched_run = ledger
            .execute_routine(&rt.id, "schedule")
            .expect("scheduled execution records failure cleanly");
        assert_eq!(sched_run.status, "failed");
        assert!(sched_run.report_text.contains("숨김(삭제) 처리된 직원"));

        let board = ledger
            .today_automations(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64,
            )
            .expect("today board");
        let item = board
            .items
            .iter()
            .find(|i| i.routine_id == rt.id)
            .expect("routine on today board");
        assert_eq!(item.status, "failed");
        assert_eq!(board.delayed_count, 0);
        assert_eq!(board.failed_count, 1);

        // Manual execution also blocks archived employee with InvalidState.
        let manual_err = ledger
            .execute_routine(&rt.id, "manual")
            .expect_err("manual execution must reject archived employee");
        assert!(matches!(manual_err, CoreError::InvalidState(_)));
    }

    #[test]
    fn downgraded_aside_routine_can_be_paused_and_records_failed_status_on_schedule() {
        let mut ledger = setup_ledger();
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "aside-emp".into(),
                display_name: "어사이드 대원".into(),
                default_provider: "gemini-cli".into(),
                default_model_id: "gemini-4-neon".into(),
                default_reasoning_effort: "medium".into(),
                capabilities: vec![],
                availability: "available".into(),
            })
            .expect("seed aside emp");

        let rt = ledger
            .create_routine(RoutineCreateInput {
                title: "어사이드 자동화".into(),
                employee_id: "aside-emp".into(),
                project_id: None,
                prompt: "웹 점검".into(),
                schedule_time: "00:01".into(),
                schedule_days: "daily".into(),
                notify_telegram: false,
                enabled: true,
                execution_mode: ROUTINE_EXEC_MODE_ASIDE.into(),
                created_by: "ceo".into(),
            })
            .expect("create aside routine");

        // Later the employee's provider changes to an unsupported provider (openai-codex).
        ledger
            .conn()
            .execute(
                "UPDATE employees SET default_provider = 'openai-codex' WHERE id = 'aside-emp'",
                [],
            )
            .expect("downgrade provider");

        // Scheduled execution after slot claim records a clear failed run instead of delaying.
        let now_kst = kst_now_parts();
        let expected_slot = format!("{} 00:01", now_kst.date_str);
        assert!(ledger
            .claim_routine_slot(&rt.id, &expected_slot)
            .expect("claim slot"));
        let sched_run = ledger
            .execute_routine(&rt.id, "schedule")
            .expect("scheduled execution must persist failure");
        assert_eq!(sched_run.status, "failed");
        assert!(sched_run.report_text.contains("Aside 브라우저 실행 루틴"));

        let board = ledger
            .today_automations(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64,
            )
            .expect("today board");
        let item = board
            .items
            .iter()
            .find(|i| i.routine_id == rt.id)
            .expect("aside routine on today board");
        assert_eq!(item.status, "failed");
        assert_eq!(board.delayed_count, 0);

        // Pausing the unsupported Aside routine (toggling enabled -> false) must succeed!
        let paused = ledger
            .update_routine(
                &rt.id,
                RoutineUpdateInput {
                    enabled: Some(false),
                    ..Default::default()
                },
            )
            .expect("pausing downgraded aside routine must succeed");
        assert!(!paused.enabled);

        // Re-enabling while still on an unsupported provider must fail.
        let reenable_err = ledger
            .update_routine(
                &rt.id,
                RoutineUpdateInput {
                    enabled: Some(true),
                    ..Default::default()
                },
            )
            .expect_err("re-enabling unsupported aside routine must fail");
        assert!(matches!(reenable_err, CoreError::InvalidState(_)));
    }

    #[test]
    fn blocked_manual_routine_execution_does_not_persist_failure_or_send_telegram_alert() {
        let mut ledger = setup_ledger();
        ledger
            .seed_employee(EmployeeInput {
                employee_id: "aside-manual-emp".into(),
                display_name: "수동 점검 대원".into(),
                default_provider: "gemini-cli".into(),
                default_model_id: "gemini-4-neon".into(),
                default_reasoning_effort: "medium".into(),
                capabilities: vec![],
                availability: "available".into(),
            })
            .expect("seed emp");

        // Schedule late in the day (23:55 KST) so it is pending (not delayed) during the test.
        let rt_archived = ledger
            .create_routine(RoutineCreateInput {
                title: "수동 차단 테스트(퇴사)".into(),
                employee_id: "connie".into(),
                project_id: None,
                prompt: "현황 요약".into(),
                schedule_time: "23:55".into(),
                schedule_days: "daily".into(),
                notify_telegram: true,
                enabled: true,
                execution_mode: ROUTINE_EXEC_MODE_READ_ONLY.into(),
                created_by: "ceo".into(),
            })
            .expect("create archived routine");
        let rt_aside = ledger
            .create_routine(RoutineCreateInput {
                title: "수동 차단 테스트(Aside 미지원)".into(),
                employee_id: "aside-manual-emp".into(),
                project_id: None,
                prompt: "웹 점검".into(),
                schedule_time: "23:56".into(),
                schedule_days: "daily".into(),
                notify_telegram: true,
                enabled: true,
                execution_mode: ROUTINE_EXEC_MODE_ASIDE.into(),
                created_by: "ceo".into(),
            })
            .expect("create aside routine");

        ledger
            .archive_employee("connie", "ceo")
            .expect("archive connie");
        ledger
            .conn()
            .execute(
                "UPDATE employees SET default_provider = 'openai-codex' WHERE id = 'aside-manual-emp'",
                [],
            )
            .expect("downgrade provider");

        // Blocked manual runs return Err without recording routine_runs or failing the routine.
        assert!(matches!(
            ledger.execute_routine(&rt_archived.id, "manual"),
            Err(CoreError::InvalidState(_))
        ));
        assert!(matches!(
            ledger.execute_routine(&rt_aside.id, "manual"),
            Err(CoreError::InvalidState(_))
        ));

        let run_count: i64 = ledger
            .conn()
            .query_row("SELECT COUNT(*) FROM routine_runs", [], |r| r.get(0))
            .expect("run count");
        assert_eq!(
            run_count, 0,
            "blocked manual runs must not insert failed routine_runs rows"
        );
        assert!(ledger
            .get_routine(&rt_archived.id)
            .expect("get")
            .unwrap()
            .last_status
            .is_none());
        assert!(ledger
            .get_routine(&rt_aside.id)
            .expect("get")
            .unwrap()
            .last_status
            .is_none());

        // Running alert sweep afterwards (at 09:00 KST on the current day) must enqueue 0 alerts.
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let kst_start_of_day = now_secs - kst_secs_of_day_from_unix_secs(now_secs);
        let sweep_at = kst_start_of_day + 9 * 3600;
        let chats = vec!["777001".to_string()];
        let triggered = ledger
            .sweep_routine_alerts_with_chats(sweep_at, &chats)
            .expect("sweep");
        assert_eq!(triggered, 0);

        let outbox_count: i64 = ledger
            .conn()
            .query_row("SELECT COUNT(*) FROM telegram_outbox", [], |r| r.get(0))
            .expect("outbox count");
        assert_eq!(
            outbox_count, 0,
            "blocked manual runs must never enqueue Telegram failure alerts"
        );
    }

    #[test]
    fn manual_run_failure_does_not_pollute_today_board_or_suppress_scheduled_failure_alert() {
        let mut ledger = setup_ledger();
        let rt = seed_routine(
            &mut ledger,
            "정기 점검 알림 분리 테스트",
            "23:55",
            "daily",
            true,
            true,
        );
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let kst_start_of_day = now_secs - kst_secs_of_day_from_unix_secs(now_secs);
        let sweep_at = kst_start_of_day + 9 * 3600; // 09:00 KST (before 23:55 slot)
        let started_manual = ((kst_start_of_day + 8 * 3600) * 1_000_000).to_string();

        // 1. A manual test run fails at model call time and is persisted in routine_runs.
        ledger
            .persist_routine_run(
                &rt,
                "manual",
                "failed",
                "수동 시험 호출 실패",
                "fixture",
                "fixture-model",
                &started_manual,
            )
            .expect("persist manual failure");

        let board_after_manual = ledger.today_automations(sweep_at).expect("board");
        let item_after_manual = board_after_manual
            .items
            .iter()
            .find(|i| i.routine_id == rt.id)
            .expect("item");
        assert_eq!(
            item_after_manual.status, "pending",
            "manual run failure must not overwrite pending scheduled status to failed"
        );

        let chats = vec!["777001".to_string()];
        let manual_triggered = ledger
            .sweep_routine_alerts_with_chats(sweep_at, &chats)
            .expect("sweep after manual failure");
        assert_eq!(manual_triggered, 0);
        let outbox_after_manual: i64 = ledger
            .conn()
            .query_row("SELECT COUNT(*) FROM telegram_outbox", [], |r| r.get(0))
            .expect("outbox count");
        assert_eq!(outbox_after_manual, 0);

        // 2. Later on the same day, the real scheduled run fails -> alert fires normally once.
        let started_scheduled = ((kst_start_of_day + 9 * 3600 + 60) * 1_000_000).to_string();
        ledger
            .persist_routine_run(
                &rt,
                "scheduled",
                "failed",
                "정기 실행 모델 응답 실패",
                "fixture",
                "fixture-model",
                &started_scheduled,
            )
            .expect("persist scheduled failure");

        let board_after_sched = ledger.today_automations(sweep_at + 120).expect("board");
        let item_after_sched = board_after_sched
            .items
            .iter()
            .find(|i| i.routine_id == rt.id)
            .expect("item");
        assert_eq!(item_after_sched.status, "failed");

        let sched_triggered = ledger
            .sweep_routine_alerts_with_chats(sweep_at + 120, &chats)
            .expect("sweep after scheduled failure");
        assert_eq!(sched_triggered, 1);
        let outbox_after_sched: i64 = ledger
            .conn()
            .query_row("SELECT COUNT(*) FROM telegram_outbox", [], |r| r.get(0))
            .expect("outbox count");
        assert_eq!(outbox_after_sched, 1);
    }
}
