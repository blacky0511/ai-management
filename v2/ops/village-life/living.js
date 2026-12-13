'use strict'
// All waypoints and furniture share the courtyard's original 1672 × 941 floor.
const furniture=[
  [325,374,0,153],[522,309,1,132],
  [1124,381,1,152],[1331,416,2,156],
  [1192,742,3,163],[357,785,5,176],[613,787,4,177],
  [787,324,1,139],[495,681,3,133]
]
const chairs={
  mikasa:0,bertholdt:1,levi:2,hange:3,eren:4,sasha:5,kenny:6
}
function drawFurniture(c,kind,x,y,w,night,t){
  const h=w*4/9
  c.save()
  c.translate(x,y)
  disc(c,0,-.04*h,w*.51,h*.16,'#261b284d')
  c.drawImage(images.furniture,(kind%2)*768,Math.floor(kind/2)*341,768,341,-w/2,-h,w,h)
  if(kind===1)glow(c,-w*.34,-h*.76,w*.25,(night?.73:.38)+.065*Math.sin(6*t+x))
  c.restore()
}

function chair(c,x,y,h){
  c.save()
  c.translate(x,y)
  c.scale(h/590,h/590)
  c.fillStyle='#44281d'
  c.strokeStyle='#311e17';c.lineWidth=4
  for(const sign of [-1,1]){
    const pole=sign*83
    c.fillRect(pole-7,-330,14,315)
    c.fillStyle='#85502e';c.fillRect(pole-5,-325,4,300)
    disc(c,pole,-329,10,11,'#9c6733')
    disc(c,pole-2,-334,5,3,'#edc277')
    c.fillStyle='#44281d'
  }
  for(const top of [-323,-281,-198]){
    c.fillStyle='#724326';c.fillRect(-92,top,184,27);c.strokeRect(-92,top,184,27)
    c.fillStyle='#b07a46';c.fillRect(-90,top+2,180,3)
  }
  c.restore()
}
// Hips descend as the knees move forward. Boots stay on the ground.
function seated(c,s,t){
  const {x,y,h,p,sit}=s
  const lean=Math.sin(Math.PI*sit)
  // The hips settle slightly after bending the knees. The soles remain fixed
  // while the shoulders tip over the knees on the way out of the chair.
  const drop=88*sit+5*lean+3*(s.land||0), key=p.vest?'vest-in':'walk-in', parts=depthUniforms[key]
  c.save()
  c.translate(x,y)
  c.scale(h/590,h/590)
  for(const sign of [-1,1]){
    c.save();c.scale(sign,1)
    const knee=-31-9*sit-4*lean,hip=-302+drop
    joint(c,images[key],parts.boot,knee,-182,-.045*sit)
    joint(c,images[key],parts.thigh,-26,hip,.08,(hip+183)/-112)
    if(sit>.24){
      const lift=(sit-.24)/.76
      disc(c,knee,-193,24,21*lift,p.vest?'#3f3532':'#baa488')
      disc(c,knee,-185,25,6*lift,'#503629')
    }
    c.restore()
  }
  c.beginPath();c.rect(-220,-644,440,362+drop);c.clip()
  c.translate(0,drop-302);c.rotate((p.index%2?.036:-.036)*lean)
  c.scale(1,1-.078*lean);c.translate(0,302-drop)
  figure(c,p,{...s,x:0,y:drop,h:590},t)
  c.restore()
}

