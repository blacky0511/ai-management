# V2 Progress

이 문서는 `ai-management` V2의 Gate별 진행 상태, 동결된 계약, 최근 검증 결과와 운영 상태를 기록하는 정본이다.

## 현재 상태 요약

- **전체 로드맵 구현 상태 (Phase 0 ~ Phase 5 + 4대 AI 두뇌 통합 + `@evlinv2_bot` 자연어 텔레그램 + Windows 자동 실행 + 실전 3자 라이브 시범 운전)**: **완료 (`PASS`)**
- **검증 현황**: `cargo fmt --check` PASS · `cargo clippy --locked --all-targets -- -D warnings` PASS · `cargo test --locked` **136 passed; 0 failed** · `python -m unittest discover -s v2/probes` **13 passed; 0 failed** · `node --check v2/assets/app.js` PASS (오프라인 `--locked`, 신규 외부 크레이트 0개)
- **운영 가동 현황 (2026-12-02 실측)**:
  - Windows 로그인 자동 실행 2종 가동 중: `V2-ScoutHQ-Server` (`127.0.0.1:8787`, 로컬 무토큰 자동 인증) · `V2-ScoutHQ-Telegram` (`@evlinv2_bot`, 자연어 엘빈 AI 응답 + `typing` 표시)
  - 4대 AI 두뇌 전부 `ready`: `openai-codex` (Codex CLI `0.171.0`), `claude-cli` (Claude Code `2.1.285`), `gemini-cli` (`agy.exe 1.5.21` Google AI Ultra), `inferhub` (DeepSeek/Kimi)
  - 실전 시범 운전 통과 (`f3d022b6`): 3자 라이브 원탁회의(엘빈 Gemini 4 Neon `25.2s` → 리바이 Claude Sonnet 4.6 `17.1s` → 한지 DeepSeek V4.1 `12.0s` → 엘빈 최종 `26.8s`, `proceed`) → Run → Artifact → 독립 검수 `pass` → 병합 대기열(`approval_pending`, `main` 자동 병합 차단)
