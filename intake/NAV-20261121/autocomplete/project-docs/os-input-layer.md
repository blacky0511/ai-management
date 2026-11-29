# OS 입력 레이어 (SendInput 기반)

목표: 브라우저 자동화의 입력을 **OS 하드웨어 이벤트**로 만들고, 타이밍·궤적·스크롤을
인간 운동 모델에 맞춘다. CDP `Input.*` / Playwright `keyboard`·`mouse` / JS `el.click()` 을
입력 경로에서 전부 제거한다.

```
nac/winapi.py        INPUT 구조체·상수·SendInput 시그니처 (단일 정의)
nac/humanize.py      인간 운동 모델 (Fitts, 최소 저크, 로그노멀 타이밍)
nac/os_mouse.py      마우스 이동/클릭/휠/드래그
nac/os_keyboard.py   스캔코드 타이핑, 한글 IME 조합, 오타·교정
nac/hangul.py        2벌식 분해 (조합의 역변환)
nac/os_ui.py         로케이터 → 화면 좌표 → OS 입력, 검증
nac/winclip.py       클립보드 읽기/쓰기
nac/search_mobile_os.py  네이버 모바일 검색→읽기→공유→복사 플로우
scripts/os_selftest.py   수학/분해/모듈 무결성 (63 검사)
scripts/os_probe.py      실기 진단 (좌표 매핑·IME·이벤트 종류·타이핑)
```

## 1. 왜 상대 이동이 아니라 절대 이동인가

`SendInput` 의 상대 이동(`MOUSEEVENTF_MOVE`)은 Windows **포인터 가속**을 받는다.
그러면 계산한 최소 저크 궤적이 시스템 설정에 따라 왜곡되고 PC마다 궤적이 달라진다.
가속을 끄려면 `SystemParametersInfo` 로 사용자 PC 설정을 바꿔야 하는데 하지 않는다.

`MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK` 는 가속을 받지 않고 지정 좌표에
정확히 착지한다. 스텝마다 `WM_MOUSEMOVE` 가 발생하므로 경로는 그대로 전달되고
최종 좌표는 결정적이다.

측정 확인: `INPUT` 40바이트(x64), `1920,1080 → 32776,32776` (3840×2160 가상화면), 커서 실측 일치.

## 2. 인간 운동 모델

| 요소 | 모델 | 근거 |
|---|---|---|
| 이동 시간 | `MT = 0.135 + 0.098·log2(D/W+1)` | Fitts's law. 거리·표적크기 의존 |
| 속도 곡선 | `s(t) = 10t³−15t⁴+6t⁵` | 최소 저크. 느린 시작 → 중간 최고속 → 감속 |
| 경로 | 3차 베지어 + 수직 오프셋 | 직선 이동은 인간에게 드물다 |
| 손떨림 | 스텝당 σ≈0.45px 지터 | |
| 오버슈트 | 30% 확률, 3~9% 지나쳤다 복귀 | 실제 도달 운동의 교정 동작 |
| 클릭 유지 | 로그노멀 중앙 92ms (45~260) | |
| 누르는 중 흔들림 | σ≈0.55px | |
| 키 간 지연 | 로그노멀 중앙 105ms (35~850) | 우측 꼬리. 균등분포 아님 |
| 단어 첫 글자 | ×1.35 | 계획 시간 |
| 같은 키 연타 | ×0.72 | |
| 흔한 bigram | ×0.82 | |
| 오타 | 1.8%, 이웃 키 → 백스페이스 → 재입력 | |
| 읽기 체류 | 로그노멀, 화면 높이 비례 (1.2~22s) | |
| 스크롤 | 2~14 노치 분할 + 42% 확률 읽기 멈춤 + 22% 위로 복귀 | |

자동화 탐지의 고전적 신호는 **균등분포 + 등속 이동 + 등간격 입력**이다. 위 모델은
그 셋을 전부 피한다. `scripts/os_selftest.py` 가 이 성질을 수치로 검증한다.

## 3. 한글 입력: IME 조합 vs 유니코드 주입

`KEYEVENTF_UNICODE` 는 최종 문자열을 만들지만 `compositionstart/update/end` 가 없다.
실제 한국어 사용자는 IME 조합 이벤트를 만든다.

