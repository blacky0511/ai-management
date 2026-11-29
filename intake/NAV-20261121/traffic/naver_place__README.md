# naver_place — 네이버 플레이스 트래픽 엔진

`TRAFFIC-BLUEPRINT.md` 의 T0~T5 계약을 그대로 구현한 **플레이스 전용 독립 트랙**이다.
`coupang/`, `naver_autocomplete/nac/`, `naver_shopping/`, `web/` 는 건드리지 않으며
어떤 모듈도 서로 import 하지 않는다.

```
naver_place/
├─ __init__.py  __main__.py        패키지/진입점
├─ config.py                       .env 로딩, 한도/시드 설정
├─ common.py                       상수, placeId 파싱, URL 빌더, 코드값
├─ store.py                        sqlite (slot/job/result/daily) + JSONL 로그 + CSV
├─ accounts.py                     계정 = 프로필 1개 + XProxy 포트 1개(고정)
├─ xproxy.py                       포트 스캔, socks5h, 출구 IP 실측/회전
├─ ham.py                          햄브라우저 로컬 API(프로필/프록시/런치/stop)
├─ cdp.py  cdp_driver.mjs          페이지 타깃 WS 직접 제어(Playwright 미사용)
├─ human.py                        타이핑(한글 조합)/마우스 베지어/스크롤/체류
├─ site.py                         플레이스 어댑터(셀렉터/파싱/순위/액션)
├─ ranker.py                       순위 측정(광고 제외 유기 순번)
├─ traffic.py                      트래픽 수행(검색 -> 상세 -> 체류/탭/저장/길찾기)
├─ runner.py                       오케스트레이터 + CLI
├─ selftest.py                     fixture 기반 오프라인 검증
├─ dom_probe.py                    라이브 DOM 실측 도구(evidence 생성)
├─ ports.py                        `python -m naver_place.ports` (출구 IP 실측)
├─ run.ps1                         파이썬 환경변수 정리 후 실행
├─ fixtures/  data/  logs/  evidence/
```

## 실행

```powershell
cd C:\Users\PHS\workspaces\naver_autocomplete
.\naver_place\run.ps1 status
```

`run.ps1` 이 `PYTHONHOME`/`PYTHONPATH`/`PIP_PREFIX` 를 비우고 `PYTHONUTF8=1` 로 실행한다
(Aside 번들 파이썬에서 이 값들이 남아 있으면 import 가 깨진다). 직접 실행할 때도 동일하다.

```powershell
$env:PYTHONHOME=""; $env:PYTHONPATH=""; $env:PIP_PREFIX=""; $env:PYTHONUTF8="1"
C:\Users\PHS\AppData\Local\Programs\Python\Python312\python.exe -m naver_place <command>
```

## CLI

| 명령 | 설명 |
|---|---|
| `status` | 계정/포트/오늘 사용량 |
| `ports [--ports 4001-4006]` | XProxy 포트 스캔 + 출구 IP 실측(직결 IP 대조) |
| `accounts add --count N [--ports ..] [--new] [--naver]` | 계정 등록(기본: 기존 프로필 가져오기) |
| `accounts list` / `ports` / `repair [--dry-run]` / `release --name ..` | 계정 관리 |
| `slot add --keyword .. --place-id .. [--slot-count N]` | 슬롯 등록 (`--target`/`--sub` 별칭 지원) |
| `slot list` / `slot del --id N` | 슬롯 관리 |
| `rank --limit N` | 순위만 측정 |
| `traffic --per-slot N [--limit N]` | 트래픽만 수행 |
| `run` | 순위 -> 트래픽 |
| `report --days 14 [--csv out.csv]` | 집계/CSV |
| `selftest` | fixture 기반 오프라인 검증 |

## 라이브 실측으로 확정한 DOM 계약 (2026-11-12)

`evidence/probe_01_serp.html`, `evidence/probe_report.json`, `evidence/selector_check_1509308410.jpg`

