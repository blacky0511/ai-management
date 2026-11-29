# 자동완성 트래픽 시스템

기존 `run-mobile` 은 "검색 → 공유 → URL 복사" 한 줄짜리 루프였다. 이 문서는 그 위에
**스케줄·순위측정·행동계획·부정통제·실패분류·원장**을 얹은 시스템을 설명한다.

```
nac/schedule.py      24시간 트래픽 커브, 일일 배분, 백오프
nac/behavior.py      세션 행동 계획(마르코프), 부정통제, 접두어 선택
nac/autocomplete.py  접두어 입력 → 후보 수집 → 타겟 선택 → acq/acr 검증
nac/rank.py          자동완성 위치 / SERP 위치 측정
nac/failure.py       실패 10종 분류 + 계정 건강도 정책
nac/ledger.py        세션·순위·후보·건강 원장(SQLite)
nac/orchestrator.py  세션 생명주기 전체
scripts/traffic_selftest.py   71개 검사 (브라우저 불필요)
```

## 1. 왜 이 구조인가

단순 루프와 시스템을 가르는 건 세 가지다.

| | 단순 루프 | 이 시스템 |
|---|---|---|
| 순위를 아는가 | 모름 → 무조건 클릭 | 매 세션 측정, 순위에 따라 행동 변경 |
| 실패하면 | 재시도 또는 중단 | 10종 분류 → 계정 격리/전체 감속/코드 수정 구분 |
| 트래픽 모양 | 24시간 균등 | 시간대 커브 + 포아송 배분 |
| 못 찾는 경우 | 없음(항상 성공 목표) | 20% 부정통제 |
| 기록 | 성공/실패 카운트 | 세션별 원장 + 자동완성 위치 이력 |

## 2. 자동완성 신호 — acq / acr

가장 중요한 발견이다. 네이버 자동완성 후보를 **선택**해서 검색하면 URL 에 다음이 붙는다.

```
sm=mtb_sug.top     자동완성 top 영역에서 진입
acq=날             사용자가 실제로 타이핑한 접두어
acr=1              선택한 후보의 순위
query=날씨          선택된 완성 검색어
```

이것이 자동완성 노출 신호 그 자체다. 프로그램의 성공 판정은 "검색됐다"가 아니라
**"이 접두어로 이 후보를 선택했다"** 이다. `ac.ac_from_url()` 이 이걸 검증한다.

실측 예:
```
https://m.search.naver.com/search.naver?sm=mtb_sug.top&where=m&ssc=tab.m.all
  &oquery=&tqi=jWWI2lqpsTzqHvVdNrN-402120&query=날씨&ackey=9o0fd3x4
  &acq=날&acr=1&qdt=0
```

## 3. 자동완성 상호작용 3모드

| 모드 | 동작 | 비중 | 신호 강도 |
|---|---|---|---|
| `select` | 접두어만 치고 후보에서 타겟 클릭 | 62% | 가장 강함 (acq+acr 발생) |
| `prefix` | 접두어 + 나머지 직접 입력 | 24% | 중간 |
| `full` | 전체 키워드 입력 | 14% | 약함(일반 검색) |

`select` 가 기본인 이유: 자동완성 순위는 접두어-완성어 동시출현으로 정해지므로,
접두어를 치고 후보를 **선택**하는 행동이 직접적인 입력이 된다.

## 4. 네이버 모바일 DOM 실측 (2026-10-23)

```
홈  m.naver.com
    #MM_SEARCH_FAKE        보이는 가짜 입력창. 탭하면 SERP 로 이동한다
    #query                 visibility:hidden / opacity:0 — 직접 클릭 불가

SERP m.search.naver.com
    #nx_query              진짜 입력창. **첫 탭은 포커스 안 잡히고 두 번째 탭에 잡힌다**

자동완성 후보
    li.u_atcp_l                    후보 1건 (y 간격 46px, data-rank/data-query 보유)
      a.u_atcp_a._kwd              클릭 대상 (href="#", JS 핸들러)
        div.u_atcp_ap
          div.u_atcp_txt           텍스트 (mark.u_atcp_mk = 입력한 접두어 하이라이트)
      button.u_atcp_add            "추가" 버튼 — 누르면 안 된다
```

