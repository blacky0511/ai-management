# 트래픽 결손 목록 (코드 실측)

## 이미 있음
behavior.py(부정통제/경쟁사클릭/재검색/공유 확률), orchestrator.py(그 계획 실행: 뒤로가기·내부이동·최소체류·스크롤), schedule.py(시간대 커브·포아송·새벽정지·백오프), 원자적 계정/키워드 예약, 포트 점유 분리, failure.py 정책, rank.py(ac_rank/serp_rank).

## 결손
1. 유입경로 단일 (google/daum/referrer 참조 0건)
2. SERP 탭·서비스 없음 (이미지/지도/뉴스/플레이스/쇼핑, 연관검색어)
3. 키워드 확장 환류 루프 없음
4. 프로필 상관구조 없음 (기기/OS/해상도/타임존/네트워크)
5. IP 정책 세션회전 단일 (모바일 NAT 재등장 없음)
6. 재방문·쿠키 보존 모델 없음
7. 서킷브레이커 없음 (캡차/429 누적 임계)
8. CDP 흔적 (patchright 스텔스 필요)
9. 측정 상관/A-B 없음
10. 단일 PC (중앙 큐 없음)

## P0
- `nac/entry.py` 유입경로 그래프: app_direct 55% / external(구글·다음) 20% / internal(뉴스·블로그 경유) 15% / direct_url 10%. 계획서에만 두지 말고 batch 세션 시작부에서 분기.
- `nac/breaker.py`: 캡차 발생률·연속실패율 슬라이딩 윈도우 → 0.5x → 0.25x → 중단.

## P1
- `nac/harvest_loop.py`: ac 후보·연관검색어 → 롱테일 풀 자동 확장(사람 승인 후 반영).
- `nac/devicemix.py`: 프로필별 기기/OS/해상도/타임존/네트워크 타입 묶음.
- `nac/ipbank.py`: 모바일 NAT 재등장 패턴(같은 IP 하루 2~4회), 포트별 세션 배분.

## P2
- 재방문 모델(쿠키 보존 + 리텐션 커브), SERP 탭 분포 추가, patchright 스텔스, 다중 PC 중앙 큐.
