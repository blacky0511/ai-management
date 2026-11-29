import concurrent.futures
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import case_a_route as route
from engine import Fault, ROOT, digest
from harness import Harness
from pc_pilot import RunnerCaseA


class RunnerInboxTests(unittest.TestCase):
    def new_engine(self):
        folder = self.enterContext(tempfile.TemporaryDirectory(dir=ROOT / 'pilot-runs', prefix='runner-case-a-'))
        return RunnerCaseA(Path(folder).name)

    @staticmethod
    def intake(engine, key):
        return engine.intake(route.DIRECTOR, dict(projectId=route.PROJECT, text=route.REQUEST, clientRequestId=key))

    def test_pc_duplicate_across_runner_processes_and_restart(self):
        engine = self.new_engine()
        with Harness(engine, 'local-inbox-runner-test') as pc:
            pc.server()
            with concurrent.futures.ThreadPoolExecutor(2) as pool:
                requests = [dict(projectId=route.PROJECT, text=route.REQUEST, clientRequestId=key)
                            for key in ('first', 'second')]
                futures = [pool.submit(pc.call, 'tasks', request) for request in requests]
                responses = [future.result() for future in futures]
                self.assertEqual([code for code, _ in responses], [200, 200])
                results = [body for _, body in responses]
        restarted = RunnerCaseA(engine.path.parent.name)
        results.append(self.intake(restarted, 'third'))
        self.assertEqual(sum(not r['replayed'] for r in results), 1)
        self.assertEqual({r['task']['id'] for r in results}, {route.TICKET})
        view = restarted.detail(route.DIRECTOR, route.TICKET)
        self.assertEqual(view['task']['state'], 'completed')
        self.assertEqual([e['kind'] for e in view['events']].count('started'), 1)
        [assignment], [artifact], [review], [receipt] = (
            view[k] for k in ('assignments', 'artifacts', 'reviews', 'receipts'))
        self.assertEqual((assignment['employee'], review['reviewer'], receipt['receiver']),
                         (route.WORKER, route.INSPECTOR, route.DIRECTOR))
        self.assertEqual(review['verdict'], 'pass')
        self.assertEqual([m['hop'] for m in view['internalTransfers']], ['assignment', 'submission', 'verdict'])
        for m in view['internalTransfers']:
            self.assertIsNotNone(m['received'])
            self.assertEqual((m['task_id'], m['revision'], m['generation']), (route.TICKET, 1, 1))
        self.assertEqual({digest(artifact['body']), artifact['hash'], review['hash'], receipt['hash']},
                         {'9e5132945ea1335fa57b6b4992e4d18c484d0f8892bbd47d5956005a1873444c'})
        self.assertEqual(view['outbox'], [])

    def test_each_unsafe_recipient_blocks_before_employee_and_errors_stay_local(self):
        for actor in route.MAILBOXES:
            with self.subTest(actor=actor):
                engine = self.new_engine()
                with engine.tx() as db:
                    db.execute("UPDATE case_a_endpoints SET reply_transport='unknown' WHERE actor=?", (actor,))
                with self.assertRaisesRegex(Fault, '전송 차단'):
                    self.intake(engine, 'blocked')
                view = engine.detail(route.DIRECTOR, route.TICKET)
                for key in ('assignments', 'internalTransfers', 'events', 'outbox', 'receipts'):
                    self.assertFalse(view[key])
                with engine.connect() as db:
                    [error] = db.execute('SELECT task_id, recipient FROM case_a_runner_errors')
                    self.assertEqual(tuple(error), (route.TICKET, route.DIRECTOR))

    def test_failed_review_never_falls_back_and_can_resume_with_same_submission(self):
        engine = self.new_engine()
        with engine.tx() as db:
            db.execute("""CREATE TRIGGER offline BEFORE INSERT ON case_a_mail WHEN NEW.hop='verdict'
                          BEGIN SELECT RAISE(ABORT,'local inbox unavailable'); END""")
        with self.assertRaisesRegex(Fault, 'local inbox unavailable'):
            self.intake(engine, 'first')
        view = engine.detail(route.DIRECTOR, route.TICKET)
        self.assertFalse(view['receipts'] or view['reviews'] or view['outbox'])
        self.assertEqual(view['task']['state'], 'review_pending')
        self.assertIsNone(view['internalTransfers'][1]['received'])
        with engine.tx() as db:
            self.assertEqual(db.execute('SELECT actor FROM case_a_runner_errors').fetchone()[0], route.INSPECTOR)
            db.execute('DROP TRIGGER offline')
        self.intake(engine, 'second')
        final = engine.detail(route.DIRECTOR, route.TICKET)
        self.assertEqual([e['kind'] for e in final['events']].count('started'), 1)
        self.assertEqual(final['receipts'][0]['hash'], view['artifacts'][0]['hash'])

    def test_worker_socket_and_process_requests_are_blocked_in_stage_interpreter(self):
        engine = self.new_engine()
        # Enter the same script as the runner. Inject a worker that requests a socket and
        # raises the standard process-launch audit event without spawning any command.
        fixture = """
import runpy, socket, sys
sys.path.insert(0, sys.argv[1])
from pc_pilot import InternalCaseA
def request_io(self, task):
    for operation in (socket.socket, lambda: sys.audit('subprocess.Popen', 'test', [], None, None)):
        try:
            operation()
        except PermissionError:
            continue
        raise AssertionError('external capability available')
    raise RuntimeError('both external capabilities blocked')
InternalCaseA.run_worker = request_io
sys.argv = ['aside_inbox_stage.py', sys.argv[2], 'employee']
runpy.run_path(sys.argv[0], run_name='__main__')
"""
        child = subprocess.run([sys.executable, '-I', '-S', '-B', '-X', 'utf8', '-c', fixture,
                                str(ROOT), engine.path.parent.name], cwd=ROOT, capture_output=True, encoding='utf-8')
        self.assertEqual(child.returncode, 1)
        self.assertEqual(child.stderr.strip(), 'both external capabilities blocked')
        view = engine.detail(route.DIRECTOR, route.TICKET)
        self.assertFalse(view['outbox'] or view['artifacts'] or view['reviews'] or view['receipts'])
        with engine.connect() as db:
            self.assertEqual(db.execute('SELECT message FROM case_a_runner_errors').fetchone()[0], child.stderr.strip())


if __name__ == '__main__':
    unittest.main(verbosity=2)
