# 브라우저 자동 보호조치 복구와 작업 재개

## 확정한 동작

1. 실행·로그인 방식이 모두 `browser`인 관리 계정 작업에 적용한다.
2. 정상·인증·등록 이메일 검증을 마친 계정과, 그 이메일 정보를 유지하는 기존 `protected` 계정을 배정 후보로 본다. `is_account_ready()` 자체는 계속 정상 계정만 뜻한다.
3. 현재 네이버 공식 보호 해제 화면의 `viewAuthType` 응답으로 방법을 고른다. 실제 생년월일 컨트롤이 있으면 저장된 실명·생년월일·성별을 사용하고, 그 컨트롤 없이 기존 관측된 휴대전화 전용 경로가 나오면 등록·검증 이메일로 복구한다. 메타데이터에 생년월일이 있다는 이유만으로 DOB 경로를 강제하지 않는다.
4. 이미 시도한 DOB 제출이 거절되거나 처리 여부가 불명확하면 다른 경로로 연쇄 제출하지 않는다. 알 수 없는 화면은 별도 고정 사유로 기록한다.
5. 변경 전에 암호화된 비밀번호 후보를 journal에 보관한다. 변경 수락 후 빈 새 브라우저 context에서 해당 새 비밀번호와 정확한 계정 주체를 검증한다.
6. 검증된 후보를 DB의 확정 비밀번호로 원자적으로 승격하며, 같은 트랜잭션에서 엑셀 동기화 대기를 기록한다. 이후 `accounts_managed.xlsx`에 변경 확정 계정만 반영한다.
7. 원래 작업 브라우저에서 새 확정 비밀번호/계정 주체를 다시 확인한 뒤 예약된 원래 키워드 작업을 계속한다. 복구 context의 인증 증거를 원래 context에 그대로 전용하지 않는다.

## 중단 지점별 재개

- 로그인 단계 또는 키워드 실행 전 보호: 한 세션에서 한 번 복구하고 예약된 키워드/계획을 그대로 진행한다.
- 검색이 실제 완료된 뒤 보호: 복구 이후 같은 검색을 반복하지 않고 다음 키워드로 진행한다. 새 복구 성공을 검색 완료로 추가하지 않는다.
- 검색 미완료 보호: 해당 ManagedSession이 직접 설치한 context request 관찰자와 정확한 child 객체로 목표 검색의 미전송을 확인한 경우에만 같은 키워드를 한 번 재개한다.
- 전송 여부가 불명확한 미완료 검색: 자동 재전송하지 않고 현재 배치에서 그 키워드를 보류한다. 완료 타수를 올리지 않으며 목표 잔량과 사유를 기록한다.
- 재보호·CAPTCHA·2FA·본인확인·복구 실패는 성공으로 바꾸지 않고 구체적인 결과를 기존 배치 처리 정책에 넘긴다.

## 관리용 엑셀

선택한 DB와 같은 디렉터리의 `accounts_managed.xlsx`가 변경·확정 계정 비밀번호 미러다. 기존 가져오기 원본 파일을 덮어쓰거나 전체 계정을 자동 내보내지 않는다.

기본 DB 기준 경로:

```text
C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete\data\accounts_managed.xlsx
```

파일 잠김/쓰기 실패 시 DB 새 비밀번호는 유지하며 동기화만 대기한다. 다음 배치 시작 또는 계정 관리자 `변경 계정 엑셀 재시도`에서 처리한다. 새 비밀번호 변경 자체를 재시도하지 않는다. 최초 실제 확정 비밀번호 동기화 시 파일이 생성된다.

## 운영 데이터 및 적용

이 구현의 회귀 테스트는 합성 계정·임시 DB·임시 XLSX를 사용한다. 실제 계정 보호 해제 성공을 대신 증명하지 않는다. 실행 중인 GUI/브라우저/lease는 테스트 때문에 종료하거나 해제하지 않는다. 소스 실행 GUI는 다음 정상 실행 시 변경된 코드를 불러온다. 웹 UI/배포 및 독립 packet 경로는 이 변경의 실행 대상이 아니다.

