'use strict'
// Use shorter steps in depth. Begin and end on two feet, with a gradual
// weight transfer for the first and last steps of the crossing.
function placement(p,t){
  const phase=(t+p.index*3.49)%16
  const reverse=phase>=8, elapsed=phase%8
  const x0=reverse?p.toX:p.x, y0=reverse?p.toY:p.y
  const dx=(reverse?p.x:p.toX)-x0,dy=(reverse?p.y:p.toY)-y0
  return crossing(p,t,elapsed,x0,y0,dx,dy)
}

const bearings=['in','toward','side','away','out']
// Choose a passing lane once per leg, in ground coordinates. Opposing walkers
// both keep right. A stationary neighbour is passed on the clearer side.
function passingLane(a,b,others){
  const dx=b.x-a.x, dy=(b.y-a.y)*2.05, length=Math.hypot(dx,dy)
  if(length<108)return 0
  let closest=Infinity, bend=0
  for(const other of others){
    if(other===a)continue
    const x=other.x-a.x,y=(other.y-a.y)*2.05
    const along=(dx*x+dy*y)/length, across=(dx*y-dy*x)/length
    const aim=other.leg?.to
    const approaching=aim&&dx*(aim.x-other.x)+dy*(aim.y-other.y)*2.05<0
    const encounter=along*(approaching?.5:1)
    if(encounter<48||encounter>length-48||encounter>=closest||Math.abs(across)>49)continue
    closest=encounter
    bend=(approaching||across<=0?1:-1)*Math.min(length*.22,approaching?43:58)
  }
  return bend
}
// Quick couriers, deliberate inspectors and a slower patrol at the gate.
const pace={connie:1.11,floch:1.07,sasha:1.06,eren:1.04,falco:1.05,
  pixis:.87,kenny:.93,annie:.94,bertholdt:.96,nile:.94,marlo:.96}
