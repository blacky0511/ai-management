# 기능 모듈화 계획 (MODULE / API PLAN)

작성 2026-11-23 18:20 KST / 총괄 HQ
대표 지시: "공통으로 쓰이는 모든 것은 템플릿(모듈)으로 만든다. 사이트 UI도 API, 결제도 API, 로그인도 API."
상태: **설계안. 코드 작성 전. 대표 승인 대기**

---

## 0. 결론

1. **방향은 맞다.** 다만 "API"를 한 가지로 부르면 안 된다. 라이브러리 / CLI / HTTP는 서로 다른 물건이고, 기능마다 맞는 것을 골라야 한다.
2. **CPV2는 이미 절반쯤 그 구조다.** 새로 설계하는 게 아니라 꺼내서 정리하는 일이다.
3. **진짜 병목은 "분리할 게 많다"가 아니라 `vm/worker.py` 618KB 한 파일이다.** 이게 로그인·발행·계정·검증을 전부 물고 있어서, 모듈을 꺼내려면 먼저 이걸 풀어야 한다.
4. **순위체크는 별도 폴더 + 플랫폼 어댑터 구조가 맞다.** 쿠팡만이 아니라 네이버플레이스·네이버쇼핑·카카오맵·카카오선물하기·다음까지 같은 계약으로 붙인다.
5. **계정관리 기준본은 CPV2로 확정.** 대표 지시.

---

## 1. "API" 세 가지를 구분한다

| 방식 | 언제 쓰나 | 예 | 장점 | 단점 |
|---|---|---|---|---|
| **라이브러리** (import) | 같은 프로세스, 상태 없음, 같은 언어 | 캡차 풀이, 파싱, 정규화, 프록시 URL 조립 | 가장 빠름, 배포 불필요 | 언어 종속, 프로세스 경계 없음 |
| **CLI + JSON** | 프로세스 분리 필요, 상태 있음 | 로그인, 보호조치 해제, 발행, 계정관리 | 장애 격리, 언어 무관, 햄허브 방식 검증됨 | 프로세스 기동 비용 |
| **HTTP API** | 여러 PC/언어에서 호출, 장시간 비동기 | 순위체크, 계정 대여, 작업 큐 | 원격 호출, 비동기 job | 인증·배포·감시·단일장애점 추가 |

**규칙**: 기본은 CLI + JSON. 상태 없는 순수 로직만 라이브러리로 내린다. HTTP는 원격 수요가 실제로 확인된 것만.

**팀장 3인 공통 의견(2026-11-23)**: "단일 서버로 5개 프로젝트를 옮기는 것은 반대. 버전 있는 CLI+JSON이면 충분."
→ 대표 지적("개별적으로 만들어도 되지, 굳이 통합 안 하고")과 충돌하지 않는다. **독립 모듈 여러 개 = 찬성, 단일 서버 = 반대.**

---

## 2. CPV2 현황 (기준본)

이미 4계층이 존재한다. 이름만 다를 뿐 대표가 원하는 구조와 같다.

| 계층 | 위치 | 역할 | 상태 |
|---|---|---|---|
| 공통 소형 | `shared/` (15개) | 모델, 플래그, 프로필 정책, 상수 | 있음 |
| 능력 모듈 | `vm/*.py` | 로그인·발행·검증 (대형) | 있음, 결합 심함 |
| 서버 서비스 | `host/services/` | 수집·집계·스케줄 | 있음 |
| HTTP 표면 | `host/api/` (33개) | 외부 노출 API | 있음 |

### 능력 모듈 실측 크기

| 파일 | 크기 | 능력 |
|---|---|---|
| `vm/worker.py` | **618,491B** | **전체 오케스트레이션 (god object)** |
| `vm/blog_writer.py` | 327,554B | 블로그 글 작성 |
| `vm/naver_packet_login.py` | 143,859B | 패킷 로그인 |
| `vm/naver_login.py` | 142,749B | 브라우저 로그인 |
| `vm/cafe_publisher.py` | 121,334B | 카페 글 발행 |
| `vm/thumbnail.py` | 114,657B | 썸네일 생성 |
| `vm/gpt_content.py` | 111,564B | 본문 생성 |
| `vm/blog_telemetry.py` | 88,671B | 발행 계측 |
| `vm/cafe_verifier.py` | 85,175B | 카페 검증 |
| `vm/browser/blog_runtime.py` | 84,167B | 블로그 런타임 |
| `vm/naver_session.py` | 77,902B | 세션 관리 |
| `vm/naver_protection_release.py` | 70,166B | **보호조치 해제** |
| `vm/html_postprocessor.py` | 65,246B | HTML 후처리 |
| `vm/browser/blog_ui_publisher.py` | 50,297B | 블로그 UI 발행 |
| `vm/warmup_poster.py` | 50,852B | 웜업 |

