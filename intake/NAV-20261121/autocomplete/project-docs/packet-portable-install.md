# 새 PC native 런타임 오프라인 설치

이 번들은 **Python 런타임 의존성 + 기존 검증된 custom DLL** 설치 도구다. 앱 소스, Python 설치 프로그램, 계정, 쿠키, 토큰, DB, 설정, 키워드, 웹 파일은 복제하지 않는다. DLL/toolchain 재빌드 없이 현재 공급된 DLL을 사용한다. 기존 6개 native 도구와 런타임 게이트는 변경하지 않는다.

## 명시적 전제 조건

- Windows x64, CPython **3.12 x64** 실제 설치. pip, venv/ensurepip, Tcl/Tk, SQLite, SSL 포함. Python 설치 프로그램 URL이나 무인 설치 인수는 추측하지 않는다.
- PowerShell에서 실행 가능한 Python 절대 경로, 새 앱 소스 디렉터리, 쓰기 가능한 새 venv 경로. 관리자 권한 불필요. `--system-site-packages` 사용 안 함.
- 동일한 앱 소스는 **별도로** Git 등으로 공급한다. 전체 기존 `data/`, 사용자 폴더, `.env`, venv는 복사하지 않는다.
- 공개 자산은 `public_payload/`에만 포함한다: `data/packet_http/public_header_profile.json`, ready가 참조하는 `data/packet_http/audits/.../native_release_attestation.json`, attestation이 참조하는 선택적 `python_ncpt_once.safe.json`, 그리고 현재 attestation의 `public_profile_fingerprint`에 해당하는 아래 measurement 4개 파일.
- measurement 경로는 `data/packet_http/ncpt_templates/profiles/{fingerprint}/` 아래 `MEASUREMENT_MANIFEST.json`, `fp_190_login.json`, `ncpt_1110_baseline.json`, `PUBLIC_SDK_PROVENANCE.json`만 가능하다. manifest의 `files`는 이 세 파일과 정확히 일치해야 하며 해시·프로필 fingerprint 및 provenance의 token/cookie/raw ciphertext/signature 미보존 선언을 검증한다. `full_raw`, 암호문, 토큰, 쿠키, 다른 프로필 디렉터리는 수집하지 않는다.
- `bundle.json.required_repo_files`는 공개 payload 6개(선택적 안전 보고서 포함 시 7개), 기존 게이트 및 측정에 결속된 `nac/pure_packet/*.py`를 해시로 결속한다. 설치기는 소스 누락과 모든 기존 파일의 충돌을 먼저 검사한다. 공개 파일은 **없는 경우만** exclusive-create로 공급하며 다른 bytes의 기존 파일은 덮어쓰지 않고 실패한다.
- DLL 고정 SHA256: `e3d6f9e837ed0dc0d355cf00c313416fa1348a93592799716bf88687dd5b9b9d`; wrapper `curl_cffi==0.17.0`, native1042=0. 표준 PyPI wheel DLL만 설치한 것은 이 런타임이 아니다.

## 공급 PC: 번들 준비

프로젝트 Python으로 다음 실제 도구를 실행한다. 출력 디렉터리는 없어야 한다. wheel 디렉터리는 `*.whl`만 읽으며 개인 파일은 재귀 탐색하지 않는다. requests/python-dotenv/openpyxl 및 모든 전이 의존성까지 Windows CPython312 호환 wheel을 준비한다. 기존 `packet-engine-wheels`와 `pure_packet_dependencies` 캐시는 사용할 수 있지만 그 둘만으로 requests/GUI 의존성이 전부 채워지는 것은 아니다.

```powershell
$Python = 'C:\Python312\python.exe'
$Repo = 'C:\src\naver_autocomplete\naver_autocomplete'
& $Python -I -B "$Repo\tools\native_tls4832\portable\packet_portable.py" prepare --repo $Repo --native-env "$Repo\.venv-packet-155" --wheel-dir 'D:\approved-wheels' --output 'D:\packet-native-bundle'
if ($LASTEXITCODE) { throw 'prepare failed' }
```

준비 단계는 공급 native 환경의 기존 read-only 게이트를 확인한다. pip `--dry-run --ignore-installed --no-index --only-binary`로 기본 requirements와 hash lock의 의존성 폐쇄를 각각 검사한다. 다운로드/로그인/GUI 실행 없음. 출력에는 wheels, exact hash lock, DLL, 원래 엔진/ready 메타데이터, 설치 도구와 엄격한 allowlist의 공개 `public_payload`만 들어간다. 앱 소스는 포함하지 않는다. public_payload 없는 이전 번들은 이 버전의 설치 대상이 아니며 새 증거 기준으로 재prepare한다.

