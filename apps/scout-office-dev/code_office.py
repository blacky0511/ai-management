"""PC-local code work with one project employee and transactional part-level reservations."""
import json
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from types import MappingProxyType

import code_council as council
import code_jobs as jobs
import code_models
from engine import Engine, Fault, StaleVersion, digest, encoded, require, rows
from fixtures import seed_users


PROJECT = 'selfpost-py'
OWNER = 'local-owner'
ELVIN = 'fixture-elvin'
WORKER = 'fixture-worker-a'
LEADS = council.LEADS
GPT, INSPECTOR = LEADS


class CodeOffice(Engine):
    fixture_mode = 'code_work_fixture'

    def __init__(self, database):
        super().__init__(database, fixture=True)
        with self.tx() as db:
            db.execute('''CREATE TABLE IF NOT EXISTS code_councils(
                task_id TEXT PRIMARY KEY REFERENCES tasks(id), snapshot TEXT NOT NULL, directive TEXT, selection TEXT)''')
            if 'selection' not in {row['name'] for row in db.execute('PRAGMA table_info(code_councils)')}:
                db.execute('ALTER TABLE code_councils ADD COLUMN selection TEXT')
            if db.execute("SELECT 1 FROM meta WHERE key='code_work_ready'").fetchone():
                return
            db.execute('CREATE TABLE code_files(path TEXT PRIMARY KEY, body TEXT NOT NULL)')
            db.execute('''CREATE TABLE code_parts(task_id TEXT REFERENCES tasks(id), seq INTEGER,
                state TEXT NOT NULL DEFAULT 'ready', scope TEXT, token TEXT, lease_until REAL,
                blockers TEXT, output TEXT, replans INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(task_id,seq))''')
            db.execute('''CREATE TABLE code_choices(task_id TEXT PRIMARY KEY REFERENCES tasks(id),
                choice TEXT NOT NULL, actor TEXT REFERENCES users(id))''')
            seed_users(db, PROJECT, False, single_worker=True)
            db.execute('INSERT INTO users VALUES(?,?,?)', (ELVIN, '엘빈 · 로컬 시험', 'director'))
            db.execute("INSERT INTO scopes VALUES(?,?,1,1,'docs/')", (ELVIN, PROJECT))
            db.executemany('INSERT INTO code_files VALUES(?,?)', jobs.INITIAL.items())
            db.execute("INSERT INTO meta VALUES('code_work_ready','1')")

    @staticmethod
    def files(db):
        return dict(db.execute('SELECT path,body FROM code_files'))

    def intake(self, actor, data):
        require(actor == OWNER, '대표 창구에서 접수해야 합니다.', 403)
        require(data.get('projectId') == PROJECT and data.get('receiver', OWNER) in (OWNER, ELVIN),
                '이 로컬 코드 작업의 프로젝트와 수신자를 확인해 주세요.', 400)
        request = {**data, 'receiver': ELVIN}
        choice = {'modelSelection': request.pop('modelSelection')} if 'modelSelection' in request else None
        result = super().intake(actor, request, extra_payload=choice)
        self.drain()
        result['task'] = self.detail(actor, result['task']['id'])['task']
        return result

    def record_intake(self, db, task, payload):
        try:
            job = jobs.plan_request(task['original'], payload['instructions'])
        except ValueError as exc:
            raise Fault(400, str(exc)) from exc
        options = code_models.catalog()
        selection = payload.get('modelSelection', code_models.preferences(db, options))
        code_models.validate(selection, options)
        db.execute('INSERT INTO code_councils(task_id,snapshot,selection) VALUES(?,?,?)',
                   (task['id'], encoded(self.files(db)), encoded(selection)))
        self.start_reviewed_job(db, task, job)

    def overview(self, actor):
        result = super().overview(actor)
        if PROJECT in result['peopleByProject']:
            group = result['peopleByProject'][PROJECT]
            group[:] = [p for p in group if p['id'] != council.LEGACY_LEADS[0]]
            for person in group:
                if person['id'] in LEADS:
                    person['name'] = 'GPT · 로컬 시험' if person['id'] == GPT else 'DeepSeek · 로컬 시험'
            result['people'] = list({p['id']: p for group in result['peopleByProject'].values() for p in group}.values())
        if actor == OWNER:
            options = code_models.catalog()
            with self.connect() as db:
                result['codeModels'] = {**options, 'selected': code_models.preferences(db, options)}
        return result

    @staticmethod
    def save_preferences(db, selection):
        db.execute("INSERT INTO meta(key,value) VALUES('code_model_preferences',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                   (encoded(selection),))

    def model(self, actor, data):
        require(actor == OWNER, '대표만 다음 업무의 모델을 선택할 수 있습니다.', 403)
        require(set(data) == {'modelSelection'}, '코드 업무의 GPT·DeepSeek 설정을 사용하세요.', 400)
        selection = data['modelSelection']
        code_models.validate(selection, code_models.catalog())
        with self.tx() as db:
            self.scope(db, actor, PROJECT, True, ['director'])
            self.save_preferences(db, selection)
        return {'selected': selection}

    def start_reviewed_job(self, db, task, job):
        directive = self.prepare_directive(db, task, job)
        if not directive:
            return
        if job.owner:
            self.bump(db, task['id'], 'owner_decision')
            self.change(db, task, ELVIN, 'owner_request', self.owner_request(job))
            return
        parts = council.planned_parts(job, directive, None)
        self.assign(db, task, parts, directive['instruction'])

    def prepare_directive(self, db, task, job):
        tid = task['id']
        run = db.execute('SELECT * FROM code_councils WHERE task_id=?', (tid,)).fetchone()
        if run and run['directive']:
            saved = json.loads(run['directive'])
            return None if saved['blocked'] else saved
        if run:
            snapshot = run['snapshot']
        else:
            snapshot = encoded(self.files(db))
            db.execute('INSERT INTO code_councils(task_id,snapshot) VALUES(?,?)', (tid, snapshot))
        selection = json.loads(run['selection']) if run and run['selection'] else None
        leads = LEADS if selection else council.LEGACY_LEADS
        requested = dict(zip(leads, code_models.members(selection))) if selection else {}
        if not db.execute("SELECT 1 FROM audit WHERE task_id=? AND kind='council_requested'", (tid,)).fetchone():
            self.change(db, task, ELVIN, 'council_requested', {'leads': leads, 'requestHash': task['payload_hash'],
                            'snapshot': digest(snapshot), 'requestedModels': requested})
        files = MappingProxyType(json.loads(snapshot))
        stored = rows(db, 'SELECT reviewer,opinion FROM council WHERE task_id=? AND revision=?', (tid, task['revision']))
        opinions = {entry['reviewer']: json.loads(entry['opinion']) for entry in stored}
        try:
            for lead in leads:
                self.scope(db, lead, PROJECT, True, ['reviewer'])
            errors = []
            perspectives = (0, 2) if selection else (0, 1, 2)
            with ThreadPoolExecutor(max_workers=len(leads)) as pool:
                remaining = {lead: pool.submit(council.independent_opinion, job, files, perspective)
                             for lead, perspective in zip(leads, perspectives) if lead not in opinions}
                for lead, future in remaining.items():
                    try:
                        vote = future.result()
                        council.validate_opinion(job, vote)
                    except (ValueError, SyntaxError, OSError) as exc:
                        errors.append(f'{lead} · {exc}')
                        continue
                    db.execute("INSERT INTO council(task_id,revision,reviewer,opinion,cross_review) VALUES(?,?,?,?,'')",
                               (tid, task['revision'], lead, encoded(vote)))
                    self.change(db, task, lead, 'independent_opinion', {'snapshot': digest(snapshot),
                                'requestedModel': requested.get(lead), 'execution': 'local_fixture'})
                    opinions[lead] = vote
            if errors:
                raise ValueError(' / '.join(errors))
            directive = council.resolve(job, files, opinions, leads)
        except (ValueError, SyntaxError, Fault) as exc:
            self.hold(db, task, str(exc))
            return None
        for discussion in directive['discussions']:
            self.change(db, task, ELVIN, 'issue_discussion', discussion)
        if directive['discussions']:
            for lead in leads:
                replies = {d['topic']: d['replies'][lead] for d in directive['discussions']}
                db.execute('UPDATE council SET cross_review=? WHERE task_id=? AND revision=? AND reviewer=?',
                           (encoded(replies), tid, task['revision'], lead))
        instruction = ' · '.join(directive['work']) if not job.owner else job.owner.reason
        for finding in directive['findings']:
            for failure in finding['failed']:
                instruction += (f" / {finding['topic']} 입력 {failure['input']}, "
                                f"현재 {failure['actual']}, 기대 {failure['expected']} 재검증")
        directive['instruction'] = instruction
        db.execute('UPDATE code_councils SET directive=? WHERE task_id=?', (encoded(directive), tid))
        self.change(db, task, ELVIN, 'council_decision', {'disputed': [d['topic'] for d in directive['discussions']],
                                                        'authority': directive['authority'], 'instruction': instruction})
        if directive['blocked']:
            self.hold(db, task, '기술 재진단 필요 · ' + ', '.join(directive['blocked']))
            return None
        return directive

    @staticmethod
    def directive(db, tid):
        row = db.execute('SELECT directive FROM code_councils WHERE task_id=?', (tid,)).fetchone()
        return json.loads(row['directive']) if row and row['directive'] else None

    @staticmethod
    def owner_request(job):
        return {'reason': job.owner.reason, 'choices': job.owner.choices,
                'recommendation': job.owner.recommendation, 'basis': job.owner.basis}

    def assign(self, db, task, parts, evidence):
        self.scope(db, ELVIN, PROJECT, True, ['director'])
        self.scope(db, WORKER, PROJECT, True, ['worker'])
        for lead in LEADS:
            self.scope(db, lead, PROJECT, True, ['reviewer'])
        require(db.execute('SELECT 1 FROM employees WHERE project_id=? AND user_id=? AND eligible=1',
                           (PROJECT, WORKER)).fetchone(), '담당 직원이 배정 가능해야 합니다.')
        tid = task['id']
        db.execute('INSERT INTO decisions VALUES(?,1,?,?,?,?)', (tid, ELVIN, GPT, INSPECTOR, evidence))
        selection = db.execute('SELECT selection FROM code_councils WHERE task_id=?', (tid,)).fetchone()['selection']
        db.execute('INSERT INTO assignments(task_id,project_id,employee,generation,revision,lease_until,model_snapshot) VALUES(?,?,?,1,1,?,?)',
                   (tid, PROJECT, WORKER, time.time() + 300, selection))
        db.execute("UPDATE tasks SET owner=?,generation=1,version=version+1,state='started' WHERE id=?", (WORKER, tid))
        for kind in ('session_received', 'started'):
            db.execute('INSERT INTO events(task_id,revision,generation,kind,actor,evidence,created) VALUES(?,1,1,?,?,?,?)',
                       (tid, kind, WORKER, '로컬 코드 직원 수신함', time.time()))
        db.executemany('INSERT INTO code_parts(task_id,seq) VALUES(?,?)', [(tid, i) for i in range(len(parts))])
        self.change(db, task, ELVIN, 'assignment', {'worker': WORKER, 'reason': evidence})

    @staticmethod
    def job(db, task):
        revision = db.execute('SELECT body FROM revisions WHERE task_id=? AND revision=1', (task['id'],)).fetchone()
        return jobs.plan_request(task['original'], json.loads(revision['body'])['instructions'])

    def parts(self, db, task):
        row = db.execute('SELECT choice FROM code_choices WHERE task_id=?', (task['id'],)).fetchone()
        return council.planned_parts(self.job(db, task), self.directive(db, task['id']), row['choice'] if row else None)

    def hold(self, db, task, reason, actor=None):
        self.bump(db, task['id'], 'elvin_review')
        self.change(db, task, actor or (WORKER if task['owner'] else ELVIN), 'elvin_review', {'reason': reason})

    def claim(self, actor, data):
        raise Fault(403, '코드 작업은 엘빈의 범위 확인을 거쳐 배정합니다.')

    def action(self, actor, tid, action, data):
        require(actor == OWNER and action in ('owner-choice', 'resume'), '코드 작업 단계는 지정된 내부 역할만 진행합니다.', 403)
        with self.tx() as db:
            task = self.task(db, actor, tid, True, ['director'])
            if action == 'resume' and task['state'] == 'elvin_review' and db.execute(
                    'SELECT 1 FROM code_councils WHERE task_id=? AND directive IS NULL', (tid,)).fetchone():
                self.start_reviewed_job(db, task, self.job(db, task))
            if action == 'owner-choice':
                choice = data.get('choice')
                job = self.job(db, task)
                require(job.owner and choice in job.owner.choices, '제시된 선택지에서 결정해야 합니다.', 400)
                saved = db.execute('SELECT choice FROM code_choices WHERE task_id=?', (tid,)).fetchone()
                if saved:
                    require(saved['choice'] == choice, '이미 다른 결정이 기록됐습니다.')
                else:
                    self.check_version(task, data, True)
                    require(task['state'] == 'owner_decision', '대표 결정 대기 업무가 아닙니다.')
                    if self.prepare_directive(db, task, job):  # Includes requests awaiting an owner from the earlier pilot.
                        db.execute('INSERT INTO code_choices VALUES(?,?,?)', (tid, choice, actor))
                        self.change(db, task, actor, 'owner_choice', {'choice': choice})
                        self.assign(db, task, jobs.parts_for(job, choice), '대표가 선택한 정책을 로컬 시험 파일에 기록')
        self.drain()
        return self.detail(actor, tid)

    def detail(self, actor, tid):
        result = super().detail(actor, tid)
        with self.connect() as db:
            task = self.task(db, actor, tid)
            records = rows(db, 'SELECT seq,state,scope,blockers FROM code_parts WHERE task_id=? ORDER BY seq', (tid,))
            if records:
                parts = self.parts(db, task)
                for row in records:
                    row['name'] = parts[row['seq']].name
                    row['scope'] = json.loads(row['scope'] or '{}')
                    row['blockers'] = json.loads(row['blockers'] or '[]')
            result['codeParts'] = records
            result['directive'] = self.directive(db, tid)
            run = db.execute('SELECT selection FROM code_councils WHERE task_id=?', (tid,)).fetchone()
            result['modelSelection'] = json.loads(run['selection']) if run and run['selection'] else None
            if task['state'] == 'owner_decision':
                result['ownerRequest'] = self.owner_request(self.job(db, task))
        return result

    def reserve(self):
        with self.tx() as db:
            now = time.time()
            # Work outside SQLite only edits a disposable private copy. A reclaimed token fences late writers.
            db.execute("UPDATE code_parts SET state='ready',token=NULL WHERE state='running' AND lease_until<=?", (now,))
            active = rows(db, "SELECT task_id,seq,scope FROM code_parts WHERE state='running'")
            candidates = rows(db, """SELECT t.*, p.seq,p.blockers FROM tasks t JOIN code_parts p ON p.task_id=t.id
                WHERE t.state='started' AND p.state IN ('ready','waiting') ORDER BY t.created,t.id,p.seq""")
            files = self.files(db)
            for task in candidates:
                part = self.parts(db, task)[task['seq']]
                try:
                    self.scope(db, WORKER, PROJECT, True, ['worker'])
                    scope = jobs.footprint(part, files)
                except (ValueError, SyntaxError, Fault) as exc:
                    self.hold(db, task, str(exc))
                    return 'changed'
                blockers = []
                for held in active:
                    taken = json.loads(held['scope'])
                    conflicts = sorted(p for p in scope.keys() & taken.keys() if 'write' in (scope[p], taken[p]))
                    if conflicts:
                        blockers.append({'task': held['task_id'], 'part': held['seq'], 'files': conflicts})
                if blockers:
                    if task['blockers'] != encoded(blockers):
                        db.execute("UPDATE code_parts SET state='waiting',scope=?,blockers=? WHERE task_id=? AND seq=?",
                                   (encoded(scope), encoded(blockers), task['id'], task['seq']))
                        self.change(db, task, ELVIN, 'part_waiting', {'part': part.name, 'blockers': blockers})
                    continue
                token = uuid.uuid4().hex
                db.execute("""UPDATE code_parts SET state='running',scope=?,blockers=NULL,token=?,lease_until=?
                              WHERE task_id=? AND seq=?""", (encoded(scope), token, now + 60, task['id'], task['seq']))
                self.change(db, task, WORKER, 'part_started', {'part': part.name, 'scope': scope})
                return task, part, files, scope, token
        return None

    def integrate(self, reservation):
        task, part, base, scope, token = reservation
        try:
            output = jobs.perform(part, base)
            error = None
        except (OSError, ValueError, SyntaxError) as exc:
            output, error = None, str(exc)
        with self.tx() as db:
            current = db.execute('SELECT state FROM tasks WHERE id=?', (task['id'],)).fetchone()
            owned = db.execute("SELECT replans FROM code_parts WHERE token=? AND state='running'", (token,)).fetchone()
            if not owned:
                return
            if current['state'] != 'started':
                db.execute("UPDATE code_parts SET state='ready',token=NULL WHERE token=?", (token,))
                return
            files = self.files(db)
            try:
                if error:
                    raise ValueError(error)
                self.scope(db, WORKER, PROJECT, True, ['worker'])
                self.scope(db, INSPECTOR, PROJECT, True, ['reviewer'])
                latest_scope = jobs.footprint(part, files)
                if latest_scope != scope or any(files[p] != base[p] for p in scope):
                    if owned['replans']:
                        raise ValueError('재계획 뒤에도 코드가 변경되어 엘빈의 재진단이 필요합니다.')
                    db.execute("UPDATE code_parts SET state='ready',replans=replans+1,token=NULL WHERE token=?", (token,))
                    self.change(db, task, ELVIN, 'scope_replanned', {'part': part.name, 'scope': latest_scope})
                    return
                if output != part.output(files[part.file]):
                    raise ValueError('제출본이 허용된 수정 범위와 다릅니다.')
                combined = {**files, part.file: output}
                if not jobs.verify(part, combined):
                    raise ValueError('지정 팀장의 제출본 검증 실패')
                previous = rows(db, """SELECT DISTINCT t.id,t.original,p.seq FROM tasks t JOIN code_parts p
                    ON p.task_id=t.id WHERE p.state='done'""")
                for old in previous:
                    if not jobs.verify(self.parts(db, old)[old['seq']], combined):
                        raise ValueError('합친 코드가 앞선 업무의 회귀 시험에 실패했습니다.')
            except (ValueError, SyntaxError, Fault) as exc:
                db.execute("UPDATE code_parts SET state='held',token=NULL WHERE token=?", (token,))
                self.hold(db, task, str(exc))
                return
            if part.before:
                db.execute('UPDATE code_files SET body=? WHERE path=?', (output, part.file))
            db.execute("UPDATE code_parts SET state='done',output=?,token=NULL WHERE token=?", (output, token))
            self.change(db, task, INSPECTOR, 'part_verified', {'part': part.name, 'file': part.file, 'sha256': digest(output)})

    def finalize(self, task):
        # Reuse the normal submit / independent review / receipt gates. Every step survives restart.
        tid = task['id']
        stage = task['state']
        with self.connect() as db:
            parts = self.parts(db, task)
            outputs = rows(db, 'SELECT seq,output FROM code_parts WHERE task_id=? AND state=? ORDER BY seq', (tid, 'done'))
            require(len(outputs) == len(parts), '완료된 부분 제출본이 모두 필요합니다.')
            manifest = [{'file': parts[o['seq']].file, 'name': parts[o['seq']].name, 'body': o['output']} for o in outputs]
            directive = self.directive(db, tid) or {}
            checks = directive.get('checks', {})
            body = encoded(manifest)
            if checks:
                # A read-only trace and a correction can submit two copies of one file. Test the edit.
                submitted_files = {entry['file']: entry['body'] for entry in manifest}
                submitted_files.update({part.file: entry['body'] for part, entry in zip(parts, manifest) if part.before})
                if stage == 'started':
                    files = self.files(db)
                    files.update(submitted_files)
                    needed = set()
                    for key in checks:
                        path = council.CHECKS[key].module + '.py'
                        needed.update(jobs.footprint(jobs.Part(key, path), files))
                    # Freeze imported code together with the submitted files, before review and receipt.
                    dependencies = {p: files[p] for p in needed.difference(submitted_files)}
                    body = encoded({'parts': manifest, 'dependencies': dependencies})
                else:
                    row = db.execute('SELECT body FROM artifacts WHERE task_id=? AND revision=?',
                                     (tid, task['revision'])).fetchone()
                    body = row['body']
        if stage == 'started':
            actor, name, data = WORKER, 'submit', {'body': body, 'evidence': '검증된 부분 제출본을 업무번호로 동결'}
        elif stage == 'review_pending':
            evidence = '검증한 파일 바이트와 전체 제출본 대조'
            if checks:
                try:
                    submission = json.loads(body)
                    if submission['parts'] != manifest:
                        raise ValueError('직원 제출본과 확정된 부분 제출본 불일치')
                    test_files = {**submission['dependencies'], **submitted_files}
                    results = {key: council.CHECKS[key].run(test_files, inputs) for key, inputs in checks.items()}
                    if any(council.failures(result) for result in results.values()):
                        raise ValueError('최종 지시의 인수 테스트 실패 · ' + encoded(results))
                    evidence = encoded({'submissionHash': digest(body), 'acceptanceTests': results})
                except (ValueError, KeyError, TypeError, SyntaxError) as exc:
                    with self.tx() as db:
                        current = self.task(db, INSPECTOR, tid, True, ['reviewer'])
                        if current['state'] == stage and current['version'] == task['version']:
                            self.hold(db, current, str(exc), INSPECTOR)
                    return
            actor, name, data = INSPECTOR, 'review', {'hash': digest(body), 'verdict': 'pass', 'evidence': evidence}
        elif stage == 'receipt_pending':
            with self.connect() as db:
                received = db.execute('SELECT 1 FROM receipts WHERE task_id=? AND revision=?', (tid, task['revision'])).fetchone()
            actor, name = ELVIN, 'complete' if received else 'receipt'
            data = {'hash': digest(body), 'evidence': '엘빈이 동일 제출본 인수'}
        for key in ('version', 'revision', 'generation'):
            data[key] = task[key]
        try:
            super().action(actor, tid, name, data)
        except StaleVersion:
            pass  # Another request committed this same stage.

    def drain(self):
        while True:
            reservation = self.reserve()
            if reservation == 'changed':
                continue
            if reservation:
                self.integrate(reservation)
                continue
            with self.connect() as db:
                task = db.execute("""SELECT * FROM tasks t WHERE state IN ('started','review_pending','receipt_pending')
                    AND NOT EXISTS(SELECT 1 FROM code_parts p WHERE p.task_id=t.id AND p.state<>'done')
                    ORDER BY created LIMIT 1""").fetchone()
            if task is None:
                return
            try:
                self.finalize(dict(task))
            except (ValueError, SyntaxError, KeyError) as exc:
                with self.tx() as db:
                    current = self.task(db, ELVIN, task['id'], True, ['director'])
                    if current['version'] == task['version']:
                        self.hold(db, current, str(exc), ELVIN)
