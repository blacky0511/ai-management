import concurrent.futures
import socket
import sqlite3
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import case_a_route as route
import pc_pilot
from engine import Fault, ROOT, digest
from pc_pilot import InternalCaseA, PilotEngine


class PrivateRouteTests(unittest.TestCase):
    def new_engine(self):
        root = ROOT / 'pilot-runs'
        root.mkdir(exist_ok=True)
        folder = self.enterContext(tempfile.TemporaryDirectory(dir=root))
        return InternalCaseA(Path(folder).name)

    def setUp(self):
        self.engine = self.new_engine()
        self.request = dict(projectId=route.PROJECT, text=route.REQUEST, clientRequestId='case-a')

    def send(self, engine=None, **fields):
        return (engine or self.engine).intake(route.DIRECTOR, {**self.request, **fields})

    def view(self, engine=None):
        return (engine or self.engine).detail(route.DIRECTOR, route.TICKET)

    def test_offline_one_ticket_even_across_keys_workers_and_restart(self):
        forbidden = AssertionError('route attempted network or subprocess access')
        with (patch.object(socket.socket, 'connect', side_effect=forbidden) as sockets,
              patch.object(socket, 'getaddrinfo', side_effect=forbidden) as dns,
              patch.object(subprocess, 'Popen', side_effect=forbidden) as processes,
              patch.object(pc_pilot, 'write_submission', wraps=pc_pilot.write_submission) as worker):
            with concurrent.futures.ThreadPoolExecutor(4) as pool:
                results = list(pool.map(lambda key: self.send(clientRequestId=key), ['a', 'b', 'a', 'c']))
            reopened = InternalCaseA(self.engine.path.parent.name)
            replay = self.send(reopened, clientRequestId='after-reopen')
            self.assertEqual({r['task']['id'] for r in results + [replay]}, {route.TICKET})
            self.assertEqual(sum(not r['replayed'] for r in results), 1)
            self.assertEqual(worker.call_count, 1)
            for call in (sockets, dns, processes):
                call.assert_not_called()
        view = self.view(reopened)
        self.assertEqual(view['task']['state'], 'completed')
        self.assertEqual(view['outbox'], [])
        [assignment], [artifact], [review], [receipt] = (view[k] for k in ('assignments', 'artifacts', 'reviews', 'receipts'))
        self.assertEqual((assignment['employee'], review['reviewer'], receipt['receiver']),
                         (route.WORKER, route.INSPECTOR, route.DIRECTOR))
        self.assertEqual(review['verdict'], 'pass')
        self.assertEqual(artifact['hash'], review['hash'])
        self.assertEqual(review['hash'], receipt['hash'])
        mail = view['internalTransfers']
        self.assertEqual([(m['hop'], m['sender'], m['recipient']) for m in mail],
                         [(hop, *ends) for hop, ends in route.HOPS.items()])
        self.assertEqual([m['sha256'] for m in mail], [route.SOURCE_HASH, artifact['hash'], artifact['hash']])
        for m in mail:
            self.assertEqual((m['task_id'], m['revision'], m['generation']), (route.TICKET, 1, 1))
            self.assertGreaterEqual(m['received'], m['deposited'])
        with reopened.connect() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM inbox').fetchone()[0], 1)
            source, submitted, returned = [r[0] for r in db.execute('SELECT body FROM case_a_mail ORDER BY rowid')]
        self.assertEqual(source.encode(), route.SOURCE.read_bytes())
        self.assertEqual(submitted, returned)
        self.assertEqual(submitted, artifact['body'])

    def test_known_later_risk_blocks_first_delivery_and_missing_proof_survives_restart(self):
        for field, value, endpoint in [
            ('channel', 'telegram', route.WORKER), ('reply_transport', 'unknown', route.INSPECTOR),
            ('forwarding', 'enabled', route.DIRECTOR), ('transport', 'https', route.DIRECTOR),
            ('mailbox', 'live-session', route.WORKER), ('project', 'other', route.INSPECTOR),
        ]:
            with self.subTest(field=field, endpoint=endpoint):
                with self.engine.tx() as db:
                    previous = db.execute(f'SELECT {field} FROM case_a_endpoints WHERE actor=?', (endpoint,)).fetchone()[0]
                    db.execute(f'UPDATE case_a_endpoints SET {field}=? WHERE actor=?', (value, endpoint))
                with self.assertRaisesRegex(Fault, '전송 차단'):
                    self.send()
                self.assertFalse(self.view()['internalTransfers'] or self.view()['assignments'])
                with self.engine.tx() as db:
                    db.execute(f'UPDATE case_a_endpoints SET {field}=? WHERE actor=?', (previous, endpoint))
        with self.engine.tx() as db:
            db.execute('DELETE FROM case_a_endpoints WHERE actor=?', (route.DIRECTOR,))
        with self.assertRaisesRegex(Fault, '명부'):
            self.send(InternalCaseA(self.engine.path.parent.name))
        self.assertFalse(self.view()['events'] or self.view()['outbox'])

    def test_recheck_before_each_handoff_and_resume_from_confirmed_stage(self):
        cases = [
            ('session_received', route.WORKER, 1, 0, 0, 0),
            ('started', route.WORKER, 1, 1, 0, 0),
            ('submit', route.INSPECTOR, 1, 1, 0, 0),
            ('review', route.INSPECTOR, 2, 1, 1, 0),
            ('receipt', route.DIRECTOR, 3, 2, 1, 1),
        ]
        for stage, endpoint, deposits, acknowledgements, artifacts, reviews in cases:
            with self.subTest(stage=stage):
                engine = self.new_engine()
                action = engine.action
                def revoke(actor, tid, step, data):
                    if step == stage:
                        with engine.tx() as db:
                            db.execute("UPDATE case_a_endpoints SET reply_transport='unverified' WHERE actor=?", (endpoint,))
                    return action(actor, tid, step, data)
                with patch.object(engine, 'action', side_effect=revoke):
                    with self.assertRaisesRegex(Fault, '전송 차단'):
                        self.send(engine)
                with self.assertRaisesRegex(Fault, '전송 차단'):
                    self.send(engine)
                view = self.view(engine)
                self.assertEqual(len(view['internalTransfers']), deposits)
                self.assertEqual(sum(m['received'] is not None for m in view['internalTransfers']), acknowledgements)
                self.assertEqual((len(view['artifacts']), len(view['reviews']), len(view['receipts'])),
                                 (artifacts, reviews, 0))
                self.assertFalse(view['outbox'])
                with engine.tx() as db:
                    db.execute("UPDATE case_a_endpoints SET reply_transport='sqlite' WHERE actor=?", (endpoint,))
                self.assertEqual(self.send(engine)['task']['state'], 'completed')
                final = self.view(engine)
                self.assertEqual(len(final['internalTransfers']), 3)
                self.assertEqual(sum(e['kind'] == 'started' for e in final['events']), 1)

    def test_uncertain_other_dispatch_blocks_assignment_before_commit(self):
        claim = self.engine.claim
        def uncertain(actor, data):
            with self.engine.tx() as db:
                db.execute("INSERT INTO outbox(task_id,generation,kind,status) VALUES(?,1,'legacy','unknown')",
                           (route.TICKET,))
            return claim(actor, data)
        with patch.object(self.engine, 'claim', side_effect=uncertain):
            with self.assertRaisesRegex(Fault, '다른 발송 기록'):
                self.send()
        view = self.view()
        self.assertFalse(view['assignments'] or view['internalTransfers'] or view['events'])
        self.assertEqual(view['task']['state'], 'pending')
        with self.assertRaisesRegex(Fault, '다른 발송 기록'):
            self.send(InternalCaseA(self.engine.path.parent.name))

    def test_reopening_never_reinstates_revoked_reviewer_scope(self):
        with self.engine.tx() as db:
            db.execute('DELETE FROM scopes WHERE user_id=? AND project_id=?', (route.INSPECTOR, route.PROJECT))
        with self.assertRaisesRegex(Fault, '권한'):
            self.send(InternalCaseA(self.engine.path.parent.name))
        self.assertFalse(self.view()['internalTransfers'] or self.view()['events'])

    def test_wrong_submitted_bytes_rollback_review_and_return(self):
        action = self.engine.action
        def corrupt(actor, tid, step, data):
            if step == 'review':
                with self.engine.tx() as db:
                    db.execute("UPDATE case_a_mail SET body='other',sha256=? WHERE hop='submission'", (digest('other'),))
            return action(actor, tid, step, data)
        with patch.object(self.engine, 'action', side_effect=corrupt):
            with self.assertRaisesRegex(Fault, 'differs from the submitted revision'):
                self.send()
        view = self.view()
        self.assertEqual(view['task']['state'], 'review_pending')
        self.assertIsNone(view['internalTransfers'][-1]['received'])
        self.assertFalse(view['reviews'] or view['receipts'])

    def test_failed_hq_deposit_rolls_back_team3_ack_and_verdict(self):
        with self.engine.tx() as db:
            db.execute("""CREATE TRIGGER case_a_simulate_full BEFORE INSERT ON case_a_mail WHEN NEW.hop='verdict'
                          BEGIN SELECT RAISE(ABORT, 'fixture disk failure'); END""")
        with self.assertRaises(sqlite3.IntegrityError):
            self.send()
        pending = self.view()
        self.assertEqual(pending['task']['state'], 'review_pending')
        self.assertIsNone(pending['internalTransfers'][1]['received'])
        self.assertFalse(pending['reviews'] or pending['receipts'])
        with self.engine.tx() as db:
            db.execute('DROP TRIGGER case_a_simulate_full')
        with patch.object(pc_pilot, 'write_submission') as worker:
            self.assertEqual(self.send()['task']['state'], 'completed')
            worker.assert_not_called()

    def test_rejected_csv_has_no_elvin_acceptance(self):
        action = self.engine.action
        def faulty_author(actor, tid, step, data):
            if step == 'submit':
                data = {**data, 'body': data['body'].replace('D21', 'D17')}
            return action(actor, tid, step, data)
        with patch.object(self.engine, 'action', side_effect=faulty_author):
            self.assertEqual(self.send()['task']['state'], 'correction_pending')
        view = self.view()
        self.assertEqual(view['reviews'][0]['verdict'], 'reject')
        self.assertEqual(view['artifacts'][0]['hash'], view['reviews'][0]['hash'])
        self.assertEqual([m['hop'] for m in view['internalTransfers']], ['assignment', 'submission'])
        self.assertFalse(view['receipts'] or view['outbox'])

    def test_no_fallback_client_route_or_self_attested_review(self):
        for fields in (dict(channel='telegram'), dict(reply_transport='sqlite'), dict(taskId='other'),
                       dict(text='시험 B'), dict(receiver='fixture-receiver')):
            with self.assertRaises(Fault):
                self.send(**fields)
        with self.assertRaises(Fault):
            self.engine.intake(route.WORKER, self.request)
        with self.assertRaises(Fault):
            PilotEngine(self.engine.path.parent.name)
        with patch.object(route, 'inspect_submission', side_effect=RuntimeError('pause reviewer')):
            with self.assertRaises(RuntimeError):
                self.send()
        t = self.view()['task']
        stamp = {k: t[k] for k in ('revision', 'generation', 'version')}
        for actor, extra in [(route.LEAD, {}), (route.WORKER, {}), (route.INSPECTOR, {'verdict': 'pass'}),
                             (route.INSPECTOR, {'generation': 2}), (route.INSPECTOR, {'forward': 'chat'})]:
            with self.assertRaises(Fault):
                self.engine.action(actor, route.TICKET, 'review', {**stamp, **extra})
        with self.assertRaises(Fault):
            self.engine.dispatch(route.DIRECTOR, {'taskId': route.TICKET})
        view = self.view()
        self.assertFalse(view['reviews'] or view['outbox'] or view['receipts'])
        self.assertEqual(len(view['internalTransfers']), 2)


if __name__ == '__main__':
    unittest.main(verbosity=2)
