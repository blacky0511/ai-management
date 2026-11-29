# HOUND 통합 실행

`C:\Users\PHS\workspaces\naver_autocomplete\start.bat` 하나로 이 PC에서 필요한 구성 요소를 점검하고 기동합니다. 더블클릭하면 코어 스택을 정상 중지 후 재기동하며, 콘솔 인자로 점검·상태·복구·서브트랙 실행을 선택할 수 있습니다.

## 한 번에 실행

```bat
start.bat
```

순서: 사전점검 → 웹 자동복구 예약 작업 일시 정지 → 수집기/슬롯 러너 정상 중지 → PC 게이트웨이·웹·터널·컨트롤러·SDK·PostgreSQL 중지 → SDK → 컨트롤러 → 게이트웨이/터널 → PostgreSQL/웹/웹 터널 → 수집기 → 슬롯 러너 → 준비 상태 확인.

- 재시작 중 진행 중 작업은 중지될 수 있습니다. 완료되지 않은 타수를 성공으로 기록하지 않습니다.
- 계정 DB, 비밀번호, 후보, 프로필, 슬롯 저널, 완료 기록은 초기화하지 않습니다.
- 웹의 슬롯 작업 인계 허용 스위치를 런처가 임의로 바꾸지 않습니다.

## 모드

| 명령 | 동작 |
|---|---|
| `start.bat` | 코어 스택 전체 재기동 |
| `start.bat check` | 읽기 전용 전체 사전점검 + `project-runtime.mjs --check` |
| `start.bat status` | 프로세스·포트·구성 요소 현재 상태 |
| `start.bat doctor` | 사전점검 + 웹/터널/컨트롤러/XProxy 네트워크 확인 |
| `start.bat setup` | 누락된 Node/Python 의존성 설치, Prisma 클라이언트 생성 |
| `start.bat journal` | 슬롯 저널·락·상태 판정 (변경 없음) |
| `start.bat leases` | 계정 임대 목록·만료·소유 프로세스 생존 여부 (변경 없음) |
| `start.bat repair` | 죽은 소유자의 잔여 락 격리 + 만료/죽은 소유자 임대 해제 |
| `start.bat repair-slot` | 서버 작업이 이미 종료(FAILED/ERROR)된 고아 슬롯 작업을 정리 |
| `start.bat review-slot` | 전송 미확정 예약을 held로 보존하고 불변 검토 기록 생성 (타수로 계산하지 않음) |
| `start.bat unlock-journal` | 잔여 저널/수집기 락만 격리 |
| `start.bat gui` | NAC 데스크톱 GUI 실행 |
| `start.bat place [인자]` | `naver_place` 러너 |
| `start.bat shopping [인자]` | `naver_shopping` 러너 |
| `start.bat website [인자]` | `naver_website` 러너 |
| `start.bat coupang [인자]` | 쿠팡 CLI 러너 (`coupang worker ...`는 현장 워커) |
| `start.bat accounts [인자]` | 공유 계정 풀 CLI |
| `start.bat logs` | 런처·슈퍼바이저·PostgreSQL·러너 로그 tail |
| `start.bat help` | 사용법 |

## 구성 요소와 포트

- 프로젝트 PostgreSQL: `127.0.0.1:55434` (`data/houndon_postgres/cluster17`)
- 운영 웹: `http://127.0.0.1:31880` (릴리스 `data/houndon_postgres/releases/sheet-slot-syub-20261111/web`)
- 웹 터널: `houndon.kr`, 메트릭 `127.0.0.1:31881`
- PC 제어 게이트웨이·터널, 브라우저 컨트롤러, 정기 자동완성 수집기, 슬롯 러너 `slot-runner-houndon`
- NAC 데스크톱 GUI(`python -m nac ui`), `naver_place`/`naver_shopping`/`naver_website`/`coupang`/`naver_accounts` 트랙

## 자동 시작 구성

`start.bat`은 코어 재기동이 성공하면 `start.autostart.json`을 읽어 아래를 자동 시작합니다.

