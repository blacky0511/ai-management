# Browser-only loopback control API v1

Source root: `C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete`.
New modules only. The desktop/core/auth/transport modules are not patched.

## Start

Use the same installed Python environment as NAC. The launcher does not install packages.
Create a private token file containing an unpredictable ASCII bearer token (32..4096 chars); keep its ACL restricted to the current user and the trusted Next server. Never return its contents to a browser.

```powershell
Set-Location C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete
.\scripts\run_web_browser_control.ps1 -Python .\.venv-packet-017\Scripts\python.exe -TokenFile C:\private\control.token -StatusFile C:\private\control-status.json -Port 0 -ReadOnly
```

`-DbPath` is an operator CLI parameter only. Default is `config.DATA_DIR/account_manager.sqlite`. Only `127.0.0.1` binding is accepted. Port 0 chooses a free port and atomically writes the actual `port`, `base_url`, `pid`, `source_root`, `db_path`, browser mode and read-only flag to the status file. It never contains the bearer. A process-held OS lock keyed by canonical DB path prevents two control services. The persistent lock PID text is informational; stale files never grant ownership.

Remove `-ReadOnly` only for explicit real operations. Read-only GETs use SQLite `mode=ro`, not the schema-writing AccountStore constructor. No account/browser/login/search validation was run during development.

## Transport contract

All requests including health require `Authorization: Bearer <server-only token>` and a loopback Host matching the actual port. Write requests require `Content-Type: application/json`. There are no token query parameters or wildcard CORS headers. Browser origins are rejected by default; the Next server-only proxy calls this API with no Origin. Unknown keys are rejected. JSON body maximum is 2 MiB. Duplicate JSON keys/length headers, transfer encoding, and unbounded imports are rejected. Error bodies/logs never contain exception text, raw logs, secrets, HTTP paths or request bodies.

Success envelope: `{ "ok": true, "data": ... }`.
Error envelope: `{ "ok": false, "error": { "code": "fixed_enum", "message": "generic public message" } }`.

| Method/path | Request or response data |
|---|---|
| GET `/v1/health` | `{api_version:1,execution_mode:'browser',login_transport:'browser',read_only,pid}` |
| GET `/v1/status?since=0` | `{running,external_owner_detected:boolean,operation_id,controller,progress,maintenance,observations,logs:[Event],log_cursor,log_oldest_seq,logs_truncated}`. since is an optional exclusive nonnegative sequence cursor. |
| GET `/v1/settings` | `{desktop,search_workers:null\|object,account}` |
| PUT `/v1/settings` | Partial top-level `{desktop?,search_workers?,account?}`. Desktop merges; complete validated search_workers when supplied; account merges, including nested imap. Omit search_workers if null. |
| GET `/v1/accounts` | Query `offset=0&limit=50&q=...&health=...&auth=...&email=...&recovery=...&profile=...&enabled=...`; `{items,total,matched,offset,limit,counts}`. Max page size 500. Counts are whole-store facets; matched is all AND-filtered matches before pagination. |
| POST `/v1/accounts` | `{naver_id,password,name?,birth_date?,gender?,enabled?}`. Password is write-only. Returns public item. |
| PATCH `/v1/accounts/{id}` | Same public fields plus optional write-only replacement password. `naver_id` is immutable. Partial public edits preserve other fields. |
| DELETE `/v1/accounts/{id}` | No body. Permanent store-owned delete; leased account returns 409. |
| POST `/v1/accounts/import` | `{xlsx_base64}`. Max 1 MiB decoded XLSX, 16 MiB expanded ZIP, 1000 entries, 10000 imported rows. No caller filename/path. Returns `{saved,failed}`. |
| POST `/v1/accounts/validate` | `{account_ids:[positive integers]}`. Nonempty selected IDs only; never all queued accounts. Starts finite existing run_maintenance with action validate and zero searches. |
| POST `/v1/accounts/jobs` | `{account_ids,action:'verify'\|'onboard'\|'recover'\|'validate',execute?:boolean}`. execute defaults false and queues selected accounts only. validate requires execute true or dedicated validate endpoint. |
| GET `/v1/keywords` | `{rows:[KeywordRow]}`. No missing-target defaults. |
| PUT `/v1/keywords` | `{rows:[KeywordRow]}`. Exact canonical GUI definitions. |
| POST `/v1/start` | `{source:'saved'\|'rows',rows?:[KeywordRow],continuous?:boolean,settings?:{desktop?,search_workers?},execution_mode?:'browser',login_transport?:'browser'}` |
| POST `/v1/stop` | `{operation_id?:string}`. If supplied it must match the active/latest operation; stale mismatch returns 409 before cancel. No ID means explicit operator stop of this service's own operation. |
| POST `/v1/autocomplete-check` | `{searchKeyword:string,fullKeyword:string}`. Prefix vs full target are distinct. Actual fresh owned non-login DOM probe, not an HTTP inference. |

