'use strict'
// Measured ink bounds of the sixteen transparent illustrations. The atlas
// has uneven margins around the plane, watering can and camera.
const implementsArt={
  map:[14,54,295,258],watch:[347,22,244,309],abacus:[639,57,286,264],parcel:[948,56,301,271],
  camera:[21,332,301,321],list:[349,334,244,304],palette:[622,366,310,271],ink:[968,367,264,258],
  music:[10,703,319,198],plane:[330,699,305,202],bell:[660,637,202,301],tart:[942,663,300,244],
  glasses:[6,975,314,261],can:[302,945,316,286],horse:[636,942,284,298],views:[925,942,329,291]
}
function prop(art,x,y,w,a=0,detail){
  return {art,x,y,w,a,detail}
}
// All targets are in the same coordinates as the shirt collar and belt.
function grip(item,span=item.w*.32,below=10){
  const {x,y,a}=item
  const dy=Math.sin(a)*span
  return {left:[x-span,y+below-dy],right:[x+span,y+below+dy],items:[item],look:a*.42}
}
function pair(left,right){
  return {left:[left.x,left.y+left.w*.26],right:[right.x,right.y+right.w*.26],items:[left,right],look:(left.y-right.y)*.002}
}
const beat=(u,at,hold,fade=.43)=>easeInOut((u-at)/fade)-easeInOut((u-at-hold)/fade)
function mark(sheet,penX,penY,tool='pen'){
  const action=grip(sheet)
  action.left=[penX-23,penY-19]
  action.pointer=true
  action.items.push(prop(tool,penX,penY,50))
  return action
}
function playCatch(t,art){
  const q=fraction(t*.59),a=Math.sin(Math.PI*q)
  const x=-53+106*easeInOut(q)
  const s=pair(prop(art,x,119-118*a,art===2?55:39,6.28*q),prop(3,55,138,60))
  s.items.pop()
  const reverse=Math.floor(t*.59)%2
  if(reverse)s.items[0].x=-x
  s.left=[-52,129-19*Math.cos(q*Math.PI*2)]
  s.right=[52,129-19*Math.cos(q*Math.PI*2)]
  s.look=s.items[0].x*.002
  return s
}
function fieldCamera(t,rest){
  const wave=Math.sin(2*t)
  const up=beat(t%4.3,.44,2.05,.85)
  const s=grip(prop('camera',wave*(rest?15:4),121-139*up,89,.05*wave,up),44,13)
  if(rest)s.items.push(prop(13,92*Math.sin(t*1.5),-4+36*Math.cos(2*t),33,.6*wave))
  return s
}
function readMap(t,mode){
  const s=grip(prop('map',0,114,128,.04*Math.sin(2*t)),49,14)
  const q=fraction(t*.28)
  const x=-45+84*q,y=123-14*Math.sin(q*7)
  if(mode==='assign')s.items.push(prop(6,39,124,58,.13*Math.sin(2*t)))
  if(mode==='journey')s.items.push(prop('pin',x,y,12))
  if(mode==='route')s.items.push(prop(4,x,y,69,1.6+.25*Math.cos(2*t)))
  s.pointer=true
  s.left=[x-14,y+13]
  s.look=.14*(q-.5)
  return s
}
function sortLetters(t,order){
  const u=t%3.2, pass=beat(u,.45,1.53,.79)
  const s=pair(prop(8,-41+65*pass,131-29*Math.sin(pass*Math.PI),75,.12-.25*pass),
    prop(order?10:'list',42,135,84,-.04))
  s.items.reverse()
  s.look=.18*(pass-.5)
  return s
}
function checklist(t,mode){
  const phase=fraction(t*.24)
  const count=Math.floor(phase*5)
  const page=prop('list',6,116,86,0,count+1)
  const x=mode==='shorten'?-9+42*fraction(5*phase):-15
  const y=101+12*count
  const s=mark(page,x,y+Math.sin(27*t)*2,mode==='audit'?'stamp':'pen')
  s.look=.025*count
  if(mode==='roster')s.items.push(prop('watch',54,139,49))
  return s
}
function observe(t,scan){
  const up=beat(t%5,.3,2.65,.85), pan=Math.sin(t*1.84)
  return grip(prop('glasses',scan?11*pan:0,116-up*134,95,.09*pan),48,17)
}
// Independent actions. Secondary objects follow the free hand or a point
// on the paper so small movements are still legible at village scale.
const personalMoves={
  assign:t=>readMap(t,'assign'),
  observe:t=>observe(t,false),
  route:t=>readMap(t,'route'),
  match:t=>pair(prop('list',-35,107+11*Math.sin(2*t),84,-.09),prop(11,43,135+18*Math.cos(2*t),66,.06)),
  cool:t=>pair(prop(9,-43,151,81,-.11),prop(1,50,111+18*Math.cos(t*1.6),62,0,'steam')),
  compare:t=>pair(prop(9,-48,121+24*Math.sin(2*t),98,-.16),prop('list',49,119-24*Math.sin(2*t),87,.1)),
  polish:t=>{
    const s=grip(prop(3,6,115,79,.3*Math.cos(2.9*t)))
    s.left=[-18+8*Math.cos(6*t),108+13*Math.sin(6*t)]
    s.items.push(prop('cloth',...s.left,46,.32*Math.sin(6*t)))
    return s
  },
  repeat:t=>grip(prop('watch',3,119-26*Math.cos(t*3.4),90,.13*Math.sin(3.4*t),'tick')),
  juggle:t=>playCatch(t,2),
  viewport:t=>grip(prop('frame',0,110,99+32*Math.cos(t*2.3),0)),
  index:t=>mark(prop(9,7,121,132,.03),-31+60*fraction(t*.53),112+4*Math.sin(17*t)),
  recite:t=>grip(prop(9,-3,114+24*Math.sin(t*1.6),132,.13*Math.sin(2*t)),48),
  check:t=>checklist(t,'check'),
  whistle:t=>{
    const s=grip(prop(12,-70,71+8*Math.sin(3*t),60,.15*Math.cos(3*t)))
    s.left=[-70,92+8*Math.sin(3*t)];s.right=[36,64+13*Math.sin(2*t)]
    s.items.push(prop('notes',28,33,24,0));s.look=-.12
    return s
  },
  dedup:t=>{
    const s=grip(prop('views',3,128,116,-.08),44)
    const x=33*Math.sin(2.1*t)
    s.left=[x-23,119];s.items.push(prop(4,x,101,72,1.6))
    s.pointer=true
    s.look=x*.003
    return s
  },
  water:t=>{
    const a=beat(t%4,.41,2,.8)
    return pair(prop(14,-46,144,97),prop('can',50,119-34*a,93,-.48*a,a))
  },
  price:t=>pair(prop('views',-40,112,97,.08*Math.sin(2*t)),prop(11,44,123+16*Math.cos(2.4*t),69,.08)),
  postcards:t=>grip(prop('views',5,122,118,.19*Math.sin(t*2.5)),42),
  chime:t=>pair(prop('bell',-49,106+16*Math.cos(6*t),74,.41*Math.sin(6*t)),prop('watch',46,119,64,.09,'tick')),
  toast:t=>grip(prop(3,24,128-65*beat(t%4,.42,1.76,.62),82,-.15),32),
  audit:t=>checklist(t,'audit'),
  align:t=>{
    const x=42-61*beat(t%3,.3,1.3),y=114+13*Math.cos(t*4)
    const s=pair(prop('ink',-31,135,60),prop('pen',x,y,72))
    s.right=[x-16,y-19]
    return s
  },
  abacus:t=>{
    const s=grip(prop('abacus',0,113,120,.015*Math.cos(2*t)),48)
    s.pointer=true
    s.left=[-11+23*Math.sin(5*t),104+14*Math.sin(t*1.5)]
    s.items.push(prop('bead',...s.left,14))
    return s
  },
  scent:t=>grip(prop(3,1,121-69*beat(t%4,.3,2.14,.82),71,0,'steam')),
  parcel:t=>grip(prop('parcel',12*Math.sin(2*t),127+15*Math.cos(2*t),128,.14*Math.sin(2*t)),48,25),
  wheels:t=>grip(prop('horse',31*Math.sin(2*t),124+3*Math.sin(7*t),94,.09*Math.sin(5*t)),35,21),
  sort:t=>sortLetters(t,true),
  tip:t=>{
    const a=beat(t%4,.28,1.9,.73)
    return {left:[-74+19*Math.sin(Math.PI*a),205-245*a],right:[65,210],items:[],look:-.12*a}
  },
  manual:t=>grip(prop(10,0,123+11*Math.cos(2*t),123,.04*Math.sin(4*t)),43,19),
  steep:t=>pair(prop(7,-43,110,69,Math.PI*easeInOut((t%4-2.6)/.74)),prop(1,41,135,81,0,'steam')),
  roster:t=>checklist(t,'roster'),
  leaves:t=>{
    const s=grip(prop(14,6,126,117))
    s.left=[-28+13*Math.cos(3*t),99+11*Math.sin(3*t)]
    s.items.push(prop('leaf',...s.left,20,t))
    return s
  },
  lookout:t=>observe(t,true),
  glide:t=>{
    const u=t%5.5, f=easeInOut((u-1.25)/1.85)
    const s=grip(prop('plane',-25+274*f,92-109*Math.sin(f*2.95),88,.4*f-.08))
    const reach=f-easeInOut((u-3.3)/1.24)
    s.left=[-49,125+24*reach];s.right=[28+52*reach,116-45*Math.sin(Math.PI*reach)-47*reach]
    s.look=.1*reach
    return s
  },
  headline:t=>mark(prop('list',6,113,94,-.04),-9+40*fraction(t*.77),102+14*Math.floor(t*.77%3),'red'),
  toss:t=>playCatch(t,11),
  seal:t=>{
    const strike=beat(t%2.45,.75,.58,.33)
    return mark(prop(8,3,126,122),4,78+47*strike,'stamp')
  },
  feed:t=>pair(prop(0,-46,125,68,.15),prop(12,39-16*Math.sin(3*t),91+16*Math.sin(3*t),65,.18*Math.sin(3*t))),
  reply:t=>mark(prop(8,6,129,126,.04),-21+51*fraction(.51*t),113+4*Math.cos(t*21)),
  bouquet:t=>{
    const s=grip(prop(14,5,117,109,.08*Math.sin(t*2)))
    s.items.push(prop(13,46*Math.cos(t*1.9),44+19*Math.sin(2*t),36,.29))
    return s
  },
  palette:t=>mark(prop('palette',10,116,114,.18),12+30*Math.cos(t*3),124+25*Math.sin(t*3),'brush'),
  sketch:t=>pair(prop('palette',-44,138,78,.2),prop(14,44,108+12*Math.cos(t*3),83,.13*Math.sin(t*1.8))),
  shorten:t=>checklist(t,'shorten'),
  tart:t=>grip(prop('tart',0,120-58*beat(t%4,.4,1.5,.68),75,.06*Math.sin(t*4)),29,14),
  journey:t=>readMap(t,'journey'),
  pieces:t=>pair(prop('map',-27,141,110,-.09),prop('horse',42-41*beat(t%3,.31,1.21),101+21*Math.cos(t*3),61)),
  camera:t=>fieldCamera(t,false),
  snap:t=>fieldCamera(t,true),
  news:t=>pair(prop('views',-46,110+11*Math.cos(3*t),94,.12*Math.sin(3*t)),prop(8,45,135,89,.1)),
  music:t=>{
    const up=beat(t%5,.04,3.38,.76)
    const s=grip(prop('music',10*Math.sin(4*t),121-79*up,88,.26+.08*Math.cos(3*t)),35)
    s.right[1]-=14
    if(up>.8)s.items.push(prop('notes',52,25,28))
    return s
  }
}

