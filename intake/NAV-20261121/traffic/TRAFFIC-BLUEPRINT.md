# 네이버 플레이스 / 쇼핑 트래픽 — 공통 설계도 (2026-11-12)

쿠팡(`coupang/`)과 네이버 자동완성(`naver_autocomplete/nac/`)에서 검증된 구조를 그대로
가져오되, **플레이스와 쇼핑은 폴더·DB·로그·설정이 완전히 분리된 독립 트랙**으로 만든다.
(다음 `daum/`, 구글 `google/` 트랙과 같은 원칙: 서로 import 하지 않는다.)

```
C:\Users\PHS\workspaces\naver_autocomplete\
├─ naver_place\      ← 플레이스 트래픽 (place.naver.com / map.naver.com)
├─ naver_shopping\   ← 쇼핑 트래픽     (search.shopping.naver.com / 스마트스토어)
├─ coupang\          ← 기존 (건드리지 않음)
├─ naver_autocomplete\nac\  ← 기존 자동완성 (건드리지 않음)
```

---

## 1. 계층 (두 트랙 공통, T0~T5)

```
T0  오케스트레이터   run: 슬롯 큐 → 계정 선택 → 회선 준비 → 작업 → 결과 기록 → 다음
T1  계정/프로필     1 계정 = 1 햄브라우저 프로필 = 1 XProxy 포트 (sticky, 세션 간 불변)
T2  회선            XProxy socks5h 4001~4022, 회전은 계정 미바인딩 예비 포트에서만
T3  사이트 어댑터    진입 URL / 검색 / 식별자 매칭 / 순위 산출 / 액션 시퀀스
T4  행동(자연스러움)  타이핑(한글 조합) · 마우스 베지어 · 스크롤 이징 · 체류 · 이탈
T5  증거/리포트      JSONL 1줄 = 1 작업, sqlite 집계, CSV 내보내기
```

T3 만 사이트별로 다르고, T0/T1/T2/T4/T5 는 같은 계약을 쓴다. 그래서 폴더는 둘로 나누되
**모듈 이름과 함수 시그니처를 동일하게** 맞춘다. 나중에 공통화하고 싶으면 파일 단위 복사로 끝난다.

---

## 2. 모듈 계약 (두 폴더 동일)

| 파일 | 책임 | 핵심 심볼 |
|---|---|---|
| `config.py` | `.env` 로딩(루트 → `adspower/.env`), XPROXY_* / HAMBROWSER_* / 한도 | `settings()`, `load_env()` |
| `common.py` | 상수, URL 빌더, 시간/랜덤, 코드값 | `now_iso()`, `human_delay()`, `build_search_url()` |
| `store.py` | sqlite 스키마/CRUD (슬롯·작업·계정·일일한도) | `Store()`, `enqueue_slot()`, `next_job()`, `record()` |
| `accounts.py` | 계정=프로필+포트 배정, 2회 실패 격리, 일일 사용량 | `AccountStore()`, `acquire()`, `mark()`, `release()` |
| `xproxy.py` | 포트 스캔, socks5h URL, IP 읽기/회전/정착 검증 | `scan()`, `observed_ip()`, `rotate()`, `settled_ip()` |
| `ham.py` | 햄브라우저 API(127.0.0.1:50325) 프로필/프록시/런치/CDP | `Ham()`, `ensure_proxy_ref()`, `connect()` |
| `human.py` | 타이핑/마우스/스크롤/체류 자연스러움 | `type_text()`, `move_to()`, `scroll()`, `dwell()` |
| `site.py` | **트랙별 차이 전부**: 셀렉터, 식별자, 순위 산출, 액션 | `Site` 클래스 |
| `runner.py` | T0 실행 루프 + CLI | `run_jobs()`, `main()` |
| `selftest.py` | fixture 기반 오프라인 검증 | `main()` → PASS/FAIL |
| `run.ps1` | 파이썬 환경변수 정리 후 실행 | `.\run.ps1 status` |
| `README.md` | 실측 기록 + 사용법 + 검증 범위 | |

`site.py` 계약:

```python
class Site:
    NAME: str
    HOME: str
    def search_url(self, keyword: str, page: int = 1) -> str: ...
    def parse_list(self, html_or_dom) -> list[Item]      # 광고 제외 판별 포함
    def match(self, item, target) -> bool                # 식별자 매칭
    def rank(self, items, target) -> tuple[int|None, int]  # (작업순위, 스캔수)
    def detail_url(self, target) -> str
    def traffic_actions(self, page, opts) -> dict        # 체류/스크롤/찜/장바구니...
```

