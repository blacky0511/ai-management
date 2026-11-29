# 프로젝트 현황판 (STATUS BOARD)

최종 실측 2026-11-23 21:05 KST. 이 파일이 "지금 어디까지 했고 다음에 뭘 해야 하나"의 정본이다.
갱신 규칙: 상태가 바뀐 작업을 마칠 때마다 해당 행만 고친다. 추정은 `[추정]`, 미확인은 `unknown`.

---

## 0-0. 2026-11-23 21:05 갱신 (09:10 이후 변동만)

| 항목 | 09:10 | 21:05 |
|---|---|---|
| Chromium 150 빌드 | 빌드 불가 (v8·angle 0파일) | **완료**. `out\x64\chrome.exe` 3,783,168B v150.0.7871.187 / 6h9m58s / 실패 0 |
| 쿠팡파트너스 커밋 | 69파일 미커밋 | **완료**. 브랜치 `fix/worktree-cleanup`, 6커밋(`b4ff650` `1fb36e7` `e1e544c` `7f21ab0` `cd0c1df` `b933996`), 11파일. 잔여 59건 |
| 오퍼월 | 없음 | **4일차 완료**. 운영 콘솔 4탭 + admin API 5개. 커밋 `42ec3e9` `959d37e` `21ee1e8`. 시험 38/38 |
| 템플릿 모듈화 | 계획 | **1순위 완료** `C:\work\modkit` v0.1.0 (캡차·XProxy), 테스트 77/0 |
| 감독 체계 | 없음 | **3계층 가동**. 감시견 10분(작업스케줄러) + 팀장 순회 30분 + 총괄 보고 3시간 |
| 쿠팡파트너스 세션 | suspended | **여전히 suspended**. resume 불가(ask-user-question 대기). 재생성은 대표 승인 필요 |

다음 순서: ①템플릿 2순위(카페생성 T-10 + 썸네일 T-13) ②오퍼월 5일차(매체 어댑터) ③A-06·A-07 대표 승인 처리

---

## 0. 한눈 요약 (2026-11-23 09:10 실측)

| # | 프로젝트 | 채널(봇) | 서비스 | 최근 활동 | 상태 |
|---|---|---|---|---|---|
| 1 | 쿠팡파트너스 v2 | `coupang_partners_v2_bot` | 5055 UP | 02:49 150 체크아웃 | 가동 / 빌드 막힘 |
| 2 | 셀프배포 | `selfpost_py_bot` | **31880 DOWN** | 코드 1.12.1, 실발행 미검증 | 코드만 |
| 3 | 해비실 | `idbank_aside_bot` | 3012 UP / **5010 DOWN** | 09:00 창실험 진행 | 가동 / 정상률 2.1% |
| 4 | 국비실 | `adspower_packet_bot` | 18080·18081·18082 UP | 로그 09:05 | 가동 / 인증 대기 |
| 5 | 네이버자동완성 | `A0W54T8AJVHW6NX9JBBPKB_bot` | 프로세스 없음 | 05:16 배치 deferred | 코드만 / 복구 36/98 |
| 6 | 쿠팡트래픽 | `AFVORHI44G0QJX45B7ZFWB_bot` | - | 11-22 17:15 | 허브 QA 완료 |
| 7 | 네이버쇼핑 | `AN93ZAUF44H2P1FZ9P2TYB_bot` | - | 11-22 23:30 | 허브 QA 완료 |
| 8 | 네이버웹사이트 | `AER4QK0JF3LWWCY4RPTR5B_bot` | - | 11-22 23:44 | 허브 QA 완료 |
| 9 | 안티디텍트 브라우저 | **없음** | - | 02:49 DEPS 정지 | 가동 / depot_tools 결함 |
| 10 | 셀프마케팅연구소 | (원본 세션) | - | 09:03 09시 점검 | 승인 대기 |

프로젝트 10개 / 텔레그램 연결 10건(프로젝트 매핑 8 + 미매핑 2 = 재테크 개인DM, 총괄HQ)

### 0-1. 2026-11-23 09:10 전수 점검에서 새로 확정된 것

