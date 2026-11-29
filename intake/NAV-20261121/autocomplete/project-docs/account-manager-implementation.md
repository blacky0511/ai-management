# 독립 계정 관리자 구현 계약

## 확정 요구사항

- coupang_partners_v2는 코드 참고만 한다. 기존 DB/계정/쿠키/설정/키를 읽거나 이관하지 않는다.
- 신규 저장소는 기본 data/account_manager.sqlite. 기존 nac.sqlite/nac_mobile.sqlite와 실행 원장은 보존한다.
- 계정 수는 수천 개를 수용하되 동시 브라우저 수는 워커 수로 제한한다.
- 호스트 PC의 CDP 브라우저 워커마다 전용 XProxy 포트와 창 위치/크기를 설정한다. 실제 OS VM은 만들지 않는다.
- 계정은 공용 풀에서 독점 예약한다. 계정별 프로필 ID, 최초 핑거프린트/생성기/커널 참조를 유지한다. 워커가 바뀌어도 재생성하지 않는다.
- 로그인 계정의 브라우저 종료와 프로필 삭제를 분리한다. 쿠키/사이트 저장소를 유지한다. 게스트의 기존 폐기형 동작은 별도로 유지한다.
- 기존 세션 유효성은 유효/명시적 거부/확인 불가로 나누고 주체 계정을 확인한다. 통신 장애만으로 쿠키 삭제/재로그인을 하지 않는다.
- 주소는 네이버ID@사용자등록도메인. 수신 Gmail과 IMAP 연결정보는 로컬 사용자 설정이며 소스/Git에 고정하지 않는다.
- 최초 정상 로그인 뒤 이메일이 없으면 등록과 수신 인증을 자동 진행한다. 다른 이메일이 있으면 변경 필요로 표시하고 자동 덮어쓰기하지 않는다.
- 배정 주소, 실제 등록 주소, 인증 여부, 메일 설정 상태를 분리한다.
- 2026-10-29 변경: 복구는 명시적으로 요청한 보호조치 계정만 허용한다. 생년월일이 있으면 이름·생년월일·성별로 먼저 검증하며, 생년월일이 없는 경우에만 이미 등록·인증된 관리 도메인 이메일을 사용한다. 잘못되거나 불완전한 생년월일을 이메일로 자동 우회하지 않는다. 스팸·비정상·영구정지·대량생성은 복구하지 않고 분류를 보존한다. 네이버 인증메일용 계정 풀·기존 DB·계정 이관 정책은 가져오지 않는다.
- 복구가 요구하는 비밀번호 변경은 후보를 암호화해 내구성 있게 저장한 뒤 수행한다. 새 비밀번호를 이용한 재로그인 검증 전 기존 확정 비밀번호를 덮어쓰지 않는다.
- 복구 후 정상 인증이 확인되면 공용 작업 풀로 자동 복귀한다. 복구 성공은 검색 성공이 아니다.
- 영구정지, 인증 불가, 과도한 재시도, 외부 결과 불명확은 별도 보류한다. 불명확 작업을 자동 중복 실행하지 않는다.
- CAPTCHA/2FA/추가 본인확인처럼 자동 처리 계약을 충족하지 못하는 단계는 명시적 상태를 반환한다. 무제한 제출이나 임의 우회는 하지 않는다.
- UI 배포/설치 패키징은 후순위. 계정 관리와 실행 엔진을 분리한 최소 데스크톱 UI를 먼저 연결한다.

## 구현 경계

1. secret_store/account_store: Windows 사용자 DPAPI 기반 암호화, 신규 SQLite 스키마, 상태/이력, 프로필 고정, 소유권 토큰/포트 독점. 기본 구현에 평문 비밀값 fallback을 두지 않는다.
2. account_mail: 중앙 IMAP 수신기와 요청별 수신주소/발신자/시각/UID 매칭. 과거 메일/중복 사용/모호한 코드는 거부한다. 실제 메일 본문과 코드를 로그에 출력하지 않는다.
3. account_provider: 기존 브라우저 세션의 공식 Naver 이메일 등록/검증 경로. 기존 V2 런타임을 import하지 않는다.
4. account_recovery: 자동 복구 상태 머신과 후보 비밀번호 보존, 실제 provider 결과에 근거한 완료 판정. 계정 건강·인증·메일·복구·실행 상태를 구분한다.
5. persistent_profiles 및 기존 orchestrator/batch 연결: native profile 재사용/프록시 재배정/stop 확인, 동일 계정·프로필·포트 중복 금지, 창 배치, 결과 원장 정확성.
6. account_ui: 별도 관리 창/설정, Excel 파일 선택과 등록, 비밀번호가 없는 목록, 상태/이력, 실행 화면 워커 설정.

