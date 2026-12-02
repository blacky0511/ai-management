# Decisions

이 문서는 V2 구현의 정본이다. 루트 `CODE_AUDIT.md`와 `V2_ARCHITECTURE_PROPOSAL.md`는 역사적 참고 자료다.

## D-001 SQLite-first

단일 사용자·단일 PC의 Core MVP에서는 SQLite를 관계형 업무 상태와 append-only Events의 저장소로 사용한다. PostgreSQL과 분산 Worker는 후속 단계 후보다.

## D-002 v2 격리

V2 구현은 같은 저장소의 `v2/` 경계 안에서 진행한다. 루트 `apps/**`, `hq/**`, `state/**`와 운영 설치본을 Phase 0의 실행 경로로 사용하지 않는다.

## D-003 모듈형 모놀리스

Gateway, Ledger, Goal, Council, Assignment, Run, Memory, Model Probe, API는 하나의 배포 단위 안에서 모듈로 나눈다. 별도 Worker 서버는 Core MVP에 포함하지 않는다.

## D-004 관계형 상태와 Events

현재 상태 조회는 관계형 상태 테이블에서 제공하고, 변경 이력은 append-only `events` 테이블에 기록한다. 전체 Event Sourcing 재생 구조로 확대하지 않는다.

## D-005 단일 Gateway

후속 외부 채널이 추가되더라도 명령 계약은 하나의 Gateway를 통과한다. Phase 0에서는 외부 채널을 연결하지 않는다.

## D-006 올인원 Council

Elvin, Levi, Hange는 고정 부서가 없는 올인원 판단자다. Elvin과 Levi가 독립 판단하고, material disagreement가 있을 때만 Hange를 호출한다. Elvin이 최종 결정을 내린다.

## D-007 Goal Version 불변성

Goal 변경은 새 Version을 만든다. 기존 Goal과 이미 시작된 Run의 Goal Version은 덮어쓰지 않는다.

## D-008 실행 격리

동일 직원의 복수 Run은 별도 Run, workspace, event cursor를 가진다. 실제 Worktree 자동 생성은 Core MVP 이후 단계다.

## D-009 Merge 보호

개발 브랜치는 Merge Queue와 사람의 병합을 거쳐야 한다. main 자동 병합은 금지한다.

## D-010 모델 검증

GPT-6.1 Sol, DeepSeek 4.1 Flash, Kimi 3.1 Pro는 Probe 성공 전까지 실행 가능 상태가 아니다. 모델 ID를 자동 fallback하거나 자동 교체하지 않는다.

## D-011 기억의 출처

자동 저장 기억은 allowlist에 포함된 검증 사실과 source event를 가져야 한다. 모델 추측과 working note는 자동 저장하지 않는다. API 키·토큰·쿠키·비밀번호·JWT는 저장하지 않는다.

## D-012 Phase 0 범위

Phase 0은 문서와 Rust Probe 정합성 검증으로 완료했다. 당시 전체 기능 구현, 운영 연결,
Telegram, PWA, Worktree 자동 생성과 Memory 구현을 시작하지 않는 경계를 적용했다.

## D-013 디자인 순서

Core와 실제 Run이 검증된 뒤 PWA와 조사병단 디자인을 진행한다. 디자인은 최종 제품 gate로 유지한다.

## D-014 Rust-first 정본

신규 V2 실행 코드는 Rust를 정본으로 사용한다. 초기 Core MVP는 하나의 Rust 바이너리와 모듈
구조로 유지하며 기존 Python 레거시를 수정하거나 재작성하지 않는다.

## D-015 Probe 경로 단일화

`v2/src/probe.rs`의 Rust Probe만 V2의 운영 Probe 경로로 사용한다. 기존
`v2/probes/probe_models.py`는 Rust 결정론적 동등성 테스트가 통과할 때까지 보존하는
historical reference다. 동등성 확인 전에는 두 경로를 동시에 운영하지 않고 Python Probe를
삭제·이동하지 않는다.

## D-016 Provider와 PWA Gate

외부 Provider, Telegram, Worktree 자동화, Memory, 복수 병렬 Run과 PWA는 Rust CLI + SQLite
Core 계약이 안정화된 뒤 별도 Gate로 연다. PWA의 화면 결정은 API 계약 안정화 이후로 미룬다.

## D-017 DB 경계

기존 Python 레거시와 V2는 SQLite를 포함한 DB를 공유하지 않는다. V2 원장은 V2 전용 SQLite와
Event Ledger로만 유지한다.

## D-018 Council 합의 계약

Council 의견은 구조화 JSON과 evidence reference로 비교한다. Elvin과 Levi의 verdict, 핵심
scope, acceptance, approval trigger 또는 고위험 risk가 다르면 material disagreement이며
Hange를 호출한다. 실질적으로 같고 low confidence가 아니면 Hange 호출을 생략한다.