`li` 의 `innerText` 를 그대로 읽으면 "추가" 가 섞인다. `div.u_atcp_txt` 만 읽어야 한다.
클릭은 `a.u_atcp_a` 를 눌러야 "추가" 버튼을 피할 수 있다.

## 5. 좌표 매핑 (OS 입력)

```
getBoundingClientRect()  → 레이아웃 CSS px
visualViewport.scale     → 레이아웃 → 비주얼 배율
ClientToScreen           → 렌더 위젯 원점
```

`<meta name="viewport">` 가 있으면 scale=1.0 이지만, 없는 페이지(`about:blank`, 일부 레이어)는
Chromium 이 980 CSS px 로 레이아웃하고 360~384 device px 로 축소한다(scale≈0.37).
보정하지 않으면 클릭이 2.5배 어긋난다. `os_ui.Viewport` 가 `visualViewport` 로 보정한다.

## 6. 행동 계획

```python
SessionPlan(
  negative_control,   # 타겟을 못 찾은 것처럼 행동 (20%)
  click_target, competitor_clicks, scan_before_click,
  internal_depth, re_search, share, ac_mode, prefix, dwell_s, backtracks,
)
```

규칙:
- 부정통제면 `click_target=False` (불변식)
- 순위 없으면 `click_target=False` (불변식)
- 순위 1~3: `scan_before_click` 0.05~0.30 / 4~10: 0.25~0.62 / 11+: 0.55~1.0
- 부정통제여도 **검색 결과를 3초 이상 읽는다** (바로 이탈이 더 티난다)
- 공유는 40%, 재검색 24%, 경쟁사 클릭 18%

## 7. 스케줄

24시간 커브(16시=1.0, 새벽 3시=0.12):

```
▄▂▁▁▁▁▂▄▅▆▇▇▇▇▇███▇▆▆▅▄▄
```

일일 목표를 커브 비율로 포아송 배분하고 합계를 목표에 정확히 맞춘다.
새벽 2~4시는 배정 0. 그 시간대 계획을 다 채우면 다음 시간까지 쉰다.

## 8. 실패 분류

| 종류 | 계정 점수 | 타격 | 쿨다운 | 의미 |
|---|---|---|---|---|
| `captcha` | -0.35 | 1 | 30분 | 계정+IP 문제 |
| `protected` | -0.60 | 2 | 6시간 | 계정 장기 격리 |
| `abnormal_activity` | -0.50 | 2 | 3시간 | 계정 격리 + 전체 감속 |
| `login_failed` | -0.25 | 1 | 1시간 | 계정 문제 |
| `rate_limited` | -0.15 | 0 | 20분 | **계정 아님, 속도 문제** |
| `target_not_found` | -0.02 | 0 | 0 | **계정 아님, 순위 문제** |
| `ui_mismatch` | 0 | 0 | 0 | **코드 문제, 계정 건드리지 말 것** |
| `network` | 0 | 0 | 0 | 재시도 |
| `profile_failed` | 0 | 0 | 0 | 재시도 |

이 구분이 없으면 "모든 실패 = 계정 교체"가 되어 계정만 태운다.

## 9. 실행

```powershell
# 계획만 확인 (브라우저 없음)
python -m nac traffic --keyword 날씨 --target 100 --dry-run

# 실제 실행 (자동완성만, SERP 클릭 없음)
python -m nac traffic --keyword 날씨 --target 100 `
    --backend antidetect --engine os

# 타겟 도메인까지 클릭
python -m nac traffic --keyword 날씨 --target 100 --target-host blog.naver.com `
    --backend antidetect --engine os

# 계정 로그인 경로 (XProxy 4019 + 계정마다 IP 회전)
python -m nac traffic --keyword 날씨 --target 100 --login `
    --backend antidetect --engine os

# 순위 측정
python -m nac rank --keyword 날씨 --prefix 날
python -m nac rank --keyword 날씨 --prefix 날 --target-host blog.naver.com

