# 시트 → 네이버 자동완성 연결

기존 시트 미러를 보존하며, 명시적으로 `autocompleteEnabled=true`인 연결만 실제 자동완성 슬롯으로 게시한다. 이번 대상은 `syub`(ID 12)의 `magma` 연결 `cmwbwkn8s00003ovpjkpbl0di`다. 다른 연결은 기본적으로 미러 전용이다.

- A 코드와 연결 ID가 원본 정체성이다. B 아이디는 소유권에 사용하지 않는다.
- C 검색어, D 키워드, I 시작일, J 종료일을 전달한다. 신규 행 기본 슬롯 수는 1이며 사이트에서 수정한 슬롯 수는 재동기화 시 보존한다.
- `SheetImportRow.campaignId`와 유일 인덱스로 같은 원본을 중복 등록하지 않는다. `campaignSourceHash`는 마지막 반영한 네 필드를 구별한다.
- 원본 네 필드가 변하지 않았다면 사이트에서 조정한 설정을 덮어쓰지 않는다. 원본과 사이트 설정이 양쪽에서 변경되면 충돌로 표시하고 기존 슬롯을 유지한다. 원본만 변경되면 아직 한 번도 실행 인계되지 않은 시작대기 슬롯에만 반영한다. 키워드 변경은 관측값 초기화와 binding revision 증가를 함께 수행한다.
- 이미 인계·실행·종료·삭제된 슬롯은 다시 만들거나 실행 계약을 변경하지 않는다. 원본 변경 충돌은 행의 `campaignLinkError`로 표시한다.
- 원본에서 사라진 행은 기존 슬롯과 연결을 유지하고 경고만 표시한다. 삭제나 취소를 자동으로 수행하지 않는다.
- 과거 날짜는 그대로 가져오며 종료된 일정은 `COMPLETED`/`EXPIRED`로 보관한다. 실행 실적은 만들지 않는다.
- 신규 유효 일정은 표준 슬롯처럼 `SCHEDULED`/`QUEUED`로 등록되며 연결된 실행기가 예약 시점에 가져갈 수 있다. 이 기능은 실행기 설정·장치 실행 허용·프로세스 시작을 변경하지 않는다.
- 기존 10분 예약 worker와 수동 시트 동기화가 같은 트랜잭션 안에서 미러와 연결을 반영한다. 화면 진입은 쓰기를 발생시키지 않는다.
- 슬롯 정산 미리보기에는 다른 자동완성 슬롯과 동일하게 포함된다. 실제 결제나 청구 발행은 하지 않는다.

## 운영 활성화

새 migration을 적용하고 새 릴리스의 worker 및 웹을 배포한 뒤 다음을 실행한다. 스크립트는 고정 문서·탭·소유자·100개 원본행을 검증하고 연결을 활성화하며, 같은 스크립트를 재실행해도 중복 생성하지 않는다.

```powershell
node node_modules/tsx/dist/cli.mjs scripts/enable-syub-sheet-autocomplete.ts C:\Users\PHS\workspaces\naver_autocomplete
```

예약 작업의 private config `release`와 `run.vbs`도 새 릴리스를 참조해야 한다. 웹 supervisor는 새 릴리스의 경로와 BUILD_ID를 참조한다. 기존 실행기·PostgreSQL·controller·tunnel은 재시작하지 않는다.
