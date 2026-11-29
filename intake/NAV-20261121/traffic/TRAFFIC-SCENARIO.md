# 네이버 플레이스 / 쇼핑 — 키워드 · 시나리오 · curl_cffi 순위 (2026-11-12 보완 설계)

쿠팡 쪽 보완분(`coupang/search_flow.py`, `coupang/humanize.py`, `coupang/traffic.py` 의
토글 가드·랜덤 옵션)을 두 네이버 트랙에 이식한다. 이 문서는 **두 트랙이 공유하는 계약**이고,
구현은 `naver_place/` 와 `naver_shopping/` 에 각각 따로 들어간다(서로 import 금지).

---

## 1. 왜 바꾸는가

지금 두 트랙은 "검색 → 상세 → 체류 → 탭 1~2개"로 끝난다. 실제 유입은 그 사이에
**저장 · 공유 · 리뷰 더보기 · 길찾기 · 옵션 선택 · 장바구니 · 목록 재방문** 같은
중간 행동이 여러 개 섞인다. 그리고 순위 측정을 브라우저로 하면 1건에 20초+ 걸려서
키워드를 여러 개 돌릴 수 없다.

그래서 세 가지를 추가한다.

1. **키워드 계층** — 대표키워드 + 자동완성 확장(long-tail) + 가중치/쿼터/로테이션
2. **시나리오 엔진** — 중간 행동을 가중 확률로 조합, 각 단계는 실행/건너뜀/실패를 따로 기록
3. **HTTP 순위 리더** — `curl_cffi` 로 브라우저 없이 순위 측정 (실측 약 1초/건)

---

## 2. curl_cffi 순위 리더 (실측 완료)

`curl_cffi` 0.15.0 설치 확인. `impersonate='chrome124'` + 모바일 UA + XProxy socks5h 조합이
이 환경에서 그대로 동작한다. **브라우저 없이** 순위가 나온다.

### 2-1. 실측값 (2026-11-12)

| 대상 | URL | 결과 |
|---|---|---|
| 쇼핑 | `m.search.naver.com/search.naver?where=m_shop&query=미니 가습기` | 200 / 1.58MB / 유기 51~52건 / **0.9~1.4초** |
| 플레이스 | `m.search.naver.com/search.naver?where=m&query=강남 미용실` | 200 / 1.78MB / `mpl_` 53 · `plc_` 35 / **1.1초** |
| 키워드 확장 | `ac.search.naver.com/nx/ac?q=...&con=1&frm=nv&ans=2&r_format=json` | 200 / 10개 long-tail |
| 프록시 | `socks5h://192.168.0.248:4001` | 출구 `175.223.45.81`, 네이버 200 |

### 2-2. 쇼핑 파싱 규칙 (원본 HTML, JS 실행 없음)

```
카드 경계   <li ... data-slog-content="shp_XXX:00000009_xxxx">
            **모듈명이 레이아웃마다 다르다**: shp_fnd(파인더) / shp_tli(리스트)
            → `data-slog-content="shp_` 로 잘라야 한다. shp_fnd 로만 자르면 롱테일에 0건이 나온다.
상품 ID     href 안의 nv_mid=(\d+)   (또는 "nvMid":)
광고 판별   icon_nad | aria-label="광고" | ader.naver.com  **셋뿐**
            '광고' 문자열만으로 판별하면 오탐(유기 카드에 '광고' 텍스트가 있는 경우 있음)
유기 순번   광고 li 를 제외하고 등장 순서대로 1,2,3...
```

실측: `미니 가습기`(shp_fnd) → 유기 9~10건, `87104657292` = **1위**.
`가열식/휴대용/무선 미니 가습기`(shp_tli) → 유기 16건.
**shp_fnd 로만 자르면 롱테일 4개가 전부 0건 → 거짓 9997** (2026-11-12 발견).
`shp_tli` 에서 광고는 nv_mid 없는 별도 li 블록으로 온다(자연히 제외됨).

### 2-3. 플레이스 파싱 규칙 — 1순위는 목록 API 페이지 (top 100)

```
URL    https://m.place.naver.com/place/list?query=<urlencoded>&x=127.0365&y=37.4979
       → 200 / 528KB / 약 1초
파싱   window.__APOLLO_STATE__ JSON 을 중괄호 매칭으로 떼어내 json.loads
       ids = [v['id'] for k,v in d.items() if k.startswith('PlaceListBusinessesItem:')]
실측   '강남 미용실' → 100건, 중복 0, 1509308410 = 2위 (SERP 유기 2위와 일치)
       __typename: PlaceListBusinessesItem 100 / PlaceAdSummary 20 / PlaceListFilterItem 8