**판정**: 능력별로 파일은 이미 나뉘어 있다. 문제는 `worker.py` 618KB가 이들을 직접 호출하며 상태를 들고 있다는 점. **모듈화의 실제 작업 = worker.py 분해.**

---

## 3. 순위체크: 별도 폴더 + 플랫폼 어댑터

대표 지시: "쿠팡만이 아니라 네이버 플레이스, 네이버 쇼핑, 카카오맵, 카카오톡 선물하기, 다음 등등. 따로 폴더 만드는 게 낫다."

### 구조

```
rankcheck/                        # 독립 저장소 (새 폴더)
  core/
    contract.py       # RankAdapter 프로토콜 (플랫폼이 구현할 인터페이스)
    engine.py         # 공통 측정 루프 (브라우저 열기→검색→페이지 넘김→파싱)
    normalize.py      # 상호명/주소/전화 정규화 (플레이스·지도 매칭용)
    models.py         # Target, RankRow, RankResult, RankError
    pacing.py         # 최소 간격·출구IP 검증 (기존 rank_service 로직 이관)
  adapters/
    coupang.py        # 기존 coupang/ranker.py 에서 이관
    naver_place.py
    naver_shopping.py
    kakao_map.py
    kakao_gift.py
    daum.py
  service/            # 상주 워커 (하운돈 방식 claim/report)
    worker.py
    client.py
  cli/
    __main__.py       # python -m rankcheck measure --platform ... --keyword ...
  tests/
  docs/
```

### 어댑터 계약 (초안)

```python
class RankAdapter(Protocol):
    platform: str                      # "naver_place" 등

    def prepare(self, ctx) -> None:    # 로그인/프로필 준비
        ...

    def search(self, ctx, keyword: str, page: int) -> list[RankRow]:
        """한 페이지 검색 결과를 정규화된 행 목록으로 반환"""
        ...

    def identify(self, row: RankRow) -> str | None:
        """행에서 대상 판별키(place_id/store_id)를 뽑는다. 없으면 None"""
        ...

    def measure(self, ctx, keyword: str, target: Target,
                opts: MeasureOpts) -> RankResult:
        """순위 측정. 차단/미확인은 예외가 아니라 RankError로 구분해 반환"""
        ...
```

**핵심**: 플랫폼마다 다른 것은 `adapters/` 안에만 둔다. 측정 루프·간격·출구IP 검증·attention 래치는 `core/`에 한 번만.

### 이관 근거 (이미 있는 것)

| 자산 | 위치 | 크기 |
|---|---|---|
| 측정 로직 | `naver_autocomplete/coupang/ranker.py` | 46,218B |
| 상주 서비스 | `naver_autocomplete/coupang/rank_service.py` | 48,341B |
| 배치 워커 | `naver_autocomplete/coupang/hound_worker.py` | 38,042B |
| 검색 스캔 | `naver_autocomplete/coupang/serp_scan.py` | 19,536B |
| 옵션 | `naver_autocomplete/coupang/rank_opts.py` | 4,501B |
| 테스트 | `test_rank_service.py` 등 3개 | 109,844B |

**쿠팡 어댑터는 새로 짜는 게 아니라 위 5개를 옮기는 것.** 나머지 5개 플랫폼이 신규.

### 참조 구현: 하운돈

이미 검증된 API 패턴이 있다 (`coupang/hound_worker.py`).

```
POST /api/coupang/claim?kind=RANK   → 작업 수령 (리스 토큰)
POST /api/coupang/report            → 결과 보고
POST /api/coupang/accounts/claim    → 계정 검증 작업 수령
인증: 디바이스 토큰만. 서버에 비밀번호 없음.
```