## D-019 저장 데이터 경계

raw reasoning, 모델 응답 원문, raw HTTP header와 비밀값은 저장하지 않는다. 검증된 구조화
결과, concise rationale, evidence reference, hash와 오류 분류만 보존한다.

## D-020 확장 구조의 시점

`v2/app`, `v2/migrations`, `v2/tests`, `v2/ops`는 최종 확장 후보 경로다. 이번 단계에서는
Gate A의 최소 Rust CLI, SQLite 원장과 결정론적 단위 테스트까지만 생성한다. PostgreSQL, Redis, pgvector, Hermes,
Pickle, 대규모 Plugin, 분산 Scheduler와 별도 Worker는 구현하지 않는다.

## D-021 Gate A Core MVP

Gate A의 실행 정본은 `v2/src`의 Rust CLI와 SQLite 원장이다. Core MVP는 Project, Goal Version,
Employee, Task, Council fixture, Run, Artifact, Review와 append-only Events를 제공한다. 실제
Provider와 외부 채널은 호출하지 않으며 Council의 Elvin·Levi·Hange는 결정론적 fixture adapter다.
`ready_for_human_merge`까지만 기록하고 main 자동 병합은 차단한다.

## D-022 Gate B-0 Provider Adapter 경계

Provider 계약은 `v2/src/providers/`의 `ModelProvider` trait와 공통 request·response·error·readiness
타입으로 고정한다. Codex와 InferHub adapter는 실제 호출 경계를 가지지만 Core Council은
deterministic fixture만 자동 실행한다. readiness는 외부 요청 없이 설정 누락을 BLOCKED로 반환하고,
requested model과 observed model이 다르면 drift를 기록한다. 모델 자동 fallback은 금지한다.

## D-023 Elvin GPT-6.1 Sol 고정 및 App-Server Adapter 분리

Elvin의 모델 계약은 `provider_id = openai-codex`, `requested_model_id = gpt-6.1-sol`, `required = true`,
`fallback = none`으로 고정한다. `gpt-6.1-sol`을 다른 GPT 모델이나 DeepSeek·Kimi로 대체하지 않으며,
fixture를 실제 Elvin 성공으로 기록하지 않는다. `gpt-6.1-sol`에 접근할 수 없으면 Elvin은 `BLOCKED`로
유지하고 실제 3자 Council은 실행하지 않는다.

Codex 연결은 기존 `CodexExecAdapter` (`v2/src/providers/codex.rs`)를 유지한 채 별도의
`CodexAppServerAdapter` (`v2/src/providers/codex_app_server.rs`)로 분리한다. app-server의
`model/list` 조회만으로 `READY`로 판정하지 않으며, 실제 `gpt-6.1-sol` inference 1회 성공 후에만
`READY`로 전환한다. OAuth 토큰은 공식 인증 경로 또는 사용자 명시 주입 외에 앱 내부 파일에서
추출하지 않으며 로그·DB·Git에 기록하지 않는다.

## D-024 Elvin 인증·과금 경로 분리 (A/B/C)

Elvin(`gpt-6.1-sol`) 연결 경로는 인증·카탈로그·과금 경로가 서로 다른 세 경로를 명확히 분리한다.

| 구분 | A. Codex 앱 ChatGPT 로그인 경로 | B. Codex CLI ChatGPT 로그인 경로 | C. OpenAI API Key 경로 (별도 옵션) |
|---|---|---|---|
| `provider_id` | `openai-codex` | `openai-codex` | `openai-api` (또는 API 키 전용 프로파일) |
| `authentication mode` | ChatGPT OAuth 세션 (`%USERPROFILE%\.codex`) | ChatGPT OAuth 세션 (`codex login`, `%USERPROFILE%\.codex`) | 사용자 명시 주입 `OPENAI_API_KEY` / `CODEX_API_KEY` |
| `model catalog` | `%USERPROFILE%\.codex\models_cache.json` (`0.171.0`, `gpt-6.1-sol` 포함) | CLI 버전에 종속 (`0.153.4` 미지원 / 최신 공식 npm `0.172.0`, 앱 번들 `0.171.0`) | OpenAI Platform API 카탈로그 (`supported_in_api: true`) |
| `model entitlement` | 앱 번들 `codex.exe` (`0.171.0-alpha.13.2`)에서 `gpt-6.1-sol` 실제 inference 성공 확인 | 구버전 `0.153.4`는 400 `model_not_in_accessible_catalog` 거부; 최신 CLI 갱신 필요 | OpenAI API 계정·조직 권한에 종속 (미검증) |
| `billing path` | ChatGPT 구독 한도 | ChatGPT 구독 한도 | OpenAI API 종량 과금 (사용자 비용 결정 전 미설정·미호출) |
| `V2 Adapter` | `CodexExecAdapter` (최신 공식 CLI 경로 지정) / `CodexAppServerAdapter` (현재 `BLOCKED`) | `CodexExecAdapter` (`v2/src/providers/codex.rs`) | 별도 옵션 (사용자 승인 전 미연결) |

