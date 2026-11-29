# 위임 지도 (누가 누구에게 어떻게 지시하는가)

제정 2026-11-21. 대표 질문: "총괄이랑 팀장이랑 역할을 명확히 해야 할 것 같은데. 팀장이랑 직원(각 프로젝트 어사이드 세션) 어떻게 구분해서 일 시킬 거야?"

실측 근거: 2026-11-21 20:00 KST, `state.db` + `aside session list` 읽기 전용 조회.

2026-11-28 셀프배포 시험 A의 담당자 `selfpost-case-a-internal`에 DeepSeek Harness 실행 세션 `selfpost-case-a-PILOT-71040934`를 연결했다. 별도 프로세스에서 같은 세션을 재개했고 도구와 업무 입력은 각각 0개였다. 운영 엘빈 방에서 시험 A가 일반 대화로 접수되므로 실제 배정은 보류한다. [업무별 명부와 검수·인수자](../state/cto-council.json)

---

## 1. 4층 구조

| 층 | 실체 | 대화 상대 | 하는 일 | 못 하는 일 |
|---|---|---|---|---|
| L0 대표 | 사람 | 총괄만 | 목표·승인·최종 판정 | — |
| L1 **총괄** | 이 세션 `5qn9cSya8HkeQeez` | 대표 | 접수·분담·결정·보고·장부 | 직접 실행(예외 3개 제외) |
| L2 **팀장 3** | 이 세션의 child | 총괄 | 각자 기획·자료·검수 전부 + 상호 검토 | 직원에게 직접 전송, 결정 |
| L3 **직원** | 프로젝트 세션 | 총괄이 대신 전달 | 소속 프로젝트 일 1건 수행 | 다른 프로젝트, 결정 |

## 2. 구분 규칙 (이거 하나만 보면 된다)

| 판별 | 정체 |
|---|---|
| `parent_id = 5qn9cSya8HkeQeez` | **팀장** |
| `project_id IS NOT NULL` | **직원** |
| 둘 다 아님 (`parent_id` 없음, `project_id` 없음) | 같은 Project의 다른 총괄 후보 → 총괄 아님. 건드리지 않음 |

## 3. 팀장 명부 (실측)

| 팀장 | 세션 | 모델 | 기본 강도 |
|---|---|---|---|
| 팀장1 | `uXWmW9kuZ2Nozrrn` | inferhub/combo/ds1017 | high (상향 xhigh) |
| 팀장2 | `zndH5b87c8VgqxuB` | openai-codex/gpt-6.1-sol | high (상향 xhigh) |
| 팀장3 | `EYR9TVdHpC7ZLpwW` | inferhub/combo/kimi-3-1-pro | high (상향 max) |

호출 방법: `aside.sessions.update(childId, {model:{...}})` 로 강도 명시 → `subagent resume`.

## 4. 직원 명부 (실측 20:00)

| 프로젝트 | 직원 창구 (고정) | 봇 | 전체 세션 수 |
|---|---|---|---|
| `adspower-global` | `C5TCHOJD8u9rpYu0` (해비실 텔레그램) | `idbank_aside_bot` | 2 |
| `adspower-packet` | `D0ZU724cjdOKQeZZ` (국비실 텔레그램) | `adspower_packet_bot` | 2 |
| `coupang-partners-v-2` | `ay2JA1tN9NXzblBD` | `coupang_partners_v2_bot` | **964** |
| `selfpost-py` | `s472hRORELasBNaV` | `selfpost_py_bot` | 38 |
| `naver-autocomplete` | `7KqHFMnVg7hR3T34` | **없음** | 1 |

주의: `coupang-partners-v-2`는 루틴이 **매시간 새 세션을 만든다**(964개). 그래서 "가장 최근 세션"이 아니라 **채널에 바인딩된 고정 세션**(`ay2JA1tN9NXzblBD`)을 직원 창구로 쓴다.

## 5. 전달 경로 (실측)

| 경로 | 총괄→팀장 | 총괄→직원 | 비고 |
|---|---|---|---|
| `subagent resume` | **가능** | 불가 | child 전용 |
| `message_agent` | 가능 | **불가** | 직원이 full-access, 총괄이 guard → 권한 차이로 차단 |
| 프로젝트 텔레그램 봇 DM | — | **가능**(봇 있는 4개) | 기존 허용 경로. 1곳 1회 |
| `aside session resume <id>` (CLI) | — | **후보·미검증** | CLI가 세션을 보는 것은 확인. 실제 주입은 미검증 |
| 대표가 직접 복사 | — | 금지 | 자동화 성공으로 세지 않음 |

