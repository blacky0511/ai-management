# naver_shopping — 네이버 쇼핑 트래픽 엔진

쿠팡(`coupang/`)·자동완성(`naver_autocomplete/nac/`)과 **폴더·DB·로그·설정이 분리된 독립 트랙**.
서로 import 하지 않는다. 계약은 `TRAFFIC-BLUEPRINT.md`(T0~T5)를 따른다.

```
python -m naver_shopping selftest                 # 오프라인 검증 (fixture)
python -m naver_shopping ports --ports 4001-4006  # XProxy 출구 IP 실측
python -m naver_shopping status
python -m naver_shopping accounts import --count 3
python -m naver_shopping slot add --keyword "미니 가습기" --target 87104657292 --sub 9560155022
python -m naver_shopping rank --limit 1 --ports 4001-4020 --evidence
python -m naver_shopping traffic --per-slot 1 --limit 1
python -m naver_shopping report --days 14 --csv out.csv
```

루트 통합 실행기: `.\naver_traffic.ps1 shopping rank -Limit 1` (옵션 이름 동일: `--limit` `--per-slot` `--ports` `--days` `--csv`, `slot add --keyword --target --sub --slot-count`).
이 폴더 단독 실행기: `.\run.ps1 rank -Limit 1 -Ports 4001-4020`.

---

## 1. 계층

| 계층 | 파일 | 내용 |
|---|---|---|
| T0 | `runner.py` | 슬롯 큐 → 계정 선택 → 회선 준비 → 작업 → 기록 → 다음 |
| T1 | `accounts.py`, `store.py` | 1 계정 = 1 햄브라우저 프로필 = 1 XProxy 포트(sticky) |
| T2 | `xproxy.py`, `ports.py` | socks5h(원격 DNS) 직접 구현, 회전 + 정착 IP 검증 |
| T3 | `site.py`, `ranker.py`, `traffic.py` | 진입 URL / 카드 판별 / 광고 제외 순번 / 액션 시퀀스 |
| T4 | `human.py` | 한글 조합 타이핑, 베지어 마우스, 휠 스크롤, 체류 |
| T5 | `store.py`, `logs/`, `evidence/` | JSONL 1줄 = 1작업, sqlite 집계, CSV |

브라우저는 `ham.py`(로컬 API) + `cdp.py`(페이지 타깃 WS 직접 제어)로 붙는다.
`cdp.py` 는 WebSocket(RFC6455) 클라이언트를 표준 라이브러리로 구현했다. **의존성 0**
(시스템 파이썬에 requests/PySocks 없음, playwright 사용 안 함).

---

## 2. 라이브 실측 (2026-11-12, 햄브라우저 프로필 + XProxy 4016/4017)

### 2.1 진입 URL

| 경로 | URL | 실측 결과 |
|---|---|---|
| 1차(모바일) | `https://m.search.naver.com/search.naver?where=m_shop&query={q}` | **200 OK**, 쇼핑파인더 모듈 정상 |
| 2차(가격비교) | `https://msearch.shopping.naver.com/search/all?query={q}` | 이 회선에서 **"쇼핑 서비스 접속이 일시적으로 제한되었습니다"** → 4290 |
| 2차(PC 호스트) | `https://search.shopping.naver.com/search/all?query={q}` | 동일 제한 문구(리다이렉트되어 msearch 로) → 4290 |
| 2차(보안확인) | 같은 URL, 다른 프로필/포트 | **CAPTCHA**("보안 확인을 완료해 주세요" + 영수증 퀴즈) → 4030 |

→ 그래서 **순위 측정 기준 경로는 모바일 쇼핑파인더**이고, 가격비교 리스트는
`max_page > 1` 일 때만 시도한다. 차단은 **계정 실패로 세지 않고** 4290/4030 으로 기록한 뒤
다음 계정으로 넘어간다(`AccountStore.mark` 의 soft 코드).

### 2.2 카드 DOM (실측 확정)

`li` 안의 **첫 `[data-nlog-area]`** 가 모듈/광고 구분자다.

| 구분 | data-nlog-area | 실제 |
|---|---|---|
| 광고 | `shp_fnd.a.adshop`, `shp_fnd.a.superitem`, `shp_fnd.a.info` | 5건 |
| 유기 | `shp_fnd.s.superitem`, `shp_fnd.p.out`, `shp_fnd.p.item` | 4건 |
| 노이즈 | `shp_fnd.m.t`, `shp_fnd.4.t`, `pwl.none.tit`, `brd_new.*` | 상품 카드 아님 |

