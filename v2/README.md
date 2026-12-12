# V2 실행 코어

V2의 구현 정본은 `v2/` 디렉터리의 문서와 Rust 코드다. 루트 `CODE_AUDIT.md`와
`V2_ARCHITECTURE_PROPOSAL.md`는 역사적 참고 자료이며 V2 계약을 덮어쓰지 않는다.

- 신규 V2 실행 코드는 Rust-first로 시작한다.
- 단일 사용자·단일 PC의 SQLite-first 모듈형 모놀리스다.
- 상태 변경은 하나의 append-only Event Ledger로 남기고 명령은 하나의 Gateway를 통과한다.
- Provider adapter 자체는 최소 계약만 구현하며 모델 ID를 바꾸지 않는다. 다른 프로바이더로의 전환은 adapter가 아니라 코어의 정해진 경로(자가 수정 소진 뒤 1회 전환, 독립 검수 후보 순차 전환)에서만 일어난다.
- 구 V1 구조(`apps/`, `hq/`, `state/`)는 삭제됐고 V2는 그 코드·DB를 쓰지 않는다.

## 현재 상태 (2026-12-13)

Phase 0~5(Gate A~F)를 모두 마쳤고(`PROGRESS.md` "Gate 이력"), 운영 서버(`127.0.0.1:8787`의 인증 API + 조사병단 지휘소 PWA), 텔레그램 봇, 자동 진행(autopilot), 정기 루틴 스케줄러가 가동 중이다.

지금 기본 흐름은 **100% 엘빈 단일 오케스트레이터**다(D-043~D-048).

1. 대표가 지휘소 화면이나 텔레그램에서 엘빈에게 일을 맡긴다.
2. 코딩 전 3인 원탁회의와 사전 MoA 자문은 코드에서 완전히 제거되었다(D-048). 엘빈이 단독 승인과 작업 도면(`blueprint.rs`)을 준비하면 역할별 전문 직원의 워커가 격리된 git worktree에서 바로 코딩한다.
3. 코어가 결과를 기계로 검증한다(게이트 기본 `tests`: 컴파일과 테스트). 테스트·검사 약화(D-031)와 실제 변경분의 민감 영역 5종(D-045/D-047)을 스캔하고, 작성 모델과 계열이 다른 모델이 독립 검수한다.
4. 통과하면 대표의 상시 승인으로 기준 브랜치에 자동 합병한다(D-047). 충돌·합병 후 게이트 실패, 검수 미통과·테스트 약화만 멈추고 대표 확인을 기다린다. 변경분 민감 영역은 3줄 영수증에 참고 안내로 기록하며 합병을 막지 않는다. 원격 push는 자동으로 하지 않는다.

유지하는 마스터 킬스위치 4개(`V2_AUTOPILOT`, `V2_INDEPENDENT_REVIEW`, `V2_AUTO_MERGE`, `V2_FAST_NO_GATE`)와 운영 파라미터 정본은 `ops/load-v2-env.ps1`과 `DECISIONS.md` D-048을 본다. 진행 현황은 `PROGRESS.md`, 작업 방식 층은 `WORKCRAFT_LAYER.md`를 본다.

실행과 검증(`v2/`에서):

```text
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run -- --db-path v2-core.sqlite3 serve --bind 127.0.0.1:8787
```

운영은 `ops/load-v2-env.ps1`로 환경변수를 읽은 뒤 `bin/v2-core.exe`를 Windows 예약 작업(`V2-ScoutHQ-Server`, `V2-ScoutHQ-Telegram`)으로 띄운다. 운영 exe 교체·서버 재시작·운영 원장 쓰기는 대표 승인 뒤에만 한다.

아래 "범위", "Gate A CLI", "Gate B-0 Provider Adapter", "Rust Probe 실행", "Gate A 경계", "Gate B-0 경계" 절은 각 Gate를 만들 때의 기록이다. 그 안의 "현재", "후속 Gate", "main 자동 병합 차단", "자동 retry·fallback 없음", 원탁 모델 고정값(`gpt-6.1-sol` 등)은 당시 기준이고 지금 동작이 아니다.

## 범위 (Core MVP 당시 기록)

V2는 먼저 로컬 CLI와 SQLite 원장으로 최소 업무 흐름을 검증한다. Core MVP와 전체 제품 구조를 구분한다.

Core MVP에는 다음만 포함한다.

