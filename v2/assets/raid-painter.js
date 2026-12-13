'use strict'
// 1672 × 941, the same drawing units and portrait registration as the village.
// Pose coordinates are in the source sheets. Each collar moves with its torso.
const gearCels=[
  // crop x,y,w,h   belt    collar  tilt, head size, head row
  [0,0,415,432,243,214,309,139,.25,88,1],
  [423,0,424,431,644,184,685,90,.08,89,1],
  [828,47,426,354,1110,214,1193,130,.24,87,1],
  [0,446,448,358,235,628,302,552,.31,89,1],
  [457,432,331,371,605,629,707,553,1.06,90,1],
  [858,415,396,388,1006,631,1092,662,1.08,85,1],
  [0,810,405,444,264,958,248,846,-.06,83,2],
  [411,805,433,449,648,983,635,882,.05,87,0],
  [813,843,441,411,1021,1085,1097,1004,.12,91,0]
]
// Pose-to-pose animation registered to a common hip and eye line.
const threatCels={
  armor:[
    [5,0,501,512,257,494,254,135],[514,0,501,512,768,494,783,121],
    [1016,0,520,512,1260,494,1257,102],[0,515,497,503,254,989,217,638],
    [498,515,468,503,797,989,725,655],[984,515,552,503,1280,989,1274,558],
    [0,0,510,510,255,503,292,97],[512,0,509,510,763,503,711,90],
    [1026,0,510,510,1298,503,1211,175],[0,513,499,511,320,1013,344,558],
    [503,513,518,511,784,1013,678,654],[1023,513,513,511,1297,1014,1305,778]
  ],
  beast:[
    [2,0,502,511,260,477,269,141],[518,0,504,511,785,477,798,96],
    [1023,0,513,511,1291,482,1269,116],[0,512,510,485,266,991,220,594],
    [478,512,513,512,819,991,781,650],[1002,512,534,512,1275,991,1284,568],
    [0,0,510,510,261,500,276,73],[512,0,510,510,789,500,725,74],
    [1026,0,510,510,1312,500,1235,161],[0,513,510,511,298,1002,292,567],
    [512,513,512,511,779,1002,707,640],[1026,513,510,511,1281,982,1270,739]
  ]
}
const frontTints=['#ffe0a1','#8ef1ee','#ffa899','#b1deff','#eac1ff','#d8f9a2']
function signaturePose(base,t,special){
  const move=arts[base.m.p.id],age=(t-special.at)/moveTime
  const blend=easeInOut(age/.17)*easeInOut((1-age)/.18)
  if(!blend)return base
  // Wait for the camera to settle, accelerate, then expose the central pose.
  const phase=clamp((age-.14)/.73)
  const path=u=>{
    const x=2*u-1
    return move[3](u,x,x*Math.PI)
  }
  const [x,y]=path(phase)
  const [lx,ly]=path(phase-.006),[rx,ry]=path(phase+.006)
  const lean=Math.atan2(ry-ly,Math.abs(rx-lx))
  const spin=move[2]==='spiral'
  const turning=Math.abs(lean)>1.32
  const flip=rx<lx
  const mix=(a,b)=>a+(b-a)*blend
  const roll=spin?Math.PI*4*easeInOut((phase-.04)/.86):0
  const tilt=(.29+lean*.74+roll)*(flip?-1:1)
  const id=spin&&phase>.09&&phase<.9?4:turning?7:lean>.42?5:lean<-.55?1:phase>.4&&phase<.63?3:2
  return {...base,x:mix(base.x,836+x),y:mix(base.y,439+y*.79),sc:mix(base.sc,.79+.18*Math.sin(phase*Math.PI)),
    z:1+blend,flip:blend<.45?base.flip:flip,a:blend<.45?base.a:tilt,id:blend<.45?base.id:id,
    hit:false,move,age,blend,phase}
}
// Paint only the wake left by the active scout. Its geometry follows their
// real curve, including the direction reversals, never a generic icon.
function paintSignature(c,s,coord,t){
  const {sin,cos,PI,abs}=Math
  const {move,age,blend,m}=s
  const [,color,type]=move
  const center=836,cy=405
  const surge=sin(clamp((age-.18)/.65)*PI)
  const impact=clamp((age-.46)*2.78)
  const power=sin(PI*impact)
  c.save()
  function line(points,width,ink,opacity){
    c.globalAlpha=clamp(opacity*blend)
    c.lineWidth=width;c.strokeStyle=ink;c.lineJoin='round'
    c.beginPath()
    for(const [x,y] of points)c.lineTo(x,y)
    c.stroke()
  }
  const route=[]
  for(let i=0;i<=29;i++){
    const point=coord(t-.022*i)
    route.push([point.x,point.y])
  }
  c.lineCap='round'
  c.globalCompositeOperation='screen'
  for(const [width,alpha,ink] of [[41,.14,color],[15,.53,color],[4,.97,'#fffde7']]){
    for(let i=0;i<7;i++)line(route.slice(i*4,i*4+5),width*(1-i/8),ink,alpha*(1-i/8))
  }
  c.translate(center,cy)
  function hoop(x,y,r,ratio,a,start=0,end=2*PI){
    c.beginPath();c.ellipse(x,y,r,r*ratio,a,start,end)
  }
  if(type==='cross'||type==='fang'||type==='gust'){
    for(let n=0;n<(type==='cross'?2:3);n++){
      const a=type==='cross'?(n?-.5:.5):type==='fang'?-.94:.19
      const k=(n-1)*(type==='cross'?0:62),len=type==='cross'?556:422
      const axis=[[cos(a)*-len,k-sin(a)*len],[cos(a)*len,k+sin(a)*len]]
      line(axis,29,color,power*.39);line(axis,7,color,power)
      line(axis,2,'#ffffff',power)
    }
  }else if(type==='trace'||type==='chart'||type==='shield'||type==='crown'){
    const count=type==='chart'?7:type==='trace'?3:6
    const polygon=[]
    for(let j=0;j<=count;j++){
      const a=2*PI*(j%count)/count-.5*PI+(type==='trace'?t*.7:0)
      const r=(type==='chart'?(j%2?188:285):241)*(1+.27*impact)
      const x=cos(a)*r,y=sin(a)*r*.88
      polygon.push([x,y])
      c.globalAlpha=surge
      glow(c,x,y,62,.85,color)
      disc(c,x,y,6,6,'#fffceb')
      if(type==='crown')line([[x,y],[x*1.35,y*1.35]],10,color,power)
    }
    if(type==='chart')polygon.splice(0,count+1,...Array.from({length:count+1},(_,i)=>polygon[i*3%count]))
    line(polygon,16,color,surge*.19);line(polygon,3,color,surge*.96)
    if(type==='trace'||type==='shield'){
      for(let i=0;i<3;i++){
        c.globalAlpha=surge*.84;c.lineWidth=i?2:6;c.strokeStyle=color
        hoop(0,0,124+i*70,1,t+i,.19,PI*1.96);c.stroke()
      }
    }
  }else if(type==='spiral'||type==='wave'||type==='crescent'){
    for(let j=0;j<4;j++){
      const u=clamp((age-.2)*1.85-j*.081)
      const radius=88+u*397
      const a=type==='spiral'?t*6+j*.43:type==='wave'?0:-.35
      const arc=type==='wave'?PI*2:type==='spiral'?4:2.67
      hoop(0,0,radius,type==='wave'?.74:.49,a,.22,.22+arc)
      c.globalAlpha=.74*sin(PI*u);c.lineWidth=14-j*3;c.strokeStyle=color;c.stroke()
      c.lineWidth=2;c.strokeStyle='#fffceb';c.stroke()
    }
  }else if(type==='wing'){
    for(const side of [-1,1])for(let n=0;n<12;n++){
      const x=side*(499-22*n)*(.68+.32*surge),y=-273+n*32
      c.globalAlpha=surge*.82
      c.beginPath();c.moveTo(0,54)
      c.quadraticCurveTo(x*.49,90,x,y)
      c.quadraticCurveTo(x*.65,94,x*.19,55);c.closePath()
      c.fillStyle=n%2?color:'#fff4cc';c.fill()
    }
  }else if(type==='echo'){
    for(let i=1;i<=3;i++){
      const prev=coord(t-.108*i)
      c.globalAlpha=blend*(.57-.126*i)
      drawScout(c,m.p,prev.id,prev.x-center,prev.y-cy,prev.sc,prev.a,prev.flip)
    }
  }
  c.restore()
  // Embers, shards, wind and petals carry the direction of the last pass.
  const solid=['crystal','leaf','flare','petal','cloud'].includes(type)
  c.save()
  for(let i=0;i<(solid?43:18);i++){
    const q=fraction(rand(i+35)+age*(solid?1.42:2.14))
    const n=route[Math.floor(q*28)]
    const a=rand(i+9)*PI*2+q*2
    const size=(solid?9:3)+rand(i+3)*(solid?20:6)
    c.save();c.translate(n[0]+cos(a)*q*226,n[1]+sin(a)*q*194+93*q*q)
    c.globalAlpha=blend*sin(PI*q)*.91
    c.rotate(a)
    if(type==='cloud')glow(c,0,0,size*4,.41,'#fff8de')
    else if(type==='crystal'){
      c.fillStyle=i%2?color:'#edfaff'
      c.beginPath();c.moveTo(-size*1.7,0);c.lineTo(0,-size*.33);c.lineTo(size*1.2,0);c.lineTo(0,size*.41);c.fill()
    }else if(type==='petal'||type==='leaf'){
      c.fillStyle=i%3?color:'#fff8c9'
      c.beginPath();c.moveTo(-size,0)
      c.quadraticCurveTo(4,-size,size*.64,1);c.quadraticCurveTo(0,size*.73,-size,0);c.fill()
    }else{
      if(type==='flare')glow(c,0,0,size*2,.91,color)
      disc(c,0,0,size*.83,size*.24,i%3?color:'#fff8df')
    }
    c.restore()
  }
  c.restore()
}
// An angled close-up, short enough to leave the contact and recovery visible.
function paintMoveTitle(c,p,age){
  const [name,color]=arts[p.id]
  const f=easeInOut(age/.093)*easeInOut((.87-age)/.14)
  if(f<=0)return
  c.save()
  c.translate(-674*(1-f),H-195)
  c.transform(1,-.034,0,1,0,0)
  const cut=new Path2D('M-10 0L654 0L561 159L-10 159Z')
  c.save();c.clip(cut)
  c.fillStyle='#09151c';c.fillRect(-11,0,716,164)
  const g=c.createLinearGradient(0,0,510,0)
  g.addColorStop(0,color);g.addColorStop(.63,color+'35');g.addColorStop(1,'#0b181f00')
  c.fillStyle=g;c.fillRect(0,0,725,164)
  for(let j=0;j<23;j++){
    const x=fraction(rand(j)-age*1.24)*784-148,y=rand(j+11)*159
    c.fillStyle=color+'66';c.fillRect(x,y,70+rand(j+24)*150,rand(j+2)*4)
  }
  head(c,p,0,113+age*27,225+age*15,280+age*34)
  const shade=c.createLinearGradient(146,0,332,0)
  shade.addColorStop(0,'#06131b00');shade.addColorStop(.84,'#061620ed')
  c.fillStyle=shade;c.fillRect(146,0,556,164)
  c.fillStyle=color;c.fillRect(260,29,7,24)
  c.textAlign='left';c.textBaseline='middle'
  c.font='700 27px Paperlogy, sans-serif';c.fillText(p.name,283,44)
  c.font='700 46px Paperlogy, sans-serif';c.fillStyle='#fff9e7'
  c.fillText(name,254,104,306)
  c.restore()
  c.strokeStyle=color;c.lineWidth=3;c.stroke(cut)
  c.restore()
}
function paintCounter(c,boss,m,x,y){
  const {sin,cos,PI}=Math
  const {since,hit,wind,look}=m
  c.save()
  if(boss==='beast'||boss==='drool'||boss==='armor'){
    const down=boss==='beast'
    for(let i=0;i<31;i++){
      const u=(since-rand(i)*.64)*1.17
      if(u<=0||u>1)continue
      const side=i%2?-1:1,v=rand(i+52)
      const px=x+side*(94+v*(down?680:910)*u)
      const py=down?366+810*u*u-310*sin(u*PI):807-(165+v*491)*sin(PI*u)
      const size=9+v*(down?51:24)*u
      c.save()
      c.translate(px,py);c.rotate(u*(4+v*5)*side);c.scale(size,size)
      c.fillStyle='#352831';c.beginPath()
      c.moveTo(-1,-.1);c.lineTo(-.32,-.85);c.lineTo(.96,-.63);c.lineTo(.76,.64);c.lineTo(-.61,1);c.fill()
      c.fillStyle='#b7774e';c.beginPath()
      c.moveTo(-1,-.1);c.lineTo(-.32,-.85);c.lineTo(.96,-.63);c.lineTo(-.29,-.4);c.fill()
      c.restore()
    }
  }
  c.globalCompositeOperation='screen'
  if(boss==='stare'&&wind>0){
    glow(c,x,349,201,wind*.54,'#fdb455')
    for(let j=0;j<3;j++){
      c.beginPath();c.ellipse(x,332,55+(1-wind)*265+j*43,124+j*31,0,0,2*PI)
      c.lineWidth=4;c.strokeStyle='#fee59e';c.globalAlpha=wind*.59;c.stroke()
    }
  }
  if(hit>0&&hit<1.6){
    const radial=['roar','laugh','sour','drool','gaunt'].includes(boss)
    const horizontal=boss==='drool'||boss==='gaunt'
    for(let i=0;i<(radial?5:3);i++){
      const u=clamp((hit-i*.102)*(radial?.88:1.73))
      if(u===0||u===1)continue
      const length=radial?2*PI:1.73
      const py=boss==='drool'?777:boss==='gaunt'?644-470*u:boss==='roar'?y-503:479
      const a=boss==='lanky'?.62:boss==='fang'?-.55:boss==='gaptooth'?(hit===since?.32:-.46):.06
      c.lineWidth=3+12*(1-u)
      c.strokeStyle=i%2?'#fffcea':'#ffc99b';c.globalAlpha=.73*(1-u)
      const start=radial?0:look*(4*u-1.2)+(look===1?0:PI)
      c.beginPath();c.ellipse(x,py,160+u*820,horizontal?49+172*u:radial?97+590*u:189+164*u,a,start,start+length);c.stroke()
    }
  }
  c.restore()
}
function paintEncounterLabel(c,boss,m,cut,extraX,extraY){
  const a=cut?1:clamp((m.beat-.04)*4)*clamp((opponents[boss][3]+1.1-m.beat)*3)
  if(!a)return
  const [name,attack]=opponents[boss]
  c.save()
  c.globalAlpha=a
  c.translate(-extraX,-extraY)
  const widthOnScreen=W+2*extraX
  const wash=c.createLinearGradient(0,0,0,174)
  wash.addColorStop(0,'#07121ad9');wash.addColorStop(1,'#06122400')
  c.fillStyle=wash;c.fillRect(0,0,widthOnScreen,174)
  c.translate(49,52)
  c.textBaseline='middle';c.textAlign='left'
  c.font='700 38px Paperlogy, sans-serif'
  c.fillStyle='#fff4db';c.fillText(name,0,8)
  const width=c.measureText(name).width
  c.fillStyle='#f6bf7f';c.fillRect(width+20,-5,3,25)
  c.font='700 26px Paperlogy, sans-serif';c.fillText(attack,width+42,10)
  if(cut){
    c.textAlign='right'
    c.fillStyle='#ffe7be';c.fillText(String(cut.i+1).padStart(2,'0')+'   /   14',widthOnScreen-100,7)
    c.fillStyle='#ffdb9a';c.fillRect(0,47,(widthOnScreen-97)*clamp(cut.t/cut.duration),3)
  }
  c.restore()
}

