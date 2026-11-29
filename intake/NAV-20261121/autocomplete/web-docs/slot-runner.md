# 슬롯 머신 실행기 SDK

독립 Node.js(권장 Node 22 이상) 머신 데몬이다. 추가 npm 의존성·빌드·DB 접속이 없다. 서버에서 미래 일정이 실행 가능해지면 자동 claim하지만, 슬롯을 타수로 환산하거나 NAC 검색을 직접 실행하지 않는다. 이 SDK의 완료는 전송·프로세스 수명주기 구현 완료이지 실 엔진 배포·네이버 실행 성공이 아니다.

## 최초 연결: 장치 한 번 등록

1. 자체 HTTPS 서버를 운영하고 ADMIN이 `/manage/nac-settings`에서 기존 NacDevice를 한 번 등록한다. 일회 표시되는 장치 토큰을 해당 머신의 secret manager로 보관한다. 토큰은 43자 base64url이다.
2. 머신에 이 SDK와 실제 엔진용 외부 executor adapter를 설치한다. 아래 환경을 서비스 계정에 주입한다. 장치 토큰은 주문마다 새로 승인·발급하지 않는다. 교체·폐기 시 머신의 secret만 갱신한다.
3. OS 서비스 매니저로 아래 Node 프로세스를 상주 실행한다. 작업이 없으면 계속 polling한다. 네트워크/429/5xx에는 지수 backoff(상한 적용)가 있다. 인증·순서 거부는 fail-closed다. 자동 재시작 서비스도 모호한 실행의 journal/lock을 자동 삭제해서는 안 된다.

설정 동기화의 `/api/nac/device/config` 및 `/ack`는 별개다. 설정 applied ACK는 슬롯 작업 STARTED·FINISHED도, 실제 엔진 실행 증거도 아니다. 이 SDK는 설정 ACK를 보내거나 기존 GUI/Python을 수정하지 않는다.

```powershell
Set-Location C:\Users\PHS\workspaces\naver_autocomplete\web
$env:SLOT_SERVER_URL = 'https://PLACEHOLDER_OWN_SERVER'
# SLOT_DEVICE_TOKEN은 등록된 NacDevice의 43자 토큰을 secret manager로 주입한다.
$env:SLOT_EXECUTOR_COMMAND = '["C:\\Program Files\\nodejs\\node.exe","C:\\PLACEHOLDER_ENGINE_ADAPTER\\executor.mjs"]'
$env:SLOT_JOURNAL_PATH = 'C:\ProgramData\SlotRunner\journal.json'
node scripts/slot-runner.mjs
```

코드 최상단 `PLACEHOLDER_SERVER_URL`, `PLACEHOLDER_DEVICE_TOKEN`, `PLACEHOLDER_EXECUTOR_COMMAND`는 미설정 표시이며 실제 기본 자격증명이나 가짜 실행 명령이 아니다. 미설정 상태는 실행 전 오류다. URL은 origin만 허용한다(경로·쿼리·사용자 정보 금지). HTTP는 정확히 localhost/127.0.0.1/[::1]만 허용하며 다른 호스트는 HTTPS 필수다. HTTP redirect는 따라가지 않는다.

| 환경 변수 | 기본값 / 의미 |
| --- | --- |
| `SLOT_SERVER_URL` | 필수 HTTPS origin |
| `SLOT_DEVICE_TOKEN` | 필수 기존 장치 bearer, 43자 base64url |
| `SLOT_EXECUTOR_COMMAND` | 필수 JSON 문자열 배열 argv, shell을 거치지 않음 |
| `SLOT_JOURNAL_PATH` | 현재 디렉터리 `.slot-runner/journal.json`; 영속 전용 경로 권장 |
| `SLOT_POLL_MS` | 5000; 기본 polling 및 report retry backoff 기준, 10~3600000 |
| `SLOT_BACKOFF_MAX_MS` | 60000; claim/report 지수 backoff 상한, 10~3600000 |
| `SLOT_REQUEST_TIMEOUT_MS` | 10000; HTTP 요청 제한, 10~120000 |
| `SLOT_REPORT_ATTEMPTS` | 5; 동일 callback의 최대 전송 시도, 1~20 |
| `SLOT_STOP_GRACE_MS` | 5000; 종료 요청 이후 강제 종료까지, 10~60000 |
| `SLOT_MAX_LOG_LINES` | 1000; 프로세스 수명 전체 로그 행 상한, 이후 출력 억제, 0~100000 |

