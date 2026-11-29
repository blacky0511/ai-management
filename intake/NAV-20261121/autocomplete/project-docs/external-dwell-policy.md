# External destination dwell policy

## Scope

Search-result destinations outside `naver.com` and its subdomains use a short read policy. Naver search, Blog, Cafe and Place retain their existing reading delays. Classification uses the actual destination hostname after navigation, not a substring in the link. Short links such as `naver.me` only count as Naver after resolving to a Naver destination.

- One external visit samples a uniform post-load dwell target between **5 and 15 seconds**.
- One short scroll (220–480px), with pre/post-scroll waits sharing a single monotonic deadline.
- External pages do not follow internal links, even when the session plan has a larger internal depth or minimum dwell.
- Navigation/load and blocking input latency are not a strict wall-clock cap. Load waiting has a separate 8-second timeout. Reported dwell records actual elapsed post-load reading time separately from the sampled target.
- Normal target/competitor paths handle both same-tab navigation and result popups. Only the newly opened result tab is closed on return.
- Existing browser/login/profile/proxy settings, search quota and autocomplete decisions are unchanged.

## Random ranges

The old generic reading helper samples 3–42 seconds and callers multiply it, add per-screen pauses and sometimes additional page reads. It is not a 42-second total visit cap. Those Naver-side ranges are intentionally preserved. External reads now use a single 5–15 second target rather than accumulating those delays.

## Verification

`tests/test_external_dwell.py` uses synthetic pages, a virtual clock and mocked scroll calls. It covers host boundaries, 30 random seeds, shared deadlines, load separation, cancellation, preserved Naver reading, same-tab/popup handling and external target/competitor internal-navigation suppression. No real account, browser, network or live traffic is used by these tests.

Full regression after this change: **2,952 passed**. Running processes do not hot-reload this policy; restart the GUI after its current task finishes.
