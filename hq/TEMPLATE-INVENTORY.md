# 템플릿화 대상 기능 전수 조사 (TEMPLATE INVENTORY)

작성 2026-11-23 18:45 KST / 총괄 HQ
대표 지시: "프로젝트 전부 다 파악해서 템플릿화 할 수 있는 기능 전부 체크. 대충하지 말고 엄청 자세히. 계정 생성도 마찬가지."
상태: **조사 완료. 설계 승인 대기. 코드 착수 전**

---

## 0. 조사 방법과 한계

- 실제 파일 크기·줄수·SHA256을 직접 측정했다. 이름만 보고 추정하지 않았다.
- `os.walk` 전체 순회는 CPV2·SELFPOST에서 타임아웃(각 6,000~7,900 파일)이 나서, **실제 코드가 있는 하위 폴더만** 정밀 스캔했다.
- 제외: `test/`, `.venv`, `node_modules`, `backups`, `research`, `operation_reports`, `outputs`
- **미확인**: 각 모듈의 런타임 성숙도(테스트 통과율), 실제 운영 호출 빈도. 크기·의존관계만 측정했다.

---

## 1. 프로젝트별 실측 규모

| 프로젝트 | 전체 py | 비테스트 | 비테스트 용량 | 핵심 폴더 |
|---|---|---|---|---|
| **CPV2** (쿠팡파트너스v2) | 6,460 | 3,722 | **63.1MB** | `vm/` 132파일 3.5MB, `host/` 176파일 3.3MB |
| **SELFPOST** (셀프배포) | 7,886 | 4,413 | **42.9MB** | `core/` 151파일 2.5MB |
| **HAEVI** (해비실) | 1,558 | 1,280 | 5.9MB | `tools/` 146파일 1.7MB |
| **NAC** (네이버자동완성) | 675 | 396 | 5.3MB | `nac/` 155파일 2.4MB, `coupang/` 50파일 0.7MB |
| **GUKBI** (국비실) | 747 | 539 | 4.7MB | `ops/` 30파일 1.1MB |
| **ANTIDETECT** | 13 | 10 | 0.1MB | `ham-hub/` 8파일 (허브만) |

**해석**: CPV2와 SELFPOST가 코드의 90%를 차지한다. 이 둘만 정리해도 대부분이 끝난다.

---

## 2. 확인된 중복 — 같은 이름 파일이 두 프로젝트에 따로 존재

**CPV2 `vm/` vs SELFPOST `core/naver/`** — 11개 모듈이 같은 이름으로 갈라져 있다.

| 모듈 | CPV2 | SELFPOST | 줄수 차이 | 최신 쪽 |
|---|---|---|---|---|
| `naver_login.py` | 3,108줄 | 2,786줄 | **+322** | **CPV2** (11-12) |
| `naver_packet_login.py` | 3,161줄 | 2,867줄 | **+294** | CPV2 |
| `naver_session.py` | 1,565줄 | 1,571줄 | -6 | 비슷 |
| `blog_writer.py` | 7,184줄 | 6,570줄 | +614 | **SELF** (11-23) |
| `thumbnail.py` | 2,755줄 | 1,663줄 | **+1,092** | **CPV2** (10-21) |
| `html_postprocessor.py` | 1,425줄 | 1,308줄 | +117 | CPV2 |
| `naver_protection_release.py` | 1,394줄 | 841줄 | **+553** | **CPV2** |
| `ncpt/fingerprint.py` | 43.2KB | 43.2KB | 0 | **해시 다름** |
| `ncpt/token_service.py` | 27.8KB | 27.1KB | +0.7KB | CPV2 |
| `naver_email_register.py` | 39.4KB | 30.2KB | +9.2KB | CPV2 |

### 핵심 판정: **한쪽이 정본이 아니다**

- `naver_login`: CPV2가 최신 (11-12 vs 09-14)
- `blog_writer`: **SELFPOST가 최신** (11-23 vs 11-06)
- `thumbnail`: CPV2가 최신 (10-21 vs 06-12)

**즉 모듈마다 정본이 다르다.** "CPV2 것을 전부 정본으로" 하면 SELFPOST의 11-23 블로그 개선이 날아간다. **모듈 단위로 정본을 골라야 한다.**

---

## 3. 기능 카탈로그 (20개)

각 항목: 무엇 / 어디에 / 크기 / 표준 후보 / 방식 / 이관 난이도