- Project와 Goal Version
- Task와 Run의 분리
- 승인 정책 4상태
- deterministic fixture Council과 Elvin 최종 결정
- Artifact와 Review
- 관계형 상태 테이블과 append-only Events
- Goal Version 변경과 미착수 Task 재계획
- 직원 모델 Snapshot과 parent Run 연결
- main 자동 병합 차단

Telegram, 실제 Provider 업무 실행, Worktree 생성, Handover, Memory, 복수 병렬 Run과 PWA는
후속 Gate다. 최종 제품의 조사병단 디자인은 필수 요구사항이며 Core MVP에서 미루더라도 삭제하지
않는다. PWA 화면은 API 계약이 안정화된 뒤 별도 결정한다.

## Gate A CLI

`v2/`에서 SQLite 원장과 결정론적 fixture 흐름을 실행한다.

```text
cargo run -- --db-path v2-core.sqlite3 project init --project-id demo-project --name "V2 Demo"
cargo run -- --db-path v2-core.sqlite3 project show --project-id demo-project
cargo run -- --db-path v2-core.sqlite3 goal show --project-id demo-project
cargo run -- --db-path v2-core.sqlite3 goal revise --project-id demo-project --change-type superseding --objective "개정 목표"
cargo run -- --db-path v2-core.sqlite3 task create --project-id demo-project --title "fixture 작업"
cargo run -- --db-path v2-core.sqlite3 council run --task-id <task-id> --mode agree
cargo run -- --db-path v2-core.sqlite3 run create --task-id <task-id> --employee-id unassigned-dev
cargo run -- --db-path v2-core.sqlite3 artifact create --run-id <run-id>
cargo run -- --db-path v2-core.sqlite3 review create --run-id <run-id> --artifact-id <artifact-id> --verdict pass
cargo run -- --db-path v2-core.sqlite3 events list
cargo run -- --db-path v2-core.sqlite3 demo
```

`demo`는 Project, Goal v1, 직원 seed, Task, agree·disagree Council, Run, Artifact, Review,
Goal v2와 Event 목록을 한 번에 검증한다. Council은 실제 모델을 호출하지 않으며, `agree`에서는
Hange를 호출하지 않고 `disagree`에서는 한 라운드의 Hange fixture와 Elvin 최종 결정을 기록한다.
SQLite 원장은 `foreign_keys=ON`, WAL, busy timeout을 사용하고 상태 변경과 Event append를 같은
트랜잭션에서 처리한다.

## Gate B-0 Provider Adapter

공통 `ModelProvider` trait와 `ModelRequest`, `ModelResponse`, `ProviderError`, `Readiness` 계약을
`src/providers/`에 둔다. Codex는 `CodexExecAdapter`(`codex exec` subprocess)와 별도
`CodexAppServerAdapter`(`codex app-server` JSON-RPC)로 분리하며, DeepSeek와 Kimi는 공통
InferHub reqwest adapter로 구현한다. Elvin은 `openai-codex` / `gpt-6.1-sol` 고정(`fallback=none`)이며,
app-server `model/list`만으로는 `READY`로 판정하지 않고 실제 `gpt-6.1-sol` inference 성공 시에만
`READY`로 전환한다. Elvin이 `BLOCKED`인 동안 실제 3자 Council은 실행하지 않고 기존 deterministic
fixture 경로만 유지한다. Usage는 `prompt_tokens`, `completion_tokens`, `reasoning_tokens`, `total_tokens`,
`unattributed_tokens`를 보존한다. Provider가 제공한 `total_tokens`는 절대 덮어쓰지 않으며,
`reasoning_tokens`는 `completion_tokens`의 하위 구성일 수 있으므로
`prompt_tokens + completion_tokens + reasoning_tokens`를 단순 합산해 `total_tokens`를 만들지 않는다.
raw Provider 응답 전체, raw reasoning, API key, OAuth token, Authorization header는 저장하지 않는다.

Provider별 timeout은 단일 고정 전역값(20초)을 사용하지 않고 다음 우선순위로 결정한다.

1. Run override (`V2_RUN_TIMEOUT_SECONDS`, `V2_COUNCIL_TIMEOUT_SECONDS`, `V2_PROBE_TIMEOUT_SECONDS`)
2. Project override (`V2_PROJECT_TIMEOUT_SECONDS`)
3. Employee/Provider profile 기본값 (초기 설정 가능 기본값: `openai-codex` / `gpt-6.1-sol` 90초, `inferhub` / `deepseek-v4.1-flash` 60초, `inferhub` / `kimi-k3.1-pro` 120초)
4. 전역 기본값 (`V2_GLOBAL_TIMEOUT_SECONDS`, 초기 60초)