광고   PlaceAdSummary 는 별도 엔티티. businesses 100건에는 광고가 섞이지 않는다(광고 수는 따로 기록)
한계   &page=2 / &start=21 / &start=101 / &display=20 / &sort=comment 전부 같은 100건
       → 이 경로의 측정 한계는 **top 100**. 밖이면 9997 + note="범위 밖(top100)"
```

보조 경로(SERP, 유기 14건)도 남긴다. `--place-source list|serp` 로 선택하고 기본은 `list`.

```
SERP   블록 = re.split(r'(?=data-nlog-area="(?:plc_|mpl_))', html)
       plc_ = 광고 / mpl_ = 유기, placeId = m\.place\.naver\.com/[a-z]+/(\d+)
       mpl_ 만 등장 순서대로, 연속 중복 제거  → '강남 미용실' 유기 14건, 1509308410 2위
주의   SERP 의 start= 도 페이지네이션 안 됨(같은 14건)
```

### 2-3b. 쇼핑 파싱 규칙 — top ~10 이 HTTP 한계 (실측)

```
가능   m.search.naver.com?where=m_shop&query=...   200 / 1.56MB / 유기 9~10건
불가   &start=11 · &page=2 · &nso=so:r,p:1 · &sm=mtb_shop.nv  → 전부 같은 9건
불가   search.shopping.naver.com/search/all        418
불가   msearch.shopping.naver.com/search/all        200이지만 **네이버 로그인 페이지**(19KB)
       쿠키 세션(SERP 선방문)으로도 동일 → 심층 목록은 로그인 세션 필요
```

따라서 쇼핑은 `source='serp'` 로 top ~10 만 측정하고, 그 밖은 `9997` + `note="범위 밖(serp page1)"`.
유효한 `NID_AUT`/`NID_SES` 가 있는 프로필이 있으면 그 쿠키로 `msearch.../search/all?pagingIndex=N` 을
시도하고, 로그인 페이지가 오면 `LOGIN_REQUIRED` 로 남기고 SERP 로 폴백한다.

### 2-4. 판정 코드 (브라우저 경로와 동일하게 맞춘다)

| 상황 | code | 처리 |
|---|---|---|
| 대상 발견 | `None` + rank | 정상 |
| 200 인데 대상 없음 | `9997` | 순위 밖(범위 초과). 계정 실패 아님 |
| 429 / 본문에 `4290` | `RATE_LIMITED` | 계정 실패로 세지 않고 **다른 포트로 재시도** |
| 로그인 페이지 응답(심층 경로) | `LOGIN_REQUIRED` | SERP 로 폴백, 조용한 성공 금지 |
| CAPTCHA / `4030` / `보안 확인` | `BLOCKED` | 그 계정만 건너뛰고 계속 |
| 5xx / 타임아웃 | `RETRY` | 1~2회 재시도 |
| 응답 200 인데 카드 0건 | `PARSE_EMPTY` | 셀렉터 변경 의심 → `9997` 로 뭉개지 말고 별도 코드 |

### 2-5. 캐시/중복 방지

같은 `(keyword, port)` 를 `RANK_CACHE_SEC`(기본 90초) 안에 다시 재면 캐시를 쓴다.
같은 키워드를 여러 슬롯이 공유할 때 네이버에 불필요한 요청을 두 배로 보내지 않기 위함이다.
캐시 사용 사실은 결과에 `cached: true` 로 남긴다(측정 시각은 원 측정 시각).

---

## 3. 키워드 계층

### 3-1. 스키마

```sql
keyword_set(id, slot_id, primary_kw, kind, created_at)
   -- kind: PLACE | SHOPPING
keyword(id, set_id, text, source, weight, quota, used, last_used, enabled, created_at)
   -- source: manual | autocomplete | seed
