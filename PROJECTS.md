# 프로젝트 원장 (사람용 정본)

최종 갱신 2026-11-22 00:1x KST. 실측 기반. 추정은 `[추정]` 표시.

이 파일이 "모든 프로젝트를 자세히 아는" 정본이다. 새 세션은 이 파일 → `state/cto-council.json` → `hq/DELEGATION-MAP.md` 순으로 읽는다.

---

## 요약 표

| id | 프로젝트 | 코드 경로 | 직원 세션 | 봇 | 상태 |
|---|---|---|---|---|---|
| `cpv2` | 쿠파스 (쿠팡파트너스 v2) | `workspace\coupang_partners_v2` | `ay2JA1tN9NXzblBD` 「쿠팡파트너스 텔레그램」 | `coupang_partners_v2_bot` | 가동 (5055) |
| `selfpost` | 셀프배포 | `workspace\selfpost_py` | `s472hRORELasBNaV` 「셀프배포 텔레그램」 | `selfpost_py_bot` | 가동 (31880) |
| `haevi` | 해비실 (네이버 계정 공장) | `workspace\adspower-global` | `C5TCHOJD8u9rpYu0` 「해비실 텔레그램」 | `idbank_aside_bot` | 가동 (5010·3012) |
| `gukbisil` | 국비실 (폰팜) | `workspace\adspower_packet` | `D0ZU724cjdOKQeZZ` 「국비실 텔레그램」 | `adspower_packet_bot` | 가동 (18080·18081·18082) |
| `autocomplete` | 네이버자동완성 | `C:\Users\앤기브마케팅\workspace\naver_autocomplete` | `IV4uC2SsfpFQpq3Y` 「네이버자동완성 텔레그램」 | `A0W54T8AJVHW6NX9JBBPKB_bot` | 채널 연결 완료 |
| `coupang-traffic` | 쿠팡트래픽 | `C:\Users\앤기브마케팅\workspace\naver_autocomplete` | `TG8HdEHVXFcXibo9` 「쿠팡트래픽 텔레그램」 | `AFVORHI44G0QJX45B7ZFWB_bot` | 채널 연결 완료 |
| `naver-shopping` | 네이버쇼핑 | `C:\Users\앤기브마케팅\workspace\naver_autocomplete` | `zwd7wN8PM32TUs1Z` 「네이버쇼핑 텔레그램」 | `AN93ZAUF44H2P1FZ9P2TYB_bot` | 채널 연결 완료 |
| `naver-website` | 네이버웹사이트 | `C:\Users\앤기브마케팅\workspace\naver_autocomplete` | `X4cz0NeWrHwyirmU` 「네이버웹사이트 텔레그램」 | `AER4QK0JF3LWCSY4RPTR5B_bot` | 채널 연결 완료 |
| `place` | 플레이스 | `workspace\naver-place-picture` | 없음 | 없음 | 자료만 (2026-02-22 이후 정지) |
| `naver-shopping` | 네이버쇼핑 트래픽 | `workspace\naver_shopping_traffic` | 없음 | 없음 | 별개 계보, 범위 제외 확정 |
| `website` | 홈페이지 | `workspace\andgivemarketing_website` | 없음 | 없음 | 2026-11-02 이후 정지 |
| `finance` | 재테크 | `workspace\finance-study` | 없음 | DM 별도 | 학습/기록 |
| `coupang-traffic` | 쿠팡트래픽 | 미확인 | 없음 | 없음 | **범위 제외** |

---

## 1. cpv2 — 쿠파스 (쿠팡파트너스 v2)

- 경로 `C:\Users\앤기브마케팅\workspace\coupang_partners_v2`
- 상위 항목 161개, 최신 mtime 2026-11-15 00:07
- 포트 **5055** (LISTEN 확인, 2026-11-21)
- 직원 세션 `ay2JA1tN9NXzblBD` (텔레그램 바인딩), 모델 `openai-codex/gpt-6-astra high`
- **주의**: 루틴이 **매시간 새 세션을 만든다**(누적 964개). "최근 세션"이 아니라 **채널 바인딩 세션**을 직원으로 쓴다
- 관련 루틴: "제휴 재고 조용한 점검·중요 변화 알림"

## 2. selfpost — 셀프배포

- 경로 `C:\Users\앤기브마케팅\workspace\selfpost_py`
- 상위 항목 210개, 최신 mtime 2026-11-16 23:20
- 포트 **31880** (LISTEN)
- 직원 세션 `s472hRORELasBNaV`, 모델 `openai-codex/gpt-6-astra high`
- **A검증 통과 세션** — CLI 주입 왕복이 실제로 확인된 곳
- 누적 세션 38개

