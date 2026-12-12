# Product Requirements

## 1. 제품 목표

대표가 Telegram 명령 또는 PWA에서 개발 업무를 등록하면 V2가 목표를 버전으로 고정하고, 프로젝트 문맥과 직원 풀을 조회하고, 올인원 Council의 독립 의견을 수집하고, 한 명 이상의 Run을 추적하고, 테스트와 검수 결과를 Event Ledger에 남긴다.

제품 완료 조건에는 기능과 조사병단 디자인이 함께 포함된다. 디자인은 기능 MVP 뒤에 적용할 수 있지만 최종 제품의 요구사항에서 제거되지 않는다.

신규 V2 실행 코드는 Rust-first다. 첫 기능 MVP는 Rust CLI + SQLite + deterministic fixture
Council로 한정했고, Telegram, PWA, Worktree 자동화, Memory와 복수 병렬 Run은 그 뒤 단계에서
모두 구현됐다(2026-12-11 기준 운영 중, `PROGRESS.md` Gate 이력). 기존 Python 레거시와 V2는 DB를
공유하지 않는다.

## 2. 핵심 사용자 흐름

1. Telegram에서 명령을 수신한다.
2. Gateway가 원문, chat, message, reply target, project를 기록한다.
3. 프로젝트별 요약과 현재 Goal Version을 함께 표시한다.
4. Goal을 만들거나 새 Version을 추가한다.
5. 코딩 전 3인 Council 없이 **100% Elvin 1인 총괄 단독 승인**과 작업 도면(`blueprint.rs`)으로 바로 진행한다(D-048; 실시간 3인 원탁회의와 `[회의]`/`[자문]` 경로 제거됨).
6. 결제·DB·배포·보안·아키텍처 과제와 도면 없는(`no_blueprint`) 과제는 `task_post_review_policies`에 등록되어 코딩 뒤 다른 계열 독립 검수를 필수로 거친다.
7. 역할별 전문 대원 풀에서 작업 성격에 맞는 직원을 선택해 배정한다.
8. Worktree 기반 개발 Run을 수행하고 기계 검증(컴파일·테스트, 약화 감지, 민감 변경분 스캔)과 다른 계열 AI 독립 검수를 기록한다(D-036·D-044).
9. 결과를 Merge Queue에 넣는다. 검증과 독립 검수를 통과하면 대표의 상시 승인으로 기준 브랜치에 자동 합병하고, 충돌·합병 후 게이트 실패·검수 미통과·테스트 약화에만 대표 확인을 기다린다(D-034·D-047). 처음 요구사항은 "main 자동 병합 금지"였다.
10. Telegram과 PWA에 상태, 로그, 3줄 영수증, 차단 원인을 프로젝트별로 요약한다.

## 3. 기능 요구사항

### 3.1 개발 업무

- 저장소, 기준 브랜치, 개발 브랜치, Worktree 경로를 프로젝트 프로필에 기록한다.
- Run마다 목표 버전, 직원, 모델, 모델 override, 테스트 명령, 검수 기준을 고정한다.
- 테스트 실패, 검수 반려, lease 만료, 외부 호출 실패를 상태와 이벤트로 남긴다.
- Merge Queue는 검수 통과와 보호 규칙을 확인한 뒤 대기한다.

### 3.2 Telegram

- 명령 접수, 프로젝트 선택, 상태 조회, 요약 요청, Goal 변경, Run 조회를 지원한다.
- 최소 명령 계약은 /projects, /summary project_id, /goal project_id, /runs project_id, /logs project_id, /assign project_id, /handover run_id, /probe다.
- 원문과 답변은 origin message ID와 reply target을 보존한다.
- 한 원문에 대한 중복 처리와 중복 답변을 막는다.
- 외부 발송은 Gateway outbox와 receipt 확인을 거친다.

### 3.3 PWA

- 프로젝트 목록, Goal Version, 직원과 Run, Council 상태, 로그, 테스트, Merge Queue를 조회한다.
- 직원 기본 모델, Run별 override, 프로젝트 설정, probe 상태를 관리한다.
- 읽기 화면과 변경 화면을 분리하고 변경마다 actor, revision, event를 기록한다.
- 모바일 화면에서 프로젝트별 요약과 차단 원인을 우선 노출한다.

### 3.4 총괄 오케스트레이터와 핵심 검수 (구 Council, D-048 개편)

초기 설계의 3인 사전 원탁회의(`src/council.rs`)는 D-048(2026-12-13)에서 완전히 제거되고, **엘빈 1인 총괄 + 리바이·한지 타 계열 사후 코드 독립 검수** 구조로 단순화되었다.

- 세 명의 모델은 원장의 직원 프로필(`employees`)이 정본이며, 병단 명부 및 설정 화면에서 교체할 수 있다.
- 모든 과제는 엘빈이 1인 총괄로 승인(`elvin_solo`)·도면 작성·역할 배정을 수행하고, 코딩 직후 작성 모델과 다른 계열 AI가 실제 변경분(diff)을 독립 검수한다.
- 과거 DB의 `council_sessions`·`council_opinions` 테이블과 기록은 감사 이력 보존을 위해 삭제하지 않고 읽기 전용으로 유지한다.

### 3.5 목표 기반 자율 실행

- 프로젝트마다 Goal Version을 가진다.
- Goal에는 결과, 제약, 범위, 금지 범위, 성공 기준, 예산과 시간 제한을 둔다.
- 자율 실행은 활성 Goal Version과 승인된 Tool Policy 안에서만 진행한다.
- Goal 변경은 새 Version을 만들고 기존 Version을 덮어쓰지 않는다.

## 4. 비기능 요구사항

- SQLite-first, 단일 사용자, 단일 PC, 모듈형 모놀리스다.
- Event Ledger는 append-only 의미를 갖고 원문과 결과의 hash를 보존한다.
- 비밀값은 환경 변수나 OS credential store에서만 읽고 로그, 문서, Git에 기록하지 않는다.
- 외부 서비스는 Telegram과 선택된 Model Adapter로 최소화한다.
- 기존 프로젝트, 운영 DB, 기존 Telegram, HQ, Hermes에는 변경을 가하지 않는다.

## 5. 확장 후보

리서치, 마케팅, 브라우저 업무는 Gateway와 Tool Policy의 새 adapter로 확장한다. PostgreSQL, Redis, pgvector, Hermes 전체 통합, Plugin 대량 설치, 분산 Scheduler, 별도 Worker 서버, 전체 병렬 실행과 전체 자동 Merge Queue는 이후 후보로만 둔다.
