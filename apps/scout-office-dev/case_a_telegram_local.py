"""Run one authenticated test update through the local channel/runner, with a disk-backed Telegram double."""
import argparse
import json
import re
import sqlite3
from dataclasses import asdict

from case_a_telegram import CaseATelegram, ELVIN, Room
from case_a_route import TICKET
from engine import ClosingConnection, require
from pc_pilot import RunnerCaseA


LOCAL_ROOM = Room('fixture-elvin-bot', 17001, 28002, ELVIN)


def local_update(message_id=41, text='시험 A'):
    return {'update_id': message_id, 'message': {'message_id': message_id, 'text': text,
            'chat': {'type': 'private', 'id': LOCAL_ROOM.chat},
            'from': {'id': LOCAL_ROOM.chat, 'is_bot': False}}}


class LocalTelegram:
    """Independent transport store: duplicates are observable, not eliminated by the test double."""
    room = LOCAL_ROOM
    local_fixture = True

    def __init__(self, path):
        self.path = path
        with sqlite3.connect(path, factory=ClosingConnection) as db:
            db.execute('CREATE TABLE IF NOT EXISTS messages(id INTEGER PRIMARY KEY AUTOINCREMENT, body TEXT NOT NULL)')

    def send_message(self, room, *, chat_id, text, reply_parameters):
        require(room == self.room and chat_id == room.chat and reply_parameters['allow_sending_without_reply'] is False,
                'unexpected local Telegram destination')
        with sqlite3.connect(self.path, factory=ClosingConnection) as db:
            chat = {'id': chat_id, 'type': 'private'}
            message = {'chat': chat, 'from': {'id': room.bot, 'is_bot': True}, 'text': text,
                       'reply_to_message': {'message_id': reply_parameters['message_id'], 'chat': chat}}
            result = db.execute('INSERT INTO messages(body) VALUES(?)', (json.dumps(message, ensure_ascii=False),))
            return {**message, 'message_id': 1000000 + result.lastrowid}

    def messages(self):
        with sqlite3.connect(self.path, factory=ClosingConnection) as db:
            return [{**json.loads(body), 'message_id': 1000000 + rowid}
                    for rowid, body in db.execute('SELECT id,body FROM messages ORDER BY id')]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--run', default='runner-case-a-telegram', help='isolated local trial directory')
    name = parser.parse_args().run
    require(re.fullmatch(r'runner-case-a-telegram[a-z0-9_-]{0,25}', name), 'isolated Telegram pilot required')
    engine = RunnerCaseA(name)
    wire = LocalTelegram(engine.path.parent / 'telegram-double.sqlite3')
    handler = CaseATelegram(engine, LOCAL_ROOM, wire)
    def ordinary(source, update):
        raise RuntimeError('trial entered the ordinary channel')
    for message_id in (41, 41, 42):
        outcome = handler.dispatch(LOCAL_ROOM, local_update(message_id), ordinary)
        require(outcome == {'handled': True, 'status': 'sent'}, 'unconfirmed local reply: ' + repr(outcome))
    messages = wire.messages()
    require(len(messages) == 1, 'expected one message in the local transport')
    view = engine.detail('local-owner', TICKET)
    artifact, = view['artifacts']
    review, = view['reviews']
    receipt, = view['receipts']
    reply = messages[0]
    require(artifact['hash'] == review['hash'] == receipt['hash'] and artifact['body'] in reply['text']
            and artifact['hash'] in reply['text'] and reply['reply_to_message']['message_id'] == 41
            and len(view['assignments']) == sum(e['kind'] == 'started' for e in view['events']) == 1
            and not view['outbox'], 'unverified local case A result')
    proof = {'mode': 'local Telegram double', 'ticket': TICKET, 'revision': artifact['revision'],
             'origin': asdict(LOCAL_ROOM), 'originMessage': reply['reply_to_message']['message_id'],
             'submission': artifact['hash'], 'team3': review['hash'], 'elvin': receipt['hash'],
             'internalTransfers': [m['hop'] for m in view['internalTransfers']],
             'assignments': len(view['assignments']), 'starts': sum(e['kind'] == 'started' for e in view['events']),
             'finalMessages': len(messages), 'otherRoomMessages': sum(m['chat']['id'] != LOCAL_ROOM.chat or
                 m['from']['id'] != LOCAL_ROOM.bot for m in messages), 'postedMessage': reply['message_id']}
    output = json.dumps(proof, ensure_ascii=False, indent=2)
    target = engine.path.parent / 'return-proof.json'
    if target.exists():
        require(json.loads(target.read_text(encoding='utf-8')) == proof, 'prior proof differs')
    else:
        with target.open('x', encoding='utf-8') as stream:
            stream.write(output)
    print(output)


if __name__ == '__main__':
    main()
