# AI 직원 관리 시스템 전면 코드 감사

감사 기준일은 2026-11-29입니다. 이 감사에서는 소스, 테스트, 설정, 상태 문서를 읽고 로컬 검증 명령만 실행했습니다. 운영 서비스 기동, 외부 서비스 쓰기, 배포, 데이터 삭제, API 키·비밀번호·토큰 확인 및 변경은 수행하지 않았습니다. 민감정보의 실제 값은 기록하지 않았습니다.

## 감사 결론

현재 프로젝트는 화면·로컬 업무 원장·Telegram 메시지 추적·일부 코드 업무 흐름을 검증하는 프로토타입으로는 재사용 가치가 있습니다. 실제 AI 직원 운영 시스템으로 그대로 확장하기에는 실행 엔진, 지속 큐, 모델 어댑터, Worktree, 장기 기억, 장애 복구가 문서 수준에 머물거나 fixture로 대체되어 있습니다.

권장 방향은 전면 폐기 후 재작성도, 현재 구현을 그대로 유지하는 것도 아닙니다. 현재의 원장·권한·해시·응답 연결 규칙과 UI/API 계약을 보존하고, 실제 실행 코어를 별도 모듈로 단계적으로 교체하는 부분 재개발 방식이 가장 합리적입니다. 개발 초기에는 두 엔진의 동작 차이를 줄이고, 새 실행 코어가 안정화되면 레거시 엔진과 fixture 경로를 폐기합니다.

### 검증 결과 요약

| 검증 | 결과 | 의미 |
|---|---:|---|
| `python -B -m compileall -q apps` | 통과 | Python 소스 문법 정상 |
| `node --check apps/scout-office-dev/office_agent.mjs` | 통과 | Node 런처 문법 정상 |
| `dotnet build apps/scout-office-dev/desktop/ScoutOffice.csproj --no-restore -v:minimal` | 통과 | WebView2 데스크톱 프로젝트 빌드 가능 |
| `apps/scout-office` 테스트 | 30/30 통과 | 레거시 원장·서버 회귀 테스트는 통과 |
| `apps/scout-office-dev` 핵심 83개 테스트 | 78 통과, 2 실패, 3 오류 | 동시 파일 경로, 직원 API 계약, Codex 경로, 원격 브리지에 회귀 존재 |
| `codex-design-handoff/proof` | 3개 반응형 검증 실패 | 현재 직원 선택 fixture와 디자인 검증 계약이 불일치 |

확인하지 못한 범위는 실제 Codex 구독 호출, 실제 DeepSeek 운영 키 호출, 실제 Telegram 외부 왕복, PC-모바일 동시 운영, Tailscale·호스팅 네트워크 장애 복구입니다. 현재 코드와 테스트는 이를 증명하지 않습니다.

## 1. 현재 아키텍처 요약

### 저장소 구성

| 경로 | 역할 | 감사 판단 |
|---|---|---|
| `apps/scout-office/` | 이전 범용 업무 엔진, HTTP 서버, SQLite 스키마, 정적 화면 | 현행과 중복된 레거시 엔진 |
| `apps/scout-office-dev/` | 현재 로컬 지휘소, Telegram 원장, 코드 업무, 웹 게이트웨이, 데스크톱 래퍼 | 현행 프로토타입의 중심 |
| `codex-design-handoff/` | 디자인 자산·릴리스·반응형 proof | 실행 코어와 분리되지 않은 별도 산출물 저장소 |
| `hq/`, `state/`, `inbox/`, `projects/`, `reports/` | 역할 헌장, 라우팅, 상태, 승인, 프로젝트 브리핑, 보고 문서 | 운영 규칙은 풍부하나 런타임과 중복 |

### 런타임 흐름