// Both sleeves reach for a single prop. The envelope follows the actual
// wrist pivots during the overlap, then stays with its new owner.
function facePartner(s,t,flip,offer){
  return Object.assign(s,{activity:null,facing:'side',flip,turn:0,offer,
    lean:.019+.008*Math.sin(2*t)+offer*.042,bounce:1.6*Math.cos(2.2*t+s.p.index),
    shoulder:.04,forearm:-.27-.12*Math.sin(3*t),weight:0,sway:0,
    feet:[{x:-20,y:0,lift:0,pitch:0},{x:16,y:-3,lift:0,pitch:0}]})
}
function windowPose(s,t){
  facePartner(s,t,-1,0)
  return Object.assign(s,{facing:'away',run:.74,rise:-.33,sway:.7*Math.sin(t*1.8)})
}
function passDraft(giver,receiver,t,elapsed){
  facePartner(giver,t,1,easeInOut(elapsed/.86)-easeInOut((elapsed-1.68)/.83))
  facePartner(receiver,t,-1,easeInOut((elapsed-.3)/.74)-easeInOut((elapsed-1.92)/1.02))
  giver.transfer=easeInOut((elapsed-1.07)/.55)
}
// Both participants share one clock. Network polls must not restart the pass.
function reviewTogether(a,b,t){
  const pair=a.job.session
  if(pair.arrived===undefined)pair.arrived=t-(pair.settled?7:0)
  const elapsed=t-pair.arrived
  const giving=elapsed<3.6
  if(giving){
    a.receiver=b
    passDraft(a,b,t,elapsed-.42)
    a.job.label='서류 전달'
    b.job.label='서류 받는 중'
    if(elapsed>3.32)a.facing=b.facing='toward'
  }else{
    a.job.label='공동 검수'
    b.job.label='검수 중'
    a.job.choice=['pen','검수 메모 작성']
    b.job.choice=['lens','제출 자료 대조']
    for(const s of [a,b]){
      s.facing='stand';s.flip=1
      gesture(s,true,t,s.job.choice)
      s.emphasis=(s===a?1:-1)*(.47+.32*Math.sin(elapsed*2.1))
    }
  }
  if(elapsed<2.5)a.say=({mikasa:'수정한 곳을 표시했어요.',ymir:'첫 장면부터 봐 줘.',miche:'대조할 장부입니다.'})[a.p.id]||b.p.name+'에게 검수를 부탁할게요.'
  else if(elapsed<5.35)b.say=({levi:'좋아. 같이 대조해 보지.',hange:'어디, 같이 볼까?',elvin:'여기서 함께 살펴보세.'})[b.p.id]||'같이 확인해 볼게요.'
}
function drawDraft(c,a,b){
  if(!a?.palm||!b?.palm||a.transfer===undefined)return
  const u=a.transfer, h=(a.h+b.h)/2
  const x=a.palm.x*(1-u)+b.palm.x*u
  const y=a.palm.y*(1-u)+b.palm.y*u
  accessory(c,8,x+h*.04*(1-2*u),y+h*.026,h*.205,.13*(1-2*u))
  for(const s of [a,b]){
    // Knuckles overlap the top fold, including while both hold the paper.
    const {elbowX,elbowY,angle}=s.palm
    const vest=s.p.vest
    c.save()
    c.translate(s.x,s.y);c.scale(s.flip*s.h/590,s.h/590)
    c.translate(elbowX,elbowY);c.rotate(angle)
    c.beginPath();c.rect(-27,75,54,55);c.clip()
    joint(c,images[vest?'vest-side':'walk-side'],profileUniforms[vest].sleeve,0,0)
    c.restore()
  }
}