## 3. haevi — 해비실 (네이버 계정 공장)

- 경로 `C:\Users\앤기브마케팅\workspace\adspower-global`
- 상위 항목 130개, 최신 mtime 2026-11-21 23:12
- 포트 **5010**(`factory_web.py`) · **3012**(`reward_1` node) 둘 다 LISTEN
- 스케줄러 `tools\scheduler_service.py` 가동
- 직원 세션 `C5TCHOJD8u9rpYu0`, 모델 `inferhub/combo/ds1017 high`
- 실험 루프: `scratchpad\dash_lane1434~1442` (약 7분 간격)
- **정상률**: 11-21 12런 중 normal 0 / 11-18 1.3% / 11-13 67.2%. 최고 35%(11-18 18시)
- 원장 정본: `reports\2026-11-21_실험기록_인덱스.md`
- 데이터: `~/.adspower_global/accounts/runs/*.json` (21,666개)

## 4. gukbisil — 국비실 (폰팜)

- 경로 `C:\Users\앤기브마케팅\workspace\adspower_packet`
- 상위 항목 176개, 최신 mtime 2026-11-22 00:06
- 포트 **18080**(포털) · **18081**(farm 게이트웨이) · **18082**(farm_api) 전부 LISTEN
- 직원 세션 `D0ZU724cjdOKQeZZ`, 모델 `inferhub/combo/ds1017 high`
- **폰팜 분리 완료**: `docs\farm-sms-api.md` — 수신(전화기→포털)과 소비(다른 PC→farm_api) 분리, 리스로 번호 점유 충돌 방지
- 폰 385대, 실온라인 200~211대
- **네이버 가입 경로**: `users.auto_packet_proxy_port` = **4016** (2026-11-21 4020에서 변경. 4020 모뎀 `MODEM_DISCONNECTED`)
- 계정 원장: `~/.adspower_packet/manual_naver/portal.db` (accounts 174,612행)
- 자동가입: `auto_generate=1`, `naver_number_change_signup_enabled=1`, 5분마다 번호 새로고침
- 로그: `logs\portal-*.log.err` (구 로그는 루트 `server-*.log.err`)

## 5. autocomplete — 자동완성

