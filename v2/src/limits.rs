//! 구독형 AI(클로드·제미나이·코덱스)의 주간 한도가 얼마나 남았는지 알아 온다.
//!
//! 로그인 정보(토큰·인증 파일)는 읽지 않는다. 각 도구가 스스로 알려 주는 "사용량 숫자"만 받는다.
//! - 클로드: `claude -p /usage` 를 실행해 받은 사용량 보고 (모델을 부르지 않아 한도를 쓰지 않는다).
//! - 제미나이: Antigravity CLI 의 `agy usage --json` 을 실행해 받은 값.
//! - 코덱스: `<CODEX_HOME>/sessions/…/rollout-*.jsonl` 에 응답마다 남는 `rate_limits` 기록
//!   (마지막으로 코덱스를 썼을 때의 값).
//!
//! 명령을 실행해 받는 값은 몇 초 걸려서 5분 동안 기억해 둔다. 언제 잰 값인지(`observed_at`)를 함께 돌려준다.

use crate::providers::cli_agents::{
    discover_cli_command, find_executable_in_path, SubscriptionCliKind,
};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WEEK_MINUTES: i64 = 7 * 24 * 60;
/// 기록 파일은 클 수 있어서 끝부분만 읽는다.
const TAIL_BYTES: u64 = 512 * 1024;
/// 최근 기록 파일을 몇 개까지 뒤져 볼지.
const MAX_FILES: usize = 40;
/// 명령으로 받은 값을 기억해 두는 시간(초). 실패했을 때는 더 짧게 기억한다.
const CACHE_SECONDS: i64 = 5 * 60;
const FAIL_CACHE_SECONDS: i64 = 60;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Debug, Clone, Default)]
pub struct LimitSources {
    pub codex_home: Option<PathBuf>,
    /// Claude Code CLI 실행 파일.
    pub claude_command: Option<PathBuf>,
    /// Antigravity CLI(`agy`) 실행 파일. `gemini` CLI 에는 `usage` 명령이 없어서 대신 쓰지 않는다.
    pub agy_command: Option<PathBuf>,
    /// Oh My Pi (`omp`) 실행 파일 (코덱스를 OMP로 돌릴 때 실시간 주간 한도 조회용).
    pub omp_command: Option<PathBuf>,
    /// OMP 설정/인증 홈 (`V2_OMP_HOME` / `PI_CODING_AGENT_DIR`).
    pub omp_home: Option<PathBuf>,
}

impl LimitSources {
    pub fn from_env() -> Self {
        let env = |key: &str| std::env::var(key).ok().filter(|v| !v.trim().is_empty());
        let home = env("USERPROFILE")
            .or_else(|| env("HOME"))
            .map(PathBuf::from);
        Self {
            codex_home: env("CODEX_HOME")
                .map(PathBuf::from)
                .or_else(|| home.as_ref().map(|h| h.join(".codex"))),
            claude_command: discover_cli_command(SubscriptionCliKind::Claude).map(PathBuf::from),
            agy_command: env("V2_AGY_COMMAND")
                .map(PathBuf::from)
                .or_else(|| {
                    env("LOCALAPPDATA")
                        .map(|dir| PathBuf::from(dir).join("agy").join("bin").join("agy.exe"))
                        .filter(|p| p.is_file())
                })
                .or_else(|| {
                    find_executable_in_path(&["agy.exe", "agy.cmd", "agy"]).map(PathBuf::from)
                }),
            omp_command: env("V2_OMP_COMMAND")
                .map(PathBuf::from)
                .filter(|p| p.is_file())
                .or_else(|| discover_cli_command(SubscriptionCliKind::Omp).map(PathBuf::from)),
            omp_home: env("V2_OMP_HOME")
                .or_else(|| env("PI_CODING_AGENT_DIR"))
                .or_else(|| env("OMP_HOME"))
                .map(PathBuf::from),
        }
    }
}

pub fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProviderRemainingQuota {
    pub claude: Option<i64>,
    pub gemini: Option<i64>,
    pub codex: Option<i64>,
}

