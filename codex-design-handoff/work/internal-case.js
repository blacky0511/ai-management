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
