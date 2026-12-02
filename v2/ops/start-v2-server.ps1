# Launches the V2 Survey Corps PWA + Local API server on 127.0.0.1:8787.
$ErrorActionPreference = "Stop"
$opsDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$v2Dir = Split-Path -Parent $opsDir

. (Join-Path $opsDir "load-v2-env.ps1")

$exe = Join-Path $v2Dir "bin\v2-core.exe"
if (-not (Test-Path $exe)) {
  $exe = Join-Path $v2Dir "target\debug\v2-core.exe"
}
$db = Join-Path $v2Dir "v2-core.sqlite3"
$log = Join-Path $opsDir "server.log"

Set-Location $v2Dir
"[$(Get-Date -Format o)] Starting V2 HQ server on 127.0.0.1:8787 ($exe)" | Out-File -FilePath $log -Append -Encoding utf8
& $exe --db-path $db serve --bind 127.0.0.1:8787 *>> $log
