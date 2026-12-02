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
  "V2_API_TOKEN",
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

# Ensure subscription CLI directories are always on PATH even under Task Scheduler
$extraPaths = @(
  (Join-Path $env:LOCALAPPDATA "agy\bin"),
  (Join-Path $env:USERPROFILE ".local\bin"),
  (Join-Path $env:APPDATA "npm")
)
foreach ($p in $extraPaths) {
  if ((Test-Path $p) -and ($env:PATH -notlike "*$p*")) {
    $env:PATH = "$p;$env:PATH"
  }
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
}