1. `apps/scout-office-dev/server.py`가 `127.0.0.1`에 loopback 전용 HTTP 서버를 열고 업무·상태·문서·모델·백업 API를 제공합니다.
2. `apps/scout-office-dev/r2_forest.py`가 인증·CSRF·Origin 검사를 수행하는 공개 게이트웨이 역할을 하며, 쓰기는 `forest_bridge.py`의 HMAC 브리지를 통해 로컬 origin으로 전달합니다.
3. `apps/scout-office-dev/forest_office.py`가 직원 목록, 직원 설정, 웹 대화의 SQLite 상태와 응답 흐름을 관리합니다.
4. `apps/scout-office-dev/office_telegram.py`가 Telegram polling, 원문·메시지 ID·답장 대상 ID 보존, 한 번만 답장하는 outbox 흐름을 관리합니다.
5. AI 호출은 `apps/scout-office-dev/office_agent.mjs`를 Node subprocess로 실행하는 구조입니다. 현재는 InferHub DeepSeek 경로만 실제로 허용하고 Codex 구독 경로는 503으로 종료합니다.
6. `apps/scout-office-dev/desktop/Program.cs`는 로컬 reader를 WebView2에 표시하는 얇은 WinForms 셸입니다. 실행 엔진이나 원장 자체는 아닙니다.

### 결합도

프론트엔드와 백엔드는 HTTP와 SQLite를 사이에 둔 형태로 보이지만, `forest_office.py`, `r2_forest.py`, `server.py`, `office_telegram.py`가 동일한 데이터 계약과 fixture 가정을 공유합니다. 직원 모델 필드가 추가되면서 기존 API 테스트가 깨진 사례처럼, 스키마·응답 모델·화면 테스트의 버전 관리 경계가 약합니다. `apps/scout-office`와 `apps/scout-office-dev`는 별도 `engine.py`와 `schema.sql`을 갖기 때문에 업무 규칙이 이중화되어 있습니다.

## 2. 실제 작동하는 기능

### 원장과 상태 전이

`apps/scout-office-dev/engine.py`의 `Engine.connect`, `tx`, `scope`, `intake`, `detail`, `claim`, `action`은 SQLite WAL, `BEGIN IMMEDIATE`, 역할·scope 검사, revision/hash/generation 검증, audit/change/outbox 기록을 제공합니다. `schema.sql`의 `immutable_original`, `immutable_revision`, `one_active_task`, `one_active_employee` 제약도 실제로 존재합니다.

이 기능은 로컬 원장과 재현 가능한 fixture 흐름에는 유효합니다. 다만 outbox의 정상 경로는 `unknown_unconnected`로 남고, 실제 세션 증거는 `fixture`일 때만 허용되므로 외부 실행을 증명하지는 않습니다.

### Telegram 원문과 답장 연결

`apps/scout-office-dev/office_telegram.py`의 `private_message`는 private direct message만 허용하고 `message_id`, 원문 답장 대상의 `message_id`, 부모 문구를 보존합니다. `receive`는 `origin/update_id`를 SQLite로 중복 제거합니다. `process_one`은 `reply_parameters.message_id = origin`을 사용하고, 보낸 뒤 답장 대상이 맞는지 검증합니다. 따라서 같은 원문에 한 번만 답한다는 로컬 원장 규칙은 구현되어 있습니다.

실제 Telegram 계정으로 외부 왕복했다는 증거는 이 감사에서 확인하지 못했습니다. `receive_loop`는 polling 구조이고 webhook 구현은 없습니다.

### 코드 업무 fixture 흐름

`apps/scout-office-dev/code_office.py`의 `prepare_directive`, `assign`, `reserve`, `integrate`, `finalize`, `drain`은 업무 단위·파일 footprint·lease·충돌 대기·제출·검수·인수 흐름을 갖습니다. `code_council.py`의 `independent_opinion`, `resolve`는 독립 의견과 불일치 재검토를 표현합니다. 이 경로는 fixture 파일과 결정 규칙을 검증하는 데는 쓸 수 있으나, 실제 Codex/DeepSeek 세션을 실행하지 않습니다.