## 공통 계정 저장소 인터페이스

AccountStore(db_path, cipher=None, clock=None)는 기본 DPAPI cipher를 사용하고 테스트에서는 가짜 cipher를 주입한다.

- upsert_account(naver_id, password, **fields) -> 공개 계정 dict. 허용 필드: name, birth_date, gender, enabled.
- list_accounts(limit=50, offset=0, **filters), get_account(account_id) -> 공개 metadata만. 비밀번호/후보/쿠키/소유권 토큰은 반환하지 않는다.
- claim_next(worker_id, proxy_port, statuses=None, ttl_s=120) -> token/account_id/naver_id/worker_id/proxy_port dict 또는 None.
- claim_account(account_id, worker_id, proxy_port, ttl_s=120, statuses=None) -> 동일 lease 계약. 명시적 정비만 별도 상태 allowlist로 지정한다.
- get_worker_account(token) -> 유효 소유권이 있는 실행자에게만 naver_id/password/password_candidate/profile_id/cookies 등 비밀 실행값 반환.
- heartbeat(token, ttl_s=120), release(token, closed=True). 미확인 종료와 만료는 자동 탈취하지 않고 보류한다.
- bind_profile(token, profile_id, profile_snapshot) -> 최초 등록만 허용, 기존 프로필 변경은 거부.
- update_account(account_id, token=None, **fields) -> allowlist 상태/메일 metadata 갱신. 진행 중 타 소유자의 수정 금지.
- set_password_candidate(token, password), confirm_password(token, password, authenticated=True, password_verified=True, principal_matches=True).
- assert_owner(token, account_id, naver_id, profile_id=None) -> 브라우저 접근 전 임대·계정·프로필 검증.
- save_verified_cookies(token, proof) -> 검증된 주체·프로필·쿠키 generation의 private capability만 동일 트랜잭션으로 저장.
- save_cookies(token, cookies)는 검증되지 않은 저장 primitive이며 실행 경로에서 소유권 증명으로 사용하지 않는다.
- history(account_id, limit=50).
- set_settings(dict), get_settings() -> 비밀이 없는 사용자 설정.
- set_secret(name, value), get_secret(name) -> 저장값은 항상 암호화. 목록/공개 설정에서 비밀을 노출하지 않는다.

## 검증 및 보고

- 현재 출발점: 커밋 19f9bd8, 로컬 회귀 309 passed.
- 암호화/원장/예약/메일 매칭/상태 전이/오케스트레이션은 가짜 provider·page·IMAP와 임시 DB로 검증한다.
- 실제 로그인, 인증메일 요청/열람, 비밀번호·이메일 변경은 이 문서 작성 시 수행하지 않았다. 실환경 검증과 모의 테스트 결과를 혼합하지 않는다.
- 브라우저 API가 프로필 유지/구성 검증/프록시 변경/종료 확인을 충족하지 못하면 그 상태를 명시하고 새 프로필로 몰래 대체하지 않는다.
- 단계별 테스트 후 통합 검토하고 코드·테스트·문서만 커밋한다. 실제 계정·설정·키·DB·로그·쿠키는 제외한다.

## 연동 표준 키

- health_status: pending/normal/protected/spam_activity/abnormal_activity/permanently_blocked/mass_created_blocked/password_incorrect/disabled/needs_review/uncertain.
- auth_status: unknown/valid/invalid/unavailable/needs_user.
- email_status: unassigned/assigned/pending/registered/verified/change_required/failed/uncertain/configuration_required.
- recovery_status: idle/queued/running/candidate_saved/verifying/recovered/failed/manual_required/uncertain/configuration_required.
- requested_action: null/verify/onboard/recover.
- settings.domains: list[str]. settings.imap: {host,port,user,folder,allowed_senders}. settings.worker_slots: [{worker_id,proxy_port,x,y,width,height}].
- 암호화 비밀 설정 키는 imap_password. 실제 Gmail 사용자/암호/도메인은 공용 소스에 기본값으로 넣지 않는다.


