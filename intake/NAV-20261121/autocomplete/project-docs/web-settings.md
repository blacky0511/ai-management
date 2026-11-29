# 웹 설정 연결

## 실제 경로

- 독립 웹 소스: `C:\Users\PHS\workspaces\naver_autocomplete\web`
- PC 소스: `C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete`
- 원본 운영 웹: `C:\Users\PHS\workspaces\reward_1` (원본 수정/배포 없음)
- 최신 GUI 실행: 위 PC 소스 폴더의 `패킷GUI_실행.bat` → `nac.packet_gui` → `PurePacketApp`

파일 복사만으로 연결되지 않습니다. 새 버전 GUI를 다음에 실행한 뒤 아래 장치 연결이 필요합니다. 현재 실행 중인 GUI를 자동 재시작하거나 작업을 중단하지 않습니다.

## 연결 순서

1. nac_web 전용 Vercel 프로젝트와 별도 PostgreSQL DB를 준비합니다. 환경변수/마이그레이션/최초 관리자 생성은 `nac_web\docs\NAC_PROTOCOL.md`를 따릅니다. `.env.example`은 값의 이름만 제공하며 운영 비밀값은 포함하지 않습니다.
2. 사이트 관리자 로그인 → 관리 → NAC 설정 → 장치 등록. 최신 올패킷 GUI는 `HTTP 전용 GUI` 프로필을 고릅니다. 프로필은 장치 등록 후 변경되지 않습니다.
3. PC에서 최신 GUI를 열고 하단 `웹 설정 연결` → 사이트 HTTPS 주소와 일회용 장치 키 입력 → 연결 저장. PC 키는 Windows 사용자별 DPAPI로 암호화됩니다. 서버 주소를 바꾸면 새 키가 필요합니다.
4. 처음에는 GUI의 실제 실행 옵션/워커/키워드 정의가 웹으로 올라갑니다. 웹에서 키워드나 목표량을 임의 생성하지 않습니다.
5. 웹에서 장치를 선택하고 실행 설정 / 워커·슬롯 / 키워드를 수정한 뒤 설정 저장. PC는 10초마다 확인합니다. GUI가 켜져 있고 연결이 활성화돼 있어야 적용됩니다.
6. 실행/계정 작업 중이거나 키워드 편집 창이 열려 있으면 적용을 기다립니다. 작업이 끝나고 편집 창을 닫으면 다음 확인 때 적용됩니다. 저장은 검색·로그인·검증 시작 명령이 아닙니다.
7. 웹 서버 버전과 PC 적용 버전을 비교합니다. `lastSeen`은 연결 시간일 뿐 검색 성공 증거가 아닙니다. 새로 불러오기/장치 선택으로 최신 ACK를 확인합니다.

## 같은 효과의 의미

웹 값은 PC의 기존 `validate_preferences`/`validate_desktop_settings`, 워커/키워드 검증 및 기존 store의 save를 통과합니다. GUI 위젯까지 갱신되고 다음 실행이 같은 parser/config 경로에서 읽습니다. 올패킷의 글자 입력·삭제 5개 시간 필드도 포함합니다. 웹과 PC 파일을 별개로 저장만 하는 모양내기 연결이 아닙니다.

- 최신 HTTP 전용: `data\packet_http\desktop_settings.json`, `search_worker_settings.json`, `keyword_settings.json`.
- 기존 데스크톱: 해당 GUI가 실제 소유한 세 store의 경로를 사용합니다.
- 동기화 메타데이터/암호화 연결 키: 각 설정 디렉터리의 `remote_sync\프로필\`.
- 두 프로필의 설정은 섞이지 않습니다. 계정 비밀번호·쿠키·세션·검증 이력·일일 집계는 public 설정 bundle에 포함되지 않습니다. 기존 웹 회원관리와 PC 네이버 계정 저장소는 별개입니다.

## 충돌과 복구

GUI에서 바꾼 값 또는 다른 로컬 프로세스가 저장한 값이 웹과 충돌하면 자동 덮어쓰지 않습니다. PC 연결 창에서 `웹 설정으로 적용`을 명시적으로 선택할 수 있습니다. 실행 중에는 이 버튼도 즉시 적용하지 않습니다. 세 파일 저장은 journal transaction으로 묶으며 파일/GUI 갱신 실패 때 원본 파일 바이트와 기존 폼을 복원합니다. 중간 종료의 journal은 GUI 설정을 읽기 전에 복구합니다. 손상된 원본은 자동 보정하거나 덮어쓰지 않습니다.

## 확인한 것과 확인하지 않은 것

로컬 격리 PGlite(PostgreSQL 호환 엔진)에 실제 4개 SQL 마이그레이션을 적용하고, 프로덕션 Next HTTP 로그인/장치 API와 별도의 실제 Tk GUI를 연결했습니다. revision 1 최초 업로드 → 웹 수정 revision 2 → GUI 폼/기존 JSON 파일/실행 설정 필드 일치 → 서버 applied ACK까지 확인했습니다. 격리 테스트 GUI는 키워드 0개/워커 0개이며 작업 시작과 계정 작업은 호출되지 않았습니다. stale 수정, 미래/과거 ACK, CSRF, 키 교체·폐기도 확인했습니다.

이 결과는 운영 Vercel 배포, 운영 DB 연결, 사용 중인 GUI의 장치 페어링이나 실제 네이버 실행 확인을 의미하지 않습니다. 원본 운영 사이트 및 실행 중인 GUI는 그대로 유지했습니다.
