# Stored account diagnostics and management toolbar

## Meaning

`nac.account_diagnostics.classify_account()` is a pure projection of stored public metadata. It does not log in, recover an account, mutate its state, refresh timestamps or start search. Categories are mutually exclusive; their global counts sum to all stored accounts. The original health/auth/email/recovery values remain available and unchanged.

An allowlisted authentication outcome needs a finite, positive `auth_checked_at` to support outcome-based classification. `updated_at` is never substituted. A prior positive outcome with a contradictory current authentication state is a record conflict, not current success. Missing fields are not equivalent to explicitly null history. An uncertain account without history is not an initial, eligible account.

CAPTCHA, UI recognition mismatch, principal mismatch, rejected authentication and unavailable verification are separate diagnostic categories. Stored email failure does not establish a specific mail-delivery cause. Historical original pages were not retained for every operation, so this projection cannot independently prove their detailed contents or current account status. A run-global failure is not attributed to each account.

## Web API

`GET /v1/accounts` accepts an optional `diagnosis` category code. It is ANDed with existing axes and ID search before pagination. `diagnostics` contains `protocol: 1`, global `counts`, `definitions`, and the existing strict readiness count. Each item includes a `diagnostic` with fixed descriptions and sanitized `evidence`. The proxy forwards this filter. The legacy health-axis alias `needs_review -> uncertain` remains for compatibility; the diagnostic detail shows raw states separately.

Incomplete or unrecognized diagnostic reports are shown as unavailable rather than fabricated zero counts. Diagnostic readiness and authentication history remain separate from live validation and search completion.

## Web and desktop controls

Account addition, Excel import, initial-unverified selection and selected-account validation are at the top. Forms and advanced jobs remain explicit. Page navigation, CRUD, managed Excel mirroring, input-only passwords, controller locks and the selected-account request boundary are preserved. No render, filter, selection or page-loading effect sends a mutation request.

The initial-unverified action requires all four history fields to exist and be null, initial `health_status=pending`, and `auth_status=pending/unknown`. It scans all pages independently of the displayed filter. The desktop retains its older broad non-ready selection as a separately labeled action; it does not imply that all selected rows satisfy validation admission.

## Verification boundaries

Regression tests use synthetic metadata and fake stores/Tk widgets. Live verification of this UI is read-only: GET metadata, filter, pagination, expand details and select/deselect. These tests are not new account authentication or recovery, and do not alter historical classifications, leases, recovery journals or held search records.

## Cause versus pending action

A pending verify/recovery request or credential-confirmation flag is a secondary annotation. It must not hide an already-recorded CAPTCHA, restriction, principal mismatch or other authentication cause. Diagnostics rules version 2 makes this distinction; primary category counts remain exclusive.
