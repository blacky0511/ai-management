"""Read a single consistent snapshot of the local Case A mailboxes, without starting an engine."""
import sqlite3
from contextlib import closing

import case_a_route as route
from engine import ROOT, require


DATABASE = ROOT / 'pilot-runs' / 'pc-internal-a' / 'office.sqlite3'


def snapshot(path=DATABASE):
    require(path.resolve() == path, 'redirected pilot path', 503)
    if not path.exists():
        return None
    with closing(sqlite3.connect(path.as_uri() + '?mode=ro', uri=True, timeout=1)) as db:
        db.row_factory = sqlite3.Row
        db.execute('BEGIN')
        mode = db.execute("SELECT value FROM meta WHERE key='data_mode'").fetchone()
        require(mode and mode[0] == route.MODE, 'not the private case A fixture', 503)
        row = db.execute('SELECT * FROM tasks WHERE id=?', (route.TICKET,)).fetchone()
        if not row:
            return None
        return project_record(db, dict(row))


def project_record(db, task):
    ticket = task['id']
    state = task['state']
    rejected = state == 'correction_pending' and task['revision'] == 2
    if rejected:
        # Only revision one passed through these mailboxes; its rejection is still visible.
        task = {**task, 'revision': 1}
    route.preflight(db, task, 'decision' if state == 'pending' else 'board')
    result = dict(ticket=ticket, project=route.PROJECT, title=task['original'], revision=task['revision'],
                  generation=task['generation'], worker=task['owner'], stages=[])
    stages = result['stages']
    if state == 'pending':
        require(task['owner'] is None and task['generation'] == 0, 'invalid unassigned task')
        stages.append(dict(kind='pending', at=task['created']))
        return result
    require(task['owner'] == route.WORKER and task['generation'] == 1, 'wrong assigned worker or generation')
    key = (ticket, task['revision'], task['generation'])
    assignment = db.execute("""SELECT employee,project_id FROM assignments
        WHERE task_id=? AND revision=? AND generation=?""", key).fetchone()
    require(assignment and tuple(assignment) == (route.WORKER, route.PROJECT), 'missing assignment')
    events = {r['kind']: r for r in db.execute("""SELECT kind,actor,created FROM events
        WHERE task_id=? AND revision=? AND generation=?""", key)}
    require(all(r['actor'] == route.WORKER for r in events.values()), 'wrong event author')
    received = 'session_received' in events
    mail = route.read_mail(db, task, 'assignment', route.WORKER, already_received=received)
    stages.append(dict(kind='assigned', at=mail['deposited']))
    if received:
        stages.append(dict(kind='received', at=mail['received']))
    if 'started' in events:
        stages.append(dict(kind='started', at=events['started']['created']))

    artifact = db.execute('SELECT * FROM artifacts WHERE task_id=? AND revision=?', key[:2]).fetchone()
    review = db.execute('SELECT reviewer,hash,verdict FROM reviews WHERE task_id=? AND revision=?', key[:2]).fetchone()
    receipt = db.execute('SELECT receiver,hash,created FROM receipts WHERE task_id=? AND revision=?', key[:2]).fetchone()
    require(bool(artifact) == ('author_completed' in events), 'submission event mismatch')
    if artifact:
        mail = route.read_mail(db, task, 'submission', route.INSPECTOR, already_received=bool(review))
        result['submission'] = dict(filename='candidates.csv', body=mail['body'], sha256=mail['sha256'])
        stages.append(dict(kind='submitted', at=mail['deposited'], sha256=mail['sha256']))
        if review:
            checked = route.inspect_submission(artifact)
            require(tuple(review) == (route.INSPECTOR, checked['hash'], checked['verdict']), 'incorrect team 3 verdict')
            stages.append(dict(kind='reviewed' if review['verdict'] == 'pass' else 'rejected',
                               at=mail['received'], sha256=review['hash']))
            if review['verdict'] == 'pass':
                returned = route.read_mail(db, task, 'verdict', route.DIRECTOR, already_received=bool(receipt))
                if receipt:
                    require((receipt['receiver'], receipt['hash']) == (route.DIRECTOR, returned['sha256']),
                            'incorrect Elvin receipt')
                    stages.append(dict(kind='accepted', at=receipt['created'], sha256=receipt['hash']))
    require(not review or artifact, 'review without submission')
    require(not receipt or (review and review['verdict'] == 'pass'), 'receipt without approval')
    sequence = ['assigned', 'received', 'started', 'submitted', 'reviewed', 'accepted']
    lengths = {'assigned': 1, 'session_received': 2, 'started': 3, 'review_pending': 4,
               'receipt_pending': 6 if receipt else 5, 'completed': 6}
    if rejected:
        expected = sequence[:4] + ['rejected']
    else:
        require(state in lengths, 'unknown case A work stage')
        expected = sequence[:lengths[state]]
    require([entry['kind'] for entry in stages] == expected, 'incomplete case A evidence')
    return result
