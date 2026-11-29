<#
  health-check.ps1 - 총괄 상태 점검 (읽기 전용)
  사용법:
    powershell -NoProfile -File health-check.ps1              # 점검 + health-latest.md 갱신
    powershell -NoProfile -File health-check.ps1 -WriteStatus # 위 + STATUS.md 재생성
  하는 일: projects.json 의 포트를 TCP 로 찔러보고, 원장 상태와 비교해 표를 만든다.
  하지 않는 일: 서비스 기동/중지, 프로세스 kill, 파일 수정(단, state/ 산출물만 갱신).
#>
param([switch]$WriteStatus)

$ErrorActionPreference = "Stop"
$stateDir  = $PSScriptRoot
$hqRoot    = Split-Path -Parent $stateDir
$ledgerPath = Join-Path $stateDir "projects.json"

if (-not (Test-Path $ledgerPath)) { throw "projects.json 없음: $ledgerPath" }
$ledger = Get-Content $ledgerPath -Raw -Encoding UTF8 | ConvertFrom-Json

function Test-TcpPort {
    param([int]$Port, [int]$TimeoutMs = 400)
    $client = New-Object System.Net.Sockets.TcpClient
    try {
        $iar = $client.BeginConnect("127.0.0.1", $Port, $null, $null)
        if (-not $iar.AsyncWaitHandle.WaitOne($TimeoutMs)) { return $false }
        $client.EndConnect($iar)
        return $true
    } catch { return $false } finally { $client.Close() }
}

function Get-PortPid {
    param([int]$Port)
    try {
        $c = Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction Stop | Select-Object -First 1
        if ($c) { return $c.OwningProcess } else { return $null }
    } catch { return $null }
}

$now = Get-Date
$rows = @()
foreach ($p in $ledger.projects) {
    $ports = @($p.ports)
    if ($ports.Count -eq 0) {
        $observed = "N/A"; $listenCount = 0; $pids = @()
    } else {
        $listen = @()
        foreach ($port in $ports) { if (Test-TcpPort -Port ([int]$port)) { $listen += [int]$port } }
        $listenCount = $listen.Count
        $pids = @()
        foreach ($port in $listen) { $pidv = Get-PortPid -Port $port; if ($pidv) { $pids += "$port=$pidv" } }
        if ($listenCount -eq $ports.Count) { $observed = "UP" }
        elseif ($listenCount -eq 0) { $observed = "DOWN" }
        else { $observed = "PARTIAL" }
    }

    $declared = "$($p.status)"
    $flag = ""
    if ($ports.Count -gt 0) {
        if ($declared -eq "RUNNING" -and $observed -ne "UP") { $flag = "!원장과 불일치" }
        elseif ($declared -eq "DOWN" -and $observed -ne "DOWN") { $flag = "!원장과 불일치" }
    }

    $httpResult = ""
    if ($p.health -and $ports.Count -gt 0) {
        try {
            $r = Invoke-WebRequest -Uri $p.health -TimeoutSec 3 -UseBasicParsing -ErrorAction Stop
            $httpResult = "$($r.StatusCode)"
        } catch { $httpResult = "ERR" }
    }

    $rows += [ordered]@{
        id        = $p.id
        name      = $p.name
        pc        = $p.pc
        ports     = ($ports -join ",")
        observed  = $observed
        http      = $httpResult
        pids      = ($pids -join " ")
        declared  = $declared
        flag      = $flag
        note      = $p.note
    }
}

$stamp = $now.ToString("yyyy-MM-dd HH:mm:ss")
$md = New-Object System.Text.StringBuilder
[void]$md.AppendLine("# 상태 점검 $stamp")
[void]$md.AppendLine("")
[void]$md.AppendLine("| 프로젝트 | PC | 포트 | 실측 | HTTP | PID | 원장 | 비고 |")
[void]$md.AppendLine("|---|---|---|---|---|---|---|---|")
foreach ($r in $rows) {
    [void]$md.AppendLine("| $($r.name) | $($r.pc) | $($r.ports) | $($r.observed) | $($r.http) | $($r.pids) | $($r.declared) | $($r.flag) |")
}

$upCount   = @($rows | Where-Object { $_.observed -eq "UP" }).Count
$downCount = @($rows | Where-Object { $_.observed -eq "DOWN" }).Count
$mismatch  = @($rows | Where-Object { $_.flag -ne "" }).Count
[void]$md.AppendLine("")
[void]$md.AppendLine("가동 $upCount / 정지 $downCount / 원장불일치 $mismatch (총 $($rows.Count) 프로젝트)")
[IO.File]::WriteAllText((Join-Path $stateDir "health-latest.md"), $md.ToString(), (New-Object System.Text.UTF8Encoding($false)))

$logRow = [ordered]@{ at = $stamp; up = $upCount; down = $downCount; mismatch = $mismatch; rows = $rows }
$logRow | ConvertTo-Json -Depth 6 -Compress | Add-Content -Path (Join-Path $stateDir "health-log.jsonl") -Encoding utf8

if ($WriteStatus) {
    $s = New-Object System.Text.StringBuilder
    [void]$s.AppendLine("# 프로젝트 상태 (자동 생성)")
    [void]$s.AppendLine("")
    [void]$s.AppendLine("마지막 실측: $stamp  |  가동 $upCount / 정지 $downCount / 불일치 $mismatch")
    [void]$s.AppendLine("")
    [void]$s.AppendLine("| 프로젝트 | PC | 포트 | 실측 | 원장 | 막힌 것 |")
    [void]$s.AppendLine("|---|---|---|---|---|---|")
    foreach ($r in $rows) {
        $blocker = if ($r.flag -ne "") { $r.flag } elseif ($r.observed -eq "DOWN" -and $r.declared -eq "DOWN") { "미기동(승인/선행요건)" } else { "" }
        [void]$s.AppendLine("| $($r.name) | $($r.pc) | $($r.ports) | $($r.observed) | $($r.declared) | $blocker |")
    }
    [void]$s.AppendLine("")
    [void]$s.AppendLine("## 다음 할 일")
    [void]$s.AppendLine("- 미기동 서비스: inbox/INBOX.md D-20261120-01")
    [void]$s.AppendLine("- 승인 대기: hq/APPROVALS.md (A-01 ~ A-04)")
    [void]$s.AppendLine("")
    [void]$s.AppendLine("갱신 명령: powershell -NoProfile -File state\health-check.ps1 -WriteStatus")
    [IO.File]::WriteAllText((Join-Path $stateDir "STATUS.md"), $s.ToString(), (New-Object System.Text.UTF8Encoding($false)))
}

Write-Output $md.ToString()
Write-Output "--- 3줄 요약 ---"
Write-Output "1) 가동: $(($rows | Where-Object { $_.observed -eq 'UP' } | ForEach-Object { $_.name }) -join ', ')"
Write-Output "2) 정지: $(($rows | Where-Object { $_.observed -eq 'DOWN' } | ForEach-Object { $_.name }) -join ', ')"
Write-Output "3) 원장불일치/미확인: $mismatch 건 (unknown: $(($rows | Where-Object { $_.observed -eq 'N/A' } | ForEach-Object { $_.name }) -join ', '))"