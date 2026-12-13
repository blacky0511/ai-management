# V2 Asset Licenses & Provenance

`v2/DESIGN_REQUIREMENTS.md` §5에 따라 V2 PWA에 포함된 시각 자산의 출처와 라이선스를 기록한다.

| 자산 경로 | 종류 | 출처 | 라이선스 | 비고 |
|---|---|---|---|---|
| `v2/assets/sprites/hunt/*.webp` | 합동 전장 그림 24장. 거인 자세 16장, 대원 의상 1장, 배경 5장과 앞쪽 풍경 2장 | 대표 제공 `titans/*.png` 14종과 기존 프로젝트 그림을 바탕으로 내장 ImageGen으로 제작. 숲·강변·운하·지붕 등 기존 단편의 그림을 함께 사용 | 프로젝트 내부 전용. 원작 캐릭터와 문장 관련 제3자 권리 유의 | [갑옷·짐승 거인](../codex-design-handoff/live-hunt/README.md) · [추가 12종과 전원 시연](../codex-design-handoff/hunt-roster/README.md) |
| `v2/assets/third-bell.mp4`, `v2/assets/sprites/third-bell.webp` | 거인 사냥 〈세 번째 종〉 영상과 표지 (제작 기록 보관용, 운영 실행 파일에서 제외) | 사용자 제공 이미지, 기존 프로젝트 원화 및 내장 ImageGen 추가 원화. `v2/ops/giant-hunt/`에서 영상과 음악·효과음을 합성. 표지는 영상의 14.25초 프레임 | 프로젝트 내부 상영용. 원작 캐릭터와 문장 관련 제3자 권리 유의 | [제작 기록](../codex-design-handoff/giant-hunt/README.md) |
| `v2/assets/crest.svg` | 조사병단 문장 SVG (방패 테두리 + 겹친 두 날개: 뒤 파랑 · 앞 흰색). 깃발·표지판·머리줄 공용 | `v2/ops/build-crest.py` 로 직접 그린 벡터 (2026-12-03, 대표가 준 시안의 깃발 문장 모양을 따라 다시 그림) | 저장소 내부 전용 · 진격의 거인 조사병단 문장(자유의 날개)을 본뜬 2차 창작물(제3자 IP 포함), 외부 배포 전 권리 확인 필요 | 외부 이미지 파일 미사용. 모양을 고치려면 스크립트의 숫자만 바꿔 다시 실행 |
| `v2/assets/fonts/Paperlogy-4Regular.ttf`, `Paperlogy-6SemiBold.ttf`, `Paperlogy-7Bold.ttf` | 화면 전체 글꼴 (페이퍼로지 400 · 600 · 700, 대표 지시 2026-12-03) | 이 PC에 설치된 글꼴 파일을 그대로 복사 (`%LOCALAPPDATA%\Microsoft\Windows\Fonts`) | SIL Open Font License 1.1 (Copyright 2024 The PAPERLOGY Authors, https://freesentation.blog/paperlogy · 전문 `v2/assets/fonts/Paperlogy-OFL.txt` · 재배포·내장 허용, 글꼴 단독 판매 금지) | 실행 파일에 내장 (`/fonts/*.ttf`). 외부 서버 호출 없음. 이전 글꼴(마루 부리)은 삭제 |
| `v2/assets/styles.css` | 조사병단 색채 팔레트·반응형·접근성 스타일시트 | 본 저장소 V2 직접 작성 | 저장소 내부 전용 | `prefers-reduced-motion`, `:focus-visible`, 360px 반응형 준수 |
| `v2/assets/sprites/bg-village.webp` | 병단 마을(대기) 배경 1672x941 (조사병단 본부 옛 고성 안뜰) | 대표 요청으로 본 세션에서 Antigravity `image-generator` AI 이미지 생성 도구로 기존 배경을 참고해 직접 생성·적용 (2026-12-11, AI 이미지 생성 산출물) | 저장소 내부 전용 · 진격의 거인 세계관 기반 2차 창작물(제3자 IP 포함), 외부 배포 전 권리 확인 필요 | 1672x941 WebP(q92)로 저장. 이전 트로스트구 성벽 광장 배경은 `v2/backups/bg-village-20261211-pre-courtyard/bg-village.webp`에 보관 |
| `v2/assets/sprites/bg-battle.webp` | 거인 토벌 전장(작업 중) 배경 1672x941 (거대수의 숲, 세트 A) | 위와 같음 (2026-12-03) | 위와 같음 | 1672x941 WebP(q92)로 저장. 이전 초원 배경은 `v2/bin/bg-backup-20261203-pre-seta/`에 보관 |
| `v2/assets/sprites/cast/*.png`, `v2/assets/sprites/cast.webp` | 대원 스프라이트(평상복·입체기동·제자리 특기 2프레임·눈깜빡임·휴식·심장을 바쳐라 경례) 원본 컷과 아틀라스 | 위와 같음 (19명 각 13자세: 엘빈·리바이·한지·장·미카사·에렌·페트라·오르오·코니·엘드·히스토리아·미케·사샤·모블릿·아르민·애니·라이너·베르톨트·유미르, 2026-12-04 `salute` 확장) | 위와 같음 (진격의 거인 캐릭터 포함) | `v2/ops/build-cast-atlas.py`로 320x240 칸 13열 아틀라스(4160x4560)로 합성 |
| `v2/assets/sprites/titans/*.png`, `v2/assets/sprites/titans.webp` | 거인 14종 전신 그림과 아틀라스 (4종 + 2026-12-02 추가 10종; 금발 1종은 반투명 증기 배경을 색 기준으로 지움) | 대표 제공 (2026-12-02), 이미지 생성 AI 산출물 · 생성 도구 미확인 | 저장소 내부 전용 · 진격의 거인 거인 디자인 기반 2차 창작물(제3자 IP 포함), 외부 배포 전 권리 확인 필요 | `v2/ops/build-cast-atlas.py titan`으로 잘라 320x480 칸 아틀라스로 합성, 가장자리 반투명 잡티 제거 |
| `v2/assets/app.js` 의 마을 대원 움직임 규칙 (자기 자리·한두 걸음 옮기기·산책·마주치면 인사·걷기 그림 2장 교대) | 동작 규칙 | [agent-village](https://github.com/kangCCCC/agent-village) 의 주민 움직임을 참고해 이 저장소 구조에 맞게 다시 작성 (2026-12-02) | MIT License, Copyright (c) 2026 강C | 코드를 그대로 복사하지 않고 규칙만 옮김. 그림 자산은 가져오지 않음 |