### 인증 게이트웨이와 데스크톱 셸

`r2_forest.py`와 `forest_bridge.py`는 인증, CSRF, Origin, HMAC 서명, nonce replay 방지, 요청 만료 검사를 구현합니다. `Program.cs`는 WebView2 빌드가 가능하고 브라우저 열기 메뉴를 제공합니다. 이 계층은 유지 가치가 높지만, 실제 업무 실행을 보장하지는 않습니다.

## 3. 미완성 및 작동하지 않는 기능

### 실제 AI 모델 호출

`apps/scout-office-dev/office_agent.mjs`의 `run`은 `selected.provider !== 'inferhub'`이면 실패합니다. `office_models.json`에는 GPT-6.2 Sol/Astra, GPT-6.1 Sol, GPT-6.0 Astra/Sol이 있으나 이 모델들은 `codex_subscription`과 `codex-cli`로 표시되고 `Codex 구독 경로 준비/연결 필요` 상태입니다. `office_telegram.py:model_answer`도 같은 경우 503을 반환합니다. 따라서 직원별 Codex 구독 모델 선택 UI가 있어도 실제 Codex 실행 경로는 연결되지 않았습니다.

DeepSeek는 `~/AppData/Local/DeepSeek-Harness-CLI` 패키지와 `DSH_INFERHUB_API_KEY`를 이용하는 subprocess 경로가 있습니다. 이 감사에서는 실제 키를 사용하지 않았고 운영 호출 성공도 확인하지 않았습니다.

### 총괄·팀장 의사결정

`code_council.py`는 fixture 의견 조정기입니다. 현재 `LEADS = ('fixture-reviewer-2','fixture-reviewer-3')`이고 레거시 `fixture-reviewer-1`이 정의되어 있어 문서의 “팀장 3명 독립 의견”과 런타임 인원 구성이 일치하지 않습니다. Elvin을 포함한 실제 독립 모델 세션, 3자 토론, 근거 인용, 최종 결정의 모델 실행은 구현되어 있지 않습니다.

### 병렬 업무와 재시작 복구

`schema.sql`의 `one_active_employee`는 동일 직원의 활성 업무 복수 실행을 막습니다. `code_office.py:reserve`는 서로 다른 파일 footprint의 fixture part를 겹쳐 실행할 수 있지만, 중앙 스케줄러나 프로세스 외부의 durable lease queue는 없습니다. `office_telegram.py`의 SQLite queue는 재시작 시 미완료 단계 일부를 재개할 수 있으나, 모델 subprocess, 외부 전송, 코드 Worktree 실행을 모두 복구하는 일반 스케줄러는 없습니다.

### Git Worktree

소스에서 `git worktree add`, `git worktree remove`, 안전한 merge, 충돌 복구를 실행하는 구현을 찾지 못했습니다. 관련 문구는 `hq/APPROVALS.md`, `hq/DECISIONS.md`, `hq/STATUS-BOARD.md` 등 문서·이력에만 있습니다.

### 장기 기억과 프로젝트 접근

`hq/MEMORY-PROTOCOL.md`, `state/cto-council.json`, `state/projects.json`은 기억·프로젝트·Aside 세션을 문서화합니다. 앱 DB의 `objects`, `documents`, `report_cursors`, `reports`는 저장 테이블이지, 직원별 episodic/semantic memory 검색·요약·보존 정책을 구현한 서비스가 아닙니다. `state/projects.json`의 일부 프로젝트 경로도 저장소 밖을 가리키며, 앱이 이를 동적으로 열어 작업하는 구현은 확인되지 않았습니다.

### Skill, Hook, MCP, Plugin, Subagent

이 저장소에는 역할·절차 문서와 Skill 문서가 있으나, 런타임에서 MCP/plugin/subagent/Aside를 호출하는 어댑터는 확인되지 않았습니다. 특히 `office_agent.mjs` 첫 문서 주석은 Telegram credential, persistent chat, MCP, browser, host tools가 없다고 명시하고 `ctx.tools.restrict({allow: []})`를 적용합니다. 따라서 문서상의 운영 모델과 코드 실행 경계가 분리되어 있습니다.

