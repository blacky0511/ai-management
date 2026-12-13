// Exercise the actual two pure stages (assignment projection and motion) offline.
const fs=require('node:fs')
const path=require('node:path')
const vm=require('node:vm')
const test=require('node:test')
const assert=require('node:assert/strict')
const scope=vm.createContext({window:{}})
for(const script of ['../village-life/people.js','../village-life/drawing.js','../village-life/duty.js',
  '../../assets/raid-roster.js','../../assets/raid-painter.js','../../assets/live-hunt.js']){
  vm.runInContext(fs.readFileSync(path.resolve(__dirname,script),'utf8'),scope,{filename:script})
}
const {makeRaid,raidExample,people,flightPosition}=vm.runInContext('({makeRaid,raidExample,people,flightPosition})',scope)
const job=(id,employeeId,extra={})=>({id,employeeId,taskState:'active',runState:'running',...extra})
const initial=job('a','mikasa')
const ids=r=>Array.from(r.scene.members.filter(m=>m.left==null),m=>m.p.id)
const count=(r,t,jobs,acked)=>{r.sync(people,jobs,acked,t);r.advance(t);return ids(r)}
test('Only real assignees. The commander never joins as an employee',()=>{
  const r=makeRaid()
  assert.deepEqual(count(r,0,[
    job('owner','elvin'),job('master','hange',{isMaster:true}),job('draft','jean',{pending:true}),
    job('queued','levi',{runState:'queued'}),job('prep','armin',{activeStage:'prepare'}),
    job('old','levi',{runState:'ready_for_human_merge'}),job('offline','unknown'),
    job('fake','levi',{demo:true}),initial
  ]),['mikasa'])
})
test('Shared target, one body per person, independent reviewer joins and leaves, no animation reset',()=>{
  const r=makeRaid()
  count(r,0,[initial])
  const work=[initial,job('b','hange',{activeReviewerId:'levi'}),job('c','mikasa')]
  assert.deepEqual(count(r,4,work),['mikasa','hange','levi'])
  assert.equal(r.scene.members[0].jobs.length,2)
  assert.equal(r.scene.members[0].entered,0)
  assert.deepEqual(count(r,5,[work[2],{...work[1],activeReviewerId:''},initial]),['mikasa','hange'])
  assert.equal(r.scene.members[0].slot,0)
  assert.equal(r.scene.members[0].entered,0)
  assert.equal(r.scene.win,null)
})
test('A pending approval cannot win. Final success only after the last real assignment',()=>{
  const r=makeRaid()
  count(r,0,[initial,job('b','levi')])
  const ended=job('b','levi',{runState:'merged'})
  count(r,1,[ended,job('a','mikasa',{taskState:'completed',runState:'ready_for_human_merge'})])
  assert.equal(r.scene.win,null)
  assert.equal(r.scene.members[0].kind,'ready')
  count(r,2,[ended,job('a','mikasa',{runState:'merged'})])
  assert.equal(r.scene.win,2)
  r.advance(6)
  assert.equal(r.scene.win,null)
  assert.equal(r.scene.enemy,'beast')
  count(r,7,[ended])
  assert.equal(r.scene.win,null)
})
test('No false completion on cancelled, failed, disconnected, missing or mixed work',()=>{
  for(const reason of [{cancelled:true},{superseded:true},{runState:'blocked'},{taskState:'failed'},
    {runState:'rejected'},{runState:'reverted'},null]){
    const r=makeRaid()
    count(r,0,[initial,job('b','hange')])
    count(r,1,[job('b','hange'),...(reason?[{...initial,...reason}]:[])])
    count(r,2,[job('b','hange',{taskState:'completed',runState:'merged'})])
    assert.equal(r.scene.win,null)
  }
  const r=makeRaid()
  count(r,0,[initial]);count(r,1,null)
  assert.equal(r.scene.offline,true)
  count(r,2,[{...initial,runState:'merged'}])
  assert.equal(r.scene.win,null)
})
test('All 30 employees distinct with finite positions for each sampled pose',()=>{
  const r=makeRaid()
  const all=people.map(p=>job(p.id,p.id))
  assert.equal(new Set(count(r,0,all)).size,30)
  for(let f=0;f<480;f++){
    for(const m of r.scene.members){
      const {x,y,a,sc,id}=flightPosition(m,f/24,.33)
      assert.ok([x,y,a,sc].every(Number.isFinite)&&id>=0&&id<=8)
    }
  }
})
test('Both encounters in practice use the same reconciliation and only change enemies on victory',()=>{
  const r=makeRaid(),wins=new Set()
  let max=0
  for(let f=0;f<864;f++){
    max=Math.max(max,count(r,f/24,raidExample(f/24)).length)
    if(r.scene.win!==null)wins.add(r.scene.enemy)
  }
  assert.equal(max,5)
  assert.deepEqual([...wins],['armor','beast'])
})

