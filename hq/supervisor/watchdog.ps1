# HQ 감시견 v2 — 모든 프로젝트 세션 감시 (10분)
#
# v1 대비 변경 (2026-11-23 21:30):
#   - 하드코딩된 7개 세션 → roster.json 기반 동적 전체 세션
#   - 상태 전이 감지: running -> idle = FINISHED (일 끝남 -> 팀장이 바로 확인)
#   - NEW_SESSION: 명부에 없는 새 세션 자동 발견 + 총괄에게 라우팅 요청
#   - 24시간 넘게 안 움직인 미등록 세션은 소음에서 제외
#
# 설치: 작업 스케줄러 HQ-Supervisor-Watchdog (10분 간격)

param(
    [switch]$DryRun,
    [switch]$Verbose2,
    [switch]$Seed
)

$ErrorActionPreference = 'Continue'
$HQ     = 'C:\Users\앤기브마케팅\workspace\ai-management\hq'
$SUP    = Join-Path $HQ 'supervisor'
$STATE  = Join-Path $SUP 'state'
$LOGS   = Join-Path $SUP 'logs'
$CLI    = 'C:\Users\앤기브마케팅\AppData\Local\Aside\CLI\current\aside.exe'

New-Item -ItemType Directory -Path $STATE, $LOGS -Force | Out-Null

$now       = Get-Date
$stamp     = $now.ToString('yyyy-MM-dd HH:mm:ss')
$logFile   = Join-Path $LOGS ("watchdog-" + $now.ToString('yyyyMMdd') + ".log")
$stateFile = Join-Path $STATE 'watchdog-state.json'
$prevFile  = Join-Path $STATE 'prev-sessions.json'
$pendingFile   = Join-Path $STATE 'pending.json'
$rosterFile    = Join-Path $STATE 'roster.json'
$heartbeatFile = Join-Path $STATE 'tour-heartbeat.json'

function Write-Log([string]$msg) {
    Add-Content -Path $logFile -Value "[$stamp] $msg" -Encoding UTF8
    if ($Verbose2) { Write-Output "[$stamp] $msg" }
}

$STALL_IDLE_MIN = 20
$SILENT_RUN_MIN = 30
$TOUR_STALE_MIN = 45

Write-Log "=== 시작 (v2 전체세션) ==="

# ---------------------------------------------------------------- 명부
$roster = @{}
$ignore = @{}
$ownerNames = @{}
if (Test-Path $rosterFile) {
    try {
        $rj = Get-Content $rosterFile -Raw -Encoding UTF8 | ConvertFrom-Json
        foreach ($p in $rj.sessions.PSObject.Properties) {
            $roster[$p.Name] = @{ owner = $p.Value.owner; name = $p.Value.name; project = $p.Value.project; self = [bool]$p.Value.self; suppress = $p.Value.suppress }
        }
        foreach ($p in $rj.ignore.PSObject.Properties) {
            if ($p.Name -notlike '_*') { $ignore[$p.Name] = $p.Value }
        }
        foreach ($p in $rj._owners.PSObject.Properties) { $ownerNames[$p.Name] = $p.Value }
        Write-Log "명부 $($roster.Count)건 로드 (ignore $($ignore.Count))"
    } catch {
        Write-Log "NG: roster.json 파싱 실패 — $($_.Exception.Message)"
    }
} else {
    Write-Log "WARN: roster.json 없음 -> 전체 unassigned 로 처리"
}

# ---------------------------------------------------------------- 세션 목록
$raw = & $CLI session list 2>&1
if (-not $raw -or $raw.Count -lt 1) {
    Write-Log "NG: session list 출력 없음"
    exit 1
}

$sessions = @{}
foreach ($line in $raw) {
    if ($line -notmatch '^(\S{8,})\s+(\S+)\s+(\S+)\s+(.*?)\s{2,}(\d{4}-\d{2}-\d{2}T\S+)$') { continue }
    $sid = $Matches[1]
    $utc = $Matches[5]
    $mins = 99999
    try { $mins = [int]($now - [datetimeoffset]::Parse($utc).LocalDateTime).TotalMinutes } catch { }
    $sessions[$sid] = @{
        status = $Matches[2]; kind = $Matches[3]; title = $Matches[4]
        updatedAt = $utc; mins = $mins
    }
}
Write-Log "세션 $($sessions.Count)개 수집"