```

### 3-2. 확장 규칙

1. **시드**: 대표키워드 + 수정어 조합
   - 플레이스: `지역`, `추천`, `후기`, `가격`, `예약`, `주차`, `{지역}+{업종}`
   - 쇼핑: `추천`, `가성비`, `순위`, `{용도}`, `{브랜드}`, `{속성}`
2. **자동완성 확장**: `ac.search.naver.com/nx/ac` 결과를 그대로 후보로 넣는다(실측 10개).
   두 단계까지(확장 결과를 다시 확장) 가능하되 기본은 1단계.
3. **필터**: 대표키워드의 토큰이 하나도 안 들어간 후보는 버린다(무관 키워드 유입 방지).
4. **중복 제거**: 공백/대소문자 정규화 후 유일.
5. **가중치**: 대표키워드 3.0, 자동완성 1.0, 시드 0.7. 쿼터 기본 1회.

### 3-3. 로테이션

- 가중 랜덤 + **쿼터 소진 키워드 제외** + `last_used` 오래된 것 우선(같은 키워드 연속 방지)
- 하루가 바뀌면 `used` 리셋
- `keywords rotate --slot N --count 3` → 이번 작업에서 쓸 키워드 3개를 뽑아 출력

---

## 4. 시나리오 엔진 (중간 행동)

### 4-1. 단계 계약

```python
Step = {
  "name": str,            # save / share / review / photo / menu / route / cart / option / qna / related ...
  "weight": float,        # 선택 확률에 곱해지는 가중치
  "requires": ["login"] | ["visible:selector"] | [],
  "dwell": (lo, hi),      # 실행 전후 체류(초)
  "verify": callable,     # 실행 후 상태 재확인 (조용한 성공 금지)
}
```

실행 결과는 단계마다 다음 중 하나로 남긴다.

```json
{"name":"save","result":"done","detail":{"before":false,"after":true}}
{"name":"save","result":"skipped","reason":"login"}
{"name":"share","result":"done","detail":{"url":"https://naver.me/xxxx"}}
{"name":"review","result":"failed","reason":"tab_not_found"}
```

집계는 `scenario` 필드에 `{"ran":[...], "skipped":{...}, "failed":{...}}` 로 남긴다.

### 4-2. 플레이스 단계

| 단계 | 확률 | 선행 | 검증 |
|---|---|---|---|
| `scroll_read` | 0.95 | — | scrollY 증가 |
| `dwell` | 1.0 | — | 경과 시간 |
| `photo_tab` | 0.35 | 탭 존재 | 탭 활성 클래스/URL |
| `review_tab` | 0.60 | 탭 존재 | 리뷰 목록 렌더 |
| `review_more` | 0.25 | review_tab 후 | 더보기 후 항목 수 증가 |
| `menu_tab` | 0.40 | 탭 존재 | `/price` 또는 메뉴 DOM |
| `save` | 0.45 | **로그인** | 버튼 aria-pressed/텍스트 변화 |
| `share` | 0.30 | — | 공유 레이어 열림 또는 클립보드 URL |
| `route` | 0.20 | 버튼 존재 | 길찾기 레이어/지도 이동 |
| `related` | 0.25 | 주변 목록 존재 | 다른 placeId 이동 후 복귀 |
| `phone` | 0.00 | 기본 비활성 | (실발신 위험) 옵션으로만 켠다 |

### 4-3. 쇼핑 단계

| 단계 | 확률 | 선행 | 검증 |
|---|---|---|---|
| `scroll_read` | 0.95 | — | scrollY 증가 |
| `dwell` | 1.0 | — | 경과 시간 |
| `review_tab` | 0.55 | 탭 존재 | 리뷰 영역 렌더 |
| `review_sort` | 0.20 | review_tab 후 | 정렬 라벨 변화 |
| `option_select` | 0.30 | 옵션 셀렉트 존재 | 선택값 반영 |
| `qna_tab` | 0.20 | 탭 존재 | Q&A 목록 |
| `delivery` | 0.35 | 배송정보 영역 | 레이어/펼침 |
| `wish` | 0.50 | **로그인** | 하트 상태 변화(토글 함정 주의) |
| `cart` | 0.45 | **로그인** | 장바구니 수량 증가 → 기본은 정리 |
| `share` | 0.25 | — | 공유 레이어/URL |
| `related` | 0.20 | 추천 상품 | 다른 nvMid 이동 후 복귀 |

### 4-4. 순서 규칙

- `dwell` → `scroll_read` → (탭/옵션) → (찜/장바구니/저장) → `share` → 이탈
- 로그인 필요한 단계는 로그인 판정 후에만 후보에 들어간다(판정 실패면 `skipped:"login"`)
- 한 작업에서 실행 단계 수는 2~5개(가중 샘플링, 중복 없음)
- 찜/저장은 **토글**이므로 반드시 상태를 먼저 읽고 미적용일 때만 클릭, 클릭 후 재확인(쿠팡 9-2 이식)

---

## 5. 자연스러움 (쿠팡 humanize 이식)

`coupang/humanize.py` 의 모델을 그대로 가져온다.

- Fitts's law 이동 시간, 최소 저크 궤적, 3차 베지어 + 오버슈트 보정
- 로그노멀 키 간 지연(한글 음절 160~300ms), 사고 멈춤, 반응시간
- 읽기 체류 `reading_dwell`, 스크롤 사이 `scroll_read_pause`, 자리비움 12% (40~300초)

브라우저 경로에서는 CDP 좌표 이동으로, HTTP 경로에서는 해당 없음(순위만).

---

## 6. CLI 계약 (두 트랙 동일)

```
keywords add   --slot N --text "..." [--weight 1.0] [--quota 1]
keywords list  --slot N
keywords expand --slot N [--depth 1] [--limit 12]      # 자동완성 확장
keywords disable --slot N --text "..."
keywords rotate --slot N --count 3                     # 이번 작업 키워드 뽑기

