# packet-console 기반 요청 관측·비교

## 사용한 근거

`C:\Users\PHS\workspaces\packet-console`의 repo-local skill과 현재 `capture_store`/vendor `pfcheck` 구현을 재사용한다. 원본을 실행하거나 쿠키를 가져오는 `tools/naver_profile_once.py`를 호출하지 않는다.

- 기존 고정 캡처: flow `f_77510076aa`, capture `1480aa08ed9c4a35af522ce05047a0ff`.
- HAR SHA-256: `a5d2d9ae9dff85870bf9434f8eccf07a8aba291387ce4d4abb8ce59391deb671`.
- 검증한 원본 184건 중 자동완성 11건, 본검색 1건. 한정 비교 대상은 마지막 AC의 원래 seq 34와 본검색 seq 35다. 전체 로그인/예열/방문 흐름의 동등성 근거가 아니다.
- 기준선의 원본 공개 UA 선언은 Android Chrome 155, NAC 기본값은 Windows Chrome 146이었다. 기존 NAC `.venv-packet` 0.15.0과 console 0.16.3은 수정하지 않았다. 별도 `.venv-packet-017`에 공식 배포 wheel/hash를 검증해 curl_cffi 0.17.0을 설치했고, 요청 없이 `Curl.impersonate('chrome152') == 0`을 확인했다. 원본 UA/Client Hints와 native 전송 설정은 분리한다. Chrome 155 native 지원이나 TLS/H2·JS·실기기 동등성은 확인되지 않았다.
- 기존 브라우저의 진행 중 작업에 입력·이동·새 탭·브라우저 종료를 막는 가드를 둔 수동 부착 관측을 85초 수행했다. 별도 새 flow에 154건이 저장됐지만 그 관측 창에는 AC/본검색이 없어 검색 단계의 추가 증거로 승격하지 않는다. 기존 캡처 참조는 변경하지 않았다. 원문·쿠키·세션은 private console HOME에만 있으며 NAC에 가져오지 않았다.

## 반영한 요청 구성

- AC의 공개 파라미터 값은 이미 원본과 같았다. `_callback`, 기존 옵션, `q`, `con`, `ackey`의 occurrence 순서를 관측에 맞췄다. callback/ackey/검색어는 현재 실행에서 만든 값이며 HAR 값을 복사하지 않는다.
- 본검색 typed-history의 `sm=mtb_hty.top`, `ssc=tab.m.all`을 반영했다. `oquery`는 같은 HTTP 세션에서 마지막으로 검증한 검색 응답의 검색어만 사용한다. 세션이 바뀌면 초기화하며 실패·미검증 검색은 문맥으로 채택하지 않는다.
- JSONP 요청의 script/no-cors/same-site 역할과 검색 navigation 역할의 공개 fetch 메타데이터를 명시한다. AC referrer는 관측된 공개 검색 origin이다. 본검색 referrer는 같은 세션의 이전 검증 응답 URL이 있을 때만 설정한다. 이 헤더는 요청 구성이지 실제 JS 실행·사용자 활성화의 증명이 아니다.
- 재분석에서 seq 35의 닫힌 `nx_search_form` 안에 `type=hidden`, `name=tqi` 입력이 있고, 그 값이 응답의 `g_puid`와 같은 것을 값 노출 없이 확인했다. 저장된 전체 HTML은 잘렸으므로 완전한 검색 응답 성공 증거는 아니지만, 해당 폼과 필드는 잘리지 않았다. 실제 구현은 JS 실행·정규식 토큰 생성이 아니라 HTML hidden input을 읽는다. NAC 자신이 수신하고 검색 문서·검색어까지 검증한 HTTP 응답에서만 다음 `tqi`를 결속한다. HTTP 객체/세션/소유 receipt/HMAC이 같아야 하며 다른 세션에는 쓰지 않는다. 다음 본검색 직전에 소모하고, 실패·누락·중복·모호한 새 소스에서는 이전 값을 되살리지 않는다. 첫 문서 전에는 생략한다. 캡처의 토큰·검색어·쿠키를 실행 값으로 복사하지 않는다.

## 관측 공개 헤더와 전송 프리셋 분리

`profile_contract.py`는 고정 캡처를 해시 재검증한 뒤 UA, Client Hints, 언어의 엄격한 allowlist만 공개 레코드로 추출한다. AC의 기본 5개와 navigation의 12개 공개 필드를 역할별로 유지해 고엔트로피 CH를 AC에 일괄 주입하지 않는다. 원본 `capture_device` 표시는 수정하지 않으며 Cookie/Authorization/URL/query/body/token은 내보내지 않는다.

`data/packet_http/public_header_profile.json`이 있으면 GUI의 다음 시작/정비 작업은 검증한 불변 프로필을 고정한다. 실행 중 파일이 바뀌어도 워커 사이에서 재로드하지 않는다. 잘못된 파일은 조용히 기본값으로 전환하지 않고 작업 활성화 전에 거절한다. 기본146의 기존 3필드 상태 binding은 유지하며, 관측 프로필은 공개 프로필 fingerprint와 실제 엔진 버전으로 쿠키·검증 상태를 별도 namespace에 결속한다.

