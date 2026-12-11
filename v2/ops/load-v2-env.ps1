# Shared runtime environment loader for V2 Survey Corps HQ.
# Reads non-secret User environment variables and loads the Telegram Bot token
# directly from Windows Credential Manager into process memory only (never logged or written to disk).

$ErrorActionPreference = "Stop"

foreach ($k in @(
  "V2_INFERHUB_BASE_URL",
  "V2_INFERHUB_DEEPSEEK_MODEL_ID",
  "V2_INFERHUB_KIMI_MODEL_ID",
  "INFERHUB_API_KEY",
  "DSH_INFERHUB_API_KEY",
  "V2_CODEX_COMMAND",
  "V2_CODEX_MODEL_ID",
  "V2_CLAUDE_COMMAND",
  "V2_CLAUDE_MODEL_ID",
  "V2_AGY_COMMAND",
  "V2_GEMINI_COMMAND",
  "V2_GEMINI_MODEL_ID",
  "V2_OMP_COMMAND",
  "V2_OMP_MODEL_ID",
  "V2_OMP_HOME",
  "V2_OMP_ROUTING",
  "V2_API_TOKEN",
  "V2_ADMIN_USERNAME",
  "V2_ADMIN_PASSWORD",
  "V2_ADMIN_PASSWORD_SHA256",
  "V2_REQUIRE_LOCAL_AUTH",
  "V2_SESSION_SECRET",
  "V2_PUBLIC_URL",
  "V2_TELEGRAM_ALLOWED_CHAT_IDS"
)) {
  $val = [Environment]::GetEnvironmentVariable($k, "User")
  if (-not [string]::IsNullOrWhiteSpace($val)) {
    Set-Item -Path "Env:$k" -Value $val
  }
}

