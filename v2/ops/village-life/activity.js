'use strict'
// Each entry pairs a gesture and a caption for work, then for a break.
const activities={
  elvin:      [['assign','업무 경로 배정'],['observe','광장 둘러보기']],
  levi:       [['lens','코드 대조'],['tea','홍차 한 모금']],
  hange:      [['flask','시약 관찰'],['butterfly','나비 관찰']],
  mikasa:     [['pen','화면 스케치'],['bird','참새와 쉬기']],
  armin:      [['route','전송 경로 추적'],['book','여행기 읽기']],
  sasha:      [['timer','실행 시간 측정'],['bread','갓 구운 빵 맛보기']],
  bertholdt:  [['match','장부와 결제액 대조'],['cool','장부 옆에서 차 식히기']],
  jean:       [['compare','이관 전후 대조'],['polish','머그잔 닦기']],
  connie:     [['repeat','반복 주기 재기'],['juggle','사과 던져 받기']],
  reiner:     [['viewport','화면 폭 바꿔 보기'],['mug','맥아차 한 모금']],
  oluo:       [['index','안내서에 색인 달기'],['recite','책을 펴고 낭독하기']],
  eld:        [['check','재현 순서 점검'],['whistle','새와 휘파람 주고받기']],
  annie:      [['dedup','중복 자료 골라내기'],['water','화분에 물 주기']],
  pieck:      [['price','지난주와 시세 비교'],['postcards','여행 엽서 넘겨 보기']],
  pixis:      [['chime','정각에 종 울리기'],['toast','잔을 들어 인사하기']],
  marlo:      [['audit','인수증 도장 확인'],['align','잉크병과 펜 정돈']],
  miche:      [['abacus','정산 금액 합산'],['scent','커피 향 맡기']],
  onyankopon: [['parcel','배포 꾸러미 점검'],['wheels','장난감 수레 굴리기']],
  porco:      [['sort','계정별 요청서 분류'],['apple','사과 한입 베어 물기']],
  kenny:      [['lamp','야간 등불 점검'],['tip','모자챙 들어 인사하기']],
  yelena:     [['manual','교대 안내서 정리'],['steep','찻물 우리는 시간 재기']],
  nile:       [['roster','당번표 빈칸 확인'],['leaves','마른 잎 다듬기']],
  floch:      [['lookout','성문 쪽 교대 확인'],['glide','종이비행기 날리기']],
  eren:       [['headline','검색어에 밑줄 긋기'],['toss','동전 앞뒤 맞히기']],
  falco:      [['seal','재방문 안내장 봉인'],['feed','참새에게 빵 나누기']],
  historia:   [['reply','고객 편지에 답장'],['bouquet','꽃잎에 앉은 나비 보기']],
  moblit:     [['palette','표지 배색 맞추기'],['sketch','꽃 색깔 그려 보기']],
  petra:      [['shorten','긴 문장 교정'],['tart','딸기 타르트 맛보기']],
  zeke:       [['journey','이용 순서 설계'],['pieces','말을 옮겨 길 찾기']],
  ymir:       [['camera','첫 장면 구도 잡기'],['snap','지나가는 나비 찍기']],
  hitch:      [['news','소식지 첫 사진 고르기'],['music','하모니카 연주']]
}
function gesture(s,working,t,choice){
  const p=s.p
  const clock=t*(.9+.22*rand(p.index+33))+p.index*1.73
  if(!choice&&working){
    if(p.id==='levi'&&clock%14>10)choice=['tidy','검수 기록 정리']
    if(p.id==='hange'&&clock%12>7)choice=['pen','실험 결과 기록']
    if(p.id==='mikasa'&&clock%16>12)choice=['letter','수정안 봉인']
  }
  const [kind,caption]=choice||activities[p.id][working?0:1]
  s.activity={kind,caption,working,clock}
  if(kind==='pen')s.frame=5
  else if(kind==='book')s.frame=clock%4.2<.68?3:2
  else if(kind==='lens')s.frame=3
  else if(kind==='bird'||kind==='butterfly')s.frame=0
  else if(['tea','bread','apple','mug'].includes(kind))s.frame=7
  else if(personalMoves[kind])s.frame=0
  else s.frame=6
  return s
}