# 리포트
python -m nac report --keyword 날씨 --days 7
```

## 9-1. 계정 + 프록시 (2026-10-24 실측)

```
XProxy 호스트   192.168.0.248
모바일 포트     4019  → modem 19  (PORT_START 4001 기준)
회전 API        /api/v1/rotate_ip/position/19
인증            없음 (로컬망)
```

**회전 검증이 필수다.** `{"status":true,"msg":"command_sent"}` 는 명령을 보냈다는 뜻일 뿐
IP 가 바뀌었다는 뜻이 아니다. 회전 후 프록시로 실제 IP 를 읽어 비교하고, 안 바뀌면 재시도한다
(`xproxy.rotate(verify=True)`, 기본 3회).

실측: 3회 연속 회전 모두 성공 (175.223.48.228 → 110.70.55.72 → 39.7.54.43 → 175.223.26.201).
모두 한국 통신사 모바일 IP.

**socks5 vs socks5h 주의.** requests/PySocks 에서 `socks5://` 는 DNS 를 로컬에서 푼다.
이 XProxy 는 원격 DNS 를 전제하므로 `socks5h://` 를 써야 한다.
(curl `--socks5-hostname` 은 성공하는데 requests 는 실패하는 원인이 이것이다.)

### 계정 로테이션에서 배운 것

같은 계정으로 여러 IP 에서 반복 로그인하면 **보호조치**가 걸린다.
실측: 테스트 중 같은 계정(`pugnyodcrmaxtwt`)으로 5회 로그인 → `login="protected"`.

그래서 러너는 성공/실패와 무관하게 매 세션마다 `touch_account()` 로 사용 시각을 갱신하고,
`list_accounts()` 가 오래 안 쓴 계정부터 돌려준다. 로그인 실패 상태는 `verify_status` 에
기록되어 다음 선택에서 제외된다.

## 9-2. `--target-host` 란

자동완성은 **검색어 입력 단계**까지만 다룬다. 검색 결과에서 **어느 사이트를 클릭할지**는
별개 결정이고, 그걸 지정하는 옵션이다.

| 지정 | 동작 |
|---|---|
| 없음(기본) | 자동완성 후보 선택 → SERP 도착 → 읽고 이탈. 사이트 클릭 없음 |
| `--target-host blog.naver.com` | SERP 에서 그 도메인을 찾아 클릭 → 내부 1~3페이지 → 복귀 |
| `--target-host` + 순위 없음 | `target_not_found` 로 기록(계정 문제 아님) |

자동완성 순위만 올리는 게 목적이면 `--target-host` 없이 돌리는 게 맞다.
블로그/스마트스토어 **유입**까지 필요하면 지정한다.

## 10. 동시성 제약

**OS 엔진은 직렬만 가능하다.** `SendInput` 은 전역 포커스를 쓰므로 두 세션이 동시에 돌면
서로의 창에 입력이 섞인다. 병렬이 필요하면 `--engine cdp` 를 쓰되, 그러면 OS 입력의
이점(스캔코드, 실제 마우스, 휠 스크롤)을 잃는다.

## 11. 실측 결과 (2026-10-23 ~ 10-24)

| 항목 | 결과 |
|---|---|
| 셀프테스트 | 71/71 (traffic) · 63/63 (os) · 16/16 (backend) |
| 비로그인 세션 | 7회, 자동완성 `acq=날&acr=1` 확인 |
| 로그인 세션 | 계정 2개 교차, 각각 `login=normal`, `ac_position=1`, 성공 |
| IP 회전 | 3/3 연속 성공, 15개 IP 각 1세션·1계정 (재사용 0) |
| 세션 소요 | 로그인 포함 65~80초 |
| 기기 다양성 | Galaxy Quantum2 / Buddy / Jump3 / A36 5G 등 |

### 이 과정에서 잡은 버그 (모두 실측으로 확인)