- 원본 경로 **`C:\Users\앤기브마케팅\workspace\naver_autocomplete`** (1,245파일, 11-19)
- **이동 진행 중** (2026-11-22 04:23 관측): `workspace\naver_autocomplete` 파일 수가 47 → **102**로 증가. 대표가 직접 이동 작업 중이며 완료 전이다. **이동이 끝나기 전에는 어느 쪽이 정본인지 단정하지 않는다.**
- 이동 완료 후 확인 항목: 파일 수 대조(원본 1,245), `web\.env` 존재, `naver_place`·`naver_shopping` 포함 여부
- 상위 항목 24개
- 직원 세션 **`IV4uC2SsfpFQpq3Y` 「네이버자동완성 텔레그램」** (2026-11-22 16:56 채널 수신으로 생성, 모델 `inferhub/combo/ds1017 high`)
- **봇 있음**: `A0W54T8AJVHW6NX9JBBPKB_bot` (botUserId 9095466105). CLI 주입도 그대로 가능
- ⚠️ 구 세션 `7KqHFMnVg7hR3T34` 는 2026-11-22 17:0x 조회 시 **DB에 존재하지 않는다**(삭제됨). 원인 미확인
- 하위 트랙: `naver_place\`(31파일) · `naver_shopping\`(28파일) — 코드만, DB·로그 0건
- 문서: `web\docs` 15개, `naver_autocomplete\docs` 50개
- 인수 폴더: `ai-management\intake\NAV-20261121` (72파일)

## 5-1. 4개 트랙 실물 매핑 (2026-11-22 16:1x 확인)

`C:\Users\앤기브마케팅\workspace\naver_autocomplete` 하위에 4개 트랙이 실제로 존재한다. 텔레그램 DM 4건과 1:1로 대응한다.

| 텔레그램 DM | botUserId | 코드 경로 | 파일 수 |
|---|---|---|---|
| 네이버자동완성 | 9095466105 | `naver_autocomplete\naver_autocomplete` | 566 |
| 쿠팡트래픽 | 9283378819 | `naver_autocomplete\coupang` | 65 |
| 네이버쇼핑 | 8839912522 | `naver_autocomplete\naver_shopping` | 28 |
| 네이버웹사이트 | 9180186831 | `naver_autocomplete\naver_website` | 37 |

- **2026-11-22 16:5x: 프로젝트 3개 신규 생성 완료** (state.db 직접, 백업 `state.db.bak-20261122-proj`)
  | id | name | workspace_path |
  |---|---|---|
  | `coupang-traffic` | coupang_traffic | `C:\Users\앤기브마케팅\workspace\naver_autocomplete` |
  | `naver-shopping` | naver_shopping | `C:\Users\앤기브마케팅\workspace\naver_autocomplete` |
  | `naver-website` | naver_website | `C:\Users\앤기브마케팅\workspace\naver_autocomplete` |
- **경로를 트랙 폴더가 아니라 저장소 루트로 잡은 이유**: 3개 트랙 모두 상위 저장소를 sys.path에 넣는다 (`coupang/naver_captcha.py:211`, `naver_shopping/shared_pool.py:16`, `naver_website/shared.py:20`). 트랙 폴더를 루트로 잡으면 import가 깨진다.
- **텔레그램 연결 4개 생성 완료** (2026-11-22 16:5x)
  | 봇 | botUserId | 연결 ID | 프로젝트 |
  |---|---|---|---|
  | `A0W54T8AJVHW6NX9JBBPKB_bot` | 9095466105 | `06cc8e70-98cf-489d-b901-431babf42a85` | naver-autocomplete |
  | `AFVORHI44G0QJX45B7ZFWB_bot` | 9283378819 | `f2a3a100` | coupang-traffic |
  | `AN93ZAUF44H2P1FZ9P2TYB_bot` | 8839912522 | `8f45b816` | naver-shopping |
  | `AER4QK0JF3LWCSY4RPTR5B_bot` | 9180186831 | `969cb387` | naver-website |
- 대표(6803453507)를 4개 연결에 **사전 승인** (`channel_principals`, 백업 `state.db.bak-20261122-prin`)
- **해결 (2026-11-22 16:57)**: 구 PC(`DESKTOP-BP6AUPM`)가 4개 봇 전부 `ENABLED=false` 기록(`C:\incoming\OLD4-OFF-status.txt`). 이 PC에서 4개 채널 수신·응답 왕복 실측 확인.
  | 봇 | 세션 | 프로젝트 |
  |---|---|---|
  | 네이버자동완성 | `IV4uC2SsfpFQpq3Y` | naver-autocomplete |
  | 쿠팡트래픽 | `TG8HdEHVXFcXibo9` | coupang-traffic |
  | 네이버쇼핑 | `zwd7wN8PM32TUs1Z` | naver-shopping |
  | 네이버웹사이트 | `X4cz0NeWrHwyirmU` | naver-website |
- **계정 기본 모델 변경**: `claude-code`(빈 modelId) → `inferhub/combo/ds1017` high. 이전 기본값 때문에 신규 세션이 전부 Anthropic 정책 차단으로 errored 났다.
- `naver-autocomplete` 프로젝트의 workspace_path는 아직 `workspace\naver_autocomplete`(10-16 낡은 사본)를 가리킨다. 새 3개(`C:\work`)와 불일치.
- **정정 (2026-11-22 16:2x)**: `workspace\naver_autocomplete` 는 "이동 중인 사본"이 아니라 **2026-10-16 스냅샷**이다. 최신 파일 `scripts\prepare_resume.py` = 2026-10-16 00:19, `.env` = 10-14, `logs\` = 10-15. 오늘 바뀐 파일 0건. **자동완성 이동은 시작되지 않았다.**
- workspace 쪽 구성: `nac\` `data\` `docs\` `logs\` `scripts\` `tests\` + `.env` `README.md` `requirements.txt` (102파일). 원본에만 있는 것: `tools\`, `패킷GUI_실행.bat`, `패킷GUI_환경설치.ps1`, `GUI_실행.bat`, `requirements-packet.txt`.

## 6. place — 플레이스

- 경로 `C:\Users\앤기브마케팅\workspace\naver-place-picture`
- 상위 항목 7개, **mtime 2026-02-22** — 9개월 정지
- 직원·봇 없음. 자료 보관 상태

## 7. naver-shopping — (범위 제외)

- 경로 `C:\Users\앤기브마케팅\workspace\naver_shopping_traffic`
- 2026-10-11 별개 계보(`nst` 패키지). 데이터 `accounts.jsonl` 308B 하나
- **대표 확정으로 범위 제외**. "네이버 트래픽"은 `naver_place` + `naver_shopping` 두 트랙을 뜻함

## 8. website — 홈페이지

- 경로 `C:\Users\앤기브마케팅\workspace\andgivemarketing_website`
- 상위 항목 12개, mtime 2026-11-02
- 직원·봇 없음

## 9. finance — 재테크

- 경로 `C:\Users\앤기브마케팅\workspace\finance-study`
- 상위 항목 10개, mtime 2026-11-16
- Aside Project 없음. 개인 DM `aYHiJHeEXVtW7CNH` 별도
- 학습·기록 성격

---

## 10. 인프라 공통

### XProxy (모뎀 회선)
- 호스트 `192.168.0.247`
- 포트 4001~4020 ↔ position 1~20 (`포트 - 4000 = position`)
- 생존 확인: `http://192.168.0.247/api/v1/status/position/<N>` → `MODEM_READY` / `MODEM_DISCONNECTED`
- 2026-11-21 실측: 22개 중 20개 READY, **20·21만 DISCONNECTED**
- 포트 배정: 네이버 `4016` / 구글 `4019` / 쿠팡 `4018`

