# 세션에 지시문 주입 (인자 쪼개짐 방지)
#
# 왜 이 파일이 필요한가:
#   Start-Process -ArgumentList @('session','resume',$id,$msg,'--account','u0') 는
#   $msg 안의 "--" 토큰(예: git status --porcelain)을 별도 옵션으로 쪼갠다.
#   그러면 CLI 가 usage 를 출력하고 조용히 실패한다.
#   파일에서 읽어 직접 호출 연산자(&)로 넘기면 쪼개지지 않는다.
#
# 사용:
#   powershell -NoProfile -File dispatch.ps1 -SessionId <id> -PromptFile <txt경로> [-WaitSec 10]
#
#   2026-11-24: session queue 우선 (0.3초 반환, 현재 스텝 끝난 뒤 커밋).
#   resume 은 블로킹이라 대상이 바쁘면 프롬프트가 대화록에 커밋되지 않는다.

param(
    [Parameter(Mandatory = $true)][string]$SessionId,
    [Parameter(Mandatory = $true)][string]$PromptFile,
    [int]$WaitSec = 8
)

$ErrorActionPreference = 'Continue'
$cli = 'C:\Users\앤기브마케팅\AppData\Local\Aside\CLI\current\aside.exe'
$log = 'C:\Users\앤기브마케팅\workspace\ai-management\hq\supervisor\logs\dispatch.log'

if (-not (Test-Path $PromptFile)) {
    Add-Content -Path $log -Value "[$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')] NG $SessionId — 지시문 파일 없음: $PromptFile" -Encoding UTF8
    exit 2
}

$msg = Get-Content $PromptFile -Raw -Encoding UTF8
$stamp = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'
Add-Content -Path $log -Value "[$stamp] START $SessionId — $($msg.Length)자 / $([regex]::Matches($msg,'--').Count)개 '--'" -Encoding UTF8

# 2026-11-24 03:52 수정 (총괄 실측):
#   `session resume` 은 대상 세션이 그 턴을 처리하는 동안 프로세스가 매달린다.
#   대상이 다른 작업 중이면 560초 타임아웃까지 붙잡힌 채 프롬프트가 대화록에
#   커밋되지 않는다 (03:38 실패 사례).
#   `session queue` 는 0.3초 만에 ok running 으로 반환하고, 현재 스텝이 끝난 뒤
#   user 메시지로 커밋된다 (03:51:08 성공 사례).
#   → queue 를 기본으로 쓰고, queue 가 실패할 때만 resume 으로 떨어진다.
& $cli session queue $SessionId $msg --account u0 2>&1 | Out-Null
$code = $LASTEXITCODE
$mode = 'queue'

if ($code -ne 0) {
    Add-Content -Path $log -Value "[$stamp] WARN $SessionId — queue 실패(exit=$code), resume 으로 재시도" -Encoding UTF8
    & $cli session resume $SessionId $msg --account u0 2>&1 | Out-Null
    $code = $LASTEXITCODE
    $mode = 'resume'
}

Start-Sleep -Seconds $WaitSec

$line = & $cli session list 2>&1 | Where-Object { $_ -match [regex]::Escape($SessionId) } | Select-Object -First 1
Add-Content -Path $log -Value "[$stamp] END   $SessionId — mode=$mode exit=$code / 상태줄: $($line -replace '\s+',' ')" -Encoding UTF8

if ($line) { Write-Output $line } else { Write-Output "세션 목록에서 못 찾음: $SessionId" }