### A. 계정·인증 (6개)

#### T-01 계정 원장·관리
- **기능**: 계정 목록, 상태(normal/protected/disabled), 임대(lease), 배정, 엑셀 동기화
- **보유**:
  - CPV2: `host/api/accounts.py` 101.5KB, `vm/account_scheduler.py`, `host/db/models.py` 133.2KB
  - NAC: `account_store.py` 64.0KB, `managed_accounts.py` 67.5KB, `account_provider.py` 35.3KB, `account_jobs.py` 43.5KB, `account_ui.py` 98.3KB, `account_excel_sync.py` 10.1KB
- **표준 후보**: **CPV2** (대표 지시). 단 NAC의 `account_ui.py` 98KB는 UI라 제외
- **방식**: HTTP API (이미 CPV2에 있음) + CLI
- **난이도**: 중. DB 스키마 통일 필요 (CPV2=Postgres, NAC=SQLite)
- **주의**: NAC의 `native_account_recovery.py` 74KB는 **CPV2에 없는 기능**. 버리면 손실

#### T-02 로그인 (브라우저)
- **기능**: 네이버 ID/PW 로그인, 보호조치 감지, 캡차 대응, 세션 수립
- **보유**:
  - CPV2: `naver_login.py` 139.4KB + `naver_login_orchestrator.py` 20KB + `naver_login_ntm.py` 20KB + `naver_login_cloak.py` 9.9KB
  - NAC: `login.py` 38.1KB + `native_login.py` 23.5KB
  - NAC/coupang: `login.py` 14.8KB + `flow_login.py` 21.7KB + `batch_login.py` 11.5KB
  - HAEVI: `challenge_login.py` 16KB, `login_state_judge.py` 31.7KB
- **표준 후보**: **CPV2** (가장 크고 최신)
- **방식**: CLI + JSON
- **난이도**: 중. 역참조 0 (worker 참조 없음) 확인됨

#### T-03 로그인 (패킷)
- **기능**: 브라우저 없이 HTTP 패킷으로 로그인
- **보유**:
  - CPV2: `naver_packet_login.py` 140.5KB
  - NAC: `packet_login_crypto.py` 9.4KB, `authenticated_packet.py` 18.2KB, `pure_packet/auth.py` 48.8KB, `pure_packet/transport.py` 55.2KB
  - NAC/coupang: `naver_packet_login.py` 17.6KB
- **표준 후보**: **CPV2** (단일 모듈 140KB) vs **NAC** (분해된 4모듈 132KB)
- **판정**: CPV2가 통합도 높음. 단 NAC의 `pure_packet/transport.py` 55KB는 TLS 지문까지 다룸
- **방식**: CLI + JSON
- **난이도**: **높음**. 암호화·지문·토큰 체인이 복잡

#### T-04 세션·쿠키 관리
- **기능**: 세션 저장/복원, 쿠키 캐시, 유효성 검증, 재로그인 판정
- **보유**:
  - CPV2: `naver_session.py` 76.1KB, `naver_cookie_cache.py` 19.9KB, `cookie_manager.py` 17.6KB
  - NAC: `session.py` 1KB, `session_binding.py` 7KB, `session_proof.py` 4.9KB, `session_pages.py` 12.9KB, `auth_state.py` 4.7KB
  - NAC/coupang: `sessions.py` 19.1KB
- **표준 후보**: **CPV2** (76KB 단일 모듈)
- **방식**: 라이브러리 (상태 없음, 순수 함수)
- **난이도**: 낮음. 역참조 0

#### T-05 보호조치 해제
- **기능**: 보호조치 걸린 계정 복구 (생년월일 → 캡차 → 비번변경 → 재로그인)
- **보유**:
  - CPV2: `naver_protection_release.py` 68.5KB + `naver_idrelease.py` 36.9KB + `protection_email_release.py` 6.4KB + `naver_password_change.py` 6.1KB
  - NAC: `native_account_recovery.py` 74.0KB + `account_recovery.py` 25.2KB + `recovery_journal.py` 25.0KB
  - SELFPOST: `naver_protection_release.py` 36.9KB
- **표준 후보**: **CPV2 + NAC 합본**. CPV2는 브라우저 경로, NAC는 네이티브 경로. **둘 다 있어야 함**
- **방식**: CLI + JSON
- **난이도**: **높음**. NAC 쪽이 2026-11-23에 실제 성공(36/98)한 최신 로직