* `nvMid` = `a[href]` 의 `nv_mid=(\d+)` 또는 `aria-labelledby="view_type_list_finder_{nvMid}"`
* 상품명 = `strong`, 가격 = 마지막 `"N,NNN"` span(할인 적용가)
* 상세 링크 = `https://cr3.shopping.naver.com/v2/bridge/searchGate?nv_mid=...` (클릭하면 스마트스토어/브랜드로 이동)
* **`data-nv-mid` / `data-product-id` 속성은 존재하지 않는다**(실측 0건). 이 두 속성으로 잡으려 하면 항상 0건이 된다.
* **`start=` 파라미터는 쇼핑파인더를 바꾸지 못한다**(실측: `start=16` 도 동일 결과). 페이지 누적은 가격비교 리스트에서만 가능.
* 페이지당 카드 9개(광고 5 + 유기 4) 고정. 무한 스크롤 없음(`scrollHeight` 13,364 고정).

### 2.3 상세 페이지 (실측)

```
https://m.brand.naver.com/carepod/products/9560155022     ← 브랜드
https://m.smartstore.naver.com/{store}/products/{productId} ← 스마트스토어
```

하단 고정 바에 `찜하기`(하트) / `신물하기`(장바구니) / `구매하기`(N페이) 버튼,
상단 탭에 `리뷰 3,273` / `Q&A 338` / `판매자정보` / `추천`.
`리뷰 전체보기`, `상품정보 펼쳐보기`, `옵션` 레이어가 있다.

### 2.4 로그인 판정

`NID_AUT` / `NID_SES` 쿠키 + 헤더 문구. 실측: 보유 프로필 20개가 쿠키 DB 에
`NID_AUT`+`NID_SES` 를 갖고 있었지만 **브라우저에서 만료 판정**되어 게스트로 떴다
(`document.cookie` 에 NID 없음, 페이지에 `로그인` 문구). 쿠키 DB 존재 ≠ 세션 유효.
그래서 `traffic.py` 는 찜/장바구니를 건너뛰고 `skipped: ["wish:login", ...]` 로 남긴다.

---

## 3. 실제 측정값 (라이브)

### 3.1 XProxy 출구 IP (`python -m naver_shopping.ports --ports 4001-4004`)

| 포트 | 모뎀 | 출구 IP | 박스 status | 직결과 다름 |
|---|---|---|---|---|
| 4001 | 1 | 175.223.26.68 | 일치 | O |
| 4002 | 2 | 39.7.54.31 | 일치 | O |
| 4003 | 3 | 175.223.35.167 | 일치 | O |
| 4004 | 4 | 175.223.27.4 | 일치 | O |

직결 IP = **211.54.64.186**. 4개 포트 모두 다른 IP, distinct egress 4개.

### 3.2 순위 (slot 1: 검색어 `미니 가습기`, nvMid `87104657292`)

| 시각 | 계정 | 포트 | 출구 IP | 작업순위 | 스캔 | 광고 제외 | 파서 |
|---|---|---|---|---|---|---|---|
| 05:16 | NAC-account-239 | 4017 | 110.70.55.118 | 5 | 5 | 10 | 수정 전 |
| 05:17 | NAC-account-256 | 4016 | 110.70.47.40 | 5 | 5 | 11 | 수정 전 |
| 05:19 | NAC-account-298 | 4017 | 110.70.55.118 | **1** | 1 | 10 | 수정 전 |
| 05:37 | NAC-account-239 | 4017 | 110.70.55.118 | **1** | 1 | 10 | **최종** |

05:16~05:19 는 카드 판정이 `data-nlog-area` 존재만 보고 `pwl.none.tit`(파워링크) 같은
비상품 모듈을 유기로 세던 시점이다. `nvMid(숫자 6자리 이상) 필수` 규칙으로 고친 뒤
(05:37) 유기 순번이 1로 정리됐다. 최종 파서 기준 실제 값은 **1위**, 광고 10건 제외.

같은 상품이 회선/세션에 따라 1위와 5위로 갈렸다(수정 전 기준). 파인더 유기 카드가 4개뿐이라
**1~4위는 회전 광고 아래 첫 유기 슬롯**이고, 그 앞에 붙는 유기 모듈(`shp_fnd.s.superitem`)이
세션마다 달라진다. 즉 이 경로의 순위는 "그 세션에 노출된 유기 카드 순번"이며,
절대 순위라기보다 **세션 기준 노출 순번**이다. (README 6장 리스크)