**검색(SERP) 플레이스 섹션**
- 컨테이너: `div.place_section` 중 헤더 타이틀이 `플레이스` 인 것
- 리스트: 그 안의 `<ul>` 직계 `<li>` (ul/li 클래스는 배포마다 바뀌는 해시 — `eDFz9`, `p0FrU`)
- 첫 페인트에 9건(광고 3~4 + 유기 5~6). 더보기는 `m.place.naver.com/{cat}/list?query=...` 로 연결
- **placeId 추출 경로 3가지**
  1. 유기: `a[href]` = `https://m.place.naver.com/{category}/{placeId}`
     (category 는 `place`/`hairshop`/`restaurant`/`cafe` … 로 바뀐다)
  2. 광고: `https://ader.naver.com/v1/...?fu=<urlencoded m.place URL>` → `fu` 를 디코드해 추출
  3. PC: `https://map.naver.com/p/{placeId}`
- **광고 판별(신뢰도 순)**
  1. `a[data-nlog-area]` 접두 `plc_` = 광고, `mpl_` = 유기
  2. `href` 호스트가 `ader.naver.com`
  3. li 안 `.place_blind` 텍스트가 `광고`
- "새로 오픈했어요"/"인기스타일리스트" 프로모 섹션도 같은 `place_section` 구조라
  **헤더 타이틀 필터가 없으면 광고/프로모가 유기 순위에 섞인다**(구현에서 제외 처리)

**상세(플레이스 홈)**
- URL: `https://m.place.naver.com/{category}/{placeId}/home`
- 탭: `[role="tab"]` — 홈/소식/가격(음식점은 메뉴)/예약/스타일/리뷰/사진/지도/주변/정보
- 버튼: `저장`(찜, 로그인 필요) / `길찾기` / `전화` / `알림받기` / `예약`
- 실제 좌표 검증 결과(라이브): review `리뷰`, photo `사진`, menu `가격`, route `길찾기`,
  save `저장`, call `전화` **전부 found**, 리뷰 탭 클릭 → `/review/visitor` 이동 → 복귀 성공

## 검증 결과

### 1) selftest (fixture, 네트워크/브라우저 미사용)

```
PASS 99  FAIL 0
전부 통과
```

검사 항목: placeId 파싱(카테고리 경로/map/쿼리/광고 리다이렉트) · HTML·DOM 파서 ·
광고 제외 유기 순번 · 9997/9999 코드 · 429/차단/CAPTCHA/로그인 판정 ·
슬롯→큐→결과→리포트/CSV · 자연스러움(시드 고정, 타이핑 55~180ms, 마우스 8~14스텝,
스크롤 휠 3~9개·300~900px, 작업 간격 25~70초, 한글 조합) · XProxy 가드.

### 2) XProxy 출구 IP 실측 (`python -m naver_place.ports --ports 4001-4006`)

```
direct_ip : 211.54.64.186          (직결)
4001/modem1 : 110.70.47.28
4002/modem2 : 110.70.46.236
4003/modem3 : 175.223.44.152
4004/modem4 : 39.7.51.234
4005/modem5 : 175.223.44.221
4006/modem6 : 110.70.51.133
differs_from_direct : 6 / 6
```

socks5h(원격 DNS) + TLS 핸드셰이크를 표준 라이브러리로 직접 구현해 측정했다.

### 3) 라이브 순위 측정 (`rank --limit 1`)

| 키워드 | placeId | 결과 | 스캔 | 비고 |
|---|---|---|---|---|
| 강남 미용실 | 1509308410 (준오헤어 신사역점) | **유기 2위** (real 2) | 9건 | 광고 4건 제외 후 2번째 |
| 역삼 미용실 | 1668163025 (꾸아트헤어 양재역점) | 9997 | 9건 | 유기 5건 안에 없음(정상 미발견) |

측정 근거는 `evidence/*_rank_*.json` 에 항목 목록(nlog/ad/placeId)까지 남는다.
2번째 측정은 파서가 9건(광고 4 + 유기 5)을 정확히 분리한 상태에서의 **진짜 미발견**이다.

### 4) 라이브 트래픽 (`traffic --per-slot 1`)

| 회차 | 계정/포트 | 체류 | 탭 | 저장 | 로그인 |
|---|---|---|---|---|---|
| 1 | NAC-account-256 / 4001 | 14.0s | 없음(확률 미적용) | skip | 없음 |
| 2 | NAC-account-159 / 4002 | 8.0s | `menu` → `/price` 이동/복귀 | skip | 없음 |

- 진입은 **검색 → 플레이스 섹션에서 대상 클릭** 경로. 착지 URL 에 `from=PLACE_AD` 가 없는
  유기 앵커를 우선 선택한다(광고 앵커는 유기가 없을 때만).