fn read_cached_only(cache: &Cached, now: i64) -> Option<(i64, String)> {
    let slot = cache.lock().unwrap_or_else(|e| e.into_inner());
    let (at, res) = slot.as_ref()?;
    if now - *at >= CACHE_SECONDS * 2 {
        return None;
    }
    res.as_ref().ok().map(|text| (*at, text.clone()))
}

fn extract_remaining_pct(v: &Value) -> Option<i64> {
    if v.get("known").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    v.get("remaining_percent").and_then(Value::as_i64)
}

/// Non-blocking (<1ms) reader for routing decisions: reads already-warm Claude/Gemini/Codex(OMP)
/// caches (never stalls 25s on subprocesses) with local Codex rollout fallback.
pub fn cached_remaining_percents(sources: &LimitSources, now: i64) -> ProviderRemainingQuota {
    let claude = read_cached_only(&CLAUDE_CACHE, now)
        .map(|(at, text)| claude_from_output(&text, at, now))
        .and_then(|v| extract_remaining_pct(&v));
    let gemini = read_cached_only(&GEMINI_CACHE, now)
        .map(|(at, text)| gemini_from_output(&text, at, now))
        .and_then(|v| extract_remaining_pct(&v));
    let codex = read_cached_only(&CODEX_OMP_CACHE, now)
        .and_then(|(at, text)| codex_from_omp_output(&text, at, now))
        .and_then(|v| extract_remaining_pct(&v))
        .or_else(|| extract_remaining_pct(&codex_limit(sources.codex_home.as_deref(), now)));
    ProviderRemainingQuota {
        claude,
        gemini,
        codex,
    }
}

/// 화면에 내줄 한도 현황. 순서는 클로드 · 제미나이 · 코덱스.
pub fn snapshot(sources: &LimitSources, now: i64) -> Value {
    // 클로드 · 제미나이 · 코덱스(OMP)를 동시에 물어본다.
    let (claude, gemini, codex) = std::thread::scope(|scope| {
        let claude = scope.spawn(|| claude_limit(sources.claude_command.as_deref(), now));
        let codex = scope.spawn(|| codex_limit_live(sources, now));
        let gemini = gemini_limit(sources.agy_command.as_deref(), now);
        let claude = claude.join().unwrap_or_else(|_| {
            unknown(
                CLAUDE_ID,
                CLAUDE_NAME,
                "한도를 확인하다가 문제가 생겼습니다.",
            )
        });
        let codex = codex
            .join()
            .unwrap_or_else(|_| codex_limit(sources.codex_home.as_deref(), now));
        (claude, gemini, codex)
    });
    json!({
        "checked_at": now,
        "providers": [claude, gemini, codex],
    })
}

fn unknown(id: &str, name: &str, reason: &str) -> Value {
    json!({ "id": id, "name": name, "known": false, "reason": reason })
}

fn known(
    id: &str,
    name: &str,
    used_percent: f64,
    window_minutes: i64,
    resets_at: Option<i64>,
    observed_at: i64,
    now: i64,
) -> Value {
    // 다시 채워지는 시각이 이미 지났으면 한도가 새로 채워진 것이다.
    let reset_passed = resets_at.map(|t| t > 0 && t <= now).unwrap_or(false);
    let used = if reset_passed {
        0.0
    } else {
        used_percent.clamp(0.0, 100.0)
    };
    json!({
        "id": id,
        "name": name,
        "known": true,
        "used_percent": used.round() as i64,
        "remaining_percent": (100.0 - used).round() as i64,
        "window_minutes": window_minutes,
        "weekly": window_minutes == WEEK_MINUTES,
        "resets_at": if reset_passed { None } else { resets_at.filter(|t| *t > 0) },
        "reset_passed": reset_passed,
        "observed_at": observed_at,
    })
}

// ---------- 명령 실행 · 기억 ----------

type Cached = Mutex<Option<(i64, Result<String, String>)>>;

