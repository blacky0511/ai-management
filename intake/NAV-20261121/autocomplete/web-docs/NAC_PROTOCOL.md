# NAC Control 설정 동기화

reward_1에서 분리한 독립 Next.js 앱입니다. 기존 캠페인/권한/엑셀/정산/공지 기능을 유지합니다. 운영 배포·운영 계정 생성·운영 DB 접속·네이버 실행은 수행하지 않았습니다. 아래 별도 로컬 검증에서는 임시 DB와 임시 관리자/장치만 사용했습니다.

## 환경과 설치

현재 작업본 node_modules는 원본과 분리된 복사본입니다. 새로운 설치에서는 `npm ci`를 사용하세요. `.env`와 `.vercel`을 원본에서 복사하지 마세요.

```powershell
Set-Location C:\Users\PHS\workspaces\naver_autocomplete\web
$env:DATABASE_URL='postgresql://PLACEHOLDER_USER:PLACEHOLDER_PASSWORD@PLACEHOLDER_HOST:5432/PLACEHOLDER_DATABASE'
$env:JWT_SECRET='PLACEHOLDER_RANDOM_SECRET_AT_LEAST_32_BYTES'
$env:NEXT_PUBLIC_APP_NAME='자동완성 슬롯'
npm ci
npx prisma generate
# 새 앱 전용 DB에서 운영자가 직접 실행
npx prisma migrate deploy
npm run build
npm start
```

JWT_SECRET은 최소 32바이트이며 미설정/짧은 값으로 로그인 서명과 검증이 성공하지 않습니다. 프로덕션 인증 쿠키는 Secure/HttpOnly/SameSite=Lax입니다. HTTPS를 사용하세요. 브라우저 노출 환경변수는 NEXT_PUBLIC_APP_NAME뿐입니다. Prisma는 지연 초기화하므로 실제 DB 및 JWT 환경 없이 빌드할 수 있습니다. prisma.config.ts의 BUILD_ONLY 주소는 코드 생성용이며 앱 런타임 DB 기본값이 아닙니다. 배포 빌드는 자동 마이그레이션을 수행하지 않습니다.

## 관리자 최초 생성

`prisma/seed.ts`는 데모 계정이 아니라 명시적 관리자 부트스트랩입니다. 기존 관리자가 있으면 중단하며 기존 계정은 수정하지 않습니다. 비밀번호는 bcrypt 12 rounds, 최소 16자/최대 72 UTF-8바이트입니다. 아래 값은 모두 배포 운영자가 직접 준비해야 합니다. 파일이나 커맨드 기록에 실 비밀번호를 남기지 마세요.

```powershell
$env:BOOTSTRAP_ADMIN_CONFIRM='CREATE_ADMIN'
$env:BOOTSTRAP_ADMIN_USERNAME='PLACEHOLDER_ADMIN_USERNAME'
$env:BOOTSTRAP_ADMIN_NAME='PLACEHOLDER_ADMIN_DISPLAY_NAME'
# BOOTSTRAP_ADMIN_PASSWORD는 운영자 secret manager로 주입
npm run seed
```

스크립트 실행은 이 작업에서 수행하지 않았습니다. 동시 부트스트랩 실행은 피하세요.

## 장치 등록 및 편집

ADMIN 전용 `/manage/nac-settings`에서 이름과 GUI 프로필을 지정해 등록합니다. 기본 프로필은 `pure_packet`; 등록 후 프로필은 불변입니다. 소유 ADMIN만 자신의 장치에 접근합니다. 모든 관리 API는 JWT 세션 외에 매 요청 DB의 현재 ADMIN 역할을 다시 확인합니다. 변경 요청은 정확한 same-origin Origin 헤더를 요구합니다. Origin은 요청 Host와 http/https 프로토콜에 정확히 일치해야 합니다. Next 내부 localhost URL이 아닌 실제 Host를 검사하므로 정상 reverse proxy를 지원합니다. 신뢰하는 프록시에서 x-forwarded-proto/Host를 정규화하세요.

등록 및 교체 응답에서만 256비트 cryptographic token이 반환됩니다. UI 메모리에 한 번 표시하며 DB에는 SHA-256 해시만 저장합니다. 토큰/요청 본문을 애플리케이션·프록시·분석 로그에 기록하지 마세요. 토큰 교체/폐기는 기존 인증을 즉시 무효화하며 credentialRevision 기준 CAS를 사용합니다. 폐기는 되돌릴 수 없습니다.

장치는 revision=0, bundle=null로 시작합니다. 최초 설정은 PC GUI에서 가져옵니다. 최초 업로드 전에는 웹 편집이 잠기며 웹에서 키워드/목표량/워커 기본값을 생성하지 않습니다. 편집 화면 저장은 설정 변경일 뿐 실행 명령이 아니며 PC 적용 ACK와 별개입니다. lastSeen은 인증된 통신 시간이지 실제 작업 성공 증거가 아닙니다.

### 공통 bundle

```json
{"schemaVersion":1,"profile":"pure_packet","desktop":{},"workers":{"workers":0,"worker_slots":[]},"keywords":[]}
```