## 구현된 실행 경로

- 데스크톱의 **계정 관리**에서 새 DB만 사용해 계정 파일 가져오기·공개 상태 조회·로컬 메일/슬롯 설정을 수행한다. 목록에 비밀번호·쿠키·토큰을 반환하지 않는다.
- 검증/이메일 설정/복구 예약은 작업 의도만 저장한다. **대기 작업 실행**을 눌러야 외부 작업이 시작된다. 실행/중단은 별도 정비 큐이며 검색은 항상 0회다.
- 관리 계정의 고정 프로필 연동은 현재 antidetect native backend를 대상으로 한다. 기존 AdsPower 경로를 자동 이관하지 않는다.
- CDP 관리 로그인은 여러 워커를 허용한다. OS 입력 엔진은 전역 포커스 때문에 1개로 제한한다. 동일 계정·프로필·워커·프록시 포트·확인된 출구 IP는 중복 사용하지 않는다.
- 프로필과 fingerprint snapshot은 계정 소유다. XProxy가 달라져도 최초 프로필을 재사용하고 불일치·누락·이미 실행 중인 프로필은 새 것으로 대체하지 않는다.
- Chrome 페이지로 출구 IP를 측정하고 예약한 뒤에만 쿠키 복원과 로그인에 진입한다. 이메일 HTTP 전송도 native Chrome fetch를 사용하며 별도 APIRequestContext로 프록시/지문 경계를 우회하지 않는다.
- 저장 세션의 주체 증거는 **검증된 자격 증명 로그인에서 시작한 계정별 세션 계보**다. 서버가 사용자 ID를 반환했다고 주장하지 않는다. DPAPI 소유권 envelope에는 계정·프로필·인증 토큰 generation이 묶인다.
- 수동 로그인/쿠키 변경이나 다른 DevTools·자동화의 동시 접속은 독점 실행 계약 밖이다. 다른 트랙·프로그램이 동일 XProxy 포트를 회전하지 않도록 분리한다.
- 같은 live context를 다른 계정/임대에 배정하지 못하게 하고 요청·로그인·검색·검증·저장을 직렬화한다. 검색 제출 직후의 소유권 증거는 기사 방문 전 캡처한다.
- native 프로필에 다른 generation의 인증 쿠키가 남아 있으면 이전 DB 쿠키로 덮어쓰지 않는다. 현재 주체가 검증되지 않으면 보류한다. 확인 불가를 로그아웃으로 추정하거나 쿠키를 삭제하지 않는다.
- 종료는 native running 목록으로 재확인한다. 종료/하트비트가 불명확하면 임대와 자원을 HOLD하며 자동 탈취·재시도하지 않는다.
- 이메일 실패·주소 변경 필요는 인증 유효성과 별도 상태다. 결과 불명확/변경 필요 계정은 자동 작업 배정에서 제외한다.
- Excel reader는 기존 계정 저장소를 로드하지 않고 파일만 읽는다. 비밀번호의 공백을 임의로 제거하지 않으며 workbook은 실패 시에도 닫는다.

## CLI

다음 명령은 실제 계정 DB를 대상으로 사용자가 실행할 때 적용된다. 구현 검증 과정에서는 실행하지 않았다.

~~~powershell
python -m nac accounts --help
python -m nac accounts import .\accounts.xlsx --db .\data\account_manager.sqlite
python -m nac accounts list --limit 50
python -m nac accounts queue --id 1 --action verify
$port = Read-Host '검증된 XProxy 포트'
python -m nac accounts maintain --workers 1 --ports $port --no-rotate
~~~

- 기본 DB는 새 data/account_manager.sqlite다. --db로 독립 DB를 지정할 수 있으나 기존 계정 DB를 재사용하지 않는다.
- maintain의 기본 대상은 명시적으로 예약한 작업뿐이다. --id와 --action으로 특정 계정을 지정할 수 있다.
- verify는 로그인 확인만 하며 이메일 변경·검색을 하지 않는다. onboard는 승인된 최초 이메일 등록/인증을 수행한다. 메일 비밀은 CLI 인자로 받지 않고 관리 창의 write-only 입력으로 저장한다.
- 가져오기·조회·예약은 실제 로그인/메일 작업을 실행하지 않는다. maintain 실행 또는 UI 실행 버튼은 실제 외부 작업을 시작할 수 있다.

