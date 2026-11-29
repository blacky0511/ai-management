# 라우팅 표 (누가 어느 방에서)

> 직원 창구·전달 경로 정본은 `hq/DELEGATION-MAP.md` 다. 이 표는 프로젝트 담당 범위만 다룬다.

담당 카드는 기존 운영 책임을 뜻하며 사람·프로필 지정이나 직원 방 자동발송 허가가 아니다. 2026-11-21 D-20261121-01에서 Project 등록, 세션 ID·채널 연결 ID, 이전 수신 기록을 구별해 대조했다. 아래는 기존 담당과 읽을 수 있는 범위이며, 이번 업무로 새로 부여한 권한은 없다. 서비스 가동 상태는 `state/projects.json` 참조.

| 프로젝트(원장 id) | 기존 담당 / 개별 팀장 | 기존 직원 창구·등록 근거 | 읽기 범위 / 금지 |
|---|---|---|---|
| 쿠파스 (`cpv2`) | `teams/cpv2.md`, 개별 팀장 미지정 | Project `coupang-partners-v-2`; 세션 `ay2JA1tN9NXzblBD`의 Telegram 연결과 Project 일치 | 기존 카드의 상태·발행 결과 조회만. 이번 업무 발송·발행 없음 |
| 셀프배포 (`selfpost`) | `teams/selfpost.md`, 개별 팀장 미지정 | Project `selfpost-py`; 세션 `s472hRORELasBNaV`의 Telegram 연결과 Project 일치 | 기존 카드의 포트·워커·발행 결과 조회만. 재시작·발행 없음 |
| 해비실 (`haevi`) | `teams/haevi.md`, 개별 팀장 미지정 | 등록된 직원 세션 ID 확인 안 됨 | A-04 선행요건 기록 확인만. 이전·기동하지 않음 |
| 자동완성 (`autocomplete`) | `teams/autocomplete.md`, 개별 팀장 미지정 | Project `naver-autocomplete`와 일반 세션 `7KqHFMnVg7hR3T34`는 존재. 전용 직원 중계 등록은 미확인 | 상태만 조회. A-03 미승인, 워커 기동 금지 |
| 국비실 (`gukbisil`) | `teams/gukbisil.md`, 실행 배정 없음 | 방 미등록, 신설 대상 아님 | A-02 범주 외 종결. 기동·터널·재상신 없음 |
| 플레이스 (`place`) | `teams/place.md`, 개별 팀장 미지정 | 등록된 직원 세션 ID 확인 안 됨 | 기존 산출물·진입점 확인만. 실행·게시 없음 |
| 구 PC 3종 (`naver-shopping` / `coupang-traffic` / `website`) | 각 건 `teams/oldpc.md`, 구 PC 담당자 미확정 | 세 프로젝트 각각 이 PC에서 지정된 직원 세션 미확인 | 기존 기록만. 원격 제어·종료·배포하지 않으며 실물은 각각 unknown |
| 재테크 (`finance`) | 기존 총괄 담당. 이번 올인원 팀장 1·2·3(각자 기획·자료·검수 전부)이 회의 후보이며 집행 담당 팀장 미선정 | Aside Project는 없음. 기존 Finance Study 개인 DM `aYHiJHeEXVtW7CNH`의 연결 ID와 수신 원문 확인. 그룹 `10uoWrWBwprC41O7`은 별도 | 기존 교육 산출물·운영 기록만 읽기. 개인 금융정보·거래·예약·발송 설정은 범위 밖. 등록과 사전 중계 승인은 별개 |

재테크 DM의 등록과 과거 점검 응답은 `finance-study/operations/telegram.md` 및 해당 세션 원문으로 대조했다. 총괄이 이 DM에 자동으로 업무를 중계할 기존 승인은 이번 확인에서 입증되지 않았다. 과거 테스트나 `connected` 표기를 새 발송권으로 쓰지 않는다. 이번 건의 실제 응답·미실시 단계는 [업무 기록](../meeting-notes/D-20261121-01.md) 참조.

## 방 또는 허용된 중계 경로가 없을 때

셀프배포의 `시험 A`는 전용 업무번호 `FOLD-UI-20261124-01:PILOT-71040934`와 직원 `selfpost-case-a-internal`을 사용한다. 이 직원은 텔레그램 도구가 없는 전용 DeepSeek Harness 세션에 연결됐다. 운영 배정은 보류 중이다. 이를 재개하려면 인증된 최초 엘빈 지시를 한 번만 접수하고, 같은 제출본에 대해 팀장 3의 검수증과 공식 엘빈의 인수증을 대조한 후 그 지시에만 한 번 답하는 경로가 필요하다. [업무별 담당자 명부](../state/cto-council.json)
1. CTO가 누락된 직원 ID·허용 범위·중계 권한 중 무엇이 비었는지 기록한다. 검증되지 않은 방을 대신 연결하지 않는다.
2. 승인이나 방 개설을 대표가 직접 해야 할 때만 최소 결정사항을 보고한다. 대표가 메시지를 옮기는 것을 운영의 기본값으로 삼지 않는다.
3. 동일 번호의 실제 직원 회신과 다른 팀장의 원근거 검수 없이는 완료로 바꾸지 않는다.

