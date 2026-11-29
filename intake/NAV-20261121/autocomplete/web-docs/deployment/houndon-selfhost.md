# HOUND bounded selfhost web manager

Web process only. Does not connect to PostgreSQL, migrate/seed data, start slot/collection runners, change source settings, or stop existing controller/native/packet services. The parent deployment procedure owns PostgreSQL readiness and confirms the restored production slot-execution AppSetting is OFF.

From the repository root, after that confirmation:

```powershell
node web/scripts/houndon-selfhost.mjs start --release "C:\Users\PHS\workspaces\naver_autocomplete\web\.local-preview\selfhost-migration\polling-release\web" --source-gate-off
node web/scripts/houndon-selfhost.mjs status
node web/scripts/houndon-selfhost.mjs stop
node --test web/scripts/houndon-selfhost.test.mjs
```

`--source-gate-off` is an operator attestation, not a fabricated application switch or a database verification. Start requires an explicit built release, refuses the working `web` source, checks BUILD_ID and the reviewed source/compiled instrumentation opt-in guard, and sets the application's real `NAC_AUTOCOMPLETE_COLLECTOR=0` switch. An unfamiliar hook fails `MIGRATION_SAFE_STARTUP_UNVERIFIED` and requires a startup review before this manager can support it. There is no enable-jobs mode. No collection/search/slot work is initiated by this manager; ordinary authenticated application actions remain available and existing external services are not reconfigured.

The default endpoint is `http://127.0.0.1:31880`; `--port` accepts 1024 through 65535. Next runs as a detached, hidden Node process using the release as cwd and `next start --hostname 127.0.0.1`. An environment allowlist drops inherited NAC_OWNER, worker credentials, remote controller/Cloudflare secrets and NODE_OPTIONS. Next output is discarded to avoid secret-bearing runtime logs. The CLI prints only sanitized JSON result codes.

At each start the manager reads `data/houndon_postgres/private/database.json` dynamically: host `127.0.0.1`, port `55434`, database `houndon`, user `houndon_app`, password. It composes DATABASE_URL only in memory. It uses configured JWT_SECRET, otherwise reuses or exclusively creates `private/web-env.json` with a random persistent JWT_SECRET. New private files use 0600 and Windows user/SYSTEM-only ACLs before writing secret bytes. Keep the existing private directory protected and back up the JWT file privately to preserve sessions. No secrets are included in process arguments, records, or CLI output.

The existing browser controller must already be healthy. The manager authenticates `/v1/health` using the existing `.local-preview/browser-control.key`, then calls the existing `ensureBrowserControl` helper with `webRoot=Root/web` and `dataDir=Root/web/.local-preview`. A deliberately absent Python executable disables the helper's spawn fallback, so a dead/missing/racing controller fails rather than starting/replacing one. No force or controller stop is used.

`private/web-process.json` binds PID, Windows creation time, executable, complete command line, port, canonical release path and BUILD_ID. A private lock serializes start/stop. Port conflicts fail before launch. Readiness requires an owned loopback listener and GET `/login` returning 200, followed by another ownership check; no login submission or DB mutation is performed. Status reads only the process record and Windows process/listener metadata, never starts anything and never reads private credentials. A dead recorded PID is stale; a reused PID fails closed. Stop checks ownership again inside its Windows termination invocation and terminates only that exact web PID, never a process tree, port owner, PostgreSQL or controller. Ownership uncertainty leaves the process untouched for manual investigation.

Tests inject the filesystem, process inspection/termination, launch, controller and HTTP readiness adapters. They run fully offline with fake credentials, no real controller helper calls and no service or database access. This is implementation/unit-test evidence, not a live deployment or database validation.

## Independent web Cloudflare tunnel

```powershell
node web/scripts/houndon-web-tunnel.mjs start
node web/scripts/houndon-web-tunnel.mjs status
node web/scripts/houndon-web-tunnel.mjs stop
node --test web/scripts/houndon-web-tunnel.test.mjs
```

This separate manager uses only the existing verified `.local-preview/pc-control/bin/cloudflared.exe` binary, never the existing PC-control tunnel process or its tokens/config. Parent provisioning owns the `hound-web` tunnel configuration/origin routing and securely supplies `data/houndon_postgres/private/web-tunnel-token`. Runtime validation decodes the token only in memory and checks its account/tunnel identity; token values never enter argv, records, logs or inherited environment. The verified local CLI grouping is `tunnel --no-autoupdate --metrics 127.0.0.1:31881 run --token-file <private-path>`. No install, update, service registration, rotation or other process control occurs.

A detached hidden child, private `web-tunnel-process.json` and lock are independent of the web process and PC-control state. Status reads only its record and owned process metadata; it requests loopback `/ready` only after exact PID/creation-time/executable/full-command identity and metrics-listener ownership match, then rechecks ownership before reporting readiness. Readiness means cloudflared's connector readiness, not public DNS/origin/application validation. Start refuses a busy metrics port and stop terminates only its reverified recorded tunnel PID. Unit tests use entirely injected offline adapters; the parent handles actual launch and public validation.

## Bounded existing-cluster supervisor

Parent-owned Windows Task action: Node executable with arguments `web/scripts/houndon-selfhost-supervisor.mjs once` (set working directory to the repository root), for example at logon and repeated every five minutes with no parallel task instances. Alternatively `loop` runs serially with a 60-second delay after each completed pass. This code never registers a task or service.

```powershell
node web/scripts/houndon-selfhost-supervisor.mjs once
node web/scripts/houndon-selfhost-supervisor.mjs loop
node --test web/scripts/houndon-selfhost-supervisor.test.mjs
```

