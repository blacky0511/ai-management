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

function setupFieldOffice(crew, getPortrait, affiliations) {
 const byId = id => document.getElementById(id);
 const connected = document.documentElement.hasAttribute('data-office-telegram');
 const desktop = location.protocol === 'http:' && location.hostname === '127.0.0.1';
 let launch = '';
 if (desktop) {
  const start = new URLSearchParams(location.hash.slice(1));
  if (start.has('launch')) {
   const supplied = start.get('launch');
   history.replaceState(null, '', location.pathname + location.search);
   if (/^[A-Za-z0-9_-]{32,128}$/.test(supplied)) {
    launch = supplied;
    try { sessionStorage.setItem('forest-launch', launch); } catch { /* Current tab memory is enough. */ }
   }
  } else {
   try { launch = sessionStorage.getItem('forest-launch') || ''; } catch { /* No stored launch. */ }
  }
 }
 let session;
 async function csrf() {
  if (!session) {
   session = (async () => {
    const res = await fetch('/api/village/session', {cache:'no-store', redirect:'error',
     credentials:'same-origin', headers:desktop && launch ? {'X-Scout-Launch':launch} : {},
     signal:AbortSignal.timeout(8000)});
    if (!res.ok) throw Error();
    const data = await res.json();
    if (typeof data.csrf !== 'string' || !data.csrf) throw Error();
    return data.csrf;
   })().catch(error => { session = null; throw error; });
  }
  return session;
 }
 async function api(name, body, retry = true) {
  const headers = {'X-Scout-CSRF':await csrf()};
  const opts = {method:'GET', headers, credentials:'same-origin', cache:'no-store',
   redirect:'error', signal:AbortSignal.timeout(15000)};
  if (body !== undefined) {
   opts.method = 'POST';
   headers['Content-Type'] = 'application/json';
   opts.body = JSON.stringify(body);
  }
  const res = await fetch('/api/village/' + name, opts);
  if (retry && (res.status === 401 || res.status === 403)) {
   session = null;
   return api(name, body, false);
  }
  if (!res.ok) {
   const error = Error();
   error.status = res.status;
   throw error;
  }
  return res.json();
 }
 function node(tag, text, className) {
  const item = document.createElement(tag);
  if (text != null) item.textContent = text;
  if (className) item.className = className;
  return item;
 }
 const historyList = byId('chatHistory');
 const chatStatus = byId('chatStatus');
 const input = byId('chatInput');
 let member = 'jean', chatTimer, chatVersion = 0, historyKey = '', pendingPost;
 let sending = false;
 function showTurns(turns) {
  const key = JSON.stringify(turns);
  if (key === historyKey) return;
  const atEnd = historyList.scrollHeight - historyList.clientHeight - historyList.scrollTop < 36;
  const content = document.createDocumentFragment();
  for (const turn of turns) {
   const row = node('li');
   const stamp = new Date(turn.createdAt * 1000);
   const time = node('time', Number.isFinite(stamp.valueOf()) ?
    stamp.toLocaleString('ko-KR', {month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit'}) : '');
   const request = node('div', null, 'chat-bubble owner-message');
   request.append(node('b','나'), time, node('p',turn.text));
   const answer = node('div', null, 'chat-bubble');
   answer.append(getPortrait('erwin'), node('b','엘빈'),
    node('p',turn.answer ?? (turn.status === 'failed' ? '답변을 받지 못했습니다.' : '답변 대기 중')));
   row.append(request, answer); content.append(row);
  }
  if (!turns.length) content.append(node('li','아직 대화가 없습니다.','empty'));
  historyList.replaceChildren(content);
  if (atEnd) historyList.scrollTop = historyList.scrollHeight;
  historyKey = key;
 }
 function viewingChat() {
  return connected && member === 'erwin' && byId('staffPage').hidden && !document.hidden &&
   (!byId('memberDrawer').contains(byId('chatPanel')) || byId('memberDrawer').open);
 }
 async function refreshChat() {
  clearTimeout(chatTimer);
  const version = ++chatVersion;
  if (!viewingChat()) return;
  try {
   const data = await api('elvin-chat');
   if (version !== chatVersion || !viewingChat()) return;
   if (!Array.isArray(data.turns)) throw Error();
   showTurns(data.turns);
   if (!sending && !pendingPost) chatStatus.textContent = '';
  } catch {
   if (version === chatVersion && !sending && !pendingPost) chatStatus.textContent = '대화 기록을 불러오지 못했습니다.';
  } finally {
   if (version === chatVersion && viewingChat()) chatTimer = setTimeout(refreshChat, 4000);
  }
 }
 byId('chatForm').addEventListener('submit', async event => {
  event.preventDefault();
  const text = input.value.trim();
  if (sending || !connected || !text) return;
  if (!pendingPost || pendingPost.text !== text) pendingPost = {id:crypto.randomUUID(), text};
  sending = true;
  byId('sendChat').disabled = true;
  input.readOnly = true;
  chatStatus.textContent = '보내는 중…';
  try {
   const data = await api('elvin-chat', pendingPost);
   if (data.turn?.id !== pendingPost.id) throw Error();
   input.value = ''; pendingPost = null;
   chatStatus.textContent = '메시지를 접수했습니다.';
   await refreshChat();
  } catch {
   chatStatus.textContent = '전송 결과를 확인하지 못했습니다. 같은 메시지로 다시 시도할 수 있습니다.';
  } finally {
   sending = false; byId('sendChat').disabled = false; input.readOnly = false;
  }
 });
 const staff = byId('staffSelect'), instructions = byId('staffInstructions'), model = byId('staffModel'), effort = byId('staffEffort'), avatar = byId('staffAvatar'), modelStatus = byId('staffModelStatus');
 const save = byId('staffSave'), status = byId('staffStatus'), reload = byId('staffReload');
 let members = [], staffVersion = 0, saving = false;
 function enableForm(on) {
  for (const field of [staff, instructions, model, effort, save]) field.disabled = !on;
 }
 function selectStaff() {
  const record = members.find(person => person.id === staff.value);
  if (!record) return;
  instructions.value = record.instructions; model.value = record.model; effort.value = record.reasoningEffort;
  if (avatar && /^avatars\/[a-z0-9-]+\.png$/.test(record.avatar || '')) { avatar.src='/' + record.avatar; avatar.alt=record.avatarAlt || ''; } else if (avatar) { avatar.removeAttribute('src'); avatar.alt=''; }
  if (modelStatus) modelStatus.textContent = `${record.modelStatus || ''} · 공급자 ${record.modelProvider || ''}`;
  status.textContent = ''; reload.hidden = true;
  save.disabled = !model.value;
 }
 async function loadStaff() {
  const version = ++staffVersion;
  const previous = staff.value || member;
  enableForm(false); reload.hidden = true;
  if (!connected) { status.textContent = '지휘소에서 직원 설정을 열어 주세요.'; return; }
  status.textContent = '직원 설정을 불러오는 중…';
  try {
   const data = await api('staff');
   if (version !== staffVersion) return;
   if (!Array.isArray(data.staff) || !Array.isArray(data.models) || !Array.isArray(data.effortOptions)) throw Error();
   members = data.staff;
   staff.replaceChildren(...members.map(person => {
    const name = person.id === 'team-3' ? '팀장 3 · 독립 검수' : crew[person.id]?.fullName ?? person.id;
    return new Option(affiliations[person.id] ? name+' · '+affiliations[person.id] : name, person.id);
   }));
   model.replaceChildren(...data.models.map(entry => new Option(`${entry.name} · ${entry.status}`, entry.id)));
   const labels=Object.fromEntries(data.effortOptions.map(entry=>[entry.id,entry.name]));
   const fillEfforts = () => { const selected=data.models.find(entry=>entry.id===model.value); effort.replaceChildren(...(selected?.efforts || []).map(id=>new Option(labels[id] || id,id))); if (selected && !selected.efforts.includes(effort.value)) effort.value=selected.defaultEffort; };
   fillEfforts(); model.addEventListener('change', fillEfforts);
   if (!members.length || !data.models.length) { status.textContent = '설정할 직원 또는 모델이 없습니다.'; return; }
   if (members.some(person => person.id === previous)) staff.value = previous;
   enableForm(true); selectStaff();
  } catch {
   if (version !== staffVersion) return;
   status.textContent = '직원 설정을 불러오지 못했습니다.'; reload.hidden = false;
  }
 }
 staff.addEventListener('change', selectStaff);
 model.addEventListener('change', () => { save.disabled = !model.value || !reload.hidden; });
 reload.addEventListener('click', loadStaff);
 byId('staffForm').addEventListener('submit', async event => {
  event.preventDefault();
  const before = members.find(person => person.id === staff.value);
  if (saving || !before || save.disabled) return;
  const version = ++staffVersion;
  saving = true; enableForm(false); status.textContent = '저장 중…';
  try {
   const data = await api('staff', {id:before.id, model:model.value,
    instructions:instructions.value, reasoningEffort:effort.value, revision:before.revision});
   if (version !== staffVersion) return;
   if (data.staff?.id !== before.id) throw Error();
   members[members.indexOf(before)] = data.staff;
   selectStaff(); status.textContent = '직원 설정을 저장했습니다.';
  } catch (error) {
   if (version !== staffVersion) return;
   if (error.status === 409) {
    status.textContent = '다른 곳에서 변경했습니다. 입력 내용을 확인하고 최신 설정을 불러오세요.';
    reload.hidden = false;
   } else status.textContent = '저장 결과를 확인하지 못했습니다. 최신 설정을 확인해 주세요.';
  } finally {
   saving = false;
   if (version === staffVersion) { enableForm(true); save.disabled = !reload.hidden || !model.value; }
  }
 });
 function pageChanged() {
  const managing = location.hash === '#staff';
  byId('layout').hidden = managing; byId('staffPage').hidden = !managing;
  byId('expand').hidden = managing;
  if (managing) {
   for (const dialog of document.querySelectorAll('dialog[open]')) dialog.close();
   byId('staffTitle').focus(); loadStaff();
  } else if (location.hash === '#board') byId('staffLink').focus();
  refreshChat();
 }
 window.addEventListener('hashchange', pageChanged);
 document.addEventListener('visibilitychange', refreshChat);
 byId('memberDrawer').addEventListener('close', refreshChat);
 pageChanged();
 return {
  pick(id) {
   member = id; byId('reading').hidden = id === 'erwin'; byId('chatPanel').hidden = id !== 'erwin';
   byId('sendChat').disabled = !connected || sending;
   input.disabled = !connected;
   if (!connected) chatStatus.textContent = '지휘소에서 엘빈과 대화할 수 있습니다.';
   refreshChat();
  },
  refreshChat
 };
}

;
'use strict';
(() => {
 const $ = id => document.getElementById(id);
 // Portraits use the approved character sheet. Bounds refer to the 1717 × 916 camp panorama.
 const spots = {
  levi:    {portrait:[704,409,60,65], bounds:[783,443,62,72], face:[811,475], activity:'찻잔을 들고 엘빈의 경로 설명을 듣는다.'},
  erwin:   {portrait:[794,373,63,70], bounds:[846,418,62,91], face:[879,456], activity:'지도 위의 합류 지점을 짚으며 두 지휘관과 의논한다.'},
  hange:   {portrait:[898,392,70,77], bounds:[910,432,68,83], face:[940,473], activity:'관찰 수첩을 펼쳐 리바이와 엘빈에게 설명한다.'},
  petra:   {portrait:[378,215,42,46], bounds:[1090,598,86,124], face:[1132,637], activity:'모닥불 곁에서 오르오가 잡아 준 망토를 수선한다.'},
  moblit:  {portrait:[556,227,46,50], bounds:[543,268,56,57], face:[569,296], activity:'나무 도서관에서 아르민이 찾은 내용을 적는다.'},
  miche:   {portrait:[898,159,47,54], bounds:[453,688,107,174], face:[510,723], activity:'나루에 앉아 상류 쪽의 기척을 살핀다.'},
  oluo:    {portrait:[1198,171,42,50], bounds:[1221,599,89,140], face:[1257,634], activity:'불가에 앉아 페트라가 꿰맬 망토를 팽팽히 잡아 준다.'},
  eld:     {portrait:[389,411,43,47], bounds:[581,703,117,117], face:[647,737], activity:'나루에서 원정 가방을 열어 챙겨 온 장비를 확인한다.'},
  bertolt: {portrait:[1158,349,43,51], bounds:[951,640,99,157], face:[989,683], activity:'개울가 바위에 앉아 점검표를 한 줄씩 읽는다.'},
  reiner:  {portrait:[453,473,50,60], bounds:[619,522,86,169], face:[655,549], activity:'훈련장에서 시간을 재며 애니와 미카사의 발놀림을 지켜본다.'},
  historia:{portrait:[1052,527,52,64], bounds:[1262,460,61,91], face:[1288,490], activity:'마구간에서 말의 갈기를 빗어 준다.'},
  ymir:    {portrait:[1120,523,57,67], bounds:[1353,444,69,108], face:[1398,480], activity:'히스토리아 곁에서 말에게 건초를 건넨다.'},
  eren:    {portrait:[718,590,56,61], bounds:[986,168,94,91], face:[1047,196], activity:'장과 함께 나무 사이에서 공중 방향 전환을 연습한다.'},
  mikasa:  {portrait:[803,593,58,68], bounds:[521,563,98,137], face:[558,606], activity:'애니를 마주 보고 한 걸음씩 간격을 조절한다.'},
  armin:   {portrait:[920,604,56,63], bounds:[473,271,66,53], face:[501,301], activity:'나무 도서관에서 책을 펼쳐 모블릿과 자료를 대조한다.'},
  annie:   {portrait:[380,619,53,59], bounds:[399,562,105,137], face:[462,608], activity:'미카사와 짝을 지어 자세와 발놀림을 맞춘다.'},
  jean:    {portrait:[1308,94,107,141], bounds:[1208,184,86,96], face:[1227,209], activity:'폭포 위에서 에렌과 호흡을 맞춰 공중 기동을 연습한다.'},
  sasha:   {portrait:[1042,664,70,68], bounds:[325,474,71,115], face:[359,502], activity:'취사장에서 감자를 손질하며 코니와 이야기한다.'},
  connie:  {portrait:[1181,668,63,72], bounds:[433,470,69,108], face:[470,501], activity:'냄비 곁에서 사샤에게 장난을 건네며 식사 준비를 돕는다.'}
 };
 const roles = {levi:'부총괄',erwin:'총괄 단장',hange:'연구 · 지휘부'};
 const affiliations = {};
 for (const crew of Object.values(cityCrews)) {
  if (crew.ownerId) {
   affiliations[crew.ownerId] = crew.projectName;
   roles[crew.ownerId] = crew.projectName + ' 담당';
  } else {
   for (const person of crew.people) affiliations[person.id] ??= crew.section;
  }
 }
 const groups = ['맡긴 일','진행 중','검수 대기','완료'];
 const localBoard = document.documentElement.hasAttribute('data-internal-case-a');
 const caseSource = document.documentElement.hasAttribute('data-operating-case-a') ? '운영 원장' : '로컬 내부 수신함';
 let caseRecord = null;
 let orders = [];
 let ordersAvailable = !document.documentElement.hasAttribute('data-office-telegram');
 let activeOrder = null;
 let caseStatus = '시험 A · '+caseSource+' 확인 중';
 // Design fixtures only. Each task has one progress source for cards and both inspectors.
 const tasks = [
  {title:'편집 후보표 작성', owner:'jean', group:1, done:3, total:4, unit:'건', goal:'원고 네 건을 원문과 대조해 편집 후보표로 제출한다.',
   messages:[['09:10','erwin','원고 4건을 대조해 줘.'],['09:12','jean','원문을 열었습니다. 수정이 필요한 줄을 표시할게요.'],['09:18','jean','3건 정리했습니다.'],['09:20','erwin','마지막 건도 원문을 확인해 줘.']],
   steps:['09:10  지시 수신','09:12  원문 대조 착수','09:18  원고 4건 중 3건 정리'], result:'작성 중 · 제출본 없음',next:'남은 1건 대조 후 제출'},
  {title:'자료 대조', owner:'armin', group:1, done:2, total:5, unit:'건',goal:'자료 다섯 건의 출처를 대조한다.',
   messages:[['09:05','hange','자료마다 출처를 확인해 줘.'],['09:16','armin','두 건은 출처를 확인했습니다.']],
   steps:['09:05  지시 수신','09:09  출처 확인 착수','09:16  자료 5건 중 2건 확인'],result:'작성 중 · 제출본 없음',next:'나머지 자료 3건 확인'},
  {title:'새 원고 정리', owner:'eren', group:0, done:0, total:3, unit:'건',goal:'새 원고 세 건을 분류한다.',
   messages:[['09:22','erwin','새 원고 세 건을 주제별로 모아 줘.']],steps:['09:22  업무 배정'],result:'착수 대기',next:'원고 수신 후 분류'},
  {title:'표기 기준 확인', owner:'petra', group:2, done:3, total:3, unit:'항목',goal:'표기 기준 세 항목을 대조한 다음 검수에 넘긴다.',
   messages:[['08:50','levi','표기 기준을 원본과 비교해 줘.'],['09:08','petra','세 항목을 대조하고 확인표를 제출했습니다.']],
   steps:['08:50  지시 수신','08:54  대조 착수','09:08  확인표 제출','09:09  검수 요청'], result:'표기 확인표 · 1차 제출본',next:'검수자 확인'},
  {title:'이전 원고 정리', owner:'jean', group:3, done:2, total:2, unit:'건',goal:'이전 원고 두 건의 정리 내역을 기록한다.',
   messages:[['08:20','erwin','이전 원고 정리 내역을 남겨 줘.'],['08:40','jean','원고 두 건의 정리표를 제출했습니다.'],['08:52','erwin','검수된 정리표를 인수했어.']],
   steps:['08:20  지시 수신','08:40  정리표 제출','08:48  검수 완료','08:52  인수 완료'],result:'원고 정리표 · 1차 제출본',next:'완료'}
 ];
 let chosen = 'jean';
 let current = tasks[0];
 function el(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
 }
 function faceBox(id) {
  return spots[id].portrait.join(' ');
 }
 function faceIcon(id) {
  const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
  svg.setAttribute('viewBox',faceBox(id));
  svg.setAttribute('aria-hidden','true');
  const art=document.createElementNS(svg.namespaceURI,'use');
  art.setAttribute('href','#portraitArt');
  svg.append(art);
  return svg;
 }
 function button(label, className, action) {
  const node = el('button',label,className);
  node.type = 'button';
  node.addEventListener('click',action);
  return node;
 }
 const office = setupFieldOffice(scouts, faceIcon, affiliations);
 const drawer = $('memberDrawer');
 const inspector = $('inspector');
 const narrow = matchMedia('(max-width:950px)');
 function positionPanel(event) {
  if (narrow.matches) {
   drawer.append(inspector);
   if (event && $('staffPage').hidden && !$('detail').open) openPanel();
  }
  else { if (drawer.open) drawer.close(); $('layout').append(inspector); }
 }
 function openPanel() {
  if (narrow.matches && !drawer.open) {
   drawer.showModal();
   $('name').focus({preventScroll:true});
   office.refreshChat();
  }
 }
 positionPanel(); narrow.addEventListener('change',positionPanel);
 $('openMember').addEventListener('click',openPanel);
 $('closeMember').addEventListener('click',()=>drawer.close());
 for (const dialog of document.querySelectorAll('dialog')) {
  let startedOutside=false;
  const outside=event=>{
   const box=dialog.getBoundingClientRect();
   return event.target===dialog && (event.clientX<box.left || event.clientX>=box.right ||
    event.clientY<box.top || event.clientY>=box.bottom);
  };
  dialog.addEventListener('pointerdown',event=>{startedOutside=outside(event);});
  dialog.addEventListener('click',event=>{if (startedOutside && outside(event)) dialog.close(); startedOutside=false;});
 }
 function jobSummary(owner,title,state) {
  const text=el('span',undefined,'job-copy');
  text.append(el('strong',title),el('small',(affiliations[owner] || '미배정')+' · '+scouts[owner].name),
   el('span',state,'job-state'));
  const row=el('span',undefined,'job-row');
  row.append(faceIcon(owner),text);
  return row;
 }
 function progress(task) {
  const percent = Math.round(task.done / task.total * 100);
  const wrap = el('div',undefined,'meter');
  const bar = el('progress');
  bar.value = task.done; bar.max = task.total;
  bar.setAttribute('aria-label', task.title + ' 처리량 ' + percent + '%');
  wrap.append(el('strong',percent+'%'),bar);
  return wrap;
 }
 function quantity(task) { return task.total + task.unit + ' 중 ' + task.done + task.unit + ' 처리'; }
 function transcript(messages) {
  const list=el('ol',undefined,'transcript');
  for (const [time,id,text] of messages) {
   const row=el('li');
   row.append(faceIcon(id),el('b',scouts[id].name),el('time',time),el('p',text)); list.append(row);
  }
  return list;
 }
 function section(title,...children) {
  const node=el('section');
  node.append(el('h3',title,'detail-body-title'),...children);
  return node;
 }
 function openTask(task, focusConversation=false) {
  $('detailSource').textContent='업무 수첩 · 예시 기록';
  $('detailTitle').textContent=task.title;
  const steps=el('ol',undefined,'steps');
  task.steps.forEach(step=>steps.append(el('li',step)));
  const conversation=section('대화 전문',transcript(task.messages));
  $('detailBody').replaceChildren(
   section(groups[task.group]+' · '+scouts[task.owner].fullName,el('p',task.goal,'detail-copy'),progress(task),el('p',quantity(task),'meta')),
   section('요청 원문',el('p',task.messages[0][2],'original')),conversation,section('진행 기록',steps),section('제출·검수',el('p',task.result,'detail-copy'),el('p','다음 단계 · '+task.next,'meta'))
  );
  $('detail').showModal();
  if (focusConversation) {
   conversation.tabIndex=-1; conversation.focus(); conversation.scrollIntoView({block:'nearest'});
  } else $('detail').scrollTop=0;
 }
 function related(id) {
  return tasks.filter(task=>task.owner===id || task.messages.some(message=>message[1]===id));
 }
 function caseStage() {
  return internalStages[caseRecord.stages.at(-1).kind];
 }
 function caseOwner() {
  return caseRecord.worker ? 'jean' : 'erwin';
 }
 function caseProgress() {
  // Six recorded milestones from assignment to acceptance. A rejection calls for revision.
  const done=caseRecord.stages.filter(step=>step.kind!=='pending' && step.kind!=='rejected').length;
  const item=progress({title:'시험 A 단계', done, total:6});
  item.querySelector('progress').setAttribute('aria-label', '확인된 단계 '+done+' / 6');
  item.title='확인된 단계 '+done+' / 6';
  return item;
 }
 function renderCaseDetail() {
  $('detailSource').textContent='업무 수첩 · '+caseSource;
  $('detailTitle').textContent=caseRecord?.title || '시험 A';
  const body=$('detailBody');
  if (!caseRecord) {
   body.replaceChildren(el('p',caseStatus,'empty'));
   return;
  }
  const identity=el('p',caseRecord.ticket+' · 판본 '+caseRecord.revision+' · 배정 회차 '+caseRecord.generation,'meta');
  if (caseRecord.ledgerId && caseRecord.ledgerId!==caseRecord.ticket) identity.append(' · 운영 원장 ID '+caseRecord.ledgerId);
  const submission=caseRecord.submission;
  const artifact=submission
   ? section('제출본 · '+submission.filename,el('pre',submission.body,'submission'))
   : section('제출본',el('p','직원 제출 대기','detail-copy'));
  body.replaceChildren(identity,section('요청 원문',el('p',caseRecord.originalText ?? '접수 원문이 기록되지 않았습니다.','original')),
   artifact,section('진행 기록',internalTrail(caseRecord.stages,'steps')));
  if (document.documentElement.hasAttribute('data-operating-case-a')) {
   const reply=caseRecord.reply;
   let note='원문 답장 영수증 없음';
   if (reply?.status==='sent') note='원문 #'+reply.origin+'에 답글 #'+reply.posted+' 기록';
   if (reply?.status==='unconfirmed') note='전송 결과 미확인';
   body.append(section('엘빈 방 답장',el('p',note,'detail-copy')));
  }
 }
 function openCaseDetail() {
  activeOrder=null;
  renderCaseDetail();
  $('detail').showModal();
  $('detail').scrollTop=0;
 }
 function renderCaseInspector(id) {
  const reading=$('reading');
  const active=section('현재 업무'), finished=section('완료한 업무');
  reading.replaceChildren(active);
  if (caseRecord && id===caseOwner()) {
   const item=button('', 'read-task',openCaseDetail);
   item.dataset.ticket=caseRecord.ticket;
   item.append(el('b',caseRecord.title),caseProgress(),el('small',caseStage()[1]));
   const group=caseStage()[0]==='완료' ? finished : active;
   group.append(item,el('p',caseRecord.ticket,'meta'),section('최근 진행',internalTrail(caseRecord.stages.slice(-3),'steps',false)),
    button('제출본·검수·인수 기록 보기','detail-link',openCaseDetail));
  }
  for (const order of orders.filter(o=>o.worker===id)) {
   const card=button('', 'read-task',()=>showOrder(order));
   card.append(el('b',order.text),el('small',order.ticket+' · '+orderLabel(order)));
   (orderGroup(order)===3 ? finished : active).append(card);
  }
  if (active.childElementCount===1) {
   const empty=caseStatus.includes('확인할 수 없음') ? caseStatus :
    !ordersAvailable || caseStatus.endsWith('확인 중') ? '업무 기록 연결 확인 중' :
    caseRecord && id!==caseOwner() ? '이 대원에게 배정된 시험 A 기록이 없습니다.' : '배정된 현재 업무가 없습니다.';
   active.append(el('p',empty,'empty'));
  }
  if (finished.childElementCount>1) reading.append(finished);
 }
 function orderGroup(order) {
  if (order.verdict==='pass') return 3;
  if (order.verdict || order.body || order.state==='blocked') return 2;
  return 1;
 }
 function orderLabel(order) {
  if (order.verdict) return order.verdict==='pass'?'팀장 3 검수 통과':'팀장 3 검수 반려';
  if (order.state==='blocked' || order.state==='working' && !order.body) return order.state==='blocked'?'처리 보류':'담당자 작업 중';
  return order.body?'팀장 3 검수 중':'담당자 배정';
 }
 function showOrder(order) {
  activeOrder=order.ticket;
  $('detailSource').textContent='업무 수첩 · 운영 원장';
  $('detailTitle').textContent=order.text;
  const delivery=order.posted?'원문 #'+order.origin+'에 답글 #'+order.posted+' 기록':
   order.state==='unconfirmed'?'전송 결과 미확인':'최종 답장 대기';
  $('detailBody').replaceChildren(el('p',order.ticket+' · '+(affiliations[order.worker] || order.project)+' · '+scouts[order.worker].fullName,'meta'),
   section('요청 원문',el('p',order.text,'original')),
   section('제출본',el('pre',order.body || '제출 대기','submission')),
   section(orderLabel(order),el('p',order.evidence || '검수 근거 대기'),el('code',order.sha || '')),
   section('엘빈 방 답장',el('p',delivery)));
  if (!$('detail').open) $('detail').showModal();
 }
 function syncOrders() {
  const board=$('groups');
  board.querySelectorAll('.project-job').forEach(card=>card.remove());
  for (const order of orders) {
   const card=button('','job project-job',()=>{pick(order.worker);showOrder(order);});
   card.dataset.ticket=order.ticket;
   card.append(jobSummary(order.worker,order.text,orderLabel(order)),el('span',order.ticket,'ticket'));
   board.children[orderGroup(order)].append(card);
  }
  Array.from(board.children).forEach((group,index)=>{
   group.querySelector('summary').textContent=groups[index]+' · '+group.querySelectorAll('.job').length;
  });
 }
 function refreshCase(record,status) {
  const focus=document.activeElement;
  const inspectorFocus=focus.closest('#reading button');
  caseRecord=record;
  caseStatus=status;
  $('boardSource').textContent=status;
  const board=$('groups');
  let card=board.querySelector('.job:not(.project-job)');
  const groupIndex=record ? internalGroups.indexOf(caseStage()[0]) : -1;
  for (const [index,group] of Array.from(board.children).entries()) {
   group.querySelector('summary').textContent=groups[index]+' · '+Number(index===groupIndex);
  }
  if (record) {
   if (!card) card=button('','job',()=>{pick(caseOwner()); openCaseDetail();});
   card.dataset.ticket=record.ticket;
   card.replaceChildren(jobSummary(caseOwner(),record.title,(record.worker?'장 · ':'미배정 · ')+caseStage()[1]),
    el('span',record.ticket,'ticket'),caseProgress());
   if (card.parentElement!==board.children[groupIndex]) board.children[groupIndex].append(card);
   card.setAttribute('aria-current',String(chosen==='erwin' || chosen===caseOwner()));
   if (focus===card) card.focus({preventScroll:true});
  } else card?.remove();
  syncOrders();
  renderCaseInspector(chosen);
  if (inspectorFocus) {
   const replacement=$('reading').querySelector(inspectorFocus.classList.contains('detail-link')?'.detail-link':'.read-task');
   (replacement || $('name')).focus({preventScroll:true});
  }
  if ($('detail').open && !activeOrder) renderCaseDetail();
 }
 function pick(id, task, fromMap=false) {
  chosen=id;
  const work=localBoard ? [] : related(id);
  current=task || work[0] || null;
  $('member').value=id;
  $('portrait').setAttribute('viewBox',faceBox(id));
  const avatar=$('profileAvatar');
  if (avatar && /^[a-z0-9-]+$/.test(id)) { avatar.src='/avatars/'+id+'.png'; avatar.alt=scouts[id]?.fullName || id; }
  $('campActivity').textContent=scouts[id].name+' · '+spots[id].activity;
  $('name').textContent=scouts[id].fullName;
  $('role').textContent=roles[id] || '104기 동기';
  document.querySelectorAll('.pin').forEach(node=>node.setAttribute('aria-pressed', String(node.dataset.id===id)));
  document.querySelectorAll('.job[data-task]').forEach(node=>node.setAttribute('aria-current',String(current?.title===node.dataset.task)));
  const reading=$('reading');
  reading.replaceChildren();
  if (localBoard) {
   const card=$('groups').querySelector('.job:not(.project-job)');
   if (card) card.setAttribute('aria-current',String(id==='erwin' || id===caseOwner()));
   renderCaseInspector(id);
  } else if (current) {
   const selected=current;
   const item=button('', 'read-task',()=>openTask(selected));
   item.append(el('b',selected.title),progress(selected),el('small',quantity(selected)));
   reading.append(section(selected.group===3?'완료한 업무':'현재 업무',item),
    section('업무 대화',transcript(selected.messages.filter((_,i,all)=>i===0 || i>=all.length-2))),
    button('대화·진행 기록 전체 보기','detail-link',()=>openTask(selected,true)));
   reading.append(section('다음 단계',el('p',selected.next,'detail-copy')));
   const others=work.filter(other=>other!==selected);
   if (others.length) {
    const otherList=section('함께한 업무');
    others.forEach(other=>otherList.append(button(other.title,'job',()=>pick(id,other))));
    reading.append(otherList);
   }
  } else {
   reading.append(section('현재 업무',el('p','등록된 예시 업무가 없습니다.','empty')),section('업무 대화',el('p','연결된 대화 기록이 없습니다.','empty')));
  }
  office.pick(id);
  if (fromMap) {
   setWide(false);
   openPanel();
  }
 }
 function setWide(on) {
  $('layout').classList.toggle('wide',on);
  $('expand').setAttribute('aria-pressed',String(on));
  $('expand').textContent=on?'업무판 함께 보기':'광장 넓게 보기';
 }
 const mapBox=document.querySelector('.scenery').viewBox.baseVal;
 for (const [id,{bounds,activity}] of Object.entries(spots)) {
  const person=scouts[id];
  const affiliation=affiliations[id] || '미배정';
  const label=affiliation+' / '+person.name;
  $('member').add(new Option(label,id));
  const pin=button('', 'pin',()=>pick(id,null,true));
  pin.dataset.id=id;
  pin.setAttribute('aria-label',label+' · '+person.fullName+' 업무 보기');
  pin.title=label+' · '+activity;
  const [x,y,width,height]=bounds;
  pin.style.left=(x-mapBox.x)/mapBox.width*100+'%';
  pin.style.top=(y-mapBox.y)/mapBox.height*100+'%';
  pin.style.width=width/mapBox.width*100+'%';
  pin.style.height=height/mapBox.height*100+'%';
  const tag=el('span',undefined,'nameplate');
  tag.append(el('small',affiliation),' / ',el('b',person.name));
  pin.append(tag); $('pins').append(pin);
 }
 // Place the labels at the painted feet, shifting only those that would cover a face or another label.
 function placeNameplates() {
  if (!$('pins') || !document.querySelector('.map-frame')?.clientWidth) return;
  const frame=document.querySelector('.map-frame').getBoundingClientRect();
  const stage=document.querySelector('.landscape').getBoundingClientRect();
  const scale=stage.width/mapBox.width;
  const pins=Array.from($('pins').children, pin=>({
   pin, body:pin.getBoundingClientRect(), tag:pin.firstElementChild, size:pin.firstElementChild.getBoundingClientRect()
  }));
  const occupied=pins.map(({pin})=>{
   const [x,y]=spots[pin.dataset.id].face;
   const cx=stage.left+(x-mapBox.x)*scale, cy=stage.top+(y-mapBox.y)*scale;
   return {left:cx-16*scale,top:cy-18*scale,right:cx+16*scale,bottom:cy+18*scale};
  });
  for (const {pin,body,tag,size} of pins) {
   const {width,height}=size;
   const leftAtFeet=body.left+(body.width-width)/2;
   const topAtFeet=body.bottom+1;
   // A nearest free corner lies at the anchor, a frame edge or an obstacle edge.
   const xs=[leftAtFeet,frame.left+1,frame.right-width-1];
   const ys=[topAtFeet,frame.top+1,frame.bottom-height-1];
   for (const box of occupied) {
    xs.push(box.left-width-3,box.right+3);
    ys.push(box.top-height-3,box.bottom+3);
   }
   let best, least=Infinity;
   for (const left of xs) {
    if (left<frame.left+1 || left+width>frame.right-1) continue;
    for (const top of ys) {
     if (top<frame.top+1 || top+height>frame.bottom-1) continue;
     const cost=(left-leftAtFeet)**2+(top-topAtFeet)**2;
     if (cost>=least) continue;
     const right=left+width, bottom=top+height;
     if (occupied.some(r=>left<r.right+2 && right>r.left-2 && top<r.bottom+2 && bottom>r.top-2)) continue;
     best={left,top,right,bottom}; least=cost;
    }
   }
   if (!best) {
    const left=Math.max(frame.left,Math.min(leftAtFeet,frame.right-width));
    const top=Math.max(frame.top,Math.min(topAtFeet,frame.bottom-height));
    best={left,top,right:left+width,bottom:top+height};
   }
   occupied.push(best);
   tag.style.left=(best.left-body.left)+'px'; tag.style.top=(best.top-body.top)+'px';
   const footX=body.left+body.width/2;
   const dx=Math.max(best.left,Math.min(best.right,footX))-footX;
   const dy=Math.max(best.top,Math.min(best.bottom,body.bottom))-body.bottom;
   pin.style.setProperty('--leader-length',Math.hypot(dx,dy)+'px');
   pin.style.setProperty('--leader-angle',Math.atan2(dy,dx)+'rad');
  }
 }
 const mapResize=new ResizeObserver(placeNameplates);
 mapResize.observe(document.querySelector('.map-frame'));
 document.fonts.ready.then(placeNameplates);
 $('labels').onclick=()=>{
  const visible=$('pins').classList.toggle('show-labels');
  $('labels').setAttribute('aria-pressed',String(visible));
 };
 groups.forEach((group,index)=>{
  const items=localBoard ? [] : tasks.filter(task=>task.group===index);
  const grouped=el('details',undefined,'group');
  grouped.open=true;
  grouped.append(el('summary',group+' · '+items.length));
  for (const task of items) {
   const card=button('', 'job',()=>{pick(task.owner,task); openTask(task);});
   card.dataset.task=task.title;
   card.append(jobSummary(task.owner,task.title,groups[task.group]));
   if (index===1) card.append(progress(task));
   grouped.append(card);
  }
  $('groups').append(grouped);
 });
 $('member').onchange=event=>pick(event.target.value,null,true);
 $('expand').onclick=()=>setWide(!$('layout').classList.contains('wide'));
 $('close').onclick=()=>$('detail').close();
 pick(chosen);
 if (localBoard) {
  $('boardSource').textContent=caseStatus;
  watchInternalCase(refreshCase);
  if (document.documentElement.hasAttribute('data-office-telegram')) {
   let previous='';
   async function readOrders() {
    try {
     const response=await fetch('/api/village/project-orders',{cache:'no-store',redirect:'error',signal:AbortSignal.timeout(5000)});
     if (!response.ok) throw Error();
     const data=await response.json();
     if (!Array.isArray(data.orders) || data.orders.some(o=>!Object.hasOwn(scouts,o.worker))) throw Error();
     const next=JSON.stringify(data.orders);
     if (!ordersAvailable || previous!==next) {
      ordersAvailable=true;
      orders=data.orders; previous=next;
      syncOrders(); renderCaseInspector(chosen);
      const opened=orders.find(o=>o.ticket===activeOrder);
      if (opened && $('detail').open) showOrder(opened);
     }
     $('ordersError')?.remove();
    } catch {
     if (ordersAvailable) { ordersAvailable=false; renderCaseInspector(chosen); }
     if (!$('ordersError')) {
      const note=el('p','프로젝트 업무 갱신 대기','meta');note.id='ordersError';note.setAttribute('role','status');
      $('groups').before(note);
     }
    } finally { window.setTimeout(readOrders,3000); }
   }
   readOrders();
  }
 }
})();