`SHA256SUMS`는 모든 payload와 `bundle.json`을 포함한다. 준비 명령 출력의 `bundle_manifest_sha256`을 별도 신뢰된 채널로 전달하고 새 PC에서 비교한다. 자체 manifest 체크섬은 악의적인 전체 번들 교체에 대한 전자서명이 아니다.

## 새 PC: 설치

```powershell
$Python = 'C:\Python312\python.exe'
$Bundle = 'D:\packet-native-bundle'
$Repo = 'C:\src\naver_autocomplete\naver_autocomplete'
Get-FileHash "$Bundle\bundle.json" -Algorithm SHA256
& $Python -I -B "$Bundle\packet_portable.py" check-bundle --bundle $Bundle
& "$Bundle\install.ps1" -Python $Python -RepoRoot $Repo
```

또는 앱 루트의 기본 `패킷GUI_환경설치.ps1 -Python $Python -BundleDirectory $Bundle`을 사용한다. 기존 `-WheelDirectory`는 이제 완성된 번들 디렉터리의 호환 별칭이다. wheel만으로 native 성공을 표시하던 경로는 없다. 온라인 pip fallback 없음.

설치기는 기본 `.venv-packet-155` 또는 명시한 **없는** `-EnvironmentDirectory`에만 설치한다. 기존 환경 경로는 무조건 거절한다. 공개 파일의 missing-only 공급 후 최종 경로에서 격리 venv 생성, offline hash-locked wheel 설치, pip check, 새 venv 내부 wheel DLL만 custom DLL로 교체, import/1042 경계검사, 기존 read-only 게이트를 순서대로 실행한다. 기존 환경/ready/DLL/프로필/설정의 bytes는 수정하지 않는다. 실패하면 이번 시도가 새로 만든 환경과 새로 공급한 공개 파일만 정리한다. 공급 후 다른 주체가 변경한 파일은 정리 대상으로 삼지 않는다. 환경 이동은 Windows venv 경로를 깨뜨리므로 설치 후 옮기지 않는다.

성공 보고서는 새 환경의 `.packet_portable_install.json`. ready는 기존 측정 증거의 복사이며 신규 측정/발행이 아니다. GUI는 사용자가 별도 실행한다.

## 검증 범위와 남은 배포 격차

- 단위 테스트는 경로 탈출, JSON 중복, 손상된 bundle/메타데이터, secret 파일 미포함, 기존 환경 보존, 설치 실패 정리를 검사한다. synthetic fixture는 실제 DLL 설치와 구분한다.
- 같은 PC의 새 격리 venv 설치 성공은 OS/Python이 다른 **실제 새 PC** 검증이 아니다. fresh-machine validated는 항상 false로 기록한다.
- 앱 소스 전달, Python3.12 설치, 신뢰된 manifest hash 전달이 필요하다. 공개 측정 자산은 번들에 포함되지만 앱 전체 turnkey 배포본이나 Python 무인 설치본은 아니다.
- NCPT 서버 수락, 실계정 로그인, 검색, GUI 종단은 이 도구의 검사에 포함되지 않는다. 기존 현지 wire attestation은 물리 Android 또는 전체 TLS/HPACK 동등성을 보증하지 않는다.

## 첫 구현의 실제 로컬 실행 기록 (public_payload 추가 전)

- Windows CPython 3.12.10에서 단위 테스트 `30 passed in 0.85s`.
- 17개 wheel 번들을 실제 준비하고 기본 PowerShell 설치기 경유로 **system-site-packages 없는 새 임시 venv**에 실제 offline 설치했다. pip check, imports, impersonate chrome152, 1042의 -1/0/65535 및 -2/65536 거부, 원래 runtime gate 통과. 검사 완료 후 이번 작업의 임시 환경만 삭제했다.
- 이 로컬 새 venv 검사는 실제 새 PC 검증이 아니다. GUI/계정/DB/NCPT/Naver 요청 없음. 부족한 7개 공개 의존성 wheel은 PyPI JSON이 반환한 wheel URL로 가져왔고, 번들 준비/설치는 no-index로 수행했다.
- 기존 `.venv-packet-155`와 엔진/ready는 공급 입력으로 읽기만 했다. 저장소 stage/commit 없음.

