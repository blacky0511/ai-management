"""Aside-browser-only runner for daily Sellclub request_maket posting.

Never uses raw HTTP requests or non-Aside browsers: every browser action runs
inside a single `aside repl --file -` session. Credentials are read in-memory
only from Windows Credential Manager (`ScoutOffice/Sellclub/Account`) and never
printed to stdout, stderr, or disk.
"""

from __future__ import annotations

import argparse
import ctypes
import datetime
import json
import os
import subprocess
import sys
import time
from ctypes import wintypes

CRED_TARGET = "ScoutOffice/Sellclub/Account"
POST_SUBJECT = "N사 010 비실명 번호인증 업체 찾습니다"
POST_CONTENT = "\n".join(
    [
        "N사 010 비실명 번호인증 업체 찾습니다!!",
        "작업 방식 가장 쉽고 작업 속도 가장 빠를 겁니다.",
        "장기적으로 갈 관계가 되었으면 합니다!",
        "",
        "하루 물량 500개 이상",
        "세금계산서 발행 가능한 곳으로 알아보고 있습니다",
        "터무니없는 가격 사절",
        "",
        "ㅌㄹ plpu0326",
    ]
)


class CREDENTIALW(ctypes.Structure):
    _fields_ = [
        ("Flags", wintypes.DWORD),
        ("Type", wintypes.DWORD),
        ("TargetName", wintypes.LPWSTR),
        ("Comment", wintypes.LPWSTR),
        ("LastWritten", wintypes.FILETIME),
        ("CredentialBlobSize", wintypes.DWORD),
        ("CredentialBlob", ctypes.c_void_p),
        ("Persist", wintypes.DWORD),
        ("AttributeCount", wintypes.DWORD),
        ("Attributes", ctypes.c_void_p),
        ("TargetAlias", wintypes.LPWSTR),
        ("UserName", wintypes.LPWSTR),
    ]


def read_windows_credential(target: str) -> tuple[str, str]:
    advapi32 = ctypes.WinDLL("advapi32", use_last_error=True)
    advapi32.CredReadW.argtypes = [
        wintypes.LPCWSTR,
        wintypes.DWORD,
        wintypes.DWORD,
        ctypes.POINTER(ctypes.POINTER(CREDENTIALW)),
    ]
    advapi32.CredReadW.restype = wintypes.BOOL
    advapi32.CredFree.argtypes = [ctypes.c_void_p]

    ptr = ctypes.POINTER(CREDENTIALW)()
    if not advapi32.CredReadW(target, 1, 0, ctypes.byref(ptr)):
        raise RuntimeError(
            f"Windows Credential Manager에서 '{target}' 자격증명을 찾지 못했습니다 (winerr={ctypes.get_last_error()})."
        )
    try:
        cred = ptr.contents
        user = cred.UserName or ""
        blob = ctypes.string_at(cred.CredentialBlob, cred.CredentialBlobSize)
        pw = blob.decode("utf-16-le")
    finally:
        advapi32.CredFree(ptr)
    if not user or not pw:
        raise RuntimeError(f"자격증명 '{target}'의 아이디 또는 비밀번호가 비어 있습니다.")
    return user, pw


def find_aside_exe() -> str:
    local_app_data = os.environ.get("LOCALAPPDATA", "")
    current = os.path.join(local_app_data, "Aside", "CLI", "current", "aside.exe")
    if os.path.isfile(current):
        return current
    return "aside"


def kst_today_yy_mm_dd() -> tuple[str, str]:
    kst = datetime.timezone(datetime.timedelta(hours=9))
    now = datetime.datetime.now(kst)
    return now.strftime("%y-%m-%d"), now.strftime("%Y-%m-%d")


