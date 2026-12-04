---
project: ai-management (조사병단 V2 지휘소)
theme: Shiganshina Parchment & Scout Deep Green (Light + Night Torchlight Dark Mode)
font: Paperlogy
---

# DESIGN.md — 조사병단 V2 지휘소 (`v2/assets/`)

## 1. 브랜드 분위기 & 핵심 원칙
- **세계관**: 진격의 거인 시간시나 지휘소 — 양피지 문서와 깊은 조사병단 녹색, 황동(Brass) 장식이 어우러진 **따뜻하고 정돈된 전략 대시보드**.
- **비개발자 친화성**: 모든 화면 문구와 상태 배지는 초등학생도 바로 뜻을 알 수 있는 쉬운 한국어 위주로 작성한다.
- **절대 금지(AI Slop)**: 보라·네온 블루 그라데이션, 과도한 유리 질감(blur 남발), 기본 시스템 폰트 회귀, 화면을 어지럽히는 장식용 카드 중첩.

## 2. 컬러 토큰 (`v2/assets/styles.css` 정본)
- **주 브랜드(헤더·강조)**: `--scout-green: #1d3b2c`, `--scout-green-light: #2a543f`
- **강조 액션(CTA·테두리 포인트)**: `--brass: #c29642`, `--brass-bright: #e0ba6c`
- **표면(라이트 모드)**: `--parchment: #f3ead8`, `--parchment-deep: #e4d5b7`, 카드 `#fffdf6` / `#ffffff`
- **표면(야간 다크 모드)**: 딥 포레스트 `#0f1c16`, 패널 `#13251c`, 카드 `#172720`, 텍스트 `#f4eedf` / `#edf2ee`
- **잉크(라이트 텍스트)**: `--ink: #1e2421`, `--ink-muted: #4b5550`
- **경고·위험**: `--crimson: #a62c2b`, `--crimson-bg: #3b1717`

## 3. 타이포그래피 & 모양
- **단일 UI 폰트**: `--font-ui: "Paperlogy", "Malgun Gothic", "Apple SD Gothic Neo", sans-serif` (버튼·입력·모달 모두 `font-family: inherit` 유지).
- **모서리**: 기본 `--radius: 10px`, 모달 `12px`, 칩/상태 배지 `999px`.
- **다크모드 규약**: `<meta name="color-scheme">` + `:root:has(> head > meta[name="color-scheme"][content="dark"])` 및 `@media (prefers-color-scheme: dark)` 쌍으로 항상 대비를 맞춘다.

## 4. 레이아웃 & 반응형 규칙
- **PC (`> 1080px`)**: 상단 단일 바(`60px`) + 좌측 `AI 직원` 도크(`224px`) + 중앙 무대 + 우측 작전 상태창.
- **모바일 (`<= 1080px`)**: 상단 1줄 유지 + 좌측 플로팅 메뉴(`136px`) + 좌측 `AI 직원` 도크(`136px`, 5행 스크롤). 모달은 화면 전체를 덮지 않고 PC 비율(`width: min(620px, 76vw); max-height: 78vh`) 유지.
- **버튼 위계**: 모달/카드당 `.btn-brass` 주 버튼 1개만 배치하고 나머지는 `.btn-quiet` 또는 보조 버튼으로 낮춘다.
- **자산 반영**: `v2/assets/*` 수정 시 `v2/assets/index.html`의 `?v=` 쿼리를 반드시 올려 캐시를 갱신한다.