### 3.3 트래픽 1건 (slot 1, NAC-account-298 / 4017)

```
landed=true  dwell=14.35s  reviewed=true  work_rank=1
route=search>list>detail   skipped=["wish:login","cart:prob"]
evidence=evidence/traffic_slot1_1.jpg
```

상세 하단까지 스크롤해서 찜/장바구니/구매 버튼이 보이는 상태의 스크린샷이 남았다.
찜은 로그인 세션이 없어 **건너뛰었고 그 사실이 결과에 남았다**(조용한 성공 없음).

---

## 4. 코드값

| 코드 | 의미 | 계정 실패로 세는가 |
|---|---|---|
| `9999` | 미진행(작업 안 함) | - |
| `9997` | 상품 미발견(nvMid/productId 불일치 또는 노출권 밖) | O |
| `4290` | 차단/레이트리밋("접속이 일시적으로 제한") | **X** (계정 전환) |
| `4030` | CAPTCHA/보안확인 | **X** (계정 전환) |
| `4010` | 로그인 필요 | **X** |
| `4031` | 2FA/본인확인 | **X**, 전체 중단 |

---

## 5. 자연스러움 규격 (구현값)

| 항목 | 구현 |
|---|---|
| 타이핑 | 글자당 55~180ms(로그노멀 편차), 오타율 5%(3~7% 범위), 백스페이스 수정, 한글은 `ㅎ → 하 → 한` 조합(`Input.imeSetComposition`) |
| 마우스 | 3차 베지어 + 최소저크 8~14스텝, 클릭 전 hover 40~90ms, 누름 45~240ms |
| 스크롤 | 1회 300~900px, 휠 3~9개 연속, 25% 확률로 읽는 멈춤, 10% 확률 상단 복귀 |
| 체류 | 상세 10~20초(로그노멀, 상한 25초). 스크롤이 안 먹는 화면에서도 시간이 흐르도록 가드 |
| 작업 간격 | 25~70초 |
| 시드 | `Human(page, seed=42)` 로 동일 시퀀스 재현(selftest 검증) |

---

## 6. 남은 리스크

1. **셀렉터 취약점** — 카드 판별을 `data-nlog-area` 접두사(`shp_fnd.*`)에 의존한다.
   네이버가 모듈명을 바꾸면 카드 0건이 되고, 그때는 `9997`(미발견)로 보인다.
   `pwl.none.tit` 같은 노이즈 카드는 nvMid 가 없어 걸러지지만, 새 모듈이 nvMid 를 달고
   나오면 유기 순번이 밀릴 수 있다.
2. **순위 의미** — 모바일 쇼핑파인더는 유기 카드가 4개뿐이고 세션마다 구성이 달라진다.
   `max_page > 1` 로 가격비교 리스트를 봐야 진짜 페이지 누적 순위가 나오는데,
   현재 회선에서는 그 리스트가 4290/CAPTCHA 로 막힌다. 회선이 풀리면 `--max-page 5` 로
   바로 쓸 수 있게 코드는 준비되어 있다(실측으로 검증하지는 못했다).
3. **로그인 액션 미검증** — 찜/장바구니/옵션 코드는 있지만, 유효한 네이버 로그인 세션이
   없어 **라이브 성공을 한 번도 못 봤다**. `wish:login` skip 경로만 실측했다.
4. **프록시 불일치 1건** — NAC-account-256 의 proxyRef 가 다른 포트 레코드를 물고 있어
   브라우저 출구(175.223.26.250)와 배정 포트(4016 = 110.70.47.40)가 달랐다.
   `accounts repair` 로 교체했고 그 뒤 정상. 이 상태는 **프록시를 탄 것처럼 보이지만
   실제로는 다른 회선**이므로, 작업 전 `exit_ip` 대조를 계속 켜 둬야 한다.
5. **CAPTCHA/보안확인** — 가격비교 리스트에서 실제로 떴다. CAPTCHA 는 그 계정만 건너뛰고
   계속하지만, 같은 회선에서 반복되면 4290 이 누적된다.
