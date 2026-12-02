# Task Lifecycle

## 1. Task 상태

Task는 사용자 목표와 업무 단위의 상태를 나타낸다.

```text
received -> triaged -> council_review -> ready -> active -> completed
                         |              |        |
                         |              |        +-> blocked
                         |              +-> failed
                         +-----------------------> cancelled
```

허용 Task 상태는 다음과 같다.

- `received`
- `triaged`
- `council_review`
- `ready`
- `active`
- `completed`
- `cancelled`
- `failed`
- `blocked`

Task 상태는 현재 업무 projection이다. 변경 이력은 append-only Events에 기록한다. `assigned`, `in_progress`, `handover_pending`, `merge_queued`는 Task 상태가 아니라 Run 또는 후속 merge projection으로 표현한다.

## 2. Run 상태

Run은 특정 Task의 실행 시도와 담당 직원의 독립 실행 단위다.

- `queued`: 실행 대기
- `running`: 직원 또는 모델 실행 중
- `review_pending`: Artifact와 테스트가 제출되어 검수 대기
- `ready_for_human_merge`: 검수 통과 후 사람의 병합 대기
- `merged`: 사람이 병합한 뒤 receipt 기록
- `failed`: 실행 또는 검증 실패
- `blocked`: 승인·인증·충돌·정보 부족으로 정지
- `cancelled_superseded`: 새 Run이 기존 Run을 대체해 취소
- `handed_over`: 인수인계 receipt가 저장되어 이전 Run이 종료됨
- `rejected`: 검수에서 거절됨

Run은 시작 시 Goal Version과 resolved model snapshot을 고정한다. 기존 Run의 상태나 snapshot을 새 목표·모델로 덮어쓰지 않는다.

## 2.1 Task·Assignment·Run의 경계

`Task`는 대표가 요청한 업무 단위이며 요구사항, active Goal Version, 전체 완료 여부를 소유한다.
`Assignment`는 Task 또는 Project에 어떤 직원, reviewer, scope와 policy를 배정했는지 나타내는
불변 revision이다. `Run`은 하나의 Assignment를 실행한 시도이며 실제 상태, workspace metadata,
resolved model snapshot과 artifact를 소유한다.

직원 프로필은 기본 모델과 capability의 원본이고 Assignment는 해당 업무에 선택된 직원과 override를
기록한다. Run은 그 시점에 해석된 snapshot만 가지므로 세 객체가 서로의 상태를 덮어쓰지 않는다.
직원 교체는 새 Assignment와 새 Run을 만들고 기존 Run은 `handed_over` 또는 실제 실패 상태로
보존한다.

## 3. 정책 상태

업무 실행 여부와 별도로 다음 정책 상태를 둔다.

- `auto_allowed`: 로컬 읽기, 개발 브랜치 수정, 로컬 테스트처럼 자동 진행 가능한 범위
- `approval_pending`: 삭제, 외부 발송, push, 배포, main 병합, 시스템 변경처럼 승인이 필요한 범위
- `ask_user`: 목표가 모호하거나 Council이 수렴하지 않았거나 필요한 정보가 부족한 상태
- `blocked`: Probe 실패, 인증 누락, Worktree 충돌, 반복 실패 한도 초과로 진행할 수 없는 상태

Elvin Gateway만 사용자에게 승인 요청 또는 추가 질문을 보낼 수 있다. 직원·Levi·Hange·일반 Worker는 사용자에게 직접 승인이나 질문을 보내지 않는다.

## 4. 접수와 triage

Gateway는 로컬 CLI command를 task로 변환한다. `project_id`, `origin`, `source`, `actor`, `received_at`, `request_hash`를 저장한다. 같은 origin과 request hash는 기존 Task를 반환한다.

triage는 Project, Goal Version 존재 여부, requested scope, 위험 trigger와 필요한 acceptance check를 결정한다. 정보가 부족하면 정책 상태를 `ask_user`로 두고 Task를 `blocked`로 유지한다.

## 5. Council과 ready

`council_review`에서 frozen packet을 만들고 Council Protocol에 따라 deterministic fixture 의견을 수집한다. 일치하면 Elvin이 결정을 기록하고 `ready`로 이동한다. 불일치가 한 라운드 안에 수렴하지 않으면 `ask_user`와 `blocked`로 남긴다.

## 6. Run 생성과 active

Elvin 결정이 담당 직원, reviewer, scope, acceptance check, model snapshot을 확정하면 Run을 `queued`로 만든다. Worker가 lease를 얻으면 `running`, Artifact와 테스트를 제출하면 `review_pending`으로 이동한다.

동일 직원의 복수 Run은 각각 독립 `run_id`, session context, workspace metadata, event cursor를 가진다. 실제 Worktree 생성은 후속 단계이며 Core MVP에서는 metadata만 기록할 수 있다.

## 7. 검수와 병합

reviewer가 원문 Goal, acceptance check, Artifact hash와 테스트 결과를 대조한다.

- 통과하면 `ready_for_human_merge`
- 수정이 필요하면 새 Run을 만들고 기존 Run은 `rejected`
- 승인·인증·정보 부족이면 `blocked`
- 사람이 병합하고 receipt를 남기면 `merged`

main 자동 병합은 금지한다. Core MVP의 merge gate는 자동 병합 시도를 차단하는 deterministic check다.

## 8. 완료와 복구

Task는 필요한 Run의 결과, Review, receipt, summary가 모두 있을 때 `completed`가 된다. 실패·차단 사유와 마지막 성공 event를 보존한다. 재개는 기존 Run을 덮어쓰지 않고 새 Run 또는 새 attempt를 만든다.
