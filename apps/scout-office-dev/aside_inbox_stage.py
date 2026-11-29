"""Fixed local handlers for the development copy of Aside's session runner."""
import json
import re
import sys
from pathlib import Path


def deny_external(event, args):
    if event.startswith(('socket.', 'subprocess.', 'os.spawn', 'os.exec', 'os.startfile')) or event == 'os.system':
        raise PermissionError('case A only allows the local mailbox')


if __name__ == '__main__':
    sys.addaudithook(deny_external)
    # The launcher uses Python -I -S. Only repository modules are added to its import path.
    sys.path.insert(0, str(Path(__file__).resolve().parent))

from case_a_route import DIRECTOR, INSPECTOR, PROJECT, REQUEST, TICKET, WORKER, preflight
from engine import Engine, require
from pc_pilot import InternalCaseA


STAGES = {
    'employee': (WORKER, {'pending', 'assigned', 'session_received', 'started'}),
    'reviewer-3': (INSPECTOR, {'review_pending'}),
    'elvin': (DIRECTOR, {'receipt_pending'}),
}


def run_stage(run_name, stage):
    require(run_name == 'pc-internal-a' or re.fullmatch(r'runner-case-a-[a-z0-9_-]{1,40}', run_name),
            'invalid local runner database')
    actor, states = STAGES[stage]
    engine = InternalCaseA(run_name)
    if stage == 'employee':
        # Register the original request. Each subsequent startRun may advance only its own stage.
        Engine.intake(engine, DIRECTOR, dict(projectId=PROJECT, text=REQUEST, clientRequestId=TICKET))
    try:
        with engine.tx() as db:
            task = engine.task(db, DIRECTOR, TICKET)
            preflight(db, task, 'council' if task['state'] == 'pending' else stage)
        engine.advance(TICKET, allowed_states=states)
        view = engine.detail(DIRECTOR, TICKET)
        transfers = {row['hop']: row for row in view['internalTransfers']}
        if stage == 'employee':
            ready = 'submission' in transfers
        elif stage == 'reviewer-3':
            ready = 'verdict' in transfers and bool(view['reviews'])
        else:
            ready = view['task']['state'] == 'completed' and bool(view['receipts'])
        return dict(taskId=TICKET, stage=stage, state=view['task']['state'], ready=ready,
                    revision=view['task']['revision'], generation=view['task']['generation'],
                    submissionHash=transfers.get('submission', {}).get('sha256'),
                    reviewedHash=view['reviews'][0]['hash'] if view['reviews'] else None,
                    receiptHash=view['receipts'][0]['hash'] if view['receipts'] else None)
    except Exception as exc:
        # Diagnostic mail stays in this dev DB even when a business transaction rolls back.
        # If the DB itself is unavailable the caller receives a local error and stops.
        with engine.tx() as db:
            db.execute("""CREATE TABLE IF NOT EXISTS case_a_runner_errors (
                task_id TEXT NOT NULL REFERENCES tasks(id), actor TEXT NOT NULL, recipient TEXT NOT NULL,
                message TEXT NOT NULL, PRIMARY KEY(task_id, actor, recipient, message))""")
            if db.execute('SELECT 1 FROM tasks WHERE id=?', (TICKET,)).fetchone():
                db.execute('INSERT OR IGNORE INTO case_a_runner_errors VALUES(?,?,?,?)',
                           (TICKET, actor, DIRECTOR, str(exc)))
        raise


if __name__ == '__main__':
    try:
        print(json.dumps(run_stage(*sys.argv[1:]), ensure_ascii=False))
    except Exception as error:
        sys.exit(str(error))
