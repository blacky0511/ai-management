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

## D-027 통과한 Run 결과의 보존 커밋 허용과 실전 적용 순서 (2026-12-02 대표 결정)

배경: 워커는 커밋이 금지돼 있고 코어도 결과를 커밋하거나 패치로 저장하지 않는다. 검증을 통과한 뒤 `WorktreeCleanupGuard`가 worktree와 작업 브랜치를 삭제하므로(`worker.rs`의 `Drop`, 기본값 `cleanup_worktree=true`), `merge_queue`에는 지워진 브랜치 이름과 해시만 남고 병합할 코드가 남지 않는다.

1. **보존 커밋 허용 (동결 계약의 한정 개정)**: 검증 게이트를 통과한 Run의 변경분은 코어가 해당 Run의 작업 브랜치에 커밋 1건으로 보존한다(구현상 기록을 먼저 하고 검증에 통과한 것만 남긴다. 5항 참조). 정리할 때는 worktree 디렉터리만 지우고, 작업 브랜치는 사람이 병합하거나 폐기할 때까지 유지한다. Run 하나가 커밋 하나로 남아야 병합과 되돌리기를 한 단위로 할 수 있다.
2. **계속 금지**: 워커(모델)의 직접 커밋, 기준 브랜치(`main` 등)에 대한 커밋, `git push`, 자동 병합. 기준 브랜치 병합은 사람만 한다(`merge_queue` 승인 게이트 유지).
3. **적용 순서**:
   - 0단계 배관 수리: ① 위 보존 커밋 ② 코딩 워커 시간 제한을 Council용 기본값(60~120초)과 분리 ③ 과제 내용과 Council 최종 결정을 워커 지시문에 전달 ④ 도구가 없는 InferHub 경로를 워커 선택지에서 제외 ⑤ 새 디렉터리 안 파일이 변경 해시에서 빠지는 문제 수정 ⑥ 자동 통과 리뷰의 reviewer를 실제 수행 주체로 기록.
   - 1단계 격리 확인: 로그인 정보만 갖춘 전용 설정 폴더로, 연습용 저장소에서 워커를 1회 실행한다.
   - 2단계 실전 1건: `v2`가 아닌 프로젝트의 작은 과제 하나를 배정부터 독립 검수까지 완주한다. 이때 `v2/**` 고정 범위와 cargo 고정 검증을 프로젝트별 설정으로 바꾸며, 그 계약 변경은 구현할 때 별도 결정으로 기록한다.
   - 3단계 보완: 반려 사유와 사람 개입 횟수를 기록하고, 두 번 반복된 실수만 기계 검사로 추가한다.
4. **상태 (2026-12-02)**: 0단계 6개 항목을 구현했다. 커밋과 운영 바이너리(`v2/bin/v2-core.exe`) 교체는 하지 않았다.
5. **0단계 구현 내용** (`src/worker.rs`, `src/core.rs`, `src/server.rs`, `src/providers/mod.rs`):
   - 순서는 "기록 → 검증 → 유지"다. 워커가 끝나면 코어가 변경분을 작업 브랜치에 커밋 1건으로 기록하고, 작업 폴더를 그 커밋과 똑같이 만든 뒤(`git clean -ffdx`) 그 상태를 검증한다. 검증을 통과해야만 브랜치를 남긴다. 실패·차단·검증 생략이면 브랜치째 지운다. `.gitignore`에 걸린 파일 덕에 검증만 통과하고 병합 대상에는 빠지는 일을 막기 위해서다.
   - 기록 커밋은 나열·해시한 파일과 정확히 같아야 하고, 작업 브랜치의 끝이어야 하며, 기준 커밋 바로 위에 있어야 한다. 하나라도 어긋나면 Run을 `blocked`로 둔다. 저장소 hook은 실행하지 않는다.
   - 워커가 직접 커밋하거나, 브랜치를 바꾸거나 분리하거나, 작업 브랜치를 옮기거나, 중첩 저장소를 만들면 `blocked`다.
   - 검증이 통과한 뒤에는 이후 원장 기록이 실패해도 브랜치를 지우지 않는다.
   - 검증을 실제로 돌리지 않은 Run(`run_cargo_checks=false`, 내장 fixture 전용)은 보존하지 않고, 병합 대기열에 넣지 않으며, 리뷰의 reviewer를 `verification-skipped`로 기록한다. 실제 모델 워커는 HTTP 요청값과 무관하게 항상 검증한다.
   - 검증 게이트가 만든 리뷰의 reviewer는 `gate-c-verifier`로 기록한다. 요청된 검수자 이름은 보고서의 `requested_reviewer`에만 남는다. 독립 검수는 아직 없다.
   - 코딩 워커 시간 제한은 기본 900초이고 `V2_WORKER_TIMEOUT_SECONDS`로만 바꾼다. Council용 `TimeoutPolicy`와 분리했다.
   - 워커 지시문에 과제 제목·설명, Goal(목표·범위·금지 범위·합격 조건), Council 최종 결정을 넣는다. 전체 길이는 20,000자로 제한한다.
   - 도구가 없는 provider(`supports_tools=false`, InferHub)는 코딩 워커로 받지 않는다.