#### T-06 계정 생성 (가입)
- **기능**: 네이버 계정 신규 생성
- **보유** (4곳에 서로 다른 방식으로 존재):
  - **HAEVI**: `packet_signup.py` **167.8KB** (패킷 가입) + `cdp_mobile_signup.py` 81.4KB (모바일 CDP) + `mobile_signup_once.py` 29.5KB + `browser_signup.py` 26.2KB + `signup_gate.py` 20.6KB + `runner_mobile_once.py` 22.7KB
  - **GUKBI**: 폰팜 기반 (`adb.py` 31KB, `device_cycle.py` 56.7KB, `farm_gateway.py` 5.7KB, `sms_extract.py` 7.2KB, `account_gen.py` 7.9KB, `name_pool.py` 1.8KB, `roster.py` 2.9KB)
  - **NAC**: `email_register.py` 10KB (이메일 인증만)
  - **SELFPOST**: `naver_email_register.py` 30.2KB
  - **CPV2**: 없음 (기존 계정만 사용)
- **표준 후보**: **2개 트랙으로 분리**
  - 패킷/브라우저 가입 = **HAEVI** (167.8KB, 가장 완성)
  - 폰팜 가입 = **GUKBI** (실기기 385대, ADB)
- **방식**: CLI + JSON
- **난이도**: **최고**. 이게 가장 큰 덩어리
- **주의**: 대표가 "다른 계정들도 자동화할 거니까"라고 했으므로 **네이버 외 사이트 가입까지 확장 가능한 형태**여야 함

### B. 발행·콘텐츠 (7개)

#### T-07 블로그 글 생성
- **보유**:
  - CPV2: `blog_writer.py` 319.9KB (7,184줄)
  - SELFPOST: `blog_writer.py` 277.7KB (6,570줄) ← **최신 11-23**
  - SELFPOST: `gpt/generator.py` 192.9KB, `gpt/brief_prompt.py` 138.3KB, `gpt/client.py` 49.6KB, `gpt/title_plan.py` 42.4KB, `gpt/post_processor.py` 37.5KB, `gpt/html_assembler.py` 25.1KB
  - CPV2: `gpt_content.py` 108.9KB, `shared/prompt_templates.py` 64.3KB
- **표준 후보**: **SELFPOST** (gpt/ 계열이 더 세분화, 최신)
- **방식**: 라이브러리 (순수 생성 로직)
- **난이도**: 중. 단 `blog_writer`는 발행까지 물고 있어 분리 필요

#### T-08 블로그 글 발행
- **보유**:
  - CPV2: `vm/browser/blog_ui_publisher.py` 49.1KB + `vm/browser/blog_runtime.py` 82.2KB + `blog_telemetry.py` 86.6KB
  - SELFPOST: `naver/posting_service.py` 23.8KB
- **표준 후보**: **CPV2**
- **방식**: CLI + JSON
- **난이도**: **높음**. worker.py 오케스트레이션에 묶여 있음

#### T-09 블로그 글 수정
- **보유**: CPV2 `blog_writer.py` 내부 (별도 모듈 없음), `editor_session.py` 11.6KB
- **표준 후보**: 없음 → **신규 분리 필요**
- **방식**: CLI + JSON
- **난이도**: 중. 로직은 있으나 꺼내야 함

#### T-10 카페 생성
- **보유**:
  - CPV2: `cafe_creator.py` 14.6KB ← **완전 독립 (vm 의존 0)**
  - NAC/coupang: `live_cafe_join.py` 6KB, `open_fresh_join.py`, `submit_current_join.py` 4KB
- **표준 후보**: **CPV2** (`cafe_creator.py`)
- **방식**: CLI + JSON
- **난이도**: **낮음**. 의존 0

#### T-11 카페 글 발행
- **보유**:
  - CPV2: `cafe_publisher.py` 118.5KB + `cafe_verifier.py` 83.2KB + `cafe_commenter.py` 3.2KB + `warmup_poster.py` 49.7KB
  - NAC/coupang: 없음
- **표준 후보**: **CPV2** (유일)
- **방식**: CLI + JSON
- **난이도**: **높음**. worker.py `_publish_to_naver`에 묶여 있음

#### T-12 본문 생성 (LLM)
- **보유**:
  - SELFPOST: `gpt/generator.py` 192.9KB, `gpt/client.py` 49.6KB, `brief_prompt.py` 138.3KB
  - CPV2: `gpt_content.py` 108.9KB, `shared/prompt_templates.py` 64.3KB
