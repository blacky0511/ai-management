"""The public entry reads only the operating ledger. All test writes use a private temporary DB."""
import hashlib
import json
import sqlite3
import tempfile
import threading
import unittest
from contextlib import closing
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

from operating_case_board import EMPLOYEE, PROJECT, REGISTRY, REQUEST, TICKET, operating_snapshot
from register_case_a_employee import ROOT
from village_reader import VillageServer, packaged_files


class OperatingBoardTests(unittest.TestCase):
    def setUp(self):
        tmp = self.enterContext(tempfile.TemporaryDirectory())
        self.path = Path(tmp).resolve() / 'operating.sqlite3'
        self.db = self.enterContext(closing(sqlite3.connect(self.path)))
        self.db.executescript((ROOT/'apps/scout-office/schema.sql').read_text(encoding='utf-8'))
        rule = json.loads(REGISTRY.read_text(encoding='utf-8'))['ticketEmployees'][TICKET]
        self.reviewer, self.elvin = rule['reviewerSessionId'], rule['receiverSessionId']
        self.csv = 'draft,content,revision\nD21,C41,2\nD23,C44,1\n'
        self.sha = hashlib.sha256(self.csv.encode()).hexdigest()
        with self.db as db:
            db.executemany('INSERT INTO meta VALUES(?,?)',
                           [('data_mode','local'), ('reserved_employee/'+TICKET,json.dumps(rule))])
            db.execute('INSERT INTO projects VALUES(?,?)', (PROJECT,'셀프배포'))
            db.executemany('INSERT INTO users VALUES(?,?,?)',
                           [(EMPLOYEE,'장','worker'), (self.reviewer,'팀장 3','reviewer'), (self.elvin,'엘빈','director')])

    def received(self):
        with self.db as db:
            db.execute("""INSERT INTO tasks(id,project_id,client_request_id,payload_hash,original,generation,state,owner,receiver,created)
                          VALUES(?,?,?,'test',?,1,'session_received',?,?,1)""", (TICKET,PROJECT,TICKET,REQUEST,EMPLOYEE,self.elvin))
            db.execute("""INSERT INTO assignments(task_id,project_id,employee,generation,revision,lease_until)
                          VALUES(?,?,?,1,1,10)""", (TICKET,PROJECT,EMPLOYEE))
            self.event('session_received',2)

    def event(self, kind, at):
        self.db.execute("""INSERT INTO events(task_id,revision,generation,kind,actor,evidence,created)
                           VALUES(?,1,1,?,?,'test evidence',?)""", (TICKET,kind,EMPLOYEE,at))

    def accepted(self):
        with self.db as db:
            self.event('started',3)
            self.event('author_completed',4)
            db.execute('INSERT INTO artifacts VALUES(?,1,?,?,?)', (TICKET,self.sha,self.csv,EMPLOYEE))
            db.execute("INSERT INTO reviews VALUES(?,1,?,?,'pass','test review')", (TICKET,self.sha,self.reviewer))
            db.execute("INSERT INTO receipts VALUES(?,1,?,?,'test receipt',6)", (TICKET,self.sha,self.elvin))
            db.execute("UPDATE tasks SET state='completed' WHERE id=?", (TICKET,))

    def test_packaged_home_tracks_the_operating_ledger_without_fixture_fallback(self):
        server = self.enterContext(VillageServer(packaged_files(), operating_database=self.path))
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)
        pw = self.enterContext(sync_playwright())
        browser = pw.chromium.launch(channel='chrome', headless=True)
        self.addCleanup(browser.close)
        page = browser.new_page()
        origin = f'http://127.0.0.1:{server.server_port}'
        failures = []
        def local_get(route):
            req = route.request
            if req.method != 'GET' or not req.url.startswith(origin+'/') or req.url.endswith('/api/village/case-a'):
                failures.append(req.url)
                return route.abort()
            route.continue_()
        page.route('**/*', local_get)
        page.on('pageerror', lambda error: failures.append(str(error)))
        page.goto(origin+'/forest.html')
        expect(page.locator('#boardSource')).to_contain_text('운영 원장에 접수 기록 없음')
        expect(page.locator('#groups .job')).to_have_count(0)
        self.received()
        card = page.locator('#groups .job')
        expect(card).to_contain_text('직원 수신')
        page.locator('.pin[data-id=jean]').click()
        expect(page.locator('#reading')).to_contain_text('직원 수신')
        card.click()
        expect(page.locator('#detailSource')).to_contain_text('운영 원장')
        expect(page.locator('#detailBody')).to_contain_text(TICKET)
        self.accepted()
        expect(page.locator('#detailBody code')).to_have_text([self.sha]*3)
        expect(page.locator('#detailBody')).to_contain_text('엘빈 인수 완료')
        expect(page.locator('#detailBody')).to_contain_text('원문 답장 영수증 없음')
        self.assertEqual(page.locator('#detailBody pre').text_content(), self.csv)
        with self.db as db:
            db.execute("UPDATE reviews SET hash='wrong' WHERE task_id=?", (TICKET,))
        expect(page.locator('#boardSource')).to_contain_text('운영 원장 기록을 확인할 수 없음')
        expect(page.locator('#detailBody code, #groups .job')).to_have_count(0)
        self.assertEqual(failures, [])

    def test_wrong_source_and_mismatched_receiver_are_not_published(self):
        self.received()
        self.accepted()
        with self.db as db:
            db.execute('UPDATE receipts SET receiver=?', (self.reviewer,))
        with self.assertRaises(ValueError):
            operating_snapshot(self.path)
        with self.db as db:
            db.execute("UPDATE meta SET value='fixture' WHERE key='data_mode'")
        with self.assertRaises(ValueError):
            operating_snapshot(self.path)
