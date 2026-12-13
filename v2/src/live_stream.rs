//! In-memory live token & status event hub for Server-Sent Events (SSE) streaming of Elvin
//! chat turns (`agy --output-format stream-json` -> `GET /api/v1/elvin/stream/<key>`).
//!
//! Zero external dependencies (`std::sync::{Arc, Condvar, Mutex, OnceLock}`):
//! - Background dispatch / consult threads publish `status`, `tool`, `delta`, `session`,
//!   `linked_task`, `done`, and `error` events keyed by `dispatch_id` or `task_id`.
//! - HTTP SSE handlers block on the channel's `Condvar` with zero busy-polling and flush
//!   each event immediately over `TcpStream`.
//! - Closed channels older than `CLOSED_STREAM_TTL` are pruned automatically so memory stays
//!   strictly bounded.

use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_EVENTS_PER_STREAM: usize = 4_096;
const CLOSED_STREAM_TTL: Duration = Duration::from_secs(600);
const OPEN_STALE_STREAM_TTL: Duration = Duration::from_secs(3_600);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LiveStreamEvent {
    pub seq: u64,
    pub kind: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    pub at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct StreamBatch {
    pub events: Vec<LiveStreamEvent>,
    pub closed: bool,
}

struct StreamState {
    next_seq: u64,
    events: Vec<LiveStreamEvent>,
    closed: bool,
    created_at: Instant,
    closed_at: Option<Instant>,
}

struct StreamChannel {
    state: Mutex<StreamState>,
    cvar: Condvar,
}

impl StreamChannel {
    fn new() -> Self {
        Self {
            state: Mutex::new(StreamState {
                next_seq: 1,
                events: Vec::new(),
                closed: false,
                created_at: Instant::now(),
                closed_at: None,
            }),
            cvar: Condvar::new(),
        }
    }
}

fn registry() -> &'static Mutex<HashMap<String, Arc<StreamChannel>>> {
    static REG: OnceLock<Mutex<HashMap<String, Arc<StreamChannel>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn prune_stale(map: &mut HashMap<String, Arc<StreamChannel>>) {
    let now = Instant::now();
    map.retain(|_, ch| {
        let Ok(st) = ch.state.lock() else {
            return false;
        };
        if let Some(closed_at) = st.closed_at {
            now.saturating_duration_since(closed_at) < CLOSED_STREAM_TTL
        } else {
            now.saturating_duration_since(st.created_at) < OPEN_STALE_STREAM_TTL
        }
    });
}

fn get_or_create(key: &str) -> Option<Arc<StreamChannel>> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
    if map.len() > 64 {
        prune_stale(&mut map);
    }
    Some(
        map.entry(trimmed.to_string())
            .or_insert_with(|| Arc::new(StreamChannel::new()))
            .clone(),
    )
}

fn push_event(
    key: &str,
    kind: &str,
    text: String,
    stage: Option<String>,
    linked_task_id: Option<String>,
    conversation_id: Option<String>,
    close_channel: bool,
) {
    let Some(ch) = get_or_create(key) else {
        return;
    };
    let mut st = ch.state.lock().unwrap_or_else(|e| e.into_inner());
    if st.closed {
        return;
    }
    let seq = st.next_seq;
    st.next_seq += 1;
    // Coalesce back-to-back `delta` events only when approaching the buffer cap so long streams
    // never blow memory while preserving smooth token streaming for normal turns.
    if kind == "delta" && st.events.len() >= MAX_EVENTS_PER_STREAM - 32 {
        if let Some(last) = st.events.last_mut() {
            if last.kind == "delta" {
                last.text.push_str(&text);
                last.seq = seq;
                last.at_ms = now_ms();
                if close_channel {
                    st.closed = true;
                    st.closed_at = Some(Instant::now());
                }
                ch.cvar.notify_all();
                return;
            }
        }
    }
    if st.events.len() < MAX_EVENTS_PER_STREAM {
        st.events.push(LiveStreamEvent {
            seq,
            kind: kind.to_string(),
            text,
            stage,
            linked_task_id,
            conversation_id,
            at_ms: now_ms(),
        });
    }
    if close_channel {
        st.closed = true;
        st.closed_at = Some(Instant::now());
    }
    ch.cvar.notify_all();
}