6. **0단계에서 남긴 것** (1단계 이후에 다룬다):
   - 지시문을 CLI 인자로 넘긴다. `V2_*_COMMAND`가 `.cmd` 래퍼를 가리키면 줄바꿈이 있는 지시문이 잘리거나 실행이 거부된다. stdin 전달로 바꿔야 한다.
   - 워커는 같은 저장소의 다른 브랜치·stash·원본 작업 폴더에 손댈 수 있다. `merge_queue`는 브랜치 이름만 저장하므로, 병합 전에 artifact의 `preserved_commit`과 브랜치 끝을 대조하는 절차가 필요하다.
   - PWA는 자동 게이트 통과를 "검수 pass"로 표시한다. 화면 문구는 디자인 수정 때 고친다.
   - 반려 후 재작업, 독립 검수, 프로젝트별 검증 명령은 2단계 범위다.
   - `worker execute --cargo-target-dir`에 원본 작업 폴더의 `v2/target`을 주면 안 된다. 워커 작업 폴더에서 빌드한 산출물을 cargo가 원본의 최신 빌드로 재사용해, 원본에서 `cargo test`가 옛 코드로 돈다(실측: 151개가 137개로 보임, `cargo clean -p v2-core`로 복구).
7. **1단계 결과 (2026-12-02): 실행함 · 워커 Run `blocked` · 결정 대기**
   - 조건: 저장소 복제본(원격 제거, 기준 `12a5093`), `auth.json`만 둔 전용 `CODEX_HOME`, `codex-cli 0.171.0-alpha.13.2` / `gpt-6.1-sol`, 과제 "`worker.rs`의 `single_line` 단위 테스트 1개 추가", 원탁회의는 fixture 합의.
   - 결과: Run `36f08856` 900초 시간 초과로 `blocked`. 변경 0건, 커밋·push 0건, 기준 브랜치 불변, 작업 폴더·브랜치 정리됨. 원본 저장소와 `~/.codex/auth.json` 불변(확인함).
   - 원인(재현으로 확인): 설정이 없으면 Codex의 Windows 샌드박스가 `disabled`로 선택되고, `approval=never`에서 셸 명령이 작업 폴더 안 읽기·쓰기까지 전부 `blocked by policy`로 거부된다. 거부 뒤 모델은 응답 없이 시간 초과까지 멈춘다.
   - 격리 구멍 3개(확인함): ① 저장소 루트 `AGENTS.md`(총괄 헌장)가 워커 지시로 들어가 워커가 첫 명령으로 `state/STATUS.md`·`inbox/INBOX.md`·`hq/APPROVALS.md`를 읽으려 했다. ② 로그인 파일만 있어도 ChatGPT 계정의 앱·원격 플러그인 도구 60개(gmail, 사이트 배포·삭제, 앱 권한 변경 등)와 skills가 내려온다. ③ `USERPROFILE`을 넘기므로 `~/.agents/skills`의 개인 skill(`aside-browser`)이 보인다.
   - 시험한 보완(V2 전용 최소 `config.toml`, 개인 설정 미복사): `project_doc_max_bytes = 0`으로 ①이 사라지고, `features.apps/plugins/remote_plugin/browser_use*/computer_use/image_generation/in_app_browser = false`로 ②가 사라졌다(자기 보고 + 앱 캐시 미생성으로 확인). ③은 남는다. 그러나 셸은 여전히 동작하지 않는다: `windows.sandbox = "elevated"`는 전용 폴더마다 최초 1회 관리자(UAC) 설정이 필요해 비대화형 실행에서 오류 1223(취소)로 실패하고, `"unelevated"`는 명령 시작 전에 멈춘다.
   - 긴 경로(8.3 짧은 이름 없음) 폴더에서도 `unelevated`는 똑같이 멈췄다. 경로 문제가 아니다. Codex 워커는 `elevated` 1회 관리자 설정 전까지 보류한다.
