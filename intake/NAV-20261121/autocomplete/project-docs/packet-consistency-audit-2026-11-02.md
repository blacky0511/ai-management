# 패킷 전 구간 정합성 재검사

검사일: 2026-11-02, Asia/Seoul

## 후속 수정과 현재 상태 (2026-11-02)

아래 최초 감사는 수정 전 관측을 보존한 것이다. 이후 수정 결과는 다음과 같으며, 전체 브라우저 동등성·실계정 종단 PASS로 확대하지 않는다.

- **활성 공개 프로필 v2:** SM-A256N / Android 16.0.0 / Chrome 155.0.8059.85. 헤더와 실제 공식 SDK에서 얻은 UA·전체 버전·브랜드 순서·OS 버전이 일치한다. 축약 UA의 Chrome/155.0.0.0은 Chrome의 정상 UA reduction이며 full-version CH/NCPT는 155.0.8059.85다. 전송 구현은 여전히 curl_cffi 0.17.0/native chrome152로 별도 표기한다.
- **실제 모바일 web-persona 측정:** 검증된 hambrowser Android 카탈로그 설정으로 새 Chrome155를 실행했다. Windows host 위의 Android web-persona이며 물리 Android 기기 측정이 아니다. 빈 id/pw, 실제 SDK 1.11.6-wasm, 수집 본문 독립 복호화와 서명 검증을 통과했다. 최종 측정에서 SDK GET 차단 0건, 관측 SDK 리소스 8개 HTTP200, 전체 익명 GET 26건, 실제 자격 증명/서버 토큰 POST 0건이다. 토큰 POST는 로컬에서 503을 응답한 것까지 확인했으며 서버 수락 성공으로 취급하지 않는다.
- **모바일 NCPT 자산:** 실제 font ax 12개와 coupled device baseline을 그대로 보존한다. desktop의 ax=49 고정값을 넣거나 보간하지 않는다. 일회성 인스턴스/서명/입력/시간/페이지 telemetry를 정화하고 asset hash·프로필 fingerprint·측정 manifest를 결속했다. captured/target 전체 버전도 모두 155.0.8059.85다.
- **SDK 런타임 근거:** 현재 소유 NID HTML의 실제 loader URL/sitekey/응답 소유권과 pinned main SDK 실제 byte hash를 검증한다. loader body에는 응답마다 변하는 문자열이 있으므로 캡처 SHA를 안정적 허용목록으로 사용하지 않는다. loader는 owned_current_bootstrap, main SDK는 엄격한 byte-hash 모드다. SDK main byte hash 및 측정/모델 불일치는 중단한다. fresh loader의 실제 전체 84,367 bytes에서 검토된 249-byte ETK fallback 리터럴 하나만 제외한 나머지 전체 코드 projection도 엄격히 검증한다. 이 값은 메모리 stub/callback fallback으로만 흐르고 SDK URL/script/eval로 흐르지 않음을 정적 검토했다. 위치·길이·선언 수·참조 수·형식이 다르거나 다른 코드/SDK 경로가 바뀌면 거부한다. 캡처한 ETK 값은 자산이나 runtime token으로 재사용하지 않는다. 실제 SDK를 캐시 재생하고 로컬 합성 HTTP200을 준 oracle에서는 wasm.f 진입·서명 검증은 확인했지만 정상 서버 tokenId 형식이 수락됐는지 확정하지 못했다. callback이 기존 HMAC과 다르다는 사실만으로 정상 계약 불일치라고 단정하지 않는다. 이후 사용자 승인으로 실제 익명 NCPT 토큰 POST를 딱 1회 실행했다. HTTP200/응답 tokenId 존재, 공식 SDK callback 44자가 기존 HMAC(server.tokenId, 실제 fp.a)과 정확히 일치했으며 fallback 경로가 아님을 확인했다. 따라서 현재 빈 입력 1개 실제 응답의 변환은 empirical PASS다. production HMAC 변경은 필요하지 않았고 암호 코드는 그대로 유지했다.
- **추가 실제 모바일 커널 재측정:** 앞선 H2 수신 비교는 CDP 모바일 UA/CH를 적용한 참조 context였다. 이후 실제 Android fp-config 커널을 별도로 측정하니 공개 값·H2 147/256·SETTINGS·pseudo 순서는 같지만 Accept-Language 위치와 TLS extension 4832(server-padding) 1개 누락이 남았다. 따라서 이 단계의 전체 일치 판정을 철회했다. 이후 실제 모바일 기준 정책 v2로 헤더 순서를 수정한 재측정에서 공개 값·HPACK 순서·H2 147/256 일치를 확인했다. TLS 4832는 설치된 CurlOpt/CFFI/실제 libcurl DLL에 setter/export가 없고 로컬 native 소스·컴파일러도 없어 [blocked: native_server_padding_unsupported]로 남긴다. 앞선 HPACK 공개 값·목록·순서 일치는 해당 이전 참조 context 범위에만 해당한다. Accept/Priority/zstd와 역할별 base/document hints를 정리했다. 실제 native 세션을 감싼 감사 adapter가 curl_options 적용에서 제외되던 측정 경로도 수정한 후 다시 수신 관측했다. 물리 모바일·운영 회선 전체 TLS 동등성을 뜻하지 않는다.
- **쿠키/인증:** host-only·도메인/속성 왕복, nonempty legacy state 재사용 거부, 인증 proof의 수동 jar generation 무효화, 정상 종료 직전 최신 jar 저장을 보완했다. cookie/validation namespace는 모바일 측정 manifest identity까지 포함한다. 실제 서버의 같은 계정·같은 회선 대조는 하지 않았다.
- **흐름/타이밍:** 실제 소유 로그인 GET 시작 시각을 NCPT에 전달한다. redirect와 CAPTCHA 이미지 URL은 현재 소유 응답에 결속된 일회성 승인 후 요청한다. CAPTCHA UI source, 이메일 상태/checkpoint, reset form/method/body operation 계약을 보완했다. 입력 정책이나 이벤트 모델은 실제 키보드·IME·DOM 이벤트라고 표현하지 않는다.
- **배포/기존 실행:** 활성 JSON과 검증된 모바일 bundle은 새 실행부터 적용된다. 수정 전 공개 JSON을 별도 보존했다. 기존 GUI PID6136/45592/48116/53796은 확인 시 모두 Responding=True였으며, 종료·재시작하거나 실계정 검증을 실행하지 않았다.

