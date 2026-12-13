// Shared choreography for the live battlefield and its offline performance.
// Distances are in stage units. The same velocity drives banking and the wake.
const arts={
  levi:      ['백야 나선','#a8fbff','spiral', (u,x,q)=>[x*523+133*Math.sin(q*3),-x*68+155*Math.cos(q*3)]],
  mikasa:    ['홍련 교차','#ff6a68','cross',  (u,x,q)=>[488*Math.sin(q),228*Math.sin(2*q)]],
  hange:     ['궤도 해석','#65ecd1','trace',  (u,x,q)=>[x*485,195*Math.cos(q)*(1-Math.exp(-x*x*18))]],
  eren:      ['진격의 불꽃','#ff9248','flare',(u,x)=>[498*x*x*x,237*x]],
  armin:     ['별자리 작전','#7dc5ff','chart',(u,x,q)=>[453*x,184*Math.sin(q*2.5)]],
  sasha:     ['숲의 메아리','#c5ed79','leaf', (u,x,q)=>[-471*x,182*Math.sin(q*1.5)-45*x]],
  jean:      ['선두 돌파','#ffc56d','gust',   (u,x)=>[535*x,233*x*Math.abs(x)]],
  connie:    ['공중제비','#ffee86','spiral',  (u,x,q)=>[-545*x+115*Math.sin(q*2),-112-104*Math.cos(q*2)]],
  reiner:    ['강철 방벽','#ffcf84','shield', (u,x)=>[444*x,217*(1-Math.exp(-x*x*21))]],
  bertholdt: ['증기의 장막','#f1cbb3','cloud',(u,x,q)=>[404*x,-210*Math.sin(q/2)]],
  annie:     ['빙결 반월','#a6dcff','crystal',(u,x,q)=>[396*Math.sin(.72*q),210*Math.cos(.72*q)-107]],
  pieck:     ['긴 그림자','#dcafff','echo',   (u,x,q)=>[512*x,138-198*Math.exp(-x*x*17)+37*Math.sin(q*3)]],
  falco:     ['새벽의 날개','#fff4cd','wing', (u,x,q)=>[-420*x,200*Math.cos(q*1.3)-36]],
  historia:  ['왕관의 빛','#ffe595','crown',  (u,x,q)=>[433*x,120*Math.cos(3*q)-101*Math.cos(q)]],
  ymir:      ['초승달 반격','#db9cff','crescent',(u,x,q)=>[-410*Math.sin(.9*q),231*Math.cos(.9*q)-40]],
  zeke:      ['포물선 예측','#edb170','chart',(u,x)=>[-518*x,303*x*x-102]],
  porco:     ['황금 송곳니','#ffc862','fang', (u,x,q)=>[415*x,134*Math.abs(Math.sin(q*2.5))-73-96*x]],
  kenny:     ['황혼의 속임수','#cbabff','echo',(u,x,q)=>[442*x-190*Math.sin(q*1.75),-132*Math.sin(q)]],
  petra:     ['꽃비 연무','#ffabbe','petal',  (u,x,q)=>[456*x+104*Math.sin(2*q),177*Math.sin(3*q)]],
  oluo:      ['허풍쟁이의 묘기','#f0dd9b','crescent',(u,x,q)=>[361*Math.sin(q*1.4),-225*x]],
  eld:       ['빈틈 없는 포위','#9cf3e2','shield',(u,x,q)=>[403*Math.sin(q*1.1),-174*Math.sin(q*2.2)]],
  hitch:     ['소문의 파문','#ff9fde','wave', (u,x,q)=>[-472*x,187*Math.sin(q*3)*(1-u*.77)]],
  pixis:     ['성벽의 종소리','#ffc784','wave',(u,x,q)=>[-499*x,154*Math.cos(q*2)-72]],
  marlo:     ['흔들림 없는 선','#b2daf9','trace',(u,x)=>[128*x,264*x]],
  miche:     ['바람의 흔적','#89ecbc','leaf', (u,x,q)=>[534*x,-111*x+126*Math.sin(q*2)]],
  onyankopon:['비행운','#91d9ff','wing',     (u,x,q)=>[555*x,190*Math.sin(1.22*q)*Math.cos(.44*q)-62]],
  moblit:    ['두 겹의 수호','#81deef','shield',(u,x,q)=>[364*Math.sin(1.75*q),-158*Math.cos(1.75*q)+48]],
  nile:      ['질서의 회랑','#c2cfff','gust', (u,x)=>[-469*x,178*Math.tanh(5*x)]],
  yelena:    ['정적의 낙하','#ebe3ff','crystal',(u,x)=>[-238*x*x*x,253*Math.tanh(x*3)]],
  floch:     ['붉은 신호','#ff8051','flare', (u,x,q)=>[-473*x,-210*x+74*Math.sin(q*2)]]
}
// Distinct wind-up, contact, recovery and body mechanics for each opponent.
// Keys double as the filenames in the server's allowlist.
const opponents={
  armor:   ['갑옷 거인','철갑 돌진',5.7,1.94,1],
  beast:   ['짐승 거인','바위 소나기',6.1,2.1,-1],
  roar:    ['포효 거인','포효의 파동',5.3,1.6,1],
  grin:    ['미소 거인','헛동작 후 낚아채기',4.6,1.83,-1],
  laugh:   ['광소 거인','천둥 손뼉',4.9,1.65,1],
  drool:   ['침흘림 거인','두 주먹 내리치기',6.5,2.18,-1],
  lanky:   ['긴팔 거인','대각선 휩쓸기',5,1.79,1],
  blond:   ['금발 거인','어깨 돌파',4.1,1.46,-1],
  tongue:  ['긴혀 거인','턱 덮치기',4.55,1.71,1],
  fang:    ['송곳니 거인','좌우 연격',4.25,1.49,-1],
  gaunt:   ['긴턱 거인','솟구치는 손',5.4,1.88,1],
  sour:    ['비웃음 거인','양팔 밀어내기',5.05,1.76,-1],
  stare:   ['응시 거인','시선 추적',5.9,2.14,1],
  gaptooth:['이 빠진 거인','엇박자 삼연격',5.5,1.53,-1]
}
const foeOrder=Object.keys(opponents)
const raidNames=Object.fromEntries(foeOrder.map(k=>[k,opponents[k][0]]))
const districts={
  armor:'ward',beast:'grove',roar:'river',grin:'moonrise',laugh:'bridge',
  drool:'ward',lanky:'grove',blond:'river',tongue:'moonrise',fang:'bridge',
  gaunt:'grove',sour:'river',stare:'moonrise',gaptooth:'ward'
}
const districtNames={ward:'성벽 지구',grove:'거대수의 숲',river:'강변 지구',bridge:'운하',moonrise:'달밤의 성벽'}
const raidFiles=['mantles','armor-motion','beast-motion','roofs','ferns',
  ...new Set(Object.values(districts)),...foeOrder]
