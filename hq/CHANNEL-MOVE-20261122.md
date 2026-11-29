# TG4 채널 이전 — 실측 보고 (2026-11-22 16:1x KST)

대표 요청: 네이버자동완성(9095466105) · 쿠팡트래픽(9283378819) · 네이버쇼핑(8839912522) · 네이버웹사이트(9180186831) 텔레그램 DM을 앤기브마케팅의 각 전용 Aside 프로젝트 세션으로 이전.

제약: 채널만 / 정확히 일치하는 것만 1개씩 / 중복 수신 금지 / 준비 전 구 PC OFF 금지 / 토큰을 채팅·파일·공유폴더로 옮기거나 출력 금지 / 설정 화면 입력 필요 봇은 이름만 보고 / 서비스·워커·권한 변경 금지.

---

## 1. 이 PC의 텔레그램 연결 전수 (6건)

| botUserId | 봇 이름 | 프로젝트 | 상태 | DM 라우팅 세션 |
|---|---|---|---|---|
| 9125679429 | `AK9MD6WLPDZQ4YLOA1PCFB_bot` | **없음** | connected | `aYHiJHeEXVtW7CNH` (재테크 개인 DM) + 그룹 `10uoWrWBwprC41O7` |
| 9122929680 | `coupang_partners_v2_bot` | coupang-partners-v-2 | connected | `ay2JA1tN9NXzblBD` |
| 8703558199 | `selfpost_py_bot` | selfpost-py | connected | `s472hRORELasBNaV` |
| 8863933697 | `aside_hq_cto_bot` | 없음 | connected | `5qn9cSya8HkeQeez` (총괄 HQ) |
| 9257513729 | `idbank_aside_bot` | adspower-global | connected | `C5TCHOJD8u9rpYu0` |
| 9253605837 | `adspower_packet_bot` | adspower-packet | connected | `D0ZU724cjdOKQeZZ` |

## 2. 대상 4건 매칭 결과

| 대상 | botUserId | 이 PC 등록 | 일치하는 기존 연결 | 프로젝트 |
|---|---|---|---|---|
| 네이버자동완성 | 9095466105 | **없음** | **0건** | `naver-autocomplete` 있음 |
| 쿠팡트래픽 | 9283378819 | **없음** | **0건** | **없음** |
| 네이버쇼핑 | 8839912522 | **없음** | **0건** | **없음** |
| 네이버웹사이트 | 9180186831 | **없음** | **0건** | **없음** |

→ **정확히 일치하는 기존 연결 0건. 전환 가능한 대상 0건.** 재사용 가능한 연결도 0건(6건 전부 이미 다른 용도에 묶여 있음).

## 3. 중복 수신 위험

- 이 PC는 대상 4개 봇을 **하나도 수신하지 않는다**(연결 자체가 없음).
- 따라서 지금 상태에서 중복 수신은 **발생 불가**. 구 PC OFF도 **불필요**(이전이 아직 시작되지 않음).

## 4. 막힌 지점 (2개)

### (A) 봇 토큰 4개 — 설정 화면 직접 입력 필요
- `aside.channels.create` 는 토큰을 요구한다. 토큰은 이 PC 어디에도 없다(구 PC에만 있음).
- 토큰을 파일·채팅·공유폴더로 옮기는 것은 금지 조건이므로 **대표가 설정 화면에서 직접 입력**해야 한다.
- 입력할 봇(대표가 준 이름 그대로):
  1. 네이버자동완성 — `9095466105`
  2. 쿠팡트래픽 — `9283378819`
  3. 네이버쇼핑 — `8839912522`
  4. 네이버웹사이트 — `9180186831`

### (B) 프로젝트 3개 없음 — UI에서만 생성 가능
- `aside.projects` API는 `list` 만 제공한다. 생성 API 없음.
- 만들어야 할 프로젝트(코드 실물 확인됨, `C:\work\naver_autocomplete` 하위):
  | 프로젝트 | 코드 경로 | 파일 수 |
  |---|---|---|
  | 쿠팡트래픽 | `C:\work\naver_autocomplete\coupang` | 65 |
  | 네이버쇼핑 | `C:\work\naver_autocomplete\naver_shopping` | 28 |
  | 네이버웹사이트 | `C:\work\naver_autocomplete\naver_website` | 37 |
  | (네이버자동완성) | `C:\work\naver_autocomplete\naver_autocomplete` | 566 |

## 5. 부수 발견 — 자동완성 코드 이동이 멈춰 있음

| 경로 | 파일 수 |
|---|---|
| `C:\work\naver_autocomplete` (원본) | **1,245** |
| `C:\Users\앤기브마케팅\workspace\naver_autocomplete` (대상) | **102** |

- 04:23 관측 102 → 16:16 관측 102. **12시간 무진행.**
- 복사 프로세스(robocopy/xcopy/7z) 없음.
- `naver-autocomplete` 프로젝트의 workspacePath가 이 경로를 가리키므로, **이동이 끝나야 프로젝트 경로를 확정할 수 있다.**

## 6. 다음 단계 (대표 작업 2개 → 그 다음 내가 처리)

1. **대표**: 설정 → 채널에서 위 4개 봇 토큰 입력 (각각 프로젝트 지정)
2. **대표**: 프로젝트 3개 생성 (쿠팡트래픽 / 네이버쇼핑 / 네이버웹사이트)
3. **내가**: 연결 생성 확인 → DM을 각 전용 세션에 바인딩 → 중복 수신 0 확인 → 4건 개별 검증 보고
4. 구 PC OFF는 **4건 모두 이 PC에서 수신 확인된 뒤**에만.