현재 근거:

- `data/packet_http/audits/2026-11-02_full-consistency/packet_h2_actual_mobile_verified.json`
- `data/packet_http/audits/2026-11-02_full-consistency/mobile_persona_wire_before_fix.json`
- `data/packet_http/audits/2026-11-02_full-consistency/packet_h2_options_verified.json`
- `data/packet_http/audits/2026-11-02_full-consistency/mobile_profile_measurement_verified.json`
- `data/packet_http/ncpt_templates/profiles/21fbb3aa89af5578580e01f441b9629aaea1cb71060b851ee4ff635d819d90f3/MEASUREMENT_MANIFEST.json`

최종 전체 회귀: **6,641 passed, 5 skipped, 229 subtests passed, 1 warning, 0 failed (114.59초)**. 실행 전후 packet source/활성 프로필 29개 SHA가 동일함을 확인했다. 실계정 성공 증거가 아니라 로컬 회귀 결과다. 정상 SDK callback은 추가 승인된 실제 익명 응답 1개에서 일치 확인했다. 공식 SDK 생성 본문을 curl_cffi017/chrome152로 중계한 시험이며 Python builder 생성 본문의 서버 수락 또는 실계정 로그인·검색 성공을 뜻하지 않는다. 실제 요청은 승인 예산 1회를 모두 사용했고 이후 재시도하지 않았다. **실계정 로그인·검색·메일/보호의 실사이트 종단 검증은 별도 승인 전까지 [blocked]다.**