## 4. 기술 부채와 구조적 문제

1. **두 엔진의 규칙 중복**: `apps/scout-office/engine.py`와 `apps/scout-office-dev/engine.py`가 서로 다른 스키마·서버·테스트를 갖습니다. 수정이 한쪽에만 반영될 위험이 큽니다.
2. **모델 카탈로그와 런타임 불일치**: `code_models.py`, `office_models.json`, `office_agent.mjs`가 서로 다른 모델 집합과 provider 제약을 표현합니다. UI에서 선택 가능한 모델과 실행 가능한 모델이 다릅니다.
3. **fixture와 운영 경로 혼재**: `local_fixture_only`, `unknown_unconnected`, `paused=True`가 정상 원장 경로에 포함되어 실제 완료와 시뮬레이션 완료를 같은 API 모델로 표현합니다.
4. **응답 계약 drift**: `forest_office.save_staff`가 `reasoningEffort`, `avatar`, `modelProvider`, `modelStatus`를 반환하면서 기존 테스트가 예상한 `{id, revision, model, instructions}` 계약을 깨뜨렸습니다.
5. **동시성 경로의 파일 안전성**: `test_internal_route.PrivateRouteTests.test_offline_one_ticket_even_across_keys_workers_and_restart`에서 `pc_pilot.py:28`의 `unexpected redirected work folder` 오류가 발생했습니다. 동시 intake 또는 실행 폴더 결정이 원자적으로 보호되지 않은 것으로 보입니다.
6. **서브프로세스 중심 실행**: JSON 한 번 입력·한 번 출력 모델 호출은 단순하지만, 장기 세션, 중간 이벤트, 취소, timeout 이후 재개, 도구 승인, 부분 결과를 표현하기 어렵습니다.
7. **스케줄러 부재**: SQLite 상태는 있으나 예약, lease heartbeat, retry backoff, dead-letter, worker health, graceful shutdown을 담당하는 중앙 실행기가 없습니다.
8. **문서와 운영 상태의 중복**: `hq/`, `state/`, `inbox/`, `reports/`가 실제 앱 DB와 별도로 상태를 기록합니다. 어느 것이 단일 진실인지 코드상 강제되지 않습니다.
9. **디자인 proof의 고정 가정**: `codex-design-handoff/proof/test_field_office.py`는 `#staffSelect`에서 `팀장 3 · 독립 검수`를 기대하지만 현재 fixture는 비어 있거나 disabled 상태여서 반응형 테스트가 모두 실패했습니다.

## 5. 모듈별 재사용 가능성 평가

