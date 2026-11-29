# HOUND 웹 PC 제어 연결 검증 (2026-11-03)

## 배포
- 운영 URL: https://houndon.kr
- 관리 화면 경로: /manage/browser-control
- Vercel 프로젝트: houndon. 기존 reward-1 프로젝트와 DB는 변경하지 않음.
- 배포 브랜치: deploy/houndon
- 배포 커밋: 0f12a629807b2bc4a607cf3a3edd6db3ab7b2efb
- Vercel 배포: 5iwLD25pHmRXngmN4TJgEh2xVtVL, Production / Current / Ready, 빌드 42초.
- 별도 Git 인덱스로 web/ 허용목록 10개 파일만 커밋. 공유 main HEAD/브랜치/인덱스 보존. 로컬 Python 변경 전체가 커밋됐다는 의미는 아님.
- 서버 환경변수 NAC_BROWSER_CONTROL_URL, NAC_BROWSER_CONTROL_TOKEN, NAC_BROWSER_CONTROL_CF_CLIENT_ID, NAC_BROWSER_CONTROL_CF_CLIENT_SECRET은 houndon Production Secret으로 저장. 실제 값은 문서·채팅·Git에 기록하지 않음.

## 실제 연결
- 경로: houndon Vercel 서버 -> Cloudflare Access -> 전용 터널 -> 127.0.0.1:60921 게이트웨이 -> 동적 loopback Python 제어 API.
- 호스트: pc-control.houndon.kr. Access 앱 HOUND PC Control, 정책 HOUND Vercel service only (Service Auth / 전용 서비스 토큰 하나).
- 터널 hound-pc-control, ID 2d15b51a-dbe7-4fa1-9083-32fa41650b9e. 전용 CNAME만 생성. 기존 루트 도메인 DNS는 변경하지 않음.
- 원본 서비스 http://127.0.0.1:60921, HTTP Host Header 127.0.0.1:60921.
- cloudflared 2026.10.7: Cloudflare Inc. Authenticode Valid, SHA256 2493DBC168923BB3E59E5E7716F71DECED92992EEA9ACD6E9D74F84AC7751343.
- 비공개 파일: web/.local-preview/pc-control/access.json, tunnel.token 및 bin/cloudflared.exe. 디렉터리 ACL은 현재 사용자와 SYSTEM으로 제한.
- Access 서비스 토큰은 2026-11-03 생성, UI에서 1 year로 설정. 갱신 시 실제 만료일 확인.

## 검증 근거
- 웹/프록시 테스트 41개, 게이트웨이 합성 테스트 16개 통과. next build 성공. 합성 테스트는 실제 검색 성공 증거가 아님.
- Cloudflare 대시보드에서 전용 터널 Healthy 확인.
- 실제 HTTPS health: 무인증 403, bearer만 403, Access만 401, Access+bearer 200.
- 인증된 GET health/status/settings/keywords/accounts/accounts 검색/Excel 상태 모두 200.
- 조회 시점 계정 231개, 저장된 키워드 8행. 관리 Excel 파일 없음, 미러 작업 0개. 계정 복구나 비밀번호 확정 결과가 아님.
- 빈 account_ids를 넣은 단 한 번의 검증용 POST는 400 selected_account_ids_required. parse_ids 단계에서 DB/동기화 진입 전에 거부되며 실제 Excel 재시도를 수행하지 않음.
- 실제 원격 API 결과: 현재 세션 tmp/remote-control-verification.json. 배포 화면: tmp/hound-production-ready.png.

## 기존 작업 보존
- 기존 GUI PID 43120, 생성 시각 2026-11-02 17:38:07 +09:00 유지.
- 마지막 읽기 전용 임대 조회에서는 포트 4002와 4004가 GUI PID 43120 소유로 active. 동작 중이므로 임대 수는 이후 달라질 수 있음.
- 기존 headless PID 35928의 실행·유지보수 유휴 상태 및 프로세스 신원을 확인한 뒤 이 프로세스만 최신 코드 PID 58064로 교체. GUI 종료나 검색/복구 시작은 하지 않음.
- 게이트웨이 PID 58608, controlReady true. 이 값이나 tunnel childAlive만으로 원격 연결 성공을 주장하지 않으며 위 HTTPS 결과와 대시보드를 별도로 사용.
- external_owner_detected true: 기존 GUI 작업 보호 때문에 웹에서 충돌하는 변경/실행은 차단. GUI 작업을 정상적으로 인계하기 전 강제 탈취하지 않음.

## 관리자 UI 확인 및 운영 조건
- 사용자 제공 관리자 계정으로 공식 로그인 폼에서 로그인 성공. 2026-11-03 20:09 KST 실제 운영 /manage/browser-control에서 연결됨, Cloudflare Access 보호 경로, 계정 231개, 워커 3개를 확인. 설정 및 계정/Excel 상태 탭을 읽기 전용으로 확인. 비밀번호는 문서에 저장하지 않음.
- 실제 UI 증거: 현재 세션 tmp/hound-control-connected.png. 설정 저장·검색·복구·미러 재시도는 수행하지 않았고, 기존 GUI 소유 작업 보호로 실행/저장 버튼 비활성 상태 확인.
- PC가 켜져 있고 백그라운드 게이트웨이/터널/브라우저 실행 환경이 유지되어야 함. OS 자동 시작 등록은 하지 않았으므로 재부팅 후 아래 명령으로 연결 서비스를 시작.

## 재시작 / 중지 (PowerShell)
```powershell
Set-Location 'C:\Users\PHS\workspaces\naver_autocomplete\web'
$node='C:\Users\PHS\tools\nodejs\node.exe'
$private=Join-Path $PWD '.local-preview\pc-control'
& $node scripts/start-pc-control.mjs --cloudflared "$private\bin\cloudflared.exe" --tunnel-token-file "$private\tunnel.token"
```

연결 서비스를 중지할 때만 아래 명령을 별도로 실행. GUI와 Python 작업을 종료하는 명령이 아님.

```powershell
& 'C:\Users\PHS\tools\nodejs\node.exe' 'C:\Users\PHS\workspaces\naver_autocomplete\web\scripts\stop-pc-control.mjs'
```