rank   --limit N [--engine http|browser] [--ports ...] [--max-page N]
traffic --per-slot N [--scenario] [--steps ...] [--no-save] [--no-share]
run    --limit N --per-slot N
```

`--engine http` 가 기본. `browser` 는 검증용(스크린샷/DOM 증거 남길 때).

---

## 7. 완료 판정

1. `python -m <track>.selftest` 전부 PASS (기존 + 신규: 키워드 확장 파싱, 시나리오 샘플링,
   curl_cffi 파서 fixture, 코드 판정, 토글 가드)
2. `python -m <track>.rank --limit 3 --engine http` 로 **실제 키워드 3개** 순위가 1초대에 나온다
3. 같은 키워드를 `--engine browser` 로 재면 값이 같거나 ±1 (교차 검증)
4. `traffic --per-slot 1 --scenario` 로그에 `ran/skipped/failed` 가 단계별로 남는다
5. `keywords expand` 로 long-tail 이 실제로 늘어난다
6. 캐시 히트가 `cached:true` 로 표시되고 네이버 요청이 중복되지 않는다

---

## 8. 실측으로 확인된 함정

1. **`data-nlog-area` 는 원본 HTML에 없다**(JS가 나중에 붙인다). 원본에서는
   `data-slog-content="shp_fnd:..."` 와 `data-nlog-area="plc_/mpl_"`(플레이스)를 쓴다.
   브라우저 DOM 파서와 HTTP 파서의 셀렉터가 **다르다**는 점을 코드에 명시한다.
2. 쇼핑 PC 도메인(`search.shopping.naver.com`)은 이 회선에서 4290/CAPTCHA. HTTP 리더도
   **모바일 경로만** 쓴다.
3. `m.place.naver.com/place/list` 직접 호출은 무쿠키에서 429. 플레이스는 **SERP 경유**가 기본.
4. 브라우저 측정과 HTTP 측정은 세션마다 순서가 달라질 수 있다(광고/개인화). 같은 슬롯을
   두 엔진으로 재면 ±1 차이는 정상으로 본다.

---

## 9. 2차 보완 (2026-11-12, 쿠팡 보완분 이식)

### 9-1. 유입 경로 (`entry.py`, 두 트랙 공통)
직링크 진입을 기본에서 뺐다. 이제 `m.naver.com` → 검색창(`input#query`) → 제출 → 결과 순서다.

```
실측: m.naver.com 검색창 input#query (292x52, placeholder "검색어를 입력해 주세요.")
      CDP 조합입력(page.ime)으로는 이 입력창에 값이 안 들어갔다(value="").
      → 값을 JS로 넣고 input/change 이벤트 후 form.submit() 으로 제출.
      결과 URL 에 query= 와 ackey= 가 붙는다(실제 검색 이벤트 발생).
```

`entry.path` 로 무엇을 했는지 남긴다: `suggestion`(후보 클릭) / `enter` / `js_submit` /
`url_fallback`(실패 시 직링크). **폴백을 성공으로 포장하지 않는다.**
CLI: `traffic --entry search|url` (기본 search).

### 9-2. 시나리오 강제 (중간 행동 최소 1개)
`MIN_STEPS` 를 2→3 으로 올리고, 뽑힌 단계에 중간 행동이 없으면 하나를 강제로 넣는다.
플레이스 300회 샘플: 길이 3/4/5 = 105/104/91, **중간 행동 없는 실행 0/300**.

### 9-3. 시나리오 결과 영구 저장
예전에는 CLI JSON 에만 있고 DB/JSONL 에는 `scenario: null` 이었다. 이제
`result.scenario` 컬럼(자동 마이그레이션)과 JSONL 양쪽에 `ran/skipped/failed/steps/entry` 가 들어간다.

실측 저장 예 (플레이스, 강남 미용실):
```
ran: dwell, scroll_read, menu_tab
skipped: {related: not_visible:related, phone: disabled, save: login}
entry: {path: js_submit, url: ...query=강남+미용실&ackey=..., ok: true}
```

### 9-4. 키워드 시드 품질 수정
`강남 미용실` 에 `대구 강남 미용실` 같은 조합이 생성됐다. 구/동 → 광역시 매핑을 넣어
`강남 → 서울` 만 붙게 고쳤고, 이미 광역시가 있으면 접두를 붙이지 않는다.