def build_repl_script(mb_id: str, mb_pw: str, today_yymmdd: str, dry_run: bool) -> str:
    return f"""
const MB_ID = {json.dumps(mb_id)};
const MB_PW = {json.dumps(mb_pw)};
const TODAY_YYMMDD = {json.dumps(today_yymmdd)};
const SUBJECT = {json.dumps(POST_SUBJECT)};
const CONTENT = {json.dumps(POST_CONTENT)};
const DRY_RUN = {json.dumps(dry_run)};

const result = {{
  ok: false,
  action: "init",
  loggedIn: false,
  reloggedIn: false,
  pointsBefore: null,
  pointsAfter: null,
  alreadyPostedToday: false,
  postUrl: null,
  dialogs: [],
  error: null,
}};

let p = null;
try {{
  p = await openTab("https://sellclub.co.kr/community/");
  p.on("dialog", async d => {{
    result.dialogs.push(d.message());
    await d.accept().catch(() => {{}});
  }});

  const checkLoggedIn = async () => await p.evaluate(() =>
    !!document.querySelector('a[href*="logout"]') && !document.querySelector('input[name="mb_id"]')
  );

  result.loggedIn = await checkLoggedIn();

  if (!result.loggedIn) {{
    for (let attempt = 1; attempt <= 2; attempt++) {{
      const hasCaptcha = await p.evaluate(() =>
        !!document.querySelector('#captcha, img[src*="kcaptcha"], iframe[src*="recaptcha"]')
      );
      if (hasCaptcha) {{
        result.error = "로그인 화면에서 캡차가 감지되어 즉시 중단했습니다.";
        break;
      }}
      await p.locator('input[name="mb_id"]').click();
      await p.locator('input[name="mb_id"]').fill(MB_ID);
      await p.locator('input[name="mb_password"]').click().catch(() => {{}});
      await p.locator('input[name="mb_password"]').fill(MB_PW);
      await p.locator('input[name="id_save"]').check().catch(() => {{}});
      await p.locator('input[alt="로그인"]').click().catch(() => {{}});
      await sleep(1500);
      await p.goto("https://sellclub.co.kr/community/bbs/board.php?bo_table=request_maket", {{ waitUntil: "domcontentloaded" }}).catch(() => {{}});
      await sleep(500);
      result.loggedIn = await checkLoggedIn();
      if (result.loggedIn) {{
        result.reloggedIn = true;
        break;
      }}
      await p.goto("https://sellclub.co.kr/community/", {{ waitUntil: "domcontentloaded" }}).catch(() => {{}});
    }}
  }}

  if (!result.loggedIn) {{
    if (!result.error) result.error = "셀클럽 무인 재로그인에 2회 실패했습니다.";
  }} else {{
    const searchUrl = "https://sellclub.co.kr/community/bbs/board.php?bo_table=request_maket&sca=&sfl=mb_id%2C1&stx=" + encodeURIComponent(MB_ID);
    await p.goto(searchUrl, {{ waitUntil: "domcontentloaded" }});
    const boardInfo = await p.evaluate((args) => {{
      const txt = document.body?.innerText || "";
      const ptMatch = txt.match(/P\\s*([0-9,]+)\\s*점/);
      const points = ptMatch ? parseInt(ptMatch[1].replace(/,/g, ""), 10) : null;
      const rows = Array.from(document.querySelectorAll("tr"));
      let todayLink = null;
      const hhmmRe = /(^|\s)([01]\d|2[0-3]):[0-5]\d(\s|$)/;
      for (const tr of rows) {{
        const rowText = tr.innerText || "";
        const isTodayRow = rowText.includes(args.today) || hhmmRe.test(rowText);
        if (isTodayRow && rowText.includes("N사 010")) {{
          const a = tr.querySelector('a[href*="wr_id="]');
          if (a) {{
            todayLink = a.href;
            break;
          }}
        }}
      }}
      return {{ points, todayLink }};
    }}, {{ today: TODAY_YYMMDD }});

    result.pointsBefore = boardInfo.points;

    if (boardInfo.todayLink) {{
      result.ok = true;
      result.action = "already_posted_today";
      result.alreadyPostedToday = true;
      result.postUrl = boardInfo.todayLink;
      result.pointsAfter = boardInfo.points;
    }} else if (boardInfo.points !== null && boardInfo.points < 50) {{
      result.action = "blocked_low_points";
      result.error = `잔여 포인트(${{boardInfo.points}}점)가 50점 미만이라 발행을 중단했습니다.`;
    }} else {{
      await p.goto("https://sellclub.co.kr/community/bbs/write.php?bo_table=request_maket", {{ waitUntil: "domcontentloaded" }});
      await p.locator('input[name="wr_1"][value="3"]').check();
      await p.locator('select[name="ca_name"]').selectOption("홍보/마케팅");
      await p.locator('select[name="wr_9"]').selectOption("on");
      await p.locator('select[name="ext6_00"]').selectOption("의뢰합니다");
      await p.locator('input[name="ext6_01"]').fill("쪽지연락");
      await p.locator('input[name="wr_subject"]').fill(SUBJECT);
      await p.locator('textarea[name="wr_content"]').fill(CONTENT);

      if (DRY_RUN) {{
        result.ok = true;
        result.action = "dry_run_ready";
        result.pointsAfter = boardInfo.points;
      }} else {{
        await p.locator('#btn_submit').click().catch(() => {{}});
        for (let i = 0; i < 16; i++) {{
          await sleep(500);
          const u = p.url();
          if (u.includes("board.php") && u.includes("wr_id=")) break;
        }}
        let finalUrl = p.url();
        if (!(finalUrl.includes("board.php") && finalUrl.includes("wr_id="))) {{
          // Re-check author's list in case redirect finished slightly later
          await p.goto(searchUrl, {{ waitUntil: "domcontentloaded" }}).catch(() => {{}});
          finalUrl = await p.evaluate((args) => {{
            const hhmmRe = /(^|\s)([01]\d|2[0-3]):[0-5]\d(\s|$)/;
            for (const tr of Array.from(document.querySelectorAll("tr"))) {{
              const rowText = tr.innerText || "";
              const isTodayRow = rowText.includes(args.today) || hhmmRe.test(rowText);
              if (isTodayRow && rowText.includes("N사 010")) {{
                const a = tr.querySelector('a[href*="wr_id="]');
                if (a) return a.href;
              }}
            }}
            return location.href;
          }}, {{ today: TODAY_YYMMDD }});
        }}
        const afterPts = await p.evaluate(() => {{
          const txt = document.body?.innerText || "";
          const m = txt.match(/P\\s*([0-9,]+)\\s*점/);
          return m ? parseInt(m[1].replace(/,/g, ""), 10) : null;
        }});
        result.pointsAfter = afterPts;
        if (finalUrl.includes("board.php") && finalUrl.includes("wr_id=")) {{
          result.ok = true;
          result.action = "published";
          result.postUrl = finalUrl;
        }} else {{
          result.action = "submit_unconfirmed";
          result.error = "제출 후 게시글 URL(wr_id)을 확인하지 못했습니다: " + finalUrl;
        }}
      }}
    }}
  }}
}} catch (err) {{
  result.error = String(err && err.message ? err.message : err);
}} finally {{
  if (p) {{
    await p.close().catch(() => {{}});
  }}
}}
console.log("SELLCLUB_RESULT:" + JSON.stringify(result));
"""


