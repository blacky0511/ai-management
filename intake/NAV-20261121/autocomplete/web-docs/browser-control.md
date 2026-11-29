# Local browser control

## Current entry points

- Slots: `http://127.0.0.1:60719/reward1`
- Administrator browser control: `http://127.0.0.1:60719/manage/browser-control`
- Source: `web/src/lib/browser-control.ts` and `naver_autocomplete/nac/web_browser_control*.py`.

`node scripts/local-preview.mjs` reuses the persistent local web database and starts or reuses the authenticated loopback browser-control service. The service reads the existing NAC data under `naver_autocomplete/data`, including the account store, keyword definitions, desktop options and search worker settings. It is independent of the web process so restarting the web does not kill owned browser work. Its bearer stays in server-only environment/private local files, never in browser JavaScript or a URL.

## Daily autocomplete collection

Visibility/rank collection now uses **관리 > 자동완성 수집 설정** (`/manage/autocomplete-collection`) once per configured Seoul day, through anonymous mobile HTTP. It does not use this PC browser controller, account login or GUI ownership. See `daily-autocomplete-collection.md`. The collector changes observation fields/history only, never main-search hit counts or SlotExecution state.

## Operator workflow

1. Open **관리 > 브라우저 실행 관리**. Merely opening it reads data and never verifies accounts, starts searches, changes targets or saves options.
2. Read accounts, saved worker IDs/ports and existing keyword definitions. Statuses are the last stored observations, not a new login check.
3. Stop/close the independent PC GUI before moving execution to the web. Unknown or existing independent owners fence web Start/maintenance/probes; the bridge never kills those processes.
4. Edit/save only the settings you intend to change. Account passwords and IMAP passwords are write-only. Explicit selected-account verification is separate from main searches.
5. In **키워드**, optionally load web slots into the draft. Existing definitions are retained. An unknown daily target stays blank and must be entered explicitly. Slot quantity is not a hit count and is never multiplied into targets.
6. Use **저장값으로 시작** for saved GUI definitions, or **현재 편집값으로 예약·시작** for the edited definitions. Both UI routes use continuous daily scheduling. They force browser execution and browser login; packet, hybrid and native HTTP login inputs are rejected. Acceptance is not search success.
7. Stop requests carry the last observed operation ID. A stale operation cannot stop its replacement.

Importing definitions is not the same as claiming a `SlotExecution` queue job. This PC control screen directly operates the existing headless `JobManager`. The separate `slot-runner.mjs` claim/report SDK is not a campaign-to-PC execution adapter. Do not describe direct PC control or a saved setting as an automatic queue claim or an authenticated target-search receipt. Existing business slots retain their own queue/report lifecycle.

## Keyword and measurement semantics

- `searchKeyword`: warm-up/search prefix.
- Existing `keyword`: full work target, never overwritten by migration.
- Old rows with no search keyword remain unchanged and show missing input; they are not claimable until edited. Web Start also rejects every enabled keyword definition without an explicit warm-up/search keyword; it never silently derives a prefix.
- XLSX exact columns: `검색 키워드 / 전체 키워드 / 슬롯 / 기간 / 시작일 / 마감일`.
- No observation is `미확인`, not X. Slot edits clear older observations. The column is named `검색 순위`, meaning the target's 1-based position in the autocomplete list, not a SERP/site rank. The current probe rejects empty/blank lists because the shared DOM reader cannot distinguish zero results from a read error; it also verifies that the observed input still matches the requested search keyword.
- The legacy one-shot browser check endpoint remains administrator-only for compatibility, but its browser-launching action is no longer in the slot table. The table now has an administrator-only per-row **수동 수집** action for anonymous autocomplete queries. Global daily settings remain in the management navigation. All observation paths bind to the campaign revision; clients cannot supply their own rank, found flag or candidate list.
- Probe context is a fresh owned mobile, non-login, direct-egress profile, not an account's personalized result. Personalization can differ. Cleanup confirms owned profile stop and deletion; uncertainty fences further activity.
- Structured logs contain fixed events, owned operation IDs and allowlisted integer counters. Raw runtime log text, credentials and exception payloads are not exported.

## Verification boundaries

Unit/HTTP fixtures use disposable databases and fake runtimes. They are not live login, candidate ranking, target-search or quota-credit validation. Real store connectivity can be checked with GET only. Back up the stopped local database before applying additive migrations, and compare original-row fingerprints afterward. Do not deploy Vercel or modify the original reward project as part of local preview updates.