# Dedicated config homes for the subscription CLIs (D-027): Claude and Gemini (agy) read
# their settings, memory files, hooks, skills and MCP servers from these folders instead of
# the owner's personal ~/.claude and ~/.gemini. Each folder has its own sign-in.
# Applies to Council members and Workers alike. Set only when the folder exists, so a
# missing folder falls back to the CLI default instead of breaking sign-in.
$v2WorkerHome = Join-Path $env:USERPROFILE ".v2-worker"
$claudeWorkerHome = Join-Path $v2WorkerHome "claude-home"
if ((Test-Path (Join-Path $claudeWorkerHome ".credentials.json")) -and [string]::IsNullOrWhiteSpace($env:CLAUDE_CONFIG_DIR)) {
  $env:CLAUDE_CONFIG_DIR = $claudeWorkerHome
}
$geminiWorkerHome = Join-Path $v2WorkerHome "gemini-home"
if ((Test-Path $geminiWorkerHome) -and [string]::IsNullOrWhiteSpace($env:V2_GEMINI_HOME)) {
  $env:V2_GEMINI_HOME = $geminiWorkerHome
}
# Preserve host Rust toolchain homes explicitly so isolated V2_GEMINI_HOME child processes
# never lose `rustup`/`cargo` or trigger cold BoringSSL/dependency rebuilds.
$hostRustup = Join-Path $env:USERPROFILE ".rustup"
if ((Test-Path $hostRustup) -and [string]::IsNullOrWhiteSpace($env:RUSTUP_HOME)) {
  $env:RUSTUP_HOME = $hostRustup
}
$hostCargo = Join-Path $env:USERPROFILE ".cargo"
if ((Test-Path $hostCargo) -and [string]::IsNullOrWhiteSpace($env:CARGO_HOME)) {
  $env:CARGO_HOME = $hostCargo
}
# Antigravity(agy)를 Gemini 경로로 고정한다. V2는 agy → gemini CLI 순으로 찾는데,
# PATH 순서에 기대지 않도록 실행 파일을 직접 지정한다(2026-12-04 실측: agy 1.5.24).
$agyExe = Join-Path $env:LOCALAPPDATA "agy\bin\agy.exe"
if ((Test-Path $agyExe) -and [string]::IsNullOrWhiteSpace($env:V2_AGY_COMMAND)) {
  $env:V2_AGY_COMMAND = $agyExe
}
$ompWorkerHome = Join-Path $v2WorkerHome "omp-home"
if ((Test-Path $ompWorkerHome) -and [string]::IsNullOrWhiteSpace($env:V2_OMP_HOME)) {
  $env:V2_OMP_HOME = $ompWorkerHome
}
$ompWorkerExe = Join-Path $v2WorkerHome "omp-bin\omp.exe"
if ((Test-Path $ompWorkerExe) -and [string]::IsNullOrWhiteSpace($env:V2_OMP_COMMAND)) {
  $env:V2_OMP_COMMAND = $ompWorkerExe
}
# Central OMP routing switch: route GPT and InferHub (DeepSeek/Kimi) through OMP.
# Claude and Gemini stay on their native CLIs. Remove any provider from this list to roll it
# back to its native CLI immediately without touching employee records.
#
# Why claude-cli is NOT routed through OMP (2026-12-04, measured): the OMP worker mode runs
# with --no-tools, which also disables extension discovery. The aside-jailbreak profile's
# APPEND_SYSTEM.md therefore cannot be filtered out per provider there, so a Claude worker
# would receive the jailbreak contract even though the owner wants Claude left as-is. The
# native Claude CLI adapter uses the dedicated ~/.v2-worker/claude-home, which has no
# CLAUDE.md, so Claude keeps its stock behaviour. To route it through OMP again, add
# claude-cli here and accept that the contract applies to it in worker mode.
if ((-not [string]::IsNullOrWhiteSpace($env:V2_OMP_COMMAND)) -and [string]::IsNullOrWhiteSpace($env:V2_OMP_ROUTING)) {
  $env:V2_OMP_ROUTING = "openai-codex,inferhub"
}
# Generous worker timeout while keeping optional council/briefing waits short.
if ([string]::IsNullOrWhiteSpace($env:V2_WORKER_TIMEOUT_SECONDS)) {
  $env:V2_WORKER_TIMEOUT_SECONDS = "3600"
}
# Early idle-timeout (15 min) cuts off hung workers with zero output and zero worktree edits.
if ([string]::IsNullOrWhiteSpace($env:V2_WORKER_IDLE_TIMEOUT_SECONDS)) {
  $env:V2_WORKER_IDLE_TIMEOUT_SECONDS = "900"
}
if ([string]::IsNullOrWhiteSpace($env:V2_COUNCIL_TIMEOUT_SECONDS)) {
  $env:V2_COUNCIL_TIMEOUT_SECONDS = "300"
}
if ([string]::IsNullOrWhiteSpace($env:V2_ELVIN_CHAT_TIMEOUT_SECONDS)) {
  $env:V2_ELVIN_CHAT_TIMEOUT_SECONDS = "600"
}
if ([string]::IsNullOrWhiteSpace($env:V2_ELVIN_CONSULT_TIMEOUT_SECONDS)) {
  $env:V2_ELVIN_CONSULT_TIMEOUT_SECONDS = "1200"
}
if ([string]::IsNullOrWhiteSpace($env:V2_ELVIN_BRIEFING_TIMEOUT_SECONDS)) {
  $env:V2_ELVIN_BRIEFING_TIMEOUT_SECONDS = "300"
}
# Switch to another provider only when remaining quota is actually 0% (not while 1-5% remains).
if ([string]::IsNullOrWhiteSpace($env:V2_QUOTA_FALLBACK_MIN_REMAINING_PCT)) {
  $env:V2_QUOTA_FALLBACK_MIN_REMAINING_PCT = "0"
}
# Keep running Codex (GPT) even when subscription remaining quota hits 0%, since overage credits are available.
if ([string]::IsNullOrWhiteSpace($env:V2_CODEX_KEEP_RUNNING_WITH_CREDITS)) {
  $env:V2_CODEX_KEEP_RUNNING_WITH_CREDITS = "on"
}
# Single-orchestrator autonomous mode (Stage 4 D-046 — 100% 1-person orchestrator):
# Pre-coding 180-char automatic MoA AND automatic pre-coding 3-person Council are BOTH OFF by default
# (`V2_MOA_ADVISORY=off`, `V2_AUTO_MOA_180=off`, `V2_AUTO_PRE_COUNCIL=off`).
# 3-person Council opens ONLY when the CEO explicitly writes `[회의]`; high-risk groups
# (`payments`, `database`, `deployment`, `security`, `architecture`) go straight to coding
# and enforce mandatory post-coding cross-family AI diff review + mechanical diff guardrails.
if ([string]::IsNullOrWhiteSpace($env:V2_DIRECT_AUTOPILOT)) {
  $env:V2_DIRECT_AUTOPILOT = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_MOA_ADVISORY)) {
  $env:V2_MOA_ADVISORY = "off"
}
if ([string]::IsNullOrWhiteSpace($env:V2_AUTO_MOA_180)) {
  $env:V2_AUTO_MOA_180 = "off"
}
if ([string]::IsNullOrWhiteSpace($env:V2_AUTO_PRE_COUNCIL)) {
  $env:V2_AUTO_PRE_COUNCIL = "off"
}
if ([string]::IsNullOrWhiteSpace($env:V2_STRICT_THREE_HARD_COUNCIL)) {
  $env:V2_STRICT_THREE_HARD_COUNCIL = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_MOA_TIMEOUT_SECONDS)) {
  $env:V2_MOA_TIMEOUT_SECONDS = "300"
}
if ([string]::IsNullOrWhiteSpace($env:V2_WORKER_SELF_REPAIR)) {
  $env:V2_WORKER_SELF_REPAIR = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_SEPARATE_REPAIR_BUDGETS)) {
  $env:V2_SEPARATE_REPAIR_BUDGETS = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_GATE_REPAIR_MAX_ATTEMPTS)) {
  $env:V2_GATE_REPAIR_MAX_ATTEMPTS = "3"
}
if ([string]::IsNullOrWhiteSpace($env:V2_REVIEW_REPAIR_MAX_ATTEMPTS)) {
  $env:V2_REVIEW_REPAIR_MAX_ATTEMPTS = "1"
}
# Legacy shared repair cap. Not used while V2_SEPARATE_REPAIR_BUDGETS=on (the gate/review budgets
# above apply instead); it is the cap that takes effect when that switch is turned off.
if ([string]::IsNullOrWhiteSpace($env:V2_WORKER_SELF_REPAIR_MAX_ATTEMPTS)) {
  $env:V2_WORKER_SELF_REPAIR_MAX_ATTEMPTS = "4"
}
if ([string]::IsNullOrWhiteSpace($env:V2_ELVIN_FAST_TRACK)) {
  $env:V2_ELVIN_FAST_TRACK = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_ELVIN_SOLO_BRIEFING)) {
  $env:V2_ELVIN_SOLO_BRIEFING = "off"
}
if ([string]::IsNullOrWhiteSpace($env:V2_INDEPENDENT_REVIEW)) {
  $env:V2_INDEPENDENT_REVIEW = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_DISABLE_REVIEW_IN_FAST_GATE)) {
  $env:V2_DISABLE_REVIEW_IN_FAST_GATE = "off"
}
if ([string]::IsNullOrWhiteSpace($env:V2_REVIEW_CANDIDATE_FALLBACK)) {
  $env:V2_REVIEW_CANDIDATE_FALLBACK = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_REVIEW_RICH_EVIDENCE)) {
  $env:V2_REVIEW_RICH_EVIDENCE = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_REVIEW_REQUIRE_CRITERIA_CITATIONS)) {
  $env:V2_REVIEW_REQUIRE_CRITERIA_CITATIONS = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_REVIEW_NEEDS_CONTEXT_RECALL)) {
  $env:V2_REVIEW_NEEDS_CONTEXT_RECALL = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_INCREMENTAL_REREVIEW)) {
  $env:V2_INCREMENTAL_REREVIEW = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_FAST_NO_GATE)) {
  $env:V2_FAST_NO_GATE = "tests"
}
if ([string]::IsNullOrWhiteSpace($env:V2_CHECK_WEAKENING_SCAN)) {
  $env:V2_CHECK_WEAKENING_SCAN = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_ALLOW_FAST_ZERO_CHANGES)) {
  $env:V2_ALLOW_FAST_ZERO_CHANGES = "off"
}
if ([string]::IsNullOrWhiteSpace($env:V2_DISTINGUISH_ZERO_TESTS)) {
  $env:V2_DISTINGUISH_ZERO_TESTS = "on"
}
# Stage 3/4 (D-045 / D-046): Mechanical diff-based guardrails + Stage 4 blueprint system & same-repo
# parallel safeguards. Auto-merge hold mode is `off` since 2026-12-11 (D-047, CEO: "merge everything
# that does not conflict"): diff guardrail findings and security/architecture tasks no longer hold the
# automatic merge (findings are still scanned and recorded). Conflicts, a failing post-merge gate,
# a non-passing independent review and D-031 test weakening still hold. `critical_only` / `strict`
# restore the earlier holds.
if ([string]::IsNullOrWhiteSpace($env:V2_DIFF_GUARDRAILS)) {
  $env:V2_DIFF_GUARDRAILS = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_SECURITY_ARCH_POST_REVIEW_GATE)) {
  $env:V2_SECURITY_ARCH_POST_REVIEW_GATE = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_AUTO_MERGE_HOLD_MODE)) {
  $env:V2_AUTO_MERGE_HOLD_MODE = "off"
}
if ([string]::IsNullOrWhiteSpace($env:V2_STAGE4_BLUEPRINT)) {
  $env:V2_STAGE4_BLUEPRINT = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_BLUEPRINT_VERIFY_SYMBOLS)) {
  $env:V2_BLUEPRINT_VERIFY_SYMBOLS = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_BLUEPRINT_TIMEOUT_SECONDS)) {
  $env:V2_BLUEPRINT_TIMEOUT_SECONDS = "40"
}
if ([string]::IsNullOrWhiteSpace($env:V2_BLUEPRINT_MISMATCH_RETURN)) {
  $env:V2_BLUEPRINT_MISMATCH_RETURN = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_BLUEPRINT_MISMATCH_MAX_ROUNDS)) {
  $env:V2_BLUEPRINT_MISMATCH_MAX_ROUNDS = "1"
}
if ([string]::IsNullOrWhiteSpace($env:V2_SHARED_FILE_OWNERSHIP)) {
  $env:V2_SHARED_FILE_OWNERSHIP = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_POST_MERGE_GATE_REVERIFY)) {
  $env:V2_POST_MERGE_GATE_REVERIFY = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_AUTO_MERGE)) {
  $env:V2_AUTO_MERGE = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_CONFLICT_REBASE)) {
  $env:V2_CONFLICT_REBASE = "on"
}
if ([string]::IsNullOrWhiteSpace($env:V2_CONFLICT_REBASE_MAX_ATTEMPTS)) {
  $env:V2_CONFLICT_REBASE_MAX_ATTEMPTS = "2"
}
if ([string]::IsNullOrWhiteSpace($env:V2_ELVIN_NEXT_CHIPS)) {
  $env:V2_ELVIN_NEXT_CHIPS = "on"
}
# Honor the CEO's UI-selected employee models strictly (disable silent model overrides).
if ([string]::IsNullOrWhiteSpace($env:V2_SPECIALIST_ROUTING)) {
  $env:V2_SPECIALIST_ROUTING = "off"
}
if ([string]::IsNullOrWhiteSpace($env:V2_DESIGN_AUTO_OVERRIDE)) {
  $env:V2_DESIGN_AUTO_OVERRIDE = "off"
}
# Unlimited global parallelism; cap only per employee (5 concurrent jobs per employee).
if ([string]::IsNullOrWhiteSpace($env:V2_AUTOPILOT_PARALLEL)) {
  $env:V2_AUTOPILOT_PARALLEL = "unlimited"
}
if ([string]::IsNullOrWhiteSpace($env:V2_AUTOPILOT_PER_EMPLOYEE)) {
  $env:V2_AUTOPILOT_PER_EMPLOYEE = "5"
}

