# Memory Design

## 1. 기억 종류

- `event memory`: Events에서 확인되는 실행 사실
- `project memory`: 프로젝트 환경, 확정 규칙, 완료된 결정
- `global memory`: 프로젝트에 종속되지 않는 사용자 선호와 확정 제약
- `explicit memory`: 사용자가 명시적으로 기억을 요청한 항목
- `working note`: 현재 Run에서만 유효한 임시 메모

global 기억과 project 기억은 저장 범위와 조회 scope를 분리한다. working note는 장기 기억으로 자동 승격하지 않는다.

## 2. 자동 저장 allowlist

다음 항목만 source event와 payload hash가 있고 검증 상태가 확인되면 자동 저장한다.

- 확정된 Goal 제약
- 최종 Council 결정
- 검증된 프로젝트 환경
- 테스트로 확인된 반복 오류 해결책
- 검증된 Model Probe 결과

모델 추측, 미검증 계획, 가설, working note, 임시 요약은 자동 저장하지 않는다.

## 3. 명시적 기억

사용자가 “기억해”, “이걸 기억해”, “다음부터 기억해”라고 명시하면 `explicit_user`와 `verified`를 기본 provenance로 기록한다. 저장 전에 민감정보 검사를 수행하고 source message, actor, scope, project, expires_at을 남긴다.

민감정보가 포함되면 자동 저장하지 않고 Elvin Gateway가 확인 질문을 보낸다. API 키, OAuth token, 인증 토큰, 쿠키, 비밀번호, JWT, raw Authorization header는 어떤 종류의 기억에도 저장하지 않는다.

자동 기억은 allowlist event에서 파생된 구조화 사실만 저장하며 사용자에게 기억 저장을 약속하지
않는다. 명시적 기억은 사용자의 요청 문장을 source로 보존하고 저장 범위와 만료를 확정한 뒤
기억으로 승격한다. 두 경로 모두 저장 전에 민감정보와 비밀값을 제거하고, 원문 모델 응답이나
raw reasoning을 구조화 결과로 오인해 저장하지 않는다.

## 4. 출처와 신뢰도

각 memory item은 `memory_id`, `kind`, `content`, `scope`, `source_event_ids`, `source_hashes`, `confidence`, `verification_status`, `provenance`, `verified_by`, `created_at`, `updated_at`, `expires_at`을 가진다.

`confidence`는 low, medium, high를 사용한다. `verification_status`는 unverified, checked, confirmed, contradicted, stale을 사용한다. stale 또는 contradicted 기억은 자동 지시로 사용하지 않고 Council packet에 경고로 표시한다.

## 5. 보존 데이터

기억에는 검증된 구조화 사실, concise rationale, source hash와 evidence reference만 저장한다.
모델 응답 원문, raw chain-of-thought, raw HTTP header와 비밀값은 저장하지 않는다. 자동 저장
결과는 source event와 검증 상태를 함께 남기고, 명시적 기억은 `explicit_user` provenance와
사용자 source message를 남긴다.

## 6. 조회와 수정

조회 결과는 source event, source hash, scope와 verification status를 함께 반환한다. 기억 본문을 덮어쓰지 않고 새 revision과 supersedes 관계를 만든다. 삭제 요청은 policy와 retention audit을 거치며, 이번 Phase에서는 삭제 실행을 구현하지 않는다.

## 7. 후속 확장

Phase 0와 Core MVP에서는 source-linked row와 구조화된 검색 조건만 사용한다. SQLite FTS, embeddings, pgvector, 별도 memory service는 실제 검색 요구와 데이터량을 확인한 뒤 검토한다.