- `gui`: NAC 데스크톱 GUI. 슬롯 러너와 동시에 켜면 컨트롤러가 `independent_browser_owner`로 막히므로 기본값은 꺼짐입니다. GUI가 필요하면 슬롯 러너를 멈춘 뒤 `start.bat gui`로 여세요.
- `tracks.place`, `tracks.shopping`, `tracks.website`: 순차 트랙 스케줄러. 두 트랙을 동시에 돌리지 않고 `trackIntervalSeconds`마다 반복합니다.
- `coupang`: `enabled=true`이고 `tokenFile`에 43자 토큰이 있을 때만 워커를 시작합니다. 토큰이 없으면 건너뜁니다.
- `slotWatchdog`: 서버 작업이 이미 종료(FAILED/ERROR)된 `cleanup_ambiguous` held 건을 자동 검토합니다. held는 보존하고 타수·재전송은 하지 않습니다. 로그는 `slot-watchdog.jsonl`, 상태는 `slot-watchdog.status.json`입니다.
- 슬롯 러너는 `SLOT_INTERLEAVE=1`로 동작합니다. claim 1건당 1타만 수행하고, 같은 날 재큐(60초 쿨다운)해 다음 랜덤 캠페인으로 넘어갑니다. 캠페인별 하루 목표 50타는 그대로 유지됩니다.

기본값은 GUI, place, shopping 켜짐이고 website와 쿠팡은 꺼짐입니다. website는 현재 슬롯이 `DEMO`라서 꺼져 있고, 쿠팡은 토큰과 현장 회선이 필요해서 꺼져 있습니다.

```bat
:: 무엇이 시작될지 미리 확인
start.bat autostart --check

:: 지금 자동 시작 구성만 실행
start.bat autostart
```

결과 파일은 `web\.local-preview\project-runtime\extras.json`, `tracks.status.json`, `tracks.jsonl`, `autostart.jsonl`입니다. 자동 시작 구성 요소가 실패해도 코어 스택은 내려가지 않으며, `start.bat status`에 `track supervisor`, `coupang worker` 상태가 표시됩니다.
## 막혔을 때 순서

1. `start.bat status`로 어디까지 살아 있는지 확인합니다.
2. `start.bat check`로 정적 점검과 런타임 사전점검 코드를 확인합니다.
3. `PENDING_SLOT_JOURNAL_REQUIRES_REVIEW`이면 `start.bat journal`로 저널·락·소유 프로세스를 확인합니다. 잔여 락이면 `start.bat unlock-journal`.
4. `COLLECTOR_STALE_LOCK_REQUIRES_REVIEW`도 같은 명령으로 잔여 락을 격리합니다.
5. `ACCOUNT_LEASES_REMAIN`이면 `start.bat leases`로 임대를 확인합니다. 만료·죽은 소유자 임대만 `start.bat repair`로 해제됩니다. 살아 있는 임대는 해제되지 않습니다.
6. `repair`는 만료 임대를 해제하면서 해당 계정을 `health_status=uncertain`으로 표시합니다. 완료 타수나 검증 성공으로 바꾸지 않으며, 사용 전 정상 준비도 점검이 필요합니다.
7. `check`가 `ok=true`가 된 뒤 `start.bat`을 실행합니다.

## 결과와 로그

- `web\.local-preview\project-runtime\start-report.json`: 마지막 `check/status/doctor/journal/leases/repair` 결과
- `web\.local-preview\project-runtime\launcher.jsonl`: 코어 기동 단계 로그
- `web\.local-preview\project-runtime\launcher-audit.jsonl`: 락 격리·임대 해제 감사 기록
- `web\.local-preview\project-runtime\last-result.json`, `ready.json`: 코어 런타임 결과와 실제 기동 확인
- `data\houndon_postgres\private\postgres17.log`, `web-supervisor.jsonl`: DB·웹 슈퍼바이저 로그

## 무인 실행

콘솔을 닫지 않고 자동화하려면:

```bat
set HOUND_NO_PAUSE=1
start.bat check
```

## 안전 규칙

- `start.bat`는 자식 프로세스가 파일을 다시 쓸 수 있는 상황을 고려해 본문 전체를 한 번에 파싱하고, 코어 기동/중지는 `project-runtime.mjs`에만 맡깁니다.
- 프로세스 소유권·저널·리스 규칙을 우회하지 않습니다. 잔여 락과 만료 임대만 근거를 확인해 격리/해제하며 원본은 `.stale-<시각>`으로 보존합니다.
- 쿠팡/ARTEX DB나 관계없는 Chrome, Aside 프로세스를 이름만으로 종료하지 않습니다.
- 재부팅 후에는 `start.bat`을 한 번 실행해야 합니다. Windows 로그인 자동 실행은 새로 등록하지 않습니다.