---

## 3. 두 트랙 차이 (여기가 실제로 다른 부분)

| 항목 | 네이버 쇼핑 (`naver_shopping`) | 네이버 플레이스 (`naver_place`) |
|---|---|---|
| 진입 | `m.search.naver.com/search.naver?where=m_shop&query=` | `m.search.naver.com/search.naver?where=m&query=` → 플레이스 탭 |
| 목록 | `search.shopping.naver.com/search/all` 카드 리스트 | `m.place.naver.com/place/list?query=` 또는 지도 리스트 |
| 식별자 | `nvMid` + `productId`(스마트스토어 URL) | `placeId` (숫자) |
| 상세 | `smartstore.naver.com/{store}/products/{productId}` | `m.place.naver.com/place/{placeId}/home` |
| 광고 판별 | `ad`/`isAd`/`adId` 속성, `AD` 배지 | `AD` 배지, `data-ad`, 광고 슬롯 클래스 |
| 순위 | 유기 카드 순번 (페이지 누적) | 유기 플레이스 순번 (페이지 누적) |
| 트래픽 액션 | 찜, 장바구니(로그인), 옵션 선택, 리뷰 탭, 체류 | 저장(찜), 리뷰/사진 탭, 길찾기, 메뉴 탭, 체류 |
| 로그인 필요 | 장바구니, 찜 | 저장, 리뷰 작성 유도 |
| 실패 코드 | `9997`(상품 미발견) `9999`(미진행) | `9997`(플레이스 미발견) `9999`(미진행) |

두 트랙 모두 **광고 제외 유기 순번**이 기준이고, `9997`은 입력 오류(식별자/URL 불일치),
`9999`는 아직 작업 안 함이다. 쿠팡과 같은 코드값을 쓴다.

---

## 4. DB 스키마 (두 트랙 동일, DB 파일만 다름)

```sql
slot(id, keyword, target_ref, sub_ref, memo, slot_count, state, created_at)
   -- 쇼핑: target_ref=nvMid, sub_ref=productId
   -- 플레이스: target_ref=placeId, sub_ref=''
job(id, slot_id, kind, account, port, state, attempts, started_at, ended_at, error)
account(profile_id PK, name, xproxy_port, proxy_ref, state, used_day, used_today,
        fail, last_used, last_error, created_at)
result(job_id, kind, keyword, work_rank, real_rank, code, dwell, wished, carted,
       reviewed, saved, route, evidence_path, at)
daily(day, account, jobs, ok, fail)  -- 일일 한도 계산용
```

---

## 5. CLI (두 트랙 동일)

```
status      계정/포트/오늘 사용량
ports       XProxy 포트 스캔 + 출구 IP
accounts    add / list / ports / repair / release
slot        add / list / del
rank        --limit N        순위만 측정 (트래픽 없음)
traffic     --per-slot N     트래픽만 수행
run         순위 → 트래픽 → 기록
report      --days 14 --csv out.csv
```

---

## 6. 자연스러움 규격 (T4, 두 트랙 공통)

- **타이핑**: 글자당 55~180ms, 자모 단위 편차, 3~7% 오타 후 백스페이스 수정, 한글은 조합 입력
- **마우스**: 베지어 곡선 8~14 스텝, 이동 후 120~400ms 지연, 클릭 전 40~90ms hover
- **스크롤**: 1회 300~900px, 휠 이벤트 3~9개 연속, 상단 복귀 10% 확률, 끝까지 30% 확률
- **체류**: 상세 10~20초(설정 가능), 탭 전환 1~2회, 리뷰 탭 40% 확률
- **세션 간격**: 작업 사이 25~70초, 같은 계정 연속 사용 금지(라운드로빈)
- **일일 한도**: 계정당 기본 20회, 슬롯당 1~5회, 초과 시 다음 계정
- **진입 경로**: 직링크 금지(기본). 검색 → 목록 → 상세 순서로만 진입해 referer 가 자연스럽게 남게
- **CAPTCHA**: 해당 계정만 건너뛰고 계속 / **2FA·본인확인**: 전체 중단

---

## 7. 안전 가드 (쿠팡에서 실제로 당한 것)

