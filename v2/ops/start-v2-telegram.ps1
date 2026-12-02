# Launches the V2 Telegram Bot live polling & dispatch daemon for @ErwinScoutOfficeBot.
$ErrorActionPreference = "Stop"
$opsDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$v2Dir = Split-Path -Parent $opsDir

. (Join-Path $opsDir "load-v2-env.ps1")

$exe = Join-Path $v2Dir "bin\v2-core.exe"
if (-not (Test-Path $exe)) {
  $exe = Join-Path $v2Dir "target\debug\v2-core.exe"
}
$db = Join-Path $v2Dir "v2-core.sqlite3"
$log = Join-Path $opsDir "telegram-daemon.log"

Set-Location $v2Dir
if ([string]::IsNullOrWhiteSpace($env:V2_TELEGRAM_BOT_TOKEN)) {
  "[$(Get-Date -Format o)] ERROR: V2_TELEGRAM_BOT_TOKEN not found in Windows Credential Manager" | Out-File -FilePath $log -Append -Encoding utf8
  exit 1
}

while ($true) {
  "[$(Get-Date -Format o)] Starting V2 Telegram daemon (allowed_chats=$($env:V2_TELEGRAM_ALLOWED_CHAT_IDS))" | Out-File -FilePath $log -Append -Encoding utf8
  & $exe --db-path $db telegram daemon --poll-interval-ms 1500 --auto-approve-actor elvin_gateway *>> $log
  "[$(Get-Date -Format o)] Telegram daemon exited (code=$LASTEXITCODE); restarting in 5s" | Out-File -FilePath $log -Append -Encoding utf8
  Start-Sleep -Seconds 5
}