### 왜 총괄이 직원에게 직접 못 보내나
- 총괄 세션 권한 = `guard`, 프로젝트 직원 세션 = `full-access`
- `message_agent`는 **권한이 더 높은 상대에게 전송을 거부**한다(실측: "has more permissions than you, is blocked by policy")
- 해소책 2개
  1. 프로젝트 봇 DM 경유 (현재 유일한 확실한 경로)
  2. 총괄 세션을 full-access로 올리면 `message_agent` 직접 가능 → **대표가 Settings에서만 변경 가능**

## 6. 그래서 "팀장이 일 시킨다"의 정확한 의미

팀장은 직원에게 **직접 전송할 수 없다**. 실제 흐름은 이렇다.

```
담당 팀장이 직원용 지시문 1건을 "작성"한다
   ↓
총괄이 그 문장을 "고치지 않고 그대로" 직원 창구로 전달한다
   ↓
직원이 수행하고 같은 번호로 회신한다
   ↓
검수 팀장이 원 회신 + 원자료를 대조한다
```

- 총괄은 **작성자가 아니라 전달자**다. 문장을 고치면 역할 위반.
- 팀장이 쓴 문장 원본은 `meeting-notes/<업무번호>.md` 에 남겨서, 전달본과 대조 가능해야 한다.

## 7. 한 건 처리 순서

1. 대표 목표 → 총괄이 업무번호 부여
2. 팀장1·2·3 동시 투입 → 각자 응답 수집
3. 상호 검토 1회 (각 팀장에게 나머지 두 원 제안 제시)
4. 총괄 결정: 채택안 / 담당 팀장 / 검수 팀장 / 완료 증거 기준
5. 담당 팀장이 지시문 1건 작성 → 총괄이 직원 창구로 1회 전달
6. 직원 회신 → 검수 팀장이 원근거 대조 → 통과/보완
7. 총괄 5줄 보고 + 장부 갱신

## 8. 현재 구멍 (2026-11-21 기준)

| 구멍 | 내용 | 영향 |
|---|---|---|
| `naver-autocomplete` 봇 없음 | 직원 창구로 보낼 경로가 없음 | 자동완성 업무는 대표가 직접 열거나 `aside session resume` 검증 필요 |
| 총괄 권한 guard | 직원에게 직접 못 보냄 | 모든 직원 전달이 텔레그램 경유 |
| `aside session resume` 미검증 | CLI로 세션 주입이 되는지 모름 | 검증되면 봇 없는 프로젝트도 자동화 가능 |
| 팀장 3명 전원 Kimi/Sol/DS | 같은 Project에 있어 서로 `message_agent` 가능하나 상호 검토는 총괄이 중계 | 팀장끼리 직접 토론은 아직 안 함 |

## 9. 대표가 알아야 할 한 줄

**대표는 총괄하고만 얘기하면 된다.** 나머지 세 층은 총괄이 호출·중계·검증한다.
대신 총괄이 직원에게 보낼 때는 **팀장이 쓴 문장을 그대로** 보낸다. 총괄이 내용을 만들면 그건 위반이고 `CORRECTIONS.md` 에 기록된다.

---

## 10. 보고 계통 (2026-11-21 대표 확정)

지시는 내려가고, 보고는 올라온다. **건너뛰기 없음.**

```
[지시 하달]                          [보고 상향]
대표(CEO)                            대표(CEO)
   ↓ 목표 한 줄                          ↑ 5줄 보고
총괄(CTO)                            총괄(CTO)
   ↓ 업무번호 + 분담                      ↑ 팀장 보고 취합 + 결정 기록
팀장 1·2·3                           담당 팀장 (검수 팀장 확인 후)
   ↓ 지시문 1건 작성                      ↑ 원 회신 + 원근거
직원(프로젝트 에이전트)              직원(프로젝트 에이전트)
```

### 규칙
- **직원은 CEO에게 직접 보고하지 않는다.** 반드시 담당 팀장을 거친다.
- **팀장은 CEO에게 직접 보고하지 않는다.** 총괄을 거친다.
- 총괄은 팀장 보고를 **그대로 전달하지 않고 취합·판정**해서 올린다. 검수 미통과 건은 "미완료"로 표시한다.
- 대표가 직원 방에 직접 들어가 확인하는 것은 가능하지만, 그것을 정규 보고로 세지 않는다.

### 현재 이 계통이 막히는 지점
| 구간 | 상태 | 이유 |
|---|---|---|
| CEO → CTO | 작동 | 이 방 |
| CTO → 팀장 | 작동 | `subagent resume` |
| **팀장 → 직원** | **막힘** | 팀장·직원이 서로 다른 Project + 권한 차이(guard vs full-access) |
| 직원 → 팀장 | **막힘** | 위와 같음(역방향도 같은 벽) |

**우회 경로(현재 유일)**: 총괄이 프로젝트 텔레그램 봇 DM으로 직원 창구에 전달하고, 직원 회신도 그 DM으로 받아 팀장에게 넘긴다.
이때 총괄은 **문장을 고치지 않는다**(팀장이 쓴 원문 그대로).

