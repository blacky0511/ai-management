# Once-daily autocomplete collection

## Website

Open **관리 > 자동완성 수집 설정** (`/manage/autocomplete-collection`). Set the desired `HH:mm`, enable collection and explicitly save. There is no default collection hour. The timezone is fixed to **Asia/Seoul** and a Seoul calendar day can have only one collection run.

The source is the anonymous mobile autocomplete JSON endpoint, not the browser control service. No browser, account login, account verification, worker port, keyword target quota or main-search execution is used. Existing GUI activity does not block this collector.

## Scope and results

- At round start, capture all nondeleted `AUTOCOMPLETE_SLOT` campaigns, including scheduled and ended records.
- A missing search keyword is recorded as missing input, with no HTTP request or invented prefix.
- Keep the registered search keyword unchanged. Build an original query (NFKC, collapsed whitespace) and a compact query (all whitespace removed). If identical, send only once. Do not invent word boundaries for keywords that already have no spaces. Deduplicate actual queries across every campaign and variant.
- Each query has its own candidate list and evidence. A confirmed target in either query establishes O. Display the lowest numeric rank among confirmed positives, breaking ties in favor of the original query, and retain its actual query in evidence. X requires every expected query to succeed with no matching target. One failed/unknown query plus no positive remains unknown. Empty valid lists can establish absence; HTTP, schema and transport failures never become X.
- Additional nonempty response groups are not silently merged into a claimed rank. They remain unsupported/unknown until their meaning is verified.
- Source is `naver_http_mobile` internally. The slot cell displays O/X only, without a transport/source badge. Query-specific ranks and unknowns remain available in its tooltip. Browser DOM history is not reclassified as a dual-query HTTP collection. These ranks are not Naver integrated-search website/SERP rankings.
- Campaign snapshots use compare-and-swap. Keyword edits or deletion during a round prevent an old result from overwriting new data.
- Collection history records received observations separately from application to the current campaign. Stale history can contain a found/not-found result while the current row is not changed.

## Scheduling and recovery

A persistent Next Node server uses `src/instrumentation.ts` and `NAC_AUTOCOMPLETE_COLLECTOR=1` to start a global, nonoverlapping driver. It checks for due work every 15 seconds even when the website is closed. The database local-day uniqueness and run ownership protect against duplicate workers/restarts.

Initial enable or a time change schedules a future occurrence. If a run already exists today, another time does not create a second pass. Restart can catch up today's overdue round, without replaying historical days. Disabling collection affects future reservations; an already captured round can finish.

Query intent is committed as `SENDING` before the HTTP request. A stale in-flight query becomes terminal `UNKNOWN` instead of being sent again. Only unsent planned queries can resume after an expired owner lease. Ambiguous network/response failures are unknown, not measured absence. Requests are paced, and an HTTP 429 stops further sends in that round. Remaining unsent items are unknown without an invented observation timestamp and do not overwrite an earlier campaign observation.

## Per-row manual collection

The slot table's administrator-only **수동 수집** button checks only that campaign's original/compact query plan, without opening a browser or using accounts/workers. It replaces the redundant per-row link to global schedule settings. Ordinary accounts have no action column; the server also checks the current administrator role and same-origin POST.

Manual collection is separate from the scheduled Seoul-day round: each intentional fresh click can collect again on the same day, even when automatic collection is disabled. It does not change the configured hour/revision/next reservation or create target-search hits. A manual run uses `triggerKind=MANUAL` with a null `localDate`; scheduled runs keep their original non-null unique Seoul date. The scheduler overview shows scheduled history only.

POST `/api/autocomplete-collection/manual` accepts only `{campaignId,requestId}`. The UUID binds an idempotent operation and requester; the server captures the campaign revision, queries and target. A duplicate in-flight click reuses the active operation, including a durable request alias. Accepted 202 is not a measured result. The persistent worker is immediately woken, and the UI polls GET by run ID every two seconds. A lost POST response is recovered by read-only request-ID lookup, never automatic POST retransmission. After 120 seconds the client reports pending/unknown, not success or cancellation; it does not cancel the durable server job.

Only `COMPLETED/OBSERVED` with a real applied observation refreshes the row as a successful measurement. Stale revisions and failed/unknown responses cannot become a fake X. Existing query ownership, SENDING ambiguity handling, lease fencing, pacing and 429 stopping also apply to manual runs. The API never returns lease credentials or raw response candidates.

## Explicit same-day spacing expansion

The administrator's `띄어쓰기 비교 반영` action posts an empty object to `/api/autocomplete-collection/variants`. This queues previously unqueried compact forms for a compatible completed round today. It never accepts client-supplied queries, candidates, ranks or timestamps, creates no second daily round, and does not resend the original queries. Acceptance (202) is not completion. The ordinary persistent driver claims the queued work; `expandedAt` records the extension. A second expansion is rejected without a resend. Edited/deleted or no-longer-bound campaign snapshots are not carried forward using stale receipts. Original query history and the initial snapshot revision are preserved, and any new projection uses a separately captured CAS revision. Regular collection time remains unchanged.

## Local server lifecycle

Start the persistent local preview in the background:

```powershell
Set-Location C:\Users\PHS\workspaces\naver_autocomplete\web
node scripts/start-local-preview.mjs
```

Stop it with `node scripts/stop-local-preview.mjs`. The browser tab can close, but the server/computer must remain running. This launcher does not install an OS startup task or deploy Vercel. A serverless deployment needs its own persistent/cron execution mechanism; merely saving a schedule does not keep a sleeping deployment alive.

## Verification

Unit and production-HTTP integration tests use disposable databases and fake Naver responses. They are not live collection results for registered customer keywords. A previously received anonymous Naver JSON sample is used separately for parser compatibility. Real settings stay disabled with no chosen hour until the user configures them.
