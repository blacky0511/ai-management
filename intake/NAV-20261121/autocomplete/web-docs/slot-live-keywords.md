# 실행 중 슬롯 키워드 변경

## 화면
- 미인계 시작대기 슬롯은 기존처럼 일정·수량·키워드를 수정한다.
- 인계된 슬롯은 검색 키워드와 전체 키워드만 수정한다. 일정·수량과 목표는 그대로 유지한다.
- 저장 후 `키워드 저장됨 · 적용 대기`를 표시한다. 실행기의 정리·영수증 인계가 확인돼야 `키워드 적용 확인`으로 바뀐다.
- 실행기가 변경을 감지하기 전 또는 이미 시작된 검색은 이전 키워드일 수 있다. 전환이 확인된 뒤 재개되는 검색부터 최신 저장 쌍을 사용한다.
- 타수는 슬롯 전체 누적이다. 변경 전 완료량을 지우거나 새 키워드의 실적으로 바꾸지 않는다. 당일 목표를 이미 채웠으면 추가 작업을 만들지 않는다.
- 수정 중 작업이 인계되면 창을 다시 열도록 안내한다. 전체 편집 요청을 키워드 수정으로 몰래 바꾸지 않는다.

## 실행 계약
1. 키워드 전용 PATCH는 `UPDATE_KEYWORDS`, 두 키워드, `expectedBindingRevision`만 받는다. 최신 권한·일정·버전을 잠금 안에서 확인한다.
2. Campaign binding revision은 원하는 키워드 버전이다. 실행기의 고정 버전과 달라지면 소유권을 인증한 control poll이 협력 정리를 요청한다. A→B→A도 새 버전으로 처리한다.
3. 경계 요청은 일반 취소와 다르다. 새 시도를 막되 이미 dispatch에 들어간 검색의 증빙·정리는 마무리한다. 준비·활성화·봉인 경계도 같은 수명 잠금으로 보호한다.
4. 모든 작업자·브라우저·lease가 정리되고 reserved/held가 0일 때만 terminal seal을 만든다. 실행기는 마지막 빈 페이지까지 기존 영수증을 배출한다.
5. Node는 기존 영수증의 서버 수신을 확인하고 보고 생성을 동결한 뒤 최종 handoff ACK를 보낸다. 서버는 HMAC·소유권·영수증 집합을 검증한다.
6. 서버는 최신 저장 쌍을 설치하고 lease revision을 교체한다. 기존 일별·전체 완료량을 보존하며 다음 claim은 당일 잔여량만 받는다.
7. ACK는 immutable `SlotKeywordSwitch`에 남는다. 응답 유실 후 동일 ACK는 다른 claim 이후에도 같은 결과로 재전송된다. 과거 영수증의 버전·키워드는 바꾸지 않는다.

중지·삭제·만료가 전환보다 우선한다. 불확실한 전송이나 held 예약, 미확인 정리를 자동으로 새 작업으로 바꾸지 않는다. 실행 게이트와 GUI 소유권은 이 기능이 변경하지 않는다.

## 배포 호환
가산 마이그레이션: `20261105130000_slot_live_keywords`.
웹·Node·Python sidecar를 함께 갱신한다. Python의 실제 preflight `keyword_update_protocol:1`과 서버 claim의 `keywordUpdateCapable:true`가 모두 확인된 lease만 실행 중 변경을 지원한다. 오래된 lease는 저장 성공으로 속이지 않고 수정 제한을 반환한다. 디스크 파일 변경만으로 이미 실행 중인 Python 서비스가 갱신되지는 않는다. GUI를 종료하거나 소유권을 우회하지 않고, 소유 작업의 정리가 확인된 서비스만 별도로 교체한다.

## 회귀
```powershell
node --test scripts/slot-runner.test.mjs
node node_modules/tsx/dist/cli.mjs --test src/lib/slot-live-keywords.test.ts src/lib/slot-live-keywords.integration.test.ts
```

통합 회귀는 실제 서버 핸들러·Prisma/PGlite·Node 실행기를 연결하며, child·브라우저 응답은 독립 fixture다. 네이버 실제 검색 완료나 운영 타수를 입증하는 자료와 구분한다.