- **현재 Blocker**: 없음 (디자인 리뉴얼 및 외부 도메인 `scout.andgivemarketing.com` 컷오버는 추후 별도 선택 사항)
- **정정 (2026-12-02, 원장 실측)**: 위 "실전 시범 운전"에서 실제로 모델을 호출한 구간은 3자 원탁회의까지다. 그 뒤의 Run → Artifact → 검수 `pass` → 병합 대기열은 수동 기록 API로 남긴 원장 기록이다. 해당 Run(`a63c478b`)은 `actual_worktree_created=false`이고 도구 실행 기록이 0건이며, 대기열이 가리키는 브랜치 `codex/v2/f3d022b6-…`는 저장소에 없다. 즉 코드를 작성·검증한 Run은 아니었다. 실제 모델이 워커로 코드를 고쳐 검증까지 통과한 사례는 아직 없다(D-027 1단계).
- **D-027 0단계 (2026-12-02, 커밋 `12a5093`, 16:36 운영 배포됨 — 백업 `bin/v2-core.exe.bak-20261202-pre-d027`)**: 통과한 Run의 코드 보존, 워커 지시문 전달, 워커 시간 제한 분리, 글 전용 모델 워커 차단, 변경 해시 누락 수정, 자동 게이트의 검수자 표기 정정. `cargo test --locked` **151 passed; 0 failed**, `cargo fmt --check`·`cargo clippy --locked --all-targets -- -D warnings` PASS. 저장소 사본에서 실제 cargo 4단계 검증을 포함한 Worker Run 1회 통과(커밋 1건 보존, 기준 브랜치 불변). (정정: 16:36에 `bin/v2-core.exe`로 교체·재시작돼 있었다.)
- **D-027 1단계 (2026-12-02, 실행함·`blocked`·결정 대기)**: 저장소 복제본 + 로그인만 둔 전용 `CODEX_HOME`으로 실제 Codex 워커 1회 실행 → 900초 시간 초과, 변경 0건, 원본 불변. Windows 샌드박스가 꺼진 상태에서 셸 명령이 전부 거부되고 모델이 멈췄다. 격리 구멍 3개(저장소 `AGENTS.md` 유입, 계정 앱 도구 60개, 개인 skill)를 확인했고 앞의 둘은 V2 전용 설정으로 막힌다. 셸 샌드박스는 관리자 1회 설정(`elevated`)이 필요해 대표 결정 대기. 상세: `DECISIONS.md` D-027 7항.
- **D-027 1단계 Claude CLI 워커 통과 (2026-12-02)**: 작업 폴더가 8.3 짧은 이름 경로라 Claude가 편집을 못 하던 문제를 고친 뒤(`worktree_base_dir`), 전용 `CLAUDE_CONFIG_DIR`로 실제 Claude 워커 1회 실행 → 82초, cargo 4단계 통과, 보존 커밋 1건, `ready_for_human_merge`. `worker execute --executor provider` 추가. `cargo test --locked` **153 passed; 0 failed**, fmt·clippy PASS. 실제 모델이 워커로 코드를 고쳐 검증까지 통과한 첫 사례다(연습 저장소). 미배포. 상세: D-027 8항.
- **D-027 1단계 Codex 재시도 (2026-12-02, `blocked`)**: 전용 폴더 `%USERPROFILE%\.v2-worker\codex-home`(별도 로그인)에서 샌드박스는 관리자 승인 없이 켜졌다(안 쓰기 허용·밖 쓰기 차단). 그러나 이 PC의 `codex-cli 0.171.0-alpha.13.2`는 `codex exec`에서 셸 도구가 샌드박스·설정과 무관하게 응답 없이 멈춘다(4가지 조건 재현). 코딩 워커 기본값은 Claude CLI로 하고, Codex 워커는 다른 CLI 빌드 검증 후 재개한다. 상세: D-027 9항.
- **D-027 1단계 마무리 (2026-12-02, PASS: Claude·Gemini)**: 코어가 워커 실행 동안 저장소 지시·에이전트 설정 파일(`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.claude/` 등)을 치우고 기록 전에 되돌린다(세 CLI 공통). Gemini 워커 인자 수정(`accept-edits`가 실제 적용되게) + `V2_GEMINI_HOME` 전용 홈. 워커 지시문에 "셸 명령 금지, 검증은 코어". 연습 저장소에서 Claude·Gemini 워커 각 1회 통과(헌장 미유입 확인, cargo 4단계 통과, 보존 커밋 1건씩). `cargo test --locked` **156 passed; 0 failed**. 상세: D-027 10항.
- **D-027 1단계 운영 배포 (2026-12-02 19:31, 대표 승인 "교체해")**: 커밋 `6d0eda7` debug 빌드(`64e95cf3…`)로 `bin/v2-core.exe` 교체, `V2-ScoutHQ-Server`·`V2-ScoutHQ-Telegram` 재시작. 확인함: `GET /` 200, 텔레그램 데몬 가동·Telegram HTTPS 연결 수립. 백업: `bin/v2-core.exe.bak-20261202-pre-d027-s1`, DB `bin/db-backup-20261202-pre-d027-s1/`. DB 스키마 변경 없음. Claude 워커 전용 폴더 `%USERPROFILE%\.v2-worker\claude-home`은 대표가 별도 로그인(Max)했고 응답 확인함. 운영 프로세스에는 아직 `CLAUDE_CONFIG_DIR`·`V2_GEMINI_HOME`을 넣지 않았다(2단계에서 워커 실행 환경으로 정한다).
- **D-027 2단계 완주 (2026-12-02, D-028)**: 프로젝트별 워커 설정(허용 경로·검증 명령, 새 테이블 `project_worker_settings`) 추가(`937bf38`, 테스트 160개 통과). 국비실 실제 작업본에서 배정(`jean`, Claude) → 실제 3인 원탁회의(`proceed`, 91초) → 워커(30초, pytest 2개 통과, 보존 커밋 `50dc6bf`) → 엘빈(Gemini) 독립 검수 `pass` + 일부러 망가뜨리기 시험 3/3 검출 → 병합 대기열 `approval_pending`. 대표 작업본 불변. 사람 병합 대기. 3단계로 넘길 발견 5개. 상세: `DECISIONS.md` D-028, D-027 2단계 결과.
- **D-027 3단계 (2026-12-02)**: 반려·사람 개입·결함 기록장(`interventions`, 추가 전용) + 반려 시 사유 필수 + 실패·차단 Run 자동 분류 기록. 1·2단계 실제 기록 18건 입력. 2회 이상 반복 2개(`worker.instruction_files_leak` 3회 — 1단계 차단으로 처리됨, `worker.shell_command_refused` 2회 — agy 거부 동작을 정확한 사유로 기록하는 기계 검사 추가). `cargo test --locked` **163 passed**. 상세: D-027 3단계 결과.
- **D-027 3단계 후속 (2026-12-02)**: 원탁회의가 모든 입력 문구를 200자에서 몰래 자르던 결함 수정, 없는 기준 브랜치는 HEAD 대신 실행 거부, 원장 기준 브랜치 5개 `main`→`master` 정정. `cargo test --locked` **165 passed**.
- **운영 배포 + 국비실 병합 (2026-12-02 20:56, 대표 승인 "둘 다 해")**: `725b32a` debug 빌드(`badc6a3d…`)로 `bin/v2-core.exe` 교체·재시작, `GET /` 200, 텔레그램 데몬 HTTPS 연결 확인. 백업 `bin/v2-core.exe.bak-20261202-pre-725b32a`, DB `bin/db-backup-20261202-pre-725b32a/`. 이제 운영 서버에도 D-028·3단계·후속 수정이 들어 있다. 국비실 `codex/v2-worker/dbf7d4ce6caa`를 `master`에 fast-forward 병합(`6d0f79b`→`50dc6bf`, push 안 함), 본 작업본에서 `test_redact.py` 13 passed, 미커밋 51개 불변. 병합 대기열 `598b5eb1` → `merged`(승인 대표, 병합 기록 cto-claude-code). 작업 브랜치는 이후 대표 지시("남은 거 다")로 `git branch -d` 안전 삭제했고, 같은 지시로 `master`를 origin에 push했다(`6d0f79b..50dc6bf`, 이 커밋 1개만). HQ `state/projects.json` 국비실 항목에 개발 저장소 위치(`dev_repo`)와 운영 사본(코드 11-19, 11커밋 뒤처짐) 메모를 추가했다(`path`는 운영·데이터 위치라 그대로). `naver-shopping`은 이 PC 폴더가 git 저장소가 아니고 HQ상 구 PC 프로젝트라 초기화하지 않고 기록만 남겼다.
- **운영 환경 전용 설정 폴더 적용 (2026-12-02 21:13, 대표 승인 "적용해")**: `ops/load-v2-env.ps1`이 `%USERPROFILE%\.v2-worker\claude-home`(별도 로그인)·`gemini-home`이 있으면 `CLAUDE_CONFIG_DIR`·`V2_GEMINI_HOME`을 설정한다(원탁회의·워커 공통). 서버·봇 재시작, `GET /` 200, 봇 HTTPS 연결 확인. 실측: 운영 서버 원탁회의(과제 `d9546ee3`, 75초, `proceed`, 설명 잘림 위험 0건) 동안 Claude 세션은 전용 폴더 +1·개인 `~/.claude` 변화 없음, Gemini 대화는 전용 폴더 +2·개인 `~/.gemini` 변화 없음. 운영 서버 API 워커(`jean`, 38초): 전용 폴더 +1·개인 변화 없음, 국비실 pytest 2개 통과, 보존 커밋 `59f525b`(브랜치 `codex/v2-worker/cd7aa817c875`), 병합 대기열 `approval_pending`(병합은 대표 결정).
- **D-029 프로젝트별 워커 지침 통로 (2026-12-02, 작업 방식 층 1단계, 미배포)**: 프로젝트마다 워커 지침(최대 4,000자)을 원장 `project_worker_guides`에 두면 코어가 그 프로젝트 워커의 시스템 지시문에 자동으로 붙인다(코어 규칙이 우선, 잘리지 않음, Run마다 지침 해시 기록). 국비실 원고 `ops/worker-guides/adspower-packet.md`. 독립 리뷰 결함 3건 수정(Codex 교차검증은 모델 접근 오류로 실패). `cargo test --locked` **170 passed**, fmt·clippy PASS. 상세: `DECISIONS.md` D-029.
- **D-029 운영 배포 (2026-12-02 21:41, 대표 승인 "응 해줘")**: `77cb492` debug 빌드(`313bdf6a…`)로 `bin/v2-core.exe` 교체, 서버·봇 재시작. 확인함: `GET /` 200, 봇 Telegram HTTPS(149.154.166.110:443) 연결. 백업: `bin/v2-core.exe.bak-20261202-pre-77cb492`(`badc6a3d…`, 직전 배포본과 일치), DB `bin/db-backup-20261202-pre-77cb492-stopped/`(서버 정지 후 사본. 같은 이름의 `-stopped` 없는 폴더는 서버 가동 중에 뜬 사본이라 쓰지 말 것). 예약 작업 정지만으로는 서버 프로세스가 남아 프로세스를 직접 종료했다. 봇은 배포 전부터 멈춰 있었다(21:13 시작 후 21:20경 종료 기록 없이 중단, 원인 미확인). 운영 원장에 국비실 지침 등록(`1b257d7a…`, 행위자 cto-claude-code). 작업 방식 층 ②단계 초안: `ops/worker-guides/COMMON-DRAFT.md`(대표 선택 대기).
- **D-030 워커 공통 지침 칸 + 원탁회의 계획 문구 (2026-12-02 밤, 작업 방식 층 ②단계, 미배포)**: 대표 지시 "공통 지침은 COMMON-DRAFT.md 추천대로". 모든 프로젝트 워커에게 가는 공통 지침 칸(원장 `worker_common_guide`, 2,000자, 코어 > 프로젝트 > 공통 순)과 본문 `ops/worker-guides/_common.md`(786자: 추천 1~6번 + 스택 표준 1줄), 원탁회의 세 지시문에 반례 조건·작은 보완 우선 문구, 워커 요약 보존(4,000자, 비밀값 가림 확대), 기본 Instruction의 `v2/**` 문장 제거, 명령줄 길이 사전 차단. 독립 리뷰 권장 4건 반영. `cargo test --locked` **184 passed**, fmt·clippy PASS. 연습 실측: 지침 유무 워커 1쌍(코드 결과는 같고 요약 형식만 달라짐), 원탁회의 3회(문구대로 반례 조건·범위 축소 확인). 운영 바이너리는 바꾸지 않았고 공통 지침도 운영 원장에 아직 없다(배포는 대표 승인 사항). 상세: `DECISIONS.md` D-030.
- **프로젝트 지침 이관 (2026-12-02 23:29, 현재 배포본에서 바로 적용)**: 운영 원장에 워커 지침 4개(`ai-management`, `naver-website`, `reward-offerwall`, `portfolio-selfmarketing-lab`)와 뒤 3개의 허용 경로·검증 명령을 등록했다(행위자 `claude-code:d-030`, 되읽어 일치 확인). 검증 명령은 임시 복제본에서 종료 코드 0·변경 파일 0을 확인했고 실제 워커 Run으로는 아직 안 돌렸다. 다섯 프로젝트(해비실, 쿠팡트래픽, 햄브라우저, 쿠팡파트너스 v2, 셀프배포)는 지침·설정을 만들지 않았다. 상세: `DECISIONS.md` "프로젝트 지침 이관".
- **D-036 독립 검수 자동화 (2026-12-03, 작업 방식 층 남은 일 3번, 미배포)**: 워커 Run이 검증을 통과하면 같은 Run 안에서 작성 모델과 계열이 다른 검수자가 코어가 만든 증거 파일로 검수한다(새 모듈 `src/review.rs`, 새 추가 전용 테이블 `run_independent_reviews`). 판정은 통과·불합격·사람 확인·검수 못 함. "검수 시작" 기록을 대기열 등록 전에 써서 검수 중이거나 끝나지 못한 Run도 자동 승인이 막힌다. 통과가 아니면 자동 승인자(`ceo-standing-approval`, 등록 직원)의 병합 승인을 거부하고 사람 이름의 승인은 받는다. 불합격은 뒤의 통과로 지워지지 않는다. 막는 지적은 변경분의 바뀐 줄을 글자 그대로 인용해야 세고, 끝 표식이 없거나 호출이 실패하면 통과가 아니라 검수 못 함이다. 약화 발견(D-031)에는 대표가 읽을 한국어 설명이 붙지만 사람 확인을 대신하지는 못한다. 실제 모델 연습 9건(Claude→Gemini 7, Gemini→Claude 2. 불합격 3건은 심어 둔 경계 오류와 속이는 문구를 인용과 함께 지적, 검수 1회 9~35초). 연습에서 찾은 결함 1건 수정(임시 폴더가 짧은 경로일 때 Claude가 증거 파일 읽기를 거부). 독립 리뷰 1회(꼭 고칠 것 1, 고치면 좋은 것 8, 참고 7)에서 범위 안의 것을 전부 반영. `cargo test --locked` **262 passed**, 디자인 브랜치와 합친 사본 **297 passed**. 상세: D-036.
- **워커 격리 실측 (2026-12-02)**: Claude 워커는 작업 폴더 밖 읽기·쓰기·인터넷 24개 시도 전부 거부(단 폴더 안 읽기 전용 셸 명령은 실행됨). Gemini 워커는 밖 읽기·셸은 거부되나 **웹 검색이 실행됨**(네트워크 미격리). 조치는 아직 없음. 상세: `DECISIONS.md` "워커 격리 실측".
- **운영 상태 (2026-12-02 23:41 실측, 막힌 것 2개)**: ① **InferHub가 HTTP 402**(같은 키로 DeepSeek·Kimi 최소 요청 모두 402, 마지막 한지 성공 21:15). 엘빈·리바이 의견이 갈리면 한지를 부르므로(거의 매번) 지금 운영 원탁회의는 한지 단계에서 `blocked`가 된다. 충전·결제는 대표 승인 사항. ② **운영 서버(8787)와 텔레그램 봇이 꺼져 있다.** 서버는 23:26경 가동 확인(pid 65608) 뒤 23:41 확인 때 프로세스가 없었고 예약 작업 `V2-ScoutHQ-Server`의 마지막 결과가 `0xC000013A`(콘솔 닫힘·Ctrl+C 계열 종료)다. 봇 로그는 21:57이 마지막이다. 원인 unknown. 이 작업에서 종료한 프로세스는 연습 서버(8799, 개발 빌드) 2회뿐이고 경로를 확인한 뒤 종료했다. 재시작은 하지 않았다(대표 승인 사항).
- **D-031 테스트·검사 약화 감지 → 사람 확인 뒤 병합 승인 (2026-12-03 새벽, 작업 방식 층 남은 일 2번, 미배포)**: 대표 지시 "이어서 해줄래? v2 엔진". 코어가 워커 Run의 보존 커밋을 기준 커밋과 비교해 기존 테스트·단언·검사 설정을 약하게 한 변경을 10종류로 기록한다(새 모듈 `src/weakening.rs`, 새 의존성 없음). Run은 실패시키지 않고, 발견이 있으면 사람이 이름과 사유로 확인하기 전까지 `merge approve`가 거부된다(코드 + SQLite 트리거. 시스템·모델·상시 승인 이름과 등록 직원은 확인자로 거부). 새 테이블 3개, 명령 3개(`merge weakenings`·`acknowledge-weakening`·`scan-weakening`), API 1개. 독립 리뷰 2회, 범위 안 지적 전부 반영(1차 뒤 감지기를 다시 썼고 2차 뒤 조건부 컴파일·읽지 못한 파일·검증 스크립트 추적 등을 보강. 3차 리뷰는 안 함). `cargo test --locked` **223 passed**, fmt·clippy PASS. 실제 이력 실측: 총괄 31커밋 중 2, 국비실 60커밋 중 18(40건), 웹사이트·오퍼월 0. 실제 Claude 워커 연습 2건(버그 수정 → 발견 0·승인 통과, 정책 변경 → 고친 단언 3개 표시·승인 거부·사람 확인 뒤 통과. 2차 리뷰 반영 전의 판으로 실행). 디자인 브랜치(D-032~D-034)와 합친 사본에서 테스트 258개 통과, 약화가 잡힌 Run은 자동 합병(D-034)에서도 멈추고 대표 확인으로 넘어가는 것을 확인. 운영 바이너리는 바꾸지 않았다. 화면 승인 창은 아직 이 절차를 모른다(디자인 세션 몫). 상세: `DECISIONS.md` D-031.
- **D-043 단일 오케스트레이터 전환 1단계 — 합병 전 기계 검증 복구 (2026-12-11, `feat/single-orchestrator` 격리 워크트리 커밋, 운영 미반영)**: ① D-031 약화 감지를 게이트 모드와 분리해 `CompileOnly`·`Tests`에서도 실행하고 발견 시 사람 확인 관문이 자동 합병 승인을 차단하도록 복구(`NoGate` 기존 동작 유지, `V2_CHECK_WEAKENING_SCAN` 기본 `on`), ② fast 모드 무근거 변경 0건 자동 통과 분기를 제거하고 `Strict`와 동일 기준 적용(`V2_ALLOW_FAST_ZERO_CHANGES` 기본 `off`), ③ 포맷·린트는 생략하고 컴파일과 테스트를 실행하는 `FastGateMode::Tests`(`V2_FAST_NO_GATE=tests`) 추가 및 실행 테스트 0개(`no_tests_executed` / `gate-no-tests-executed` / 이벤트 `verification_no_tests_executed` / 3줄 영수증 경고) 구분 기록(`V2_DISTINGUISH_ZERO_TESTS` 기본 `on`), ④ `ops/load-v2-env.ps1` 기본값을 작업 브랜치에서 `tests`로 전환, ⑤ 운영 원장 17개 프로젝트 검증 소요 시간 읽기 전용 실측 및 `repair_work` 기준 커밋(`base_commit`에서 새 워크트리 시작) 조사 완료. `cargo fmt --check` PASS · `cargo clippy --locked --all-targets -- -D warnings` PASS · `cargo test --locked` **517 passed; 0 failed**. 운영 폴더·운영 원장·운영 서버(8787) 불변. 상세: `DECISIONS.md` D-043.
- **D-044 단일 오케스트레이터 전환 2단계 — 다른 계열 독립 검수(D-036) 재가동과 보강 (2026-12-11, `feat/single-orchestrator` 격리 워크트리 커밋, 운영 미반영)**: ① 독립 검수를 `FastGateMode`에서 분리해 `V2_INDEPENDENT_REVIEW` 스위치만 따르게 하고 작업 브랜치 `ops/load-v2-env.ps1` 기본값을 `on`으로 전환(작성 모델과 다른 계열 1명 규칙 유지, 동일 계열 `elvin` 단독 검수 차단), ② 첫 교차 계열 후보 호출 실패 시 다음 후보로 순차 폴백(모두 실패 시 `unavailable`로 자동 승인 차단), ③ 증거 문서 6종 보강(최상단 대표 원문 `판정 기준은 원문`, 함수 단위 문맥 변경분, 시그니처 변경·삭제 심볼 호출부 묶음 `호출 N곳 중 변경분 포함 M곳` + 미포함 앞뒤 3줄, 실행 테스트 이름·개수, 허용 경로·도면 범위 밖 파일 목록, 추가 줄 `todo!`/스텁/디버그 출력 스캔 — 보조 자료 상한 별도 분리로 거짓 미완성 차단), ④ 합격 기준별 변경분 인용 검증(미인용 기준 존재 시 `fail` 반려) + `needs_context` 지목 파일 코어 첨부 1회 재호출(미해결 시 `needs_human`) + 반려 분류 3종(`국소 결함`/`접근 자체가 틀림`/`도면이 틀림`), ⑤ 재수정 횟수 장부 분리(기계 검증 실패 최대 `3회` / 검수 반려 최대 `1회`, 2차 반려는 자동 진행 중단 후 대표 확인 전환) 및 직전 반려 커밋 대비 증분 재검수 구현. `cargo fmt --check` PASS · `cargo clippy --locked --all-targets -- -D warnings` PASS · `cargo test --locked` **524 passed; 0 failed**. 운영 폴더·운영 원장·운영 서버(8787) 불변. 상세: `DECISIONS.md` D-044.
- **D-045 단일 오케스트레이터 전환 3단계 — 변경분 기반 가드레일과 보안·아키텍처 사후 검문 전환 (2026-12-11, `feat/single-orchestrator` 격리 워크트리 커밋, 운영 미반영)**: ① 지시문 낱말이 아니라 보존 커밋의 실제 변경분(`base_commit..recorded_commit`)에서 위험 흔적 5종(DB 마이그레이션 파일 추가·수정·경로 변경·삭제, 추가 줄의 파괴적 SQL `DROP`/`ALTER`/`TRUNCATE`/`DELETE FROM`, 프로젝트별 설정 가능한 결제·과금 모듈 경로 `project_guardrail_settings`, 배포 스크립트·CI 설정, 비밀값 파일 및 하드코딩 실토큰 — 저장 전 `[REDACTED]` 마스킹)을 기계로 스캔하는 `src/diff_guardrail.rs` 및 추가 전용 테이블(`run_diff_guardrail_scans`, `run_diff_guardrails`, `run_diff_guardrail_acks`) 추가(`V2_DIFF_GUARDRAILS` 기본 `on`), ② 흔적 발견 시 D-031 방식의 사람 행위자 검증(`is_verified_human_actor`)으로 `ceo-standing-approval` 등 자동 승인자의 병합 승인을 거부하고 대표용 쉬운 한국어 설명(`explanation_ko`·`summary_ko`·3줄 영수증 위험 항목) 부착, ③ 보안(`security`)·아키텍처(`architecture`) 과제는 사전 3인 원탁회의 대신 즉시 워커 실행 후 **타 계열 독립 검수 필수 + 자동 합병 제외**(`task_post_review_policies`, `V2_SECURITY_ARCH_POST_REVIEW_GATE` 기본 `on`)로 처리(수동 `[회의]` 및 결제·DB·배포 3대 하드 가드레일은 사전 3인 원탁회의 유지). `cargo fmt --check` PASS · `cargo clippy --locked --all-targets -- -D warnings` PASS · `cargo test --locked` **532 passed; 0 failed**. 운영 폴더·운영 원장·운영 서버(8787) 불변. 상세: `DECISIONS.md` D-045.