/// 기억해 둔 값이 아직 쓸 만하면 그대로, 아니면 새로 받아 온다. (잰 시각, 결과)를 돌려준다.
fn cached(
    cache: &Cached,
    now: i64,
    fetch: impl FnOnce() -> Result<String, String>,
) -> (i64, Result<String, String>) {
    let mut slot = cache.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = slot.as_ref().is_some_and(|(at, result)| {
        let keep = if result.is_ok() {
            CACHE_SECONDS
        } else {
            FAIL_CACHE_SECONDS
        };
        now - *at < keep
    });
    if !fresh {
        *slot = Some((now, fetch()));
    }
    slot.clone()
        .unwrap_or((now, Err("아직 확인하지 못했습니다.".to_string())))
}

/// 명령을 실행해 표준 출력을 글로 돌려준다. 제때 끝나지 않으면 멈추게 한다.
fn run_for_output(program: &Path, args: &[&str], label: &str) -> Result<String, String> {
    run_for_output_with_env(program, args, &[], label)
}

fn run_for_output_with_env(
    program: &Path,
    args: &[&str],
    extra_env: &[(&str, &Path)],
    label: &str,
) -> Result<String, String> {
    let is_script = program
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let mut command = if is_script {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(program);
        c
    } else {
        Command::new(program)
    };
    command
        .args(args)
        .current_dir(std::env::temp_dir()) // 프로젝트 설정·지침을 읽지 않게 빈 곳에서 실행한다
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in extra_env {
        command.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // 검은 창이 잠깐 뜨지 않게 (CREATE_NO_WINDOW)
    }
    let mut child = command
        .spawn()
        .map_err(|_| format!("{label}를 실행하지 못했습니다."))?;
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(out) = stdout.as_mut() {
            let _ = out.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < COMMAND_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(100));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{label}가 제때 답하지 않았습니다. 잠시 뒤 다시 확인합니다."
                ));
            }
        }
    }
    Ok(reader.join().unwrap_or_default())
}

/// `2026-12-08T06:03:13Z`, `2026-12-04T16:59:59.615959+00:00` 꼴의 시각을 1970년부터 센 초(UTC)로 바꾼다.
fn parse_time_seconds(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.len() < 19 || !text.is_ascii() {
        return None;
    }
    let num = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // 날짜 → 1970-01-01 부터의 날 수 (그레고리력)
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    // 끝에 붙은 시간대(+09:00 등)만큼 되돌린다. Z 나 없음은 UTC.
    let rest = &text[19..];
    let offset = rest
        .rfind(['+', '-'])
        .and_then(|i| {
            let sign = if rest.as_bytes()[i] == b'-' { -1 } else { 1 };
            let zone = &rest[i + 1..];
            let hours = zone.get(0..2)?.parse::<i64>().ok()?;
            let minutes = zone
                .get(3..5)
                .and_then(|m| m.parse::<i64>().ok())
                .unwrap_or(0);
            Some(sign * (hours * 3600 + minutes * 60))
        })
        .unwrap_or(0);
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

fn as_seconds(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .ok()
            .or_else(|| parse_time_seconds(s)),
        _ => None,
    }
    // 밀리초로 적힌 값이면 초로 바꾼다.
    .map(|t| if t > 100_000_000_000 { t / 1000 } else { t })
}

// ---------- 클로드 ----------

const CLAUDE_ID: &str = "claude";
const CLAUDE_NAME: &str = "클로드";
static CLAUDE_CACHE: Cached = Mutex::new(None);