const {arts,opponents,foeOrder,foeMotion,signaturePose,exhibitionLength,runExhibition,moveTime,raidFiles}=
  vm.runInContext('({arts,opponents,foeOrder,foeMotion,signaturePose,exhibitionLength,runExhibition,moveTime,raidFiles})',scope)
test('All opponents have complete sheets, distinct contact rhythms and their own motion',()=>{
  assert.equal(foeOrder.length,14)
  const rhythms=new Set(),moves=new Set()
  for(const key of foeOrder){
    const [,,period,lead]=opponents[key]
    rhythms.add(period+'-'+lead)
    const steps=[]
    for(let f=0;f<period*60;f++){
      const m=foeMotion(key,f/60,true)
      assert.ok(Object.values(m).every(Number.isFinite))
      assert.ok(Number.isInteger(m.frame)&&m.frame>=0&&m.frame<(['armor','beast'].includes(key)?12:6))
      steps.push(m.frame)
    }
    assert.ok(new Set(steps).size>=5)
    moves.add(steps.join(','))
  }
  assert.equal(rhythms.size,14)
  assert.equal(moves.size,14)
  for(const key of raidFiles){
    const buf=fs.readFileSync(path.resolve(__dirname,'../../assets/sprites/hunt',key+'.webp'))
    assert.equal(buf.toString('ascii',8,12),'WEBP')
  }
})
test('Each employee has a different named flight path with continuous entry and exit',()=>{
  const employees=people.filter(p=>p.id!=='elvin')
  assert.deepEqual(Object.keys(arts).sort(),Array.from(employees,p=>p.id).sort())
  const paths=new Set(),names=new Set()
  for(const p of employees){
    const m={p,slot:0,entered:-2,left:null,kind:'work'}
    const points=[]
    for(let f=0;f<=108;f++){
      const t=f*moveTime/108
      const normal=flightPosition(m,t,1)
      const s=signaturePose(normal,t,{id:p.id,at:0})
      if(!f||f===108)assert.equal(s,normal)
      assert.ok([s.x,s.y,s.sc,s.a].every(Number.isFinite))
      points.push(Math.round(s.x)+','+Math.round(s.y))
    }
    paths.add(points.join(' '));names.add(arts[p.id][0])
  }
  assert.equal(names.size,30);assert.equal(paths.size,30)
})
test('No simultaneous or ghost special, even with duplicate jobs and polling',()=>{
  const r=makeRaid(),team=people.map(p=>job(p.id,p.id))
  const used=new Set()
  for(let i=0;i<940;i++){
    const time=i/10
    if(i%30===0)r.sync(people,[...team,initial],null,time)
    r.advance(time)
    if(r.scene.special)used.add(r.scene.special.id)
  }
  assert.equal(used.size,30);assert.ok(!used.has('elvin'))
  count(r,95,[]);assert.equal(r.scene.special,null)
  const still=makeRaid(true)
  count(still,0,[initial]);still.advance(3)
  assert.equal(still.scene.special,null)
})
test('Two minute performance covers every opponent and every employee exactly once',()=>{
  const r=makeRaid(),seen=[],skills=[],foes=[]
  for(let frame=0;frame<exhibitionLength*24;frame++){
    const time=frame/24
    runExhibition(r,time)
    const {special,enemy}=r.scene
    if(foes.at(-1)!==enemy)foes.push(enemy)
    if(special){
      assert.ok(ids(r).includes(special.id))
      if(skills.at(-1)!==special.id)skills.push(special.id)
    }
    if(r.scene.win!=null&&seen.at(-1)!==enemy)seen.push(enemy)
  }
  assert.equal(exhibitionLength,120)
  assert.deepEqual(foes,Array.from(foeOrder))
  assert.deepEqual(seen,foes)
  assert.deepEqual(skills.sort(),Object.keys(arts).sort())
})
