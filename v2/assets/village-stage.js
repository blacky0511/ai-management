'use strict'
// Bundled with the same cast, artwork coordinates and movement code as village-life.
// The existing stage owns the clock, task polling and click/keyboard actions.
let villageImages
function loadVillageImages(){
  if(!villageImages){
    const keys=['furniture','props','stand','walk-side','walk-in','walk-out','vest','vest-side','vest-in',
      'vest-out','mantle','trio-heads','trio-jackets','tools','sun','moon',...rooms.map(r=>r[1]),
      ...new Set(people.map(p=>'heads-'+p.sheet)),...Array.from({length:7},(_,i)=>'angle-'+(i+1))]
    villageImages=Promise.all(keys.map(key=>loadImage(key,'/sprites/village/'+key+'.webp')))
      .catch(error=>{villageImages=null;throw error})
  }
  return villageImages
}
window.mountVillageStage=function(stage,reduced,onReady,roles={}){
  // Both scenes use this cast. Keep labels in sync with the employee directory.
  for(const p of people)p.role=roles[p.id]||p.role
  const host=stage.querySelector('.st-yard')
  const floor=host.querySelector('.yard-floor'),ctx=floor.querySelector('canvas').getContext('2d',{alpha:false})
  const rail=host.querySelector('.yard-team'),status=host.querySelector('.yard-status')
  const pause=host.querySelector('.yard-pause'),buttons=new Map(),cards=[]
  let cast=[],duty,living,focus,loaded=false,paused=reduced,dirty=true
  let clock=0,last=0,lastCards=-1,sky,offset=0,pageSize=4,order=[],roster='',offline=false
  function updatePause(){
    pause.textContent=paused?'움직임 재생':'일시 정지'
    pause.setAttribute('aria-pressed',String(paused))
  }
  updatePause()
  pause.onclick=()=>{paused=!paused;last=0;dirty=true;updatePause()}
  const back=host.querySelector('.yard-prev'),forward=host.querySelector('.yard-next')
  function turn(delta){
    const n=Math.ceil(order.length/pageSize)
    offset=((Math.floor(offset/pageSize)+delta+n)%n)*pageSize
    dirty=true
  }
  back.onclick=()=>turn(-1)
  forward.onclick=()=>turn(1)
  function button(parent,cls){
    const b=document.createElement('button')
    b.className=cls;b.type='button'
    b.onpointerenter=b.onfocus=()=>{focus=b.dataset.emp;dirty=true}
    b.onpointerleave=b.onblur=()=>{focus=null;dirty=true}
    parent.append(b)
    return b
  }
  function bind(b,p,job,caption){
    const label=p.name+' · '+p.role+' · '+caption
    if(b.getAttribute('aria-label')!==label||b.dataset.job!==(job?.id||'')){
      b.dataset.emp=p.id
      b.dataset.job=job?.id||''
      b.dataset.st=job?.id?'open':'actor'
      b.title=label
      b.setAttribute('aria-label',label)
    }
  }
  function sync(employees,jobs,settle,acked){
    const ids=new Set(employees.map(e=>e.id))
    const next=people.filter(p=>ids.has(p.id))
    const key=next.map(p=>p.id).join(',')
    if(roster!==key){
      cast=next;roster=key
      duty=setupDuty(cast)
      for(const b of buttons.values())b.remove()
      buttons.clear()
      for(const p of cast){
        const b=button(floor,'yard-actor')
        b.innerHTML='<span><b></b><small></small></span>'
        b.firstChild.lastChild.textContent=p.role
        buttons.set(p,b)
      }
      settle=true
    }
    if(!duty)return
    offline=false
    duty.sync(jobs,clock,settle||paused,acked)
    if(settle||paused||!living)living=setupLiving(duty,cast)
    dirty=true
  }
  function disconnected(){
    if(!duty)return
    offline=true
    duty.sync([],clock,true)
    dirty=true
  }
  // Keep the name and role together. Prefer the last clear spot, then the
  // closest free edge of the actor. Never discard a label in a crowded group.
  function placeLabels(poses){
    const width=floor.clientWidth,height=floor.clientHeight
    if(!width||!height)return
    const obstacles=[],tags=[]
    for(const s of poses){
      const b=buttons.get(s.p),tag=b.firstChild
      const x=s.x*width/W,y=s.y*height/H,body=b.offsetHeight
      obstacles.push({x,y:y-body/2,w:body*.16,h:body*.49})
      tags.push({b,tag,x,y,body,w:tag.offsetWidth/2,h:tag.offsetHeight/2})
    }
    // Place the bottom row first. There is less room to move a tag at the edge.
    tags.sort((a,b)=>b.y-a.y)
    for(const {b,tag,x,y,body,w,h} of tags){
      const side=body*.18+w+3,below=h+3,above=-body-h-3
      const choices=[[0,below],[0,above],[side,-body*.45],[-side,-body*.45],
        [side,below],[-side,below],[side,above],[-side,above],
        [side,-h],[-side,-h],[side,h-body],[-side,h-body],
        [w*.8,below],[-w*.8,below],[w*.8,above],[-w*.8,above]]
      let best=Infinity,winner
      for(let i=0;i<choices.length;i++){
        const [dx,dy]=choices[i]
        const cx=Math.max(w+2,Math.min(width-w-2,x+dx)),cy=Math.max(h+2,Math.min(height-h-2,y+dy))
        let score=i===b.anchor?-1:i
        for(const o of obstacles){
          const ox=w+o.w+2-Math.abs(o.x-cx),oy=h+o.h+2-Math.abs(o.y-cy)
          if(ox>0&&oy>0)score+=o.tag?10000+ox*oy*10:20+ox*oy
        }
        if(score<best){
          best=score
          winner={i,x:cx,y:cy,w,h,tag:true}
        }
        if(score<0)break
      }
      obstacles.push(winner)
      b.anchor=winner.i
      tag.style.left='calc(50% + '+Math.round(winner.x-x)+'px)'
      tag.style.top='calc(100% + '+Math.round(winner.y-y)+'px)'
    }
  }
  function drawPeople(poses){
    for(const s of poses){
      const b=buttons.get(s.p),job=s.job
      const state=job?.label||''
      const caption=state?(s.dir&&s.onTask?'이동 중':state):'휴식'
      const text=s.say?s.p.name+'　'+s.say:s.p.name+(state?' · '+caption:'')
      b.toggleAttribute('data-speaking',!!s.say)
      const name=b.firstChild.firstChild
      if(name.textContent!==text)name.textContent=text
      if(b.dataset.state!==(job?.kind||''))b.dataset.state=job?.kind||''
      bind(b,s.p,job,caption)
      if(b.x===s.x&&b.y===s.y&&b.sit===s.sit)continue
      b.x=s.x;b.y=s.y;b.sit=s.sit
      b.style.left=(100*s.x/W)+'%'
      b.style.top=(100*s.y/H)+'%'
      b.style.height=(100*s.h*(1-.14*(s.sit||0))/H)+'%'
      b.style.zIndex=Math.round(s.y)
    }
  }
  function handoffPanel(c,s){
    const w=c.canvas.width,h=Math.min(435,w*.89)
    const room=images[rooms[s.receiver.p.room][1]]
    const scale=Math.max(w/room.width,400/room.height)
    c.drawImage(room,(w-room.width*scale)/2,(400-room.height*scale)/2,room.width*scale,room.height*scale)
    c.fillStyle=sky==='moon'?'#0e1f498c':'#22140d55'
    c.fillRect(0,0,w,400)
    const a={...s,x:w/2-.255*h,y:h+14,h},b={...s.receiver,x:w/2+.255*h,y:h+14,h}
    figure(c,a.p,a,clock)
    figure(c,b.p,b,clock)
    drawDraft(c,a,b)
  }
  function drawCards(poses){
    const byPerson=new Map(poses.map(s=>[s.p,s]))
    const rank=p=>byPerson.get(p).job?.priority||0
    const sorted=cast.slice().sort((a,b)=>rank(b)-rank(a))
    const active=sorted.filter(p=>rank(p)>=4)
    const columns=host.clientWidth<520?2:host.clientWidth<880?3:4
    const rows=host.clientWidth<650?Math.min(3,Math.max(1,Math.floor((rail.clientHeight-36)/130))):1
    const size=columns*rows
    if(rail.dataset.rows!==String(rows))rail.dataset.rows=rows
    if(size!==pageSize||sorted.some((p,i)=>p!==order[i]))offset=0
    order=sorted;pageSize=size
    const section=order.slice(offset,offset+size)
    const pages=Math.ceil(order.length/size)
    status.textContent=offline?'연결 대기 중 · 업무 상태 확인 불가':
      (active.length?'업무 현황 · '+active.length+'명':'마을의 일상')+'　'+(1+offset/size)+' / '+pages
    back.disabled=forward.disabled=pages<=1
    if(!rail.clientHeight)return
    while(cards.length>section.length)cards.pop().b.remove()
    for(const [i,p] of section.entries()){
      if(!cards[i]){
        const b=button(rail,'yard-card')
        b.innerHTML='<canvas aria-hidden="true" height="400"></canvas><span><b></b><em></em></span><small></small>'
        cards.push({b,c:b.firstChild.getContext('2d',{alpha:false})})
      }
      const {b,c}=cards[i],s=byPerson.get(p),job=s.job
      const width=Math.max(1,Math.round(400*b.clientWidth/Math.max(1,b.clientHeight)))
      if(c.canvas.width!==width)c.canvas.width=width
      const working=!!s.onTask&&job?.action!=='wait'
      const moving=s.dir&&working
      const pose=gesture({p,facing:'stand',flip:1},working,clock,job?.choice)
      if(s.receiver)handoffPanel(c,s)
      else if(moving){
        c.drawImage(images[sky],Math.max(0,Math.min(W-210,s.x-105)),Math.max(0,s.y-157),210,156,0,0,width,400)
        figure(c,p,{...s,h:467,x:width*.56,y:471},clock)
      }else closeup(c,p,pose,clock,sky)
      const label=moving?'이동 중':job?.label||'휴식'
      const name=p.name+' · '+label
      let action=moving?(job.action==='report'?'지휘 원탁':rooms[p.room][0]):pose.activity.caption
      if(job?.session){
        if(moving)action=job.pair.name+' 쪽으로 이동'
        else if(s.say)action=s.say
        else if(job.session.arrived===undefined)action=job.pair.name+' 기다리는 중'
        else if(job.label==='서류 받는 중')action=job.pair.name+'에게서 자료 받기'
        else action=job.pair.name+' · '+pose.activity.caption
      }
      if(b.children[1].firstChild.textContent!==name){
        b.children[1].firstChild.textContent=name
        b.children[1].lastChild.textContent=' · '+p.role
      }
      if(b.lastChild.textContent!==action)b.lastChild.textContent=action
      bind(b,p,job,label+' · '+action)
    }
  }
  let showRoles
  function tick(ts,tod,visible,rolesOn){
    if(!loaded||!living||!visible||document.hidden||!stage.clientWidth){last=0;return}
    if(rolesOn!==showRoles){showRoles=rolesOn;dirty=true}
    const light=tod==='night'?'moon':'sun'
    if(light!==sky){sky=light;dirty=true}
    if(!dirty&&(paused||ts-last<1000/30-1))return
    if(!paused&&last)clock+=Math.min(ts-last,100)/1000
    last=ts
    const poses=living.update(clock)
    const gate=Math.max(0,Math.min(1,(clock%48-2)/2,(18-clock%48)/2))
    courtyard(ctx,clock,sky,poses,cast.find(p=>p.id===focus),null,easeInOut(gate))
    drawPeople(poses)
    if(dirty||clock-lastCards>.075){placeLabels(poses);drawCards(poses);lastCards=clock}
    dirty=false
  }
  const top=stage.querySelector('.st-switch'),bottom=stage.querySelector('.st-hud')
  const observer=new ResizeObserver(()=>{
    dirty=true
    if(!stage.classList.contains('has-yard'))return
    host.style.setProperty('--yard-top',top.offsetHeight+'px')
    host.style.setProperty('--yard-bottom',bottom.offsetHeight+'px')
  })
  observer.observe(floor)
  observer.observe(host)
  observer.observe(top)
  observer.observe(bottom)
  loadVillageImages().then(()=>{
    if(!host.isConnected)return
    loaded=true
    onReady()
  }).catch(()=>{if(host.isConnected)host.hidden=true})
  return {sync,tick,disconnected,get ready(){return loaded&&cast.length>0},close(){observer.disconnect()}}
}