---

## 11. A검증 결과 — CLI 주입은 **작동한다** (2026-11-21 20:3x)

대표 지시 "A 검증부터 해봐"에 대한 실측.

### 실행
```
aside session resume 7KqHFMnVg7hR3T34 "[CTO-A검증] ... 'A검증 수신' 한 줄만 답해라" --account u0
exit=0
```

### 결과: **주입 성공, 응답은 실패**

| 항목 | 결과 |
|---|---|
| CLI exit code | **0** |
| 세션 transcript | `[user] [CTO-A검증] ...` **실제로 들어감** |
| Project 경계 | **통과함** (총괄 Project 없음 → 직원 `naver-autocomplete`) |
| 응답 생성 | **실패** — `xai-grok-oauth API error (429) Too many requests ... grok-4.6` |
| 세션 상태 | `errored` |

### 해석
- **`aside session resume` 는 Project 경계를 타지 않는다.** 이게 핵심 발견이다.
- 막힌 원인은 권한·Project가 아니라 **그 직원 세션에 묶인 모델(grok-4.6)의 rate limit** 이다.
- 즉 배관은 뚫려 있고, 수도꼭지(모델)만 잠겨 있었다.

### 그래서 계통은 이렇게 확정 가능
```
팀장 → (총괄이 CLI로 대신 실행) → 직원 세션
```
- 총괄이 `aside session resume <직원ID> "<팀장이 쓴 원문>"` 을 실행한다.
- **문장은 팀장이 쓰고, 총괄은 그대로 넣는다.** 고치면 위반.
- 텔레그램 봇 DM 없이도 전달 가능해진다(봇 없는 `naver-autocomplete` 도 커버).

### 남은 조건
1. 직원 세션의 모델이 살아 있어야 응답이 온다. `7KqHFMnVg7hR3T34` 는 `grok-4.6` 429 상태 → 모델 변경 또는 rate limit 해소 필요.
2. `aside session resume` 는 **동기 실행**이다. 응답이 올 때까지 블록된다. 긴 작업은 타임아웃 주의.
3. 회신 회수는 CLI stdout 또는 세션 transcript(`aside.sessions.messages`)로 확인.

### 11-2. 2차 검증 — 정상 모델에서 **왕복 성공** (2026-11-21 20:4x)

1차는 모델 429 때문에 응답만 실패했다. 정상 모델 세션으로 재검증했다.

```
aside session resume s472hRORELasBNaV "[CTO-A검증2] ... 'A검증2 수신' 한 줄만 답해라" --account u0
exit=0
continuing existing session: s472hRORELasBNaV
**[neglectedsins]** A검증2 수신
```

| 항목 | 결과 |
|---|---|
| CLI exit | **0** |
| 주입 | transcript `[user] [CTO-A검증2] ...` **확인** |
| 응답 | **stdout으로 회수됨** |
| 세션 상태 | `idle` (정상 종료) |
| 모델 | `openai-codex/gpt-6-astra` |

### 결론: 계통이 닫혔다

| 구간 | 경로 | 상태 |
|---|---|---|
| CEO → CTO | 이 방 | **작동** |
| CTO → 팀장 | `subagent resume` | **작동** |
| 팀장 → 직원 | 팀장이 작성 → 총괄이 `aside session resume` 실행 | **작동(검증됨)** |
| 직원 → 팀장 | 총괄이 CLI stdout/transcript 회수 → 팀장에게 전달 | **작동(검증됨)** |
| 팀장 → CTO | `subagent resume` | **작동** |
| CTO → CEO | 5줄 보고 | **작동** |

### 직원 세션 모델 현황 (2026-11-21 20:4x)

| 직원 | 프로젝트 | 모델 | 상태 |
|---|---|---|---|
| `C5TCHOJD8u9rpYu0` | adspower-global | inferhub/combo/ds1017 high | running |
| `D0ZU724cjdOKQeZZ` | adspower-packet | inferhub/combo/ds1017 high | running |
| `ay2JA1tN9NXzblBD` | coupang-partners-v-2 | openai-codex/gpt-6-astra high | idle |
| `s472hRORELasBNaV` | selfpost-py | openai-codex/gpt-6-astra high | **검증 통과** |
| `7KqHFMnVg7hR3T34` | naver-autocomplete | **xai-grok-oauth/grok-4.6** | **errored (429)** |

### 주의
- `7KqHFMnVg7hR3T34`(자동완성)는 grok-4.6 rate limit 상태다. 이 세션에 지시하면 주입은 되지만 응답이 안 온다. 모델 변경 또는 rate limit 해소가 필요하다.
- `aside session resume` 는 **동기(블로킹)** 다. 응답이 올 때까지 기다린다. 긴 작업은 타임아웃을 감안해야 한다.
