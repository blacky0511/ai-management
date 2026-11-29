"""Dedicated Elvin bot. The office owns the inbox, role records and Telegram reply receipts."""

import argparse
import getpass
import hashlib
import hmac
import http.client
import json
import os
import re
import secrets
import sqlite3
import subprocess
import sys
import threading
import time
from contextlib import closing

from case_a_route import PROJECT, REQUEST, SOURCE, SOURCE_HASH, TICKET, inspect_submission
from case_a_telegram import COMMANDS, OFFICE_ELVIN, ElvinBotReplies, Room, positive_id, verified_reply
from engine import ClosingConnection, Fault, ROOT, digest, require
import project_orders
import forest_office

DATABASE = ROOT / 'data' / 'telegram-office' / 'office.sqlite3'
STAGES = [
    ('assigned', 'elvin'),
    ('received', 'jean'),
    ('started', 'jean'),
    ('submitted', 'jean'),
    ('reviewed', 'team-3'),
    ('accepted', 'elvin'),
]


def private_message(update):
    if not isinstance(update, dict) or set(update) != {'update_id', 'message'}:
        return None
    msg = update['message']
    if not isinstance(msg, dict):
        return None
    chat, sender = msg.get('chat') or {}, msg.get('from') or {}
    if (
        type(update['update_id']) is not int
        or update['update_id'] < 0
        or chat.get('type') != 'private'
        or not positive_id(chat.get('id'))
        or not positive_id(sender.get('id'))
        or sender['id'] != chat['id']
        or sender.get('is_bot') is not False
        or not positive_id(msg.get('message_id'))
        or not isinstance(msg.get('text'), str)
        or not msg['text'].strip()
        or any(
            k in msg
            for k in (
                'forward_origin',
                'forward_date',
                'forward_from',
                'sender_chat',
                'via_bot',
                'message_thread_id',
                'business_connection_id',
                'direct_messages_topic',
                'guest_query_id',
                'external_reply',
                'is_automatic_forward',
            )
        )
    ):
        return None
    parent = msg.get('reply_to_message')
    if parent is not None and (
        not isinstance(parent, dict)
        or not positive_id(parent.get('message_id'))
        or (parent.get('chat') or {}).get('id') != chat['id']
    ):
        return None
    return msg


def connect(path):
    db = sqlite3.connect(path, timeout=15, factory=ClosingConnection)
    db.row_factory = sqlite3.Row
    db.execute('PRAGMA foreign_keys=ON')
    return db


def result_text(body, sha):
    return f'시험 A · {TICKET} · 판본 1\n팀장 3 검수 통과 · 엘빈 인수\ncandidates.csv\n{body}SHA-256 {sha}'


def trial_request():
    source = SOURCE.read_bytes()
    require(hashlib.sha256(source).hexdigest() == SOURCE_HASH, 'trial input changed')
    return dict(ticket=TICKET, revision=1, input=json.loads(source))


