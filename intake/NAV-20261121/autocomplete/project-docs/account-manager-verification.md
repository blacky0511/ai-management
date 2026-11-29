> 이 문서는 초기 모의 검증 기록이다. 현재 후속 실환경 결과는 [실측 기록](account-manager-live-verification.md)을 참조한다.

# 계정 관리자 검증 기록

검증일: 2026-10-27 (Asia/Seoul). 기준 커밋: `19f9bd85d1fc23e811440d39401df8c76ab48d9c`.

## 최종 회귀 결과

- **1205 passed in 23.79s**, 실패 0개.
- Python 3.12, `-E -B -X utf8`, pytest 외부 plugin 자동 로드 비활성화.
- 기존 회귀와 신규 저장소·메일·등록 제공자·복구 상태 머신·후보 journal·프로필·소유권·워커·UI·CLI 테스트를 함께 실행했다.
- `git diff --check` 통과.
- 변경 파일 검사에서 DB/원본 계정 파일/사용자 실제 메일 연결정보/실제 Gmail 주소/인식 가능한 키 패턴 포함 0건. 이 검사는 모든 종류의 비밀을 수학적으로 보장하는 검사가 아니며, 변경 경로 검토와 함께 수행했다.

재현 명령 (프로젝트 소스 폴더에서):

```powershell
$env:PYTEST_DISABLE_PLUGIN_AUTOLOAD='1'
python -E -B -X utf8 -m pytest tests -q -p no:cacheprovider
python -E -B -X utf8 -m nac accounts --help
```

실제 `accounts list/import/queue/maintain`을 사용자 계정 대상으로 실행하지 않았다. `--help`만 로컬에서 확인했다.

## 주요 회귀 항목

- DPAPI 기본 저장, 가짜 cipher를 주입한 임시 DB 검증, 비밀값의 공개 API 차단, WAL에 평문 비밀이 남지 않는지 확인.
- 임대 만료·교체·HOLD·계정/프로필/포트/출구 IP 중복과 교차 저장소 경합 차단.
- 1,005개 공개 계정 풀과 인덱스 사용, 최초 계정에 편중되지 않는 미사용 우선/LRU 배정. 시계 반복·역행에서도 이력 ID로 순서를 보장.
- 과거·중복·모호한 메일 거부, 시각/수신자/발신자/UID 매칭, 여러 SQLite 연결·인스턴스 간 단일 코드 소비.
- 이메일 발송 응답을 발송 완료로 간주하지 않음. 마지막 등록 주소·인증 상태를 재조회해야 완료.
- 후보 비밀번호는 변경 전 암호화·영속화, 정확한 fresh-login 증명 후 원자적으로 확정. 결과 불명확 시 reset을 다시 제출하지 않음.
- account/profile/generation을 묶은 소유권 envelope. 다른 계정 임대·쿠키 이식·위조 proof·검증 후 generation 변경을 거부.
- caller가 전달한 자격 증명/쿠키 대신 임대의 canonical 계정을 재조회. live context 소유권과 잠금 직렬화.
- 검색 제출 경계에서 토큰 계보를 캡처하므로 뒤에 외부 기사에 방문해도 검증 가능. 인증 연속성 실패는 완료 건수에서 제외.
- 현재 native 인증 쿠키를 오래된 DB 쿠키로 덮어쓰지 않음. 이메일 작업 실패에도 새로 인증된 세션 증거는 보존.
- HTTP는 native Chrome fetch로 전송. 실제 응답 이벤트 없는 오류를 로그아웃으로 추정하지 않으며 redirect를 따라가지 않음. 정상 다중 Set-Cookie/Vary/CSP는 허용하고 모호한 Location은 거부.
- 고정 프로필은 stop만 수행하고 삭제/재생성하지 않음. 종료 미확인·하트비트 실패는 HOLD. 유지보수 완료 직후 종료 확인이 실패하면 성공으로 남기지 않음.
- 검색 없는 관리 작업, 명시적 시작/중단, 유한 큐, 워커별 슬롯, UI 스레드 분리, 콜백/요약 비밀값 제거.
- Excel 비밀번호 공백 보존·빈 값 제외·파일 닫기·기존 계정 저장소의 모듈 수준 의존 제거.

## 실제로 증명하지 않은 항목

모의 provider/IMAP/page/backend와 임시 DB를 사용했다. 테스트 통과를 실제 네이버/Gmail/native 브라우저 작업 완료로 표현하면 안 된다.

- 실제 계정 로그인, 실제 Gmail 연결/수신, 이메일 발송·등록·비밀번호 변경·보호 해제: **실행하지 않음**.
- 실제 native Chrome 다중 실행, kernel fingerprint 유지, XProxy 변경, 브라우저 출구 IP 격리: **실환경 미검증**.
- native CDP `Fetch.continueResponse` 지원: **실환경 미검증**, 미지원 시 실패 처리.
- **[blocked] native 자동 복구 어댑터 미완료.** 현재 실제 실행은 `manual_required` / `recovery_unavailable`로 보류한다. 상태 머신·후보 journal의 모의 성공을 실제 자동 복구 성공으로 보고하지 않는다.
- 실제 보호 화면/폼 계약과 정상 계정 1개의 승인된 검색 없는 검증이 다음 단계다. 실설정과 비밀은 로컬 관리 창에서만 입력한다.

세부 계약과 운영 제한은 [구현 계약](account-manager-implementation.md)을 참조한다.


## 최종 후속 검증 (2026-10-28)

전체 회귀 1642 passed in 35.10s. 실제 정상 계정 1개의 등록/수신/인증·고정 세션 재사용과 두 native 브라우저/프록시/쿠키 저장소 격리를 별도로 확인했다. 실제 대량생성 제한 계정은 자동 제외했다. 일반 보호/스팸/비정상 native 복구는 여전히 [blocked]다. 초기 모의 결과와 실제 운영자 재검증을 포함한 범위는 [후속 실측 기록](account-manager-live-verification.md)에 구분해 기록했다.
