# SlotRunner v2 machine handoff

This is a headless Node service and a Python machine executor, not Tk and not a web GUI. SDK installation and unit tests do not provision machines, validate accounts, launch browsers, claim live work or search. The separate explicit local provisioner creates only an OFF device and private configuration after stopped-DB backup and original-row fingerprint verification. No OS autostart is installed. Enable is explicit.

## Files

- `web/scripts/slot-runner.mjs`: revision-fenced claim/report SDK, durable protocol-v2 private journal, finite one-day delivery.
- `web/scripts/provision-local-slot-runner.mjs`: explicit stopped-local-preview installer, additive migration, DB backup/preservation check, ADMIN-owned OFF device and private token/config files. Requires `--owner`, `--server-url` and an absolute private `--proof` path. It never claims, starts a browser or changes GUI settings. Restrict generated directory NTFS ACLs to the operator and SYSTEM.
- `web/scripts/start-slot-runner.mjs`: detached worker, default paused, private log/status/stop flag.
- `web/scripts/stop-slot-runner.mjs`: stop flag followed by confirmed worker shutdown, no controller/GUI kill.
- `naver_autocomplete/nac/slot_executor.py`: named Python adapter for the authenticated local browser sidecar.
- `web/scripts/slot-runner.test.mjs`, `naver_autocomplete/tests/test_slot_executor.py`: offline fixtures only.

## Machine configuration

Create a private machine directory outside version control. Store secrets in files with mode 0600 and parent mode 0700. On Windows also restrict NTFS ACLs to the operator and SYSTEM; mode 0600 alone does not enforce Windows access control. Do not put credentials in CLI arguments, logs, source or exported process environments.

`machine.json` (all paths absolute; replace placeholder constants locally):

```json
{
  "deviceTokenFile": "C:/PLACEHOLDER_PRIVATE/device.key",
  "env": {
    "SLOT_SERVER_URL": "https://PLACEHOLDER_REMOTE_HOST",
    "SLOT_READONLY_HEARTBEAT": "1",
    "SLOT_EXECUTOR_COMMAND": "[\"C:/PLACEHOLDER_PROJECT/naver_autocomplete/.venv/Scripts/python.exe\",\"-E\",\"-u\",\"-m\",\"nac.slot_executor\"]",
    "SLOT_SOURCE_ROOT": "C:/PLACEHOLDER_PROJECT/naver_autocomplete",
    "SLOT_EXECUTOR_CONFIG": "C:/PLACEHOLDER_PRIVATE/executor.json",
    "SLOT_JOURNAL_PATH": "C:/PLACEHOLDER_PRIVATE/journal.json",
    "SLOT_STOP_GRACE_MS": "60000"
  }
}
```

Use the actual project Python interpreter containing the NAC source dependencies. `SLOT_SOURCE_ROOT` is the directory containing `nac/`, not the Git repository root. Child environment is allowlisted, excluding server tokens, arbitrary PYTHONPATH/PYTHONHOME and pip configuration. `-E` ignores inherited Python configuration.

`executor.json`:

```json
{
  "statusFile": "C:/PLACEHOLDER_WEB_DATA/browser-control.status.json",
  "tokenFile": "C:/PLACEHOLDER_WEB_DATA/browser-control.key"
}
```

These are the existing browser-controller service files, discovered from `web/scripts/browser-control-service.mjs`: `dataDir/browser-control.status.json` has `base_url`, and the token is `dataDir/browser-control.key`. Use the real web service data directory. Never copy the URL/token into a public file. The executor does not guess ports, create accounts, spawn the controller or write GUI preferences.

## Commands

Run from the repository root, replacing the configuration path:

```powershell
# Ready service without claims/search. No OS autostart is configured.
node web/scripts/start-slot-runner.mjs --config C:/PLACEHOLDER_PRIVATE/machine.json
# Stop and wait for owned operation cleanup, then re-launch enabled explicitly.
node web/scripts/stop-slot-runner.mjs --config C:/PLACEHOLDER_PRIVATE/machine.json
node web/scripts/start-slot-runner.mjs --config C:/PLACEHOLDER_PRIVATE/machine.json --enabled
# Confirmed scoped stop, not taskkill against the detached sidecar.
node web/scripts/stop-slot-runner.mjs --config C:/PLACEHOLDER_PRIVATE/machine.json
```

Startup reports only PID, paused state and status-file path. `runner.log`, `status.json`, `stop.flag` reside beside `machine.json`; journal and executor config use configured paths. A spawn acknowledgement is not a readiness/completion claim. Inspect private status and journal for accepted state. There is no automatic crash restart or OS autostart.