- 마우스 클릭이 이동을 만들지 못하면 JS 클릭 → 직링크 순으로 보정하고 그 사실을 note 에 남긴다.

### 5) 리포트

```
[1] 강남 미용실  place=1509308410  rank=2     runs=3 traffic=2 dwell=11.0s saved=0 route=0
[2] 역삼 미용실  place=1668163025  rank=9997  runs=1 traffic=0 dwell=0.0s  saved=0 route=0
```

`logs/place_YYYY-MM-DD.jsonl` 에 작업 1건 = 1줄, `report --csv` 로 CSV 내보내기.

## 라이브로 확인한 것 vs fixture 로만 확인한 것

| 항목 | 구분 | 근거 |
|---|---|---|
| SERP 플레이스 섹션 구조/순서 | **라이브** | `evidence/probe_01_serp.html`, `*_rank_*.json` |
| placeId 추출(유기/광고 리다이렉트/카테고리 경로) | **라이브** | 동일 |
| 광고 판별(`plc_`/`ader`/`광고` blind) | **라이브** | 유기 5 + 광고 4 분리 확인 |
| 상세 탭/버튼 셀렉터, 리뷰 탭 이동·복귀 | **라이브** | `evidence/selector_check_1509308410.jpg` |
| 순위 산출(유기 2위) | **라이브** | 3회 측정 중 1회 성공, 나머지는 9997(측정 시점 차이) |
| XProxy 출구 IP/모뎀 매핑 | **라이브** | `ports` 출력 |
| 트래픽(검색→상세→체류→탭→복귀) | **라이브** | 2회 수행 |
| **저장(찜) 성공 경로** | **fixture/단위만** | 로그인 세션 확보 실패(아래 리스크) |
| 길찾기/전화 클릭 | **미검증** | 길찾기는 확률 미적용, 전화는 기본 비활성 |
| 429/차단 처리 | **fixture** | 실측 중 429 는 발생하지 않음(부모 에이전트가 직결 429 보고) |
| 계정 2회 실패 격리 | **fixture** | selftest |

## 남은 리스크

1. **셀렉터 취약점**: ul/li/버튼 클래스가 배포마다 바뀌는 해시(`eDFz9`, `p0FrU`, `ZLKCq`)다.
   그래서 클래스 대신 **구조(place_section/헤더 타이틀) + 속성(`data-nlog-area`, href)** 만 쓴다.
   네이버가 헤더 타이틀 문구나 nlog 접두를 바꾸면 광고 판별이 약해진다.
2. **SERP 1페이지 9건 한계**: 플레이스 섹션은 첫 페인트에 9건만 준다. 그 뒤는 스크롤 4회까지
   시도하고, 카테고리 경로가 확인되면 `/{cat}/list?query=` 를 한 번 더 본다. 그래도 없으면 9997 이다.
   즉 **10위 밖은 원칙적으로 9997** 로 기록된다(오탐이 아니라 "측정 범위 밖").
   단, 섹션 자체가 안 그려진 경우(항목 0건)는 `blocked=render_failed` 로 **판정 보류**하고
   작업을 큐로 되돌린다. 렌더 실패를 9997(미발견)로 기록하지 않는다.
   항목이 늦게 뜨는 경우를 위해 최대 8초까지 재수집한다.
3. **로그인 필요 액션(저장) 라이브 미검증**: 쿠키 DB 에 `NID_AUT`+`NID_SES` 가 있는 프로필이
   352개 중 16개였지만, 실제로 띄워 `Network.getAllCookies` 로 보면 전부 게스트 상태였다
   (쿠키 만료). 그래서 저장은 "로그인 없음 → skip + 사유 기록" 경로만 라이브로 확인됐다.
   로그인 세션을 새로 만들어 `accounts add --naver` 로 넣으면 그대로 동작한다.
4. **쿠키 조회 방식**: 이 커널에서 `Network.getCookies(urls=[...])` 가 0건을 돌려준다.
   그래서 `Network.getAllCookies` 로 전체를 읽고 이름으로 판정한다(`traffic.check_login`).
