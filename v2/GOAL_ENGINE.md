# Goal Engine

## 1. Goal Version과 active pointer

프로젝트는 하나의 active Goal pointer를 가진다. Goal Version의 본문은 immutable이며, 변경은 새 Version과 새 event를 만든다. 기존 Goal, Task, Run, artifact와 pointer를 덮어쓰지 않는다.

Goal Version은 `goal_id`, `version`, `objective`, `scope`, `prohibited_scope`, `constraints`, `acceptance`, `budget`, `time_limit`, `owner`, `created_at`, `supersedes`를 가진다.

## 2. 변경 분류

새 사용자 요청과 기존 Goal Version의 관계를 다음 세 가지 중 하나로 분류한다.

### COMPATIBLE

기존 objective와 acceptance를 유지하면서 범위·자료·순서·표현을 보완하는 변경이다.

- 미착수 Task는 기존 Goal Version에 남기고 추가 Task 또는 compatible patch를 만든다.
- 실행 중 Run은 기존 Goal Version을 유지한다. 추가 내용은 새 Run으로 만든다.
- 검수 중 Run은 기존 기준으로 검수하고, 추가 검증은 새 Run으로 만든다.
- 이미 완료된 결과는 보존하고 compatible follow-up Task를 만든다.

### SUPERSEDING

새 objective, acceptance, prohibited scope, budget 또는 time limit가 기존 Goal을 대체하는 변경이다.

- 미착수 Task는 새 Goal Version을 사용하도록 triage에서 재계획한다. 기존 Task와 입력은 보존한다.
- 실행 중 Run은 현재 artifact와 event를 보존하고 `cancelled_superseded` 또는 `blocked`로 멈춘다. 새 Goal Version으로 새 Run을 만든다.
- 검수 중 Run은 기존 기준으로 검수할지 새 기준으로 재검수할지 결정 event를 먼저 만든다. 기존 Run의 snapshot은 수정하지 않는다.
- 이미 완료된 결과는 새 Goal Version으로 자동 되돌리지 않는다. 이미 병합된 결과를 되돌리거나 외부에 영향을 준 변경은 `approval_pending`으로 둔다.

### AMBIGUOUS

요청이 보완인지 대체인지, 또는 범위·acceptance가 충분히 해석되지 않는 상태다.

- active Goal pointer를 바꾸지 않는다.
- 미착수 Task는 `ask_user`와 `blocked`로 정지한다.
- 실행 중 Run과 검수 중 Run은 현재 Goal Version으로 유지하고 새 실행을 만들지 않는다.
- 이미 완료된 결과는 그대로 보존한다.
- Elvin Gateway가 질문을 보내 명시적인 분류를 받기 전까지 변경하지 않는다.

## 2.1 재계획 계약

분류 결과는 `goal_change_classified` event로 먼저 기록하고 새 요청 hash와 이전
`goal_version`을 연결한다. `COMPATIBLE`은 기존 active pointer를 유지한 채 추가 Task 또는
Run을 만들고, `SUPERSEDING`은 새 Goal Version을 active로 만든 뒤 기존 미착수·실행 중 항목에
대해 `replan_required` event와 새 Run을 만든다. `AMBIGUOUS`는 pointer와 모든 snapshot을
그대로 두고 `ask_user`로 멈춘다.

재계획은 기존 Goal Version, Task, Assignment, Run, Artifact를 수정하거나 삭제하지 않는다.
새 Version의 acceptance와 prohibited scope가 확정되기 전에는 새 Run을 `queued`로 만들지
않는다. 이전 결과를 새 기준으로 다시 검수할 때도 별도 Review revision과 Goal Version을
기록한다.

## 3. 생성과 고정

새 Project는 Goal Version 1로 시작한다. 로컬 CLI command와 후속 Telegram/PWA command는 source와 actor를 기록한 뒤 새 Version 후보를 만든다. Council과 Elvin이 Goal Version을 확정하면 Task와 Run에 그 version을 고정한다.

## 4. Goal Engine의 결정 범위

Goal Engine은 다음을 계산한다.

- Task와 Run의 다음 상태
- Council 재검토 필요 여부
- requested scope와 금지 범위
- acceptance checks와 검수 담당
- 모델·도구·외부 호출의 허용 범위
- blocked의 재개 조건

Goal Engine은 승인 없는 외부 발송, DB 이전, 삭제, push, 배포, main 병합, 권한 변경을 수행하지 않는다. 정책 상태는 `auto_allowed`, `approval_pending`, `ask_user`, `blocked` 중 하나로 기록한다.

## 5. 보존과 검증

Goal 변경과 결과는 source event, request hash, actor, classification, supersedes 관계를 가져야 한다. Goal Version이 Council packet, assignment, Run, artifact, review, receipt에서 일치하지 않으면 `blocked`다.

기존 Goal과 Run을 덮어쓰지 않고, 새 변경은 새 Version·Task·Run·event로 연결한다. Project summary는 active pointer와 함께 superseded·ambiguous 이력을 표시한다.
