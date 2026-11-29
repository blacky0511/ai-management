# 슬롯 통계와 중단 사유

## 수정 이유

웹 슬롯의 검증 완료는 `slot_browser.sqlite` 영수증에 기록된다. 기존 배치는 슬롯 자식 결과에 대해 일반 `_persist`와 `store.bump`를 생략한다. 검색 할당량을 분리하기 위한 이 경로 때문에 기존 PC 할당량 카드나 일반 세션 원장만 보면 슬롯 완료가 보이지 않았다. 자식 결과가 없는 로그인 실패는 기존 세션 원장에 남으므로, 실패만 보이는 현상도 가능했다.

원장에 슬롯 성공 세션을 임의 생성하거나 일일 카운터를 올리는 대신 읽기 전용 통계 투영을 추가했다. 영수증에는 세션 시간, 클릭·공유·순위의 근거가 없으므로 해당 지표를 생성하지 않는다.

## 집계 계약

- `nac.execution_statistics.read_execution_statistics`가 원장과 슬롯 DB를 `mode=ro`로 읽는다.
- 기존 원장은 `detail.metrics.target_search_completed`가 정수 1인 성공 기록만 포함한다. 과거 `outcome=success`만으로 검증 완료를 추정하지 않는다.
- 슬롯은 영수증 ID, 작업·시도 소유권, credited/consumed 상태, 작업 키워드·날짜, 관측 시각의 KST 날짜와 증거 해시 형식을 확인한다.
- 작업이 이후 실패했어도 이미 검증된 영수증은 보존한다. held/reserved, 후보 선택, 작업의 단순 hits 필드는 성공 근거가 아니다.
- 동일 영수증 ID는 한 번만 집계한다. 기존 원장과의 중복은 명시적인 `slot_receipt_id` 연결만 사용한다. 시간·키워드 근접성으로 추정하지 않는다.
- 최근 7일은 오늘을 포함한 KST 달력 날짜다. 과거 45/50/50은 원래 날짜에 표시하며 오늘 타수로 이동하지 않는다.
- 없는 DB는 빈 원본이다. 읽기 실패·검증 오류 원본은 `null`로 표시하고 정상 원본은 유지한다. 미확인을 0으로 바꾸지 않는다.
- 읽기는 계정, 키워드 설정, 일일 한도, journal, 영수증을 변경하지 않는다.

## 화면과 경로

- 웹 `/api/nac/browser/status`의 `statistics`가 출처별·날짜별·키워드별 통계를 제공한다.
- 웹 진행 화면에 `검증 완료 통계 · 실행 경로별`을 표시한다. 기존 이번 실행 카운터는 별도로 유지한다.
- PC 데스크톱에도 같은 읽기 모듈을 사용하는 최근 7일 이력을 표시한다. 기존 카드는 `오늘 수동 할당량 완료`로 구분한다.
- 일반 웹 실행 원장은 기본 `data/nac.sqlite`, PC 데스크톱 원장은 기본 `data/nac_mobile.sqlite`다. 각 호출부의 실제 원장을 사용하며 두 파일을 무조건 합하지 않는다.
- 브라우저 슬롯 영수증은 공통 `data/slot_browser.sqlite`다. PacketApp은 브라우저 슬롯 통계 조회를 하지 않는다.
- `account_readiness`는 저장된 메타데이터 기준의 준비 계정 수다. 조회가 로그인 검증이나 계정 복구를 실행하지 않는다.

## 중단 사유

- 준비 완료 계정이 없는 내부 preflight는 고정 코드 `accounts_unavailable`을 전달한다.
- 배치 오류, 안전 중단, 원인이 누락된 `summary.stopped`는 `failed`로 처리하며 정상 날짜 종료 seal을 내보내지 않는다.
- 공개 `stop_reason`과 `safety_reason`은 고정 허용 목록이다. 원시 예외, 계정 정보, URL, 토큰을 노출하지 않는다.
- 정상 부분 종료·자정 전환·목표 달성·키워드 인계·명시 취소·미확정 전송 보호는 유지한다.
- 기존 실패 상태나 계정 판정을 소급해서 정상화하지 않으며 자동 재실행을 시작하지 않는다.

## 운영 확인과 구분

2026-11-10 읽기 전용 확인에서 슬롯 영수증 145건은 11월 6일 45건, 7일 50건, 8일 50건이다. 9일 두 세션은 로그인 제한 판정 후 목표 검색 전 종료했고 10일은 시작 거절 상태였다. 준비 완료 계정은 0개였다. 이 관측은 재로그인 검증이 아니다.

위 통계는 내부 검증 완료 이력이다. 네이버 또는 외부 검색량 도구의 반영, 자동완성 상승, 외부 사이트 방문 통계를 증명하거나 변경하지 않는다.

## 검사

```powershell
Set-Location C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete
& C:\Users\PHS\AppData\Local\Programs\Python\Python312\python.exe -E -B -m pytest -q tests/test_execution_statistics.py tests/test_desktop_execution_statistics.py tests/test_web_execution_statistics.py tests/test_slot_stop_causes.py tests/test_slot_daily_end.py
```
