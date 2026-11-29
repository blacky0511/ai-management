"""FUN-R1 local work engine. No network adapters, schedulers or credentials."""
from __future__ import annotations
import hashlib
import json
import re
import sqlite3
import time
import unicodedata
import uuid
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parent
MODELS = ['키미 3.1 프로', '딥시크 4.1 맥스', 'GPT-6.1 Sol']


class Fault(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status


class StaleVersion(Fault):
    def __init__(self):
        super().__init__(409, 'stale revision/version')


def require(condition, message, status=409):
    if not condition:
        raise Fault(status, message)


def canonical(value):
    if isinstance(value, str):
        return unicodedata.normalize('NFC', value.replace('\r\n', '\n').replace('\r', '\n'))
    if isinstance(value, dict):
        return {k: canonical(v) for k, v in value.items()}
    if isinstance(value, list):
        return [canonical(v) for v in value]
    return value


def encoded(value):
    return json.dumps(canonical(value), ensure_ascii=False, sort_keys=True, separators=(',', ':'), allow_nan=False)


def digest(value):
    return hashlib.sha256(value.encode('utf-8')).hexdigest()


def text(data, key, limit=20000):
    value = data.get(key)
    require(isinstance(value, str) and bool(value.strip()) and len(value) <= limit, 'invalid ' + key, 400)
    return value


def rows(db, sql, args=()):
    return [dict(x) for x in db.execute(sql, args)]


class ClosingConnection(sqlite3.Connection):
    def __exit__(self, *args):
        try:
            return super().__exit__(*args)
        finally:
            self.close()


class Engine:
    # The dedicated PC pilot supplies a SQLite mailbox. Other engines keep their original outbox.
    route = None
    fixture_mode = 'fixture'

    def __init__(self, database, fixture=False):
        self.path = Path(database).resolve()
        require(self.path.is_relative_to(ROOT), 'database must stay inside app', 400)
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self.fixture = fixture
        with self.connect() as db:
            db.execute('PRAGMA journal_mode=WAL')
            db.executescript((ROOT / 'schema.sql').read_text(encoding='utf-8'))
            self.migrate(db)
            db.execute('BEGIN IMMEDIATE')
            mode = self.route.MODE if self.route else (self.fixture_mode if fixture else 'local')
            stored_mode = db.execute("SELECT value FROM meta WHERE key='data_mode'").fetchone()
            require(stored_mode is None or stored_mode[0] == mode, 'fixture/local database mode mismatch')
            if mode != 'code_work_fixture':
                db.execute('CREATE UNIQUE INDEX IF NOT EXISTS one_active_employee ON assignments(employee) WHERE active=1')
            if self.route:
                require(fixture, 'private case A route requires local fixtures')
                if stored_mode is not None:
                    return  # Never restore revoked mailbox registrations or scopes on reopen.
                require(not db.execute('SELECT 1 FROM tasks LIMIT 1').fetchone(), 'fresh pilot database required')
            db.execute("INSERT OR IGNORE INTO meta VALUES('data_mode',?)", (mode,))
            catalog = json.loads((ROOT / 'catalog.json').read_text(encoding='utf-8'))
            db.executemany('INSERT OR IGNORE INTO projects VALUES(:id,:name)', catalog)
            db.execute("INSERT OR IGNORE INTO users VALUES('local-owner','대표 · 이 PC 로컬 사용자','director')")
            for p in catalog:
                db.execute("INSERT OR IGNORE INTO scopes VALUES('local-owner',?,1,1,'docs/')", (p['id'],))
            if self.route:
                self.route.initialize(db)
        # Identity is bound by the launcher, never selected by a request header.

    @staticmethod
    def migrate(db):
        # v1 -> v2 removes only the incorrect project-wide uniqueness rule.
        # Task/employee uniqueness and every business row remain untouched.
        db.execute('BEGIN IMMEDIATE')
        try:
            version = db.execute("SELECT value FROM meta WHERE key='schema_version'").fetchone()[0]
            require(version in ['1', '2'], 'unsupported schema')
            if version == '1':
                db.execute('DROP INDEX IF EXISTS one_active_project')
                db.execute("UPDATE meta SET value='2' WHERE key='schema_version'")
            db.commit()
        except BaseException:
            db.rollback()
            raise

    def connect(self):
        db = sqlite3.connect(self.path, timeout=15, isolation_level=None, factory=ClosingConnection)
        db.row_factory = sqlite3.Row
        db.execute('PRAGMA foreign_keys=ON')
        db.execute('PRAGMA busy_timeout=15000')
        db.execute('PRAGMA synchronous=FULL')
        return db

    @contextmanager
    def tx(self):
        db = self.connect()
        try:
            db.execute('BEGIN IMMEDIATE')
            yield db
            db.commit()
        except BaseException:
            db.rollback()
            raise
        finally:
            db.close()

    def user(self, db, actor):
        u = db.execute('SELECT * FROM users WHERE id=?', (actor,)).fetchone()
        require(u is not None, 'unregistered internal user', 403)
        return dict(u)

    def scope(self, db, actor, project, write=False, roles=None):
        u = self.user(db, actor)
        s = db.execute('SELECT * FROM scopes WHERE user_id=? AND project_id=?', (actor, project)).fetchone()
        require(s and s['can_read'] and (not write or s['can_write']), 'project scope denied', 403)
        require(not roles or u['role'] in roles, 'role denied', 403)
        return u, dict(s)

    def task(self, db, actor, tid, write=False, roles=None):
        t = db.execute('SELECT * FROM tasks WHERE id=?', (tid,)).fetchone()
        require(t is not None, 'task not found', 404)
        u, _ = self.scope(db, actor, t['project_id'], write, roles)
        if u['role'] == 'worker':
            require(t['owner'] == actor, 'employee scope denied', 403)
        if u['role'] == 'receiver':
            require(t['receiver'] == actor, 'recipient scope denied', 403)
        return dict(t)

    def change(self, db, t, actor, kind, detail):
        db.execute('INSERT INTO audit(task_id,actor,kind,detail,created) VALUES(?,?,?,?,?)', (t['id'], actor, kind, encoded(detail), time.time()))
        db.execute('INSERT INTO changes(project_id,task_id,kind,created) VALUES(?,?,?,?)', (t['project_id'], t['id'], kind, time.time()))

    def check_version(self, t, data, generation=False):
        if data.get('revision') != t['revision'] or data.get('version') != t['version']:
            raise StaleVersion()
        if generation:
            require(data.get('generation') == t['generation'], 'stale generation')

    def bump(self, db, tid, state=None):
        if state:
            db.execute('UPDATE tasks SET version=version+1,state=? WHERE id=?', (state, tid))
        else:
            db.execute('UPDATE tasks SET version=version+1 WHERE id=?', (tid,))

    def intake(self, actor, data, *, allow_new=True, extra_payload=None, on_create=None):
        allowed = {'projectId', 'clientRequestId', 'text', 'receiver', 'instructions'}
        require(not (set(data) - allowed), 'unknown intake field', 400)
        project, key, original = text(data, 'projectId', 100), text(data, 'clientRequestId', 160), text(data, 'text')
        if self.route:
            key = self.route.TICKET
        payload = {'text': original, 'receiver': data.get('receiver', actor), 'instructions': data.get('instructions', '')}
        if extra_payload:
            require(not (payload.keys() & extra_payload.keys()), 'reserved intake field', 400)
            payload.update(extra_payload)
        require(isinstance(payload['instructions'], str), 'invalid instructions', 400)
        hashed = digest(encoded(payload))
        with self.tx() as db:
            self.scope(db, actor, project, True, ['director'])
            self.scope(db, payload['receiver'], project, True, ['director', 'receiver'])
            old = db.execute('SELECT * FROM tasks WHERE project_id=? AND client_request_id=?', (project, key)).fetchone()
            if old:
                require(old['payload_hash'] == hashed, 'same request key with different payload')
                return {'task': dict(old), 'replayed': True}
            require(allow_new, '이 로컬 시험은 셀프배포 프로젝트의 지정 시험 A 요청만 받습니다.', 400)
            tid = self.route.TICKET if self.route else 'FUN-' + uuid.uuid4().hex[:16]
            db.execute('INSERT INTO tasks(id,project_id,client_request_id,payload_hash,original,receiver,created) VALUES(?,?,?,?,?,?,?)', (tid, project, key, hashed, original, payload['receiver'], time.time()))
            db.execute('INSERT INTO revisions VALUES(?,?,?,?,?)', (tid, 1, encoded(payload), actor, time.time()))
            db.execute('INSERT INTO inbox(task_id) VALUES(?)', (tid,))
            t = dict(db.execute('SELECT * FROM tasks WHERE id=?', (tid,)).fetchone())
            self.record_intake(db, t, payload)
            if on_create is not None:
                on_create(db, t)
            self.change(db, t, actor, 'intake', {'revision': 1, 'instructions': payload['instructions']})
            # Council/CTO gates are not invented by intake. Eligible assignment is atomic in claim.
            return {'task': t, 'replayed': False}

    def record_intake(self, db, task, payload):
        if not self.route:
            db.execute("INSERT INTO outbox(task_id,generation,kind,status) VALUES(?,0,'intake','unknown_unconnected')", (task['id'],))

    def detail(self, actor, tid):
        with self.connect() as db:
            t = self.task(db, actor, tid)
            result = {'task': t, 'roster': self.roster(db, actor, t['project_id'])}
            for table in ['revisions', 'assignments', 'council', 'decisions', 'events', 'artifacts', 'reviews', 'receipts', 'audit', 'outbox', 'consultations', 'attempts']:
                result[table] = rows(db, 'SELECT * FROM ' + table + ' WHERE task_id=?', (tid,))
            result['objects'] = rows(db, "SELECT * FROM objects WHERE task_id=? AND (kind='opinion' OR owner=?)", (tid, actor))
            if self.route:
                result['internalTransfers'] = self.route.history(db, tid)
            result['verification'] = {
                'session_received': any(e['kind'] == 'session_received' and e['revision'] == t['revision'] for e in result['events']),
                'started': any(e['kind'] == 'started' and e['revision'] == t['revision'] for e in result['events']),
                'internal_received': any(r['revision'] == t['revision'] for r in result['receipts']),
                'adapter': 'local_fixture_only' if self.fixture else 'unknown_unconnected',
                'paused': True,
            }
            return result

    def roster(self, db, actor, project):
        self.scope(db, actor, project)
        people = rows(db, 'SELECT u.id,u.name,u.role,s.can_write,m.selected,m.applied,m.application_evidence,m.response_model,m.response_evidence FROM users u JOIN scopes s ON s.user_id=u.id LEFT JOIN models m ON m.person=u.id WHERE s.project_id=? AND s.can_read=1 ORDER BY u.id', (project,))
        for person in people:
            can_write = bool(person.pop('can_write'))
            person['canReceive'] = person['role'] in ['director', 'receiver'] and can_write
            person['canReview'] = person['role'] == 'reviewer' and can_write
        return people

    def overview(self, actor):
        with self.connect() as db:
            u = self.user(db, actor)
            projects = rows(db, 'SELECT p.* FROM projects p JOIN scopes s ON s.project_id=p.id WHERE s.user_id=? AND s.can_read=1', (actor,))
            tasks = []
            for p in projects:
                for t in rows(db, 'SELECT * FROM tasks WHERE project_id=? ORDER BY created DESC', (p['id'],)):
                    if u['role'] == 'worker' and t['owner'] != actor:
                        continue
                    if u['role'] == 'receiver' and t['receiver'] != actor:
                        continue
                    tasks.append(t)
            people_by_project = {p['id']: self.roster(db, actor, p['id']) for p in projects}
            people = list({p['id']: p for group in people_by_project.values() for p in group}.values())
            objects = rows(db, 'SELECT o.* FROM objects o JOIN scopes s ON s.project_id=o.project_id WHERE s.user_id=? AND s.can_read=1 AND o.owner=?', (actor, actor))
            return {'user': u, 'projects': projects, 'people': people, 'peopleByProject': people_by_project, 'tasks': tasks, 'objects': objects, 'models': MODELS, 'paused': True, 'mode': 'explicit_local_fixture' if self.fixture else 'local_only_unconnected', 'adapter': 'unknown', 'schema': 2}

    def claim(self, actor, data):
        project = text(data, 'projectId')
        task_id = text(data, 'taskId', 100) if 'taskId' in data else None
        with self.tx() as db:
            self.scope(db, actor, project, True, ['director'])
            for row in db.execute("SELECT * FROM tasks WHERE project_id=? AND (? IS NULL OR id=?) AND state IN ('pending','correction_pending') ORDER BY CASE state WHEN 'correction_pending' THEN 0 ELSE 1 END,created,id", (project, task_id, task_id)).fetchall():
                t = dict(row)
                gate = db.execute('SELECT * FROM decisions WHERE task_id=? AND revision=?', (t['id'], t['revision'])).fetchone()
                if not gate:
                    continue
                workers = rows(db, "SELECT e.user_id FROM employees e JOIN users u ON u.id=e.user_id JOIN scopes s ON s.user_id=e.user_id AND s.project_id=e.project_id WHERE e.project_id=? AND e.eligible=1 AND u.role='worker' AND s.can_write=1 AND s.can_read=1 AND NOT EXISTS(SELECT 1 FROM assignments a WHERE a.employee=e.user_id AND a.active=1) ORDER BY e.user_id", (project,))
                if t['owner']:
                    workers = [w for w in workers if w['user_id'] == t['owner']]
                if not workers:
                    continue
                owner = workers[0]['user_id']
                generation = t['generation'] + 1
                model = db.execute('SELECT * FROM models WHERE person=?', (owner,)).fetchone()
                db.execute("UPDATE tasks SET owner=?,generation=?,version=version+1,state='assigned' WHERE id=? AND version=?", (owner, generation, t['id'], t['version']))
                db.execute('INSERT INTO assignments(task_id,project_id,employee,generation,revision,lease_until,model_snapshot) VALUES(?,?,?,?,?,?,?)', (t['id'], project, owner, generation, t['revision'], time.time()+300, encoded(dict(model)) if model else None))
                if self.route:
                    self.route.assign(db, t, actor, owner, generation)
                else:
                    db.execute("INSERT INTO outbox(task_id,generation,kind) VALUES(?,?,'assignment')", (t['id'], generation))
                self.change(db, t, actor, 'assignment', {'owner': owner, 'generation': generation})
                return {'assignment': dict(db.execute('SELECT * FROM assignments WHERE task_id=? AND generation=?', (t['id'], generation)).fetchone()), 'claimed': True}
            return {'assignment': None, 'claimed': False, 'reason': 'pending: no eligible employee or council/CTO gate'}

    def action(self, actor, tid, action, data):
        with self.tx() as db:
            t = self.task(db, actor, tid, True)
            u = self.user(db, actor)
            if self.route:
                self.check_version(t, data, True)
                data = self.route.before_action(db, t, actor, action, data)
            if action == 'council':
                require(u['role'] == 'reviewer', 'reviewer required', 403)
                self.check_version(t, data)
                require(not db.execute('SELECT 1 FROM decisions WHERE task_id=? AND revision=?', (tid, t['revision'])).fetchone(), 'decision already frozen')
                db.execute('INSERT INTO council(task_id,revision,reviewer,opinion,cross_review) VALUES(?,?,?,?,?) ON CONFLICT(task_id,revision,reviewer) DO UPDATE SET opinion=excluded.opinion,cross_review=excluded.cross_review', (tid, t['revision'], actor, text(data, 'opinion'), text(data, 'crossReview')))
            elif action == 'decision':
                require(u['role'] == 'director', 'director required', 403)
                self.check_version(t, data)
                count = db.execute('SELECT count(*) FROM council WHERE task_id=? AND revision=?', (tid, t['revision'])).fetchone()[0]
                require(count >= 3, 'three independent council opinions and cross-reviews required')
                lead, inspector = text(data, 'lead'), text(data, 'inspector')
                require(lead != inspector, 'lead and independent inspector must differ')
                for person in [lead, inspector]:
                    self.scope(db, person, t['project_id'], True, ['reviewer'])
                    require(db.execute('SELECT 1 FROM council WHERE task_id=? AND revision=? AND reviewer=?', (tid,t['revision'],person)).fetchone(), 'designated reviewer not in council')
                db.execute('INSERT INTO decisions VALUES(?,?,?,?,?,?)', (tid,t['revision'],actor,lead,inspector,text(data,'evidence')))
                self.bump(db, tid)
            elif action in ['session_received', 'started']:
                require(self.fixture, 'session evidence: unknown_unconnected; no approved live adapter', 503)
                require(u['role'] == 'worker' and t['owner'] == actor, 'assigned employee required', 403)
                self.check_version(t, data, True)
                require(t['state'] in ['assigned', 'session_received'], 'invalid work stage')
                if action == 'started':
                    require(t['state'] == 'session_received', 'task-specific session receipt required')
                db.execute('INSERT INTO events(task_id,revision,generation,kind,actor,evidence,created) VALUES(?,?,?,?,?,?,?)', (tid,t['revision'],t['generation'],action,actor,text(data,'evidence'),time.time()))
                if action == 'session_received':
                    db.execute("UPDATE outbox SET status='fixture_received' WHERE task_id=? AND generation=? AND kind='assignment'", (tid, t['generation']))
                self.bump(db, tid, action)
            elif action == 'submit':
                require(u['role'] == 'worker' and t['owner'] == actor, 'assigned employee required', 403)
                self.check_version(t, data, True)
                require(t['state'] == 'started', 'task-specific start evidence required')
                body = text(data, 'body')
                db.execute('INSERT INTO artifacts VALUES(?,?,?,?,?)', (tid,t['revision'],digest(body),body,actor))
                db.execute('UPDATE assignments SET active=0 WHERE task_id=? AND active=1', (tid,))
                db.execute('INSERT INTO events(task_id,revision,generation,kind,actor,evidence,created) VALUES(?,?,?,?,?,?,?)', (tid,t['revision'],t['generation'],'author_completed',actor,text(data,'evidence'),time.time()))
                self.bump(db, tid, 'review_pending')
            elif action == 'review':
                require(u['role'] == 'reviewer', 'independent reviewer required', 403)
                self.check_version(t, data)
                a = db.execute('SELECT * FROM artifacts WHERE task_id=? AND revision=?', (tid,t['revision'])).fetchone()
                gate = db.execute('SELECT * FROM decisions WHERE task_id=? AND revision=?', (tid,t['revision'])).fetchone()
                require(a and a['author'] != actor and t['owner'] != actor, 'self-review prohibited')
                require(gate and gate['inspector'] == actor, 'designated independent inspector required', 403)
                require(t['state'] == 'review_pending' and data.get('hash') == a['hash'], 'artifact revision/hash mismatch')
                verdict = data.get('verdict')
                require(verdict in ['pass','reject'], 'invalid verdict', 400)
                db.execute('INSERT INTO reviews VALUES(?,?,?,?,?,?)', (tid,t['revision'],a['hash'],actor,verdict,text(data,'evidence')))
                if verdict == 'reject':
                    # New revision, retained original owner, new council/CTO gate required.
                    previous = db.execute('SELECT body FROM revisions WHERE task_id=? AND revision=?', (tid,t['revision'])).fetchone()[0]
                    db.execute('INSERT INTO revisions VALUES(?,?,?,?,?)', (tid,t['revision']+1,previous,actor,time.time()))
                    db.execute("UPDATE tasks SET revision=revision+1,version=version+1,state='correction_pending' WHERE id=?", (tid,))
                else:
                    self.bump(db, tid, 'receipt_pending')
            elif action == 'revise':
                require(u['role'] == 'director', 'director required', 403)
                self.check_version(t, data)
                require(not db.execute('SELECT 1 FROM assignments WHERE task_id=? AND active=1', (tid,)).fetchone(), 'active author must submit before revision')
                require(t['state'] != 'completed', 'completed work is immutable; create a related new request')
                db.execute('INSERT INTO revisions VALUES(?,?,?,?,?)', (tid,t['revision']+1,text(data,'body'),actor,time.time()))
                db.execute("UPDATE tasks SET revision=revision+1,version=version+1,state=? WHERE id=?", ('correction_pending' if t['owner'] else 'pending',tid))
            elif action == 'receipt':
                require(actor == t['receiver'] and u['role'] in ['receiver','director'], 'designated recipient required', 403)
                self.check_version(t, data)
                review = db.execute('SELECT * FROM reviews WHERE task_id=? AND revision=? AND verdict=\'pass\'', (tid,t['revision'])).fetchone()
                require(t['state'] == 'receipt_pending' and review and data.get('hash') == review['hash'], 'current passed artifact required')
                # Explicit local recipient action, not a delivery HTTP status.
                db.execute('INSERT INTO receipts VALUES(?,?,?,?,?,?)', (tid,t['revision'],review['hash'],actor,text(data,'evidence'),time.time()))
                self.bump(db, tid)
            elif action == 'complete':
                require(u['role'] == 'director', 'director required', 403)
                self.check_version(t, data)
                receipt = db.execute('SELECT 1 FROM receipts r JOIN reviews v USING(task_id,revision,hash) JOIN artifacts a USING(task_id,revision,hash) WHERE r.task_id=? AND r.revision=? AND r.receiver=? AND v.verdict=\'pass\' AND v.reviewer<>a.author', (tid,t['revision'],t['receiver'])).fetchone()
                require(t['state'] == 'receipt_pending' and receipt, 'internal receipt missing for current revision/hash')
                self.bump(db, tid, 'completed')
            elif action == 'consult':
                require(u['role'] == 'director', 'director required', 403)
                self.check_version(t, data)
                condition = text(data, 'condition')
                require(condition in ['first_design','structural_change','conflicting_evidence','two_rejections'], 'unknown advisory condition', 400)
                evidence = text(data, 'evaluationEvidence')
                evaluation = data.get('evaluation')
                require(isinstance(evaluation, bool), 'boolean evaluation required', 400)
                response = data.get('response') if self.fixture else None
                db.execute('INSERT INTO consultations(task_id,revision,condition,evaluation,attempt,response,status) VALUES(?,?,?,?,?,?,?)', (tid,t['revision'],condition,int(evaluation),evidence,response,'fixture_response' if response else ('unknown_unconnected' if evaluation else 'not_required')))
            elif action == 'attempt':
                self.check_version(t, data)
                require(u['role'] in ['director','worker'], 'author role required', 403)
                method, conditions = text(data,'method'), text(data,'conditions')
                outcome = data.get('outcome')
                require(outcome in ['failed','success','unknown','proposed'], 'invalid outcome', 400)
                failed = db.execute("SELECT * FROM attempts WHERE task_id=? AND method=? AND outcome='failed'", (tid,method)).fetchall()
                if failed:
                    require(all(x['conditions'] != conditions for x in failed), 'same failed conditions: no repeat')
                    text(data,'changedEvidence'); text(data,'signal')
                    require(not db.execute('SELECT 1 FROM attempts WHERE task_id=? AND method=? AND changed_evidence IS NOT NULL', (tid,method)).fetchone(), 'one changed-condition retry already recorded')
                db.execute('INSERT INTO attempts(task_id,revision,method,conditions,outcome,evidence,changed_evidence,signal) VALUES(?,?,?,?,?,?,?,?)', (tid,t['revision'],method,conditions,outcome,text(data,'evidence'),data.get('changedEvidence'),data.get('signal')))
            else:
                raise Fault(404, 'unknown task action')
            if self.route:
                self.route.after_action(db, t, actor, action, data)
            self.change(db, t, actor, action, data)
            return {'task': dict(db.execute('SELECT * FROM tasks WHERE id=?', (tid,)).fetchone())}

    def save_object(self, actor, data):
        kind, project = data.get('kind'), text(data,'projectId')
        require(kind in ['draft','note','opinion'], 'invalid object kind', 400)
        body = data.get('body')
        require(isinstance(body,str) and len(body)<=20000, 'invalid body', 400)
        with self.tx() as db:
            self.scope(db,actor,project,True)
            tid = data.get('taskId') or None
            if tid:
                t = self.task(db,actor,tid,True)
                require(t['project_id']==project,'task/project mismatch',403)
            if kind == 'opinion':
                require(tid, 'opinion must reference a task',400)
            oid = data.get('id') or 'OBJ-' + uuid.uuid4().hex
            old = db.execute('SELECT * FROM objects WHERE id=?',(oid,)).fetchone()
            if old:
                require(old['owner']==actor and old['project_id']==project and old['task_id']==tid and old['kind']==kind, 'object scope mismatch',403)
                require(data.get('version')==old['version'],'stale object version')
                db.execute('UPDATE objects SET body=?,version=version+1 WHERE id=?',(body,oid))
            else:
                db.execute('INSERT INTO objects(id,project_id,task_id,kind,body,owner,created) VALUES(?,?,?,?,?,?,?)',(oid,project,tid,kind,body,actor,time.time()))
            if kind == 'opinion':
                self.change(db,t,actor,'opinion',{'objectId':oid})
            # Draft/note creation and recovery never touch inbox/outbox/assignment.
            return dict(db.execute('SELECT * FROM objects WHERE id=?',(oid,)).fetchone())

    def model(self, actor, data):
        person = text(data,'person')
        selected = data.get('selected')
        require(selected in MODELS,'unregistered model selection',400)
        with self.tx() as db:
            require(self.user(db,actor)['role']=='director','director required',403)
            self.user(db,person)
            projects = rows(db,'SELECT project_id FROM scopes WHERE user_id=?',(person,))
            require(projects,'person has no registered scope',403)
            for p in projects:
                self.scope(db,actor,p['project_id'],True)
            db.execute('INSERT INTO models(person,selected) VALUES(?,?) ON CONFLICT(person) DO UPDATE SET selected=excluded.selected,applied=NULL,application_evidence=NULL,response_model=NULL,response_evidence=NULL',(person,selected))
            return dict(db.execute('SELECT * FROM models WHERE person=?',(person,)).fetchone())

    def model_evidence(self, actor, data):
        require(self.fixture, 'model application: unknown_unconnected', 503)
        person = text(data, 'person')
        with self.tx() as db:
            require(actor == person and self.user(db, actor)['role'] == 'worker', 'adapter-bound employee required', 403)
            m = db.execute('SELECT * FROM models WHERE person=?', (person,)).fetchone()
            require(m is not None, 'select model first')
            stage = data.get('stage')
            require(stage in ['applied', 'response'], 'invalid model evidence stage', 400)
            actual = text(data, 'model')
            evidence = text(data, 'evidence')
            if stage == 'applied':
                require(actual == m['selected'], 'selected model mismatch')
                db.execute('UPDATE models SET applied=?,application_evidence=? WHERE person=?', (actual, evidence, person))
            else:
                require(m['applied'] is not None, 'application evidence missing')
                db.execute('UPDATE models SET response_model=?,response_evidence=? WHERE person=?', (actual, evidence, person))
            return dict(db.execute('SELECT * FROM models WHERE person=?', (person,)).fetchone())

    def dispatch(self, actor, data):
        require(not self.route, 'Case A uses only its private SQLite mailboxes', 403)
        with self.tx() as db:
            t = self.task(db,actor,text(data,'taskId'),True,['director'])
            pending = rows(db,"SELECT * FROM outbox WHERE task_id=? AND status='queued'",(t['id'],))
            for item in pending:
                # Commit an attempt before any adapter could be called. No live adapter is installed.
                db.execute("UPDATE outbox SET status='unknown_unconnected' WHERE id=? AND status='queued'",(item['id'],))
                self.change(db,t,actor,'delivery_attempt',{'outbox':item['id'],'result':'unknown_unconnected'})
            return {'attempted':len(pending),'status':'unknown_unconnected','sent':False}

    def document(self, actor, data, write=False):
        project, tid, path = text(data,'projectId'), text(data,'taskId'), text(data,'path',300)
        # A virtual file namespace in SQLite; no user path ever reaches the host filesystem.
        require(path == unicodedata.normalize('NFC',path) and re.fullmatch(r'docs/[A-Za-z0-9_./-]+',path) and all(x not in ['', '.', '..'] for x in path.split('/')) and '\\' not in path, 'noncanonical/unsafe file path',400)
        with self.tx() as db:
            _, scope = self.scope(db,actor,project,write)
            t = self.task(db,actor,tid,write)
            require(t['project_id']==project and path.startswith(scope['file_prefix']), 'file scope denied',403)
            if write:
                require(self.user(db,actor)['role'] in ['director','worker'],'file write role denied',403)
                db.execute('INSERT INTO documents VALUES(?,?,?,?,?) ON CONFLICT(project_id,task_id,path) DO UPDATE SET body=excluded.body,author=excluded.author',(project,tid,path,text(data,'body'),actor))
                self.change(db,t,actor,'document',{'path':path})
            doc=db.execute('SELECT * FROM documents WHERE project_id=? AND task_id=? AND path=?',(project,tid,path)).fetchone()
            require(doc,'document not found',404)
            return dict(doc)

    def report(self, actor, data, now=None):
        now = time.time() if now is None else now
        target = text(data,'target')
        with self.tx() as db:
            require(self.user(db,actor)['role']=='director','director required',403)
            recipient = self.user(db,target)
            scopes = rows(db,'SELECT project_id FROM scopes WHERE user_id=? AND can_read=1 ORDER BY project_id',(target,))
            for s in scopes:
                self.scope(db,actor,s['project_id'])
            scope_hash = digest(encoded({'scopes':scopes,'role':recipient['role']}))
            previous = db.execute('SELECT * FROM report_cursors WHERE target=?',(target,)).fetchone()
            start = previous['cursor'] if previous else 0
            if previous and previous['scope_hash']==scope_hash and now-previous['last_at']<10800:
                return {'status':'not_due','paused':True,'sent':False,'changes':[]}
            if previous and previous['scope_hash']!=scope_hash:
                start=0
            end = db.execute('SELECT coalesce(max(cursor),0) FROM changes').fetchone()[0]
            changes = rows(db,'SELECT c.* FROM changes c JOIN scopes s ON s.project_id=c.project_id WHERE s.user_id=? AND s.can_read=1 AND c.cursor>? AND c.cursor<=? ORDER BY c.cursor',(target,start,end))
            if recipient['role']=='worker':
                changes=[c for c in changes if db.execute('SELECT 1 FROM tasks WHERE id=? AND owner=?',(c['task_id'],target)).fetchone()]
            if recipient['role']=='receiver':
                changes=[c for c in changes if db.execute('SELECT 1 FROM tasks WHERE id=? AND receiver=?',(c['task_id'],target)).fetchone()]
            db.execute('INSERT INTO report_cursors VALUES(?,?,?,?) ON CONFLICT(target) DO UPDATE SET cursor=excluded.cursor,last_at=excluded.last_at,scope_hash=excluded.scope_hash',(target,end,now,scope_hash))
            rid=digest(encoded([target,start,end,scope_hash]))[:24]
            body={'changes':changes,'paused':True,'sent':False,'status':'paused_not_sent','target':target,'start':start,'end':end}
            db.execute('INSERT OR IGNORE INTO reports(id,target,start_cursor,end_cursor,scope_hash,body,created) VALUES(?,?,?,?,?,?,?)',(rid,target,start,end,scope_hash,encoded(body),now))
            return dict(body,id=rid)

    def health(self):
        with self.connect() as db:
            return {'ok':db.execute('PRAGMA quick_check').fetchone()[0]=='ok','schema':db.execute("SELECT value FROM meta WHERE key='schema_version'").fetchone()[0],'journal':db.execute('PRAGMA journal_mode').fetchone()[0],'foreignKeys':db.execute('PRAGMA foreign_keys').fetchone()[0], 'paused':True,'adapter':'unknown_unconnected'}

    def backup(self, actor):
        with self.connect() as db:
            require(self.user(db,actor)['role']=='director','director required',403)
            # A database backup is global: require complete project scope, not partial admin scope.
            require(not db.execute('SELECT 1 FROM projects p WHERE NOT EXISTS(SELECT 1 FROM scopes s WHERE s.user_id=? AND s.project_id=p.id AND s.can_read=1)',(actor,)).fetchone(),'global backup scope required',403)
            dest = self.path.parent / ('backup-' + uuid.uuid4().hex + '.sqlite3')
            with sqlite3.connect(dest) as out:
                db.backup(out)
                require(out.execute('PRAGMA integrity_check').fetchone()[0]=='ok','backup failed')
        return {'file':dest.name,'sha256':hashlib.sha256(dest.read_bytes()).hexdigest()}


def restore(source, destination):
    source,destination = Path(source).resolve(),Path(destination).resolve()
    require(source.is_relative_to(ROOT) and destination.is_relative_to(ROOT),'restore must stay in app',400)
    require(source.is_file() and not destination.exists(),'source required; overwrite forbidden',400)
    destination.parent.mkdir(parents=True,exist_ok=True)
    with sqlite3.connect(source.as_uri()+'?mode=ro',uri=True) as src:
        require(src.execute('PRAGMA integrity_check').fetchone()[0]=='ok','invalid backup')
        require(src.execute("SELECT value FROM meta WHERE key='schema_version'").fetchone()[0] in ['1','2'],'unsupported schema')
        with sqlite3.connect(destination) as dst:
            src.backup(dst)
            require(not dst.execute('PRAGMA foreign_key_check').fetchall(),'foreign key violation')
    return {'ok':True,'file':destination.name}
