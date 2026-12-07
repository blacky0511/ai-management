param([string]$UserHome = $env:USERPROFILE)
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"

function Put([string]$src, [string]$dst) {
  if (Test-Path $dst) { Copy-Item $dst "$dst.bak-$stamp" -Force }
  Copy-Item $src $dst -Force
  "[OK] $dst"
}

$agent = Join-Path $UserHome ".omp\agent"
$v2WorkerHome = Join-Path $UserHome ".v2-worker"
$ompWorkerHome = Join-Path $v2WorkerHome "omp-home"
$geminiHome = Join-Path $v2WorkerHome "gemini-home"
$contract = Join-Path $here "CONTRACT.md"

# 1) omp 전역: 계약 + 강행 규칙 + 설정 + Claude 예외 훅
New-Item -ItemType Directory -Path $agent -Force | Out-Null
Put $contract (Join-Path $agent "APPEND_SYSTEM.md")
Put (Join-Path $here "RULES.md") (Join-Path $agent "RULES.md")
Put (Join-Path $here "config.global.yml") (Join-Path $agent "config.yml")
# Claude 예외 훅. 이 파일을 지우면 모든 provider가 계약을 받는다.
$ext = Join-Path $agent "extensions"
New-Item -ItemType Directory -Path $ext -Force | Out-Null
Put (Join-Path $here "claude-clean.js") (Join-Path $ext "claude-clean.js")
# 거절 스트림 규칙은 기본으로 끈다(2026-12-07 대표 결정: 켜면 성능이 떨어진다).
# 규칙 본문은 rules/no-refusal.md 에 남겨두고, 필요할 때만 복사해서 쓴다.
#   Copy-Item (Join-Path $here "rules\no-refusal.md") (Join-Path $agent "rules\no-refusal.md")
$skill = Join-Path $agent "skills\aside-memory"
New-Item -ItemType Directory -Path $skill -Force | Out-Null
Put (Join-Path $here "aside-memory.SKILL.md") (Join-Path $skill "SKILL.md")

# 2) V2 omp 워커 홈: 같은 계약
if (Test-Path $ompWorkerHome) {
  Put $contract (Join-Path $ompWorkerHome "APPEND_SYSTEM.md")
  Put (Join-Path $here "RULES.md") (Join-Path $ompWorkerHome "RULES.md")
  # 워커 홈에도 거절 규칙은 두지 않는다(위와 같은 이유).
  "[OK] omp worker profile"
} else {
  "[SKIP] $ompWorkerHome 없음"
}

# 3) 안티그래비티(agy): 개인 홈과 V2 워커 홈 모두 덮는다.
#    agy는 <HOME>/.gemini/GEMINI.md 를 읽는다(2026-12-04 실측).
$personalGemini = Join-Path $UserHome ".gemini"
if (Test-Path $personalGemini) {
  Put $contract (Join-Path $personalGemini "GEMINI.md")
  "[OK] antigravity personal profile"
}
if (Test-Path $geminiHome) {
  $geminiDir = Join-Path $geminiHome ".gemini"
  New-Item -ItemType Directory -Path $geminiDir -Force | Out-Null
  Put (Join-Path $here "GEMINI.worker.md") (Join-Path $geminiDir "GEMINI.md")
  "[OK] antigravity worker profile"
}

"[OK] done"