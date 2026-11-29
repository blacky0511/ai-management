> 레거시 경로 문서: 기존 공용 GUI의 browser-context Native HTTP를 설명합니다. 최신 `패킷GUI_실행.bat`의 브라우저 없는 독립 HTTP 엔진은 [packet-desktop.md](packet-desktop.md)를 보세요.

# 동일 컨텍스트 올패킷 검색 모드

## 설정

기존 데스크톱 GUI에서 다음을 선택한다.

1. **로그인 방법**: 계정 로그인 활성화, `browser_native_http`
2. **자동완성 검색 방법**: `packet`

`packet`은 관리 계정·Native HTTP 인증·Native 검색 필수가 모두 맞아야 진입한다. 설정이 맞지 않으면 계정 임대·프로필 기동·네트워크 요청 전에 거부한다. 새 GUI 선택지는 `browser / packet`이다. 과거 `hybrid` 설정은 호환을 위해 읽을 수 있지만 `packet`으로 몰래 변환하지 않는다.

## 실제 경로

```text
기존 계정 임대/프로필/쿠키
  → Native 인증 또는 기존 세션의 공식 서버 신원 재검증
  → 사용자 예열어 HTTP GET (설정된 경우만)
  → 계획된 접두어별 자동완성 HTTP GET
  → 본 키워드 HTTP GET 1회
  → 파싱된 실제 응답 영수증 검증
  → 일회성 완료 증거 소비
  → 기존 원장·한국시간 일일 집계
```

브라우저는 여전히 네트워크 엔진·프로필·쿠키·프록시·TLS와 공식 로그인 토큰 발급을 보유한다. 브라우저가 없는 별도 쿠키 jar/curl 로그인 모드가 아니다. Native 로그인에 필요한 공식 로그인 문서와 토큰 발급기의 브라우저 초기화는 유지한다. 자동완성/본검색 단계는 화면 타이핑·후보 클릭·본검색 페이지 이동을 호출하지 않는다.

기존 유효 쿠키가 있으면 새 비밀번호 POST를 강제하지 않는다. 이때 실제 인증 기록은 `existing_session`이며, `browser_native_http`로 새 비밀번호를 보냈다고 기록하지 않는다.

## 요청 계약과 증거

- `packet_http_protocol.py`: 공식 모바일 홈페이지 폼 및 공개 정적 스크립트에 근거한 home-form 요청 계약. 기존 SERP 캡처의 tqi/oquery/행동 메타데이터를 재사용하지 않는다.
- AC의 ackey는 공식 클라이언트와 같은 8자리 소문자 base36 클라이언트 식별자이다. 서버 인증/attestation 토큰을 만들어내거나 캡처된 값을 복사하는 기능이 아니다.
- `PacketHTTPRuntimeProvider`: 한 실제 job 객체·binding·epoch·최대 120초의 로컬 수명에 결속한다. DOM/응답/쿠키를 읽지 않는다.
- `PacketSearchRunner`: 실제 전송 영수증과 parser fact로 순서를 검증한다. 예열어가 없으면 예열 요청 자체를 생략하며, 임의 예열어를 만들지 않는다.
- `PacketCompletionProof`: 검증된 본검색 응답에서만 발급하는 프로세스 내 HMAC 증거이다. 수동 `success=True`만으로는 발급되지 않는다.
- `AuthenticatedPacketSession.consume_completion()`: 현재 계정 소유권·동일 컨텍스트·동일 결과 객체·완료 영수증의 일회성을 다시 확인한다.
- API 후보 포함/순위는 기록할 수 있지만 브라우저 후보 클릭이나 사람 판정으로 기록하지 않는다.

## 실패·중단

로그인 POST 또는 검색 전송 결과가 불명확하면 UI 전송으로 전환하거나 같은 요청을 재전송하지 않는다. `packet_transmission_unknown`은 다른 계정으로 같은 키워드를 자동 재시도하지 않도록 배치 전체를 중단시킨다. 보호 응답·불완전 응답·잘못된 스키마·다른 검색어·컨텍스트/계정 변경·증거 위변조는 목표 타수로 반영하지 않는다.

화면으로 결과를 열어 읽기·스크롤·공유하는 후속 기능은 browser 경로용이다. packet 검색은 이를 숨은 UI fallback으로 실행하지 않는다. 해당 위젯과 입력 엔진은 packet에서 비활성화하되 브라우저용 선호값은 보존한다. 워커 저장의 선택 키 `browser_input_engine`은 OS/CDP 선호값을 별도로 보존하고, 실제 packet 병렬 레이아웃은 `engine="cdp"`로 저장한다. 예전 JSON에 선택 키가 없으면 기존 형식을 그대로 읽으며 로드만으로 파일을 다시 쓰지 않는다. 검색 방법의 선택값과 실제 HTTP 전송/완료 여부는 별도로 표시한다.

## 검증 경계

기본 회귀는 합성 데이터·소유 루프백/격리 fixture를 사용한다. 실제 별도 Chrome fixture는 opt-in 테스트(`test_packet_browser_fixture.py`)이며, Native transport와 CDP 응답 처리·암호화·합성 로그인 POST·AC/main 및 완료 증거를 검증한다. 이 결과는 네이버 실계정/실사이트 PASS가 아니다.

프로덕션 계정·키워드·타수로 추가 전송하기 전에는 기존 GUI의 정해진 작업을 통해 별도로 검증한다. 기존 `native_e2e_gui_once_result.json`의 미완료 판정은 새 테스트로 덮어쓰거나 성공으로 바꾸지 않는다.
