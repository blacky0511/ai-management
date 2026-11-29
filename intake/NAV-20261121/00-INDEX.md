# 네이버 트래픽 인수 자료 (NAV-20261121)

작성 2026-11-21 20:1x KST. 대표 확정: **네이버 트래픽 = 같은 저장소의 `naver_place` + `naver_shopping` 두 트랙**.
별도 `naver_shopping_traffic` 와 쿠팡트래픽은 **범위 제외**.

## 0. 원본 (보존, 수정 없음)

| 트랙 | 원본 경로 |
|---|---|
| 플레이스 | `C:\work\naver_autocomplete\naver_place` |
| 쇼핑 | `C:\work\naver_autocomplete\naver_shopping` |
| 공통 설계 | `C:\work\naver_autocomplete\TRAFFIC-BLUEPRINT.md` |

원본 파일 수 1,245개 유지 확인 (복사만 함, 이동·삭제 없음).

## 1. 대표 지정 대조 자료 — 존재/누락

| 지정 자료 | 결과 | 실제 경로 | 크기 |
|---|---|---|---|
| `START-20261119.md` | **있음** | `web\docs\operations\START-20261119.md` | 11,897B |
| `TG_TRACK_AUTOCOMPLETE_20261117\stop-analysis.json` | **없음** | — | — |
| `START-20261119\30min-report.json` | **없음** | — | — |

누락 2건 탐색 범위: `C:\work`, `C:\Users\앤기브마케팅\workspace`, `Downloads`, `Documents`, `Desktop`, `D:\Archive`, `D:\AI`, `D:\SelfPosting` 전체 재귀.
`TG_TRACK_AUTOCOMPLETE_20261117` 폴더 자체가 없고, `stop-analysis`·`30min-report` 파일명도 0건이다.

## 2. 인수 폴더 구성