The supervisor supports only the existing `runtime17/pgsql/bin` + `cluster17`, loopback PostgreSQL 55434 and permanent release `data/houndon_postgres/releases/eb67eb0/web` with reviewed BUILD_ID. It validates private configuration, canonical binary/data paths, PG_VERSION, loopback config, immutable release identity and the regular-file `restore-verified-safe.json` receipt. The receipt's slot gate OFF is historical restore evidence only, not a claim about today's target gate; the supervisor never reads or changes current database settings, which a future user may explicitly enable.

`pg_ctl status` alone is not trusted: the owned PID file must match CIM PID, creation time, executable, exact `-D` data command and loopback listener. Only absent PID file + status code 3 permits `pg_ctl -w -t 45 -D <existing cluster17> -l <private/postgres17.log> start`. Stale/foreign PID files are untouched and blocked. No initialization, migration, restore, role creation, SQL, cluster file editing, forced cleanup or PostgreSQL stop occurs; starting PostgreSQL naturally performs its own normal runtime disk writes.

Web/tunnel are started only for `not-recorded` or `stopped` states through their existing bounded managers. Existing unhealthy or identity-mismatched processes are reported, never killed/replaced. Existing controller readiness remains required, and no Python/GUI/native/slot/collection worker is launched. Private sanitized `web-supervisor.jsonl` rotates at approximately 1MB with one previous file; no credentials, environment, commands or raw errors are logged. `once` exits 0 only when all components are ready, otherwise 1, including controller-wait. The tests are injected and fully offline; parent owns actual launch and scheduled-task registration.

## 본 PC 운영 기록 (2026-11-06 KST)

- 공개 주소: `https://houndon.kr`, 웹 origin `127.0.0.1:31880`, DB `127.0.0.1:55434` (PostgreSQL 17.11). PostgreSQL은 외부에 노출하지 않는다.
- 영구 릴리스: `data/houndon_postgres/releases/eb67eb0/web`, BUILD_ID `CDHJXKEbzRFUltuVVcC0u`. 검증된 코드 기반은 `eb67eb0f6fabcc03b89a3eb8b366e96054dcc59a`. node_modules는 기존 `web/node_modules` junction이므로 운영 중 의존성 변경은 별도 검증 후 수행한다.
- Windows 작업: `HOUND Selfhost Web (houndon.kr)`. 현재 사용자 Windows 로그인 20초 후, 5분 간격, 중복 실행 금지, 일반 사용자 권한. GUI 창 없이 headless HTTP 제어기와 기존 PG/웹/전용 터널만 시작한다. 검색·로그인 검증·수집·슬롯 실행을 시작하는 기능은 없다.
- 재등록: `web/scripts/register-houndon-selfhost.ps1 -Start`. 상태만 확인: 같은 파일에 `-VerifyOnly`. 경로가 바뀌면 재등록해야 한다. 다른 사용자의 같은 이름 작업은 덮어쓰지 않는다.
- 실제 작업 스케줄러가 웹 PID 50372를 대신해 13052를 새로 시작했고, 작업 결과 0 및 외부 `/login` 200을 확인했다. 실제 Windows 재부팅은 수행하지 않았다.
- 최신 원본 16개 테이블 76행을 원본과 전 필드 대조했다. 회원 3명, 정상 캠페인 9건 + 삭제 이력 2건, sequence 3개와 컬럼 스키마를 보존했다. 11월 3일 과거 백업은 복원에 사용하지 않았다.
- 공개·loopback에서 관리자 읽기 API 6종이 모두 200이었다. 계정 334개, 실행 중 작업 없음, 외부 소유자 없음, 실제 DB의 슬롯 실행 게이트 OFF를 확인했다. 관리자 읽기 검사는 메모리 내 5분짜리 운영자 서명 세션으로 수행했으며 실제 비밀번호 로그인 성공을 뜻하지 않는다. 기존 비밀번호 해시는 그대로이며 사용자의 재로그인 확인은 별도다.
- 기존 Vercel 운영 프로젝트는 중지 상태, Prisma 원본 데이터와 요금제는 유지한다. 유료 플랜/결제 변경 없음. Prisma가 공식 제공한 24시간 데이터 반출 복구를 사용했다. 본체 콘솔의 작업공간 한도는 200,000회, 당시 사용량 209,775회로 표시됐으며 Vercel 상품 화면의 100,000회 표시와 구분한다.
- 비공개 원본 덤프/연결값: `web/.local-preview/selfhost-migration/private/`. 현재 운영 설정/토큰: `data/houndon_postgres/private/`. 모두 Git 제외이며 비밀값을 콘솔·채팅·Git에 출력하지 않는다.
- 최초 원본/복원 증명과 HTTP 읽기 증명은 `web/.local-preview/selfhost-migration/*-safe.json`, `read-api-verification-safe.json`에 있다. 이후 정상 heartbeat 등으로 생기는 운영 변경을 과거 스냅샷과 혼동하지 않는다.
- 원래 DNS는 `dns-before-safe.json`에 보존했다. 새 DB에서 변경이 생긴 뒤 DNS만 옛 Vercel로 되돌리면 데이터가 분기되므로, 되돌릴 때도 쓰기 중단/최신 데이터 동기화가 먼저다.
- 다른 PC에 이 폴더/터널 토큰을 복사해 동시에 켜지 않는다. 동일 터널의 복수 replica가 서로 다른 로컬 DB로 연결되면 데이터가 분기된다. PC 이전은 별도 단일 활성 서버 이전 절차가 필요하다.
