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
5. 기본으로는 코딩 전 Council 없이 Elvin 단독 승인으로 진행한다(D-046). 대표가 `[회의]` 태그를 붙인 과제만 Elvin과 Levi가 같은 frozen task packet으로 독립 판단한다.
6. (`[회의]`일 때) 의견이 같으면 Hange 호출을 생략하고 Elvin이 결정한다.
7. (`[회의]`일 때) 의견이 다르면 Hange를 호출해 쟁점을 토론한 뒤 Elvin이 결정한다.
8. 미배정 직원 풀에서 직원을 선택하고 프로젝트 또는 Run 중간에 배정한다.
9. Worktree 기반 개발 Run을 수행하고 테스트와 검수를 기록한다. 검수는 작성 모델과 계열이 다른 모델이 실제 변경분으로 한다(D-036·D-044).
10. 결과를 Merge Queue에 넣는다. 검증과 독립 검수를 통과하면 대표의 상시 승인으로 기준 브랜치에 자동 합병하고, 보류 조건(충돌, 검수 미통과·약화, 치명적 변경 흔적)에 걸리면 대표 확인을 기다린다(D-034·D-046). 처음 요구사항은 "main 자동 병합 금지"였다.
11. Telegram과 PWA에 상태, 로그, 결과, 차단 원인을 프로젝트별로 요약한다.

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

### 3.4 Council

Elvin, Levi, Hange는 모두 기획, 자료 조사, 실행 계획, 검수 관점을 수행하는 올인원 Council이다. 이름은 관점과 모델을 구분하기 위한 것이며 고정된 작업 부서가 아니다.

- 세 명의 모델은 원장의 직원 프로필이 정본이다. 2026-12-11 운영 원장 기준 Elvin은 `gemini-4-neon`, Levi는 `claude-opus-5-5`, Hange는 `gpt-6.2-astra`다(처음 요구사항은 GPT-6.1 Sol / InferHub DeepSeek 4.1 Flash / InferHub Kimi 3.1 Pro였다).
- Council은 대표가 `[회의]` 태그를 붙였을 때만 열린다(D-046).
- Elvin과 Levi는 서로의 결론을 보지 않고 독립 판단한다.
- 실질적으로 같은 의견이면 Hange를 호출하지 않는다.
- 의견이 다르면 쟁점만 Hange에게 전달해 토론한다.
- Elvin이 최종 결정과 배정안을 기록한다.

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