// Share the step count with the film clock so a cut never shortens a stride.
function gait(p,y0,dx,dy){
  const height=y=>(88+.07*y)*(.965+.065*rand(p.index+8))
  const distance=Math.hypot(dx,dy*2.05)
  const lengths=distance/height(y0+dy/2)
  const stride=.334+.022*rand(p.index+6)
  const n=Math.max(1,Math.round(lengths/stride),Math.ceil(lengths/.38))
  return {height,distance,lengths,stride,n,rate:(1.50+.16*rand(p.index))*(pace[p.id]||1)}
}
function crossing(p,t,elapsed,x0,y0,dx,dy,passed=0,through=false,bend=0,stopAt=Infinity,meetSide=0){
  const {height,distance,lengths,stride,n,rate}=gait(p,y0,dx,dy)
  const q=elapsed*rate-passed
  const end=Math.min(n,stopAt)
  const lateral=i=>bend?bend*Math.sin(Math.PI*i/n)**2:0
  const nx=-dy*2.05/(distance||1),ny=dx/(distance||1)/2.05
  // Cross an intermediate point at mid-stance, with the next foot in the air.
  if(through&&q>=n+.5)return {nextStep:passed+n}
  if(!distance||q>=end+1){
    const settling=distance>0&&(elapsed>7.58||q<end+1.72)
    const x=x0+dx*end/n+nx*lateral(end),y=y0+dy*end/n+ny*lateral(end)
    return {p,x,y,h:height(y),frame:settling?0:actionFrame(p,t),
      facing:'stand',settling,flip:1}
  }
  const edge=Math.min(passed?1:q,through?1:end+1-q)
  const k=Math.floor(q), f=q-k
  const start=u=>u*u*u*(1-u/2)
  const first=!passed&&k===0, last=!through&&k===end
  const travel=first?start(f):last?end-start(1-f):q-.5
  const offset=lateral(travel)
  const x=x0+dx*travel/n+nx*offset, y=y0+dy*travel/n+ny*offset, h=height(y)
  const slope=bend*Math.PI*Math.sin(2*Math.PI*travel/n)
  const tx=dx+nx*slope, ty=dy+ny*slope, tangent=Math.hypot(tx,ty*2.05)
  const bearing=Math.round(4*Math.atan2(Math.abs(tx),ty*1.72)/Math.PI)
  const dir=bearings[bearing]
  const turn=1-easeInOut(edge/.72)
  // The whole silhouette changes bearing during the first and last weight transfer.
  const pivot=easeInOut(edge/(.31+.145*bearing))
  let heading=Math.round(bearing*pivot)*Math.sign(tx||1)
  // Settle into the greeting on the last planted step. The head, coat and
  // torso all use this bearing instead of briefly snapping to a front pose.
  if(meetSide&&last){
    const start=bearing*(tx<0?-1:1)
    let arc=meetSide*2-start
    if(Math.abs(arc)>4)arc-=Math.sign(arc)*8
    heading=start+Math.round(arc*easeInOut((f-.08)/.86))
    if(Math.abs(heading)>4)heading-=Math.sign(heading)*8
  }
  const facing=edge<.09&&!(meetSide&&last)?'stand':bearings[Math.abs(heading)]
  const oblique=facing==='toward'||facing==='away'
  const flip=(facing==='side'||oblique)&&heading<0?-1:1
  const run=tx*flip/tangent, rise=ty/tangent
  const step=590*distance/(n*h)
  const weight=easeInOut(edge)
  const amplitude=Math.min(1.08,lengths/(n*stride))
  // Heel strike, weight transfer, then push off the ball of the trailing foot.
  // Both boots touch the ground briefly. Angle and position match across steps.
  const heel=-.22*amplitude
  const push=u=>.54*amplitude*easeInOut((u-.76)/.62)
  const support=(first?0:heel*(1-easeInOut(f/.21)))+(last?0:push(f))
  const swing=push(1+f)*(first?easeInOut(f/.28):1)*(1-easeInOut((f-.31)/.39))+
    (last?0:heel*easeInOut((f-.59)/.35))
  const u=clamp((f-.135)/.865), pass=.5-.5*Math.cos(Math.PI*u)
  const lift=amplitude*Math.sin(Math.PI*u)**2*(13+4*Math.cos(Math.PI*u))
  const from=first?0:k-1, to=last?n:k+1
  const sign=(k+passed+p.index)%2?1:-1
  const width=i=>{
    const rest=(!passed&&i===0)||(!through&&i===end)
    const lane=dir==='side'?(rest?16:0):rest?33:dir==='toward'||dir==='away'?18:25
    return lane*height(y0+dy*i/n)/h
  }
  const foot=(at,lane,lift,pitch)=>{
    const forward=(at-travel)*step
    const cross=(lateral(at)-offset)*590/h
    return {x:(forward*dx/distance+nx*cross)*flip+lane,y:forward*dy/distance+ny*cross,forward,lift,pitch}
  }
  const feet=[foot(k,sign*width(k),0,support),
    foot(from+(to-from)*pass,-sign*(width(from)*(1-pass)+width(to)*pass),lift,swing)]
  if(sign>0)feet.reverse()
  // Hips dip on loading, rise over the supporting leg and lead the shoulders.
  const angle=(q+passed+p.index)*Math.PI
  const sway=weight*Math.sin(angle+.14)
  const bounce=weight*(-2.8+amplitude**2*(4.8+5.5*Math.cos(2*angle-.54)+1.2*Math.sin(4*angle-.2)))
  const swingSize=weight*amplitude*(.9+.17*rand(p.index+7))
  const shoulder=-swingSize*Math.cos(angle-.065)
  const forearm=-swingSize*Math.cos(angle-.30)
  const lean=weight*(.045+.009*Math.cos(2*angle-.6)+.014*rand(p.index+2))
  return {p,x,y,h,dir,facing,flip,feet,bounce,sway,weight,shoulder,forearm,lean,turn,run,rise}
}