- **`C:\chromium-150`은 빌드 불가 상태다.** `v8` 0파일, `third_party\angle` 0파일. `gclient sync`가 한 번도 완주하지 않았다. CPV2 세션의 "의존성 동기화 완료"는 사실이 아니다(DEPS **파일**이 HEAD와 일치한다는 뜻이었고 sync 완료가 아니다).
- **원인은 depot_tools 결함이다.** `C:\chromium-150\depot_tools`는 git 저장소가 아니고(`.git` 없음) `.cipd_client.exe`·`.versions`가 없다. 그래서 `gclient`가 "Your depot_tools directory does not appear to be a git repository"로 즉시 거부하고, `vpython3.exe`는 cpython 패키지 빌드에서 `GetFileAttributesEx .`로 죽는다.
- **해법 확인됨.** `C:\depot_tools`(git repo, 11,066파일, `.cipd_client.exe` 있음)로 바꿔 실행하면 `C:\chromium-150`에서 `gclient --version` **exit=0**. 경로만 바꾸면 sync가 돈다.
- **`C:\chromium`(155.0.8059.85)은 무손상.** 별도 트리이고 depot_tools도 공유하지 않는다.
- **네이버자동완성 경로 이동 완료.** 실제 작업본은 `workspace\naver_autocomplete`(단수, 1,559파일). `C:\work`는 3파일, `workspaces`(복수)는 0파일 껍데기.

---

## 1. 쿠팡파트너스 v2 (coupang-partners-v-2)

- 경로 `workspace\coupang_partners_v2`
- 봇 `coupang_partners_v2_bot` (9122929680) → 세션 `ay2JA1tN9NXzblBD` 「쿠팡파트너스 텔레그램」
- 서비스 **5055 HTTP 200** (len 6190)
- 세션 누적 **974개** — 루틴이 매시간 새 세션을 만든다. "최근 세션"을 직원으로 쓰면 안 되고 **채널 바인딩 세션**을 쓴다
- 오늘 로그: `logs\naver_shopping_cleanup.jsonl` 12:18
- 루틴 2개 가동: 「제휴 재고 조용한 점검·중요 변화 알림」(매시간), 「제휴 재고 오전 9시 요약」(매일 9시)
- **다음 할 일**: 오늘 세션 `ay2JA1tN9NXzblBD` 가 `suspended` 상태다. 원인 확인 후 재개 판단

## 2. 셀프배포 (selfpost-py)