pub fn publish_status(key: &str, stage: &str, text: impl Into<String>) {
    push_event(
        key,
        "status",
        text.into(),
        Some(stage.to_string()),
        None,
        None,
        false,
    );
}

pub fn publish_tool(key: &str, text: impl Into<String>) {
    push_event(
        key,
        "tool",
        text.into(),
        Some("tool".to_string()),
        None,
        None,
        false,
    );
}

pub fn publish_log(key: &str, text: impl Into<String>) {
    let raw = text.into();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    let Some(safe) = crate::providers::redact_secrets_in_text(trimmed) else {
        return;
    };
    let clipped: String = safe.chars().take(220).collect();
    push_event(
        key,
        "log",
        clipped,
        Some("log".to_string()),
        None,
        None,
        false,
    );
}

pub fn publish_delta(key: &str, delta: impl Into<String>) {
    let d = delta.into();
    if d.is_empty() {
        return;
    }
    push_event(key, "delta", d, None, None, None, false);
}

pub fn publish_session(key: &str, conversation_id: impl Into<String>) {
    let cid = conversation_id.into();
    if cid.trim().is_empty() {
        return;
    }
    push_event(key, "session", String::new(), None, None, Some(cid), false);
}

pub fn publish_linked_task(key: &str, task_id: impl Into<String>, text: impl Into<String>) {
    let tid = task_id.into();
    if tid.trim().is_empty() {
        return;
    }
    push_event(
        key,
        "linked_task",
        text.into(),
        Some("linked".to_string()),
        Some(tid),
        None,
        false,
    );
}

pub fn close_done(key: &str, text: impl Into<String>) {
    push_event(
        key,
        "done",
        text.into(),
        Some("done".to_string()),
        None,
        None,
        true,
    );
}

pub fn close_error(key: &str, text: impl Into<String>) {
    push_event(
        key,
        "error",
        text.into(),
        Some("error".to_string()),
        None,
        None,
        true,
    );
}

/// Waits up to `timeout` for events newer than `after_seq` on `key`.
pub fn wait_next(key: &str, after_seq: u64, timeout: Duration) -> StreamBatch {
    let Some(ch) = get_or_create(key) else {
        return StreamBatch {
            events: Vec::new(),
            closed: true,
        };
    };
    let mut st = ch.state.lock().unwrap_or_else(|e| e.into_inner());
    let has_new = |s: &StreamState| s.events.iter().any(|e| e.seq > after_seq);
    if !has_new(&st) && !st.closed {
        let (guard, _) = ch
            .cvar
            .wait_timeout(st, timeout)
            .unwrap_or_else(|e| e.into_inner());
        st = guard;
    }
    let events: Vec<LiveStreamEvent> = st
        .events
        .iter()
        .filter(|e| e.seq > after_seq)
        .cloned()
        .collect();
    StreamBatch {
        events,
        closed: st.closed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_stream_publishes_and_delivers_ordered_events_until_closed() {
        let key = format!("test-stream-{}", uuid::Uuid::new_v4());
        publish_status(&key, "classify", "엘빈이 의도 파악 중...");
        publish_session(&key, "conv-abc-123");
        publish_log(&key, "파일 수정 중: v2/src/server.rs");
        publish_delta(&key, "안녕");
        publish_delta(&key, "하세요!");
        publish_linked_task(&key, "task-999", "심층 상담 시작");
        close_done(&key, "완료");
        // Events published after close are ignored.
        publish_delta(&key, "ignored");

        let batch = wait_next(&key, 0, Duration::from_millis(50));
        assert!(batch.closed);
        assert_eq!(batch.events.len(), 7);
        assert_eq!(batch.events[0].kind, "status");
        assert_eq!(
            batch.events[1].conversation_id.as_deref(),
            Some("conv-abc-123")
        );
        assert_eq!(batch.events[2].kind, "log");
        assert_eq!(batch.events[3].text, "안녕");
        assert_eq!(batch.events[4].text, "하세요!");
        assert_eq!(batch.events[5].linked_task_id.as_deref(), Some("task-999"));
        assert_eq!(batch.events[6].kind, "done");

        // Waiting after the final seq returns empty + closed immediately.
        let tail = wait_next(
            &key,
            batch.events.last().unwrap().seq,
            Duration::from_millis(50),
        );
        assert!(tail.closed);
        assert!(tail.events.is_empty());
    }
}
