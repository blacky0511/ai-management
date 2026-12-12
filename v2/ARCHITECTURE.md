# Architecture

## 0. 이 문서의 시점 (2026-12-13 갱신, D-048)

1~9절은 Core MVP(Gate A~B-0)를 설계할 때 쓴 글이다. 모듈 경계와 원칙(단일 원장, append-only Events, 비밀값·원문 비저장, Provider 경계)은 지금도 유효하지만, "후속 단계"로 적힌 Telegram·실제 Provider·Worktree·Memory·PWA는 모두 구현되어 운영 중이고(`PROGRESS.md` Gate 이력) 테이블도 10개보다 훨씬 많다. 다음 세 가지는 이후 결정으로 지금 동작이 다르다.

- 코딩 전 3인 Council 완전 제거(D-048): `src/council.rs`, 사전 MoA 자문, 단독 브리핑 경로를 모두 삭제했다. 모든 과제는 엘빈 1인 단독 승인(`elvin_solo`)과 작업 도면(`blueprint.rs`)으로 바로 코딩하고 사후 검증·다른 계열 독립 검수를 거친다(과거 DB `council_sessions` 읽기 전용 이력만 보존).
- 기준 브랜치 합병(D-047): 검증과 독립 검수를 통과한 작업은 대표의 상시 승인으로 자동 합병하고, 충돌·합병 후 게이트 실패·검수 미통과·테스트 약화(D-031)일 때만 대표 확인을 기다린다. 변경분 5종 민감 영역 스캔(`diff_guardrail.rs`)은 3줄 영수증 참고 안내로 기록된다. 원격 push는 자동으로 하지 않는다.
- 모델 전환 및 실행 피드백: adapter는 모델 ID를 바꾸지 않지만, 코어에는 자가 수정 재시도(기계 검증 실패 3회·검수 반려 1회), 다른 프로바이더 1회 전환(D-042), 실행 성적 기반 모델 교체 제안(`model_feedback.rs`) 경로가 있다.

지금 소스의 활성 모듈은 `v2/src/`의 `core.rs`(원장·상태), `autopilot.rs`(단일 오케스트레이터 자동 진행), `worker.rs`(워커 실행·검증), `review.rs`(타 계열 독립 검수), `weakening.rs`(테스트 약화 감지), `diff_guardrail.rs`(변경분 5종 민감 영역 스캔·고위험 사후 검수 정책), `blueprint.rs`(구속/참고 도면·공유 파일 소유권), `receipt.rs`(3줄 영수증), `isolation.rs`(배정·작업 폴더·병합 대기열), `merge.rs`(합병·되돌리기), `routing.rs`(모델 배정·한도 폴백), `model_feedback.rs`(모델 성적·교체 제안), `routines.rs`(정기 루틴), `channels.rs`(텔레그램·엘빈 대화), `memory.rs`·`reinject.rs`(기억·재주입), `guide.rs`(사용법 교본), `attachments.rs`, `quota.rs`, `aside.rs`, `probe.rs`, `server.rs`(HTTP API), `cli.rs`, `providers/`다. (미사용 모듈 `council.rs`·`recovery.rs`·`evolve.rs`·`metrics.rs`·`providers/codex_app_server.rs`는 D-048에서 제거됨.)

## 1. Core MVP와 전체 제품의 분리

V2의 Core MVP는 Rust CLI + SQLite 기반의 단일 사용자·단일 PC 모듈형 모놀리스다. 목표는
외부 채널과 Provider가 아니라 업무 상태, 결정, 제출본, 검수, 복구 기준을 검증하는 것이다.
Rust의 `main.rs`는 CLI 진입점, `probe.rs`는 curl 기반 Probe 진단, `providers/`는 공통 Provider
계약과 실제 adapter, `errors.rs`는 Core·Probe 오류 분류를 맡는다. Core domain이 Provider HTTP
응답 구조나 SDK 세부사항에 직접 의존하지 않도록 이 경계를 유지한다.

전체 제품은 이후에 Telegram, 실제 Provider, Worktree, Memory, PWA, 모바일 접근, 조사병단 디자인과 운영 gateway를 추가한다. 전체 제품 구조의 후보를 Core MVP의 합격 조건으로 간주하지 않는다.

## 2. Core MVP 모듈

- `gateway`: 로컬 CLI command를 검증하고 task를 만든다.
- `ledger`: Project, Goal Version, Task, Run, Artifact, Review와 정책 상태를 관리한다.
- `council`: deterministic fixture 의견과 Elvin 최종 결정을 만든다.
- `models`: Probe 결과와 검증된 provider model ID를 기록한다.
- `runs`: Run 상태, attempt, lease projection을 관리한다.
- `events`: 변경 이력을 append-only로 보존한다.
- `reviews`: Artifact와 acceptance check를 대조한다.
- `merge_policy`: main 자동 병합 차단과 후속 Merge Queue 계약을 검사한다.