6. **detail_url 폴백** — store 를 모르면 카탈로그 URL 로 떨어진다. 실제 이동은
   목록 카드 클릭으로 하므로 정상 경로에는 영향이 없지만, 직링크 옵션을 켜면
   store 를 알아야 한다.

---

## 7. 검증 범위 (라이브 vs fixture)

| 항목 | 라이브 | fixture |
|---|---|---|
| 진입 URL 200 | O (모바일 쇼핑파인더) | - |
| 카드 셀렉터/광고 판별 | O (`evidence/probe2_m_shop_dom.html`) | O |
| 상세 URL 패턴 | O (`m.brand.naver.com/.../products/...`) | - |
| 찜/장바구니 버튼 존재 | O (`evidence/probe11_detail_bottom.jpg`) | - |
| 순위 산출 | O (1위/5위 2회) | O |
| 트래픽 착지/체류/리뷰 | O (1건) | - |
| 찜/장바구니 실제 실행 | **X** (로그인 세션 만료) | - |
| 가격비교 리스트 페이지 누적 | **X** (4290/CAPTCHA) | O |
| 2FA 중단 경로 | X | O (코드 판정) |
| XProxy 출구 IP | O (4포트) | O (가드) |

---

## 8. 파일

```
naver_shopping/
├─ __init__.py  __main__.py  config.py  common.py  store.py
├─ accounts.py  xproxy.py  ports.py  ham.py  cdp.py
├─ human.py  site.py  ranker.py  traffic.py  runner.py  selftest.py
├─ run.ps1  README.md
├─ fixtures/   finder_sample.html  list_sample.html
├─ data/       naver_shopping.db  xproxy.json
├─ logs/       runner.jsonl  xproxy_verify 없음(ports 가 data/xproxy.json 갱신)
└─ evidence/   probe*.html/jpg (라이브 DOM/스크린샷), rank_slot1_*.jpg, traffic_slot1_1.jpg
```
---

## 9. 2026-11-12 보완: 키워드 계층 · 시나리오 엔진 · HTTP 순위 리더

계약 문서는 `TRAFFIC-SCENARIO.md` 이고, 아래 세 모듈이 그 구현이다.

### 9-1. HTTP 순위 리더 `http_rank.py` (curl_cffi, 브라우저 불필요)

```
python -m naver_shopping rank --limit 3 --engine http --ports 4005-4007
```

- 진입: `https://m.search.naver.com/search.naver?where=m_shop&query=<q>` (모바일 SERP)
- 파서: 카드 경계 `data-slog-content="shp_..."` + 광고 표식 `icon_nad` / `aria-label="광고"` / `ader.naver.com`
- 결과: `rank / code / scanned / ads_skipped / layout / port / egress_ip / cached / source / elapsed`
- 코드: 발견 → rank, 200인데 없음 → `9997`, 429/4290 → `RATE_LIMITED`, CAPTCHA/4030 → `BLOCKED`,
  5xx/타임아웃 → `RETRY`, 카드 0건 → `PARSE_EMPTY`, 심층 경로 로그인 페이지 → `LOGIN_REQUIRED`
- `RATE_LIMITED`/`BLOCKED`/`LOGIN_REQUIRED`/`RETRY` 는 **계정 실패로 세지 않고** 다음 포트로 넘어간다.
- 캐시: `(keyword, port, source)` 키, 기본 90초. **`data/rank_cache.json` 에 저장**하므로
  CLI 를 다시 실행해도(새 프로세스) 히트하면 `cached:true` 로 표시되고 네이버에 재요청하지 않는다.

**측정 한계(숨기지 않는다): 로그인 없이 쇼핑 순위는 SERP 1페이지 top ~10 이 최대다.**

| 경로 | 결과 |
|---|---|
| `m.search.naver.com?where=m_shop` | 200 / 1.5MB / 유기 9~16건 / 0.9~1.9초 |
| `&start=11`, `&page=2`, `&nso=...` | 같은 결과(페이지네이션 없음) |
| `search.shopping.naver.com/search/all` | 418 (차단) |
| `msearch.shopping.naver.com/search/all?pagingIndex=N` | 200 이지만 **네이버 로그인 페이지**(세션 필요) |

그래서 10위 밖이면 `9997` + `note="범위 밖(serp page1, 유기 N건 스캔)"` 로 **이유를 남긴다**.
유효한 `NID_AUT`/`NID_SES` 가 있으면 `--cookies-from-profile <profile_id>` 로 심층 경로를 시도하고,
로그인 페이지면 `LOGIN_REQUIRED` 로 기록한 뒤 SERP 결과로 폴백한다(조용한 성공 금지).

