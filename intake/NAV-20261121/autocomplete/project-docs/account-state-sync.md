# Confirmed recovery state and account-result synchronization

## Confirmed recovery is not a requested recovery

The existing browser-backed official recovery flow is unchanged. This change does not add a recovery daemon, unattended queue creation, challenge handling, fresh password-reset attempts, or a browser-free recovery transport. Selecting, filtering or reading accounts never starts an account operation.

The completed candidate-confirmation transaction previously promoted the password and recovery journal without recording the successful authentication history. The caller subsequently updated health/auth flags, leaving an older `protected` outcome and timestamp behind. Diagnostics could therefore report a state conflict after a confirmed recovery.

On the first accepted, owned candidate-confirmation transition, `RecoveryJournal.confirm()` now commits these together:

- confirmed password promotion and pending candidate removal;
- journal success and its proof digest;
- `health_status=normal`, `auth_status=valid`, `recovery_status=succeeded`;
- last authentication outcome `normal`, its actual confirmation timestamp, and fixed reason `recovery_fresh_login_confirmed`;
- the existing password-mirror outbox and authentication-history event.

The first authentication outcome is retained. The existing exact operation/candidate/principal/fresh-login proof checks remain unchanged. Replaying an already-succeeded receipt does not advance timestamps, clear a newer restriction or rewrite history. Any transaction failure rolls back the state, history, password and journal changes together.

This transaction does not clear requested work, change email verification, release leases or assert that the original browser context is authenticated. Those existing caller-owned completion checks remain separate. A confirmed password alone is not readiness. Uncertain work and pending candidates are not migrated, retried or retrospectively marked successful.

## Web

The account list is re-read after status observations, including per-account progress and terminal reports. Active maintenance uses a shorter status interval; inactive/hidden views stop polling. Account responses are latest-request scoped so an old filter or slow response cannot replace a newer page. Only successful reads mark displayed account data fresh. A failed refresh leaves an explicit stale-data message and can retry the GET on a later observation.

The maintenance panel distinguishes request acceptance, running work, terminal counts, an absent summary and a disconnected controller. It does not infer account recovery from an HTTP success or an accepted request. The validation toolbar explains that the existing selected-account validation can include eligible protection recovery and a password change.

## Desktop

Per-account terminal progress can refresh the table before the entire maintenance batch ends. Refreshes are coalesced within a Tk polling cycle. Visible selection is restored by account identity, not row position; automatic refresh does not overwrite an in-progress editor. Listing failures remain visible rather than being replaced by a success summary.

## Verification

Tests use synthetic accounts, temporary test databases, fake Tk controls and simulated browser responses. No production authentication, mailbox request, password reset, candidate confirmation, lease cleanup or search is part of regression validation. Production deployment checks are read-only except replacing the application release and restarting an idle controller. Operating account and slot-table contents must remain identical across deployment.