## Protocol and verification

`target` v2 preserves `contractVersion:2`, `basis:DAILY`, `hitsPerSlot:50`, `targetDailyHits=slotCount*50`, inclusive `periodDays`, `totalTargetHits=targetDailyHits*periodDays`, and optional `deliveryTargetHits`. `workDay` must lie inside the full campaign snapshot period. The current lease delivers only the remaining current-day target, then other campaigns may be claimed. Day FINISHED may return QUEUED for the next day; only all-period completion returns SUCCEEDED.

Before claim, bearer-authenticated `GET /v1/slot/preflight` must return `ok:true,data.ready:true`; busy/unavailable stays idle. A race-start rejection never emits false STARTED. `/start` is preparation-only, with stable random `request_key` and private `owner_key`. The wrapper emits `started`, SDK durably reports STARTED with operationId, validates server ACK, then writes `started_ack` on still-open stdin. Only then may the wrapper POST `/activate`. Operation ownership key is only in JSON bodies, never URLs.

Status returns only adapter-issued receipts. SDK validates exact operation/day/keywords, canonical millisecond UTC timestamp, source and lowercase digest, signs canonical `[jobId,revision,receiptId,day,observedAt,operationId,searchKeyword,keyword,source,responseDigest]` using HMAC-SHA256 with UTF-8 leaseToken, and journals every unique receipt before PROGRESS. Retries reuse identical bytes. A server typed ACK, including acceptedReceipts/idempotence, is required before receipt credit. Logs, numeric deltas, session outcomes and autocomplete requests never provide credit.

Remote HEARTBEAT is sent every 60 seconds; wrapper ownership heartbeat is every 5 seconds. FINISHED requires all current delivery receipts acknowledged, explicit wrapper completion, quiescent/confirmed cleanup, owned child exit 0 and valid deadline. Exit 0 alone never succeeds. Interrupt sends stdin stop, then scoped local stop and cleanup polling; only after grace timeout may the SDK kill its owned wrapper tree. Timeout or unconfirmed cleanup results in FAILED, never FINISHED. The detached controller's owner watchdog independently stops its owned work.

A transport-ambiguous claim stops for manual reconciliation instead of claiming again. A transport-ambiguous activate is never re-executed; wrapper requests scoped stop. Only prepare (stable key), report (fenced/idempotent), read status and heartbeat are retry-safe. Old, active or malformed journals require manual review; do not delete journal/locks to force execution. Terminal pending reports replay without spawning a new operation. No arbitrary import/backend/plugin environment hooks exist.

## Offline verification

```powershell
node --test web/scripts/slot-runner.test.mjs
Push-Location naver_autocomplete
py -3.12 -E -m unittest discover -s tests -p test_slot_executor.py -v
Pop-Location
```

These tests use fixture HTTP/Node children or explicitly injected Python fake RPC. They establish protocol behavior, not live browser evidence, deployment, actual day quota or published release status.

## Device server gate and cancellation

The server device flag `slotExecutionEnabled` defaults false. A successful claim response `{job:null,paused:true}` keeps the enabled poller connected without spawning work. This server gate is separate from launcher paused mode: local paused mode does not claim at all. Enabling the background process is not enabling the server device or campaign.

If a STARTED, PROGRESS or HEARTBEAT ACK contains `job.cancellationRequestedAt`, SDK sends scoped stdin stop and waits for wrapper cleanup; STARTED cancellation suppresses `started_ack`, preventing activation. The final event is FAILED, not FINISHED, with FAILED/EXPIRED accepted per server contract. Disabled devices may still send cleanup reports. Local preflight busy idles without remote claim. Optional `SLOT_READONLY_HEARTBEAT=1` sends authenticated `GET /api/nac/device/config` every 60 seconds while paused or locally busy. The response body is cancelled immediately, never parsed, applied or logged. This updates remote lastSeen without starting jobs or account validation. HTTP 401/403 logs `DEVICE_TOKEN_REJECTED` and stops permanently; transient errors back off.

The top-level `deviceTokenFile` (alias `tokenFile`) is loaded privately by the launcher worker, trimmed, and used only in the local runtime config. Relative paths resolve beside `machine.json`. Do not also store `env.SLOT_DEVICE_TOKEN` when using the file option. The key file contains exactly the issued 43-character base64url device token, with restricted ACLs. This is separate from the local controller token file in `executor.json`.
