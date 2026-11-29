# 패킷 GUI 인증·복구의 브라우저 동작 정합화

## 조사한 브라우저 기준과 사용자 결정

브라우저의 실제 `login.ensure_login/browser_login`, `managed_accounts.authenticate_for_work/recover_for_work`, `native_account_recovery.observed_recovery_route`, `orchestrator`의 검색 재개 경로를 읽었다. 브라우저도 비밀번호 오류나 결과 불명인 자격증명 제출을 무한 재시도하지 않는다.

사용자가 선택한 보호해제 정책은 **브라우저와 동일**이다. 공식 화면에 생년월일 경로가 있으면 먼저 선택하며, 입력 정보가 불완전하거나 거절됐다고 이메일로 재전송하지 않는다. 이메일 경로만 관측됐을 때 검증된 등록 이메일과 관리 메일함으로 진행한다. 숨겨진 DOM·스크립트의 문자열·계정에 생년월일이 있다는 사실만으로 경로를 추정하지 않는다.

## 구현 경로

- `pure_packet/auth_flow.py`, `runtime._authenticate_for_work`: 선택 계정 검증·로그인과 일반 검색 인증이 같은 상태기계를 사용한다. 로그인 이전 읽기/이동 오류는 새 HTTP 세션에서 총 2회, 간격0.3초로 제한한다. 이전 세션 종료를 확인한 후 재시도한다.
- 비밀번호 오류·2FA/추가 본인확인·SDK 고정검증 실패·불명확한 자격증명 제출은 재시도 허가가 아니다. 2FA/추가 본인확인은 기존 전체 중단 정책을 유지한다. CAPTCHA 한도 소진은 해당 계정 실패로 남고 다른 계정 처리는 기존 정책을 따른다.
- `pure_packet/auth.py`: CAPTCHA 한도는 브라우저와 같은 `config.CAPTCHA_MAX_ATTEMPTS`를 읽는다(기본6, 패킷 상한20). 영수증 CAPTCHA API 경로와 공식 로그인 폼의 기존 이미지 CAPTCHA를 지원한다. 영수증 처리가 실패했다고 일반 OCR로 바꾸지 않는다. 이미지 URL·키·답변 입력은 실제 소유한 공식 폼과 일치해야 한다. Gemini API는 기존 설정을 사용한다.
- `pure_packet/recovery_route.py`, `actions.recover`: 관측된 생년월일/이메일 분기, 잘못된 생년월일의 무대체 중단, 검증 등록 이메일 일치·비-Naver 관리 도메인·요청별 OTP 연계를 적용한다. 보호 복구 OTP 수신 창은 브라우저와 같은180초다.
- 보호 감지 시 `validate/login` 및 검색 인증도 별도 수동 정비 버튼으로 끝내지 않고 자동 복구를 호출한다. 임대된 작업 세션당 복구는1회다. 이메일 등록/변경 자체를 일반 작업에서 자동 실행하지는 않는다.
- `candidate_journal`: 후보 암호화 저장→durable handoff→외부 재설정→새 빈 HTTP 세션의 정확한 계정/비밀번호 증명→확정의 기존 순서를 유지한다. 미확정 후보와 불명확한 변경 결과는 재설정 재전송을 막는다. 확정된 DB 비밀번호와 Excel 동기화 outbox를 같은 트랜잭션에 기록하며, 파일 잠금 등으로 Excel 저장이 실패해도 확정 DB를 되돌리지 않고 pending 동기화를 보존한다.
- 복구 후에는 구 자격증명을 다시 사용하지 않는다. 확정 비밀번호를 다시 읽고 새 credential revision·현재 proxy/profile·실제 새 세션으로 검증 및 쿠키 namespace를 결속한 뒤 작업을 이어간다.

## 원래 작업 복귀와 중복 방지

`PurePacketSearch`는 실제 같은 세션의 봉인된 응답이 공식 NID 로그인/보호해제 경로로 이동할 때만 인증 중단을 인정한다. 검색 결과 본문의 일반 텍스트는 인증 사건으로 취급하지 않는다.

- **SERP 요청이 전송되기 전:** 결과 객체·발급자·키워드·소유권·취소 상태와 봉인을 확인한 단발 재개 permit을 발급한다. 인증/복구 후 같은 예약과 계획을 딱1회 재사용한다. 예약·타수·완료를 새로 중복 적립하지 않는다.
- **검색 요청을 이미 호출했거나 전송이 불명확:** 같은 키워드를 다시 보내지 않는다. 기존 결과 불명 halt/fence와 기록을 유지한다.
- **이미 본검색 완료 증명이 있는 경우:** 완료 증명은1회만 소비한다. 후속 작업 실패를 본검색 재전송 허가로 바꾸지 않는다.
- 세션 간 계정·비밀번호·cookie namespace와 검색 completion proof는 서로 대체할 수 없다.

## GUI와 준비 검사

- `readiness.authentication_readiness`: 현재 선택 프로필의 실제 SDK bundle을 확인한다. 146 기본 자산 준비 상태를152 준비 상태로 간주하지 않는다.
- `runtime.start/run_maintenance`: 준비 실패를 계정 자격증명 복호화·회선 회전·스레드 실행보다 먼저 반환한다. 주입된 시험 경로 표시는 실제 SDK 준비와 구분한다.
- `pure_packet_ui`, `packet_gui`: 현재 프로필 SDK 준비/보류 이유와 인증 재시도·보호 복구·복구 후 새 자격증명 확인 단계를 표시한다. GUI를 열기만 해서는 검증·검색을 시작하지 않는다. 시작 보고서도 현재 프로필의 준비 정보를 기록한다.
- 관측된 Windows152 SDK 측정 manifest identity를 쿠키/검증 namespace에 포함한다. 측정이 바뀌면 이전 기기 자산의 검증·쿠키를 재사용하지 않는다.