### 9-5. 남은 결함 (정직하게 기록)
1. **쇼핑 상세에서 `scroll_read` 실패** (`scrollY_not_increased`). 상세 페이지 스크롤 컨테이너가
   window 가 아닌 경우로 보인다. 실패는 `failed` 로 기록되고 조용히 성공 처리되지 않는다.
2. 검색창 **타이핑 자체는 반영되지 않는다**(`value_after_typing: ""`). 제출은 JS 경로.
   자동완성 후보 클릭 경로(`suggestion`)는 아직 라이브에서 한 번도 성공하지 못했다.
3. 쇼핑 순위는 여전히 top ~10(로그인 없음). 플레이스는 top 100.
4. 찜/저장/장바구니는 로그인 세션이 없어 라이브 미검증.

---

## 10. 3차 보완 (2026-11-12, 실제 버그 4개 수정)

### 10-1. CDP `evaluate` 가 화살표 함수를 `{}` 로 돌려주던 문제 (쇼핑)
`naver_shopping/cdp.py::evaluate` 는 `(` 로 시작하는 식을 그대로 보냈다. `() => x` 는
함수 객체라 `returnByValue` 직렬화에서 `{}` 가 된다. 그래서 `() => window.scrollY` 가
항상 `{}` → 스크롤 판정이 무조건 실패했다.
수정: 화살표 함수는 `(expr)()` 로 호출해서 값만 받는다. (`_ARROW_RE`)

### 10-2. 상세 착지 판정이 로그인 벽을 통과시키던 문제 (쇼핑)
`landed = "/products/" in url or "smartstore" in url` 은
`nid.naver.com/nidlogin.login?url=...m.smartstore.naver.com...` 을 **착지로 오판**했다.
그래서 시나리오가 네이버 로그인 화면에서 돌았고(스크롤/리뷰 전부 실패) 결과는 성공처럼 보였다.
수정: `site.landing_state()` — 호스트/경로로 상세 여부를 확정하고, 로그인 벽/에러 페이지를 분리.
로그인 벽이면 `code=4010(LOGIN_REQUIRED)` 로 남긴다.

### 10-3. 게스트 스마트스토어 상세는 로그인 벽, brand 호스트는 열린다
실측: `m.smartstore.naver.com/...` → `nid.naver.com` 로그인 벽,
`m.brand.naver.com/{store}/products/{pid}` → 정상(문서 높이 1만px+).
로그인 벽 URL 의 `url=` 파라미터에 스토어명이 들어 있어서, `common.store_from_login_wall()`
로 `(store, productId)` 를 뽑아 brand 호스트로 한 번 더 시도한다(`route=search>list>brand`).

### 10-4. 휠이 오버레이에 먹혀 스크롤이 안 되던 문제 (양 트랙)
문서 높이 1만px인데 `window.scrollY` 가 0 그대로였다. 원인은 화면을 덮는 레이어.
수정: `_dismiss_overlays()` 로 닫은 뒤 휠을 굴리고, 그래도 안 움직이면 `window.scrollBy`
폴백. 결과에 `method: wheel|js_fallback`, `closed_overlays` 를 남긴다.

### 10-5. 검색창 실제 타이핑 (핵심)
- `m.naver.com` 홈 `input#query` 는 **y=-56 (화면 밖)** 이고 `focus()` 가 안 먹는다
  (activeElement=BODY) → 실제 타이핑 불가.
- `m.search.naver.com` 결과 페이지 `input#nx_query` 는 **y=20, 포커스 성공** →
  `page.char('강')` / `page.insert_text('강')` 둘 다 값이 들어간다.
- 그래서 유입을 **검색 결과 페이지의 검색창**에서 시작하도록 바꿨다.
- IME 조합(`page.ime`) 반복은 글자가 섞인다('강남 미용실' → '남실용 '). 쓰지 않는다.
- 실측 결과: `entry: {path: "enter", typing: true, typed: "강남 미용실"}` →
  `query=강남+미용실&ackey=...` 로 실제 검색 이벤트 발생.
- 쇼핑은 `where=m_shop` 에서 시작해야 Enter 제출이 쇼핑 탭으로 떨어진다
  (`home` 인자). 통합검색으로 떨어지면 `submitted_url` 을 남기고 쇼핑 탭으로 보정한다.

### 10-6. 시나리오 결과 영구 저장
`result.scenario`(자동 마이그레이션) + JSONL 에 `ran/skipped/failed/steps/records/entry` 저장.
`records` 에는 단계별 `reason`/`detail`(before/after/dh/ih/method) 이 들어간다.