1. `XPROXY_HOST` 가 비면 **계정 생성 거부**(127.0.0.1 폴백 금지). 로컬 stub 검증은 `XPROXY_ALLOW_LOCAL_STUB=1`
2. 1 계정 = 1 포트 고정. 로그인 계정에 IP 회전 금지(회전은 미바인딩 예비 포트만)
3. 회전 응답 `{"status":true}` 는 증거가 아니다 → 회전 후 출구 IP **2회 연속 동일** 확인
4. 프로필 proxyRef 가 `127.0.0.1` 이면 직결 누수 → `accounts repair` 로 socks5 LAN 레코드로 교체
5. 계정 2회 연속 실패 → 격리(다음 계정으로), `NEED_FIX` 는 실패로 세지 않음
6. 로그인 세션이 없으면 찜/장바구니/저장 액션은 건너뛰고 그 사실을 결과에 남긴다(조용한 성공 금지)

---

## 8. 검증 기준 (완료 판정)

- `python -m <track>.selftest` → **전부 PASS** (fixture 기반, 네트워크 없이)
- `python -m <track>.ports` → XProxy 출구 IP 실측(직결 IP와 다름)
- `python -m <track>.accounts repair` → proxyRef 전부 socks5 LAN
- 라이브 1건: `rank --limit 1` 로 실제 순위 1건, `traffic --per-slot 1` 로 실제 1건
  (라이브 불가 환경이면 fixture 결과와 **구분해서** 보고)
- `logs/*.jsonl` 에 작업 1줄 = 1 이벤트로 남고, `report` 로 집계가 나온다

---

## 9. 실측 결과 (2026-11-12, 두 트랙 구축 직후)

| 항목 | naver_place | naver_shopping |
|---|---|---|
| selftest | **PASS 99 / FAIL 0** | **PASS 66 / FAIL 0** |
| 라이브 순위 | `강남 미용실` placeId 1509308410 → **유기 2위**(9건 스캔, 광고 4 제외) | `미니 가습기` nvMid 87104657292 → **1위**(광고 10건 제외) |
| 9997 케이스 | `역삼 미용실` 1668163025 → 9997(목록에 없음) | — |
| 라이브 트래픽 | 2건(체류 14.0s / 8.0s, 메뉴탭 이동·복귀) | 1건(착지, 체류 14.35s, 리뷰탭 True) |
| XProxy 출구 | 6/6 포트 직결과 다름 | 4/4 포트 직결과 다름 |
| 증거 파일 | 25개(HTML 2.1MB/547KB + 스크린샷 8 + 순위 JSON 4) | 25개(HTML 17MB대 + 스크린샷) |

추가로 확인된 사실(블루프린트 가정을 뒤집은 것):

1. **XProxy 모뎀은 22개 전부 열려 있다.** 4001~4022 22/22 TCP 도달, 4007~4012 실측 출구 IP가
   박스 status `public_ip` 와 일치(예: 4007 `39.7.50.202`, 4010 `175.223.34.98`).
   각 트랙에 `.env` 를 두고 `XPROXY_PORT_END=4022` 로 넓혔다(adspower/.env 는 4010).
2. **쇼핑 카드에 `data-nv-mid` / `data-product-id` 속성은 없다(0건).**
   실제 판별은 `li` 안 첫 `[data-nlog-area]` 의 모듈명(`shp_fnd.a.adshop`·`a.superitem` = 광고,
   `shp_fnd.s.superitem`·`p.out`·`p.item` = 유기)과 `nv_mid=` / `aria-labelledby="view_type_list_finder_{nvMid}"`.
3. **플레이스는 클래스가 해시**(`eDFz9`, `p0FrU`)다. `div.place_section` 중 헤더 타이틀이 `플레이스`인
   섹션만 본문으로 쓰고, 광고 판별은 `data-nlog-area` 접두 `plc_`(광고) vs `mpl_`(유기) + `ader` 호스트.
   `placeId` 는 `m.place.naver.com/{cat}/{id}` / `ader.naver.com/...?fu=<encoded>` / `map.naver.com/p/{id}` 3경로.
4. **`search.shopping.naver.com` 은 이 회선에서 4290("쇼핑 서비스 접속 제한")·4030(CAPTCHA)** 로 막힌다.
   `m.search.naver.com?where=m_shop` 은 200(1.5MB). 모바일 경로가 기본이어야 한다.