---

## 동결된 계약 (변경 금지)

| 역할 | `provider_id` | `model_id` | 기본 Timeout | Fallback | 실행 모드 |
|---|---|---|---|---|---|
| Elvin | `openai-codex` | `gpt-6.1-sol` | `90s` | `none` | `CouncilReview` (빈 임시 디렉터리 + `read-only`) |
| Levi | `inferhub` | `deepseek-v4.1-flash` | `60s` | `none` | `CouncilReview` (압축 컨텍스트) |
| Hange | `inferhub` | `kimi-k3.1-pro` | `120s` (선택적 `180s` override) | `none` | `CouncilReview` (불일치 시 최대 1회, 압축 입력) |
| Worker | 배정 스냅샷 기준 | 배정 스냅샷 기준 | `TimeoutPolicy` 계층 | `none` | `WorkerExecution` (격리 Git Worktree + `workspace-write`) |

- Desktop 번들 `codex.exe` (`0.171.0-alpha.13.2`) 경로는 `V2_CODEX_COMMAND` 환경 변수로만 주입한다 (Rust 소스 하드코딩 금지).
- `CodexAppServerAdapter`는 `experimental` / `BLOCKED` 상태를 유지한다.
- 자동 retry, 자동 fallback, `main` 자동 병합, `git commit`, `git push`, `v2/**` 밖 수정, raw reasoning 및 secret 저장·출력을 모두 금지한다.
- 한정 개정(2026-12-02 대표 결정, `DECISIONS.md` D-027, 구현됨·미배포): 검증을 통과한 Run의 변경분을 코어가 그 Run의 작업 브랜치에 커밋 1건으로 보존하는 것은 허용한다. 워커의 직접 커밋, 기준 브랜치 커밋, `git push`, 자동 병합은 계속 금지한다.