### 승인된 실제 익명 SDK 1회 결과

- NCPT POST 실제 시도 1회, 서버 HTTP200, tokenId 필드 응답.
- 공식 SDK 빈 입력 서명 검증 및 현재 loader/main/mobil155 출처 검증 PASS.
- 공식 SDK callback44 == 기존 HMAC 결과, fallback 미사용. 토큰 값은 표시/저장하지 않음.
- 실제 계정/자격 증명/로그인 제출/검색/다른 upstream POST는 모두 0회.
- 전송 backend는 curl_cffi0.17.0/native chrome152이며 TLS4832 미지원 판정은 유지.
- 새 실험 브라우저 PID52404 종료·임시 프로필 삭제 확인. 기존 GUI4개 응답 유지.
- 이 결과는 실제 공식 SDK body의 빈 입력 1사례이며 Python builder body/실계정 종단 검증이 아니다.
- 근거: `data/packet_http/audits/2026-11-02_full-consistency/live_anonymous_sdk_once_verified.json`

## 최초 감사: 수정 전 결론

**전 구간 일치 아님. 정합성 완료 또는 실계정 종단 PASS로 판정할 수 없다.**

설치·로컬 회귀 통과와 브라우저/패킷 전체 정합성은 다른 기준이다. 이번에는 실제 로컬 TLS/H2 수신 관측, 현재 NCPT 생성기 실행, 합성 쿠키 왕복, 전체 실행 경로 소스 검토를 결합했다. 사용자 첨부 표는 검사 축으로 사용했고, 표의 과거 상태를 현재 사실로 가정하지 않았다. 이번 검사는 수정 작업이 아니며 운영 코드/계정/기존 GUI를 변경하거나 종료하지 않았다.

## 근거와 범위

- 참조 엔진: 설치된 hambrowser Chrome **155.0.8059.85**. 기존 계정 프로필이 아니라 신규 빈 owned context를 사용했다. 관측 공개 UA/CH/언어를 명시 설정했다.
- 패킷: 현재 별도 환경 **curl_cffi 0.17.0 / native chrome152**, 활성 공개 헤더 계약은 Chrome155/Android.
- 엔진: libcurl 8.23.0-IMPERSONATE, curl-impersonate 2.3.1, BoringSSL, nghttp2 1.63.0.
- TLS/H2: 같은 SNI, 같은 로컬 CONNECT 수신기, 각 클라이언트 2회 반복. 최종 유효 TLS 연결 각각 4개, HTTP 요청 각각 6개. 공개 사이트로 전달하는 upstream 기능이 없는 수신기다.
- 인증서: 감사 전용 사설 인증서. OS 신뢰 저장소에는 설치하지 않았다. 패킷만 해당 CA를 신뢰하고, 신규 브라우저 context만 HTTPS 오류를 무시했다. 임시 개인 키는 종료 후 삭제했다.
- 패킷은 실제 native curl을 사용했지만 raw factory/로컬 프록시 검사 경로이며 `execution_source=fixture`를 유지했다. DNS destination pinning 검증은 이 로컬 검사 범위에 포함되지 않는다. 2차 검사는 production의 동기 `stream=False` 조건과 연결 재사용을 맞췄다.
- 헤더 원본: 고정 HAR flow `f_77510076aa`, capture `1480aa08ed9c4a35af522ce05047a0ff`, SHA256 `a5d2d9ae9dff85870bf9434f8eccf07a8aba291387ce4d4abb8ce59391deb671`, 원래 seq 34/35. SDK helper로 manifest/HAR hash를 다시 확인했다.
- HAR 184건은 AC 11건/본검색 1건을 포함하지만, 로그인부터 종료까지의 완전한 원본 기준이 아니다.
- 실제 네이버 origin 요청 **0회**, 실제 계정 **0개**. 현재 계정의 cookie/token/password를 수집·복사하지 않았다.

