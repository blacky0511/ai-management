# selfpost — 셀프배포

- 위치: `C:\Users\앤기브마케팅\workspace\selfpost_py`
- 포트: 31880
- 기동: `python -m uvicorn web.app:app --host 0.0.0.0 --port 31880 --workers 1`
- 완료 판정: 31880 LISTEN + worker 정상 + 발행 1건 성공
- 현재(2026-11-20 18:46 실측): UP, HTTP 200, PID 32272 (14:32 기동)
- 주의: 인수인계 문서에는 "31880 미확인"으로 적혀 있음 → 이미 해소된 항목. 문서는 손대지 않고 이 원장을 최신으로 본다.
- 방에 넘길 때: worker 생존은 API 응답만으로 단정하지 말고 프로세스 실측 병행.