'use strict';

// Cell order in the five-column portrait sheet.
const portraitIds = 'erwin levi hange jean eren connie historia miche sasha moblit petra oluo armin mikasa eld marlowe floch ymir courier annie reiner bertolt'.split(' ');
const scouts = {
 erwin: { id: "erwin", profile: "erwin-smith", name: "엘빈", fullName: "엘빈 스미스", story: "제13대 조사병단 단장" },
 levi: { id: "levi", profile: "levi-ackerman", name: "리바이", fullName: "리바이 아커만", story: "조사병단 병장" },
 hange: { id: "hange", profile: "hans-zoe", name: "한지", fullName: "한지 조에", story: "거인의 생태를 연구한 조사병단 분대장", sprite: "hange-pixel.png" },
 jean: { id: "jean", profile: "jean-kirstein", name: "장", fullName: "장 키르슈타인", story: "104기 동기들의 현장 지휘를 맡는 병사" },
 eren: { id: "eren", profile: "eren-yeager", name: "에렌", fullName: "에렌 예거", story: "미카사·아르민과 벽 밖을 꿈꾼 소년" },
 connie: { id: "connie", profile: "connie-springer", name: "코니", fullName: "코니 스프링거", story: "라가코 마을에서 온 104기" },
 historia: { id: "historia", profile: "historia-reiss-krista-lenz", name: "히스토리아", fullName: "히스토리아 레이스", story: "크리스타 렌즈로 활동했던 조사병단 시절의 모습" },
 miche: { id: "miche", profile: "mike-zacharias", name: "미케", fullName: "미케 자카리아스", story: "뛰어난 후각을 지닌 조사병단 분대장" },
 sasha: { id: "sasha", profile: "sasha-blouse", name: "사샤", fullName: "사샤 브라우스", story: "다우퍼 마을의 사냥꾼 출신 104기" },
 moblit: { id: "moblit", profile: "moblit-berner", name: "모블릿", fullName: "모블릿 베르너", story: "한지를 보좌하는 조사병단 부관" },
 petra: { id: "petra", profile: "petra-ral", name: "페트라", fullName: "페트라 랄", story: "리바이반에서 에렌을 맞이한 선임 조사병" },
 oluo: { id: "oluo", profile: "oluo-bozado", name: "오르오", fullName: "오르오 보자드", story: "리바이를 동경하는 특별작전반 선임병" },
 armin: { id: "armin", profile: "armin-arlert", name: "아르민", fullName: "아르민 알레르토", story: "두 친구에게 벽 밖의 세계를 알려 준 전략가", sprite: "armin-pixel.png" },
 mikasa: { id: "mikasa", profile: "mikasa-ackerman", name: "미카사", fullName: "미카사 아커만", story: "에렌과 함께 자란 104기 수석 졸업생", sprite: "mikasa-pixel.png" },
 eld: { id: "eld", profile: "eld-jinn", name: "엘드", fullName: "엘드 진", story: "페트라와 오르오의 첫 전투를 기억하는 선임병" },
 marlowe: { id: "marlowe", profile: "marlowe-freudenberg", name: "마를로", fullName: "마를로 프로이덴베르크", story: "헌병단에서 조사병단으로 전속한 신병" },
 floch: { id: "floch", profile: "floch-forster", name: "플록", fullName: "플록 포르스터", story: "시간시나구 전투에 참전한 조사병" },
 ymir: { id: "ymir", profile: "ymir", name: "유미르", fullName: "유미르", story: "히스토리아와 가까운 104기 동기" },
 courier: { id: "courier", name: "연락병", fullName: "조사병단 연락병", story: "원정 수송 목록과 보급 짐표를 확인하는 대원" },
 annie: { id: "annie", profile: "annie-leonhart", name: "애니", fullName: "애니 레온하트", story: "아버지에게 배운 격투술을 에렌에게 보여 준 104기 훈련병. 졸업 후 헌병단에 입단했다." },
 reiner: { id: "reiner", profile: "reiner-braun", name: "라이너", fullName: "라이너 브라운", story: "힘든 훈련에서 동료들의 버팀목이 된 104기 차석. 졸업 후 베르톨트와 함께 조사병단에 입단했다." },
 bertolt: { id: "bertolt", profile: "bertolt-hoover", name: "베르톨트", fullName: "베르톨트 후버", story: "여러 훈련을 능숙하게 해낸 104기 3등 졸업생. 라이너와 같은 고향에서 왔고 조사병단에 입단했다." },
};