class Office:
    def __init__(self, path, room, *, fixture=False):
        require(
            room.session == OFFICE_ELVIN
            and room.connection == f'office-bot-{room.bot}'
            and positive_id(room.chat)
            and positive_id(room.bot)
            and room.chat != room.bot,
            'dedicated office bot and owner required',
        )
        self.path, self.room, self.fixture = path, room, fixture
        path.parent.mkdir(parents=True, exist_ok=True)
        with connect(path) as db:
            db.executescript("""
                CREATE TABLE IF NOT EXISTS office_bot(singleton INTEGER PRIMARY KEY CHECK(singleton=1),
                    bot INTEGER NOT NULL, owner INTEGER NOT NULL, fixture INTEGER NOT NULL);
                CREATE TABLE IF NOT EXISTS messages(origin INTEGER PRIMARY KEY, update_id INTEGER NOT NULL UNIQUE,
                    text TEXT NOT NULL, parent INTEGER, quote TEXT, trial INTEGER NOT NULL,
                    state TEXT NOT NULL, answer TEXT, posted INTEGER, created REAL NOT NULL);
                CREATE UNIQUE INDEX IF NOT EXISTS one_trial ON messages(trial) WHERE trial=1;
                CREATE TABLE IF NOT EXISTS steps(kind TEXT PRIMARY KEY, origin INTEGER NOT NULL REFERENCES messages(origin),
                    actor TEXT NOT NULL, body TEXT NOT NULL, sha TEXT, created REAL NOT NULL);
            """)
            db.executescript(project_orders.SCHEMA)
            db.execute('INSERT OR IGNORE INTO office_bot VALUES(1,?,?,?)', (room.bot, room.chat, int(fixture)))
            require(
                tuple(db.execute('SELECT bot,owner,fixture FROM office_bot').fetchone())
                == (room.bot, room.chat, int(fixture)),
                'office ledger belongs to a different bot, owner or mode',
            )

    def receive(self, update):
        msg = private_message(update)
        if msg is None or msg['chat']['id'] != self.room.chat:
            return 'ignored'
        text, origin = msg['text'], msg['message_id']
        parent = msg.get('reply_to_message') or {}
        with connect(self.path) as db:
            db.execute('BEGIN IMMEDIATE')
            if db.execute(
                'SELECT 1 FROM messages WHERE origin=? OR update_id=?', (origin, update['update_id'])
            ).fetchone():
                return 'duplicate'
            trial = text in COMMANDS
            if trial and db.execute('SELECT 1 FROM messages WHERE trial=1').fetchone():
                return 'duplicate'
            db.execute(
                """INSERT INTO messages(origin,update_id,text,parent,quote,trial,state,created)
                          VALUES(?,?,?,?,?,?,'pending',?)""",
                (
                    origin,
                    update['update_id'],
                    text,
                    parent.get('message_id'),
                    parent.get('text'),
                    trial,
                    time.time(),
                ),
            )
        return 'received'

    def step(self, origin, kind, actor, body='', sha=None):
        with connect(self.path) as db:
            db.execute('INSERT INTO steps VALUES(?,?,?,?,?,?)', (kind, origin, actor, body, sha, time.time()))

    def trial(self, origin, ask):
        request = trial_request()
        self.step(origin, 'assigned', 'elvin', REQUEST)

        def started():
            with connect(self.path) as db:
                db.executemany(
                    'INSERT INTO steps VALUES(?,?,?,?,?,?)',
                    [
                        ('received', origin, 'jean', SOURCE_HASH, None, time.time()),
                        ('started', origin, 'jean', '', None, time.time()),
                    ],
                )

        submission = ask('jean', request, started)
        body = submission['csv']
        require(
            submission.get('ticket') == TICKET
            and submission.get('revision') == 1
            and isinstance(body, str)
            and 0 < len(body) < 3200,
            'invalid worker submission',
        )
        with connect(self.path) as db:
            require(
                db.execute("SELECT 1 FROM steps WHERE origin=? AND kind='started'", (origin,)).fetchone(),
                'worker start was not acknowledged',
            )
        sha = digest(body)
        self.step(origin, 'submitted', 'jean', body, sha)
        return self.review(origin, ask, {**request, 'csv': body, 'sha256': sha})

    def review(self, origin, ask, evidence):
        sha, body = evidence['sha256'], evidence['csv']
        review = ask('team-3', evidence)
        require(
            review.get('ticket') == TICKET
            and review.get('revision') == 1
            and review.get('sha256') == sha
            and isinstance(review.get('evidence'), str)
            and review['evidence'].strip()
            and review.get('verdict') in ('pass', 'reject'),
            'review does not identify the submitted revision',
        )
        checked = inspect_submission(dict(hash=sha, body=body))
        if review['verdict'] != 'pass' or checked['verdict'] != 'pass':
            self.step(origin, 'rejected', 'team-3', json.dumps(review, ensure_ascii=False), sha)
            return None
        self.step(origin, 'reviewed', 'team-3', json.dumps(review, ensure_ascii=False), sha)
        return self.accept(origin, ask, evidence, review)

    def accept(self, origin, ask, evidence, review):
        sha, body = evidence['sha256'], evidence['csv']
        receipt = ask('elvin-receipt', {**evidence, 'review': review})
        require(
            receipt.get('ticket') == TICKET
            and receipt.get('revision') == 1
            and receipt.get('sha256') == sha
            and receipt.get('accepted') is True,
            'missing matching Elvin acceptance',
        )
        # Acceptance and the unsent reply become durable together. After a restart
        # only the Telegram delivery remains, without another employee or reviewer call.
        with connect(self.path) as db:
            db.execute(
                'INSERT INTO steps VALUES(?,?,?,?,?,?)',
                ('accepted', origin, 'elvin', json.dumps(receipt, ensure_ascii=False), sha, time.time()),
            )
            db.execute(
                "UPDATE messages SET state='ready',answer=? WHERE origin=?", (result_text(body, sha), origin)
            )
        return True

    def resume_review(self, ask):
        # Only a failed model step with a committed submission is eligible. Delivery
        # and worker execution are outside this recovery path.
        with connect(self.path) as db:
            db.execute('BEGIN IMMEDIATE')
            row = db.execute("""SELECT origin FROM messages WHERE trial=1 AND state='blocked'
                                AND posted IS NULL AND answer IS NULL""").fetchone()
            require(row, 'no blocked, undelivered trial to review')
            origin = row['origin']
            record = snapshot(self.path, fixture=self.fixture)['record']
            stage = record['stages'][-1]['kind']
            require(stage in ('submitted', 'reviewed'), 'no recoverable review stage')
            submission = record['submission']
            evidence = {**trial_request(), 'csv': submission['body'], 'sha256': submission['sha256']}
            review = None
            if stage == 'reviewed':
                proof = db.execute("SELECT body FROM steps WHERE origin=? AND kind='reviewed'", (origin,)).fetchone()
                review = json.loads(proof['body'])
            db.execute("UPDATE messages SET state='working' WHERE origin=?", (origin,))
        try:
            ok = self.review(origin, ask, evidence) if review is None else self.accept(origin, ask, evidence, review)
        except Exception:
            with connect(self.path) as db:
                db.execute("UPDATE messages SET state='blocked' WHERE origin=? AND state='working'", (origin,))
            raise
        if not ok:
            with connect(self.path) as db:
                db.execute("UPDATE messages SET state='rejected' WHERE origin=?", (origin,))

    def process_one(self, ask, wire):
        require(wire.room == self.room and wire.local_fixture == self.fixture, 'wrong reply transport')
        with connect(self.path) as db:
            db.execute('BEGIN IMMEDIATE')
            row = db.execute(
                "SELECT * FROM messages WHERE state IN ('ready','pending') ORDER BY origin LIMIT 1"
            ).fetchone()
            if not row:
                return False
            origin = row['origin']
            if row['state'] == 'ready':
                order = db.execute('SELECT * FROM project_orders WHERE origin=?', (origin,)).fetchone()
                if order:
                    try:
                        require(row['answer'] == project_orders.reviewed_answer(order), 'different review answer')
                    except (Fault, KeyError, ValueError, TypeError):
                        db.execute("UPDATE messages SET state='blocked' WHERE origin=?", (origin,))
                        return True
                if row['trial']:
                    try:
                        record = snapshot(self.path, fixture=self.fixture)['record']
                        require(
                            record and record['stages'][-1]['kind'] == 'accepted' and record['reply'] is None,
                            'missing acceptance before send',
                        )
                        submission = record['submission']
                        require(
                            row['answer'] == result_text(submission['body'], submission['sha256']),
                            'reply differs from the accepted submission',
                        )
                    except (Fault, ValueError, KeyError, TypeError):
                        db.execute("UPDATE messages SET state='blocked' WHERE origin=?", (origin,))
                        return True
                db.execute("UPDATE messages SET state='unconfirmed' WHERE origin=?", (origin,))
            else:
                db.execute("UPDATE messages SET state='working' WHERE origin=?", (origin,))
        # Persist the claim before either external call. Ambiguous calls require inspection, never replay.
        if row['state'] == 'ready':
            ack = wire.send_message(
                self.room,
                chat_id=self.room.chat,
                text=row['answer'],
                reply_parameters={'message_id': origin, 'allow_sending_without_reply': False},
            )
            posted = verified_reply(self.room, origin, row['answer'], ack)
            with connect(self.path) as db:
                db.execute(
                    "UPDATE messages SET state='sent',posted=? WHERE origin=? AND state='unconfirmed'",
                    (posted, origin),
                )
            return True
        try:
            if row['trial']:
                if self.trial(origin, ask):
                    return True
                answer = None
            else:
                project = project_orders.explicit_project(row['text'])
                if project:
                    project_orders.run_order(self, row, project, ask, connect)
                    return True
                with connect(self.path) as db:
                    history = [
                        dict(r)
                        for r in db.execute(
                            """SELECT origin,text,parent,answer,posted FROM messages
                        WHERE origin<? AND state='sent' ORDER BY origin DESC LIMIT 8""",
                            (origin,),
                        )
                    ]
                decision = ask(
                    'elvin-chat',
                    dict(
                        text=row['text'],
                        message_id=origin,
                        reply_to_message_id=row['parent'],
                        reply_to_text=row['quote'],
                        history=history[::-1],
                        projects=project_orders.PROJECTS,
                        case=snapshot(self.path, fixture=self.fixture)['record'],
                    ),
                )
                if decision.get('delegate') is not None:
                    project_orders.run_order(self, row, decision['delegate'], ask, connect)
                    return True
                answer = decision['answer']
                require(
                    isinstance(answer, str)
                    and 0 < len(answer.strip())
                    and len(answer.encode('utf-16-le')) <= 8192,
                    'invalid Elvin answer',
                )
        except Exception:
            with connect(self.path) as db:
                db.execute("UPDATE messages SET state='blocked' WHERE origin=?", (origin,))
            raise
        with connect(self.path) as db:
            db.execute(
                "UPDATE messages SET state=?,answer=? WHERE origin=?",
                ('ready' if answer is not None else 'rejected', answer, origin),
            )
        return True