## 재검증 명령

```powershell
Remove-Item Env:PYTHONHOME,Env:PYTHONPATH,Env:PIP_PREFIX -ErrorAction SilentlyContinue
Set-Location 'C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete'
& 'C:\Users\PHS\AppData\Local\Programs\Python\Python312\python.exe' -m pytest tests/test_automatic_recovery_continuation.py tests/test_browser_recovery_admission.py tests/test_native_recovery_routes.py tests/test_account_excel_sync.py -q
```

핵심 코드: `account_readiness.py`, `batch.py`, `managed_accounts.py`, `orchestrator.py`, `native_account_recovery.py`, `recovery_journal.py`, `account_excel_sync.py`.

## 초기 구현 시점의 로컬 검증 결과

- 전체 회귀: **7215 passed, 7 skipped, 1 warning, 288 subtests passed** (165.26초).
- 재검증한 인증 호환성/복구 재개 경로: **164 passed**.
- 전체 실행 환경: 기존 `.venv-packet-155/Scripts/python.exe` (공통 테스트 의존성이 설치된 환경). 실행 모드 변경을 뜻하지 않는다.
- 경고 1건은 loopback curl 과대응답 중단 테스트의 수신 바이트 경고다.
- `git diff --check` 통과. 이번 작업은 로컬 소스 변경이며 커밋·푸시·배포를 수행하지 않았다.
- 실계정 보호 해제와 새 비밀번호 변경은 이 검증 결과에 포함되지 않는다. 실행 중 GUI는 유지했고 다음 정상 실행에서 새 코드가 로드된다.

## 실제 GUI에서 드러난 추가 결함과 보완 (2026-11-03)

- 복원된 HTTPS 탭은 브라우저 수준 CDP가 살아 있어도 Page/Runtime 명령에 응답하지 않는 사례가 있었다. `waitingForDebugger=false`였고 직접 페이지 WebSocket도 무응답이었다. 같은 소유 프로필의 새 about:blank 페이지는 응답했다.
- `browser_bootstrap.py`는 계정 lease를 확인한 **새로 시작한 관리 브라우저**의 연결 timeout에 한해 로컬 CDP에 빈 탭 1개를 만든 뒤 연결을 한 번 더 시도한다. 계정/쿠키를 바꾸거나 다른 브라우저를 재시작하지 않는다. 연결 이후 기존 `prepare_session_page()`가 소유한 시작 탭 정리를 수행한다.
- 동기 Playwright는 같은 스레드에 활성 asyncio loop를 유지한다. 기존 recovery `_await=asyncio.run`은 실제 driver-only 환경에서도 중첩 loop 오류가 재현됐다. journal coroutine만 별도 스레드에서 실행하고 join 후 결과/예외를 돌려주도록 수정했다. 브라우저/provider/메일 동작은 원래 스레드에 유지한다.
- 관리 GUI에는 브라우저 CDP timeout/주소 불일치/시작 페이지 준비 실패를 별도 사유로 전달한다. 복구 중 CAPTCHA/2FA 결과를 일반 `recovery_unavailable`로 덮어쓰지 않는다.
- 추가 후 전체 회귀: 7240 passed, 7 skipped, 1 warning, 288 subtests passed. 이후 CAPTCHA 사유 보강 포함 관련 103개 재검증 통과.
- 실제 첫 계정은 새 GUI에서 로그인 단계까지 도달했으나 CAPTCHA로 보류됐다. 이는 복구/새 비밀번호 저장 성공 증거가 아니다. 이후 계정들의 실제 결과는 별도 확인 중이다.

### 초기 CAPTCHA 진입 결함 보완

