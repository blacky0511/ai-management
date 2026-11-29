# 헤르메스(Hermes) 연결과 기억

## 지금 상태 (2026-11-21 실측)
- 호출기: `C:\Users\앤기브마케팅\workspace\hermes-bridge\ask-hermes.ps1` (PowerShell 7.6.4)
- HQ 루트: `C:\Users\앤기브마케팅\workspace\ai-management`
- 브리지 thread: `hq-cto` / 프로필 `default`
- 실측 근거: exit 0 completed, `state/cto-council.json` 을 읽고 3역할·모델을 정확히 보고. 메모리 저장 후 **완전히 새 thread**에서 원문 회상 확인.

## "학습"의 의미
Hermes는 모델 가중치를 학습하지 않는다. 대신 **프로필 단위 메모리 파일**(`%LOCALAPPDATA%\hermes\profiles\<name>`)에 저장하고, 새 스레드에서도 그 내용을 회상한다. 이것이 이 PC에서 실제로 검증된 "기억"이다.
자동으로 스스로 도는 구조는 아니다. HQ(CTO)가 목표를 처리할 때 브리지로 호출하고, 결정·구조 변경을 메모리에 밀어 넣어야 다음에도 남는다.

## 호출 규칙
1. HQ 장부·의사결정 = `-Project` 를 `ai-management` 로.
2. 실제 프로젝트 코드 작업 = 그 프로젝트 폴더를 `-Project` 로 (workspace 루트 금지: 폴더 잠금이 전체를 묶고 스냅샷 범위가 무의미해짐).
3. 같은 프로젝트에 브리지 실행 중이면 동시 수정 금지(폴더 잠금, exit 73).
4. 프로젝트 경로는 `state/projects.json`, 라우팅은 `hq/ROUTING.md` 를 정본으로 참조.

## 기억에 남길 것 / 남기지 말 것
- 남긴다: 구조 변경, 모델·역할 배정, 프로젝트 경로·상태, 결정과 이유, 차단된 경로.
- 남기지 않는다: 비밀번호·토큰·인증코드·API 키, 개인 금융정보, 대화 원문 전체.

## 호출 예시
```powershell
& 'C:\Users\앤기브마케팅\.aside\runtime\powershell\pwsh.exe' -NoProfile `
  -File 'C:\Users\앤기브마케팅\workspace\hermes-bridge\ask-hermes.ps1' `
  -Project 'C:\Users\앤기브마케팅\workspace\ai-management' `
  -QueryFile '<비밀 없는 UTF-8 지시 파일>' `
  -Thread 'hq-cto' `
  -Constraints '읽기 전용' -Acceptance '<완료 판정 한 줄>'
```
- `-QueryFile` 은 UTF-8 원문. `-PromptFile` 파라미터는 없다.
- 결과는 `.bridge\runs\<run>\record.json` 과 `main\events.jsonl` 에서 읽는다.
