# 실제 GUI 검증 상태, 2026-11-03

## 확인됨
- 기존 GUI를 종료·재시작하지 않고 별도의 실제 Tk GUI로 저장 계정 1개, 기존 worker 슬롯 1개, 저장 키워드 1개를 선택했다. 원래 worker/키워드/환경 설정은 덮어쓰지 않았다.
- 최초 저장 슬롯은 busy여서 사용하지 않았고, 다른 기존 저장 슬롯의 충돌 없음 상태를 확인했다. 임의 슬롯·계정·키워드나 타수는 만들지 않았다.
- `curl_cffi 0.17` CONNECT_TO 형식과 공식 서비스 SOCKS5h hostname routing을 수정했다. TLS 인증서 검증을 유지하며 최종 IP는 프록시의 원격 DNS를 신뢰한다.
- 제출 전 GET 실패를 자격증명 결과 불명으로 분류하던 결함을 수정했다. 비밀번호 제출 이후와 기존 unknown은 계속 fence된다.
- 원장은 최초 validation/history 1건뿐이고 예약·영수증·쿠키·미완료 mutation이 없었다. 사용자에게 설명한 후 명시적 **해소 후 재검증** 승인을 받아 그 중단만 CAS로 해소했다. 원래 이력과 승인 해소 감사 기록은 보존했으며 비밀번호·쿠키·타수는 변경하지 않았다.
- 현재 익명 기본 로그인 폼의 `nv_stat=20`을 결과 불명으로 오인하던 분류를 수정했다. 초기 GET의 엄격한 정상 폼 스키마에서만 적용하며 POST `20`은 계속 미검증/unknown으로 처리한다.
- 최신 실제 GUI는 로그인 문서 1, 동적 키 1, SDK resource 2의 **owned GET 응답 네 번**까지 진행했다. 이 실행의 기존 계측은 SDK 두 응답의 상태 코드를 따로 기록하지 않았다. 같은 저장 슬롯의 별도 익명 SDK 진단에서는 문서/loader/main 세 응답 모두 HTTP 200, 메인 SDK SHA 일치, bootstrap 고정 projection 불일치를 확인했다.
- runtime/SDK 준비 실패를 실제 계정 CAPTCHA로 표시하던 분류를 `unverified`로 바로잡았다. 실제 서버 CAPTCHA 판정은 유지한다. 다음 실행의 안전 보고서는 원래 auth machine reason과 purpose별 HTTP 상태도 남기되 값·본문·URL·비밀번호·토큰은 남기지 않는다.

## [blocked] 실제 로그인·검색·쿠키 재사용
저장 SOCKS5h 회선의 bootstrap 고정 projection이 불일치해 **자격증명 POST 이전**에 중단했다. 고정 SDK 검증은 유지했다. 새 typed projection, SDK 에러 토큰, 브라우저 fallback으로 대체하는 코드는 반영하지 않았다.

- 실제 계정 자격증명 POST: **0**
- 검색 시작/본검색 완료/쿠키 재사용 확정: **0**
- 자동 네트워크 재시도/계정 fallback/비밀번호 recovery: **0**
- 실제 CAPTCHA가 확인됐다는 주장은 하지 않는다. 앞선 `captcha` 표시는 SDK 준비 실패의 분류 문제였다.

정상 코드가 SDK 고정 검증을 통과하는 환경에서, 같은 제한된 계정·슬롯·키워드로 별도 종단 확인이 필요하다. 설치 gate는 이 종단 결과를 대신하지 않는다.

## 다른 증거와 구분
직결의 익명 production Python NCPT 발급은 token POST 1회와 access-log POST 1회가 HTTP 200이고 HMAC 일치했다. 계정·자격증명 제출·검색을 포함하지 않았다. 로컬 TLS 10개 항목/H2/헤더 wire 일치는 소프트웨어 전송 검증이며 물리 Android·전체 TLS parity·동일 운영 회선의 계정 종단 검증이 아니다.

private GUI 보고서·선택 계정 ID·원장·operator 승인 감사 데이터·쿠키·환경 파일은 배포 번들에 넣지 않는다.