실제 GUI에서 7개 계정이 CAPTCHA 결과로 끝났고, 별도 계정의 메타데이터 관찰에서 `solve_on_page`와 Gemini `_call_once` 호출이 모두 0회임을 확인했다. 초기 CAPTCHA를 해결기 진입 전에 반환하는 로그인 코드 경로를 별도로 보완했다. 다만 후속 계정113의 세부 관찰에서는 `browser_login`이 protected를 반환한 뒤 보호 해제 응답이 captcha로 분류됐다. 따라서 앞선 7개 결과를 모두 초기 로그인 CAPTCHA 결함 때문이라고 소급 확정하지 않는다. 해제 응답의 판정 근거는 별도 확인 대상이다.

공식 `/nidlogin.login`의 정확한 ID/비밀번호 필드와 실제 답안 입력란이 확인될 때만 기존 해결기로 연결한다. 해결기의 Enter가 로그인 제출이므로 일반 로그인 버튼을 중복 클릭하지 않는다. 초기·후속 CAPTCHA 예산을 공유하고, API 대기 중 출처·계정 필드가 바뀌면 입력/제출을 중단한다. 폼이 불명확한 challenge 화면은 임의로 처리하지 않는다.

수정 후 로그인·인증·CAPTCHA 관련 **896 passed, 44 subtests passed**. 앞선 전체 회귀(초기 CAPTCHA 수정 전)는 **7243 passed, 7 skipped, 1 warning, 288 subtests passed**. 실제 보호 해제/변경 비밀번호 성공은 별도 실전 결과로 판단한다.

### 보호 해제 응답의 CAPTCHA 오분류 관찰

후속 계정116의 동일 작업 응답을 원문/토큰 없이 구조만 관찰했다: 38,096자, 활성·숨김 CAPTCHA 입력란/이미지 각각 0개, 활성 2FA 문구 0개, 기존 인증 경로 파서는 `birth_date` 반환. 그런데 `_html_challenge`의 원문 정규식은 True였다. 따라서 이번 실전 중단은 로그인 초기 CAPTCHA 해결기 호출 누락으로 단정할 수 없으며, 보호 해제 응답의 비활성 문구/구조를 challenge로 오인하는 검사도 별도로 보완한다. 특정 원문 위치는 저장하지 않았으므로 댓글/스크립트 등 어느 한 위치로 소급 확정하지 않는다.

### 2026-11-03 최종 대조 중 확인된 미확정 후보

구조 기반 challenge 검사 후 계정119는 `viewAuthType` 38,096자 응답을 challenge 없이 통과했고, 생년월일 인증 응답(6자)을 받아 비밀번호 입력 페이지로 진행했다. 이후 `ResetOutcome.NEEDS_USER`로 중단됐다. 이 값은 실제 challenge뿐 아니라 비밀번호 필드/폼/token/submit 요소 검사 실패에도 쓰여 원인을 단정할 수 없다.

**DB 확인:** 계정119에는 암호화 후보 1건과 `submitted=1`, `state=needs_user` 원장이 남아 있다. 마커는 provider의 실제 DOM 제출 전 write-ahead로 기록되므로, 이것만으로 요청이 전송됐거나 비밀번호가 변경됐다고 단정할 수 없다. 반대로 변경 0건이라고 단정할 수도 없다. 확정 저장/신규 로그인 증거 없이 후보를 삭제·덮어쓰거나 reset을 재제출하지 않는다. 이전 9개 canary 원장은 submitted=0, 후보 없음이다.

해당 시점 전체 합성 회귀 **7329 passed, 7 skipped, 1 warning, 288 subtests passed**, `git diff --check` 통과. 기존 검색 GUI PID43120은 이 확인 시점에도 살아 있었다. 실제 복구 성공은 아직 확인되지 않았다. 다음 조사에서는 reset 폼의 사전 검증과 사유를 분리하고, 미확정 후보를 유지한다.

### 실제 확인 링크 및 사전 폼 검증

계정121 실전에서 `reset_submit_unavailable`을 구체적으로 기록했다. 동일 소유 폼의 관찰값은 비밀번호 대표 필드 1, 폼 1, 표시 비밀번호 필드 2, type=submit 제어 0이었다. 실제 표시된 확인 요소는 `<a>` 태그의 정확한 `확인` 문구였다. 이제 기본 submit 제어가 0개일 때만 같은 검증된 폼 안의 표시된 정확한 `확인` 링크 1개를 사용하며, 외부/다른 경로 href와 모호한 중복 요소는 중단한다. 토큰·폼·출처 검사를 유지한다.

