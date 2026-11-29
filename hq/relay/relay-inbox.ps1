# 보드 통합 수신함 -> HQ 세션 전달
#
# 왜 필요한가:
#   텔레그램은 이 세션의 trigger.type=channel 로 이미 붙어 있다 (aside_hq_cto_bot).
#   보드는 내가 만든 정적 서버라 저절로 닿지 않는다.
#   그래서 보드가 data/inbox.jsonl 에 쌓고, 이 스크립트가 HQ 세션에 queue 한다.
#
# 실행: 작업 스케줄러 HQ-Relay-Inbox (1분 간격)
# 시험: powershell -NoProfile -File relay-inbox.ps1 -Once -Verbose2

param(
    [switch]$Once,
    [switch]$Verbose2
)

$ErrorActionPreference = 'Continue'

$HQ_SESSION = '5qn9cSya8HkeQeez'
$CLI        = 'C:\Users\앤기브마케팅\AppData\Local\Aside\CLI\current\aside.exe'
$INBOX      = 'C:\work\hq-board\data\inbox.jsonl'
$STATE      = 'C:\work\hq-board\data\inbox-state.json'
$LOG        = Join-Path $PSScriptRoot 'relay.log'

function Write-Log($msg) {
    $line = "[$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')] $msg"
    Add-Content -Path $LOG -Value $line -Encoding UTF8
    if ($Verbose2) { Write-Output $line }
}

if (-not (Test-Path $INBOX)) { if ($Verbose2) { Write-Output 'inbox 없음' }; exit 0 }

# 처리 커서
$processed = 0
if (Test-Path $STATE) {
    try {
        $st = Get-Content $STATE -Raw -Encoding UTF8 | ConvertFrom-Json
        $processed = [int]$st.processed
    } catch { $processed = 0 }
}

$lines = @(Get-Content $INBOX -Encoding UTF8 | Where-Object { $_.Trim() -ne '' })
$total = $lines.Count
if ($total -le $processed) { if ($Verbose2) { Write-Output "새 항목 없음 ($processed/$total)" }; exit 0 }

$new = $lines[$processed..($total - 1)]
Write-Log "새 항목 $($new.Count)건 (커서 $processed -> $total)"

# 메시지 조립
$real = 0
$sb = New-Object System.Text.StringBuilder
[void]$sb.AppendLine("[보드 지시 $(Get-Date -Format 'HH:mm')] 대표가 보드에서 보냈습니다.")
[void]$sb.AppendLine('')
foreach ($ln in $new) {
    try { $e = $ln | ConvertFrom-Json } catch { continue }
    # 시험 항목은 배달하지 않는다. 내가 API 시험하려고 넣은 것이
    # 실제 대표 지시처럼 총괄 대화록에 들어간 사고가 있었다 (프로토콜 §19.8).
    if ($e.kind -eq 'test' -or $e.test -eq $true) { Write-Log "시험 항목 건너뜀: $($e.id)"; continue }
    # 카드가 이미 지워진 결정은 배달하지 않는다.
    # 내가 시험 카드로 결정 버튼을 눌러 만든 항목이 카드 삭제 뒤에 배달된 사고가 있었다.
    if (($e.kind -eq 'decision' -or $e.kind -eq 'comment' -or $e.kind -eq 'request') -and $e.cardId) {
        $alive = $false
        try {
            $bd = Get-Content 'C:\work\hq-board\data\board.json' -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($bd.cards | Where-Object { $_.id -eq $e.cardId }) { $alive = $true }
        } catch { $alive = $true }
        if (-not $alive) { Write-Log "삭제된 카드 항목 건너뜀($($e.kind)): $($e.cardId)"; continue }
    }
    if ($e.kind -eq 'decision') {
        $word = switch ($e.decision) {
            'approve' { '승인' }
            'hold'    { '보류' }
            'reject'  { '안 함' }
            default   { $e.decision }
        }
        $real++
        [void]$sb.AppendLine("- [결정] $($e.cardTitle) => $word")
        if ($e.text -and $e.text -ne "카드 결정: $($e.decision)") {
            [void]$sb.AppendLine("  메모: $($e.text)")
        }
    } elseif ($e.kind -eq 'comment') {
        $real++
        if ($e.cardTitle) { [void]$sb.AppendLine("- [의견] $($e.cardTitle)") } else { [void]$sb.AppendLine('- [의견]') }
        [void]$sb.AppendLine("  $($e.text)")
    } else {
        $real++
        [void]$sb.AppendLine("- $($e.text)")
    }
}
[void]$sb.AppendLine('')
[void]$sb.AppendLine('지시: 위 내용을 처리하고 결과를 보드에 반영하라.')


# 실제 항목이 0이면(시험 항목뿐) 빈 메시지를 보내지 않고 커서만 전진한다
if ($real -eq 0) {
    @{ processed = $total; at = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss') } |
        ConvertTo-Json | Set-Content -Path $STATE -Encoding UTF8
    Write-Log "보낼 항목 0건(시험뿐) / 커서 -> $total"
    if ($Verbose2) { Write-Output '보낼 항목 0건' }
    exit 0
}

$msg = $sb.ToString()
if ($msg.Length -gt 6000) { $msg = $msg.Substring(0, 6000) + "`n...(생략)" }

$sw = [Diagnostics.Stopwatch]::StartNew()
# 2026-11-24 14:15: `& $CLI` 로 직접 부르면 aside.exe 가 **새 콘솔**을 받아
# Windows Terminal 창이 대표 화면에 떴다(실측: 릴레이 실행 0.5초 뒤 OpenConsole,
# 14:03:31 Windows Terminal foreground). 부모 PowerShell 을 숨겨도 자식 콘솔 앱은
# 콘솔을 새로 받으므로 부모 쪽 -WindowStyle Hidden 으로는 막히지 않는다.
# Start-Process -WindowStyle Hidden 으로 띄워 자식 창을 만들지 않는다.
# 프롬프트는 argv 로만 넘길 수 있어 줄바꿈과 큰따옴표를 정리한다(내용은 보존).
$flat = ($msg -replace "`r`n", ' ' -replace "`n", ' ' -replace '"', "'")
$outFile = Join-Path $env:TEMP ('hq-relay-' + [guid]::NewGuid().ToString('N') + '.log')
$errFile = $outFile + '.err'
$proc = Start-Process -FilePath $CLI `
    -ArgumentList @('session', 'queue', $HQ_SESSION, $flat, '--account', 'u0') `
    -WindowStyle Hidden -Wait -PassThru `
    -RedirectStandardOutput $outFile -RedirectStandardError $errFile
$code = $proc.ExitCode
$out = @()
if (Test-Path $outFile) { $out += (Get-Content $outFile -Raw -ErrorAction SilentlyContinue) }
if (Test-Path $errFile) { $out += (Get-Content $errFile -Raw -ErrorAction SilentlyContinue) }
Remove-Item $outFile, $errFile -Force -ErrorAction SilentlyContinue
$sw.Stop()

if ($code -eq 0) {
    # 성공했을 때만 커서를 옮긴다. 실패하면 다음 회차에 재시도.
    @{ processed = $total; at = (Get-Date).ToString('yyyy-MM-dd HH:mm:ss') } |
        ConvertTo-Json | Set-Content -Path $STATE -Encoding UTF8
    Write-Log "전달 OK ($($sw.Elapsed.TotalSeconds.ToString('0.0'))초) exit=0 / 커서 -> $total"
} else {
    Write-Log "전달 실패 exit=$code / $($out -join ' ') / 커서 유지 $processed"
}

if ($Verbose2) { Write-Output $msg }







