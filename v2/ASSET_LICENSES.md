# V2 Asset Licenses & Provenance

`v2/DESIGN_REQUIREMENTS.md` §5에 따라 V2 PWA에 포함된 시각 자산의 출처와 라이선스를 기록한다.

| 자산 경로 | 종류 | 출처 | 라이선스 | 비고 |
|---|---|---|---|---|
| `v2/assets/crest.svg` | 조사병단 테마 영감 방패·날개 문장 SVG | 본 저장소 V2 구현 과정에서 직접 제작 (Original Vector Artwork) | 저장소 내부 전용 (제3자 저작권 자산 미포함) | 외부 이미지·폰트·라이브러리 미사용 |
| `v2/assets/styles.css` | 조사병단 색채 팔레트·반응형·접근성 스타일시트 | 본 저장소 V2 직접 작성 | 저장소 내부 전용 | `prefers-reduced-motion`, `:focus-visible`, 360px 반응형 준수 |
| `v2/assets/sprites/bg-village.webp` | 병단 마을(대기) 배경 1672x941 | 대표 제공 (2026-12-02), 이미지 생성 AI 산출물 · 생성 도구 미확인 | 저장소 내부 전용 · 진격의 거인 세계관 기반 2차 창작물(제3자 IP 포함), 외부 배포 전 권리 확인 필요 | 원본 PNG를 WebP(q90)로 변환만 함 |
| `v2/assets/sprites/bg-battle.webp` | 거인 토벌 전장(작업 중) 배경 1672x941 | 위와 같음 | 위와 같음 | 원본 PNG를 WebP(q90)로 변환만 함 |
| `v2/assets/sprites/cast/*.png`, `v2/assets/sprites/cast.webp` | 대원 스프라이트(평상복·입체기동) 원본 컷과 아틀라스 | 위와 같음 (19명 각 8자세: 엘빈·리바이·한지·장·미카사·에렌·페트라·오르오·코니·엘드·히스토리아·미케·사샤·모블릿·아르민·애니·라이너·베르톨트·유미르, 2026-12-02) | 위와 같음 (진격의 거인 캐릭터 포함) | `v2/ops/build-cast-atlas.py`로 2칸 시트를 잘라 320x240 칸 아틀라스로 합성 |
| `v2/assets/sprites/titans/*.png`, `v2/assets/sprites/titans.webp` | 거인 14종 전신 그림과 아틀라스 (4종 + 2026-12-02 추가 10종; 금발 1종은 반투명 증기 배경을 색 기준으로 지움) | 대표 제공 (2026-12-02), 이미지 생성 AI 산출물 · 생성 도구 미확인 | 저장소 내부 전용 · 진격의 거인 거인 디자인 기반 2차 창작물(제3자 IP 포함), 외부 배포 전 권리 확인 필요 | `v2/ops/build-cast-atlas.py titan`으로 잘라 320x480 칸 아틀라스로 합성, 가장자리 반투명 잡티 제거 |
| `v2/assets/app.js` 의 마을 대원 움직임 규칙 (자기 자리·한두 걸음 옮기기·산책·마주치면 인사·걷기 그림 2장 교대) | 동작 규칙 | [agent-village](https://github.com/kangCCCC/agent-village) 의 주민 움직임을 참고해 이 저장소 구조에 맞게 다시 작성 (2026-12-02) | MIT License, Copyright (c) 2026 강C | 코드를 그대로 복사하지 않고 규칙만 옮김. 그림 자산은 가져오지 않음 |