**레이아웃 함정**: `data-slog-content="shp_fnd` 로만 자르면 `shp_tli` 레이아웃 키워드에서 카드가 0건이 되어
롱테일이 전부 거짓 9997 이 된다(실측: `미니 가습기`=shp_fnd/유기 10, `가열식 미니 가습기`=shp_tli/유기 16).
그래서 `shp_` 로 자르고 모듈명은 `layout` 에 기록한다. 맨 `'광고'` 문자열로 광고 판별하면 오탐이 난다
(유기 카드에도 '광고' 텍스트가 있다).

### 9-2. 키워드 계층 `keywords.py`

```
python -m naver_shopping keywords expand --slot 1 --limit 12
python -m naver_shopping keywords rotate --slot 1 --count 3
python -m naver_shopping keywords add --slot 1 --text "미니 가습기 필터" --weight 1.5 --quota 2
python -m naver_shopping keywords list --slot 1
python -m naver_shopping keywords disable --slot 1 --text "미니 가습기 필터"
python -m naver_shopping slot add --keyword "..." --target <nvMid> --expand
```

- 테이블: `keyword_set` / `keyword` (기존 slot/job/account/result/daily 는 건드리지 않음)
- 확장: 시드(수정어/용도/속성/브랜드) + 네이버 자동완성(`ac.search.naver.com/nx/ac`, 인증 불필요) + 토큰 필터 + 정규화 중복 제거
- 가중치: 대표 3.0 / 자동완성 1.0 / 시드 0.7. 같은 문구가 양쪽에 있으면 **가중치 높은 쪽** 유지
- 로테이션: 쿼터 소진 제외 → `last_used` 오래된 절반에서 가중 랜덤, 날짜가 바뀌면 `used` 리셋

### 9-3. 시나리오 엔진 `scenario.py`

```
python -m naver_shopping traffic --per-slot 1 --scenario [--steps 3] [--no-wish] [--no-cart] [--no-share]
```

- 단계: `dwell, scroll_read, review_tab, review_sort, option_select, qna_tab, delivery, wish, cart, share, related`
- 가중 샘플링 2~5단계, 순서 `dwell → scroll_read → (탭/옵션) → (찜/장바구니) → share → 이탈`
- 결과는 단계마다 `done` / `skipped(reason)` / `failed(reason)` 로 남고, 집계는 `scenario` 필드의
  `{"ran":[...], "skipped":[...], "failed":{...}}` 이다.
- 로그인 세션이 없으면 `wish`/`cart` 는 후보에서 빠지고 `planned_skipped:{"wish":"login"}` 로 기록된다.
- `wish` 는 **토글**: 클릭 전 상태를 읽어 미적용일 때만 클릭하고 클릭 후 재확인한다(쿠팡 `_wish` 가드 이식).
  이미 찜이면 `skipped:already_wished` (해제 사고 방지).
- `cart` 는 담기 후 장바구니 수량/토스트를 확인하고, 증가가 없으면 `failed:cart_count_not_increased`.
  성공 시 `clean_cart` 기본값에 따라 정리한다.

### 9-4. human 보강

`coupang/humanize.py` 이식: `fitts_duration`, `plan_move`(3차 베지어+최소저크+오버슈트),
`reading_dwell`, `scroll_read_pause`, `away_pause_s`, `product_dwell_s`.
`Human.move_to` 는 이제 `plan_move` 를 쓴다. 한글 키 간 지연은 160~300ms.
시드 고정(`--seed`) 시 궤적/지연이 재현된다.

### 9-5. 실측 (2026-11-12, 이 보완 직후)

| 키워드 | 엔진 | rank | scanned | ads_skipped | layout | port | 출구 IP | 소요 |
|---|---|---|---|---|---|---|---|---|
| 미니 가습기 | http | 1 | 10 | 8 | shp_fnd | 4007 | 175.223.11.197 | 1.87s |
| 가열식 미니 가습기 | http | 1 | 16 | 12 | shp_tli | 4006 | 39.7.51.84 | 1.91s |
| 휴대용 미니 가습기 | http | 1 | 16 | 12 | shp_tli | 4005 | 110.70.27.240 | 1.89s |
| 미니 가습기 | browser(CDP) | 1 | 1 | 8 | - | 4016 | 110.70.47.40 | ~20s |

