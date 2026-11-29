# 독립 패킷 Chrome 152 Windows 기준

## 현재 반영 상태

- 패킷 기본 공개 프로필을 **Windows x64 Chrome for Testing 152.0.7977.82** 기준으로 전환했다. 축약 UA는 Chrome/152.0.0.0이며 실제 CH full-version-list는 152.0.7977.82다.
- 기준 실행 파일 SHA256: `ea36dd818a90176f1a70616f0363d9be527229389a6c073a0b1688b9e73f67e9`.
- 공식 CFT 포터블 아카이브에서 확보한 실행 파일이다. Authenticode 판정은 **NotSigned**였으며 서명 검증 성공으로 기록하지 않았다. 관측 브랜드는 Chromium/GREASE 두 항목이다. 일반 Google Chrome 정품 브랜딩이나 물리 Android로 간주하지 않는다.
- 공개 프로필 fingerprint: `8bee730a20397593cb3e400bc17b5c753b4c949ac990a86c5d16a9ac6c0d7b5c`.
- 헤더·wire 정책 근거 파일 SHA256: `12b1e2896fa87498a757a1c60841d83c9aa3142553392e4645aa760de57c9e9b`.
- 이전 Chrome155 Android web-persona 근거를 152로 개명하지 않았다. 이전 공개 프로필과 ready marker는 `data/packet_http/profiles/previous_android155_*`에 별도로 보존했다. 이전 SDK 측정 자산도 그대로다.

## 실제 측정과 반영

별도 빈 CFT 사용자 디렉터리와 loopback CONNECT/TLS 수신기를 사용했다. 수신기는 승인된 fixture authority만 수락하고 upstream 연결을 만들지 않는다. 실계정·SDK·자격증명·검색 서비스 origin 요청은 0회다. 기존 GUI·프로필·브라우저 설치를 사용하거나 재시작하지 않았다.

**기본 chrome152 프리셋만으로는 일치하지 않았다.** 실제 CFT152에 있는 TLS 확장 4832가 native 기본값 -1에서는 없었고, 51764 trust_anchors 길이도 native 186 / CFT 206이었다. 공개 헤더 값은 같아도 기본 native 헤더 순서는 달랐다.

이를 실제 CFT152 측정으로부터 반영했다.

- native 기반: curl_cffi 0.17.0, chrome152.
- 기존 검증 DLL: `curl-impersonate-2.3.1-nac-tls4832-r1`, SHA256 `e3d6f9e837ed0dc0d355cf00c313416fa1348a93592799716bf88687dd5b9b9d`.
- 4832 `server_certificate_request`의 uint16 값은 실측 **0**이다. native 옵션 1042=0을 사용한다. 152라고 overlay를 무조건 끄지 않는다.
- 51764는 실측한 **공개 CA relative OID 32개**를 `TLS_TRUST_ANCHORS`로 설정한다. CA 검증을 끄거나 시스템 신뢰 저장소를 변경하는 옵션이 아니다.
- receiver-decoded HPACK 헤더 순서를 요청별 `HTTPHEADER_ORDER`로 적용한다. stream weight는 autocomplete 147 / navigation 256이다.
- Android155와 Windows152 정책은 각각 별도 고정 source hash를 사용한다. 관측 정책을 임의 수정하고 record hash만 다시 계산해도 검증이 거절된다.

## 최종 검증 결과

`data/packet_http/audits/2026-11-03_chrome152_packet_http_session_final/`:

- **실제 PacketHttpSession -> sync fixture adapter -> curl_cffi -> loopback TLS/H2** 경로를 사용했다. 실제 receiver wire를 비교했지만 receipt의 execution_source는 명확히 **fixture**다. 실서비스 실행으로 간주하지 않는다.
- native 옵션·공개 헤더·순서·가중치는 고정 앱 프로필에서 나왔다. 비교 직전에 캡처 결과를 해당 옵션에 다시 주입하지 않았다. 생성자에서 1042=0 및 OID 32개가 실제 전달된 것도 확인했다.
- CFT 2회 / packet 2회, autocomplete·navigation 각각 2표본.
- 정규화 TLS **14개 항목 일치**: record legacy version, ClientHello legacy version, cipher suites, non-GREASE extension set, groups, signature algorithms, supported versions, key-share group/length, ALPN, certificate compression IDs, ALPS protocol names, 추가 확장 type/length, trust-anchor OID 집합, 4832 uint16 값.
- H2 SETTINGS·connection WINDOW_UPDATE·최초 프레임 종류 일치.
- 두 요청의 관측 공개 헤더 값·전체 헤더 이름 순서·pseudo-header 순서·가중치 일치. 고정 로컬 fixture cookie의 이름·존재도 일치했다.
- 격리 CFT 종료, 수신기 종료, 임시 프로필 및 TLS 키 제거 확인.
- 최종 전체 회귀 **7,374 passed, 7 skipped, 1 warning, 288 subtests passed**, 실패 0. warning은 기존 oversize-abort 회귀의 curl write-size 경고다.
- 읽기 전용 native 게이트가 실제 활성 프로필을 **152.0.7977.82 / chrome152**로 확인했다. `패킷GUI_실행.bat --check`는 GUI 실행 없이 같은 게이트를 검사한다.