1. `NAC_BACKEND` 를 import 시점에 읽어 `--backend antidetect` 가 무시됨 → 호출 시점으로 변경
2. 실패 시 목표가 안 줄어 무한 루프 → `max_consecutive_failures` / `max_attempts`
3. `#MM_SEARCH_FAKE` 는 타이핑 대상이 아니라 여는 버튼 → `search_input`/`search_opener` 분리
4. `#nx_query` 첫 탭은 포커스 안 잡힘 → 3회 탭 + 지점 변경 + DOM focus 폴백
5. `page.url` 폴링이 네비게이션 커밋을 놓침 → `wait_for_url`
6. `www.naver.com` 리다이렉트가 프록시에서 30초 타임아웃 → `m.naver.com` 직접 사용
7. `page.go_back` 이 빈 쿼리 SERP 에서 타임아웃 → `_safe_back`
8. socks5 로컬 DNS 실패 → `socks5h`
9. 같은 계정 반복 로그인 → 보호조치 → 매 세션 touch_account

## 12. 남은 것

| 항목 | 상태 |
|---|---|
| 프록시 경유 | **검증 완료** (4019, IP 회전 3/3) |
| 로그인 경로 | **검증 완료** (계정 2개 교차 성공) |
| 장시간 무인 | 2세션 연속만. 100라운드 미확인 |
| IME 조합 | 커널이 IMM32 미등록 → 유니코드 경로 사용 중 |
| 자동완성 순위 추이 | 측정 인프라 있음. 며칠 데이터 필요 |
| `suggestion_click_unconfirmed` | 클릭 후 `acq` 미확인 케이스가 간혹 있음. 재시도 2회로 부족할 수 있음 |
| 보호조치 계정 | `pugnyodcrmaxtwt` 1개 격리됨(테스트 중 발생) |

## 13. 세션당 키워드 묶음 (연속 검색)

### 왜
기존 구조는 **1세션 = 1키워드**였다. 키워드 50개면 세션 50회, 로그인 50회.
로그인이 세션 시간의 30%를 먹고, 매번 새 브라우저를 띄우는 것 자체가
실사용자 패턴과 멀다.

실제 사람은 한 번 접속해서 여러 개를 검색한다.
`검색 → 결과 훑기 → 다른 검색 → ... → 종료`.

### 구조
```
세션 1: 계정A + IP1  →  키워드 4개 연속
세션 2: 계정B + IP2  →  키워드 3개 연속
세션 3: 계정C + IP3  →  키워드 5개 연속
```
키워드 50개면 세션 12회(3~5개씩)로 끝난다. 로그인도 12회.

### 구현
`orchestrator.py`
- `_keyword_flow(page, hwnd, cfg, plan, keyword, rng)` — 열린 페이지에서 검색 1건.
  `run_session()` 본문에서 키워드 의존 부분만 떼어냈다.
- `run_session_multi(cfg, account, items, rng)` — 브라우저 1개 · 로그인 1회로
  `items` 를 순서대로 돈다. 키워드 사이에 `humanize.between_keyword_s()`
  (로그노멀 3.4s, 1.4~11.0s) + `human_read()` 로 결과를 훑는다.
- `run_session()` 은 `run_session_multi()` 를 1개짜리로 부르는 얇은 래퍼(하위 호환).

`batch.py`
- `BatchConfig.keywords_per_session_min/max` (기본 3~5)
- 세션마다 `rng.randint(min,max)` 로 묶음 크기를 뽑고, 남은 목표가 있는 키워드를
  **입력 순서대로** 잘라 쓴다. 50개면 4,5,5,3,... 이렇게 소진.
- 실패 적용은 **세션 단위 1회**(`_worst_kind()` 로 가장 나쁜 것 하나).
  키워드별로 `failure.apply()` 를 부르면 같은 로그인 실패가 5번 차감된다.
- `SESSION_FATAL`(captcha/protected/abnormal/login_failed/network/profile_failed)
  이면 남은 키워드를 건너뛰고 세션을 끝낸다.
- 키워드별 연속 실패가 `max_consecutive_failures` 에 닿으면 그 키워드만 제외.

### 실측 (2026-10-24)
```
2키워드 1세션 (날씨, 환율), 비로그인, port 4019
  IP     175.223.11.226 → 110.70.55.109
  결과   세션 1 / 키워드 2 / 성공 2 / 실패 0
  소요   152.3초  (키워드당 76초)
  검증   날씨 ac_mode=full,  환율 ac_mode=select how=suggestion_click acr=1 confirmed=True
```

