"""Dedicated SQLite mailboxes for one local copy of the official case A ticket."""
import hashlib
import json
import time

from engine import ROOT, Fault, digest, require, rows
from fixtures import seed_users


MODE = 'fixture_private_case_a_v1'
TICKET = 'FOLD-UI-20261124-01:PILOT-71040934'
PROJECT = 'selfpost-py'
REQUEST = '시험 A의 편집 후보표를 만들어 주세요.'
DIRECTOR = 'local-owner'
WORKER = 'fixture-worker-a'
LEAD = 'fixture-reviewer-2'
INSPECTOR = 'fixture-reviewer-3'
SOURCE = ROOT / 'input-A.json'
SOURCE_HASH = '6981e6a724fe088ada2af37616a3e83121b3875d4873f3cc756f79dcc6e8f9c1'
MAILBOXES = {DIRECTOR: 'case-a/elvin', WORKER: 'case-a/employee', INSPECTOR: 'case-a/team-3'}
HOPS = {'assignment': (DIRECTOR, WORKER), 'submission': (WORKER, INSPECTOR), 'verdict': (INSPECTOR, DIRECTOR)}


def initialize(db):
    # Only a new, isolated pilot DB gets endpoints. Reopening cannot recreate revoked evidence.
    seed_users(db, PROJECT, three_workers=True)
    db.execute("""CREATE TABLE case_a_endpoints (
        actor TEXT PRIMARY KEY, project TEXT NOT NULL, mailbox TEXT NOT NULL UNIQUE,
        transport TEXT NOT NULL, channel TEXT NOT NULL, reply_transport TEXT NOT NULL,
        forwarding TEXT NOT NULL)""")
    db.executemany("INSERT INTO case_a_endpoints VALUES(?,?,?,'sqlite','detached','sqlite','disabled')",
                   [(actor, PROJECT, mailbox) for actor, mailbox in MAILBOXES.items()])
    db.execute("""CREATE TABLE case_a_mail (
        task_id TEXT NOT NULL REFERENCES tasks(id), revision INTEGER NOT NULL, generation INTEGER NOT NULL,
        hop TEXT NOT NULL, sender TEXT NOT NULL REFERENCES users(id), recipient TEXT NOT NULL REFERENCES users(id),
        body TEXT NOT NULL, sha256 TEXT NOT NULL, deposited REAL NOT NULL, received REAL,
        PRIMARY KEY(task_id,revision,generation,hop))""")


def preflight(db, task, stage):
    def blocked(reason):
        raise Fault(503, f'{TICKET} / {stage} / 전송 차단: {reason}')

    if (task['id'], task['project_id'], task['revision'], task['receiver'], task['original']) != (
            TICKET, PROJECT, 1, DIRECTOR, REQUEST):
        blocked('지정된 시험 A 업무·판본·수신자 불일치')
    if db.execute('SELECT 1 FROM outbox WHERE task_id=? LIMIT 1', (TICKET,)).fetchone():
        blocked('같은 업무의 다른 발송 기록이 있어 중복·외부 전달을 배제할 수 없음')
    endpoints = {r['actor']: r for r in db.execute('SELECT * FROM case_a_endpoints')}
    if endpoints.keys() != MAILBOXES.keys():
        blocked('내부 수신자 명부 누락 또는 추가 경로')
    for actor, mailbox in MAILBOXES.items():
        row = endpoints[actor]
        if ((row['project'], row['mailbox'], row['transport'], row['channel'], row['reply_transport'], row['forwarding'])
                != (PROJECT, mailbox, 'sqlite', 'detached', 'sqlite', 'disabled')):
            blocked(f'{mailbox}의 전달 또는 회신 경로가 내부 전용으로 확인되지 않음')
    required_roles = {DIRECTOR: 'director', LEAD: 'reviewer', INSPECTOR: 'reviewer', WORKER: 'worker'}
    available = dict(db.execute("""SELECT u.id,u.role FROM users u JOIN scopes s ON s.user_id=u.id
                                   WHERE s.project_id=? AND s.can_read=1 AND s.can_write=1""", (PROJECT,)))
    if any(available.get(actor) != role for actor, role in required_roles.items()):
        blocked('프로젝트 담당·검수·인수 권한을 확인할 수 없음')
    if stage not in ('council', 'decision'):
        decision = db.execute('SELECT actor,lead,inspector FROM decisions WHERE task_id=? AND revision=?',
                              (TICKET, task['revision'])).fetchone()
        if not decision or tuple(decision) != (DIRECTOR, LEAD, INSPECTOR):
            blocked('지정된 담당 팀장·독립 검수자 결정 누락')


def deposit(db, task, generation, hop, body):
    preflight(db, task, hop)
    sender, recipient = HOPS[hop]
    db.execute("""INSERT INTO case_a_mail(task_id,revision,generation,hop,sender,recipient,body,sha256,deposited)
                  VALUES(?,?,?,?,?,?,?,?,?)""",
               (task['id'], task['revision'], generation, hop, sender, recipient, body, digest(body), time.time()))


