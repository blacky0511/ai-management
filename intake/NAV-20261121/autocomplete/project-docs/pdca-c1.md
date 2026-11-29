# C1 Plan

증명: AdsPower 프로필 1개를 Playwright CDP로 붙잡아, PC 네이버 홈에서 키워드 1개를 한 글자씩 치고 검색한 뒤 SERP에서 랜덤 1클릭 + 5~12초 체류가 된다.

포함: AdsPower start/stop, `cdp_mask=1`, `ip_tab=0`, PC window, `#query` 타이핑, Escape 후 제출(자동완성 가로채기 방지), SERP 랜덤 클릭, jsonl 로그, 스크린샷.

제외: 로그인, 쿠키, 5키워드, 라운드로빈, xproxy 회전, 프로필 생성, GUI, 메일.

성공: `search_submitted=true` 이고 SERP URL이 `search.naver.com`. 클릭은 품질이며 실패해도 C1은 검색 성공으로 본다.

실패 시 다음으로 안 감.
