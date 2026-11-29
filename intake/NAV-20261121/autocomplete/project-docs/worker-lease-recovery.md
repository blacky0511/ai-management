# Worker lease conflict handling and crash recovery

## Root cause

An interrupted controller can leave an account/worker/proxy-port lease in HOLD. HOLD is an intentional fence when browser closure is unproven, not proof that a new account failed. Previously maintenance tried each account against the same occupied slot, producing `attempted=0, deferred=100`. Login search could similarly misclassify an unavailable slot as an authentication gate.

## New behavior

- Before consuming a maintenance queue or starting a managed search batch, inspect worker-ID **or** proxy-port conflicts.
- Stop once with `worker_slot_busy` and safe public slot metadata if conflicts remain. An untouched maintenance queue is reported as `not_started`, not hundreds of account deferrals/failures. Recheck after a claim race too.
- Account GUI displays `검증 시작 안 함 · 워커/포트 점유 중 · 미시작 N개` with ports. A conflict after some attempts is labelled an interrupted run instead of claiming nothing started.
- Search GUI displays a worker conflict instead of an account-authentication requirement.
- A normal main-GUI close requests stop once and waits for the owned search job and maintenance/import cleanup before destroying Tk. It does not forcibly kill browser profiles.

## Owner metadata and bounded recovery

New claims record the owning process PID and its Windows creation timestamp. The additive migration leaves old leases owner-NULL. PID reuse is checked by creation identity, not just whether a PID currently exists.

`AccountStore.worker_slot_conflicts(slots)` is read-only and exposes no credentials, cookies, token hashes, exit IPs or profile fingerprints. It does not promote leases to HOLD or otherwise alter account state.

`reconcile_stale_worker_slots(store, backend, slots)` can recover a conflict only when:

1. The lease is expired and the recorded original process is positively gone (or its PID has demonstrably been reused).
2. For bound profiles the immutable fingerprint matches the stored binding and repeated authoritative native queries show the profile is not running.
3. A fresh one-use receipt authorizes deletion under a transaction that compares the entire lease/binding/owner snapshot.

A truly unbound lease may be recovered after positive dead-owner verification only when both original SQL binding columns are NULL. Unknown process state, missing owner metadata, a live owner, profile mismatch, running profile, or unavailable native API keeps the fence. Expiry alone is never sufficient. Recovery does not start/stop a browser, promote an account, restore cookies or retry authentication.

Native recovery uses a separate `autostart=False` client. Connection failure in that client cannot launch/restart the application.

## Legacy 182/183 isolation on this PC

The old two HOLD records lack historical owner evidence and were **not deleted** or assigned guessed owner PIDs. The operator approved isolating them by saving:

- Search IDs `search-1`, `search-2`, `search-3`, preserving search ports `4002`, `4003`, `4004`.
- Maintenance IDs `verify-1`, `verify-2`, using available non-overlapping ports `4017`, `4018`.

The account DB was backed up through SQLite backup before migration/settings changes; the previous search settings were copied separately. All 231 account rows were preserved, old HOLD records were retained, and new slot conflict checks returned zero. No account verification or traffic was automatically started by the repair.

Existing processes do not hot-load the code. Close/reopen the GUI before starting new work so new claims include owner metadata and new conflict handling. The old `worker-1/2` and `4019/4020` reservations remain quarantined until a separately evidenced recovery is possible. They must not be quietly reselected.

## Verification

Synthetic tests cover additive migration, exact snapshot/CAS and single-use receipts, dead/live/unknown/reused PID states, fingerprint/running-state refusal, unbound recovery, preflight collisions, post-preflight races, zero attempts without queue draining, safe UI field sanitization, and normal root-close waiting. Real stored credentials and live browser sessions are not used in tests.