## 아직 같다고 하지 않는 부분

- **연결 풀 기하가 다르다:** CFT 2연결, packet 4연결이었다. 연결 coalescing/reuse까지 동등하지 않다.
- HPACK 인코딩 바이트, TLS의 미해석 payload 전체, 무작위 값·extension 순열의 분포, PSK/resumption/0-RTT, QUIC/H3, 실제 사이트·프록시·DNS/TCP/IP 협상은 전체 동등성으로 입증하지 않았다.
- Cookie 실제값과 Referer의 path/query는 저장·비교하지 않는다. Referer는 origin만 보존한다. bootstrap 헤더 전체, 로그인 요청과 SDK 요청의 wire parity, 운영 스트리밍 경로 및 검색 작업 전체 실행도 입증하지 않았다.
- **152용 SDK 측정 자산은 없다.** 관측 프로필에서 기존146/155 SDK 자산을 재사용하지 않고 측정 필요 상태로 중단하는 회귀를 확인했다. 기존 bootstrap/SDK 고정 검증은 변경하지 않았다.
- 실계정 로그인·쿠키 재사용·검색 E2E, 물리 Android, 전체 TLS parity는 모두 미확인이다. `full_tls_parity_verified=False`, `sdk_runtime_verified=False`, `real_site_e2e_verified=False`를 유지한다.
- 현재 native 환경 디렉터리 이름 `.venv-packet-155`는 이전 설치명이다. 현재 게이트의 실제 선언·프로필·wire 기준은152이며 이름을 보고155로 판정하지 않는다.
- 운영 browser-only 서비스와 웹 작업 실행 연결은 이번 변경에서 수정하지 않았다. 이전 배포 ZIP을152 배포물로 간주하지 않는다. 이번 작업은 로컬 패킷 기준 전환이다.

## 재현 파일

- `tools/native_tls4832/capture_chrome152_reference.py`: 빈 격리 브라우저와 bounded loopback 수신기. `--candidate-align`은 저수준 후보, `--packet-profile`은 실제 앱 transport 경로다. 둘은 동시에 지정하지 못한다.
- `tools/native_tls4832/loopback_wire_receiver.py`: ClientHello/HTTP2 공개 메타데이터만 보존한다. Cookie·Authorization·query 값·본문·TLS 난수/세션키는 기록하지 않는다.
- `tools/native_tls4832/references/windows152/`: source hash가 고정된 공개 기준과 헤더 프로필. 공개 CA OID는 공개 설정값이지 세션 토큰이 아니다.
- `build_windows152_profile.mjs`: 별도 후보 생성. 활성화하지 않는다.
- `activate_windows152_reference.mjs`: 실제 앱 wire·전체 회귀·native DLL hash를 확인한 후 로컬 ready marker만 게시한다. SDK 준비나 실서비스 성공을 게시하지 않는다.

```powershell
$App = 'C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete'
& "$App\패킷GUI_실행.bat" --check
```

## 옵션 의미에 참고한 공개 자료

- [curl-impersonate API reference](https://curl-impersonate.readthedocs.io/en/latest/api.html): TLS_TRUST_ANCHORS 및 native 옵션 의미.
- [Chrome152 trust_anchors 설명과 구현 링크](https://impersonate.pro/blog/chrome-152-trust-anchors): relative OID 인코딩, 순서 무작위화, 신뢰 저장소와의 구분. 실제 적용 값은 글의 예제가 아니라 이번 CFT 측정에서 취득했다.
