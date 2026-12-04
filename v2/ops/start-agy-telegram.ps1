# Launches the persistent Antigravity <-> Telegram bridge (@elvinv22_bot).
# Loads bot token from Windows Credential Manager into process memory only.
$ErrorActionPreference = "Stop"
$opsDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$v2Dir = Split-Path -Parent $opsDir
$repoDir = Split-Path -Parent $v2Dir
$log = Join-Path $opsDir "agy-telegram.log"

. (Join-Path $opsDir "load-v2-env.ps1")

$tok = [V2WinCred]::ReadGeneric("ScoutOffice/Telegram/AgySessionBot")
if ([string]::IsNullOrWhiteSpace($tok)) {
  "[$(Get-Date -Format o)] ERROR: ScoutOffice/Telegram/AgySessionBot not found in Windows Credential Manager" | Out-File -FilePath $log -Append -Encoding utf8
  exit 1
}

$env:AGY_TELEGRAM_BOT_TOKEN = $tok.Trim()
$env:AGY_TELEGRAM_ALLOWED_CHAT_IDS = $env:V2_TELEGRAM_ALLOWED_CHAT_IDS
$env:AGY_WORKSPACE = $repoDir
$env:AGY_EXE = Join-Path $env:LOCALAPPDATA "agy\bin\agy.exe"
$env:PYTHONUTF8 = "1"

$bridge = Join-Path $opsDir "agy-telegram-bridge.py"
Set-Location $repoDir

while ($true) {
  "[$(Get-Date -Format o)] Starting Antigravity Telegram bridge (allowed_chats=$($env:AGY_TELEGRAM_ALLOWED_CHAT_IDS))" | Out-File -FilePath $log -Append -Encoding utf8
  & python -u $bridge *>> $log
  "[$(Get-Date -Format o)] Bridge exited (code=$LASTEXITCODE); restarting in 5s" | Out-File -FilePath $log -Append -Encoding utf8
  Start-Sleep -Seconds 5
}