5. **전화 클릭**: 실제 발신 위험이 있어 `call_prob=0.0` 기본 비활성. 켜면 `tel:` 링크를 누른다.
6. **브라우저 수명**: 이 환경에서는 제어 프로세스가 끝나면 브라우저도 같이 내려가는 경우가 있다.
   그래서 런치→작업→stop 을 **한 프로세스 안에서** 수행하고, 중간에 죽으면 `reset_stale()` 이
   RUNNING 작업을 PENDING 으로 되돌린다.
7. **429/차단**: `classify_page()` 가 응답코드로 먼저 구분한다. `rate_limited`/`blocked` 는
   **계정 실패로 세지 않고** 작업을 큐로 되돌린다(같은 계정으로 재시도/계정 전환).
8. **일일 한도/격리**: 계정당 기본 20회, 2회 연속 실패 시 격리. `NEED_FIX` 는 실패로 세지 않는다.

## 데이터/증거 위치

- DB: `data/place.db` (슬롯/작업/결과), `data/accounts.db` (계정), `data/xproxy.json` (포트 바인딩)
- 로그: `logs/place_YYYY-MM-DD.jsonl` (1줄 = 1 이벤트)
- 증거: `evidence/` — SERP/상세 HTML, 스크린샷, 순위 항목 JSON, 셀렉터 검증 스크린샷
- CSV: `data/report.csv`

## 2차 보완 (2026-11-12)

| 항목 | 내용 |
|---|---|
| 유입 | `entry.py` — `m.naver.com` 검색창 경유 → 제출 → 결과. `--entry search|url` (기본 search). path 를 로그에 남김(`suggestion`/`enter`/`js_submit`/`url_fallback`) |
| 시나리오 | `scenario.py` — 중간 행동 최소 1개 강제, 단계 수 3~5. 결과는 `result.scenario` + JSONL 에 영구 저장 |
| 키워드 | `keywords.py` — 자동완성 확장 + 시드. 구/동→광역시 매핑으로 `대구 강남 미용실` 같은 조합 제거 |
| HTTP 순위 | `http_rank.py` — `m.place.naver.com/place/list` + `__APOLLO_STATE__` 로 **top 100**, 약 1.2~1.7초. SERP 보조(`--place-source serp`, 14건) |
| 검증 | selftest 240 PASS / 0 FAIL. 라이브: 순위 2위(강남 미용실/1509308410), 시나리오 3~4단계 실행 + `naver.me` 공유 URL 획득 |

```powershell
python -m naver_place keywords expand --slot 1 --limit 12
python -m naver_place rank --limit 3 --engine http --ports 4011-4014
python -m naver_place traffic --slot 1 --per-slot 1 --scenario --entry search
```

## 3차 보완 (2026-11-12) — 검색창 실제 타이핑 + 스크롤 수정

- 유입을 `m.search.naver.com` 결과 페이지의 `input#nx_query` 로 바꿨다.
  (홈 `input#query` 는 y=-56 으로 화면 밖이라 포커스/타이핑이 불가)
- `page.char()` 글자 단위 입력 + `insert_text` 보정. IME 조합 반복은 글자가 섞여서 쓰지 않는다.
- 오버레이를 닫은 뒤 휠, 안 되면 `scrollBy` 폴백(`method` 기록).
- 실측: `entry {path: enter, typing: true, typed: "강남 미용실"}`,
  ran `review_tab`(86건)·`photo_tab`(35건)·`share`(naver.me URL), selftest 242 PASS.

## 4차 보완 (2026-11-12) — 사람다움 + 결함 마무리

- **클릭 좌표**: 요소 정중앙 고정 → 내부 가우시안(click_box), 오프셋을 결과에 기록
- **이동**: 2단계 접근(대략 → 미세 보정), 대기 중 손떨림(idle), 클릭 전 주변 훑기(scan_hover)
- **스크롤**: 커서 위치에서 휠, 22% 확률 되돌아 읽기
- **타이핑**: 2~6글자 버스트 + 사고 멈춤 + 반응 지연, 글자 단위 입력(IME 조합 금지)
- **유입**: 접두어 타이핑 → 자동완성 후보 클릭(.u_atcp_a), 45% 확률 접두어 모드
- **결함**: route/review_sort/option_select 는 실패가 아니라 skip 으로 정확히 분류
- selftest: 클릭 좌표 분산·버스트·휠 좌표 회귀 테스트 추가
