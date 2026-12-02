# Model Probes

## 목적

Probe는 실제 업무를 실행하지 않고 모델 경로를 한 번 확인한다. 결과는 provider, display name, exact provider model ID, status, latency, request ID, usage, error type, redacted error message로 정규화한다.

Probe 성공 전에는 모델을 실행 가능 상태로 표시하지 않는다. 모델 ID를 다른 후보로 자동 fallback하거나 자동 교체하지 않는다. `gpt-6.1-sol`도 설정된 ID 그대로 검증한다.

V2의 정본 운영 Probe는 `v2/src/probe.rs`의 Rust 구현이다. 이 디렉터리의
`probe_models.py`는 Rust Probe의 결정론적 동등성 테스트가 통과할 때까지 historical reference로
보존한다. Rust와 Python을 동시에 운영 경로로 사용하지 않으며, 동등성 확인 전에는 Python
Probe를 삭제하거나 이동하지 않는다.

초기 Rust 뼈대는 외부 crate를 추가하지 않고 호스트의 `curl`을 최소 InferHub adapter로
사용한다. `curl`을 찾을 수 없으면 실제 호출을 성공으로 표시하지 않고 `NETWORK_FAILED`로
정규화한다.

## 실행

`v2/`에서 Rust 정본을 다음과 같이 실행한다.

```text
cargo run -- probe --only all
cargo run -- probe --only all --strict-exit
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

기존 Python Probe는 동등성 검증용으로만 별도 실행할 수 있다.

```text
python -B probes/probe_models.py --repo-root .. --strict-exit
```

Rust `--only`에는 `codex`, `deepseek`, `kimi`, `all`을 사용한다. `--strict-exit`은 성공이
아닌 상태가 하나라도 있으면 non-zero로 종료한다.

## 환경 변수

- `V2_PROBE_TIMEOUT_SECONDS`
- `V2_CODEX_COMMAND`
- `V2_CODEX_MODEL_ID`
- `V2_INFERHUB_BASE_URL` 우선, 기존 `INFERHUB_BASE_URL` alias 지원
- `V2_INFERHUB_API_KEY` 우선, 기존 `INFERHUB_API_KEY`와 `DSH_INFERHUB_API_KEY` alias 지원
- `V2_INFERHUB_DEEPSEEK_MODEL_ID`
- `V2_INFERHUB_KIMI_MODEL_ID`

InferHub base URL은 **규칙 B**에 따라 `/v1`을 포함한 OpenAI-compatible base URL(`https://api.inferhub.dev/v1`)을 사용한다. 코드는 끝 슬래시를 정리한 뒤 `/chat/completions`만 붙이며 `/v1`을 중복 생성하지 않는다. URL 또는 API 키가 없으면 `BLOCKED`와 `missing_configuration`, URL과 API 키는 있으나 exact model ID가 미확인이면 `BLOCKED`와 `unconfirmed_model_id`로 남긴다. 실제 연결 환경이 없으면 실제 모델을 호출하지 않고 결정론적 fixture 테스트만 실행한다.

Codex(`provider_id="openai-codex"`)도 두 환경 변수가 모두 명시된 경우에만 child process를 시작한다. 환경 변수가 누락되어도 목표 모델 `requested_model_id="gpt-6.1-sol"`을 명시한 채 `BLOCKED`와 `missing_configuration`으로 반환한다.

두 InferHub model ID는 provider catalog에서 확인한 canonical ID만 입력하며 절대 자동 치환하지 않는다(`combo/kimi-3-1-pro`를 `kimi-k3.1-pro`로 자동 변경하지 않음). `combo/ds1017`은 DeepSeek 4.1 Flash의 값으로 사용하지 않는다.

## 오류 분류

정규화 상태는 `SUCCEEDED`, `BLOCKED`, `AUTH_FAILED`, `PERMISSION_DENIED`,
`MODEL_NOT_FOUND`, `TIMEOUT`, `NETWORK_FAILED`, `ENDPOINT_ERROR`, `PROVIDER_ERROR`,
`INVALID_RESPONSE`다.

- HTTP 401 → `authentication_failed`
- HTTP 403 → `permission_denied`
- 정상 JSON에 명시된 model-not-found → `model_not_found`
- 잘못된 URL, HTML 404, 비정상 endpoint 응답 → `endpoint_error`
- timeout → `timeout`
- 네트워크 연결 실패 → `network_failed`
- 429, 5xx, provider command failure → `provider_error`
- 빈 choices, 빈 assistant text, JSON 구조 오류 → `invalid_response`

## 출력 경계

stdout는 normalized JSONL만 출력한다. 모델 응답 원문, raw HTTP header, raw reasoning, API 키, Authorization, 쿠키와 환경 변수 값은 출력하거나 저장하지 않는다. Codex child process에는 `providers/codex.rs`와 동일한 allowlist(`PATH`, `HOME`, `USERPROFILE`, `CODEX_HOME`, `APPDATA`, `LOCALAPPDATA`, `TEMP`, `TMP`, `SystemRoot`, `ComSpec`, `OPENAI_API_KEY`, `CODEX_API_KEY`)만 전달한다. `OPENAI_API_KEY`와 `CODEX_API_KEY`는 Codex CLI의 API 키 인증 경로를 위해 허용하며 로그로 출력하지 않는다. InferHub `curl` child process에는 API 키 환경 변수를 제외한 최소 OS allowlist만 전달한다.
