"""Real browser/HTTP/SQLite acceptance. Foreground only; closes own browser/server."""
import json
import os
import time
import uuid
from pathlib import Path
from playwright.sync_api import sync_playwright, expect
from engine import Engine, ROOT
from harness import Harness
from ownership import process_created
from fixtures import seed


def check_rosters(browser,directory):
    engine=Engine(directory/'roster.sqlite3',fixture=True)
    seed(engine)
    with engine.tx() as db:
        for uid,name,role in [('q-worker','다른 건물 전용 직원','worker'),('q-reviewer','다른 건물 검수자','reviewer'),('q-receiver','다른 건물 수신자','receiver')]:
            db.execute('INSERT INTO users VALUES(?,?,?)',(uid,name,role))
            db.execute("INSERT INTO scopes VALUES(?,'selfpost-py',1,1,'docs/')",(uid,))
    checks=[]
    with Harness(engine,'FUN-R1-S2-roster-browser') as h:
        url=h.url()
        cards={}
        for project in ['ai-management','selfpost-py']:
            code,data=h.call('tasks',{'projectId':project,'clientRequestId':'roster-'+project,'text':'가상 명부 대조'})
            assert code==200
            cards[project]=data['task']['id']
        expected=h.call('state')[1]['peopleByProject']
        for width in [360,768]:
            context=browser.new_context(viewport={'width':width,'height':1000})
            context.route('**/*',lambda route:route.continue_() if route.request.url.startswith(url+'/') else route.abort())
            try:
                page=context.new_page()
                page.goto(url,wait_until='networkidle')
                expect(page.locator('#connection')).to_contain_text('격리 시험')
                page.locator('#people .person').filter(has_text='리바이').click()
                page.locator('[data-view=board]').click()
                for project in ['ai-management','selfpost-py','ai-management']:
                    page.locator('#project').select_option(project)
                    people=expected[project]
                    assert page.locator('#people .person').count()==len(people)
                    shown=page.locator('#people').text_content()
                    assert all(p['name'] in shown for p in people)
                    if project=='selfpost-py':
                        assert '리바이' not in shown
                        assert '리바이' not in page.locator('#personDetail').text_content()
                    else:
                        assert '다른 건물' not in shown
                        assert '다른 프로젝트 가상 사용자' not in shown
                    options=page.locator('#receiver option').evaluate_all('(nodes)=>nodes.map(n=>n.value)')
                    assert set(options)=={p['id'] for p in people if p['canReceive']}
                    expect(page.locator('#taskDetail')).to_be_hidden()
                    page.locator('#tasks [data-task="'+cards[project]+'"]').click()
                    expect(page.locator('#taskDetail h2')).to_have_text(cards[project])
                    form=page.locator('#taskDetail details').filter(has=page.locator('summary',has_text='3팀장 검토 후 CTO 지정'))
                    for select in form.locator('select').all():
                        values=select.locator('option').evaluate_all('(nodes)=>nodes.map(n=>n.value)')
                        assert set(values)=={p['id'] for p in people if p['canReview']}
                    expect(page.locator('#taskDetail .warning')).to_contain_text('격리 시험 연결')
                    assert 'unknown' not in page.locator('#taskDetail .warning').inner_text()
                    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
                    checks.append({'width':width,'project':project,'people':len(people),'receiverAndReviewerScopes':True})
                page.screenshot(path=str(directory/f'roster-{width}.png'),full_page=True)
            finally:
                context.close()
    return checks


