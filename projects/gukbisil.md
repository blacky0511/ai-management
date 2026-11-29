# gukbisil — 국비실(폰팜)

- 위치: `C:\Users\앤기브마케팅\workspace\adspower_packet`
- **2026-11-21 17:25 실측: 18080(포털)·18081(farm_api)·18082(farm_api lease) 전부 LISTEN**
- 가동 프로세스: `ops.manual_naver --port 18080`, `ops.manual_naver.farm_gateway`, `farm_api --port 18081`, `farm_api --port 18082`, `tools\g_pool_keeper.py --port 4019`, `google_signup_spike\google_watchdog`
- **폰팜 수신/소비 분리 완료**: `docs\farm-sms-api.md` (17:04 작성). 전화기 385대는 그대로 두고 소비자용 `farm_api`(18082)만 새로 분리. 리스(번호 점유)로 두 PC 동시 사용 충돌 방지.
  - `/v1/health` 실측: devices 385, leases active 0, online 46
- **⚠️ 팜 상태 경고**: `outputs\google_watchdog.log` 가 계속 `팜 경고 랙 정전 의심 — LIVE 25 / DEAD 360` 기록. 385대 중 20~46대만 온라인. 랙 전원/네트워크 문제로 보임.
- 데이터: `~/.adspower_packet/manual_naver/portal.db` — 174,356계정 (2026-11-20 확인)
- 주의: `.env` PORT=18080·FARM_API_PORT=18081 은 구 PC에서 8080을 Java가 써서 바꾼 값. 임의 변경 금지.
- 완료 판정: 18080·18081 LISTEN + portal.db 계정수 174,356 유지 (충족). 단 팜 온라인 수가 목표 미달.
