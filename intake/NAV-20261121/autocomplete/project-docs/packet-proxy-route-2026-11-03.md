# Packet HTTP proxy route follow-up (2026-11-03)

## Observed failures, separated by layer
1. curl_cffi 0.17 request preparation rejected a Python list supplied to `CONNECT_TO` (`void *` initializer TypeError). An offline perform fence confirmed that request execution was never reached. The client now owns native curl_slist pointers through confirmed native close; it does not remove destination controls.
2. After that fix, the configured saved SOCKS5h route returned Curl proxy error 97 before a credential POST. A protocol-only diagnostic on the same unoccupied saved worker found SOCKS5/no-auth negotiation, IPv4 CONNECT reply 2 (denied), original official hostname reply 0 (accepted), and literal-IP-as-domain reply 2. This diagnostic sent no HTTP, TLS, account, or search payload.
3. This is a protocol/routing conflict: numeric CONNECT_TO pinning overrides the hostname route expected by the existing SOCKS5h configuration. It is not evidence of a TLS fingerprint difference or a bad account/password.

## Current route contract
- All production targets still pass the existing HTTPS/path/purpose authority checks and local DNS checks. Private, mixed-private, reserved, and multicast answers remain rejected.
- Direct, HTTP-proxy, SOCKS5 local-DNS, and arbitrary approved content routes retain numeric destination pinning.
- Only configured SOCKS5h, a fixed official Naver service authority, AND an already validated service route may clear CONNECT_TO and use the original hostname. SDK authorities cannot be reclassified as arbitrary content.
- Host, SNI, TLS certificate verification, request ownership, response endpoint checks, and budgets are not disabled. No proxy ACL/configuration or existing resource lease was changed.
- This explicitly trusts the configured proxy's resolver for those fixed service names. It does NOT prove that the proxy's actual resolved destination equals the locally observed public address or enforce public-only actual proxy-side IPs. Hostname-authenticated HTTPS is not destination-IP pinning.
- Tagged runtime cookie/validation namespaces now include `http_destination_policy=official_socks5h_hostname_v1`. This separates persisted records from the old route policy; it is not blanket revocation of already-live proofs.

## Verification boundary
- Focused route/transport/integration regression: 99 passed, 4 subtests passed, 1 expected warning.
- Actual anonymous login-document GET through the same saved SOCKS5h worker succeeded with HTTP200 and an owned response. No account or credential submission was used for that probe.
- Local SOCKS fixture captures the native domain address type, without forwarding onward or starting TLS. Additional cases cover mixed/private DNS, proxy schemes, service/content transitions and IPv6 numeric formatting.
- Earlier direct anonymous production-Python NCPT acquisition returned token HTTP200, logger HTTP200, and an independently checked HMAC. That is distinct from proxy-account login/search and is not proof that account authentication succeeded.

No passwords, proxy credentials, cookie/token/ciphertext values, account names, keyword text, or real address values are included here.