def assign(db, task, actor, employee, generation):
    require((actor, employee, generation) == (DIRECTOR, WORKER, 1), 'case A assignment not authorized', 403)
    source = SOURCE.read_bytes()
    require(hashlib.sha256(source).hexdigest() == SOURCE_HASH, 'case A input changed')
    deposit(db, task, generation, 'assignment', source.decode('utf-8'))


def read_mail(db, task, hop, actor, *, acknowledge=False, already_received=False):
    preflight(db, task, hop)
    sender, recipient = HOPS[hop]
    require(actor == recipient, 'wrong private mailbox recipient', 403)
    key = (task['id'], task['revision'], task['generation'], hop)
    mail = db.execute("""SELECT * FROM case_a_mail WHERE task_id=? AND revision=? AND generation=? AND hop=?""",
                      key).fetchone()
    require(mail and (mail['sender'], mail['recipient']) == (sender, recipient)
            and (mail['received'] is not None) == already_received, 'missing or mismatched private delivery')
    require(digest(mail['body']) == mail['sha256'], 'private delivery bytes changed')
    if hop == 'assignment':
        require(mail['sha256'] == SOURCE_HASH, 'case A source hash mismatch')
    else:
        artifact = db.execute('SELECT author,hash,body FROM artifacts WHERE task_id=? AND revision=?',
                              key[:2]).fetchone()
        require(artifact and tuple(artifact) == (WORKER, mail['sha256'], mail['body']),
                'private delivery differs from the submitted revision')
    if acknowledge:
        db.execute("""UPDATE case_a_mail SET received=? WHERE task_id=? AND revision=? AND generation=? AND hop=?""",
                   (time.time(), *key))
    return mail


def inspect_submission(artifact):
    actual = digest(artifact['body'])
    require(actual == artifact['hash'], 'stored submission digest mismatch')
    expected = 'draft,content,revision\nD21,C41,2\nD23,C44,1\n'
    accepted = artifact['body'] == expected
    return dict(hash=actual, verdict='pass' if accepted else 'reject',
                evidence=json.dumps({'fixture': 'PILOT-71040934-A', 'file': 'candidates.csv',
                                     'sourceSha256': SOURCE_HASH, 'expectedSha256': digest(expected),
                                     'readSha256': actual, 'exactBytesMatch': accepted}))


def before_action(db, task, actor, action, data):
    # Runs under the same BEGIN IMMEDIATE as the business transition and its acknowledgements.
    preflight(db, task, action)
    allowed_fields = {
        'council': {'opinion', 'crossReview'}, 'decision': {'lead', 'inspector', 'evidence'},
        'session_received': set(), 'started': {'evidence'}, 'submit': {'body', 'evidence'},
        'review': set(), 'receipt': set(), 'complete': set(),
    }
    require(action in allowed_fields, 'unsupported action on the single case A route', 403)
    require(not (data.keys() - {'revision', 'version', 'generation'} - allowed_fields[action]),
            'private route does not accept caller-provided routing or receipt fields', 400)
    if action == 'council':
        require(actor in ('fixture-reviewer-1', LEAD, INSPECTOR), 'wrong case A council member', 403)
    elif action == 'decision':
        require((actor, data.get('lead'), data.get('inspector')) == (DIRECTOR, LEAD, INSPECTOR),
                'case A decision roles mismatch', 403)
    elif action == 'session_received':
        mail = read_mail(db, task, 'assignment', actor, acknowledge=True)
        return {**data, 'evidence': 'case-a/employee received input ' + mail['sha256']}
    elif action in ('started', 'submit'):
        read_mail(db, task, 'assignment', actor, already_received=True)
    elif action == 'review':
        mail = read_mail(db, task, 'submission', actor, acknowledge=True)
        return {**data, **inspect_submission({'body': mail['body'], 'hash': mail['sha256']})}
    elif action == 'receipt':
        mail = read_mail(db, task, 'verdict', actor, acknowledge=True)
        review = db.execute('SELECT reviewer,verdict,hash FROM reviews WHERE task_id=? AND revision=?',
                            (task['id'], task['revision'])).fetchone()
        require(review and tuple(review) == (INSPECTOR, 'pass', mail['sha256']), 'team 3 verdict mismatch')
        return {**data, 'hash': mail['sha256'], 'evidence': 'case-a/elvin received reviewed bytes ' + mail['sha256']}
    elif action == 'complete':
        read_mail(db, task, 'verdict', actor, already_received=True)
    return data


def after_action(db, task, actor, action, data):
    if action == 'submit':
        deposit(db, task, task['generation'], 'submission', data['body'])
    elif action == 'review' and data['verdict'] == 'pass':
        checked = read_mail(db, task, 'submission', actor, already_received=True)
        deposit(db, task, task['generation'], 'verdict', checked['body'])


def history(db, tid):
    return rows(db, """SELECT task_id,revision,generation,hop,sender,recipient,sha256,deposited,received
                       FROM case_a_mail WHERE task_id=? ORDER BY rowid""", (tid,))