function gateDoors(c,open){
  // Two hinged oak leaves, shaded more deeply as they turn into the arch.
  const w=79*Math.cos(open*1.51)
  c.save()
  c.clip(new Path2D('M759 176V92Q762 44 838 44Q912 44 915 92V176Z'))
  for(const sign of [-1,1]){
    c.save()
    c.translate(837+sign*78,175)
    c.transform(-sign*w/79,-.28*open,0,1,0,0)
    for(let n=0;n<6;n++){
      c.fillStyle=['#6c4125','#75492d','#845431'][n%3]
      c.fillRect(n*13,-142,13.4,149)
      c.fillStyle='#331f19';c.fillRect(n*13,-142,1.6,149)
    }
    for(const y of [-104,-40,-14]){
      c.fillStyle='#312a27';c.fillRect(1,y,75,7)
      for(let i=0;i<4;i++)disc(c,9+i*19,y+3,1.8,1.8,'#ae9165')
    }
    disc(c,65,-63,5,6,'#35261c');disc(c,65,-64,3.6,4,'#d5a557')
    c.fillStyle='rgba(20,16,12,'+(.22+.45*open)+')';c.fillRect(0,-141,79,151)
    c.restore()
  }
  c.restore()
}
function courtyardLife(c,placements,t,sky,gate){
  gateDoors(c,gate)
  const layers=placements.map(s=>({y:s.y,s}))
  for(const [x,y,kind] of furniture){
    if(kind===4)continue
    layers.push({y:y-9,paint:()=>chair(c,x,y,88+.07*y)})
  }
  for(const [x,y,kind,w] of furniture){
    layers.push({y:y+(kind===4?-27:12),paint:()=>drawFurniture(c,kind,x,y-(kind===4?0:6),w,sky==='moon',t)})
  }
  for(const layer of layers.sort((a,b)=>a.y-b.y)){
    if(layer.paint){layer.paint();continue}
    const s=layer.s
    if(s.sit)seated(c,s,t)
    else figure(c,s.p,s,t)
    if(s.p.room===0)commandTable(c,images[sky])
    if(s.letter){
      c.save();c.translate(s.x+s.h*.06,s.y-s.h*.59);c.scale(s.h/590,s.h/590)
      accessory(c,8,0,0,108,.06*Math.sin(t*2));c.restore()
    }
  }
  for(const s of placements)if(s.receiver)drawDraft(c,s,s.receiver)
}

