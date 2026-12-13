'use strict'
// A single encounter spans all current work. A task can add a second person
// during independent review, and several tasks can share the same artist.
function makeRaid(reduced=false){
  const scene={enemy:'armor',members:[],tasks:new Map(),win:null,reduced,labels:true,offline:false,
    origin:0,special:null,next:0,cut:null}
  let failed=false
  function sync(cast,jobs,acked,t,settle=false){
    if(!jobs){
      scene.offline=true;scene.win=null;scene.special=null
      return
    }
    settle=settle||scene.offline
    scene.offline=false
    const present=new Set(cast.map(e=>e.id))
    const available=new Map(people.filter(p=>p.id!=='elvin'&&present.has(p.id)).map(p=>[p.id,p]))
    const current=new Map(),duties=new Map(),results=new Map()
    function assign(id,j,kind){
      if(!available.has(id))return
      let item=duties.get(id)
      if(!item){
        item={p:available.get(id),kind,jobs:[]}
        duties.set(id,item)
      }
      if(kind==='work')item.kind=kind
      if(!item.jobs.some(task=>task.id===j.id))item.jobs.push(j)
    }
    for(const j of jobs){
      if(!j.id||j.demo||j.pending||j.isMaster)continue
      let kind=dutyPhase(j)
      if(kind==='done'&&j.runState==='ready_for_human_merge')kind='ready'
      results.set(j.id,kind)
      if(kind==='ready'&&(!scene.tasks.has(j.id)||acked?.has(j.id)))continue
      if(!['work','checking','review','merge','ready'].includes(kind))continue
      const reviewer=kind==='checking'?j.activeReviewerId:null
      if(!available.has(j.employeeId)&&!available.has(reviewer))continue
      current.set(j.id,j)
      assign(j.employeeId,j,kind)
      if(reviewer)assign(reviewer,j,'checking')
    }
    if(!scene.tasks.size&&current.size){
      scene.origin=t;scene.next=t;scene.special=null
    }
    if(settle||!scene.tasks.size)failed=false
    for(const id of scene.tasks.keys()){
      if(!current.has(id)&&results.get(id)!=='done')failed=true
    }
    const completed=scene.tasks.size&&!current.size&&!failed&&!settle
    if(current.size||settle)scene.win=null
    else if(completed){scene.win=t;scene.special=null}
    // Keep slot and phase through polling and reassignment. Never materialize
    // a second copy of a person who is both working and reviewing.
    const members=[]
    for(const m of scene.members){
      const next=duties.get(m.p.id)
      if(next){
        members.push({...m,...next,left:null})
        duties.delete(m.p.id)
      }else if(!settle&&!reduced&&(m.left==null||t-m.left<1.05)){
        members.push({...m,left:m.left??t})
      }
    }
    for(const item of duties.values()){
      let slot=0
      while(members.some(m=>m.slot===slot))slot++
      members.push({...item,slot,entered:settle||reduced?t-2:t,left:null})
    }
    scene.tasks=current
    scene.members=members
  }
  function advance(t){
    scene.members=scene.members.filter(m=>m.left==null||t-m.left<1.05)
    if(scene.win!=null&&t-scene.win>3.42){
      scene.win=null
      scene.enemy=nextOpponent(scene.enemy)
      scene.origin=t
    }
    chooseMove(scene,t)
  }
  return {scene,sync,advance}
}
// Deliberately isolated: these synthetic jobs never go to the board or an API.
function raidExample(t){
  const peopleOnCall=[
    ['mikasa','화면 개선',0,12.1],
    ['levi','코드 검수',2.6,15.1],
    ['hange','흐름 검증',4.9,15.1],
    ['armin','데이터 대조',7.2,15.1],
    ['eren','문구 검토',18.8,30.7],
    ['jean','자료 정리',19.8,32.5],
    ['petra','안내문 작성',20.9,32.5],
    ['sasha','기능 점검',22,32.5]
  ]
  return peopleOnCall.filter(a=>a[2]<=t).map(([employeeId,title,start,end])=>{
    const done=t>=end
    return {id:'practice-'+employeeId,title,employeeId,runState:done?'merged':'running',
      taskState:done?'completed':'active',activeReviewerId:employeeId==='mikasa'&&t>8&&!done?'sasha':''}
  })
}
let raidAssets
function loadRaid(){
  if(!raidAssets){
    raidAssets=Promise.all([loadVillageImages(),...raidFiles
      .map(k=>loadImage(k,'/sprites/hunt/'+k+'.webp'))]).catch(err=>{raidAssets=null;throw err})
  }
  return raidAssets
}
window.mountLiveHunt=function(stage,reduced,onReady){
  const host=document.createElement('section')
  host.className='raid';host.setAttribute('aria-label','대원 합동 전장')
  host.innerHTML=`
    <div class="raid-tools">
      <div><strong class="raid-status" role="status"></strong>
        <span class="raid-tally"></span></div>
      <div>
        <select class="raid-enemy" aria-label="상대 거인 선택"></select>
        <button type="button" class="raid-labels" aria-pressed="true">이름표</button>
        <button type="button" class="raid-pause"></button>
        <button type="button" class="raid-expand" aria-label="전장 전체 화면" title="전체 화면">⛶</button>
      </div>
    </div>
    <canvas class="raid-film" width="1672" height="941" aria-label="실시간 거인 사냥"></canvas>
    <div class="raid-strip"><div class="raid-party"></div>
      <div class="raid-previews"><button type="button" class="raid-demo">▶ 합동 시연</button>
        <button type="button" class="raid-relay" title="거인 14종과 대원 30명의 필살기 · 2분">전원 시연</button></div>
    </div>`
  stage.append(host)
  const get=cls=>host.querySelector('.raid-'+cls)
  const canvas=get('film'),c=canvas.getContext('2d',{alpha:false})
  const live=makeRaid(reduced)
  let active=live,demo=false,loaded=false,closed=false,failed=false
  let paused=reduced,dirty=true,focus='',now=0,last,menu='',cast=[],marks=[]
  const liveCount=()=>live.scene.members.filter(m=>m.left==null).length
  const pause=get('pause'),example=get('demo'),labels=get('labels'),enemy=get('enemy')
  const relayButton=get('relay')
  for(const k of foeOrder){
    const option=new Option(raidNames[k]+' · '+opponents[k][1],k)
    enemy.add(option)
  }
  function updateTools(){
    active.scene.reduced=paused
    pause.textContent=paused?'재생':'일시 정지'
    pause.setAttribute('aria-pressed',String(paused))
    labels.setAttribute('aria-pressed',String(active.scene.labels))
    enemy.value=active.scene.enemy
    enemy.title=opponents[active.scene.enemy].slice(0,2).join(' · ')
    enemy.disabled=demo!=='relay'&&active.scene.win!=null
    example.textContent=demo?'시연 종료':'▶ 합동 시연'
    get('previews').hidden=live.scene.offline||!!liveCount()||live.scene.win!=null
    relayButton.hidden=!!demo
    dirty=true
  }
  function showPreview(enabled){
    if(enabled&&(liveCount()||live.scene.offline))return
    demo=enabled;focus='';menu=''
    if(enabled){
      active=makeRaid()
      active.scene.enemy=live.scene.enemy
      active.scene.labels=live.scene.labels
      paused=false
    }else{
      active=live;paused=reduced
    }
    now=0;last=undefined
    updateTools()
  }
  function sync(employees,jobs,acked,settle){
    cast=employees
    if(demo){
      live.sync(cast,jobs,acked,0,true)
      if(liveCount()||live.scene.offline)showPreview(false)
    }else live.sync(cast,jobs,acked,now,settle||paused||!stage.classList.contains('has-raid'))
    updateTools()
  }
  function drawPanel(){
    const {members,offline,tasks,win}=active.scene
    const team=members.filter(m=>m.left==null)
    const msg=offline?'연결 대기':demo==='relay'?'전원 시연 '+(active.scene.cut.i+1)+'/14':demo?'합동 시연':win!==null?'토벌 완료':team.length?'실시간 전장':'출격 대기'
    const tally=offline?'업무 상태 확인 중':win!==null?'임무 완료 · 대원 귀환':team.length?
      team.length+'명 출격 · 업무 '+tasks.size+'건':districtNames[districts[active.scene.enemy]]
    const key=JSON.stringify([demo,msg,tally,active.scene.showRoles,team.map(m=>[m.p.id,m.slot,m.kind,m.jobs.map(j=>[j.id,j.title])])])
    if(menu===key)return
    menu=key
    host.classList.toggle('is-demo',demo)
    get('status').textContent=msg
    get('tally').textContent=tally
    const party=get('party')
    party.replaceChildren()
    if(!team.length){
      party.textContent=offline?'다시 연결되면 전투가 이어집니다.':win!==null?'대원들이 마을로 복귀합니다.':
        '담당자가 작업을 시작하면 이곳에 출격합니다.'
    }
    for(const m of team){
      const b=document.createElement(demo?'span':'button')
      b.className='raid-member'
      b.style.setProperty('--tone',frontTints[m.slot%frontTints.length])
      if(!demo){
        b.type='button';b.dataset.st='open';b.dataset.job=m.jobs[0].id
        b.onfocus=b.onpointerenter=()=>{focus=m.p.id;dirty=true}
        b.onblur=b.onpointerleave=()=>{focus='';dirty=true}
      }
      const icon=document.createElement('canvas')
      icon.width=icon.height=88
      head(icon.getContext('2d'),m.p,0,44,89,88)
      const who=document.createElement('b')
      who.textContent=m.p.name+(active.scene.showRoles?" · "+m.p.role:"")
      const detail=document.createElement('small')
      detail.textContent=dutyKinds[m.kind].label+(m.jobs.length>1?' · '+m.jobs.length+'건':'')
      b.title=m.jobs.map(j=>j.title).join(' / ')
      b.append(icon,who,detail)
      party.append(b)
    }
    updateTools()
  }
  function disconnected(){
    live.sync(cast,null,null,now)
    if(demo)showPreview(false)
    dirty=true
  }
  pause.onclick=()=>{paused=!paused;last=undefined;updateTools()}
  labels.onclick=()=>{active.scene.labels=!active.scene.labels;updateTools()}
  enemy.onchange=()=>{
    if(!foeOrder.includes(enemy.value)||enemy.disabled)return
    if(demo==='relay'){
      let start=0
      for(let i=0;i<foeOrder.indexOf(enemy.value);i++)start+=exhibitionAt(start).duration
      now=start+(paused?.69:0)
      last=undefined;dirty=true
      return
    }
    active.scene.enemy=enemy.value
    active.scene.origin=now
    updateTools()
  }
  example.onclick=()=>showPreview(!demo)
  relayButton.onclick=()=>showPreview('relay')
  get('expand').hidden=!document.fullscreenEnabled
  get('expand').onclick=async()=>{
    if(document.fullscreenElement===host)await document.exitFullscreen()
    else await host.requestFullscreen().catch(()=>{})
  }
  canvas.onclick=e=>{
    if(demo||active.scene.offline)return
    const rect=canvas.getBoundingClientRect(),unit=Math.min(rect.width/(W+2*extraX),rect.height/(H+2*extraY))
    const x=(e.clientX-rect.left-rect.width/2)/unit+W/2,y=(e.clientY-rect.top-rect.height/2)/unit+H/2
    const mark=marks.slice().reverse().find(a=>a.m.left==null&&Math.hypot(a.x-x,a.y-y)<Math.max(50,172*a.sc))
    if(mark)Array.from(get('party').children).find(b=>b.dataset.job===mark.m.jobs[0].id)?.click()
  }
  const top=stage.querySelector('.st-switch'),bottom=stage.querySelector('.st-hud')
  let extraX=0,extraY=0,scale=1
  const observer=new ResizeObserver(()=>{
    host.style.setProperty('--raid-top',top.offsetHeight+'px')
    host.style.setProperty('--raid-bottom',bottom.offsetHeight+'px')
    if(canvas.clientHeight&&canvas.clientWidth){
      const ratio=canvas.clientWidth/canvas.clientHeight
      extraX=Math.round(Math.max(0,Math.min(286,(H*ratio-W)/2)))
      extraY=Math.round(Math.max(0,Math.min(222,(W/ratio-H)/2)))
      const vw=W+2*extraX,vh=H+2*extraY
      scale=Math.min(1,Math.min(canvas.clientWidth/vw,canvas.clientHeight/vh)*devicePixelRatio)
      const width=Math.round(vw*scale),height=Math.round(vh*scale)
      if(canvas.width!==width)canvas.width=width
      if(canvas.height!==height)canvas.height=height
    }
    dirty=true
  })
  observer.observe(top);observer.observe(bottom);observer.observe(canvas)
  let due=0
  function tick(ts,visible,rolesOn){
    if(!visible||document.hidden){last=undefined;return}
    if(!loaded)return
    if(active.scene.showRoles!==rolesOn){active.scene.showRoles=rolesOn;dirty=true}
    const stop=paused||active.scene.offline
    if(!dirty&&(stop||(last!==undefined&&ts+1<due)))return
    // Keep the frame deadline independent from browser scheduling jitter.
    due=(last===undefined||ts-due>65||dirty?ts:due)+1000/30
    if(last!==undefined&&!stop)now+=Math.min(.1,(ts-last)/1000)
    last=ts
    if(demo){
      if(now>=(demo==='relay'?exhibitionLength:36))showPreview(false)
      else if(demo==='relay')runExhibition(active,now)
      else active.sync(people,raidExample(now),null,now)
    }
    if(demo!=='relay')active.advance(now)
    drawPanel()
    c.setTransform(scale,0,0,scale,extraX*scale,extraY*scale)
    marks=paintRaid(c,active.scene,now,focus,extraX,extraY)
    dirty=false
  }
  let loading=false
  function prepare(){
    if(loading||failed||loaded)return
    loading=true
    loadRaid().then(()=>{
      if(closed)return
      loaded=true
      updateTools();onReady()
    }).catch(()=>{failed=true})
  }
  updateTools()
  return {prepare,sync,tick,disconnected,get ready(){return loaded},get count(){return liveCount()},
    close(){closed=true;observer.disconnect();host.remove()}}
}
