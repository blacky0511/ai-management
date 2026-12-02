# 프로젝트별 워커 지침 (D-029)

이 폴더의 `<project_id>.md` 본문이 그 프로젝트 V2 워커의 시스템 지시문 끝(코어 규칙 뒤)에 "Project working rules"로 그대로 붙는다. 파일 전체가 워커에게 가므로 사람용 설명은 여기(README)에 적는다.

- 등록: `v2-core project set-worker-guide --project-id <id> --file v2/ops/worker-guides/<id>.md --actor <누가>`
- 확인: `v2-core project show-worker --project-id <id>` (`guide.guide_sha256`)
- 해제: `v2-core project clear-worker-guide --project-id <id> --actor <누가>`
- 한도 4,000자. 넘으면 등록이 거부된다(실행 때 자르지 않는다).
- 파일을 고친 뒤에는 다시 등록해야 원장에 반영된다. 원장이 정본이고 이 파일은 원고다.
- 코어 규칙(허용 경로만 수정, 셸 금지, 커밋 금지)이 지침보다 우선한다. 지침에 테스트 실행 명령을 적지 않는다. 검증 명령은 `project set-worker --verify-json`으로 따로 둔다.
- 저장소의 `AGENTS.md`·`CLAUDE.md`는 워커 실행 중 계속 숨긴다. 그 규칙 중 워커에 맞는 것만 골라 여기에 옮긴다.

## 파일별 출처

| 파일 | 출처 | 원문에서 뺀 것 | 추가한 것 |
|---|---|---|---|
| `adspower-packet.md` | 국비실 저장소 `AGENTS.md` (2026-12-02) | venv·pytest 실행 명령, 장시간 서버 실행 규칙(워커는 셸을 못 씀), 리뷰 절차 | 추적 파일을 바꾸지 않는 테스트(D-027 2단계 실측: 기존 테스트가 `artifacts/tester01_gmail.com/steps.json`을 바꿈), 비밀값 새로 적지 않기 |