timeout 발생 시 자동 retry나 모델 fallback 없이 `blocked`/`failed`로 기록한다.

Gate B-2.1 Council 의견 비교는 임베딩이나 추가 모델 없이 결정론적 구조화 JSON 비교만 사용한다.
구조화 필드는 `decision`(enum), `scope.include`/`scope.exclude`(정렬·공백·대소문자 정규화),
`risks[].code`/`severity`/`statement`(`code`·`severity` 중심, 한쪽만 있는 `high`/`critical` 위험은 불일치),
`acceptance[].id`/`condition`(`id`와 정규화된 `condition` 중심), `confidence`로 고정한다.

readiness는 설정과 고정 model ID만 확인하며 외부 요청을 보내지 않는다. readiness와 Probe는
공통 provider ID(`openai-codex`, `inferhub`)와 공통 결과 필드(`provider_id`, `requested_model_id`,
`observed_model_id`, `status`, `error_type`)를 사용한다.

- Codex(`openai-codex`)는 환경 변수가 누락되어도 목표 모델 `requested_model_id=gpt-6.1-sol`,
  `status=blocked`, `error_type=missing_configuration`으로 보고한다.
- Codex 경로는 ChatGPT 구독 경로(A: Codex 앱 번들 `codex.exe` `0.171.0+`, B: npm Codex CLI
  최신 `0.172.0` 이상 — 구버전 `0.153.4`는 사용 중단)와 별도 종량 과금 옵션(C: OpenAI
  API Key 경로)을 구분한다(상세 표는 `DECISIONS.md` D-024 참조). `CodexAppServerAdapter`는 실제
  app-server inference 검증 전까지 `BLOCKED`/`experimental` 상태를 유지하며, OpenAI API Key
  경로(C)는 사용자의 명시적 비용·키 결정 전까지 설정하거나 호출하지 않는다.
- **현재 검증된 Codex 실행 경로 (임시 canonical 경로, Rust 코드 하드코딩 금지)**:
  - `V2_CODEX_COMMAND=C:\Program Files\WindowsApps\OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0\app\resources\codex.exe` (`codex-cli 0.171.0-alpha.13.2`)
  - `V2_CODEX_MODEL_ID=gpt-6.1-sol`
  - WindowsApps 버전 폴더명은 앱 업데이트 시 바뀔 수 있으므로 Rust 소스에 경로를 하드코딩하지 않고
    반드시 환경 변수 `V2_CODEX_COMMAND`로 주입한다. npm CLI `0.153.4`는 더 이상 사용하지 않으며,
    npm `0.172.0` 전환은 별도 직접 검증 후 결정한다.
- InferHub(`inferhub`) URL 조합은 **규칙 B**를 사용한다:
  `V2_INFERHUB_BASE_URL=https://api.inferhub.dev/v1` (또는 `INFERHUB_BASE_URL`)을 기준으로
  코드가 `/chat/completions`만 붙이며, 끝 슬래시나 이미 `/chat/completions`로 끝나는 URL을
  정규화해 중복 `/v1`이나 중복 `/chat/completions`를 만들지 않는다.
- 설정 우선순위는 base URL이 `V2_INFERHUB_BASE_URL` 다음 `INFERHUB_BASE_URL`이고, API key가
  `V2_INFERHUB_API_KEY` 다음 `INFERHUB_API_KEY` 다음 `DSH_INFERHUB_API_KEY`다. DeepSeek와 Kimi
  model ID는 각각 `V2_INFERHUB_DEEPSEEK_MODEL_ID`, `V2_INFERHUB_KIMI_MODEL_ID`만 사용한다.
- 환경 변수 누락(`missing_configuration`)과 모델 ID 미확인(`unconfirmed_model_id`)을 구분한다.
  모델 ID는 절대 자동 변경하지 않으며(`combo/kimi-3-1-pro`를 `kimi-k3.1-pro`로 자동 치환하지 않음),
  불일치·미지원 ID는 `BLOCKED` 또는 `model_not_found`로 보고한다.

```text
cargo run -- provider readiness --only all
cargo run -- provider readiness --only codex
cargo run -- provider readiness --only deepseek
cargo run -- provider readiness --only kimi
```

