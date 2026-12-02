# Design Requirements

## 1. 필수 테마

최종 제품 화면은 진격의 거인 세계관과 조사병단 테마를 사용한다. 조사병단 테마는 선택 항목이 아니며 최종 수락 조건이다.

시각 언어는 성벽, 조사병단 문장, 야전 지도, 기록 문서, 말린 가죽과 종이, 짙은 녹색, 군청, 황동, 붉은 경고색을 기반으로 한다. 기존 브랜드와 기능 가독성을 우선하면서 세계관의 긴장감과 탐사 기록의 질감을 표현한다.

## 2. 화면

- PWA home: 조사병단 지휘소와 프로젝트 현황
- project summary: 작전 지도, Goal Version, 최근 event, Run 상태
- Council: 세 독립 의견, 일치 여부, 쟁점, Elvin 최종 결정
- employee roster: 미배정 풀, 기본 모델, 현재 Run, handover 상태
- run detail: Worktree, branch, 테스트, 검수, Merge Queue
- logs: append-only event와 redacted tool result
- settings: project, Goal, model, Telegram, probe 상태

## 3. 상호작용

상태와 차단 원인은 색과 텍스트를 함께 사용한다. 명령 입력, 프로젝트 선택, Goal Version 선택, Run 전환, handover 확인, 검수 결과가 모바일과 데스크톱에서 같은 순서로 동작한다.

## 4. 반응형

360px부터 데스크톱 폭까지 summary, logs, settings를 읽을 수 있어야 한다. 지도와 장식은 정보보다 우선하지 않으며, Council 의견과 차단 원인은 작은 화면에서도 먼저 보여야 한다.

## 5. 자산

기능 MVP에서는 placeholder asset을 사용할 수 있다. 최종 적용 단계에서는 조사병단 문장, 야전 지도, 기록 카드, 캐릭터 초상, 작전실 배경을 일관된 asset family로 교체한다. 원본과 생성 자산의 라이선스와 출처를 기록한다.

## 6. 접근성

색상만으로 상태를 구분하지 않는다. 키보드 탐색, focus indicator, 명확한 label, 충분한 대비, reduced motion을 지원한다.

## 7. 적용 시점

기능 MVP 이후 조사병단 디자인을 적용한다. 디자인 적용 전에도 화면 계약과 상태명은 최종 theme layout을 수용하도록 설계한다. 기능 MVP와 디자인 gate를 모두 통과해야 제품 완료다.