## 실제 152 SDK 준비

`measure_windows152_sdk.py`로 별도 공식 CFT152.0.7977.82 빈 프로필에서 빈 id/pw를 확인하고 공식 SDK를1회 호출했다. 모든 비-GET을 차단했고 SDK 토큰 POST는 로컬503으로 응답했다. 원본 암호문·서명·토큰·쿠키·로그인 HTML은 파일에 저장하지 않았으며 RAM 입력에서 정화된 정적 자산과 해시 증거만 게시했다.

초기 측정은 서명과 기존 bootstrap 고정 검증은 통과했지만 `ay.a` 픽셀 해시가0개라 자산 검증이 거절됐다. 원인은 측정 harness에서 공식 폰트 리소스3개를 누락한 것이었다. 기존 font49/픽셀5 검증을 완화하지 않고 해당 리소스를 제공한 뒤 전체 스키마 검증을 통과했다. 146/155 측정값을 복사하지 않았다.

- 공식 측정 최종: 익명GET26, 빈 입력·서명·현재 bootstrap projection 검증 통과, 측정 리소스 실패0, 외부POST0.
- 실패한 선행 측정2회는 각각GET23이며 보존한다. 별도 로그인 리소스 탐색GET1과 현재 native SDK 증명GET3을 포함하여 이 구현 작업의 해당 검사는 익명GET76, 자격증명 제출0, 외부 토큰POST0이다.
- SDK152 자산: `data/packet_http/ncpt_templates/profiles/8bee730a20397593cb3e400bc17b5c753b4c949ac990a86c5d16a9ac6c0d7b5c/`.
- 최종 SDK 측정 근거: `data/packet_http/audits/2026-11-03_windows152_sdk_complete/measurement.safe.json`.
- `probe_anonymous_sdk_readiness.py`의 새 실제 PacketHttpSession에서도 소유한 로그인 문서·현재 SDK·bootstrap의 고정 증명을 검증했다. 계정 DB를 열지 않았고 자격증명/토큰 POST는0이다. 이 검사는 운영 워커 프록시가 아닌 direct 익명 경로다.

## 검증 경계

회귀의 인증·CAPTCHA·이메일·비밀번호 재설정·작업 복귀는 명시적인 synthetic fixture로 검증한다. 실제 SDK 수집과 익명 native 리소스 증명은 실제 네트워크 측정이다. 둘을 실계정 로그인이나 실메일 복구 성공으로 합치지 않는다.

SDK 자산 준비, 익명 SDK 증명, GUI 열림, 로그인 성공, 보호 해제 성공, 검색 완료는 각각 별도 판정이다. 실제 계정·CAPTCHA API 호출·메일 수신/해제 E2E 성공은 이 문서만으로 주장하지 않는다. 전체 TLS 바이트/연결 재사용/HPACK 인코딩 동등성도 여전히 별도다. 이번 패킷 작업은 운영 browser/web 실행 경로에 연결하지 않고 기존 GUI·회선을 재시작하지 않았으며, 계정 자격증명 변경 요청도 전송하지 않았다.

```powershell
$App = 'C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete'
& "$App\패킷GUI_실행.bat" --check
```


## 최종 재검증

- 전체 회귀: **7,485 passed, 7 skipped, 실패0, 288 subtests passed**. 기존 과대 응답 loopback fixture의 curl write-abort 경고1건이 있다. 최종 JUnit과 테스트 당시32개 pure-packet 소스 SHA256을 대조한 후 준비 기록을 갱신했다.
- SDK/읽기 단계의 불명과 credential POST 결과 불명은 다르다. SDK token/access-log POST 실패를 비밀번호 제출로 바꾸지 않으며, 일반 transport_unknown은 재시도 허가가 아니다. 명시적으로 분류한 최초 로그인 GET만 새 세션 재시도가 가능하다. 실제 SourceFrame synthetic 회귀도 통과했다.
- 실제 PacketHttpSession 로컬 wire 재검증: TLS14항목, 측정한 H2 settings/window/frame 및 역할별 공개 헤더 값·순서·pseudo order·가중치가 일치했다. 브라우저2연결/패킷4연결 차이는 남는다. 근거: data/packet_http/audits/2026-11-03_browser_auth_parity_wire/chrome152_network_reference.safe.json.
- 읽기 전용 verify_native_runtime.py는 현재 증거와 소스 해시로 통과했다. 계정·전체TLS·generated Python body 서버 수용 등의 미검증 플래그는 성공으로 바꾸지 않았다.
- 실제 GUI1개를 별도로 열었다. 현재 Chrome152/Windows, SDK 자산 준비true, jobs_running=false, job_started=false, 자동 시작false, 완료0을 시작 보고서와 실제 HWND로 확인했다. 기존 창은 종료하지 않았다. venv 실행기와 Tk 자식 PID가 달라 최초 검증 harness가 실패했지만 부모-자식 관계를 확인해 소유 PID를 정정했다. 앱 시작 실패는 아니었다.
- GUI 대기 검증은 실계정 테스트가 아니다. 실계정 로그인·실제 CAPTCHA API·실메일 복구·실검색 E2E 성공은 아직 확인하지 않았다. 복구·재개 상태 전이는 명시적인 fixture 회귀로 검증했다.