실제 completion은 명시적인 adapter 호출 경계에서만 수행한다. 모델 ID가 다르면 drift 상태로
기록하고 다른 모델로 fallback하지 않는다. 기존 `src/probe.rs`의 curl 경로는 Probe 진단용으로
유지하며 실제 Provider Adapter와 섞지 않는다.

## 정본 문서 순서

1. `PRODUCT_REQUIREMENTS.md`
2. `ARCHITECTURE.md`
3. `TASK_LIFECYCLE.md`
4. `PROJECT_ONBOARDING.md`
5. `ASSIGNMENT_HANDOVER.md`
6. `COUNCIL_PROTOCOL.md`
7. `GOAL_ENGINE.md`
8. `MEMORY_DESIGN.md`
9. `TOOLS_POLICY.md`
10. `MVP_ACCEPTANCE_TESTS.md`
11. `DESIGN_REQUIREMENTS.md`
12. `ROADMAP.md`
13. `DECISIONS.md`

## Rust Probe 실행

`v2/`에서 다음 명령을 실행한다. 현재 개발·검증 툴체인은 `rustc 1.100.1` / `cargo 1.100.1`이다.

```text
cargo run -- probe --only all
cargo run -- probe --only all --strict-exit
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

실제 자격 증명이나 모델 연결 환경이 없으면 결정론적 fixture 테스트만 실행하고 실제 Provider 상태는
`BLOCKED`로 보고한다. `--strict-exit`에서는 `BLOCKED`를 포함한 모든 비성공 결과가 non-zero
종료를 만든다. Probe는 모델 ID를 다른 ID로 자동 변경하지 않는다.

`v2/src/probe.rs`의 Rust Probe가 V2의 정본 진단 경로다. Gate B-0 Provider Adapter는
`v2/src/providers/`에 별도 구현한다. 기존
`v2/probes/probe_models.py`는 Rust Probe의 결정론적 동등성 테스트가 통과할 때까지 historical
reference로 보존한다. 두 Probe를 동시에 운영 경로로 사용하지 않으며, 동등성 확인 전에는 Python
Probe를 삭제·이동·수정하지 않는다.

결과는 정규화한 JSONL만 출력한다. 모델 응답 원문, raw HTTP header, 내부 reasoning, API 키와
토큰은 출력하거나 저장하지 않는다. Codex child process에는 Probe와 Adapter가 공유하는 명시된
환경 allowlist(`PATH`, `HOME`, `USERPROFILE`, `CODEX_HOME`, `APPDATA`, `LOCALAPPDATA`,
`TEMP`, `TMP`, `SystemRoot`, `ComSpec`, `OPENAI_API_KEY`, `CODEX_API_KEY`)만 전달한다.
`OPENAI_API_KEY`와 `CODEX_API_KEY`는 로컬 Codex 세션 파일이 없을 때 Codex CLI 인증에 필요하므로
allowlist에 포함하되, InferHub 키나 임의의 프로세스 환경 변수는 전달하지 않으며 전달된 키는 로그에
노출하지 않는다. InferHub `curl` Probe child process에는 API 키 환경 변수를 제외한 최소 OS allowlist만
전달한다. InferHub의 DeepSeek·Kimi exact model ID가 provider catalog에서 확인되지 않으면 해당 결과는
`BLOCKED`다. `combo/ds1017`은 DeepSeek 4.1 Flash로 사용하지 않는다.

## Gate A 경계

Gate A는 Rust CLI, SQLite 원장, fixture Council, Goal Version, Task·Run, Artifact·Review,
append-only Events와 main 병합 차단까지 포함한다. 실제 Codex·DeepSeek·Kimi 연결, Telegram, PWA,
Tauri, Worktree 자동 생성, Memory, 병렬 실행, PostgreSQL, Redis, pgvector, Hermes와 운영 배포는
후속 Gate다. 기존 감사 보고서의 `v2/app`, `v2/migrations`, `v2/tests`, `v2/ops`는 최종 확장안으로만
기록하며 현재 생성하지 않는다.

## Gate B-0 경계

이번 Gate는 Provider 계약, 설정 alias, readiness, Codex subprocess와 InferHub HTTP adapter,
결정론적 fake transport 테스트까지만 포함한다. Core Council 자동 Provider 호출, Telegram, PWA,
Worktree, Memory, 병렬 Worker와 실제 사용자 프로젝트 실행은 후속 Gate에서 다룬다.