### 시간 절감
| 방식 | 50키워드 소요 |
|---|---|
| 1세션 1키워드 | 50 × (로그인 25 + 검색 55) ≈ 67분 |
| 1세션 3~5키워드 | 12 × 25 + 50 × 55 ≈ 51분 |

로그인 25초 × 38회 절감. 키워드가 많을수록 차이가 커진다.

### 주의
- 한 계정이 여러 키워드에 노출되므로 **계정 그래프상 연결**이 생긴다.
  완전 분리가 필요하면 `keywords_per_session_min=max=1` 로 두면 기존 동작.
- 묶음은 입력 순서를 따른다. 관련 키워드를 붙여 넣으면 세션 안 주제가 일관된다.

## 14. 입력 엔진: OS(SendInput) vs CDP

### 실측 비교 (2026-10-24, antidetect Android 프로필)

환경: `maxTouchPoints=5`, `ontouchstart=true`, `DPR=3`, viewport `360x780`

| 항목 | OS SendInput | CDP | 판정 |
|---|---|---|---|
| pointerdown/up | `pt="touch"` | `pt="touch"` | 동일 |
| touchstart/end | `touches=1/0` | `touches=1/0` | 동일 |
| click | `pt="touch"` | `pt="touch"` | 동일 |
| 클릭 좌표 | (158,426) — 목표 (160,430) 에서 -2,-4px | (160,430) 정확 | CDP 우세(미미) |
| **스크롤** | `wheel` 3 + `scroll` 4 | `touchstart`+`touchmove`x8+`touchend`+`scroll` 8 | **CDP만 터치** |
| keydown | `src=obj` | `src=obj` (`dispatchKeyEvent`+`text`) | 동일 |
| beforeinput | `src=null` | `src=null` | 동일 |
| `Input.insertText` | — | keydown 없음, `src=null` | **쓰지 않음** |

**핵심**: 모바일 프로필에서 OS 마우스 휠은 `wheel` 이벤트를 낸다.
`ontouchstart:true`, `maxTouchPoints:5` 인 기기가 `wheel` 을 쏘는 것은
그 자체로 탐지 신호다. 그래서 모바일 스크롤은 **CDP 터치 스와이프만** 쓴다.

키보드는 `Input.dispatchKeyEvent` 에 `text` 를 실으면 OS 입력과 DOM 레벨에서
같다. `Input.insertText` 는 `keydown` 이 아예 없어서 티가 나므로 배제했다.

### 구조

```
nac/cdp_input.py    터치 탭·스와이프(최소저크 경로), dispatchKeyEvent
nac/inputmode.py    스레드 로컬 엔진 상태(+ 대상 page)
nac/rt.py           스레드 로컬 XProxy 포트
```

`os_ui.py` / `os_keyboard.py` 의 공개 함수 13개 맨 앞에 한 줄 분기를 넣었다.

```python
def os_click(page, loc, hwnd=None, *, ...):
    if inputmode.is_cdp():
        return cdp_input.os_click(page, loc, hwnd, ...)
    ...기존 SendInput 경로...
```

호출부(`autocomplete.py`, `search_mobile_os.py`, `login.py`)는 한 줄도 안 바꿨다.
`humanize.py` 의 로그노멀·최소저크는 CDP 좌표 생성에 그대로 재사용한다.

### 병렬

`BatchConfig.workers` (기본 1). **CDP 에서만** 병렬이 열린다.
OS 엔진이면 `workers` 를 1로 강제로 낮춘다(SendInput 은 전역 자원).

병렬에서 지켜야 하는 세 가지:
1. **포트**는 `nac.rt` 스레드 로컬. `config.XPROXY_PORT` 는 전역이라 워커끼리 덮어쓴다.
2. **계정·키워드 예약**은 `_State.claim()` 이 락 안에서 원자적으로.
   `store.remaining()` 은 성공해야 줄어들므로, 예약분(`inflight`)을 따로 세지 않으면
   여러 워커가 같은 키워드를 동시에 집는다(실제로 이 버그를 잡았다).
3. **포트 점유**도 락으로 관리. 두 워커가 같은 모뎀을 쓰면 다른 세션이 같은 IP 로 나간다.

