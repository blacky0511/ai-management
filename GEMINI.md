# GEMINI.md — Antigravity / 네온(Gemini 4 Neon) 프로젝트 어댑터

> 이 저장소의 유일한 정본은 루트 `AGENTS.md` 및 `v2/` 문서다. 전역 규칙(`00-eli11-output-style`, `02-anti-sycophancy`)과 중복되는 내용은 반복하지 않고, `ai-management` 프로젝트 전용 경계만 둔다.

1. **정방향 호출 & 단일 총괄**: Antigravity(네온) / V2 엘빈이 유일한 총괄이며, 하위 CLI(`claude`, `codex`, `agy`)는 정식 통로로만 실행한다. OAuth 토큰 추출·우회 프록시·2층 오케스트레이터는 금지한다.
2. **거짓 완료 방지 게이트**: 코드 수정 완료 보고는 실제 실행(`cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`) 결과로만 말하고, 처음 요구사항을 1번부터 끝까지 대조한다. 종료 시 임시 프로세스를 남기지 않는다.
3. **대표 승인 필수 경계**: `main` 자동 병합, `git push`, `bin/v2-core.exe` 교체, 외부 발송·결제·파일/DB 삭제는 대표 승인 없이 실행하지 않는다.
