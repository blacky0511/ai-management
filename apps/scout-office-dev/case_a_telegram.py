"""Trial A handler for an authenticated channel dispatcher, before ordinary agent/Telegram replies."""
import http.client
import json
import re
import sqlite3
from contextlib import closing
from dataclasses import dataclass

import case_a_route as route
from case_a_board import project_record
from engine import ClosingConnection, Engine, require


ELVIN = '5qn9cSya8HkeQeez'
OFFICE_ELVIN = 'scout-office/elvin'
COMMANDS = ('시험 A', route.REQUEST)


@dataclass(frozen=True)
class Room:
    # Supplied by the authenticated bot connection, never parsed from message text.
    connection: str
    bot: int
    chat: int
    session: str


def positive_id(value):
    return type(value) is int and value > 0


def verified_reply(room, origin, text, message):
    require(isinstance(message, dict), 'missing Telegram receipt', 503)
    reply = message.get('reply_to_message') or {}
    author = message.get('from') or {}
    chat = message.get('chat') or {}
    posted = message.get('message_id')
    require(positive_id(posted) and posted != origin
            and chat.get('type') == 'private' and chat.get('id') == room.chat
            and author.get('id') == room.bot and author.get('is_bot') is True
            and reply.get('message_id') == origin and (reply.get('chat') or {}).get('id') == room.chat
            and message.get('text') == text, 'delivery confirmation does not match original room, message or result', 503)
    return posted


class ElvinBotReplies:
    """One Bot API request on the ingress owner's pinned connection; no redirects or retries."""
    local_fixture = False

    def __init__(self, room, token):
        require(room.session in (ELVIN, OFFICE_ELVIN) and positive_id(room.chat) and positive_id(room.bot)
                and isinstance(token, str) and re.fullmatch(str(room.bot) + r':[A-Za-z0-9_-]+', token),
                'credential does not identify the registered Elvin bot', 403)
        self.room, self._token = room, token

    def send_message(self, room, *, chat_id, text, reply_parameters):
        require(room == self.room and chat_id == room.chat and positive_id(reply_parameters.get('message_id'))
                and set(reply_parameters) == {'message_id','allow_sending_without_reply'}
                and reply_parameters['allow_sending_without_reply'] is False, 'invalid reply destination', 403)
        body = json.dumps({'chat_id': chat_id, 'text': text, 'reply_parameters': reply_parameters},
                          ensure_ascii=False).encode('utf-8')
        with closing(http.client.HTTPSConnection('api.telegram.org', timeout=10)) as connection:
            connection.request('POST', '/bot' + self._token + '/sendMessage', body=body,
                               headers={'Content-Type': 'application/json'})
            response = connection.getresponse()
            require(response.status == 200, 'Telegram delivery unconfirmed', 503)
            ack = json.loads(response.read(65536))
            require(ack.get('ok') is True and isinstance(ack.get('result'), dict), 'invalid Telegram response', 503)
            return ack['result']