// Routes skirt the command table and the large stationary workbenches.
function routeCorner(a,b){
  const dx=b.x-a.x,dy=b.y-a.y
  for(const [x,y,rx,ry] of [[836,461,131,90],[613,775,108,43],[357,777,102,38],[1192,733,88,37]]){
    if(Math.abs(a.x-x)<rx&&Math.abs(a.y-y)<ry||Math.abs(b.x-x)<rx&&Math.abs(b.y-y)<ry)continue
    const f=clamp(((x-a.x)*dx+(y-a.y)*dy*2)/(dx*dx+dy*dy*2||1))
    if(Math.abs(a.x+f*dx-x)>rx||Math.abs(a.y+f*dy-y)>ry)continue
    const sx=a.x<x?-1:1,sy=a.y+b.y<2*y?-1:1
    const corner={x:x+sx*(rx+24),y:y+sy*(ry+14)}
    if(Math.hypot(corner.x-a.x,corner.y-a.y)>55)return corner
  }
  return b
}
// Apply a small, continuous sidestep for encounters that weren't visible at
// departure. Keep the route and its footfalls intact, especially at desks.
function clearPassage(poses,paths,dt){
  const step=1-Math.exp(-dt*7)
  for(const s of poses){
    const m=paths.get(s.p)
    m.avoidX=m.avoidY=0
    m.mobile=!s.p.room||s.sit||s.offer!==undefined||s.atGoal&&s.job?0:s.dir?1:.25
  }
  for(let i=0;i<poses.length;i++)for(let j=i+1;j<poses.length;j++){
    const a=poses[i],b=poses[j],ma=paths.get(a.p),mb=paths.get(b.p)
    const weight=ma.mobile+mb.mobile
    if(!weight)continue
    const dx=a.x-b.x,dy=(a.y-b.y)*.84,space=(a.h+b.h)*.214
    if(Math.abs(dx)>space||Math.abs(dy)>space)continue
    const d=Math.hypot(dx,dy)
    if(d>=space)continue
    // Project the separation onto the line perpendicular to relative motion.
    // Two opposing walkers keep the same side until they have passed.
    const vx=(a.run||0)*a.flip-(b.run||0)*b.flip,vy=((a.rise||0)-(b.rise||0))*.84
    const speed=Math.hypot(vx,vy)
    let nx,ny,amount
    if(speed>.15){
      nx=-vy/speed;ny=vx/speed
      const side=nx*dx+ny*dy
      const priorSide=nx*((ma.shiftX||0)-(mb.shiftX||0))+ny*((ma.shiftY||0)-(mb.shiftY||0))
      // Include the sidestep already taken. Otherwise two curved routes
      // can swap passing sides right in the middle of the encounter.
      const sign=Math.sign(side+priorSide)||1
      const along=(dx*vx+dy*vy)/speed
      amount=sign*Math.max(0,Math.sqrt(Math.max(0,space*space-along*along))-side*sign)
    }else{
      nx=d?dx/d:a.p.index<b.p.index?1:-1;ny=d?dy/d:0
      amount=space-d
    }
    const push=Math.min(38,Math.abs(amount))*Math.sign(amount)/weight
    ma.avoidX+=nx*push*ma.mobile;ma.avoidY+=ny*push*ma.mobile
    mb.avoidX-=nx*push*mb.mobile;mb.avoidY-=ny*push*mb.mobile
  }
  for(const s of poses){
    const m=paths.get(s.p)
    const scale=Math.min(1,42/(Math.hypot(m.avoidX,m.avoidY)||1))
    const dx=m.avoidX*scale-(m.shiftX||0),dy=m.avoidY*scale-(m.shiftY||0)
    const amount=Math.min(step,dt*85/(Math.hypot(dx,dy)||1))
    m.shiftX=(m.shiftX||0)+amount*dx
    m.shiftY=(m.shiftY||0)+amount*dy
    s.x+=m.shiftX;s.y+=m.shiftY
  }
}
function setupLiving(source,cast=people){
  const paths=new Map(), jobs=new Map()
  let returnedAt=-Infinity,previousTime
  function returnFromTrip(){
    const p=people.find(p=>p.id==='mikasa')
    returnedAt=time
    paths.set(p,{x:836,y:186,phase:0,until:time,arrived:time,seat:0})
  }
  const homes=new Map()
  const between=(a,b)=>Math.hypot(a.x-b.x,(a.y-b.y)*1.68)
  // Keep room at the ends of the paths for seated people and their visitors.
  for(const p of cast){
    const points=[[p.x,p.y],[p.toX,p.toY]].map(([x,y])=>{
      for(const [cx,cy] of furniture)if(Math.abs(x-cx)<87&&Math.abs(y-cy)<64)y=cy+(y<cy?-75:73)
      return {x,y:Math.min(905,y)}
    })
    homes.set(p,points)
    if(p.id==='floch')points.splice(0,2,{x:557,y:700},{x:509,y:875})
    if(p.id==='historia')points.splice(0,2,{x:1293,y:853},{x:1265,y:784})
    if(p.id==='yelena')points.splice(0,2,{x:452,y:876},{x:251,y:799})
    if(p.id==='kenny')points.splice(0,2,{x:278,y:665},{x:424,y:654})
    const phase=p.index%2
    const pos=points[phase]
    paths.set(p,{...pos,phase,until:.9+rand(p.index+31)*8.3,arrived:-2,seat:0})
  }
  function setJob(p,task){if(paths.has(p))jobs.set(p,task)}
  function clockIn(t){
    jobs.clear()
    if(source)source.orders(setJob,t,paths)
    else if(watch.active)watch.orders(setJob,t,paths)
    else{
      for(const p of people)if(!story.active&&dispatch.team.working(p))jobs.set(p,{action:'work'})
      dispatch.orders(setJob)
      story.orders(setJob)
    }
    if(t-returnedAt<14)setJob(people.find(p=>p.id==='mikasa'),{action:'report',x:746,y:427})
    const occupied=new Set()
    // Keep occupied desks stable when a second task starts or finishes.
    for(const [p,job] of jobs){
      const desk=paths.get(p).desk
      if(job.action==='work'&&desk!==undefined){job.desk=desk;occupied.add(desk)}
    }
    // Wait until the preceding shift is clear of its chair.
    for(const [p,m] of paths){
      if(m.desk!==undefined&&jobs.get(p)?.action!=='work'&&m.seat)m.leaving=m.desk
      if(m.leaving===undefined)continue
      const [x,y]=furniture[m.leaving]
      if(m.seat||Math.hypot(m.x-x,m.y-y)<37)occupied.add(m.leaving)
      else m.leaving=undefined
    }
    for(const [p,job] of jobs){
      if(job.action!=='work'||!p.room||job.desk!==undefined)continue
      const n=chairs[p.id]
      if(n!==undefined&&n<5&&!occupied.has(n)){job.desk=n;occupied.add(n)}
    }
    for(const [p,job] of jobs){
      if(job.action!=='work'||job.desk!==undefined||!p.room)continue
      const n=([[],[0,1],[2,3],[7],[8],[4]][p.room]).find(i=>!occupied.has(i))
      if(n!==undefined){job.desk=n;occupied.add(n)}
    }
    const sceneTime=t%48
    for(const [p,m] of paths)m.desk=jobs.get(p)?.action==='work'?jobs.get(p).desk:undefined
    if(!jobs.has(people[3]))setJob(people[3],{action:'rest',desk:5})
    const seats=sceneTime<25?['kenny','yelena']:['floch','nile']
    for(const p of cast){
      if(jobs.has(p))continue
      const i=seats.indexOf(p.id)
      if(i>=0&&![...jobs.values()].some(j=>j.desk===6&&j.offset===(i?40:-40)))jobs.set(p,{action:'rest',desk:6,offset:i?40:-40})
      if(p.id==='onyankopon'&&sceneTime<14)jobs.set(p,{action:'gate',x:820,y:184})
    }
  }
  function followPath(p,m,target,t,meetSide){
    const {from,to,start,passed}=m.leg
    const elapsed=Math.max(0,t-start)*1.19
    const dx=to.x-from.x,dy=to.y-from.y
    // A detour or a new assignment can extend the walk. Carry the beat
    // through the waypoint unless the next leg would reverse direction.
    const through=m.leg.stopAt===undefined&&between(to,target)>1&&dx*(target.x-to.x)+dy*(target.y-to.y)*2.05**2>=0
    const greet=m.leg.stopAt===undefined&&between(to,target)<1?meetSide:0
    const s=crossing(p,t,elapsed,from.x,from.y,dx,dy,passed,through,m.leg.bend,m.leg.stopAt,greet)
    if(!s.nextStep)return s
    const next=routeCorner(to,target)
    const bend=passingLane(to,next,paths.values())
    m.leg={from:to,to:next,start,passed:s.nextStep,bend}
    return crossing(p,t,elapsed,to.x,to.y,next.x-to.x,next.y-to.y,s.nextStep,false,bend)
  }
  function pose(p,t){
    const m=paths.get(p), job=jobs.get(p), spots=homes.get(p)
    if(!p.room){
      const active=source||watch.active?job?.action==='work'||job?.action==='review':jobs.size>4||t%23<16
      return gesture({...placement(p,t),job,atGoal:true,onTask:!!job},active,t,job?.choice)
    }
    const was=m.last??t
    const desk=furniture[job?.desk]
    if(m.last===undefined&&desk){
      m.x=desk[0]+(job.offset||0)
      m.y=desk[1]
      m.seat=1
    }
    if(m.last===undefined&&job?.session?.settled){m.x=job.x;m.y=job.y}
    m.last=t
    let target
    if(desk)target={x:desk[0]+(job.offset||0),y:desk[1]}
    else if(job?.x!==undefined)target=job
    else if(job?.action==='report')target={x:953,y:430}
    else if(job?.action==='work')target=spots[0]
    else{
      if(!m.leg&&t>=m.until&&between(m,spots[m.phase])<2)m.phase=1-m.phase
      target=spots[m.phase]
    }
    // Finish the loaded step before turning toward a new destination.
    if(m.leg&&between(target,m.destination)>1&&m.leg.stopAt===undefined){
      const {from,to,start,passed=0}=m.leg
      const rate=gait(p,from.y,to.x-from.x,to.y-from.y).rate
      m.leg.stopAt=Math.max(1,Math.ceil((t-start)*1.19*rate-passed))
    }
    m.destination=target
    if(!m.leg&&between(m,target)>1&&m.seat===0){
      const end=routeCorner(m,target)
      const bend=passingLane(m,end,paths.values())
      m.leg={from:{x:m.x,y:m.y},to:end,start:t,bend}
    }
    let s
    const meeting=job?.action==='meeting'||job?.action==='review'
    if(m.leg){
      s=followPath(p,m,target,t,meeting?(job.action==='meeting'?1:-1):0)
      m.x=s.x;m.y=s.y
      if(!s.dir){
        m.leg=null;m.arrived=t;m.until=t+4+5*rand(p.index+Math.floor(t))
      }
    }else s=crossing(p,t,0,m.x,m.y,0,0)
    const close=between(m,target)<1&&!s.dir
    if(close&&job?.action==='report'&&job.arrived===undefined)job.arrived=t
    const dt=Math.max(0,Math.min(.4,t-was))
    const sitting=close&&desk
    m.seat=clamp(m.seat+(sitting?dt*1.04:-dt*1.14))
    const working=job&&['work','review','meeting','report'].includes(job.action)
    if(!s.dir&&(t-m.arrived>.16||close&&meeting||m.seat)){
      s.sit=easeInOut(m.seat)
      s.land=sitting?Math.sin(Math.PI*clamp((m.seat-.72)/.28)):0
      if(m.seat>0&&m.seat<1)s.frame=0
      else if(close&&meeting)facePartner(s,t,job.action==='meeting'?1:-1,0)
      else gesture(s,!!working,t,job?.choice)
      if(job?.action==='report'&&close){
        s.frame=6;s.activity=null;s.letter=true
      }
    }
    if(s.dir&&(job?.action==='report'||job?.action==='meeting'))s.report=true
    s.onTask=!!working
    s.atGoal=close
    s.job=job
    return s
  }
  function update(t){
    clockIn(t)
    const poses=cast.map(p=>pose(p,t))
    for(const a of poses){
      if(a.job?.action!=='meeting'||!a.atGoal)continue
      const b=poses.find(s=>s.job?.action==='review'&&s.atGoal&&s.p===a.job.pair&&s.job.pair===a.p)
      if(b){
        if(a.job.session)reviewTogether(a,b,t)
        else{
          a.receiver=b
          passDraft(a,b,t,t-Math.max(paths.get(a.p).arrived,paths.get(b.p).arrived))
        }
      }else a.report=true
    }
    clearPassage(poses,paths,previousTime===undefined?1:Math.max(0,t-previousTime))
    previousTime=t
    return poses.sort((a,b)=>a.y-b.y)
  }
  return {update,jobs,returnFromTrip,get sinceTrip(){return time-returnedAt}}
}
// Per portrait: centre of the eyes in the 130px crop, half the eye spacing.
const gaze=[
 [65,64,13],[66,67,14],[65,68,14],[66,70,14],
 [69,69,14],[65,71,14],[65,73,14],[66,66,14],
 [67,66,14],[66,67,14],[65,67,14],[69,69,14],
 [69,66,15],[66,65,14],[66,68,15],[67,64,15],
 [74,67,14],[69,64,14],[70,65,14],[68,70,14],
 [69,68,14],[65,63,16],[66,68,14],[67,66,15],
 [73,66,14],[68,65,14],[65,68,14],[64,65,14],
 [70,66,14],[68,69,14],[66,69,14],[65,65,14]
]
function expression(c,p,base,t,rest){
  const [x,y,d]=gaze[p.sheet*4+p.column]
  const beat=(t+rand(p.index+4)*4.4)%(3.7+rand(p.index+1)*2.2)
  const closing=clamp(Math.min(beat,.205-beat)*15)
  c.save()
  c.translate(x-65,y+base-130)
  if(closing>0)for(const sign of [-1,1]){
    c.save()
    c.translate(d*sign,0);c.scale(sign,1)
    const skin=c.createLinearGradient(-9,-1,9,1)
    skin.addColorStop(0,p.id==='onyankopon'?'#95604a':'#ca9271')
    skin.addColorStop(1,p.id==='onyankopon'?'#7e5342':'#f0bc94')
    c.fillStyle=skin;c.beginPath()
    c.moveTo(-7,-3);c.lineTo(8,-4);c.lineTo(8,-4+8*closing)
    c.quadraticCurveTo(0,-1+9*closing,-7,-2+6*closing);c.fill()
    c.beginPath();c.moveTo(-7,-2+6*closing)
    c.quadraticCurveTo(0,-1+8*closing,8,-4+6*closing)
    c.strokeStyle='#38231c';c.lineWidth=1.65;c.stroke()
    c.restore()
  }
  if(rest&&['sasha','hange','armin','petra'].includes(p.id)){
    const smile=Math.max(0,Math.sin(t*1.3+p.index))
    c.globalAlpha*=smile
    c.beginPath();c.moveTo(-6,23);c.quadraticCurveTo(0,26+smile,6,23)
    c.strokeStyle='#7e4931';c.lineWidth=1.3;c.stroke()
  }
  c.restore()
}

