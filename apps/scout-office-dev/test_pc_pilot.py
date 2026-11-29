import concurrent.futures
import json
import multiprocessing
import tempfile
import threading
import unittest
import uuid
from pathlib import Path
from unittest.mock import patch

import pc_pilot as pilot
from engine import digest
from harness import Harness


def resume_in_new_process(run, request):
    with Harness(pilot.PilotEngine(run), 'resume-fixture-process') as reopened:
        with patch.object(pilot, 'write_submission', wraps=pilot.write_submission) as execute:
            status, result = reopened.call('tasks', request)
            return status, result, execute.call_count


class PilotTests(unittest.TestCase):
    def setUp(self):
        root = pilot.ROOT / 'pilot-runs'
        root.mkdir(exist_ok=True)
        if self._testMethodName == 'test_duplicate_pc_request':
            run = 'proof-' + uuid.uuid4().hex[:12]
        else:
            run = Path(self.enterContext(tempfile.TemporaryDirectory(dir=root))).name
        self.engine = pilot.PilotEngine(run)
        self.http = self.enterContext(Harness(self.engine, 'pc-fixture-test'))
        self.http.server()  # Create the single owner endpoint before concurrent requests.
        self.request = dict(projectId=pilot.PROJECT, clientRequestId='pc-case-a', text=pilot.REQUEST)

    def ticket(self):
        status, state = self.http.call('state')
        self.assertEqual(status, 200)
        self.assertEqual(len(state['tasks']), 1)
        return state['tasks'][0]

    def detail(self, task):
        status, data = self.http.call('tasks/' + task['id'])
        self.assertEqual(status, 200)
        return data

    def test_duplicate_pc_request(self):
        together = threading.Barrier(2)
        def send(_):
            together.wait(10)
            return self.http.call('tasks', self.request)

        with patch.object(pilot, 'write_submission', wraps=pilot.write_submission) as execute:
            with concurrent.futures.ThreadPoolExecutor(2) as pool:
                replies = list(pool.map(send, range(2)))
            for code, reply in replies:
                self.assertEqual(code, 200, reply)
            self.assertCountEqual([r['replayed'] for _, r in replies], [False, True])
            task = self.ticket()
            self.assertEqual({r['task']['id'] for _, r in replies}, {task['id']})
            with Harness(pilot.PilotEngine(self.engine.path.parent.name), 'reopened-pilot') as reopened:
                code, replay = reopened.call('tasks', self.request)
                self.assertEqual((code, replay['replayed'], replay['task']['id'], replay['task']['state']),
                                 (200, True, task['id'], 'completed'))
            self.assertEqual(execute.call_count, 1)

        view = self.detail(task)
        roster = [p['id'] for p in view['roster'] if p['role'] == 'worker']
        self.assertEqual(len(roster), 3)
        [assignment], [decision] = view['assignments'], view['decisions']
        [artifact], [review], [receipt] = view['artifacts'], view['reviews'], view['receipts']
        self.assertEqual(len(view['council']), 3)
        self.assertIn(assignment['employee'], roster)
        self.assertEqual(assignment['employee'], artifact['author'])
        self.assertEqual((decision['lead'], decision['inspector'], review['reviewer']),
                         (pilot.LEAD, pilot.INSPECTOR, pilot.INSPECTOR))
        self.assertEqual(len({decision['lead'], review['reviewer'], artifact['author']}), 3)
        self.assertCountEqual([e['kind'] for e in view['events']],
                              ['session_received', 'started', 'author_completed'])
        for event in view['events']:
            self.assertEqual((event['task_id'], event['actor'], event['generation']),
                             (task['id'], artifact['author'], assignment['generation']))
        folder = pilot.work_folder(self.engine, task)
        working = (folder / 'candidates.csv').read_bytes()
        self.assertEqual(working, b'draft,content,revision\nD21,C41,2\nD23,C44,1\n')
        self.assertEqual(working, artifact['body'].encode())
        self.assertEqual(json.loads(review['evidence'])['readSha256'], artifact['hash'])
        for row in (artifact, review, receipt):
            self.assertEqual((row['task_id'], row['revision'], row['hash']),
                             (task['id'], 1, digest(working.decode())))
        self.assertEqual((review['verdict'], receipt['receiver'], task['state']), ('pass', pilot.DIRECTOR, 'completed'))
        with self.engine.connect() as db:
            counts = {table: db.execute('SELECT count(*) FROM ' + table).fetchone()[0]
                      for table in ('tasks', 'inbox', 'assignments', 'artifacts', 'reviews', 'receipts')}
            self.assertEqual(set(counts.values()), {1})
            self.assertEqual(db.execute("SELECT status FROM outbox WHERE kind='assignment'").fetchall()[0][0],
                             'fixture_received')
        proof = {'scope': 'local synthetic worker, inspector and recipient', 'project': pilot.PROJECT,
                 'httpReplies': [dict(status=c, replayed=r['replayed'], taskId=r['task']['id']) for c, r in replies],
                 'afterReopen': replay, 'counts': counts, 'workerCalls': execute.call_count,
                 'eligibleWorkers': roster, 'decision': decision, 'assignment': assignment,
                 'events': view['events'], 'artifact': artifact, 'review': review, 'receipt': receipt}
        output = self.engine.path.parent / 'proof.json'
        output.write_text(json.dumps(proof, indent=2, ensure_ascii=False), encoding='utf-8')
        print(f'\n{task["id"]} | {output}', flush=True)

    def test_resume_submits_frozen_bytes_without_reexecution(self):
        with patch.object(self.engine, 'submit_checkpoint', side_effect=OSError('interrupted before submit')):
            self.assertEqual(self.http.call('tasks', self.request)[0], 500)
        task = self.ticket()
        self.assertEqual(task['state'], 'started')
        folder = pilot.work_folder(self.engine, task)
        original = (folder / 'candidates.csv').read_bytes()
        (folder / 'candidates.csv').write_bytes(b'edited after worker check')
        self.http.close()
        with concurrent.futures.ProcessPoolExecutor(1, mp_context=multiprocessing.get_context('spawn')) as pool:
            future = pool.submit(resume_in_new_process, self.engine.path.parent.name, self.request)
            status, result, worker_calls = future.result(timeout=30)
        self.assertEqual(worker_calls, 0)
        self.assertEqual((status, result['task']['state'], result['task']['id']), (200, 'completed', task['id']))
        view = self.detail(task)
        self.assertEqual(view['artifacts'][0]['body'].encode(), original)
        self.assertEqual(view['reviews'][0]['hash'], digest(original.decode()))

    def test_uncertain_start_waits_without_rerun(self):
        with patch.object(pilot, 'write_submission', side_effect=OSError('interrupted before checkpoint')) as execute:
            self.assertEqual(self.http.call('tasks', self.request)[0], 500)
            code, replay = self.http.call('tasks', self.request)
            self.assertEqual((code, replay['pilotStatus']), (200, 'awaiting_worker_checkpoint'))
            self.assertEqual(execute.call_count, 1)
        view = self.detail(self.ticket())
        self.assertEqual(len(view['assignments']), 1)
        self.assertFalse(view['artifacts'] or view['reviews'] or view['receipts'])

    def test_checkpoint_must_match_ticket_generation_owner_and_bytes(self):
        with patch.object(self.engine, 'submit_checkpoint', side_effect=OSError('pause after freeze')):
            self.assertEqual(self.http.call('tasks', self.request)[0], 500)
        task = self.ticket()
        file = pilot.work_folder(self.engine, task) / 'submission.json'
        original = json.loads(file.read_bytes())
        for change in (dict(taskId='another-ticket'), dict(revision=2), dict(generation=2),
                       dict(author='fixture-worker-b'), dict(body='changed after freeze')):
            with self.subTest(change=change):
                file.write_text(json.dumps({**original, **change}), encoding='utf-8')
                self.assertEqual(self.http.call('tasks', self.request)[0], 409)
                self.assertFalse(self.detail(task)['artifacts'])
        file.write_text(json.dumps(original), encoding='utf-8')
        self.assertEqual(self.http.call('tasks', self.request)[1]['task']['state'], 'completed')

    def test_review_reads_exact_bytes_and_rejects_wrong_roles_and_hash(self):
        with patch.object(pilot, 'inspect_submission', side_effect=OSError('reviewer interrupted')):
            self.assertEqual(self.http.call('tasks', self.request)[0], 500)
        task = self.ticket()
        view = self.detail(task)
        [artifact] = view['artifacts']
        route = f"tasks/{task['id']}/review"
        stamp = {key: task[key] for key in ('revision', 'version', 'generation')}
        decision = dict(**stamp, hash=artifact['hash'], verdict='pass', evidence='fixture negative test')
        for actor in (task['owner'], pilot.LEAD, 'fixture-reviewer-1'):
            self.assertEqual(self.http.call(route, decision, actor)[0], 403)
        for bad_stamp in (dict(hash='0' * 64), dict(revision=2)):
            self.assertEqual(self.http.call(route, {**decision, **bad_stamp}, pilot.INSPECTOR)[0], 409)
        self.assertEqual(self.http.call(f"tasks/{task['id']}/complete", stamp)[0], 409)
        self.assertFalse(self.detail(task)['reviews'])
        (pilot.work_folder(self.engine, task) / 'candidates.csv').write_bytes(b'changed after submit')
        self.assertEqual(self.http.call('tasks', self.request)[1]['task']['state'], 'completed')
        self.assertEqual(self.detail(task)['reviews'][0]['hash'], artifact['hash'])

    def test_valid_digest_with_wrong_contents_is_rejected(self):
        write = pilot.write_submission
        def submit_wrong_csv(folder, task):
            write(folder, task)
            path = folder / 'submission.json'
            record = json.loads(path.read_bytes())
            record['body'] = record['body'].replace('D21', 'D17')
            record['sha256'] = digest(record['body'])
            path.write_text(json.dumps(record), encoding='utf-8')

        with patch.object(pilot, 'write_submission', side_effect=submit_wrong_csv) as execute:
            for _ in range(2):
                code, result = self.http.call('tasks', self.request)
                self.assertEqual((code, result['task']['state']), (200, 'correction_pending'))
            self.assertEqual(execute.call_count, 1)
        view = self.detail(self.ticket())
        self.assertEqual(view['reviews'][0]['verdict'], 'reject')
        self.assertEqual(view['artifacts'][0]['hash'], view['reviews'][0]['hash'])
        self.assertFalse(view['receipts'])

    def test_keys_scope_and_parallel_project_work(self):
        # Keep three *different* jobs executing simultaneously. The fourth has no slot.
        barrier = threading.Barrier(4)
        release = threading.Event()
        write = pilot.write_submission
        def hold(folder, task):
            barrier.wait(10)
            if not release.wait(10):
                raise TimeoutError('test did not release fixture worker')
            write(folder, task)
        def send(key):
            return self.http.call('tasks', {**self.request, 'clientRequestId': key})

        with patch.object(pilot, 'write_submission', side_effect=hold):
            with concurrent.futures.ThreadPoolExecutor(3) as pool:
                jobs = [pool.submit(send, f'case-{i}') for i in range(3)]
                try:
                    barrier.wait(10)
                    code, waiting = send('case-3')
                    self.assertEqual((code, waiting['pilotStatus']), (200, 'waiting_for_worker'))
                finally:
                    release.set()
                results = [j.result() for j in jobs]
        self.assertTrue(all(c == 200 and r['task']['state'] == 'completed' for c, r in results))
        self.assertEqual(len({r['task']['owner'] for _, r in results}), 3)
        self.assertEqual(send('case-3')[1]['task']['id'], waiting['task']['id'])
        self.assertEqual(self.detail(waiting['task'])['task']['state'], 'completed')
        for invalid in (dict(projectId='ai-management'), dict(text='실제 외부 전송'), dict(instructions='publish')):
            self.assertEqual(self.http.call('tasks', {**self.request, **invalid})[0], 400)
        conflict = {**self.request, 'clientRequestId': 'case-0', 'text': '같은 키로 바뀐 원고'}
        self.assertEqual(self.http.call('tasks', conflict)[0], 409)
        self.assertEqual(self.http.call('tasks', self.request, actor='fixture-worker-b')[0], 403)


if __name__ == '__main__':
    unittest.main(verbosity=2)