// The sleeve, elbow and glove come from the same uniform. The cup stays
// level as the forearm turns about the elbow; it tips only at the lips.
const serving={
  chest:new Path2D('M-65 52L-24 48L6 99V104L-10 104L-16 98L-32 98L-65 77Z'),
  quill:new Path2D('M-58 60Q-33 59 -14 84L-6 97L-16 94Q-37 83 -58 60Z'),
  vestChest:new Path2D('M-62 58H-25L2 102L-4 109L-25 107L-62 76Z'),
  vestQuill:new Path2D('M-59 66Q-36 65 -14 94L-8 104L-19 101Q-42 87 -59 66Z'),
  torso:new Path2D('M-100 0H36V97H-28L-47 107L-56 119Q-74 130 -89 116H-107Z'),
  base:new Path2D('M29 0H120V512H-120V150H-46V111L-31 91H29Z'),
  sleeve:new Path2D('M-92 121L-85 112L-60 83L-51 76L-37 92L-46 105L-57 130Q-63 142 -79 146Q-93 145 -92 121Z'),
  glove:new Path2D('M-59 88L-59 83L-54 80L-45 59L-40 55L-29 51L-15 55Q-4 52 19 54Q21 76 10 77H-8L-8 73L-16 68L-22 75L-30 80L-38 91L-45 97Q-57 96 -59 88Z'),
  jacketGlove:new Path2D('M-59 88L-59 83L-54 80L-45 59L-40 55L-29 51L-16 53L-15 49Q1 45 21 49Q22 72 12 74H-8L-8 71L-16 66L-22 75L-30 80L-38 91L-45 97Q-57 96 -59 88Z')
}
function costumePart(c,vest,part,frame=7){
  c.save()
  c.clip(serving[part])
  costume(c,vest,frame)
  c.restore()
}
// Hange cradles the glass with both gloves. Lower the wrists to the height
// of the work surface before letting go and reaching for the notebook.
function flaskPosition(t,u){
  const x=5+32*u+4*Math.sin(t*1.7)*(1-u)
  const y=114+97*u-(1-u)*(8+8*Math.sin(2.4*t))
  return {x,y}
}
function labPose(c,s){
  const u=s.putDown||0
  const {x,y}=flaskPosition(s.activity.clock,u)
  c.save()
  c.clip(new Path2D('M-71 0H61V66L42 115L43 150L56 180V250H108V512H-108V250H-58V179L-44 139L-51 90L-71 67Z'))
  costume(c,false,0)
  c.restore()
  const img=images['walk-side'],parts=profileUniforms[0]
  for(const sign of [-1,1]){
    c.save();c.scale(sign,1)
    const elbowX=84-u*(13-sign*13),elbowY=131+7*u
    const dx=x*sign+30-elbowX,dy=y+9-elbowY
    joint(c,img,parts.arm,58,61,-Math.atan2(elbowX-58,elbowY-61)-.078,1.18)
    joint(c,img,parts.sleeve,elbowX,elbowY,.072-Math.atan2(dx,dy),Math.hypot(dx,dy)/102)
    c.restore()
  }
  s.flask={x,y:y-498}
}
function writingPose(c,vest,t){
  const u=t%2.6
  const lift=Math.sin(Math.PI*clamp((u-2.01)/.59))
  const stroke=1.4*Math.sin(23*u)+.7*Math.sin(38*u)
  const glide=3.6*Math.sin(2.4*u)
  costume(c,vest,5)
  costumePart(c,vest,vest?'vestChest':'chest',6)
  const tip=vest?102:95
  c.beginPath();c.moveTo(-15+glide,tip+stroke-3*lift-3)
  c.lineTo(4+glide,tip+14+stroke-3*lift)
  c.lineWidth=2.2;c.strokeStyle='#603817';c.stroke()
  c.lineWidth=.9;c.strokeStyle='#eacd89';c.stroke()
  c.save()
  c.translate(-11+glide,tip)
  c.rotate(.08*Math.sin(14*u)+.31*lift)
  c.translate(11,-tip+stroke-3*lift)
  costumePart(c,vest,vest?'vestQuill':'quill',5)
  c.restore()
}
function servingPose(c,s){
  const vest=s.p.vest
  const phase=s.activity.clock%5.8
  const a=clamp(Math.min((phase-3.23)/.85,(5.74-phase)/.9))
  const lift=a*a*(3-2*a)
  const tilt=.16*lift**5
  const reach=s.activity.kind==='tea'?(vest?43:37):35
  const y=(vest?64:60)*(1-lift)-lift*reach
  const x=(vest?3:1)*(1-lift)-3*Math.sin(lift*Math.PI)
  const elbowX=-72-8*Math.sin(lift*Math.PI)
  const elbowY=128-22*lift
  const wristX=-51+x,wristY=89+y
  const angle=Math.atan2(wristY-elbowY,wristX-elbowX)
  c.save()
  c.translate(0,-498)
  costumePart(c,vest,'base')
  costumePart(c,vest,'torso',6)
  // Behind the rotating forearm, keep a continuous fold at the sleeve.
  c.save()
  c.beginPath();c.ellipse(-69,117,17,19,0,0,Math.PI*2);c.clip()
  costume(c,vest,6)
  c.restore()
  c.translate(elbowX,elbowY)
  c.rotate(angle)
  c.scale(Math.hypot(wristX-elbowX,wristY-elbowY)/48,1)
  c.rotate(.96)
  c.translate(78,-128)
  costumePart(c,vest,'sleeve')
  c.restore()
  s.hand={x,y:y-498,tilt,lift}
}
function serve(c,s){
  const {x,y,tilt,lift}=s.hand
  const {kind,clock}=s.activity
  c.save()
  c.translate(x,y)
  c.translate(3,58);c.rotate(-tilt);c.translate(-3,-58)
  costumePart(c,s.p.vest,s.p.vest?'glove':'jacketGlove')
  const cy=s.p.vest?64:60
  if(kind!=='tea')accessory(c,kind==='apple'?2:kind==='bread'?0:3,4,cy,kind==='bread'?66:59)
  if(kind==='tea'||kind==='mug'){
    c.globalAlpha*=1-lift*.88
    hotDrink(c,4,cy-(kind==='tea'?14:24),clock)
  }
  c.restore()
}

