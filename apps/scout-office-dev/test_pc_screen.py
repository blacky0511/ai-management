"""Desktop acceptance against the existing Elvin board and the local pilot DB."""
import hashlib
import json
import tempfile
import unittest
import uuid
from pathlib import Path

from playwright.sync_api import expect, sync_playwright
from engine import ROOT
from harness import Harness
from ownership import process_created
from case_a_route import DIRECTOR, TICKET, WORKER
from pc_pilot import INSPECTOR, PROJECT, REQUEST, RunnerCaseA, work_folder


class PCScreenTest(unittest.TestCase):
    def test_unsafe_hq_reply_is_reported_before_any_http_handoff(self):
        root = ROOT / 'pilot-runs'
        root.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=root, prefix='runner-case-a-') as folder:
            engine = RunnerCaseA(Path(folder).name)
            with engine.tx() as db:
                db.execute("UPDATE case_a_endpoints SET reply_transport='unknown' WHERE mailbox='case-a/elvin'")
            with Harness(engine, 'blocked-pc-fixture') as app:
                request = {'projectId': PROJECT, 'clientRequestId': 'blocked-pc', 'text': REQUEST}
                code, error = app.call('tasks', request)
                self.assertEqual(code, 503)
                self.assertIn(TICKET, error['error'])
                self.assertIn('case-a/elvin', error['error'])
                self.assertEqual(app.call('tasks', {**request, 'officialInternalOnly': True})[0], 400)
                self.assertEqual(app.call('dispatch', {'taskId': TICKET})[0], 403)
                code, view = app.call('tasks/' + TICKET)
                self.assertEqual((code, view['task']['state']), (200, 'pending'))
                for key in ('internalTransfers', 'outbox', 'assignments', 'events', 'reviews', 'receipts'):
                    self.assertEqual(view[key], [])

    def test_two_clicks_return_one_reviewed_card(self):
        engine = RunnerCaseA('runner-case-a-screen-' + uuid.uuid4().hex[:12])
        with Harness(engine, 'pc-screen-fixture') as app, sync_playwright() as pw:
            url = app.url()
            chrome = Path('C:/Program Files/Google/Chrome/Application/chrome.exe')
            browser = pw.chromium.launch(executable_path=str(chrome), headless=True, args=[
                '--disable-background-networking', '--disable-component-update', '--disable-sync',
                '--no-first-run', '--disable-domain-reliability', '--no-proxy-server',
                '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1',
            ])
            with browser:
                processes = browser.new_browser_cdp_session().send('SystemInfo.getProcessInfo')['processInfo']
                pid = next(int(p['id']) for p in processes if p['type'] == 'browser')
                owner_path = engine.path.parent / 'browser-owner.json'
                owner = dict(pid=pid, processCreated=process_created(pid), project='scout-office-dev',
                             marker='pc-screen-fixture', port=app.server().server_port, stopped=False)
                owner_path.write_text(json.dumps(owner), encoding='utf-8')
                context = browser.new_context(viewport={'width': 1366, 'height': 900}, service_workers='block')
                held, keys, responses, errors = [], [], [], []
                nonlocal_requests = []

                def local_route(route):
                    if not route.request.url.startswith(url + '/'):
                        nonlocal_requests.append(route.request.resource_type)
                        route.abort()
                    elif route.request.url == url + '/api/tasks' and route.request.method == 'POST':
                        keys.append(route.request.post_data_json['clientRequestId'])
                        held.append(route)
                        if len(held) == 2:
                            for submission in held:
                                submission.continue_()
                    else:
                        route.continue_()

                context.route('**/*', local_route)
                page = context.new_page()
                def intake_response(response):
                    return response.url == url + '/api/tasks' and response.request.method == 'POST'

                page.on('response', lambda r: responses.append(r) if intake_response(r) else None)
                page.on('pageerror', lambda error: errors.append(str(error)))
                page.goto(url)
                expect(page.locator('#connection')).to_contain_text('격리 시험')
                page.locator('#elvin').click()
                page.locator('#project').select_option(PROJECT)
                page.locator('#requestText').fill(REQUEST)
                submit = page.get_by_role('button', name='엘빈에게 맡기기 · 로컬 접수')
                submit.click()
                submit.click()
                expect(page.locator('#tasks [data-task]')).to_have_count(1)
                card = page.locator('#tasks [data-task]')
                expect(card).to_contain_text('동일 버전 검수·내부 수신 완료')
                tid = card.get_attribute('data-task')
                self.assertEqual(tid, TICKET)
                expect(page.locator('#taskDetail h2')).to_have_text(tid)
                section = page.locator('#taskDetail details').filter(has=page.get_by_text('버전 결합 독립 검수', exact=True))
                section.locator('summary').click()
                review = json.loads(section.locator('pre').inner_text())[0]
                self.assertEqual((review['task_id'], review['revision'], review['reviewer'], review['verdict']),
                                 (tid, 1, INSPECTOR, 'pass'))
                self.assertEqual(len(keys), 2)
                self.assertEqual(keys[0], keys[1])
                if len(responses) < 2:
                    page.wait_for_event('response', predicate=intake_response)
                bodies = [r.json() for r in responses]
                self.assertCountEqual([r['replayed'] for r in bodies], [False, True])
                self.assertTrue(all(r['task']['id'] == tid for r in bodies))
                status, detail = app.call('tasks/' + tid)
                self.assertEqual(status, 200)
                [artifact], [receipt] = detail['artifacts'], detail['receipts']
                self.assertEqual((receipt['task_id'], receipt['revision'], receipt['hash']),
                                 (tid, artifact['revision'], review['hash']))
                csv_bytes = (work_folder(engine, detail['task']) / 'candidates.csv').read_bytes()
                self.assertEqual(csv_bytes, artifact['body'].encode('utf-8'))
                csv_hash = hashlib.sha256(csv_bytes).hexdigest()
                self.assertEqual(csv_hash, artifact['hash'])
                self.assertEqual(csv_hash, review['hash'])
                [assignment] = detail['assignments']
                workers = [p['id'] for p in detail['roster'] if p['role'] == 'worker']
                self.assertEqual(len(workers), 3)
                self.assertIn(assignment['employee'], workers)
                self.assertEqual((assignment['employee'], artifact['author'], receipt['receiver']),
                                 (WORKER, WORKER, DIRECTOR))
                self.assertEqual(sum(e['kind'] == 'started' for e in detail['events']), 1)
                self.assertEqual([m['hop'] for m in detail['internalTransfers']], ['assignment', 'submission', 'verdict'])
                self.assertTrue(all(m['received'] is not None for m in detail['internalTransfers']))
                self.assertEqual(detail['outbox'], [])
                self.assertFalse(errors)
                self.assertFalse(nonlocal_requests)
                context.close()
            owner_path.write_text(json.dumps({**owner, 'stopped': True}), encoding='utf-8')
        evidence = dict(scope='PC board through the local Aside runner, synthetic actors', viewport=[1366, 900],
                        requestKeys=keys, responses=bodies, task=detail['task'], events=detail['events'],
                        assignments=detail['assignments'], decisions=detail['decisions'], artifact=artifact,
                        reviewShownOnPC=review, receipt=receipt, internalTransfers=detail['internalTransfers'],
                        projectWorkers=workers, fileSha256=csv_hash, nonlocalPageRequestCount=len(nonlocal_requests),
                        sharedOutboxCount=len(detail['outbox']))
        output = engine.path.parent / 'screen-proof.json'
        output.write_text(json.dumps(evidence, indent=2, ensure_ascii=False), encoding='utf-8')
        print(f'\n{tid} | {output}', flush=True)


if __name__ == '__main__':
    unittest.main(verbosity=2)