| 모듈 | 판단 | 근거와 조치 |
|---|---|---|
| `apps/scout-office-dev/engine.py`, `schema.sql` | 개선 | transaction, scope, hash, audit, immutable trigger는 재사용합니다. 실제 실행 상태·outbox·lease 모델을 새 코어에 맞게 확장합니다. |
| `apps/scout-office/` | 이전 후 제거 | 30/30 테스트는 통과하지만 dev 엔진과 중복입니다. 필요한 migration·backup·권한 규칙만 이전하고 새 코어 안정화 뒤 제거합니다. |
| `code_office.py` | 유지 후 개선 | footprint, 예약, 충돌 대기, 검수 순서는 유용합니다. 실제 Worktree와 scheduler를 주입할 수 있게 분리합니다. |
| `code_council.py` | 유지 후 재개발 | 의견·재검토 자료구조는 유지하고, 실제 3개 독립 세션과 모델 adapter를 새로 연결합니다. |
| `code_jobs.py` | 이전 | fixture 작업 생성기는 계약 테스트용으로 남기고 운영 실행기와 분리합니다. |
| `office_agent.mjs` | 재개발 | InferHub 단일 subprocess 런처입니다. Codex subscription, DeepSeek, timeout, streaming, tool policy를 공통 adapter API로 새로 설계합니다. |
| `office_telegram.py` | 유지 후 개선 | 원문·reply ID·중복 제거·outbox 의미는 보존합니다. polling adapter, 전송 retry, durable worker를 분리합니다. |
| `project_orders.py` | 개선 | 프로젝트별 담당자·review 흐름은 재사용합니다. 중앙 scheduler와 project registry를 주입하고 텍스트 alias 의존을 제거합니다. |
| `forest_office.py` | 개선 | 직원 설정·chat state·avatar 모델은 유지합니다. API schema를 버전화하고 실행 코어와 UI state를 분리합니다. |
| `forest_bridge.py`, `r2_forest.py` | 유지 후 개선 | 인증·HMAC·replay 방지는 재사용합니다. origin 내부 호출과 public gateway의 계약을 명시적으로 버전화합니다. |
| `server.py` | 개선 | loopback/health/backup API는 유지합니다. 업무 실행은 server request thread에서 분리하고 scheduler API로 보냅니다. |
| `desktop/Program.cs` | 유지 | 얇은 WebView2 셸로 충분합니다. 로컬 서버 lifecycle과 종료 시 graceful drain만 보강합니다. |
| `codex-design-handoff/` | 유지·정리 | UI 자산과 acceptance proof는 유지하되, 오래된 release 산출물과 실행 로직을 분리합니다. |
| `hq/`, `state/`, `inbox/`, `reports/` | 이전 | 운영 헌장과 승인 정책은 유지합니다. 상태·기억·라우팅은 기계 판독 가능한 control-plane DB/API로 이전합니다. |
| supervisor/updater 스크립트 | 개선 | 읽기 전용 점검과 배포 보조는 유지하되, 제품 실행 경로와 분리합니다. |

## 6. 유지·부분 재개발·전면 재개발 비교

### 현재 유지

가장 빠르지만 실제 Codex 경로, Worktree, scheduler, memory가 없는 상태가 지속됩니다. 두 엔진과 fixture/운영 혼합으로 운영 장애 원인을 추적하기 어렵습니다. 운영 시스템으로 추천하지 않습니다.

### 부분 재개발

기존 SQLite migration, 인증 gateway, Telegram 원문 연결, UI 계약, backup/restore를 보존하고 `Execution Core`만 새로 넣습니다. API와 이벤트 계약을 먼저 고정할 수 있어 데이터 손실 위험과 전환 비용이 가장 낮습니다. 권장 방식입니다.

### 전면 재개발

새 도메인 모델·scheduler·adapter·memory를 한 번에 만들 수 있지만, 현재 원장에 축적된 업무번호·revision·reply 연결·검증 규칙을 다시 구현해야 합니다. 운영 데이터와 UI 계약을 동시에 바꾸는 위험이 커 현재 단계에서는 추천하지 않습니다.

## 7. 추천 아키텍처

```text
Elvin ingress (Telegram/Web)
        |
        v
Task Gateway + Idempotency
        |
        v
Durable Task Ledger / Event Log / Outbox
        |
        v
Central Scheduler + Leases + Retry/DLQ
        |
  +-----+------------------+
  |                        |
  v                        v
Council Service       Project Worker Service
(Elvin/Levi/Hange)    (employee + worktree)
  |                        |
  +-----------+------------+
              v
Model Adapter Layer
(Codex subscription / DeepSeek / fixture)
              |
              v
Artifacts + Tests + Independent Review
              |
              v
Elvin final receipt -> original message reply
```

구체적인 설계 기준은 다음과 같습니다.

