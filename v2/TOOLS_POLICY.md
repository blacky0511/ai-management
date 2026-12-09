# Tools Policy

## 1. 실행 context

모든 도구 호출은 `project_id`, `task_id`, `run_id`, `goal_version`, `actor`, `requested_scope`를 가진 context에서 실행한다. Phase 0에서는 로컬 CLI와 Probe 테스트만 사용한다.

## 2. 승인 정책 4상태

- `auto_allowed`: 로컬 읽기, 개발 브랜치 수정, 로컬 테스트
- `approval_pending`: 삭제, 외부 발송, push, 배포, main 병합, 시스템 변경
- `ask_user`: 목표가 모호하거나 Council 미수렴 또는 정보 부족
- `blocked`: Probe 실패, 인증 누락, Worktree 충돌, 반복 실패 한도 초과

Elvin Gateway만 사용자에게 승인 또는 추가 질문을 보낼 수 있다. 다른 agent, worker, tool은 사용자에게 직접 승인을 요청하지 않는다.

## 2.1 자동 실행과 사용자 확인

| 작업 | 정책 상태 | 사용자 확인 |
|---|---|---|
| V2 범위 안의 파일 읽기, 개발 브랜치 수정, 결정론적 테스트, 로컬 SQLite 상태 조회 | `auto_allowed` | 필요 없음 |
| 이미 승인된 Goal 안의 테스트 실행, redacted 결과 기록, 개발 브랜치의 검수용 artifact 생성 | `auto_allowed` | 필요 없음 |
| 목표·acceptance·prohibited scope가 바뀌는 요청, Council material disagreement, 정보 부족 | `ask_user` | 반드시 질문 |
| 파일·DB·계정 삭제, 외부 메시지·Telegram 발송, 결제, 권한 변경, push, 배포, main 병합 | `approval_pending` | 반드시 승인 |
| 인증 누락, 모델 미검증, endpoint 오류, 반복 실패, Worktree 충돌 | `blocked` | 원인 해소 전 실행 금지 |

`auto_allowed`는 active Goal Version과 requested scope 안에서만 유효하다. 질문이나 승인이
필요한 작업을 자동 실행으로 전환하지 않으며, `blocked`를 성공이나 승인으로 해석하지 않는다.

## 3. 허용 도구

Core MVP에서 `auto_allowed`인 도구는 workspace read, V2 개발 브랜치 내 write, Git read, 등록된 local test command, deterministic fixture Council, redacted artifact 생성이다.

Model Probe는 provider request를 수행할 수 있지만 실제 업무 배정, 외부 발송, 저장소 변경을 수행하지 않는다.

## 4. 조건부 도구

브라우저, 리서치, 외부 API, Telegram, Codex/DeepSeek/Kimi 업무 실행, Worktree 생성, 배포는 별도 adapter와 policy revision이 등록된 후 사용한다. 사용자의 명시 범위와 Goal Version을 함께 검증한다.

## 5. 금지

- API 키, OAuth token, 인증 토큰, 쿠키, 비밀번호, JWT를 코드·문서·로그·Git에 기록 (단, 1인 전용 로컬 지휘소 채팅창에 대표님이 직접 입력하는 사이트 로그인 아이디·비밀번호는 어사이드 브라우저 반복 로그인·저장 용도로 허용)
- raw HTTP header와 raw Authorization header 저장
- raw chain-of-thought와 모델 응답 원문 장기 저장
- 승인 없는 외부 발송, 삭제, DB 이전, 결제, 배포, push, main 병합
- Worktree 또는 지정 scope 밖의 파일 수정
- unverified model ID 호출
- 실패한 Probe를 성공으로 표시
- 사용자에게 직접 승인 또는 질문 발송

## 6. 비밀값과 출력

API 키와 provider credential은 환경 또는 OS secret store에서 읽는다. Codex child process에는 최소 allowlist만 전달한다. Probe와 adapter는 토큰, 비밀값, raw HTTP header, raw reasoning을 출력하지 않는다.

오류는 `authentication_failed`, `permission_denied`, `endpoint_error`, `model_not_found`, `timeout`, `network_failed`, `provider_error`, `invalid_response`처럼 정규화한다. 사용자용 메시지는 redaction 후 생성한다.

## 7. 실행 기록

도구 호출은 `tool_name`, `command_hash`, `actor`, `project_id`, `run_id`, `goal_version`, `started_at`, `finished_at`, `exit_status`, `output_hash`, `artifact_ref`를 기록한다. 원문 로그가 필요한 경우에도 redacted artifact로 보존한다.

## 8. Phase 0 경계

Phase 0에서는 전체 Core MVP, Telegram, PWA, Worktree 자동 생성, Memory, 병렬 실행을 구현하지 않는다. Hermes 전체 통합, Plugin 대량 설치, 분산 Scheduler와 별도 Worker 서버도 후속 단계다.