실제 네이버 회선/세션에서 동작한 것으로 해석하면 안 된다. 새 Chrome context의 JS 환경이 운영 계정의 환경과 같다는 증거도 아니다.

### 정화된 근거 파일

Git에서 제외된 로컬 운영 자료:

- `data/packet_http/audits/2026-11-02_full-consistency/packet_full_consistency_wire_v2.json`
- `data/packet_http/audits/2026-11-02_full-consistency/packet_full_consistency_ncpt_cookie.json`

TLS random/session ID/key-share bytes/ticket/ECH payload, 쿠키 값, Authorization, query 값, NCPT 평문/cipher/token은 보고서에 보존하지 않는다. 허용된 공개 헤더와 값 없는 구조·정합성 비교만 저장했다.

## 10개 축 판정

1. **IP·회선: 미검증.** 실제 운영 XProxy 회선의 browser/curl egress와 TCP/IP 지문을 같은 관측 지점에서 비교하지 않았다. 로컬 수신기의 127.0.0.1을 운영 IP로 취급하지 않는다.
2. **TLS: 측정 지문 항목 동일, 운영 전 구간 미검증.** 아래 10개 정규화 항목은 유효 반복 표본에서 같다. 현재 구성에서는 과거 이미지의 확장 1개 누락이 재현되지 않았다. 원시 암호화 핸드셰이크 전체 또는 실제 네이버 경로 동등성 판정은 아니다.
3. **HTTP/2: 부분 차이.** 기본 SETTINGS/window/pseudo-header 순서는 같다. 자동완성 자원의 스트림 가중치는 Chrome 147, packet 256으로 두 번 모두 다르다.
4. **헤더: 불일치.** 본검색 `Accept`와 `Priority`가 누락된다. AC/본검색 `Accept-Encoding`에 `zstd`가 없다. 공개 UA/CH는 맞지만 이것만으로 전체 헤더 일치가 되지 않는다. 새 로컬 브라우저와의 실제 HPACK 헤더 순서도 다르다.
5. **쿠키: 왕복 차이.** 지원되는 `nid.naver.com`의 합성 host-only cookie는 저장/복원 후 `domain_specified`가 False에서 True로 변한다. `m.search.naver.com`의 합성 cookie는 export되지만 import가 거절된다. 실제 계정 cookie의 손실/누출을 시험한 것은 아니다.
6. **요청 흐름: 전체 일치 아님.** 일부 기능 endpoint는 겹치지만 실제 브라우저 리소스/JS 요청 그래프, 리다이렉트·CAPTCHA·메일/보호 분기와 후속 방문은 동일하지 않다. AC/본검색 준비 2개 요청의 순서 PASS를 전체 로그인 흐름 PASS로 확대할 수 없다.
7. **타이밍: 실제 전체 흐름 미검증 및 생성 경로 차이.** 타이핑·삭제·체류 정책값을 맞춘 부분은 있으나 실제 브라우저 event/network 간격과 전 구간 대조하지 않았다. NCPT 로그인은 page start 입력이 배선되지 않아 350~900ms 생성 분기를 사용한다.
8. **NCPT: 내부 선언 혼합 확인.** 실제 현재 로컬 생성기 출력에서 HTTP 헤더 Android와 달리 `i.n=Win32`가 유지된다. HTTP CH full version 155.0.8059.85와 생성된 NCPT의 Chrome/Chromium full-version 목록 155.0.0.0이 다르다. 실제 서버의 NCPT 수락/거절은 시험하지 않았다.
9. **본문 데이터: 원본 전 구간 비교 미검증.** NCPT outer JSON/text/plain, 암호화 내부 구조, 실제 로그인 form을 현재 브라우저 송신 본문과 비교한 완전한 자료가 없다. 로컬 crypto round-trip/schema 통과는 이 증거를 대신하지 않는다.
10. **계정 일관성: 격리 구현 확인, 같은 기기 종단 비교 미검증.** account/revision/profile/proxy/engine namespace와 새 principal probe 설계는 있다. 같은 계정·같은 회선에서 browser→packet이 같은 기기로 관측되는지는 확인하지 않았다. NCPT의 장치 선언 혼합도 남아 있다.