## 초기 구현 시점의 미완료 항목

**[blocked] 실제 자동 보호 해제 어댑터:** 복구 상태 머신과 내구성 있는 후보 비밀번호 journal은 구현·모의 검증했지만 현재 참고 소스의 패킷/CAPTCHA 복구를 실제 native 폼 조작 계약으로 확인하지 못했다. 현재 실행기는 manual_required / recovery_unavailable로 보류하며 비밀번호 변경·복구 성공·작업 풀 복귀를 가장하지 않는다. 이 경로를 실제 완성했다고 보고하면 안 된다.

**[blocked] 실환경 검증:** 실제 계정 로그인, Gmail IMAP 연결·인증메일 수신, 네이버 이메일 등록, native Chrome 다중 실행·프록시 변경은 이번 모의 테스트로 증명되지 않는다. native CDP의 Fetch.continueResponse 지원 및 프로필 API의 fingerprint/프록시 분리도 실제 환경에서 확인해야 한다. 지원되지 않으면 우회 없이 실패 처리한다.

다음 단계는 로컬 설정 입력과 별도 승인을 받은 정상 계정 1개의 **검색 없는 로그인 검증**이다. 그 뒤 이메일 등록 1개와 다중 워커 격리를 단계적으로 확인하고 실제 보호 화면/폼 증거를 확보한 후 복구 어댑터를 연결한다. 실제 자격 증명·메일·DB·스크린샷은 Git에 넣지 않는다.


## 후속 실환경 현황

2026-10-28: 정상 1계정 실제 등록·수신·인증 및 고정 세션 재사용, 두 native PID/프로필/출구 IP와 예약 도메인의 실제 쿠키 저장소 격리, 종료·임대 반환을 확인했다. 최종 회귀는 1642 passed다. 실제 대량생성 제한을 확인한 계정은 자동 대상에서 제외했다. 일반 보호/스팸/비정상 native 복구 어댑터는 여전히 미완료다. 마스킹된 주소의 작업 기반 증거, 첫 적용 후 운영자 상태 재검증 및 실측 범위는 [후속 실검증 기록](account-manager-live-verification.md)을 참조한다.


## 현행 실환경 보완 계약

- native 제공자는 선택적으로 고정 공식 user-info URL의 정확한 userId를 컨텍스트/인증 세대에 봉인한다. .naver.com 루트의 비분할 인증 쿠키 1쌍만 허용하며 shadow/중복/partition을 거부한다. 기존 계보 envelope도 유지한다.
- 네이버 공통 등록메일 형식과 최대 5초 시각 오차는 통제된 공식 등록 POST 응답 및 정확한 요청 범위에서만 선택 허용한다. broker 기본 모드는 변하지 않는다.
- uncertain 메일 작업은 직접 onboard 호출도 재시도하지 않는다. 명시적 재검증만 종료·TTL 경과·미소비 journal, 새 동일 주체 및 실제 미등록 상태를 확인해 로컬 보류를 해소할 수 있다. 이 메서드는 송신/적용/로그인을 하지 않는다.
- 마스킹된 새 등록은 엄격한 성공 적용 응답과 Y 사후 상태 및 강한 동일 주체가 함께 필요하다. 기존 등록은 canonical 과거 검증 기록도 필요하며 마스크만으로 주소를 추정하지 않는다. 증거 출처를 별도 enum으로 표시한다.
- 실제 idRelease 제한 사유가 대량생성 ID이면 mass_created_blocked로 우선 분류해 자동 대상에서 제외한다. 근거 없는 보호 해제나 비밀번호 변경은 실행하지 않는다.


## 2026-10-29 정책·GUI·실행 경로 구현 갱신

이 절이 위 초기 구현/이전 정책보다 우선한다. 검증 모듈은 정상 로그인과 저장 쿠키 재사용 모두 새 공식 주체 증거를 요구하고 인증·건강 값을 함께 기록한다. 불확실한 실패는 기존 normal을 남기지 않으며, 미소유 쿠키 세대는 재로그인/덮어쓰기 없이 needs_review로 격리한다. 첫/마지막 고정 결과 enum, 실제 인증 확인 시각, 고정 probe 사유를 임대 소유권 아래 원자 기록한다. 이전 행에는 이 값을 소급 생성하지 않는다.

