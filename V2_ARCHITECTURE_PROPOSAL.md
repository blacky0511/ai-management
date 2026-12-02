# AI 직원 관리 시스템 V2 아키텍처 제안서

검토 기준일은 2026-11-29입니다. 이 문서는 현재 `ai-management` 저장소의 소스·상태·테스트와 공식 모델 문서를 대조해 작성한 설계 제안서입니다. 이 작업에서는 기존 소스, 운영 상태, 외부 서비스, 데이터베이스를 수정하지 않았습니다. 실제 API 키, 비밀번호, OAuth 토큰은 기록하지 않았습니다.

## 제안 요약

V2는 기존 프로젝트 안에 기능을 계속 덧붙이는 방식보다 **별도 저장소에서 실행 코어를 개발하는 방식**이 적합합니다. 현재 저장소는 원장·권한·Telegram correlation·UI·fixture 업무 흐름을 보존할 가치가 있지만, `apps/scout-office`와 `apps/scout-office-dev`가 서로 다른 엔진으로 분기되어 있고 실제 모델·스케줄러·Worktree·장기 기억이 연결되지 않았습니다.

V2는 작은 모듈형 모놀리스로 시작합니다. PostgreSQL을 업무 원장과 작업 큐의 단일 진실로 사용하고, Elvin ingress·scheduler·model adapter·worker·reviewer·memory·API를 하나의 배포 단위 안에서 모듈로 분리합니다. 화면은 이 API와 이벤트만 사용합니다. 실제 모델 연결과 한 건의 최소 업무 실행을 가장 먼저 검증하고, 그 증거가 통과된 뒤 병렬 실행과 자동 병합을 추가합니다.

### 독립 재검토 결론

기존 감사의 “부분 재개발” 방향은 실행 코어만 놓고 보면 타당합니다. 저장소 운영 방식은 별도 V2 저장소가 더 적합합니다. 기존 저장소의 소스와 데이터는 폐기하지 않고 읽기 전용 기준점과 importer 대상으로 유지합니다. 두 저장소가 동시에 업무를 쓰는 이중 운영은 하지 않습니다.

## 1. 현재 저장소에서 확인한 사실

### 구조

| 경로 | 확인한 역할 | V2에서의 취급 |
|---|---|---|
| `apps/scout-office/engine.py`, `server.py`, `schema.sql` | 레거시 SQLite 업무 엔진과 HTTP 서버 | 필요한 원장 규칙만 importer와 contract test로 이전 |
| `apps/scout-office-dev/engine.py`, `schema.sql` | 현재 SQLite 원장, scope, revision, audit, outbox | 핵심 도메인 규칙과 데이터 의미를 이전 |
| `apps/scout-office-dev/office_telegram.py` | Telegram polling, 원문·reply ID·중복 제거·outbox | ingress와 reply receipt 설계의 기준으로 재사용 |
| `apps/scout-office-dev/code_office.py` | 파일 footprint, lease, 충돌 대기, 제출·검수·인수 fixture | Worktree worker의 정책으로 재사용 |
| `apps/scout-office-dev/code_council.py` | 독립 의견·재검토·결정 fixture | 실제 세션을 연결한 council 모듈로 재설계 |
| `apps/scout-office-dev/office_agent.mjs` | InferHub DeepSeek subprocess 런처 | ModelAdapter compatibility fixture로만 보존 |
| `apps/scout-office-dev/forest_office.py` | 직원 설정·웹 대화·avatar/model metadata | API schema를 버전화해 이전 |
| `apps/scout-office-dev/r2_forest.py`, `forest_bridge.py` | 인증 gateway와 HMAC bridge | 인증·replay 방지 패턴을 재사용 |
| `apps/scout-office-dev/desktop/Program.cs` | WebView2 데스크톱 셸 | 얇은 client로 유지 |
| `hq/`, `state/`, `inbox/`, `projects/`, `reports/` | 운영 헌장·승인·상태·프로젝트 문서 | 정책과 역사 자료로 보존하고 machine truth는 V2 DB로 통합 |

### 실제 검증 상태

