# 외부 기술 후보 목록

대표가 채택한 방침("외부 기술은 후보 목록에만 적고 자동 도입은 하지 않는다")의 그 목록이다. 2026-12-02 처음 만듦.

## 쓰는 법

- 여기 있는 것은 **설치 대상이 아니라 설계 레퍼런스**다. 통째로 설치하지 않는다.
- 조사는 `WORKCRAFT_LAYER.md`의 남은 일을 시작할 때, 그 일에 해당하는 후보 1~2개만 한다. 저장소 구조와 좋은 기능을 읽고 V2에 어떻게 구현할지 본다.
- 채택은 측정으로 좋아진 것만. 조사하면 "상태" 칸에 날짜와 한 줄 결론을 적는다.
- 아래 설명은 ChatGPT 대화(`meeting-notes/chatgpt-coding-skills-conversation-20261202-full.md`)에 적힌 내용을 옮긴 것이다. 저장소를 직접 열어 확인한 것은 "12-02 조사"라고 적힌 3건뿐이고(GitHub API로 일부 파일만 읽음, 실행·설치 안 함), 채팅방 후기는 사용자들의 주관적 경험이다.

## A. 국내 커뮤니티에서 실제로 쓰는 것 (카카오톡 방 10-29~12-02 분석, 대화 끝부분)

대표가 말한 "슈퍼킷"은 Claude Code용 `claude-code-superkit`이 아니라 OMP용 `omp-superkit`이다.