def run_once(aside_exe: str, script: str) -> tuple[int, dict | None, str]:
    proc = subprocess.run(
        [aside_exe, "repl", "--file", "-"],
        input=script,
        text=True,
        capture_output=True,
        encoding="utf-8",
        timeout=120,
    )
    parsed = None
    for line in proc.stdout.splitlines():
        if line.startswith("SELLCLUB_RESULT:"):
            try:
                parsed = json.loads(line[len("SELLCLUB_RESULT:") :])
            except json.JSONDecodeError:
                pass
    err_hint = (proc.stderr or "").strip()
    return proc.returncode, parsed, err_hint


def main() -> int:
    parser = argparse.ArgumentParser(description="Aside-only Sellclub request_maket poster")
    parser.add_argument("--dry-run", action="store_true", help="Check login, points, duplicate, and form fields without submitting")
    args = parser.parse_args()

    mb_id, mb_pw = read_windows_credential(CRED_TARGET)
    today_yymmdd, today_iso = kst_today_yy_mm_dd()
    aside_exe = find_aside_exe()
    script = build_repl_script(mb_id, mb_pw, today_yymmdd, args.dry_run)

    last_err = ""
    for attempt in range(1, 3):
        t0 = time.time()
        code, parsed, stderr_text = run_once(aside_exe, script)
        elapsed = round(time.time() - t0, 1)
        if parsed is not None:
            parsed["dateKst"] = today_iso
            parsed["elapsedSec"] = elapsed
            parsed["attempt"] = attempt
            print(json.dumps(parsed, ensure_ascii=False, indent=2))
            return 0 if parsed.get("ok") else 1
        last_err = stderr_text[:400] or f"aside repl exited with code {code}"
        if attempt == 1 and ("127.0.0.1:21420" in last_err or "not connected" in last_err.lower() or "bridge" in last_err.lower()):
            time.sleep(4)
            continue
        break

    print(
        json.dumps(
            {
                "ok": False,
                "action": "aside_connection_failed",
                "dateKst": today_iso,
                "error": last_err,
            },
            ensure_ascii=False,
            indent=2,
        )
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