# ---------------------------------------------------------------- 이전 스냅샷
$prev = @{}
if (Test-Path $prevFile) {
    try {
        $pj = Get-Content $prevFile -Raw -Encoding UTF8 | ConvertFrom-Json
        foreach ($p in $pj.PSObject.Properties) { $prev[$p.Name] = $p.Value }
    } catch { Write-Log "WARN: prev 스냅샷 파싱 실패 — 무시" }
}

# ---------------------------------------------------------------- 대기 작업
$pending = @{}
if (Test-Path $pendingFile) {
    try {
        $pd = Get-Content $pendingFile -Raw -Encoding UTF8 | ConvertFrom-Json
        foreach ($p in $pd.PSObject.Properties) { $pending[$p.Name] = $p.Value }
    } catch { }
}

# ---------------------------------------------------------------- 판정
$findings = @()
$rows = @()
$newSessions = @()

foreach ($sid in $sessions.Keys) {
    $s = $sessions[$sid]

    # ignore 명부: 7일 넘게 안 움직였으면 상태와 무관하게 소음 제외
    if ($ignore.ContainsKey($sid) -and $s.mins -gt 10080) { continue }
    # 미등록 + 24시간 넘게 안 움직인 idle: 과거 잡음이므로 제외
    if (-not $roster.ContainsKey($sid) -and $s.mins -gt 1440 -and $s.status -eq 'idle') { continue }

    $meta = $roster[$sid]
    $isSelf = $false
    $owner = '5qn9cSya8HkeQeez'
    $name = $s.title
    if ($meta) {
        $owner = $meta.owner; $name = $meta.name; $isSelf = $meta.self
    } else {
        $newSessions += $sid
    }
    $ownerName = if ($ownerNames.ContainsKey($owner)) { $ownerNames[$owner] } else { $owner }

    # prev 는 "status|updatedAt" 문자열로 저장한다 (updatedAt 변화까지 감지하기 위해)
    $prevRaw = if ($prev.ContainsKey($sid) -and $prev[$sid]) { [string]$prev[$sid] } else { '' }
    $prevStatus = if ($prevRaw -match '^([^|]*)\|') { $Matches[1] } else { $prevRaw }
    $prevUpdated = if ($prevRaw -match '\|(.+)$') { $Matches[1] } else { '' }
    $didWork = ($prevUpdated -ne '' -and $prevUpdated -ne $s.updatedAt)
    $hasPending = $pending.ContainsKey($sid)

    $kind = $null
    if ($isSelf) {
        $kind = $null
    } elseif ($s.status -in @('errored', 'suspended')) {
        $kind = 'ERROR'
    } elseif ($s.status -eq 'idle' -and ($prevStatus -eq 'running' -or $didWork)) {
        # 10분 폴링 사이에 돌고 끝난 경우까지 잡는다: 갱신시각이 움직였는데 지금 idle = 일 끝남
        $kind = 'FINISHED'
    } elseif ($s.status -eq 'idle' -and $s.mins -gt $STALL_IDLE_MIN -and $hasPending) {
        $kind = 'STALL'
    } elseif ($s.status -eq 'running' -and $s.mins -gt $SILENT_RUN_MIN) {
        $kind = 'SILENT'
    }

    # 억제: roster 에 suppress 가 있고 (status 동일 + 세션이 억제 시점 이후 안 움직임) 이면 알림하지 않는다.
    # 단, verdict 는 ERROR_SUPPRESSED 로 남겨 상태가 보이게 한다. 세션이 움직이면 자동 해제된다.
    if ($kind -and $kind -ne 'FINISHED' -and $meta -and $meta.suppress) {
        $sp = $meta.suppress
        $spStatus = [string]$sp.status
        if ($spStatus -eq $s.status) {
            try {
                $spSince  = [datetimeoffset]::Parse([string]$sp.since).LocalDateTime
                $sessUpd  = [datetimeoffset]::Parse([string]$s.updatedAt).LocalDateTime
                if ($sessUpd -le $spSince) {
                    Write-Log "억제 $($spStatus) : $name ($sid) — $($sp.reason)"
                    $kind = 'ERROR_SUPPRESSED'
                } else {
                    Write-Log "억제 해제 후보 : $name ($sid) — 세션이 억제 이후 움직임"
                }
            } catch {
                Write-Log "WARN: 억제 시각 파싱 실패 $name — $($_.Exception.Message)"
            }
        }
    }

    $rows += [pscustomobject]@{
        session = $sid; name = $name; title = $s.title; status = $s.status
        minutesSinceUpdate = $s.mins; pending = $hasPending
        owner = $owner; ownerName = $ownerName; assigned = [bool]$meta
        prevStatus = $prevStatus
        verdict = $(if ($kind) { $kind } else { 'OK' })
    }

    if ($kind -and $kind -ne 'ERROR_SUPPRESSED') {
        $findings += @{
            kind = $kind; session = $sid; name = $name
            lead = $owner; leadName = $ownerName; status = $s.status
            detail = "$($s.status) / $($s.mins)분 전 갱신 / prev=$prevStatus / pending=$hasPending"
        }
        Write-Log "감지 $kind : $name ($sid) — $($s.status), $($s.mins)분, prev=$prevStatus, owner=$ownerName"
    }
}