// Props share the costume coordinate system; the handle or base stays in the hand.
function accessory(c,index,x,y,size,angle=0){
  const unit=images.props.width/4
  c.save()
  c.translate(x,y)
  c.rotate(angle)
  c.drawImage(images.props,(index%4)*unit,Math.floor(index/4)*unit,unit,unit,-size/2,-size/2,size,size)
  c.restore()
}
function flourish(c,x,y,t){
  const a=Math.max(0,Math.cos(t))**8
  if(a<.02)return
  glow(c,x,y,20,.85*a,'#ffcd6d')
  c.save()
  c.translate(x,y);c.rotate(t*.4)
  c.globalAlpha*=a
  c.fillStyle='#fff9db'
  c.fill(new Path2D('M0 -12L2 -2L9 0L2 2L0 12L-2 2L-9 0L-2 -2Z'))
  c.restore()
}
function hotDrink(c,x,y,t){
  for(let i=0;i<3;i++){
    const q=fraction(t*.63+i/3)
    const dx=x+i*6-6+Math.sin(3*t+i)*3,dy=y-43*q
    c.beginPath();c.moveTo(dx,dy)
    c.bezierCurveTo(dx-12,dy-10,dx+13,dy-14,dx+4,dy-25)
    c.strokeStyle='rgba(255,247,214,'+Math.sin(Math.PI*q)*.73+')'
    c.lineWidth=2.1+q;c.stroke()
  }
}
function drawActivity(c,s){
  const {kind,clock:t}=s.activity
  if(s.handwork){drawTools(c,s.handwork,t);return}
  if(s.hand){serve(c,s);return}
  const vest=s.p.vest
  const x=vest?6:5,y=vest?-361:-368
  const wave=Math.sin(t*2.4)
  switch(kind){
    case 'bird':
      accessory(c,12,-66,-478-1.6*wave,56,.07*Math.sin(t*3))
      break
    case 'butterfly': {
      const dx=91*Math.cos(t*1.47),dy=-535-44*Math.sin(t*2.94)-6*Math.sin(11*t)
      c.save();c.translate(dx,dy);c.rotate(.4*wave)
      // Wings close around the thorax as the butterfly banks.
      c.scale(.22+.78*Math.abs(Math.cos(t*9)),1)
      accessory(c,13,0,0,42)
      c.restore()
      break
    }
    case 'lens': {
      // Pivot the handle at the glove, tracing an arc over the lines of type.
      const a=.93+.31*wave
      const dx=(vest?-30:-36)+Math.cos(a)*42,dy=-421+Math.sin(a)*42
      accessory(c,4,dx,dy,84,Math.PI*.75+a)
      flourish(c,dx+9,dy+3,t*2.4)
      break
    }
    case 'timer':{
      const q=clamp((t%4-3.4)/.6)
      accessory(c,7,x,y-20,94,Math.PI*q*q*(3-2*q))
      if(!q){
        c.fillStyle='#ffe6a0'
        c.fillRect(x-1,y-20,2,14)
        disc(c,x,y-5,12*clamp(t%4/3.4),4,'#edab42')
      }
      break
    }
    case 'flask': {
      if(s.putDown>.49)break
      const dx=s.flask.x,dy=s.flask.y
      accessory(c,5,dx,dy,83,.17*wave*(1-(s.putDown||0)))
      for(let i=0;i<4;i++){
        const q=fraction(t*.77+i/4)
        disc(c,dx+Math.sin(4*t+i*2)*13,dy+19-q*23,3-q*2,3-q*2,'#a9ffec')
      }
      glow(c,dx,dy+12,50,.23+.16*wave,'#50fcd8')
      break
    }
    case 'lamp':
      accessory(c,15,x,y-20,96,.05*wave)
      glow(c,x,y-11,84,.58+.14*Math.sin(t*8))
      break
    case 'letter':
      accessory(c,8,x,y-6,91,.065*wave)
      flourish(c,x,y-6,2.7*t)
      break
    case 'tidy': {
      const phase=t%2.2
      const align=easeInOut((phase-.42)/.8)-easeInOut((phase-1.9)/.30)
      accessory(c,10,x,y-1,98)
      accessory(c,8,x-24*(1-align),y-32-12*(1-align),72,.29*(1-align))
      break
    }
  }
}

