import json
import os
import tempfile
import threading
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest.mock import patch

import code_council as council
import code_jobs as jobs
import code_models
from code_office import CodeOffice, ELVIN, LEADS, OWNER, PROJECT, WORKER
from engine import Engine, Fault, ROOT, digest
from harness import Harness


class CodeOfficeTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(dir=ROOT / 'test-runs')
        self.addCleanup(folder.cleanup)
        self.model_home = Path(folder.name) / 'codex'
        self.model_home.mkdir()
        models = []
        for name, levels, visibility in [('gpt-6.2-astra', ['high', 'ultra'], 'list'),
                                         ('gpt-6-luna', ['low', 'medium'], 'list'),
                                         ('gpt-hidden', ['high'], 'hide')]:
            models.append({'slug': name, 'display_name': name, 'visibility': visibility,
                           'default_reasoning_level': levels[0],
                           'supported_reasoning_levels': [{'effort': level} for level in levels]})
        (self.model_home / 'models_cache.json').write_text(json.dumps({'models': models}), encoding='utf-8')
        self.enterContext(patch.dict(os.environ, CODEX_HOME=str(self.model_home)))
        self.office = CodeOffice(Path(folder.name) / 'office.sqlite3')

    def request(self, name, key=None, instructions=''):
        return dict(projectId=PROJECT, clientRequestId=key or name, text=name, instructions=instructions)

    def send(self, name, key=None, instructions=''):
        task = self.office.intake(OWNER, self.request(name, key, instructions))['task']
        return self.office.detail(OWNER, task['id'])

    def assert_completed(self, detail):
        self.assertEqual(detail['task']['state'], 'completed', detail['audit'][-1]['detail'])
        [assignment], [artifact], [review], [receipt] = (detail[k] for k in ('assignments','artifacts','reviews','receipts'))
        self.assertEqual((assignment['employee'], artifact['author'], review['reviewer'], receipt['receiver']),
                         (WORKER, WORKER, LEADS[1], ELVIN))
        self.assertEqual({digest(artifact['body']), review['hash'], receipt['hash']}, {artifact['hash']})
        self.assertTrue(all(r['task_id'] == detail['task']['id'] for r in (assignment, artifact, review, receipt)))
        self.assertEqual(detail['outbox'], [])

    def assert_council(self, detail, disputed=()):
        self.assertEqual({r['reviewer'] for r in detail['council']}, set(LEADS))
        opinions = [e for e in detail['audit'] if e['kind'] == 'independent_opinion']
        self.assertEqual(len(opinions), 2)
        self.assertEqual(len({json.loads(e['detail'])['snapshot'] for e in opinions}), 1)
        self.assertEqual({json.loads(e['detail'])['requestedModel']['family'] for e in opinions}, {'GPT', 'DeepSeek'})
        requested, = [e for e in detail['audit'] if e['kind'] == 'council_requested']
        self.assertLess(requested['id'], min(e['id'] for e in opinions))
        decision, = [e for e in detail['audit'] if e['kind'] == 'council_decision']
        self.assertEqual(decision['actor'], ELVIN)
        self.assertLess(max(e['id'] for e in opinions), decision['id'])
        discussions = [e for e in detail['audit'] if e['kind'] == 'issue_discussion']
        self.assertEqual([json.loads(e['detail'])['topic'] for e in discussions], list(disputed))
        for discussion in discussions:
            self.assertLess(max(e['id'] for e in opinions), discussion['id'])
            self.assertLess(discussion['id'], decision['id'])
        for r in detail['council']:
            self.assertEqual(set(json.loads(r['cross_review'] or '{}')), set(disputed))
        self.assertTrue(all(e['id'] > decision['id'] for e in detail['audit']
                            if e['kind'] in ('assignment', 'owner_request')))

    def test_model_choices_persist_and_pending_task_keeps_its_original_pair(self):
        first = {'gpt': 'gpt-6-luna', 'effort': 'medium', 'deepseek': code_models.FLASH}
        second = {'gpt': 'gpt-6.2-astra', 'effort': 'ultra', 'deepseek': code_models.MAX}
        with self.assertRaises(Fault):
            self.office.model(WORKER, {'modelSelection': first})
        self.office.model(OWNER, {'modelSelection': first})
        reopened = CodeOffice(self.office.path)
        self.assertEqual(reopened.overview(OWNER)['codeModels']['selected'], first)
        held = self.send('환불 반올림 정책 결정')
        self.assertEqual(held['modelSelection'], first)
        self.office.model(OWNER, {'modelSelection': second})
        task = held['task']
        stamp = {key: task[key] for key in ('version', 'revision', 'generation')}
        closed = reopened.action(OWNER, task['id'], 'owner-choice', dict(stamp, choice='원 단위 절사'))
        self.assert_completed(closed)
        self.assertEqual(json.loads(closed['assignments'][0]['model_snapshot']), first)
        self.assertEqual(self.send('코드 시험 B')['modelSelection'], second)
        req = {**self.request('코드 시험 A'), 'modelSelection': first}
        original = self.office.intake(OWNER, req)
        self.assertEqual(self.office.intake(OWNER, req)['task']['id'], original['task']['id'])
        with self.assertRaises(Fault):
            self.office.intake(OWNER, {**req, 'modelSelection': second})
        self.assertEqual(self.office.overview(OWNER)['codeModels']['selected'], second)

    def test_model_validation_rejects_unsupported_combinations_before_assignment(self):
        for choice in ({'gpt':'gpt-hidden','effort':'high','deepseek':code_models.MAX},
                       {'gpt':'gpt-6-luna','effort':'ultra','deepseek':code_models.MAX},
                       {'gpt':'gpt-6-luna','effort':'low','deepseek':'other'},
                       {'gpt':'gpt-6-luna','effort':'low','deepseek':code_models.FLASH,'provider':'another'},
                       None):
            with self.subTest(choice=choice), self.assertRaises(Fault):
                self.office.intake(OWNER, {**self.request('코드 시험 A'), 'modelSelection': choice})
        with self.office.connect() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM tasks').fetchone()[0], 0)

    def test_resume_preexisting_three_lead_record(self):
        # Reproduce the earlier on-disk schema and two already collected ballots.
        with self.office.tx() as db:
            db.execute('ALTER TABLE code_councils DROP COLUMN selection')
        def previous_intake(db, task, payload):
            job = jobs.plan_request(task['original'], payload['instructions'])
            snapshot = self.office.files(db)
            db.execute('INSERT INTO code_councils(task_id,snapshot) VALUES(?,?)', (task['id'], json.dumps(snapshot)))
            for index, lead in enumerate(council.LEGACY_LEADS[:2]):
                opinion = council.independent_opinion(job, snapshot, index)
                db.execute("INSERT INTO council(task_id,revision,reviewer,opinion,cross_review) VALUES(?,1,?,?,'')",
                           (task['id'], lead, json.dumps(opinion)))
            self.office.hold(db, task, 'legacy test')
        with patch.object(self.office, 'record_intake', side_effect=previous_intake):
            task = Engine.intake(self.office, OWNER, {**self.request('금액 표시 점검'), 'receiver': ELVIN})['task']
        reopened = CodeOffice(self.office.path)
        with patch.object(council, 'independent_opinion', wraps=council.independent_opinion) as retried:
            result = reopened.action(OWNER, task['id'], 'resume', {})
        self.assert_completed(result)
        self.assertEqual(retried.call_count, 1)
        self.assertIsNone(result['modelSelection'])
        self.assertEqual({row['reviewer'] for row in result['council']}, set(council.LEGACY_LEADS))

    def test_http_overlapping_employee_work_and_partial_wait(self):
        a_started, b_started, release_a, release_b = (threading.Event() for _ in range(4))
        original_write = Path.write_bytes
        working_files = {}
        def hold_after_edit(path, content):
            count = original_write(path, content)
            for part, started, release in ((jobs.AMOUNT, a_started, release_a), (jobs.GUIDE, b_started, release_b)):
                if path.name == part.file and content == part.output(jobs.INITIAL[part.file]).encode():
                    working_files[part.file] = path
                    started.set()
                    if not release.wait(10):
                        raise TimeoutError(part.name)
            return count

        with Harness(self.office) as http, patch.object(Path, 'write_bytes', hold_after_edit), ThreadPoolExecutor(2) as pool:
            http.server()
            def send(letter):
                code, result = http.call('tasks', self.request('코드 시험 ' + letter))
                self.assertEqual(code, 200, result)
                return result['task']['id']
            a = pool.submit(send, 'A')
            try:
                self.assertTrue(a_started.wait(5))
                b = pool.submit(send, 'B')
                self.assertTrue(b_started.wait(5))
                self.assertEqual(len({p.parent for p in working_files.values()}), 2)
                for part in (jobs.AMOUNT, jobs.GUIDE):
                    self.assertEqual(working_files[part.file].read_bytes(), part.output(jobs.INITIAL[part.file]).encode())
                c = send('C')
                office = CodeOffice(self.office.path)  # Independent connection while both employee assignments are active.
                before = office.detail(OWNER, c)
                self.assertEqual([p['state'] for p in before['codeParts']], ['waiting', 'done'])
                [blocker] = before['codeParts'][0]['blockers']
                self.assertEqual(blocker['files'], ['pricing.py'])
                self.assertEqual(before['codeParts'][0]['scope'], {'pricing.py': 'read', 'refund.py': 'write'})
                with office.connect() as db:
                    active = db.execute("SELECT count(*),count(DISTINCT owner) FROM tasks WHERE state='started'").fetchone()
                    self.assertEqual(tuple(active), (3, 1))
                self.assertEqual(send('C'), c)
                release_a.set()
                self.assertEqual(a.result(5), blocker['task'])
                self.assertFalse(b.done())  # C resumes as soon as A finishes; B is still executing.
                after = office.detail(OWNER, c)
                self.assert_completed(after)
                self.assertEqual(sum(e['kind'] == 'part_started' for e in after['audit']), 2)
                with office.connect() as db:
                    refund = jobs.fixture_module('refund', office.files(db)).refund
                    self.assertEqual((refund(7, 3), refund(7, -2)), (21, 0))
            finally:
                release_a.set()
                release_b.set()
            for tid in (a.result(), b.result()):
                self.assert_completed(office.detail(OWNER, tid))
            self.assert_council(after)
            self.assertFalse(any(e['kind']=='owner_request' for e in after['audit']))

    def test_triage_uses_evidence_and_independent_review(self):
        for name in ('코드 시험 A', '코드 시험 B', '환불 계산 경로 찾기', '공용 계산 구조 검토'):
            detail = self.send(name)
            self.assert_completed(detail)
            self.assert_council(detail)
            self.assertNotIn('ownerRequest', detail)
        detail = self.send('표시 오류 원인 조사')
        self.assert_completed(detail)
        self.assert_council(detail, ('화면 부호 보존',))
        fixed = self.send('표시 오류 원인 조사', 'check-after-fix')
        self.assert_completed(fixed)
        self.assert_council(fixed)

    def test_policy_only_owner_and_one_decision_on_replay(self):
        detail = self.send('환불 반올림 정책 결정')
        task = detail['task']
        self.assertEqual(task['state'], 'owner_decision')
        self.assertFalse(detail['assignments'] or detail['codeParts'])
        self.assert_council(detail)
        self.assertIn(detail['ownerRequest']['recommendation'], detail['ownerRequest']['choices'])
        data = {k: task[k] for k in ('version','revision','generation')}
        data['choice'] = '원 단위 절사'
        tid = task['id']
        for actor in (ELVIN, WORKER, LEADS[1]):
            with self.assertRaises(Fault):
                self.office.action(actor, tid, 'owner-choice', data)
        for change in ({'version': 0}, {'choice': '임의 입력'}):
            with self.assertRaises(Fault):
                self.office.action(OWNER, tid, 'owner-choice', {**data, **change})
        self.assertEqual(CodeOffice(self.office.path).detail(OWNER, tid)['task']['state'], 'owner_decision')
        self.assert_completed(self.office.action(OWNER, tid, 'owner-choice', data))
        replay = self.office.action(OWNER, tid, 'owner-choice', data)
        self.assert_completed(replay)
        self.assertEqual(sum(e['kind'] == 'owner_choice' for e in replay['audit']), 1)
        self.assertIn(data['choice'], replay['artifacts'][0]['body'])
        with self.assertRaises(Fault):
            self.office.action(OWNER, tid, 'owner-choice', {**data, 'choice':'원 단위 반올림'})

    def test_minority_counterexample_becomes_assigned_fix_and_acceptance_test(self):
        # Initially the request has a read-only trace and no code edit.
        self.assertEqual(jobs.JOBS['금액 표시 점검'].parts, (jobs.DISPLAY_TRACE,))
        rendezvous = threading.Barrier(2)
        original = council.independent_opinion
        def independent(job, files, perspective):
            with self.assertRaises(TypeError):
                files['display.py'] = 'different source'
            rendezvous.wait(timeout=3)
            return original(job, files, perspective)
        with patch.object(council, 'independent_opinion', side_effect=independent), \
             patch.object(council, 'reconsider', wraps=council.reconsider) as debate:
            detail = self.send('금액 표시 점검')
        self.assertEqual({call.args[:2] for call in debate.call_args_list}, {(lead, '화면 부호 보존') for lead in LEADS})
        self.assertEqual(debate.call_count, 2)
        self.assert_completed(detail)
        self.assert_council(detail, ('화면 부호 보존',))
        directive = detail['directive']
        self.assertEqual(directive['work'], [jobs.DISPLAY_TRACE.name, jobs.DISPLAY.name])
        finding, = directive['findings']
        self.assertEqual(finding, {'topic': '화면 부호 보존', 'reportedBy': [LEADS[1]],
                                   'failed': [{'input': -7, 'expected': -7, 'actual': 7}]})
        self.assertEqual(directive['discussions'][0]['positions'], dict(zip(LEADS, ('유지','수정'))))
        self.assertIn('기대 -7', detail['decisions'][0]['evidence'])
        self.assertEqual([p['name'] for p in detail['codeParts']], directive['work'])
        self.assertEqual(directive['authority'], 'elvin')
        self.assertNotIn('ownerRequest', detail)
        review = json.loads(detail['reviews'][0]['evidence'])
        self.assertEqual(review['submissionHash'], detail['receipts'][0]['hash'])
        self.assertIn({'input': -7, 'expected': -7, 'actual': -7}, review['acceptanceTests']['화면 부호 보존'])
        self.assert_council(self.send('금액 표시 점검'), ('화면 부호 보존',))

    def test_dissent_from_any_seat_and_unanimous_failure(self):
        job = jobs.JOBS['금액 표시 점검']
        for reporters in ((0,), (1,), (0, 1)):
            with self.subTest(reporters=reporters):
                votes = {lead: council.independent_opinion(job, jobs.INITIAL, 2 if index in reporters else 0)
                         for index, lead in enumerate(LEADS)}
                directive = council.resolve(job, jobs.INITIAL, votes)
                self.assertEqual(directive['work'], [jobs.DISPLAY_TRACE.name, jobs.DISPLAY.name])
                self.assertEqual(directive['findings'][0]['reportedBy'], [LEADS[i] for i in reporters])
                self.assertEqual(len(directive['discussions']), int(len(reporters) != 2))

    def test_unreproduced_minority_does_not_expand_scope(self):
        self.send('표시 오류 원인 조사')  # Both source paths now preserve signs.
        original = council.independent_opinion
        def claim_failure(job, files, perspective):
            vote = original(job, files, perspective)
            if perspective == 2:
                vote['화면 부호 보존'] = {'position': '수정', 'evidence': [{'input': -23, 'actual': 23, 'expected': -23}]}
            return vote
        with patch.object(council, 'independent_opinion', side_effect=claim_failure):
            detail = self.send('금액 표시 점검')
        self.assert_council(detail, ('화면 부호 보존',))
        self.assert_completed(detail)
        self.assertEqual(detail['directive']['findings'], [])
        self.assertEqual(detail['directive']['work'], [jobs.DISPLAY_TRACE.name])
        discussion, = detail['directive']['discussions']
        self.assertIn({'input': -23, 'actual': -23, 'expected': -23}, discussion['retest'])
        self.assertEqual(discussion['resolution'], '유지')

    def test_incomplete_council_resumes_only_missing_opinion_on_original_snapshot(self):
        original = council.independent_opinion
        def missing(job, files, perspective):
            if perspective == 2:
                raise OSError('로컬 의견 생성 중단')
            return original(job, files, perspective)
        with patch.object(council, 'independent_opinion', side_effect=missing):
            held = self.send('금액 표시 점검')
        self.assertEqual(held['task']['state'], 'elvin_review')
        self.assertEqual(len(held['council']), 1)
        self.assertFalse(held['assignments'] or held['decisions'] or held['directive'])
        self.assertNotIn('ownerRequest', held)
        with self.office.tx() as db:
            db.execute("UPDATE code_files SET body=? WHERE path='display.py'", (jobs.DISPLAY.output(jobs.INITIAL['display.py']),))
        reopened = CodeOffice(self.office.path)
        with patch.object(council, 'independent_opinion', wraps=original) as retried:
            detail = reopened.action(OWNER, held['task']['id'], 'resume', {})
        self.assertEqual(retried.call_count, 1)
        job, snapshot, index = retried.call_args.args
        self.assertEqual((snapshot['display.py'], index), (jobs.INITIAL['display.py'], 2))
        self.assert_completed(detail)
        self.assert_council(detail, ('화면 부호 보존',))

    def test_failed_minority_acceptance_blocks_receipt_on_frozen_submission(self):
        original_finalize = self.office.finalize
        class StopBeforeReview(Exception):
            pass
        def stop(task):
            if task['state'] == 'review_pending':
                raise StopBeforeReview
            original_finalize(task)
        with patch.object(self.office, 'finalize', side_effect=stop), self.assertRaises(StopBeforeReview):
            self.send('금액 표시 점검')
        # Even with a good current workspace, a bad regression test on the submitted source must block receipt.
        original_run = council.Check.run
        def regression(check, files, values):
            results = original_run(check, files, values)
            if check.module == 'display':
                self.assertEqual(files['display.py'], jobs.DISPLAY.output(jobs.INITIAL['display.py']))
                self.assertEqual(files['ledger.py'], jobs.INITIAL['ledger.py'])
                for result in results:
                    if result['input'] < 0:
                        result['actual'] = 7
            return results
        with self.office.tx() as db:
            db.execute("UPDATE code_files SET body='changed after submission' WHERE path='ledger.py'")
            tid = db.execute('SELECT id FROM tasks').fetchone()[0]
        with patch.object(council.Check, 'run', regression):
            self.office.drain()
        detail = self.office.detail(OWNER, tid)
        self.assertEqual(detail['task']['state'], 'elvin_review')
        self.assertFalse(detail['receipts'] or detail['reviews'])
        self.assertNotIn('ownerRequest', detail)

    def test_combined_work_dedupes_and_unrecognized_scope_never_executes(self):
        spec = json.dumps({'업무': ['코드 시험 B', '코드 시험 A', '코드 시험 A']}, ensure_ascii=False)
        detail = self.send('금액과 안내 수정', 'multi', spec)
        self.assert_completed(detail)
        self.assertEqual(len(detail['codeParts']), 2)
        with self.assertRaises(Fault):
            self.send('금액과 안내 수정', 'multi', json.dumps({'업무':['코드 시험 B']}))
        for bad in ('외부 발송', '{"업무":["../external.py"]}', '{"업무":["코드 시험 A"],"직접승인":true}'):
            with self.assertRaises(Fault):
                self.send('임의 지시', instructions=bad)
        with self.office.connect() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM tasks').fetchone()[0], 1)
        with self.assertRaises(Fault):
            Engine(self.office.path, fixture=True)

    def test_changed_scope_and_bad_worker_result_go_only_to_elvin(self):
        original = jobs.perform
        def change_base(part, files):
            with self.office.tx() as db:
                db.execute("UPDATE code_files SET body=body || '!' WHERE path='guide.txt'")
            return original(part, files)
        with patch.object(jobs, 'perform', side_effect=change_base):
            held = self.send('코드 시험 B')
        self.assertEqual(held['task']['state'], 'elvin_review')
        self.assertEqual(sum(e['kind'] == 'scope_replanned' and e['actor'] == ELVIN for e in held['audit']), 1)
        self.assertNotIn('ownerRequest', held)
        self.assertFalse(held['reviews'] or held['receipts'])
        with patch.object(jobs, 'perform', return_value='invalid candidate'):
            held = self.send('코드 시험 A')
        self.assertEqual(held['task']['state'], 'elvin_review')
        self.assertNotIn('ownerRequest', held)
        with self.office.connect() as db:
            self.assertEqual(self.office.files(db)['pricing.py'], jobs.INITIAL['pricing.py'])

    def test_elvin_replans_a_changed_input_without_owner_or_second_council(self):
        original = jobs.perform
        calls = []
        def change_once(part, files):
            if not calls:
                with self.office.tx() as db:
                    db.execute("UPDATE code_files SET body='도움말 / ' || body WHERE path='guide.txt'")
            calls.append(files[part.file])
            return original(part, files)
        with patch.object(jobs, 'perform', side_effect=change_once):
            detail = self.send('코드 시험 B')
        self.assert_completed(detail)
        self.assertEqual(len(calls), 2)
        self.assertIn('도움말 / 주문 안내', detail['artifacts'][0]['body'])
        self.assert_council(detail)
        self.assertFalse(any(e['kind']=='owner_request' for e in detail['audit']))

    def test_transitive_and_new_imports_are_reserved_and_dynamic_is_held(self):
        files = dict(jobs.INITIAL, **{'feature.py':'from refund import refund\n'})
        change = jobs.Part('참조 변경', 'feature.py', 'from refund import refund', 'from display import shown')
        self.assertEqual(jobs.footprint(change, files),
                         dict.fromkeys(('refund.py','pricing.py','display.py','ledger.py'),'read') | {'feature.py':'write'})
        with self.office.tx() as db:
            db.execute("UPDATE code_files SET body=? WHERE path='refund.py'", ("__import__('unknown')\n",))
        held = self.send('환불 계산 경로 찾기')
        self.assertEqual(held['task']['state'], 'elvin_review')
        self.assertFalse(held['receipts'])
        self.assertNotIn('ownerRequest', held)

    def test_budget_access_and_delivery_only_record_owner_decision(self):
        for name in ('추가 비용 승인 검토', '권한 확대 승인 검토', '외부 발송 승인 검토'):
            detail = self.send(name)
            self.assertEqual(detail['task']['state'], 'owner_decision')
            self.assert_council(detail)
            self.assertFalse(detail['assignments'] or detail['outbox'])
            task = detail['task']
            choice = detail['ownerRequest']['choices'][-1]
            stamp = {k: task[k] for k in ('version', 'revision', 'generation')}
            closed = self.office.action(OWNER, task['id'], 'owner-choice', dict(stamp, choice=choice))
            self.assert_completed(closed)
            self.assertIn(choice, closed['artifacts'][0]['body'])

    def test_concurrent_writers_and_reclaimed_reservation(self):
        with patch.object(self.office, 'drain'):
            a = self.send('코드 시험 A', 'writer-1')['task']
            b = self.send('코드 시험 A', 'writer-2')['task']
        first = self.office.reserve()
        self.assertIsNone(self.office.reserve())
        [blocker] = self.office.detail(OWNER, b['id'])['codeParts'][0]['blockers']
        self.assertEqual(blocker['task'], a['id'])
        self.assertEqual(blocker['files'], ['pricing.py'])
        with self.office.tx() as db:
            db.execute('UPDATE code_parts SET lease_until=0 WHERE token=?', (first[-1],))
        reopened = CodeOffice(self.office.path)
        recovered = reopened.reserve()
        self.assertNotEqual(recovered[-1], first[-1])
        self.office.integrate(first)
        self.assertEqual(reopened.detail(OWNER, a['id'])['codeParts'][0]['state'], 'running')
        reopened.integrate(recovered)
        reopened.drain()
        for task in (a, b):
            detail = reopened.detail(OWNER, task['id'])
            self.assert_completed(detail)
            self.assertEqual(sum(e['kind'] == 'part_verified' for e in detail['audit']), 1)

    def test_owner_choice_on_pc_screen(self):
        from playwright.sync_api import expect, sync_playwright
        with Harness(self.office) as http, sync_playwright() as pw:
            url = http.url()
            chrome = 'C:/Program Files/Google/Chrome/Application/chrome.exe'
            with pw.chromium.launch(executable_path=chrome, headless=True, args=[
                '--disable-background-networking', '--disable-component-update', '--disable-sync',
                '--no-first-run', '--no-proxy-server', '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1'
            ]) as browser:
                context = browser.new_context(service_workers='block')
                external, errors = [], []
                def local_only(route):
                    if route.request.url.startswith(url + '/'):
                        route.continue_()
                    else:
                        external.append(route.request.url)
                        route.abort()
                context.route('**/*', local_only)
                page = context.new_page()
                page.on('pageerror', lambda error: errors.append(str(error)))
                page.goto(url)
                page.locator('#elvin').click()
                page.locator('#project').select_option(PROJECT)
                page.get_by_label('GPT 모델', exact=True).select_option('gpt-6-luna')
                self.assertEqual(page.locator('#code-effort option').all_text_contents(), ['low','medium'])
                page.get_by_label('GPT 사고 수준').select_option('medium')
                page.get_by_label('DeepSeek 모델').select_option(code_models.FLASH)
                page.locator('#requestText').fill('환불 반올림 정책 결정')
                page.get_by_role('button', name='엘빈에게 맡기기 · 로컬 접수').click()
                root = page.locator('#taskDetail')
                expect(root.get_by_role('heading', name='엘빈의 결정 요청')).to_be_visible()
                expect(root.get_by_text('두 모델 독립 의견 일치', exact=True)).to_be_visible()
                expect(root.get_by_text('접수 시 선택 · gpt-6-luna / medium · DeepSeek 4.1 Flash')).to_be_visible()
                tid = root.locator('h2').inner_text()
                self.assertEqual(self.office.detail(OWNER, tid)['assignments'], [])
                root.get_by_role('button', name='원 단위 절사').click()
                expect(root.get_by_text('동일 버전 검수·내부 수신 완료', exact=True)).to_be_visible()
                self.assert_completed(self.office.detail(OWNER, tid))
                page.get_by_role('button', name='별도 새 업무 작성').click()
                page.locator('#requestText').fill('금액 표시 점검')
                page.get_by_role('button', name='엘빈에게 맡기기 · 로컬 접수').click()
                expect(root.get_by_text('두 모델의 토의 쟁점 · 화면 부호 보존', exact=True)).to_be_visible()
                expect(root.get_by_text('엘빈의 판단 ·', exact=False)).to_contain_text('기대 -7')
                self.assertEqual((external, errors), ([], []))


if __name__ == '__main__':
    unittest.main()