def run():
    directory=ROOT/'test-runs'/('browser-'+uuid.uuid4().hex[:10])
    engine=Engine(directory/'browser.sqlite3')
    result={'fixtureOnly':True,'realFoldDevice':False,'realEmployeeReceipt':False,'checks':[]}
    errors=[]
    with Harness(engine,'FUN-R1-browser') as h, sync_playwright() as pw:
        url=h.url()
        chrome=Path('C:/Program Files/Google/Chrome/Application/chrome.exe')
        browser=pw.chromium.launch(executable_path=str(chrome),headless=True,args=['--disable-background-networking','--disable-component-update','--disable-sync','--no-first-run','--disable-domain-reliability','--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1'])
        process_info=browser.new_browser_cdp_session().send('SystemInfo.getProcessInfo')['processInfo']
        browser_pid=next(int(x['id']) for x in process_info if x['type']=='browser')
        receipt={'pid':browser_pid,'processCreated':process_created(browser_pid),'project':'scout-office','marker':'FUN-R1-browser','port':h.server().server_port,'created':time.time(),'stopped':False}
        receipt_path=directory/'browser-owner.json'
        receipt_path.write_text(json.dumps(receipt,indent=2),encoding='utf-8')
        try:
            contexts=[browser.new_context(viewport={'width':width,'height':1000}) for width in [360,768]]
            for context in contexts:
                context.route('**/*',lambda route:route.continue_() if route.request.url.startswith(url+'/') else route.abort())
            pages=[c.new_page() for c in contexts]
            for page in pages:
                page.on('pageerror',lambda e:errors.append(str(e)))
                page.goto(url,wait_until='networkidle')
                expect(page.locator('#connection')).to_contain_text('로컬 연결')
                assert page.evaluate('document.documentElement.scrollWidth <= innerWidth'), 'horizontal overflow'
                assert page.locator('.map img').evaluate('(i)=>i.complete && i.naturalWidth>0')
            a,b=pages
            a.locator('#elvin').click()
            a.locator('#requestText').fill('브라우저 격리 fixture: 내부 문서 대조')
            a.locator('#instructions').fill('원문 보존, 다른 프로젝트 제외')
            a.locator('#saveDraft').click()
            expect(a.locator('#status')).to_contain_text('미전송 초안 저장')
            a.reload(wait_until='networkidle')
            a.locator('[data-view=notebook]').click()
            a.get_by_role('button',name='초안 복구 · 전송 안 함').click()
            expect(a.locator('#requestText')).to_have_value('브라우저 격리 fixture: 내부 문서 대조')
            expect(a.locator('#instructions')).to_have_value('원문 보존, 다른 프로젝트 제외')
            assert h.call('state')[1]['tasks']==[]
            result['checks'].append('draft reload/recover: zero tasks/outbox')
            a.locator('#submit').click()
            expect(a.locator('#taskDetail h2')).to_have_text(__import__('re').compile('FUN-'))
            tid=a.locator('#taskDetail h2').inner_text()
            b.locator('[data-view=board]').click()
            b.locator('#refresh').click()
            expect(b.locator('#tasks [data-task="'+tid+'"]')).to_be_visible()
            b.locator('#tasks [data-task="'+tid+'"]').click()
            expect(b.locator('#taskDetail h2')).to_have_text(tid)
            result['checks'].append('two isolated contexts share same server task id')
            a.locator('#taskDetail details').filter(has=a.locator('summary',has_text='새 수정버전 저장')).locator('summary').click()
            revision_box=a.locator('#taskDetail details').filter(has=a.locator('summary',has_text='새 수정버전 저장'))
            revision_box.locator('textarea').fill('브라우저 새 수정본 · r2')
            revision_box.get_by_role('button',name='새 수정버전 저장').click()
            expect(a.locator('#taskDetail .badge')).to_contain_text('r2')
            b.locator('#refresh').click()
            expect(b.locator('#taskDetail .badge')).to_contain_text('r2')
            result['checks'].append('revision 2 shared after refresh; original unchanged')
            opinion=a.locator('#taskDetail details').filter(has=a.locator('summary',has_text='대표 자유 의견 한 줄'))
            opinion.locator('summary').click();opinion.locator('textarea').fill('대표 의견 fixture 한 줄')
            opinion.get_by_role('button',name='대표 자유 의견 한 줄').click()
            expect(a.locator('#status')).to_contain_text('같은 업무번호에 의견 저장')
            a.locator('[data-view=village]').click()
            a.locator('#model').select_option('GPT-6.1 Sol')
            a.get_by_role('button',name='선택만 저장 · 적용 아님').click()
            expect(a.locator('#personDetail')).to_contain_text('미적용')
            b.reload(wait_until='networkidle');b.locator('[data-view=village]').click()
            expect(b.locator('#model')).to_have_value('GPT-6.1 Sol')
            expect(b.locator('#personDetail')).to_contain_text('미적용')
            result['checks'].append('person model selection shared, applied/response unknown')
            for width in [360,768,1280,320]:
                a.set_viewport_size({'width':width,'height':1000})
                a.locator('[data-view=village]').click()
                assert a.evaluate('document.documentElement.scrollWidth <= innerWidth'), f'overflow at {width}'
                a.screenshot(path=str(directory/f'village-{width}.png'),full_page=True)
                a.locator('[data-view=board]').click()
                a.locator('#refresh').click()
                expect(a.locator('#taskDetail .badge')).to_contain_text('r2')
                assert a.evaluate('document.documentElement.scrollWidth <= innerWidth'), f'board overflow {width}'
                a.screenshot(path=str(directory/f'board-{width}.png'),full_page=True)
                result['checks'].append(f'actual app resize {width}px: task/revision retained, no horizontal overflow')
            a.locator('[data-view=notebook]').click();a.locator('#noteText').fill('독립 수첩 fixture')
            a.locator('#saveNote').click();expect(a.locator('#status')).to_contain_text('수첩 저장')
            a.locator('[data-view=admin]').click();a.locator('#health').click()
            expect(a.locator('#adminResult')).to_contain_text('"ok": true')
            a.locator('#report').click();expect(a.locator('#adminResult')).to_contain_text('"sent": false')
            a.locator('#backup').click();expect(a.locator('#adminResult')).to_contain_text('sha256')
            a.locator('#claim').click();expect(a.locator('#adminResult')).to_contain_text('"assignment": null')
            result['checks'].append('management UI: health, paused report, backup, pending claim')
            assert not errors,errors
            with engine.connect() as db:
                result['database']={table:db.execute('SELECT count(*) FROM '+table).fetchone()[0] for table in ['tasks','inbox','assignments','revisions','receipts']}
                assert result['database']=={'tasks':1,'inbox':1,'assignments':0,'revisions':2,'receipts':0}
            result['rosterChecks']=check_rosters(browser,directory)
            result.update({'ok':True,'taskId':tid,'latestRevision':2,'browserErrors':errors})
        finally:
            assert process_created(browser_pid)==receipt['processCreated'],'browser ownership changed'
            browser.close()
            receipt['stopped']=True
            receipt_path.write_text(json.dumps(receipt,indent=2),encoding='utf-8')
    (directory/'result.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf-8')
    print(json.dumps({'result':result,'evidence':str(directory)},ensure_ascii=False))


if __name__=='__main__':
    run()