$newSessions = $newSessions | Select-Object -Unique
foreach ($sid in $newSessions) {
    if ($ignore.ContainsKey($sid)) { continue }
    $s = $sessions[$sid]
    $findings += @{
        kind = 'NEW_SESSION'; session = $sid; name = $s.title
        lead = '5qn9cSya8HkeQeez'; leadName = '총괄'; status = $s.status
        detail = "$($s.status) / $($s.mins)분 전 / '$($s.title)' — 명부에 없음"
    }
}

# ---------------------------------------------------------------- 순회 심박
$hbState = 'none'
$hbMin = 99999
try {
    if (Test-Path $heartbeatFile) {
        $hb = Get-Content $heartbeatFile -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($hb.at) {
            $hbRaw = $hb.at
            $hbStr = if ($hbRaw -is [datetime]) { $hbRaw.ToString('yyyy-MM-ddTHH:mm:ss') } else { [string]$hbRaw }
            $hbDt = [datetimeoffset]::Parse($hbStr, [cultureinfo]::InvariantCulture, [System.Globalization.DateTimeStyles]::AssumeLocal).LocalDateTime
            $hbMin = [int]($now - $hbDt).TotalMinutes
            if ($hbMin -gt $TOUR_STALE_MIN) {
                $hbState = 'stale'
                $findings += @{
                    kind = 'TOUR_DEAD'; session = '5qn9cSya8HkeQeez'; name = '팀장순회(10분)'
                    lead = '5qn9cSya8HkeQeez'; leadName = '총괄'; status = 'n/a'
                    detail = "순회 심박 ${hbMin}분 전 (임계 ${TOUR_STALE_MIN}분)"
                }
                Write-Log "감지 TOUR_DEAD : 순회 심박 ${hbMin}분 전"
            } else {
                $hbState = 'fresh'
                Write-Log "순회 심박 ${hbMin}분 전 (정상)"
            }
        }
    } else {
        Write-Log "WARN: tour-heartbeat.json 없음"
    }
} catch { Write-Log "WARN: 심박 읽기 실패 — $($_.Exception.Message)" }

