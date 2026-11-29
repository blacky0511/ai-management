# HANDOFF — 총괄 HQ 세션 인계서

작성 2026-11-23 20:45 KST / 세션 `5qn9cSya8HkeQeez`
이 문서는 **이 세션이 길어지거나 끊겼을 때 다음 세션이 이어받기 위한 것**이다.

---

## 1. 지금 무엇을 하는 중인가

**기능 템플릿화 1순위 완료, 2순위 착수 직전.**

5개 프로젝트(CPV2·SELFPOST·HAEVI·NAC·GUKBI)에 흩어진 공통 기능 20개를 독립 모듈로 꺼내는 작업.
1순위(캡차·XProxy)는 `C:\work\modkit` v0.1.0 으로 완료. 테스트 77개 통과.

---

## 2. 어디까지 됐나 (실측)

| 항목 | 상태 | 증거 |
|---|---|---|
| Chromium 150 빌드 | **완료** | `out\x64\chrome.exe` 3,783,168B / v150.0.7871.187 / 6h9m58s / 실패 0 |
| modkit v0.1.0 | **완료** | `C:\work\modkit` 21파일. 테스트 77/0. Py3.11·3.12 둘 다 exit 0 |
| 오퍼월 3일차 | **완료** | 커밋 `abd1b8d`, 미커밋 0. 변경 40파일 |
| 감독 3계층 | **완료** | 감시견 등록(10분) + 루틴 2개(30분/3시간) |
| 결정 원장 | **완료** | `hq\DECISIONS.md` 17건 |
| 쿠팡파트너스 69파일 | **대기** | 브랜치 승인 없어 커밋 0건. 세션 suspended |
| 해비실 정상률 | **막힘** | 2.1%. 남은 카드 = 번호 업체 교체 (대표 승인 대기) |
| 국비실 SMS 도달 | **막힘** | 발신 197건 전부 sent, 도착 0. 원인 미확정 |
| 네이버자동완성 복구 | **정체** | 36/98 성공. mass_created_blocked |

---

## 3. 무엇이 막혀 있나 (원인 3분류)

| 막힌 것 | 분류 | 상세 |
|---|---|---|
| 쿠팡파트너스 커밋 | **우리 가드레일** | 프로젝트 규칙 `git-branch-strategy.md` L29 "브랜치 생성은 사용자 확인 필수" |
| 플레이스 09시 루틴 | **우리 가드레일** | `ranks-readonly.sql` 파일 저장 승인 미허용 |
| 해비실 정상률 | **상대(네이버)** | 가입 시점 "대량생성 ID" 분류. VoIP 번호로 본인확인 불가 |
| 국비실 SMS | **상대(통신사/구글)** | 모뎀 ACK 31/31, 실제 도착 0. 원인 후보 4개 미배제 |
| 오퍼월 매체 연동 | **설정/계약** | 매체 계약 미체결 |

---

## 4. 다음 한 수

**2순위 착수: 카페 생성(T-10) + 썸네일(T-13)**

- `cafe_creator.py` 14,635B — **vm 의존 0** (실측). 가장 안전한 이관
- `thumbnail.py` — CPV2 112KB 정본 + SELFPOST `imagegen/` 84KB
- 같은 규격(`docs\_template` 복사)으로 만든다
- 예상 3~5일

그 다음 3순위: 세션(T-04) + 로그인 2종(T-02·T-03). 역참조 0 확인됨.

---

## 5. 건드리면 안 되는 것

| 대상 | 이유 |
|---|---|
| `C:\chromium` (155.0.8059.85) | 별도 트리. 절대 미접촉 |
| `C:\chromium-150\depot_tools` | 결함 있음. `C:\depot_tools` 를 써야 함 |
| 프로젝트 원본 파일 | 이관 완료 전 삭제 금지. feature flag 로 전환 |
| `ncpt/token_service` | 5개 프로젝트에 걸침. 깨지면 전부 멈춤 |
| 세션·브리지 재시작 | 대표 지시 "세션 죽이지마" |
| Hermes 펜스 | 공식 `-Recover` 실패 + baseline IDLE_VERIFIED + 프로세스 전멸 3조건일 때만 수동 해제 |

---

## 6. 이어받을 때 확인할 명령 3개

```powershell
# 1) modkit 상태
python C:\work\modkit\tests\test_modkit.py

# 2) 감시견 최근 판정
Get-Content C:\Users\앤기브마케팅\workspace\ai-management\hq\supervisor\state\watchdog-state.json -Raw | ConvertFrom-Json | Select-Object -ExpandProperty findings

# 3) 전체 세션 상태
& 'C:\Users\앤기브마케팅\AppData\Local\Aside\CLI\current\aside.exe' session list
```

---

## 7. 이 세션의 정체 (다음 세션이 헷갈리지 않게)

- **나는 총괄 HQ 다.** 대표 창구는 나 하나뿐이다
- 팀장 2명(팀장1 세션 소실) + 직원 7명이 아래에 있다
- **지시는 내가 배분하고, 검증도 내가 한다.** "했다"는 말은 증거가 아니다
- **3시간마다** 대표에게 보고한다. 그 사이에는 조용히 있다
- 결정이 필요한 것만 `APPROVALS.md` 에 올린다