## TLS/H2 실측 상세

### TLS

GREASE/crypto random을 그대로 바이트 비교하지 않고 다음을 정규화 비교했다.

- ClientHello legacy version
- ordered non-GREASE cipher suites
- non-GREASE extension type set
- supported groups
- signature algorithms
- supported versions
- key-share group IDs/길이
- ALPN
- certificate compression IDs
- ALPS protocol names

열 항목 모두 같은 조건의 Chrome155/native152 표본에서 같다. 누락/추가 non-GREASE extension type은 모두 없다. 미해석 확장 payload 전체, 세션 재개/PSK/0-RTT, QUIC/H3, 운영 프록시의 TCP/IP·DNS·실제 사이트 협상 전체를 검증한 것은 아니다. 따라서 생산 코드의 `tls_h2_verified=False`를 True로 바꾸지 않았다.

### HTTP/2

양쪽 초기 SETTINGS occurrence/order:

- HEADER_TABLE_SIZE: 65536
- ENABLE_PUSH: 0
- INITIAL_WINDOW_SIZE: 6291456
- MAX_HEADER_LIST_SIZE: 262144

연결 WINDOW_UPDATE는 15663105로 같고, 본검색 pseudo-header 순서와 기본 우선순위도 같다. 그러나 역할별 실제 HEADERS priority가 다르다.

- navigation: 양쪽 dependency 0 / weight 256 / exclusive true
- autocomplete script: Chrome dependency 0 / weight **147** / exclusive true, packet dependency 0 / weight **256** / exclusive true

1차에서는 factory의 비동기 stream 모드 때문에 연결당 요청 수가 달라 전체 priority 배열 비교에 추가 차이가 생겼다. 이를 제품 결함으로 단정하지 않고 production stream=False와 연결 재사용을 맞춰 재측정했다. 최종에서도 AC 역할의 가중치 차이는 그대로 재현된다.

Chrome의 부가 CONNECT 시도는 허용 대상 외 14건이 거절됐고, connect_invalid 2건, tls_error 4건을 별도로 보존했다. 이를 성공으로 합산하거나 전체 브라우저 요청 완전 수집으로 표시하지 않았다. 필요한 검사 요청은 각각 6건 수신됐다. 수신기 두 개는 모두 정리 완료됐다.

## 실제 헤더 차이

고정 원본 34/35와 현재 curl 실제 수신 헤더를 비교:

- AC: 필드 이름 집합은 같으나 `Accept-Encoding`이 다름.
- 본검색: `Accept`, `Priority` 누락, `Accept-Encoding`이 다름.
- 현재 패킷 `Accept-Encoding`: `gzip, deflate, br`.
- 원본 Chrome에는 zstd가 포함된다.
- 공개 UA/Client Hints/언어와 관측된 fetch 메타데이터는 해당 필드 비교에서 같다.

HAR/CDP의 배열 순서를 실제 HPACK 순서로 단정하지 않았다. 고정 HAR와의 원시 헤더 순서 동등성은 UNKNOWN이며, **새 동일 조건 Chrome155의 수신 HPACK 순서**와 packet의 순서는 다르다.

주요 소스 위치: `nac/pure_packet/search.py:330–402`, `transport.py:298–324,630–646`. 관측 프로필의 `default_headers=False` 및 역할별 공개 헤더 계약만으로 문서용 Accept/Priority와 모든 전송 라이브러리 기본값이 복원되지는 않는다.

