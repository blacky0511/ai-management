# cpv2 — 쿠파스(쿠팡파트너스 v2)

- 위치: `C:\Users\앤기브마케팅\workspace\coupang_partners_v2`
- 포트: 5055 (health `http://127.0.0.1:5055/health`)
- 기동: `deploy\host\host-server.ps1` (내부 `python -m host.app`)
- 완료 판정: 포트 LISTEN + `/health` 200. **가동만으로 정상 아님** — cache supervisor 동반 여부(`--service-module host.services.cache_supervisor`)까지 확인.
- 현재(2026-11-20 18:46 실측): UP, HTTP 200, PID 29012 (11-19 23:03 기동)
- 알려진 이슈: chooser timeout, cookie-first 로그인 리다이렉트, Asia/Seoul 18:00~23:59 블록 시 idle 정상
- 방에 넘길 때: "발행 성공률 숫자"와 "supervisor 프로세스 유무"를 같이 보고하게 할 것. 로그 전문 금지.