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

;
'use strict';

const projectStreets = [
 { key: 'market', name: '군수 보급로', shops: ["partners","shopping","offerwall"] },
 { key: 'print', name: '명령서 골목', shops: ["press","autocomplete","web"] },
 { key: 'roads', name: '원정 가도', shops: ["traffic","marketing","place"] },
 { key: 'works', name: '병단 정비로', shops: ["haevi","gukbi","browser"] }
];

// One scout at each post. Text describes what the representative can observe.
const crewWorkrooms = {
 partners: { id: "eren", action: "원정 보급상회 근무", observation: "보급품의 견본과 장부를 맞춘다." },
 offerwall: { id: "connie", action: "보급표 교환소 근무", observation: "회수한 교환권을 묶음별로 정리한다." },
 autocomplete: { id: "historia", action: "명령서 필사실 근무", observation: "명령서의 색인과 표제어를 정리한다." },
 traffic: { id: "miche", action: "정찰 역참 근무", observation: "정찰 노선과 연락 시각을 대조한다." },
 shopping: { id: "sasha", action: "군수품 진열장 근무", observation: "보급 명세서와 창고의 물자를 맞춘다." },
 web: { id: "moblit", action: "원정 설계실 근무", observation: "도면에 기록한 관측 지점을 확인한다." },
 haevi: { id: "petra", action: "병단 정비소 근무", observation: "원정 장비의 정비 순서를 확인한다." },
 gukbi: { id: "oluo", action: "장비 계측실 근무", observation: "기록한 눈금과 장비의 기준값을 대조한다." },
 browser: { id: "armin", action: "관측 공방 근무", observation: "관측창으로 같은 표식을 비교한다." },
 marketing: { id: "mikasa", action: "전령 연락소 근무", observation: "지시서와 전달 순서를 대조한다." },
 place: { id: "eld", action: "원정 측량소 근무", observation: "원정 지도의 거리와 방위를 기록한다." },
 rail: { id: "marlowe", action: "원정 준비", observation: "승차권과 편성표를 대조한다." },
 dock: { id: "floch", action: "원정 준비", observation: "다음 수송에 쓸 보급표를 정리한다." },
 forest: { id: "ymir", action: "원정 준비", observation: "숲길의 표식과 관측 수첩을 맞춘다." },
};

;
'use strict';

// Read-only excerpts of scout-office-dev/pilot-runs/code-council-706313ded897.json.
const councilCases = {
 display: {
  title: '금액 표시 점검', route: '이견 1건', ticket: 'FUN-08fce6b6700e4ba4',
  topic: '화면이 금액의 부호를 보존하는가?', opinions: ['유지', '유지', '수정'],
  decision: '세 번째 시험 팀장만 발견한 오류를 재현하니 −7이 7로 표시됐다. 엘빈은 표시 함수 수정과 음수·0·양수 검사를 최종 지시에 넣었다.',
  assignment: '셀프배포 담당 1명에게 배정', review: '팀장 3이 제출본에서 −7, 0, 7을 검증했다.',
  hash: '877340c2457987598736117d5c298333af9fc5b57b14bb337c3f97ca4e0eeb6a'
 },
 guide: {
  title: '도움말 오탈자', route: '의견 일치', ticket: 'FUN-a249ae4a73024f1d',
  topic: '도움말의 오탈자를 고칠까?', opinions: ['진행', '진행', '진행'],
  decision: '세 의견의 수정 범위가 같았다. 엘빈이 곧바로 도움말 수정을 지시했다.',
  assignment: '셀프배포 담당 1명에게 배정', review: '팀장 3이 수정한 파일과 제출본의 바이트를 대조했다.',
  hash: 'bccdb84326caa994690ac892e71007fc8d5fd10726507d17bfe0aa8ab7c0b645'
 },
 policy: {
  title: '환불 반올림 정책', route: '대표 결정 대기', ticket: 'FUN-4a2d6d8d0a69437d',
  topic: '환불 소수점 처리 기준을 누가 정할까?', opinions: ['대표 선택', '대표 선택', '대표 선택'],
  decision: '같은 환불에도 소수점 처리 기준에 따라 고객이 받는 금액이 달라진다. 엘빈이 대표에게 기준 선택을 요청했다.',
  assignment: '대표 선택 전 · 배정 0건'
 }
};

;
// Generated by capture_board.py. Contains only display data.
const villageSnapshot = {
 "catalog": {
  "gpt": {
   "gpt-6.2-sol": {
    "name": "GPT-6.2-Sol",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max",
     "ultra"
    ],
    "default": "low"
   },
   "gpt-6.2-astra": {
    "name": "GPT-6.2-Astra",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max",
     "ultra"
    ],
    "default": "low"
   },
   "gpt-6.1-terra": {
    "name": "GPT-6.1 Terra",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max",
     "ultra"
    ],
    "default": "low"
   },
   "gpt-6.1-sol": {
    "name": "GPT-6.1-Sol",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max",
     "ultra"
    ],
    "default": "low"
   },
   "gpt-6-astra": {
    "name": "GPT-6-Astra",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max",
     "ultra"
    ],
    "default": "medium"
   },
   "gpt-6-sol": {
    "name": "GPT-6-Sol",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max",
     "ultra"
    ],
    "default": "medium"
   },
   "gpt-6-luna": {
    "name": "GPT-6-Luna",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max"
    ],
    "default": "medium"
   },
   "gpt-5.6-sol": {
    "name": "GPT-5.6-Sol",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max",
     "ultra"
    ],
    "default": "low"
   },
   "gpt-5.6-terra": {
    "name": "GPT-5.6-Terra",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max",
     "ultra"
    ],
    "default": "medium"
   },
   "gpt-5.6-luna": {
    "name": "GPT-5.6-Luna",
    "efforts": [
     "low",
     "medium",
     "high",
     "xhigh",
     "max"
    ],
    "default": "medium"
   }
  },
  "deepseek": {
   "deepseek-v4.1-flash": "DeepSeek 4.1 Flash",
   "combo/ds1017": "DeepSeek 4.1 Max"
  },
  "default": {
   "gpt": "gpt-6.2-astra",
   "effort": "xhigh",
   "deepseek": "combo/ds1017"
  }
 },
 "caseA": {
  "ticket": "FOLD-UI-20261124-01:PILOT-71040934",
  "stages": {
   "registered": true,
   "bound": true
  },
  "asOf": "2026-11-28T02:29+09:00"
 }
};

;
'use strict';

const internalGroups = ['맡긴 일','진행 중','확인 대기','완료'];
const internalStages = {
 pending:['맡긴 일','엘빈 접수 · 배정 대기'], assigned:['맡긴 일','직원 배정 · 수신 대기'],
 received:['맡긴 일','직원 수신 · 착수 대기'], started:['진행 중','직원 착수 · 편집 후보표 작성 중'],
 submitted:['확인 대기','직원 제출 · 팀장 3 검수 대기'], reviewed:['확인 대기','팀장 3 검수 통과 · 엘빈 인수 대기'],
 rejected:['확인 대기','팀장 3 반려 · 수정 대기'], accepted:['완료','엘빈 인수 완료']
};

// Both desktop boards subscribe to the same read-only, server-verified mailbox snapshot.
function watchInternalCase(onChange) {
 const operating = document.documentElement.hasAttribute('data-operating-case-a');
 const source = operating ? '운영 원장' : '내부 수신함';
 let previous;
 async function read() {
  let record = null, status;
  try {
   const response = await fetch(operating ? '/api/village/operating-case-a' : '/api/village/case-a', {
    cache:'no-store', credentials:'omit', redirect:'error', signal:AbortSignal.timeout(5000)
   });
   if (!response.ok) throw new Error('read failed');
   const view = await response.json();
   if (operating && view.source !== 'operating') throw new Error('wrong ledger');
   record = view.record;
   if (record !== null && !(record?.ticket === 'FOLD-UI-20261124-01:PILOT-71040934' &&
       record.project === 'selfpost-py' && Array.isArray(record.stages) && record.stages.length &&
       record.stages.every(step => Object.hasOwn(internalStages,step.kind) &&
        (Number.isFinite(step.at) || (operating && step.at === null))))) {
    throw new Error('unexpected case record');
   }
   status = record ? '시험 A · '+source+' 연결' : '시험 A · '+source+'에 접수 기록 없음';
  } catch {
   record = null;
   status = '시험 A · '+source+' 기록을 확인할 수 없음';
  }
  const next = JSON.stringify([record,status]);
  if (next !== previous) {
   previous = next;
   onChange(record,status);
  }
  window.setTimeout(read,2000);
 }
 read();
}