순위체크는 이 패턴을 그대로 쓴다. **이유**: 여러 PC에서 붙고, 작업이 비동기이며, 리스/타임아웃이 필요하다. 이 세 조건이 HTTP를 정당화하는 유일한 경우.

---

## 4. 분리 대상 전수 목록

대표가 나열한 것 + 실측에서 확인된 것.

### A. 계정·인증 (기준본: CPV2)

| # | 모듈 | 현재 위치 | 방식 | 신규/이관 |
|---|---|---|---|---|
| 1 | 계정관리(원장) | CPV2 `host/api/accounts.py` 103KB | HTTP (이미) | 이관 |
| 2 | 로그인(브라우저) | CPV2 `vm/naver_login.py` 142KB | CLI | 이관 |
| 3 | 로그인(패킷) | CPV2 `vm/naver_packet_login.py` 143KB | CLI | 이관 |
| 4 | 세션 관리 | CPV2 `vm/naver_session.py` 77KB | 라이브러리 | 이관 |
| 5 | 보호조치 해제 | CPV2 `vm/naver_protection_release.py` 70KB | CLI | 이관 |
| 6 | 계정 검증 | CPV2 `vm/cafe_verifier.py` 85KB | CLI | 이관 |

### B. 발행·콘텐츠

| # | 모듈 | 현재 위치 | 방식 | 신규/이관 |
|---|---|---|---|---|
| 7 | 블로그 글 생성 | CPV2 `vm/blog_writer.py` 327KB | CLI | **분해 필요** |
| 8 | 블로그 글 발행 | CPV2 `vm/browser/blog_ui_publisher.py` 50KB | CLI | 이관 |
| 9 | 블로그 글 수정 | CPV2 `vm/blog_writer.py` 내부 | CLI | **분리 필요** |
| 10 | 카페 생성 | CPV2 `vm/worker.py` 내부 | CLI | **분리 필요** |
| 11 | 카페 글 발행 | CPV2 `vm/cafe_publisher.py` 121KB | CLI | 이관 |
| 12 | 본문 생성(GPT) | CPV2 `vm/gpt_content.py` 111KB | 라이브러리 | 이관 |
| 13 | 썸네일 생성 | CPV2 `vm/thumbnail.py` 114KB | 라이브러리 | 이관 |
| 14 | HTML 후처리 | CPV2 `vm/html_postprocessor.py` 65KB | 라이브러리 | 이관 |

### C. 인프라

| # | 모듈 | 현재 위치 | 방식 | 신규/이관 |
|---|---|---|---|---|
| 15 | XProxy | CPV2 `host/api/proxies.py` 23KB + nac `xproxy.py` 23KB | 라이브러리 | **중복 통합** |
| 16 | 캡차 | nac `captcha.py` 10KB + 해비실 | 라이브러리 | **중복 통합** |
| 17 | 프로필/지문 | CPV2 `shared/fixed_profile.py` + nac `adspower.py` | 라이브러리 | **중복 통합** |
| 18 | 프록시 출구 검증 | nac `coupang/verify_xproxy.py` 13KB | 라이브러리 | 이관 |

### D. 순위체크

| # | 모듈 | 현재 위치 | 방식 | 신규/이관 |
|---|---|---|---|---|
| 19 | 측정 엔진 + 쿠팡 어댑터 | nac `coupang/` | HTTP | 이관 |
| 20 | 네이버플레이스/쇼핑/카카오맵/선물하기/다음 | 없음 | HTTP | **신규 5개** |

**합계**: 이관 15, 분해 필요 3, 중복 통합 3, 신규 5.

---

## 5. 폴더 배치

대표 지시("따로 폴더 만드는 게 낫다") 반영.

```
C:\work\
  modkit\                 # 공통 소형 라이브러리 (캡차·프록시·정규화·지문)
    captcha/
    xproxy/
    fingerprint/
    normalize/
  modnaver\               # 네이버 능력 모듈 (CLI+JSON)
    account/              # 기준본: CPV2
    login_browser/
    login_packet/
    protection_release/
    publish_blog/
    publish_cafe/
  rankcheck\              # 순위체크 (HTTP + 어댑터)
    core/ adapters/ service/ cli/
  modpublish\             # 콘텐츠 생성 (라이브러리)
    gpt_content/
    thumbnail/
    html_post/
```