# ---------------------------------------------------------------- 주입 + 저장
#
# 2026-11-24 00:35 수정 (순회 러너가 찾은 버그):
#   `& $CLI session resume ...` 가 동기 블로킹이라, 팀장 턴이 길면 스크립트가
#   저장 전에 종료됐다. 그 결과 state/last-inject 가 갱신되지 않아
#   ① 순회가 findings 0 으로 오판 ② 30분 억제가 안 걸려 10분마다 재주입.
#   해결: ① 저장을 주입보다 먼저 ② 주입은 Start-Process 로 비동기(대기 안 함).
#
$lastInjectFile = Join-Path $STATE 'last-inject.json'
$lastInject = @{}
if (Test-Path $lastInjectFile) {
    try {
        $lj = Get-Content $lastInjectFile -Raw -Encoding UTF8 | ConvertFrom-Json
        foreach ($p in $lj.PSObject.Properties) { $lastInject[$p.Name] = $p.Value }
    } catch { }
}

# 1) 억제 판정 + 주입 예정 목록 확정 (아직 주입하지 않는다)
$injected = @()
$toInject = @()
foreach ($f in $findings) {
    $key = "$($f.lead)|$($f.session)|$($f.kind)"
    if ($lastInject.ContainsKey($key)) {
        $prevT = [datetime]::Parse($lastInject[$key])
        if (($now - $prevT).TotalMinutes -lt 30) {
            Write-Log "재주입 억제 $key"
            continue
        }
    }

    if ($f.kind -eq 'FINISHED') {
        $msg = @"
[HQ 감시견] 작업 종료 감지 — 즉시 확인 필요
- 대상: $($f.name) ($($f.session))
- 상태: $($f.detail)
지시:
1) 그 세션이 마지막으로 하던 일의 산출물이 실제로 있는지 파일·DB·포트로 확인하라("했다"는 말 금지)
2) 있으면 완료 처리하고 다음 일을 배분하라. 없으면 무엇이 막혔는지 3분류로 판정하라
3) 회신 5줄 이내. 확인/추정/unknown 구분
"@
    } elseif ($f.kind -eq 'NEW_SESSION') {
        $msg = @"
[HQ 감시견] 명부에 없는 새 세션 발견 — 라우팅 결정 필요
- 세션: $($f.session) "$($f.name)"
- 상태: $($f.detail)
지시: 이 세션이 어느 프로젝트·어느 팀장 소속인지 판정해 hq\supervisor\state\roster.json 에 등록하라. 판정 불가면 "라우팅 불가"로 회신.
"@
    } else {
        $msg = @"
[HQ 감시견] 정지·오류 감지
- 대상: $($f.name) ($($f.session))
- 상태: $($f.detail)
- 판정: $($f.kind)
확인 후 재개 또는 재배분하라. 정지가 아니면 무시하고 "정상"만 회신.
"@
    }

    $toInject += @{ finding = $f; key = $key; msg = $msg }
}

# 2) 저장을 먼저 한다 — 주입이 실패하거나 프로세스가 죽어도 상태는 남는다
$byVerdict = @{}
foreach ($r in $rows) {
    if (-not $byVerdict.ContainsKey($r.verdict)) { $byVerdict[$r.verdict] = 0 }
    $byVerdict[$r.verdict] += 1
}

$newPrev = @{}
foreach ($sid in $sessions.Keys) { $newPrev[$sid] = "$($sessions[$sid].status)|$($sessions[$sid].updatedAt)" }

$report = @{
    generatedAt = $stamp
    totalSessions = $sessions.Count
    watched = $rows.Count
    byVerdict = $byVerdict
    tourHeartbeat = @{
        state = $hbState
        minutesAgo = $(if ($hbMin -eq 99999) { $null } else { $hbMin })
        staleThresholdMin = $TOUR_STALE_MIN
    }
    sessions = $rows
    findings = $findings
    injected = @()
    plannedInjections = @($toInject | ForEach-Object { @{ session = $_.finding.session; kind = $_.finding.kind; lead = $_.finding.leadName } })
}

if (-not $DryRun -and -not $Seed) {
    # 주입 예정분을 미리 억제 목록에 기록 (주입이 죽어도 30분 억제는 걸린다)
    foreach ($t in $toInject) { $lastInject[$t.key] = $now.ToString('o') }
    $lastInject | ConvertTo-Json -Depth 3 | Set-Content $lastInjectFile -Encoding UTF8
    $newPrev | ConvertTo-Json -Depth 3 | Set-Content $prevFile -Encoding UTF8
    $report | ConvertTo-Json -Depth 6 | Set-Content $stateFile -Encoding UTF8
}