- **표준 후보**: **SELFPOST** (더 세분화)
- **방식**: 라이브러리
- **난이도**: 낮음~중

#### T-13 썸네일·이미지 생성
- **보유**:
  - CPV2: `thumbnail.py` 112.0KB (2,755줄), `image_launder.py` 23.6KB, `image_cutout.py`, `image_dedupe.py`, `image_cache.py`
  - SELFPOST: `thumbnail.py` 64.6KB, `imagegen/ad_banner.py` 29.3KB, `imagegen/common.py` 28.5KB, `imagegen/post_images.py` 26.2KB
- **표준 후보**: **CPV2** (thumbnail) + **SELFPOST** (imagegen 계열)
- **방식**: 라이브러리
- **난이도**: 낮음

### C. 인프라 (5개)

#### T-14 캡차 풀이
- **보유**:
  - CPV2: `vm/captcha/` 7파일 — `gemini_solver.py` 10.7KB, `prompts.py` 8.4KB, `account_status.py` 6.9KB, `naver_rcaptcha.py` 4.9KB, `metrics.py` 2.5KB, `config.py` 1.4KB
  - NAC: `captcha.py` 10.6KB
  - NAC/coupang: `naver_captcha.py` 9.8KB
  - SELFPOST: `naver_rcaptcha.py` 4.8KB, `captcha_ground_truth.py` **17.5KB**
- **표준 후보**: **CPV2** (gemini_solver + prompts + metrics) + **SELFPOST** (`captcha_ground_truth.py` = 정답 검증셋)
- **방식**: 라이브러리 (`solve(image_bytes) -> str`)
- **난이도**: **낮음**. 순수 함수, 의존 없음
- **비고**: `captcha_ground_truth.py` 17.5KB는 **캡차 인식률 측정용 데이터셋**으로 보임. 통합 시 정확도 지표를 얻을 수 있음

#### T-15 XProxy
- **보유**:
  - CPV2: `vm/xproxy.py` 11.8KB, `host/api/proxies.py` 23.6KB
  - NAC: `nac/xproxy.py` 9.6KB, `coupang/xproxy.py` 22.6KB, `coupang/verify_xproxy.py` 13.3KB
  - GUKBI: `manual_naver/xproxy.py` 28.3KB
- **표준 후보**: **GUKBI** (28.3KB, 가장 큼) 또는 **NAC/coupang** (22.6KB + 검증 13.3KB)
- **방식**: 라이브러리 (`url(port) -> str`, `status(port) -> dict`)
- **난이도**: **낮음**. 의존 0
- **비고**: 4곳에 흩어져 있음. `verify_xproxy.py`는 출구IP 검증으로 별도 가치

#### T-16 지문·프로필
- **보유**:
  - CPV2: `vm/ncpt/fingerprint.py` 43.2KB, `token_service.py` 27.8KB, `human_input.py`, `browser_fingerprint.py`, `desktop_profile.py`
  - SELFPOST: `core/ncpt/fingerprint.py` 43.2KB (해시 다름), `token_service.py` 27.1KB, `human_input.py` 22.0KB
  - NAC: `antidetect.py` 24.1KB, `adspower.py` 5.7KB
  - HAEVI: `antidetect_backend.py` 27.4KB, `browser_backend.py` 37.6KB
  - ANTIDETECT: ham-hub `sdk.py` 3.5KB
- **표준 후보**: **CPV2** (ncpt 계열) + **HAEVI** (`browser_backend.py` 37.6KB)
- **방식**: 라이브러리
- **난이도**: 중. **ncpt 토큰 서비스가 5개 프로젝트에 걸쳐 있어 가장 위험**

#### T-17 SMS·전화 인증
- **보유**:
  - HAEVI: `number_broker.py` 38.7KB (5sim/herosms/smspool), `factory/sms_pool.py`, `send_budget_gate.py` 26KB
  - GUKBI: 폰팜 (`adb.py` 31KB, `device_cycle.py` 56.7KB, `farm_gateway.py` 5.7KB, `sms_extract.py` 7.2KB)
  - CPV2: `vm/identity_mailbox.py` 28.4KB (이메일만)
- **표준 후보**: **2트랙**
  - 외부 SMS 업체 = **HAEVI** (`number_broker.py`)
  - 자체 폰팜 = **GUKBI** (`device_cycle.py` + `adb.py`)
