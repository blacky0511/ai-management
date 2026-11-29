# 화면 대응표

| 식별자 | 화면 | 사용할 이미지 | 주민 | 첫 작업 |
|---|---|---|---|---|
| gate | 성문 | work/assets/gate-still.webp | 없음 | 석문 틀과 방문증, 길 표지 하나. 사진과 입장 버튼 같이 보이게. |
| plaza | 성벽 광장 | art/scenes/plaza.webp | 한지·아르민·미카사 | 원래 지형 기준. 인물 포함 기존판에는 새 주민을 얹지 않는다. |
| press | 인쇄 공방 | art/scenes/press.webp | 한지 | 서쪽 골목이 햇빛 드는 인쇄 작업대로 이어진다. 교정쇄와 가격을 확인. |
| records | 월 시나 기록청 | art/scenes/records.webp | 미카사 | 서가와 봉랍 책상. 원본 자료·실사 출처는 펼칠 때 보이게. |
| port | 마레 철도항 | art/scenes/port.webp | 연락병 | 부두 철길, 봉투와 짐표. 사례 017은 인계 해당 없음. |
| command | 엘빈 본부 | art/scenes/command.webp | 엘빈 | 광장 정면 석조 본부 안 지도탁자, 황동종. 전언은 한 줄. |

### 공통 오버레이
- 주민을 선택하면 말풍선과 이름표를 전신 위·아래에 붙인다. 버튼/접근성 이름/키보드 대체 길찾기는 유지. 그림 속 문자와 보이지 않는 클릭 영역이 어긋나지 않게 한다.
- 업무 수첩: reference/03-ledger-layout.jpg처럼 PC 화면 오른쪽 여백에 종이 장부를 얹고 주민 얼굴을 가리지 않는다. 가방은 satchel.svg, 엘빈 전언은 sealed-envelope.svg. 원본·초안·수정·검수 여부는 이미지 안이 아니라 HTML 본문. 창을 닫으면 선택했던 장소와 주민으로 돌아간다.
- 구현 매핑: work/index.html의 #gateStill, #enter, #map, #hotspots, #dialogue, #panel. work/game.js의 places, choose, visit, notesOpen, message; work/style.css의 .hotspot, .nameplate, .bubble, .dialogue. 기존 x/y/height는 기존 인물 포함 그림에만 맞음. 새 배경 적용 시 발바닥 기준(left/top을 백분율로, translate(-50%,-100%))으로 실기기 폭별 재조정. 광장 3명 예시 발 위치(출발점) x/y=(26,76),(50,91),(78,66). 공방·기록청·항구·본부는 바닥을 확인해 다시 배치. 원화 공통 UI에 걸리는 큰 NPC 대신 화면 높이 약 18~26%부터 점검.
- 후보 색: 먹녹 #254438 / 양피지 #FFF2CE / 경계 #9D8457 / 황동 #C2A873 / 본문 #2E382C. 텍스트는 HTML 단일 서체, 상태는 색만으로 구분하지 않는다.
