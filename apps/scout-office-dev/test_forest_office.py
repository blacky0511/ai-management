import http.client
import json
import os
import tempfile
import threading
import time
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import Mock, patch
from uuid import uuid4

import forest_bridge as bridge
import forest_office as office
from office_telegram import model_answer
from village_reader import BRIDGE_READY, FOREST_ASSET, VillageServer, packaged_files


class ForestOfficeTests(unittest.TestCase):
    def setUp(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.database = folder / 'office.sqlite3'
        self.enterContext(patch.object(office, 'DATABASE', self.database))
        self.key = b'K' * 43
        self.enterContext(patch.object(bridge, 'KEY_FILE', folder / 'key'))
        bridge.KEY_FILE.write_bytes(self.key)
        self.pc = self.serve(desktop_owner=True)
        self.origin = self.serve(board_origin=True)

    def serve(self, **modes):
        server = self.enterContext(VillageServer({'index.html': b''}, **modes))
        thread = threading.Thread(target=server.serve_forever, kwargs={'poll_interval': 0.01})
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)
        return server

    def call(self, server, path, body=None, headers=None):
        data = json.dumps(body).encode() if body is not None else None
        headers = dict(headers or {})
        if data is not None:
            headers['Content-Type'] = 'application/json'
        with closing(http.client.HTTPConnection(*server.server_address, timeout=3)) as c:
            c.request('POST' if data is not None else 'GET', path, data, headers)
            r = c.getresponse()
            return r.status, json.loads(r.read())

    def pc_call(self, path, data=None):
        return self.call(self.pc, path, data, {'X-Scout-CSRF': self.pc.csrf,
                         'Origin': 'http://127.0.0.1:' + str(self.pc.server_port)})

    def test_only_native_owner_can_start_and_use_desktop_session(self):
        self.assertEqual(self.call(self.pc, office.SESSION)[0], 403)
        self.assertEqual(self.call(self.pc, office.SESSION, headers={'X-Scout-Launch': self.pc.launch}),
                         (200, {'csrf': self.pc.csrf}))
        self.assertEqual(self.call(self.pc, office.CHAT)[0], 403)
        self.assertEqual(self.call(self.pc, office.PEOPLE, {}, {'X-Scout-CSRF': self.pc.csrf})[0], 403)
        self.assertEqual(self.call(self.pc, office.PEOPLE, {}, {'X-Scout-CSRF': self.pc.csrf,
                         'Origin': 'https://other.test'})[0], 403)
        self.assertEqual(self.call(self.serve(), office.PEOPLE)[0], 404)
        self.assertEqual(self.call(self.origin, office.SESSION)[0], 404)
        self.assertFalse(self.database.exists())

    def test_pc_bookmarks_serve_only_the_forest(self):
        files = packaged_files(forest_only=True)
        self.assertEqual(files['index.html'], files['forest.html'])
        self.assertTrue(all(name in ('index.html', 'forest.html') or FOREST_ASSET.fullmatch(name) for name in files))
        self.assertIn(b'data-office-telegram', files['forest.html'])

    def test_real_worker_adapter_loads_saved_actor_settings_into_child_input(self):
        saved = {'id':'jean', 'instructions':'실행 지침', 'model':'gpt-6.2-astra', 'revision':0}
        self.assertEqual(self.pc_call(office.PEOPLE, {**saved, 'revision':1})[0], 409)
        self.assertEqual(self.pc_call(office.PEOPLE)[0], 200)
        self.assertEqual(self.pc_call(office.PEOPLE, saved)[0], 200)
        with patch.dict(os.environ, {'DSH_INFERHUB_API_KEY':'synthetic', 'SCOUT_ELVIN_BOT_TOKEN':'private'}), \
             patch('office_telegram.subprocess.Popen') as popen:
            proc = popen.return_value.__enter__.return_value
            proc.wait.return_value = proc.poll.return_value = 0
            proc.stdout.read.return_value = '{"body":"ok"}'
            payload = {'projectId':'selfpost-py', 'worker':'jean'}
            self.assertEqual(model_answer('project-worker', payload), {'body':'ok'})
            envelope = json.loads(proc.stdin.write.call_args.args[0])
            self.assertEqual(envelope, {'settings':{**saved, 'revision':1}, 'payload':payload})
            cmd = popen.call_args.args[0]
            self.assertEqual(cmd[1:], [str(office.ROOT / 'office_agent.mjs'), 'project-worker'])
            self.assertNotIn('SCOUT_ELVIN_BOT_TOKEN', popen.call_args.kwargs['env'])

    def test_bridge_challenge_then_write_on_one_connection_and_reject_replay(self):
        actor = {'id': 'jean', 'revision': 0, 'model': 'gpt-6.2-astra', 'instructions': '첫 줄에 출처'}
        data = json.dumps(actor).encode()
        sig, nonce = bridge.sign_request(self.key, 'GET', BRIDGE_READY, b'')
        with closing(http.client.HTTPConnection(*self.origin.server_address, timeout=3)) as c:
            c.request('GET', BRIDGE_READY, headers={'X-Scout-Bridge': sig})
            response = c.getresponse()
            self.assertFalse(response.will_close)
            raw = response.read()
            self.assertEqual((response.status, json.loads(raw)), (200, {'ok': True}))
            self.assertEqual(response.getheader('X-Scout-Reply'), bridge.sign_reply(self.key, nonce, 200, raw))
            sock = c.sock
            sig, nonce = bridge.sign_request(self.key, 'POST', office.PEOPLE, data)
            c.request('POST', office.PEOPLE, data, {'X-Scout-Bridge': sig, 'Content-Type': 'application/json'})
            self.assertIs(sock, c.sock)
            response = c.getresponse()
            raw = response.read()
            self.assertEqual(response.status, 200)
            self.assertEqual(response.getheader('X-Scout-Reply'), bridge.sign_reply(self.key, nonce, 200, raw))
        self.assertEqual(self.call(self.origin, office.PEOPLE, actor, {'X-Scout-Bridge':sig})[0], 403)
        self.assertEqual(self.call(self.origin, office.CHAT)[0], 403)
        self.assertEqual(self.call(self.origin, office.CHAT, headers={'X-Scout-Bridge':self.key.decode()})[0], 403)
        self.assertEqual(self.pc_call(office.PEOPLE, actor)[0], 409)
        saved = next(x for x in self.pc_call(office.PEOPLE)[1]['staff'] if x['id'] == 'jean')
        self.assertEqual(saved, {**actor, 'revision': 1})
        self.assertEqual(office.runtime_profile('jean', self.database), saved)
        self.assertEqual(self.pc_call(office.PEOPLE, {**saved, 'model': 'arbitrary-cli'})[0], 400)
        self.assertEqual(self.pc_call(office.PEOPLE, {**saved, 'instructions':'x' * 2001})[0], 400)

    def test_web_conversation_history_idempotency_and_no_dispatch(self):
        chat = {'id': str(uuid4()), 'text': '<b>웹 질문</b>'}
        settings = {'id': 'erwin', 'instructions':'단위 명시', 'model':'gpt-6.2-astra', 'revision':0}
        self.assertEqual(self.pc_call(office.PEOPLE, settings)[0], 200)
        started, release = threading.Event(), threading.Event()
        def blocked(role, payload, *, settings):
            self.assertEqual(role, 'elvin-web-chat')
            self.assertEqual(settings['model'], 'gpt-6.2-astra')
            self.assertEqual(settings['instructions'], '단위 명시')
            started.set()
            self.assertTrue(release.wait(3))
            return {'answer': '웹에만 남는 답변'}
        ask = Mock(side_effect=blocked)
        self.enterContext(patch('village_reader.model_answer', ask))
        try:
            self.assertEqual(self.pc_call(office.CHAT, chat)[0], 202)
            self.assertTrue(started.wait(3))
            self.assertEqual(self.pc_call(office.CHAT, chat)[0], 202)
            self.assertEqual(self.pc_call(office.CHAT, {**chat, 'text':'변경'})[0], 409)
            self.assertEqual(self.pc_call(office.CHAT, {**chat, 'id':str(uuid4())})[0], 409)
        finally:
            release.set()
        self.wait_status('answered')
        self.assertEqual(ask.call_count, 1)
        self.assertEqual(self.pc_call(office.CHAT, chat)[0], 200)
        ask.side_effect = lambda *a, **kw: {'delegate': 'selfpost-py'}
        self.assertEqual(self.pc_call(office.CHAT, {'id':str(uuid4()), 'text':'다음 질문'})[0], 202)
        self.wait_status('failed')
        self.assertEqual(ask.call_args.args[1]['history'], [{'text':chat['text'], 'answer':'웹에만 남는 답변'}])
        self.assertEqual(self.pc_call(office.CHAT, {'id':str(uuid4()), 'text':'x' * 2001})[0], 400)

    def wait_status(self, expected):
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            turns = self.pc_call(office.CHAT)[1]['turns']
            if turns and turns[-1]['status'] == expected:
                return
            time.sleep(.01)
        self.fail('web turn did not reach ' + expected)


if __name__ == '__main__':
    unittest.main()
