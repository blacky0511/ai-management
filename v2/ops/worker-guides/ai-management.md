## 저장소 지도
- `v2/src/`: V2 코어(Rust 단일 바이너리). `core.rs` 원장·상태, `council.rs` 원탁회의, `worker.rs` 워커 실행·검증, `isolation.rs` 배정·작업 폴더·병합 대기열, `channels.rs` 텔레그램, `memory.rs` 기억, `recovery.rs` 복구, `server.rs` 로컬 HTTP API, `cli.rs` 명령줄, `providers/` 모델 연결
- `v2/assets/`: 지휘소 화면(PWA) 정적 파일. 바이너리에 내장된다
- `v2/*.md`: 설계·결정 정본 문서(`DECISIONS.md`, `PROGRESS.md` 등)
- `v2/probes/`: Python 점검 스크립트와 unittest
- `v2/ops/`: 운영 실행 스크립트와 워커 지침 원고
- `apps/`, `hq/`, `state/`, `inbox/`, `projects/`, `reports/`: V1 운영 자료. V2 코드가 아니다

## 작업 규칙
- V2 코드는 V1(`apps/**`, `hq/**`, `state/**`)의 코드·DB를 불러 쓰지 않는다.
- `Cargo.lock`을 바꾸지 않는다. 검증이 `--locked`로 돌고, HTTP 서버도 외부 프레임워크 없이 표준 라이브러리 `TcpListener`로 구현되어 있다.
- 상태를 바꾸는 코드는 같은 트랜잭션 안에서 `events`에 기록을 남긴다. `events`는 추가 전용이다.
- 원장 스키마는 추가만 한다(`CREATE TABLE IF NOT EXISTS`). 기존 테이블·열을 바꾸거나 지우지 않는다. 이전 바이너리가 같은 DB 파일을 계속 쓴다.
- 모델 자동 재시도·자동 대체(fallback), 기준 브랜치 자동 병합·커밋·push를 하는 코드를 넣지 않는다. 원탁회의 역할별 모델·시간 제한(`PROGRESS.md` "동결된 계약" 표)을 바꾸지 않는다.
- 모델의 원본 응답 전체, 추론 과정, API 키·토큰을 저장하거나 출력하는 코드를 넣지 않는다.
- CLI 실행 파일 경로를 Rust 소스에 고정하지 않는다. 환경 변수로 받는다.
- `v2/assets/**`는 화면 디자인 작업이 따로 진행 중이다. 과제가 명시하지 않으면 고치지 않는다.
- 테스트는 각 모듈 끝의 `#[cfg(test)] mod tests`에 둔다. 실제 모델·네트워크를 부르지 않고 가짜 provider와 임시 git 저장소를 쓴다.
- 경고가 하나라도 있으면 검증에 실패한다(`cargo fmt --check`, clippy `-D warnings`).
