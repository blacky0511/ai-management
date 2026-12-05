#!/usr/bin/env python3
"""
Antigravity <-> Telegram persistent session bridge (@elvinv22_bot).

Security:
- Bot token is read ONLY from AGY_TELEGRAM_BOT_TOKEN env var (loaded from Windows Credential Manager).
- Strictly restricted to AGY_TELEGRAM_ALLOWED_CHAT_IDS (owner private chat only).
- Never logs or prints the bot token.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

BOT_TOKEN = os.environ.get("AGY_TELEGRAM_BOT_TOKEN", "").strip()
ALLOWED_CHAT_IDS = {
    x.strip()
    for x in os.environ.get("AGY_TELEGRAM_ALLOWED_CHAT_IDS", "6803453507").split(",")
    if x.strip()
}
AGY_EXE = os.environ.get(
    "AGY_EXE",
    os.path.join(os.environ.get("LOCALAPPDATA", ""), "agy", "bin", "agy.exe"),
)
WORKSPACE = os.environ.get(
    "AGY_WORKSPACE",
    r"C:\Users\앤기브마케팅\workspace\ai-management",
)
STATE_DIR = Path(os.environ.get("USERPROFILE", ".")) / ".v2-worker"
STATE_FILE = STATE_DIR / "agy-telegram-state.json"
UPLOAD_DIR = STATE_DIR / "agy-telegram-uploads"
HANDOFF_TRANSCRIPT = (
    r"C:\Users\앤기브마케팅\.gemini\antigravity\brain"
    r"\9203c5dd-7ca8-44b7-a012-90cde0f214cf\.system_generated\logs\transcript.jsonl"
)

TOKEN_RE = re.compile(r"\b\d{8,12}:[A-Za-z0-9_-]{25,}\b")


def redact(text: str) -> str:
    if not text:
        return text
    cleaned = TOKEN_RE.sub("[REDACTED_BOT_TOKEN]", text)
    if BOT_TOKEN:
        cleaned = cleaned.replace(BOT_TOKEN, "[REDACTED_BOT_TOKEN]")
    return cleaned


def log(msg: str) -> None:
    ts = time.strftime("%Y-%m-%d %H:%M:%S")
    print(f"[{ts}] {redact(msg)}", flush=True)


def load_state() -> dict[str, Any]:
    STATE_DIR.mkdir(parents=True, exist_ok=True)
    if STATE_FILE.exists():
        try:
            return json.loads(STATE_FILE.read_text(encoding="utf-8"))
        except Exception:
            pass
    return {"offset": 0, "conversations": {}}


def save_state(state: dict[str, Any]) -> None:
    STATE_DIR.mkdir(parents=True, exist_ok=True)
    tmp = STATE_FILE.with_suffix(".tmp")
    tmp.write_text(json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8")
    tmp.replace(STATE_FILE)


def tg_api(method: str, payload: dict[str, Any] | None = None, timeout: int = 35) -> dict[str, Any]:
    url = f"https://api.telegram.org/bot{BOT_TOKEN}/{method}"
    data = None
    headers = {}
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json; charset=utf-8"
    req = urllib.request.Request(url, data=data, headers=headers, method="POST" if data else "GET")
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8"))


def tg_send_text(chat_id: str, text: str, reply_to: int | None = None) -> None:
    safe = redact(text).strip() or "(빈 응답)"
    chunk_size = 3900
    parts = [safe[i : i + chunk_size] for i in range(0, len(safe), chunk_size)]
    for idx, part in enumerate(parts):
        payload: dict[str, Any] = {
            "chat_id": chat_id,
            "text": part,
            "disable_web_page_preview": True,
        }
        if idx == 0 and reply_to:
            payload["reply_to_message_id"] = reply_to
        try:
            tg_api("sendMessage", payload, timeout=20)
        except Exception as exc:
            log(f"sendMessage error: {exc}")


def tg_download_photo(file_id: str) -> str | None:
    try:
        info = tg_api("getFile", {"file_id": file_id}, timeout=20)
        file_path = info.get("result", {}).get("file_path")
        if not file_path:
            return None
        UPLOAD_DIR.mkdir(parents=True, exist_ok=True)
        ext = Path(file_path).suffix or ".jpg"
        local = UPLOAD_DIR / f"tg_{int(time.time() * 1000)}{ext}"
        dl_url = f"https://api.telegram.org/file/bot{BOT_TOKEN}/{urllib.parse.quote(file_path)}"
        with urllib.request.urlopen(dl_url, timeout=30) as resp:
            local.write_bytes(resp.read())
        return str(local)
    except Exception as exc:
        log(f"photo download failed: {exc}")
        return None


def start_typing_loop(chat_id: str, stop_evt: threading.Event) -> threading.Thread:
    def _loop() -> None:
        while not stop_evt.is_set():
            try:
                tg_api("sendChatAction", {"chat_id": chat_id, "action": "typing"}, timeout=10)
            except Exception:
                pass
            stop_evt.wait(4.0)

    t = threading.Thread(target=_loop, daemon=True)
    t.start()
    return t


def build_first_turn_prompt(user_prompt: str) -> str:
    return (
        "[텔레그램 세션 연동 안내]\n"
        f"- 이 대화는 대표님이 텔레그램(@elvinv22_bot)으로 연결한 Antigravity 작업 세션입니다.\n"
        f"- 작업 폴더: {WORKSPACE}\n"
        f"- 직전 데스크톱 Antigravity 세션(9203c5dd-7ca8-44b7-a012-90cde0f214cf)에서는 "
        "조사병단 V2(OMP 라우팅, 엘빈 직접 하기 텔레그램 연동 직통 채팅, 전체 직원 gpt-6.2-sol high 일괄 변경, "
        "차단 경보 확인 완료 필터 수정) 작업을 완료했습니다.\n"
        f"- 직전 세션 상세 기록이 필요하면 다음 파일을 읽을 수 있습니다: {HANDOFF_TRANSCRIPT}\n"
        "- 텔레그램에서 읽기 편하게 초등학생 5학년 눈높이로 답변하세요: 맨 위에 쉬운 일상 비유 1~2줄로 먼저 설명하고, 개발 용어마다 괄호로 쉬운 비유를 붙이세요.\n"
        "- 객관성·반론 의무(아첨 금지): 설계·선택 질문에서 비효율·복잡화·위험이 보이면 무조건 맞장구치지 말고 첫 줄에서 '비추천 / 문제 있음'을 근거와 함께 말하세요. 새로운 사실 근거 없이 기존 추천을 뒤집지 마세요.\n"
        "- 실제 코드/명령 작업 요청이면 직접 실행한 뒤 ① 바뀐 것(쉬운 말) ② 확인한 것(실제 실행 결과) ③ AI가 혼자 가정한 것·대표님 선택지 3단으로 보고하세요.\n\n"
        f"[대표님 메시지]\n{user_prompt}"
    )


def run_agy_turn(conv_id: str | None, prompt: str) -> tuple[str | None, str]:
    cmd = [
        AGY_EXE,
        "--output-format",
        "json",
        "--dangerously-skip-permissions",
    ]
    actual_prompt = prompt
    if conv_id:
        cmd.extend(["--resume", conv_id])
    else:
        actual_prompt = build_first_turn_prompt(prompt)
    cmd.extend(["-p", actual_prompt])

    env = os.environ.copy()
    env.pop("AGY_TELEGRAM_BOT_TOKEN", None)
    env["PYTHONUTF8"] = "1"

    turn_timeout = int(os.environ.get("AGY_TURN_TIMEOUT_SECONDS", "1200") or "1200")
    proc = subprocess.run(
        cmd,
        cwd=WORKSPACE,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=max(60, turn_timeout),
    )
    stdout = (proc.stdout or "").strip()
    stderr = (proc.stderr or "").strip()

    # Parse last JSON object line from stdout
    parsed: dict[str, Any] | None = None
    for line in reversed(stdout.splitlines()):
        line_s = line.strip()
        if line_s.startswith("{") and line_s.endswith("}"):
            try:
                parsed = json.loads(line_s)
                break
            except Exception:
                continue
    if parsed is None and stdout.startswith("{"):
        try:
            parsed = json.loads(stdout)
        except Exception:
            parsed = None

    if parsed:
        new_conv = parsed.get("conversation_id") or conv_id
        reply = (parsed.get("response") or parsed.get("result") or "").strip()
        if not reply and parsed.get("error"):
            reply = f"오류가 발생했습니다: {parsed.get('error')}"
        return new_conv, reply or "(응답 텍스트가 비어 있습니다)"

    if proc.returncode != 0:
        err_preview = (stderr or stdout or f"exit code {proc.returncode}")[:600]
        return conv_id, f"Antigravity 실행 중 오류가 발생했습니다:\n{err_preview}"

    return conv_id, stdout or "(응답이 비어 있습니다)"


def handle_message(state: dict[str, Any], msg: dict[str, Any]) -> None:
    chat = msg.get("chat") or {}
    chat_id = str(chat.get("id") or "")
    msg_id = msg.get("message_id")
    if not chat_id:
        return
    if chat_id not in ALLOWED_CHAT_IDS:
        log(f"Ignored unauthorized chat_id={chat_id}")
        return

    text = (msg.get("text") or msg.get("caption") or "").strip()
    photo_path: str | None = None
    photos = msg.get("photo")
    if isinstance(photos, list) and photos:
        best = photos[-1]
        if isinstance(best, dict) and best.get("file_id"):
            photo_path = tg_download_photo(str(best["file_id"]))

    if not text and not photo_path:
        return

    convs: dict[str, str] = state.setdefault("conversations", {})
    cur_conv = convs.get(chat_id)

    if text in ("/start", "/help"):
        status_line = f"현재 이어진 세션: {cur_conv[:8]}..." if cur_conv else "첫 메시지를 보내면 직전 작업 맥락을 이어받아 바로 시작합니다."
        tg_send_text(
            chat_id,
            "**[햄봇]** Antigravity 텔레그램 브릿지가 연결되었습니다!\n\n"
            f"• 작업 폴더: ai-management\n"
            f"• {status_line}\n"
            "• 명령어: /status (세션 확인), /new (새 세션 시작)\n\n"
            "평소처럼 편하게 말씀하시거나 캡처 사진을 보내시면 PC에서 바로 처리하고 답장해 드립니다.",
            reply_to=msg_id,
        )
        return

    if text == "/status":
        tg_send_text(
            chat_id,
            f"연결 상태: 정상 실행 중\n"
            f"세션 ID: {cur_conv or '(아직 미생성 — 첫 메시지 시 자동 생성)'}\n"
            f"작업 폴더: {WORKSPACE}",
            reply_to=msg_id,
        )
        return

    if text == "/new":
        convs.pop(chat_id, None)
        save_state(state)
        tg_send_text(
            chat_id,
            "새 세션을 시작하도록 초기화했습니다. 다음 메시지부터 새 Antigravity 대화로 이어집니다.",
            reply_to=msg_id,
        )
        return

    prompt = text
    if photo_path:
        photo_note = f"[첨부 이미지 로컬 경로: {photo_path} — read_file로 확인 가능]"
        prompt = f"{prompt}\n\n{photo_note}" if prompt else f"첨부한 이미지를 확인하고 답변해 주세요.\n\n{photo_note}"

    log(f"Processing chat_id={chat_id} conv={cur_conv or 'NEW'} len={len(prompt)}")
    stop_evt = threading.Event()
    start_typing_loop(chat_id, stop_evt)
    try:
        new_conv, reply = run_agy_turn(cur_conv, prompt)
        if new_conv:
            convs[chat_id] = new_conv
            save_state(state)
        tg_send_text(chat_id, reply, reply_to=msg_id)
        log(f"Replied chat_id={chat_id} conv={new_conv} reply_len={len(reply)}")
    except subprocess.TimeoutExpired:
        tg_send_text(chat_id, "작업이 10분을 넘어 시간 초과로 중단되었습니다. 범위를 나눠서 다시 요청해 주세요.", reply_to=msg_id)
    except Exception as exc:
        log(f"handle_message error: {exc}")
        tg_send_text(chat_id, f"처리 중 오류가 발생했습니다: {exc}", reply_to=msg_id)
    finally:
        stop_evt.set()


def main() -> int:
    if not BOT_TOKEN:
        log("ERROR: AGY_TELEGRAM_BOT_TOKEN is empty.")
        return 1
    if not Path(AGY_EXE).exists():
        log(f"ERROR: agy.exe not found at {AGY_EXE}")
        return 1

    me = tg_api("getMe", timeout=15)
    username = me.get("result", {}).get("username", "unknown")
    log(f"Bridge started for @{username} (allowed={sorted(ALLOWED_CHAT_IDS)}, workspace={WORKSPACE})")

    state = load_state()
    offset = int(state.get("offset") or 0)

    while True:
        try:
            res = tg_api(
                "getUpdates",
                {"offset": offset, "timeout": 25, "allowed_updates": ["message"]},
                timeout=35,
            )
            updates = res.get("result") or []
            for upd in updates:
                uid = int(upd.get("update_id") or 0)
                if uid >= offset:
                    offset = uid + 1
                    state["offset"] = offset
                    save_state(state)
                msg = upd.get("message")
                if isinstance(msg, dict):
                    handle_message(state, msg)
        except urllib.error.URLError as exc:
            log(f"Network error: {exc}; retrying in 3s")
            time.sleep(3)
        except Exception as exc:
            log(f"Poll loop error: {exc}; retrying in 3s")
            time.sleep(3)


if __name__ == "__main__":
    raise SystemExit(main())