- 경로 `workspace\selfpost_py`
- 봇 `selfpost_py_bot` (8703558199) → 세션 `s472hRORELasBNaV` 「셀프배포 텔레그램」
- 서비스 **31880 HTTP 200** (len 59329)
- 마지막 세션 갱신 11-22 05:30 (DeepSeek 전환 작업)
- **로그 정지**: `logs\` 최신 파일이 11-19 17:34. 3일째 새 로그 없음
- **다음 할 일**: 발행이 실제로 돌고 있는지 확인. 로그가 3일 멈춘 게 "발행 없음"인지 "로깅 꺼짐"인지 구분 필요

## 3. 해비실 (adspower-global)

- 경로 `workspace\adspower-global`
- 봇 `idbank_aside_bot` (9257513729) → 세션 `C5TCHOJD8u9rpYu0` 「해비실 텔레그램」
- 프로세스: `scheduler_service.py`(PID 11396, 33168), `packet_runner.py --country US --egress CA`(PID 31748), supervisor(PID 114412)
- **3012 UP** (node reward_1) / **5010 DOWN** — factory_web 웹UI가 안 떠 있다
- **오늘 실적 (실측)**: 런 파일 418건, account_state 있는 209건
  | state | 건수 | 비율 |
  |---|---|---|
  | unverified | 183 | 87.6% |
  | **normal** | **17** | **8.1%** |
  | IP_BLOCKED | 9 | 4.3% |
- 어제(11-21) 0% → 오늘 8.1%. 목표 70%
- **다음 할 일**: 5010 웹UI 복구(정상률 실험 화면이 여기 붙어 있음), normal 8.1% → 70% 실험 계속

## 4. 국비실 (adspower-packet)

- 경로 `workspace\adspower_packet`
- 봇 `adspower_packet_bot` (9253605837) → 세션 `D0ZU724cjdOKQeZZ` 「국비실 텔레그램」
- 서비스 **18080·18081·18082 전부 UP**
- **오늘 가입 실적**: `signup_created_daily_v1 = {"date":"2026-11-22","naver":198,"google":1,"coupang":0}`
  - 어제 41건 → 오늘 **198건**. XProxy 포트 4016 전환 효과
- 설정: `auto_generate=1`, `naver_number_change_signup_enabled=1`
- 포트 배정: 네이버 4016 / 구글 4019 / 쿠팡 4018 (쿠팡 자동가입은 0으로 꺼져 있음)
- 로그 활발: `logs\portal-20261122-*.log.err` 17:55까지
- **다음 할 일**: 198건의 품질(정상 계정 비율) 확인. 로그는 `5dz4IVXwZKqFIFNi` 「가입 실패 원인 브라우저 캡처 확인」 세션에 있음

## 5. 네이버자동완성 (naver-autocomplete)

- 프로젝트 경로 `workspace\naver_autocomplete` (10-16 스냅샷, 102파일)
- **실제 최신 코드** `C:\work\naver_autocomplete\naver_autocomplete` (566파일, 11-19)
- 봇 `A0W54T8AJVHW6NX9JBBPKB_bot` (9095466105) → 세션 `IV4uC2SsfpFQpq3Y` 「네이버자동완성 텔레그램」
- 로그 `C:\work\...\logs\nac.log` **17:22 기록 있음** — orchestrator가 시간대 계획을 짠 흔적. 다만 지금 실행 중인 프로세스는 없음
- **다음 할 일** 2개
  1. 프로젝트 workspace_path를 `C:\work\naver_autocomplete` 로 고칠지 결정 (지금은 낡은 사본을 가리킴)
  2. `nac.log` 17:22 기록을 남긴 실행 주체 확인 (지금은 프로세스 0)

## 6. 쿠팡트래픽 (coupang-traffic)

- 프로젝트 경로 `C:\work\naver_autocomplete`
- 봇 `AFVORHI44G0QJX45B7ZFWB_bot` (9283378819) → 세션 `TG8HdEHVXFcXibo9` 「쿠팡트래픽 텔레그램」
- 코드 `C:\work\naver_autocomplete\coupang` (65파일)
- **채널만 개통. 실행 이력 0**
- **다음 할 일**: 첫 가동. 4006 포트 전환·로그인·순위 실측은 아직 "완료"가 아니다

## 7. 네이버쇼핑 (naver-shopping)

- 프로젝트 경로 `C:\work\naver_autocomplete`
- 봇 `AN93ZAUF44H2P1FZ9P2TYB_bot` (8839912522) → 세션 `zwd7wN8PM32TUs1Z` 「네이버쇼핑 텔레그램」
- 코드 `C:\work\naver_autocomplete\naver_shopping` (28파일)
- **채널만 개통. 실행 이력 0**
- 참고: 마지막 순위 성공 11-17 02:34(7위), 마지막 작업 11-17 03:44 (구 PC 기준)
- **다음 할 일**: 첫 가동 + 로그인 세션 확보

## 8. 네이버웹사이트 (naver-website)

- 프로젝트 경로 `C:\work\naver_autocomplete`
- 봇 `AER4QK0JF3LWCSY4RPTR5B_bot` (9180186831) → 세션 `X4cz0NeWrHwyirmU` 「네이버웹사이트 텔레그램」
- 코드 `C:\work\naver_autocomplete\naver_website` (37파일)
- **채널만 개통. 실행 이력 0**
- 참고: 마지막 성공 11-13 21:24, 중지 원인 미확인
- **다음 할 일**: 중지 원인 확인 후 첫 가동

## 9. 안티디텍트 브라우저 (antidetect-browser)

- 경로 `workspace\antidetect_browser`
- 구조: `engine\ gui\ harness\ kernel\ launcher\ profiles\ proxy\ releases\ scripts\ docs\`
- **채널 없음** — 텔레그램 봇 미연결
- 세션 `neYCDinKps68Cy50` 「햄브라우저 안티디텍트 API 도입 시작하기」
- **2026-11-23 02:4x 진행 재개 완료** (펜스 2건 해제, 상세 `hq\HERMES-FENCE-RECOVERY-20261123.md`)
  - 펜스1: run `20261122T133233430Z` detached-timeout(124). `-Recover` 불가(BASELINE_EPOCH_CHANGED) → 수동 해제 + recovery-proof
  - 펜스2: run `20261122T170836972Z` io_failure(74). 원인은 `terminal.timeout=180초` → **7200초로 상향**, 200초 명령 통과 검증
  - 재개 후: 태그 `150.0.7871.187`(commit `30f6543ae91e`) 필터 없이 depth 1 fetch → **pack 1,357MB** → 체크아웃 완료
  - `C:\chromium-150\src\chrome\VERSION` = **MAJOR=150 MINOR=0 BUILD=7871** 확인
  - `DEPS` 190KB 존재. `C:\chromium` 원본(155.0.8059.85) 무손상
- **다음 할 일**: gclient sync → gn gen → ninja (각 단계 수 시간)
- 봇은 여전히 없음

---

## 10. 루틴 현황 (14개)

### 살아있는 반복 루틴
| 루틴 | 프로젝트 | 주기 |
|---|---|---|
| 해비실 정상률 창실험 (04~10시 매시 · herosms vs 5sim) | adspower-global | 매일 04~10시 정각 |
| 제휴 재고 조용한 점검·중요 변화 알림 | coupang-partners-v-2 | 매시간 |
| 제휴 재고 오전 9시 요약 | coupang-partners-v-2 | 매일 09:00 |
| 총괄 아침 상태 브리핑 | 없음 | 매일 09:00 |
| 재테크 공부방 · 이 세션 매일 8시 수업 | 없음 | 매일 08:00 |
| 재테크 공부방 · 매일 8시 수집과 쉬운 수업 | 없음 | 매일 08:00 |

### 사실상 끝난 것 (COUNT 소진)
「이 PC 쿠팡파트너스 C: 전환 완료 확인」(COUNT=13), 「PostgreSQL C: 실제 복원 종료 검증」, 「PostgreSQL C 드라이브 복원 완료 확인」, 「셀프배포 DeepSeek 전환 완료 감시」, 「DeepSeek 배치 재시작 후속 확인」, 「셀프배포 DeepSeek 운영 전환 확인」, 「FIX-20261119 20분 후 발행 복구 실적 보고」, 「맨유 라운지 2주 공개 운영」
→ 정리(삭제) 후보. 남겨두면 매번 헛돈다.

---

## 11. 지금 막혀 있는 것 / 결정 필요한 것

| # | 항목 | 성격 | 누가 |
|---|---|---|---|
| 1 | 해비실 5010 웹UI 미가동 | 장애 | 나(지시) → 직원 |
| 2 | 해비실 정상률 8.1% (목표 70%) | 실험 | 직원 |
| 3 | 셀프배포 로그 3일 정지 | 미확인 | 직원 확인 |
| 4 | 네이버자동완성 프로젝트 경로가 낡은 사본 | 정합 | 나 |
| 5 | 쿠팡트래픽·네이버쇼핑·네이버웹사이트 첫 가동 | 미착수 | 직원 |
| 6 | 안티디텍트 브라우저 봇 없음 | 결정 | 대표 |
| 7 | 쿠파스 세션 suspended | 미확인 | 직원 확인 |
| 8 | 끝난 루틴 8개 정리 | 정리 | 나 |

---

## 12. 운영 방식 (2026-11-22 확정)

- 대표는 **총괄(이 방)에만** 지시한다.
- 총괄이 팀장 3명에 분담 → 팀장이 지시문 작성 → 총괄이 `aside session resume`로 직원에게 원문 그대로 전달 → 회신 회수 → 팀장 검수 → 총괄이 5줄로 보고.
- 프로젝트별 직원 세션은 위 표의 "세션" 열. 봇이 있으면 텔레그램 DM으로도 들어간다.
- 상태가 바뀌면 이 파일의 해당 행만 갱신한다.