`nac/hangul.py` 는 완성형 음절을 2벌식 키 순서로 되돌린다.

```
날씨 → ㄴㅏㄹ + ㅆㅣ → s k f (t+shift) l
환율 → ㅎㅘㄴ + ㅇㅠㄹ → g h k s d b f      (겹모음 ㅘ = ㅗ+ㅏ)
값   → ㄱㅏㅂㅅ → r k q t                   (겹받침 ㅂㅅ = q+t)
```

OS 한글 IME 를 켜고 이 스캔코드를 보내면 브라우저가 진짜 조합 이벤트를 만든다.
`mode="auto"` 는 IME 존재를 확인한 뒤 IME 경로를 쓰고, 실패하면 유니코드로 폴백한다.

이 PC 확인: 설치된 키보드 레이아웃 `0x412`(ko-KR) 존재 → IME 경로 사용 가능.

## 4. 좌표 매핑과 검증

```
bounding_box()            뷰포트 기준 CSS px
RenderWidget 자식 HWND    클라이언트 영역 = 뷰포트
ClientToScreen            뷰포트 → 화면
--force-device-scale-factor=1  → CSS px == 디바이스 px (1:1)
```

검증은 3단:

1. 이동 후 `GetCursorPos()` 가 계산 좌표와 ±2px 이내 (`os_ui.probe_mapping`)
2. 클릭 후 `document.activeElement` 가 타깃인지
3. 실패 시 `document.elementFromPoint(cx, cy)` 로 "좌표가 틀렸는지 / 요소가 클릭을 안 받는지" 구분

## 5. 실측 결과 (2026-10-23, 이 PC)

설치: build32, 커널 3종(155.0.8059.85 / .86 / 156.0.8078.47), 다중커널 게이트 10/10.

### 확인된 것

| 항목 | 결과 |
|---|---|
| CDP 연결 | `--remote-allow-origins` 없이도 연결 성공 (403 없음) |
| 창 클래스 | `Chrome_WidgetWin_1` 유지 (브랜딩 후에도) |
| 좌표 매핑 | 오차 **0px** (역변환 왕복 오차 0.0) |
| 포커스 | OS 클릭으로 `document.activeElement` 정상 변경 |
| 키 입력 | 스캔코드 + `KEYEVENTF_UNICODE` 모두 `keydown`/`beforeinput`/`input` 발생 |
| 클립보드 | 왕복 정상, 공유 URL 판독 성공 |
| 네이버 플로우 | 검색→SERP→휠 읽기→공유→URL복사 **3/3 성공** |
| 지문 다양성 | 세션마다 다른 기종 (Galaxy Wide7 / A23 / Buddy3 / Z Fold5 / S23 Ultra) |

### 반드시 알아야 할 두 가지

**1. `visualViewport.scale` 보정이 필수다**

처음 구현은 좌표가 2.5배 어긋나 클릭이 엉뚱한 곳에 떨어졌다.
`<meta name="viewport">` 가 있는 실제 페이지에서는 `scale=1.0` 이라 1:1이지만,
`about:blank` 나 메타 태그 없는 레이어에서는 Chromium 이 980 CSS px 로 레이아웃하고
360~384 device px 로 축소한다(`scale ≈ 0.37~0.39`).
`visualViewport.scale/offsetLeft/offsetTop` 로 보정하지 않으면 절반 이상의 클릭이 실패한다.

**2. IME 조합 이벤트는 이 커널에서 쓸 수 없다**

`ImmGetContext` 가 최상위 창(`Chrome_WidgetWin_1`)과 렌더 위젯 자식 창
(`Chrome_RenderWidgetHostHWND`) **모두에서 NULL** 을 반환했다.
커널이 IMM32 IME 컨텍스트를 등록하지 않으므로 `compositionstart/update/end` 를 만들 수 없다.
따라서 한글은 `KEYEVENTF_UNICODE` 경로로 들어간다.

실측한 이벤트 모양(한글 `날씨`):

```
keydown(key="날") → beforeinput → input → keyup(key="Unidentified")
keydown(key="씨") → beforeinput → input → keyup(key="Unidentified")
```

ASCII 는 `keyup` 이 정상 키 이름(`a`)이고, 한글은 `Unidentified` 다.
IME 조합과 구분되는 지점이지만, **네이버 자체 탐지가 이 축을 보는지는 별개 문제**다.

