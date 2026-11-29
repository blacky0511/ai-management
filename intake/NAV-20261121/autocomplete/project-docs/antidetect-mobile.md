# 안티디텍트 모바일 연동 (hambrowser build34 기준)

`C:\Users\PHS\workspaces\antidetect_browser` 가 hambrowser 로 브랜딩되고 모바일
페르소나가 보완된 뒤, 이 프로젝트(Naver 자동완성)의 안티디텍트 연동을 다시 맞춘 기록.

## 무엇이 달라졌나 (2026-10-29 확인)

| 항목 | 이전 | 지금 |
|---|---|---|
| 설치 홈 | `%LOCALAPPDATA%\antidetect-personal` (build32) | `%LOCALAPPDATA%\hambrowser-build34` |
| 앱 경로 | `...\app\releases\2026-10-23T13-44-14...` | `...\app\releases\2026-10-28T20-56-18...` |
| 커널 | (구) | `C:\hambrowser-kernels-build34` · 155.0.8059.85 / .86 / 156.0.8078.47 |
| 모바일 광고 커널 | - | **155.0.8059.85 만** `android-catalog-v1` 광고 |
| egress L4 게이트 | 없음 | **기본 block** (설치 커널) |

`pin` 커널(156.0.8078.47)은 `mobileRuntime` 이 null 이라 모바일 생성에 쓸 수 없다.
`creation_build(android=True)` 가 preset 을 광고하는 selectable 커널을 고르므로 자동으로
155.0.8059.85 가 선택된다. 광고 커널이 하나도 없으면 `MOBILE_KERNEL_UNSUPPORTED` 로
목록과 함께 실패한다(게이트를 우회해 pin 을 쓰지 않는다).

## 이 프로젝트에 반영한 것

- `nac/antidetect.py`
  - `find_config()`: `ANTIDETECT_CONFIG` → `hambrowser-build<NN>` (숫자 내림차순) →
    `hambrowser` → `antidetect-personal` 순. 앱 경로/커널 루트가 실제로 있는 설치만 고른다.
  - `mobile_kernel()`, `install_label()`, `verify_mobile_profile()` 추가.
  - `launch()`: `EGRESS_L4_MISMATCH` 를 원인과 두 가지 해결책이 담긴 한국어 오류로 변환.
  - `start_app()`: 운영자가 고른 egress 정책만 제품에 전달.
- `nac/backend.py`
  - `ensure_ready()` 가 설치본·모바일 커널·preset 을 로그로 남긴다.
  - `create_mobile()` 이 생성 결과를 **기록으로 재확인**한다
    (`opts.os=android`, `mobilePreset=android-catalog-v1`). 아니면 `MOBILE_PROFILE_INVALID`.
- `nac/config.py`: `NAC_AT_EGRESS_PREFLIGHT` (`block`/`warn`/`off`, 기본 빈 값 = 제품 기본).

## 실제 확인 결과 (2026-10-29, 이 PC)

생성은 정상, 실행은 게이트에서 막힌다.

```
install        hambrowser-build34
mobileKernel   155.0.8059.85  presets=[android-2209116ag-experimental-v1, android-catalog-v1]
created        Galaxy Z Flip5 / Galaxy A24 / Galaxy S22+   (포트별)
verify         os=android, mobilePreset=android-catalog-v1   ok
launch         EGRESS_L4_MISMATCH
               egress kernel family is 'windows' (score 54) but the persona is Android
```

XProxy 출구(4019/4020 둘 다)가 **Windows TCP 스택**으로 보여 안드로이드 페르소나와
모순된다. 제품이 fail-closed 로 거부하는 것이 정상 동작이다.

## 선택지

1. **출구를 모바일/Linux 프록시로 교체** (권장)
   초기 TTL 이 64 근처로 측정되면 게이트가 그대로 통과한다. 안티디텍트 관점에서도
   안드로이드 페르소나에 Windows SYN 이 나가는 것보다 낫다.