계정 관리 창은 계정 상태·로그인 인증·등록 이메일·복구 진행·프로필·사용 허용 AND 필터, 상태 별칭, 전체 목록 기준 필터 후 페이지 처리, 일치/전체 건수, 한글 설명과 선택 계정의 최근 실검증 시각을 제공한다. 필터/새로고침은 외부 인증/메일/복구를 실행하지 않는다. enabled/bound는 정상 로그인이나 실행 중을 의미하지 않는다.

복구는 명시적으로 예약한 protected 계정의 검색 없는 정비 세션에서만 호출한다. 일반 로그인/verify는 복구를 호출하지 않는다. 생년월일이 존재하면 이름·유효 날짜·명시 M/F 성별이 모두 필요하고 생년월일 경로만 사용한다. 값이 틀리거나 비어 있거나 폼이 지원되지 않으면 이메일로 자동 하향하지 않는다. DOB가 None인 경우에만 이미 등록·인증된 관리 도메인 이메일을 허용하며 주소를 새로 배정해 대체하지 않는다. 스팸/비정상/영구정지/대량생성의 복구는 저널/브라우저/메일 이전에 차단한다.

실운용 동기 Playwright 연결은 native_account_recovery.py다. 참고 코드에서 확인한 공식 idSafetyRelease 작업을 같은 Native Chrome의 fetch로 실행하며 쿠키를 외부 HTTP 클라이언트로 복사하지 않는다. 요청 계정·주체·operation·수신자·시각·목적을 고정하고 정확한 nid.naver.com 출처와 응답 경로를 검사한다. DOB 단일 제출(성별 추측/반전 없음), 이메일 송신·코드 소비 각 1회, 공식 실제 비밀번호 DOM 제출 1회만 허용한다. CAPTCHA/2FA/지원되지 않은 폼은 수동 필요로 종료하며 우회하지 않는다. 기존 async marker 전용 어댑터는 하위 호환용 fail-closed 경계로 남고 기본 정비 실행은 새 sync provider로 연결된다.

DOB 제출 전 identity_submitting, 검증 완료 후 identity_verified를 내구 저널에 기록한다. 이메일 또는 DOB 검증 이후에만 새 비밀번호 후보를 암호화 저장하고, submitting write-ahead 승인 후에만 제출한다. 실제 변경 수락 및 같은 Native 브라우저의 새 빈 컨텍스트에서 후보 비밀번호 로그인·정확한 공식 사용자 주체 증거를 확인하고 저널 CAS를 통과해야 확정 비밀번호를 승격한다. 이전 owner 포함 미해결 작업/후보는 외부 작업 전에 차단한다. 인증된 쿠키만으로 보호가 해제됐다고 선언하지 않는다.

이번 구현 검증은 합성 DOM/provider/메일·임시 DB 회귀와 GUI 표시 점검으로 수행한다. 실제 보호계정의 DOB/메일 제출·인증코드 소비·비밀번호 변경/복구 성공은 별도 실환경 검증 전까지 주장하지 않는다. CAPTCHA 또는 아직 근거가 없는 Native 폼이 실제 나타나면 자동 완료가 아니라 수동 필요로 남는다. 남은 60개 계정 점검도 이 코드 구현만으로 재개하지 않는다.

### 이번 구현 검증 결과

- 최종 전체 회귀: Python 3.12 `-E -B -X utf8 -m pytest -q -p no:cacheprovider`, plugin autoload 비활성: **2,164 passed (43.07s)**.
- 실제 현재 DB 메타데이터 조회 전용 필터 smoke: 전체100 / normal25 / protected3 / mass_created_blocked10 / auth unknown60. 계정 ID/비밀번호/메일코드/쿠키는 출력하지 않았다. 별칭·AND조건·50행 이후 일치 항목·페이지 보정은 합성 회귀로 검증했다.
- 최신 Tk 계정관리 창을 작업 시작 없이 열어 필터·설명·열·일치/전체 건수 표시를 확인했다. 기존 계정의 새 auth 진단 컬럼은 NULL로 두며 과거 검증 시각을 소급 생성하지 않았다.
- 보호 복구의 실제 DOB/메일 제출, 실제 비밀번호 변경과 성공 복구 실증은 실행하지 않았다. CAPTCHA·2FA·지원되지 않은 폼은 수동 필요이며 회귀 통과가 실제 해제 성공을 뜻하지 않는다. 물리 휴대폰은 이 PC 모바일 웹 페르소나 구현의 필수 수용 조건이 아니다.


