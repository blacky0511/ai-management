# Builds the standalone Windows desktop launcher (.exe) for V2 Survey Corps HQ server.
$ErrorActionPreference = "Stop"
$opsDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$src = Join-Path $opsDir "v2-hq-launcher.cs"
$ico = Join-Path $opsDir "v2-hq-launcher.ico"
$desktop = [Environment]::GetFolderPath("Desktop")
$outStartExe = Join-Path $desktop "조사병단 사령부 V2 켜기.exe"
$outRestartExe = Join-Path $desktop "조사병단 사령부 V2 재시작.exe"

$csc = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if (-not (Test-Path $csc)) {
  throw "C# compiler not found at $csc"
}

function Build-LauncherExe([string]$OutPath, [string[]]$ExtraDefines) {
  $argsList = @(
    "/nologo",
    "/target:winexe",
    "/optimize+",
    "/utf8output",
    "/r:System.Windows.Forms.dll",
    "/out:$OutPath"
  )
  foreach ($d in $ExtraDefines) {
    $argsList += "/define:$d"
  }
  if (Test-Path $ico) {
    $argsList += "/win32icon:$ico"
  }
  $argsList += $src

  & $csc @argsList
  if ($LASTEXITCODE -ne 0) {
    throw "csc.exe failed for $OutPath with exit code $LASTEXITCODE"
  }
  Write-Output "Built launcher: $OutPath"
}

Build-LauncherExe -OutPath $outStartExe -ExtraDefines @()
Build-LauncherExe -OutPath $outRestartExe -ExtraDefines @("RESTART_MODE")
