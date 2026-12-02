# MVP Acceptance Tests

## 1. Gate 구조

MVP 합격은 Gate A, Gate B, Gate C를 분리해 판단한다. 외부 모델이 `BLOCKED`인 상태가 Gate A를 막지 않는다.

## 2. Gate A · Core MVP 로컬 계약

Gate A는 외부 Provider와 운영 채널 없이 통과할 수 있어야 한다.

- 로컬 SQLite를 사용한다.
- Project와 Goal Version을 만든다.
- Task와 Run을 분리한다.
- 정책 상태 `auto_allowed`, `approval_pending`, `ask_user`, `blocked`를 표현한다.
- deterministic fixture Council을 실행한다.
- Artifact와 Review를 같은 Goal Version과 hash로 연결한다.
- 관계형 상태 테이블과 append-only Events를 모두 기록한다.
- main 자동 병합 시도를 차단한다.
- Rust `cargo test`, `cargo fmt --check`, `cargo check`와 `cargo clippy -- -D warnings`가 통과한다.
- Rust Probe의 결정론적 fixture 테스트가 통과하고 strict-exit 결과가 검증된다.

Gate A에서 실제 외부 모델·Telegram·PWA·실제 Worktree·Memory를 사용하지 않는다. Provider가
없는 환경에서도 fixture Council과 SQLite 계약으로 Gate A를 판정한다.

## 3. Gate B · 실제 실행 경로

Gate B는 Gate A 통과 후 별도로 수행한다.

- 실제 Provider Probe가 성공한다.
- 실제 Codex 개발 Run이 격리된 저장소에서 실행된다.
- Worktree가 생성·검증되고 동일 task와 연결된다.
- Telegram ingress와 원래 메시지에 한 번 답하는 receipt가 검증된다.
- source-linked Memory가 검증된 사실만 저장한다.
- 재시작·timeout·worker 실패·중복 입력을 복구한다.

실제 모델·Telegram·Worktree·Memory 중 하나라도 확인되지 않으면 해당 Gate B 항목은 `BLOCKED`다.
fixture 결과를 실제 Provider 성공으로 표시하지 않는다.

## 4. Gate C · 제품 화면

Gate C는 Core와 실제 Run이 검증된 후 수행한다.

- PWA가 Project, Goal, Council, Run, Review, status를 표시한다.
- PC와 모바일에서 같은 authenticated API projection을 읽는다.
- 조사병단 테마와 반응형 UI를 적용한다.
- 접근성, 모달, 키보드, 오류 상태를 검수한다.

Gate C가 통과되기 전에는 최종 제품 완료로 표시하지 않는다. 조사병단 테마는 Gate C의 필수
조건이며 Core MVP에서 늦춰졌다는 이유로 삭제하지 않는다.

## 4.1 Gate 독립성

Core MVP, 실제 Provider, PWA, 조사병단 디자인, Worktree 자동화는 서로 다른 acceptance gate다.
Core MVP의 성공이 실제 Provider나 화면 구현의 성공을 의미하지 않으며, Provider `BLOCKED`가
로컬 fixture Core를 실패로 바꾸지 않는다.

## 5. Core contract checks

- 같은 origin과 request hash가 중복 Task나 답변을 만들지 않는다.
- Goal 변경이 분류와 새 Version을 남기고 기존 Run을 덮어쓰지 않는다.
- Elvin과 Levi가 같은 frozen packet으로 독립 opinion을 만든다.
- Levi packet에 Elvin 결론이 포함되지 않는다.
- 의견 일치는 구조화 필드와 confidence 정책을 따른다.
- 불일치 시 익명화 Proposal A/B와 Hange 최대 1라운드가 기록된다.
- 미수렴은 `ask_user`와 `blocked`다.
- Run의 resolved model snapshot이 시작 후 변경되지 않는다.
- Artifact, Review, receipt의 Goal Version과 hash가 일치한다.
- main 자동 병합 시도가 거절된다.

## 6. Probe checks

- provider, model display name, exact provider model ID, status, latency, request ID, usage가 정규화된다.
- 401, 403, endpoint error, model not found, timeout, network failure, provider error, invalid response가 구분된다.
- HTML 404와 잘못된 URL은 `endpoint_error`다.
- 정상 JSON에서 명시된 model-not-found만 `model_not_found`다.
- `choices=[]`와 빈 assistant text는 성공이 아니다.
- 빈 Codex output은 성공이 아니다.
- strict exit에서 실패 또는 `BLOCKED`가 non-zero다.
- API 키, 토큰, raw HTTP header, raw reasoning, 모델 응답 원문이 파일과 stdout/stderr에 남지 않는다.
- child environment에 허용되지 않은 임의 비밀값이 전달되지 않는다.