현재 공개 선언은 Chrome155/Android, 실제 선택 native 프리셋은 chrome152다. 이는 헤더/전송 설정 분리이지 Chrome155 네트워크 지문 일치가 아니다. GUI도 선언·전송 설정·엔진 버전·TLS/H2 미검증을 구분해 표시한다. `.venv-packet-017/.packet_ready.json`이 있는 설치에서 BAT는 별도 신규 환경을 선택하고, 표시가 없으면 기존 환경을 유지한다. 두 환경은 같은 시스템 Python 의존성을 사용하지만 native curl 패키지는 신규 환경에 분리 설치된다. 이미 열린 GUI를 종료하거나 재시작하지 않는다.

## 실제 HEADER_OUT 관측 인터페이스

`PacketHttpSession(..., wire_observer=callback)`은 선택 사항이다. 기본 `None`에서는 기존 전송 옵션과 동작을 유지한다. 켜면 curl의 실제 `HEADER_OUT`만 정화해 전달하고 raw URL/query 값, Cookie/Authorization 값, 본문을 출력하지 않는다. proxy CONNECT는 대상 요청으로 세지 않는다. 최대 16KiB block, 최대 512개 레코드 경계를 둔다. observer 오류는 기존 HTTP 결과를 덮거나 재전송을 만들지 않는다.

콜백 레코드는 `seq`, `host`, `method`, `path`, `query_keys`, 순서/중복 보존 `headers`, `body_shape`, `body_quality`, `header_quality`, `target_quality`, `provenance`를 가진다. 미관측 값은 null이고 가려진 host/path도 null이다. 알려진 프로토콜 대상은 `target_quality=public_protocol`이며 그 외 레코드를 임의 대상 값으로 채우지 않는다. fixture/loopback의 `source=fixture`를 실제 서비스 송신으로 바꾸지 않는다. HEADER_OUT는 TLS/H2 wire 전체 관측이 아니다.

## 오프라인 pfcheck 연결

`tools/compare_packet_console.py`와 `nac.pure_packet.console_fidelity.compare_packet_console()`은 immutable capture ID/hash, 선택한 원래 seq, candidate 파일을 고정해 비교한다. 원본 hash 검증 후 같은 console vendor normalizer와 check 구현을 사용한다. 서버 실행·요청·계정 저장·세션 가져오기를 수행하지 않는다.

필수 CLI 입력은 `--console-root`, `--home`, `--flow`, `--capture-id`, `--capture-sha256`, 반복 `--seq`, `--candidate`, `--candidate-format canonical|har|dump`, `--candidate-scope prepared|curl_header_out|owned_fixture`, `--output`이다. 출력은 새 private/report(s) JSON 파일로만 저장하며 기존 파일을 덮어쓰지 않는다. canonical 입력으로 옮기기 전에 null host/path 및 관측 품질을 확인해야 한다. 가려진 대상을 정상 대상 레코드로 바꾸거나 관측 누락을 삭제해 전체 PASS로 보고하지 않는다.

출력은 고정 검사명·상태·개수·hash·프로필 major/OS 분류만 포함한다. vendor 상세 메시지, URL, query 값, 본문 필드명, 임의 예외는 내보내지 않는다. `prepared`는 실제 송신 헤더 증거가 아니므로 headers=UNKNOWN이며, profile 선언이 같아도 profile PASS를 부여하지 않는다. TLS/H2·JS runtime·business outcome은 이 도구로 검증하지 않아 UNKNOWN이다.

자체 합성 서버의 bootstrap 응답으로 다음 문맥을 만든 후 현재 NAC 준비 코드와 관측 공개 프로필을 원본 34/35에 대조한 결과는 sequence PASS, query_keys PASS, headers UNKNOWN, profile_major_os UNKNOWN이다. UA major/OS 선언은 양쪽 모두 Android155지만 동일 선언만으로 profile PASS를 주지 않는다. 본검색 키 순서는 `sm, where, ssc, oquery, tqi, query, ackey`다. 이 결과는 실제 대상 요청 0회의 준비 구조 비교이며 실계정·실서비스·로그인 본문·TLS/H2·JavaScript·전체 요청 흐름 성공 증거가 아니다. 운영 GUI의 계정 검증 및 검색은 별도 승인 후에만 수행한다.


## 공개 프로필 발행 도구

`tools/publish_packet_public_profile.py`는 `--console-root`, `--home`, `--public-profile`, `--output`을 받는다. 원본 캡처 해시와 공개 레코드를 다시 대조하고 로컬 native 지원을 확인한 뒤 공개 파일만 발행한다. 서로 다른 기존 파일은 덮어쓰지 않는다. `--mark-runtime-ready`는 실제 실행 중인 curl 패키지가 프로젝트의 `.venv-packet-017` 내부 0.17.0일 때만 별도 엔진 선택 표시를 만든다. 계정 DB·쿠키·브라우저·실서비스 요청은 실행하지 않는다.


## 인증 준비 상태의 해석

GUI startup report의 `authentication_readiness.ready/assets_ready/schema_verified`는 SDK 자산·스키마 준비 상태다. 실제 서버 로그인 성공이나 활성 헤더의 지문 일치를 뜻하지 않는다. 현재 보관 SDK의 측정 브라우저는 154, 이 준비 검사 함수의 기본 HTTP 프로필은 146이다. 별도 활성 헤더 선언 155/native152와 이 기본 준비 정보를 섞지 않는다. 현재 `account_login_verified`, `server_login_verified`, `profile_parity_verified`, `device_tls_parity_verified`는 모두 false이며 실계정 GUI 검증은 별도 승인 대기다.