# 3) 주입은 비동기로 던진다 (대기하지 않는다)
foreach ($t in $toInject) {
    $f = $t.finding
    if ($DryRun -or $Seed) {
        Write-Log "DRYRUN 주입 예정 -> $($f.leadName) : $($f.kind) $($f.name)"
        continue
    }

    $safeName = ($f.kind + '-' + $f.session)
    $outFile = Join-Path $LOGS ("inject-" + $now.ToString('yyyyMMdd-HHmmss') + "-" + $safeName + ".log")

    try {
        # 2026-11-24 03:56: resume 은 대상이 바쁘면 매달려 프롬프트가 커밋되지 않는다.
        # queue 는 즉시 반환하고 현재 스텝 뒤에 user 메시지로 커밋된다 (프로토콜 §18).
        $argList = @('session', 'queue', $f.lead, $t.msg, '--account', 'u0')
        $q = Start-Process -FilePath $CLI -ArgumentList $argList `
            -RedirectStandardOutput $outFile -RedirectStandardError ($outFile + '.err') `
            -WindowStyle Hidden -PassThru
        $q.WaitForExit(20000) | Out-Null

        # 2026-11-24 09:45 수정: $q.ExitCode 가 빈 값으로 돌아와 매 회차 "queue 실패" 로
        # 오판하고 resume 으로 폴백했다. 그 결과 06:24~09:34 주입 6회가 전부 블로킹
        # resume 으로 나가 프롬프트 커밋이 10~20분 늦었다.
        # ExitCode 대신 출력 파일로 판정한다 (CLI 는 성공 시 "ok <status>" 를 출력).
        $okOut = $false
        try {
            if (Test-Path $outFile) {
                $bodyTxt = Get-Content $outFile -Raw -Encoding UTF8 -ErrorAction SilentlyContinue
                # 성공 출력은 "ok  running" / "ok  idle". 실패는 "Session not found" 등.
                # 줄 시작의 ok 만 인정한다 (본문 어딘가의 'ok' 오탐 방지).
                if ($bodyTxt -match '(?m)^\s*ok\b') { $okOut = $true }
            }
        } catch { }

        if (-not $okOut) {
            $argList2 = @('session', 'resume', $f.lead, $t.msg, '--account', 'u0')
            Start-Process -FilePath $CLI -ArgumentList $argList2 `
                -RedirectStandardOutput ($outFile + '.resume.log') -RedirectStandardError ($outFile + '.resume.err') `
                -WindowStyle Hidden | Out-Null
            Write-Log "주입(queue 출력에 ok 없음 -> resume 폴백) -> $($f.leadName): $($f.kind) $($f.name)"
        } else {
            Write-Log "주입(queue) -> $($f.leadName): $($f.kind) $($f.name)"
        }
        $injected += $f
    } catch {
        Write-Log "NG: 주입 실패 $($f.leadName) — $($_.Exception.Message)"
    }
}

# 4) 주입 결과만 갱신해서 state 다시 쓰기
if (-not $DryRun -and -not $Seed) {
    $report.injected = @($injected | ForEach-Object { @{ session = $_.session; kind = $_.kind; lead = $_.leadName } })
    $report | ConvertTo-Json -Depth 6 | Set-Content $stateFile -Encoding UTF8
}

$summary = "감시 $($rows.Count)/$($sessions.Count) / 감지 $($findings.Count) / 주입 $($injected.Count)"
Write-Log "=== 종료: $summary ==="

if ($Verbose2 -or $DryRun -or $Seed) {
    Write-Output $summary
    Write-Output ("  상태별: " + (($byVerdict.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join ' '))
    $findings | ForEach-Object { Write-Output ("  {0} {1} ({2}) -> {3}" -f $_.kind, $_.name, $_.session, $_.leadName) }
}

exit 0