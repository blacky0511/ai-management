"""Read the registered operating Case A and its evidence in one SQLite snapshot."""
from contextlib import closing
import hashlib
import json
import sqlite3

from register_case_a_employee import EMPLOYEE, OFFICE, PROJECT, REGISTRY, REQUEST, SESSION, TICKET


def operating_snapshot(path=OFFICE):
    if path.resolve() != path or not path.is_file():
        raise ValueError("Operating ledger unavailable")
    rule = json.loads(REGISTRY.read_text(encoding='utf-8'))['ticketEmployees'][TICKET]
    with closing(sqlite3.connect(path.as_uri() + '?mode=ro', uri=True, timeout=1)) as db:
        return operating_view(db, rule)


def operating_view(db, rule):
    db.row_factory = sqlite3.Row
    db.execute('BEGIN')
    mode = db.execute("SELECT value FROM meta WHERE key='data_mode'").fetchone()
    binding = db.execute('SELECT value FROM meta WHERE key=?', ('reserved_employee/' + TICKET,)).fetchone()
    if not mode or mode[0] != 'local' or not binding or json.loads(binding[0]) != rule:
        raise ValueError('Unverified operating registry')
    if ((rule['project'], rule['employee'], rule['telegram'], rule['fallback'],
         rule['reviewerSessionId'], rule['receiverSessionId']) !=
            (PROJECT, EMPLOYEE, False, False, 'EYR9TVdHpC7ZLpwW', '5qn9cSya8HkeQeez')):
        raise ValueError('Different Case A participants')
    flags = dict(registered=True, bound=(rule.get('sessionId'), rule.get('sessionRuntime')) ==
                 (SESSION, 'deepseek-harness'))
    result = {'source': 'operating', 'stages': flags, 'record': None}
    matches = db.execute('SELECT * FROM tasks WHERE id=? OR (client_request_id=? AND project_id=?)',
                         (TICKET, TICKET, PROJECT)).fetchall()
    if not matches:
        return result
    if len(matches) != 1:
        raise ValueError('Ambiguous Case A ticket')
    task = matches[0]
    if (task['project_id'] != PROJECT or task['original'] not in ('시험 A', REQUEST)
            or task['receiver'] != rule['receiverSessionId']):
        raise ValueError('Mismatched task')
    flags['ownerDecision'] = task['state'] == 'owner_decision'
    revision = task['revision']
    if task['state'] == 'correction_pending' and db.execute(
        "SELECT 1 FROM reviews WHERE task_id=? AND revision=? AND verdict='reject' AND reviewer=?",
        (task['id'], revision - 1, rule['reviewerSessionId'])
    ).fetchone():
        revision -= 1
    key = (task['id'], revision)
    stages = []
    record = dict(ticket=TICKET, ledgerId=task['id'], title=task['original'], project=PROJECT, revision=revision,
                  generation=task['generation'], worker=task['owner'], stages=stages)
    result['record'] = record
    if task['owner'] is None and task['generation'] == 0 and task['state'] in ('pending','owner_decision'):
        stages.append(dict(kind='pending', at=task['created']))
        return result
    assignments = db.execute('SELECT project_id,employee FROM assignments WHERE task_id=? AND revision=? AND generation=?',
                             (*key, task['generation'])).fetchall()
    if (not flags['bound'] or task['owner'] != EMPLOYEE or len(assignments) != 1
            or tuple(assignments[0]) != (PROJECT, EMPLOYEE)):
        raise ValueError('Mismatched assignment')
    if task['generation'] != 1 or revision != rule['revision']:
        raise ValueError('Unexpected Case A revision or assignment generation')
    stages.append(dict(kind='assigned', at=None))
    events = {r['kind']: r for r in db.execute('SELECT * FROM events WHERE task_id=? AND revision=? AND generation=?',
                                              (*key, task['generation']))}
    for event, kind in [('session_received','received'), ('started','started'), ('author_completed','submitted')]:
        if event in events:
            row = events[event]
            if row['actor'] != EMPLOYEE or not row['evidence'].strip():
                raise ValueError('Mismatched worker evidence')
            stages.append(dict(kind=kind, at=row['created']))
    artifact = db.execute('SELECT * FROM artifacts WHERE task_id=? AND revision=?', key).fetchone()
    if bool(artifact) != ('author_completed' in events):
        raise ValueError('Missing submission evidence')
    if artifact:
        sha = hashlib.sha256(artifact['body'].encode()).hexdigest()
        if artifact['author'] != EMPLOYEE or sha != artifact['hash']:
            raise ValueError('Changed submission')
        stages[-1]['sha256'] = flags['hash'] = sha
        record['submission'] = dict(filename='candidates.csv', body=artifact['body'], sha256=sha)
    review = db.execute('SELECT * FROM reviews WHERE task_id=? AND revision=?', key).fetchone()
    if review:
        if (not artifact or review['hash'] != sha or review['reviewer'] != rule['reviewerSessionId']
                or review['verdict'] not in ('pass','reject') or not review['evidence'].strip()):
            raise ValueError('Mismatched review')
        stages.append(dict(kind='reviewed' if review['verdict']=='pass' else 'rejected', at=None, sha256=sha))
    receipt = db.execute('SELECT * FROM receipts WHERE task_id=? AND revision=?', key).fetchone()
    if receipt:
        if (not review or review['verdict'] != 'pass' or receipt['receiver'] != rule['receiverSessionId']
                or receipt['hash'] != sha or not receipt['evidence'].strip()):
            raise ValueError('Mismatched receipt')
        stages.append(dict(kind='accepted', at=receipt['created'], sha256=sha))
    sequence = ['assigned','received','started','submitted','reviewed','accepted']
    kinds = [s['kind'] for s in stages]
    if kinds != sequence[:len(kinds)] and kinds != sequence[:4] + ['rejected']:
        raise ValueError('Incomplete operating evidence')
    state_kinds = {'assigned': ('assigned',), 'session_received': ('received',), 'started': ('started',),
                   'review_pending': ('submitted',), 'correction_pending': ('rejected',),
                   'receipt_pending': ('reviewed', 'accepted'), 'completed': ('accepted',)}
    if kinds[-1] not in state_kinds.get(task['state'], ()):
        raise ValueError('Operating state differs from receipts')
    flags.update(dict.fromkeys(kinds, True))
    if receipt and db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='case_a_telegram_reply'").fetchone():
        row = db.execute("""SELECT status,posted,origin FROM case_a_telegram_reply WHERE task_id=?
            AND session=? AND sha256=? AND origin>0 AND connection<>'' AND chat>0 AND bot>0 AND chat<>bot""",
            (task['id'], rule['receiverSessionId'], sha)).fetchone()
        if row and row['status']=='sent' and (row['posted'] or 0)>0 and row['posted']!=row['origin']:
            flags['reply'] = 'sent'
            record['reply'] = dict(status='sent', origin=row['origin'], posted=row['posted'])
        elif row and row['status']=='unconfirmed':
            flags['reply'] = 'unconfirmed'
            record['reply'] = dict(status='unconfirmed')
    return result
