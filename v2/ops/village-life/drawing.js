'use strict'
// Ground plane coordinates match the background plates. Every layer is registered to the boots.
const W=1672, H=941
const villageArt='../../../codex-design-handoff/village-life/'
const art=villageArt+'art/'
const images={}
const rooms=[
  ['지휘 원탁','command',838,533],
  ['개발 공방','studio',302,98],
  ['연구·검수실','archive',1376,95],
  ['성문 운영소','gate',835,59],
  ['휴식 정원','garden',196,866],
  ['우편·홍보소','post',1400,624]
]
function loadImage(key,src=art+key+'.png'){
  const image=new Image()
  images[key]=image
  image.src=src
  return image.decode()
}
const skies=['sun','moon','rain','snow']
const clamp=t=>Math.min(1,Math.max(t,0))
const easeInOut=u=>{const f=clamp(u);return f*f*(3-2*f)}
function fraction(x){return x-Math.floor(x)}
function rand(i){return fraction(Math.sin(i*33.447+13.7)*8736)}
function disc(c,x,y,r,h,fill){
  c.beginPath();c.ellipse(x,y,r,h,0,0,2*Math.PI);c.fillStyle=fill;c.fill()
}
function glow(c,x,y,r,opacity,color='#ffb82d'){
  c.save()
  c.globalAlpha*=clamp(opacity)
  c.globalCompositeOperation='screen'
  const g=c.createRadialGradient(x,y,0,x,y,r)
  g.addColorStop(0,color);g.addColorStop(.4,color+'65');g.addColorStop(1,color+'00')
  c.fillStyle=g;c.fillRect(x-r,y-r,r*2,r*2)
  c.restore()
}
function cell(c,key,n,x,y,w,h){
  const im=images[key], sw=im.width/4,sh=im.height/2
  c.drawImage(im,n%4*sw,Math.floor(n/4)*sh,sw,sh,x,y,w,h)
}
// The collar belongs to the costume. Overlap it slightly with the base of each portrait.
function head(c,p,row,x,y,size){
  const im=images['heads-'+p.sheet], unit=im.height/3
  const dx=row===1?.45:.5
  const inset=p.id==='onyankopon'||p.id==='pixis'?22:p.id==='levi'&&row===1?28:1
  const trim=size*inset/unit
  c.drawImage(im,p.column*unit+inset,row*unit+2,unit-2*inset,unit-9,
              x-dx*size+trim,y-size,size-2*trim,size)
}
function ribbon(c,t,wind){
  c.save()
  c.translate(-22,-481)
  const tail=Math.sin(t*4)*12+wind*33
  c.beginPath();c.moveTo(0,-7)
  c.bezierCurveTo(-49,12,-58,70-tail,-119,86-tail)
  c.quadraticCurveTo(-97,91-tail,-89,90-tail)
  c.quadraticCurveTo(-46,70-tail,8,12)
  c.closePath();c.fillStyle='#9d2925';c.fill()
  c.lineWidth=2;c.strokeStyle='#481915';c.stroke()
  c.restore()
}
function wisps(c,p,t,row){
  if(row===2||!['mikasa','hange','sasha','hitch','pieck','ymir','historia','annie','petra','miche'].includes(p.id))return
  const fair=p.id==='historia'||p.id==='annie'
  const tint=fair?'#c79b58':p.id==='petra'?'#a55522':p.id==='hitch'||p.id==='miche'?'#866041':p.id==='hange'||p.id==='sasha'?'#542d22':'#241d27'
  const breeze=Math.sin(3.2*t+p.index)+.6*Math.sin(t*5)
  for(let i=0;i<3;i++){
    const x=-35+i*3
    const length=(p.id==='pieck'?92:52)+i*7
    c.beginPath();c.moveTo(x,-551+i*4)
    c.bezierCurveTo(-50,-530,-39-i*4,-525,-45-breeze*3-i*4,-551+length)
    c.bezierCurveTo(-41-i*4,-524,-47,-528,x,-551)
    c.fillStyle=tint;c.fill();c.strokeStyle=tint;c.lineWidth=.7;c.stroke()
  }
}
// A neckcloth pinned at the open collar of the commander's waistcoat.
function neckcloth(c){
  const shade=c.createLinearGradient(-17,-465,15,-465)
  shade.addColorStop(0,'#8d7d6d');shade.addColorStop(.17,'#fff9e7')
  shade.addColorStop(.53,'#ded7c8');shade.addColorStop(.79,'#fffcf2');shade.addColorStop(1,'#9f9588')
  c.save()
  c.lineWidth=.9
  c.strokeStyle='#483329'
  c.fillStyle=shade
  const fabric=new Path2D('M-15 -484Q-4 -476 14 -484L11 -472L17 -441L10 -444L6 -432L0 -436L-8 -430L-11 -440L-17 -439L-10 -473Z')
  c.fill(fabric);c.stroke(fabric)
  c.fillStyle='#938478'
  c.fill(new Path2D('M-6 -469L-10 -440L-3 -457L-3 -469ZM1 -464L2 -438L8 -446L5 -466ZM8 -465L11 -450L16 -443Z'))
  disc(c,0,-472,7.5,9.8,'#593f20')
  disc(c,-.35,-472.5,6.7,8.7,'#d8b369')
  disc(c,0,-472,5.5,7.5,'#183830')
  disc(c,.8,-469,3.5,3.8,'#276d56')
  disc(c,-2,-476,1.7,1.5,'#fdffeb')
  c.restore()
}
// Align the top fold of the review report with the knuckles.
function sealedLetter(c,x,y,tilt){
  c.save()
  c.translate(x,y)
  c.rotate(tilt)
  const paper=c.createLinearGradient(-35,-5,24,52)
  paper.addColorStop(0,'#ffeec9');paper.addColorStop(1,'#cfa473')
  c.fillStyle=paper;c.strokeStyle='#4c311e';c.lineWidth=2.3
  c.fillRect(-49,-5,98,61)
  c.strokeRect(-49,-5,98,61)
  c.strokeStyle='#855439';c.lineWidth=1.6
  c.stroke(new Path2D('M-49 -5L0 30L49 -5M-49 56L-7 25M49 56L7 25'))
  c.strokeStyle='#902511';c.lineWidth=2.5
  c.stroke(new Path2D('M0 -4V55M-49 26H49'))
  disc(c,0,28,10.5,10,'#64221c')
  disc(c,0,26,9.6,9,'#be4a2e')
  disc(c,0,26,6.8,6.4,'#86241b')
  c.restore()
}
// All standing layers share the same shoulder registration.
function costume(c,vest,frame){
  const anchors=vest?[195,172,174,153]:[203,196,192,185]
  cell(c,vest?'vest':'stand',frame,-anchors[frame%4],0,384,512)
}
// Uniform measurements are local cel coordinates, not screen pixels.
function figure(c,p,s,t){
  if(s.facing==='toward'||s.facing==='away')return diagonalWalk(c,s,t)
  const {x,y,h,frame=0,flip,facing}=s
  const profile=facing==='side', back=facing==='out', standing=facing==='stand'
  const rhythm=t+p.index*.37
  const cycle=[0,1,1,2,2,3,3,0][Math.floor(rhythm*5.4)%8]
  const cloak=!p.vest&&[1,2,3].includes(p.room)&&p.id!=='onyankopon'
  const bob=standing?Math.sin(rhythm*2.1)*1.35:s.bounce
  const neck=profile?s.lean*166:standing?0:-4*s.sway
  c.save()
  c.translate(x,y)
  c.scale((profile?flip:1)*h/590,h/590)
  if(standing&&s.activity){
    // Weight shifts over the belt, keeping the hands, lapels and head together.
    const tilt=s.activity.working?.017:.008
    c.translate(0,-296)
    c.rotate(tilt*Math.sin(1.76*rhythm)+.052*(s.emphasis||0))
    c.translate(0,296)
  }
  if(cloak&&!profile&&!back)cell(c,'mantle',s.dir||s.settling?4:4+cycle,-151+neck,-550+bob,294,394)
  if(profile)profileWalk(c,s)
  else if(!standing)depthWalk(c,s)
  else if(s.activity&&frame===7)servingPose(c,s)
  else{
    c.save()
    c.translate(0,-498)
    if(s.activity&&personalMoves[s.activity.kind])workPose(c,s)
    else if(s.activity?.kind==='pen')writingPose(c,p.vest,s.activity.clock)
    else if(s.activity?.kind==='flask')labPose(c,s)
    else costume(c,p.vest,frame)
    c.restore()
    if(s.report){
      sealedLetter(c,64,-258,-.22)
      c.save()
      c.clip(new Path2D('M54 -292L76 -293L76 -263L71 -249L56 -242L53 -247L58 -265L56 -267L53 -257L50 -255L50 -272Z'))
      c.translate(0,-498)
      costume(c,p.vest,0)
      c.restore()
    }
  }
  if(cloak&&profile){
    // Let the clasp follow the shoulder. The hem trails the step on the way down.
    c.save()
    c.translate(8+neck,bob-412)
    c.rotate(.108*s.weight+.038*s.forearm+.023*Math.sin(3.3*rhythm))
    cell(c,'mantle',0,-278,-181,308,418)
    c.restore()
  }
  if(cloak&&back){
    c.save()
    c.translate(neck,bob-456)
    c.rotate(.035*s.forearm)
    cell(c,'mantle',4,-153,-99,306,408)
    c.restore()
  }
  if(p.id==='mikasa'){
    c.save();c.translate(neck,bob);ribbon(c,t,profile?s.weight:.05);c.restore()
  }
  c.save()
  // Keep the neck anchored to the open shirt even when the head tilts.
  c.translate(neck,(standing?bob:bob*.74)-475)
  if(standing&&s.activity){
    const {kind,clock}=s.activity
    if(kind==='butterfly')c.rotate(.102*Math.cos(clock*1.47))
    if(kind==='lens'||kind==='pen'||kind==='flask'||kind==='tidy'){
      c.translate(0,4.5+2.5*Math.sin(clock*1.8))
      c.rotate(.041*Math.sin(clock*(kind==='lens'?2.4:1.41)))
    }
    if(s.emphasis)c.rotate(-.125*s.emphasis)
    if(s.handwork)c.rotate(s.handwork.look)
  }
  if(!standing)c.rotate(profile?.42*s.lean+.017*s.forearm+.014*Math.sin(2.1*rhythm):.019*s.sway)
  else c.rotate((frame>=2&&frame<=5?.018:0)+Math.sin(rhythm*1.47)*.021-(s.hand?.lift||0)*.055)
  c.translate(0,475)
  if(standing&&p.id!=='mikasa'){
    const fringe=['sasha','hange','historia','hitch','petra','ymir','pieck','yelena','miche','annie'].includes(p.id)
    const collar=p.id==='levi'?'M-84 -624H84V-494H24L15 -486L10 -459L0 -450L-10 -459L-15 -486L-24 -494H-84Z':
      fringe?'M-84 -624H84V-469Q44 -465 29 -471L15 -487L7 -473L0 -464L-7 -473L-15 -487L-29 -471Q-44 -465 -84 -469Z':
      'M-84 -624H84V-497H23L15 -487L7 -473L0 -464L-7 -473L-15 -487L-23 -497H-84Z'
    c.clip(new Path2D(collar))
  }
  const size=130
  const row=profile?1:back?2:0
  const base=row||p.id==='mikasa'?-457:p.id==='levi'?-455:p.id==='elvin'?-460:-464
  head(c,p,row,0,base,size)
  if(!row&&s.activity)expression(c,p,base,t,!s.activity.working)
  wisps(c,p,t,row)
  c.restore()
  if(p.id==='elvin')neckcloth(c)
  if(s.activity)drawActivity(c,s)
  c.restore()
}
function actionFrame(p,t){
  const u=t+p.index*3.11
  const base=p.action
  if(u%17>14)return p.index%2
  const lead=base===4?u%1.45>.65:base===2?u%5.2>4.47:base===6?u%6>4.5:u%5>2.7
  return base+Number(lead)
}
function ground(c,s,active,sky){
  const {x,y,h}=s
  c.save();c.translate(x,y)
  c.scale(h/115,h/115)
  if(active){
    c.beginPath();c.ellipse(0,-1,36,10,0,0,Math.PI*2)
    c.strokeStyle='#fff1ae';c.lineWidth=2;c.stroke()
    glow(c,0,-1,48,.5)
  }
  if(sky==='sun'){
    c.save()
    c.translate(29,10)
    c.rotate(.34)
    c.scale(1,.25)
    const shade=c.createRadialGradient(0,0,2,0,0,46)
    shade.addColorStop(0,'#29214276')
    shade.addColorStop(.63,'#352c485e')
    shade.addColorStop(1,'#352c4800')
    c.fillStyle=shade
    c.fillRect(-46,-46,92,92)
    c.restore()
  }
  if(s.feet&&s.facing!=='stand'){
    for(const foot of s.feet){
      c.save()
      const contact=16+40*Math.sin(foot.pitch*2)
      const offset=s.facing==='side'?contact*(1-s.turn):0
      c.translate((foot.x+offset)*s.flip*115/590,foot.y*115/590)
      c.scale(1,.33)
      c.globalAlpha*=1-foot.lift/25
      const shadow=c.createRadialGradient(0,0,1,0,0,12)
      shadow.addColorStop(0,'#211921a0')
      shadow.addColorStop(1,'#21192100')
      c.fillStyle=shadow
      c.fillRect(-12,-12,24,24)
      c.restore()
    }
  }
  c.rotate(.12)
  c.scale(1,.234)
  const g=c.createRadialGradient(0,0,1,0,0,38)
  g.addColorStop(0,'#1f1118a2');g.addColorStop(.45,'#23102052');g.addColorStop(1,'#22121900')
  c.fillStyle=g;c.fillRect(-39,-39,78,78)
  c.restore()
}