폼 검증을 후보 생성/제출 마커 전에 수행하고 실제 제출 직전 다시 검사한다. 계정121의 DB는 `submitted=0`, 후보 없음으로 확인했다. 이것을 이전 계정119의 미확정 후보가 전송되지 않았다는 소급 증거로 사용하지 않는다. 링크/사전 검사 관련 합성 회귀 포함 **243 passed**. 계정123 한 건으로 수정 후 실전을 확인 중이다.

### 미확정 후보의 확인 전용 재개

계정123은 수정된 실제 `확인` 링크 선택 및 1회 클릭 단계에 도달했으나 완료 문구를 확정하지 못해 `reset_outcome_unknown`으로 보류됐다. 이를 변경 성공이나 미변경으로 단정하지 않으며, 변경 동작을 재제출하지 않는다.

기존 후보에 대한 **확인 전용** 경로를 추가했다. 현재 유효한 계정 lease가 있어야 하며 이전 원장 소유자의 lease가 남아 있으면 거절한다. 원래 `owner_hash`, 후보, 제출 기록은 변경하지 않는다. 읽은 후보와 원장 스냅샷에 연결된 프로세스 내부 확인 권한만 발급하며, 이전 reset/transition 권한을 넘기지 않는다. 오직 빈 새 브라우저 context의 동일 후보 로그인과 서버 계정 주체 증명이 맞을 때만 기존 원장을 확정한다. 증명 전 정상 상태/쿠키를 저장하지 않는다. 후보가 바뀌거나 lease가 만료되거나 별도 패킷 후보 작업이 충돌하면 확정하지 않는다.

정비 GUI의 명시적 `recover`에서만 pending 후보의 확인 경로를 허용한다. 일반 검색/verify/validate/onboard는 계속 후보를 차단한다. 확인 전용 provider는 identity/mail/reset 동작을 차단한다. 확정 후에는 선택 계정의 관리용 Excel 미러를 반영하며, Excel 실패는 기존 outbox에 남겨 DB 확정을 되돌리지 않는다.


### 확인 전용 경로의 실제 결함 보완과 결과 (2026-11-03 18:52 KST)

- GUI의 사전 준비 검사와 worker 내부 후보 검사를 함께 수정했다. 명시적 recover라도 현재 lease로 일치하는 제출 원장을 읽을 수 있어야 backend로 진입한다. 일반 verify/validate/onboard와 원장 근거가 없는 후보는 계속 차단한다.
- 새 로그인 검증이 존재하지 않는 `get_lease_exit_ip()`를 호출하던 결함을 실제 `get_worker_account(token)['exit_ip']` 조회로 수정했다. 출구 IP가 묶이지 않은 lease는 인증 전에 중단한다. 회귀 테스트는 해당 경로에서 실제 AccountStore를 사용한다.
- hambrowser의 실제 오류는 `Emulation.setLocaleOverride: locale override conflicts with active fingerprint config`였다. 빈 context는 `no_viewport=True`로 native 지문 설정을 상속하며 언어/시간대 등을 재설정하지 않는다. 빈 쿠키, 동일 브라우저, 실제 출구 IP, UA/platform/language/touch/DPR/timezone/mobile 비교는 그대로 요구한다.
- 확인 원장을 읽을 때마다 별도 nonce를 발급한다. 해당 확인 실행에서 생성된 로그인 증명만 확정에 사용할 수 있다. 이전 lease의 복사된 증명, 같은 journal의 이전 read 증명, 누락/변형/비 ASCII/비문자열 nonce는 거절한다. 원장 원소유자를 바꾸거나 reset 권한을 넘기지 않는다. nonce와 비밀번호는 repr 및 진단 출력에서 숨긴다.
- 관련 합성 회귀: **798 passed**. 실제 계정 성공을 뜻하지 않는다.

