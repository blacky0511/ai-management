// Offline playback checks with synthetic jobs. No server, task creation or writes.
const path=require('node:path')
const fs=require('node:fs')
const {execFileSync}=require('node:child_process')
const driver=execFileSync('python',['-c','from pathlib import Path;import playwright;print(Path(playwright.__file__).parent / "driver" / "package")'],
  {encoding:'utf8',env:{...process.env,PYTHONIOENCODING:'utf8'}}).trim()
const {chromium}=require(driver)
const assets=path.resolve(__dirname,'../../assets')
async function test(){
  const browser=await chromium.launch({channel:'chrome',headless:true})
  try{
    const tab=await browser.newPage({offline:true})
    const errors=[]
    tab.on('pageerror',e=>errors.push(e))
    await tab.addScriptTag({path:path.join(__dirname,'../village-life/duty.js')})
    await tab.addScriptTag({path:path.join(assets,'hunt.js')})
    await tab.addStyleTag({path:path.join(assets,'styles.css')})
    await tab.evaluate(data=>{
      const movie=new Blob([Uint8Array.fromBase64(data)],{type:'video/mp4'})
      const job={id:'a',title:'<b>원문</b>',employeeId:'worker',runState:'running'}
      const jobs=[job,{...job,id:'other'},{...job,id:'demo',demo:true},{...job,id:'master',isMaster:true},
        {...job,id:'finished',runState:'merged'},{...job,id:'seen',runState:'ready_for_human_merge'}]
      const args={jobs,acked:new Set(['seen']),name:()=> '담당자',load:async()=>movie,
        reduced:true,sound:false,onClose:()=>{window.closedPlayer=true}}
      const player=window.openGiantHunt(args)
      const select=document.querySelector('.st-hunt select')
      const status=document.querySelector('.st-hunt [role=status]')
      const video=document.querySelector('video')
      function check(valid,why){if(!valid)throw new Error(why)}
      const near=f=>Math.abs(video.currentTime*24-f)<1.1
      const update=patch=>player.update([{...job,...patch},{...job,id:'other',runState:'merged'}])
      const choose=id=>{select.value=id;select.dispatchEvent(new Event('change'))}
      Object.assign(window,{player,args,select,statusLabel:status,video,check,near,update,choose})
    },fs.readFileSync(path.join(assets,'third-bell.mp4')).toString('base64'))
    await tab.waitForFunction(()=>video.readyState>0)
    await tab.evaluate(()=>{
      check(video.paused&&video.muted&&Math.abs(video.duration-36)<.05,'reduced motion or audio')
      check(select.options.length===3&&select.options[1].text.includes('<b>원문</b>'),'task list or title')
      choose('a')
      check(near(152),'work entry')
    })
    await tab.waitForFunction(()=>video.currentTime>6.45)
    await tab.evaluate(()=>{video.currentTime=29})
    await tab.waitForFunction(()=>video.currentTime<16.5)
    await tab.evaluate(()=>{
      update({activeReviewerId:'reader'})
      check(near(398)&&statusLabel.textContent.includes('검수 중'),'checking')
      update({runState:'ready_for_human_merge',taskState:'completed'})
      check(statusLabel.textContent.includes('합병 대기'),'pending merge')
      video.currentTime=34
    })
    await tab.waitForFunction(()=>video.currentTime>=16.5&&video.currentTime<21.75)
    await tab.evaluate(()=>{
      player.update(null)
      check(video.paused&&!video.controls,'disconnect')
      update({runState:'review_pending'})
    })
    await tab.waitForFunction(()=>!video.paused&&video.currentTime>16.65)
    await tab.evaluate(()=>{
      for(const reason of [{runState:'rejected'},{runState:'blocked'},{taskState:'failed'},
        {cancelled:true},{superseded:true},{autoStop:{}},{runState:'queued'},{runState:'reverted'}]){
        update(reason)
        check(video.paused&&!video.controls,'unexpected ending '+JSON.stringify(reason))
        update({runState:'running'})
      }
      player.update([])
      check(video.paused&&!video.controls,'lost job')
      update({runState:'merged'})
      check(near(522)&&video.controls&&statusLabel.textContent.includes('완료'),'success')
      choose('')
      check(near(0),'standalone replay')
    })
    for(const [width,height] of [[390,844],[844,390],[1366,768],[1920,1080]]){
      await tab.setViewportSize({width,height})
      await tab.evaluate(()=>{
        const d=document.querySelector('dialog')
        check(d.scrollWidth<=d.clientWidth+1&&video.clientWidth<=innerWidth,'overflow')
        check(d.querySelector('.hunt-x').getBoundingClientRect().top>=0,'close control')
      })
    }
    await tab.keyboard.press('Escape')
    await tab.waitForFunction(()=>window.closedPlayer)
    await tab.evaluate(async()=>{
      check(!document.querySelector('dialog')&&!video.hasAttribute('src'),'close')
      const broken=openGiantHunt({...args,load:async()=>{throw Error('offline')}})
      await new Promise(resolve=>setTimeout(resolve,20))
      check(document.querySelector('.st-hunt select').disabled,'load error')
      broken.close()
      let aborted=false
      const late=openGiantHunt({...args,load:signal=>new Promise(()=>signal.onabort=()=>{aborted=true})})
      late.close()
      check(aborted&&!document.querySelector('dialog'),'fetch cleanup')
    })
    if(errors.length)throw errors[0]
    console.log('PASS: playback, task boundaries, suspension, recovery, completion, layouts and cleanup')
  }finally{await browser.close()}
}
test().catch(e=>{console.error(e);process.exitCode=1})
