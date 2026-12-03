# ai-management — V2 운영 헌장

이 저장소의 유일한 정본은 **`v2/`** (Rust + SQLite 기반 조사병단 V2 실행 코어)다.
구 V1 구조(총괄 HQ, 올인원 팀장 3명, `hq/`, `state/`, `apps/scout-office`)는 완전히 폐기·삭제되었으므로 절대 참조하거나 되살리지 않는다.

## 1. 작업 전 필수 확인 (V2 정본 문서)
- 아키텍처·모듈 경계: `v2/ARCHITECTURE.md`
- 전체 안내·실행 방법: `v2/README.md`
- 진행 현황·로드맵: `v2/PROGRESS.md`, `v2/ROADMAP.md`
- 의사결정·회의 프로토콜: `v2/DECISIONS.md`, `v2/COUNCIL_PROTOCOL.md`
- 작업 생명주기·도구 정책: `v2/TASK_LIFECYCLE.md`, `v2/TOOLS_POLICY.md`

## 2. 핵심 경계
- 모든 코드·DB·운영 스크립트는 `v2/` 안에서 관리한다.
- 디자인 핸드오프 자료는 `codex-design-handoff/`에 보존한다.
- `main` 자동 병합, 외부 발송·게시·배포, 과금·권한 변경, 파일/DB 삭제는 대표 승인 없이 실행하지 않는다.
- 비밀값(API 키, 토큰, 쿠키, 비밀번호)은 로그·이벤트·문서에 남기지 않는다.