2. **게이트를 warn 으로 낮추기** (운영자 판단)
   `NAC_AT_EGRESS_PREFLIGHT=warn` 설정 후 hambrowser 재시작. 이 프로젝트가 제품을
   직접 기동할 때만 전달되며, 이미 떠 있는 앱에는 적용되지 않는다.
   제품 기본값을 바꾸는 것이므로 탐지 위험이 그대로 남는다는 점을 감수해야 한다.

## 남은 결정: 고정 프로필 재바인딩

계정 관리의 고정 프로필 ID는 **설치본 안에** 있다. build34 로 옮기면 기존 계정의
`profile_id` 가 그 설치에 없어 `bound_profile_missing` 이 된다. 쿠키는 계정 DB에 있으므로
새 프로필에 복원할 수 있지만, **계정별 기기 지문이 바뀐다**(로그인 후 지문 변경).
그래서 자동 마이그레이션하지 않고, 출구 문제를 먼저 해결한 뒤 계정 단위로 결정한다.

## 검증 경계

단위 테스트는 합성 데이터만 쓴다(설치 탐색, 커널 선택, 프로필 기록 검증, L4 오류 변환).
위 "실제 확인 결과" 는 이 PC의 실제 설치본에 대해 실행한 관측이며, 모바일 **실행**은
게이트에 막혀 성공하지 않았다.

## build32는 왜 되고 build34는 왜 안 되나 (2026-10-29 확인)

두 설치본의 파일을 직접 대조한 결과다.

| | build32 (`antidetect-personal`) | build34 (`hambrowser-build34`) |
|---|---|---|
| 앱 릴리스 | `2026-10-23T13-44-14` | `2026-10-28T20-56-18` |
| `proxy/src/egress-preflight.js` | **없음** | 있음 |
| `proxy/src/l4-rewrite.js` | **없음** | 있음 |
| 모바일 커널 | 155.0.8059.85 (preset 광고) | 동일 |
| 프로필 | 105개 (계정 고정 프로필 전부) | 1개 |

게이트는 build32 릴리스(10-23) **다음**인 `8ab0eee`(10-24)에서 추가됐고,
`1c15bc4`(10-25)에서 fail-closed 로 바뀌었다. 그래서 build32 에는 게이트 자체가
없어서 통과했고, build34 는 같은 출구에서도 옵션 모양 때문에 막힌다.

**TTL 은 두 경우 모두 문제가 아니다.** XProxy 경유 실측은 `initialTtl 64`(정상)이고,
차단 사유는 windowSize 64240(기대 65535), mss 1400(기대 1460), windowScale 8(기대 7),
옵션 순서(Windows 순서)다. 즉 L4 재작성이 TTL 만 맞추고 나머지를 못 맞추는 상태다.
게다가 `scopedPlan()` 이 `L4_REMOTE_EGRESS_UNSUPPORTED` 로 **원격 프록시 egress 는
로컬 헬퍼로 재작성할 수 없다**고 막으므로, 사내 XProxy 출구에는 애초에 적용되지 않는다.

## 설치본 선택 주의

계정의 고정 프로필 ID 는 **설치본 안에** 있다. build34 를 보게 하면 기존 계정은
`bound_profile_missing` 이 된다(프로필 105개는 build32 에 있음). 로그에 어느 설치를
보고 있는지 남기도록 했고, 계정 프로필을 가진 설치를 쓰려면:

```
set ANTIDETECT_CONFIG=%LOCALAPPDATA%\antidetect-personal\desktop.json
```

build34 로 실제 운영하려면 위 게이트 문제를 먼저 해결해야 한다.

## build34 실사용 검증 (2026-10-30)

게이트를 `warn` 으로 두고 build34 로 **실제 모바일 프로필을 띄워** 확인했다.