로그는 시간과 고정 코드만 출력한다. 토큰·leaseToken·HTTP body·서버 오류 원문·실행기 stdout/stderr·argv를 출력하지 않는다. journal에는 callback 재시도용 leaseToken이 필요하므로 비밀 파일이다. POSIX 폴더 0700/파일 0600으로 생성한다. Windows는 서비스 계정과 관리자만 읽도록 **부모 폴더 ACL을 운영자가 설정**해야 한다. 기존 파일 권한이나 Windows ACL을 Node mode만으로 보장하지 않는다. journal은 fsync 후 rename으로 교체하며 파일 잠금은 배타적 `wx`다. 전원 차단·파일시스템·네트워크 볼륨까지 완전한 영속성을 보장하는 분산 트랜잭션은 아니다. journal 용량은 최대 10000개 job/revision이며 용량 도달 시 수동 보존/정리가 필요하다.

## 머신 HTTP 계약

두 요청 모두 `Authorization: Bearer <NacDevice token>`, `Content-Type: application/json`이다. 쿠키·관리자 세션을 사용하지 않는다.

- `POST /api/slot-execution/claim`, body `{}`.
- 응답은 `{job:null}` 또는 `{job:{id,campaignId,state:'CLAIMED',revision,notBefore,expiresAt,leaseExpiresAt,...,campaign:{id,keyword,slotCount,startDate,endDate}},leaseToken}`.
- job.id는 문자열, campaignId/campaign.id는 양의 정수, revision은 1 이상 정수, 날짜 경계는 서버가 정한 ISO 시각이다. campaign의 startDate/endDate는 YYYY-MM-DD다. leaseToken은 43자 base64url이다.
- `POST /api/slot-execution/report`, body `{jobId,revision,leaseToken,event,message?}`. event는 `STARTED | FINISHED | FAILED`다. SDK message는 고정 코드만 사용한다.
- 응답 `{job:{id,revision,state,...},idempotent:boolean}`을 같은 claim 식별자와 대조한다. STARTED는 RUNNING, FINISHED는 SUCCEEDED/CANCELLED/EXPIRED, FAILED는 FAILED/EXPIRED 응답만 인정한다. FINISHED callback 수신이 무조건 SUCCEEDED라는 의미는 아니다.

claim revision은 해당 lease 수명 동안 고정된다. 서버는 **현재 마지막 event의 동일 재전송**만 멱등 허용한다. SDK는 event를 순차적으로 journal에 먼저 기록하고 정확히 같은 body만 재시도한다. 앞선 STARTED 응답이 미확인 상태이면 새 FINISHED/FAILED로 앞질러 보내지 않는다. claim 응답이 유실되면 추측해 실행하지 않는다. 다음 poll은 QUEUED 조회일 뿐 이미 CLAIMED/RUNNING 작업을 재인계하거나 재실행하지 않는다.

## 실제 외부 엔진 adapter 프로토콜

executor는 shell 없는 단일 소유 자식 프로세스다. 시작할 때 stdin에 다음 구조의 **단 한 줄**을 쓰고 닫는다. 서버에 있던 임의 추가 필드는 제거하며 장치 토큰과 leaseToken은 전달하지 않는다.

```json
{"schemaVersion":1,"job":{"id":"job-id","campaignId":7,"revision":2,"notBefore":"2026-11-02T00:00:00.000Z","expiresAt":"2026-11-03T15:00:00.000Z","leaseExpiresAt":"2026-11-02T00:05:00.000Z","campaign":{"id":7,"keyword":"캠페인 키워드","slotCount":3,"startDate":"2026-11-02","endDate":"2026-11-03"}}}
```

환경은 PATH/Path/PATHEXT/SystemRoot/WINDIR/HOME/USERPROFILE/TEMP/TMP/LANG/LC_ALL만 상속한다. SLOT_* 및 임의 부모 secret은 상속하지 않는다. executor 별도 설정은 자체 서비스 계정 비밀 저장소/설정 파일 등으로 준비한다. argv에 runner 토큰을 넣어서는 안 된다.

stdout은 해당 claim의 소유 프로세스가 발행하는 JSONL 전용이다. 모든 줄 끝에 개행이 필요하다. stderr는 drain하지만 사용자 로그로 재출력하지 않는다. 실 엔진이 실제 시작된 뒤만 첫 줄을 출력하고, 실제 엔진 작업을 끝낸 뒤 두 번째 줄을 출력한다.

```json
{"type":"started","campaignId":7}
{"type":"finished","campaignId":7}
```