- `python -B -m compileall -q apps` 통과
- `node --check apps/scout-office-dev/office_agent.mjs` 통과
- `dotnet build apps/scout-office-dev/desktop/ScoutOffice.csproj --no-restore -v:minimal` 통과
- 레거시 `apps/scout-office` 테스트 30/30 통과
- 최신 `apps/scout-office-dev` 핵심 테스트 83개 중 78개 통과, 2개 실패, 3개 오류
- 디자인 proof 반응형 테스트 3개 실패
- 실제 Codex 구독 inference, 실제 DeepSeek 운영 호출, 실제 Kimi 호출, 실제 운영 Telegram 왕복은 검증되지 않음

실패한 최신 테스트는 다음 문제를 보여줍니다.

1. `test_internal_route.PrivateRouteTests.test_offline_one_ticket_even_across_keys_workers_and_restart`에서 `pc_pilot.py:28`의 `unexpected redirected work folder` 오류가 발생했습니다.
2. `test_forest_office.ForestOfficeTests.test_bridge_challenge_then_write_on_one_connection_and_reject_replay`는 직원 응답 schema drift로 실패했습니다.
3. `test_forest_office.ForestOfficeTests.test_real_worker_adapter_loads_saved_actor_settings_into_child_input`는 Codex 구독 경로가 503을 반환했습니다.
4. `test_r2_forest.R2ForestTests.test_owner_writes_reach_only_the_authenticated_origin`은 기대한 `staff` 응답 계약을 받지 못했습니다.
5. `test_r2_forest.R2ForestTests.test_mobile_browser_uses_both_authenticated_apis_and_logout`은 직원 지침 저장 결과가 브라우저에 반영되지 않았습니다.

## 2. 별도 V2 저장소의 장단점

### 장점

- 기존 운영 설치본과 개발 fixture를 건드리지 않고 schema·scheduler·model adapter를 설계할 수 있습니다.
- 새 저장소의 의존성, Python/Node 버전, PostgreSQL migration, 테스트 정책을 단일 기준으로 고정할 수 있습니다.
- `main`과 운영 배포를 분리해 shadow 실행과 canary 전환을 할 수 있습니다.
- 두 엔진의 이름 충돌과 오래된 release 산출물이 새 실행 코어에 섞이지 않습니다.
- 실패한 V2 실험을 통째로 폐기해도 기존 업무 원장과 운영 화면을 보존할 수 있습니다.

### 단점

- 기존 업무번호·revision·artifact hash·Telegram origin ID를 새 schema로 가져오는 importer가 필요합니다.
- 초기에 두 저장소의 README·상태·운영 절차가 병존합니다.
- 기존 화면과 새 API를 연결하는 compatibility layer를 관리해야 합니다.
- 레거시 버그를 새 코드에서 다시 발견할 수 있습니다.

### 운영 원칙

V2는 처음부터 새 업무를 단독으로 받지 않습니다. 기존 저장소에서 snapshot을 만들고 V2가 읽을 수 있는지 검증한 뒤, 외부 발송 없는 shadow mode를 거칩니다. 업무 쓰기 권한은 한 시점에 한 저장소만 갖습니다. 이중 쓰기와 양쪽 scheduler 동시 가동은 금지합니다.

## 3. 기존 코드에서 재사용할 가치가 있는 모듈

### 반드시 재사용할 도메인 의미

`apps/scout-office-dev/engine.py`의 `canonical`, `digest`, `scope`, `task`, `intake`, `detail`, `claim`, `action`은 업무번호·revision·generation·hash·권한 검사를 이미 표현합니다. 구현을 그대로 복사하기보다 이 함수가 보장하는 불변조건을 V2 domain service의 contract test로 옮깁니다.

`schema.sql`의 immutable trigger, `one_active_task`, `one_active_employee`는 당시 SQLite 제약입니다. V2에서는 동일한 불변성을 PostgreSQL constraint와 상태 전이 함수로 표현하되, 직원 한 명의 복수 업무를 허용하도록 `one_active_employee`는 삭제하고 concurrency policy로 교체합니다.

### 반드시 재사용할 연결 의미

`office_telegram.py:private_message`, `Office.receive`, `Office.process_one`, `Office.snapshot`은 원문 메시지 ID, 답장 대상 ID, dedupe key, 전송 receipt, 동일 제출본 hash를 보존합니다. 이 의미는 V2 ingress의 핵심입니다. Telegram Bot API 호출 구현은 새 adapter로 만들고, 기존 SQLite 연결 코드는 직접 이식하지 않습니다.

