import hashlib
import http.client
import json
import tempfile
import threading
import unittest
from pathlib import Path
from unittest.mock import patch
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

import case_a_route as route
from case_a_board import snapshot
from engine import Engine, Fault, ROOT
from pc_pilot import InternalCaseA, work_folder
from village_reader import VillageServer, packaged_files


class CaseABoardTests(unittest.TestCase):
    def setUp(self):
        folder = self.enterContext(tempfile.TemporaryDirectory(dir=ROOT / 'pilot-runs'))
        self.engine = InternalCaseA(Path(folder).name)
        self.request = dict(projectId=route.PROJECT, text=route.REQUEST, clientRequestId='board-a')

    def server(self):
        server = self.enterContext(VillageServer(packaged_files(operating=False), self.engine.path))
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)
        return server

    def test_visible_progress_tracks_only_committed_stages(self):
        server = self.server()
        playwright = self.enterContext(sync_playwright())
        browser = playwright.chromium.launch(channel='chrome', args=['--headless=new'], ignore_default_args=['--headless'])
        self.addCleanup(browser.close)
        page = browser.new_page(viewport={'width': 1440, 'height': 900})
        failures = []
        def local_only(request):
            if urlsplit(request.request.url).netloc != f'127.0.0.1:{server.server_port}':
                failures.append(request.request.url)
                return request.abort()
            request.continue_()
        page.route('**/*', local_only)
        page.on('pageerror', lambda error: failures.append(str(error)))
        page.goto(f'http://127.0.0.1:{server.server_port}/#crew')
        status = page.locator('#internalCaseStatus')
        expect(status).to_contain_text('접수 기록 없음')
        self.assertIsNone(snapshot(self.engine.path))
        Engine.intake(self.engine, route.DIRECTOR, self.request)
        board = page.locator('#dutyGroups')
        def card(group):
            closed_archive = page.locator('.training-records:not([open]) > summary')
            if closed_archive.count():
                closed_archive.click()
            return board.locator(f'details[data-group="{group}"] button[data-ticket="{route.TICKET}"]')
        expect(card('맡긴 일')).to_contain_text('미배정')
        self.engine.advance(route.TICKET, allowed_states={'pending'})
        expect(card('맡긴 일')).to_contain_text('장 · 내부 시험 A')
        member = page.locator('#projectLine [data-project="press"]')
        member.click()
        scope = page.locator('#dutyScope')
        expect(scope).to_contain_text('수신 대기')
        self.engine.advance(route.TICKET, allowed_states={'assigned'})
        expect(scope).to_contain_text('직원 수신 · 착수 대기')
        self.engine.advance(route.TICKET, allowed_states={'session_received'})
        expect(member).to_contain_text('후보표 작성 중')
        expect(card('진행 중')).to_have_count(1)
        card('진행 중').click()
        page.locator('#dutyHistory [aria-current]').click()
        panel = page.locator('#panelBody')
        expect(panel).to_contain_text(route.TICKET)
        expect(panel.locator('li')).to_have_count(3)
        self.engine.advance(route.TICKET, allowed_states={'started'})
        expect(panel.locator('li')).to_have_count(4)
        expect(card('확인 대기')).to_have_count(1)
        task = self.engine.detail(route.DIRECTOR, route.TICKET)['task']
        sha = hashlib.sha256((work_folder(self.engine, task) / 'candidates.csv').read_bytes()).hexdigest()
        expect(panel.locator('code')).to_have_text([sha])
        self.engine.advance(route.TICKET, allowed_states={'review_pending'})
        expect(panel.locator('li').last).to_contain_text('팀장 3 검수 통과')
        self.assertEqual(panel.locator('code').all_text_contents(), [sha, sha])
        self.engine.advance(route.TICKET, allowed_states={'receipt_pending'})
        expect(panel.locator('li').last).to_contain_text('엘빈 인수 완료')
        self.assertEqual(panel.locator('code').all_text_contents(), [sha, sha, sha])
        repeat = self.engine.intake(route.DIRECTOR, {**self.request, 'clientRequestId': 'repeat'})
        self.assertTrue(repeat['replayed'])
        view = self.engine.detail(route.DIRECTOR, route.TICKET)
        self.assertEqual(len(view['assignments']), 1)
        self.assertEqual(sum(e['kind'] == 'started' for e in view['events']), 1)
        self.assertEqual(view['outbox'], [])
        page.locator('#panelClose').click()
        page.set_viewport_size({'width': 360, 'height': 780})
        page.reload()
        card('완료').click()
        page.locator('#dutyHistory [aria-current]').click()
        expect(panel.locator('code')).to_have_text([sha] * 3)
        self.assertTrue(page.evaluate('document.documentElement.scrollWidth <= innerWidth'))
        with self.engine.tx() as db:
            db.execute("UPDATE receipts SET hash='wrong' WHERE task_id=?", (route.TICKET,))
        expect(status).to_contain_text('확인할 수 없음')
        expect(panel).to_contain_text('확인할 수 없음')
        expect(card('완료')).to_have_count(0)
        self.assertEqual(failures, [])

    def test_forest_home_tracks_the_submitted_revision_without_navigation(self):
        server = self.server()
        playwright = self.enterContext(sync_playwright())
        browser = playwright.chromium.launch(channel='chrome', headless=True)
        self.addCleanup(browser.close)
        page = browser.new_page(viewport={'width': 1440, 'height': 900})
        page.set_default_timeout(5000)
        origin = f'http://127.0.0.1:{server.server_port}'
        unexpected = []
        def read_only(route_request):
            request = route_request.request
            if not request.url.startswith(origin + '/') or request.method != 'GET':
                unexpected.append(request.url)
                return route_request.abort()
            route_request.continue_()
        page.route('**/*', read_only)
        page.on('pageerror', lambda error: unexpected.append(str(error)))
        page.goto(origin + '/forest.html')
        card = page.locator('#groups button[data-ticket]')
        inspector = page.locator('#reading')
        details = page.locator('#detail')
        expect(page.locator('#boardSource')).to_contain_text('접수 기록 없음')
        expect(card).to_have_count(0)
        Engine.intake(self.engine, route.DIRECTOR, self.request)
        expect(card).to_contain_text('미배정')
        expect(inspector).to_contain_text('배정된 시험 A 기록이 없습니다')
        self.engine.advance(route.TICKET, allowed_states={'pending'})
        expect(card).to_contain_text('수신 대기')
        page.locator('.pin[data-id=annie]').click()
        expect(inspector.locator('.read-task')).to_have_count(0)
        page.locator('.pin[data-id=jean]').click()
        expect(inspector).to_contain_text(route.TICKET)
        for state, label in [('assigned','직원 수신'), ('session_received','직원 착수')]:
            self.engine.advance(route.TICKET, allowed_states={state})
            expect(card).to_contain_text(label)
            expect(inspector).to_contain_text(label)
        card.click()
        expect(details).to_contain_text('직원 제출 대기')
        expect(details).to_contain_text(route.TICKET)
        self.engine.advance(route.TICKET, allowed_states={'started'})
        task = self.engine.detail(route.DIRECTOR, route.TICKET)['task']
        submitted = (work_folder(self.engine,task) / 'candidates.csv').read_bytes()
        sha = hashlib.sha256(submitted).hexdigest()
        expect(details.locator('.submission')).to_be_visible()
        self.assertEqual(details.locator('.submission').text_content().encode(), submitted)
        expect(details.locator('code')).to_have_text([sha])
        self.engine.advance(route.TICKET, allowed_states={'review_pending'})
        expect(details.locator('li').last).to_contain_text('팀장 3 검수 통과')
        expect(details.locator('code')).to_have_text([sha, sha])
        self.engine.advance(route.TICKET, allowed_states={'receipt_pending'})
        expect(details.locator('li').last).to_contain_text('엘빈 인수 완료')
        expect(details.locator('code')).to_have_text([sha] * 3)
        page.locator('#close').click()
        expect(inspector).to_contain_text('엘빈 인수 완료')
        expect(card.locator('..').locator('summary')).to_have_text('완료 · 1')
        expect(card).to_have_attribute('data-ticket',route.TICKET)
        page.set_viewport_size({'width':360, 'height':780})
        inspector.locator('.read-task').click()
        expect(details).to_contain_text(route.TICKET)
        self.assertTrue(page.evaluate('document.documentElement.scrollWidth <= innerWidth'))
        self.assertEqual(page.url, origin + '/forest.html')
        with self.engine.tx() as db:
            db.execute("UPDATE receipts SET hash='incorrect' WHERE task_id=?", (route.TICKET,))
        expect(details).to_contain_text('확인할 수 없음')
        expect(details.locator('code, .submission')).to_have_count(0)
        expect(card).to_have_count(0)
        expect(inspector).to_contain_text('확인할 수 없음')
        with self.engine.tx() as db:
            db.execute('UPDATE receipts SET hash=? WHERE task_id=?', (sha,route.TICKET))
        expect(details.locator('code')).to_have_text([sha] * 3)
        expect(card).to_have_count(1)
        self.assertEqual(self.engine.detail(route.DIRECTOR, route.TICKET)['outbox'], [])
        self.assertEqual(unexpected, [])

    def test_read_only_transport_and_missing_or_wrong_source(self):
        server = self.server()
        connection = http.client.HTTPConnection('127.0.0.1', server.server_port)
        self.addCleanup(connection.close)
        for method, path, headers, expected in [
            ('GET', '/api/village/case-a', {}, 200),
            ('POST', '/api/tasks', {}, 405), ('GET', '/office.sqlite3', {}, 404),
            ('GET', '/api/village/case-a', {'Host': 'other'}, 403),
            ('GET', '/api/village/case-a', {'Origin': 'https://invalid.example'}, 403),
            ('GET', '/api/village/case-a', {'Sec-Fetch-Site': 'cross-site'}, 403),
        ]:
            connection.request(method, path, headers=headers)
            response = connection.getresponse()
            self.assertEqual(response.status, expected)
            if method == 'GET' and expected == 200:
                self.assertEqual(json.load(response), {'record': None})
            response.close()
        missing = self.engine.path.with_name('missing.sqlite3')
        self.assertIsNone(snapshot(missing))
        self.assertFalse(missing.exists())
        with self.engine.tx() as db:
            db.execute("UPDATE meta SET value='local' WHERE key='data_mode'")
        with self.assertRaises(Fault):
            snapshot(self.engine.path)

    def test_rejected_bytes_never_show_an_acceptance(self):
        action = self.engine.action
        def reject(actor, ticket, step, data):
            if step == 'submit':
                data = {**data, 'body': data['body'].replace('D21', 'D17')}
            return action(actor, ticket, step, data)
        with patch.object(self.engine, 'action', side_effect=reject):
            self.engine.intake(route.DIRECTOR, self.request)
        record = snapshot(self.engine.path)
        self.assertEqual(record['stages'][-1]['kind'], 'rejected')
        self.assertEqual(record['stages'][-1]['sha256'], record['stages'][-2]['sha256'])


if __name__ == '__main__':
    unittest.main()