- 같은 자식의 exact campaignId만 인정한다. 다른 캠페인, 중복·역순 event, 잘못된 JSON, 개행 미완성은 실패다. 한 줄 16KiB, stdout+stderr 총합 1MiB 초과는 종료한다.
- claim 수신, spawn, exit 0만으로 STARTED나 성공을 만들지 않는다. 유효 started/finished 둘 다 있어야 하고, 프로세스 close에서 exit 0을 확인해야 FINISHED를 보낸다. started만 출력 후 exit 0도 FAILED다.
- adapter는 작업을 외부 백그라운드로 분리하지 말고 실제 엔진 전체 수명 동안 살아 있어야 한다. 자체 서버/RPC 엔진이면 실제 시작·완료·중지 확인을 adapter가 구현해야 한다. 이 SDK는 임의 JSON의 진실성이나 외부 서비스 정지를 독립 증명하지 않는다. OS 자식 종료 증거와 실제 네이버 결과는 서로 다르다.
- `slotCount`는 사업 슬롯 수다. 타수·daily_target·계정 수·워커 수와의 변환 계약이 없다. 자동 환산, 임의 keyword 실행, GUI ACK를 execution으로 오인하는 연결은 구현하지 않았다. 실제 NAC용 adapter와 해당 변환/결과 증거 계약이 별도로 확정되어야 실 엔진 배포가 된다.

## 마감, 중단, 복구

- `notBefore` 전에는 spawn하지 않는다. STARTED는 leaseExpiresAt와 expiresAt 이전이어야 한다. 실제 시작 이후 lease 갱신은 없으며 전체 작업 마감은 expiresAt다.
- 미시작 lease 만료 또는 전체 마감 도달 시 소유 자식을 종료한다. 종료 요청 자체는 종료 증거가 아니다. close/exit를 실제 관찰한 뒤에만 FAILED를 기록·보고한다. 서버는 만료 보고를 EXPIRED로 보존하고 genuine finishedAt을 채운다. 성공으로 바꾸지 않는다.
- Ctrl+C(SIGINT), SIGTERM은 polling을 멈추고 소유 자식을 종료한 뒤 같은 경로로 FAILED를 보고한다. 종료되기 전 callback을 보내지 않는다. POSIX는 소유 process group에 SIGTERM, grace 후 SIGKILL을 보낸다. Windows는 POSIX식 graceful signal이 없어 taskkill /T /F로 소유 tree를 종료하고, 실행 실패 시 direct child kill을 시도한다. adapter는 분리된 자식/외부 엔진을 방치하지 않아야 한다. OS가 종료를 확인하지 못하면 callback을 조작하지 않고 계속 대기한다.
- 실행 예약을 **spawn 이전** journal에 남긴다. 같은 job/revision은 프로세스 재시작 뒤에도 자동 재실행하지 않는다.
- callback이 유실되면 동일 event만 재전송한다. 재시도 소진 시 멈추고 journal을 보존한다. 재시작 시 이미 journal에 존재하는 pending callback만 replay한다. `exited:true`와 terminal event가 있으면 callback 완료 후 polling을 재개할 수 있다.
- crash로 `exited:false`가 남으면 STARTED 유실 여부와 관계없이 실행 복구를 자동 추측하지 않는다. 예기치 않은 종료로 남은 `.lock`도 자동 삭제하지 않는다. 운영자가 원래 프로세스·하위 엔진·서버 상태를 실제 확인하고 중지 여부를 해결해야 한다. journal 삭제를 재시도 버튼으로 사용하지 않는다. 이 SDK에는 강제 재실행 플래그가 없다.
- 기기별 journal 경로를 고정하고 공유하지 않는다. 서로 다른 journal로 같은 장치 runner를 여러 개 띄우는 운영은 피한다. 서버는 claim을 원자적으로 할당하지만 여러 작업의 병렬 실행 정책을 이 SDK가 만들지는 않는다.

## 검증 실행

```powershell
Set-Location C:\Users\PHS\workspaces\naver_autocomplete\web
node --test scripts/slot-runner.test.mjs
```

테스트는 로컬 fake HTTP와 실제 로컬 Node 자식 fixture의 전송·수명주기 검증이다. 자격증명 격리, 시작/완료 순서, exit 0 무증거 실패, 마감·lease·중단, callback 응답 유실의 동일 payload retry, backoff, 모호한 crash 복구 금지, 중복 claim 금지, 배타 lock을 확인한다. 테스트 키워드/슬롯은 fixture 입력일 뿐 사용자 실행값이 아니다. 네이버 호출, 실제 엔진, 운영 토큰·배포 서버·DB·build는 사용하지 않는다.

SDK로 가져오려면 `loadConfig`, `normalizeClaim`, `SlotRunner`를 import한다. `new SlotRunner(config).run()`이 상주 루프이고 `stop()`이 질서 있는 종료다. 테스트 전용 `run({maxPolls:n})`은 poll 횟수만 제한하며 성공을 합성하지 않는다. 이 문서의 명령은 외부 adapter가 준비된 이후 자체 서버 연결용이다.