- **단일 창구**: Telegram과 웹은 같은 `Task Gateway`에 연결하고, origin message ID와 업무번호를 필수 correlation key로 둡니다.
- **독립 판단**: Elvin과 Levi가 각각 독립 session ID, model, reasoning effort, prompt snapshot, evidence set을 갖습니다. 불일치하면 Hange가 원근거만 받아 독립 판단하고, 최종 결정은 결정 로그로 남깁니다.
- **모델 설정**: 직원 기본 모델과 업무별 override를 별도 immutable revision으로 기록합니다. Codex subscription과 DeepSeek는 동일한 `ModelAdapter` 인터페이스를 사용하고 provider별 자격증명은 OS secret store에서만 읽습니다.
- **업무 세션**: 업무마다 durable session/attempt/event를 만들고, streaming chunk·tool request·approval·cancel·timeout을 이벤트로 기록합니다. 현재의 한 번에 JSON 한 개를 반환하는 런처는 compatibility adapter로만 남깁니다.
- **병렬 실행**: 직원 단위 직렬화가 필요한 업무와 병렬 가능한 업무를 정책으로 분리합니다. 파일 footprint, project lock, resource lock을 scheduler가 보유하고 lease 만료 시 안전하게 재큐잉합니다.
- **Worktree**: `WorktreeService`가 업무번호별 경로 생성·검증·정리·base commit·merge preview·충돌 상태를 DB에 기록합니다. 절대 경로와 branch 이름을 입력 검증하고 자동 삭제는 보존 정책 뒤에 둡니다.
- **기억**: 프로젝트 기억, 직원 작업 기억, 회의 기억을 분리하고 원문·요약·출처·보존 기간을 저장합니다. 검색 결과에는 source event ID를 붙여 hallucination 검증이 가능해야 합니다.
- **검수**: 직원 제출 → 독립 테스트 → 팀장 검수 → Elvin 인수의 상태를 단일 event log로 만들고, 같은 artifact hash인지 서버가 강제합니다.
- **UI/실행 분리**: React/정적 화면은 versioned API와 event stream만 소비하고, scheduler·model·Worktree·memory는 별도 Python 서비스 또는 프로세스로 분리합니다.
- **운영 접근**: 데스크톱은 local gateway client로, 모바일은 동일한 authenticated public gateway로 접근합니다. PC 창을 닫아도 scheduler와 gateway가 별도 서비스로 살아 있어야 합니다.

## 8. 단계별 이전 및 개발 계획

### 0단계: 계약 고정

현재 `Engine.detail`, Telegram `snapshot`, staff/chat API의 입력·출력 schema를 문서화하고 contract test를 추가합니다. 기존 업무번호, origin/reply ID, revision/hash를 migration key로 확정합니다.

### 1단계: 단일 원장 통합

`apps/scout-office`와 `apps/scout-office-dev`의 중복 테이블을 하나의 versioned schema로 통합합니다. 기존 DB를 읽기 전용으로 백업하고, dev engine이 legacy rows를 읽는 migration reader를 둡니다.

### 2단계: ModelAdapter

InferHub DeepSeek adapter를 기존 fixture 뒤에 붙이고, Codex subscription adapter를 별도 capability로 구현합니다. 모델 선택 UI는 adapter health와 capability를 조회해 실제 실행 가능한 항목만 표시합니다. 실제 키는 OS credential store에서만 읽고 로그에는 provider·model·request ID만 남깁니다.

### 3단계: durable scheduler와 세션

task, attempt, lease, retry, dead-letter, cancel, heartbeat를 추가합니다. 기존 `outbox`와 `attempts`는 scheduler 이벤트로 확장하고, subprocess 종료·PC 창 종료·네트워크 단절을 재현하는 장애 테스트를 만듭니다.

### 4단계: Worktree와 코드 업무

`code_office.py`의 footprint/acceptance 규칙을 새 worker service로 이전합니다. Worktree 생성·병합 preview·충돌 대기·정리 정책을 구현하고, 서로 다른 scope 병렬 테스트와 같은 scope 직렬 테스트를 분리합니다.

### 5단계: Council과 기억