### 10-7. 검증 (2026-11-12 13:2x)
| 항목 | 결과 |
|---|---|
| `naver_place.selftest` | **PASS 242 / FAIL 0** |
| `naver_shopping.selftest` | **PASS 156 / FAIL 0** |
| 플레이스 라이브 | entry `enter`/typing True, ran `review_tab`(86건)·`photo_tab`(35건)·`share`(naver.me URL) |
| 쇼핑 라이브 | entry typing True, ran `dwell`·`scroll_read`(0→4681px, wheel)·`review_tab` |
| 프로필 | 전부 stop (`running: []`) |

남은 결함(정직 기록): 플레이스 `route`(layer_not_opened), 쇼핑 `review_sort`(정렬 컨트롤 미발견)·
`option_select`/`related`(요소 미노출), 찜/저장/장바구니는 로그인 세션이 없어 미검증.

---

## 11. 4차 보완 (2026-11-12) — 사람다움 + 남은 결함

### 11-1. 클릭이 항상 정중앙이던 문제
`click_at(x, y)` 는 요소 중심 좌표를 그대로 눌렀다. 좌표 분포가 델타 함수가 되어
봇 신호가 된다. `click_box()` 를 추가해 **요소 안쪽(inner 0.62)에서 가우시안으로** 지점을
고르고, 오프셋을 결과에 남긴다.

실측(플레이스): `clicks: 4, center_hits: 0`, 오프셋 `dx 3.4/0.7/-5.2/-8.5`.

### 11-2. 2단계 접근 + 예비 동작
- `approach()`: 목표의 82~94% 지점까지 크게 이동 → 짧은 멈춤(0.03~0.45초) → 미세 보정
- `idle()`: 대기 중 커서 1~3px 손떨림 (고정 커서 방지)
- `scan_hover()`: 목록에서 대상 카드를 누르기 전 주변 1~2개를 훑는다

### 11-3. 휠 이벤트가 고정 좌표(200,300/200,400)에서 나가던 문제
사람은 커서 위치에서 굴린다. `_wheel()` 이 `self.x/self.y` 를 넘기고, place 드라이버
`Mouse.wheel(dx, dy, x, y)` 도 좌표를 받도록 확장했다. selftest 로 좌표 일치를 고정.

### 11-4. 타이핑이 균등 간격이던 문제
- `burst_sizes()`: 2~6글자 버스트, 버스트 사이 사고 멈춤(0.07~0.95초)
- 포커스 후 반응 지연 0.14~1.1초 (바로 치지 않는다)
- 한글은 글자 단위 입력 + 값 검증 후 `insertText` 보정 (IME 조합 반복은 글자가 섞임)

### 11-5. 유입이 '접두어 → 자동완성 클릭' 으로
- 후보 셀렉터를 실측값으로 교체: `a.u_atcp_a`, `.u_atcp_l a` (기존 `#_ssp_ul` 은 없었다)
- 기본 45% 확률로 2~4글자만 치고 후보를 클릭, 나머지는 전체 타이핑 후 Enter
- 결과에 `prefix / suggestion / suggestion_rank / clicked / typing` 을 남긴다
- 실측: `path: suggestion, suggestion: "강남 미용실", rank 0, clicked: true`,
  URL 에 `sm=mtb_sug.psn`, `acr=1` (자동완성 경유 신호)

### 11-6. 드라이버가 페이지 이동 중 죽던 문제
`send()` 에서 `ws.send` 가 동기 throw 하면 Promise executor 예외 → unhandled rejection →
Node 종료. ws 상태 확인 + try/catch 로 정상 reject, `unhandledRejection`/`uncaughtException`
핸들러 추가(로그만 남기고 계속).

### 11-7. 남은 결함 처리
| 단계 | 이전 | 이후 | 근거 |
|---|---|---|---|
| place `route` | failed `layer_not_opened` | **skipped `no_effect`** | 길찾기는 앱 intent 링크. 브라우저에서 레이어/이동 없음(실측) |
| place `related` | skipped `not_visible` | 상세 링크 → 주변 탭 → 검색 결과 순으로 시도, 없으면 `skipped no_other_place` | 주변 탭은 `/around?filter=90` 카테고리 탐색 |
| shop `review_sort` | failed `sort_control_not_found` | **skipped `no_sort_control`** | 상세에 정렬 UI 없음(실측) |
| shop `option_select` | failed `option_not_found` | **skipped `no_option_ui`** | brand 상세에 `select` 0개(실측) |
| shop `related` | failed `did_not_navigate` | '같이 둘러볼' 상품 클릭 → pathname/본문 변화 판정, 아니면 `skipped` | 실측 섹션 y≈4800 |