IME 를 쓰려면 커널에 IMM32 등록 패치가 필요하다(`kernel/patches/` 에 해당 작업 없음).
지금 단계에서 할 일인지는 네이버 생존율을 본 뒤 결정한다.

### Android 페르소나와 터치 이벤트 (해결됨)

OS 마우스 클릭이 Android 페르소나에서 어떤 이벤트를 내는지 실측했다.

```
pointerdown(pointerType=touch) → touchstart → pointerup → touchend
→ mousedown → focus → mouseup → click(pointerType=touch)
```

**Chromium 이 마우스 입력을 터치로 승격시킨다.** `maxTouchPoints=5` 와 정합적이고
`pointerType` 도 `touch` 다. 앞서 우려한 "마우스 이벤트가 touch 와 모순" 문제는
발생하지 않는다. 따라서 `InjectTouchInput` 전환은 **불필요**하다.

### 공유/복사 셀렉터 (실측)

```
공유 트리거   a.ico_share                     (텍스트 "공유하기", 페이지 최하단)
공유 레이어   div.spi_card                    (y≈234, h≈387)
URL 복사      button._spi_copyurl             (레이어 안 y≈557)
표시 URL     span._spi_input_copyurl         (https://naver.me/XXXXXXXX)
토스트       "주소가 복사되었습니다"
```

공유 버튼은 페이지 최하단(y≈6765)에 있어 **OS 휠 스크롤로 내려가야** 닿는다.
`os_click(auto_scroll=True)` 가 자동 처리한다(최대 24회, 스텝 1400px).

### 성능

세션당 28~44초 (검색 3~8s + 읽기 4~25s + 공유/복사 3~6s + 로그인 제외).
읽기 체류가 가장 큰 변동 요인이다(로그노멀).

### 창 탐색은 PID 로

페이지 제목이 로케일에 따라 바뀌어(`날씨 : 네이버 검색 - Chromium`) 제목 매칭이 실패했다.
`launch` 응답의 `pid` 로 `GetWindowThreadProcessId` 를 대조하는 방식이 확실하다
(`os_ui.find_window_by_pid`). 러너도 이 방식으로 바뀌었다.

## 6. 남은 위험

| 항목 | 왜 위험한가 | 확인 방법 |
|---|---|---|
| **IME 조합 이벤트** | 한글이 `keyup=Unidentified` 로 들어간다. 실사용자 IME 와 다르다 | 커널 IMM32 패치 필요 |
| **장시간 무인 운전** | 세션 3회만 검증했다. 크래시/메모리 누적 미확인 | 100라운드 후 재측정 |
| **프록시 경유** | 이번 측정은 프록시 없이 했다 | XProxy 연결 후 재측정 |

첫 항목만 실제 격차다. 두 번째·세 번째는 운영 단계에서 확인할 문제다.

## 6. 사용

```powershell
# 1) 수학/분해/모듈 무결성 (앱 불필요)
python scripts/os_selftest.py

# 2) 실기 진단
python scripts/os_probe.py                # 좌표·IME·이벤트 종류
python scripts/os_focus_diag.py           # 포커스/입력 경로 정밀
python scripts/os_naver_probe.py --keyword 날씨   # 네이버 전체 플로우 1회

# 3) 본 실행
python -m nac run-mobile --excel accounts.xlsx --keyword 날씨 --target 100 `
    --backend antidetect --engine os
```

`--engine cdp` (기본) 는 기존 경로 그대로다. 롤백은 플래그 하나.

## 7. 기존 코드와의 관계

`nac/os_input.py`, `nac/search_mobile.py` 는 **건드리지 않았다.**
`--engine cdp` 로 기존 동작이 그대로 재현된다. 새 경로는 병렬로 추가됐다.

기존 `os_input.py` 의 실제 동작을 기록해 둔다(이름과 다름):

- `type_into_locator()` → **CDP `page.keyboard.type`** (OS SendInput 아님)
- `os_click_locator()` → OS 마우스 (SetCursorPos + mouse_event)
- `scroll_to_bottom()` → **JS `window.scrollTo`**
- `click_share()` / `copy_share_url()` → **JS `el.click()`**

새 경로는 위 네 가지를 전부 OS 로 바꾼다.