- **방식**: CLI + JSON
- **난이도**: 중

#### T-18 이메일 인증
- **보유**:
  - CPV2: `vm/identity_mailbox.py` 28.4KB, `host/services/email_inbox.py` 25.5KB, `naver_email_register.py` 39.4KB
  - SELFPOST: `naver_email_register.py` 30.2KB, `email_register_service.py`, `email_register_sweep.py`
  - NAC: `account_mail.py` 43.7KB, `email_register.py` 10KB
- **표준 후보**: **NAC** (`account_mail.py` 43.7KB, IMAP 관리) + **CPV2** (`naver_email_register.py` 39.4KB)
- **방식**: CLI + JSON
- **난이도**: 중

### D. 수집·측정 (2개)

#### T-19 순위체크
- **보유**:
  - NAC/coupang: `ranker.py` 45.1KB, `rank_service.py` 47.2KB, `hound_worker.py` 37.2KB, `serp_scan.py` 19.1KB, `rank_opts.py` 4.5KB + 테스트 3개 109.8KB
  - SELFPOST: `core/place/` 11파일 (place_info, place_keyword, place_phone, place_photo_api, place_summary, places_map) — **플레이스 정보 수집만, 순위 측정 없음**
- **표준 후보**: **NAC/coupang** (유일한 순위 측정 구현)
- **방식**: HTTP (하운돈 방식 claim/report)
- **난이도**: 중. 신규 플랫폼 5개는 각 2~4일
- **비고**: CPV2 `host/services/naver_shopping_browser.py` 69.2KB, `naver_shopping_maintenance.py` 43.5KB, `naver_shopping_rotation.py` 29.3KB — **쇼핑 순위 관련 가능성. 확인 필요**

#### T-20 수집·노출 진단
- **보유**:
  - CPV2: `services/blog_exposure.py` 33.9KB, `blog_sweep.py` 57.0KB, `cafe_exposure.py` 40.5KB, `naver_multi_account_collect.py` 54.8KB, `blog_packet_monitor.py` 40.3KB, `blog_inflow_stats.py` 36.8KB, `cafe_search.py` 42.0KB, `replyalba_collect.py` 25.5KB
  - NAC: `batch.py` 62KB, `pure_packet/search.py` 55.3KB, `packet_search_parsers.py` 23.4KB
  - HAEVI: `mass_check.py` 68.8KB, `mass_state_tag.py` 20.8KB, `judge_rolling.py` 19.4KB
- **표준 후보**: **CPV2** (노출/유입 계열이 가장 많음)
- **방식**: CLI + JSON
- **난이도**: 중
- **비고**: 대표가 "블로그 노출, 카페 노출"을 별도 기능으로 볼 수 있음. 확인 필요

---

## 4. 부가 기능 (템플릿 후보이나 우선순위 낮음)

| 기능 | 위치 | 크기 |
|---|---|---|
| 결제·환불 | SELFPOST `core/charge/` (hometax_workflow 41.7KB, payout 26.5KB) | 68KB |
| 예약 발행 스케줄 | CPV2 `host/services/blog_port_schedule.py` 23.2KB | 23KB |
| 서킷브레이커 | CPV2 `circuit_breaker.py` 28.4KB | 28KB |
| 페이싱·속도제어 | NAC/coupang `pacing.py` 8.3KB, `pace_probe.py` 9.1KB, HAEVI `send_budget_gate.py` 26KB | 43KB |
| 휴먼 입력 | SELFPOST `ncpt/human_input.py` 22KB, HAEVI `cdp_human_input.py` 18.8KB | 41KB |
| 차단 감지 | CPV2 `circuit_breaker`, NAC/coupang `challenge.py` 13KB, `probe_challenge.py` 8.3KB | 21KB |
| 허브 QA | ANTIDETECT `ham-hub` 8파일 | 43KB |
| 짧은 URL | CPV2 `vm/shortener.py`, `local_shortener/` | - |

---

## 5. 템플릿 설계 — 입출력 계약

### 공통 규약

```json
// 모든 CLI 모듈 공통 출력
{
  "ok": true,
  "code": "OK",              // OK | AUTH_FAILED | CAPTCHA_REQUIRED | PROTECTED |
                             // MASS_CREATED_BLOCKED | PROXY_FAILED | RATE_LIMITED |
                             // NEEDS_USER_ACTION | UNKNOWN
  "retryable": false,
  "retry_after": null,
  "job_id": "uuid",
  "result": { ... },
  "evidence": { "screenshot": "...", "http": "...", "log": "..." },
  "elapsed_ms": 1234
}
```

