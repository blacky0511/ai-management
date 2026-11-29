# 네이버 로그인 캡차 해결

`coupang_partners_v2` 의 캡차 구현을 이 프로젝트(sync Playwright)로 이식한 기록.

## 출처

| v2 파일 | 이식 위치 | 내용 |
|---|---|---|
| `vm/captcha/naver_rcaptcha.py` | `nac/captcha.py` | rcaptchakey 추출, `rcaptUi`/`question` API, data URI 정규화 |
| `vm/captcha/gemini_solver.py` | `nac/captcha.py` | Gemini REST 호출, 429 키 소진·회전, thinking 파트 건너뛰기 |
| `vm/captcha/prompts.py` | `nac/captcha.py` | 질문 유형 판별 + 프롬프트 6종 + 답변 정규화 |
| `vm/naver_login.py::_solve_captcha_auto` | `nac/captcha.py::solve_on_page` | 정답 입력, 비밀번호 재입력, Enter 제출 |
| `vm/naver_login.py` 캡차 루프 | `nac/login.py::browser_login` | 시도 상한, 캡차 통과 후 로그인 폼 재제출 |

## 흐름

1. `input[name='rcaptchakey']` 값 추출 → `rcaptUi`(세션 활성화, 실패 무시)
2. `question?key=...&svc=nid` JSON 에서 `receiptData.image`(base64)와 `question` 수집
3. 질문 유형 판별 → 전용 프롬프트 → Gemini Vision
4. 정답 필드에 타이핑(50ms) → 비어 있으면 비밀번호 재입력 → Enter
5. 다시 폴링: 통과하면 로그인 폼이 비밀번호 없이 다시 뜨므로 같은 세션에서 재제출
6. 상한(`CAPTCHA_MAX_ATTEMPTS`, 기본 6)을 넘기면 `captcha`로 종료

`rcaptcha` API 가 없으면(구형/이미지 캡차) `img[id*='captcha']` 를 캡처해 문자 CAPTCHA
프롬프트로 처리한다.

## 질문 유형

숫자형/빈칸형/텍스트형을 구분하지 않고 한 프롬프트로 밀면 정확도가 크게 떨어진다(v2 실측).

- `numeric_phone`: 전화번호 N번째 자리 → 답이 전체 번호로 와도 1자리로 보정
- `numeric`: 금액·개수·중량 → 숫자만
- `blank_product`: `[?] 갈치의 전체 이름은?` → 앵커 앞 단어
- `blank_general`: `[?]` 빈칸 채우기
- `text`: 상품명
- `no_question`: 총액

## 운영 규칙

- **캡차는 계정 1건의 실패가 아니다.** 풀지 못하면 `captcha`로 종료하고, 상위 유지보수
  실행기는 `challenge_or_authentication_unverified` 로 **전체를 멈춘다**(남은 계정은 예약 유지).
- 2FA·본인확인은 자동 해결하지 않는다. `captcha` 만 예외적으로 해결 대상이다.
- 같은 IP 로 캡차를 맞은 직후 재로그인하면 sticky 캡차로 다시 막힌다(v2 실측: 같은 IP 0/5,
  IP 회전 후 5/5). 캡차가 반복되면 **IP 를 먼저 회전**한 뒤 검증을 재개한다.
- Gemini 키는 `.env` 의 `GEMINI_API_KEYS`(쉼표 구분)에서 읽는다. 키가 없거나 모두 소진되면
  해결을 시도하지 않고 즉시 `captcha` 로 종료한다(무의미한 재시도·요청 없음).
- 해결 시도 횟수는 `CAPTCHA_MAX_ATTEMPTS`(기본 6), `browser_login(..., captcha_max_attempts=)`.

## 검증 경계

단위·회귀 테스트는 합성 페이지/가짜 HTTP 응답으로만 수행한다(실제 Gemini 호출·실계정 없음).
질문 유형 분류, 프롬프트 조립, 답변 정규화, 키 회전, DOM 입력·재제출, 시도 상한,
2FA 미해결, 키 없음 시 즉시 종료를 검증한다.

실제 계정에서 캡차 통과 성공은 별도 승인·대상 지정 후에만 확인한다.
## Gemini 키 상태 (2026-10-29 확인)

`.env` 의 `GEMINI_API_KEYS` 에 키 6개, 모델 `gemini-3-flash-preview`.

`python -m nac.captcha --check` 로 실제 호출 점검:

```
model=gemini-3-flash-preview keys=6 usable=4
  key#1: ok
  key#2: ok
  key#3: ok
  key#4: quota
  key#5: quota
  key#6: ok
```

key#4, key#5 는 `402 RESOURCE_EXHAUSTED` — **선불 크레딧 소진**이다(한도 초과와 다른 결제 문제).
Google 은 이 경우 429 가 아니라 402 를 돌려주므로, 429 만 소진으로 처리하면 매 캡차마다
죽은 키를 다시 호출하게 된다. 그래서 `QUOTA_STATUS = {402, 429}` 로 묶었고,
`400/401/403` 은 폐기된 키로 보고 같은 세션에서 재사용하지 않는다.

남은 4개 키로 캡차를 계속 처리할 수 있지만, 크레딧을 충전하지 않으면 결국 4개도 소진된다.