def snapshot(path=DATABASE, *, fixture=False, required=False):
    view = dict(source='operating', record=None)
    if not required and not path.exists():
        return view
    with closing(sqlite3.connect(path.resolve().as_uri() + '?mode=ro', uri=True)) as db:
        db.row_factory = sqlite3.Row
        db.execute('BEGIN')
        binding = db.execute('SELECT fixture FROM office_bot WHERE singleton=1').fetchone()
        require(binding and binding[0] == int(fixture), 'wrong board source')
        job = db.execute('SELECT * FROM messages WHERE trial=1').fetchone()
        if job is None:
            return view
        record = dict(
            ticket=TICKET,
            project=PROJECT,
            title=REQUEST,
            originalText=job['text'],
            revision=1,
            generation=0,
            worker=None,
            reply=None,
            stages=[dict(kind='pending', at=job['created'])],
        )
        view['record'] = record
        steps = list(db.execute('SELECT * FROM steps WHERE origin=? ORDER BY rowid', (job['origin'],)))
        if steps:
            sequence = [(s['kind'], s['actor']) for s in steps]
            require(
                sequence == STAGES[: len(sequence)] or sequence == STAGES[:4] + [('rejected', 'team-3')],
                'invalid office trial sequence',
            )
            record.update(generation=1, worker='jean', stages=[])
        for step in steps:
            stage = dict(kind=step['kind'], at=step['created'])
            if step['kind'] == 'submitted':
                require(step['sha'] == digest(step['body']), 'changed submission')
                record['submission'] = dict(filename='candidates.csv', body=step['body'], sha256=step['sha'])
            if step['kind'] in ('submitted', 'reviewed', 'accepted', 'rejected'):
                require(step['sha'] == record['submission']['sha256'], 'different submission in case history')
                stage['sha256'] = step['sha']
            if step['kind'] in ('reviewed', 'accepted'):
                proof = json.loads(step['body'])
                require(
                    proof.get('ticket') == TICKET
                    and proof.get('revision') == 1
                    and proof.get('sha256') == step['sha'],
                    'mismatched review or receipt',
                )
                if step['kind'] == 'reviewed':
                    require(
                        proof.get('verdict') == 'pass'
                        and inspect_submission(dict(body=record['submission']['body'], hash=step['sha']))[
                            'verdict'
                        ]
                        == 'pass',
                        'submission failed independent review',
                    )
                else:
                    require(proof.get('accepted') is True, 'missing acceptance')
            record['stages'].append(stage)
        if job['state'] in ('sent', 'unconfirmed'):
            require(record['stages'][-1]['kind'] == 'accepted', 'reply before acceptance')
            record['reply'] = dict(status=job['state'], origin=job['origin'], posted=job['posted'])
        return view