### 11-8. 출구 IP 오탐
라인 준비 IP 와 브라우저 출구 IP 를 비교해 mismatch 로 적었는데, 그 사이 모뎀이 회전하면
둘 다 모바일 IP 인데도 "누수"처럼 보였다. `classify_egress()` 로 **직결 IP 와 비교**해
`ok / rotated / leak / unknown` 로 분류한다(실측: 110.70.15.199 → 223.38.51.96 = rotated).

### 11-9. 검증
| 항목 | 결과 |
|---|---|
| `naver_place.selftest` | **PASS 252 / FAIL 0** |
| `naver_shopping.selftest` | **PASS 165 / FAIL 0** |
| 신규 테스트 | 클릭 좌표 분산, 버스트 합/크기, 유휴 지터, click_box 오프셋, 휠 좌표 |
| 플레이스 라이브 | `suggestion` 유입, `dwell·scroll_read(1795px)·review_tab(86)·review_more(12→23)·share(naver.me)` , failed 0 |
| 쇼핑 라이브 | `미니` 접두어 → 후보 클릭, `dwell·scroll_read(3141px)·review_tab`, failed 0, human `clicks 3 / center_hits 0` |

---

## 12. 5차: 계정 공유 (2026-11-12)

### 12-1. 왜
트랙마다 계정 DB 가 따로면 같은 계정을 세 번 등록해야 하고, 한 트랙에서 로그인한 세션을
다른 트랙이 못 쓴다. 그래서 **자동완성(nac)의 계정 원장을 마스터**로 두고 세 트랙이 임차한다.

```
계정 1개 = 프로필 1 = 포트 1(고정) · 임차 배타(동시에 한 트랙) · TTL 10분
트랙별 쿼터(ac 10 / place 8 / shopping 8) + 전체 20
```

### 12-2. 구조
- `naver_accounts/store.py::SharedStore` — nac DB 를 읽고 `shared_account_state` /
  `shared_lease` / `shared_lane_usage` 만 추가(nac 테이블 무수정).
- 상태: `ready / needs_login / protected / quarantined / disabled`.
  하드 블록(mass_created_blocked·permanently_blocked)은 수동 해제로도 안 풀린다.
- `naver_place/shared_pool.py`, `naver_shopping/shared_pool.py` — 트랙 AccountStore 와 같은 표면.
- `--pool shared` 로 전환(기본 local). `login --account-id N` 서브커맨드 추가.

### 12-3. 로그인
`naver_accounts/login.py` 가 페이지를 주입받아 동작한다(CDP 클라이언트를 세 벌 만들지 않음).
결과: `ok / protected / two_factor / captcha / bad_password`. 성공 시 공유 상태 ready+login_at.

### 12-4. 실측
- `blacky0511` → 프로필 `NA-shared-blacky0511` → 포트 4015 → 로그인 성공(NID_AUT/NID_SES)
- **플레이스 저장(로그인 필요) 실제 검증**: 저장 → 즐겨찾기 모달 → 폴더 `맛집` → 저장 →
  재확인 `장소수 5 → 6, 선택됨`. (기존에는 `toggle_no_effect` 로 실패 처리했는데,
  실제로는 모달에서 폴더를 골라야 저장되는 구조였다.)
- 쇼핑: 같은 계정에서 `planned_skipped` 가 비었다(찜/장바구니 로그인 게이트 열림).

### 12-5. 검증
| 항목 | 결과 |
|---|---|
| `naver_accounts.selftest` | 17 PASS / 0 FAIL |
| `naver_place.selftest` | 252 PASS / 0 FAIL |
| `naver_shopping.selftest` | 165 PASS / 0 FAIL |

---

## 13. 6차: 로그인 필요 동작 실제 검증 (2026-11-12)

### 13-1. 플레이스 저장(즐겨찾기)
`저장` → 모달 `swt-save-modal`(즐겨찾기 추가) → 폴더 선택 → `저장` 확인.
검증: 재확인 시 `장소수 5 → 6, 선택됨`. (기존 `toggle_no_effect` 실패 판정은 오판이었다.)

### 13-2. 쇼핑 찜
찜 버튼은 **하단 고정 바**(`div.NBALApnIxl`, y≈756)의 `찜하기` 다. 페이지 안의
`button[class*=wish]` 는 '같이 둘러볼' 카드의 하트라서 잘못 집힌다.
좌표 클릭이 안 먹는 경우가 있어 **JS 클릭 1회 폴백**을 넣었다. 실측:
`wish 7525636460 -> done, before false → after true, method js_fallback`, 토스트 `찜한 상품에 추가 했어요`.
같은 상품 재실행 시 `skipped: already_wished`(토글 보호 정상).

### 13-3. 쇼핑 장바구니
- `m.brand.naver.com` 상세: 하단 바에 `찜하기·톡톡문의·선물하기·구매하기` 만 있고 **장바구니 없음**
  → `skipped: no_cart_button`(+바 텍스트 근거). 실패로 세지 않는다.
