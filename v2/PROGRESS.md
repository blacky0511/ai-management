# V2 Progress

이 문서는 `ai-management` V2의 Gate별 진행 상태, 동결된 계약, 최근 검증 결과와 운영 상태를 기록하는 정본이다.

## 현재 상태 요약

- **전체 로드맵 구현 상태 (Phase 0 ~ Phase 5 / Gate A ~ Gate F + Telegram 실연동 데몬)**: **완료 (`PASS`)**
- **검증 현황**: `cargo fmt --check` PASS · `cargo clippy --locked --all-targets -- -D warnings` PASS · `cargo test --locked` **131 passed; 0 failed** · `python -m unittest discover -s v2/probes` **13 passed; 0 failed** (오프라인 `--locked`, 신규 외부 크레이트 0개)
- **현재 Blocker**: 없음 (`V2_TELEGRAM_BOT_TOKEN` 주입 시 `telegram daemon` 즉시 실연동 가능, 외부 저장소 본체 `git worktree` 분기 및 라이브 Codex/InferHub 실행도 환경 변수 주입 후 즉시 실행 가능)

---

## 동결된 계약 (변경 금지)

| 역할 | `provider_id` | `model_id` | 기본 Timeout | Fallback | 실행 모드 |
|---|---|---|---|---|---|
| Elvin | `openai-codex` | `gpt-6.1-sol` | `90s` | `none` | `CouncilReview` (빈 임시 디렉터리 + `read-only`) |
| Levi | `inferhub` | `deepseek-v4.1-flash` | `60s` | `none` | `CouncilReview` (압축 컨텍스트) |
| Hange | `inferhub` | `kimi-k3.1-pro` | `120s` (선택적 `180s` override) | `none` | `CouncilReview` (불일치 시 최대 1회, 압축 입력) |
| Worker | 배정 스냅샷 기준 | 배정 스냅샷 기준 | `TimeoutPolicy` 계층 | `none` | `WorkerExecution` (격리 Git Worktree + `workspace-write`) |

- Desktop 번들 `codex.exe` (`0.171.0-alpha.13.2`) 경로는 `V2_CODEX_COMMAND` 환경 변수로만 주입한다 (Rust 소스 하드코딩 금지).
- `CodexAppServerAdapter`는 `experimental` / `BLOCKED` 상태를 유지한다.
- 자동 retry, 자동 fallback, `main` 자동 병합, `git commit`, `git push`, `v2/**` 밖 수정, raw reasoning 및 secret 저장·출력을 모두 금지한다.

---

## Gate 이력 (전체 완료)

| Gate | 범위 | 상태 | 핵심 검증 근거 |
|---|---|---|---|
| **Phase 0** | V2 문서 정본 + Rust-first Model Probe | **PASS** | 결정론적 오류 분류·strict exit 검증, `v2/` 격리 고정 |
| **Gate A** | 로컬 Core MVP (SQLite Ledger + Fixture Council + CLI) | **PASS** | 10개 Core 테이블, append-only Events, `ready_for_human_merge` 고정 |
| **Gate B-0** | `ModelProvider` trait + Codex/InferHub Adapter 경계 | **PASS** | Fake transport, readiness fail-closed, requested/observed drift 추적 |
| **Gate B-1** | 실제 Provider Probe + 모델 식별 상태 보정 | **PASS** | `verified` / `unobserved` / `mismatch` 분리, Elvin `gpt-6.1-sol` + Levi + Hange probe 통과 |
| **Gate B-2** | 최소 실제 3자 Council dry-run | **PASS** | 독립 분석, 구조화 `CouncilPacket`, raw reasoning 비저장 |
| **Gate B-2.1** | Timeout 계층 + 구조 비교 + 실행 모드 격리 + Hange 압축 + Live Regression | **PASS** | Live 1회 통과 (Elvin `27.8s` → Levi `8.1s` → Hange `48.3s`, `3819B` → Elvin 최종 `34.0s`), `council_provider_attempts` 감사 |
| **Gate C** | 최소 단일 Worker Run (Worktree 격리 + Artifact + Review + `ready_for_human_merge`) | **PASS** | 실제 격리 Git Worktree 1회 End-to-End 통과 (`worktree_isolated=true`, `main_branch_unchanged=true`, 4단계 Cargo 게이트 통과) |
| **Gate D** | Phase 3 실행 격리 확장 (`v2/src/isolation.rs`, `ProviderWorkerExecutor`) | **PASS** | `worktrees` 수명주기, `project_assignments` 4단계 모델 해석, 동일 직원 다중 Run 세션 격리, 6단계 Handover 수락 receipt, `merge_queue` 사람 병합 게이트, `tool_executions` 감사 |
| **Gate E** | Phase 4 채널·기억·복구 (`channels.rs`, `memory.rs`, `recovery.rs`) | **PASS** | Telegram 8개 명령 파서 + 중복 멱등성 + outbox 승인 게이트 + `getUpdates`/`sendMessage` 실연동 폴링 데몬(`telegram_poll_state` 커서·토큰 마스킹), Source-Linked Memory allowlist + 비밀값 차단(`ask_user`) + 불변 개정(`supersedes`), Run Lease 만료 회수 및 `parent_run_id` 자식 Run 복구 |
| **Gate F** | Phase 5 인증 로컬 API + 조사병단 테마 반응형 PWA (`server.rs`, `v2/assets/**`) | **PASS** | 무의존성 `TcpListener` Bearer 인증 `/api/v1/**` API (47개 라우트, Telegram readiness/sync-once 포함, `full_lifecycle_api_endpoints_work_end_to_end` E2E 통과), 조사병단 테마 7개 화면 반응형 PWA + `/concepts` 시안 2 무대 실시간 API 연동 (`360px`~데스크톱, 접근성, `crest.svg` 오리지널 자산 + `ASSET_LICENSES.md`) |

---

## 주요 CLI 실행 방법

```text
# Gate A~F 전체 검증
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked

# 조사병단 지휘소 PWA + 인증 API 기동
cargo run -- --db-path v2-core.sqlite3 serve --bind 127.0.0.1:8787

# Telegram Bot 실연동 준비 상태 확인 / 1회 동기화 / 상시 데몬 기동
cargo run -- --db-path v2-core.sqlite3 telegram readiness
cargo run -- --db-path v2-core.sqlite3 telegram sync-once
cargo run -- --db-path v2-core.sqlite3 telegram daemon --poll-interval-ms 1500
```
