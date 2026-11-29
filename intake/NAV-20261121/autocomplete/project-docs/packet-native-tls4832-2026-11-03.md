# Native TLS 4832 완료 기록 (2026-11-03)

## 구현 및 실제 확인
- 새 LONG 옵션 `TLS_SERVER_PADDING_REQUEST=1042`: 기본 `-1`은 비활성, `0..65535`는 활성.
- BoringSSL setter, TLS 연결 설정 clone/match 및 세션 캐시 namespace에 반영.
- 전송 기반은 **chrome152 + custom native overlay**다. Chrome155 네이티브 preset으로 이름을 바꾸지 않았다.
- wrapper `curl_cffi 0.17.0`, custom `curl-impersonate 2.3.1-nac-tls4832-r1`.
- 새 환경 `.venv-packet-155`; 기존 `.venv-packet-017` DLL 및 실행 중 GUI는 유지.
- DLL SHA256: `e3d6f9e837ed0dc0d355cf00c313416fa1348a93592799716bf88687dd5b9b9d`.

## 로컬 실송신 비교
- 실제 hambrowser Android web-persona Chrome155/Android16/SM-A256N 기준. 물리 Android 기기는 아니다.
- browser 2회, packet 2회. TLS 연결은 각각 2개/4개.
- TLS 10개 정규화 항목 10/10, H2 settings/window/초기 frame, 공개 헤더 값·HPACK 수신 헤더 순서·pseudo 순서 일치.
- H2 stream weight: 자동완성 147 / navigation 256, 각 2회 일치.
- extension4832: 양쪽 모든 정상 연결에서 payload 2바이트, num_bytes=0.
- 별도 실제 loopback 음성대조 1회에서 옵션 -1 적용 시 4832 없음.
- 제어된 로컬 수신기/fixture 어댑터를 사용한 실제 송신 검사이며 Naver 종단 실행이 아니다.
- 쿠키 값은 서로 다른 새 synthetic session이라 동등성 비교하지 않았다.
- 전체 TLS payload·HPACK 바이트·연결 재사용·물리 기기·동일 운영 회선의 전체 동등성은 주장하지 않는다.
- 로컬 wire 측정 단계의 외부 요청/실계정/로그인 제출/검색 0. 이후 익명 NCPT 서버 검증은 아래 별도 범위로 기록한다.

## 회귀 및 실행 게이트
- `7076 passed, 7 skipped, 1 warning, 288 subtests passed in 183.50s (0:03:03)`
- 패킷 Python 소스 29개: 전체 회귀 전후 SHA256 동일.
- `패킷GUI_실행.bat`는 ready 마커가 있을 때 새 환경을 우선하며, DLL/프로필/증거/소스 hash를 확인한다.
- 이미 존재하는 새 ready 마커가 잘못되면 legacy로 조용히 우회하지 않고 실패한다.
- `--check`는 GUI·계정·네트워크를 시작하지 않는다.
- 엔진 build ID/DLL hash를 상태 namespace에 포함하여 기존 쿠키·인증 proof와 분리한다.
- 원본 public_header_profile.json의 native 비교 필드는 패치 전 chrome152 기준 증거라 보존했다. 현재 효과는 이 별도 attestation에 결속된다.

## NCPT 서버 수락 및 남은 검증
- Python 생성 NCPT 본문: 실제 token HTTP200, accessLog HTTP200, HMAC 일치 확인. GET3/tokenPOST1/loggerPOST1, 실계정·로그인 제출·검색 0. 토큰·암호문·쿠키 값 저장 없음.
- 실계정 로그인·쿠키 재사용·검색 종단은 별도 결과로 확인해야 한다.
- 로컬 wire 측정과 익명 NCPT 요청의 카운터·검증 범위를 섞지 않는다.

증거: `../data/packet_http/audits/2026-11-03_native_tls4832/`
