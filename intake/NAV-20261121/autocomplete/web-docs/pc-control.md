# PC control gateway (loopback) for a Cloudflare Access tunnel

`scripts/pc-control-gateway.mjs` is an authenticated reverse proxy that binds only `127.0.0.1:60921` and forwards to the existing GUI-free Python browser controller (`nac.web_browser_control`, dynamic loopback port). It runs independently of the local Next preview. It does not create tunnels, DNS, Access apps or any OS autostart entry; the tunnel is configured remotely to `http://127.0.0.1:60921` with the exact Host `127.0.0.1:60921`.

## Files

- `scripts/pc-control-gateway.mjs` gateway, cloudflared supervisor, lock/status helpers
- `scripts/start-pc-control.mjs` detached launcher
- `scripts/stop-pc-control.mjs` stop via the private `stop.flag`
- `scripts/pc-control-gateway.test.mjs` synthetic loopback tests
- Private state: `<data dir>/pc-control/{gateway.status.json,gateway.lock,stop.flag,gateway.log,cloudflared.log}`. The data dir defaults to `NAC_LOCAL_DATA_DIR` or `web/.local-preview`, the same place as `browser-control.key`.

## Launch

```powershell
cd C:\Users\PHS\workspaces\naver_autocomplete\web
# gateway only (starts/reuses the Python controller through ensureBrowserControl)
C:\Users\PHS\tools\nodejs\node.exe scripts\start-pc-control.mjs
# gateway plus an owned cloudflared child (paths are yours; token file holds the tunnel token, not argv)
C:\Users\PHS\tools\nodejs\node.exe scripts\start-pc-control.mjs --cloudflared C:\path\cloudflared.exe --tunnel-token-file C:\path\private\tunnel.token
# stop
C:\Users\PHS\tools\nodejs\node.exe scripts\stop-pc-control.mjs
```

Options: `--port` (default 60921, must match the remote tunnel service URL), `--data-dir`. `browser-control.key` must already exist (the key is not created by the gateway; ensureBrowserControl creates it if absent when the controller is started). Nothing is printed except a status line without secrets.

cloudflared is run as `cloudflared tunnel --no-autoupdate run --token-file <file>` (this order follows the documented CLI where `--no-autoupdate` is a `tunnel` flag and `--token-file` is a `tunnel run` flag). This was not field tested here; confirm with `cloudflared tunnel run --help` on your build. The token never appears in argv or logs, and the child gets a minimal environment.

## Status

`gateway.status.json` holds `pid`, `running`, `gatewayListening`, `controlReady` (a real authenticated `/v1/health` probe every 10 s) and `tunnel` `{enabled, childAlive, pid, restarts, gaveUp, remoteConnected:"unverified"}`. `childAlive` only means the owned cloudflared process exists; it is never reported as a remote connection. Verify the remote side from the Cloudflare dashboard or by an Access-authenticated request.

## Request policy

Every request, including `/v1/health`, needs `Authorization: Bearer <browser-control.key>` (SHA-256 digests compared with `timingSafeEqual`), exactly one `Host: 127.0.0.1:<port>`, no `Origin`/CORS, no absolute-form URL, no `Transfer-Encoding`. Credentials are never accepted in URLs. Query strings are allowed only on the routes and keys the controller accepts. Request bodies must be non-empty `application/json` up to 2 MiB; responses are buffered up to 4 MiB and must be JSON with a non-redirect status. Controller 401/403, redirects, non-JSON and oversize responses become `upstream_invalid`. There is no forwarding retry; a transport failure returns once and the next request re-resolves the controller (at most every 3 s).

Allowed (exactly as inspected in `nac/web_browser_control.py`): `GET /v1/health|status|settings|keywords|accounts|accounts/excel-sync`, `PUT /v1/settings|keywords`, `POST /v1/accounts|accounts/import|accounts/validate|accounts/jobs|accounts/excel-sync|start|stop|autocomplete-check`, `PATCH|DELETE /v1/accounts/<id>`, and the slot routes `GET /v1/slot/preflight|status`, `POST /v1/slot/start|activate|heartbeat|stop`. Everything else is `not_found` or `method_not_allowed`.

Forwarded headers are only `Content-Type`, the controller's own bearer and the controller Host. Cookie, `X-Forwarded-*`, `Forwarded` and `CF-*` headers are dropped. Errors are fixed enums: `unauthorized forbidden not_found method_not_allowed bad_request payload_too_large unsupported_media_type busy upstream_unavailable upstream_timeout upstream_invalid internal_error`. Logs hold only timestamp, enum and status, never bodies, headers, URLs or credentials.

## Lifecycle guarantees

- Duplicate start: refused if the lock or status PID is alive, or if port 60921 is held by something else. Stale locks are removed only when the PID is provably dead. No process is ever killed by the start script.
- Stop: writes `stop.flag`; the gateway closes itself, stops only the cloudflared child it spawned, and exits. The Python controller, its jobs and native or other browsers are untouched.
- cloudflared restarts: at most 5 per rolling 10 minutes with exponential backoff, then `gaveUp:true`; the gateway keeps serving loopback.
- If the controller was started by another owner and cannot be confirmed (`EXISTING_BROWSER_CONTROLLER_UNCONFIRMED`), the gateway reports `controlReady:false` and answers `upstream_unavailable`; it does not kill it.

## Tests

```powershell
C:\Users\PHS\tools\nodejs\node.exe --test scripts\pc-control-gateway.test.mjs
```

15 tests against a synthetic fixture backend and fake spawn: loopback bind, bearer, Host, Origin, route and method allowlist, absolute URL, framing and size bounds, header stripping and Host rewrite, no retry, generic errors without leaked secrets, response bounds, cloudflared args and supervisor bounds, lock guards. They do not start the real controller, the tunnel or the full start/stop process flow, and do not read `.local-preview`.