class CaseATelegram:
    def __init__(self, engine, room, transport):
        require(engine.route is route, 'private case A runner required')
        require(engine.fixture == transport.local_fixture, 'fixture evidence and live transport cannot be mixed', 403)
        require(room.session == ELVIN and room.connection and positive_id(room.bot)
                and positive_id(room.chat) and room.bot != room.chat, 'official Elvin private room required')
        self.engine, self.room, self.transport = engine, room, transport
        with engine.tx() as db:
            db.execute("""CREATE TABLE IF NOT EXISTS case_a_telegram_reply (
                task_id TEXT PRIMARY KEY REFERENCES tasks(id), connection TEXT NOT NULL,
                bot INTEGER NOT NULL, chat INTEGER NOT NULL, session TEXT NOT NULL, origin INTEGER NOT NULL,
                status TEXT NOT NULL CHECK(status IN ('waiting','unconfirmed','sent')),
                text TEXT, sha256 TEXT, posted INTEGER)""")
            db.execute("""CREATE TRIGGER IF NOT EXISTS case_a_origin_is_immutable
                BEFORE UPDATE OF task_id,connection,bot,chat,session,origin ON case_a_telegram_reply
                BEGIN SELECT RAISE(ABORT,'immutable Telegram origin'); END""")

    def binding(self, db):
        row = db.execute('SELECT * FROM case_a_telegram_reply WHERE task_id=?', (route.TICKET,)).fetchone()
        require(row and (row['connection'], row['bot'], row['chat'], row['session']) ==
                (self.room.connection, self.room.bot, self.room.chat, self.room.session),
                'ticket did not originate on this Elvin connection', 403)
        require(self.transport.room == self.room, 'Elvin return connection changed', 503)
        return row

    def dispatch(self, source, update, ordinary_handler):
        """Entry point before the ordinary channel handler, including its automatic error replies."""
        try:
            require((source.connection, source.bot) == (self.room.connection, self.room.bot),
                    'unexpected bot connection at the Elvin receiver', 403)
            outcome = self.receive(source, update)
        except Exception as error:
            # This is a consumed update. Report to the local caller, never to a chat or fallback.
            return {'handled': True, 'status': 'blocked', 'error': type(error).__name__}
        if outcome is None:
            return ordinary_handler(source, update)
        return {'handled': True, 'status': outcome}

    def receive(self, source, update):
        """None lets the dispatcher handle unrelated traffic. A claimed command never falls back."""
        message = next((m for k, m in update.items() if k in (
            'message','edited_message','channel_post','edited_channel_post','business_message','edited_business_message',
            'guest_message'
        ) and isinstance(m, dict) and (m.get('text') in COMMANDS or m.get('caption') in COMMANDS)), None)
        if message is None:
            # Editing the original command to ordinary text does not release the claimed
            # message to the default auto-reply handler. Message IDs are local to a chat.
            edited = update.get('edited_message')
            if isinstance(edited, dict) and source == self.room and positive_id(edited.get('message_id')):
                chat = edited.get('chat') or {}
                if chat.get('type') == 'private' and chat.get('id') == source.chat:
                    with self.engine.connect() as db:
                        claimed = db.execute("""SELECT 1 FROM case_a_telegram_reply WHERE task_id=?
                            AND connection=? AND bot=? AND chat=? AND session=? AND origin=?""",
                            (route.TICKET, source.connection, source.bot, source.chat, source.session,
                             edited['message_id'])).fetchone()
                    if claimed:
                        return 'ignored'
            return None
        require(source == self.room == self.transport.room, 'wrong case A ingress', 403)
        sender, chat = message.get('from') or {}, message.get('chat') or {}
        require(set(update) == {'update_id','message'} and message is update['message']
                and message.get('text') in COMMANDS
                and type(update['update_id']) is int and update['update_id'] >= 0
                and chat.get('type') == 'private' and positive_id(chat.get('id')) and chat['id'] == self.room.chat
                and positive_id(sender.get('id')) and sender['id'] == self.room.chat and sender.get('is_bot') is False
                and positive_id(message.get('message_id')) and not any(k in message for k in (
                    'forward_origin','forward_from','forward_date','sender_chat','via_bot','message_thread_id',
                    'business_connection_id','direct_messages_topic','guest_query_id','is_automatic_forward')),
                'case A requires a direct original message from the registered owner', 403)

        def bind_origin(db, task):
            route.preflight(db, task, 'council')
            db.execute("""INSERT INTO case_a_telegram_reply(task_id,connection,bot,chat,session,origin,status)
                          VALUES(?,?,?,?,?,?,'waiting')""", (task['id'], source.connection, source.bot,
                          source.chat, source.session, message['message_id']))

        # Register the original message and intake in the same transaction. A PC-only ticket
        # or an old test receipt cannot be adopted by a later Telegram update.
        Engine.intake(self.engine, route.DIRECTOR, dict(projectId=route.PROJECT, clientRequestId=route.TICKET,
                      text=route.REQUEST), on_create=bind_origin)
        return self.resume()

    def resume(self):
        """Resume only a previously bound ticket, including after a process restart."""
        # The runner's children need their own transactions on office.sqlite3. Serialize
        # inbound replays separately; process death releases this SQLite lock automatically.
        lock_path = self.engine.path.with_name('case-a-dispatch-lock.sqlite3')
        with sqlite3.connect(lock_path, timeout=0, factory=ClosingConnection) as lock:
            try:
                lock.execute('BEGIN IMMEDIATE')
            except sqlite3.OperationalError as error:
                if error.sqlite_errorcode == sqlite3.SQLITE_BUSY:
                    return 'waiting'
                raise
            with self.engine.connect() as db:
                saved = self.binding(db)
                if saved['status'] != 'waiting':
                    return saved['status']
                state = self.engine.task(db, route.DIRECTOR, route.TICKET)['state']
            if state != 'completed':
                self.engine.advance(route.TICKET)
        with self.engine.tx() as db:
            saved = self.binding(db)
            if saved['status'] != 'waiting':
                return saved['status']
            task = self.engine.task(db, route.DIRECTOR, route.TICKET)
            record = project_record(db, task)
            if task['state'] != 'completed':
                return 'waiting'
            accepted = record['stages'][-1]
            require(accepted['kind'] == 'accepted', 'matched Elvin receipt required')
            artifact = route.read_mail(db, task, 'verdict', route.DIRECTOR, already_received=True)
            require(artifact['sha256'] == accepted['sha256'], 'receipt and returned bytes differ')
            text = (f"시험 A · {route.TICKET} · 판본 {task['revision']}\n팀장 3 검수 통과 · 엘빈 인수\n"
                    f"candidates.csv\n{artifact['body']}SHA-256 {accepted['sha256']}")
            db.execute("""UPDATE case_a_telegram_reply SET status='unconfirmed',text=?,sha256=?
                          WHERE task_id=?""", (text, accepted['sha256'], route.TICKET))
        # Claim commits before crossing the transport boundary. No retry or substitute room
        # if a timeout, invalid response, or crash leaves delivery uncertain.
        try:
            ack = self.transport.send_message(self.room, chat_id=saved['chat'], text=text, reply_parameters={
                'message_id': saved['origin'], 'allow_sending_without_reply': False})
            return self.confirm(self.transport.room, ack)
        except Exception:
            return 'unconfirmed'

    def confirm(self, source, message):
        """Called only with a trusted transport receipt or a verified read-back, never user input."""
        require(source == self.room and isinstance(message, dict), 'unverified transport receipt', 503)
        with self.engine.tx() as db:
            row = self.binding(db)
            posted = verified_reply(source, row['origin'], row['text'], message)
            require(row['status'] in ('unconfirmed','sent') and row['posted'] in (None, posted),
                    'conflicting Telegram receipt', 503)
            db.execute("UPDATE case_a_telegram_reply SET status='sent',posted=? WHERE task_id=?",
                       (message['message_id'], route.TICKET))
            return 'sent'