def model_answer(role, payload, started=None, *, settings=None):
    if settings and (settings.get('modelProvider') == 'codex_subscription' or settings.get('provider') == 'codex_subscription'):
        require(False, 'Codex 구독 경로 준비/연결 필요', 503)
    # Pass only OS runtime variables and the model credential. In particular the bot token
    # and the owner's pairing code are never inherited by a role process.
    allowed = {
        'SYSTEMROOT',
        'WINDIR',
        'PATH',
        'PATHEXT',
        'LOCALAPPDATA',
        'USERPROFILE',
        'HOMEDRIVE',
        'HOMEPATH',
        'TEMP',
        'TMP',
        'APPDATA',
        'DSH_INFERHUB_API_KEY',
    }
    env = {k: v for k, v in os.environ.items() if k.upper() in allowed}
    if role != '--check':
        if settings is None:
            if role == 'project-worker':
                actor = project_orders.OWNERS.get(payload['projectId'])
            else:
                actor = {'jean':'jean', 'team-3':'team-3', 'project-review':'team-3',
                         'elvin-chat':'erwin', 'elvin-web-chat':'erwin', 'elvin-receipt':'erwin'}.get(role)
            settings = forest_office.runtime_profile(actor, forest_office.DATABASE)
        if settings.get('modelProvider') == 'codex_subscription' or settings.get('provider') == 'codex_subscription':
            require(False, 'Codex 구독 경로 준비/연결 필요', 503)
        if 'DSH_INFERHUB_API_KEY' not in env:
            key = saved_office_secret('ScoutOffice/Models/InferHub')
            require(key, 'office model credential missing', 503)
            env['DSH_INFERHUB_API_KEY'] = key
    envelope = {'payload': payload, 'settings': settings} if settings is not None else {'payload': payload}
    with subprocess.Popen(
        ['node', str(ROOT / 'office_agent.mjs'), role],
        cwd=ROOT,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        encoding='utf-8',
    ) as proc:
        deadline = threading.Timer(240, proc.kill)
        deadline.start()
        try:
            proc.stdin.write(json.dumps(envelope, ensure_ascii=False))
            proc.stdin.close()
            if started:
                ack = json.loads(proc.stdout.readline())
                require(
                    ack == dict(event='worker-started', ticket=payload['ticket'], revision=payload['revision']),
                    'invalid worker start confirmation',
                )
                started()
            output = proc.stdout.read()
            require(proc.wait() == 0, 'office model call did not complete', 503)
            result = json.loads(output)
        finally:
            deadline.cancel()
            if proc.poll() is None:
                proc.kill()
    require(isinstance(result, dict), 'invalid office model response')
    return result


