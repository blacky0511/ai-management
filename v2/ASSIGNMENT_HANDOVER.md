# Assignment and Handover

## 1. 객체 경계와 Phase 0 단순화

직원 프로필은 직원의 기본 모델, capability와 availability를 소유한다. Assignment는 프로젝트
또는 Task에 선택된 직원, reviewer, scope와 assignment revision을 소유한다. Run은 Assignment의
실행 시도와 resolved model snapshot을 소유한다. Handover는 기존 Run에서 새 Assignment와
새 Run으로 이어지는 receipt이며 어느 객체도 다른 객체를 덮어쓰지 않는다.

현재 Phase는 복잡한 project assignment 실행으로 확장하지 않는다. `employees` seed와
`runs.employee_id`로 담당 직원을 표현하고, project eligibility와 기본 모델은 단순 검증으로
유지한다.

후속 Phase에서 `project_assignments`, assignment revision, handover package와 receipt를 추가한다.
Phase 0의 직원 seed는 실제 업무 배정이나 외부 호출을 의미하지 않는다.

## 2. 모델 해석 우선순위

Run을 시작할 때 resolved model을 다음 순서로 계산한다.

```text
run_override
> project_assignment_override
> employee.default_model
> project.default_model
```

해석 결과는 `run.resolved_model_snapshot`에 불변 JSON으로 저장한다. snapshot에는 provider, exact model ID, reasoning level, policy revision, resolved_at을 포함한다. Run 시작 후 직원 기본 모델, 프로젝트 기본 모델, provider catalog가 변경되어도 기존 Run은 바뀌지 않는다.

## 3. 직원 seed와 Run

직원은 `employee_id`, display_name, capabilities, default_model, availability, last_verified_at을 가진다. Core MVP는 seed 직원과 `runs.employee_id`만 사용한다. 동일 직원의 복수 Run은 독립 `run_id`, Goal Version, session context, workspace metadata, event cursor를 가진다.

직원 전체에 하나의 전역 busy flag를 두지 않는다. 파일·계정·포트와 같은 resource conflict는 후속 scheduler policy로 관리한다.

## 4. 모델 변경과 직원 교체

모델 변경이나 직원 교체 시 기존 Run을 수정하지 않는다. 새 Run을 `parent_run_id`로 연결하고 새 resolved model snapshot을 저장한다. 기존 Run은 `cancelled_superseded`, `handed_over`, `rejected`, `failed` 중 실제 사유에 맞는 상태로 보존한다.

## 5. 후속 Handover 절차

후속 Phase에서 직원 교체가 필요하면 다음 순서를 사용한다.

1. 기존 Run을 `handed_over` 또는 `blocked`로 전환한다.
2. 마지막 Artifact와 hash, 테스트 결과, 미완료 항목, 실패 원인, 다음 명령, Goal Version을 snapshot한다.
3. 이전 직원의 handover package를 append-only event로 기록한다.
4. 새 직원이 package를 읽고 확인 질문 또는 수락 receipt를 남긴다.
5. 새 assignment와 resolved model snapshot을 기록한다.
6. 수락 후 새 Run을 `queued` 또는 `running`으로 시작한다.

기존 Artifact와 Run을 덮어쓰지 않는다. 새 직원이 확인하지 않은 상태에서 완료 처리하지 않는다. main 자동 병합을 assignment 완료로 간주하지 않는다.