| 후보 | 무엇 | V2에서 참고할 남은 일 | 상태 |
|---|---|---|---|
| [OMP Superkit](https://github.com/dbc-hbin/omp-superkit) | OMP(Oh My Pi) 하네스 확장. 코드 모드, 병렬 작업, 모델별 최적화. 긴 프롬프트보다 코드로 구현하는 데 집중 | 기계로 강제하는 방식 전반, (보류 중인) 모델별 프로필 | **12-02 조사**(일부 파일 읽음): 실재, 별 25, 최신 커밋 12-02. 시스템 지시문을 모델별 프리셋으로 통째 교체하고 하위 에이전트에는 축약판을 준다(`index.ts`의 `before_agent_start`, `prompts/models/`). 편집 차단·테스트 약화 검사 같은 코드 강제는 찾지 못함. `dbc-hbin/omp-ulw`는 이 저장소의 옛 이름으로 보임 |
| [Hypercore](https://github.com/alpoxdev/hypercore) | 여러 좋은 스킬·프롬프트(OMO, omp-ulw, Insane-search, Unslop)를 하나로 합친 패키지. hyper-design, hyper-seo, hyper-aso 포함 | 공통 지침 본문 다듬기, UI 디자인 지침 | **12-02 조사**(약 10개 파일): 실재, 별 16, MIT. 스킬 41개가 공통 규칙 파일 하나(`instructions/harness-engineering/references/skill-common-rules.md`)를 한 줄로 가리키는 방식이고 주입·훅은 없다. 테스트를 실행하지 않고 건너뛴 테스트·약한 단언을 찾는 정적 스캔(`skills/hyper-cleanup/scripts/scan-test-junk.sh`)은 남은 일 2번 때 참고. **12-03 그 스캔을 읽음**(350줄, bash+awk): 주어진 테스트 파일에서 초점 표시(`.only`, `fit`)·건너뛰기(`.skip`, `xit`, `@pytest.mark.skip`, `#[ignore]`, `t.Skip`)·고정 대기·자기 자신과의 비교·약한 단언·소스 글자 검색 6종을 줄 단위 패턴으로 찾고, 찾은 것은 후보일 뿐 자동으로 지우지 않는다. 그쪽은 "지금 파일에 있는 나쁜 테스트"를 찾고 우리 D-031은 "이번 변경이 기존 테스트·검사를 약하게 했는가"를 본다. 건너뛰기·초점 표시 목록만 참고했고 코드는 가져오지 않았다. "Insane-search·Unslop 포함"은 코드 검색 0건, OMO·omp-ulw는 묶은 것이 아니라 "재작성"이라고 적혀 있음 |
| [Oh My Pi (OMP)](https://github.com/can1357/oh-my-pi) | 코딩 에이전트 하네스 본체 | 하네스 설계, 컨텍스트 관리 | 미조사 |
| [OMP Superagent](https://github.com/dbc-hbin/omp-superagent) | 프로젝트별 업무 관리, 작업 조율, 메신저로 업무 지시 | V2 자체와 구조 비교(배정·조율) | 미조사 |
| [Cataly](https://github.com/vntrevx/Cataly) | 여러 코딩 에이전트 통합 관리 | 워커 운영, 중단·재개 | 미조사 |
| [OMP Dori](https://github.com/vntrevx/omp-dori) | 멀티 에이전트 오케스트레이션 | 워커 운영 | 미조사 |
| [Remorswarm](https://github.com/remorser58/Remorswarm_UX_QA_Skill) | 여러 사용자 유형(초보·숙련·모바일)으로 AI들이 UX·QA 검수. 제작자도 미완성이라 밝힘 | 독립 검수 자동화(실제 결과물 검증) | 미조사 |
| [Dots Superkit](https://github.com/remorser58/dots-superkit) | 서브에이전트에 공통 지침 전달, 워커 중단·재개 | 공통 지침 칸, 재개 | **12-02 조사**(일부): `remorser58/dotomation`으로 이름이 바뀜, 별 9, 라이선스 없음. 공통 6항을 코드가 하위 에이전트에 넣고 SHA로 판본을 고정하며, 완료 보고 때 허용 경로 밖 변경·필수 검사 미통과를 코드로 거부한다(`tools/subdots.py`). 우리 D-028~D-030과 같은 구조라 새로 가져올 것은 없음 |
| SnapCompact, Mnemopi, Hindsight | 컨텍스트 압축, 에이전트 기억, 장기 기억 검색 | 기억·인수인계 재주입 | 미조사 |
| Jevify | 코드 오류·회귀 분석 | 테스트·검사 약화 감지 | 미조사 |
| Insane-search | 검색·리서치 강화 | 재사용 우선 리서치 단계 | 대표 개인 스킬 `smart-crawl`이 이미 사용 중 |
| Unslop | 저품질 결과물 개선 | 요약·문서 품질 | 미조사 |

채팅방에서 나온 경험담(방향 판단에 참고): "스킬 덕지덕지하면 오히려 마이너스", "훅이랑 플러그인을 죽어라 깎아놨는데 새 모델 나와서 절반 이상 버림", "컴팩션하면서 스킬을 잊어버리는 것 같다". 슈퍼킷도 회귀 오류·핫픽스 이야기가 여러 번 나왔다. 이 방은 토큰 비용에 민감한 커뮤니티라 품질 우선인 대표와 목적이 완전히 같지는 않다.

### 12-02 조사에서 나온 것 (남은 일 1번 "글 지침 묶음" 착수 때, 저장소 3곳)

- 세 저장소 모두 규칙이 결과를 좋게 했다는 측정 근거가 없다. Hypercore에 측정 장치가 있지만 "절차 표시를 빠뜨린 횟수"를 세는 것이고 결과 품질은 재지 않는다. omp-superkit README는 "모델이 따르는지는 검증하지 않는다"고 직접 적었다.
- 우리 공통 지침 6개 중 5개(최소 변경, 재사용, 재현 테스트, 추측 금지, 보고 형식)는 세 곳에도 같은 취지가 있다. "비밀값을 코드에 적지 않기"는 읽은 범위에서 찾지 못했다.
- 공통 지침에 **넣지 않고 후보로만** 적어 둔다(측정 단계에서 같은 과제로 비교한 뒤 정한다. 대표가 채택한 본문은 `ops/worker-guides/COMMON-DRAFT.md` 그대로다):
  1. "최소 변경"을 "요청을 완성하는 가장 작은 변경(영향받는 호출부 포함, 빈 껍데기·임시 구현을 완성으로 내지 않기)"으로. "최소"만 강조하면 덜 고치는 쪽으로 틀릴 수 있다는 것이 근거(omp-superkit `dots/AGENTS.md`, dotomation `modes/dots-only/RULES.md`).
  2. "통과시키려고 테스트를 지우거나 건너뛰거나 약하게 바꾸지 않는다, 원인 모르는 증상을 guard·retry·특수 처리로 덮지 않는다" 한 줄(omp-superkit `prompts/models/shared-prompt.js`, Hypercore `skills/hyper-tdd/SKILL.md`). 앞부분은 남은 일 2번에서 기계 검사로 만든다.
  3. 워커는 테스트를 돌릴 수 없으므로 요약에서 "읽어서 따라가 본 것"과 "실행해 본 것"을 구분하게 하기(dotomation `profiles/astra/PROFILE.md` 5항). 12-02 연습 Run에서 워커가 돌려 보지 않은 테스트를 "수정 전 실패, 수정 후 통과"라고 적은 것이 같은 문제다(실제로는 맞았다. 코어 밖에서 따로 확인함).
- 확인하지 못한 것: omp-superkit이 실제로 조립하는 지시문 길이, Hypercore의 리뷰·정리 스킬 본문, dotomation `subdots.py` 전체(624KB 중 일부만 읽음).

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