`KeywordRow = {keyword:string,daily_target:integer(1..1000000),warmup_keyword?:string,start_date?:YYYY-MM-DD|null,end_date?:YYYY-MM-DD|null,enabled?:boolean}`. Explicit daily_target is mandatory even if an older GUI loader would default to 100. No saved rows are invented, and worker count never multiplies the target. Web Start additionally requires a nonblank `warmup_keyword` for every enabled row, for both saved and caller-supplied sources; otherwise it returns HTTP 409 `search_keyword_required` rather than using a GUI fallback. GET and keyword-save compatibility are unchanged and may retain blank warmup values; disabled rows may also retain them. Both keyword fields must be supplied before a retained enabled row can actually start through this service.

`source:'saved'` defaults continuous true for GUI daily scheduling; `source:'rows'` defaults finite false for a web slot. Explicit continuous can override either. Start returns `{accepted:true,operation_id,execution_mode:'browser',login_transport:'browser',workers,tasks:[{keyword,daily_target}]}`. Start settings overrides apply to that operation without rewriting saved GUI preferences. Existing packet/hybrid saved preferences remain visible and intact on disk, but execution is always browser/browser. Caller requests for packet/hybrid/native login are rejected.

## UI-safe schemas

Account item fields: `id,account_id,naver_id,name,birth_date,gender,enabled,health,auth,email,recovery,profile,health_status,auth_status,email_status,recovery_status,mail_config_status,assigned_email,registered_email,email_verified,requested_action,first_auth_outcome,last_auth_outcome,auth_checked_at,last_probe_reason,created_at,updated_at,ready,credential_change_pending,lease_state,lease`.
`profile` is `bound|unbound`, never the internal profile ID/snapshot. `lease` is null or `{state,expires_at,worker_id,proxy_port}`. No passwords, password candidates, cookies, decrypted email hints, mail secrets, bearer, profile secrets, tokens or unrestricted error strings are emitted. Facets `counts` use `health/auth/email/recovery/profile/enabled` mapped to `{canonicalEnum:count}`.

`desktop` uses existing GUI keys: `login,normal_only,schedule,reset,browse_articles,require_native_search,maxsess,kwmin,kwmax,gapmin,gapmax,keyhold,keyscale,host,negctl,share,execution_mode,login_transport`.
`search_workers` is `{engine:'cdp'|'os',workers,worker_slots:[{worker_id,proxy_port,x,y,width,height}],browser_input_engine?}`. Existing uniqueness/count/port validation is reused. No generated ports replace saved ones.
`account` contains existing public account settings (`domains`, `imap:{host,port,user,folder,allowed_senders}`, maintenance `worker_slots`, other store-supported public keys). PUT additionally accepts write-only `account.imap_password`; absent/empty preserves the secret, nonempty replaces it. Secret is never present in GET.

`controller` contains `running,stop_requested,started_at,finished_at,elapsed_s,sessions,success,failed,schedule_day,waiting_until,error:boolean,execution_mode:'browser',login_transport:'browser'`. `progress` is the existing count-only JobManager.progress_state() after an operation, or an idle saved-definition view before one. `maintenance` contains `running,summary,events` plus selected `account_ids,action,operation_id` for started maintenance. Sanitized maintenance events drop internal profile IDs.

`observations` are at most 500 controller-owned DOM candidate impressions: `{searchKeyword,fullKeyword,suggestions,position:number|null,source:'browser_dom',kind:'candidate_observation',observed_at,operation_id}`. HTTP/native observations and success flags do not create candidate evidence. Nothing creates an untested X/not-found state merely because no observation exists. Candidate impressions do not prove target search completion or quota credit.

## Browser ownership and probe

Real Start is BatchConfig -> existing JobManager.start -> batch -> existing browser orchestrator, persistent profile and durable account/worker/port lease functions. No Tk application/window is constructed. Independent NAC GUI process inventory is checked conservatively before real search/maintenance/probe. Unknown inventory fails closed, and no live process/profile is killed to make room. Status includes `external_owner_detected:boolean`, meaning another executor was detected OR inventory needs verification. The read-only process inventory is cached for at most five seconds for status; Start, maintenance execution and probe always refresh it. The field does not mean the local service itself is running a task. Stop only signals this service's own operation, never all NAC/PC processes.