## NCPT 실제 로컬 출력

실제 계정/비밀번호 없이 빈 입력으로 production과 같은 `profile_for_http -> build_login_fingerprint_v190` 경로를 실행했다. 기존 사용자 자산이 패키지의 정화된 공개 SDK 자산과 해시가 같음을 먼저 확인했고, provision 함수를 거부하도록 막아 자산 쓰기를 방지했다. 실행 전후 해시도 같다.

- UA155 전달: 확인.
- 헤더 OS: Android, NCPT platform: Win32.
- HTTP full-version: 155.0.8059.85.
- NCPT `i.acf` 및 Google Chrome/Chromium full-version 목록: 155.0.0.0.
- 헤더/NCPT platform-version: 서로 다름.
- 측정 장치의 screen/device bundle: 보존됨.
- 언어: 동일.
- UA hints: INITIAL, 관련 UA/hint 데이터 비어 있음.
- SDK: 1.11.6-wasm.
- production이 page_started_ms를 넘기지 않는다. 고정 진단 RNG의 생성 session 값은 885ms였으며, 이는 실제 로그인 경과시간 실측값이 아니다.

소스 근거:

- `auth.py:275–282`: active profile은 전달하지만 page_started_ms를 전달하지 않음.
- `vendor/ncpt/assets.py:148–165`: 측정 장치 필드를 유지.
- `vendor/ncpt/fingerprint_v190_login.py:175–191,220–224,278–296,365–372`: UA/버전 적용과 생성 시간/INITIAL 분기.
- `vendor/ncpt/fingerprint.py:217–222,260–267,583–624`: hints 상태와 측정 장치 번들 복원.
- `vendor/ncpt/token_service.py:91–124`: require_runtime_version 인자를 받아도 현재 서버 SDK를 새로 측정하지 않음. 로컬 SDK 일관성 검사와 라이브 SDK 검증은 다름.

이 결과는 **선언/생성 데이터의 차이**다. 서버 로그인 실패 또는 차단을 단정하는 증거는 아니다.

## 쿠키·상태 결속

직접 실행한 합성 cookie 검사:

- nid.naver.com: host-only before=True, after=False. rest/HttpOnly/SameSite 메타데이터는 같은 표본에서 유지.
- m.search.naver.com: export 1건은 되지만 load_cookies가 invalid_cookie_state로 거절.
- 실제 cookie 값이나 계정 cookie는 사용하지 않고 보고서에도 넣지 않았다.

`transport.py:746–787`은 domain_specified/host-only를 별도 보존하지 않고 문자열로 재구성하며, import 도메인 allowlist는 일부 네이버 도메인만 허용한다. 이 검사는 메타데이터 왕복 차이이며 실제 하위 도메인 송신 범위 변경이나 계정 노출까지 입증한 것은 아니다.

추가 소스 차이:

- `runtime.py:366–375,641–655`: 인증 직후 checkpoint는 있으나 검색 이후 바뀐 jar의 최종 저장은 없음.
- `auth.py:545–550`: auth facade load는 proof를 무효화하지만 저수준 http jar 직접 변경은 일괄 연동되지 않음. 정상 runtime은 auth 생성 전에 복원하므로 이 사실만으로 정상 실행의 계정 교차를 확정하지 않음.
- `runtime.py:294–331`, `state.py:49–56,144–161,180–246`: 계정/자격증명 revision/프로필/proxy/엔진 namespace는 구현됨. proxy endpoint binding은 실제 exit IP binding과 다름.

## 처음부터 끝까지의 소스 대조

동일 기능 endpoint와 같은 실제 HTTP 흐름은 구분했다.