Core MVP 테이블은 10개로 고정한다. 실제 스키마는 `projects`, `goal_versions`, `employees`, `tasks`, `council_sessions`, `council_opinions`, `runs`, `artifacts`, `reviews`, `events`다. 모델 probe 영속 저장소, 별도 audit 테이블, Telegram, Worktree, Memory, Handover 전용 테이블은 후속 단계에서 추가한다.

## 3. 상태 저장과 Events

현재 상태와 조회용 projection은 관계형 상태 테이블에 저장한다. 모든 주요 상태 변경은 append-only `events` 테이블에 기록한다. `events`는 `event_id`, `aggregate_type`, `aggregate_id`, `task_id`, `run_id`, `event_type`, `actor`, `created_at`, `payload_hash`, `provenance`를 가진다.

V2는 전체 Event Sourcing 재생 구조로 확대하지 않는다. 상태 테이블은 정상 조회와 제약 검사를 담당하고, Events는 감사·복구·재현·projection 검증을 담당한다. Events payload에 비밀값, raw HTTP header, raw chain-of-thought를 저장하지 않는다.

## 4. 보존 데이터와 비보존 데이터

보존하는 데이터는 검증된 구조화 JSON 의견, verdict, concise rationale, evidence_refs, redacted artifact, 테스트 결과와 hash다. 모델 응답 원문과 내부 reasoning 전문은 저장하지 않는다.

API 키, OAuth token, 쿠키, 비밀번호, JWT, Authorization header와 같은 비밀값은 저장·로그·Events에 남기지 않는다. 외부 응답은 redaction 후 구조화된 오류와 request ID만 보존한다.

## 5. Gateway와 Model Provider

Core MVP Gateway는 로컬 CLI 입력을 공통 command로 정규화한다. Telegram과 PWA는 후속 adapter다. Model Probe는 실제 업무를 실행하지 않고 provider, model ID, status, latency, request ID, usage, 분류된 오류만 기록한다. Gate B-0의 `ModelProvider`는 `ModelRequest`를 provider별 요청으로 변환하고 `ModelResponse`로 정규화한다. readiness는 설정과 capability를 확인하며 외부 호출 없이 BLOCKED를 반환할 수 있다.

검증된 model ID만 실행 경로에 전달한다. Rust Probe가 V2의 정본 운영 경로이며 Probe가
`BLOCKED` 또는 실패한 모델은 성공 모델로 표시하지 않는다. 모델 ID는 다른 후보로 자동
fallback하거나 자동 교체하지 않는다. 기존 Python Probe는 Rust 동등성 확인 전까지 historical
reference로 보존하고 동시에 운영하지 않는다.

## 6. Worktree 경계

Core MVP에서는 Worktree metadata 계약만 기록한다. task, run, repository, base revision, intended branch, path, lifecycle 상태를 저장할 수 있지만 실제 `git worktree add`, 변경, merge, 삭제는 후속 단계다.

Worktree metadata 기록과 실제 git worktree 생성은 별도 단계다. metadata가 있다고 실제 Worktree가 생성된 것으로 표시하지 않는다. 실제 생성 단계에는 path allowlist, lease, 충돌 검수, 보존 기간과 사람 병합 gate가 필요하다.

## 7. 전체 제품 확장 경계

전체 제품은 다음 모듈을 후속으로 추가한다.

- Telegram·PWA adapter와 authenticated gateway
- 실제 Codex, DeepSeek, Kimi ModelAdapter
- 직원 seed, project assignment, handover
- durable scheduler와 독립 Worker
- 실제 Worktree와 Merge Queue
- source-linked Memory와 Skill runner
- PC·모바일 화면과 조사병단 테마

후속 모듈도 Core MVP의 Task, Run, Events와 policy 상태를 공유한다. 디자인 코드는 업무 실행 모듈을 직접 호출하지 않는다.

Gate B-0의 실제 adapter는 Core Council과 별도로 존재한다. Codex adapter는 allowlist 환경의
`codex exec` subprocess를 사용하고, InferHub adapter는 reqwest HTTP transport와 serde JSON
parser를 사용한다. Core가 fixture와 실제 Provider를 자동으로 섞거나 fallback하지 않는다.

## 8. 보안 경계

- 로컬 읽기와 테스트는 `auto_allowed`다.
- 외부 발송, push, 배포와 시스템 변경은 승인 상태를 요구한다.
- command와 worker는 project, task, run, goal_version, actor, requested_scope context를 가진다.
- 로그와 redacted artifact는 필요한 검증 정보만 보존한다.

## 9. 확장 디렉터리의 시점

최종 확장안은 `v2/app`, `v2/migrations`, `v2/tests`, `v2/ops`로 기록할 수 있다. 이번 단계에서
생성하는 것은 하나의 Rust 바이너리, 모듈 파일과 결정론적 단위 테스트뿐이다. PostgreSQL,
Redis, pgvector, Hermes 전체 통합, Pickle, 대규모 Plugin, 분산 Scheduler와 별도 Worker는
후속 후보로 남긴다.
