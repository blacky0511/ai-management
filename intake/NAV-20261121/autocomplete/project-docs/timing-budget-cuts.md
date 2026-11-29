# 키워드당 소요 시간 절감 (2026-11-11)

목표: 네이버가 관측할 수 있는 신호는 유지하고, 페이지 이벤트가 0인 대기와
중복 읽기만 제거한다.

## 적용한 변경

| # | 위치 | 변경 | 이유 |
|---|---|---|---|
| 0 | `execution.py`, `search_mobile_os.py`, `orchestrator.py` | `execution.wait`에 reason 라벨 추가(`serp_read`, `article_read`, `warmup_read`, `between_keyword`, `target_dwell`, `read_topup`, `article_ready`) | 기존 `session_timing`은 97%가 `other`라 어디서 시간이 새는지 볼 수 없었다 |
| 1 | `orchestrator.py` `_keyword_flow_impl` | `warmup_keyword`를 세션 첫 키워드에서만 실행 (`plan.meta["session_first_keyword"]`) | 2번째부터는 직전 SERP 위에서 타이핑하므로 `oquery`가 이미 자연스러운 연쇄다. 같은 검색을 한 세션에 두 번 하는 쪽이 더 부자연스럽다 |
| 2 | `orchestrator.py` `run_session_multi` | 키워드 사이 SERP 재읽기: 항상 2화면·최소 6~14초 → 40% 확률로 1화면·2~6초 | 방금 읽은 화면을 매번 처음부터 다시 훑는 것은 사람 행동이 아니다 |
| 3 | `orchestrator.py` 타겟 체류 | `plan.dwell_s` 상한 30초 | blog/cafe 중앙값(28초)은 유지하고 60초+ 꼬리만 제거 |
| 4 | `behavior.py` | `away_pause` 상한 60초 | 페이지 이벤트가 0인 순수 대기. p99의 주범이었다 |
| 5 | `behavior.py` | `internal_depth × 3~9초`를 `dwell_s`에서 제거 | `_read_article`의 `_follow_content_link`가 같은 방문을 이미 소비/기록한다(이중 계상) |

## 기대 효과 (Monte Carlo, 40,000 draws, `nac.humanize`/`nac.realism` 실분포)

| | before | after |
|---|---:|---:|
| 키워드당 평균 | 138.8s | **80.3s** (-42%) |
| p50 | 117.9s | 74.2s |
| p90 | 191.1s | 134.0s |
| p99 | 620.3s | 185.4s |
| 세션(3.4키워드, 로그인 25s + 간격 95s 포함) | 9.9분 | 6.6분 |
| 워커당 처리량 | 20.7건/h | 31.1건/h |

절감은 처리 용량이지 트래픽이 아니다. 스케줄러가 하루 목표를 시간대에 분산하므로
목표 타수는 그대로 두는 것을 전제로 한다.

## 의도적으로 유지한 것

- 자동완성 사다리 6초 (`acladder.py`) — 유일한 핵심 신호
- 한글 타이핑 160~300ms (`humanize.inter_key_delay`)
- 시간대 곡선 + 세션 간 40~150초 (`schedule.py`, `humanize.session_gap_s`)
- 부정 통제 20%, 순위별 클릭 확률, 세션당 3~5키워드
- 경쟁사 기사 읽기(최소 14~42초) — "검색만 하는 계정"으로 보이지 않게 하는 비용

## 검증

1. `session_timing`의 카테고리 분포가 위 표와 맞는지 실제 2~3세션으로 확인.
2. `duration_s`가 채워지는지 확인(기존 2,995건 중 180건만 기록됨 — 별도 결함).
3. 자동완성 순위 반영은 `ac_ranks`로 1주 단위 관찰.

## 되돌리기

각 변경은 독립적이다. 2번은 `run_session_multi`의 `rng.random() < 0.40`,
3번은 `min(30.0, ...)`, 1번은 `plan.meta` 조건을 제거하면 이전 동작으로 돌아간다.