| 폴더 | 내용 | 파일 수 |
|---|---|---|
| `traffic\` | 트래픽 설계·시나리오·사용법·트랙 README | 6 |
| `autocomplete\web-docs\` | 자동완성 웹 운영 문서 | 15 |
| `autocomplete\project-docs\` | 자동완성 프로젝트 문서 | 49 |
| `reports\` | 비민감 운영 보고서 | 1 |

## 3. 복사 제외 (의도적)

| 항목 | 이유 |
|---|---|
| `antidetect-migration.md` | 토큰/시크릿 패턴 검출 → 인증정보 복사 금지 원칙 |
| `.env`, `.env.example`, 인증서·쿠키·프로필 | 계정·인증정보 |
| DB 파일(`nac.sqlite`, `account_manager.sqlite`) | 계정 데이터 포함 |
| `naver_shopping_traffic` 전체 | 대표 확정으로 범위 제외 |
| `coupang\` 전체 | 쿠팡트래픽 제외 |

## 4. 파일 목록

| 상대 경로 | 크기 |
|---|---|
| `autocomplete\project-docs\account-diagnostics.md` | 3,448B |
| `autocomplete\project-docs\account-excel-mirror.md` | 2,372B |
| `autocomplete\project-docs\account-manager-implementation.md` | 23,142B |
| `autocomplete\project-docs\account-manager-live-verification.md` | 19,136B |
| `autocomplete\project-docs\account-manager-validation-ui.md` | 10,395B |
| `autocomplete\project-docs\account-manager-verification.md` | 5,150B |
| `autocomplete\project-docs\account-state-sync.md` | 3,641B |
| `autocomplete\project-docs\antidetect-mobile.md` | 12,640B |
| `autocomplete\project-docs\browser-automatic-protection-recovery.md` | 21,108B |
| `autocomplete\project-docs\captcha-solver.md` | 4,129B |
| `autocomplete\project-docs\email-change-contract.md` | 7,557B |
| `autocomplete\project-docs\external-dwell-policy.md` | 2,060B |
| `autocomplete\project-docs\gui-to-web-settings-handoff-2026-11-03.md` | 4,110B |
| `autocomplete\project-docs\houndon-slot-runner-connection-2026-11-05.md` | 5,379B |
| `autocomplete\project-docs\input-correctness-implementation.md` | 4,052B |
| `autocomplete\project-docs\keyword-manager.md` | 7,481B |
| `autocomplete\project-docs\keyword-progress-ui.md` | 5,076B |
| `autocomplete\project-docs\login-integration.md` | 4,496B |
| `autocomplete\project-docs\os-input-layer.md` | 10,207B |
| `autocomplete\project-docs\packet-behavior-reference-2026-11-03.md` | 3,893B |
| `autocomplete\project-docs\packet-browser-auth-parity-2026-11-03.md` | 9,884B |
| `autocomplete\project-docs\packet-chrome152-reference-2026-11-03.md` | 7,479B |
| `autocomplete\project-docs\packet-consistency-audit-2026-11-02.md` | 23,427B |
| `autocomplete\project-docs\packet-console-fidelity.md` | 9,499B |
| `autocomplete\project-docs\packet-desktop.md` | 10,894B |
| `autocomplete\project-docs\packet-gui-live-status-2026-11-03.md` | 3,535B |
| `autocomplete\project-docs\packet-http-protocol.md` | 3,969B |
| `autocomplete\project-docs\packet-mode.md` | 4,966B |
| `autocomplete\project-docs\packet-native-legacy.md` | 4,052B |
| `autocomplete\project-docs\packet-native-tls4832-2026-11-03.md` | 2,998B |
| `autocomplete\project-docs\packet-pointer-flow.md` | 3,882B |
| `autocomplete\project-docs\packet-portable-install.md` | 14,886B |
| `autocomplete\project-docs\packet-precredential-recovery.md` | 2,292B |
| `autocomplete\project-docs\packet-proxy-route-2026-11-03.md` | 3,173B |
| `autocomplete\project-docs\packet-remaining-2026-11-03.md` | 4,057B |
| `autocomplete\project-docs\pdca-c1.md` | 672B |
| `autocomplete\project-docs\read-path-performance.md` | 3,898B |
| `autocomplete\project-docs\safety-stop.md` | 2,392B |
| `autocomplete\project-docs\search-worker-settings.md` | 2,580B |
| `autocomplete\project-docs\slot-runner-machine-handoff.md` | 9,000B |
| `autocomplete\project-docs\slot-statistics-and-stop-causes.md` | 4,557B |
| `autocomplete\project-docs\timing-budget-cuts.md` | 3,048B |
| `autocomplete\project-docs\traffic-gap-plan.md` | 1,707B |
| `autocomplete\project-docs\traffic-plan-v2.md` | 6,644B |
| `autocomplete\project-docs\traffic-system.md` | 26,427B |
| `autocomplete\project-docs\web-browser-control.md` | 14,963B |
| `autocomplete\project-docs\web-pc-control-deployment-2026-11-03.md` | 4,988B |
| `autocomplete\project-docs\web-settings.md` | 4,643B |
| `autocomplete\project-docs\worker-lease-recovery.md` | 4,218B |
| `autocomplete\web-docs\autocomplete-rank-history.md` | 4,622B |
| `autocomplete\web-docs\browser-control.md` | 5,201B |
| `autocomplete\web-docs\daily-autocomplete-collection.md` | 7,130B |
| `autocomplete\web-docs\deployment\houndon-selfhost.md` | 11,319B |
| `autocomplete\web-docs\deployment\vercel.md` | 640B |
| `autocomplete\web-docs\NAC_PROTOCOL.md` | 8,680B |
| `autocomplete\web-docs\operations\START-20261119.md` | 11,897B |
| `autocomplete\web-docs\pc-control.md` | 5,702B |
| `autocomplete\web-docs\sheet-autocomplete-link.md` | 2,922B |
| `autocomplete\web-docs\sheet-import-auto-verification.md` | 1,263B |
| `autocomplete\web-docs\sheet-import-auto.md` | 3,786B |
| `autocomplete\web-docs\sheet-import-mirror.md` | 6,218B |
| `autocomplete\web-docs\slot-daily-pricing-and-settlement.md` | 3,319B |
| `autocomplete\web-docs\slot-live-keywords.md` | 3,642B |
| `autocomplete\web-docs\slot-runner.md` | 11,607B |
| `reports\START-20261119.md` | 11,897B |
| `traffic\naver_place__README.md` | 13,861B |
| `traffic\naver_shopping__README.md` | 20,568B |
| `traffic\README.md` | 1,667B |
| `traffic\START-사용법.md` | 7,229B |
| `traffic\TRAFFIC-BLUEPRINT.md` | 17,461B |
| `traffic\TRAFFIC-SCENARIO.md` | 30,268B |

## 5. 하지 않은 것

- 워커·서비스 기동 없음
- 계정·인증정보 복사 없음
- 채널·서비스 설정 변경 없음
- 원본 덮어쓰기·이동·삭제 없음

## 6. 남은 확인

- 누락 2건(`stop-analysis.json`, `30min-report.json`)은 원본 PC에 있는지 확인 필요. 이 PC에는 없다.
- `naver_place`·`naver_shopping` 은 코드만 있고 DB·JSONL·로그·리포트가 0건이다. 실행 산출물은 아직 이관되지 않았다.
- 구 PC 경로 `C:\Users\PHS\...` 하드코딩이 `coupang\` 문서·스크립트에 남아 있다(범위 제외라 미수정).


## 7. 파일명 오탐 검토

`autocomplete\project-docs\packet-precredential-recovery.md` 는 파일명에 `credential` 이 들어가지만 **내용은 안전 계약 문서**다.

- 실측: 전화번호 0건 / `password=` 0건 / 토큰·시크릿 할당 0건
- 실제 내용: 제출 전 읽기 실패 시 자격증명을 재전송하지 않는다는 **분류 계약**과 해소 절차
- 결론: 유지. 실제 비밀값은 포함되지 않음
