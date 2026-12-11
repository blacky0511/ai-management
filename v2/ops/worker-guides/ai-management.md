## 저장소 지도
- `v2/src/`: V2 코어(Rust 단일 바이너리). `core.rs` 원장·상태, `council.rs` 원탁회의, `worker.rs` 워커 실행·검증, `isolation.rs` 배정·작업 폴더·병합 대기열, `channels.rs` 텔레그램, `memory.rs` 기억, `recovery.rs` 복구, `server.rs` 로컬 HTTP API, `cli.rs` 명령줄, `providers/` 모델 연결
- `v2/assets/`: 지휘소 화면(PWA) 정적 파일. 바이너리에 내장된다
- `v2/*.md`: 설계·결정 정본 문서(`DECISIONS.md`, `PROGRESS.md` 등)
- `v2/probes/`: Python 점검 스크립트와 unittest
- `v2/ops/`: 운영 실행 스크립트와 워커 지침 원고
- `codex-design-handoff/`: 디자인 핸드오프 자료. V2 코드가 아니다

## 작업 규칙
- 모든 코드·DB·운영 스크립트는 `v2/` 안에 둔다. 삭제된 V1 구조(`apps/`, `hq/`, `state/`)를 되살리거나 참조하지 않는다.
- `Cargo.lock`을 바꾸지 않는다. 검증이 `--locked`로 돌고, HTTP 서버도 외부 프레임워크 없이 표준 라이브러리 `TcpListener`로 구현되어 있다.
- 상태를 바꾸는 코드는 같은 트랜잭션 안에서 `events`에 기록을 남긴다. `events`는 추가 전용이다.
- 원장 스키마는 추가만 한다(`CREATE TABLE IF NOT EXISTS`). 기존 테이블·열을 바꾸거나 지우지 않는다. 이전 바이너리가 같은 DB 파일을 계속 쓴다.
- 자동 재수정, 다른 모델로의 전환(fallback), 기준 브랜치 자동 합병은 코어에 이미 있는 경로(`autopilot.rs`의 재수정 한도, `routing.rs`의 프로바이더 전환, `merge.rs`의 합병과 보류 조건)에서만 일어난다. 과제가 명시하지 않으면 이 경로의 한도·기본값·환경변수 스위치·보류 조건을 바꾸지 않고, 같은 일을 하는 새 경로도 만들지 않는다. `git push`를 하는 코드는 넣지 않는다.
- 옛 동작을 되살리는 환경변수 스위치와 그 코드 경로(`V2_AUTO_PRE_COUNCIL`, `V2_AUTO_MOA_180`, `V2_AUTO_MERGE_HOLD_MODE` 등)를 지우지 않는다.
- 원탁 3인의 모델·시간 제한 기본값은 과제가 명시하지 않으면 바꾸지 않는다.
- 모델의 원본 응답 전체, 추론 과정, API 키·토큰을 저장하거나 출력하는 코드를 넣지 않는다.
- CLI 실행 파일 경로를 Rust 소스에 고정하지 않는다. 환경 변수로 받는다.
- `v2/assets/**`는 화면 디자인 작업이 따로 진행 중이다. 과제가 명시하지 않으면 고치지 않는다.
- 테스트는 각 모듈 끝의 `#[cfg(test)] mod tests`에 둔다. 실제 모델·네트워크를 부르지 않고 가짜 provider와 임시 git 저장소를 쓴다.
- 경고가 하나라도 있으면 검증에 실패한다(`cargo fmt --check`, clippy `-D warnings`).

## 디자인 시스템 (`v2/DESIGN.md` 정본)
- 테마: 조사병단 지휘소 — 양피지(`--parchment: #f3ead8`)·딥그린(`--scout-green: #1d3b2c`)·황동(`--brass: #c29642`) + 야간 다크모드(`#0f1c16` / `#13251c`).
- 폰트: `Paperlogy` 단일 UI 폰트(`--font-ui`), 모서리 `--radius: 10px`.
- 규칙: 다크모드(`:root:has(> head > meta[name="color-scheme"][content="dark"])` + `prefers-color-scheme`) 대비를 반드시 함께 맞춘다. `v2/assets/*` 수정 시 `v2/assets/index.html`의 `?v=` 캐시 버전을 올린다.
- UI 작업 전 `v2/DESIGN.md`를 먼저 읽고 AI 슬롭(보라 네온 그라데이션·뻔한 3단 카드·임의 색상)을 쓰지 않는다.
