import http.client
import json
import sys
import tempfile
import threading
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import patch

from case_a_telegram import COMMANDS, OFFICE_ELVIN, Room
from case_a_telegram_local import local_update
from office_telegram import Office, connect
from village_reader import BOARD_API, BOARD_ORIGIN_PORT, VillageServer, main


ORDERS = '/api/village/project-orders'
CASE = '/api/village/operating-case-a'


class BoardOriginTests(unittest.TestCase):
    def setUp(self):
        self.path = Path(self.enterContext(tempfile.TemporaryDirectory())) / 'office.sqlite3'
        self.enterContext(patch('village_reader.TELEGRAM_DATABASE', self.path))
        self.origin = self.serve(VillageServer({}, board_origin=True))

    def serve(self, server):
        self.enterContext(server)
        thread = threading.Thread(target=server.serve_forever, kwargs={'poll_interval': 0.02})
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)
        return server

    def request(self, path, *, server=None, method='GET', headers=None):
        with closing(http.client.HTTPConnection(*(server or self.origin).server_address, timeout=3)) as client:
            client.request(method, path, headers=headers or {})
            response = client.getresponse()
            self.assertIsNone(response.getheader('Set-Cookie'))
            return response.status, response.read()

    def test_only_two_local_data_gets(self):
        for path in ('/', '/forest.html', '/api/village/build', '/api/village/case-a',
                     '/api/health', '/api/tasks', ORDERS + '?extra=1'):
            with self.subTest(path=path):
                self.assertEqual(self.request(path)[0], 404)
        for method in ('POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS', 'TRACE'):
            with self.subTest(method=method):
                self.assertIn(self.request(ORDERS, method=method)[0], (405, 501))
        for headers in ({'Host': 'other.test'}, {'Origin': 'https://other.test'},
                        {'Sec-Fetch-Site': 'cross-site'}, {'X-Principal': 'spoofed'}):
            self.assertEqual(self.request(ORDERS, headers=headers)[0], 403)

    def test_source_must_be_available_and_live(self):
        for path in BOARD_API:
            self.assertEqual(self.request(path)[0], 503)
        self.assertFalse(self.path.exists())
        room = Room('office-bot-17001', 17001, 28002, OFFICE_ELVIN)
        Office(self.path, room, fixture=True)
        for path in BOARD_API:
            self.assertEqual(self.request(path)[0], 503)

    def test_matches_desktop_and_reads_new_commits(self):
        desktop = self.serve(VillageServer({'index.html': b''}))
        room = Room('office-bot-17001', 17001, 28002, OFFICE_ELVIN)
        office = Office(self.path, room)
        def matching(path):
            status, raw = self.request(path)
            self.assertEqual(status, 200)
            self.assertEqual(self.request(path, server=desktop), (200, raw))
            return json.loads(raw)

        self.assertEqual(matching(ORDERS)['orders'], [])
        self.assertIsNone(matching(CASE)['record'])
        office.receive(local_update(20, next(iter(COMMANDS))))
        office.receive(local_update(21, 'test order'))
        with connect(self.path) as db:
            db.execute("""INSERT INTO project_orders(origin, ticket, project, worker, request_key)
                          VALUES (21, 'T-21', 'selfpost-py', 'jean', 'key')""")
        self.assertEqual(matching(ORDERS)['orders'][0]['ticket'], 'T-21')
        self.assertEqual(matching(CASE)['record']['stages'][0]['kind'], 'pending')
        desktop.shutdown()
        desktop.server_close()
        with connect(self.path) as db:
            db.execute("UPDATE messages SET state='ready' WHERE origin=21")
        status, raw = self.request(ORDERS)
        self.assertEqual((status, json.loads(raw)['orders'][0]['state']), (200, 'ready'))

    def test_entry_uses_one_fixed_loopback_port_and_no_assets(self):
        self.assertEqual(BOARD_ORIGIN_PORT, 17886)
        self.assertEqual(self.origin.server_address[0], '127.0.0.1')
        with patch.object(sys, 'argv', ['village_reader.py', '--board-origin']), \
             patch('village_reader.BOARD_ORIGIN_PORT', self.origin.server_port), \
             patch('village_reader.packaged_files', side_effect=AssertionError('unexpected UI')):
            with self.assertRaises(OSError):
                main()


if __name__ == '__main__':
    unittest.main()