class BotInput:
    def __init__(self, token):
        require(
            isinstance(token, str) and re.fullmatch(r'[1-9][0-9]*:[A-Za-z0-9_-]+', token),
            'dedicated Telegram bot token required',
        )
        self.token = token
        self.bot = int(token.partition(':')[0])

    def call(self, method, body):
        require(method in ('getMe', 'getWebhookInfo', 'getUpdates'), 'unexpected Telegram method')
        with closing(http.client.HTTPSConnection('api.telegram.org', timeout=35)) as conn:
            conn.request(
                'POST',
                f'/bot{self.token}/{method}',
                body=json.dumps(body).encode(),
                headers={'Content-Type': 'application/json'},
            )
            response = conn.getresponse()
            if method == 'getUpdates' and (response.status == 429 or response.status >= 500):
                raise ConnectionError('Telegram poll temporarily unavailable')
            require(response.status == 200, f'Telegram {method} returned HTTP {response.status}', 503)
            reply = json.loads(response.read(2_000_000))
            require(reply.get('ok') is True, 'unconfirmed Telegram response', 503)
            return reply['result']

    def updates(self, offset):
        delay = 2
        while True:
            try:
                result = self.call(
                    'getUpdates', dict(offset=offset, timeout=20, limit=10, allowed_updates=['message'])
                )
                require(isinstance(result, list), 'invalid Telegram updates')
                return result
            except (OSError, http.client.HTTPException):
                time.sleep(delay)
                delay = min(delay * 2, 60)

    def identity(self):
        me = self.call('getMe', {})
        require(
            me.get('is_bot') is True and me.get('id') == self.bot and isinstance(me.get('username'), str),
            'new bot identity mismatch',
        )
        require(self.call('getWebhookInfo', {}).get('url') == '', 'bot already has a webhook; select the new bot')
        return me['username']


