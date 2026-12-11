# Roadmap

## 현재 위치 (2026-12-11)

Phase 0~5와 Gate B-0를 모두 마쳤다(Gate별 근거는 `PROGRESS.md` "Gate 이력"). 그 뒤의 일은 이 로드맵이 아니라 `DECISIONS.md`(D-027 이후), `WORKCRAFT_LAYER.md` 4절 "남은 일", `PROGRESS.md`에서 관리한다. 가장 최근 변화는 단일 오케스트레이터 전환(D-043~D-046, 2026-12-11 운영 반영)이다.

아래 각 Phase는 계획 당시 기록이다. "main 자동 병합 금지·차단", "사람 병합 gate", "Council은 fixture 경로 유지" 같은 항목은 그 단계의 계약이고, 이후 결정(D-033·D-034 자동 합병, D-046 사전 회의 기본 꺼짐)으로 지금 동작은 다르다.

## Phase 0 · Rust 문서와 Model Probe · 완료

- V2 문서를 정본으로 선언한다.
- Rust-first 실행 뼈대와 Rust Probe를 정본으로 둔다.
- SQLite-first, `v2/` 격리, main 자동 병합 금지를 고정한다.
- Task와 Run, 정책 4상태, Goal 변경 분류, Council packet 계약을 고정한다.
- 실제 자격 증명 없이 Rust Probe 오류 분류와 strict exit를 결정론적으로 검증한다.
- 기존 Python Probe는 Rust 동등성 테스트 전까지 historical reference로 보존한다.
- Gate A로 진입하기 위한 문서·Probe 검증을 완료했다.

## Phase 1 · 로컬 Core MVP · 완료

Phase 1은 로컬 CLI + SQLite + deterministic fixture Council Gate A다.

- 약 10개 이내의 Core MVP 테이블
- Project와 Goal Version
- Task와 Run 분리
- 정책 4상태
- Artifact와 Review
- append-only Events
- main 자동 병합 차단
- agree·disagree Council과 Elvin 최종 결정
- Goal Version 변경 분류와 미착수 Task 재계획
- 직원 모델 Snapshot, parent Run 연결과 중복 요청 idempotency

Phase 1의 전체 흐름은 `cargo run -- demo`로 검증한다. 실제 Provider와 외부 서비스는 호출하지 않는다.

Telegram, 실제 Provider 업무 실행, Worktree 생성, Handover, Memory, 병렬 실행은 Phase 1에 포함하지 않는다.

Core MVP의 확장 후보 경로인 `v2/app`, `v2/migrations`, `v2/tests`, `v2/ops`는 이 단계의
문서 계약으로만 남기고, 실제 디렉터리 생성은 해당 기능을 시작할 때로 미룬다.

## Gate B-0 · Provider Adapter 계약 · 완료

- `ModelRequest`, `ModelResponse`, `ProviderError`, `Readiness` 공통 계약
- `ModelProvider` trait와 fixture·Codex·InferHub adapter 분리
- Codex `exec` subprocess의 timeout, stdout·stderr, env allowlist와 exit 분류
- InferHub reqwest HTTP transport와 JSON 응답 정규화
- 환경 변수 alias 우선순위와 exact model ID 확인
- requested model과 observed model drift 기록
- fake transport와 deterministic subprocess fixture 테스트
- readiness에서 외부 호출 없이 누락 설정을 BLOCKED로 반환

Gate B-0 당시 Core Council은 adapter를 자동 호출하지 않고 fixture 경로를 유지했다(실제 모델 Council은 Gate B-2부터).

## Phase 2 · 실제 Model Probe와 최소 Run · 완료

- 실제 Codex·DeepSeek·Kimi capability probe
- provider/model/reasoning snapshot
- 외부 발송 없는 실제 개발 Run 한 건
- 직원 제출, deterministic review, Elvin 인수
- 재시작·timeout·중복 입력 검증

실제 provider가 BLOCKED면 해당 provider 기능은 멈추고, 이미 통과한 Core MVP Gate A는 유지한다.

## Phase 3 · 실행 격리 · 완료

- Worktree metadata 이후 실제 Worktree
- 독립 session과 scope 검증
- 동일 직원 복수 Run
- test runner와 review evidence
- 후속 Handover
- 저장소별 Merge Queue와 사람 병합 gate

## Phase 4 · 채널·기억·복구 · 완료

- Telegram ingress와 원래 메시지 receipt
- source-linked Memory와 explicit memory
- lease, retry, blocked recovery
- project assignment와 employee handover
- 모바일 API 접근

## Phase 5 · PWA와 제품 디자인 · 완료

Core와 실제 Run이 검증된 후 PWA를 추가했다.

- Project summary, Goal, Council, Run, Review, 로그와 status 화면
- PC·모바일 authenticated API
- 조사병단 테마와 반응형 UI
- 접근성·오류·모달 검수

조사병단 테마 PWA는 Gate F에서 들어갔고, 이후 화면 변경은 `DECISIONS.md` D-032·D-035·D-041과
`DESIGN.md`를 따른다.

## 후속 후보

- PostgreSQL과 독립 Worker
- Redis 또는 별도 broker
- pgvector와 고급 Memory 검색
- Hermes·Plugin·research·marketing·browser adapter
- 분산 Scheduler와 대규모 병렬 실행