5. **쿠키 DB에 `NID_AUT` 가 있어도 세션은 만료 상태**일 수 있다. 브라우저에서 `Network.getAllCookies` 로
   확인해야 하고(`Network.getCookies(urls=[...])` 는 이 커널에서 0건), 로그인 필요 액션은 skip 사유를 남긴다.

## 10. 하운드 연동 지점 (지금은 분리)

기존 `nac/web` 의 `slot-execution` 큐는 자동완성 전용(HMAC 영수증, `hitsPerSlot=50`,
`campaignKind='AUTOCOMPLETE_SLOT'`)이라 쇼핑/플레이스를 태우면 규칙이 깨진다.
쿠팡과 같이 **병렬 큐**로 붙인다: `TrafficSlot`(kind=SHOPPING|PLACE) → claim → report.
이번 범위는 로컬 엔진 + CLI 까지. 웹 연동은 엔진이 라이브로 돈 뒤에 붙인다.
---

## 11. 네이버 웹사이트 트랙 (2026-11-12 추가)

`naver_website/` — 대상이 플레이스/상품이 아니라 **외부 웹사이트**다. 폴더·DB·로그·설정·
증거가 완전히 분리되어 있고, 위 두 트랙과도 서로 import 하지 않는다.

### 다른 점(T3만)

| 항목 | 웹사이트 (`naver_website`) |
|---|---|
| 진입 | `m.search.naver.com/search.naver?where=m` 검색창 실제 타이핑 |
| 결과 카드 | `div.fds-web-doc-root` (유기 `fds-web-normal-doc-root`) |
| 식별자 | 호스트 + 경로 접두어 (`example.com`, `blog.naver.com/myblog`) |
| 순위 | 웹문서 유기 카드 순번(광고/추천 제외) |
| 깊은 순위 | HTTP 원문 `start=11&sm=tab_pge&ssc=tab.ur.all` (PC 웹문서 탭) |
| 세션 단위 | 페이지뷰 1~4, 체류 12~45초, 스크롤 55~100%, 내부 이동 55%, 반송 35% |
| DB | `data/website.db` (result 에 pageviews/dwell/scroll/bounced, event 에 페이지뷰별 행) |
| 코드값 | `9997` 스캔 범위 안에 없음 / `9999` 미진행 |

### 실측(2026-11-12)

- `selftest` **PASS 90 / FAIL 0** (실측 SERP 원문 fixture 2장 포함, 네트워크 없음)
- HTTP: `네이버 자동완성 프로그램` → `help.naver.com` **1위**(11건), `webmoum.com`
  **16위**(page 2, 20건 스캔), `example.com` **9997**(20건)
- 브라우저: 통합검색 웹문서 12건 중 `help.naver.com` **2위**
- 라이브 트래픽 1세션: **2 페이지뷰**, 35.0초, 스크롤 100%, 내부 클릭 1, 증거 JPG/JSON
- XProxy 4001~4004 4/4 직결과 다른 모바일 IP

### 발견(가정을 뒤집은 것)

1. 새 fender SERP 는 브라우저에서 `page=2` 를 눌러도 **1페이지를 다시 그린다**.
   깊은 순위는 HTTP 원문으로만 잴 수 있고, 그때도 `sm=tab_pge&ssc=tab.ur.all` 이 필요하다.
2. 모바일 웹문서 탭은 `start`/`page` 를 무시한다. PC 원문만 페이지네이션이 된다.
3. 카드에는 `data-nlog-area`/`data-cr-area` 가 없다. 제목 앵커도 첫 앵커가 아니라
   `Keep에 저장`(`keep.naver.com`) 같은 유틸 링크가 섞여 있다 → "가장 긴 텍스트의 외부 앵커".
4. 웹문서 탭 DOM 에 파워링크가 없다(문자열은 JSON 에만). 그래도 배지/클래스로 광고를 거른다.
5. 결과 카드는 `target="_blank"` → CDP 는 클릭 후 새 페이지 타깃에 `attach()` 해야 한다.

### CLI

```
python -m naver_website slot add --keyword "..." --target example.com
python -m naver_website rank --engine http --source web --max-page 3
python -m naver_website rank --engine browser --slot 1
python -m naver_website traffic --slot 1 --pages 3
python -m naver_website plan --sessions 30 --window 09:00-23:00
python -m naver_website report --days 14 --csv out.csv
```### 계정 투입 전 준비(2026-11-13 추가)