def pair(api, username):
    code = secrets.token_urlsafe(24)
    print(f'대표 계정에서 이 링크를 열고 시작을 누르세요. https://t.me/{username}?start={code}', flush=True)
    offset = 0
    while True:
        batch = api.updates(offset)
        for event in batch:
            msg = private_message(event)
            if msg and hmac.compare_digest(msg['text'].encode(), ('/start ' + code).encode()):
                return msg['chat']['id'], event['update_id'] + 1
        offset = batch[-1]['update_id'] + 1 if batch else 0


def serve(*, token, path=DATABASE):
    path.parent.mkdir(parents=True, exist_ok=True)
    # Keep just one polling owner, including during pairing. Process exit releases the lock.
    with closing(sqlite3.connect(path.with_name('receiver-lock.sqlite3'), timeout=0)) as lock:
        try:
            lock.execute('BEGIN IMMEDIATE')
        except sqlite3.OperationalError as exc:
            if exc.sqlite_errorcode == sqlite3.SQLITE_BUSY:
                raise SystemExit('이 지휘소의 수신기가 이미 실행 중입니다.') from None
            raise
        receive_loop(token, path)


def receive_loop(token, path):
    can_run = bool(os.environ.get('DSH_INFERHUB_API_KEY'))
    if can_run:
        require(model_answer('--check', {}).get('tools') == 0, '내부 전용 모델 실행기 확인 실패')
    else:
        print(
            '수신 전용 · 새 메시지는 원장에 보관합니다. 모델 실행에는 DSH_INFERHUB_API_KEY가 필요합니다.',
            flush=True,
        )
    api = BotInput(token)
    username = api.identity()
    offset = 0
    if path.is_file():
        with closing(sqlite3.connect(path.resolve().as_uri() + '?mode=ro', uri=True)) as db:
            binding = db.execute('SELECT bot,owner,fixture FROM office_bot WHERE singleton=1').fetchone()
        require(binding and binding[0] == api.bot and binding[2] == 0, '다른 봇 또는 시험용 원장입니다.')
        owner = binding[1]
    else:
        owner, offset = pair(api, username)
    room = Room(f'office-bot-{api.bot}', api.bot, owner, OFFICE_ELVIN)
    office, wire = Office(path, room), ElvinBotReplies(room, token)
    print(f'@{username} · 엘빈 개인방 수신 중', flush=True)
    while True:
        try:
            if not can_run:
                model_key = saved_office_secret('ScoutOffice/Models/InferHub')
                if model_key:
                    os.environ['DSH_INFERHUB_API_KEY'] = model_key
                    require(model_answer('--check', {}).get('tools') == 0, '내부 전용 모델 실행기 확인 실패')
                    can_run = True
            while can_run and office.process_one(model_answer, wire):
                pass
        except Exception as exc:
            # Details and credentials from transports/models do not belong in logs.
            print(f'처리 보류 ({type(exc).__name__}). 원장 상태를 확인하세요.', flush=True)
        batch = api.updates(offset)
        for event in batch:
            # A repeated pairing update can arrive after a crash before Telegram's acknowledgement.
            msg = private_message(event)
            if msg is None or not msg['text'].startswith('/start '):
                office.receive(event)
        # Only acknowledge a batch after every accepted update has committed to SQLite.
        offset = batch[-1]['update_id'] + 1 if batch else 0