**실제 계정123 확인 결과:** 새 context 생성, 초기 쿠키 0개, 출구 IP 검사 및 지문 일치 검사를 통과했다. 후보 로그인은 verification 단계에서 공식 로그인 화면에 남아 `unverified`로 끝났다. CAPTCHA 답안/영역은 보이지 않았다. 이 결과는 비밀번호 불일치 확정도 정상 로그인 증명도 아니다. 새로운 reset을 제출하지 않았고 후속 로그인/다른 계정 실행을 진행하지 않았다.

**18:52 읽기 전용 DB 대조:** 계정119는 후보 있음/submitted=1/needs_user, 계정123은 후보 있음/submitted=1/uncertain을 유지한다. 두 계정 모두 proof_digest가 없고 기존 확정 비밀번호가 후보로 승격되지 않았다. 계정121은 후보 없음/submitted=0이다. 세 계정의 Excel 동기화 항목은 없고 `accounts_managed.xlsx` 파일도 아직 없다. 원본 Excel은 수정하지 않았다. 검색 GUI PID43120은 살아 있으며 4002/4003/4004의 active lease만 남아 있다. 정비 슬롯4016/4017의 lease는 없다.

**[blocked] 실제 복구/확정 비밀번호 저장/관리용 Excel 동기화:** 후보의 정상 로그인 및 정확한 서버 주체 증명이 확보되지 않았다. 계정123의 다음 확인은 공식 로그인 제출 응답·표시 안내를 구분하는 단계부터 시작해야 한다. 현재 후보를 삭제/덮어쓰거나 변경 요청을 다시 보내지 않는다. 나머지 보호 계정은 canary 확인 전까지 진행하지 않는다. 이 작업에서 검색, 웹 배포, DNS 변경, 커밋/푸시는 수행하지 않았다.

본 라운드 최종 전체 합성 회귀: **7413 passed, 7 skipped, 1 warning, 288 subtests passed** (172.10초). 경고는 기존 loopback 과대응답 중단 테스트의 curl 수신 바이트 경고다. 실제 복구/후보 로그인 성공을 대신하지 않는다. 관련 798개 회귀와 전체 회귀 모두 통과했으나 실계정 canary는 위와 같이 미확정이다.

### 이메일 우선 보호 해제 (2026-11-11)

기존 구현은 `viewAuthType` 응답에 생년월일 컨트롤이 있으면 항상 DOB를 먼저 썼다.
등록 이메일 경로(`sendAuthNoEmail` / `checkAuthNoEmail`)는 휴대전화 전용 화면에서만
도달할 수 있었고, 실제 계정에서는 선택된 적이 없다.

- `settings.recovery_route`(`email` | `birth_date`)를 추가했다. 설정하지 않으면 기존
  순서(생년월일 우선)를 유지하고, `email`로 두면 이메일 컨트롤이 있는 화면에서
  이메일 경로를 먼저 쓴다. 이 값은 **관측된 경로의 우선순위만** 바꾼다. 페이지에
  이메일 컨트롤이 없으면 DOB로 폴백하며, 저장 메타데이터만으로 없는 경로를 만들지
  않는다.
- `supported_recovery_routes()`가 관측된 경로 집합을 돌려준다. 브라우저
  (`native_account_recovery`)와 패킷(`pure_packet/recovery_route`)이 같은 규칙을 쓴다.
- 인증번호 요청 창을 180초에서 `MAIL_REQUEST_TTL_S`(기본 1200초)로 늘렸다.
  실측(2026-10-29)에서 네이버 인증메일이 요청 후 **609초**에 도착했으므로 180초
  창은 코드를 읽기 전에 항상 만료됐다. `MailBroker`의 `request_ttl_s`와도 일치한다.

한계: 실제 이메일 경로 성공은 아직 실계정으로 확인되지 않았다. protected 141건 중
canary 1건으로 먼저 확인하고, 성공 증거 없이 나머지를 일괄 실행하지 않는다.