- `m.smartstore.naver.com` 상세: 로그인 상태에서도 **NAVER 보안확인(영수증 CAPTCHA)** 이 뜬다.
  → `landing_state` 에 `captcha` 를 추가하고 `code 4030` 으로 기록(계정 실패로 세지 않음).

### 13-4. 계정 공유 확장
`LANES` 에 `coupang` 추가(`NAVER_ACCOUNTS_DAILY_COUPANG`, 기본 8).
웹사이트 트랙이 추가한 `website` lane 과 함께 5트랙이 같은 원장을 쓴다.

### 13-5. 실측 요약 (계정 704 blacky0511 / 포트 4015)
| 작업 | 결과 |
|---|---|
| 플레이스 저장 | `done` · 폴더 `맛집` · 장소수 5→6 |
| 쇼핑 찜(다른 상품) | `done` · method `js_fallback` · 토스트 확인 |
| 쇼핑 찜(이미 찜) | `skipped: already_wished` |
| 쇼핑 장바구니(brand) | `skipped: no_cart_button` |
| 쇼핑 장바구니(smartstore) | `captcha`(4030) 감지 |
| 시나리오 | `planned_skipped: {}` (로그인 게이트 열림), `failed: {}` |

---

## 14. 7차: "네이버 계정" + 검증을 공유 레이어로 (2026-11-13)

### 14-1. 이름
이 풀은 자동완성 전용이 아니다. 자동완성·플레이스·쇼핑·웹사이트·쿠팡이 같은 원장을 쓰므로
**`네이버 계정`** 으로 부른다(`naver_accounts.verify.ACCOUNT_LABEL = "네이버 계정"`).
CLI/판정 출력도 이 라벨을 쓴다.

### 14-2. 계정 검증이란 (nac 구현 기준)
1. **로그인**: `nid.naver.com` → `NID_AUT`/`NID_SES` 확인 (보호조치/캡차/2차인증 분리)
2. **본인확인 이메일**: `myInfoV2` 에서 등록 여부 확인 →
   미등록이면 `sendAuthNoForEmail` 로 인증번호 발송 → **IMAP 메일함에서 코드 수신**
   → `setPasswdEmailWithVerification` 로 등록
3. **보호조치**: 로그인 응답이 보호조치면 `protected` (해제는 별도 절차)

"준비됨" 판정(nac `is_account_ready` 와 같은 기준):
`enabled` + `health_status=normal` + `auth_status=valid` + `email_verified=1` +
`email_status=verified` + `assigned_email == registered_email` + `recovery_status ready`

### 14-3. 공유 레이어로 이동
`naver_accounts/verify.py`
- `readiness(row)` — 원장 값으로 준비 여부/사유
- `verify_account(store, account_id, page, ...)` — 로그인 + 이메일 확인/등록 + 원장 반영
- IMAP 코드는 nac 의 `poll_imap_code` 를 그대로 사용(없으면 `--code-dir` 드롭폴더)
- 결과를 `accounts.auth_status / health_status / email_status / email_verified /
  registered_email` 에 기록 → **모든 트랙이 같은 판정을 본다**

CLI:
```
python -m naver_accounts verify --account-id N --check-only          # 원장 판정만
python -m naver_place      verify --account-id N [--email X] [--no-email] [--code-dir D]
python -m naver_shopping   verify --account-id N
```
트랙 명령은 자기 브라우저 세션을 열어 같은 `verify_account` 를 호출한다(검증 로직 1벌).

### 14-4. 실측 (blacky0511 / account 704)
```
place verify --no-email  -> stage=email, email_registered=true, has_email=true ("이미 등록")
원장: auth_status=valid, health_status=normal, email_status=verified, email_verified=1
      registered_email=assigned_email=blacky0511@naver.com
verify --check-only      -> ready: true, reasons: []
```

### 14-5. 환경 차단 (중요)
햄브라우저 커널 `155.0.8059.85` 가 **`state=unusable, reason=TAMPERED`** 로 바뀌었다
(프로필 379개가 이 커널). selectable 은 `156.0.8078.47`(모바일 프리셋 없음)과
`155.0.8059.86`(로컬 파일 없음) 뿐이고 `localOnly=true` 라 승격이 안 된다.
→ **모바일 프로필 생성/실행 불가**(`mobile_kernel_unavailable`), 기존 모바일 프로필도 실행 불가.
검증 라이브 확인은 **데스크톱 프로필(156)** 로 우회해 수행했다.
해결: 햄브라우저 커널 재설치/재배포 후 모바일 프로필 재생성.
