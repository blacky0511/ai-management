## 저장소 지도
오퍼월 매체 연동 + 리워드 미션 랜딩·검증·정산 시스템. Next.js 16 App Router · TypeScript · Prisma 7(PostgreSQL) · Tailwind 4.
- `src/app/api/**/route.ts`: API 라우트. `admin/`(운영자), `advertiser/`(광고주), `landing/`(랜딩), `campaigns/`·`ivk/`(매체), `auth/`, `dev/`(개발 전용)
- `src/app/**/page.tsx`: 화면(운영 콘솔, 광고주, 랜딩). `src/components/`: 클라이언트 컴포넌트
- `src/lib/<도메인>/`: 도메인 로직. `mission/`(미션 생성·검증·토큰), `media/`(매체 어댑터·레지스트리), `settlement/`, `rank/`, `participation/`, `product/`, `order/`, `billing/`
- `src/lib/*.ts`: 공통. `prisma.ts`(DB 클라이언트), `auth.ts`·`rbac.ts`(세션·권한), `errors.ts`·`http.ts`(오류·응답), `audit.ts`, `idempotency.ts`, `ledger.ts`
- `prisma/schema.prisma`, `prisma/migrations/`: 데이터 모델과 마이그레이션
- `scripts/`: 로컬 DB·마이그레이션·백업·복구, 서버와 DB를 띄워서 도는 `verify-*` 검증 스크립트
- `data/`, `docs/`: 시장 조사 자료와 분석·설계 문서

## 작업 규칙
- 이 저장소의 Next.js(16.4.5)는 알고 있는 버전과 API·규약·파일 구조가 다를 수 있다. 작업 환경에는 `node_modules`가 없어 내장 문서를 볼 수 없으니, 기억에 기대지 말고 같은 종류의 기존 파일을 먼저 읽고 그 패턴을 따른다. 폐기 예정으로 표시된 API를 새로 쓰지 않는다.
- 인증 미들웨어가 없다. 운영자·광고주 라우트는 각자 `@/lib/auth`의 `requireRole()`이나 `requireSession()`으로 시작한다.
- 라우트는 `runtime = "nodejs"`와 `dynamic = "force-dynamic"`을 선언한다. 운영자·광고주 라우트는 `try`/`catch`에서 `@/lib/http`의 `ok()`·`fail()`로 응답하고 오류는 `AppError`로 던진다.
- `src/app/api/dev/*` 라우트는 맨 앞의 `ALLOW_DEV_SETUP` 검사를 유지한다. 새 개발용 라우트도 같은 검사로 시작한다.
- 미션 정답과 정답 재료를 응답에 평문으로 넣지 않는다(토큰은 `src/lib/mission/token.ts`의 AES-256-GCM). 매체 API 키 원문을 저장하지 않는다(해시와 prefix만).
- 매체별 차이는 `src/lib/media/adapters/`와 `registry.ts`에 둔다. 화면과 API는 어댑터를 직접 다루지 않고 `listMedia()` 결과만 쓴다.
- `src/generated/`(Prisma 클라이언트)와 `next-env.d.ts`는 도구가 만드는 파일이다. 만들거나 고치지 않는다.
- `prisma/`(스키마·마이그레이션·시드), `scripts/`, `data/`, `docs/`는 고치지 않는다. 스키마 변경이 필요한 과제면 필요한 변경을 요약에 적는다.
- 테스트 파일은 아직 없고 실행기는 vitest다. 새 테스트는 대상 모듈 옆에 `*.test.ts`로 두고 상대 경로로 import한다.
- 검증 환경에는 `node_modules`·`src/generated`·DB·`.env`가 없다. `@/` 별칭, npm 패키지, Prisma를 직접 또는 간접으로 import하는 모듈은 테스트에서 불러올 수 없다. 그런 코드를 고쳤으면 테스트를 억지로 붙이지 말고 요약에 적는다.