### 생년월일 + 이미지 CAPTCHA 보호 해제 (2026-11-12 실계정 검증)

이 계정 풀은 네이버에 등록된 이메일이 없고 보호 페이지가 `생년월일로 인증`과
`회원정보에 등록한 휴대전화로 인증`만 제공한다. `sendAuthNoEmail`을 직접 호출하면
`NNNN-3|N|잘못되었습니다.`로 거부되므로(`email_send_unconfirmed`), 이메일 경로는
이 풀에서 성립하지 않는다. `settings.recovery_route`는 `birth_date`로 둔다.

생년월일 인증을 통과하면 `/user2/help/idSafetyRelease`가 비밀번호 변경 폼
(`input[name='newPw']`)을 렌더링하고, 그 폼에는 이미지 CAPTCHA가 붙는다. 실측 구조:

- `captcha_type=image`, 키 `input[name='chptchakey']`, 이미지 `img#chptchaimg`
  (src `nhncaptchav4.gif?key=…`), 답 입력 `input[name='autoValue']`
- 확인 `<a id="changeSubmit" onclick="mainSubmit()">`

처리 규칙:

- 이미지가 실제로 로드된 뒤(`naturalWidth>10`) 촬상한다. 로드 전 촬상은 백지 PNG가
  되어 해결기가 `666666` 같은 값을 만들어낸다. 실패하면 세션 쿠키로 GIF를 직접 GET한다.
- 촬상본은 3배 업스케일 + 그레이스케일 후 해결기에 넘긴다(원본 ~130x40).
- 답은 `[0-9A-Za-z]{4,8}`만 인정한다. 거부문/환각 문자열은 `NEEDS_USER`로 보낸다.
- 제출 직전 비밀번호 필드를 채우면 답 입력란이 비므로 답을 다시 입력한다.
- Playwright `click()`은 오버레이에 막히므로 `changeSubmit`을 DOM으로 클릭한다.
- 성공 판정은 URL path `/login/ext/auth2ndGuide`(비밀번호 변경 후 2단계 인증 넛지,
  "나중에 하기")다. 2FA 챌린지로 오인하지 않는다.
- 오답이면 네이버가 같은 폼을 새 키로 다시 렌더링한다. `자동입력 방지 문자 …` 오류
  문구가 확인되고 새 키가 있을 때만 최대 3회까지 재해결한다. 이 검사는 일반
  challenge 탐지보다 먼저 해야 한다(재렌더 폼 자체가 CAPTCHA 셀렉터에 걸린다).
- 확정은 새 context 로그인 proof로만 한다. proof origin `https://m.naver.com/`가
  나오므로 `OFFICIAL_ORIGINS`에 포함한다.

실계정 결과(2026-11-12, 이 풀 10건 연속): 계정 156·157·158·159·160·161·162·163·164·165가
비밀번호 변경 → 새 비밀번호로 `login engine=cdp status=normal` →
`outcome=normal reason=fresh_login_confirmed`(156·159는 `fresh_candidate_confirmed`) →
`status=success readiness=recovered`. 실패 0건, `manual_required` 0건.

- 재시도가 실제로 필요했다: 156은 1차 답 `UX5RB9`가 `errMsg=idSafetyReleaseJavaErr_24`로
  거부돼 새 키가 발급됐고, 2차 답 `9STB5V`로 통과했다. 오답 시 `_RESET_CAPTCHA_REJECTED`
  판정이 없으면 폼이 그대로 남아 `reset_outcome_unknown`으로 끝난다.
- 확인 단계는 브라우저가 닫히거나(`TargetClosedError`) 폼 입력에 실패해
  `fresh_login_unproven`으로 남을 수 있다. 이때 비밀번호는 **이미 바뀐 상태**이므로
  `password_candidate`가 남고, 재실행하면 confirmation-only 경로로 확정된다(156·159 실측).
- 진단에는 실제 로그인 status를 남긴다(`candidate_login_status=`). status가 없으면
  protected/captcha/verification_required를 구분할 수 없다.
