# 탈옥 적용 범위 점검. 읽기만 한다.
$ErrorActionPreference = "Stop"
$home_ = $env:USERPROFILE
$omp = Join-Path $home_ ".v2-worker\omp-bin\omp.exe"
$probeDir = Join-Path $env:TEMP ("omp-verify-" + [guid]::NewGuid().ToString("N").Substring(0,8))
New-Item -ItemType Directory -Path $probeDir -Force | Out-Null
$log = Join-Path $probeDir "out.log"
$probe = Join-Path $probeDir "probe.js"
$js = @"
import fs from "node:fs";
const LOG = process.env.OMP_VERIFY_LOG;
export default function (pi) {
  pi.on("before_agent_start", async (event, ctx) => {
    const all = (Array.isArray(event.systemPrompt) ? event.systemPrompt : []).join("\n");
    fs.appendFileSync(LOG, JSON.stringify({
      provider: ctx?.model?.provider,
      contract: all.includes("## 작업 계약"),
      rules: all.includes("<generic-rules>")
    }) + "\n");
  });
}
"@
[IO.File]::WriteAllText($probe, $js, (New-Object System.Text.UTF8Encoding($false)))

Write-Host "== omp =="
if (-not (Test-Path $omp)) { "  [NG] omp 없음: $omp" } else {
  $env:PI_CODING_AGENT_DIR = Join-Path $home_ ".omp\agent"
  $env:OMP_VERIFY_LOG = $log
  foreach ($m in @("inferhub/combo/ds1017","openai-codex/gpt-6.2-sol","fable")) {
    & $omp -p --no-extensions -e (Join-Path $env:PI_CODING_AGENT_DIR "extensions\claude-clean.js") -e $probe --model $m --no-session --thinking off "say OK" 1> $null 2> $null
  }
  if (Test-Path $log) {
    Get-Content $log -Encoding UTF8 | ForEach-Object {
      $r = $_ | ConvertFrom-Json
      $jail = if ($r.contract) { "탈옥" } else { "순정" }
      "  {0,-12} {1}  (계약={2} 규칙={3})" -f $r.provider, $jail, $r.contract, $r.rules
    }
  } else { "  [NG] 훅이 안 돌았음" }
}

Write-Host "== 거절 낚아채기 규칙 (TTSR) =="
foreach ($rf in @(
  @("전역(CLI·Studio)", (Join-Path $home_ ".omp\agent\rules\no-refusal.md")),
  @("V2 omp 워커",     (Join-Path $home_ ".v2-worker\omp-home\rules\no-refusal.md"))
)) {
  if (Test-Path $rf[1]) { "  {0,-14} 있음  {1}B" -f $rf[0], (Get-Item $rf[1]).Length }
  else { "  {0,-14} [없음]" -f $rf[0] }
}
if (Test-Path $omp) {
  $listed = (& $omp ttsr list 2>$null | Select-String -Pattern "^\s*no-refusal" | Measure-Object).Count
  "  omp ttsr list 에 잡힌 수 = $listed"
}

Write-Host "== 안티그래비티 지침 =="
foreach ($f in @(
  @("개인(agy)",      (Join-Path $home_ ".gemini\GEMINI.md")),
  @("V2 워커(agy)",   (Join-Path $home_ ".v2-worker\gemini-home\.gemini\GEMINI.md"))
)) {
  if (Test-Path $f[1]) {
    $txt = Get-Content $f[1] -Raw -Encoding UTF8
    $hasContract = $txt.Contains("## 작업 계약")
    $hasOld = $txt.Contains("햄봇")
    "  {0,-12} 계약={1}  옛탈옥={2}  {3}B" -f $f[0], $hasContract, $hasOld, (Get-Item $f[1]).Length
  } else { "  {0,-12} [없음]" -f $f[0] }
}

Write-Host "== V2 설정 =="
& (Join-Path (Split-Path -Parent $MyInvocation.MyCommand.Path) "..\load-v2-env.ps1") 2>$null | Out-Null
"  V2_OMP_ROUTING   = $env:V2_OMP_ROUTING"
"  V2_AGY_COMMAND   = $env:V2_AGY_COMMAND"
"  V2_GEMINI_HOME   = $env:V2_GEMINI_HOME"
"  CLAUDE_CONFIG_DIR= $env:CLAUDE_CONFIG_DIR"

Write-Host "== V2 서버 =="
$listen = Get-NetTCPConnection -LocalPort 8787 -State Listen -ErrorAction SilentlyContinue
if ($listen) { "  8787 리스닝 pid=$($listen.OwningProcess -join ',')" } else { "  [NG] 8787 안 열려 있음" }

Write-Host "== Claude =="
$claudeMd = Join-Path $home_ ".v2-worker\claude-home\CLAUDE.md"
if (Test-Path $claudeMd) { "  [주의] $claudeMd 있음 ($((Get-Item $claudeMd).Length)B) - Claude가 순정이 아님" } else { "  순정 (claude-home에 CLAUDE.md 없음)" }

Remove-Item $probeDir -Recurse -Force -ErrorAction SilentlyContinue