## FOLD-UI-20261124-01:DEV-THREAD-OK1 한정 실행 경로
- 대표 원본 user row 59668856 / 1795515186456 승인과 공식 HQ 결정을 근거로, 기존 ai-management 프로젝트 방 dYqmTszP5nQ8qaCY를 이 업무의 유일한 개발/브리지 실행 소유자로 지정한다. 새 직원방·독립 HQ를 만들지 않는다.
- 담당 팀장2 zndH5b87c8VgqxuB가 쓴 정확한 지시를 같은 업무 노트로 전달하며 독립 검수자는 팀장3 EYR9TVdHpC7ZLpwW다. HQ는 별도 Hermes 호출을 하지 않는다.
- 실행 직전 old hq-cto의 안정 유휴와 불확실 표식 부재를 확인한 뒤 같은 프로젝트의 공식 ask-hermes.ps1 -Mode new를 명시 Thread 없이 최대 1회. 뒤에는 저장된 새 기본 대화만 재사용한다. 기존 identity·모델·프로필·창구는 보존한다.
- FUN-R1 전범위 실제 앱·시험 구현이 목표. 코드 쓰기는 ai-management/apps/scout-office/** 및 이 업무의 격리 근거만. 기존 보드·운영 데이터·타 프로젝트·외부 전송/배포·계정/권한/네트워크/과금·감독 paused는 변경하지 않는다.
- 지시 전 readyToExecute=false이며 수신·착수·실제 모델 클라이언트 결과·독립 검수·실제 내부 수신증은 각 원근거로 구분한다. 다른 프로젝트의 전송·실행 권한으로 확대하지 않는다.

## HOME-SEC-20261125-75739373 CLOUD-ONLY-HOLD
- **현재 대표 정정으로 아래 기존 실행 경로는 보류됐다.** 구 PC 점검 요구·패치·복구·직원/Hermes 위임·의존성 준비 승인 요청·독촉·별도 발송을 하지 않는다. 이 정정은 새 사이트 구현 요청이 아니다.
- 기존 고객 홈페이지·DNS·메일·사령부 상태를 변경하지 않는다. 사령부 배포는 원본이 직접 담당한다. 완료된 읽기 근거만 현재 참고용으로 보존한다.
- 현재 정본: reports/HOME-SEC-20261125-75739373/CURRENT.md. 재개는 명확한 새 대표 지시가 있을 때만 한다.

### 아래는 정정 전 역사적 실행 경로 (현재 허가 아님)
- 근거는 회사 홈페이지 별도 원문행 75739373과 본건 3인 독립/교차 검토 후 CTO 결정이다. Fold의 제작·메일·계정·DNS 예외는 승계하지 않는다.
- 회사 website 직원/Aside Project는 미등록 그대로다. naver-website·Fold 원본방·다른 프로젝트 직원으로 대체하거나 HQ를 직원으로 가장하지 않는다.
- 담당 팀장2 zndH5b87c8VgqxuB가 작성한 인계문을 공식 HQ 5qn9cSya8HkeQeez가 정확히 전달한다. 코드 작성자는 기존 공식 ask-hermes.ps1의 홈페이지 전용 per-folder thread 하나, 별도 검수자는 팀장3 EYR9TVdHpC7ZLpwW다.
- 쓰기 Project는 reports/HOME-SEC-20261125-75739373/isolated/website이며 thread는 aside-4a1e9fabacd93564f198040d다. Git 기준 사본 andgivemarketing_website는 읽기 전용이고, 이것을 실제 운영 원본/새 운영 호스트로 지정한 것이 아니다.
- 첫 호출은 공식 정상 종료했지만 인계의 사전검증 증거 누락으로 제품 읽기·코드·시험0에서 행정 차단됐다. 원자료를 보존하고 독립 증거 검토 후 동일 대화 후속1회만 허용했다. 총 호출 최대2, 논리업무·writer 각1. 실제 공식 거부/미종료/충돌/uncertain은 우회하지 않는다.
- 네트워크 없는 합성 in-process 검증만 허용한다. 포트0 포함 listen·실외부 요청·실문의/자격 읽기·운영 수정/복구·DNS·계정·호스트·요금·게시/발송은 미승인이다. HQ 감독 paused 유지. 이 기록은 다른 업무의 상시 실행 허가나 홈페이지 운영 가동 증거가 아니다.
- 원근거: reports/HOME-SEC-20261125-75739373/hq-decision.json, hq-decision-amendment-1.md, preflight-correction-review.json.