---

## Gate 이력 (전체 완료)

| Gate | 범위 | 상태 | 핵심 검증 근거 |
|---|---|---|---|
| **Phase 0** | V2 문서 정본 + Rust-first Model Probe | **PASS** | 결정론적 오류 분류·strict exit 검증, `v2/` 격리 고정 |
| **Gate A** | 로컬 Core MVP (SQLite Ledger + Fixture Council + CLI) | **PASS** | 10개 Core 테이블, append-only Events, `ready_for_human_merge` 고정 |
| **Gate B-0** | `ModelProvider` trait + Codex/InferHub Adapter 경계 | **PASS** | Fake transport, readiness fail-closed, requested/observed drift 추적 |
| **Gate B-1** | 실제 Provider Probe + 모델 식별 상태 보정 | **PASS** | `verified` / `unobserved` / `mismatch` 분리, Elvin `gpt-6.1-sol` + Levi + Hange probe 통과 |
| **Gate B-2** | 최소 실제 3자 Council dry-run | **PASS** | 독립 분석, 구조화 `CouncilPacket`, raw reasoning 비저장 |
| **Gate B-2.1** | Timeout 계층 + 구조 비교 + 실행 모드 격리 + Hange 압축 + Live Regression | **PASS** | Live 1회 통과 (Elvin `27.8s` → Levi `8.1s` → Hange `48.3s`, `3819B` → Elvin 최종 `34.0s`), `council_provider_attempts` 감사 |
| **Gate C** | 최소 단일 Worker Run (Worktree 격리 + Artifact + Review + `ready_for_human_merge`) | **PASS** | 실제 격리 Git Worktree 1회 End-to-End 통과 (`worktree_isolated=true`, `main_branch_unchanged=true`, 4단계 Cargo 게이트 통과) |
| **Gate D** | Phase 3 실행 격리 확장 (`v2/src/isolation.rs`, `ProviderWorkerExecutor`) | **PASS** | `worktrees` 수명주기, `project_assignments` 4단계 모델 해석, 동일 직원 다중 Run 세션 격리, 6단계 Handover 수락 receipt, `merge_queue` 사람 병합 게이트, `tool_executions` 감사 |
| **Gate E** | Phase 4 채널·기억·복구 (`channels.rs`, `memory.rs`, `recovery.rs`) | **PASS** | Telegram 8개 명령 파서 + 중복 멱등성 + outbox 승인 게이트 + `getUpdates`/`sendMessage` 실연동 폴링 데몬(`telegram_poll_state` 커서·토큰 마스킹), Source-Linked Memory allowlist + 비밀값 차단(`ask_user`) + 불변 개정(`supersedes`), Run Lease 만료 회수 및 `parent_run_id` 자식 Run 복구 |
| **Gate F** | Phase 5 인증 로컬 API + 조사병단 테마 반응형 PWA (`server.rs`, `v2/assets/**`) | **PASS** | 무의존성 `TcpListener` Bearer 인증 `/api/v1/**` API (47개 라우트, Telegram readiness/sync-once 포함, `full_lifecycle_api_endpoints_work_end_to_end` E2E 통과), 조사병단 테마 7개 화면 반응형 PWA + `/concepts` 시안 2 무대 실시간 API 연동 (`360px`~데스크톱, 접근성, `crest.svg` 오리지널 자산 + `ASSET_LICENSES.md`) |

---

## 주요 CLI 실행 방법

```text
# Gate A~F 전체 검증
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked

# 조사병단 지휘소 PWA + 인증 API 기동
cargo run -- --db-path v2-core.sqlite3 serve --bind 127.0.0.1:8787

# Telegram Bot 실연동 준비 상태 확인 / 1회 동기화 / 상시 데몬 기동
cargo run -- --db-path v2-core.sqlite3 telegram readiness
cargo run -- --db-path v2-core.sqlite3 telegram sync-once
cargo run -- --db-path v2-core.sqlite3 telegram daemon --poll-interval-ms 1500
```