- 초기화: browser의 m.naver 페이지/리소스 초기화와 pure packet 로그인 HTML GET은 같지 않음.
- 키 취득: ECC endpoint는 겹치지만 pure packet의 RSA/ECC 선택과 browser-native ECC 경로가 다름.
- NCPT: browser는 현재 페이지 issuer를 사용하고 packet은 패키지 SDK 파생 자산으로 직접 요청. transitive JS/WASM/resource graph 동일성 없음.
- 로그인 POST: 같은 endpoint라도 DOM form/attestation 검사와 파싱·구성 옵션이 다름.
- redirect: native login의 관찰/분류와 packet의 bounded HTTP/script follow 순서가 다름.
- principal: section.blog identity endpoint/exact userId 검증 설계는 겹치지만 live 같은 계정 비교는 미실행.
- CAPTCHA: packet의 별도 receipt handshake와 browser UI/native challenge 중단 지원 범위가 다름. 응답에서 받은 별도 image path를 상위 코드는 허용하지만 transport 고정 경로가 거절할 수 있음.
- 메일: 이미 등록된 주소 처리, 확인 응답 acceptance, masked evidence 조건과 대기 예산이 다름. 실제 메일 변경은 실행하지 않음.
- 보호 복구: operation을 URL/form에 놓는 위치 및 reset 경로가 다름. 일부 redirect 목적지는 상위 follower와 transport allowlist가 어긋남.
- 예열/AC/삭제: browser JS debounce와 packet의 모든 비어 있지 않은 버퍼 변화당 동기 AC가 동일 횟수·간격이라고 검증되지 않음.
- 본검색: TQI는 현재 owned 응답에서 추출/동일 세션 다음 검색에서 소비하는 구현 확인. 기존 2요청 준비 구조 PASS는 유지하되 전체 흐름으로 확대하지 않음.
- 재검색/공유: UI plugin/자원 초기화와 직접 short-link HTTP/clipboard 경로, 재검색 query 선택이 같지 않음.
- 후속 방문: browser는 문서 및 서브리소스를 실행하고 packet은 inert HTML을 읽음. 전체 network graph 일치 아님.
- 종료: 로컬 transport close와 browser profile 종료는 다르며 어느 쪽도 서버 로그아웃/세션 폐기를 보장하지 않음.

상세 소스 기준은 `orchestrator.py`, `native_login.py`, `native_account_recovery.py`, `account_provider.py`, `pure_packet/auth.py`, `pure_packet/actions.py`, `pure_packet/search.py`, `pure_packet/runtime.py`의 현재 경로다. 레거시 session.py를 활성 GUI 흐름으로 간주하지 않았다.

## 회귀와 실행 상태

- 이번 관련 회귀: **97 passed, 17 subtests passed**.
- 앞선 전체 회귀: **6532 passed, 5 skipped, 229 subtests passed**. 검사한 production 핵심 파일은 그 회귀 이후 변경되지 않았다.
- 회귀 통과는 위 정합성 차이를 부정하지 않는다. 기존 fixture가 검증하는 경계와 실제 client-wire/device-body 일치는 별도다.
- 기존 GUI PID 6136/45592/48116/53796의 생존·응답 확인. 이번 검사에서 강제 종료·재시작하지 않았다.

## 우선 수정·다음 검증

1. NCPT의 OS/장치·full-version·실제 경과시간 출처를 활성 프로필/관측에 일관되게 결속. 현재 서버 SDK/offset 검증을 로컬 준비와 구분.
2. 실제 수신에서 빠진 본검색 Accept/Priority와 zstd, 역할별 H2 priority/헤더 순서 정렬.
3. host-only 포함 cookie round-trip, import 도메인과 최종 jar checkpoint 보완.
4. 소스상 인증/메일/보호 분기 차이를 현재 관측 계약으로 검증.
5. **[blocked]** 실제 같은 계정·같은 운영 프록시의 브라우저/패킷 로그인부터 종료까지 새 원본 관측·서버 principal/업무 결과를 대조해야 전 구간 판정이 가능하다. 이번 로컬 측정/소스 검사로 이를 수행했다고 보고하지 않는다.