## public_payload 보완 및 v2 실제 로컬 실행

- synthetic fixture **60 passed in 3.57s**. source-only repo의 data 없는 상태에서 공개 파일 공급, 재실행 no-op, 기존 bytes 충돌 시 무변경, measurement 정확히 4개, 경로 탈출·사설 원본 추가 거절, 소스 누락 선차단 및 신규 공개 파일만 rollback을 검사했다.
- 새 attestation/ready 발행 후 GO를 받아 `packet-native-runtime-bundle-v2`를 실제 재prepare했다. manifest SHA256: `a90edb70c1f61b1d5a1262eed1083e2940104f0bd702355ea1eb2018c1ae6381`.
- Git이 열거한 앱 코드 및 지정된 설치·게이트 소스만 별도 경로에 복사했다. **설치 전 data 디렉터리 없음**을 검사한 뒤, 복사한 기본 PowerShell 설치기로 신규 venv에 실제 offline 설치했다. 공개 profile/attestation/python safe report/measurement 4개, 총 **7개 파일만** 공급되었다. 원본 data는 복사하지 않았다.
- `include-system-site-packages=false`, pip check, import 및 1042 경계값 검사와 복사본의 기존 native gate가 통과했다. gate는 기존 증거의 `generated_python_body_server_acceptance_verified=true`를 검증했으며 새 서버 요청을 수행하지 않았다. 설치 후 data 파일이 정확히 7개인지 확인하고 증거를 보존한 뒤 이번 작업의 복사 소스·venv만 정리했다.
- 이는 같은 PC의 clean-data 복사본 설치 검사다. 실제 새 PC 검증이나 앱 전체 Git 소스 전달, GUI·실계정 로그인·검색 종단 검증은 아니다. 앱 코드는 외부 Git 제공을 전제로 한다.
- 이 차수의 v2는 이후 transport/runtime 정책 변경으로 **stale**가 되었다. ZIP은 `packet-native-runtime-bundle-v2-STALE.zip`으로 구분한다. 이전 bundle 폴더는 wheel 입력 보존용이며 배포 대상이 아니다. 최신 결과는 아래 v3 기록을 따른다.

## 최종 transport/runtime 반영 v3 로컬 검증

- 최신 원본 native gate `ok=true` 확인 후 v3를 재prepare했다. DLL은 동일하며 최신 core/게이트/attestation 해시를 새 manifest에 결속했다. Python NCPT 안전 증거 참조도 유지된다. 설치기·public_payload 코드는 이 차수에서 수정하지 않았다.
- 현재 앱 코드 164개 파일만 새 임시 경로로 복사하고, 설치 직전 `data` 디렉터리가 없음을 다시 확인했다. 원본 data/계정/설정은 복사하지 않았다.
- 복사한 기본 설치기로 새 venv에 실제 offline 설치했다. 공개 7개 파일만 공급됨을 검사했으며 pip check·import·1042 경계값·복사본 native gate 모두 통과했다. system-site-packages=false. 네트워크·GUI·계정 요청 0. 집중 테스트 `60 passed in 3.51s`.
- 이번 검증용 복사 소스·venv는 결과 보존 후 정리했다. 이는 같은 PC의 clean-data 복사본 검사이지 실제 새 PC 검증이 아니다. 앱 소스와 Python3.12는 별도 제공 전제다.
- 이 차수의 v3 ZIP 내부 33개 파일 SHA256은 통과했지만, 이후 auth 분류 수정으로 **stale**가 되었다. ZIP은 `packet-native-runtime-bundle-v3-STALE.zip`으로 구분한다. 최신 후보는 아래 v4 기록을 따른다.
- manifest SHA256: `db7d4a28156be5c28c542442948acf2f078f1dfb69c9b4bf6d636474919f86ce`.
- ZIP SHA256: `db40082804cf70e2bd766da6d012e2049f055f2f1e287390469f28f7667d0d29`.
- 실제 증거: 같은 artifacts 디렉터리의 `packet-portable-v3-source-preinstall.json`, `packet-portable-v3-local-validation.json`, `packet-portable-v3-zip-verification.json`.

## auth 분류 수정 반영 v4 로컬 검증