function drawRoom(c,who,t){
  const [,key]=rooms[who.room],plate=images[key]
  const rest=who.room===4
  c.drawImage(plate,0,0,W,H)
  c.fillStyle=sky==='moon'?'#10163670':'#18120d25';c.fillRect(0,0,W,H)
  const visitors=[who,...people.filter(p=>p!==who&&p.room===who.room)].slice(0,3)
  const positions=visitors.length===1?[835]:[836,262,1410]
  for(let n=visitors.length-1;n>=0;n--){
    const p=visitors[n],x=positions[n],h=n?878:1100,y=n?1059:1137
    const job=living.jobs.get(p)
    const work=job?.action==='work'||!watch.active&&!rest&&(!n||n===1)
    const kind=!work?5:p.id==='hange'?2:p.id==='bertholdt'?1:[1,0,1,1,5,3][p.room]
    glow(c,x,y-310,n?205:320,.27)
    const s=gesture({p,x,y,h,facing:'stand',sit:1,flip:1},work,t,job?.choice)
    c.save()
    c.beginPath();c.rect(0,0,W,811);c.clip()
    figure(c,p,{...s,y:y+.15*h},t)
    c.restore()
    drawFurniture(c,kind,x,n?921:945,n?641:690,true,t)
    c.save()
    c.font='700 27px Paper,sans-serif';c.textAlign='center'
    const text=p.name+'  ·  '+s.activity.caption
    const width=c.measureText(text).width+42
    c.fillStyle='#0a211df0';c.beginPath();c.roundRect(x-width/2,853,width,53,9);c.fill()
    c.fillStyle='#ffebbc';c.fillText(text,x,889)
    c.restore()
  }
  for(let i=0;i<45;i++){
    const u=fraction(rand(i)+.021*t)
    disc(c,W*rand(i+21)+19*Math.sin(t+i),H*(1-u),1.9,2.4,'#ffe7ad7a')
  }
  const progress=1-easeInOut((t-tourStart)/.6)
  if(progress>0){
    c.fillStyle='#251b18'
    for(const x of [0,W-W*.5*progress])c.fillRect(x,0,W*.5*progress,H)
  }
}
