# Public home-form HTTP protocol

## Evidence boundary

The parent investigation reports these public static sources observed on
2026-11-02. This module adds no network observation or server-acceptance evidence:

- <https://m.naver.com/>: genuine `form[name=search][role=search]`, action
  `https://m.search.naver.com/search.naver`, fields `sm=mtp_hty.top`, `where=m`,
  and `query`. No `tqi` or `oquery` fields. The form script appends the current
  client autocomplete key as `ackey`.
- <https://mm.pstatic.net/js/build/main.c26be2ec.js>: autocomplete endpoint
  `https://mac.search.naver.com/mobile/ac`.
- <https://mm.pstatic.net/js/build/vendors.39137b96.js>: autocomplete defaults
  `q_enc=UTF-8`, `st=1`, `frm=mobile_nv`, `r_format=json`, `r_enc=UTF-8`,
  `r_unicode=0`, `t_koreng=1`, `ans=2`, `run=2`, `rev=4`; request construction
  adds `q`, `con`, and `ackey`. The existing observed recipe corroborates `con=1`.
  The key initializer/reset uses `Math.random().toString(36).substr(2,8)`;
  JSONP uses `_jsonp_` followed by a monotonically increasing local counter.

`home_form_packet_recipe()` builds this reviewed homepage-form protocol directly.
It does not strip fields out of a captured search-results URL. Search templates
bind `query` to `warmup_query` or `keyword`, and `ackey` to the current client key.
AC binds `q` to `prefix`, `ackey` to that key, and `_callback` to the local callback.
All templates carry a public source URL of at most 256 characters. No request
headers are supplied: no forged Referer or user agent. There are no `tqi`,
`oquery`, `acr`, `acq`, `qdt`, or browser-typing/click behavior claims.

## Runtime boundary

`PacketHTTPRuntimeProvider(*, clock=time.monotonic, max_age_s=120.0)` generates
one eight-character lowercase base36 `ackey` using `secrets.choice`. This matches
the reviewed identifier format, not the exact distribution of JavaScript's
floating-point conversion. Independent random draws can theoretically collide.
The key is a client-generated, non-authentication AC session identifier. It is
not a server-issued secret, authorization token, attestation, or behavior proof.
Genuine NID login attestation remains in its existing native implementation,
unchanged by this module.

The first valid call pins the provider to the actual scope object plus its
`binding_id` and `session_epoch`. Another object with identical labels is rejected.
The provider reads only those two scope labels and `active`; it ignores the
response argument, receipts, HTML, URLs, candidates, cookies, and DOM. Inactive
or relabelled scopes, invalid stages, invalid clock readings, clock rollback,
and expiration fail with fixed `FlowError` codes. Weak references avoid retaining
normal job scopes; non-weak-referenceable objects are retained by identity.

Only `warmup`, `autocomplete`, and `main` are supported. Each successful AC call
gets a distinct `_jsonp_N` callback. Warmup and main return only `ackey`. The
positive lifetime is at most 120 seconds from provider construction and is never
extended by a call; the deadline is also carried by `RuntimeInputs` for runner
rechecks. An injected clock must use the same monotonic domain as the runner
when those inputs are actually consumed. Construct a new provider per keyword.
Provider and runtime-input reprs reveal no runtime values. There is no caller API
for supplying opaque captured values. The runner alone owns evidence parsing
and completion receipts, including optional warmup behavior.

## Verification status

Tests in `tests/test_packet_http_protocol.py` are offline unit/synthetic-memory
checks. They do not test live Naver, server acceptance, account authentication,
search ranking, human classification, or actual autocomplete selection. Live
Naver acceptance and end-to-end field validation remain pending.

```powershell
& 'C:\Users\PHS\AppData\Local\Programs\Python\Python312\python.exe' -E -B -m pytest -q -p no:cacheprovider tests/test_packet_http_protocol.py
```
