# 패킷 작업 잔여 확인 (2026-11-03, 후속 갱신)

## 확인됨
- 엔진: chrome152 + custom native overlay. DLL SHA e3d6f9e837ed0dc0d355cf00c313416fa1348a93592799716bf88687dd5b9b9d, 옵션 1042, TLS4832 payload 2바이트/num_bytes=0.
- Android web-persona Chrome155와 선택한 로컬 TLS 10개 항목/H2/공개 헤더 값·순서 2회 일치. -1 음성대조에서 4832 없음. 물리 Android가 아님.
- 최신 전체 작업 트리 회귀: **7076 passed, 7 skipped, 288 subtests passed, 1 warning, 0 failed**. 후속 native ready는 이 결과와 코어 파일 해시에 결합한다.
- production Python 익명 발급: **token POST 1, access-log POST 1, HTTP 200/HMAC 일치**, 실계정 자격증명 제출·검색 0. 공식 SDK 익명 발급과 별도 증거다. 토큰·ciphertext·쿠키 값은 저장하지 않았다.
- curl_cffi 0.17 CONNECT_TO ABI/공식 서비스 SOCKS5h 원격 DNS 라우팅 수정. TLS 검증 유지. 프록시가 푼 최종 IP의 로컬 pin/로컬 DNS 일치는 증명하지 않는다.
- 제출 전 읽기 실패와 자격증명 결과 불명을 분리하고, 초기 정상 로그인 폼의 nv_stat=20 호환성을 수정했다. SDK 준비 실패는 실제 계정 CAPTCHA로 표시하지 않는다.
- 원장 대조 후 사용자 명시 승인을 받아 최초 읽기 실패 중단만 조건부 CAS 해소했다. 원래 validation/history와 승인 감사 기록을 보존했다. 비밀번호·쿠키·타수는 바꾸지 않았다.

## [blocked] 실제 계정 로그인·검색·쿠키 재사용
- 별도 실제 Tk GUI에서 저장 계정 1개·worker 슬롯 1개·저장 키워드 1개를 선택했다. busy 슬롯을 건드리지 않고 기존의 비점유 저장 슬롯을 사용했다. 설정 덮어쓰기·임의 계정/키워드/타수·계정 fallback 없음.
- 최신 GUI는 로그인 문서/동적 키/SDK resource 2의 **owned GET 응답 네 번**까지 진행했다. SDK 두 응답의 상태 코드는 이 실행의 기존 계측에 따로 남지 않았다.
- 같은 저장 SOCKS5h 슬롯의 별도 익명 SDK 진단에서는 문서/loader/main 모두 HTTP 200이고 메인 SDK SHA는 일치했으나 bootstrap 고정 projection이 불일치했다. GUI는 자격증명 제출 전에 중단했다. 고정 검증을 완화하거나 SDK 에러 토큰/브라우저 fallback을 추가하지 않았다.
- **자격증명 POST 0, 검색 시작/완료 0, 쿠키 재사용 확정 0.** 정상 계정 승격·검색 완료를 주장하지 않는다.
- 상세 범위: packet-gui-live-status-2026-11-03.md. native ready/익명 발급 성공은 이 종단 결과를 대신하지 않는다.

## 배포·추가 환경
- requirements-packet.txt와 설치 스크립트는 curl_cffi 0.17 + 전용 DLL 기준으로 정렬했다. wheel 17개와 공개 payload 7개만 넣은 오프라인 설치를 data 없는 복사 소스/새 venv에서 검증했다.
- 앱 소스·공식 Python 3.12.10 설치 파일·runtime을 한 폴더 키트로 묶는다. 다른 PC에서는 Setup-PacketGUI.ps1을 명시적으로 실행해야 하며, 원래 PC의 계정·쿠키·.env·private runtime data는 이동하지 않는다. 최종 번들/해시/설치 증거는 packet-portable-install.md를 따른다.
- **[blocked] 실제 새 PC/물리 Android/동일 운영 회선 종단 비교.** 현 PC의 격리 설치는 새 PC 검증이 아니다. 로컬 ADB 명령은 발견되지 않았다. 전체 TLS payload/HPACK 바이트/연결 재사용 동등성도 미검증이다.

## 저장·커밋 경계
- 소스·오프라인 회귀·설치 도구·안전 요약만 선별한다. venv/DLL/toolchain/캐시/계정 DB/쿠키/토큰/원래 .env/private operator report는 Git에 넣지 않는다.
- 웹/slot/다른 프로젝트 변경과 index/HEAD 변경을 조율하며 섞지 않는다. 소스 커밋과 원격 푸시/배포 릴리스는 구분한다.
- 앞선 fe0ae35 커밋의 격리 packet 회귀 1151 pass/3 skip/177 subtests는 그 시점의 증거다. 최신 전체 회귀나 실제 새 PC/계정 종단 증거로 바꾸어 부르지 않는다.