### Hermes 브리지
- 호출기 `workspace\hermes-bridge\ask-hermes.ps1` (PowerShell 7.6.4)
- HQ 스레드 `hq-cto`, 프로필 `default`
- 기억: `%LOCALAPPDATA%\hermes\profiles\default` (폴더 무관, 프로필 단위)
- 규칙: `hq\HERMES.md`

### 전달 경로 (검증됨)
| 구간 | 방법 |
|---|---|
| 총괄 → 팀장 | `subagent resume` |
| 팀장 → 직원 | 팀장 작성 → 총괄이 `aside session resume <id> "<원문>"` |
| 직원 → 팀장 | 총괄이 stdout/transcript 회수 후 전달 |

---

## 11. 미확인·구멍

| 항목 | 내용 |
|---|---|
| `place` | 2026-02-22 이후 활동 없음. 살아있는지 불명 |
| `website` | 2026-11-02 이후 정지 |
| `coupang-traffic` | 경로 미확인 (범위 제외) |
| autocomplete Project 경로 | 낡은 사본을 가리킴. 수정 필요 |
| `naver_place`·`naver_shopping` | 코드만, 실행 산출물 0건 |
| 자동완성 봇 | 없음 → CLI 주입 의존 |
| 누락 2건 | `stop-analysis.json`, `30min-report.json` 원본 PC 확인 필요 |




## 2026-11-24 현행 사령부 인수 색인 (원문 행 62798687)
- 현재 Aside 등록 11개와 사령부 분류 2개 및 과거 별도 항목: [운영 인수 카드](reports/작전실-검토-20261124/work/FOLD-UI-20261124-01/ops-r1/portfolio-handoff.md). 위의 과거 모델·옛 방·모니터링 대상이 현재 모델·직원 등록을 보증하지 않는다. 직원 등록 기본 정책은 [역할별 설정](state/employee-default-policy.json). 실제 변경 완료·응답·검수는 동일 업무 번호의 별도 결과로 확인한다.

## 2026-11-25 PREUSE-77583672 현행 일반 인수표
- 공식 HQ `5qn9cSya8HkeQeez`가 기존 OPS-R1 인수표·원장·비민감 연결 메타데이터를 재사용해 갱신: [전 프로젝트 인수표](reports/작전실-검토-20261125/work/PREUSE-77583672/hq-results/portfolio-handoff.md), [구조화 원장](reports/작전실-검토-20261125/work/PREUSE-77583672/hq-results/portfolio-handoff.json).
- 분모: 실제 등록 11(사업10+관리1), UI전용2, 별도 과거/구PC/학습5. 합산해 실운영 프로젝트 수로 말하지 않는다. 지정 직원8곳의 ID·소속·채널 정합만 읽기 확인했고 새 호출0이다.
- 위 과거 RUNNING/DOWN·기록 수치와 mtime은 그 기록 시점 값이며 이번 실가동/성과 확인이 아니다. 프로젝트별 최신 지시·실적의 근거가 없는 칸은 미확인으로 유지했다.
- 발신자별 허가·실제 왕복은 등록/감시/채널 connected와 별도다. 웹의 로컬 엘빈 카드 접수를 실제 Aside 수신으로 세지 않으며 이번 중복 카드 생성0이다.
- 이 갱신은 읽기·장부 작업뿐이다. 기존 보류/범위제외·감독pause·HOME별도 경계 유지, 새 직원/계정/프로젝트 실행/외부 조회·발송 승인 아님.