// Keep the shirt and belt, then join each painted sleeve at the shoulder
// and elbow. Hands converge on the grip points, including raised props.
const tailoredChest=[
  new Path2D('M-68 0H65V63L44 114L48 151L57 191V270H110V512H-110V270H-55V184L-44 135L-51 87L-68 72Z'),
  new Path2D('M-61 0H55V78L37 121L44 167L51 205V270H110V512H-110V270H-52V195L-41 155L-44 116L-61 77Z')
]
function workPose(c,s){
  const {kind,clock}=s.activity
  const action=personalMoves[kind](clock)
  action.arms=[]
  s.handwork=action
  const vest=s.p.vest,parts=profileUniforms[vest],sheet=images[vest?'vest-side':'walk-side']
  c.save();c.clip(tailoredChest[vest]);costume(c,vest,0);c.restore()
  for(const sign of [-1,1]){
    const point=sign<0?action.left:action.right
    const targetX=point[0]*sign, targetY=point[1]
    const shoulderX=vest?51:58, shoulderY=61
    const reach=clamp((117-targetY)/139)
    const elbowX=shoulderX+18+reach*17+clamp(targetX/70)*18
    const elbowY=129-reach*66+Math.min(8,(targetY-120)*.1)
    c.save();c.scale(sign,1)
    const dx=elbowX-shoulderX,dy=elbowY-shoulderY
    joint(c,sheet,parts.arm,shoulderX,shoulderY,-Math.atan2(dx,dy)-(vest?.16:.078),Math.hypot(dx,dy)/(vest?69:66))
    const ax=targetX-elbowX, ay=targetY-elbowY
    const angle=(vest?.014:.072)-Math.atan2(ax,ay),length=Math.hypot(ax,ay)/102
    joint(c,sheet,parts.sleeve,elbowX,elbowY,angle,length)
    action.arms.push({sheet,parts,sign,elbowX,elbowY,angle,length})
    c.restore()
  }
}
function drawTools(c,action,t){
  c.save();c.translate(0,-498)
  for(const item of action.items){
    const {art,x,y,w,a,detail}=item
    c.save()
    c.translate(x,y);c.rotate(a)
    if(typeof art==='number'){
      if(art===13)c.scale(.23+.77*Math.abs(Math.cos(10*t)),1)
      accessory(c,art,0,0,w)
    }else if(implementsArt[art]){
      const box=implementsArt[art],scale=w/Math.max(box[2],box[3])
      const sw=box[2]*scale,sh=box[3]*scale
      c.drawImage(images.tools,...box,-sw/2,-sh/2,sw,sh)
    }
    if(detail==='steam')hotDrink(c,0,-w*.26,t)
    if(art==='watch'&&detail){
      c.strokeStyle='#842a20';c.lineWidth=1.3
      c.beginPath();c.moveTo(0,w*.11);c.lineTo(Math.sin(4*t)*w*.22,w*.11-Math.cos(4*t)*w*.22);c.stroke()
    }
    if(art==='camera'&&detail>.91)flourish(c,12,11,5*(t%4.3-1.55))
    if(art==='list'&&Number.isFinite(detail)){
      c.lineWidth=2.2;c.strokeStyle='#31613b'
      for(let i=0;i<detail;i++){
        const top=-15+10*i
        c.beginPath();c.moveTo(-19,top);c.lineTo(-16,top+3);c.lineTo(-10,top-4);c.stroke()
      }
    }
    if(art==='frame'){
      c.fillStyle='#e8cb8d';c.strokeStyle='#704320';c.lineWidth=5
      c.fillRect(-w/2,-38,w,76);c.strokeRect(-w/2,-38,w,76)
      c.fillStyle='#25483c';c.fillRect(6-w/2,-30,w-12,11)
      c.fillStyle='#996544'
      for(let i=0;i<3;i++)c.fillRect(8-w/2,-9+i*12,(w-16)*(i===2?.7:1),5)
    }
    if(art==='pin'||art==='bead'){
      disc(c,0,0,w*.5,w*.5,'#822f1e');disc(c,-2,-2,2.5,2,'#f4c778')
    }
    if(art==='notes'){
      const q=fraction(t*.9)
      c.globalAlpha*=Math.sin(q*Math.PI)
      c.fillStyle='#ffdf94';c.font='bold 26px Georgia,serif';c.fillText('♫',16*q,-42*q)
    }
    if(art==='pen'||art==='brush'||art==='red'){
      c.rotate(-.72)
      c.fillStyle='#613619';c.fillRect(-2,-w,4,w)
      c.fillStyle=art==='red'?'#ba3a28':art==='brush'?'#347b92':'#e4cd9d'
      c.fill(new Path2D('M-3 -10H3L0 3Z'))
      if(art!=='brush'){
        c.fillStyle='#fff1d4'
        c.fill(new Path2D('M0 -30 Q-14 -52 0 -80 Q13 -51 0 -30Z'))
      }
    }
    if(art==='stamp'){
      disc(c,0,-22,9,11,'#763720')
      c.fillStyle='#844025';c.fillRect(-5,-19,10,17)
      c.fillStyle='#d7a74c';c.fillRect(-12,-6,24,7)
    }
    if(art==='cloth'||art==='leaf')disc(c,0,0,w*.5,w*.28,art==='cloth'?'#e9dabc':'#7f943e')
    if(art==='can'&&detail>.34){
      c.rotate(-a)
      for(let i=0;i<4;i++){
        const q=fraction(t*1.7+i*.25)
        disc(c,-46-q*30,-4+q*39,1.65,2.65,'#9dddf8')
      }
    }
    c.restore()
  }
  // The fingers curl in front of the object. The writing arm moves across it.
  for(const {sheet,parts,sign,elbowX,elbowY,angle,length} of action.arms){
    c.save();c.scale(sign,1);c.translate(elbowX,elbowY);c.rotate(angle)
    if(action.pointer&&sign===-1)joint(c,sheet,parts.sleeve,0,0,0,length)
    // The sleeve foreshortens towards the viewer. Keep the glove's volume
    // by pivoting the last part about the knuckles at the prop's grip.
    const glove=Math.max(.79,length), offset=102*(length-glove)
    c.beginPath();c.rect(-36,offset+glove*72,72,65*glove);c.clip()
    joint(c,sheet,parts.sleeve,0,offset,0,glove)
    c.restore()
  }
  c.restore()
}