Elvin/Levi/Hange 각각의 독립 session과 prompt/evidence snapshot을 저장합니다. 프로젝트·직원 기억을 source event와 함께 저장하고, 회의 결론이 실제 업무번호로 연결되는지 검수합니다.

### 6단계: 전환과 정리

Telegram 한 건을 shadow mode로 새 코어에 전달하되 외부 답장은 하지 않고 결과·hash·reply target만 비교합니다. 동등성이 확인되면 한 건씩 live 전환하고, 레거시 engine·fixture-only completion·오래된 proof release를 제거합니다.

## 9. 위험 요소 및 해결 방향

| 위험 | 근거 | 해결 방향 |
|---|---|---|
| 같은 업무에 중복 답장 | `process_one`은 로컬에서 방지하지만 외부 재시도 상태가 분리됨 | origin/reply idempotency key와 전송 receipt를 단일 원장에 둠 |
| 모델 provider 불일치 | `office_models.json`은 Codex를 노출하지만 `office_agent.mjs`는 InferHub만 허용 | capability 기반 모델 카탈로그와 adapter contract test |
| 파일 충돌·데이터 손상 | `pc_pilot.py:28` 동시 테스트 오류 | 업무번호별 workspace lock, atomic directory creation, restart test |
| 직원 설정 API 파손 | `forest_office` extra fields로 기존 테스트 실패 | versioned response schema와 backward-compatible reader |
| PC 창 종료 시 업무 중단 | `Program.cs`는 reader UI만 닫음 | scheduler/gateway를 독립 서비스로 분리하고 graceful drain 구현 |
| 상태 문서와 DB drift | `hq/`, `state/`, SQLite가 병존 | DB를 machine truth로 정하고 문서는 projection으로 생성 |
| 실제 키 노출 | secret은 Credential Manager에서 읽지만 여러 subprocess 경계를 통과 | secret broker, 최소 환경변수, redacted logs, rotation 절차 |
| 모바일 운영 불확실성 | R2 mobile test가 실패하고 Tailscale/호스팅 실운영 미검증 | API contract, mobile browser E2E, network outage test |
| 작업 기억 환각 | memory는 문서에만 있고 source retrieval 없음 | 모든 기억에 source event/hash를 저장하고 답변에 provenance 연결 |

## 10. 최종 추천

**추천은 “현행 UI·원장·인증·Telegram correlation을 보존한 부분 재개발”입니다.**

판단 근거는 다음과 같습니다.

1. 현재 원장과 권한·hash·reply target 규칙은 이미 코드와 30/30 레거시 테스트로 검증되어 재작성 비용을 감수할 이유가 없습니다.
2. `apps/scout-office-dev`는 업무 상세, fixture council, 파일 footprint, Telegram 원문 보존 등 새 시스템의 도메인 재료를 갖고 있습니다.
3. 반면 Codex 실행, 실제 3자 판단, 중앙 scheduler, Git Worktree, 장기 기억, 장애 복구는 핵심 운영 기능인데 구현 또는 실운영 증거가 없습니다.
4. `apps/scout-office-dev` 83개 핵심 테스트에서 2개 실패와 3개 오류가 발생했고, 이는 단순 UI 문제를 넘어 동시성·계약·provider·gateway 경계의 결함을 보여줍니다.
5. 두 엔진을 동시에 유지하면 같은 업무의 상태 규칙과 모델 계약이 계속 갈라지므로 새 실행 코어를 안정화한 뒤 레거시 엔진을 제거해야 합니다.

따라서 다음 구현 순서는 `계약 고정 → 원장 통합 → ModelAdapter → durable scheduler → Worktree → Council/Memory → shadow 전환`으로 확정하는 것이 적절합니다. 현재 감사에서 확인되지 않은 실제 Codex·DeepSeek·Telegram·모바일 운영 성공은 이 단계들의 독립 검증이 끝나기 전까지 완료로 기록하면 안 됩니다.

