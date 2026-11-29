# 데스크톱 → 웹 설정 인계 (2026-11-03)

## 결과
- 복제/새 계정 가져오기가 아니라 기존 데스크톱 원본 공유 방식. 운영 웹의 인증된 API 응답을 PC 원본 전체와 대조.
- 계정 231개: ID·아이디·이름·생년월일·성별·사용 여부 일치. 등록 비밀번호/프로필 연결 231행 보존. 로그인 유효성이나 프로필 실행 성공 검증은 아님.
- 키워드 8개: 검색/전체 키워드, 일일 목표, 시작/종료일, 사용 여부 등 모든 저장 필드 일치. 타수·키워드를 새로 만들거나 환산하지 않음.
- 검색 워커 3개, 계정 유지보수 워커 2개. 서로 다른 원본을 그대로 유지.
- 데스크톱 저장 설정 7필드 및 계정 설정(domains/imap/worker_slots) 전체 일치. 메일 비밀번호는 기존 암호화 secret 그대로 유지.
- 비밀번호·후보 비밀번호·프로필 연결과 IMAP secret은 백업과 바이트 내용 기준 일치. 비밀값은 보고서에 기록하지 않음.
- desktop_settings.json, keyword_settings.json, search_worker_settings.json, at_proxy_map.json, .env는 백업 이후 해시 동일.

## 원본
- 계정/계정 설정/메일 비밀값: data/account_manager.sqlite 및 기존 계정 스토어.
- 검색 워커: data/search_worker_settings.json.
- 키워드: data/keyword_settings.json.
- UI 설정: data/desktop_settings.json. 기본값을 포함한 완성본이 아니라 명시적으로 저장된 필드만 있는 부분 설정 파일.
- 기존 nac.sqlite/nac_mobile.sqlite 및 브라우저 프로필 위치는 그대로 유지. 공유 원본을 조회하므로 별도 클라우드 비밀번호/프로필 복제 없음.

## 웹 표시 보완
- GET /settings에 읽기 전용 desktop_defaults 18개 및 storage_mode=shared_desktop 추가. 실제 GUI 코드의 기본값 출처와 대조.
- UI는 저장값 우선, 없는 필드만 서버 제공 데스크톱 기본값을 별도 표시. false/0/빈 문자열 보존. 기본값은 자동 저장하거나 PUT payload에 합치지 않음.
- 검색 워커와 계정 유지보수 워커를 구분하고 메일 설정의 한국어 라벨 추가.
- GUI에서 아직 저장하지 않은 편집 중 값은 읽었다고 주장하지 않음. 웹 슬롯 접수 목록과 PC 검색 키워드 목록은 서로 별도이며 중복 캠페인을 생성하지 않음.
- 웹 설정 저장은 기존 API가 허용하는 범위에서 가능. 앞선 보고의 'GUI 작업 때문에 저장도 잠김'은 정정: 미편집 상태의 저장 버튼 비활성은 dirty=false 때문이며, 외부 GUI 소유자는 새 실행/계정 작업 진입을 차단함.

## 배포 및 테스트
- 웹 커밋 f9d85b7740a4dfe08d86511eb04ea015a7601bd1, deploy/houndon. 부모 0f12a62. BrowserControlPanel.tsx와 신규 SettingsParity 테스트만 반영, 공유 main/로그인/CSS 보존.
- 웹 통합 49개, Python 관련 50개 통과. next build 성공. 합성 테스트는 실제 검색 결과가 아님.
- Python 원본 변경은 로컬 적용. 유휴 headless 제어 API만 재시작(PID57000), 기존 GUI PID43120 유지.
- 운영 API에서 storage_mode=shared_desktop, desktop_defaults 18개, 실제 저장 필드7개 반환 확인.

## 백업
- C:\Users\PHS\workspaces\naver_autocomplete\web\.local-preview\backups\gui-to-web-20261103-201452
- SQLite 4개 online backup + 설정5파일, quick_check 통과. 현재 사용자와 SYSTEM 전용 ACL. 원본 XLSX 변경 없음.
- 세부 대조 결과: 현재 세션 tmp/gui-web-parity.json.

## 최종 운영 UI 확인
- Vercel f9d85b7 Production Ready (42초), 실제 houndon.kr에서 데스크톱 공유 안내 및 기본값 출처 표시 확인.
- 설정 탭: 저장값/기본값 구분, 검색 워커3개 확인. 키워드 탭: 기존8행의 목표/예열/기간/사용 값 표시 확인. 데이터 저장이나 실행 없이 읽기 전용으로 확인.
- 증거: 세션 tmp/hound-shared-settings.png.
- 웹 새 실행을 사용하려면 기존 GUI 작업을 마치고 GUI를 정상 종료해야 함. 프로세스가 남아 있으면 외부 소유자 보호가 유지됨.
