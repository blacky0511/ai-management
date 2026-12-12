<#
.SYNOPSIS
    Applies V2 Plan 1 (Neon-centered 31-employee model & reasoning-effort roster)
    safely through the local V2 HQ API (`POST /api/v1/employees/{id}/update`).

.DESCRIPTION
    Defaults to `-DryRun` mode (read-only diff output; never mutates the live DB).
    Pass `-Apply` explicitly to send `POST /api/v1/employees/{id}/update` with `actor: "ceo"`
    only for employees whose provider, model, or reasoning effort differs from Plan 1.
#>
[CmdletBinding()]
param(
    [switch]$DryRun,
    [switch]$Apply,
    [string]$BaseUrl = "http://127.0.0.1:8787",
    [string]$Token = ""
)

$ErrorActionPreference = "Stop"

if ($DryRun -and $Apply) {
    throw "Cannot specify both -DryRun and -Apply at the same time."
}

$isApplyMode = [bool]$Apply
if (-not $isApplyMode) {
    $DryRun = $true
}

# Resolve API token from environment if not explicitly passed (never printed).
if ([string]::IsNullOrWhiteSpace($Token)) {
    $Token = $env:V2_API_TOKEN
}
if ([string]::IsNullOrWhiteSpace($Token)) {
    $Token = [Environment]::GetEnvironmentVariable("V2_API_TOKEN", "User")
}

$headers = @{
    "Accept" = "application/json"
}
if (-not [string]::IsNullOrWhiteSpace($Token)) {
    $headers["Authorization"] = "Bearer $($Token.Trim())"
}

$plan1Roster = @(
    # Council Leads (3)
    @{ id = "elvin";      group = "Council";  provider = "gemini-cli";   model = "gemini-4-neon";           effort = "high"   },
    @{ id = "levi";       group = "Council";  provider = "claude-cli";   model = "claude-fable-5-2";        effort = "xhigh"  },
    @{ id = "hange";      group = "Council";  provider = "openai-codex"; model = "gpt-6.3-astra";           effort = "xhigh"  },

    # Division 1: Engineering (11)
    @{ id = "sasha";      group = "Div1";     provider = "openai-codex"; model = "gpt-6.3-astra";           effort = "high"   },
    @{ id = "armin";      group = "Div1";     provider = "openai-codex"; model = "gpt-6.3-astra";           effort = "high"   },
    @{ id = "bertholdt";  group = "Div1";     provider = "openai-codex"; model = "gpt-6.3-astra";           effort = "high"   },
    @{ id = "jean";       group = "Div1";     provider = "gemini-cli";   model = "gemini-4-neon";           effort = "high"   },
    @{ id = "eld";        group = "Div1";     provider = "claude-cli";   model = "claude-opus-5-5";         effort = "high"   },
    @{ id = "connie";     group = "Div1";     provider = "openai-codex"; model = "gpt-6.1-sol";             effort = "xhigh"  },
    @{ id = "onyankopon"; group = "Div1";     provider = "openai-codex"; model = "gpt-6.3-astra";           effort = "high"   },
    @{ id = "mikasa";     group = "Div1";     provider = "claude-cli";   model = "claude-opus-5-5";         effort = "high"   },
    @{ id = "marlo";      group = "Div1";     provider = "claude-cli";   model = "claude-fable-5-2";        effort = "xhigh"  },
    @{ id = "reiner";     group = "Div1";     provider = "gemini-cli";   model = "gemini-4-neon";           effort = "medium" },
    @{ id = "annie";      group = "Div1";     provider = "gemini-cli";   model = "gemini-4-neon";           effort = "medium" },

    # Division 2: Design / Content / Marketing (6)
    @{ id = "moblit";     group = "Div2";     provider = "openai-codex"; model = "gpt-6.3-astra";           effort = "high"   },
    @{ id = "petra";      group = "Div2";     provider = "claude-cli";   model = "claude-opus-5-5";         effort = "medium" },
    @{ id = "eren";       group = "Div2";     provider = "claude-cli";   model = "claude-opus-5-5";         effort = "high"   },
    @{ id = "ymir";       group = "Div2";     provider = "gemini-cli";   model = "gemini-4-neon";           effort = "high"   },
    @{ id = "hitch";      group = "Div2";     provider = "claude-cli";   model = "claude-opus-5-5";         effort = "medium" },
    @{ id = "falco";      group = "Div2";     provider = "claude-cli";   model = "claude-opus-5-5";         effort = "medium" },

    # Division 3: Planning / Ops / Research / Support (6)
    @{ id = "zeke";       group = "Div3";     provider = "claude-cli";   model = "claude-fable-5-2";        effort = "high"   },
    @{ id = "pieck";      group = "Div3";     provider = "gemini-cli";   model = "gemini-4-neon";           effort = "high"   },
    @{ id = "miche";      group = "Div3";     provider = "gemini-cli";   model = "gemini-4-neon";           effort = "medium" },
    @{ id = "pixis";      group = "Div3";     provider = "gemini-cli";   model = "gemini-4-neon";           effort = "medium" },
    @{ id = "oluo";       group = "Div3";     provider = "gemini-cli";   model = "gemini-4-neon";           effort = "medium" },
    @{ id = "historia";   group = "Div3";     provider = "gemini-cli";   model = "gemini-4-neon";           effort = "medium" },

    # Reserve & Special Automation Specialists (5)
    @{ id = "porco";      group = "Reserve";  provider = "inferhub";     model = "deepseek-v4.1-flash-1017"; effort = "max"   },
    @{ id = "kenny";      group = "Reserve";  provider = "openai-codex"; model = "gpt-6.3-astra";           effort = "high"   },
    @{ id = "yelena";     group = "Reserve";  provider = "claude-cli";   model = "claude-opus-5-5";         effort = "high"   },
    @{ id = "floch";      group = "Reserve";  provider = "gemini-cli";   model = "gemini-4-neon";           effort = "medium" },
    @{ id = "nile";       group = "Reserve";  provider = "gemini-cli";   model = "gemini-4-neon";           effort = "medium" }
)

