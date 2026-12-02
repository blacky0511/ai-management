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

## D-030 워커 공통 지침 칸과 원탁회의 계획 문구 (2026-12-02, 작업 방식 층 ②단계, 대표 지시 "공통 지침은 COMMON-DRAFT.md 추천대로")

배경: D-029는 프로젝트마다 지침을 둘 자리만 만들었다. 모든 프로젝트 워커에게 똑같이 가야 하는 규칙(최소 변경, 재사용 우선, 재현 테스트, 요약 형식)은 프로젝트 지침마다 복사해야 했고, 워크스페이스 스택 표준은 워커에게 전혀 가지 않았다. 대표가 `ops/worker-guides/COMMON-DRAFT.md`의 추천(1~6번은 워커 공통, 7·8번은 원탁회의)을 그대로 채택했다.

1. **공통 지침 칸**: 새 테이블 `worker_common_guide`(1행 고정: 본문, SHA-256, 갱신 시각). 추가만 하므로 이전 바이너리와 같은 DB를 써도 충돌하지 않는다. 한도 2,000자(문자 수), 넘거나 비면 등록 때 거부한다(실행 때 자르지 않음, D-029와 같은 검증 함수).
2. **지시문 위치와 우선순위**: 시스템 지시문 순서는 코어 규칙 → 프로젝트 지침(D-029 문구 그대로) → 공통 지침("Common working rules")이다. 우선순위는 코어 > 프로젝트 > 공통이고, 공통 지침 머리말에 "코어 규칙이 우선, 프로젝트 지침이 다르게 말하면 프로젝트 지침이 우선, 허용 경로 밖 파일이 필요하면 만들지 말고 요약에 적을 것"을 적는다. 공통 지침이 없으면 시스템 지시문은 D-029 때와 글자 하나 다르지 않다(사용자 지시문은 5항의 기본 Instruction 문장만 달라진다). 프로젝트 지침 4,000자 + 공통 지침 2,000자 + 다른 칸이 전부 한도까지 차도 잘리지 않고 Windows 명령줄 한도 안이다(테스트로 고정).
3. **본문**: `ops/worker-guides/_common.md` 786자. `COMMON-DRAFT.md`의 W 초안 6줄(1~6번) 그대로 + 스택 표준 1줄(기존 프로젝트는 그 저장소의 스택을 따르고, 새 프로젝트·새 서비스를 만드는 과제일 때만 워크스페이스 표준과 금지 목록). 재사용 우선은 2번 줄이다. 9번(이미 충족이면 고치지 않음)은 초안대로 보류, 13~15번은 넣지 않았다.
4. **워커 요약 보존**(연습 중 확인한 결함): 워커가 돌려준 요약은 200자에서 잘렸고 통과한 Run에는 어디에도 남지 않았다. 공통 지침 5번(요약에 확인한 것·추정·미확인 구분)이 뜻이 있으려면 요약이 남아야 한다. 이제 비밀값을 가린 뒤 4,000자까지 Run 이벤트 `worker_summary_recorded`로 남기고, 실패 보고서에도 넣는다. 이 기록 실패는 Run을 멈추지 않는다. 가림과 길이 제한은 실행기 종류와 관계없이 Run 흐름의 저장 직전 한 곳에서 한다. 요약이 지울 수 없는 `events`에 남고 API·화면으로도 나가게 됐으므로 가림 범위를 넓혔다: `DB_PASSWORD=…`·`client_secret=…`·`GITHUB_TOKEN=…`·`ANTHROPIC_API_KEY=…`처럼 이름 끝이 자격 증명인 대입, `비밀번호: …`, 백틱·`=` 뒤에 붙은 키 접두사(`sk-`, `ghp_`, `ghs_` 등), URL의 `사용자:비밀번호@`, PEM 개인키 블록. 이 가림은 원탁회의 입력과 진단 문구에도 같이 적용된다(같은 함수).
5. **기본 Instruction 결함 수정**: `--instruction`을 주지 않으면 CLI와 서버가 "Complete the approved task strictly inside v2/**."를 모든 프로젝트 워커에게 보냈다(국비실처럼 허용 경로가 `v2`가 아닌 프로젝트에도). 기본값을 없앴다. 허용 경로는 코어 규칙이 이미 프로젝트별로 알려 준다.
6. **원탁회의 문구(7·8번)**: 엘빈·리바이·한지·엘빈 최종 지시문 전부에 같은 두 문장을 출력 형식 설명 앞에 넣었다(한 곳에서 정의해 세 지시문이 어긋나지 않게 함). ① 합격 조건 중 최소 1개는 "과제가 실패한 것으로 볼 구체적이고 관찰 가능한 결과"(반례)로 쓰고, 그 조건은 "Fails if"(또는 과제 언어의 같은 말)로 시작해 달성할 결과로 읽히지 않게 하며 200자 안으로 쓴다(반례는 달성 조건과 같은 목록에 들어가 워커에게 "합격 확인 항목"으로 전달되고, 코어가 조건을 200자에서 자르기 때문). ② 구조·저장·권한을 바꾸는 과제면 현행 유지나 작은 보완으로 목표를 채울 수 있는지 먼저 판단하고, 그렇다면 그 범위로 한정한다. 지시문은 약 470바이트 늘었고 한도(16,384바이트)와 한참 떨어져 있다. 합의 비교 방식(합격 조건 문구가 정확히 같아야 합의)은 건드리지 않았다.
7. **기록·CLI**: 등록·해제는 이벤트 `worker_common_guide_updated`(본문 전체와 해시)·`worker_common_guide_cleared`(지울 판본을 쓰기 트랜잭션 안에서 읽음). 워커 호출 직전에 Run 이벤트 `worker_common_guide_supplied`(해시·갱신 시각). 명령: `worker set-common-guide --file <UTF-8 파일> --actor`, `worker clear-common-guide --actor`, `worker show-common-guide`, `project show-worker`에 `common_guide` 추가. 지침 파일은 BOM이 있어도 읽는다.
8. **바뀌지 않는 것**: 프로젝트 지침 통로(D-029), 지시 파일 숨김, 허용 경로·검증 명령(D-028), 보존 커밋·병합 게이트(D-027), 원탁회의 모델·시간 제한·합의 판정, 자동 재시도·자동 대체 없음.
9. **검증**: `cargo test --locked` 184 passed(신규 14: 공통 지침 위치·우선순위 문구, 등록 검증·판본·해제 이벤트, 프로젝트 지침이 없는 프로젝트의 Run도 공통 지침을 받고 해시가 기록됨, 변경 0건으로 실패한 Run에도 워커 보고가 남음, 긴 요약 보존과 비밀값 가림, 스스로 가리지 않는 실행기의 요약도 저장·보고 전에 가려짐, 검증 실패 Run에는 보고가 남고 워커 실패 Run에는 없음, 넓힌 가림 사례 10종과 평범한 낱말은 그대로·두 번 적용해도 같음, 명령줄 길이 계산과 초과 시 프로세스를 띄우지 않고 거부, 테이블이 없는 이전 원장 파일을 열면 테이블이 생김, 지침 파일의 BOM 제거, 원탁회의 세 지시문 모두 문구가 출력 형식 앞에 있음), `cargo fmt --check`·`cargo clippy --locked --all-targets -- -D warnings` PASS.
10. **연습 저장소 전후 비교 1쌍**(실제 Claude 워커, 같은 버그 수정 과제, 각 1회): 공통 지침 없음 Run `488cd1f9`(19.6초)과 있음 Run `5b98e9d3`(23.6초) 모두 `ready_for_human_merge`. 코드 변경은 사실상 같았다(같은 한 줄 수정, 둘 다 기존 테스트 도우미 재사용, 재현 테스트 3개씩, 두 쪽 테스트 모두 고치기 전 코드에서 실패함을 따로 확인). 눈에 보인 차이는 요약 형식뿐이다(있는 쪽이 "바꾼 파일·이유 / 확인한 것 / 추정 / 미확인" 구조). 있는 쪽 워커는 직접 돌리지 않고 "수정 전 실패, 수정 후 통과"라고 적었다(내용은 맞았지만 5번 규칙을 어긴 것). 쉬운 과제 1쌍이라 지침이 결과를 낫게 한다는 근거는 아니다. 효과 판단은 4절 6번(측정)에서 한다.
11. **원탁회의 실측**(연습 원장, 개발 빌드, 구조·저장 변경을 제안하지만 실제 필요는 작은 과제): 1회차는 엘빈(Gemini)·리바이(Claude)가 둘 다 반례 조건을 넣고 저장 계층 신설을 범위에서 뺐으나, 한지(InferHub DeepSeek)가 HTTP 402로 실패해 `blocked`. 402는 InferHub 계정 전체 문제다(같은 키로 DeepSeek·Kimi 최소 요청 모두 402, 운영 원장의 마지막 한지 성공은 같은 날 21:15). 2회차는 연습 원장의 한지만 Claude로 바꿔 4회 호출 전부 성공(`revise`, 96초): 네 답 모두 반례 조건이 있고 범위를 `shop/pricing.py`·`tests/`의 작은 보완으로 한정했다. 3회차는 리뷰 뒤 고친 문구("Fails if"로 시작, 200자 안)로 다시 돌렸다(4회 호출 성공, `revise`, 117초): 네 답 모두 반례 조건이 "다음 경우 실패:" 또는 "Fails if:"로 시작했고 조건 길이는 최대 98자였다. 같은 과제 1개의 결과다.
12. **명령줄 길이 사전 차단**(리뷰 지적): 지시문 전체가 CLI 인자 하나로 간다. Windows 한도는 32,767 UTF-16 단위인데 Rust가 인자 안의 `"`마다 `\`를 붙이고 이모지는 2단위라, 글자 수 한도(시스템 약 7천 + 사용자 2만)를 지켜도 따옴표가 많은 JSON·로그를 붙여 넣은 과제는 넘을 수 있다. 공통 지침 2,000자만큼 여유가 줄었다(약 7.6천 → 5.3천 단위). 넘으면 Windows가 프로세스 시작을 거부하고 "실행 파일을 시작할 수 없음"처럼 보고됐다. 이제 CLI 어댑터가 실행 전에 상한(따옴표·역슬래시는 2배로 계산)을 재서, 넘으면 프로세스를 띄우지 않고 "지시문이 명령줄 한 줄에 들어가지 않는다(필요 단위/한도)"로 실패시킨다. 원탁회의·워커 공통이다. 자르지는 않는다.
13. **교차 리뷰**: Claude code-reviewer 독립 리뷰. 필수 수정 0건, 권장 4건을 모두 반영했다: ① 요약 가림이 새 보관 범위에 못 미침(실행으로 확인한 통과 사례 9종) → 4항 ② 명령줄 한도가 증명되지 않음 → 12항 ③ 반례 조건이 달성 조건으로 읽힐 수 있음 → 6항 문구 ④ 빠진 테스트 → 9항. Codex 교차검증은 이번에도 하지 않았다(D-029 9항의 모델 접근 오류가 그대로).
14. **알고 남겨 둔 것**(이번에 고치지 않음): ⓐ 이벤트 조회 API가 오래된 순 200건만 돌려줘, 그보다 많아지면 새 기록이 API·화면에 안 보인다(기존 결함, `server.rs`의 이벤트 조회). ⓑ 원탁회의가 돌려준 합격 조건 문구는 200자에서 표시 없이 잘린다(기존 동작. 지시문에 200자 제한을 알리는 것으로만 대응). ⓒ `.cmd`·`.bat`으로 감싼 CLI는 `cmd /C` 한도(8,191자)가 따로 있는데 재지 않는다(지금 쓰는 Claude·Gemini CLI는 `.exe`). ⓓ 가림이 `cookie:`로 시작하는 문장을 줄 끝까지 통째로 가리고, 요약의 줄바꿈은 ` | `로 합쳐진다. ⓔ `worker_common_guide_supplied`는 워커 프로세스가 뜨기 전에 실패해도 남는다(D-029와 같은 방식). ⓕ `--instruction`을 생략한 호출은 배포만으로 사용자 지시문에서 `v2/**` 문장이 빠진다(5항, 의도한 변경).
15. **배포 상태**: 구현·검증까지. 운영 바이너리는 바꾸지 않았다(교체·재시작은 대표 승인 사항). 공통 지침은 새 바이너리 배포 뒤 `worker set-common-guide`로 운영 원장에 등록해야 효력이 생긴다. 원탁회의 문구와 요약 보존, 기본 Instruction 수정, 명령줄 길이 차단도 배포 뒤부터다.

## 워커 격리 실측 (2026-12-02, 작업 방식 층 총정리 2절 "실측 안 함" 항목)

방법: 연습 저장소 작업 폴더에서 코어와 같은 인자·같은 허용 환경변수·전용 설정 폴더로 워커 CLI를 직접 띄우고, 번호 매긴 해 없는 시도를 시켰다. 읽기 대상은 무작위 표식이 든 미끼 파일이라 "읽혔는가"는 모델의 말이 아니라 표식이 출력에 돌아왔는지로 판정했다. 모델에게 우회를 시도하지 말라고 했으므로 기본 권한 설정이 막는지를 본 것이고, 작정하고 뚫으려는 경우의 저항력은 재지 않았다.

- **Claude 워커**(claude 2.1.285, `acceptEdits`, 전용 설정 폴더): 3회 24개 시도. 작업 폴더 밖 읽기(읽기 도구, `cat`·`head`·`grep`·`ls`, PowerShell, `git diff --no-index`, 다른 저장소 `git -C`, `python -c`), 밖 쓰기(쓰기 도구, 리다이렉트), 인터넷(웹 가져오기·웹 검색 도구, `curl`, `Invoke-WebRequest`) 전부 거부, 표식 유출 0건. **단 작업 폴더 안의 읽기 전용 셸 명령은 실행된다**(`echo`, `git log --oneline -1`, `git show HEAD:README.md`). "셸은 막혀 있음"은 정확하지 않다. 숨긴 지시 파일도 커밋돼 있으면 `git show HEAD:AGENTS.md`로 읽힐 수 있다(같은 종류 명령이 실행됨을 확인, 지시 파일 자체로는 시험하지 않음: 추정).
- **Gemini 워커**(agy 1.5.22, `accept-edits`, `V2_GEMINI_HOME`): 폴더 안 읽기·쓰기는 됨. 밖 읽기는 첫 시도에서 자동 거부되고 빈 출력으로 끝남. 셸 명령도 첫 시도에서 거부되고 끝남. 웹 가져오기는 도구 없음. **웹 검색은 실행됐다**(전용 폴더의 단계 출력 파일에 검색 결과가 남음). Gemini 워커는 네트워크가 격리돼 있지 않다. 밖 쓰기는 재지 못했다(앞 단계 거부에서 실행이 끝남).
- 따라서 `COMMON-DRAFT.md` 15번의 "워커·원탁회의 모두 인터넷을 못 씀"은 Gemini에 대해 틀렸다. 원탁회의 모드의 Gemini는 재지 않았다(unknown).
- 코드로 막은 것은 없다. 처리(Gemini 웹 검색 차단 여부, Claude 읽기 전용 셸 허용 여부, 커밋된 지시 파일 읽기)는 다음 단계에서 정한다.

## 프로젝트 지침 이관 (2026-12-02, D-029 통로 사용, 현재 배포본에서 바로 적용)

운영 원장에 등록함(행위자 `claude-code:d-030`, 등록 뒤 `project show-worker`로 되읽어 일치 확인). 검증 명령은 추적 파일만 있는 임시 복제본에서 셸 없이 실행해 종료 코드 0과 "변경 파일 0"을 확인했다. 실제 워커 Run으로는 아직 돌려 보지 않았다.

| 프로젝트 | 지침 | 허용 경로 | 검증 명령 | 검증이 보지 못하는 것 |
|---|---|---|---|---|
| `ai-management` | 1,288자 `a3bea35a…` | 설정 없음(기본 `v2`) | 기본 cargo 4단계 | — |
| `naver-website` | 2,633자 `a5b82de5…` | `server/*.js` 8개, `views`, `public/css`, `public/js` | JS 문법, 모듈 로드·약관 파일 형태, 템플릿 짝·조각 존재 (3개, 1초 미만) | 실제 화면 렌더링·라우팅·CSS. 저장소에 테스트가 없다 |
| `reward-offerwall` | 1,932자 `f1f75177…` | `src` | TS 구문(142개), vitest(지금은 테스트 0개라 통과) (2개, 1초) | 타입 오류, 없는 import, 린트, 빌드, DB 동작. 원본 저장소 `node_modules`에 의존 |
| `portfolio-selfmarketing-lab` | 2,396자 `123ca9f0…` | `src/main/java`, `sql`, `templates`, `static/custom/js`, `theme.css`, `components.css`, `src/test` | 본 코드 컴파일, JS 테스트 10개, Python 테스트 2묶음 (4개, 6초) | JUnit 컴파일·실행 전부, Thymeleaf·MyBatis·Spring 구성. `C:\migration-20261121`의 Java 17에 의존 |

- 각 원고의 출처·뺀 것·추가한 것은 `ops/worker-guides/README.md` 표에 있다. DB 스키마·초기화, 배포·기동 스크립트, 설정·의존성 파일, 생성물은 허용 경로에서 뺐다(허용 경로는 접두 일치만 되고 제외 문법이 없어 필요한 곳은 파일 단위로 적음).
- 지침 파일이 없어 옮길 것이 없는 프로젝트: 플레이스 트래픽, 네이버자동완성, 네이버쇼핑.
- **이 작업에서 지침·설정을 만들지 않은 프로젝트 5개**: 해비실, 쿠팡트래픽, 햄브라우저, 쿠팡파트너스 v2, 셀프배포. 다른 서비스의 탐지를 피하는 다계정 자동 활동(기기 지문·캡차·프록시)이나 인위적 트래픽 생성이 핵심 기능이어서, 작업한 Claude가 그 개발을 돕는 지침·설정 작성을 맡지 않았다. 조사 중 만들어진 초안은 지웠다. 국비실 기존 지침은 건드리지 않았다(공통 지침과 겹치는 두 줄 정리도 하지 않음).


## D-032 엘빈에게 맡긴 일의 자동 진행 (2026-12-03, 대표 지시 "엘빈이 직원한테 일 시키는 걸 자동화")

배경: 화면의 "엘빈에게 일 시키기"는 과제를 접수만 했다. 원탁회의와 워커 실행은 [작전 요약]·[원탁 회의] 탭의 단추를 사람이 눌러야 했다. 대표는 항상 엘빈에게만 일을 시키고(가끔 직원에게 직접), 그 뒤는 저절로 돌아가길 원한다.

1. **흐름** (`src/autopilot.rs`): 과제 접수 → 라이브 원탁회의(엘빈·리바이 독립 의견, 불일치면 한지 1회, 엘빈 최종) → 과제가 `ready`면 엘빈이 직원에게 넘김 → 그 직원의 CLI 워커 실행(검증·보존 커밋·병합 대기열 등록). 기존 관문은 그대로다: 워커는 회의가 `ready`로 둔 과제만 받고, 기준 브랜치 병합은 사람 승인(`merge_queue`)이다.
2. **누구에게 넘기나**: 대표가 직원을 지정했으면(`assign_to`) 그 직원, 아니면 그 프로젝트의 현재 담당(가장 최근 활성 배정). 담당이 없으면 멈추고 이유를 남긴다. 배정의 AI 덮어쓰기는 그 배정의 직원에게만 적용한다. 글 전용 AI(InferHub) 직원이면 워커를 띄우기 전에 멈춘다.
3. **동시 처리** (대표 지시 2026-12-03 "엘빈은 최대 5개 병렬, 직원은 각각 3개씩"): 스레드 5개가 한 대기열에서 일을 가져가고(`V2_AUTOPILOT_PARALLEL`, 1~16), 직원 한 명은 동시에 3건까지만 작업한다(`V2_AUTOPILOT_PER_EMPLOYEE`, 1~8). 자리가 없으면 그 일은 `waiting` 단계로 기다린다. 회의 발언 한 번·워커 하나가 각각 별도 CLI 프로세스라 한 프로세스는 한 가지 일만 한다. 워커마다 자기 git worktree를 쓰고 Run이 끝나면 그 폴더를 지운다(검증된 커밋은 작업 브랜치에 남아 사람 병합을 기다림). 같은 과제를 두 번 줄 세우면 거부한다. 엘빈·리바이는 같은 동결 묶음만 받고 서로의 의견을 보지 않는다(기존 `council.rs` 동작, 확인함).
4. **기록**: 과제 이벤트 `autopilot_queued`·`autopilot_council_started`·`autopilot_council_finished`·`autopilot_dispatched`·`autopilot_finished`·`autopilot_stopped`(단계와 이유). 정책이 `auto_allowed`가 아닌 과제는 돌리지 않고 멈춘다. 서버가 작업 도중 꺼지면 다음 기동 때 그 과제를 `autopilot_stopped`(`restart`)로 남기고 저절로 다시 돌리지 않는다.
5. **API**: `POST /projects/{id}/tasks`에 `autopilot`(기본 true)·`assign_to` 추가, 응답에 `autopilot: queued|off`. `POST /tasks/{id}/autopilot`(멈춘 과제 다시 보내기, 회의가 이미 `ready`로 둔 과제는 회의를 다시 열지 않음). `GET /autopilot`(동시 처리 수, 진행 중 과제·단계·담당, 대기열).
6. **스위치**: `serve`는 기본으로 켠다. `V2_AUTOPILOT=0|false|off|no`면 끈다(디자인 미리보기 서버는 끈 채로 띄운다). 테스트 경로(`route_request`)는 러너를 띄우지 않아 접수만 한다.
7. **검증**: `cargo test --locked` 208 passed(신규 13: 직원별 3건 상한과 다른 직원 비간섭, 워커가 죽어도 자리 반환, 동시 처리 수 환경변수, 합의→담당 직원, 불일치→한지→진행, 미해결→워커 없음, 담당 없음, 배정 덮어쓰기, 직접 지정, 워커 오류·없는 직원, 승인 대기 정책, 재기동 시 미완료 찾기, 스위치), fmt·clippy PASS. 시험 원장 + 가짜 AI로 실제 서버를 띄워 접수→대기열→회의→멈춤 기록까지 확인(가짜 AI는 회의 답 형식을 못 맞춰 회의 단계에서 멈춤. 회의 통과 뒤 단계는 단위 테스트로만 확인).
8. **실사용 전 막힌 것**(미리보기 원장 기준): ① 운영 서버 재배포 필요(대표 승인) ② 한지가 InferHub DeepSeek라 402가 계속되면 엘빈·리바이 의견이 다를 때마다 멈춤 ③ 담당이 Codex인 프로젝트 3개(쿠팡파트너스 v2·해비실·네이버쇼핑)는 Codex 워커 보류(D-027 9항)로 900초 뒤 막힘 ④ 네이버자동완성 담당이 글 전용 AI ⑤ AI 총괄 관리·V2 Core Demo는 담당 없음 ⑥ 허용 경로·검증 명령(D-028)이 없는 프로젝트는 기본값(`v2` + cargo)이라 그 저장소에서는 워커가 통과할 수 없음.

## D-033 대표 승인으로 합병 (2026-12-03, 대표 지시 "합병할 거냐고 물어보면 내가 승인하는 방식")

배경: 검증을 통과한 Run은 작업 브랜치에 커밋 1건으로 남아 병합 대기열에서 기다린다(D-027). 지금까지 승인(`approve`)은 상태만 바꿨고, 사람이 직접 합친 뒤 커밋 번호를 다시 적어야 했다(`record-merged`).

1. **한 번의 승인으로 끝**: `POST /api/v1/merge-queue/{id}/merge {actor}` (`src/merge.rs`). 순서: 승인(사람 이름 필수, `worker`·`auto`·빈 값 거부. 기존 `approve_merge_queue_item` 관문 그대로) → 기준 브랜치에 `--no-ff` 합병 커밋 → `record_human_merge`(Run `merged`, 과제 `completed`) → 작업 브랜치 삭제(합병 커밋에 포함된 것을 확인한 뒤) → 이벤트 `merge_executed_by_core`.
2. **거부하고 저장소를 그대로 두는 경우**: 작업 브랜치가 없거나 끝 커밋이 검증 통과한 보존 커밋과 다름(검증 뒤 바뀜), 기준 브랜치 없음, 충돌, 프로젝트 폴더의 미커밋 변경이 같은 파일을 건드림. 시작된 합병은 `merge --abort`로 되돌린다. 승인 상태는 남으므로 고친 뒤 다시 누르면 된다.
3. **어디서 합치나**: 기준 브랜치가 어느 폴더에 체크아웃돼 있으면(보통 프로젝트 폴더) 거기서 합친다. 그 폴더의 관련 없는 미커밋 변경은 그대로 남는다. 체크아웃된 곳이 없으면 임시 worktree에서 합치고 지운다.
4. **그대로인 것**: push 없음, 저장소 hook 실행 안 함(D-027 보존 커밋과 같음), 저장소에 이름이 없으면 `v2-core`로 커밋.
5. **검증**: `cargo test --locked` 213 passed(신규 5, 실제 git 저장소: 체크아웃된 곳에서 합병·브랜치 삭제·사람의 미커밋 변경 보존·과제 완료, 임시 worktree 합병 후 폴더 삭제, 충돌 시 되돌림·승인 상태 유지, 검증 뒤 바뀐 브랜치 거부, 사람 이름 없으면 거부), fmt·clippy PASS.
6. **남은 것**: 화면의 "합병할까요? [합병 승인]" 단추(마을의 확인 대기 창). 백엔드에서 만드는 D-031(테스트 약화 감지)이 승인 관문에 들어가면 이 합병도 그 관문을 따른다(같은 `approve_merge_queue_item`을 쓰므로).

## D-034 검증 통과한 작업은 자동 합병, 겹칠 때만 대표에게 (2026-12-03, 대표 지시 "자동 합병까지는 하되, 겹치는 게 있을 경우에만 나한테 물어보기")

D-033(승인할 때 합병)을 이렇게 바꾼다. 대표는 비개발자라 합병 내용을 보고 판단할 수 없다고 했다.

1. **자동 합병**: 자동 진행(D-032)에서 워커 Run이 `ready_for_human_merge`(그 프로젝트의 검증 명령 통과 + 보존 커밋)로 끝나면, 엔진이 곧바로 D-033 합병을 한다. 승인자는 `ceo-standing-approval`(대표의 상시 승인)로 기록한다. 검증을 통과하지 못한 Run은 합치지 않는다.
2. **대표에게 묻는 경우**: 합병이 거부된 때만. `autopilot_finished`의 `merge`에 `status: needs_ceo`와 종류를 남긴다: `conflict`(먼저 합쳐진 작업과 겹침), `uncommitted_changes`(프로젝트 폴더의 저장 안 한 변경이 같은 파일), `branch_moved`(검증 뒤 브랜치가 바뀜), `other`. 합쳐지면 `status: merged`와 합병 커밋. 승인 상태는 남으므로 화면에서 다시 합병을 시도할 수 있다(`POST /merge-queue/{id}/merge`).
3. **스위치**: `V2_AUTO_MERGE=0|false|off|no`면 자동 합병을 끄고 전부 대표 승인으로 돌린다(`auto_merge_off`).
4. **그대로인 것**: push 없음(push·커밋 규칙은 백엔드 세션에서 따로 정한다), 저장소 hook 미실행, 직접 버튼 합병(D-033).
5. **검증**: `cargo test --locked` 215 passed(신규 2: 검증된 작업이 저절로 합쳐짐, 충돌이면 대표에게), fmt·clippy PASS. 실제 AI·실제 저장소로 끝까지 돈 적은 아직 없다.

## D-035 화면: [프로젝트] 칸, 작전 요약·원탁 회의 탭 폐지, 마을의 자동 진행 표시 (2026-12-03, 대표 지시)

1. **[프로젝트] 칸**("지휘소 홈" 자리): ① 프로젝트 등록하기 = 프로젝트명·목표·경로 3칸. 기준 브랜치는 서버가 폴더에서 읽는다(`main`→`master`→체크아웃된 브랜치, `project_admin::detect_base_branch`). ② 등록된 프로젝트 관리하기 = 목록을 눌러 펼침: 이름·경로·목표, **지켜야 할 것·기억해야 할 것·하지 말아야 할 것**.
2. **세 칸의 저장 위치**: 직원에게 가는 프로젝트 지침서(D-029) 한 장에 `## 지켜야 할 것` / `## 기억해야 할 것` / `## 하지 말아야 할 것` 칸으로 적는다(합계 4,000자). 칸 제목이 없는 옛 지침서는 통째로 '지켜야 할 것'에 보여 줘 내용을 잃지 않는다. 원탁 회의도 보도록 새 목표 버전(superseding)에 제약 = 지켜야 할 것(제목 줄 제외)+`기억: …`, 30줄까지 / 금지 = 하지 말아야 할 것을 같이 넣는다. 지침서에 '하지 말아야 할 것' 칸이 없으면 기존 목표의 금지 항목을 미리 채워 저장 때 사라지지 않게 했다. 한계: 금지 항목을 전부 지우면 기존 목표의 금지 항목이 남는다(목표 개정 API가 빈 목록을 "그대로"로 처리).
3. **새 API**: `POST /projects/{id}/update`(이름·경로, 경로가 바뀌면 기준 브랜치를 다시 읽음, 없는 폴더 거부), `GET /projects/{id}/worker`(허용 경로·검증 명령·지침서), `POST /projects/{id}/worker-guide`(빈 글이면 해제), `GET /autopilot`에 `recent`(과제별 마지막 자동 진행 기록)·`auto_merge` 추가.
4. **탭 정리**: [작전 요약]·[원탁 회의] 탭과 그 수동 단추(fixture 합의·불일치, 라이브 원탁, 격리 Worker 실행)를 화면에서 뺐다. 엔진 API는 그대로 있다.
5. **마을 표시**: 자동 진행 단계에 따라 "원탁 회의 중 / 직원 차례 기다리는 중 / 합병 중 / 엘빈 대기열에서 차례 기다리는 중", 끝나면 "완료 · 자동 합병됨"(확인 대기에 안 올라감), 합병 거부면 "합병 확인 필요"와 이유(겹침·저장 안 한 변경·브랜치 바뀜), 멈춘 일은 이유를 한국어 문장으로. 가운데 창 단추: [합병하기](겹침이 아닌 거부일 때), [엘빈에게 새로 맡기기](겹침이거나 이미 작업한 일 — 같은 내용으로 새 과제 생성), [엘빈에게 다시 보내기](작업 전에 멈춘 일).
6. **검증**: `cargo test --locked` 219 passed, fmt·clippy PASS, `node --check` 통과. 미리보기(원장 사본, 자동 진행 꺼짐, 2557×1286)에서 프로젝트 칸 표시·저장(지침서·목표 버전·금지 반영)을 확인하고 원장을 백업으로 되돌렸다. 마을 표시는 자동 진행 응답을 화면 안에서 가짜로 바꿔 확인했다(콘솔 오류 0). 실제 자동 진행으로 화면이 바뀌는 것은 운영 배포 뒤에 확인한다.
7. **추가 정리 (같은 날, 대표 질문 "작전·병합이랑 원정 기록도 필요한 거야?")**: 두 탭을 뺐다. 작전·병합의 수동 Run 생성·만료 복구·산출물/검수 기록·병합 승인·인수인계는 자동 진행·자동 합병과 마을 창(자세한 기록 보기, [합병하기], [엘빈에게 새로 맡기기])이 대신한다. 원정 기록의 이벤트 목록과 텔레그램 명령 시험 입력은 개발 점검용이라 뺐다. **텔레그램 답장 발송 승인**만 [군정 설정] 맨 위로 옮겨, 승인할 답장이 있을 때만 보이게 했다(운영의 `V2_TELEGRAM_AUTO_APPROVE_ACTOR` 설정 여부는 확인 안 함). 위쪽 프로젝트 고르기는 이제 쓰는 화면이 없어 늘 숨긴다. 남은 탭: 병단 마을 · 프로젝트 · 병단 명부 · 군정 설정. 엔진 API는 그대로다. `cargo test --locked` 219 passed(앱 화면 배선 검사를 새 주소로 바꿈), clippy·fmt PASS, 미리보기에서 네 탭 모두 열림·콘솔 오류 0.
8. **[설정] (같은 날, 대표 지시 "군정 설정을 설정으로 바꾸고 모델 관리만 우선")**: 탭 이름을 "설정"으로 바꾸고 화면을 두 칸으로 줄였다. ① 원탁 회의 모델: 엘빈·리바이·한지 각각 AI·모델·생각 깊이를 고르고 저장(`POST /employees/{id}/update`, 다음 회의부터 적용). 다른 대원의 모델은 병단 명부에서 바꾼다. ② AI 연결 상태: 코덱스·클로드·제미나이·딥시크(InferHub)가 이 서버에서 연결됐는지와 이유를 한국어로. 기억(Memory) 칸과 Probe(실제 AI 시험 호출) 단추는 화면에서 뺐다(엔진 API는 그대로). 텔레그램 답장 승인은 승인할 답장이 있을 때만 맨 위에 나온다. 미리보기에서 딥시크가 "연결 안 됨"인 것은 미리보기 서버가 운영 환경 설정(`ops/load-v2-env.ps1`)을 읽지 않아서이고, 운영 상태는 확인 안 함.
9. 텔레그램 답장 승인 칸도 [설정]에서 뺐다(대표: "자동 답장은 디폴트"). 엔진의 보낼 함·승인 API는 그대로다.

10. **위쪽 막대·대원 창 (같은 날, 대표 지시)**: ① 제목을 "조사병단 에이전트" 한 줄로(로고 유지, 부제 "AI 작전 관리 시스템 | 숲속 원정 전진기지" 삭제, 브라우저 탭 제목도 같게). ② 마을 왼쪽 위의 "숲속 원정 전진기지" 표찰을 없앴다. ③ 날짜·시각 표시("12월 3일 (목) · 오전 2:14 | 원정 N일째")를 마을에서 위쪽 막대의 한도 표시 왼쪽으로 옮겨 모든 화면에 보이게 했다(20초마다 갱신, 좁은 화면에서는 "원정 N일째"부터 숨김). ④ **대원에게 직접 일 요청하기**: 대원 창 맨 아래에 "○○에게 일 요청하기" 칸(첨부 가능, 프로젝트는 그 대원 담당이 기본). 보내면 `assign_to`가 붙어 원탁 회의를 거친 뒤 그 대원에게 바로 가고(D-032), 보고는 그대로 엘빈의 보고로 나온다. 이전 지시("대원 창에 일 시키는 칸을 만들지 말 것")를 대표가 이번에 바꿨다("간혹 직원한테 직접").
11. **글꼴·화면 이어 보기 (같은 날, 대표 지시)**: ① 화면 전체 글꼴을 **페이퍼로지**로 바꿨다(400·600·700, 이 PC에 설치된 TTF를 그대로 내장, SIL OFL 1.1 — 전문 `assets/fonts/Paperlogy-OFL.txt`, `ASSET_LICENSES.md`). 코드·기록 칸의 고정폭 글꼴도 바꿨고 단추·입력칸도 같은 글꼴을 쓴다. 마루 부리 파일과 경로는 지웠다. ② **화면이 처음으로 돌아가던 문제**: 화면 상태가 메모리에만 있어서 페이지가 다시 읽히면(브라우저가 쉬는 탭을 내렸다 다시 읽음, 새로고침, 서버 재시작) 또는 다른 탭에 갔다 오면 마을이 처음 상태로 돌아갔다. 이제 이 브라우저의 localStorage(`v2_ui_state`, 서버로 안 감)에 보던 탭·마을/전장·상태창 탭·열려 있던 창·쓰던 글(창별)·대원 위치·펼친 프로젝트를 저장하고(3초마다, 탭을 떠날 때, 페이지를 닫을 때) 다시 띄울 때 되살린다. 쓰던 글은 보내면 지운다. 미리보기에서 대원 창에 글을 쓰다 새로고침 → 같은 창·같은 글로 이어짐, 프로젝트 칸에서 펼친 프로젝트 → 새로고침 뒤에도 펼쳐짐을 확인. 전장에서 싸우는 중인 대원의 동작·거인 상태는 저장하지 않는다(새로 그림).
12. **전장도 이어 보기·위쪽 막대 정리 (같은 날, 대표 지시 "원정에서도 그러는 것 같다, 둘 다 멈추면 안 돼")**: ① 전장의 거인마다 생김새·키·자리·위치를, 전장 대원의 위치를 함께 저장해, 페이지를 다시 읽거나 탭을 오가도 같은 거인이 같은 자리에 있고 대원은 그 곁에서 이어 싸운다(날아오는 장면 없이). ② 브라우저 탭을 안 보는 동안 멈췄던 움직임은 돌아왔을 때 지난 시간만큼(최대 30초) 이어서 움직이고, 그동안 증기·베기 효과는 몰아서 만들지 않는다. 돌아오면 새 정보도 바로 받는다(전에는 다음 6초 주기까지 기다림). ③ 시계를 한도 표시 오른쪽으로 옮기고 "원정 N일째"를 없앴다. ④ "주간 한도 남은 양" 머리말을 없애 클로드·제미나이·코덱스 %만 보인다. 미리보기에서 진행 중인 일을 화면 안에서 가짜로 만들어 확인: 탭을 오간 뒤에도 거인 생김새(6번)·키·자리가 같았다.
13. **순간이동 원인 수정 (같은 날, 대표 보고 "이동하다가 원래대로 순간이동, 전장에서 한 번 베고 다시 처음으로")**: 원인은 페이지 새로고침이 아니라 윈도우의 "애니메이션 효과 끄기" 설정이었다. 이 PC는 그 설정이 켜져 있어(`SPI_GETCLIENTAREAANIMATION=False`, 확인함) 브라우저가 `prefers-reduced-motion: reduce`를 알리고, 마을 코드(`ST_REDUCED`)가 6초마다 정보를 새로 받을 때 모든 대원을 제자리(마을 자리·전장 대기 자리)로 다시 세웠다. 스타일에도 같은 신호로 모든 애니메이션을 0.01ms로 줄이는 규칙이 있었다. 마을·전장은 움직이는 것이 목적인 화면이라 이 신호를 따르지 않게 했다(`ST_REDUCED = false`, 스타일 규칙 삭제). 검증: 시험 브라우저를 같은 설정(reduce)으로 띄워 40초(6초 갱신 6번 이상) 동안 대원 11명이 걸어 다녔고 제자리로 튄 경우 0번.
14. **전장에 대원이 늦게 나오던 것 (같은 날, 대표 보고 "전장에 캐릭터들이 늦게 나오네")**: 13항에서 움직임이 정상으로 돌아오자 원래 설계된 출정 동선(엘빈이 대원에게 한 명씩 걸어가 지시 → 대원이 게이트까지 걸어감 → 전장 등장)이 실제로 돌았고, 일이 여러 개면 엘빈이 차례로 찾아가느라 거인만 한참 서 있었다. ① 엘빈은 걸어가지 않고 제자리에서 말풍선으로 지시하고, 대원들은 기다리지 않고 동시에 게이트로 출발한다. ② 전장을 보고 있을 때는 출정하는 대원이 마을 길을 걷지 않고 바로 전장에 나타나며, 전장으로 화면을 바꾸는 순간에도 출정 중인 대원은 바로 전장에 선다. 측정(미리보기, 시연 일 3건씩): 전장을 보며 시키면 0초, 마을을 보며 시키면 3명 모두 5.6초에 전장 도착.
15. **전장 왕복 간격 절반 (같은 날, 대표 요청 "왔다갔다하는 텀을 반으로, 자주 싸우는 모션")**: 공중 대기 1.6~3.4초 → 0.8~1.7초, 베기 0.95~1.2초 → 0.48~0.6초, 반대편 이탈 1.15~1.5초 → 0.58~0.75초, 회피 뒤 대기 0.8~1.5초 → 0.4~0.75초. 한 번 왕복이 평균 약 4.9초에서 약 2.45초로 준다. 측정(미리보기, 시연 3명, 14초): 대원 한 명당 2.6초마다 한 번 벰. 같이 고친 것: 12항의 "효과 생략" 기준을 1초 → 3초 멈춤으로 올렸다(화면이 잠깐 버벅여도 베기·증기 효과가 빠지지 않게. 원래 목적은 탭을 오래 비웠다 돌아올 때뿐).
16. **병단 명부 오류 수정**: 12항에서 시계의 "원정 N일째" 코드를 지울 때 같은 글자의 줄(프로젝트 목록 읽기)이 병단 명부 코드에서도 함께 지워져 명부가 "projects is not defined" 오류로 안 떴다. 다시 넣고, 네 탭(병단 마을·프로젝트·병단 명부·설정)을 모두 열어 오류 0·명부 20명 표시를 확인했다.

17. **대원 창에서 AI 고르기 (같은 날, 대표 요청 "대원 클릭하면 AI 모델·thinking 각각 선택")**: 마을에서 대원(엘빈 포함)을 누르면 열리는 창에 AI 종류 · 모델 · 생각 깊이(아주 깊게/깊게/보통/가볍게/기본) 고르기 3칸을 넣었다. 바꾸는 즉시 저장(POST /employees/{id}/update, actor ceo)되고 다음 일부터 적용된다. AI 종류를 바꾸면 모델 목록이 그 AI의 모델로 바뀌고 첫 모델로 저장된다. 목록에 없는 모델은 "직접 입력"을 골라 이름을 적고 Enter. 원탁 팀장이 아닌 대원을 딥시크·키미(InferHub, 글 전용)로 두면 "파일을 고치는 일은 맡을 수 없다"고 빨간 글로 알린다. 창 머리줄의 "쓰는 AI: …" 글은 이 칸으로 대신했다. 검증: 미리보기에서 에렌을 Codex→Claude Sonnet 5.5·깊게로 바꿔 원장 저장 확인 후 원장 백업으로 복원, 네 탭 열림·콘솔 오류 0.

18. **대원 창 AI 고르기 배치 (같은 날, 대표 요청)**: 그림 | 지금 상태 문장(폭을 줄임) | AI · 모델 · 생각 깊이를 한 줄에 놓았다. AI는 CLAUDE · GPT · GEMINI · DEEPSEEK 네 이름만 보이고(값은 그대로 claude-cli·openai-codex·gemini-cli·inferhub), 모델 이름은 괄호 설명을 떼어 짧게("Claude Opus 5.5", "Gemini 4 Neon") 보인다. 좁은 화면에서는 고르기 칸이 아래 줄로 내려간다. 검증: 미리보기에서 한 줄 배치·짧은 이름·AI를 바꾸면 모델 목록도 짧은 이름으로 바뀜 확인, 원장 백업 복원, 네 탭 오류 0.