function internalTrail(stages, className, showDigest=true) {
 const trail = document.createElement('ol');
 trail.className = className;
 for (const step of stages) {
  const row = document.createElement('li');
  const label = document.createElement('strong');
  label.textContent = internalStages[step.kind][1];
  row.append(label);
  if (Number.isFinite(step.at)) {
   const time = document.createElement('time');
   const at = new Date(step.at*1000);
   time.dateTime = at.toISOString();
   time.textContent = at.toLocaleString('ko-KR');
   row.append(document.createElement('br'), time);
  }
  if (showDigest && step.sha256) {
   const digest = document.createElement('code');
   digest.textContent = step.sha256;
   row.append(document.createElement('br'), 'candidates.csv · SHA-256 ', digest);
  }
  trail.append(row);
 }
 return trail;
}

;
'use strict';
(() => {
 const $ = id => document.getElementById(id);
 const asset = p => (window.GATE_MEDIA && window.GATE_MEDIA[p]) || p;

 const typePanel = $('typePanel');
 const fontNames = {paper:'페이퍼로지',pret:'프리텐다드',gal:'갈무리11'};
 const fontFamilies = {paper:'OfficePaper',pret:'OfficePret',gal:'OfficeGal'};
 const fontKey = 'gate017-typeface';
 let typeOpener = null, fontTicket = 0;
 const validFont = key => Object.prototype.hasOwnProperty.call(fontNames, key);
 function applyFont(key, persist = false) {
  if (!validFont(key)) return;
  document.documentElement.dataset.typeface = key;
  document.querySelectorAll('[data-font-choice]').forEach(button => button.setAttribute('aria-pressed', String(button.dataset.fontChoice === key)));
  if (persist) { try { localStorage.setItem(fontKey, key); } catch (_) {} }
  const ticket = ++fontTicket;
  $('typeStatus').textContent = fontNames[key] + ' · 로컬 서체 확인 중';
  if (!document.fonts) { $('typeStatus').textContent = fontNames[key] + ' · 이 브라우저에서는 서체 로드를 확인할 수 없어요.'; return; }
  const family = fontFamilies[key];
  Promise.all([document.fonts.load('400 16px "' + family + '"', '기록 GATE 017'), document.fonts.load('700 24px "' + family + '"', '성벽도시')]).then(faces => {
   if (ticket !== fontTicket) return;
   $('typeStatus').textContent = fontNames[key] + (faces.every(list => list.length > 0) ? ' · 로컬 서체 적용 / 본문 400 · 제목 700' : ' · 서체 파일을 확인해 주세요. 지금은 시스템 대체 글꼴입니다.');
  }).catch(() => { if (ticket === fontTicket) $('typeStatus').textContent = fontNames[key] + ' · 서체 파일을 읽지 못해 시스템 대체 글꼴로 표시합니다.'; });
 }
 let initialFont = 'paper';
 try { const saved = localStorage.getItem(fontKey); if (validFont(saved)) initialFont = saved; } catch (_) {}
 const seedFont = new URLSearchParams(location.search).get('font');
 if (validFont(seedFont)) initialFont = seedFont;
 applyFont(initialFont);
 ['typeGateOpen','typeWorldOpen'].forEach(id => { $(id).onclick = () => {
  typeOpener = $(id);
  typePanel.showModal();
  typePanel.querySelector('[aria-pressed="true"]').focus();
 }; });
 document.querySelectorAll('[data-font-choice]').forEach(button => { button.onclick = () => applyFont(button.dataset.fontChoice, true); });
 $('typeClose').onclick = () => typePanel.close();
 typePanel.addEventListener('close', () => { if (typeOpener && typeOpener.isConnected) typeOpener.focus(); });
 $('typeSampleButton').onclick = () => { $('typeSampleStatus').textContent = '견본 확인 · 실제 업무에는 반영되지 않습니다.'; };
 window.addEventListener('storage', event => { if (event.key === fontKey && validFont(event.newValue)) applyFont(event.newValue); });

 const stillPath = asset('assets/gate-still.webp');
 if (stillPath !== $('gateStill').getAttribute('src')) $('gateStill').src = stillPath;
 const specimen = { title:'봄 엽서 4장 세트', original:'18,000원', draft:'18,800원', revision:'18,000원', review:'독립 검수 없음', receipt:'수신 없음' };
 const erwinLine = '<p class="dispatch-line">“내게 요청을 주게. 리바이와 먼저 검토하고, 이견이 남으면 한지를 부르지.”</p>';
 const dispatchResult = `<div class="dispatch-result"><div><h3>업무 결과</h3><small>${specimen.title}</small></div>
  <strong><small>수정안</small> ${specimen.revision}</strong></div>
  <p class="dispatch-state">${specimen.review} · ${specimen.receipt}</p>`;
 const reviewSlot = '<section class="review-strip" data-review-slot aria-label="대표가 확인할 일"></section>';
 const commission = { mode:null, memo:'', review:'none' };
 $('dispatchBody').innerHTML = erwinLine + reviewSlot + dispatchResult;
 const proof = `<p class="folio-id">모의 원고 · 견본 017</p>
  <h3 class="manuscript">${specimen.title}</h3>
  <dl class="price-ledger"><div><dt>원본 가격표</dt><dd>${specimen.original}</dd></div>
  <div><dt>초안</dt><dd>${specimen.draft}</dd></div>
  <div class="revision"><dt>수정안</dt><dd>${specimen.revision}</dd></div></dl>
  <p class="review-state">${specimen.review} <span>·</span> ${specimen.receipt}</p>`;
 const crewSprite = person => person.sprite || 'residents/' + person.id + '.png';
 function resident(id, point) {
  const person = scouts[id];
  return {id, name:person.name, sprite:crewSprite(person), ...point};
 }
 const back = {name:'집합 광장으로 →', x:86, y:32, to:'plaza'};
 const cadetPoints = cadetMemories.map(({id,titan,unit,x,y}) => resident(id,{
  bubble:titan,x,y,height:y > 80 ? 29 : 24,
  lines:[scouts[id].fullName + ' · ' + titan + ' / 졸업 후 ' + unit + '. ' + scouts[id].story]
 }));
 const places = {
  cadets:{name:'104기 훈련장',image:'cadet-field',welcome:'졸업 전, 같은 마당에서 훈련하던 다섯 동기. 이름표를 누르면 훈련 수첩의 인물 기록을 읽을 수 있습니다.',points:[...cadetPoints,back]},
  plaza:{name:'조사병단 주둔지', image:'scout-yard', welcome:'북쪽은 지휘 본부, 서쪽은 인쇄소입니다. 대원을 선택하면 근무 기록을 펼칩니다.', points:[
   resident('levi',{bubble:'부총괄',x:35,y:46,height:15,to:'command'}),
   resident('erwin',{bubble:'총괄',x:50,y:46,height:16,action:'message'}),
   resident('hange',{bubble:'연구동',x:65,y:46,height:15,to:'research'}),
   ...cadetPoints.map(point => ({...point,height:19})),
   resident('armin',{bubble:'지도 확인',x:84,y:90,height:19,lines:['아르민이 지도에 다음 관측 위치를 표시한다.']}),
   {name:'북편 · 지휘 본부',x:50,y:23,to:'command',doorway:true},
   {name:'서편 · 보급 인쇄소',x:11,y:49,to:'press',doorway:true},
   {name:'동편 · 병단 거리',x:88,y:49,action:'streets',doorway:true}
  ]},
  command:{name:cityCrews.command.title,image:'scout-command',welcome:'지도탁자에는 엘빈과 리바이의 자리 두 개가 있습니다. 대표의 요청은 엘빈 단장이 접수합니다.',points:[
   resident('erwin',{bubble:'총괄 · 의뢰',x:40,y:81,height:29,action:'message'}),
   resident('levi',{bubble:'부총괄',x:64,y:78,height:26,lines:['리바이가 엘빈의 초안과 현장 조건을 대조한다. 의견이 다르면 두 사람이 먼저 회의한다.']}),back]},
  research:{name:cityCrews.research.title,image:'scout-research',welcome:'한지가 현장 기록을 살피는 연구동입니다. 본부의 두 의견이 좁혀지지 않을 때 3인 회의에 합류합니다.',points:[
   resident('hange',{bubble:'부부총괄 · 연구',x:52,y:81,height:28,lines:['한지가 관측 결과를 정리한다. 엘빈과 리바이가 합의하지 못하면 회의에 합류해 결론을 함께 낸다.']}),back]},
  press:{name:cityCrews.press.title,image:'press-empty',welcome:'서로 다른 활자를 장이 교정쇄와 대조합니다. 책상 위에는 견본 017이 펼쳐져 있습니다.',points:[
   resident('jean',{workStrip:'at-work/jean.png',bubble:'활자 대조',x:34,y:84,height:27,lines:['장이 초안 18,800원과 원본 18,000원을 나란히 놓고 활자를 대조한다.']}),
   {name:'책상 · 교정쇄',x:46,y:57,lines:['교정쇄 견본 017 · 초안 18,800원 → 수정안 18,000원.']},{name:'기록청으로 →',x:15,y:34,to:'records'},back]},
  records:{name:'병단 기록청',image:'records-empty',welcome:'창가에 원본 가격표와 봉인된 원고가 보관돼 있습니다.',points:[
   resident('mikasa',{workStrip:'at-work/mikasa-records.png',frames:4,bubble:'원본 대조',x:35,y:88,height:32,lines:['미카사가 원본을 들어 초안의 같은 줄과 맞춘다. 견본 017의 독립 검수 기록은 비어 있다.']}),
   {name:'두 봉랍 · 원본 자료',x:16,y:65,action:'archive'},{name:'보급항으로 →',x:70,y:50,to:'port'}]},
  port:{name:'조사병단 보급항',image:'port-empty',welcome:'원정대 연락병이 보급 수레의 짐표를 확인합니다.',points:[
   resident('courier',{workStrip:'at-work/courier-port.png',frames:4,bubble:'짐표 확인',x:54,y:85,height:32,lines:['조사병단 연락병이 짐표를 들어 수송 목록과 맞춘다. 견본 017은 같은 프로젝트의 업무라 항구 인계 대상에서 빠져 있다.']}),
   {name:'수송 목록',x:39,y:67,lines:['견본 017 · 수신 기록 없음.']},back]}
 };
 for (const [key, post] of Object.entries(crewWorkrooms)) {
  const crew = cityCrews[key];
  places[key] = {name:crew.title,image:'workrooms/' + key,welcome:crew.title + ' · ' + post.observation,points:[
   resident(post.id,{x:48,y:84,height:28,bubble:post.action,lines:[post.observation]}),
   {name:'병단 거리로 →',x:88,y:28,action:'streets'}]};
 }
 let place = 'plaza', active = null, line = 0, lastShop = null, returnToStreet = false;
 const projectKeys = projectStreets.flatMap(street => street.shops);
 const reserveKeys = Object.keys(cityCrews).filter(key => cityCrews[key].section === '예비 팀');
 function projectOwner(key) {
  return cityCrews[key].people.find(person => person.id === cityCrews[key].ownerId);
 }
 const reserveStreet = { key:'reserve', shops:reserveKeys };
 const shopDoors = new Map();
 $('projectLegend').textContent = '프로젝트 ' + projectKeys.length + '곳 · 건물을 누르면 올인원 담당자 한 명의 작업장을 방문합니다.';
 for (const street of [...projectStreets, reserveStreet]) {
  const row = document.createElement('div');
  row.className = 'street-fronts';
  const panorama = new Image();
  panorama.alt = '';
  panorama.src = asset('assets/streets/' + (street === reserveStreet ? 'scout-roads' : 'scout-' + street.key) + '.webp');
  row.append(panorama);
  for (const key of street.shops) {
   const door = document.createElement('button');
   door.type = 'button';
   door.dataset.shop = key;
   const crew = cityCrews[key];
   const address = [crew.projectName, crew.title].filter(Boolean).join(' · ');
   door.setAttribute('aria-label', address + ' 들어가기');
   if (street === reserveStreet) door.setAttribute('aria-describedby', 'reserveTitle');
   const sign = document.createElement('span');
   sign.textContent = address;
   door.append(sign);
   door.onclick = () => { lastShop = key; visit(key, true); };
   shopDoors.set(key, door);
   row.append(door);
  }
  if (street === reserveStreet) {
   $('reserveGrounds').append(row);
  } else {
   const district = document.createElement('section');
   const heading = document.createElement('h3');
   heading.textContent = street.name;
   heading.id = 'district-' + street.key;
   district.setAttribute('aria-labelledby', heading.id);
   district.append(heading, row);
   $('districts').append(district);
  }
 }
 function placeKind(key) {
  if (key === 'cadets') return '104기 훈련병단 · 졸업 전 회상';
  if (key === 'command') return '본부 상주 2명 · 총괄과 부총괄';
  if (key === 'research') return '부부총괄 · 별도 연구동';
  if (key === 'records' || key === 'port') return '공용 거점';
  if (!shopDoors.has(key)) return '';
  const count = cityCrews[key].people.length;
  return reserveKeys.includes(key) ? '예비 대원 ' + count + '명 · 프로젝트 미배정' : cityCrews[key].projectName + ' 담당 · ' + projectOwner(key).name;
 }
 function openStreets() {
  if (shopDoors.has(place)) lastShop = place;
  if (place !== 'plaza') visit('plaza');
  const focus = shopDoors.get(lastShop) || $('streetTitle');
  focus.focus({preventScroll:true});
  (shopDoors.has(lastShop) ? focus.closest('section') : $('streetAtlas')).scrollIntoView({block:'start'});
 }
 $('streetJump').onclick = openStreets;
 $('plazaWalk').onclick = () => visit('plaza', false, true);
 const notes = new Set();
 function assemblyMember(person, caption, label, select) {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'assembly-member';
  button.setAttribute('aria-label', label);
  const figure = new Image();
  figure.src = asset('assets/' + crewSprite(person));
  figure.alt = '';
  figure.style.setProperty('--breath-delay', (-portraitIds.indexOf(person.id) * 0.37) + 's');
  const name = document.createElement('strong');
  name.textContent = person.name;
  const role = document.createElement('small');
  role.textContent = caption;
  button.append(figure, name, role);
  button.onclick = select;
  return button;
 }
 $('assemblyCount').textContent = '본부 상주 2명 · 연구동 1명 · 프로젝트 담당 ' + projectKeys.length + '명';
 $('commandLine').append(
  assemblyMember(scouts.levi,'부총괄 · 본부','리바이 본부 근무 보기',() => visit('command')),
  assemblyMember(scouts.erwin,'총괄 · 본부','총괄 엘빈에게 의뢰',message)
 );
 $('researchLine').append(assemblyMember(scouts.hange,'부부총괄 · 연구동','한지 연구동 보기',() => visit('research')));
 for (const key of projectKeys) {
  const person = projectOwner(key);
  const crew = cityCrews[key];
  const member = assemblyMember(person, crew.projectName, person.name + ' 업무 보기', () => inspectDuty(key));
  member.dataset.project = key;
  member.setAttribute('aria-controls','dutyInspector');
  const status=document.createElement('small'); status.className='duty-status';
  member.append(status);
  $('projectLine').append(member);
 }
 for (const {id, titan, unit} of cadetMemories) {
  if (projectKeys.some(key => cityCrews[key].ownerId === id)) continue;
  const person = scouts[id];
  const button = assemblyMember(person, '104기 동기', person.name + ' 인물 기록 보기', () => {
   showPanel(person.fullName, '<p class="folio-id"></p><p class="cadet-story"></p>', 'cadet');
   $('panelBody').querySelector('.folio-id').textContent = '104기 · ' + titan + ' · 졸업 후 ' + unit;
   $('panelBody').querySelector('.cadet-story').textContent = person.story;
  });
  button.setAttribute('aria-haspopup', 'dialog');
  $('cadetLine').append(button);
 }
 function caseButton(key, compact = false) {
  const record = councilCases[key];
  const button = document.createElement('button');
  button.type = 'button';
  button.dataset.case = key;
  button.textContent = record.title;
  if (!compact) {
   const route = document.createElement('small');
   route.textContent = record.route;
   button.append(route);
  }
  return button;
 }
 for (const key of Object.keys(councilCases)) $('caseLinks').append(caseButton(key));
 function openCase(key) {
  const record = councilCases[key];
  const status = record.hash ? '엘빈 인수' : '대표 결정 대기';
  showPanel('이전 검수 시험 기록', '<nav class="case-tabs" aria-label="시험 업무 선택"></nav><p class="folio-id">이전 3팀장 방식 · ' + record.ticket +
   '</p><h3 class="manuscript" id="caseTitle" tabindex="-1">' + record.title + '</h3><p class="case-topic">' + record.topic + '</p><h4>세 팀장의 독립 의견</h4><div class="case-votes"></div>' +
   '<h4>엘빈의 판단 · ' + record.route + '</h4><p>' + record.decision + '</p><h4>직원 배정</h4><p>' + record.assignment + '</p>' +
   (record.hash ? '<h4>제출본 검수와 인수</h4><p>' + record.review + ' 엘빈이 같은 업무번호·같은 제출본을 인수했다.</p><details><summary>검수·인수본 SHA-256</summary><code>' + record.hash + '</code></details>' : '<p class="fine">검수와 인수는 배정 이후 단계입니다.</p>') +
   '<footer class="case-footer">' + status + ' · 로컬 시험 역할</footer>', 'casebook');
  for (const id of Object.keys(councilCases)) {
   const button = caseButton(id, true);
   if (id === key) button.setAttribute('aria-current', 'true');
   $('panelBody').querySelector('.case-tabs').append(button);
  }
  record.opinions.forEach((opinion, index) => {
   
   const row = document.createElement('div');
   const name = document.createElement('small'); name.textContent = '시험 팀장 ' + (index + 1);
   const vote = document.createElement('strong'); vote.textContent = opinion;
   row.append(name, vote);
   $('panelBody').querySelector('.case-votes').append(row);
  });
  $('panel').scrollTop = 0;
  $('caseTitle').focus({preventScroll:true});
 }
 document.addEventListener('click', event => {
  const trigger = event.target.closest('button[data-case]');
  if (trigger && Object.hasOwn(councilCases, trigger.dataset.case)) openCase(trigger.dataset.case);
 });
 $('parallelOpen').onclick = () => {
  showPanel('한 직원의 병렬 업무', '<p class="folio-id">셀프배포 · 로컬 코드 시험 A·B·C</p><h3 class="manuscript">장 한 명의 작업표</h3>' +
   '<dl class="parallel-ledger"><div><dt>A · 주문 계산</dt><dd>주문 계산 함수를 수정한다.</dd></div><div><dt>B · 도움말</dt><dd>A와 다른 파일의 오탈자를 동시에 고친다.</dd></div>' +
   '<div><dt>C · 환불</dt><dd>안내문을 먼저 고친다. A의 함수를 읽는 환불 코드만 기다렸다가 A가 끝나면 재개한다.</dd></div></dl>' +
   '<p>각 업무는 자기 번호로 제출된다. 다른 팀장이 그 제출본을 검수하면 엘빈이 같은 번호로 인수한다.</p>', 'casebook');
 };
 function showPanel(title, html, kind = '') {
  $('panel').dataset.kind = kind;
  $('panelTitle').textContent = title;
  $('panelBody').innerHTML = html;
  if (!$('panel').open) $('panel').showModal();
 }
 $('panelClose').onclick = () => $('panel').close();
 function setFace(element, id) {
  const cell = portraitIds.indexOf(id);
  element.hidden = cell < 0;
  if (cell < 0) return;
  const rows = Math.ceil(portraitIds.length / 5);
  element.style.backgroundSize = '500% ' + (rows * 100) + '%';
  element.style.backgroundPosition = (cell % 5 * 25) + '% ' + (Math.floor(cell / 5) * 100 / (rows - 1)) + '%';
 }
 const deliveryNames = { draft:'시안 먼저', final:'완성본 요청' };
 function renderReviewSlots() {
  for (const slot of document.querySelectorAll('[data-review-slot]')) {
   const pending = commission.review === 'requested';
   slot.classList.toggle('has-request', pending);
   slot.innerHTML = '<h3>대표가 확인할 일</h3>' + (pending
    ? '<button type="button">봄 엽서 초안 확인 →</button>'
    : '<span>' + (commission.review === 'seen' ? '초안 열람함 · 남은 요청 없음' : '도착한 요청 없음') + '</span>');
   if (pending) slot.querySelector('button').onclick = () => openReview(slot);
  }
 }
 function openReview(slot) {
  const fromNotebook = $('panel').contains(slot);
  showPanel('대표 시안 확인', '<p class="folio-id">견본 017 · 엘빈의 의뢰 쪽지</p><h3 class="manuscript">' + specimen.title + '</h3>' +
   '<dl class="price-ledger"><div><dt>초안에 적힌 값</dt><dd>' + specimen.draft + '</dd></div><div><dt>원본 가격표</dt><dd>' + specimen.original + '</dd></div></dl>' +
   '<p class="review-state">' + specimen.review + ' · ' + specimen.receipt + '</p><button type="button" class="ink-action" id="markRead">초안 열람 표시</button>', 'review');
  $('markRead').focus({preventScroll:true});
  $('markRead').onclick = () => {
   commission.review = 'seen';
   renderReviewSlots();
   if (fromNotebook) {
    openNotebook();
    $('panelClose').focus();
   } else {
    $('panel').close();
    $('dispatchTitle').focus({preventScroll:true});
   }
  };
 }
 // A code request selects one GPT seat and one DeepSeek seat at intake.
 const catalog = villageSnapshot.catalog;
 const modelKey = 'scout-office-code-models-v2';
 let defaultModels = {...(catalog.selected || catalog.default)};
 function validSelection(choice) {
  return !!choice && Object.hasOwn(catalog.gpt,choice.gpt) &&
   catalog.gpt[choice.gpt].efforts.includes(choice.effort) && Object.hasOwn(catalog.deepseek,choice.deepseek);
 }
 try {
  const saved = JSON.parse(localStorage.getItem(modelKey));
  if (validSelection(saved)) defaultModels = {gpt:saved.gpt,effort:saved.effort,deepseek:saved.deepseek};
 } catch {}
 function selectionLabel(choice) {
  if (!validSelection(choice)) return '사용 가능한 조합을 확인할 수 없습니다.';
  return catalog.gpt[choice.gpt].name + ' / ' + choice.effort + ' · ' + catalog.deepseek[choice.deepseek];
 }
 function modelPicker(container, prefix, choice) {
  container.replaceChildren();
  function field(key, title) {
   const label=document.createElement('label'); label.textContent=title;
   const select=document.createElement('select'); select.id=prefix + key; label.htmlFor=select.id;
   label.append(select); container.append(label);
   return select;
  }
  const gpt=field('Gpt','GPT 모델'), effort=field('Effort','GPT 사고 수준'), deepseek=field('Deepseek','DeepSeek 모델');
  for (const [id,model] of Object.entries(catalog.gpt)) gpt.add(new Option(model.name,id));
  for (const [id,name] of Object.entries(catalog.deepseek)) deepseek.add(new Option(name,id));
  gpt.value=choice.gpt; deepseek.value=choice.deepseek;
  function levels(preferred) {
   const model=catalog.gpt[gpt.value];
   effort.replaceChildren(...(model?.efforts || []).map(level => new Option(level,level)));
   if (model) effort.value=model.efforts.includes(preferred) ? preferred : model.default;
  }
  levels(choice.effort);
  gpt.onchange=() => levels(effort.value);
  return () => ({gpt:gpt.value,effort:effort.value,deepseek:deepseek.value});
 }
 function modelSettings() {
  showPanel('코드 업무 모델 설정', '<p class="folio-id">셀프배포 · PC 로컬 훈련</p><h3 class="manuscript">다음 업무의 기본 조합</h3><p>코드 업무를 접수할 때 두 모델의 조합을 기록합니다. 이미 접수한 업무는 당시 선택을 유지합니다.</p><form id="modelForm"><div class="model-options" id="defaultModelFields"></div><footer><button type="submit" class="ink-action">이 브라우저에 기본값 저장</button><span role="status" id="modelStatus"></span></footer></form>', 'models');
  const read=modelPicker($('defaultModelFields'),'default',defaultModels);
  $('modelForm').onsubmit=event => {
   event.preventDefault();
   const choice=read();
   if (!validSelection(choice)) { $('modelStatus').textContent='사용 가능한 조합을 선택하세요.'; return; }
   defaultModels=choice;
   try { localStorage.setItem(modelKey,JSON.stringify(choice)); $('modelStatus').textContent='다음 연습 의뢰부터 적용합니다.'; }
   catch { $('modelStatus').textContent='현재 탐방에서만 적용합니다.'; }
  };
 }
 $('modelOpen').onclick = modelSettings;
 $('deskOrder').onclick = message;
 const orders = [];
 let selectedOrder = null;
 let inspectedProject = null;
 let inspectedTicket = null;
 let inspectorOpener = null;
 const dutyGroups = internalGroups;
 let internalRecord=null, internalStatus='';
 function internalEntry() {
  if (!internalRecord) return null;
  const stage=internalStages[internalRecord.stages.at(-1).kind];
  return {key:internalRecord.worker ? 'press' : null, group:stage[0], note:stage[1], id:internalRecord.ticket,
   title:internalRecord.title, source:'내부 시험 A', open:showInternalRecord};
 }
 function showInternalRecord() {
  showPanel('시험 A · 내부 업무 기록','','internal-case');
  const body=$('panelBody'), record=internalRecord;
  if (!record) { body.textContent=internalStatus || '내부 수신 기록을 확인하는 중입니다.'; return; }
  const title=document.createElement('h3'); title.textContent=record.title;
  const identity=document.createElement('p');
  identity.textContent=record.ticket + ' · 판본 ' + record.revision + ' · 배정 회차 ' + record.generation;
  body.append(title,identity,internalTrail(record.stages,'order-trail'));
 }
 const fixtureDuties = Object.entries(councilCases).map(([key, record]) => ({
  key:record.hash ? 'press' : null, group:record.hash ? '완료' : '확인 대기', id:record.ticket, title:record.title,
  note:record.hash ? '팀장 3 검수 · 엘빈 인수' : '엘빈 · 대표 결정 대기 · 직원 미배정',
  source:'이전 로컬 시험', open:() => openCase(key)
 }));
 function dutyEntries() {
  return [...orders].reverse().map(order => ({
   key:order.key, group:'맡긴 일', id:'훈련 ' + order.number, title:order.text, source:'이번 연습',
   note:'엘빈이 배정 · ' + order.created.toLocaleTimeString('ko-KR', {hour:'2-digit',minute:'2-digit'}),
   open:() => { selectedOrder=order; message(); $('orderReceipt').querySelector('h4').focus(); }
  })).concat(internalRecord ? [internalEntry()] : [], fixtureDuties);
 }
 function dutyCard(entry, caption, action) {
  const button=document.createElement('button');
  button.type='button'; button.className='duty-card';
  button.dataset.ticket=entry.id;
  const title=document.createElement('strong'); title.textContent=entry.title;
  const detail=document.createElement('small'); detail.textContent=caption;
  button.append(title,detail);
  button.onclick=action;
  return button;
 }
 const caseA=villageSnapshot.caseA;
 const evidence=caseA.stages;
 const asOf=caseA.asOf.slice(5,16).replace('-', '.').replace('T', ' ') + ' KST';
 const startState=evidence.started ? '착수 확인' : evidence.received ? '수신 확인 · 착수 대기' : '착수 기록 없음';
 const replyState=evidence.reply === 'sent' ? '원문 답장 확인' : evidence.reply === 'unconfirmed' ? '전송 확인 보류' : '답장 확인 대기';
 function addReading(list,title,value,verified=false) {
  const row=document.createElement('div'), term=document.createElement('dt'), detail=document.createElement('dd');
  term.textContent=title; detail.textContent=value;
  if (verified) row.className='verified';
  row.append(term,detail); list.append(row);
 }
 $('boardDate').textContent='셀프배포 · 시험 A 원장 · ' + asOf;
 $('boardDispatch').textContent=evidence.accepted ? '검수한 제출본을 인수했습니다.' :
  evidence.submitted ? '제출본이 들어왔습니다. 검수와 인수 기록을 확인하세요.' :
  evidence.started ? '장이 작업에 착수했습니다.' : evidence.assigned ? '장에게 배정했습니다. 직원의 착수 기록을 기다립니다.' :
  evidence.bound ? '전용 직원이 연결됐습니다. 장에게 배정되기를 기다립니다.' : '전용 직원의 등록과 연결을 확인하고 있습니다.';
 const activeState=evidence.accepted ? '종료' : evidence.rejected ? '수정 대기' : evidence.reviewed ? '엘빈 인수 대기' :
  evidence.submitted ? '팀장 3 검수 대기' : evidence.started ? '장 작업 중' : evidence.assigned ? startState : '배정 대기';
 addReading($('boardSummary'),'진행 상태',activeState);
 addReading($('boardSummary'),'대표 확인',evidence.ownerDecision ? '결정 요청 있음' : '요청 기록 없음');
 addReading($('boardSummary'),'업무 결과',evidence.accepted ? '엘빈 인수 확인' : evidence.submitted ? '제출본 도착' : '제출 기록 없음');
 addReading($('boardSummary'),'엘빈 방 답장',replyState,evidence.reply === 'sent');
 setFace($('pressProofFace'),projectOwner('press').id);
 $('pressProofOpen').onclick=() => inspectDuty('press');
 $('crewJump').onclick=() => { $('assemblyTitle').tabIndex=-1; $('assemblyTitle').focus(); $('assemblyTitle').scrollIntoView({block:'start'}); };
 function showOperatingProof() {
  const proof=$('operatingProof');
  proof.replaceChildren();
  const stamp=document.createElement('p'); stamp.textContent='운영 원장 · ' + asOf;
  const list=document.createElement('dl');
  addReading(list,'전용 직원',evidence.bound ? '등록 · 세션 연결' : evidence.registered ? '등록 확인' : '등록 미확인',evidence.registered);
  addReading(list,'실제 배정',evidence.assigned ? '배정 확인' : '배정 대기',evidence.assigned);
  addReading(list,'직원 수신',evidence.received ? '수신 확인' : '수신 기록 없음',evidence.received);
  addReading(list,'실제 착수',startState,evidence.started);
  addReading(list,'직원 제출',evidence.submitted ? '제출본 확인' : '미제출',evidence.submitted);
  addReading(list,'팀장 3 검수',evidence.reviewed ? '통과' : evidence.rejected ? '반려 · 수정 대기' : '검수 대기',evidence.reviewed);
  addReading(list,'엘빈 인수',evidence.accepted ? '인수 확인' : '인수 대기',evidence.accepted);
  addReading(list,'원래 엘빈 방 답장',replyState,evidence.reply === 'sent');
  proof.append(stamp,list);
  if (evidence.reply === 'unconfirmed') {
   const note=document.createElement('small'); note.textContent='원문 회신을 대조할 때까지 자동 재전송을 보류합니다.'; proof.append(note);
  }
  const ref=document.createElement('details'), summary=document.createElement('summary');
  summary.textContent='업무번호·제출 근거'; ref.append(summary,document.createTextNode(caseA.ticket));
  if (evidence.hash) ref.append(document.createElement('br'),document.createTextNode('SHA-256 ' + evidence.hash));
  proof.append(ref);
 }
 showOperatingProof();
 function inspectDuty(key, ticket = null, focus = true) {
  if (focus) {
   inspectorOpener=document.activeElement;
   $('dutyArchive').open=key !== 'press' || ticket !== null;
  }
  inspectedProject=key;
  inspectedTicket=ticket;
  const person=projectOwner(key);
  const entries=dutyEntries().filter(entry => entry.key === key);
  $('commandDesk').hidden=true; $('dutyInspector').hidden=false;
  setFace($('dutyFace'), person.id);
  $('dutyName').textContent=person.fullName;
  $('dutyScope').textContent=cityCrews[key].projectName + (key === 'press' ? ' 담당 · 시험 A' : ' 담당 · 실직원 상태 미연결');
  if (key === 'press' && internalRecord?.worker) $('dutyScope').textContent += ' · 내부 기록 · ' + internalEntry().note;
  $('operatingProof').hidden=key !== 'press';
  const history=$('dutyHistory'); history.replaceChildren();
  if (!entries.length) history.textContent='이 대원에게 배정된 로컬 업무 기록이 없습니다.';
  for (const entry of entries) {
   const card=dutyCard(entry,entry.source + ' · ' + entry.id + ' · ' + entry.note,entry.open);
   if (entry.id === ticket) card.setAttribute('aria-current','true');
   history.append(card);
  }
  $('dutyRoom').onclick=() => visit(key);
  for (const member of $('projectLine').children) member.setAttribute('aria-pressed',String(member.dataset.project === key));
  if (focus) {
   const target=history.querySelector('[aria-current]') || $('dutyName');
   target.focus();
   if (window.matchMedia('(max-width:960px)').matches) target.scrollIntoView({block:'start'});
  }
 }
 $('dutyBack').onclick=() => {
  const member=$('projectLine').querySelector('[aria-pressed="true"]');
  member?.setAttribute('aria-pressed','false');
  inspectedProject=null; $('dutyInspector').hidden=true; $('commandDesk').hidden=false;
  (inspectorOpener?.isConnected ? inspectorOpener : member)?.focus();
 };
 function refreshDutyBoard() {
  const entries=dutyEntries(), board=$('dutyGroups');
  const closed=new Set([...board.children].filter(group => !group.open).map(group => group.dataset.group));
  board.replaceChildren();
  for (const name of dutyGroups) {
   const items=entries.filter(entry => entry.group === name);
   const group=document.createElement('details'); group.dataset.group=name; group.open=!closed.has(name);
   const heading=document.createElement('summary'); heading.textContent=name + ' · ' + items.length; group.append(heading);
   for (const entry of items) {
    const owner=entry.key ? projectOwner(entry.key).name : '미배정';
    const caption=[owner,entry.source,entry.id];
    if (entry.id === internalRecord?.ticket) caption.push(entry.note);
    group.append(dutyCard(entry,caption.join(' · '),
     entry.key ? () => inspectDuty(entry.key,entry.id) : entry.open));
   }
   board.append(group);
  }
  for (const member of $('projectLine').children) {
   const personal=entries.filter(entry => entry.key === member.dataset.project);
   const pending=personal.filter(entry => entry.source === '이번 연습');
   const internal=member.dataset.project === 'press' && internalRecord?.worker ? internalEntry() : null;
   let status='실상태 미연결';
   if (internal && internal.group !== '완료') status='시험 A · ' + internal.note;
   else if (pending.length) status='연습 배정 ' + pending.length + '건 · ' + pending[0].title;
   else if (internal) status='시험 A · ' + internal.note;
   else if (personal.length) status='시험 기록 · ' + personal[0].title;
   if (member.dataset.project === 'press') status='운영 · ' + activeState + (internal ? ' / 내부 시험 A · ' + internal.note : '');
   const badge=member.querySelector('.duty-status');
   badge.textContent=status; badge.title=status;
   member.setAttribute('aria-label',projectOwner(member.dataset.project).name + ' 업무 보기 · ' + status);
   member.setAttribute('aria-pressed',String(member.dataset.project === inspectedProject));
  }
  if (inspectedProject) inspectDuty(inspectedProject,inspectedTicket,false);
 }
 refreshDutyBoard();
 function updateInternalCase(record,message) {
  const status=$('internalCaseStatus');
  const active=document.activeElement;
  const container=active.closest('#dutyGroups, #dutyHistory');
  internalRecord=record; internalStatus=message;
  status.textContent=message; status.hidden=false;
  refreshDutyBoard();
  if (container && active.dataset.ticket) {
   const replacement=[...container.querySelectorAll('button')].find(button => button.dataset.ticket === active.dataset.ticket);
   replacement?.focus({preventScroll:true});
  }
  if ($('panel').open && $('panel').dataset.kind === 'internal-case') showInternalRecord();
 }
 if (document.documentElement.hasAttribute('data-internal-case-a')) watchInternalCase(updateInternalCase);
 function attachOrders() {
  for (const key of projectKeys) $('orderProject').add(new Option(cityCrews[key].projectName,key));
  $('orderProject').value = 'press';
  let readModels;
  function resetModelChoice() {
   $('overrideModels').checked=false;
   $('orderModelFields').hidden=true;
   $('orderDefault').textContent='기본 조합 · ' + selectionLabel(defaultModels);
   readModels=modelPicker($('orderModelFields'),'order',defaultModels);
  }
  resetModelChoice();
  $('orderProject').onchange=() => { $('orderModelOptions').hidden=$('orderProject').value !== 'press'; };
  $('overrideModels').onchange=() => {
   $('orderModelFields').hidden=!$('overrideModels').checked;
   $('orderDefault').hidden=$('overrideModels').checked;
  };
  $('orderForm').onsubmit = event => {
   event.preventDefault();
   const text = $('orderText').value.trim();
   if (!text) { $('orderText').setCustomValidity('요청 내용을 적으세요.'); $('orderText').reportValidity(); return; }
   const key = $('orderProject').value;
   const route = $('orderRoute').value;
   const owner = projectOwner(key);
   const steps = [
    {who:['erwin','levi'],title:'단장이 부총괄에게 의견 요청',note:'엘빈이 요청의 범위와 완료 기준을 리바이에게 제시했다.'}
   ];
   if (route === 'agree') steps.push({who:['erwin','levi'],title:'첫 의견 일치',note:'두 사람의 기준이 같아 회의 없이 바로 담당자를 정했다.'});
   else {
    steps.push({who:['erwin','levi'],title:'이견 발생 · 2인 회의',note:'먼저 고칠 범위를 두고 의견이 달라 엘빈과 리바이가 근거를 대조했다.'});
    if (route === 'escalate') steps.push({who:['erwin','levi','hange'],title:'2인 회의 미합의 · 한지 소집',note:'연구동에서 한지가 합류했다. 세 사람이 쟁점을 대조해 검증할 범위와 순서를 정했다.'});
    else steps.push({who:['erwin','levi'],title:'2인 회의에서 합의',note:'엘빈과 리바이가 작업 범위와 검증 순서에 합의했다.'});
   }
   steps.push({who:['erwin',owner.id],title:'엘빈의 최종 지시',note:cityCrews[key].projectName + ' 담당 ' + owner.fullName + '에게 합의된 범위의 업무 한 건을 맡겼다.'});
   const choice = key === 'press' ? ($('overrideModels').checked ? readModels() : {...defaultModels}) : null;
   if (key === 'press' && !validSelection(choice)) { $('orderDefault').hidden=false; $('orderDefault').textContent='사용 가능한 모델 조합을 확인하세요.'; return; }
   const order = {number:orders.length + 1,text,key,steps,created:new Date(),modelSelection:choice};
   resetModelChoice();
   $('orderDefault').hidden=false;
   orders.push(order); selectedOrder=order;
   refreshDutyBoard();
   updateOrderLink();
   $('orderText').value='';
   renderOrderReceipt();
   $('orderReceipt').querySelector('h4').focus();
  };
  $('orderText').oninput = () => $('orderText').setCustomValidity('');
  renderOrderReceipt();
 }
 function updateOrderLink() {
  for (const link of document.querySelectorAll('[data-latest-order]')) {
   const latest = orders.at(-1);
   link.hidden = !latest;
   if (latest) {
    link.textContent = '최근 훈련 ' + latest.number + ' · ' + projectOwner(latest.key).name + ' 배정 기록 →';
    link.onclick = () => {
     selectedOrder = latest; message();
     $('orderReceipt').querySelector('h4').focus();
    };
   }
  }
 }
 function renderOrderReceipt() {
  const box = $('orderReceipt'); box.replaceChildren();
  if (!selectedOrder) return;
  const title = document.createElement('h4'); title.tabIndex=-1; title.textContent='의뢰 기록 · 로컬 지휘 훈련';
  const label = document.createElement('label'); label.textContent='접수한 요청';
  const select = document.createElement('select');
  for (const entry of orders) select.add(new Option('훈련 ' + entry.number + ' · ' + cityCrews[entry.key].projectName, String(entry.number)));
  select.value=String(selectedOrder.number); label.append(select);
  select.onchange=() => { selectedOrder=orders[select.selectedIndex]; renderOrderReceipt(); box.querySelector('select').focus(); };
  const request = document.createElement('blockquote'); request.textContent=selectedOrder.text;
  const list = document.createElement('ol'); list.className='order-trail';
  for (const step of selectedOrder.steps) {
   const row=document.createElement('li');
   const participants=document.createElement('div'); participants.className='meeting-people';
   for (const id of step.who) {
    const member=document.createElement('span');
    const face=document.createElement('i'); face.className='face-medallion'; face.setAttribute('aria-hidden','true'); setFace(face,id);
    const name=document.createElement('span'); name.textContent=scouts[id].name;
    member.append(face,name); participants.append(member);
   }
   const heading=document.createElement('strong'); heading.textContent=step.title;
   const note=document.createElement('p'); note.textContent=step.note;
   row.append(heading,participants,note); list.append(row);
  }
  box.append(title,label,request);
  if (selectedOrder.modelSelection) {
   const choice=document.createElement('p'); choice.className='intake-models';
   choice.textContent='접수 시 선택 · ' + selectionLabel(selectedOrder.modelSelection); box.append(choice);
  }
  box.append(list);
 }
 function message() {
  showPanel('엘빈의 의뢰 기록', '<div class="dispatch-byline"><span class="face-medallion" id="erwinFace" aria-hidden="true"></span><div><strong>엘빈 스미스</strong><small>조사병단 단장 · 총괄</small></div></div>' + erwinLine, 'message');
  setFace($('erwinFace'), 'erwin');
  const channel=document.createElement('p'); channel.className='channel-note'; channel.textContent='실제 요청과 답장은 텔레그램 엘빈 방에서 확인하세요.'; $('panelBody').append(channel);
  $('panelBody').append($('commissionTemplate').content.cloneNode(true));
  attachOrders();
  const form = $('commissionForm');
  const delivery = form.elements.delivery;
  delivery.value = commission.mode || 'draft';
  $('commissionMemo').value = commission.memo;
  function updateChoice() {
   const draft = delivery.value === 'draft';
   $('deliveryHint').textContent = draft ? '기존 초안을 수첩과 폴드의 대표 확인란에 올립니다.' : '완성본을 받을 방식으로 기록합니다. 현재 도착한 자료는 수정안입니다.';
   $('saveCommission').textContent = draft && commission.review === 'none' ? '초안 확인 요청 남기기' : '의뢰 쪽지 저장';
   $('commissionStatus').textContent = commission.mode ? '저장된 방식 · ' + deliveryNames[commission.mode] : '';
  }
  for (const radio of form.querySelectorAll('[name="delivery"]')) radio.onchange = updateChoice;
  form.onsubmit = event => {
   event.preventDefault();
   commission.mode = delivery.value;
   commission.memo = $('commissionMemo').value.trim();
   if (commission.mode === 'draft' && commission.review === 'none') commission.review = 'requested';
   renderReviewSlots();
   updateChoice();
   $('commissionStatus').textContent = commission.mode === 'draft' && commission.review === 'requested'
    ? '초안 확인 요청 1건을 남겼습니다.' : deliveryNames[commission.mode] + ' 방식으로 의뢰 쪽지를 저장했습니다.';
  };
  updateChoice();
  const log = document.createElement('button');
  log.type = 'button'; log.className = 'case-shortcut'; log.dataset.case = 'display';
  log.textContent = '이전 검수 시험 기록 →';
  $('panelBody').append(log);
 }
 renderReviewSlots();
 function speak() {
  $('stage').classList.toggle('talking', Boolean(active));
  $('speaker').textContent = active ? active.name + (active.id ? ' · 관찰 기록' : '') : '현장 안내';
  setFace($('speakerFace'), active?.id);
  $('topic').textContent = active ? active.bubble || '현장 기록' : '';
  $('topic').hidden = !active;
  $('speech').textContent = active ? active.lines[line] : places[place].welcome;
  $('next').hidden = !active || active.lines.length < 2;
  $('endTalk').hidden = !active;
 }
 let talkOpener = null;
 $('endTalk').onclick = () => {
  active = null;
  $('hotspots').querySelector('.selected')?.classList.remove('selected');
  speak();
  talkOpener?.focus();
 };
 function choose(point, index, opener) {
  if (point.action === 'streets' || (point.to === 'plaza' && returnToStreet)) { openStreets(); return; }
  if (point.to) { visit(point.to); return; }
  if (point.action === 'message') { message(); return; }
  if (point.action === 'archive') {
   showPanel('원본 자료실 · 견본과 도시의 참고 사진', proof + '<h3>도시 참고 사진</h3><p>이 실사는 자료실에서만 보여요. 게임 지도와는 별개입니다.</p><img id="townPhoto" alt="뇌르틀링겐 도시 참고 사진"><p>Hd pano, Noerdlingen Daniel1.jpg · <a href="https://commons.wikimedia.org/wiki/File:Noerdlingen_Daniel1.jpg" target="_blank" rel="noopener noreferrer">원본 자료 / 출처 표기: Hd pano</a><br><a href="https://creativecommons.org/licenses/by-sa/3.0/de/" target="_blank" rel="noopener noreferrer">CC BY-SA 3.0 DE</a> · 축소·크롭 사진 파생본도 같은 라이선스.</p>');
   $('townPhoto').src = asset('assets/town.webp');
   return;
  }
  document.querySelectorAll('.hotspot').forEach((button, i) => button.classList.toggle('selected', i === index));
  active = point; line = 0; talkOpener = opener;
  if ($('world').classList.contains('walk-in')) {
   $('scenery').checked = false;
   $('map').classList.remove('scenery');
   const faceLeft = point.x >= 65;
   $('stage').style.setProperty('--talk-x', (point.x + (faceLeft ? -4 : 4)) + '%');
   $('stage').style.setProperty('--talk-bottom', (100 - point.y + (point.height || 0) * 0.76) + '%');
   $('stage').classList.toggle('face-left', faceLeft);
  }
  speak();
  $('dialogue').focus({preventScroll:true});
  if (matchMedia('(max-width: 760px)').matches) $('dialogue').scrollIntoView({block:'nearest', behavior:'instant'});
 }
 function visit(key, fromStreet = false, walking = false) {
  const gathered = key === 'plaza' && !walking;
  $('assembly').hidden = !gathered;
  $('stage').hidden = gathered;
  document.querySelector('.field-footer').hidden = gathered;
  $('world').classList.toggle('gathered', gathered);
  if (key === 'plaza' && walking) $('plazaWalk').setAttribute('aria-current','page');
  else $('plazaWalk').removeAttribute('aria-current');
  place = key; active = null; line = 0;
  returnToStreet = fromStreet;
  const data = places[key];
  const workshop = Object.hasOwn(crewWorkrooms, key);
  $('streetAtlas').hidden = key !== 'plaza';
  $('evidence').hidden = workshop || key === 'cadets';
  $('fieldCaption').textContent = reserveKeys.includes(key) ? '예비 팀 준비 풍경 · 모의 탐방' : workshop ? '프로젝트 작업 풍경 · 모의 탐방' : '견본 017 · 모의 탐방';
  $('world').dataset.place = key;
  if (key === 'cadets') $('fieldCaption').textContent = '104기 훈련 수첩 · 인물 회상';
  $('world').classList.toggle('walk-in', data.points.some(point => point.sprite || point.workStrip));
  $('placeTitle').textContent = data.name;
  $('placeKind').textContent = placeKind(key);
  $('placeKind').hidden = !$('placeKind').textContent;
  $('terrain').hidden = true; $('mapEmpty').hidden = true;
  $('terrain').alt = data.name + ' · 팬메이드 A형 게임 지형';
  $('terrain').src = asset('assets/' + data.image + '.webp');
  $('hotspots').replaceChildren(); $('accessiblePaths').replaceChildren();
  data.points.forEach((point, index) => {
   const mapButton = document.createElement('button');
   mapButton.className = 'hotspot' + (point.height ? ' person' : '');
   if (point.doorway) mapButton.dataset.doorway = point.to || point.action;
   mapButton.style.setProperty('--x', point.x + '%'); mapButton.style.setProperty('--y', point.y + '%');
   if (point.height) mapButton.style.setProperty('--height', point.height + '%');
   mapButton.setAttribute('aria-label', point.name + (point.bubble ? ' · ' + point.bubble : ''));
   if (point.sprite || point.workStrip) {
    mapButton.classList.add('resident');
    const sprite = document.createElement('img');
    sprite.className = 'sprite';
    mapButton.style.setProperty('--breath-delay', (-index * .63) + 's');
    sprite.alt = '';
    sprite.src = asset('assets/' + (point.workStrip || point.sprite));
    if (point.workStrip) {
     const frame = document.createElement('span');
     frame.className = 'working-frame';
     frame.style.setProperty('--frames', point.frames || 2);
     if (point.frames === 4) {
      frame.style.setProperty('--cycle', '3.2s');
      frame.style.setProperty('--still-offset', '-25%');
     }
     frame.style.setProperty('--phase', (-index * .43) + 's');
     frame.append(sprite);
     mapButton.append(frame);
    } else mapButton.append(sprite);
   }
   const label = document.createElement('span'); label.className = 'nameplate'; label.textContent = point.name; mapButton.append(label);
   if (point.bubble) { const bubble = document.createElement('span'); bubble.className = 'bubble'; bubble.textContent = point.bubble; bubble.setAttribute('aria-hidden','true'); mapButton.append(bubble); }
   mapButton.onclick = () => choose(point,index,mapButton);
   $('hotspots').append(mapButton);
   const path = document.createElement('button'); path.textContent = workshop && point.bubble ? point.name + ' · ' + point.bubble : point.name; path.onclick = () => choose(point,index,path); $('accessiblePaths').append(path);
  });
  document.querySelectorAll('#routes [data-place]').forEach(button => { if (button.dataset.place === key && !walking) button.setAttribute('aria-current','page'); else button.removeAttribute('aria-current'); });
  speak(); $('placeTitle').focus({preventScroll:true}); window.scrollTo(0,0);
 }
 $('terrain').onload = () => { $('terrain').hidden = false; $('mapEmpty').hidden = true; };
 $('terrain').onerror = () => { $('terrain').hidden = true; $('mapEmpty').hidden = false; };
 $('enter').onclick = () => {
  $('world').querySelector('.world-top').after($('fieldDispatch'));
  $('gate').hidden = true; $('world').hidden = false; visit('plaza');
 };
 if (['#crew','#order','#case-a'].includes(location.hash) || window.matchMedia('(max-width:960px)').matches) {
  document.title=document.documentElement.hasAttribute('data-internal-case-a') ? '조사병단 마을 · 내부 업무판' : '조사병단 마을 · 대원 업무판';
  $('enter').click();
  if (window.matchMedia('(max-width:960px)').matches) $('dutyTitle').focus({preventScroll:true});
 }
 $('leave').onclick = () => {
  $('gate').querySelector('.mast').after($('fieldDispatch'));
  $('world').hidden = true; $('gate').hidden = false; $('enter').focus({preventScroll:true}); window.scrollTo(0,0);
 };
 document.querySelectorAll('#routes [data-place]').forEach(button => { button.onclick = () => visit(button.dataset.place); });
 $('next').onclick = () => { if (active) { line = (line + 1) % active.lines.length; speak(); } };
 $('evidence').onclick = () => showPanel('근거 보기 · 견본 017', proof);
 $('memo').onclick = () => { const note = active ? active.name + ': ' + active.lines[line] : places[place].name + ': ' + places[place].welcome; notes.add(note); $('memo').textContent = '메모 담았어요 ✓'; setTimeout(() => { $('memo').textContent = '수첩에 메모'; }, 1200); };
 $('bagOpen').onclick = () => showPanel('대표의 가방', `<ul class="inventory">
  <li><strong>대표 방문증</strong>성문 안을 둘러보는 가상 방문증</li>
  <li><strong>견본 017 묶음</strong>${specimen.title} · 원본 / 초안 / 수정안</li>
  <li><strong>탐방 메모</strong>${notes.size}개 · 현재 탐방 중 보관</li></ul>`, 'bag');
 const rosterEntries = {
  ...cityCrews,
  cadets: { title:places.cadets.name, arc:'104기 동기 다섯 명', people:cadetMemories.map(member => scouts[member.id]) },
  records: { title:places.records.name, arc:'원본 자료 안내', people:[scouts.mikasa] },
  port: { title:places.port.name, arc:'항구 안내', people:[scouts.courier] }
 };
 const crewKeys = Object.keys(rosterEntries);
 let lastCrew = 'partners';
 $('rosterOpen').onclick = () => {
  if (Object.hasOwn(rosterEntries, place)) lastCrew = place;
  showPanel('인물 수첩', `<div class="crew-controls">
    <label for="crewChoice">소속·장소 찾기</label><select id="crewChoice"></select>
    <div class="crew-pager"><button id="crewPrev" aria-label="이전 소속">←</button>
    <span id="crewPage"></span><button id="crewNext" aria-label="다음 소속">→</button></div></div>
    <div class="crew-heading"><small id="crewSection"></small><h3 id="crewTitle" aria-live="polite"></h3></div>
    <ul id="crewPeople" aria-labelledby="crewTitle"></ul><button id="crewVisit">이 장소로 이동</button><p id="crewCount" class="fine"></p>
    <p class="crew-sources">원작 인물과 관계 · <a href="https://aot-portal.com/characters/" target="_blank" rel="noopener noreferrer">공식 인물 도감</a>
     · <a href="https://shonenmagazine.com/special_page/shingeki/" target="_blank" rel="noopener noreferrer">고단샤 작품 소개</a></p>`, 'roster');
  const select = $('crewChoice');
  for (const key of crewKeys) select.add(new Option(rosterEntries[key].title + ' · ' + rosterEntries[key].arc, key));
  const reserveCount = reserveKeys.reduce((sum, key) => sum + cityCrews[key].people.length, 0);
  $('crewCount').textContent = '본부 상주 2명 · 연구동 1명 · 프로젝트 ' + projectKeys.length + '곳 · 담당 ' + projectKeys.length + '명 · 예비 인물 ' + reserveCount + '명';
  function openCrew(key) {
   const crew = rosterEntries[key];
   const index = crewKeys.indexOf(key);
   lastCrew = select.value = key;
   $('crewPage').textContent = (index + 1) + ' / ' + crewKeys.length;
   $('crewPrev').disabled = index === 0;
   $('crewNext').disabled = index === crewKeys.length - 1;
   $('crewSection').textContent = placeKind(key) + ' · ' + crew.title;
   $('crewVisit').hidden = key === place;
   $('crewVisit').textContent = crew.title + ' 방문';
   $('crewTitle').textContent = crew.arc;
   $('crewPeople').classList.toggle('cadet-roster', key === 'cadets');
   $('crewPeople').replaceChildren(...crew.people.map(person => {
    const item = document.createElement('li');
    const image = document.createElement('span');
    image.className = 'face-medallion'; image.setAttribute('aria-hidden','true');
    setFace(image,person.id);
    const name = document.createElement('strong');
    if (person.profile) {
     const profile = document.createElement('a');
     profile.href = 'https://aot-portal.com/characters/?char=' + encodeURIComponent(person.profile);
     profile.target = '_blank';
     profile.rel = 'noopener noreferrer';
     profile.setAttribute('aria-label', person.fullName + ' 공식 인물 소개 (새 창)');
     profile.textContent = person.fullName;
     name.append(profile);
    } else name.textContent = person.fullName;
    const detail = document.createElement('small');
    detail.textContent = key === 'records' ? '병단 기록청에서 원본을 대조하는 근무 장면' : person.story;
    item.append(image, name, detail);
    const role = document.createElement('span');
    role.className = 'crew-role';
    const point = places[key].points.find(candidate => candidate.id === person.id);
    role.textContent = cityCrews[key]?.ownerId ? (cityCrews[key].ownerId === person.id ? '올인원 담당 · ' + point.bubble : '도시 인물 · 업무 미배정') : point.bubble;
    item.append(role);
    if (key === 'cadets') {
     const {unit} = cadetMemories.find(member => member.id === person.id);
     role.textContent += ' · 졸업 후 ' + unit;
    }
    return item;
   }));
  }
  select.onchange = () => openCrew(select.value);
  $('crewVisit').onclick = () => { $('panel').close(); visit(select.value); };
  $('crewPrev').onclick = () => openCrew(crewKeys[select.selectedIndex - 1]);
  $('crewNext').onclick = () => openCrew(crewKeys[select.selectedIndex + 1]);
  openCrew(lastCrew);
 };
 function openNotebook() {
  showPanel('업무 수첩', reviewSlot + '<button type="button" data-latest-order hidden></button><button type="button" data-case="display" class="case-shortcut">이전 셀프배포 시험 기록 →</button>' + proof + '<div id="commissionRecord" hidden><h3 class="memo-heading">엘빈에게 남긴 의뢰</h3><p></p></div><h3 class="memo-heading">탐방 메모</h3><ul id="memoList"></ul><p class="fine">메모는 이 화면을 둘러보는 동안만 보관해요.</p>', 'notebook');
  renderReviewSlots();
  updateOrderLink();
  if (commission.mode) {
   $('commissionRecord').hidden = false;
   $('commissionRecord').querySelector('p').textContent = [deliveryNames[commission.mode], commission.memo].filter(Boolean).join(' · ');
  }
  const list = $('memoList');
  (notes.size ? [...notes] : ['아직 담은 메모가 없어요.']).forEach(text => { const item = document.createElement('li'); item.textContent = text; list.append(item); });
 }
 $('notesOpen').onclick = openNotebook;
 $('messageOpen').onclick = message;
 if (location.hash === '#order') message();
 if (location.hash === '#case-a') {
  $('pressProofOpen').click();
  if (document.documentElement.hasAttribute('data-internal-case-a')) showInternalRecord();
  else $('operatingProof').scrollIntoView({block:'start'});
 }
 $('scenery').onchange = () => $('map').classList.toggle('scenery', $('scenery').checked);
 $('creditsOpen').onclick = () => showPanel('출처와 사용 범위', '<p>비공개 팬메이드 플레이 시안 · 제품이 아닙니다. 지역 아트는 팬메이드입니다. 로고 대신 잎새와 성문 문양을 사용합니다.</p><p>성문 이미지: 사용자가 제공한 진격의 거인 장면. 이 비공개 시안에만 사용하며 공개 이용 권한은 확인되지 않았습니다.</p><h3>자료실 실사</h3><p>Hd pano, Noerdlingen Daniel1.jpg · <a href="https://commons.wikimedia.org/wiki/File:Noerdlingen_Daniel1.jpg" target="_blank" rel="noopener noreferrer">Wikimedia Commons</a> · <a href="https://creativecommons.org/licenses/by-sa/3.0/de/" target="_blank" rel="noopener noreferrer">CC BY-SA 3.0 DE</a>. 축소·크롭 사진 파생본 같은 라이선스.</p>');
})();