## Paperlogy 공통 글꼴·계정관리 레이아웃 개선

- 설치된 페이퍼로지의 한국어/영문 실제 family 이름과 4 Regular·5 Medium·6 SemiBold·7 Bold를 공통 `ui_theme`에서 찾는다. 설치가 없을 때만 맑은 고딕으로 대체한다. 새 글꼴 설치, OS 글꼴/테마 변경, 폰트 파일 배포는 하지 않는다.
- 메인 데스크톱의 기존 글꼴 생성기도 같은 resolver를 사용한다. 계정관리 본문은 11pt, 탭은 SemiBold 12pt와 좌우22/상하12 여백이다. 폰트는 Tcl interpreter root에 보관해 다른 관리 창을 닫아도 공유 스타일이 사라지지 않는다.
- 6종 필터와 초기화는 한 가로 행이다. 긴 enum은 표/드롭다운에서 짧은 한국어로 표시하고 원본 상태·저장 계약·AND 조건·필터 후 페이지 처리는 바꾸지 않는다. 상세 상태 설명은 펼치기로 보존한다.
- 계정 편집 5개 항목은 한 가로 행, 메일 설정은 2열 카드, 워커 CSV는 확장 편집 영역으로 정리했다. 계정/IMAP 비밀번호는 마스킹과 공란 유지 계약을 보존한다.
- 실제 1600×1000 창에서 네 가지 폰트의 actual family가 페이퍼로지임과 모든 필터의 동일 y좌표를 확인했다. DB 기록 조회에서 전체100/정상25가 일치했으며 계정/메일·워커 양쪽 탭의 ID·설정값을 가린 화면 증빙은 세션 임시 폴더에만 저장했다.
- 이 개선 중 실제 로그인·메일 송신·복구·비밀번호 변경·검색 작업은 시작하지 않았다. 남은 60개 점검, 계정 데이터·쿠키·프로필·Native 창과 기존 설정은 보존한다. 글꼴 선택·공유 수명·한 줄 배치·입력 마스킹은 합성 테스트로 별도 검증한다.
- 최종 전체 회귀: Python 3.12 `-E -B -X utf8 -m pytest -q -p no:cacheprovider`, plugin autoload 비활성: **2,214 passed (45.75s)**. 추가한 Toplevel 공유 수명 테스트의 fake named-font/style 범위도 실제 Tcl interpreter와 동일하게 맞췄다.


## 선택 계정 통합 검증·워커 포트·Excel 진행률 후속 변경

현행 추가 계약과 검증 결과는 [계정 검증·워커·Excel UI](account-manager-validation-ui.md)를 따른다. `validate`는 확인창에서 승인한 선택 계정의 검색 없는 정비에 한해 공식 보호 복구를 내부 연결하며, 일반 검색/기존 verify에는 암묵적 복구를 추가하지 않는다. 실제 검색은 엄격한 준비 완료 계정만 사용하고 정비 예약을 검색 설정으로 전달하지 않는다. 다른 등록 이메일의 변경은 공식 응답 계약이 확인되지 않아 fail-closed로 보류한다. 새 모달·워커 UI는 합성/조회 전용으로 확인했으며 실제 로그인·메일·복구·검색은 재개하지 않았다.


## 2026-10-29 기존 이메일 변경 계약 확인

이전에 미확인으로 보류한 변경 응답 계약은 승인된 1번 계정의 공식 클라이언트·조회 JSON 확인 후 단계별 파서로 구현했다. 현행 기준은 [이메일 변경 계약](email-change-contract.md)이며 현재 주소 후보는 암호화·lease 범위로 취급한다. 실제 이메일 변경 POST 성공 실증은 하지 않았고 1번 조회 후 프로필/lease를 정리했다. 전체 합성 회귀 2,666개 통과.