Autocomplete check is an actual separate one-shot implementation: create a new unique `NAC-PROBE-*` Android mobile profile directly through the existing AntidetectClient; no account login, saved account profile, shared proxy port or legacy DB profile mapping is touched. It uses direct egress, CDP input and `rank.measure_ac(record=False)` visible-DOM semantics. It rejects any existing native running profile and only stops/deletes its own newly created ID. Stop is confirmed using fresh running_profiles; deletion is independently confirmed. Uncertain cleanup fences further Start/probe until operator cleanup/restart. No launch retry can accidentally create duplicate profiles.

Success data additionally contains `candidates:string[]` (and `suggestions` alias), `position`, `total`, `operation_id`, `egress:'direct_non_login_probe'`. Failed/unsafe ownership is 409 and never saved as measured absence. This is a new non-login observation, not an authenticated account's personalized result. Native browser launch/navigation/typing can require roughly a minute; proxy timeout should allow it.

## Explicit auxiliary differences

Raw RING log messages are intentionally not exported. The service instead exports a bounded, operation-owned structured event ring, described below. There is no arbitrary command/file endpoint, external profile attachment, imported account export with credentials, GUI window placement preview, remote deployment/pairing, or background autocomplete monitor. The actual browser operation APIs and safe one-shot candidate probe are implemented, but tests are synthetic only, not field validation.

```powershell
Set-Location C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete
.\.venv-packet-017\Scripts\python.exe -m pytest tests/test_web_browser_control.py -q
```

## Structured progress log

`GET /v1/status?since=123` returns ring entries with `seq > 123`. `log_cursor` is the current latest sequence, `log_oldest_seq` is the earliest retained sequence or null, and `logs_truncated` reports whether the requested cursor predates retained entries. Ring capacity is 1000 and sequences are monotonic for the service lifetime. A client should replace its cursor with the returned log_cursor, including after service restart.

Each event is `{seq:int,ts:UTC_ISO,level:'INFO'|'WARNING',event:fixed_enum,msg:fixed_Korean_message,operation_id:32_hex,...allowlisted_nonnegative_integer_counters,phase?:known_enum,action?:known_enum}`. No source logger message, exception payload, account name, keyword, profile ID, token or other free-form input is accepted into these event fields. Events with a stale or unknown operation ID are dropped.

Events: `start_accepted`, `stop_requested`, `controller_counters`, `controller_state`, `maintenance_accepted`, `maintenance_progress`, `maintenance_finished`, `maintenance_failed`. A start acceptance explicitly means the request was accepted, NOT that a browser engine ran or any search succeeded. `controller_state.phase` active/idle describes the controller worker thread only. Controller sessions/success/failed integer snapshots are logged when they change; maintenance callbacks contribute only existing sanitized states and integer counts. A returned maintenance runner is not labeled successful merely because it returned.

## Managed Excel mirror status/retry

`GET /v1/accounts/excel-sync[?account_ids=1,2,3]` (ungated, works read-only) returns `{file_exists,total_accounts,jobs,counts:{pending,synced,not_required},pending_reasons:{reason:n},items:[{account_id,excel_sync_status,excel_sync_reason}]}`. `account_ids` is optional, comma separated, 1..100 unique positive ints; `items` is empty without it. Unknown ID -> 404 `account_not_found`; bad/duplicate/too many -> 400 `selected_account_ids_required`; other query keys -> 400.

`POST /v1/accounts/excel-sync` body `{account_ids:[int]}` (exactly that key; nonempty, <=100, positive ints, no duplicates). Gates: not read-only (403), controller/slot idle and no independent GUI owner (409 `already_running`/`independent_browser_owner`), no lease on any selected account (409 `account_leased`), all IDs exist (404). It retries ONLY existing `pending` confirmed-password outbox jobs via `account_excel_sync.sync_account_password`; synced or job-less accounts are not touched. It never verifies/recovers accounts, promotes or generates candidates, and pending password candidates stay unsynced (`password_confirmation_pending`). Response: `{requested,attempted,synced,pending,not_required,file_exists,items:[{account_id,excel_sync_status:'pending|synced|not_required',excel_sync_reason,attempted}]}`. Reasons are an allowlist (`synced,already_synced,confirmed_password_pending,no_confirmed_password_job,password_confirmation_pending,workbook_busy,workbook_locked,workbook_unsafe_path,workbook_schema_mismatch,workbook_duplicate_or_invalid_identity,workbook_identity_mismatch,confirmed_generation_changed,workbook_write_failed`); anything else maps to `workbook_write_failed`. The local managed mirror is updated in place; there is no XLSX download, and passwords, paths and raw errors are never returned.

Account items additionally carry `excel_sync_status` and `excel_sync_reason` (same enums). Tests: `tests/test_web_browser_control_excel.py` (synthetic temp DB/XLSX only).
