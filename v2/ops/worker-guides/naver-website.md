## 저장소 지도
회사 공개 홈페이지. Node.js + Express 5 + Mustache 템플릿, 순수 CSS(CSS 변수)와 순수 JS. 프레임워크와 빌드 단계가 없다.
- `server/index.js`: 서버 시작·라우팅·보안 헤더·404. `server/pages.js`: 페이지 목록(주소·템플릿·제목)과 예전 주소 리다이렉트
- `server/site.js`: 회사정보·메뉴·SNS·추적 코드 ID. 헤더·푸터 문구와 메뉴는 여기서 고친다
- `server/contact.js`·`notify.js`: 문의 접수 API와 알림. `server/admin.js`: 문의 관리 화면(`views/admin*.mustache`, `public/css/admin.css`, `public/js/admin.js`)
- `server/portfolio.js` + `server/portfolio-data.json`: 포트폴리오 사례·순위 요약·그래프 좌표. `server/posts.js`: 강의 글 목록
- `views/pages/`: 페이지 본문 템플릿. `views/partials/`: 공통 조각(head, header, footer, contact, float, layout-top/bottom)
- `public/css/`: `theme.css`(색·글꼴·여백 변수), `base.css`(리셋·뼈대·등장 효과), `components.css`(공통 부품), `pages/<페이지키>.css`(그 페이지 전용, 있으면 자동 연결)
- `public/js/main.js`: 메뉴·등장 효과·갤러리·문의폼. `public/assets/img/<페이지>/`: 최적화 이미지(WebP)
- `docs/content/`, `docs/source/`: 원본 사이트 문구와 추출 데이터. `tools/`: 추출·이미지 변환·캡처용 Python 도구. `deploy/`: 서버 자동 실행·터널 스크립트

## 작업 규칙
- `server/pages.js`의 원본 주소(`/Place`, `/blog`, `/37` 등)와 리다이렉트 목록은 그대로 둔다. 검색 노출과 광고 링크가 걸려 있다.
- 페이지는 `views/pages/<view>.mustache`에 `{{> layout-top}}` … `{{> contact}}` `{{> layout-bottom}}` 틀로 쓰고 `server/pages.js`에 등록한다.
- 색·글꼴·여백은 `theme.css`의 변수로만 쓴다. 글꼴은 `Paperlogy` 하나, 포인트 색은 `--c-brand`(파랑)와 `--c-orange`(주황)만 쓴다.
- 공통 부품은 `components.css`의 기존 클래스를 쓴다(사용 예: `views/pages/components.mustache`). 과제가 요구하지 않으면 새 공통 부품을 만들지 않고, 만들었으면 그 미리보기에도 넣는다. 한 페이지 전용 스타일은 `pages/<페이지키>.css`에 접두어(`hm-`, `pf-`)를 붙여 둔다.
- 섹션은 `.section`과 `.section--soft`를 번갈아 놓고 머리말은 `eyebrow` + `sec-title` + (선택) `sec-desc`로 쓴다. 사진 배경은 강조 구간에만 `.section--bg` + `.section__bg`(+ `.section--dark`)로 쓴다.
- 홈 첫 화면은 밝은 배경, 왼쪽 문구 + 오른쪽 코드 그래픽(`.hm-art`) 구성을 유지한다. 화면 전체 배경 영상을 넣지 않는다.
- 움직임은 transform/opacity만 쓰고 `data-pause-offscreen`으로 화면 밖에서 멈춘다. 움직이는 요소 위에 blur·backdrop-filter를 쓰지 않는다. 등장 효과는 `.reveal`, `data-anim`, `data-delay`를 쓰고 `main.js`의 `RESPECT_REDUCED_MOTION` 값은 바꾸지 않는다.
- 이미지는 `public/assets/img/<페이지>/`에 이미 있는 WebP만 쓰고 `<img>`에 `width`·`height`·`loading="lazy"`를 넣는다. 글자는 이미지 대신 HTML 텍스트로 쓴다(증명서·캡처 같은 자료 이미지는 그대로 둔다).
- `server/portfolio-data.json`과 `public/assets/img/portfolio/`는 도구가 만든 결과다. 손으로 고치지 않는다. 포트폴리오 순위·숫자는 지어내지 않고, `server/portfolio.js`의 `CLAIMS` 숫자는 과제가 명시할 때만 바꾼다. 매장 상호를 글자로 적지 않는다.
- 광고 추적 코드는 `trackingEnabled`(운영 모드)일 때만 나오게 유지하고, 관리 화면(`views/admin*.mustache`)에는 넣지 않는다.
- `docs/`(서버가 시작할 때 읽는 약관 문구 `docs/source/policy.json` 포함), `tools/`, `deploy/`, `public/assets/`, `public/fonts/`는 고치거나 지우지 않는다. 문의 데이터(`data/`)와 `.env`는 저장소에 없고, 만들지 않는다.
- 테스트 파일과 테스트 도구가 없다. `server/index.js`는 불러오는 순간 서버가 시작되므로 다른 코드에서 불러오지 않는다. 재현 테스트를 붙일 수 없는 수정은 요약에 재현 조건을 적는다.