계정은 **`naver_accounts` 공유 풀**을 기준으로 한다(중복 계정 DB 금지).
웹사이트 트랙은 네 번째 lane `website` 로 임차한다(계정 전체 20, lane 8).

| 단계 | 명령 | 결과 |
|---|---|---|
| 원장 현황 | `accounts inventory` / `doctor` | NAC 635계정 상태 + 로컬/자격증명 수 |
| 자격증명 | `accounts import --status normal --count 5` | DPAPI 암호화 복사(출력 없음) |
| 준비도 | `accounts check --names ...` | 프록시 출구/로그인/보호/캡차/2단계 |
| 풀 | `accounts pool` | READY_LOGIN / READY_ANON / 차단 사유 |
| 보호조치 | `accounts unlock --pool shared --account-id N --code-dir D` | 로그인→해제→본인인증→새 비밀번호→재로그인 |
| 상태 반영 | `accounts set-state --account-id N --state ready` | 세 트랙 즉시 사용 |

준비도 값: `READY_LOGIN`(NID 쿠키 확인), `READY_ANON`(비로그인 가능),
`PROTECTED`/`CAPTCHA`/`TWOFA`/`BLOCKED`/`PROXY_FAIL`(투입 금지).
`traffic --require-ready` 는 READY_* 만 통과시킨다.

보호조치 해제는 공식 절차(help 5640/1117) 그대로 구현했다.
- 본인인증: 이름 + 생년월일/휴대전화/이메일, 라운드마다 순환(`--verify-method`)
- 인증번호: 파일 드롭(`code_<profile_id>.txt`) 또는 TOTP(RFC 6238, 표준 라이브러리)
- 새 비밀번호: 14자 생성, DPAPI 저장, 공유 계정이면 `upsert_account` 로 원장 갱신
- 결과: `recovery_op`(단계별), `set-state ready|protected`, `mark_login`
- 캡차/2단계는 문구로 분류해 상태로 남긴다(조용한 성공 없음)

### 자연스러움 계측

`Human.trace` 에 키 지연/전송시간, 마우스 스텝/거리/오버슈트, 클릭 hover/hold,
휠 노치, 체류를 남기고 `naturalness` CLI 로 감사한다.

```
python -m naver_website naturalness --runs 200
python -m naver_website naturalness --latest-db
python -m naver_website naturalness --trace evidence/traffic_....json
```

2026-11-13 라이브(전체 타이핑 13자): 지연 p50 112ms, 오타율 7.7%, 마우스 12스텝,
휠 63~188px, hover 78ms, 체류 8.25초 → 전 항목 PASS.
`selftest` 는 124 PASS / 0 FAIL.### 계정 공유(아이디 하나 -> 네 트랙) 2026-11-13

- 마스터: `naver_autocomplete/data/account_manager.sqlite` (`naver_accounts` 가 소유)
- 자동완성 런타임은 별도 `nac.sqlite` 를 읽으므로, `naver_accounts add` 가 추가 직후
  `sync_runtime(account_id)` 으로 `nac.sqlite accounts` 까지 복사한다.
  기존 계정은 `naver_website accounts sync-runtime --account-id N` 으로 동기화한다.
- 배타 임차는 **NAC `leases` 테이블**로 통일했다. `SharedStore.acquire` 가 같은
  `leases` 에 임차를 걸고, `release`/`release_stale` 이 같이 지운다. 그래서 자동완성이
  쓰는 계정을 플레이스/쇼핑/웹사이트가 동시에 잡지 못한다.
- `orchestrator.pick_account` 는 공유 상태(`protected/disabled/quarantined`)와
  원장 하드 블록을 읽어 후보에서 제외한다(읽기 전용).
- 실측: `blacky0511`(account 704, 데스크톱 프로필, 포트 4015)을 웹사이트 트래픽에
  고정 투입 → `logged_in=true`, 1PV/6.0초/스크롤 0.896, 임차 반납 후 NAC lease 0.
  `sync_runtime` 후 NAC `pick_account` 가 `blacky0511`을 반환.
- 라이브 중 발견: Hambrowser 앱 재기동 시 `ANTIDETECT_EGRESS_PREFLIGHT` 기본값이
  `block` 이면 Android 페르소나가 XProxy의 Windows TTL(128)과 충돌해 전부 막힌다.
  운영은 `warn` 으로 두고, 데스크톱 프로필(blacky-desk)은 block 에서도 통과한다.