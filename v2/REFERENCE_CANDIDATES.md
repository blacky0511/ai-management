# 외부 기술 후보 목록

대표가 채택한 방침("외부 기술은 후보 목록에만 적고 자동 도입은 하지 않는다")의 그 목록이다. 2026-12-02 처음 만듦.

## 쓰는 법

- 여기 있는 것은 **설치 대상이 아니라 설계 레퍼런스**다. 통째로 설치하지 않는다.
- 조사는 `WORKCRAFT_LAYER.md`의 남은 일을 시작할 때, 그 일에 해당하는 후보 1~2개만 한다. 저장소 구조와 좋은 기능을 읽고 V2에 어떻게 구현할지 본다.
- 채택은 측정으로 좋아진 것만. 조사하면 "상태" 칸에 날짜와 한 줄 결론을 적는다.
- 아래 설명은 ChatGPT 대화(`meeting-notes/chatgpt-coding-skills-conversation-20261202-full.md`)에 적힌 내용을 옮긴 것이다. **저장소를 직접 열어 확인한 것은 아직 0건**이고, 채팅방 후기는 사용자들의 주관적 경험이다.

## A. 국내 커뮤니티에서 실제로 쓰는 것 (카카오톡 방 10-29~12-02 분석, 대화 끝부분)

대표가 말한 "슈퍼킷"은 Claude Code용 `claude-code-superkit`이 아니라 OMP용 `omp-superkit`이다.

| 후보 | 무엇 | V2에서 참고할 남은 일 | 상태 |
|---|---|---|---|
| [OMP Superkit](https://github.com/dbc-hbin/omp-superkit) | OMP(Oh My Pi) 하네스 확장. 코드 모드, 병렬 작업, 모델별 최적화. 긴 프롬프트보다 코드로 구현하는 데 집중 | 기계로 강제하는 방식 전반, (보류 중인) 모델별 프로필 | 미조사. ChatGPT 추천 1순위 |
| [Hypercore](https://github.com/alpoxdev/hypercore) | 여러 좋은 스킬·프롬프트(OMO, omp-ulw, Insane-search, Unslop)를 하나로 합친 패키지. hyper-design, hyper-seo, hyper-aso 포함 | 공통 지침 본문 다듬기, UI 디자인 지침 | 미조사. ChatGPT 추천 1순위 |
| [Oh My Pi (OMP)](https://github.com/can1357/oh-my-pi) | 코딩 에이전트 하네스 본체 | 하네스 설계, 컨텍스트 관리 | 미조사 |
| [OMP Superagent](https://github.com/dbc-hbin/omp-superagent) | 프로젝트별 업무 관리, 작업 조율, 메신저로 업무 지시 | V2 자체와 구조 비교(배정·조율) | 미조사 |
| [Cataly](https://github.com/vntrevx/Cataly) | 여러 코딩 에이전트 통합 관리 | 워커 운영, 중단·재개 | 미조사 |
| [OMP Dori](https://github.com/vntrevx/omp-dori) | 멀티 에이전트 오케스트레이션 | 워커 운영 | 미조사 |
| [Remorswarm](https://github.com/remorser58/Remorswarm_UX_QA_Skill) | 여러 사용자 유형(초보·숙련·모바일)으로 AI들이 UX·QA 검수. 제작자도 미완성이라 밝힘 | 독립 검수 자동화(실제 결과물 검증) | 미조사 |
| [Dots Superkit](https://github.com/remorser58/dots-superkit) | 서브에이전트에 공통 지침 전달, 워커 중단·재개 | 공통 지침 칸, 재개 | 미조사 |
| SnapCompact, Mnemopi, Hindsight | 컨텍스트 압축, 에이전트 기억, 장기 기억 검색 | 기억·인수인계 재주입 | 미조사 |
| Jevify | 코드 오류·회귀 분석 | 테스트·검사 약화 감지 | 미조사 |
| Insane-search | 검색·리서치 강화 | 재사용 우선 리서치 단계 | 대표 개인 스킬 `smart-crawl`이 이미 사용 중 |
| Unslop | 저품질 결과물 개선 | 요약·문서 품질 | 미조사 |

채팅방에서 나온 경험담(방향 판단에 참고): "스킬 덕지덕지하면 오히려 마이너스", "훅이랑 플러그인을 죽어라 깎아놨는데 새 모델 나와서 절반 이상 버림", "컴팩션하면서 스킬을 잊어버리는 것 같다". 슈퍼킷도 회귀 오류·핫픽스 이야기가 여러 번 나왔다. 이 방은 토큰 비용에 민감한 커뮤니티라 품질 우선인 대표와 목적이 완전히 같지는 않다.

## B. 해외 프레임워크·사례 (대화 앞·중간, ChatGPT가 "설치 대상에서 설계 레퍼런스로" 바꾼 10개)

| 후보 | 참고할 것 | V2에서 참고할 남은 일 | 상태 |
|---|---|---|---|
| Superpowers (obra) | 개발 절차(계획·TDD·디버깅·완료 전 검증) | 공통 지침 본문 | 11-02 제거. 재설치 안 함 |
| Matt Pocock (grill-me, research 등) | 요구사항 심문, 리서치 방식 | 재사용 우선 리서치 | grill-me는 개인 스킬로 보유 |
| Addy Osmani agent-skills | 실무 품질 관리(작은 단위 구현, 보안 점검) | 공통 지침 본문 | 미조사 |
| gstack | 실제 QA, 디자인 검증 | 독립 검수 자동화, UI 디자인 지침 | 미조사 |
| pstack | 기계적 검증, 반복 실수 방지 | 테스트 약화 감지 | 미조사 |
| Paperclip | AI 직원 조직 관리 | V2 구조 비교 | 미조사 |
| Gas Town | 워커·작업 관리 | 워커 운영 | 미조사 |
| Symphony | 자율 실행과 복구 | 중단·재개 | 미조사 |
| StrongDM Software Factory | 코드보다 실제 결과물 중심 검증 | 독립 검수 자동화 | 미조사 |
| EvoSkill | 자기 개선 실험 | 자기 발전(마지막 단계) | 미조사 |