**원칙**
- 각 폴더는 독립 git 저장소. 서로 import하지 않는다 (modkit 제외).
- 각 모듈은 자체 `pyproject.toml` + `README.md` + `tests/` + `CHANGELOG.md`를 가진다.
- 버전은 시맨틱. 계약(입출력)이 깨지면 메이저.
- 프로젝트는 버전을 고정해서 쓴다. `modnaver==1.2.0`

---

## 6. 공수 (추정)

| 단계 | 내용 | 기간 | 위험 |
|---|---|---|---|
| 0 | worker.py 618KB 의존성 지도 작성 (무엇이 무엇을 부르는지) | 3~5일 | 낮음 |
| 1 | modkit (캡차·xproxy·지문·정규화) | 1주 | 낮음. 중복 3개 통합이라 효과 즉시 |
| 2 | rankcheck core + 쿠팡 어댑터 이관 | 1~2주 | 중간. 기존 상주 서비스 중단 없이 병행 필요 |
| 3 | rankcheck 신규 어댑터 5개 | 각 2~4일 | 중간. 플랫폼별 DOM·차단 대응 |
| 4 | modnaver 계정·로그인·보호조치 이관 | 2주 | **높음**. CPV2 운영 중 |
| 5 | modnaver 발행 이관 | 3주 | **높음**. worker.py 분해 선행 |
| 6 | 프로젝트별 전환 (strangler + flag) | 각 1~2주 | 중간 |

**총 9~14주** (개발 1명 기준, 기존 운영 병행)

**팀장3 추정(7~12주)과 차이**: 발행을 포함했기 때문. 발행 제외하면 6~9주로 수렴.

---

## 7. 위험과 반대 근거

1. **공통 로그인이 전 프로젝트를 동시에 깨뜨릴 수 있다** → 버전 고정 + 단계 배포 + 계약 회귀시험 필수.
2. **프로필 잠금 만료 후 구 워커가 같은 프로필을 계속 쓸 수 있다** → 소유권 재검증, 구 워커 차단.
3. **발행 성공 직후 응답이 끊기면 재시도로 중복 발행** → 멱등키만 믿지 말고, 발행 결과 대조 전까지 재실행 금지.
4. **되돌리기는 "다음 호출 경로"만 되돌린다. 이미 발행된 글은 복구 안 된다.**
5. **지금 급한 것(해비실 정상률 70%, 국비실 SMS 도달)이 밀린다.** 담당을 분리하지 못하면 착수 보류가 맞다.

---

## 8. 대표 결정 필요

| # | 결정 | 선택지 |
|---|---|---|
| 1 | 착수 범위 | A) modkit + rankcheck만 (3~4주) / B) 여기에 modnaver 계정·로그인 추가 (6~8주) / C) 전부 (9~14주) |
| 2 | 폴더 위치 | `C:\work\` 하위 독립 저장소 vs 기존 workspace 안 |
| 3 | worker.py 분해 승인 | 618KB 분해는 CPV2 운영에 영향. 별도 브랜치 + 회귀 필수 |
| 4 | 순위체크 신규 플랫폼 우선순위 | 네이버플레이스 → 네이버쇼핑 → 카카오맵 → 다음 → 카카오선물하기 (추정) |

---

## 9. 참고: 대표가 보여준 이미지와의 관계

이미지 = "나만의 기능 템플릿 저장소 / 로그인·결제·게시판·관리자 모듈을 골라서 새 프로젝트 조립"

이건 **고객용 웹 제품**을 만드는 템플릿이다 (UI + DB 포함). 이번 작업은 **내부 자동화 능력**의 모듈화다 (UI 없음, DB는 각자 소유).

공통 원리는 같다: **모듈 등록 → 골라서 조립 → 버전 고정**. 다만 이번 대상은 UI가 아니라 CLI/라이브러리다. 나중에 카페 SaaS를 만들 때 이미지의 템플릿 저장소가 별도로 필요하고, 그때 이 modkit을 백엔드 능력으로 재사용할 수 있다.