- 최신 원본 native gate `ok=true`를 확인한 후 v4를 재prepare했다. 최종 auth 소스와 기존 Python NCPT 안전 증거를 갱신된 attestation/manifest에 결속한다. 설치기·public_payload 및 core 코드는 이 차수에서 수정하지 않았다.
- 현재 앱 코드 164개만 새 임시 소스 트리에 복사했고, 설치 직전 data 디렉터리 없음과 개인 데이터 미복사를 확인했다. 복사본 기본 PowerShell 설치기로 새 venv에 실제 offline 설치했다. 공개 파일 정확히 7개, 각 SHA256 일치, system-site-packages=false, pip check·imports·1042 경계값·복사본 native gate 통과. GUI·계정·네트워크 요청 0. 검증 후 이번 임시 소스·환경만 정리했다.
- 집중 테스트: `60 passed in 3.32s`. ZIP 내부 33개 파일을 압축 스트림에서 전부 SHA256 검증했다. private operator report, 사용자 DB/설정/쿠키/토큰은 포함하지 않는다.
- 이 차수의 v4는 이후 auth 상태·소스 변경으로 stale가 되었다. ZIP은 `packet-native-runtime-bundle-v4-STALE.zip`으로 구분하며 배포 대상이 아니다. 최신 후보는 아래 V5 기록을 따른다.
- manifest SHA256: `e80e60759aa0187f648375293550fdb68fe2dab0f8e60a13de31c25761f6ee42`.
- ZIP SHA256: `4dbad59cabcedbba425f4de586a2b9a28e2b8b52918bd1e0f4051539d7ab522e`.
- 증거: `packet-portable-v4-source-preinstall.json`, `packet-portable-v4-local-validation.json`, `packet-portable-v4-zip-verification.json`.
- 같은 PC의 clean-data 복사본 실제 설치 검사이며 실제 새 PC 검증이나 GUI 실계정 로그인·검색 종단 검증은 아니다. 앱 소스·Python3.12는 별도 제공 전제다.

## 최종 V5 로컬 설치 및 import-only 검증

- 최신 원본 native gate 확인 후 V5를 재prepare했다. 공개 attestation에 결속된 core 29개와 전체 회귀 기록 `7076 passed, 7 skipped, 1 warning, 288 subtests passed in 183.50s (0:03:03)`를 사용한다. 이 전체 회귀는 공급 증거이며 이번 설치 집중 테스트와 별개다. 설치기/core/SDK V1 pins는 이 차수에서 수정하지 않았다.
- 앱 코드 164개만 별도 임시 경로에 복사하고 설치 전 data 디렉터리가 없음을 확인했다. 새 venv에 실제 offline 설치한 뒤 공개 payload 정확히 7개 및 각 SHA256, pip check, import, 1042 경계값, 복사본 native gate 통과. system-site-packages=false.
- 새 venv의 별도 `-I -B` 프로세스에서 `nac.pure_packet_ui`를 **import만** 했다. Tk 생성, 소켓/네트워크, data/DB/계정 파일 접근, 파일 변경, 프로세스·스레드 시작을 차단한 검사에서 모두 0회였고 account 모듈도 로드되지 않았다. 창이나 앱 인스턴스는 생성하지 않았다.
- 집중 테스트 `60 passed in 3.96s`. ZIP 내부 33개 파일을 실제 압축 스트림에서 모두 SHA256 검증했다. wheels 17개, 공개 payload 7개. private operator report, 사용자 DB/설정/쿠키/토큰은 포함하지 않았다. 이번 임시 소스·환경은 검사 후 삭제했다.
- 현 로컬 설치 검증 후보: **packet-native-runtime-bundle-v5.zip**. v1-v4는 STALE. manifest SHA256 `de62a948edd56926ce525bd602e3b3ce85190532cea872715831b8f89e349e3e`; ZIP SHA256 `6a255a3680f696efd1bf536d73d584deb1a457334b1749616d99bbf4bcf2c678`.
- 증거: `packet-portable-v5-source-preinstall.json`, `packet-portable-v5-local-validation.json`, `packet-portable-v5-ui-import-smoke.json`, `packet-portable-v5-zip-verification.json`.
- 실제 새 PC 검증은 아니며 앱 소스·Python3.12는 별도 제공 전제다. 실제 로그인·검색 E2E는 `blocked_bootstrap`이며 성공으로 표시하지 않는다. 이번 검사는 계정·네트워크 요청을 수행하지 않았다.
