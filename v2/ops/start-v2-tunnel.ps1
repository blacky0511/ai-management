# Launches the Cloudflare Tunnel (scout-office-private-r2 -> scout.andgivemarketing.com -> 127.0.0.1:8787).
# Reads the tunnel token from Windows Credential Manager into process memory only (never logged).
$ErrorActionPreference = "Stop"
$opsDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$v2Dir = Split-Path -Parent $opsDir

. (Join-Path $opsDir "load-v2-env.ps1")

$cloudflared = "C:\Program Files (x86)\cloudflared\cloudflared.exe"
if (-not (Test-Path $cloudflared)) {
  $cmd = Get-Command cloudflared -ErrorAction SilentlyContinue
  if ($cmd) { $cloudflared = $cmd.Source }
}
$log = Join-Path $opsDir "tunnel.log"
$maxLogBytes = 10MB
$maxLogGenerations = 3
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

function Get-RotatedLogPath([int]$Index) {
  return (Join-Path $opsDir ("tunnel.{0}.log" -f $Index))
}

function Rotate-TunnelLogIfNeeded {
  try {
    if (-not (Test-Path -LiteralPath $log)) { return }
    $info = New-Object System.IO.FileInfo($log)
    if ($info.Length -lt $maxLogBytes) { return }

    $oldest = Get-RotatedLogPath $maxLogGenerations
    if (Test-Path -LiteralPath $oldest) {
      Remove-Item -LiteralPath $oldest -Force -ErrorAction SilentlyContinue
    }
    for ($i = $maxLogGenerations - 1; $i -ge 1; $i--) {
      $src = Get-RotatedLogPath $i
      $dst = Get-RotatedLogPath ($i + 1)
      if (Test-Path -LiteralPath $src) {
        Move-Item -LiteralPath $src -Destination $dst -Force -ErrorAction SilentlyContinue
      }
    }
    Move-Item -LiteralPath $log -Destination (Get-RotatedLogPath 1) -Force -ErrorAction SilentlyContinue
  } catch {
    # Never crash the tunnel loop on a transient log rotation error.
  }
}

function Write-TunnelLogLine([string]$Line) {
  if ($null -eq $Line) { return }
  try {
    Rotate-TunnelLogIfNeeded
    [System.IO.File]::AppendAllText($log, ($Line + "`r`n"), $utf8NoBom)
  } catch {
    # Ignore transient I/O errors so the tunnel process stays alive.
  }
}

Set-Location $v2Dir
if ([string]::IsNullOrWhiteSpace($env:V2_CLOUDFLARE_TUNNEL_TOKEN)) {
  Write-TunnelLogLine "[$(Get-Date -Format o)] ERROR: ScoutOffice/V2CloudflareTunnelToken not found in Windows Credential Manager"
  exit 1
}

$env:TUNNEL_TOKEN = $env:V2_CLOUDFLARE_TUNNEL_TOKEN
$env:NO_AUTOUPDATE = "true"
$env:TUNNEL_LOGLEVEL = "warn"
$ErrorActionPreference = "Continue"

while ($true) {
  Rotate-TunnelLogIfNeeded
  Write-TunnelLogLine "[$(Get-Date -Format o)] Starting V2 Cloudflare Tunnel (scout.andgivemarketing.com -> 127.0.0.1:8787; loglevel=warn, rotate=10MBx3)"
  & $cloudflared --no-autoupdate --loglevel warn tunnel run 2>&1 | ForEach-Object {
    Write-TunnelLogLine ($_.ToString())
  }
  Write-TunnelLogLine "[$(Get-Date -Format o)] Cloudflare Tunnel exited (code=$LASTEXITCODE); restarting in 5s"
  Start-Sleep -Seconds 5
}