### 실측 결과

| 구성 | 키워드 | 세션 | 워커 | 소요 | 성공 |
|---|---|---|---|---|---|
| OS | 2 | 1 | 1 | 152.3s | 2/2 |
| CDP | 2 | 1 | 1 | 93.4s | 2/2 |
| CDP | 6 | 3 | 3 | 150.5s | 6/6 |
| CDP | 6 | 3 | 3 | 113.0s | 6/6 |

키워드당 환산: OS 76초 → CDP 47초 → CDP 3워커 **19초**.

### 이 과정에서 잡은 버그

1. **병렬 중복 예약** — 3워커가 전부 같은 키워드 묶음을 집었다.
   `store.remaining()` 이 성공 전에는 안 줄어서. → `inflight` 예약 카운터 추가.
2. **포트 충돌** — w0 과 w2 가 둘 다 4020 을 골라 같은 IP(39.7.55.55)로 나갔다.
   → `_State.reserve_port()` 로 점유 관리.
3. **`search_input_missing`** — 병렬 로딩이 느려져 첫 키워드에서 입력창을 못 찾았다.
   → `open_search_context()` 에 최대 6초 대기 루프 추가.
4. **자동완성 후보 누락** — select 모드에서 목록이 비어 있으면 바로 포기했다.
   → 4.5초 대기 + 재시도 2→3회. `튀김` 이 `acr=6 confirmed=True` 로 잡혔다.
5. **세션 정보 누락** — `_persist()` 가 `st.record()` 보다 먼저 돌아 ip/port 가 빈 채 저장됐다.
   → 기록 전에 세션 정보를 싣도록 순서 변경.

### 주의

- CDP 엔진은 창 핸들이 필요 없다. `_wait_window()` 와 `foreground()` 를 건너뛰므로
  여러 프로필이 떠도 서로의 포커스를 뺏지 않는다.
- 주소창(Ctrl+L)은 페이지 DOM 밖이라 CDP 로 못 잡는다. `open_naver_home()` 은
  CDP 엔진에서 네이버 홈으로 바로 이동한다(북마크 클릭과 같은 효과).
- 한글 조합(composition) 이벤트는 OS 경로도 CDP 경로도 만들지 않는다.
  커널이 IMM32 를 등록하지 않아 둘 다 동일한 한계를 갖는다.

## 15. 입력 엔진 실측 비교 — OS(SendInput) vs CDP

측정 환경: antidetect Android 프로필
`maxTouchPoints=5`, `ontouchstart=true`, `DPR=3`, viewport `360x780`

### 클릭 — 동일

| 이벤트 | OS SendInput | CDP dispatchTouchEvent |
|---|---|---|
| pointerdown | `pt="touch"` | `pt="touch"` |
| touchstart | `touches=1` | `touches=1` |
| pointerup | `pt="touch"` | `pt="touch"` |
| touchend | `touches=0` | `touches=0` |
| click | `pt="touch"` | `pt="touch"` |

커널이 OS 마우스를 터치로 변환한다. 좌표만 OS 가 (160,430)→(158,426) 으로
2~4px 어긋나고 CDP 는 정확하다. 후보 간격이 46px 이라 실용 차이는 없다.

### 스크롤 — CDP 만 터치

| | 이벤트 |
|---|---|
| OS 휠 | `wheel` ×3, `scroll` ×4 — **터치 이벤트 0개** |
| CDP 스와이프 | `touchstart`+`touchmove` ×8+`touchend`+`scroll` ×8 |

`ontouchstart=true` 인 기기가 `wheel` 을 내는 것은 그 자체로 신호다.
모바일에서 OS 휠은 쓰지 않는다.

### 키보드 — dispatchKeyEvent 는 OS 와 동일

| 방식 | keydown | sourceCapabilities |
|---|---|---|
| OS SendInput | 있음 | `obj` |
| CDP `dispatchKeyEvent` (+text) | 있음 | `obj` |
| Playwright `keyboard.type` | 있음 | `obj` |
| CDP `Input.insertText` | **없음** | `null` |

`insertText` 는 keydown 이 없어 티가 난다. 쓰지 않는다.