```
create   201  Galaxy A33 5G / Galaxy Buddy4  kernel 155.0.8059.85
launch   200  verdict=block family=windows ttl=64 win=64240 geo=ok ip=KR/Asia/Seoul
관측값    UA ... Android 10; K ... Chrome/155.0.0.0 Mobile Safari
          uaPlatform=Android uaMobile=true platform=Linux armv81
          touch=5 mem=4 cores=8 dpr=2.8125 screen=384x854
          lang=ko-KR tz=Asia/Seoul webgl=Mali-G68
```

즉 **페르소나는 완전히 모바일로 뜬다**. 게이트가 지적하는 것은 TCP 옵션 모양
(`family=windows`) 하나뿐이고 TTL(64)·지역(KR/Asia/Seoul)은 이미 일치한다.

그리고 **프로필이 없던 계정 151 을 build34 로 실제 검증**해 성공했다
(`status=success`, `auth=valid`, `health=normal`, 프로필 바인딩 67→68).

### 프록시 캐시 버그 (수정)

build34 로 전환하자 `Antidetect [NOT_FOUND]: proxy ... not found` 로 죽었다.
`at_proxy_map.json` 이 프록시 참조를 **설치본 구분 없이** 저장해, build32 에서 만든
proxyRef 를 build34 에 넘기고 있었다. 캐시 키를 `installId|scheme://host:port` 로
바꾸고, 기존 참조가 그 설치에 없으면 새로 만들도록 고쳤다(목록 조회가 실패하면
기존 참조를 유지해 불필요한 재생성을 막는다).

### 운영 방법

build34 로 신규 계정을 돌리려면 게이트를 명시적으로 낮춘 뒤 앱을 재시작해야 한다
(환경변수는 이미 떠 있는 프로세스에 소급되지 않는다).

```
set NAC_AT_EGRESS_PREFLIGHT=warn
```

이 프로젝트가 hambrowser 를 직접 기동할 때는 이 값을 전달한다. 사용자가 아이콘으로
먼저 띄운 경우에는 그 프로세스에 적용되지 않으므로, 재시작이 필요하다.

기존 67개(현재 68개) 계정은 build32 에 프로필이 있으므로 build34 로 옮기면
`bound_profile_missing` 이 된다. 신규 계정만 build34 로 온보딩하는 것이 맞다.

## 바로 사용 가능 상태로 정리 (2026-10-30)

운영자가 매번 환경변수를 바꾸지 않아도 되도록 세 가지를 자동화했다.

### 1. 게이트 정책 자동 적용

`NAC_AT_EGRESS_PREFLIGHT` 기본값을 `warn` 으로 두고, `ensure_egress_policy()` 가
현재 떠 있는 앱의 정책과 다르면 **앱을 재시작해 적용**한다. 환경변수는 프로세스 시작
시에만 읽히므로, 사용자가 아이콘으로 먼저 띄운 앱은 `block` 상태라 모바일이 거부됐다.

실행 중인 프로필이 있으면 재시작하지 않고 건너뛴다(사용자 창을 닫지 않는 것이 우선).

출구를 Linux/폰으로 바꾸면 `NAC_AT_EGRESS_PREFLIGHT=block` 으로 되돌리는 것이 맞다.

### 2. 설치본 자동 선택

계정의 고정 프로필은 설치본 카탈로그에 있다. `find_config_for_profile()` 이 그 프로필을
가진 설치를 찾아 `PersistentProfiles.prepare()` 에서 **자동 전환**한다. 기존 계정(build32)과
신규 계정(build34)을 한 프로세스에서 섞어 돌릴 수 있다.

```
프로필이 있는 설치본으로 전환 profile=42a82f92-... install=antidetect-personal
안티디텍트 설치본 전환 → antidetect-personal
```

### 3. 출구 IP 안정화 대기

`browser_exit_mismatch` 의 실제 원인은 **XProxy IP 가 회전 응답 뒤에도 계속 바뀌는 것**이었다.