### 조건부 재사용

`code_office.py:reserve`, `integrate`, `finalize`, `code_council.py:independent_opinion`, `resolve`는 작업 footprint와 독립 검수라는 정책을 잘 드러냅니다. 실제 Git Worktree, scheduler lease, model session이 주입될 수 있도록 인터페이스를 분리한 뒤 재사용합니다.

`forest_bridge.py`의 HMAC·nonce replay guard와 `r2_forest.py`의 인증·CSRF·Origin 검사는 보안 기준으로 재사용합니다. public gateway가 업무 실행을 직접 수행하는 결합은 제거합니다.

### 이식하지 않을 것

`office_agent.mjs`의 InferHub 전용 provider 분기, `local_fixture_only`, `unknown_unconnected`, `paused=True`를 운영 완료 상태로 취급하는 로직, 문서에만 존재하는 Aside·MCP·Subagent 연결은 V2 실행 코어에 그대로 이식하지 않습니다.

## 4. 업무 원장 및 데이터 이전 필요성

### 이전해야 하는 데이터

| 데이터 | 이전 이유 | 보존 형태 |
|---|---|---|
| 업무번호·project·clientRequestId | 중복 접수 방지와 추적성 | 원래 ID를 primary/business key로 보존 |
| 원문 text·Telegram chat/message/reply ID | 같은 원문에 한 번만 답하기 위함 | immutable message record |
| revisions·assignments·events | 진행 이력과 재시작 기준 | append-only event와 projection |
| artifacts·reviews·receipts | 제출본·검수·인수 hash 대조 | artifact manifest와 SHA-256 |
| employee profiles·model preferences | 직원별 기본 모델과 지침 복구 | versioned profile |
| projects·scopes·permissions | 프로젝트 접근 통제 | registry와 policy revision |
| audit·changes·approvals | 책임 추적과 승인 재현 | append-only audit |

### 보존하되 완료로 승격하지 않을 데이터

fixture pilot DB, 가상 직원 결과, 로컬 Telegram double, `unknown_unconnected` outbox는 역사 자료로 가져갈 수 있습니다. 실제 외부 수신·실행·검수·인수의 증거로 상태를 승격하면 안 됩니다. provenance에 `fixture`, `simulation`, `external`을 필수로 기록합니다.

### 이전 방식

1. 레거시 DB를 읽기 전용 snapshot으로 고정합니다.
2. V2 importer가 schema version과 row count, 업무번호 집합, artifact hash 집합을 계산합니다.
3. import 후 원본과 V2 projection을 비교합니다.
4. 누락·변경·fixture 승격이 없다는 검수 통과 후에만 읽기 API를 연결합니다.
5. 외부 발송과 새 업무 생성은 shadow 검증 후 별도 승인된 전환 시점에 활성화합니다.

## 5. 모델 실행 가능성 및 연결 방법

### Codex App Server와 SDK

현재 저장소의 `office_agent.mjs`는 Codex 구독 provider를 503으로 거부합니다. 공식 문서 기준으로는 V2가 Codex를 연결할 수 있는 지원 경로가 있습니다.

- Codex App Server는 인증, 대화 이력, 승인, streamed agent event를 제품에 통합하는 인터페이스입니다.
- Codex SDK는 CI·백그라운드 작업과 애플리케이션 내부의 programmatic control에 적합합니다.
- ChatGPT plan 사용은 OAuth access token을 app-server child process에 전달하고 `openai_chatgpt_plan` provider를 Responses API에 연결하는 방식으로 안내됩니다.
- `model/list`는 카탈로그 조회이며 entitlement 확인이 아닙니다. 실제 선택 모델에 대해 성공한 inference turn을 수행해야 접근 가능성을 확인할 수 있습니다.
- 원격 WebSocket을 쓸 때 Codex inference 자격증명과 app-server transport token을 분리해야 합니다. 토큰은 명령행에 직접 넣지 않고 OS secret store 또는 파일 기반 secret 전달을 사용합니다.

공식 자료