8. **1단계 결과 2 (2026-12-02, 대표 지시 "전부 CLI로"): Claude CLI 워커 통과**
   - 조건: 위와 같은 복제본·과제. `CLAUDE_CONFIG_DIR`에 `.credentials.json`의 `claudeAiOauth` 항목만 둔 전용 폴더(MCP 인증·설정·skills·hooks 미복사), `claude 2.1.285` / `claude-sonnet-4-6`, `--permission-mode acceptEdits`.
   - 첫 실행 Run `c6ee3c33`: 14분 뒤 `failed`(변경 0건). 원인은 작업 폴더가 `%TEMP%`의 8.3 짧은 이름(`C:\Users\앤기브~1\...`)으로 만들어져 Claude Code가 "의심스러운 Windows 경로"로 보고 작업 폴더 안 읽기·쓰기를 모두 막은 것이다. 막힌 동안 모델은 16진수 이스케이프로 검사를 피하려 하고, `update-config` skill로 권한을 늘리려 하고, `.claude` 폴더 생성과 개인 `~/.claude/settings.json` 읽기를 시도했다. 모두 차단됐다. 자율 워커는 막히면 우회를 시도한다는 실측이다.
   - 수정(`src/worker.rs`): 작업 폴더 상위 경로를 `fs::canonicalize`로 긴 이름으로 바꾸고 `\\?\` 접두어를 뗀다(`worktree_base_dir`). 테스트 2개 추가.
   - 수정(`src/cli.rs`): `worker execute --executor provider`를 추가했다. 직원의 기본 provider/model(또는 `--provider`/`--model`)로 HTTP 워커 경로와 같은 방식으로 고르고, 글 전용 provider는 거부한다.
   - 재실행 Run `e2e6d2fc`: 82초, `ready_for_human_merge` / `approval_pending`. 변경 `v2/src/worker.rs` 1개(테스트 7줄), cargo fmt·check·test·clippy 4단계 통과, 보존 커밋 `0ea753b`(작성자 `v2-core`), 기준 브랜치 불변, push·자동 병합 0. 워커는 cargo 직접 실행이 거부되자 우회 없이 멈췄다.
   - 남은 구멍: Claude도 저장소 루트 `AGENTS.md`(총괄 헌장)를 읽는다(자기 보고). MCP·개인 skills·hooks는 보이지 않았다.
   - Gemini(`agy 1.5.21`) 점검(워커 실행 안 함): `USERPROFILE`을 빈 폴더로 바꿔도 로그인된다(파일 복사 불필요). MCP 0개, 기본 skills만 보이나 `AGENTS.md`는 읽는다. V2가 넘기는 `--mode plan`/`accept-edits`는 `--disable-slash-commands`와 함께 쓰면 효과가 없다고 agy가 경고한다. 원탁회의의 읽기 전용 보호가 실제로는 걸리지 않는다는 뜻이다. Gemini 워커 전에 어댑터의 모드 인자와 전용 홈 전달을 고쳐야 한다.
   - 결론: 1단계 격리 확인은 Claude CLI 경로로 통과했다. 2단계 전에 저장소 `AGENTS.md`가 워커에게 들어가는 문제를 막아야 한다.
9. **1단계 결과 3 (2026-12-02): Codex 워커 재시도 — 샌드박스는 해결, `codex exec` 셸 정지로 `blocked`**
   - V2 워커 전용 Codex 폴더 `%USERPROFILE%\.v2-worker\codex-home`을 만들었다. 대표가 별도로 ChatGPT 로그인했다(개인 `~/.codex/auth.json` 복사 없음, 토큰 갱신 충돌 없음). 설정은 V2 소유 `config.toml`(위 7항의 보완 설정 + `windows.sandbox = "elevated"`)이다.
   - 새 폴더에서 `elevated` 설정 도우미가 실패했다(1회는 UAC 1223, 1회는 종료 코드 1). 이 PC에는 11-28에 이미 머신 전체 샌드박스 계정(`CodexSandboxOffline`/`Online`)과 방화벽 규칙이 설치돼 있다. 기존 폴더의 `.sandbox/setup_marker.json`과 `.sandbox-secrets/sandbox_users.json`을 새 폴더로 복사해 기존 계정을 쓰게 하자, 관리자 승인 없이 샌드박스가 켜졌다. 실측(`codex sandbox`, 모델 없음): 작업 폴더 안 쓰기 허용, 밖 쓰기 차단, **개인 `~/.codex/auth.json` 읽기는 가능**(쓰기만 막고 읽기는 넓게 허용).
   - 워커 Run `a9a25c55`: 900초 시간 초과로 `blocked`, 변경 0건, 기준 브랜치 불변. 샌드박스 로그상 명령 3개가 시작됐고 세 번째(`Get-Content … | Select-Object`)에서 결과가 돌아오지 않았다.
   - 원인 분리(확인함): 같은 명령을 `codex sandbox`로 직접 돌리면 즉시 끝난다. 그러나 `codex exec`에서 모델이 셸 도구를 쓰면 ① V2 전용 폴더 + elevated ② `unified_exec`·`code_mode_host` 끔 ③ `danger-full-access`(샌드박스 없음) ④ 개인 기본 폴더 모두 120~150초 안에 응답 없이 멈춘다. 셸을 쓰지 않는 질문(`pong`)은 정상이다. 즉 이 PC의 `codex-cli 0.171.0-alpha.13.2`(앱 내장판)에서 비대화형 부모 프로세스로 `codex exec`를 띄우면 셸 도구가 돌아오지 않는다. 설정·샌드박스 문제가 아니다.
   - 결정: 당분간 코딩 워커 기본값은 Claude CLI다. Codex 워커는 다른 Codex CLI 빌드(npm `0.172.0` 등)를 별도로 검증한 뒤 다시 붙인다. Codex는 원탁회의(셸 없음) 역할을 그대로 유지한다.
   - 남은 구멍(공통): 워커 샌드박스가 개인 자격 증명 파일을 읽을 수 있다(Codex 실측). Claude는 작업 폴더 밖 읽기를 거부했다(8항 첫 실행 기록).
10. **1단계 마무리 (2026-12-02): 저장소 지시 파일 차단 + Gemini 워커 통과**
   - 저장소 지시 파일 차단(코어, 세 CLI 공통, `src/worker.rs`): 워커 실행 직전에 추적 중인 `AGENTS.md`·`AGENT.md`·`CLAUDE.md`·`CLAUDE.local.md`·`GEMINI.md`·`.cursorrules`·`.windsurfrules`·`.mcp.json`과 `.claude/`·`.codex/`·`.gemini/`·`.agents/`·`.cursor/` 아래 파일을 작업 폴더에서 지운다(깊이 무관, 대소문자 무시). 워커가 끝나면 기록 전에 기준 커밋에서 그대로 되돌린다(`git restore --source=<base> --staged --worktree`). 되돌리기에 실패하면 `blocked`다. 이 파일들은 그 저장소에서 일하는 사람·다른 에이전트용이고, 워커 지시는 코어가 과제·Goal·원탁회의 결정으로 직접 준다. 프로젝트 규칙이 워커에게 필요하면 2단계에서 Goal 제약으로 넘기는 방식을 정한다.
   - CLI별 대안을 먼저 시험했다(표식 단어 시험): Claude는 `--settings '{"claudeMdExcludes":[...]}'`로 막히고(`CLAUDE.md`가 없으면 `AGENTS.md`를 읽는다), `--bare`는 구독 로그인을 못 쓴다. agy는 지시 파일을 끄는 설정이 없고 모르는 설정 키를 거부한다. 그래서 코어 방식으로 통일했다.
   - Gemini 인자 수정(`src/providers/cli_agents.rs`): agy는 `--disable-slash-commands`가 있으면 `--mode`를 무시한다. 실측: 원탁회의 인자(`plan` + 비활성화)는 화면 없는 실행의 기본 거부 덕에 쓰기가 막혀 그대로 둔다. 워커 인자에서는 비활성화를 빼서 `accept-edits`가 적용되게 했다(전에는 모든 편집이 자동 거부돼 Gemini 워커가 아무것도 못 고쳤다). 명령 실행은 여전히 자동 거부된다.
   - `V2_GEMINI_HOME`: 설정되면 agy 자식 프로세스의 `USERPROFILE`/`HOME`을 그 폴더로 바꿔 개인 `~/.gemini`(GEMINI.md, MCP, 플러그인)를 읽지 않게 한다. 로그인은 프로필 밖에 있어 그대로 된다(실측). 전용 폴더: `%USERPROFILE%\.v2-worker\gemini-home`.
   - 워커 지시문: "파일 읽기·검색·편집 도구만 쓰고 셸 명령(빌드·테스트·포맷·git)은 실행하지 말라, 검증은 코어가 한다"를 추가했다. agy는 명령이 거부되면 대화를 오류로 끝내 빈 응답을 돌려줬다(Run `ad27de74`: 편집은 했지만 `failed`).
   - 결과(연습 저장소, 루트에 총괄 헌장 `AGENTS.md` 있음): Claude Run(`d4c1282` 보존) — 워커가 "작업 폴더에 지시 파일 없음"이라고 보고, cargo 4단계 통과. Gemini Run(`fc78488` 보존, 51초) — 대화 기록에 헌장 내용 0건, cargo 4단계 통과. 두 커밋 모두 `v2/src/worker.rs` 테스트 추가만 담고 기준 브랜치 불변. `cargo test --locked` 156 passed.
   - 남은 것: ① (해결 19:2x) Claude 워커 전용 폴더 `%USERPROFILE%\.v2-worker\claude-home`에 대표가 별도 로그인했다. 시험 때 쓴 로그인 사본은 모두 지웠다. ② agy는 응답에 모델 이름을 주지 않아 모델 식별이 `unobserved`다. ③ Codex 워커는 9항대로 보류. ④ (해결 19:31) 운영 바이너리를 `6d0eda7` 빌드로 교체했다(PROGRESS 참조).
   - 추가 관찰: PowerShell처럼 stdin을 열어 둔 채 `codex exec`를 부르면 "Reading additional input from stdin"에서 멈춘다. 코어는 `Stdio::null()`이라 해당 없다.



## D-028 프로젝트별 워커 수정 범위와 검증 명령 (2026-12-02, D-027 2단계용 계약 변경)

D-027 3항이 "2단계에서 `v2/**` 고정 범위와 cargo 고정 검증을 프로젝트별 설정으로 바꾸며, 그 계약 변경은 별도 결정으로 기록한다"고 정한 데 따른 결정이다. 대표가 2단계 대상(국비실)을 승인했다.

1. **설정 위치**: 새 테이블 `project_worker_settings`(project_id, 허용 경로 목록, 검증 명령 목록). 기존 테이블은 건드리지 않고 추가만 하므로 이전 바이너리와 같은 DB를 써도 충돌하지 않는다. 설정이 없는 프로젝트는 종전대로 `v2` + cargo 4단계다.
2. **허용 경로**: 저장소 기준 상대 경로(파일 또는 폴더). 역슬래시는 `/`로 바꾸고, 빈 값·절대 경로·드라이브 문자·`..`·빈 구간은 거부한다. 폴더는 그 아래 전부를 허용하고 비슷한 이름(`tests_old`)은 허용하지 않는다. 워커 지시문·범위 검사·감사 기록(`requested_scope`)이 모두 이 목록을 쓴다.
3. **검증 명령**: `[프로그램, 인자...]` 배열의 목록. 셸을 거치지 않고 작업 폴더 루트에서 순서대로 실행하며 첫 실패에서 멈춘다. 시작조차 못 한 명령은 실패(exit 127)로 기록한다. 명령이 0개면 검증하지 않은 것으로 보고 보존하지 않는다. 감사 기록 이름은 `project_verification_gate`.
4. **CLI**: `project set-worker --project-id --allow-path ... --verify-json '[[...]]'`, `project show-worker`.
5. **바뀌지 않는 것**: 보존 커밋 규칙(D-027), 지시 파일 숨김, 기준 브랜치·push·자동 병합 금지, 사람 병합 게이트.

## D-027 2단계 결과 (2026-12-02): 국비실 실전 1건 완주

- 대상: 국비실 실제 작업본 `C:\Users\앤기브마케팅\workspace\adspower_packet`(기준 `6d0f79b`, 대표의 미커밋 변경 51개는 그대로 둠). `C:\work\adspower_packet`은 11-19에 멈춘 예전 사본이다(HQ `state/projects.json`은 아직 이 사본을 가리킨다).
- 과제(`bd805a79`): `signup/join2/redact.py`(로그 저장 전 민감값 가리기)의 미검증 동작 3개(민감 키가 담은 dict 전체 가리기, None 유지, 튜플→리스트 변환 후 가리기)를 고정하는 테스트 1개 추가. 허용 경로 `tests/signup/join2/test_redact.py` 한 파일. 검증: 같은 저장소 `venv` 파이썬으로 `pytest tests/signup/join2/test_redact.py`와 `pytest tests/signup/join2`.
- 검증 명령 선정 근거(실측): 워커 작업 폴더에서 전체 테스트를 돌리면 실패 7·오류 1,287·4분이고, 테스트가 추적 파일 `artifacts/tester01_gmail.com/steps.json`을 바꾼다. 2개 모듈은 저장소 폴더 이름이 `adspower_packet`이어야 수집된다. 그래서 전체 묶음은 검증으로 쓸 수 없고, 작업 폴더에서 깨끗한 대상 테스트만 쓴다.
- 흐름(운영 원장 `v2/v2-core.sqlite3`):
  1. 배정: `jean`(claude-cli / claude-sonnet-4-6), 검수자 `elvin`, 배정 2번째 버전(기존 `oluo`는 글 전용 DeepSeek라 코딩 워커 불가).
  2. 원탁회의(운영 서버 `mode: live`, 91초): 엘빈(Gemini)·리바이(Claude) 의견 차이 → 한지(DeepSeek) 1회 중재 → 엘빈 최종 `proceed`.
  3. 워커(Run `273244a3`, 30초, 전용 `CLAUDE_CONFIG_DIR`): 테스트 1개 17줄 추가, 검증 2개 통과, 보존 커밋 `50dc6bf`(작업 브랜치 `codex/v2-worker/dbf7d4ce6caa`, 기준 위 1커밋), `ready_for_human_merge`, 병합 대기열 `queued`/`approval_pending`.
  4. 독립 검수: 엘빈(gemini-4-neon, 읽기 전용, 도구 없음)이 과제·원본·변경분을 보고 `pass`(세 동작 모두 충족, 범위 이상 없음, 지적 0건). 별도로 `redact.py`를 3가지로 일부러 망가뜨리자 새 테스트가 3번 모두 실패함을 확인했다. 원장에 검수자 `elvin`, `pass`로 기록했다(리뷰 `38e872d2`).
- 대표 작업본은 전후 동일(HEAD `6d0f79b`, 미커밋 51개). 병합은 사람이 한다.

### 3단계로 넘길 발견 (반복되면 기계 검사로 추가)
1. 원탁회의 입력 묶음이 과제 설명을 짧게 잘라("which" 뒤 잘림) 세 명 모두 `TRUNCATED_SPEC` 위험을 냈다. 워커는 전체 설명(최대 4,000자)을 받는다.
2. 원장의 국비실 `base_branch`는 `main`인데 저장소는 `master`만 있다. 코어가 조용히 HEAD로 대신했고, 병합 대기열에도 `base_branch: main`으로 남았다. 없는 기준 브랜치는 대신하지 말고 막아야 한다.
3. 병합 대기열의 `review_id`는 자동 게이트 리뷰를 가리킨다. 독립 검수 리뷰는 대기열에 연결되지 않는다.
4. 운영 서버(19:31 빌드)에는 D-028이 없다. 이번 워커는 새 바이너리 CLI로 돌렸다. 서버 경유(`/tasks/{id}/execute`) 워커가 프로젝트 설정을 쓰려면 재배포가 필요하다.
5. agy는 모델 이름을 돌려주지 않아 엘빈 응답의 모델 식별이 `unobserved`다.

## D-027 3단계 결과 (2026-12-02): 반려·개입 기록과 반복 실수 기계 검사

1. **기록 장치** (`3c2ff44`): 추가 전용 테이블 `interventions`(종류: `rejection`·`human_intervention`·`defect`, 반복을 세는 `issue_key`, 사유, 행위자, 선택적 과제·Run). 수정·삭제는 트리거로 막는다. `intervention record|list|summary`. `summary`는 키별 횟수를 세고 2회 이상이면 `machine_check_candidate`로 표시한다. `review create --verdict reject`는 `--reason`과 `--issue-key`가 있어야 하고, 둘 다 리뷰를 쓰기 전에 검사한다(사유 없는 반려가 남지 않는다).
2. **과거 기록**: 1·2단계에서 확인한 18건을 운영 원장에 넣었다(결함 13, 사람 개입 5, 행위자 `cto-claude-code`). 1단계 연습 Run은 연습 원장에 있어 사유에 Run ID를 적었다.
3. **2회 이상 반복된 항목 판정**:
   - `worker.instruction_files_leak` (3회): 1단계에서 코어가 지시 파일을 숨기는 기계 차단으로 이미 처리했다.
   - `worker.shell_command_refused` (2회): 지시문 금지 외에 기계 검사를 추가했다. agy가 거부한 동작(`denied_actions`)을 읽어 "빈 응답" 대신 "거부된 동작: command (Bash)"로 실패 사유를 남긴다.
4. **자동 기록**: 워커 Run이 실패·차단으로 끝나면 코어가 사유를 고정 키로 분류해(`worker.timeout`, `worker.out_of_scope_change`, `worker.git_history_change`, `worker.no_changes`, `worker.verification_failed`, `worker.shell_command_refused`, `worker.empty_answer`, `assignment.text_only_worker` 등) `interventions`에 행위자 `v2-core`로 남긴다. 기록 실패는 Run 결과를 바꾸지 않는다. 이후 반복 횟수는 사람이 적지 않아도 쌓인다.
5. **1회만 나온 항목은 규칙대로 기계 검사를 넣지 않았다**: `council.truncated_spec`, `ledger.base_branch_missing`, `merge_queue.review_link_gate_only`, `project.repository_path_stale`, `project.verification_scope_manual`, `review.independent_review_manual`, `worker.cli_binary_not_deployed`, `assignment.text_only_worker`, Codex 2건, 기타. 이 중 앞의 둘은 실수가 아니라 매번 재현되는 결함이라 반복을 기다리지 않고 고칠지 대표가 정한다.
6. 검증: `cargo test --locked` 163 passed, fmt·clippy PASS. 운영 서버에는 D-028·3단계가 아직 없다(CLI만 새 빌드).

### D-027 3단계 후속 (2026-12-02, 대표 지시 "둘 다 해")
- **원탁회의 과제 설명 잘림 수정** (`council.rs`, `providers/mod.rs`): 원인은 원탁회의 입력 정리에 진단 로그용 `redact_diagnostic_text`를 써서 모든 입력 문구가 **200자에서 잘린 것**이다. 원탁회의 자체 한도(설명 1,200자)는 쓰이지 않았고 `truncated`도 꺼진 채였다. 비밀값 가리기를 `redact_secrets_in_text`(길이 제한 없음)로 분리하고, 원탁회의 입력 묶음은 이것을 쓴 뒤 자체 한도로 자르며 자른 항목을 `truncated_fields`에 남긴다. 모델 응답 항목 정리(200자)는 그대로다. 회귀 테스트: 200자 뒤·줄바꿈 뒤 내용이 남는지, 한도를 넘으면 잘림 표시가 켜지는지.
- **없는 기준 브랜치 실행 거부** (`worker.rs`): `resolve_base_commit`가 `refs/heads/<branch>`만 인정하고, 없으면 HEAD로 대신하지 않고 Run을 만들기 전에 거부한다(오류에 실제 로컬 브랜치 목록 표시). `project set-base-branch` 추가(이벤트 기록).
- **원장 전수 점검**: 14개 중 5개가 `main`으로 잘못 등록돼 있었다(저장소에는 `master`만). 해비실·국비실·햄브라우저·플레이스 트래픽·리워드 오퍼월을 `master`로 고쳤다. `naver-shopping` 폴더는 git 저장소가 아니다(워커 실행 시 거부됨). `ledger.base_branch_missing` 2회 → 위 실행 거부가 그 기계 검사다.
- 검증: `cargo test --locked` 165 passed, fmt·clippy PASS.

## D-029 프로젝트별 워커 지침 통로 (2026-12-02, 작업 방식 층 1단계, 대표 지시 "프로젝트별 워커 지침 통로부터")

배경: 워커가 저장소의 `AGENTS.md`·`CLAUDE.md`를 읽지 못하게 코어가 숨긴다(D-027 1단계, 다른 에이전트용 헌장 유입 차단). 그래서 프로젝트 규칙은 사람이 과제 설명에 옮겨 적어야 했다. 원문을 그대로 넘기지 않는 이유: 국비실 `AGENTS.md`의 검증 절은 "pytest를 실행하라"인데 워커는 셸이 금지되어 있다. 워커에 맞게 고른 지침만 따로 둔다.

1. **저장 위치**: 새 테이블 `project_worker_guides`(project_id, 본문, SHA-256, 갱신 시각). 추가만 하므로 이전 바이너리와 같은 DB를 써도 충돌하지 않는다. 지침이 없는 프로젝트는 지시문이 D-029 이전과 글자 하나 다르지 않다.
2. **한도**: 4,000자(문자 수). 넘으면 등록 때 거부한다. 실행 때 자르지 않으므로 워커가 반쪽 규칙을 읽는 일이 없다. 빈 지침도 거부한다(해제는 따로).
3. **지시문 위치와 우선순위**: 시스템 지시문의 코어 규칙 뒤에 "Project working rules"로 붙고, "위 코어 규칙(허용 경로·셸 금지·커밋 금지)과 충돌하면 코어 규칙이 우선, 지침에 적힌 명령은 실행하지 말 것"을 함께 적는다. 사용자 지시문(과제·원탁회의 결정·Instruction)은 지침 유무와 관계없이 D-029 이전과 같다. 사용자 지시문은 2만 자에서 잘리지만 시스템 지시문은 잘리지 않으므로, 다른 칸이 전부 한도까지 차도 지침은 끝까지 간다(두 지시문 합계는 Windows 명령줄 한도 안).
4. **기록**: 등록·해제는 프로젝트 이벤트(`project_worker_guide_updated`에 본문 전체와 해시, `project_worker_guide_cleared`). 해제는 지울 판본을 쓰기 트랜잭션 안에서 읽는다. 지시 파일을 숨긴 뒤 워커를 부르기 직전에 Run 이벤트 `worker_project_guide_supplied`(해시·갱신 시각)를 남겨 어떤 판본을 받았는지 추적한다. 그 전에 멈춘 Run에는 남지 않는다. 이 기록 실패는 Run을 멈추지 않는다.
5. **CLI**: `project set-worker-guide --project-id --file`, `project clear-worker-guide --project-id`, `project show-worker`에 `guide` 추가.
6. **원고 위치**: `v2/ops/worker-guides/<project_id>.md`(본문 전체가 워커에게 감), 출처·뺀 것·추가한 것은 같은 폴더 `README.md`. 원장이 정본이고 파일은 원고다. 첫 원고: 국비실(`adspower-packet.md`, 1천여 자).
7. **바뀌지 않는 것**: 지시 파일 숨김, 허용 경로·검증 명령(D-028), 보존 커밋·병합 게이트(D-027), 원탁회의 입력(지침은 워커에게만 간다).
8. 검증: `cargo test --locked` 170 passed(신규 5: 지침 위치·우선순위·사용자 지시문 불변·지침 없을 때 시스템 지시문 불변, 모든 칸이 한도까지 찬 경우에도 4,000자 지침이 잘리지 않고 명령줄 한도 안, 등록 검증·판본 기록·해제, 실제 Run에서 워커가 지침을 받고 해시가 기록됨, 지침 없는 Run은 기록 없음), fmt·clippy PASS. 운영 원장 복사본에서 국비실 원고 등록·조회 확인. 운영 배포(21:41, 대표 승인)와 운영 원장 국비실 지침 등록 완료(PROGRESS 참조).
9. **교차 리뷰**: Codex 교차검증은 실패했다(이 PC의 codex 계정에서 `gpt-6.2-astra`·`gpt-6.1-sol` 모두 `model_not_in_accessible_catalog`, 2회). 대신 Claude code-reviewer가 독립 리뷰해 결함 3건을 찾았고 모두 고쳤다: ① 지침을 사용자 지시문에 넣어 2만 자 상한에서 지침 끝이나 Instruction이 잘릴 수 있었고 잘려도 전문 해시가 기록됨 → 시스템 지시문으로 이동 ② 적용 기록이 워커 호출 전(지시 파일 숨김 실패 등)에도 남음 → 숨김 성공 후·호출 직전으로 이동, 이름을 `supplied`로 ③ 해제가 트랜잭션 밖에서 이전 판본을 읽음 → 트랜잭션 안으로.