교차 검증: http 1위 = browser 1위. selftest 155 PASS / 0 FAIL.

### 9-6. 남은 리스크

- 로그인 없이 측정 가능한 범위는 SERP 1페이지(유기 9~16건)다. 10위 밖 상품은 `9997` 로만 나온다.
- 심층 경로(`msearch...pagingIndex`)는 유효 NID 세션이 있어야 하고, 현재 보유 프로필은 세션이 만료 상태다.
- SERP 순서는 세션/회선마다 ±1 흔들린다(광고/개인화). 같은 슬롯을 두 엔진으로 재면 ±1 은 정상.
- `traffic --scenario` 의 찜/장바구니는 로그인 프로필이 없으면 실행되지 않고 `skipped:login` 으로만 남는다.

## 2차 보완 (2026-11-12)

| 항목 | 내용 |
|---|---|
| 유입 | `entry.py` — `m.naver.com` 검색창 경유 → 제출 → 결과. `--entry search|url` |
| 시나리오 | `scenario.py` — 중간 행동 최소 1개 강제(3~5단계), `result.scenario` + JSONL 저장 |
| 키워드 | `keywords.py` — 자동완성 확장/시드/가중치/쿼터/로테이션 |
| HTTP 순위 | `http_rank.py` — `where=m_shop` 원본 HTML 파서. **레이아웃 `shp_fnd`/`shp_tli` 둘 다 처리**(`shp_` 로 자름). top ~10 이 한계 |
| 검증 | selftest 156 PASS / 0 FAIL. 라이브: `미니 가습기` 1위, 롱테일 2건 1위(shp_tli, 16건 스캔) |

알려진 결함: 상세 페이지에서 `scroll_read` 가 `scrollY_not_increased` 로 실패하는 경우가 있다(기록됨).
`msearch.shopping.naver.com` 심층 목록은 로그인 세션이 필요해 `LOGIN_REQUIRED` 로 남는다.

```powershell
python -m naver_shopping keywords expand --slot 1 --limit 12
python -m naver_shopping rank --limit 3 --engine http --ports 4015-4018
python -m naver_shopping traffic --slot 1 --per-slot 1 --scenario --entry search
```

## 3차 보완 (2026-11-12) — 실제 버그 수정

| 버그 | 증상 | 수정 |
|---|---|---|
| `cdp.evaluate` 화살표 함수 | `() => window.scrollY` 가 `{}` → 스크롤 판정 항상 실패 | 화살표 함수를 호출해서 값만 받음 |
| 착지 판정 | 로그인 벽을 착지로 오판(성공처럼 보임) | `site.landing_state()` 로 호스트/내용 검증, 로그인 벽은 `4010` |
| 스마트스토어 게스트 | `m.smartstore` 는 로그인 벽 | 로그인 벽 URL 에서 store 를 뽑아 `m.brand` 로 재시도 |
| 스크롤 | 오버레이가 휠을 먹어 scrollY 0 | 오버레이 닫기 + `scrollBy` 폴백(`method` 기록) |
| 검색창 타이핑 | 홈 `#query` 는 y=-56, 포커스 실패 | 결과 페이지 `#nx_query` 에서 실제 타이핑 후 Enter |

실측: `entry: {path: enter, typing: true, typed: "강남 미용실"}`, 스크롤 0→4681px, selftest 156 PASS.

## 4차 보완 (2026-11-12) — 사람다움 + 결함 마무리

- **클릭 좌표**: 요소 정중앙 고정 → 내부 가우시안(click_box), 오프셋을 결과에 기록
- **이동**: 2단계 접근(대략 → 미세 보정), 대기 중 손떨림(idle), 클릭 전 주변 훑기(scan_hover)
- **스크롤**: 커서 위치에서 휠, 22% 확률 되돌아 읽기
- **타이핑**: 2~6글자 버스트 + 사고 멈춤 + 반응 지연, 글자 단위 입력(IME 조합 금지)
- **유입**: 접두어 타이핑 → 자동완성 후보 클릭(.u_atcp_a), 45% 확률 접두어 모드
- **결함**: route/review_sort/option_select 는 실패가 아니라 skip 으로 정확히 분류
- selftest: 클릭 좌표 분산·버스트·휠 좌표 회귀 테스트 추가