`CodexAppServerAdapter`는 구현만 존재하며 실제 app-server inference가 검증되지 않았으므로
readiness `BLOCKED`/`experimental`, fallback 없음 상태를 유지한다. OpenAI API Key 경로(C)는
사용자가 직접 API key와 비용 경로를 결정하기 전까지 설정하거나 외부 호출하지 않는다.

**현재 검증된 실행 경로 (Gate B-1 완료 기준)**:
- `V2_CODEX_COMMAND=C:\Program Files\WindowsApps\OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0\app\resources\codex.exe` (`codex-cli 0.171.0-alpha.13.2`), `V2_CODEX_MODEL_ID=gpt-6.1-sol` 조합으로 `provider readiness --only codex` (`ready`) 및 `probe --only codex` (`SUCCEEDED`) 통과를 확인했다.
- 앱 업데이트 시 WindowsApps 버전 폴더명이 변경될 수 있으므로 Rust 소스에 경로를 하드코딩하지 않고 환경 변수로만 주입한다.
- npm CLI `0.153.4`는 사용 중단하며, npm `0.172.0` 전환은 별도 직접 검증 후 결정한다.

## D-025 Gate B-2.1 · Gate C 실행 모드 분리, Timeout 계층, SQLite 감사/스냅샷 테이블 확장

Gate B-2.1 live regression 및 Gate C 최소 단일 Worker Run 구현 과정에서 다음 계약을 확정한다.

1. **실행 모드 분리 (`ExecutionMode`)**:
   - `CouncilReview`: 항상 빈 임시 디렉터리(`--cd <empty_temp_dir>`) + `--sandbox read-only` + `--skip-git-repo-check` + 제한된 `CouncilContextPacket`만 사용한다. `metadata["working_dir"]`가 전달되더라도 무시한다.
   - `WorkerExecution`: 실제 repository/worktree에 접근할 수 있는 유일한 모드다. 격리된 Git Worktree 경로(`--cd <worktree_path>`) + `--sandbox workspace-write`를 바인딩한다.
2. **Provider별 Timeout 계층 (`TimeoutPolicy`)**:
   - 우선순위: `Run override > Project override > Employee/Provider profile 기본값 > 전역 기본값(60초)`.
   - Profile 기본값: `openai-codex / gpt-6.1-sol = 90초`, `inferhub / deepseek-v4.1-flash = 60초`, `inferhub / kimi-k3.1-pro = 120초`.
   - Hange(`kimi-k3.1-pro`)의 `180초` override는 실행 옵션으로 설정 가능하지만 기본값은 `120초`로 유지한다. 자동 retry와 자동 fallback은 금지한다.
3. **SQLite 스키마 확장 (Gate A 10테이블 기준선 이후)**:
   - `ARCHITECTURE.md` §2의 "감사·worktree 테이블은 후속 단계에서 추가" 원칙에 따라, Gate B-2.1에서 `council_provider_attempts`(Provider 호출 시도/timeout/blocked 감사), Gate C에서 `assignment_snapshots`(배정 시점 직원 기본 모델과 Run 실행 시점 모델 스냅샷)을 추가했다.
   - 기존 10개 Core MVP 테이블과 `ready_for_human_merge` / `approval_pending` 병합 차단 규칙은 그대로 유지한다.

## D-026 Gate D~F (Phase 3~5) 모듈 경계 및 무의존성 로컬 API·조사병단 PWA

1. **도메인 모듈 분리**: `core.rs` 비대화를 막기 위해 Phase 3(`isolation.rs`), Phase 4(`channels.rs`, `memory.rs`, `recovery.rs`), Phase 5(`server.rs`, `v2/assets/**`)를 독립 모듈로 분리하고, 모든 상태 변경은 단일 SQLite 원장과 append-only `events`를 공유한다.
2. **오프라인 `--locked` 유지**: Phase 5 인증 로컬 HTTP API(`server.rs`)는 외부 HTTP 프레임워크 크레이트를 추가하지 않고 표준 라이브러리 `std::net::TcpListener`로 구현하여 `Cargo.lock`을 변경하지 않는다. PWA 자산(`v2/assets/**`)은 `include_str!`로 단일 바이너리에 내장한다.
3. **승인 게이트 일관성**: `merge_queue`의 `main` 병합과 `telegram_outbox`의 외부 발송은 모두 `approval_pending`으로 시작하며, 명시적 승인 없이 실행되지 않는다. Memory는 비밀값 감지 시 저장하지 않고 `ask_user`를 반환한다.


