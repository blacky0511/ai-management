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

Set-Location $v2Dir
if ([string]::IsNullOrWhiteSpace($env:V2_CLOUDFLARE_TUNNEL_TOKEN)) {
  "[$(Get-Date -Format o)] ERROR: ScoutOffice/V2CloudflareTunnelToken not found in Windows Credential Manager" | Out-File -FilePath $log -Append -Encoding utf8
  exit 1
}

$env:TUNNEL_TOKEN = $env:V2_CLOUDFLARE_TUNNEL_TOKEN
$env:NO_AUTOUPDATE = "true"
$ErrorActionPreference = "Continue"

while ($true) {
  "[$(Get-Date -Format o)] Starting V2 Cloudflare Tunnel (scout.andgivemarketing.com -> 127.0.0.1:8787)" | Out-File -FilePath $log -Append -Encoding utf8
  & $cloudflared --no-autoupdate --logfile $log tunnel run *>> $log
  "[$(Get-Date -Format o)] Cloudflare Tunnel exited (code=$LASTEXITCODE); restarting in 5s" | Out-File -FilePath $log -Append -Encoding utf8
  Start-Sleep -Seconds 5
}
