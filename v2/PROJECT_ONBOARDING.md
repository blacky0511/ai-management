# Project Onboarding

## 1. 프로젝트 프로필

필수 필드는 project_id, name, repository_root, base_branch, development_branch_policy, summary_targets, default_goal_policy, employee_pool, default_model, tool_scope다.

repository_root는 V2가 명시적으로 허용한 저장소 경로로 고정한다. 기존 ai-management의 운영 영역은 V2 onboarding 대상이 될 수 있어도 자동 수정 대상이 아니다.

## 2. 온보딩 단계

1. 저장소 경로와 Git 상태를 읽기 전용으로 확인한다.
2. 프로젝트 목적, 개발 중심 업무, 금지 범위, 성공 기준을 입력한다.
3. active Goal Version 1을 만든다.
4. 미배정 직원 풀과 직원별 기본 모델을 등록한다.
5. Telegram 명령과 PWA 프로젝트 요약 대상을 연결한다.
6. 테스트 명령과 검수 기준을 등록한다.
7. Model Probe 결과와 사용 가능 상태를 대조한다.
8. 첫 Run은 read-only 또는 작은 Worktree로 검증한다.

## 3. 프로젝트별 요약

요약에는 project_id, active Goal Version, 현재 Run, 직원, model override, 최근 event, 테스트, 검수, Merge Queue, blocked reason을 포함한다. Telegram 명령과 PWA 화면은 같은 summary projection을 사용한다.

## 4. 설정 변경

직원 기본 모델, 프로젝트 Scope, Goal 정책, 요약 대상 변경은 revision을 증가시키고 audit event를 남긴다. 이미 실행 중인 Run의 snapshot은 변경하지 않는다.

## 5. 온보딩 완료 조건

- profile과 Goal Version이 저장됨
- 직원 풀과 기본 모델이 검증됨
- 테스트 명령과 검수 기준이 존재함
- Telegram과 PWA에서 같은 프로젝트 summary가 조회됨
- 첫 Probe와 첫 read-only Run의 결과가 Event Ledger에 남음