// Outlines follow the costume sheets in their original pixel coordinates.
// Rotate each limb at its own joint, keeping the painted seams and boots.
function piece(x,y,path){
  return {x,y,outline:new Path2D(path)}
}
function joint(c,img,part,x,y,angle=0,length=1){
  c.save()
  c.translate(x,y)
  c.rotate(angle)
  c.scale(1,length)
  c.translate(-part.x,-part.y)
  c.clip(part.outline)
  c.drawImage(img,0,0)
  c.restore()
}
const profileUniforms=[
  {
    chest:piece(194,185,'M156 7H248L228 125L218 144L225 179L163 193L166 126L178 84L178 52L158 36Z'),
    arm:piece(934,65,'M908 43Q950 23 953 68L945 136Q931 153 912 137Z'),
    sleeve:piece(929,131,'M912 123Q927 116 944 123L948 203L950 233L946 247L925 247L920 236L919 207Z'),
    thigh:piece(193,188,'M178 163L224 163L246 221L287 309L242 324L166 217Q146 191 178 163Z'),
    shin:piece(972,302,'M955 286L991 283L998 303L986 328L976 440L936 440L944 344L949 339L959 307Z'),
    foot:piece(624,435,'M598 418H646L695 446V481H599Z')
  },{
    chest:piece(194,185,'M156 8H246L225 122L230 179L160 192L169 142L178 92L180 58L156 34Z'),
    arm:piece(904,65,'M864 53Q897 20 926 61L912 140Q891 147 872 137L869 124Z'),
    sleeve:piece(893,133,'M872 122Q892 114 914 124L907 150L909 200L914 240L907 251L887 248L880 236L883 200Z'),
    thigh:piece(193,188,'M177 167L225 169L282 290L281 313L243 324L164 221Q146 190 177 167Z'),
    shin:piece(949,302,'M927 285L963 281L970 305L956 451H911L910 331Z'),
    foot:piece(615,442,'M588 423H635L690 449V488H589Z')
  }
]
// Rotate around the point touching the floor. Solve the two leg segments in
// the walking plane before projecting the bend into the camera's view.
function legPose(s,foot){
  const {run=1,rise=0}=s
  const a=foot.pitch, pivot=a>0?59:-18
  const roll=pivot*(1-Math.cos(a))+40*Math.sin(a)
  const ankle=40*Math.cos(a)+pivot*Math.sin(a)+foot.lift
  const forward=(foot.forward??foot.x)+roll, down=312-s.bounce-ankle
  const span=Math.hypot(forward,down)
  const slack=138**2-span**2/4
  const bend=(1-.84*s.turn)*Math.sqrt(45+(slack+Math.hypot(slack,150))*.5)/span
  return {ax:foot.x+roll*run,ay:foot.y-ankle+roll*rise,
    kneeX:bend*down*run,kneeY:bend*(down*rise-forward)}
}
function profileLeg(c,img,parts,s,near,hip,spread=3-22*s.turn){
  const foot=s.feet[near?1:0]
  const hx=(near?1:-1)*spread
  const {ax,ay,kneeX,kneeY}=legPose(s,foot)
  const kx=(hx+ax)/2+kneeX, ky=(hip+ay)/2+kneeY
  joint(c,img,parts.shin,kx,ky,Math.atan2(kx-ax,ay-ky)-.105,Math.hypot(kx-ax,ky-ay)/136)
  joint(c,img,parts.thigh,hx,hip,Math.atan2(hx-kx,ky-hip)+.50,Math.hypot(kx-hx,ky-hip)/131)
  joint(c,img,parts.foot,ax,ay,foot.pitch)
}
// The visible collar is the pivot for the shoulders. The lower sleeve rotates
// around the end of the upper sleeve, keeping the elbow bent even on the return.
function profileArm(c,s,img,parts,sign,hip,offset){
  const {lean,shoulder,forearm}=s
  const x=offset??(126*lean-sign*(8+10*shoulder+(sign>0?35:16)*s.turn))
  const y=hip-126+sign*2*shoulder
  const reach=sign===1?s.offer||0:0
  const upper=(.135+sign*.30*shoulder)*(1-reach)-.44*reach
  const lower=(-.15+sign*.365*forearm)*(1-reach)-1.43*reach
  const length=s.p.vest?69:66
  joint(c,img,parts.arm,x,y,upper-(s.p.vest?.16:.078))
  const elbowX=x-length*Math.sin(upper),elbowY=y+length*Math.cos(upper)
  const angle=lower+(s.p.vest?.014:.072)
  if(sign===1&&s.offer!==undefined){
    s.palm={x:s.x+s.flip*(elbowX-102*Math.sin(lower))*s.h/590,
      y:s.y+(elbowY+102*Math.cos(lower))*s.h/590,elbowX,elbowY,angle}
  }
  if(s.report&&sign===1){
    c.save()
    c.translate(elbowX,elbowY)
    c.rotate(angle)
    accessory(c,8,7,119,121,.15)
    c.restore()
  }
  joint(c,img,parts.sleeve,elbowX,elbowY,angle)
}
function profileWalk(c,s){
  const {p,lean,bounce}=s
  const parts=profileUniforms[p.vest], img=images[(p.vest?'vest':'walk')+'-side']
  const hip=-312+bounce
  profileLeg(c,img,parts,s,false,hip)
  profileArm(c,s,img,parts,-1,hip)
  // A narrow back seam covers the area hidden behind the sleeve in the cel.
  c.save()
  c.translate(0,hip)
  c.rotate(lean)
  const seam=new Path2D('M-20 -27L-33 -48L-39 -104Q-41 -144 -12 -154L9 -96L-4 -34Z')
  c.fillStyle=p.vest?'#251f20':'#73442b'
  c.strokeStyle='#2d2019'
  c.lineWidth=2
  c.fill(seam);c.stroke(seam)
  c.restore()
  joint(c,img,parts.chest,0,hip,lean,1.04)
  profileLeg(c,img,parts,s,true,hip)
  profileArm(c,s,img,parts,1,hip)
}