- [Codex App Server](https://developers.openai.com/codex/app-server)
- [Codex SDK](https://developers.openai.com/codex/sdk)
- [Sign in with ChatGPT for app-server](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server)
- [Codex authentication](https://developers.openai.com/codex/auth)
- [Codex access tokens](https://developers.openai.com/codex/enterprise/access-tokens)

### GPT-6.1 Sol의 실제 지원 확인

현재 `office_models.json`은 `gpt-6.1-sol`을 노출하지만 provider 상태를 “연결 필요”로 표시합니다. 이것만으로 공식 지원이 확인되지는 않습니다. V2의 capability probe는 다음 순서로 동작해야 합니다.

1. ChatGPT OAuth 또는 지원되는 Codex access token으로 격리된 app-server를 시작합니다.
2. `initialize`를 수행하고 client identity를 고정합니다.
3. `model/list`에서 `gpt-6.1-sol`의 실제 slug, reasoning level, tool capability를 확인합니다.
4. 외부 발송과 저장소 쓰기가 없는 read-only prompt를 한 번 실행합니다.
5. 응답 event, 종료 상태, provider request ID, latency를 저장합니다.
6. 모델이 카탈로그에 없거나 inference가 실패하면 “지원하지 않음 또는 이 계정 entitlement 미확인”으로 남깁니다.

GPT-6.2 Sol, GPT-6.2 Astra, GPT-6.0 Astra, GPT-6.0 Sol도 같은 방식으로 확인합니다. 모델명이 UI 설정에만 존재하는 상태를 연결 완료로 표시하지 않습니다.

### DeepSeek 연결

저장소는 현재 `deepseek-v4.1-flash`와 `combo/ds1017`을 사용합니다. 공식 API 문서는 현재 `deepseek-flash`를 DeepSeek-V4.1-Flash-1017에 연결되는 canonical model name으로 안내하고, OpenAI-compatible base URL을 `api.deepseek.com`으로 제공합니다. `GET /models`로 현재 모델과 capability를 조회할 수 있습니다.

V2는 `DeepSeekAdapter`를 만들고 다음을 검증합니다.

- `GET /models`에서 model ID와 context/output limit 확인
- `deepseek-flash` 단일 요청과 streaming 요청
- thinking mode와 `reasoning_effort` 매핑
- timeout·429·5xx·partial stream 복구
- 입력·출력 token, 요청 ID, 비용 추정치 기록
- API key는 환경변수나 로그가 아닌 OS secret store에서 주입

공식 자료

- [DeepSeek API quick start](https://api-docs.deepseek.com/)
- [DeepSeek models and pricing](https://api-docs.deepseek.com/quick_start/pricing)
- [DeepSeek model list](https://api-docs.deepseek.com/api/list-models)
- [DeepSeek Responses API](https://api-docs.deepseek.com/guides/responses_api)

### Kimi 연결

현재 공식 Moonshot API 문서에서 확인되는 base URL은 `api.moonshot.ai`이고 OpenAI Chat Completions·Responses 형식과 `/v1/models`를 제공합니다. 문서에 노출된 예시는 `kimi-k2.5`, `kimi-k2-0905-preview`, `kimi-k2-thinking` 등입니다. 이번 검토에서 “Kimi 3.1 Pro”라는 공식 API model ID는 확인되지 않았습니다. 따라서 V2 설정에 그 이름을 넣어도 연결 완료로 표시하지 않습니다.

V2는 `KimiAdapter`를 다음처럼 구성합니다.

- 시작 시 `/v1/models`로 계정에서 사용 가능한 model ID를 읽음
- 원하는 표시명과 실제 provider slug를 분리
- `Kimi 3.1 Pro`가 목록에 없으면 `unverified_model` 상태로 저장
- Chat Completions와 Responses 중 선택한 protocol을 capability로 기록
- context, output, tool, vision, reasoning 지원을 model metadata로 저장
- 요청별 비용과 rate limit 상태를 기록

공식 자료

- [Moonshot API overview](https://platform.moonshot.ai/docs/api/overview)
- [Moonshot chat API](https://platform.moonshot.ai/docs/api/chat.en-US)

## 6. PostgreSQL 작업 큐와 독립 Worker

PostgreSQL은 V2 초기 규모에 적합합니다. 별도 Redis를 추가하지 않고도 원장·작업 큐·lease·outbox를 한 트랜잭션으로 묶을 수 있습니다. 실제 모델 실행은 DB transaction 안에서 수행하지 않고, DB가 worker claim과 상태 전이를 담당합니다.

### 권장 테이블

```text
projects
employees
employee_model_profiles
tasks
task_attempts
task_events
task_dependencies
task_leases
workspaces
artifacts
reviews
receipts
messages
outbox
memory_items
skill_versions
usage_buckets
audit_log
```

### claim 흐름

1. scheduler가 `ready` task를 `FOR UPDATE SKIP LOCKED`로 조회합니다.
2. 같은 transaction에서 `attempt`, `lease`, `worker_id`, `lease_until`을 기록합니다.
3. commit 후 worker가 모델·Worktree 작업을 실행합니다.
4. heartbeat는 lease를 갱신합니다.
5. 성공·재시도·영구 실패는 append-only event로 기록합니다.
6. lease가 만료되면 scheduler가 retry policy에 따라 재큐잉하거나 dead-letter로 이동합니다.

`LISTEN/NOTIFY`는 새 작업을 빨리 깨우는 힌트로만 사용합니다. 알림 유실이 업무 유실로 이어지지 않도록 worker는 주기적으로 DB를 polling합니다.

### PostgreSQL이 적합하지 않은 경우

수천 개 이상의 고빈도 짧은 작업, 대용량 streaming 이벤트, 엄격한 실시간 대기시간이 필요해지면 전용 message broker를 추가할 수 있습니다. 초기 V2에서는 복잡성을 늘리지 않고 PostgreSQL을 단일 진실로 두는 편이 안정적입니다.

## 7. 엘빈·리바이·한지 의사결정 구조

모든 참모는 같은 업무 범위를 받되, 서로의 초안·투표·대화 history를 받지 않습니다.

```text
Elvin ingress
  -> frozen task packet
  -> Elvin independent session
  -> Levi independent session
  -> compare structured opinions
       -> agreement: Elvin decides and assigns
       -> material disagreement: Hange independent session
                                  -> 3-way discussion packet
                                  -> Elvin final decision
```

각 opinion에는 `task_id`, `session_id`, `model_id`, `prompt_hash`, `evidence_ids`, `decision`, `confidence`, `created_at`을 기록합니다. 비교기는 문장 유사도 대신 구조화된 결정 필드와 근거 ID를 비교합니다. 3자 토론에는 원문·근거·불일치 필드만 넣고 상대의 내부 reasoning 전체는 공유하지 않습니다.

엘빈의 최종 결정은 다음을 포함해야 합니다.

- 결정과 반대 의견 요약
- 담당 직원과 reviewer
- 작업 범위와 금지 범위
- 성공 기준과 테스트 명령
- 모델·reasoning override
- 예산·시간·동시성 제한
- 업무번호와 원문 reply target

## 8. 업무별 병렬 실행, Worktree, Merge Queue, 복구

### 직원 병렬성

엘빈과 동일 직원의 복수 업무는 허용하되, 작업마다 독립 session·attempt·workspace를 사용합니다. 직원 자체에 하나의 전역 busy flag를 두지 않습니다. 다음 정책을 별도 계산합니다.

- 서로 다른 저장소와 파일 footprint는 병렬
- 같은 파일을 쓰는 작업은 merge queue에서 순서화
- 읽기 전용 분석은 쓰기 작업과 병렬 가능
- 동일 외부 계정·브라우저·포트는 resource lock 필요
- 동일 업무번호의 재시도는 같은 artifact lineage를 유지

### Worktree 수명

`WorktreeService`는 다음 상태를 관리합니다.

```text
requested -> created -> active -> submitted -> merged
                         |                 |
                         +-> abandoned     +-> conflict
```

생성 시 저장소의 canonical path, base commit, worktree path, branch/ref, task ID를 기록합니다. worker가 자유롭게 절대 경로를 만들지 못하게 project registry의 허용 root 아래만 허용합니다.

### 자동 병합

1. worker가 제출할 때 변경 파일 목록과 base commit을 고정합니다.
2. 독립 검수 worker가 테스트와 정책 검사를 실행합니다.
3. merge queue가 base가 최신인지 확인합니다.
4. 충돌이 없을 때만 staging merge를 만들고 테스트합니다.
5. 테스트 통과 후 protected branch에 fast-forward 또는 승인된 merge를 수행합니다.
6. 충돌·테스트 실패·범위 초과는 자동 정리하지 않고 `held` 상태로 남깁니다.

### 안전한 자동 정리

lease가 만료된 Worktree는 즉시 삭제하지 않습니다. `abandoned`로 표시하고 artifact manifest·로그·diff를 보존한 뒤 보존 기간이 지난 작업만 정리합니다. 진행 중인 worker가 늦게 제출하면 attempt generation이 맞지 않아 거부합니다.

### 장애 복구

- scheduler 재시작은 `lease_until`이 지난 attempt만 회수합니다.
- worker 프로세스 종료는 heartbeat 정지로 감지합니다.
- 모델 streaming 중단은 partial output을 실패 artifact로 보존합니다.
- PC UI 종료는 scheduler에 영향을 주지 않습니다.
- DB 장애는 outbox와 task state를 커밋 순서대로 복구합니다.
- 외부 답장 결과가 불명확하면 `unconfirmed`로 고정하고 자동 재발송하지 않습니다.

## 9. 장기 기억과 Skill 실행

### 기억 계층

초기에는 PostgreSQL만 사용합니다.

| 계층 | 내용 | 수명 |
|---|---|---|
| 사건 기억 | 원문, 결정, artifact, 검수, 실패 | 영구 또는 정책 보존 |
| 업무 기억 | 한 업무의 목표, 제약, 진행 요약 | 업무 종료 후 장기 보존 |
| 프로젝트 기억 | 저장소 구조, 배포 규칙, 반복 오류 | 프로젝트 수명 |
| 직원 기억 | 직원의 도구 사용법, 선호, 실수 패턴 | 직원 profile revision |
| 검색 projection | full-text/vector 검색용 요약 | 재생성 가능 |

모든 기억은 source event ID, author, confidence, created_at, supersedes를 가져야 합니다. 모델이 기억을 생성할 때 원문과 추론을 구분하고, 검색 결과에는 출처를 포함합니다. 초기에는 PostgreSQL full-text search로 시작하고 데이터량과 검색 품질이 확인될 때 vector extension을 추가합니다.

### Skill 실행

Skill은 `skill_id`, version, input schema, output schema, allowed tools, side-effect policy, test command를 갖는 버전 객체로 관리합니다. 모델이 임의로 Skill을 실행하지 않고 Orchestrator가 입력을 검증한 뒤 허용된 runner를 호출합니다.

Superpowers와 Grill Me는 업무 절차·질문·검수 checklist로 등록합니다. 직접 scheduler나 lease를 소유하지 않습니다.

## 10. Superpowers와 자체 Orchestrator의 경계

중복을 막기 위해 역할을 다음처럼 고정합니다.

| 영역 | Superpowers·Grill Me | 자체 Orchestrator |
|---|---|---|
| 작업 방법 | 계획·질문·검수 checklist | 실행 순서와 상태 전이 |
| 모델 대화 | 필요한 프롬프트·질문 템플릿 | session 생성·재개·취소 |
| 파일 변경 | 안전한 작업 습관 | Worktree·범위·merge queue |
| 테스트 | 권장 검증 목록 | 실제 실행·결과 저장·gate |
| 운영 | 없음 | queue·lease·retry·권한·비용 |
| 외부 발송 | 없음 | Telegram outbox·reply receipt |

Superpowers가 task state를 자체적으로 저장하거나, Orchestrator가 동일한 checklist를 다시 구현하지 않도록 합니다. 모든 결과는 Orchestrator의 task event로만 확정합니다.

## 11. 최소 모듈형 모놀리스

초기 V2 저장소의 권장 구조는 다음과 같습니다.

```text
v2/
  app/
    api/                 # HTTP/WebSocket, auth, DTO
    domain/              # task, decision, artifact, policy
    scheduler/           # claim, lease, retry, DLQ
    integrations/
      telegram/          # ingress, outbox, receipt
      codex/              # app-server/SDK adapter
      deepseek/           # API adapter
      kimi/               # API adapter
    workers/              # employee, reviewer, test runner
    worktrees/            # create, verify, merge, cleanup
    memory/               # source-linked memory
    skills/               # versioned skill registry and runners
    persistence/          # PostgreSQL repositories and migrations
    security/             # secret references, policy, audit
  migrations/
  tests/
    contract/
    integration/
    fault_injection/
    e2e/
  ops/
  README.md
```

프로세스는 처음에 하나로 배포하되, scheduler와 worker는 내부 queue interface를 통해 분리합니다. 부하가 증가한 뒤 worker만 별도 프로세스로 확장할 수 있습니다. UI는 `app/api`를 소비하는 별도 패키지로 두고 업무 로직을 import하지 않습니다.

## 12. 단계별 개발 순서와 통과 조건

### 단계 0. 계약과 이전 준비

작업 내용

- 기존 업무·메시지·artifact schema를 읽기 전용 snapshot으로 추출
- V2 task/event/outbox API 계약 작성
- provenance와 fixture 승격 금지 규칙 작성

통과 조건

- 원본 row count, 업무번호, artifact hash가 importer 전후 일치
- 계약 테스트가 duplicate origin, stale revision, unauthorized scope를 재현
- 운영 외부 발송 0건

### 단계 1. 실제 모델 연결 probe

작업 내용

- Codex app-server 또는 SDK로 ChatGPT plan 인증을 연결
- DeepSeek `/models`와 `deepseek-flash` 호출
- Kimi `/v1/models` 조회와 사용 가능한 model ID 호출

통과 조건

- 각 provider에 대해 실제 성공 inference 1회
- provider/model/reasoning/latency/request ID 기록
- API 키·OAuth token이 로그·DB·프로세스 목록에 노출되지 않음
- 실패한 provider는 실행 가능으로 표시하지 않음

### 단계 2. 최소 업무 vertical slice

Elvin 한 건 입력 → task ledger → 직원 한 명 → artifact → 독립 reviewer → Elvin 최종 답장을 구현합니다. 저장소 쓰기와 Telegram 외부 발송은 sandbox adapter를 사용합니다.

통과 조건

- 동일 `task_id`·`artifact_sha256`가 직원 제출·검수·인수에 유지
- 같은 원문 `message_id`에 답장이 정확히 1건
- 프로세스 재시작 후 중복 작업·중복 답장이 없음
- 모델 실패는 retry 또는 DLQ로 분류

### 단계 3. PostgreSQL queue와 장애 복구

통과 조건

- 두 worker가 같은 task를 동시에 claim해도 한 건만 lease 보유
- lease 만료 후 재큐잉되고 늦은 결과는 거부
- DB 재시작, worker kill, 네트워크 timeout을 자동 테스트

### 단계 4. 독립 세 참모

통과 조건

- Elvin·Levi가 서로의 초안을 보지 않은 독립 session
- material disagreement에서 Hange가 독립 판단
- 최종 Elvin 결정과 담당 직원·reviewer가 이벤트에 기록

### 단계 5. Worktree·병렬·Merge Queue

통과 조건

- 동일 직원의 서로 다른 두 업무가 별도 session·Worktree에서 동시에 진행
- 같은 파일 쓰기 충돌은 merge queue에서 대기
- 충돌·테스트 실패 Worktree가 자동 삭제되지 않음
- 성공 merge 후 artifact·commit·검수 결과 연결

### 단계 6. 기억·Skill·모바일 gateway

통과 조건

- 업무 재개 시 source-linked memory만 주입
- Skill version과 허용 도구가 task policy와 일치
- PC UI 종료 후 scheduler가 계속 실행
- 모바일 브라우저가 같은 API와 최신 projection을 읽음

### 단계 7. shadow와 단건 전환

통과 조건

- 기존 업무 10건 이상을 외부 발송 없이 V2에 shadow 처리
- task ID, artifact hash, decision, reply target의 비교 차이 0
- 첫 live 업무는 한 건만 허용하고 수동 rollback 지점 확보

## 13. 보안·권한·사용량·비용

### 권한

- 대표는 task 생성·최종 결정·외부 발송 승인 권한을 가집니다.
- Elvin은 결정·배정 권한을 가지되 secret 조회 권한은 갖지 않습니다.
- Levi/Hange는 독립 판단·검수 권한을 가지며 최종 배정 권한은 갖지 않습니다.
- 직원 worker는 자기 task와 허용 Worktree만 읽고 씁니다.
- reviewer는 제출 artifact와 테스트 결과만 읽습니다.
- scheduler는 상태 전이를 수행하지만 모델 prompt 내용을 임의로 수정하지 않습니다.

### 비밀정보

provider secret은 Windows Credential Manager, OS keychain 또는 별도 secret broker를 사용합니다. DB·업무 artifact·로그·URL·명령행 인자에 실제 키를 저장하지 않습니다. child process에는 요청 시 짧은 수명의 credential reference만 주입하고, 종료 후 폐기합니다.

### 사용량 제한

프로젝트·직원·업무·provider별로 다음을 DB에 기록합니다.

- 분당 요청 수와 동시 실행 수
- 입력·출력 token과 추정 비용
- 일일·월간 budget
- 최대 retry와 최대 실행 시간
- Worktree 디스크 사용량
- 외부 발송 횟수

budget 초과는 새 작업을 `blocked_budget`으로 만들고 자동 우회를 허용하지 않습니다. provider 장애 시 다른 provider로 자동 변경하지 않고 Elvin 승인 또는 명시된 fallback policy를 사용합니다.

### 감사

모델 선택, reasoning level, prompt hash, 도구 요청, 파일 변경, 승인, 외부 메시지, 비용 집계를 append-only audit에 기록합니다. 사용자 화면에는 원문 secret과 내부 토큰을 표시하지 않습니다.

## 14. 위험 요소와 대응

| 위험 | 현재 근거 | V2 대응 |
|---|---|---|
| Codex 모델명이 실제 entitlement와 다름 | `office_models.json`은 UI 목록이고 `office_agent.mjs`는 503 | `model/list`와 실제 inference를 통과한 모델만 enabled |
| DeepSeek slug drift | 현재 코드는 `deepseek-v4.1-flash`, 공식 문서는 `deepseek-flash` | provider catalog 동적 조회와 alias migration |
| Kimi 3.1 Pro 미확인 | 공식 문서의 현재 model list에서 확인되지 않음 | 표시명과 provider slug 분리, `/v1/models` 결과 필수 |
| 두 원장 동시 운영 | legacy/dev 엔진이 공존 | V2는 shadow 후 단일 writer 전환 |
| 중복 Telegram 답장 | 기존 outbox도 unconfirmed 상태가 있음 | immutable origin key, receipt, no auto resend on ambiguity |
| 병렬 파일 충돌 | `pc_pilot.py:28` 동시 경로 오류 | atomic workspace allocation, DB lock, fault injection |
| 무단 도구 실행 | 현재 `ctx.tools.restrict({allow: []})` | explicit tool registry, task-scoped capability token |
| 비용 폭증 | 모델·retry·worker budget 중앙 관리 부재 | per-project budget, rate limit, circuit breaker, approval gate |
| 기억 오염 | 현재 장기 기억이 문서 중심 | source-linked facts, supersedes, confidence, review |

## 15. 최종 판단

V2는 **별도 저장소에서 개발하되, 기존 저장소의 검증된 도메인 규칙과 업무 증거를 읽기 전용 importer로 이전하는 방식**을 추천합니다.

이 판단은 다음 근거에 기반합니다.

1. 기존 원장·Telegram correlation·hash·권한·fixture 업무 흐름은 재사용 가치가 있습니다.
2. 현재 두 엔진의 중복, 실제 Codex 경로 부재, provider 이름 drift, scheduler·Worktree·memory 부재는 같은 저장소에서 기능을 추가할 때 구조적 부채를 확대합니다.
3. 공식 Codex App Server와 SDK는 제품 통합·구독 인증을 지원하는 경로를 제공하지만, 현재 저장소에는 연결 코드가 없습니다.
4. DeepSeek는 공식 OpenAI-compatible API와 model discovery를 제공하므로 초기 실제 연결 probe에 적합합니다.
5. Kimi 3.1 Pro는 현재 공식 문서에서 확인되지 않았으므로 이름을 가정한 구현을 시작하면 안 됩니다.
6. PostgreSQL은 초기 V2의 원장·queue·lease·outbox를 한데 묶는 데 적합하며, 고부하가 확인된 뒤 broker를 추가할 수 있습니다.

V2 개발의 첫 번째 실제 목표는 예쁜 화면이 아닙니다. **실제 Codex·DeepSeek·Kimi capability probe를 통과하고, 외부 발송 없이 한 건의 업무를 직원 제출·독립 검수·Elvin 인수까지 같은 task ID와 artifact hash로 끝내는 것**입니다. 이 vertical slice와 재시작·중복·비용·비밀정보 검증이 통과되기 전에는 V2를 운영 업무판으로 표시하지 않습니다.

