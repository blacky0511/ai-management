# 워커 지침 (프로젝트별 D-029, 공통 D-030)

이 폴더의 `<project_id>.md` 본문이 그 프로젝트 V2 워커의 시스템 지시문 끝(코어 규칙 뒤)에 "Project working rules"로 그대로 붙는다. 파일 전체가 워커에게 가므로 사람용 설명은 여기(README)에 적는다.

- 등록: `v2-core project set-worker-guide --project-id <id> --file v2/ops/worker-guides/<id>.md --actor <누가>`
- 확인: `v2-core project show-worker --project-id <id>` (`guide.guide_sha256`)
- 해제: `v2-core project clear-worker-guide --project-id <id> --actor <누가>`
- 한도 4,000자. 넘으면 등록이 거부된다(실행 때 자르지 않는다).
- 파일을 고친 뒤에는 다시 등록해야 원장에 반영된다. 원장이 정본이고 이 파일은 원고다. 워커는 원장에 등록된 사본만 받는다.
- 화면의 [프로젝트] 칸에서도 지침을 고칠 수 있어서 원장과 원고가 어긋날 수 있다. 다시 등록하기 전에 `project show-worker`로 원장 본문을 원고와 대조한다(2026-12-11: `ai-management`는 원장에만 있던 "디자인 시스템" 절을 원고에 옮겨 적었고, 원고의 규칙 수정분은 아직 원장에 등록하지 않았다).
- 코어 규칙(허용 경로만 수정, 셸 금지, 커밋 금지)이 지침보다 우선한다. 지침에 테스트 실행 명령을 적지 않는다. 검증 명령은 `project set-worker --verify-json`으로 따로 둔다.
- 저장소의 `AGENTS.md`·`CLAUDE.md`는 워커 실행 중 계속 숨긴다. 그 규칙 중 워커에 맞는 것만 골라 여기에 옮긴다.

## 공통 지침 (`_common.md`, D-030)

`_common.md` 본문은 모든 프로젝트 워커의 시스템 지시문 맨 끝(프로젝트 지침 뒤)에 "Common working rules"로 붙는다. 우선순위는 코어 규칙 > 프로젝트 지침 > 공통 지침이다.

- 등록: `v2-core worker set-common-guide --file v2/ops/worker-guides/_common.md --actor <누가>`
- 확인: `v2-core worker show-common-guide` (또는 `project show-worker`의 `common_guide`)
- 해제: `v2-core worker clear-common-guide --actor <누가>`
- 한도 2,000자. 넘으면 등록이 거부된다. 2026-12-03부터 운영 바이너리에 들어 있고 운영 원장에 등록돼 있다.
- 출처: `COMMON-DRAFT.md`의 W 초안 6줄(1~6번) 그대로 + 워크스페이스 `AGENTS.md`·`STACK_STANDARD.md` 요약 1줄. 프로젝트 지침에는 공통 지침과 겹치는 줄을 적지 않는다.

## 파일별 출처

| 파일 | 출처 | 원문에서 뺀 것 | 추가한 것 |
|---|---|---|---|
| `adspower-packet.md` | 국비실 저장소 `AGENTS.md` (2026-12-02) | venv·pytest 실행 명령, 장시간 서버 실행 규칙(워커는 셸을 못 씀), 리뷰 절차 | 추적 파일을 바꾸지 않는 테스트(D-027 2단계 실측: 기존 테스트가 `artifacts/tester01_gmail.com/steps.json`을 바꿈), 비밀값 새로 적지 않기 |
| `ai-management.md` | `v2/README.md`·`DECISIONS.md`·`PROGRESS.md`의 고정 규칙 (2026-12-02) | V1 조직·보고 규칙(총괄 헌장), 운영 배포 절차, Gate 이력 | 저장소 지도, `Cargo.lock` 불변, 스키마는 추가만, 테스트는 가짜 provider·임시 저장소로 |
| `naver-website.md` | 홈페이지 저장소 `CLAUDE.md` + `main` `cf7ede8` 실측 (2026-12-02) | npm 실행·접속 주소·관리자 로그인 안내, 컴포넌트 표 34행(→ `components.css`와 미리보기 템플릿을 가리키는 한 줄), 이미지 변환·캡처 검수 명령, 사례 추가 절차, 결정 경위 | `server/index.js`는 불러오면 바로 서버가 뜸, 약관 문구 파일을 서버 시작 때 읽음, 포트폴리오 데이터·이미지는 도구 산출물, 테스트 파일 0개(재현 테스트 대신 요약에 재현 조건), 이미지는 이미 있는 WebP만 |
| `reward-offerwall.md` | 오퍼월 저장소 `master` `37f3db6` 실측 (저장소 `AGENTS.md`는 미추적 자동 생성 9줄, 2026-12-02) | "`node_modules`의 내장 문서를 읽어라"(작업 폴더에 `node_modules` 없음 → 같은 종류의 기존 파일 패턴을 따르게 함) | 라우트 선언·권한 검사 규칙(61개 라우트 실측), 개발용 라우트의 `ALLOW_DEV_SETUP` 검사, 키 원문 미저장·토큰 암호화, 생성 파일 불가침, 상대 경로 import 테스트만 검증에서 돎(실측) |
| `portfolio-selfmarketing-lab.md` | 셀프마케팅연구소 저장소 `AGENTS.md`·`CLAUDE.md` + `main` `2afe198` 실측 (2026-12-02) | 빌드·실행 스크립트와 PC별 표, nginx·운영 프록시·OAuth 설정, 엔드포인트·테이블 트리(지도로 축약), 현재 코드와 다른 문장("DB: MariaDB" 등) | PostgreSQL 문법, 설정 파일 미추적, 실서비스·DB를 부르는 테스트 6개는 본보기 금지, 파일 내용을 직접 읽는 계약 테스트 대상 5개, 오프라인 실행 목록에 새 테스트 클래스 이름을 요약에 적기 |

허용 경로·검증 명령(원장 `project_worker_settings`)과 검증이 보지 못하는 범위는 `DECISIONS.md` "프로젝트 지침 이관" 표에 있다. 검증 명령 원문은 `v2-core project show-worker --project-id <id>`로 본다.