// The front and rear three-quarter cels share the same collar and belt pivots.
// Source rectangles exclude the transparent gutters between costumes.
const jacketRects=[[145,16,404,536],[733,17,385,536],[153,647,395,569],[737,647,362,569]]
function diagonalWalk(c,s,t){
  const {p,x,y,h,flip,bounce,lean,weight,shoulder,sway}=s
  const back=s.facing==='away'
  const parts=profileUniforms[p.vest],img=images[(p.vest?'vest':'walk')+'-side']
  const hip=-312+bounce, near=back?1:-1
  const tilt=lean*.73+sway*.013, neck=tilt*157
  const arm=side=>profileArm(c,s,img,parts,side,hip,side*(45-6*shoulder)+neck)
  c.save()
  c.translate(x,y);c.scale(flip*h/590,h/590)
  const cloak=!p.vest&&p.room<=3&&p.id!=='onyankopon'
  if(!back&&cloak)cell(c,'mantle',0,-233+neck,-586+bounce,281,400)
  profileLeg(c,img,parts,s,!back,hip,18)
  arm(-near)
  disc(c,0,hip-2,47,28,p.vest?'#39302d':'#cbb69c')
  profileLeg(c,img,parts,s,back,hip,18)
  c.save()
  c.translate(0,hip+9);c.rotate(tilt)
  const box=jacketRects[p.vest*2+Number(back)]
  c.drawImage(images['trio-jackets'],...box,-68,-190,136,195)
  c.restore()
  arm(near)
  if(back&&cloak){
    c.save()
    c.translate(neck,bounce-454)
    c.rotate(.10*weight+.029*s.forearm)
    cell(c,'mantle',4,-182,-99,284,396)
    c.restore()
  }
  c.save()
  c.translate(neck,bounce*.78)
  if(p.id==='mikasa')ribbon(c,t,.7*weight)
  c.translate(0,-478);c.rotate(tilt*.52+.015*s.forearm)
  if(!p.sheet&&p.column){
    const column=p.column-1,offset=[-3,0,6][column]
    c.drawImage(images['trio-heads'],column*512,back?512:0,512,503,offset-65,-118,137,135)
  }else{
    // The last sheet holds three couriers and the commander's fourth column.
    const atlas=images['angle-'+(p.sheet||7)], col=p.sheet?p.column:3
    const size=atlas.height/2, x=col*size, y=back?size:0
    const width=p.id==='kenny'?142:130
    c.drawImage(atlas,x+2,y+2,size-4,size-4,-width/2,-117,width,130)
  }
  c.restore()
  c.restore()
}

// Front and rear use the straight stride of each uniform for both sides.
// The far leg is foreshortened as the knee rises toward the camera.
function depthUniform(x,back){
  const at=(dx,y,path)=>piece(x+dx,y,path)
  return {
    chest:at(0,190,`M${x-67} 4h134v37l-23 61 11 108h-110l11-108-23-61Z`),
    arm:at(-58,60,`M${x-113} 85l60-50 9 60-12 55h-49Z`),
    sleeve:at(-79,139,`M${x-109} 127h49l-2 48 2 95h-53Z`),
    thigh:at(-26,195,`M${x-56} 178h56v129l-6 13h-49Z`),
    boot:at(-26,307,`M${x-55} 298h50v108l${back?8:6} 42v59h-58Z`),
    back
  }
}
const depthUniforms={
  'walk-in':depthUniform(962,false),'walk-out':depthUniform(960,true),
  'vest-in':depthUniform(938,false),'vest-out':depthUniform(931,true)
}
function depthWalk(c,s){
  const {p,facing,feet,bounce,sway}=s
  const key=(p.vest?'vest':'walk')+'-'+facing
  const parts=depthUniforms[key],img=images[key]
  const pelvis=-303+bounce, shift=-10*sway
  for(const sign of [-1,1]){
    const foot=feet[sign===1?1:0]
    const {ax,ay,kneeX,kneeY}=legPose(s,foot)
    c.save()
    c.scale(-sign,1)
    const start=-26-shift*sign, finish=-foot.x*sign
    const knee=(start-ax*sign)/2-kneeX*sign
    const top=pelvis+5
    const middle=(top+ay)/2-13+kneeY
    const bottom=foot.y-foot.lift
    joint(c,img,parts.boot,knee,middle,Math.atan2(knee-finish,bottom-middle),
      Math.hypot(knee-finish,bottom-middle)/(parts.back?183:192))
    joint(c,img,parts.thigh,start,top,Math.atan2(start-knee,middle-top),
      Math.hypot(start-knee,middle-top)/112)
    const reach=sign*s.forearm*(parts.back?-1:1)
    const upper=-.042-.024*reach
    const x=-56-shift*sign, y=pelvis-130+sign*3*sway
    joint(c,img,parts.arm,x,y,upper)
    const elbowX=x-21*Math.cos(upper)-79*Math.sin(upper)
    const elbowY=y-21*Math.sin(upper)+79*Math.cos(upper)
    const bend=Math.max(0,-reach)
    joint(c,img,parts.sleeve,elbowX,elbowY,upper-.29*bend,1-.17*bend)
    c.restore()
  }
  joint(c,img,parts.chest,shift,pelvis,.029*sway)
}
