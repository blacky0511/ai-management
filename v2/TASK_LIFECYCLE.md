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
- `ready_for_human_merge`: 검증 통과 후 병합 대기열에서 합병 대기(이름은 처음 계약 그대로지만 지금은 자동 합병도 이 상태에서 시작한다. 7절)
- `merged`: 기준 브랜치에 합병되고 receipt가 기록됨(자동 합병 또는 사람의 합병)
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
- `approval_pending`: 삭제, 외부 발송, push, 배포, 시스템 변경처럼 승인이 필요한 범위
- `ask_user`: 목표가 모호하거나 Council이 수렴하지 않았거나 필요한 정보가 부족한 상태
- `blocked`: Probe 실패, 인증 누락, Worktree 충돌, 반복 실패 한도 초과로 진행할 수 없는 상태

Elvin Gateway만 사용자에게 승인 요청 또는 추가 질문을 보낼 수 있다. 직원·Levi·Hange·일반 Worker는 사용자에게 직접 승인이나 질문을 보내지 않는다.

## 4. 접수와 triage

Gateway는 지휘소 화면(PWA)·텔레그램·로컬 CLI의 요청을 task로 변환한다. `project_id`, `origin`, `source`, `actor`, `received_at`, `request_hash`를 저장한다. 같은 origin과 request hash는 기존 Task를 반환한다.

triage는 Project, Goal Version 존재 여부, requested scope, 위험 trigger와 필요한 acceptance check를 결정한다. 정보가 부족하면 정책 상태를 `ask_user`로 두고 Task를 `blocked`로 유지한다.

## 5. 코딩 전 단계와 ready

기본 흐름(D-046, 2026-12-11 운영 반영)에서는 3인 Council을 열지 않는다. 판정기(`classify_council_tier`)가 과제를 분류하고, 엘빈 단독 승인이 Council 세션(`mode = elvin_solo`)으로 기록되면서 Task가 `ready`가 된다. 결제·DB·배포·보안·아키텍처 과제는 이때 `task_post_review_policies`에 등록되어 코딩 뒤 다른 계열 독립 검수가 필수가 된다.

`[회의]` 태그가 붙은 과제만 `council_review`에서 frozen packet을 만들고 Council Protocol에 따라 의견을 수집한다. 일치하면 Elvin이 결정을 기록하고 `ready`로 이동한다. 불일치가 한 라운드 안에 수렴하지 않으면 `ask_user`와 `blocked`로 남긴다. `[자문]` 태그는 작업을 막지 않는 MoA 자문을 거친 뒤 `ready`로 간다.

위험 낱말·요청 길이로 Council과 자문을 자동으로 열던 예전 흐름은 `V2_AUTO_PRE_COUNCIL`, `V2_AUTO_MOA_180`, `V2_MOA_ADVISORY` 스위치로 되살릴 수 있다.

## 6. Run 생성과 active

Elvin 결정이 담당 직원, reviewer, scope, acceptance check, model snapshot을 확정하면 Run을 `queued`로 만든다. Worker가 lease를 얻으면 `running`, Artifact와 테스트를 제출하면 `review_pending`으로 이동한다.

동일 직원의 복수 Run은 각각 독립 `run_id`, session context, workspace metadata, event cursor를 가진다. 실제 Worktree 생성은 후속 단계이며 Core MVP에서는 metadata만 기록할 수 있다.

## 7. 검수와 병합

코어가 워커 결과를 기계로 검증하고(게이트 기본 `tests`: 컴파일과 테스트), 테스트·검사 약화와 변경분 위험 흔적을 찾은 뒤, 작성 모델과 계열이 다른 검수자가 대표 원문, 합격 기준, 실제 변경분과 테스트 결과를 대조한다.

- 통과하면 `ready_for_human_merge`(병합 대기열 등록)
- 기계 검증 실패는 최대 3회, 검수 반려는 최대 1회까지 새 Run으로 자동 재수정한다(D-044). 검수 반려가 한도를 넘으면 대표 확인으로 넘기고, 기계 검증 실패가 한도를 넘으면 다른 프로바이더로 1회 전환해 본 뒤(D-042) 그래도 실패하면 실패로 멈춘다.
- 승인·인증·정보 부족이면 `blocked`
- 기준 브랜치에 합병되고 receipt가 남으면 `merged`

기준 브랜치 합병은 자동이 기본이다(D-034, `V2_AUTO_MERGE=on`). 기계 검증과 독립 검수를 통과한 Run은 대표의 상시 승인(`ceo-standing-approval`)으로 합병된다. 다음 경우에만 자동 합병을 멈추고 대표 확인(`merge.status = "needs_ceo"`)으로 넘긴다(D-047, `V2_AUTO_MERGE_HOLD_MODE=off`).

- 자동 리베이스로 풀리지 않는 충돌, 합병 후 게이트 재검증 실패
- 독립 검수 미통과(반려 한도 소진, 사람 확인 필요, 검수 못 함)와 기존 테스트·검사 약화(D-031)

변경분 흔적(비밀값 파일, 위험 SQL, 결제·배포 설정 등)은 검사·기록만 하고 합병을 멈추지 않는다. `V2_AUTO_MERGE=off`면 전부 대표 승인으로, `V2_AUTO_MERGE_HOLD_MODE=critical_only`면 비밀값 파일·`DROP`/`TRUNCATE`·판독 불완전도 보류(D-046), `strict`면 변경분 흔적 5종 전부와 보안·아키텍처 과제를 대표 확인으로 돌린다. 원격 push는 자동으로 하지 않는다. 처음 계약(Core MVP)의 "main 자동 병합 금지"는 D-033·D-034에서 바뀌었다.

## 8. 완료와 복구

Task는 필요한 Run의 결과, Review, receipt, summary가 모두 있을 때 `completed`가 된다. 실패·차단 사유와 마지막 성공 event를 보존한다. 재개는 기존 Run을 덮어쓰지 않고 새 Run 또는 새 attempt를 만든다.