$base = $BaseUrl.TrimEnd("/")
$modeLabel = if ($isApplyMode) { "APPLY" } else { "DRY-RUN" }
Write-Host "=== V2 Plan 1 Roster Sync ($modeLabel) | Target: $base ==="

# Check V2_OMP_ROUTING configuration in load-v2-env.ps1 (non-secret verification).
$envScript = Join-Path $PSScriptRoot "load-v2-env.ps1"
if (Test-Path $envScript) {
    $hasOmpRouting = Select-String -Path $envScript -Pattern 'V2_OMP_ROUTING\s*=\s*"openai-codex,inferhub"' -Quiet
    Write-Host ("OMP routing default in load-v2-env.ps1 (openai-codex,inferhub): " + $(if ($hasOmpRouting) { "OK" } else { "CHECK REQUIRED" }))
}

$employeesResp = Invoke-RestMethod -Method Get -Uri "$base/api/v1/employees" -Headers $headers -TimeoutSec 10
$currentById = @{}
foreach ($emp in $employeesResp) {
    if ($emp -and $emp.id) {
        $currentById[$emp.id.ToString().ToLowerInvariant()] = $emp
    }
}

$toChange = 0
$unchanged = 0
$missing = 0
$applied = 0
$failed = 0

foreach ($target in $plan1Roster) {
    $id = $target.id
    $key = $id.ToLowerInvariant()
    $targetSpec = "$($target.provider) / $($target.model) / $($target.effort)"

    if (-not $currentById.ContainsKey($key)) {
        $missing++
        Write-Host ("[MISSING]   {0,-12} ({1,-7}) | (not found in /api/v1/employees) -> {2}" -f $id, $target.group, $targetSpec)
        continue
    }

    $cur = $currentById[$key]
    $curSpec = "$($cur.default_provider) / $($cur.default_model_id) / $($cur.default_reasoning_effort)"
    $same = ($cur.default_provider -eq $target.provider) -and
            ($cur.default_model_id -eq $target.model) -and
            ($cur.default_reasoning_effort -eq $target.effort)

    if ($same) {
        $unchanged++
        Write-Host ("[UNCHANGED] {0,-12} ({1,-7}) | {2}" -f $id, $target.group, $curSpec)
        continue
    }

    $toChange++
    if (-not $isApplyMode) {
        Write-Host ("[CHANGE]    {0,-12} ({1,-7}) | {2} -> {3}" -f $id, $target.group, $curSpec, $targetSpec)
        continue
    }

    $payload = @{
        default_provider         = $target.provider
        default_model_id         = $target.model
        default_reasoning_effort = $target.effort
        actor                    = "ceo"
    } | ConvertTo-Json -Compress

    try {
        $postHeaders = $headers.Clone()
        $postHeaders["Content-Type"] = "application/json; charset=utf-8"
        $updated = Invoke-RestMethod -Method Post -Uri "$base/api/v1/employees/$id/update" -Headers $postHeaders -Body ([System.Text.Encoding]::UTF8.GetBytes($payload)) -TimeoutSec 10
        $applied++
        Write-Host ("[APPLIED]   {0,-12} ({1,-7}) | {2} -> {3}/{4}/{5}" -f $id, $target.group, $curSpec, $updated.default_provider, $updated.default_model_id, $updated.default_reasoning_effort)
    } catch {
        $failed++
        Write-Host ("[ERROR]     {0,-12} ({1,-7}) | {2}" -f $id, $target.group, $_.Exception.Message)
    }
}

Write-Host "------------------------------------------------------------------------"
if (-not $isApplyMode) {
    Write-Host ("Summary [DRY-RUN]: total={0}, to_change={1}, unchanged={2}, missing={3} (live DB untouched)" -f $plan1Roster.Count, $toChange, $unchanged, $missing)
} else {
    Write-Host ("Summary [APPLY]: total={0}, applied={1}, unchanged={2}, missing={3}, failed={4}" -f $plan1Roster.Count, $applied, $unchanged, $missing, $failed)
    if ($failed -gt 0) {
        exit 1
    }
}