**원칙**
- `ok:false`는 "실패"가 아니라 "결과"다. 호출자가 code로 분기한다.
- `NEEDS_USER_ACTION` = 사람이 개입해야 함 (캡차 수동, SMS 수동 입력)
- `UNKNOWN` = 결과 미확정 (타임아웃 후 실제 상태 모름). **재시도 금지**
- 발행 계열은 `idempotency_key` 필수. 같은 키로 두 번 호출하면 두 번 발행하지 않는다.

### 각 템플릿 계약 (요약)

| ID | 명령 | 입력 | 출력 |
|---|---|---|---|
| T-01 | `acct list` / `claim` / `release` | filter, count | 계정 목록 / lease token |
| T-02 | `login --mode browser` | account_id, proxy_port | session_handle, status |
| T-03 | `login --mode packet` | account_id, proxy_port | session_handle, status |
| T-04 | `session verify` / `save` / `load` | session_handle | valid, expires_at |
| T-05 | `protection release` | account_id, birth, mode | status, new_password_ref |
| T-06 | `signup --mode packet\|mobile\|farm` | identity, phone, proxy | account_id, status |
| T-07 | `blog generate` | brief, template, vertical | article (title, body, images) |
| T-08 | `blog publish` | account_id, article, idempotency_key | post_url, verified |
| T-09 | `blog edit` | post_url, article | post_url, verified |
| T-10 | `cafe create` | account_id, topic, profile | cafe_url, verified |
| T-11 | `cafe publish` | account_id, cafe_url, article | post_url, verified |
| T-12 | `content generate` | prompt_set, brief | text |
| T-13 | `image thumbnail` | spec | image_path |
| T-14 | `captcha solve` | image_bytes, kind | answer, confidence |
| T-15 | `proxy url` / `proxy verify` | port | url / exit_ip, ok |
| T-16 | `fingerprint issue` | profile_id, os | fingerprint, token |
| T-17 | `sms acquire` / `sms wait` | service, country | phone, code |
| T-18 | `email verify` | address, domain | code, ok |
| T-19 | `rank measure` | platform, keyword, target | rank, page, evidence |
| T-20 | `collect exposure` | query, scope | rows, evidence |

---

## 6. 우선순위 — 위험 낮고 효과 큰 순서

| 순위 | 템플릿 | 이유 | 기간 |
|---|---|---|---|
| **1** | T-14 캡차, T-15 XProxy | 의존 0, 순수 함수. 5개 프로젝트가 즉시 이득 | **3~5일** |
| **2** | T-10 카페 생성, T-13 썸네일 | 의존 거의 0 (cafe_creator vm의존 0) | 3~5일 |
| **3** | T-04 세션, T-02/T-03 로그인 | 역참조 0 확인. worker.py 안 건드림 | **1~2주** |
| **4** | T-05 보호조치 | CPV2+NAC 합본. NAC 최신 로직 흡수 | 1주 |
| **5** | T-01 계정관리 | CPV2 기준. DB 스키마 통일 필요 | 1~2주 |
| **6** | T-19 순위체크 | 쿠팡 이관 + 신규 5플랫폼 | 2~3주 |
| **7** | T-06 계정 생성 | HAEVI 패킷 + GUKBI 폰팜 2트랙 | **2~3주** |
| **8** | T-07/T-12/T-13 콘텐츠 | SELFPOST gpt 계열 이관 | 1~2주 |
| **9** | T-08/T-09/T-11 발행 | **worker.py 분해 선행** | 3~5주 |
| **10** | T-16 지문, T-17 SMS, T-18 이메일, T-20 수집 | 나머지 | 각 1~2주 |

**1~5만 하면 4~6주.** worker.py를 안 건드리고 대표가 원하는 것의 절반 이상이 된다.
**6~8까지 하면 8~11주.**
**9까지 하면 12~16주.**

---

## 7. 폴더 구조 (안)