function fountain(c,t){
  c.save()
  for(let i=0;i<11;i++){
    const f=fraction(t*.72+i/11)
    c.beginPath()
    c.ellipse(130+(i%3-1)*36,684+Math.sin(i)*10,3+f*15,2+f*5,0,0,Math.PI*2)
    c.strokeStyle='rgba(239,251,255,'+(.45-.45*f)+')';c.lineWidth=1.2;c.stroke()
  }
  for(let i=0;i<15;i++){
    const f=fraction(t*1.68+rand(i))
    disc(c,130+Math.cos(i*1.33)*(22+f*13),633+48*f*f,1.25,2.45,'#e7faffae')
  }
  c.restore()
}
function commandTable(c,plate){
  c.save()
  c.clip(new Path2D('M758 445L776 420L777 381L808 381L809 403L866 394L908 410L919 438L915 476L892 521L787 523Z'))
  c.drawImage(plate,0,0,W,H)
  c.restore()
}
function ambience(c,t,sky){
  const rain=sky==='rain', snow=sky==='snow',night=sky==='moon'
  if(night||rain){
    for(const [x,y] of [[683,114],[925,114],[791,407],[276,187],[1269,203],[1405,184]]){
      glow(c,x,y,91+5*Math.sin(x+t*2.25),.24+.047*Math.sin(t*6.1+y))
    }
  }
  if(rain){
    c.lineWidth=1.3
    for(let i=0;i<395;i++){
      const v=fraction(rand(i)+t*(.72+.56*rand(i+9)))
      const x=W*fraction(rand(i+3)-v*.11),y=v*(H+28)
      c.beginPath();c.moveTo(x,y);c.lineTo(x+3.8,y-18)
      c.strokeStyle=i%3?'#caeaff73':'#fff9';c.stroke()
      if(i<60){
        const r=fraction(1.6*t+rand(i)),u=rand(i+67)
        c.strokeStyle='rgba(200,230,248,'+((1-r)*.62)+')'
        c.beginPath();c.ellipse(283+u*1120,243+rand(i+44)*652,16*r,4*r,0,0,2*Math.PI);c.stroke()
      }
    }
    return
  }
  const count=snow?226:night?66:62
  for(let i=0;i<count;i++){
    const depth=.35+rand(i+22),f=t*depth
    const x=W*fraction(rand(i+54)+f*(snow?.035:.012)+.012*Math.sin(i+f))
    const y=H*fraction(rand(i)+f*(snow?.085:night?-.029:.067)+Math.cos(i+f)*.01)
    if(snow)disc(c,x,y,2.7*depth,3*depth,'#fffefaaf')
    else if(night){
      const power=.47+.44*Math.sin(f*1.48+i)
      glow(c,x,y,16*depth,power,'#ebe447')
      disc(c,x,y,power*2.3,power*2.3,'#ffef9d')
    }else if(i<14){
      c.save();c.translate(x,y);c.rotate(1.6*Math.sin(f*2+i))
      disc(c,0,0,7*depth,1+2.4*Math.abs(Math.cos(f)),i%3?'#d2a136':'#829042')
      c.restore()
    }else disc(c,x,y,depth*1.95,depth*1.95,'#fff8bfbb')
  }
}
function courtyard(c,t,sky,placements,hover,link,gate){
  const plate=images[sky]
  c.drawImage(plate,0,0,W,H)
  fountain(c,t)
  if(link)drawDispatch(c,placements,link,t)
  for(const s of placements)ground(c,s,s.p===hover,sky)
  if(gate!==undefined)courtyardLife(c,placements,t,sky,gate)
  else for(const s of placements){
    figure(c,s.p,s,t)
    if(!s.p.room)commandTable(c,plate)
  }
  if(sky==='moon'){
    c.fillStyle='#14276545';c.fillRect(0,0,W,H)
    glow(c,811,413,190,.27)
  }else if(sky==='rain'){
    c.fillStyle='#24466926';c.fillRect(0,0,W,H)
  }else glow(c,24,12,411,.17,'#fff5b2')
  ambience(c,t,sky)
}
// Static full-frame illustrations keep the artist's perspective and proportions.
// The transparent foreground adds motion at fixed points in the drawing.
const candlelight={
  'joint-review':[45,560], 'night-report':[28,542],
  levi:[88,394], 'levi-tea':[1653,238], hange:[102,416], 'oluo-archive':[1630,531],
  eld:[1624,122], annie:[34,464], marlo:[36,525], floch:[176,241],
  petra:[29,546], ymir:[70,497], 'hitch-post':[1642,654]
}
const tea={levi:[1568,640],'levi-tea':[1078,771],sasha:[1560,677],pixis:[545,487],petra:[787,361]}
function interior(c,key,t){
  c.clearRect(0,0,W,H)
  indoorLight(c,key,t)
}
function indoorLight(c,key,t){
  const lamp=candlelight[key]
  if(lamp){
    const f=Math.sin(3.72*t)+.34*Math.cos(11.3*t)+.25*Math.sin(6.41*t)
    glow(c,...lamp,348+12*f,.21+.05*f,'#ffac46')
  }
  if(tea[key]){
    const [x,y]=tea[key]
    c.save()
    c.lineCap='round'
    for(let i=0;i<13;i++){
      const f=fraction(t*.39+i/13),drift=12*Math.sin(t*1.7-f*5)+13*Math.sin(f*8-t)+f*21
      const u=x+drift,v=y-190*f
      c.beginPath();c.moveTo(u,v)
      c.quadraticCurveTo(u+5,v-12,u+9+7*Math.sin(t-f*5),v-22)
      c.strokeStyle='rgba(245,240,230,'+(.088*Math.sin(f*Math.PI))+')'
      c.lineWidth=6+f*14;c.stroke()
    }
    c.restore()
  }
  for(let i=0;i<38;i++){
    const speed=1+rand(i+53)
    const x=W*fraction(rand(i)+t*.004*speed+Math.cos(i+t*.51)*.008)
    const y=H*fraction(rand(i+34)-t*.011*speed+Math.sin(i+t*.66)*.009)
    if(x>W*.28&&x<W*.72&&y<H*.55)continue
    const fade=.17+.16*Math.sin(i+t*speed)
    disc(c,x,y,speed,speed,'rgba(255,243,195,'+fade+')')
  }
}