fn claude_limit(command: Option<&Path>, now: i64) -> Value {
    let Some(command) = command else {
        return unknown(
            CLAUDE_ID,
            CLAUDE_NAME,
            "Claude Code(claude)를 찾지 못했습니다. 설치하고 로그인하면 표시됩니다.",
        );
    };
    // `/usage` 는 모델을 부르지 않는 명령이라 한도를 쓰지 않는다. 대화 기록도 남기지 않고,
    // 사용자 설정(훅 등)도 읽지 않게 해서 사용량만 받아 온다.
    let (at, result) = cached(&CLAUDE_CACHE, now, || {
        run_for_output(
            command,
            &[
                "-p",
                "/usage",
                "--output-format",
                "stream-json",
                "--verbose",
                "--max-turns",
                "1",
                "--permission-mode",
                "plan",
                "--no-session-persistence",
                "--setting-sources",
                "local",
            ],
            "Claude Code",
        )
    });
    match result {
        Ok(text) => claude_from_output(&text, at, now),
        Err(reason) => unknown(CLAUDE_ID, CLAUDE_NAME, &reason),
    }
}

/// `claude -p /usage` 의 출력(한 줄에 JSON 하나)에서 "이번 주 전체 사용량"을 찾는다.
fn claude_from_output(text: &str, observed_at: i64, now: i64) -> Value {
    let limits = text
        .lines()
        .filter(|line| line.contains("\"usage_report\""))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|v| {
            v.pointer("/usage_report/rate_limits/limits")
                .and_then(Value::as_array)
                .cloned()
        });
    let Some(limits) = limits else {
        return unknown(
            CLAUDE_ID,
            CLAUDE_NAME,
            "Claude Code 가 사용량을 알려 주지 않았습니다. 구독 계정으로 로그인되어 있는지 확인해 주세요.",
        );
    };
    let kind_is =
        |limit: &Value, kind: &str| limit.get("kind").and_then(Value::as_str) == Some(kind);
    let weekly = limits
        .iter()
        .find(|l| kind_is(l, "weekly_all"))
        .or_else(|| {
            limits.iter().find(|l| {
                l.get("group").and_then(Value::as_str) == Some("weekly")
                    && l.get("scope").is_none_or(Value::is_null)
            })
        });
    let Some(used) = weekly
        .and_then(|l| l.get("percent"))
        .and_then(Value::as_f64)
    else {
        return unknown(
            CLAUDE_ID,
            CLAUDE_NAME,
            "주간 한도가 없는 계정이거나 아직 사용 기록이 없습니다.",
        );
    };
    known(
        CLAUDE_ID,
        CLAUDE_NAME,
        used,
        WEEK_MINUTES,
        weekly.and_then(|l| l.get("resets_at")).and_then(as_seconds),
        observed_at,
        now,
    )
}

// ---------- 제미나이 ----------

const GEMINI_ID: &str = "gemini";
const GEMINI_NAME: &str = "제미나이";
static GEMINI_CACHE: Cached = Mutex::new(None);

fn gemini_limit(agy: Option<&Path>, now: i64) -> Value {
    let Some(agy) = agy else {
        return unknown(
            GEMINI_ID,
            GEMINI_NAME,
            "Antigravity CLI(agy)를 찾지 못했습니다. agy 를 설치하고 로그인하면 표시됩니다.",
        );
    };
    // 모델은 부르지 않고 계정의 남은 한도만 물어보는 명령이다.
    let (at, result) = cached(&GEMINI_CACHE, now, || {
        run_for_output(agy, &["usage", "--json"], "Antigravity CLI(agy)")
    });
    match result {
        Ok(text) => gemini_from_output(&text, at, now),
        Err(reason) => unknown(GEMINI_ID, GEMINI_NAME, &reason),
    }
}

