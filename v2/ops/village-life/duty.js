'use strict'
// Project the current stage snapshot onto the cast. Only a confirmed success
// following a visible assignment can trigger the short walk back to Elvin.
function dutyPhase(j){
  const run=j.runState,stage=j.activeStage||j.autoStage
  if(j.cancelled||j.superseded||['failed','cancelled'].includes(j.taskState))return
  if(j.pending||stage==='submitting')return 'submit'
  if(j.autoStop)return 'blocked'
  // A retry can already be on the board while the previous run is still
  // the most recent stored attempt. Use the board until a new run arrives.
  if(['prepare','briefing','consult','advisory','council'].includes(stage))return 'command'
  if(['queued','waiting','aside_waiting'].includes(stage))return 'queued'
  if(stage==='merge'||stage==='conflict_rebase')return 'merge'
  if(j.activeReviewerId&&['running','ready_for_human_merge','review_pending'].includes(run)&&
      !['completed','blocked'].includes(j.taskState))return 'checking'
  if(j.activeStage==='work'&&!['running','queued','review_pending'].includes(run))return 'work'
  if(['failed','cancelled','cancelled_superseded','handed_over','rejected','reverted'].includes(run))return
  if(j.taskState==='blocked'||run==='blocked')return 'blocked'
  if(j.taskState==='completed')return 'done'
  if(j.isMaster)return j.status==='working'?'command':undefined
  if(run==='merged'||run==='completed'||j.consultCompleted)return 'done'
  if(run==='ready_for_human_merge')return 'ready'
  if(run==='review_pending')return 'review'
  if(run==='queued')return 'queued'
  if(j.stuck)return 'blocked'
  if(run==='running'||j.status==='working'){
    if(j.hasReview)return 'checking'
    if(j.hasArtifact)return 'review'
    return 'work'
  }
}
const dutyKinds={
  submit:  {priority:6,label:'접수 중',action:'work'},
  command: {priority:5,label:'업무 배정',action:'work'},
  work:    {priority:6,label:'작업 중',action:'work'},
  checking:{priority:5,label:'검수 중',action:'work',choice:['tidy','검수 기록 정리']},
  merge:   {priority:5,label:'합병 진행',action:'work',choice:['tidy','결과물 정리']},
  review:  {priority:4,label:'검수 대기',action:'work',choice:['tidy','제출 자료 정리']},
  queued:  {priority:3,label:'배정 대기',action:'wait'},
  ready:   {priority:2,label:'합병 대기',action:'wait'},
  blocked: {priority:1,label:'보류',action:'wait'},
  report:  {priority:4,label:'완료 보고',action:'report',choice:['letter','결과 전달']}
}
function setupDuty(cast){
  const byId=new Map(cast.map(p=>[p.id,p]))
  const reports=new Map(),current=new Map()
  const tables=[[615,409],[1022,441],[516,548],[978,610],[568,245],[1150,527]]
  let seen=new Map(),pairs=new Map()
  function sync(jobs,t,settle=false,acked){
    const next=new Map()
    const reviews=[]
    current.clear()
    if(settle)reports.clear()
    function assign(p,kind,id){
      if(!p)return
      const old=current.get(p)
      if(!old||old.priority<dutyKinds[kind].priority)current.set(p,{...dutyKinds[kind],kind,id})
    }
    for(const j of jobs){
      const kind=dutyPhase(j)
      if(!kind)continue
      if((kind==='blocked'||kind==='ready')&&acked?.has(j.id))continue
      const p=byId.get(j.employeeId)
      if(kind==='done'){
        if(!settle&&p?.room&&seen.get(j.id)===p&&!reports.has(p)){
          reports.set(p,{...dutyKinds.report,kind:'report',id:j.id})
        }
        continue
      }
      const chief=byId.get('elvin')
      if(kind==='submit'||kind==='command'||kind==='queued')assign(chief,kind==='submit'?'submit':'command',j.id)
      if(kind==='submit'||kind==='command'||!p)continue
      assign(p,kind,j.id)
      if(kind==='checking'&&j.activeReviewerId&&p.room)reviews.push(j)
      if(kind!=='blocked')next.set(j.id,p)
    }
    // Only show a transfer for a confirmed live pair. One body per person,
    // even if the same reviewer has multiple requests or a job of their own.
    const active=new Map()
    for(const j of reviews){
      const author=byId.get(j.employeeId),reader=byId.get(j.activeReviewerId)
      if(!reader||reader===author||current.get(author)?.id!==j.id||
          current.get(reader)?.priority>=dutyKinds.queued.priority)continue
      const prev=pairs.get(j.runId)
      const pair=!settle&&prev?.author===author&&prev.reader===reader?prev:
        {author,reader,settled:settle}
      active.set(j.runId,pair)
      current.set(author,{id:j.id,priority:5,kind:'handoff',action:'meeting',pair:reader,
        session:pair,label:'서류 전달',choice:['letter','검수 자료 전달']})
      current.set(reader,{...dutyKinds.checking,kind:'checking',id:j.id,action:'review',pair:author,
        session:pair,choice:['lens','제출 자료 대조']})
    }
    pairs=active
    seen=next
    for(const [p,report] of reports){
      if(current.get(p)?.priority>=dutyKinds.queued.priority||
          !jobs.some(j=>j.id===report.id&&j.employeeId===p.id&&dutyPhase(j)==='done'))reports.delete(p)
    }
  }
  // Reserve distinct positions around the command table for simultaneous reports.
  const stations=[[724,440],[959,429],[742,535],[933,532],[835,581],[837,344]]
  function orders(set,t,paths){
    const taken=new Set([...pairs.values()].map(pair=>pair.place))
    for(const pair of pairs.values()){
      const {author,reader}=pair
      const a=paths.get(author),b=paths.get(reader)
      if(!pair.place){
        if(!reader.room)pair.place=[reader.x-61,reader.y]
        else{
          let best=Infinity
          for(const place of tables){
            if(taken.has(place))continue
            const [x,y]=place
            const distance=Math.hypot(x-a.x,2*(y-a.y))+Math.hypot(x+60-b.x,2*(y-b.y))
            if(distance<best){best=distance;pair.place=place}
          }
          if(!pair.place)continue
        }
        taken.add(pair.place)
      }
      const [x,y]=pair.place
      const span=Math.round((88+.07*y)*.51)
      Object.assign(current.get(author),{x,y})
      Object.assign(current.get(reader),{x:reader.room?x+span:reader.x,y})
    }
    const slots=new Set()
    for(const [p,r] of reports){
      if(r.slot===undefined)continue
      if(t-r.start>=29||t-r.arrived>=2.8){reports.delete(p);continue}
      slots.add(r.slot)
    }
    for(const [p,r] of reports){
      if(r.slot===undefined){
        const from=paths.get(p)
        let slot=-1,nearest=Infinity
        for(const [i,[x,y]] of stations.entries()){
          if(slots.has(i))continue
          const distance=Math.hypot(x-from.x,(y-from.y)*2.05)
          if(distance<nearest){slot=i;nearest=distance}
        }
        if(slot===-1)continue
        r.slot=slot;r.start=t;slots.add(slot)
        ;[r.x,r.y]=stations[slot]
      }
      set(p,r)
    }
    const chief=byId.get('elvin')
    if(chief&&!current.has(chief)){
      if(reports.size)set(chief,{action:'work',label:'보고 접수',kind:'command'})
      else if([...current.values()].some(j=>j.action==='work'))set(chief,{action:'work',label:'지휘 중',kind:'command'})
    }
    for(const [p,j] of current)if(!reports.has(p)){
      if(j.session&&!j.session.place)set(p,{...dutyKinds.checking,id:j.id,kind:'checking'})
      else set(p,{...j})
    }
  }
  return {sync,orders,priority:p=>current.get(p)?.priority||0}
}