const cadetMemories = [
 { id:'annie', titan:'여성형 거인', unit:'헌병단', x:18, y:67 },
 { id:'reiner', titan:'갑옷 거인', unit:'조사병단', x:50, y:63 },
 { id:'bertolt', titan:'초대형 거인', unit:'조사병단', x:81, y:67 },
 { id:'eren', titan:'진격의 거인', unit:'조사병단', x:35, y:86 },
 { id:'ymir', titan:'턱 거인', unit:'조사병단', x:66, y:86 }
];

const cityCrews = {
 command: { title: "조사병단 본부", section: "본부", arc: "본부 상주", people: [scouts.erwin, scouts.levi] },
 research: { title: "한지의 연구동", section: "연구동", arc: "부부총괄 · 회의 소집 대기", people: [scouts.hange] },
 press: { title: "보급 인쇄소", section: "프로젝트", arc: "셀프배포", projectName: "셀프배포", ownerId: "jean", people: [scouts.jean] },
 partners: { title: "원정 보급상회", section: "프로젝트", arc: "쿠팡파트너스", projectName: "쿠팡파트너스", ownerId: "eren", people: [scouts.eren] },
 offerwall: { title: "보급표 교환소", section: "프로젝트", arc: "리워드 오퍼월", projectName: "리워드 오퍼월", ownerId: "connie", people: [scouts.connie] },
 autocomplete: { title: "명령서 필사실", section: "프로젝트", arc: "네이버자동완성", projectName: "네이버자동완성", ownerId: "historia", people: [scouts.historia] },
 traffic: { title: "정찰 역참", section: "프로젝트", arc: "쿠팡트래픽", projectName: "쿠팡트래픽", ownerId: "miche", people: [scouts.miche] },
 shopping: { title: "군수품 진열장", section: "프로젝트", arc: "네이버쇼핑", projectName: "네이버쇼핑", ownerId: "sasha", people: [scouts.sasha] },
 web: { title: "원정 설계실", section: "프로젝트", arc: "네이버웹사이트", projectName: "네이버웹사이트", ownerId: "moblit", people: [scouts.moblit] },
 haevi: { title: "병단 정비소", section: "프로젝트", arc: "해비실", projectName: "해비실", ownerId: "petra", people: [scouts.petra] },
 gukbi: { title: "장비 계측실", section: "프로젝트", arc: "국비실", projectName: "국비실", ownerId: "oluo", people: [scouts.oluo] },
 browser: { title: "관측 공방", section: "프로젝트", arc: "안티디텍트", projectName: "안티디텍트", ownerId: "armin", people: [scouts.armin] },
 marketing: { title: "전령 연락소", section: "프로젝트", arc: "셀프마케팅", projectName: "셀프마케팅", ownerId: "mikasa", people: [scouts.mikasa] },
 place: { title: "원정 측량소", section: "프로젝트", arc: "플레이스", projectName: "플레이스", ownerId: "eld", people: [scouts.eld] },
 rail: { title: "동부 철도역", section: "예비 팀", arc: "원정 준비", people: [scouts.marlowe] },
 dock: { title: "원정 보급 부두", section: "예비 팀", arc: "원정 준비", people: [scouts.floch] },
 forest: { title: "숲길 관측소", section: "예비 팀", arc: "원정 준비", people: [scouts.ymir] },
};
