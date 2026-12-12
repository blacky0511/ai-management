# Council Protocol (역사적 기록 — D-048에서 실시간 3인 원탁회의 제거됨)

> **D-048 (2026-12-13) 상태 안내:** 실시간 3인 원탁회의 엔진(`src/council.rs`), 수동 `[회의]`/`[자문]` 경로, 사전 MoA 자문과 롤백 스위치(`V2_AUTO_PRE_COUNCIL`, `V2_MOA_ADVISORY`, `V2_AUTO_MOA_180`)는 **모두 코드에서 제거**되었다. 현재 V2는 **100% 엘빈 단독 총괄(Single Orchestrator)** 체계이며, 리바이와 한지는 코딩 후 **타 계열 독립 코드 검수(`src/review.rs`)**와 각자의 역할 작업으로 참여한다. 아래 본문은 과거 DB(`council_sessions`, `council_opinions`) 이력과 Gate A~B 설계 맥락을 이해하기 위한 역사적 정본으로 보존한다.

## 1. 올인원 원칙 (구 3인 원탁회의 계약)

Elvin, Levi, Hange는 고정 부서가 없는 올인원 판단자다. 세 명 모두 Goal, 범위, 자료, 실행 계획, 개발 검토, 테스트 검수 관점을 수행한다. Council은 같은 안건의 판단 계약이지 업무를 부서별로 나누는 구조가 아니다.

세 명의 모델은 원장의 직원 프로필(`employees`)이 정본이다. 2026-12-11 운영 원장 기준 기본 모델은
Elvin=`gemini-4-neon`, Levi=`claude-opus-5-5`, Hange=`gpt-6.2-astra`다(처음 계약의 GPT-6.1 Sol /
DeepSeek 4.1 Flash / Kimi 3.1 Pro에서 바뀌었다). 실제 provider model ID는 확인된 값만 실행
snapshot에 넣는다.

이 문서는 Council이 열렸을 때의 판단 계약이다. Council이 언제 열리는지는 7절을 본다
(기본값에서는 `[회의]` 태그가 있을 때만 열린다).

## 2. 독립 입력

Elvin과 Levi는 동일한 `frozen_packet_hash`를 받는다. packet에는 Goal Version, 요청 범위, 금지 범위, 프로젝트 요약, acceptance checks, 위험 trigger, evidence_refs가 포함된다.

Levi 입력에는 Elvin의 결론, proposal, confidence, 투표, 대화 history를 포함하지 않는다. 두 session은 서로 다른 `session_id`와 prompt hash를 가진다.

Hange가 호출될 때는 불일치 쟁점을 Proposal A와 Proposal B로 익명화하여 전달한다. Hange에는 상대의 이름이나 내부 reasoning 전문을 전달하지 않는다.

## 3. 구조화 의견

각 의견은 다음 필드를 모두 가진다.

- `verdict`
- `scope`
- `target_files`
- `plan_steps`
- `approval_triggers`
- `risks`
- `acceptance_checks`
- `evidence_refs`
- `falsification_condition`
- `confidence`

의견에는 `task_id`, `goal_version`, `council_session_id`, `model_id`, `prompt_hash`, `frozen_packet_hash`, `created_at`을 함께 기록한다. raw chain-of-thought는 저장하지 않는다. 검증 후에는 구조화 JSON, verdict, concise rationale, evidence_refs만 보존한다.

## 4. 일치 판정

Elvin과 Levi의 의견은 문장 유사도가 아니라 구조화 필드로 비교한다. 다음 조건을 모두 만족해야 자동 일치로 판정한다.

- `verdict`가 충돌하지 않는다.
- 핵심 `scope`가 충돌하지 않는다.
- `approval_triggers`가 충돌하지 않는다.
- 핵심 `target_files`가 충돌하지 않는다.
- 고위험 `risks`가 충돌하지 않는다.
- 두 의견의 `confidence`가 모두 low가 아니다.

위 조건 중 하나라도 실패하면 material disagreement다. 한쪽 또는 양쪽이 low confidence인 경우 자동 일치로 판정하지 않는다.

비교 전에 각 의견을 다음과 같은 JSON 계약으로 정규화한다. 값은 원문 문장이 아니라 짧은
결정·범위·검수 사실과 evidence reference다.

```json
{
  "verdict": "proceed|revise|stop",
  "scope": ["..."],
  "target_files": ["..."],
  "plan_steps": ["..."],
  "approval_triggers": ["..."],
  "risks": [{"id": "...", "severity": "low|medium|high"}],
  "acceptance_checks": ["..."],
  "evidence_refs": ["..."],
  "falsification_condition": "...",
  "confidence": "low|medium|high"
}
```

`material agreement`는 verdict가 충돌하지 않고, 핵심 scope와 acceptance가 동일한 방향이며,
approval trigger·target file·high severity risk에 충돌이 없고 양쪽 confidence가 low가 아닌
경우로 한정한다. 그 외에는 Hange 호출 조건인 material disagreement로 기록한다.

## 5. 불일치와 Hange

material disagreement가 있으면 비교기는 쟁점, Proposal A, Proposal B, 관련 evidence_refs, falsification_condition을 만든다. Hange는 이 익명화 packet만 받고 독립 판단한다.

Hange 토론은 최대 1라운드다. 한 라운드 뒤에도 핵심 scope, approval trigger, target file 또는 고위험 risk가 수렴하지 않으면 Council은 `ask_user`와 `blocked`로 전환한다. Elvin Gateway만 사용자에게 질문을 보낸다.

## 6. Elvin 최종 결정

Elvin의 최종 결정은 새 stateless context에서 수행한다. 최종 결정에는 다음을 기록한다.

- 채택안
- 기각안
- 기각사유
- 반증조건
- 결정된 scope와 prohibited scope
- 담당 직원과 reviewer
- acceptance checks
- model override와 시간·동시성 제한
- source reply target

최종 결정은 기존 의견을 수정하지 않고 새 decision event로 저장한다. Elvin이 외부 발송이나 승인을 직접 실행하지 않고 policy 상태를 지정한다.

## 7. 현재 적용 범위 (D-048 갱신)

실시간 사전 3인 Council과 사전 MoA 자문은 D-048(2026-12-13)에서 완전히 제거되었다. 모든 과제는 엘빈 단독 승인(`mode = elvin_solo`)과 구속/참고 작업 도면(`src/blueprint.rs`)을 거쳐 바로 코딩에 들어가며, 결제·DB·배포·보안·아키텍처 과제와 도면 없는(`no_blueprint`) 과제는 코딩 직후 다른 계열 AI의 독립 검수(`REVIEW_PASS`)가 필수다.

실행 후 diff·테스트·artifact 기반 품질 검증이 모든 품질 게이트를 담당한다: 기계 검증 게이트(`V2_FAST_NO_GATE=tests`), 테스트·검사 약화 감지(D-031), 변경분 5종 민감 영역 스캔·영수증 기록(D-045·D-047), 다른 계열 독립 검수(D-036·D-044).

## 8. 실패와 보존

timeout, authentication failure, permission denial, model not found, network failure, 구조화 응답 오류를 구분한다. 한 모델이 실패해도 성공 의견으로 대체하지 않는다. 독립 의견이 완성되지 않으면 Council은 `blocked`다.

기존 opinion, packet hash, evidence_refs, decision은 immutable evidence로 보존한다. 모델이나 Council 규칙 변경은 `DECISIONS.md`와 policy revision에 기록한다.
