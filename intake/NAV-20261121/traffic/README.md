# naver_autocomplete

Windows용 Python 네이버 자동화 프로젝트입니다. 기존 이동 팩의 디렉터리 구조를 유지합니다.

## 폴더

- `naver_autocomplete/`: 실제 Python 프로젝트. `nac/`, `tests/`, `scripts/`, `docs/` 포함.
- `adspower/`: 기존 설정·기기 프리셋 보조 코드.

## 실행

이 저장소의 로컬 경로는 `C:\Users\PHS\workspaces\naver_autocomplete`입니다.
실제 소스는 그 아래 `naver_autocomplete` 폴더에 있습니다.

PowerShell에서:

```powershell
cd C:\Users\PHS\workspaces\naver_autocomplete\naver_autocomplete
py -3.12 -m pip install -r requirements.txt
py -3.12 -m nac ui
```

또는 실제 소스 폴더의 `GUI_실행.bat`를 실행합니다. 환경 설정은 소스 폴더의 `.env.example`와 [프로젝트 README](naver_autocomplete/README.md)를 참고합니다. 브라우저 백엔드 등 로컬 서비스는 별도로 필요합니다.

## 이번 반영

- 입력값·실제 검색 이동 확인 및 완료 수치 분리.
- 최초 로그인 확인과 이후 세션 유지 검사 분리.
- 로그인 확인 전 게스트 검색 차단, 추가 인증 상태 표시, 일회 제출, 취소 전파.
- GUI 로그인 상태 표시와 인증 실패 시 작업 중단.
- 상세: [로그인 변경·검증 문서](naver_autocomplete/docs/login-integration.md).

## 테스트

```powershell
cd naver_autocomplete
py -3.12 -m pytest tests -q -p no:cacheprovider
```

계정 Excel/JSON/DB, 실제 `.env`, 쿠키, 실행 로그·캡처 및 임시 백업은 Git에서 제외합니다. 실제 로그인 성공은 별도 실계정 검증 대상이며, 단위 테스트 통과와 구분합니다.
