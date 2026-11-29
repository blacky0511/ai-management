# houndon.kr 슬롯 실행기 운영 연결

확인 시각: 2026-11-05 06:30~06:33 KST. 비밀값은 문서에 기록하지 않는다.

## 적용한 연결
- 운영 사이트: https://houndon.kr, 장치: `이 PC · 슬롯 브라우저 실행기` (desktop).
- 기존 장치 토큰으로 운영 `GET /api/nac/device/config` HTTP 200 및 장치 ID 일치 확인. 토큰 교체·새 장치 생성·GUI 설정 업로드 없음.
- 이전 슬롯 실행기는 로컬 `http://127.0.0.1:60719`를 보던 PID 55636이었다. journal 없음/활성 claim 없음 확인 후 공식 stop 스크립트로 정상 종료했다. 기존 설정/키/계정 데이터는 보존했다.
- 운영 전용 파일: `web/.local-preview/slot-runner-houndon/machine.json`, `executor.json`, `device.json`, `status.json`, `runner.log`. 원래 private device.key를 절대 경로로 참조한다. 이 디렉터리와 기존 slot-runner 디렉터리를 삭제하지 않는다.
- 새 실행기 PID 57228, running=true, paused=false. 서버 주소는 https://houndon.kr, 독립 journal 경로 사용. RUNNER_READY/READONLY_DEVICE_CONNECTED와 운영 UI 최근 인증 통신 갱신 확인.
- 비공개 폴더 ACL은 현재 사용자와 SYSTEM으로 제한. 신규 파일의 제한된 부모 ACL 상속도 확인했다. 첫 시작의 빈 파일 ACL 문제는 실행 전에 수정됐고 초기 실패 진단 로그는 보존했다.
- 기존 GUI PID 43120, Python 컨트롤러 PID 57000, 게이트웨이 PID 58608은 종료하지 않았다.

## 실행은 아직 꺼둔 이유
- 운영 슬롯 목록은 시작대기 9건, 진행중 0건, 검증 완료량 0이었다. 8건은 11월4일부터, 검색 키워드가 비어 있는 1건은 11월3일부터 예정되어 있다. 새 테스트 슬롯만 자동으로 선택하는 구조가 아니다.
- 운영 장치의 `작업 인계 꺼짐`을 보존했다. 현재 실제 GUI 점유로 preflight ready=false / independent_browser_owner도 확인했다.
- 새 실행기는 운영 사이트에 인증 통신하며 대기한다. 운영 장치 gate OFF와 로컬 점유 사전검사가 각각 작업 인수를 막는다. 활성 claim/실행 journal/새 유지보수 operation은 없다.
- 계정 등록·검증, 비밀번호 복구, 슬롯 추가/수정/삭제, claim/report/activate, 검색을 이번 연결 검증에서 요청하지 않았다. 기존 GUI의 원래 작업은 별개로 계속될 수 있다.
- 실제 자동 실행 인수→검색 완료→서버 완료량 증가의 실전 검증은 아직 하지 않았다. 최근 인증 통신은 이것을 대신하지 않는다.

## 사용자가 테스트를 시작하는 순서
1. https://houndon.kr/manage/browser-control 에서 계정 추가와 선택 계정 검증을 준비한다. 기존 GUI 작업을 정상 종료해야 충돌하는 웹 실행을 시작할 수 있다.
2. https://houndon.kr/reward1 에서 기존 시작대기 9건을 먼저 확인한다. 인계를 켜면 조건에 맞는 기존 슬롯부터 받을 수 있다. 새 슬롯의 시작일은 한국시간 기준 내일부터다.
3. 준비가 되면 https://houndon.kr/manage/nac-settings → `이 PC · 슬롯 브라우저 실행기` → `슬롯 자동 실행 켜기`를 사용한다. 버튼은 PC 실행기를 설치/시작하지 않지만 현재 이 PC 실행기는 이미 운영 주소로 상주 중이다.
4. PC·게이트웨이·터널·실행기를 켜 두고, 기존 GUI가 완전히 종료된 뒤 preflight가 준비됨을 확인한다. 새 슬롯의 시작일·계정/메일 준비·로그인 사용/워커 설정이 모두 맞아야 실행한다. 선택 검증한 계정 하나만 슬롯용으로 고정되는 것은 아니다.
5. 슬롯의 실행 상태와 `오늘 검증 완료량`을 확인한다. API 수락·health·lastSeen·프로세스 생존만으로 검색 완료를 판정하지 않는다. 자동완성 노출·순위 변화도 작업 완료와 별도다.

## 재부팅 후 연결 복구 (검색 활성화 스위치는 사이트에서 별도)
OS 자동 시작은 등록하지 않았다. 아래 시작 명령은 실행기 프로세스를 준비하며, 서버 gate가 켜져 있고 PC 사전검사를 통과하면 기존 대기 작업을 받을 수 있다. 따라서 기존 대기 슬롯을 먼저 확인한다.

```powershell
Set-Location 'C:\Users\PHS\workspaces\naver_autocomplete\web'
node scripts/start-slot-runner.mjs --config 'C:\Users\PHS\workspaces\naver_autocomplete\web\.local-preview\slot-runner-houndon\machine.json' --enabled
```

```powershell
Set-Location 'C:\Users\PHS\workspaces\naver_autocomplete\web'
node scripts/stop-slot-runner.mjs --config 'C:\Users\PHS\workspaces\naver_autocomplete\web\.local-preview\slot-runner-houndon\machine.json'
```

게이트웨이/터널 재시작 명령은 `web-pc-control-deployment-2026-11-03.md`에 있다. 위 stop은 해당 실행기만 정상 중지하며 GUI/컨트롤러 강제 종료가 아니다. journal/lock을 삭제해 재시도를 강제하지 않는다.

## 검증
- `node --test web/scripts/slot-runner.test.mjs`: 36 passed.
- Python `tests/test_slot_executor.py tests/test_slot_browser_job.py`: 19 passed.
- 합성 회귀이며 실제 검색 성공을 뜻하지 않는다.
- UI 증거: 현재 세션 tmp/houndon-slot-runner-connected.png.
- 운영 DB 마이그레이션·배포·공유 main/index 변경 없음. `.local-preview`와 토큰은 Git에 올리지 않는다.
