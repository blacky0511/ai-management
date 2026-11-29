# 직원 판단 기준에 쓴 1차 자료

조회일: 2026-11-24. 외부 스킬을 설치하거나 프롬프트를 그대로 복사한 것이 아니다. 이 표의 ‘사령부 적용’은 원문을 바탕으로 설계한 **우리 규칙**이지 해당 저자의 운영 요구가 아니다.

| 직접 읽은 글 | 가져온 기준 | 사령부 적용 / 가져오지 않은 것 |
|---|---|---|
| [Anthropic · Building effective agents](https://www.anthropic.com/engineering/building-effective-agents) | 예측 가능한 일은 단순한 흐름, 개방형 문제는 상황에 맞는 탐색. 복잡성은 이득이 있을 때만 | 일의 종류에 맞는 절차를 선택한다. 직원의 모델을 자동으로 바꾸거나 모든 일에 MOA를 붙이지 않는다. |
| [Michael Nygard · Documenting Architecture Decisions](https://cognitect.com/blog/2011/11/15/documenting-architecture-decisions) | 중요한 구조 결정 한 건에 배경, 상태, 결정, 좋은 결과와 나쁜 결과를 함께 기록. 뒤집힌 결정도 남김 | 기존 원장에 현행 유지안·선택 이유·되돌림·재검토 조건을 짧게 적는다. 사소한 변경마다 새 문서를 만들지 않는다. |
| [Google SRE · Effective Troubleshooting](https://sre.google/sre-book/effective-troubleshooting/) | 사용자 영향부터 보고, 경쟁 가설을 구분하는 관측이나 실험을 고른다. 음성 결과의 조건도 보존 | 정상/이상 한 쌍과 최초 불일치 경계를 찾는다. 긴급 완화는 승인된 범위만, 원인 해결과 별도로 보고한다. |
| [obra/superpowers · Systematic Debugging](https://github.com/obra/superpowers/blob/main/skills/systematic-debugging/SKILL.md) | 오류 원문·최근 변경·구성요소 경계를 확인하고, 작은 단일 변경으로 가설을 검증 | 증상만 덮는 패치를 피한다. 외부의 반복 횟수를 가져오지 않고 우리 기준인 두 번 보완 실패를 재판단 신호로 삼는다. |
| [Google Engineering Practices · Small CLs](https://google.github.io/eng-practices/review/developer/small-cls.html) | 관련 시험까지 포함하고 독립적으로 이해·검수할 수 있는 한 변경 | 파일 수나 줄 수로 자르지 않는다. 구현자가 바뀌어도 의미가 보이는 한 사용자 행동으로 나누고, 자동 커밋·푸시하지 않는다. |
| [Anthropic · Effective harnesses for long-running agents](https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents) | 다음 세션이 이어갈 진행 기록, 한 번에 한 과제, 사용자가 밟는 경로로 확인 | 새 직원이 읽을 기존 업무번호에 원근거·제외한 길·다음 질문을 남긴다. 별도 상주 프로세스나 자동 커밋은 도입하지 않는다. |
| [Anthropic · Demystifying evals for AI agents](https://www.anthropic.com/engineering/demystifying-evals-for-ai-agents) | 말한 내용과 실제 결과를 구분하고, 같은 과제의 시행을 나눠 비교 | 같은 모델·입력·도구 범위로 지침 유무를 비교한다. 한 번의 시연이나 답의 길이로 ‘CTO급’ 등급을 주지 않는다. |

앞서 정리한 대표 인터뷰·의도 확인 기준은 [기존 인터뷰 시트](../../INTERVIEW-SHEET.md)에 있다. 외부 기준보다 해당 업무의 대표 목표, 원문, 허용 범위가 먼저다.