프로토콜 5개 최상위 키는 필수이고 알 수 없는 키를 거부합니다. 위 예시는 구조 설명이며 등록 기본 설정으로 사용하지 않습니다. pure_packet desktop은 pure_packet_ui.py validate_preferences 규칙을 따르며 누락한 값은 해당 Python DEFAULTS로 정규화됩니다. 실제 최초 값은 GUI가 올립니다. 데스크톱 프로필 desktop은 gui_settings.py의 비어 있지 않은 부분 설정을 받습니다. 계정 비밀번호/프록시 인증 필드는 허용하지 않습니다.

- pure_packet workers: `{workers:정수0~22,worker_slots:[{worker_id,proxy_port}]}`
- desktop workers: `{engine:'cdp'|'os',workers:정수1~22,worker_slots:[{worker_id,proxy_port,x,y,width,height}],browser_input_engine?:'cdp'|'os'}`
- slots는 count와 일치하고 ID/포트가 고유해야 합니다. OS 입력 엔진은 워커 1개입니다. browser_input_engine은 실행 레이아웃과 별도 보존됩니다.
- keywords: 최대 10000개. 빈 목록 허용. keyword/daily_target/warmup_keyword/start_date/end_date/enabled는 keyword_settings.py 규칙을 따릅니다. UI에서 새 키워드와 목표량은 직접 입력합니다. 날짜는 서울 기준입니다.
- pure_packet의 execution_mode=packet, login_transport=packet_http, require_native_search=true, account_pool=all은 고정됩니다. 타이핑/삭제 5~5000ms, debounce 0~2000ms와 min/max 관계를 검증합니다.

## HTTP API

모든 응답 Cache-Control=no-store. JSON 본문은 실제 스트림 기준 최대 2MiB. 오류 응답은 `{error:일반메시지}`이며 내부 예외/자격증명을 노출하지 않습니다.

장치 API는 `Authorization: Bearer TOKEN`만 사용하며 브라우저 쿠키 미들웨어를 우회합니다. 토큰은 장치 한 개에만 연결됩니다.

- GET `/api/nac/device/config`: `{deviceId,revision,bundle:null|bundle}`. 인증 pull은 lastSeen 갱신.
- POST `/api/nac/device/bootstrap`: `{bundle}`. revision0 및 프로필 일치일 때만 원자적으로 revision1 설정. 이미 초기화되면 409. 응답은 config와 동일한 envelope.
- POST `/api/nac/device/ack`: `{revision,status:'applied'|'deferred'|'conflict'|'error',message?:문자열}`. revision1 이상 현재 이하만 허용. appliedRevision과 ackRevision은 단조 증가합니다. 이미 applied인 동일 revision을 뒤늦은 deferred로 되돌릴 수 없습니다. message는 제어문자 없이 240자 이하이고 서버에는 사용자 원문 대신 일반 보고 문구만 보관. 응답 `{ok:true}`.

관리 API:
- GET/POST `/api/nac/devices`: 목록 / `{name,profile?}` 등록. 등록 응답 `{device,token}`.
- POST `/api/nac/devices/:id`: `{action:'rotate'|'revoke',expectedRevision:credentialRevision}`. 교체 응답 `{token}`, 폐기 응답 `{revoked:true}`.
- GET `/api/nac/devices/:id/config`: `{device,deviceId,revision,bundle}`.
- PUT `/api/nac/devices/:id/config`: `{expectedRevision,bundle}`. 최초 업로드 이후 일치 revision에서만 증가시키고 충돌은 409. 응답 `{deviceId,revision,bundle}`.

## 로컬 검증

```powershell
npm run test:nac
npx tsc --noEmit
npm run build
```

테스트는 순수 설정 검증 및 요청 크기/CSRF/오류 처리만 검증하며 네이버나 실 DB에 요청하지 않습니다. 별도 임시 PGlite(PostgreSQL 호환) DB에서 실제 SQL 마이그레이션과 프로덕션 Next HTTP 인증/장치 API/실제 Tk 설정 end-to-end 검증을 수행했습니다. 운영 PostgreSQL/Vercel 검증과는 구분합니다. 기존 정적 소스 단언 중 로그인/사이드바 로고, Prisma 빌드 명령/마이그레이션 목록은 새 앱 요구사항으로 갱신했습니다. 전체 웹 테스트 131개 통과, TypeScript 검사 통과, Next.js 프로덕션 빌드 통과를 확인했습니다. 로컬 통합 검증은 아래처럼 재현합니다. 테스트 계정/키는 무작위 임시 값이며 출력하지 않습니다. --keep은 브라우저 확인용 서버를 유지하며 종료하면 임시 자격증명을 지웁니다.

```powershell
# 현재 PC에서 기존에 설치된 @electric-sql 개발 의존성 사용
node scripts/verify-local-settings.mjs "$env:TEMP\nac-settings-verification"
```

이 스크립트는 테스트용 PGlite가 설치된 개발 환경에서만 사용합니다. 프로덕션 런타임은 기존 Prisma/PostgreSQL이며 테스트용 DB로 대체되지 않습니다. PC 쪽 기본 경로는 `web`의 형제 `naver_autocomplete` 폴더; 다른 PC에서는 NAC_SOURCE_ROOT와 NAC_TEST_PYTHON을 명시하세요. GUI 설정 연결 안내: PC 프로젝트 `docs\web-settings.md`.
