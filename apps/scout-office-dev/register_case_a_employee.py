"""Enroll the approved internal seat in the local office. This command never dispatches."""
import json
import sqlite3
import subprocess
from contextlib import closing
from pathlib import Path

from case_a_route import PROJECT, REQUEST, TICKET


ROOT = Path(__file__).resolve().parents[2]
OFFICE = ROOT / 'apps/scout-office/data/office.sqlite3'
REGISTRY = ROOT / 'state/cto-council.json'
EMPLOYEE = 'selfpost-case-a-internal'
SESSION = 'selfpost-case-a-PILOT-71040934'
PENDING = 'blocked_pending_verified_session_and_origin'
BOUND = 'blocked_pending_verified_review_and_return'


def register(db, rule, *, proof=None):
    expected = (PROJECT, EMPLOYEE, 1, ['시험 A', REQUEST], False, False,
                'EYR9TVdHpC7ZLpwW', '5qn9cSya8HkeQeez')
    keys = ('project', 'employee', 'revision', 'commands', 'telegram', 'fallback',
            'reviewerSessionId', 'receiverSessionId')
    if tuple(rule[k] for k in keys) != expected:
        raise ValueError('등록 전용 경로와 업무 명부가 일치하지 않습니다.')
    previous = {**rule, 'sessionId': None, 'dispatch': PENDING}
    previous.pop('sessionRuntime', None)
    bound = rule != previous
    if bound:
        if ((rule.get('sessionRuntime'), rule['sessionId'], rule['dispatch']) != ('deepseek-harness', SESSION, BOUND)
                or proof != dict(ticket=TICKET, employee=EMPLOYEE, runtime='deepseek-harness', sessionId=SESSION,
                                 project=PROJECT, provider='inferhub', model='combo/ds1017', reasoningEffort='max',
                                 reopened=True, status='idle', toolCount=0, userInputs=0)):
            raise ValueError('재개한 내부 전용 세션 검증이 필요합니다.')
    db.execute('PRAGMA foreign_keys=ON')
    with db:
        db.execute('BEGIN IMMEDIATE')
        if db.execute("SELECT value FROM meta WHERE key='data_mode'").fetchone() != ('local',):
            raise ValueError('사령부 로컬 운영 명부가 필요합니다.')
        db.execute('INSERT INTO users(id,name,role) VALUES(?,?,?) ON CONFLICT(id) DO NOTHING',
                   (EMPLOYEE, rule['name'], 'worker'))
        db.execute('INSERT INTO employees(user_id,project_id,eligible) VALUES(?,?,0) '
                   'ON CONFLICT(user_id,project_id) DO NOTHING', (EMPLOYEE, PROJECT))
        # No project-wide data access or general allocation rights are needed at enrollment.
        if (db.execute('SELECT name,role FROM users WHERE id=?', (EMPLOYEE,)).fetchone() != (rule['name'], 'worker')
                or db.execute('SELECT project_id,eligible FROM employees WHERE user_id=?', (EMPLOYEE,)).fetchall()
                != [(PROJECT, 0)]
                or db.execute('SELECT 1 FROM scopes WHERE user_id=?', (EMPLOYEE,)).fetchone()):
            raise ValueError('직원 ID 또는 권한이 기존 등록과 충돌합니다.')
        params = (TICKET, PROJECT, TICKET, *rule['commands'])
        matches = '(t.id=? OR (t.project_id=? AND (t.client_request_id=? OR t.original IN (?,?))))'
        if db.execute('SELECT 1 FROM assignments a JOIN tasks t ON t.id=a.task_id WHERE a.employee=? OR '
                      + matches + ' LIMIT 1', (EMPLOYEE, *params)).fetchone():
            raise ValueError('기존 배정 이력이 있어 미실행 등록을 확인할 수 없습니다.')
        key = 'reserved_employee/' + TICKET
        binding = json.dumps(rule, ensure_ascii=False, sort_keys=True)
        if bound:
            db.execute('UPDATE meta SET value=? WHERE key=? AND value=?',
                       (binding, key, json.dumps(previous, ensure_ascii=False, sort_keys=True)))
        else:
            db.execute('INSERT INTO meta(key,value) VALUES(?,?) ON CONFLICT(key) DO NOTHING', (key, binding))
        if db.execute('SELECT value FROM meta WHERE key=?', (key,)).fetchone() != (binding,):
            raise ValueError('기존 업무별 직원 등록과 일치하지 않습니다.')
        # A running older office process can still select a general employee. Enforce the
        # reservation at insertion until a verified intake/return path replaces this hold.
        gate = """CREATE TRIGGER hold_case_a_enrollment BEFORE INSERT ON assignments
            WHEN NEW.employee='selfpost-case-a-internal' OR EXISTS (
                SELECT 1 FROM tasks t WHERE t.id=NEW.task_id AND
                (t.id='FOLD-UI-20261124-01:PILOT-71040934' OR
                (t.project_id='selfpost-py' AND (t.client_request_id='FOLD-UI-20261124-01:PILOT-71040934'
                OR t.original IN ('시험 A','시험 A의 편집 후보표를 만들어 주세요.')))))
            BEGIN SELECT RAISE(ABORT,'case A live dispatch is on hold'); END"""
        saved = db.execute("SELECT sql FROM sqlite_master WHERE type='trigger' AND name='hold_case_a_enrollment'").fetchone()
        if not saved:
            db.execute(gate)
        elif saved != (gate,):
            raise ValueError('기존 시험 A 배정 제한이 다릅니다.')


if __name__ == '__main__':
    rule = json.loads(REGISTRY.read_text(encoding='utf-8'))['ticketEmployees'][TICKET]
    proof = None
    if rule['sessionId'] is not None:
        process = subprocess.run(['node', str(Path(__file__).with_name('case_a_worker_session.mjs')), 'resume'],
                                 check=True, capture_output=True, encoding='utf-8', timeout=30)
        proof = json.loads(process.stdout)
    with closing(sqlite3.connect(OFFICE.as_uri() + '?mode=rw', uri=True)) as db:
        register(db, rule, proof=proof)
    print(f'{TICKET} / {EMPLOYEE} / 등록됨 · 실배정 보류')