const nextOpponent=key=>foeOrder[(foeOrder.indexOf(key)+1)%foeOrder.length]
const relay=[
  ['levi','mikasa','hange'],['zeke','sasha'],['eren','armin'],['kenny','hitch'],
  ['connie','oluo'],['reiner','bertholdt'],['miche','pieck'],['annie','jean'],
  ['ymir','historia'],['porco','falco'],['yelena','marlo'],['pixis','nile'],
  ['eld','moblit'],['floch','onyankopon','petra']
]

const moveTime=2.25
const exhibitionLength=120
function exhibitionAt(time){
  let start=0
  for(const [i,team] of relay.entries()){
    const win=moveTime*(1+team.length)
    const last=i===relay.length-1
    const duration=last?exhibitionLength-start:win+1.25
    if(time<start+duration||last)return {i,key:foeOrder[i],team,t:time-start,start,win,duration}
    start+=duration
  }
}
// A standalone performance owns no task IDs on the real board. Never pass a
// sample to the worker, task store or live list, even between scene changes.
function runExhibition(raid,time){
  const scene=raid.scene,cut=exhibitionAt(time)
  if(scene.cut?.i!==cut.i){
    scene.members=[];scene.tasks.clear();scene.win=null
    scene.enemy=cut.key;scene.origin=cut.start
  }
  const {team,t,win,start}=cut
  const done=t>=win
  const jobs=team.map(employeeId=>({
    id:'relay-'+employeeId,employeeId,title:arts[employeeId][0],
    runState:done?'merged':'running',taskState:done?'completed':'active'
  }))
  raid.sync(people,jobs,null,time,scene.reduced)
  scene.cut=cut
  const slot=Math.floor(t/moveTime)-1
  scene.special=!done&&slot>=0?{id:team[slot],at:start+(slot+1)*moveTime}:null
  if(done)scene.win=start+win
  scene.members=scene.members.filter(m=>m.left==null||time-m.left<1.05)
}
function chooseMove(scene,time){
  const ready=m=>m.left==null&&m.kind!=='ready'&&m.kind!=='review'&&arts[m.p.id]
  if(scene.win!=null||scene.offline||scene.reduced){
    scene.special=null
    return
  }
  if(scene.special){
    if(time-scene.special.at<moveTime&&scene.members.some(m=>ready(m)&&m.p.id===scene.special.id))return
    scene.special=null
  }
  if(time<scene.origin+moveTime||time<scene.next)return
  // Oldest use takes precedence. Slot numbers never change on a poll.
  let first
  for(const m of scene.members){
    if(!ready(m)||time<m.entered+1.1||time<(m.performed??-11)+9)continue
    if(!first||(m.performed??-1)<(first.performed??-1))first=m
  }
  if(!first)return
  first.performed=time
  scene.special={id:first.p.id,at:time}
  scene.next=time+moveTime+.55
}
// Each motion has a preparation, one or more impacts, and a recovery.
// The same contact clock drives the pose, camera, debris and the scouts' evasion.
function foeMotion(key,elapsed,playing){
  const [,,period,lead,look]=opponents[key]
  const beat=playing?Math.max(0,elapsed)%period:0
  const since=beat-lead
  const {sin,cos,exp,PI}=Math
  const ease=(at,length)=>easeInOut((since-at)/length)
  const wind=ease(-lead*.82,lead*.67)*(1-ease(-.11,.29))
  const sweep=ease(-.16,.3)*(1-ease(.32,1.01))
  const wave=sin(beat*PI*2/period)
  const rise=sin(clamp((since+.31)/1.38)*PI)
  let x=38*wave,y=0,r=.017*wave,z=0,hit=since
  let frame=beat<lead*.32?0:since<-.48?1:since<-.05?2:since<.28?3:since<1.15?4:0
  switch(key){
    case 'armor':
      x+=75*wind-153*sweep;z=.14*wind+.26*sweep;r-=.13*wind
      frame=beat<.5?0:beat<.81?6:beat<1.14?1:beat<1.4?7:since<-.14?2:since<0?8:
        since<.28?3:since<.52?9:since<1?4:since<1.38?11:since<2?0:since<2.5?10:0
      break
    case 'beast':
      x-=102*wind-114*sweep;y=66*wind-40*sweep;r=.13*wind-.08*rise
      frame=beat<.5?0:beat<.94?10:since<-.8?1:since<-.53?6:since<-.16?2:
        since<.06?7:since<.35?8:since<.74?3:since<1?9:since<1.42?4:since<1.8?11:0
      break
    case 'roar':
      y=65-83*wind-42*sweep;z=-.12*wind+.25*rise
      if(since>.18&&since<1.37)frame=4
      break
    case 'grin':
      x+=wind*145*sin(beat*4.5)-184*sweep;r+=.13*wind-.12*rise;z=.17*sweep
      if(since>.85&&since<1.68)frame=5
      break
    case 'laugh':
      x+=83*sin(beat*6)*wind;y=31*sin(beat*11)*wind;r+=.18*sin(beat*6)*wind
      z=.13*rise
      if(since>-.76&&since<-.45)frame=2
      if(since>=-.45&&since<-.13)frame=1
      break
    case 'drool':
      y=124*sweep-45*wind;z=.18*wind+.14*sweep
      if(since>.15&&since<1.64)frame=4
      break
    case 'lanky':
      x+=-162*wind+189*rise;y=66-115*wind;r+=-.12*wind+.21*rise;z=-.12*wind
      break
    case 'blond':
      x+=108*wind-227*sweep;y=18+55*sweep;r=.12*wind-.08*sweep;z=.29*rise
      break
    case 'tongue':
      x+=108*wave;y=-33*wind+102*rise;z=-.13*wind+.36*sweep;r=.15*wave-.13*rise
      break
    case 'fang':
      if(since>=.33)hit=since-.44
      x+=120*sin(beat*8)*(wind+sweep);r+=.19*sin(beat*7)*sweep;z=.19*sweep
      if(since>-.32&&since<1.03)frame=since<.1?2:since<.42?1:since<.7?3:4
      break
    case 'gaunt':
      y=165*wind-58*rise;z=.06*wind+.11*sweep
      if(since>=-.28&&since<.04)frame=2
      break
    case 'sour':
      x+=-75*wind+92*sweep;y=-66*wind+34*sweep;z=-.16*wind+.13*rise
      if(since>.66&&since<1.54)frame=4
      break
    case 'stare':
      x+=178*wind*sin(beat*3.28)-84*sweep;z=.2*sweep;r=.09*wind*cos(beat*7)
      if(beat<1.03)frame=0
      break
    case 'gaptooth':
      if(since>=.31)hit=since-.38
      if(since>=.96)hit=since-1.06
      if(since>-.38&&since<1.82)frame=since<.28?2:since<.81?3:since<1?1:4
      x+=113*sin(beat*6.5)*(wind+rise);z=.17*rise+.14*ease(.9,.2)*(1-ease(1.46,.4))
      break
  }
  const punch=hit>0?exp(-hit*4.5):0
  return {frame,look,x:x*look,y,r:r*look,z,wind,hit,punch,since,beat}
}
