# Builds the standalone Windows desktop launcher (.exe) for V2 Survey Corps HQ server.
$ErrorActionPreference = "Stop"
$opsDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$src = Join-Path $opsDir "v2-hq-launcher.cs"
$ico = Join-Path $opsDir "v2-hq-launcher.ico"
$desktop = [Environment]::GetFolderPath("Desktop")
$outExe = Join-Path $desktop "조사병단 사령부 V2 켜기.exe"

$csc = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if (-not (Test-Path $csc)) {
  throw "C# compiler not found at $csc"
}

$argsList = @(
  "/nologo",
  "/target:winexe",
  "/optimize+",
  "/utf8output",
  "/r:System.Windows.Forms.dll",
  "/out:$outExe"
)
if (Test-Path $ico) {
  $argsList += "/win32icon:$ico"
}
$argsList += $src

& $csc @argsList
if ($LASTEXITCODE -ne 0) {
  throw "csc.exe failed with exit code $LASTEXITCODE"
}

Write-Output "Built launcher: $outExe"