function closeup(ctx,p,pose,t,sky){
  if(p.id==='mikasa'&&!pose.activity.working&&pose.activity.clock%11>5){
    const width=ctx.canvas.width
    const crop=Math.min(W,width*656/400)
    const studio=images.studio
    ctx.drawImage(studio,0,0,crop*studio.width/W,656*studio.height/H,0,0,width,400)
    const s=windowPose({p,x:width*.67,y:565,h:515},t)
    figure(ctx,p,s,t)
    pose.activity.caption='창밖 바라보기'
    return
  }
  const img=images[pose.activity.working?rooms[p.room][1]:'garden']
  const width=ctx.canvas.width
  const size=Math.min(img.height*.82,img.width*400/width)
  const crop=size*width/400
  const x=rand(17+p.index)*(img.width-crop)
  ctx.drawImage(img,x,(img.height-size)*.48,crop,size,0,0,width,400)
  ctx.fillStyle=sky==='moon'?'#0e1f499e':'#22140d59'
  ctx.fillRect(0,0,width,400)
  glow(ctx,48,103,178,.31)
  const landscape=width>520
  pose.x=width*(landscape?.61:.5)
  pose.h=Math.min(650,Math.max(width*1.94,538))
  pose.y=pose.h+19
  figure(ctx,p,pose,t)
}