def saved_office_secret(target):
    """Read a named credential in this office's own Windows credential namespace."""
    require(target in ('ScoutOffice/Telegram/ElvinBot', 'ScoutOffice/Models/InferHub'), 'unknown office credential')
    if os.name != 'nt':
        return None
    try:
        import win32cred
        import pywintypes
    except ImportError:
        return None
    try:
        entry = win32cred.CredRead(target, win32cred.CRED_TYPE_GENERIC)
    except pywintypes.error as exc:
        if exc.winerror == 1168:
            return None
        raise
    return entry['CredentialBlob'].decode('utf-16-le')


def saved_bot_token():
    return saved_office_secret('ScoutOffice/Telegram/ElvinBot')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description='조사병단 지휘소 전용 엘빈 텔레그램')
    action = parser.add_mutually_exclusive_group()
    action.add_argument('--connect', action='store_true', help='새 전용 봇으로 대표 개인방 연결 및 수신')
    action.add_argument('--model-key', action='store_true', help='이 PC의 지휘소 전용 모델 키를 Windows에 저장')
    action.add_argument('--resume-review', action='store_true', help='보류된 시험 A의 동일 제출본으로 검수 또는 인수 재개')
    parser.add_argument('--non-interactive', action='store_true', help='저장된 자격 증명만 사용')
    args = parser.parse_args()
    if args.model_key:
        import win32cred
        key = getpass.getpass('지휘소용 InferHub 모델 키 (숨김, Enter는 취소): ').strip()
        if key:
            win32cred.CredWrite(dict(TargetName='ScoutOffice/Models/InferHub', Type=win32cred.CRED_TYPE_GENERIC,
                                     UserName='InferHub', CredentialBlob=key, Persist=win32cred.CRED_PERSIST_LOCAL_MACHINE))
            print('지휘소 전용 모델 키를 저장했습니다.')
    elif args.resume_review:
        token = saved_bot_token()
        bot = BotInput(token).bot
        with closing(sqlite3.connect(DATABASE.as_uri() + '?mode=ro', uri=True)) as db:
            binding = db.execute('SELECT bot,owner,fixture FROM office_bot WHERE singleton=1').fetchone()
        require(binding and binding[0] == bot and binding[2] == 0, 'different office ledger')
        key = saved_office_secret('ScoutOffice/Models/InferHub')
        require(key, 'missing office model credential')
        os.environ['DSH_INFERHUB_API_KEY'] = key
        room = Room(f'office-bot-{bot}', bot, binding[1], OFFICE_ELVIN)
        Office(DATABASE, room).resume_review(model_answer)
    elif args.connect:
        token = os.environ.get('SCOUT_ELVIN_BOT_TOKEN') or saved_bot_token()
        if not token:
            if args.non_interactive:
                raise SystemExit('새 지휘소 봇 자격 증명이 필요합니다.')
            token = getpass.getpass('새 엘빈 봇 토큰 (숨김): ')
        if (not args.non_interactive and not os.environ.get('DSH_INFERHUB_API_KEY')
                and not saved_office_secret('ScoutOffice/Models/InferHub') and sys.stdin.isatty()):
            key = getpass.getpass('DeepSeek 모델 키 (숨김, Enter는 수신만): ')
            if key:
                os.environ['DSH_INFERHUB_API_KEY'] = key
        try:
            serve(token=token)
        except KeyboardInterrupt:
            pass
        except Exception as exc:
            raise SystemExit(
                str(exc) if isinstance(exc, Fault) else '연결 중단. 기존 접수 기록은 보관됩니다.'
            ) from None
    else:
        parser.print_help()
