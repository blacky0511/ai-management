import concurrent.futures
import json
import os
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import Mock, patch

from case_a_route import TICKET
from case_a_telegram import OFFICE_ELVIN, Room
from case_a_telegram_local import LocalTelegram, local_update
from engine import Fault, digest
from office_telegram import BotInput, Office, pair, serve, snapshot
from project_orders import board_orders

CSV = 'draft,content,revision\nD21,C41,2\nD23,C44,1\n'


def answer(role, payload, started=None):
    if role == 'elvin-chat':
        return dict(answer=str(payload['reply_to_message_id']))
    header = dict(ticket=payload['ticket'], revision=payload['revision'])
    if role == 'jean':
        started()
        return dict(**header, csv=CSV)
    if role == 'team-3':
        return dict(**header, sha256=payload['sha256'], verdict='pass', evidence='row and source match')
    assert role == 'elvin-receipt'
    return dict(**header, sha256=payload['sha256'], accepted=True)


class OfficeTests(unittest.TestCase):
    def setUp(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.room = Room('office-bot-17001', 17001, 28002, OFFICE_ELVIN)
        self.path = folder / 'office.sqlite3'
        self.office = Office(self.path, self.room, fixture=True)
        self.wire = LocalTelegram(folder / 'telegram.sqlite3')
        self.wire.room = self.room

    def drain(self, ask=answer):
        while self.office.process_one(ask, self.wire):
            pass

    def test_identical_quotes_and_text_retain_distinct_reply_parents(self):
        text = '  같은 질문\n"확인"  '
        for origin, parent in [(201, 101), (202, 102)]:
            update = local_update(origin, text)
            msg = update['message']
            msg['reply_to_message'] = dict(chat=msg['chat'], message_id=parent, text='같은 문구')
            self.assertEqual(self.office.receive(update), 'received')
        ask = Mock(side_effect=answer)
        self.drain(ask)
        self.assertEqual(
            [
                (p['text'], p['message_id'], p['reply_to_message_id'], p['reply_to_text'])
                for (_, p), _ in ask.call_args_list
            ],
            [(text, 201, 101, '같은 문구'), (text, 202, 102, '같은 문구')],
        )
        self.assertEqual(
            [(r['reply_to_message']['message_id'], r['text']) for r in self.wire.messages()],
            [(201, '101'), (202, '102')],
        )

    def test_project_order_one_worker_review_original_room_and_duplicate(self):
        text = '셀프배포용 원고 표기 두 가지를 비교해 줘'
        self.office.receive(local_update(101, text))
        self.office.receive(local_update(102, text))
        body = '1안과 2안의 표기 비교'
        def model(role, payload):
            if role == 'elvin-chat':
                return {'delegate':'selfpost-py'}
            self.assertEqual(payload['worker'], 'jean')
            if role == 'project-worker':
                return {'body':body}
            self.assertEqual((role,payload['submission'],payload['sha256']), ('project-review',body,digest(body)))
            return {'verdict':'pass','evidence':'두 표기를 원문과 대조했다.'}
        ask = Mock(side_effect=model)
        self.drain(ask)
        self.assertEqual([c.args[0] for c in ask.call_args_list].count('project-worker'), 1)
        self.assertEqual([c.args[0] for c in ask.call_args_list].count('project-review'), 1)
        (job,) = board_orders(self.path,True)
        (posted,) = self.wire.messages()
        self.assertEqual((job['origin'],job['posted'],job['sha']),(101,posted['message_id'],digest(body)))
        self.assertEqual((posted['chat']['id'],posted['reply_to_message']['message_id']), (self.room.chat,101))
        self.assertIn(job['ticket'],posted['text'])

    def test_explicit_project_rejection_and_ambiguous_send(self):
        self.office.receive(local_update(201,'네이버쇼핑: 가격 표기 확인'))
        ask=Mock(side_effect=[{'body':'확인 불가'},{'verdict':'reject','evidence':'원본 없음'}])
        self.office.process_one(ask,self.wire)
        self.assertEqual(ask.call_args_list[0].args[1]['worker'],'sasha')
        post=self.wire.send_message
        def lost(*args, **kwargs):
            post(*args, **kwargs)
            raise TimeoutError()
        with patch.object(self.wire,'send_message', side_effect=lost), self.assertRaises(TimeoutError):
            self.drain(ask)
        self.drain(ask)
        (posted,) = self.wire.messages()
        self.assertIn('검수 반려',posted['text'])
        self.assertEqual(board_orders(self.path,True)[0]['state'],'unconfirmed')

    def test_unsupported_product_specs_override_a_model_pass(self):
        self.office.receive(local_update(82,'네이버쇼핑: 무지 노트 상품 제목 두 개를 작성해 줘'))
        self.drain(Mock(side_effect=[{'body':'무지 노트 A5\n무지 노트 100매'},
                                     {'verdict':'pass','evidence':'두 제목 확인'}]))
        job, = board_orders(self.path,True)
        self.assertEqual(job['verdict'],'reject')
        self.assertIn('100매', job['evidence'])
        self.assertIn('A5', self.wire.messages()[0]['text'])

    def test_one_trial_and_receipt_through_restart_and_concurrent_duplicate(self):
        self.office.receive(local_update(41))
        with concurrent.futures.ThreadPoolExecutor(3) as pool:
            self.assertEqual(
                list(pool.map(self.office.receive, [local_update(41), local_update(42)])), ['duplicate'] * 2
            )
        ask = Mock(side_effect=answer)
        self.drain(ask)
        self.office = Office(self.path, self.room, fixture=True)
        self.assertEqual(self.office.receive(local_update(43)), 'duplicate')
        self.drain(ask)
        self.assertEqual([c.args[0] for c in ask.call_args_list], ['jean', 'team-3', 'elvin-receipt'])
        view = snapshot(self.path, fixture=True)['record']
        self.assertEqual((view['ticket'], view['worker'], view['submission']['body']), (TICKET, 'jean', CSV))
        self.assertEqual(
            [s['kind'] for s in view['stages']],
            ['assigned', 'received', 'started', 'submitted', 'reviewed', 'accepted'],
        )
        self.assertEqual([s['sha256'] for s in view['stages'][-3:]], [digest(CSV)] * 3)
        (msg,) = self.wire.messages()
        self.assertEqual((msg['chat']['id'], msg['reply_to_message']['message_id']), (self.room.chat, 41))
        self.assertIn(digest(CSV), msg['text'])
        self.assertEqual(view['reply'], dict(origin=41, posted=msg['message_id'], status='sent'))
        with self.assertRaises(Fault):
            snapshot(self.path)

    def test_wrong_room_edited_forward_bot_and_wrong_review_never_send(self):
        update = local_update()
        for changes in [
            dict(chat={'id': 3, 'type': 'private'}),
            dict(chat={'id': self.room.chat, 'type': 'group'}),
            dict(forward_origin={}),
            dict(from_={'id': self.room.chat, 'is_bot': True}),
            dict(reply_to_message={'message_id': 12, 'chat': {'id': 3}}),
        ]:
            if 'from_' in changes:
                changes['from'] = changes.pop('from_')
            self.assertEqual(
                self.office.receive({**update, 'message': {**update['message'], **changes}}), 'ignored'
            )
        self.assertEqual(self.office.receive(dict(update_id=9, edited_message=update['message'])), 'ignored')
        self.drain()
        self.assertIsNone(snapshot(self.path, fixture=True)['record'])
        self.office.receive(update)

        def wrong(role, payload, started=None):
            result = answer(role, payload, started)
            if role == 'team-3':
                result['sha256'] = 'other'
            return result

        with self.assertRaises(Fault):
            self.drain(wrong)
        self.drain()
        self.assertEqual(self.wire.messages(), [])
        self.assertEqual(snapshot(self.path, fixture=True)['record']['stages'][-1]['kind'], 'submitted')

    def test_ambiguous_delivery_never_retries(self):
        self.office.receive(local_update())
        self.assertTrue(self.office.process_one(answer, self.wire))
        post = self.wire.send_message

        def lost(*args, **kwargs):
            post(*args, **kwargs)
            raise TimeoutError()

        with patch.object(self.wire, 'send_message', side_effect=lost), self.assertRaises(TimeoutError):
            self.drain()
        self.drain()
        self.assertEqual(len(self.wire.messages()), 1)
        self.assertEqual(snapshot(self.path, fixture=True)['record']['reply']['status'], 'unconfirmed')
        with self.assertRaises(Fault):
            self.office.resume_review(answer)

    def test_resume_only_the_unfinished_model_stage_and_deliver_once(self):
        self.office.receive(local_update(41))
        roles = []
        def fail_on(target):
            def ask(role, payload, started=None):
                roles.append(role)
                result = answer(role, payload, started)
                if role == target:
                    result['sha256'] = 'mismatched submission'
                return result
            return ask

        with self.assertRaises(Fault):
            self.drain(fail_on('team-3'))
        with self.assertRaises(Fault):
            self.office.resume_review(fail_on('elvin-receipt'))
        self.assertEqual(self.wire.messages(), [])
        self.office.resume_review(fail_on(None))
        self.drain()
        with self.assertRaises(Fault):
            self.office.resume_review(fail_on(None))
        self.assertEqual(roles, ['jean', 'team-3', 'team-3', 'elvin-receipt', 'elvin-receipt'])
        record = snapshot(self.path, fixture=True)['record']
        self.assertEqual([s['sha256'] for s in record['stages'][-3:]], [digest(CSV)] * 3)
        (msg,) = self.wire.messages()
        self.assertEqual((msg['chat']['id'], msg['reply_to_message']['message_id']), (self.room.chat, 41))

    def test_pairing_checks_private_owner_and_supports_only_unused_webhook(self):
        api = BotInput('17001:synthetic')
        with patch.object(
            api, 'call', side_effect=[dict(is_bot=True, id=17001, username='test_bot'), dict(url='bound')]
        ):
            with self.assertRaises(Fault):
                api.identity()
        good = local_update(12, '/start test-pair')
        other = local_update(11, '/start incorrect')
        group = {**good, 'message': {**good['message'], 'chat': {'id': 3, 'type': 'group'}}}
        with patch.object(api, 'updates', return_value=[group, other, good]), patch('builtins.print'), patch(
            'office_telegram.secrets.token_urlsafe', return_value='test-pair'
        ):
            self.assertEqual(pair(api, 'test_bot'), (self.room.chat, 13))

    def test_polling_entry_pairs_then_returns_one_result_to_original_and_reopens(self):
        ledger = self.path.with_name('isolated-poll.sqlite3')
        api = Mock(spec=BotInput)
        api.bot = self.room.bot
        api.identity.return_value = 'test_bot'
        unauthorized = local_update(50, '시험 A')
        unauthorized['message']['chat']['id'] = unauthorized['message']['from']['id'] = 999
        updates = [
            [local_update(40, '/start test-pair')],
            [local_update(41), local_update(42), unauthorized],
            KeyboardInterrupt(),
            [local_update(41)],
            KeyboardInterrupt(),
        ]
        api.updates.side_effect = updates
        self.wire.local_fixture = False  # Both Telegram endpoints below are local test doubles.

        def roles(role, payload, started=None):
            return {'tools': 0} if role == '--check' else answer(role, payload, started)

        with patch.dict(os.environ, DSH_INFERHUB_API_KEY='test-only'), patch('builtins.print'), patch(
            'office_telegram.secrets.token_urlsafe', return_value='test-pair'
        ), patch('office_telegram.BotInput', return_value=api), patch(
            'office_telegram.ElvinBotReplies', return_value=self.wire
        ), patch(
            'office_telegram.model_answer', side_effect=roles
        ) as calls:
            for _ in range(2):
                with self.assertRaises(KeyboardInterrupt):
                    serve(token='17001:synthetic', path=ledger)
        record = snapshot(ledger)['record']
        self.assertEqual(record['reply']['origin'], 41)
        self.assertEqual(len(self.wire.messages()), 1)
        self.assertEqual(
            [c.args[0] for c in calls.call_args_list if c.args[0] != '--check'],
            ['jean', 'team-3', 'elvin-receipt'],
        )
        self.assertEqual([c.args[0] for c in api.updates.call_args_list], [0, 41, 51, 0, 42])

    def test_running_receiver_activates_after_office_model_key_is_added(self):
        ledger = self.path.with_name('waiting.sqlite3')
        api = Mock(spec=BotInput)
        api.bot = self.room.bot
        api.updates.side_effect = [[local_update(41)], KeyboardInterrupt()]
        self.wire.local_fixture = False
        def roles(role, payload, started=None):
            return {'tools': 0} if role == '--check' else answer(role, payload, started)
        with patch.dict(os.environ, DSH_INFERHUB_API_KEY=''), patch('builtins.print'), \
                patch('office_telegram.saved_office_secret', side_effect=[None,'synthetic-only']) as vault, \
                patch('office_telegram.BotInput', return_value=api), \
                patch('office_telegram.pair', return_value=(self.room.chat,0)), \
                patch('office_telegram.ElvinBotReplies', return_value=self.wire), \
                patch('office_telegram.model_answer', side_effect=roles), self.assertRaises(KeyboardInterrupt):
            serve(token='17001:synthetic',path=ledger)
        self.assertEqual([call.args for call in vault.call_args_list], [('ScoutOffice/Models/InferHub',)]*2)
        self.assertEqual(snapshot(ledger)['record']['reply']['origin'],41)
        self.assertEqual(len(self.wire.messages()),1)

    def test_existing_desktop_reads_the_new_ledger(self):
        from village_reader import VillageServer
        import http.client
        import threading

        with patch('village_reader.TELEGRAM_DATABASE', self.path.parent / 'fresh.sqlite3'):
            with VillageServer({'index.html': b'<html></html>'}) as server:
                thread = threading.Thread(target=server.handle_request)
                thread.start()
                with closing(http.client.HTTPConnection('127.0.0.1', server.server_port, timeout=5)) as client:
                    client.request('GET', '/api/village/operating-case-a')
                    response = client.getresponse()
                    self.assertEqual(response.status, 200)
                    self.assertEqual(json.load(response), dict(source='operating', record=None))
                thread.join(5)

    def test_desktop_card_for_jean_shows_the_verified_new_bot_receipt(self):
        from playwright.sync_api import expect, sync_playwright
        from village_reader import VillageServer, packaged_files
        import threading

        self.office.receive(local_update(41))
        self.drain()
        self.office.receive(local_update(42,'네이버쇼핑: 문구 점검'))
        self.drain(Mock(side_effect=[{'body':'검토한 문구'},{'verdict':'pass','evidence':'문구 일치'}]))
        self.enterContext(patch('village_reader.board_orders',side_effect=lambda _, **kw: board_orders(self.path,True, **kw)))
        self.enterContext(
            patch('village_reader.telegram_snapshot', side_effect=lambda _, **kw: snapshot(self.path, fixture=True, **kw))
        )
        server = self.enterContext(VillageServer(packaged_files()))
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)
        browser = self.enterContext(sync_playwright()).chromium.launch(channel='chrome', headless=True)
        self.addCleanup(browser.close)
        page = browser.new_page()
        url = f'http://127.0.0.1:{server.server_port}'
        page.route(
            '**/*', lambda route: route.continue_() if route.request.url.startswith(url + '/') else route.abort()
        )
        page.goto(url + '/forest.html')
        card = page.locator('#groups .job').filter(has_text=TICKET)
        expect(card).to_contain_text('장 · 엘빈 인수 완료')
        card.click()
        detail = page.locator('#detailBody')
        expect(detail).to_contain_text(TICKET)
        expect(detail).to_contain_text(digest(CSV))
        expect(detail).to_contain_text('원문 #41에 답글 #1000001 기록')
        page.get_by_role('button',name='상세 기록 닫기').click()
        page.locator('#groups .project-job').click()
        expect(detail).to_contain_text('검토한 문구')
        expect(detail).to_contain_text('원문 #42에 답글 #1000002 기록')


if __name__ == '__main__':
    unittest.main()