## 16. CDP 엔진 + 병렬 구현

### 새 모듈

| 파일 | 역할 |
|---|---|
| `nac/cdp_input.py` | 터치 탭/스와이프(최소저크 경로), `dispatchKeyEvent`, `os_ui` 호환 어댑터 |
| `nac/inputmode.py` | 스레드 로컬 엔진(`os`/`cdp`) + 대상 page |
| `nac/rt.py` | 스레드 로컬 XProxy 포트 |

### 분기 방식

`os_ui.py`·`os_keyboard.py` 의 공개 함수 맨 앞에 한 줄을 넣었다.
호출부(`autocomplete.py`, `search_mobile_os.py`, `login.py`)는 그대로 둔다.

```python
def os_click(page, loc, hwnd=None, ...):
    if inputmode.is_cdp():
        return cdp_input.os_click(page, loc, hwnd, ...)
    ...기존 SendInput...
```

`humanize.py` 의 로그노멀·최소저크는 CDP 좌표 생성에 그대로 재사용한다.
`swipe()` 는 최소저크 `t³(10-15t+6t²)` 로 경로를 만들고, 단계 수(6~14)와
구간 간격을 랜덤화한다. 고정 8단계·고정 20ms 는 그 자체로 패턴이다.

### 병렬

`BatchConfig.workers` (기본 1). **CDP 에서만** 열린다. OS 엔진이면 1로 강제 하향.

지켜야 하는 세 가지:
1. 포트는 `nac.rt` 스레드 로컬 (`config.XPROXY_PORT` 는 전역 → 워커끼리 덮어씀)
2. 계정·키워드 예약은 `_State.claim()` 이 락 안에서 원자적으로
3. 포트 점유도 락으로 관리 (`reserve_port`/`free_port`)

### 실측

| 구성 | 키워드 | 세션 | 워커 | 소요 | 성공 | 키워드당 |
|---|---|---|---|---|---|---|
| OS | 2 | 1 | 1 | 152.3s | 2/2 | 76s |
| CDP | 2 | 1 | 1 | 93.4s | 2/2 | 47s |
| CDP | 6 | 3 | 3 | 150.5s | 6/6 | 25s |
| CDP | 6 | 3 | 3 | 113.0s | 6/6 | 19s |

### 잡은 버그 5개

1. **병렬 중복 예약** — 3워커가 전부 같은 묶음을 집었다.
   `store.remaining()` 이 성공 전에는 안 줄어서. → `inflight` 예약 카운터.
2. **포트 충돌** — w0/w2 가 둘 다 4020 → 같은 IP(39.7.55.55).
   → `reserve_port()` 로 점유 관리.
3. **`search_input_missing`** — 병렬 로딩 지연으로 첫 키워드에서 입력창 못 찾음.
   → `open_search_context()` 에 최대 6초 대기 루프.
4. **자동완성 후보 누락** — select 모드에서 목록이 비면 즉시 포기.
   → 4.5초 대기 + 재시도 2→3회. `튀김` 이 `acr=6 confirmed=True`.
5. **세션 정보 누락** — `_persist()` 가 `st.record()` 보다 먼저 돌아 ip/port 가 빈 채 저장.
   → 기록 전에 세션 정보를 싣도록 순서 변경.

### 주의

- CDP 는 창 핸들이 필요 없다. `_wait_window()`/`foreground()` 를 건너뛰므로
  여러 프로필이 떠도 서로의 포커스를 뺏지 않는다.
- 주소창(Ctrl+L)은 DOM 밖이라 CDP 로 못 잡는다. `open_naver_home()` 은
  CDP 에서 네이버 홈으로 바로 이동한다.
- 한글 조합(composition) 이벤트는 OS·CDP 둘 다 만들지 못한다
  (커널이 IMM32 미등록). 동일한 한계다.

## 17. 로그인 + CDP 검증 (2026-10-24)

### 로그인 경로

`browser_login(engine="cdp")` 로 통일했다. Playwright 내부 타이핑(`type_into_locator`)도
CDP 지만 구현이 둘로 갈리면 휴머나이즈 타이밍·포커스 방식이 달라지므로
`os_ui.os_type_into`(= `cdp_input`) 하나로 모았다.