fn gemini_from_output(text: &str, observed_at: i64, now: i64) -> Value {
    let report = serde_json::from_str::<Value>(text.trim()).unwrap_or(Value::Null);
    let groups = report
        .pointer("/command/data/groups")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let weekly = groups
        .iter()
        .filter(|g| {
            g.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.to_ascii_lowercase().contains("gemini"))
        })
        .flat_map(|g| {
            g.get("buckets")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .find(|b| b.get("window").and_then(Value::as_str) == Some("weekly"));
    let Some(remaining) = weekly
        .as_ref()
        .and_then(|b| b.get("remaining_fraction"))
        .and_then(Value::as_f64)
    else {
        return unknown(
            GEMINI_ID,
            GEMINI_NAME,
            "agy 가 주간 한도를 알려 주지 않았습니다. agy 에 로그인되어 있는지 확인해 주세요.",
        );
    };
    known(
        GEMINI_ID,
        GEMINI_NAME,
        (1.0 - remaining) * 100.0,
        WEEK_MINUTES,
        weekly
            .as_ref()
            .and_then(|b| b.get("reset_time"))
            .and_then(as_seconds),
        observed_at,
        now,
    )
}

// ---------- 코덱스 ----------

const CODEX_ID: &str = "codex";
const CODEX_NAME: &str = "코덱스";
static CODEX_OMP_CACHE: Cached = Mutex::new(None);

fn codex_limit_live(sources: &LimitSources, now: i64) -> Value {
    if let Some(omp_cmd) = sources.omp_command.as_deref() {
        let omp_home = sources.omp_home.as_deref();
        let (observed_at, result) = cached(&CODEX_OMP_CACHE, now, || {
            let mut env_vars: Vec<(&str, &Path)> = Vec::new();
            if let Some(home) = omp_home {
                env_vars.push(("PI_CODING_AGENT_DIR", home));
                env_vars.push(("OMP_HOME", home));
            }
            run_for_output_with_env(
                omp_cmd,
                &[
                    "usage",
                    "--provider",
                    "openai-codex",
                    "--json",
                    "--no-extensions",
                ],
                &env_vars,
                "OMP(코덱스)",
            )
        });
        if let Ok(text) = result {
            if let Some(val) = codex_from_omp_output(&text, observed_at, now) {
                return val;
            }
        }
    }
    codex_limit(sources.codex_home.as_deref(), now)
}

fn codex_from_omp_output(output: &str, observed_at: i64, now: i64) -> Option<Value> {
    let start = output.find('{')?;
    let root: Value = serde_json::from_str(&output[start..]).ok()?;
    let reports = root.get("reports")?.as_array()?;
    let mut best: Option<(i64, f64, Option<i64>, i64)> = None;

    for report in reports {
        let prov = report.get("provider").and_then(Value::as_str).unwrap_or("");
        if !prov.eq_ignore_ascii_case("openai-codex") {
            continue;
        }
        let fetched = report
            .get("fetchedAt")
            .and_then(as_seconds)
            .unwrap_or(observed_at);
        let Some(limits) = report.get("limits").and_then(Value::as_array) else {
            continue;
        };
        for item in limits {
            let Some(amount) = item.get("amount").and_then(Value::as_object) else {
                continue;
            };
            let used_pct = amount
                .get("used")
                .and_then(Value::as_f64)
                .or_else(|| {
                    amount
                        .get("usedFraction")
                        .and_then(Value::as_f64)
                        .map(|f| f * 100.0)
                })
                .or_else(|| {
                    amount
                        .get("remaining")
                        .and_then(Value::as_f64)
                        .map(|r| 100.0 - r)
                });
            let Some(used) = used_pct else {
                continue;
            };
            let win = item.get("window").and_then(Value::as_object);
            let minutes = win
                .and_then(|w| w.get("durationMs").and_then(Value::as_i64))
                .map(|ms| ms / 60_000)
                .unwrap_or_else(|| {
                    let wid = win
                        .and_then(|w| w.get("id").and_then(Value::as_str))
                        .unwrap_or("");
                    if wid.eq_ignore_ascii_case("7d") {
                        WEEK_MINUTES
                    } else {
                        0
                    }
                });
            let resets = win.and_then(|w| w.get("resetsAt")).and_then(as_seconds);
            let better = match best {
                None => true,
                Some((cur_min, _, _, _)) => {
                    cur_min != WEEK_MINUTES && (minutes == WEEK_MINUTES || minutes > cur_min)
                }
            };
            if better {
                best = Some((minutes, used, resets, fetched));
            }
        }
    }

    let (minutes, used, resets, fetched) = best?;
    Some(known(
        CODEX_ID, CODEX_NAME, used, minutes, resets, fetched, now,
    ))
}

fn modified_seconds(path: &Path) -> i64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn codex_limit(home: Option<&Path>, now: i64) -> Value {
    const ID: &str = "codex";
    const NAME: &str = "코덱스";
    let Some(home) = home else {
        return unknown(ID, NAME, "홈 폴더를 찾지 못했습니다.");
    };
    for (path, modified) in newest_rollouts(&home.join("sessions")) {
        let Some(limits) = last_rate_limits(&path) else {
            continue;
        };
        // 주간(7일) 창을 먼저 찾고, 없으면 가장 긴 창을 쓴다.
        let mut best: Option<(i64, f64, Option<i64>)> = None;
        for key in ["primary", "secondary"] {
            let Some(window) = limits.get(key).filter(|v| v.is_object()) else {
                continue;
            };
            let Some(used) = window.get("used_percent").and_then(Value::as_f64) else {
                continue;
            };
            let minutes = window
                .get("window_minutes")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let resets = window.get("resets_at").and_then(as_seconds);
            let better = match best {
                None => true,
                Some((cur, _, _)) => {
                    cur != WEEK_MINUTES && (minutes == WEEK_MINUTES || minutes > cur)
                }
            };
            if better {
                best = Some((minutes, used, resets));
            }
        }
        if let Some((minutes, used, resets)) = best {
            return known(ID, NAME, used, minutes, resets, modified, now);
        }
    }
    unknown(
        ID,
        NAME,
        "아직 기록이 없습니다. 코덱스를 한 번 쓰면 표시됩니다.",
    )
}

/// `sessions/연/월/일/rollout-*.jsonl` 중 최근에 바뀐 파일부터.
fn newest_rollouts(sessions: &Path) -> Vec<(PathBuf, i64)> {
    fn sorted_dirs(dir: &Path) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        dirs.sort();
        dirs.reverse();
        dirs
    }
    let mut files: Vec<(PathBuf, i64)> = Vec::new();
    'walk: for year in sorted_dirs(sessions) {
        for month in sorted_dirs(&year) {
            for day in sorted_dirs(&month) {
                for entry in fs::read_dir(&day).into_iter().flatten().flatten() {
                    let path = entry.path();
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name.starts_with("rollout-") && name.ends_with(".jsonl") {
                        let modified = modified_seconds(&path);
                        files.push((path, modified));
                    }
                }
                if files.len() >= MAX_FILES {
                    break 'walk;
                }
            }
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.1));
    files.truncate(MAX_FILES);
    files
}