```
C:\work\
  modkit\                  # 공통 소형 (의존 0)
    captcha/               # T-14
    xproxy/                # T-15
    fingerprint/           # T-16
    normalize/             # 상호명·주소·전화 정규화 (신규)
    humanize/              # 휴먼 입력
    pacing/                # 속도제어·서킷브레이커

  modnaver\                # 네이버 능력 (CLI+JSON)
    account/               # T-01
    login_browser/         # T-02
    login_packet/          # T-03
    session/               # T-04
    protection/            # T-05
    signup_packet/         # T-06a (HAEVI)
    signup_farm/           # T-06b (GUKBI)
    publish_blog/          # T-08, T-09
    publish_cafe/          # T-10, T-11
    collect/               # T-20

  modcontent\              # 콘텐츠 생성 (라이브러리)
    blog_writer/           # T-07
    gpt/                   # T-12
    image/                 # T-13

  rankcheck\               # 순위체크 (HTTP + 어댑터)
    core/ adapters/ service/ cli/
```

**원칙**
- `modkit`만 다른 모듈이 import할 수 있다. `modnaver`↔`modcontent`↔`rankcheck`는 서로 import 금지
- 각 폴더는 독립 git 저장소 + `pyproject.toml` + `tests/` + `CHANGELOG.md`
- 시맨틱 버전. 계약 깨지면 메이저. 프로젝트는 버전 고정 (`modnaver==1.2.0`)

---

## 8. 위험 (실측 근거)

1. **포크 방향이 모듈마다 다르다.** `blog_writer`는 SELFPOST가 최신(11-23), `thumbnail`은 CPV2가 최신(10-21). **일괄 "CPV2 정본"은 데이터 손실.**
2. **`ncpt` 토큰 서비스가 5개 프로젝트에 걸쳐 있다.** 여기가 깨지면 전부 멈춘다. 최우선 회귀 대상.
3. **`worker.py` 14,075줄 / 386함수.** 발행 계열은 이걸 안 풀면 못 꺼낸다.
4. **GUKBI `state.py` 360KB / `store.py` 360KB.** 이 두 파일이 국비실 전체 상태를 들고 있다. 손대면 위험.
5. **HAEVI `packet_signup.py` 167.8KB 단일 파일.** 계정 생성의 핵심인데 분해 안 됨.
6. **DB 이중 구조.** CPV2=Postgres, NAC=SQLite, GUKBI=SQLite, HAEVI=파일(json). 계정 원장 통일에 스키마 변환 필요.
7. **되돌리기는 "다음 호출 경로"만.** 이미 발행된 글, 이미 생성된 계정은 복구 안 된다.

---

## 9. 미확인 사항 — 3개는 확인됨 (2026-11-23 18:50 갱신)

### 확인 1: CPV2 `naver_shopping_browser.py` 69.2KB = **순위 측정 아님**
문서상: "Shopping Connect recommendation collector driven by real Chrome over CDP"
→ **쇼핑 추천 수집기**다. 순위 측정은 NAC/coupang에만 있다. T-20(수집)에 분류.

### 확인 2: SELFPOST `captcha_ground_truth.py` 17,879B = **캡차 정답 추출 코어**
실제 경로는 `core/ncpt/captcha_ground_truth.py` (내가 `core/naver/`로 잘못 적었음).
문서상: "영수증 캡차 ground truth 추출 — 순수 파싱 코어 (브라우저 의존 없음)"
→ **캡차 인식률을 측정하는 검증셋**이다. T-14에 합치면 "정답을 아는 캡차 테스트"가 생긴다. 가치 높음.

### 확인 3: 국비실 폰팜 규모 = **385대 중 최근 24h 254대 접속**
`portal.db` devices 테이블 실측. 하드웨어 의존이므로 템플릿화는 **"기기 제어 API"만** 하고 기기 자체는 범위 밖.

### 남은 미확인 (2개)
1. **NAC `native_account_recovery.py` 74KB** 를 CPV2에 합칠지 (CPV2에 없는 기능)
2. **네이버 외 사이트** (쿠팡·카카오·다음) 계정 생성까지 확장할지

---

## 10. 대표 결정 요청

| # | 결정 | 선택지 |
|---|---|---|
| 1 | 착수 범위 | ①1~5순위(4~6주) ②1~8순위(8~11주) ③전부(12~16주) |
| 2 | 폴더 위치 | `C:\work\` 독립 저장소 4개 vs 기존 workspace 안 |
| 3 | 정본 선택 방식 | 모듈별 최신 판정(권장) vs CPV2 일괄 |
| 4 | 계정 생성 포함 시점 | 7순위(2~3주)에 포함 vs 나중 |
| 5 | worker.py 분해 승인 | 발행 계열 착수의 전제조건 |