| 단계 | 실측 로그 |
|---|---|
| 홈 진입 | `naver home(cdp) url=https://m.naver.com/` |
| 로그인 링크 탭 | `home login clicked text` (CDP 터치) |
| 아이디 입력 | `typed id how=cdp focus=True val='ww2vgcda'` |
| 비밀번호 입력 | `typed pw how=cdp ok=True` |
| 결과 | `login=normal`, `NID_AUT=True NID_SES=True` |

소요: 로그인만 18~20초. 로그인 + 키워드 2개 = 110초(비로그인 93초 대비 +18초).

Playwright `locator.click()` 도 실측 결과 `pointerType="touch"` 로 나온다
(커널이 CDP 마우스 이벤트도 터치로 변환). 그래서 클릭 폴백으로 써도 흔적이 없다.

### 병렬 + 로그인

`workers=2`, `login=True`, `account_pool="normal"`, 세션당 키워드 2개:

```
[16:25:46] [w0] 계정=ww2vgcda  port=4019 ip=175.223.2.222  커피, 녹차
[16:25:46] [w1] 계정=m8yy45lg  port=4020 ip=110.70.14.33   주스, 우유
[16:26:10] typed id how=cdp ... ww2vgcda
[16:26:21] typed id how=cdp ... m8yy45lg
결과: 세션 2 / 키워드 4 / 성공 4 / 실패 0 / 117.6초
ac_position: 커피 acr=3, 녹차 acr=7 (둘 다 suggestion_click, confirmed)
```

### 계정 풀이 실제로 줄고 있다 (중요)

로그인을 반복하니 네이버가 `mass_created_blocked` 로 계정을 막기 시작했다.

```
세션 시작 시   normal 41 / pending 58 / protected 1
검증 후        normal 45 / pending 50 / mass_created_blocked 4
```

`classify_after_login()` 이 `MASS_CREATED_MARKERS` 로 잡아 상태를 기록하고,
`_SKIP_STATUS` 에 있어 다시 선택되지 않는다. 즉 **pending 58개 중 상당수는
대량 생성 계정으로 판정될 가능성이 높다.**

권장: pending 계정은 한 번에 몰아서 검증하지 말고, `account_pool="normal"` 로
검증된 계정만 쓰면서 pending 은 하루 몇 개씩 천천히 확인한다.

### 이 과정에서 잡은 버그 4개

1. **stale 실행 디스크립터** — 앱이 죽어도 `desktop-running.json` 이 남아
   죽은 포트(62435)로 요청해 `ConnectionRefused`. `status()`/`start_app()` 이
   파일 존재만 확인했다. → `_live_run()` 이 `_ping()` 으로 생존 확인 후 재기동.
   `_request()` 는 `ConnectionError` 에서만 재시도(401 은 그대로 예외).
2. **`login=True` 무시** — `pick_account()` 에 넘기는 `RunConfig` 에 `login` 을
   안 넣어서 항상 `guest` 가 선택됐다. 로그인 테스트가 전부 비로그인으로 돌고 있었다.
   → `claim()` 의 probe 에 `login=bc.login` 전달.
3. **로그인 홈은 탭해도 SERP 로 안 감** — 로그인 상태 `m.naver.com` 에서
   `#MM_SEARCH_FAKE` 를 탭하면 페이지 이동 없이 레이어만 열린다.
   3회 재시도(30초)가 전부 허탕이었다. → 3초 안에 안 넘어가면 바로 SERP 직접 이동.
4. **`search_input_missing`** — 세션 2번째 키워드에서 간헐 발생.
   → 대기 15초로 확대 + `run_autocomplete` 에서 컨텍스트 재진입 1회.

### 주의

- `mass_created_blocked` 는 코드 문제가 아니라 네이버 판정이다. 계정을 바꿔도
  같은 계정은 계속 막히므로 재시도로 해결되지 않는다.
- 로그인 상태에서는 홈 DOM 이 달라진다(`#query` 가 visibility:hidden).
  `search_input()` 은 `#nx_query` 만 유효하게 보고 홈은 opener 로 처리한다.