// A parallel, local preview. It never submits a task or mutates a room.
function setupTeam(roster,featured,assigned){
  const panel=get('team'), village=get('village'), play=get('playTeam')
  const staff=[...featured.map(id=>roster.get(id)),...people.filter(p=>p.room!==0&&!featured.includes(p.id))]
  const groupSize=5, groups=Math.ceil(staff.length/groupSize)
  const cast=new Map()
  let group=0, start=0, lastCount=-1
  function observe(duty){
    const rank=p=>duty.priority(p)
    staff.sort((a,b)=>rank(b)-rank(a))
    panel.setAttribute('aria-label','실시간 대원 현황')
    panel.querySelector('h2').textContent='실시간 대원 현황'
    get('swap').hidden=true
    panel.hidden=false
    village.classList.add('show-team')
    setGroup(0)
  }
  function setGroup(index){
    group=(index+groups)%groups
    start=time
    for(const p of cast.keys())actors.get(p).removeAttribute('data-shift')
    cast.clear()
    get('portraits').replaceChildren()
    if(panel.hidden)return
    get('groupNumber').textContent=(group+1)+' / '+groups
    const offset=group*groupSize
    for(const p of staff.slice(offset,offset+groupSize)){
      const btn=buttonFor(get('portraits'),'',()=>choose(p))
      const canvas=document.createElement('canvas')
      canvas.width=400;canvas.height=400
      canvas.setAttribute('aria-hidden',true)
      const name=document.createElement('b'),caption=document.createElement('span')
      name.textContent=p.name
      btn.setAttribute('aria-haspopup','dialog')
      btn.append(canvas,name,caption)
      cast.set(p,{ctx:canvas.getContext('2d',{alpha:false}),btn,caption,index:cast.size})
    }
    resize()
  }
  function show(open){
    if(open&&get('headquarters').classList.contains('wide'))get('focus').click()
    panel.hidden=!open
    village.classList.toggle('show-team',open)
    ambientHint()
    play.setAttribute('aria-pressed',open)
    play.lastChild.textContent=open?'시연 종료':'동시 업무 보기'
    setGroup(group)
    render()
    if(open){
      if(panel.offsetHeight>village.clientHeight*.75)play.scrollIntoView({block:'start'})
      else panel.scrollIntoView({block:'nearest'})
    }
  }
  play.onclick=()=>show(panel.hidden)
  get('teamNext').onclick=()=>{setGroup(group+1);render()}
  get('teamPrev').onclick=()=>{setGroup(group-1);render()}
  get('swap').onclick=()=>{start-=11;render()}
  get('foldGallery').onclick=()=>{
    const folded=village.classList.toggle('folded')
    get('foldGallery').setAttribute('aria-expanded',!folded)
    get('foldGallery').textContent=folded?'대원 펼치기':'대원 접기'
    if(!folded)get('gallery').scrollIntoView({block:'nearest'})
  }
  function resize(){
    const btn=get('portraits').firstChild
    if(!btn?.clientHeight)return
    const width=Math.max(1,Math.round(400*btn.clientWidth/btn.clientHeight))
    for(const slot of cast.values()){
      if(slot.ctx.canvas.width!==width)slot.ctx.canvas.width=width
      slot.btn.classList.toggle('landscape',width>520)
    }
  }
  new ResizeObserver(()=>{if(cast.size){resize();update(time)}}).observe(get('portraits'))
  function update(t){
    if(!cast.size)return
    let count=0
    for(const [p,slot] of cast){
      // Each change has its own beat so everyone never breaks at once.
      const job=watch.active?living.jobs.get(p):null
      const working=watch.active?job?.action==='work':(t-start+[6,2,0,18.25,14.35][slot.index])%22<11
      const pose=gesture({p,facing:'stand',flip:1},working,t,job?.choice)
      if(working)count++
      closeup(slot.ctx,p,pose,t,sky)
      if(slot.working!==working||slot.caption.textContent!==pose.activity.caption){
        slot.working=working
        const state=working?'업무':'휴식'
        actors.get(p).dataset.shift=slot.btn.dataset.shift=state
        slot.caption.textContent=pose.activity.caption
        slot.btn.setAttribute('aria-label',[p.name,state,pose.activity.caption].join(' · '))
      }
    }
    if(count!==lastCount){
      lastCount=count
      get('teamCount').textContent='업무 '+count+'  ·  휴식 '+(cast.size-count)
    }
  }
  // Keep the nameplates clear of faces and retain a good position as people pass.
  function labels(positions){
    if(!cast.size)return
    const obstacles=rooms.map(([,,x,y])=>({x,y,w:82,h:24}))
    for(const s of positions)obstacles.push({x:s.x,y:s.y-s.h*.86,w:22,h:24})
    for(const s of positions){
      const slot=cast.get(s.p)
      if(!slot)continue
      const w=39+12*s.p.name.length,h=20
      const choices=[[0,1],[0,-1],[1,0],[-1,0]]
      let best=Infinity,rect
      for(const [i,[a,b]] of choices.entries()){
        const x=s.x+a*(w+24),y=s.y-.47*s.h+b*(.56*s.h+13)
        let penalty=i+(i===slot.anchor?-3:0)
        if(x-w<0||x+w>W||y-h<0||y+h>H)penalty+=5000
        for(const o of obstacles){
          const dx=w+o.w-Math.abs(o.x-x),dy=h+o.h-Math.abs(o.y-y)
          if(dx>0&&dy>0)penalty+=dx*dy+6
        }
        if(penalty<best){best=penalty;rect={x,y,w,h,index:i}}
      }
      obstacles.push(rect)
      if(rect.index!==slot.anchor){
        slot.anchor=rect.index
        actors.get(s.p).dataset.anchor=slot.anchor
      }
    }
  }
  const working=p=>cast.get(p)?.working??assigned.has(p)
  return {update,labels,working,observe,stop(){if(!panel.hidden)show(false)}}
}