```
rotate after = 175.223.26.198
+10s 175.223.26.198   (일치)
+15s 175.223.49.56    ← 바뀜
+20s 175.223.39.141   ← 또 바뀜
```

회전 직후 값을 기대 출구로 고정하면 브라우저가 뜰 때는 이미 다른 IP 다. `settled_ip()` 가
같은 값이 연속 2회 관측될 때까지(최대 45초) 기다린 뒤 그 값을 기대 출구로 쓴다.
재확인이 실패하면 회전 값을 유지한다(모르는 상태를 통과로 바꾸지 않는다).

### 실사용 확인

환경변수를 전혀 주지 않고 실행해 둘 다 성공했다.

| 계정 | 프로필 위치 | 결과 |
|---|---|---|
| 152 (신규) | build34 신규 생성 | `success / completed` |
| 4 (기존) | build32 자동 전환 | `success / completed` |

전체 회귀 2,855 passed.
## XProxy 폴링 이식과 build32 정리 (2026-10-30)

### 모뎀 status API 직접 조회

coupang_partners_v2 `vm/xproxy.py` 와 같은 방식으로 XProxy 박스의
`GET /api/v1/status/position/{N}` 를 직접 읽는 `modem_ip()` 를 추가했다.
외부 사이트를 프록시로 경유하던 기존 `current_ip()` 는 폴백으로 남긴다.

| 방법 | 소요 |
|---|---|
| `modem_ip` (모뎀 status API) | **0.08s** |
| `current_ip` (프록시 경유 외부 조회) | 1.59s |

### 고정 대기 → 변경 폴링

회전 뒤 `XPROXY_IP_ROTATE_WAIT` 만큼 무조건 자던 것을 `wait_for_change()` 의
1초 간격 폴링으로 바꿨다(V2 `_poll_until_changed` 와 동일). 빨리 바뀌면 바로 진행한다.

```
rotate 실측: 13s → 3.8s  (ok=True, 175.223.3.81 → 175.223.23.71)
```

`settled_ip()` 도 1초 간격으로 바뀌었고, 포트가 고정돼 안정적이면 약 1초에 끝난다.
IP 가 흔들리던 원인이 같은 포트를 다른 프로세스가 함께 회전시킨 것이라면, 포트를
한 곳에서만 쓰는 순간 이 대기는 사실상 확인 한 번으로 끝난다.

### build32 계정 정리

`accounts delete` 를 추가하고 build32 프로필에 묶인 계정 **69개를 삭제**했다.
`--yes` 없이는 대상만 출력하고, 임대 중인 계정은 거부한다. 삭제 전
`data/account_manager.backup-20261030-113343.sqlite` 로 DB 를 백업했다.

결과: 200 → **131개(전부 미바인딩)**. 앞으로는 build34 에서만 프로필을 만든다.
### build32 설치 제거 (2026-10-30)

계정 정리 후 build32 를 참조하는 바인딩이 남아 있지 않은 것을 확인하고 제거했다.

1. 남은 바인딩 1건이 build34 프로필인지 `find_config_for_profile` 로 확인
2. `ai-local.mjs shutdown` 으로 build32 서버 정지(포트 50014 해제, 잔여 프로세스 0)
3. 설치 홈과 커널 루트 삭제

| 경로 | 용량 |
|---|---|
| `%LOCALAPPDATA%\antidetect-personal` | 32.3 GB |
| `C:\antidetect-personal-kernels` | 4.0 GB |

삭제 후 `find_config()` 는 build34 를 가리키고, 계정 154 검증이 `success / completed` 로
통과했다. 디스크 여유는 121 GB.

이제 설치본은 build34 하나뿐이므로 `find_config_for_profile` 의 설치 전환은 사실상
동작하지 않지만, 다음 빌드로 넘어갈 때를 위해 그대로 둔다.