function drawScout(c,p,id,x,y,s,a,flip){
  const [l,t,w,h,bx,by,hx,hy,angle,size,row]=gearCels[id]
  c.save();c.translate(x,y);c.rotate(a);c.scale(flip?-s:s,s);c.translate(-bx,-by)
  c.save()
  if(id===7)c.clip(new Path2D('M411 805 H844 V959 L783 1067 V1254 H411Z'))
  if(id===8)c.clip(new Path2D('M851 843 H1254 V1254 H813 V1100 L848 960Z'))
  if(id===1)c.clip(new Path2D('M423 0 H847 V280 L801 395 L733 430 H423Z'))
  c.drawImage(images.mantles,l,t,w,h,l,t,w,h)
  c.restore()
  c.translate(hx,hy);c.rotate(angle)
  if(p.id==='mikasa')disc(c,0,-6,32,13,'#722026')
  head(c,p,row,0,5,size)
  c.restore()
}
function flightPosition(m,time,scale){
  const {p,slot,entered,left,kind}=m
  const {sin,cos,PI}=Math
  const support=kind==='checking'||kind==='ready'||kind==='review'
  // An accelerating pendulum. Each pass alternates a close arc and a wider orbit.
  const rate=p.id==='levi'?1.79:p.id==='hange'?.64:1+.35*rand(p.index)
  const phase=n=>1.035*n+slot*2.39996+.26+.245*sin(n*rate+slot)
  const base=phase(time)
  const a=base-.265*sin(base*2)
  const dir=sin(a),spread=cos(a),lift=sin(.54*time+p.index*7)
  const bank=slot%2?-1:1
  const height=470+48*lift+bank*(135+45*rand(p.index))*sin(2*a+.19)
  const z=(dir+1)/2
  const intro=easeInOut((time-entered)/1.06),out=left==null?0:easeInOut((time-left)/1.05)
  const side=cos(phase(entered))>0?1:-1
  const exit=cos(phase(left))>0?1:-1
  const rx=480+81*rand(p.index+.4)
  let x=W/2+rx*spread
  let y=height-86*dir+71*sin(time*1.9+slot*2.3)
  if(p.id==='levi')y+=84*sin(3*a+.38)
  if(p.id==='mikasa')y-=73*sin(a*2)
  if(p.id==='hange')y-=70*cos(a)
  let dx=-rx*dir,dy=bank*348*cos(a*2+.19)-105*spread
  if(support){
    x+=spread*47;y+=78*cos(a)
  }
  x=x*intro+(W/2+side*1120)*(1-intro)
  y+=291*(1-intro)
  x+=exit*1330*out;y-=510*out
  if(intro<.81){dx=-side*610;dy=-272}
  if(out>.05){dx=exit*521;dy=-373}
  const flip=dx<0
  const slope=Math.atan2(dy,Math.abs(dx))
  const twist=Math.abs(dir)
  let id=twist<.19?(spread*bank<0?6:7):twist<.39?4:
    slope>.57?5:slope<-.46?1:twist>.87?(Math.cos(base*1.5)>.17?3:2):0
  if(intro<.9||out>.03)id=1
  let rot=id===4?(spread*bank<0?-1:1)*(.42-twist)*3:
    id===7||id===6?.2*bank:slope*.62+[.21,.33,.38,.28,0,-.42][id]
  if(flip)rot=-rot
  const near=1-Math.abs(spread)
  const hit=!support&&left==null&&intro===1&&near>.62
  const sc=(.42+z*z*.425+(1-intro)*.47+.058*lift)*scale*(1-.55*out)
  return {x,y,sc,z,a:rot,id,flip,spread,hit,kind,m}
}
function paintRaid(c,scene,t,focus,extraX=0,extraY=0){
  const {cos,sin,PI,abs,exp}=Math
  const list=scene.members, finish=scene.win==null?-1:t-scene.win
  const win=finish>=0,hero=list.length>0,boss=scene.enemy
  const busy=hero||win
  const scale=list.length<=3?.96:Math.max(.33,1.8/Math.sqrt(list.length))
  const motion=foeMotion(boss,t-scene.origin,hero&&!win)
  const {wind:charge,punch,look}=motion
  const special=win||scene.reduced?null:scene.special
  const locate=(m,n)=>{
    const s=flightPosition(m,n,scale)
    if(m.left==null)s.y=Math.min(766,Math.max(184,s.y))
    if(m.left==null&&m.p.id===special?.id)return signaturePose(s,n,special)
    if(!win||m.left!==scene.win){
      if(m.left==null&&!win){
        const age=n-t+motion.hit
        const dodge=sin(clamp((age+.25)/.94)*PI)
        s.y=Math.max(152,s.y-(m.slot%2?97:70)*dodge)
        s.x+=Math.sign(s.spread)*dodge*84
      }
      return s
    }
    // Finishing passes meet at the target, then fan out beyond the camera.
    const d=Math.max(0,n-scene.win)
    const from=flightPosition(m,scene.win,scale)
    const side=from.x<W/2?-1:1
    const u=d/(.52+.105*(m.slot%3)),arc=Math.sin(u*PI*.75)
    return {...from,x:from.x+(836-from.x)*u-side*711*Math.max(0,u-1),
      y:from.y+(393-from.y)*u+(m.slot%2?1:-1)*arc*158,
      a:(m.slot%2?1:-1)*.32*side,id:3,flip:side>0,sc:scale*(.63+.29*arc),hit:d>.41&&d<.85}
  }
  const poses=list.map(m=>locate(m,t))
  // Separate coincident paths before laying out the name tags. The vertical
  // choice is stable even when two scouts are crossing in opposite directions.
  for(let j=0;j<3;j++)for(let i=0;i<poses.length;i++)for(let k=i+1;k<poses.length;k++){
    const a=poses[i],b=poses[k],dx=a.x-b.x,dy=a.y-b.y
    const size=(a.sc+b.sc)*117
    if(abs(dx)>size||abs(dy)>size)continue
    const move=.42*(size-abs(dy))*(1-abs(dx)/size)
    if(!a.move)a.y=Math.max(137,a.y-move)
    if(!b.move)b.y=Math.min(785,b.y+move)
  }
  poses.sort((a,b)=>a.z-b.z)
  const star=poses.find(q=>q.move)
  const accent=star?exp(-abs(star.age-.527)*20):0
  const strike=poses.find(q=>q.hit&&abs(q.spread)<.24)
  const recoil=Math.max(accent,strike&&!win&&!star?1-abs(strike.spread)/.24:0)
  const climax=win?easeInOut(finish/.49)*(1-easeInOut((finish-.58)/.49)):0
  const drop=win?easeInOut((finish-.82)/1.66):0
  const jolt=8*punch+6*recoil+climax*11
  const roll=busy?.022*sin(t*1.56)+.026*charge-.047*climax:0
  const zoom=busy?1.044+.046*charge+.057*recoil+.18*climax+(star?.blend||0)*.089:1.035
  const panX=busy?38*sin(t*1.14)+jolt*sin(t*78):7*sin(t*.39)
  const panY=busy?19*cos(t*1.27)-48*charge-jolt*cos(t*52)-70*climax:4*sin(t*.43)
  const wave=sin(t*1.74)
  const original=!!threatCels[boss]
  let frame=motion.frame
  if(win)frame=original?(finish<.18?6:finish<.53?10:finish<1.27?5:11):finish<.38?1:5
  else if(accent>.19)frame=5
  const left=frame%3*512,topRow=frame<3?0:512
  const [l,top,w,h,bx,by,ex,ey]=original?threatCels[boss][frame]:
    [left,topRow,512,512,left+256,topRow+500,left+256,topRow+112]
  const large=1.53+.027*wave+motion.z+.06*climax-.11*drop
  const x=836+motion.x+look*27*accent
  const y=925+16*cos(t*1.54)+motion.y+34*recoil+867*drop
  const angle=.017*wave+motion.r+.23*drop+.04*accent
  const eyeX=x+look*(ex-bx)*large*cos(angle)-(ey-by)*large*sin(angle)
  const eyeY=y+(ey-by)*large*cos(angle)+look*(ex-bx)*large*sin(angle)
  // Overscan all background planes during shake. The skyline barely follows
  // the camera, the roof edges in front of the cast move several times faster.
  c.save()
  c.translate(W/2,H/2);c.rotate(roll*.48)
  const district=districts[boss],forest=district==='grove',night=district==='moonrise'
  const far=(1.085+(zoom-1)*.51)*Math.max(1+extraX*2/W,1+extraY*2/H)
  c.scale(far,far);c.drawImage(images[district],-W/2-panX*.3,-H/2-panY*.3,W,H)
  c.restore()
  glow(c,forest?368:1470,122,567,.46,night?'#92cafa':'#ffb82d')
  if(!forest)for(let i=0;i<12;i++){
    const u=fraction(t*.052+rand(i)),bx=W*(1-u),by=85+rand(i+13)*143+24*sin(t+i)
    c.strokeStyle='#272134b0';c.lineWidth=2;c.beginPath()
    c.moveTo(bx-10,by+6*sin(t*10+i));c.lineTo(bx,by);c.lineTo(bx+10,by+6*sin(t*10+i));c.stroke()
  }
  c.save()
  c.translate(W/2,H/2);c.rotate(roll);c.scale(zoom,zoom);c.translate(-W/2-panX,-H/2-panY)
  if(drop<1){
    c.save();c.translate(x,y);c.rotate(angle);c.scale(large*look,large)
    c.translate(-bx,-by)
    if(frame===4&&boss==='beast'){
      c.clip(new Path2D('M515 512 H1000 V1024 H475 V876 L515 857Z'))
    }
    c.drawImage(images[frame<6?boss:boss+'-motion'],l,top,w,h,l,top,w,h)
    c.restore()
    if(original&&(frame===0||frame===1||frame===3)){
      for(const dx of [-32,32])glow(c,eyeX+dx,eyeY,39,boss==='armor'?.48:.19,'#ff9e38')
    }
    glow(c,x+309,y-484,415,.22,night?'#83b0ff':'#ffb559')
  }
  // Chimneys hide the bottom of the giant. Near rooftops occlude the approach.
  const roof=images.roofs
  if(forest){
    c.fillStyle='#081b12';c.fillRect(-560,908,2800,636)
    c.drawImage(images.ferns,-422-panX*.79+11*wave,137-panY*.48,2516,802)
  }else for(let i=-1;i<=3;i++){
    const odd=i%2!==0
    const at=i*600-124-panX*.79+26*sin(t*.59)
    c.drawImage(roof,odd?0:623,633,odd?607:631,620,at,686+53*rand(i+1)-panY*.63,700,672)
  }
  if(night||forest){
    c.fillStyle=night?'#1324585e':'#012d2921';c.fillRect(-560,-530,2900,2180)
  }
  function steam(cx,cy,r,n,alpha){
    c.save()
    for(let i=0;i<n;i++){
      const u=fraction(t*(.37+.28*rand(i))+i*.461)
      const size=r*(.39+u)*(.55+.55*rand(i+14))
      c.globalAlpha=sin(PI*u)*alpha
      disc(c,cx+(rand(i+84)-.5)*r*6+u*r*1.2,cy-r*2.9*u,size,size*.68,night?'#cadfff':i%3?'#efcca7':'#ffebbb')
    }
    c.restore()
  }
  steam(x-61,1026,148,36,.081)
  if(!win&&motion.hit>0&&motion.hit<1.47)steam(x+look*209,913,127,24,.32*sin(PI*motion.hit/1.47))
  if(win)steam(868,1040,239,69,.18*easeInOut((finish-.64)/.72)*(1-easeInOut((finish-1.6)/1.6)))
  function flash(cx,cy,power,col){
    glow(c,cx,cy,179*power,.85,col)
    c.save();c.translate(cx,cy);c.rotate(-.15)
    c.scale(1,.03);glow(c,0,0,341*power,.97,'#fffde2')
    c.restore()
  }
  if(win&&finish<1.6)flash(x,y-457,climax*2.2,'#ffbd5e')
  function sparks(cx,cy,u,total,size){
    c.save();c.globalCompositeOperation='lighter'
    for(let j=0;j<total;j++){
      const d=u-rand(j+53)*.14
      if(d<0||d>.86)continue
      const a=rand(j)*PI*2,v=(.16+rand(j+17)**2)*size
      const dx=cos(a)*v,dy=sin(a)*v
      const ex=cx+d*dx,ey=cy+d*dy+326*d*d
      c.globalAlpha=1-d
      c.beginPath();c.moveTo(ex,ey);c.lineTo(ex-dx*.036,ey-(dy+652*d)*.036)
      c.lineWidth=1+rand(j+61)*4;c.strokeStyle=j%3?'#ffb23d':'#fff4c2';c.stroke()
    }
    c.restore()
  }
  if(win){
    sparks(x,412,finish-.48,220,1320)
    sparks(x+163,635,finish-.82,125,735)
    sparks(x-185,788,finish-1.22,83,596)
  }
  if(!win&&hero){
    paintCounter(c,boss,motion,x,y)
    if(motion.hit>0&&motion.hit<1.1)sparks(x+look*291,741,motion.hit,88,958)
    if(star){
      const age=star.age*moveTime
      sparks(W/2,394,age-1.11,106,1057)
      flash(star.x,star.y,1.23*accent,star.move[1])
    }
  }
  const anchors=[]
  for(const s of poses){
    const m=s.m,coord=n=>locate(m,n)
    const tint=s.move?.[1]||frontTints[m.slot%frontTints.length]
    const earlier=coord(t-.08)
    const dx=s.x-earlier.x,dy=s.y-earlier.y
    // The line is quadratic while slack. Show one continuous narrowing vapour trail.
    if(!s.move&&abs(s.spread)>.22&&m.left==null){
      const tx=835+Math.sign(s.spread)*823,ty=145+202*(m.slot%3)
      const bend=86*(1-abs(s.spread))
      c.beginPath();c.moveTo(tx,ty);c.quadraticCurveTo((tx+s.x)/2,(ty+s.y)/2+bend,s.x,s.y)
      c.strokeStyle='#141721';c.lineWidth=3;c.stroke()
      c.strokeStyle='#f6e4b4';c.lineWidth=1;c.stroke()
    }
    if(s.move)paintSignature(c,s,coord,t)
    else if(!scene.reduced){
      c.save();c.lineCap='round'
      let b=s
      const shift=s.y-coord(t).y
      for(let i=1;i<=9;i++){
        const a=coord(t-.042*i)
        a.y+=shift*(1-i/10)+6*sin(t*16+i)
        c.strokeStyle=i%3?'#def7ff':tint;c.globalAlpha=(1-i/10)*.65
        c.lineWidth=s.sc*(6+2*i)
        c.beginPath();c.moveTo(b.x,b.y);c.lineTo(a.x,a.y);c.stroke()
        b=a
      }
      c.restore()
    }
    if(s.hit){
      const q=clamp(.5+(s.flip?-s.spread:s.spread)*1.42)
      const cx=W/2,cy=s.y-s.spread*dy*2
      flash(s.x,s.y,1.24*sin(PI*q),'#ffb046')
      sparks(cx,cy,q*.62,57,652)
      c.save();c.translate(s.x,s.y);c.rotate(Math.atan2(dy,dx));c.globalAlpha=sin(q*PI)*.92
      c.beginPath();c.moveTo(-472,-179);c.quadraticCurveTo(-236,14,89,-5)
      c.quadraticCurveTo(-162,45,-472,-179)
      c.fillStyle='#fff8d7';c.fill();c.restore()
    }
    if(abs(dx)>81&&!scene.reduced&&!s.move){
      c.save();c.globalAlpha=.16;drawScout(c,m.p,s.id,s.x-.24*dx,s.y-.24*dy,s.sc,s.a,s.flip);c.restore()
    }
    drawScout(c,m.p,s.id,s.x,s.y,s.sc,s.a,s.flip)
    if(focus===m.p.id)glow(c,s.x,s.y,239*s.sc,.4,tint)
    const sx=(s.x-W/2-panX)*zoom,sy=(s.y-H/2-panY)*zoom
    anchors.push({x:W/2+cos(roll)*sx-sin(roll)*sy,y:H/2+sin(roll)*sx+cos(roll)*sy,m,sc:s.sc*zoom,tint})
  }
  c.restore()
  // Directional streaks and wind-borne ash in camera space.
  c.save()
  const rush=punch+climax*.66+recoil*.61
  for(let i=0;i<96;i++){
    const d=rand(i+22),px=W*fraction(i*.718-t*(.078+d*.16)),py=H*fraction(i*.415-t*.075)
    c.globalAlpha=.28+.25*sin(i+t*4)
    disc(c,px,py,2+4*d,1.8+d,night?'#e2faff':i%2?'#fff9c8':'#fabb51')
    if(night&&i%2){
      c.strokeStyle='#b3dbff';c.lineWidth=1+d
      const yy=H*fraction(t*(.76+d*.8)+i*.3331)
      c.beginPath();c.moveTo(px,yy);c.lineTo(px+11,yy-48*d-18);c.stroke()
    }
    if(rush>.12&&i%2){
      const a=rand(i)*2*PI,r=595+310*fraction(t*3.2+d)
      c.globalAlpha=rush*.45;c.lineWidth=1+rand(i+90)*4
      c.beginPath();c.moveTo(W/2+cos(a)*r,H/2+sin(a)*r*.67)
      c.lineTo(W/2+cos(a)*r*1.52,H/2+sin(a)*r*1.01)
      c.strokeStyle=i%3?'#fff2c2':'#281d32';c.stroke()
    }
  }
  c.restore()
  if(win){c.fillStyle='rgba(255,233,163,'+(.32*climax)+')';c.fillRect(-extraX,-extraY,W+extraX*2,H+extraY*2)}
  const shade=c.createLinearGradient(0,0,0,H)
  for(const [u,color] of [[0,'#0510218c'],[.22,'#10161b00'],[.72,'#10161b00'],[1,'#02121beb']])shade.addColorStop(u,color)
  c.fillStyle=shade;c.fillRect(-extraX,-extraY,W+extraX*2,H+extraY*2)
  if(!scene.reduced&&(hero||scene.cut))paintEncounterLabel(c,boss,motion,scene.cut,extraX,extraY)
  if(scene.labels){
    const rects=[{x:0,y:0,w:W,h:99}]
    if(star)rects.push({x:0,y:H-224,w:658,h:218})
    const labels=anchors.filter(s=>s.m.left==null&&(s.m!==star?.m||star.age>.84))
    labels.sort((a,b)=>Number(b.m.p.id===focus)-Number(a.m.p.id===focus)||b.sc-a.sc)
    const small=labels.length>8
    const font=small?22:29
    c.font='700 '+font+'px Paperlogy, Paper, sans-serif'
    c.textBaseline='middle'
    for(const s of labels){
      if(s.x<0||s.x>W||s.y<0||s.y>H)continue
      const name=s.m.p.name,role=scene.showRoles?s.m.p.role:''
      const h=font+20+(role?font:0),w=Math.max(c.measureText(name).width+56,
        role?c.measureText(role).width*.82+24:0)
      const left=Math.max(14,Math.min(W-14-w,s.x-w/2))
      const above=s.y-214*s.sc-h
      const options=[above,s.y+156*s.sc,above-h-9,s.y+156*s.sc+h+9]
      const top=options.find(y=>y>15&&y+h<H-30&&
        !rects.some(r=>left<r.x+r.w+7&&left+w+7>r.x&&y<r.y+h+6&&y+h+6>r.y)&&
        !anchors.some(q=>q!==s&&abs(q.x-left-w/2)<w*.5+96*q.sc&&abs(q.y-y-h/2)<h*.5+106*q.sc))
      if(top===undefined)continue
      rects.push({x:left,y:top,w,h})
      c.beginPath();c.roundRect(left,top,w,h,8)
      c.fillStyle='#0e201ff2';c.fill();c.strokeStyle=s.tint;c.lineWidth=1.5;c.stroke()
      const mid=left+w/2,baseline=top+font/2+10
      disc(c,mid-c.measureText(name).width/2-10,baseline,6,6,s.tint)
      c.fillStyle='#fff7e3';c.fillText(name,mid-c.measureText(name).width/2+5,baseline+1)
      if(role){
        c.save()
        c.font='700 '+Math.floor(font*.82)+'px Paperlogy, Paper, sans-serif'
        c.fillStyle='#f7d18a';c.textAlign='center'
        c.fillText(role,mid,baseline+font,w-12)
        c.restore()
      }
    }
  }
  if(star)paintMoveTitle(c,star.m.p,star.age)
  if(scene.cut){
    const {i,duration,t:local}=scene.cut
    const fade=Math.max(1-easeInOut(local/.24),easeInOut(1-(duration-local)/(i===13?1.23:.27)))
    c.fillStyle='rgba(3,10,16,'+fade+')';c.fillRect(-extraX,-extraY,W+extraX*2,H+extraY*2)
  }
  return anchors
}