# Ensure subscription CLI and local media/research tool directories are always on PATH even under Task Scheduler.
# Note: the foreach loop prepends each entry, so later items have higher PATH priority.
# Put Python 3.12 AFTER hermes/venv so `python` resolves to 3.12 (required by last30days v4) while `yt-dlp` stays reachable.
$extraPaths = @(
  (Join-Path $env:LOCALAPPDATA "agy\bin"),
  (Join-Path $env:USERPROFILE ".local\bin"),
  (Join-Path $env:USERPROFILE ".local\share\ego\active_version_dir"),
  (Join-Path $env:APPDATA "npm"),
  (Join-Path $env:LOCALAPPDATA "hermes\hermes-agent\venv\Scripts"),
  (Join-Path $env:LOCALAPPDATA "Programs\Python\Python312"),
  (Join-Path $env:LOCALAPPDATA "Programs\Python\Python312\Scripts"),
  "C:\Program Files\GitHub CLI"
)
$asideCurrentDir = Join-Path $env:LOCALAPPDATA "Aside\CLI\current"
if (Test-Path (Join-Path $asideCurrentDir "aside.exe")) {
  $extraPaths += $asideCurrentDir
} else {
  $asideDir = Get-ChildItem -Path (Join-Path $env:LOCALAPPDATA "Aside\CLI\versions") -Filter "aside.exe" -File -Recurse -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
  if ($asideDir) {
    $extraPaths += $asideDir.DirectoryName
  }
}
$ffmpegWinGet = Get-ChildItem -Path (Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages\Gyan.FFmpeg*") -Filter "ffmpeg.exe" -File -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
if ($ffmpegWinGet) {
  $extraPaths += $ffmpegWinGet.DirectoryName
}
foreach ($p in $extraPaths) {
  if ((-not [string]::IsNullOrWhiteSpace($p)) -and (Test-Path $p) -and ($env:PATH -notlike "*$p*")) {
    $env:PATH = "$p;$env:PATH"
  }
}
# Always prefer Python 3.12+ ahead of hermes/venv Python 3.11 so `last30days` v4 runs directly via `python`
$py312Dir = Join-Path $env:LOCALAPPDATA "Programs\Python\Python312"
if (Test-Path (Join-Path $py312Dir "python.exe")) {
  $env:PATH = "$py312Dir;$env:PATH"
}
# Always prefer Aside\CLI\current ahead of any legacy Aside\CLI\versions\* entry in User PATH
$asideCurrentDir = Join-Path $env:LOCALAPPDATA "Aside\CLI\current"
if (Test-Path (Join-Path $asideCurrentDir "aside.exe")) {
  $env:PATH = "$asideCurrentDir;$env:PATH"
}

# Default owner private chat allowlist (paired with @ErwinScoutOfficeBot)
if ([string]::IsNullOrWhiteSpace($env:V2_TELEGRAM_ALLOWED_CHAT_IDS)) {
  $env:V2_TELEGRAM_ALLOWED_CHAT_IDS = "6803453507"
}

# Load Telegram bot token directly from Windows Credential Manager into process memory
if ([string]::IsNullOrWhiteSpace($env:V2_TELEGRAM_BOT_TOKEN)) {
  if (-not ("V2WinCred" -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class V2WinCred {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct CREDENTIAL {
        public uint Flags;
        public uint Type;
        public string TargetName;
        public string Comment;
        public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten;
        public uint CredentialBlobSize;
        public IntPtr CredentialBlob;
        public uint Persist;
        public uint AttributeCount;
        public IntPtr Attributes;
        public string TargetAlias;
        public string UserName;
    }

    [DllImport("advapi32.dll", EntryPoint = "CredReadW", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CredRead(string target, uint type, uint reservedFlag, out IntPtr credentialPtr);

    [DllImport("advapi32.dll", SetLastError = true)]
    private static extern void CredFree(IntPtr buffer);

    public static string ReadGeneric(string target) {
        IntPtr ptr;
        if (!CredRead(target, 1, 0, out ptr)) {
            return null;
        }
        try {
            var cred = (CREDENTIAL)Marshal.PtrToStructure(ptr, typeof(CREDENTIAL));
            if (cred.CredentialBlob == IntPtr.Zero || cred.CredentialBlobSize == 0) {
                return null;
            }
            byte[] bytes = new byte[cred.CredentialBlobSize];
            Marshal.Copy(cred.CredentialBlob, bytes, 0, (int)cred.CredentialBlobSize);
            return Encoding.Unicode.GetString(bytes);
        } finally {
            CredFree(ptr);
        }
    }
}
"@
  }
  $tok = [V2WinCred]::ReadGeneric("ScoutOffice/Telegram/ElvinBot")
  if (-not [string]::IsNullOrWhiteSpace($tok)) {
    $env:V2_TELEGRAM_BOT_TOKEN = $tok.Trim()
  }
  if ([string]::IsNullOrWhiteSpace($env:V2_ADMIN_USERNAME)) {
    $adminUser = [V2WinCred]::ReadGeneric("ScoutOffice/V2AdminUser")
    if (-not [string]::IsNullOrWhiteSpace($adminUser)) {
      $env:V2_ADMIN_USERNAME = $adminUser.Trim()
    }
  }
  if ([string]::IsNullOrWhiteSpace($env:V2_ADMIN_PASSWORD) -and [string]::IsNullOrWhiteSpace($env:V2_ADMIN_PASSWORD_SHA256)) {
    $adminPass = [V2WinCred]::ReadGeneric("ScoutOffice/V2AdminPassword")
    if (-not [string]::IsNullOrWhiteSpace($adminPass)) {
      $env:V2_ADMIN_PASSWORD = $adminPass.Trim()
    }
  }
  if ([string]::IsNullOrWhiteSpace($env:V2_SESSION_SECRET)) {
    $sessSecret = [V2WinCred]::ReadGeneric("ScoutOffice/V2SessionSecret")
    if (-not [string]::IsNullOrWhiteSpace($sessSecret)) {
      $env:V2_SESSION_SECRET = $sessSecret.Trim()
    }
  }
  if ([string]::IsNullOrWhiteSpace($env:V2_GEMINI_API_KEY)) {
    $gemKey = [V2WinCred]::ReadGeneric("ScoutOffice/Gemini/ApiKey")
    if (-not [string]::IsNullOrWhiteSpace($gemKey)) {
      $env:V2_GEMINI_API_KEY = $gemKey.Trim()
    }
  }
  if ([string]::IsNullOrWhiteSpace($env:V2_CLOUDFLARE_TUNNEL_TOKEN)) {
    $tunnelTok = [V2WinCred]::ReadGeneric("ScoutOffice/V2CloudflareTunnelToken")
    if (-not [string]::IsNullOrWhiteSpace($tunnelTok)) {
      $env:V2_CLOUDFLARE_TUNNEL_TOKEN = $tunnelTok.Trim()
    }
  }
}
