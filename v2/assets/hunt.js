'use strict'
// Read-only companion to the stage. Reuse the village's duty projection and
// the host's task snapshots. The movie is requested only after explicit play.
window.openGiantHunt=function({jobs,acked,name,load,reduced,sound,onClose}){
  const dialog=document.createElement('dialog')
  dialog.className='st-hunt'
  dialog.setAttribute('aria-labelledby','hunt-title')
  dialog.innerHTML=`
    <header>
      <img src="/crest.svg" alt="">
      <div><small>거인 사냥　/　제 1 화</small><h2 id="hunt-title">세 번째 종</h2></div>
      <button type="button" class="hunt-x" aria-label="상영 닫기" autofocus>×</button>
    </header>
    <video playsinline controls preload="metadata" poster="/sprites/third-bell.webp"
      aria-label="미카사의 수로 방어 작전. 대사는 영상에 한글로 표시됩니다."></video>
    <footer>
      <div><b>미카사 출연</b><span role="status">영상 준비 중…</span></div>
      <select aria-label="전체 영상 또는 진행 중인 업무 따라보기"><option value="">전체 영상 · 36초</option></select>
    </footer>`
  const video=dialog.querySelector('video'),status=dialog.querySelector('[role=status]')
  const select=dialog.querySelector('select'),abort=new AbortController()
  const phases={
    work:[152,398],review:[398,522],done:[522,864]
  }
  let url,closed=false,selected='',phase='',lastMenu='',connected=true,failed=false,resume=false
  video.muted=!sound
  document.body.append(dialog)
  dialog.showModal()

  function close(){
    if(closed)return
    closed=true
    abort.abort()
    video.pause()
    video.removeAttribute('src')
    video.load()
    if(url)URL.revokeObjectURL(url)
    dialog.close()
    dialog.remove()
    onClose()
  }
  dialog.querySelector('.hunt-x').onclick=close
  dialog.onclose=close
  dialog.onclick=e=>{if(e.target===dialog)close()}

  function say(s){if(status.textContent!==s)status.textContent=s}
  function play(){
    if(!url||failed||closed||phase==='hold')return
    video.play().catch(err=>{
      if(!closed&&!failed&&err.name!=='AbortError')say('재생 버튼을 눌러 주세요.')
    })
  }
  function follow(next,message){
    if(failed)return
    if(url)say(message)
    if(phase===next)return
    phase=next
    if(next==='hold'){
      resume=!video.paused
      video.pause()
      video.controls=false
      return
    }
    video.controls=true
    if(video.readyState>=1)video.currentTime=(phases[next]?.[0]||0)/24
    if(resume)play()
    resume=false
  }
  function update(list,confirmed=acked){
    if(closed||failed)return
    acked=confirmed
    connected=!!list
    if(list)jobs=list
    const active=[]
    let current,kind
    for(const j of jobs){
      if(j.demo||j.pending||j.isMaster||!j.id)continue
      const duty=dutyPhase(j)
      const k=duty==='done'&&j.runState==='ready_for_human_merge'?'ready':duty
      if(k==='ready'&&acked?.has(j.id)&&selected!==j.id)continue
      if(selected===j.id){current=j;kind=k}
      if(['work','review','checking','merge','ready'].includes(k)||selected===j.id){
        active.push([j.id,(name(j.employeeId)||'대원')+' · '+j.title])
      }
    }
    if(selected&&!current)active.push([selected,'선택한 업무'])
    const key=JSON.stringify(active)
    if(lastMenu!==key){
      lastMenu=key
      select.replaceChildren(new Option('전체 영상 · 36초',''))
      if(active.length){
        const group=document.createElement('optgroup')
        group.label='업무 따라보기'
        for(const [id,label] of active)group.append(new Option(label,id))
        select.append(group)
      }
      select.value=selected
    }
    if(!selected){
      follow('',active.length?'진행 중인 업무를 선택해 따라볼 수 있어요.':'수로 방어 작전 · 전체 영상')
    }else if(!connected){
      follow('hold','연결 대기 · 상영 일시 정지')
    }else if(!current||!kind){
      follow('hold','업무 중단 또는 목록에서 제외됨 · 상영 정지')
    }else if(kind==='done'){
      follow('done','업무 완료 · 돌파와 귀환')
    }else if(kind==='work'){
      follow('work','작업 중 · 수로 추격')
    }else if(['review','checking','merge','ready'].includes(kind)){
      follow('review',dutyKinds[kind].label+' · 반격 준비')
    }else{
      follow('hold',(dutyKinds[kind]?.label||'상태 확인 중')+' · 상영 일시 정지')
    }
  }
  select.onchange=()=>{
    selected=select.value
    update(connected?jobs:null)
    play()
  }
  // Guard seeking as well as playback. Review and merge-pending are not wins.
  function guard(){
    const span=phases[phase]
    if(!span||phase==='done'||closed)return
    const f=video.currentTime*24
    if(f<span[0]-.1||f>=span[1]-1)video.currentTime=span[0]/24
  }
  video.onseeking=guard
  video.ontimeupdate=guard
  video.onplay=()=>{if(phase==='hold')video.pause();else guard()}
  video.onloadedmetadata=()=>{
    if(phases[phase])video.currentTime=phases[phase][0]/24
  }
  function failure(){
    if(closed)return
    failed=true
    select.disabled=true
    say('영상을 열지 못했어요. 연결을 확인한 뒤 다시 열어 주세요.')
  }
  video.onerror=failure
  update(jobs)
  load(abort.signal).then(blob=>{
    if(closed)return
    url=URL.createObjectURL(blob)
    video.src=url
    update(connected?jobs:null)
    if(!reduced)play()
  }).catch(failure)
  return {update,close}
}
