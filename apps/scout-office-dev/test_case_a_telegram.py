import concurrent.futures
import json
import sqlite3
import tempfile
import unittest
from dataclasses import replace
from pathlib import Path
from unittest.mock import Mock, call, patch

import case_a_route as route
from case_a_telegram import CaseATelegram, ElvinBotReplies
from case_a_telegram_local import LOCAL_ROOM, LocalTelegram, local_update
from engine import Fault, ROOT
from pc_pilot import InternalCaseA


class TelegramTests(unittest.TestCase):
    def setUp(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory(dir=ROOT / 'pilot-runs')))
        self.name = folder.name
        self.wire = LocalTelegram(folder / 'mock.sqlite3')
        self.ordinary = Mock(return_value={'handled': False})
        self.reopen()

    def reopen(self):
        self.engine = InternalCaseA(self.name)
        self.handler = CaseATelegram(self.engine, LOCAL_ROOM, self.wire)

    def deliver(self, update=None, source=LOCAL_ROOM):
        return self.handler.dispatch(source, update or local_update(), self.ordinary)['status']

    def test_single_receiver_splits_interleaved_dm_messages_before_ordinary_delivery(self):
        before = local_update(70, text='오늘 진행 상황')
        before['message']['reply_to_message'] = {'message_id': 65, 'chat': dict(before['message']['chat'])}
        first = local_update(71)
        after = local_update(72, text='시험 A가 끝나면 어디서 볼 수 있어?')
        repeat = local_update(73, text=route.REQUEST)
        for update in (before, first, after):
            self.handler.dispatch(LOCAL_ROOM, update, self.ordinary)
        self.reopen()
        for update in (first, repeat):
            self.assertEqual(self.deliver(update), 'sent')
        self.assertEqual(self.ordinary.call_args_list, [call(LOCAL_ROOM, before), call(LOCAL_ROOM, after)])
        reply, = self.wire.messages()
        self.assertEqual((reply['chat']['id'], reply['reply_to_message']['message_id']), (LOCAL_ROOM.chat, 71))
        view = self.engine.detail(route.DIRECTOR, route.TICKET)
        self.assertEqual(len(view['assignments']), 1)
        self.assertEqual(sum(event['kind'] == 'started' for event in view['events']), 1)
        submission, = view['artifacts']
        review, = view['reviews']
        receipt, = view['receipts']
        self.assertEqual((review['hash'], receipt['hash']), (submission['hash'], submission['hash']))

    def test_only_this_bot_can_reach_the_ordinary_handoff(self):
        ordinary = local_update(70, text='오늘 진행 상황')
        for other in (replace(LOCAL_ROOM, connection='another-connection'),
                      replace(LOCAL_ROOM, bot=LOCAL_ROOM.bot+1)):
            self.assertEqual(self.deliver(ordinary, other), 'blocked')
        self.ordinary.assert_not_called()
        self.assertEqual(self.wire.messages(), [])
        # Other ordinary conversations on this bot retain their own chat and session.
        other_dm = replace(LOCAL_ROOM, chat=LOCAL_ROOM.chat+1, session='another-session')
        ordinary['message']['chat']['id'] = ordinary['message']['from']['id'] = other_dm.chat
        self.handler.dispatch(other_dm, ordinary, self.ordinary)
        self.ordinary.assert_called_once_with(other_dm, ordinary)

    def test_parallel_redelivery_same_number_one_author_same_bytes_only_first_message(self):
        with patch.object(self.engine, 'advance', side_effect=RuntimeError('interrupted before worker')):
            self.assertEqual(self.deliver(), 'blocked')
        self.assertEqual(self.wire.messages(), [])
        self.reopen()
        with concurrent.futures.ThreadPoolExecutor(4) as pool:
            states = list(pool.map(lambda n: self.deliver(local_update(n)), [41, 42, 43, 41]))
        self.assertTrue(set(states) <= {'sent', 'waiting', 'unconfirmed'}, states)
        self.assertIn('sent', states)
        self.reopen()
        self.assertEqual(self.deliver(local_update(44)), 'sent')
        view = self.engine.detail(route.DIRECTOR, route.TICKET)
        self.assertEqual(len(view['assignments']), 1)
        self.assertEqual(sum(e['kind'] == 'started' for e in view['events']), 1)
        self.assertEqual(view['outbox'], [])
        artifact, = view['artifacts']
        review, = view['reviews']
        receipt, = view['receipts']
        self.assertEqual((review['reviewer'], receipt['receiver']), (route.INSPECTOR, route.DIRECTOR))
        self.assertEqual({artifact['hash'], review['hash'], receipt['hash']}, {artifact['hash']})
        reply, = self.wire.messages()
        self.assertEqual((reply['chat']['id'],reply['from']['id'],reply['reply_to_message']['message_id']),
                         (LOCAL_ROOM.chat,LOCAL_ROOM.bot,41))
        for expected in (artifact['hash'], artifact['body'], route.TICKET):
            self.assertIn(expected, reply['text'])
        old_room = replace(LOCAL_ROOM, connection='rebound', bot=119)
        with patch.object(self.wire, 'room', old_room):
            rebound = CaseATelegram(self.engine, old_room, self.wire)
            self.assertEqual(rebound.dispatch(old_room, local_update(45), self.ordinary)['status'], 'blocked')
        self.assertEqual(len(self.wire.messages()), 1)
        self.ordinary.assert_not_called()

    def test_unrelated_traffic_passes_but_wrong_channel_sender_forward_edit_never_fall_back(self):
        update = local_update(text='일반 지시')
        self.assertEqual(self.handler.dispatch(LOCAL_ROOM, update, self.ordinary), {'handled': False})
        self.ordinary.assert_called_once_with(LOCAL_ROOM, update)
        self.ordinary.reset_mock()
        for source in (replace(LOCAL_ROOM, connection='staff'), replace(LOCAL_ROOM, session='worker'),
                       replace(LOCAL_ROOM, bot=1), replace(LOCAL_ROOM, chat=2)):
            self.assertEqual(self.deliver(source=source), 'blocked')
        for fields in ({'chat': {'id': 2, 'type': 'private'}}, {'chat': {'id': LOCAL_ROOM.chat, 'type': 'group'}},
                       {'from': {'id': 2, 'is_bot': False}}, {'from': {'id': LOCAL_ROOM.chat, 'is_bot': True}},
                       {'forward_origin': {}}, {'message_thread_id': 7}, {'text': None, 'caption': '시험 A'}):
            update = local_update()
            update['message'].update(fields)
            self.assertEqual(self.deliver(update), 'blocked')
        update = local_update()
        update['edited_message'] = update.pop('message')
        self.assertEqual(self.deliver(update), 'blocked')
        with self.engine.connect() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM tasks').fetchone()[0], 0)
        self.assertEqual(self.wire.messages(), [])
        self.ordinary.assert_not_called()

    def test_existing_pc_receipt_cannot_be_forwarded_as_a_telegram_result(self):
        self.engine.intake(route.DIRECTOR, dict(projectId=route.PROJECT, text=route.REQUEST, clientRequestId='pc'))
        self.assertEqual(self.deliver(), 'blocked')
        self.assertEqual(self.wire.messages(), [])
        self.ordinary.assert_not_called()

    def test_guest_command_and_edits_to_claimed_message_never_reach_auto_reply(self):
        guest = local_update()
        guest['guest_message'] = guest.pop('message')
        guest['guest_message']['guest_query_id'] = 'fixture-guest'
        self.assertEqual(self.deliver(guest), 'blocked')
        self.assertEqual(self.wire.messages(), [])
        self.assertEqual(self.deliver(), 'sent')
        self.reopen()
        edit = local_update(text='문구 수정')
        edit['edited_message'] = edit.pop('message')
        self.assertEqual(self.deliver(edit), 'ignored')
        self.assertEqual(len(self.wire.messages()), 1)
        self.ordinary.assert_not_called()
        # The same ID in a different chat and an unrelated edit in this room are ordinary.
        edit['edited_message']['chat']['id'] += 1
        self.assertEqual(self.handler.dispatch(LOCAL_ROOM, edit, self.ordinary), {'handled': False})
        edit['edited_message']['chat']['id'] = LOCAL_ROOM.chat
        edit['edited_message']['message_id'] += 1
        self.assertEqual(self.handler.dispatch(LOCAL_ROOM, edit, self.ordinary), {'handled': False})
        self.assertEqual(self.ordinary.call_count, 2)

    def test_unsafe_forwarding_blocks_before_intake_then_can_resume_after_repair(self):
        with self.engine.tx() as db:
            db.execute("UPDATE case_a_endpoints SET forwarding='other' WHERE actor=?", (route.WORKER,))
        self.assertEqual(self.deliver(), 'blocked')
        with self.engine.tx() as db:
            for table in ('tasks','case_a_telegram_reply','case_a_mail'):
                self.assertEqual(db.execute(f'SELECT count(*) FROM {table}').fetchone()[0], 0)
            db.execute("UPDATE case_a_endpoints SET forwarding='disabled' WHERE actor=?", (route.WORKER,))
        self.assertEqual(self.wire.messages(), [])
        self.assertEqual(self.deliver(), 'sent')

    def test_no_acceptance_no_reply_and_damaged_proof_is_blocked(self):
        advance = self.engine.advance
        with patch.object(self.engine, 'advance', side_effect=lambda tid: advance(tid, allowed_states={
                'pending','assigned','session_received','started','review_pending'})):
            self.assertEqual(self.deliver(), 'waiting')
        self.assertEqual(self.wire.messages(), [])
        advance(route.TICKET)
        with self.engine.tx() as db:
            db.execute("UPDATE receipts SET hash='mismatch' WHERE task_id=?", (route.TICKET,))
        self.assertEqual(self.deliver(), 'blocked')
        self.assertEqual(self.wire.messages(), [])
        self.ordinary.assert_not_called()

    def test_uncertain_acceptance_is_reconciled_from_original_reply_without_retry(self):
        send = self.wire.send_message
        def lost_ack(*args, **kwargs):
            send(*args, **kwargs)
            raise TimeoutError()
        with patch.object(self.wire, 'send_message', side_effect=lost_ack) as writes:
            self.assertEqual(self.deliver(), 'unconfirmed')
            self.reopen()
            self.assertEqual(self.deliver(local_update(42)), 'unconfirmed')
            self.assertEqual(writes.call_count, 1)
        reply, = self.wire.messages()
        for fields in ({'text': 'other'}, {'chat': {'type':'private','id':55}},
                       {'reply_to_message': {'chat':reply['chat'],'message_id':42}}, {'from':{'id':99,'is_bot':True}}):
            with self.assertRaises(Fault):
                self.handler.confirm(LOCAL_ROOM, {**reply, **fields})
        self.assertEqual(self.handler.confirm(LOCAL_ROOM, reply), 'sent')
        self.assertEqual(self.deliver(local_update(43)), 'sent')
        with self.assertRaises(Fault):
            self.handler.confirm(LOCAL_ROOM, {**reply, 'message_id': reply['message_id'] + 1})
        self.assertEqual(len(self.wire.messages()), 1)

    def test_crash_before_transport_never_generates_a_false_confirmation_or_second_attempt(self):
        with patch.object(self.wire, 'send_message', side_effect=SystemExit):
            with self.assertRaises(SystemExit):
                self.deliver()
        self.reopen()
        self.assertEqual(self.deliver(), 'unconfirmed')
        self.assertEqual(self.wire.messages(), [])
        with self.engine.tx() as db:
            with self.assertRaises(sqlite3.IntegrityError):
                db.execute('UPDATE case_a_telegram_reply SET origin=55')
        self.ordinary.assert_not_called()

    def test_bot_api_envelope_is_pinned_and_live_sender_rejects_fixture_evidence(self):
        sender = ElvinBotReplies(LOCAL_ROOM, '17001:synthetic')
        params = {'message_id': 41, 'allow_sending_without_reply': False}
        with patch('case_a_telegram.http.client.HTTPSConnection') as connect:
            with self.assertRaises(Fault):
                CaseATelegram(self.engine, LOCAL_ROOM, sender)
            with self.assertRaises(Fault):
                sender.send_message(LOCAL_ROOM, chat_id=7, text='test', reply_parameters=params)
            with self.assertRaises(Fault):
                sender.send_message(LOCAL_ROOM, chat_id=LOCAL_ROOM.chat, text='test',
                                    reply_parameters={**params,'chat_id':7})
            connect.assert_not_called()
            response = connect.return_value.getresponse.return_value
            response.status = 200
            response.read.return_value = b'{"ok":true,"result":{"message_id":51}}'
            result = sender.send_message(LOCAL_ROOM, chat_id=LOCAL_ROOM.chat, text='test', reply_parameters=params)
            self.assertEqual(result, {'message_id':51})
            connect.assert_called_once_with('api.telegram.org', timeout=10)
            request = connect.return_value.request
            self.assertEqual(request.call_args.args, ('POST','/bot17001:synthetic/sendMessage'))
            self.assertEqual(json.loads(request.call_args.kwargs['body']),
                             {'chat_id':LOCAL_ROOM.chat,'text':'test','reply_parameters':params})
            response.status = 307
            with self.assertRaises(Fault):
                sender.send_message(LOCAL_ROOM, chat_id=LOCAL_ROOM.chat, text='test', reply_parameters=params)
            self.assertEqual(request.call_count, 2)  # one POST per invocation, including the redirect response


if __name__ == '__main__':
    unittest.main()