/// 기록 파일 끝부분에서 마지막 `rate_limits` 값을 찾는다.
fn last_rate_limits(path: &Path) -> Option<Value> {
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len > TAIL_BYTES {
        file.seek(SeekFrom::Start(len - TAIL_BYTES)).ok()?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    for line in text.lines().rev() {
        if !line.contains("\"rate_limits\"") {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue; // 잘려서 읽힌 첫 줄
        };
        if let Some(found) = find_rate_limits(&value) {
            return Some(found.clone());
        }
    }
    None
}

fn find_rate_limits(value: &Value) -> Option<&Value> {
    match value {
        Value::Object(map) => {
            if let Some(found) = map.get("rate_limits").filter(|v| v.is_object()) {
                return Some(found);
            }
            map.values().find_map(find_rate_limits)
        }
        Value::Array(items) => items.iter().find_map(find_rate_limits),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider<'a>(snap: &'a Value, id: &str) -> &'a Value {
        snap["providers"]
            .as_array()
            .expect("providers")
            .iter()
            .find(|p| p["id"] == id)
            .expect("provider")
    }

    fn codex_only(home: &Path) -> LimitSources {
        LimitSources {
            codex_home: Some(home.to_path_buf()),
            claude_command: None,
            agy_command: None,
            omp_command: None,
            omp_home: None,
        }
    }

    #[test]
    fn codex_weekly_limit_is_read_from_omp_usage_json() {
        let output = r#"{
            "generatedAt": 1796400418313,
            "reports": [{
                "provider": "openai-codex",
                "fetchedAt": 1796400417369,
                "limits": [{
                    "id": "openai-codex:primary",
                    "window": { "id": "7d", "durationMs": 604800000, "resetsAt": 1796887857000 },
                    "amount": { "used": 14, "limit": 100, "remaining": 86, "usedFraction": 0.14 }
                }]
            }]
        }"#;
        let parsed =
            codex_from_omp_output(output, 1_796_400_400, 1_796_400_500).expect("codex omp usage");
        assert_eq!(parsed["known"], true);
        assert_eq!(parsed["weekly"], true);
        assert_eq!(parsed["used_percent"], 14);
        assert_eq!(parsed["remaining_percent"], 86);
        assert_eq!(parsed["resets_at"], 1_796_887_857_i64);
        assert_eq!(parsed["observed_at"], 1_796_400_417_i64);
    }

    #[test]
    fn codex_weekly_limit_is_read_from_the_newest_session_log() {
        let dir = tempfile::tempdir().expect("tempdir");
        let day = dir
            .path()
            .join("sessions")
            .join("2026")
            .join("12")
            .join("02");
        fs::create_dir_all(&day).expect("mkdir");
        fs::write(
            day.join("rollout-2026-12-02T10-00-00-a.jsonl"),
            concat!(
                r#"{"timestamp":"t","type":"event_msg","payload":{"type":"token_count","rate_limits":{"limit_id":"codex","primary":{"used_percent":3.0,"window_minutes":300,"resets_at":2000000000},"secondary":{"used_percent":41.6,"window_minutes":10080,"resets_at":2000000000}}}}"#,
                "\n",
                r#"{"timestamp":"t","type":"event_msg","payload":{"type":"other","rate_limits":null}}"#,
                "\n",
            ),
        )
        .expect("write");
        fs::write(day.join("notes.txt"), "ignored").expect("write");

        let snap = snapshot(&codex_only(dir.path()), 1_900_000_000);
        let codex = provider(&snap, "codex");
        assert_eq!(codex["known"], true);
        assert_eq!(codex["weekly"], true);
        assert_eq!(codex["used_percent"], 42);
        assert_eq!(codex["remaining_percent"], 58);
        assert_eq!(codex["resets_at"], 2_000_000_000_i64);
        // 명령을 찾지 못한 도구는 "알 수 없음"과 이유를 돌려준다.
        for id in ["claude", "gemini"] {
            let p = provider(&snap, id);
            assert_eq!(p["known"], false, "{id}");
            assert!(p["reason"].as_str().unwrap_or("").len() > 3, "{id}");
        }
    }

    #[test]
    fn a_limit_whose_reset_time_has_passed_counts_as_full_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let day = dir
            .path()
            .join("sessions")
            .join("2026")
            .join("11")
            .join("30");
        fs::create_dir_all(&day).expect("mkdir");
        fs::write(
            day.join("rollout-x.jsonl"),
            r#"{"payload":{"rate_limits":{"primary":{"used_percent":88.0,"window_minutes":10080,"resets_at":1000},"secondary":null}}}"#,
        )
        .expect("write");
        let snap = snapshot(&codex_only(dir.path()), 5000);
        let codex = provider(&snap, "codex");
        assert_eq!(codex["reset_passed"], true);
        assert_eq!(codex["remaining_percent"], 100);
        assert!(codex["resets_at"].is_null());

        let none = snapshot(&codex_only(&dir.path().join("nope")), 10);
        assert_eq!(provider(&none, "codex")["known"], false);
    }

    #[test]
    fn claude_weekly_limit_is_read_from_the_usage_command_output() {
        let output = concat!(
            r#"{"type":"system","subtype":"init","session_id":"s"}"#,
            "\n",
            r#"{"type":"assistant","message":{"content":[]},"usage_report":{"session":{"total_cost_usd":0},"rate_limits":{"limits":[{"kind":"weekly_scoped","group":"weekly","percent":50,"resets_at":"2026-12-04T16:59:59.616148+00:00","scope":{"model":{"display_name":"Fable"}},"is_active":false},{"kind":"weekly_all","group":"weekly","percent":85,"resets_at":"2026-12-04T16:59:59.615959+00:00","scope":null,"severity":"warning","is_active":true}]}}}"#,
            "\n",
            r#"{"type":"result","subtype":"success","num_turns":0,"total_cost_usd":0}"#,
            "\n",
        );
        let reset = parse_time_seconds("2026-12-04T16:59:59Z").expect("time");
        let claude = claude_from_output(output, reset - 5000, reset - 4000);
        assert_eq!(claude["known"], true);
        assert_eq!(claude["weekly"], true);
        assert_eq!(claude["used_percent"], 85);
        assert_eq!(claude["remaining_percent"], 15);
        assert_eq!(claude["resets_at"], reset);
        assert_eq!(claude["observed_at"], reset - 5000);

        // 사용량 보고가 없는 답(로그인 안 됨 등)은 "알 수 없음".
        let none = claude_from_output("{\"type\":\"result\",\"is_error\":true}\n", 1, 2);
        assert_eq!(none["known"], false);
        let no_plan = claude_from_output(
            "{\"type\":\"assistant\",\"usage_report\":{\"rate_limits\":{\"limits\":[]}}}\n",
            1,
            2,
        );
        assert_eq!(no_plan["known"], false);
    }

    #[test]
    fn gemini_weekly_limit_is_read_from_the_agy_usage_output() {
        let output = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[
            {"name":"Claude and GPT models","buckets":[{"window":"weekly","remaining_fraction":1.0,"reset_time":"1970-01-01T00:00:00Z"}]},
            {"name":"Gemini Models","buckets":[
                {"id":"gemini-5h","window":"five_hour","remaining_fraction":0.9,"reset_time":"2026-12-02T17:03:13Z"},
                {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.41107988,"reset_time":"2026-12-08T06:03:13Z"}]}]}}}"#;
        let reset = parse_time_seconds("2026-12-08T06:03:13Z").expect("time");
        let gemini = gemini_from_output(output, reset - 1000, reset - 900);
        assert_eq!(gemini["known"], true);
        assert_eq!(gemini["weekly"], true);
        assert_eq!(gemini["remaining_percent"], 41);
        assert_eq!(gemini["used_percent"], 59);
        assert_eq!(gemini["resets_at"], reset);
        assert_eq!(gemini["observed_at"], reset - 1000);

        assert_eq!(gemini_from_output("not json", 1, 2)["known"], false);
        assert_eq!(
            gemini_from_output("{\"status\":\"ERROR\"}", 1, 2)["known"],
            false
        );
    }

    #[test]
    fn times_are_converted_to_seconds() {
        assert_eq!(parse_time_seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_time_seconds("2000-03-01T00:00:00Z"),
            Some(951_868_800)
        );
        assert_eq!(
            parse_time_seconds("2024-02-29T12:00:00Z"),
            Some(1_709_208_000)
        );
        assert_eq!(
            parse_time_seconds("2024-02-29T21:00:00.123456+09:00"),
            Some(1_709_208_000)
        );
        assert_eq!(
            parse_time_seconds("2024-02-29T07:00:00-05:00"),
            Some(1_709_208_000)
        );
        assert_eq!(parse_time_seconds("soon"), None);
    }

    #[test]
    fn a_fetched_value_is_remembered_for_a_while() {
        let cache: Cached = Mutex::new(None);
        let mut calls = 0;
        let mut fetch = |now: i64| {
            cached(&cache, now, || {
                calls += 1;
                Ok(format!("value {calls}"))
            })
        };
        assert_eq!(fetch(1000), (1000, Ok("value 1".to_string())));
        assert_eq!(
            fetch(1000 + CACHE_SECONDS - 1),
            (1000, Ok("value 1".to_string()))
        );
        let later = 1000 + CACHE_SECONDS;
        assert_eq!(fetch(later), (later, Ok("value 2".to_string())));
    }
}
