import json
import sqlite3
import unittest
from contextlib import closing

from register_case_a_employee import BOUND, EMPLOYEE, PENDING, PROJECT, REGISTRY, REQUEST, ROOT, SESSION, TICKET, register


class EnrollmentTests(unittest.TestCase):
    def setUp(self):
        self.db = self.enterContext(closing(sqlite3.connect(':memory:')))
        self.db.executescript((ROOT / 'apps/scout-office/schema.sql').read_text(encoding='utf-8'))
        self.db.execute("INSERT INTO meta VALUES('data_mode','local')")
        self.db.execute('INSERT INTO projects VALUES(?,?)', (PROJECT, PROJECT))
        self.db.executemany('INSERT INTO users VALUES(?,?,?)', [('director','HQ','director'), ('other','staff','worker')])
        self.db.commit()
        self.rule = json.loads(REGISTRY.read_text(encoding='utf-8'))['ticketEmployees'][TICKET]
        self.rule.update(sessionId=None, dispatch=PENDING)
        self.rule.pop('sessionRuntime', None)

    def assign(self, actor, key, original):
        with self.db:
            self.db.execute("""INSERT INTO tasks(id,project_id,client_request_id,payload_hash,original,receiver,created)
                               VALUES(?,?,?,'test',?,'director',1)""", ('task-' + key, PROJECT, key, original))
            self.db.execute("""INSERT INTO assignments(task_id,project_id,employee,generation,revision,active,lease_until)
                               VALUES(?,?,?,1,1,1,100)""", ('task-' + key, PROJECT, actor))

    def test_repeat_enrollment_grants_no_dispatch_or_project_access(self):
        for _ in range(2):
            register(self.db, self.rule)
        self.assertEqual(self.db.execute('SELECT * FROM employees').fetchall(), [(EMPLOYEE, PROJECT, 0)])
        for table in ('scopes', 'assignments', 'outbox', 'tasks'):
            self.assertEqual(self.db.execute('SELECT count(*) FROM ' + table).fetchone()[0], 0)
        for actor, key, message in [('other', TICKET, '업무'), ('other', 'short', '시험 A'),
                                    ('other', 'full', REQUEST), (EMPLOYEE, 'unrelated', '다른 업무')]:
            with self.subTest(actor=actor, key=key), self.assertRaisesRegex(sqlite3.IntegrityError, 'on hold'):
                self.assign(actor, key, message)
        self.assign('other', 'ordinary', '일반 업무')

    def test_conflicting_registration_and_fixture_roll_back(self):
        with self.db:
            self.db.execute("UPDATE meta SET value='fixture' WHERE key='data_mode'")
        with self.assertRaises(ValueError):
            register(self.db, self.rule)
        with self.db:
            self.db.execute("UPDATE meta SET value='local' WHERE key='data_mode'")
            self.db.execute('INSERT INTO users VALUES(?,?,?)', (EMPLOYEE, '기존 직원', 'worker'))
        with self.assertRaises(ValueError):
            register(self.db, self.rule)
        self.assertEqual(self.db.execute('SELECT count(*) FROM employees').fetchone()[0], 0)
        self.assertEqual(self.db.execute('SELECT name FROM users WHERE id=?', (EMPLOYEE,)).fetchone(), ('기존 직원',))

    def test_only_verified_session_can_bind_and_general_dispatch_stays_blocked(self):
        register(self.db, self.rule)
        bound = {**self.rule, 'sessionId': SESSION, 'sessionRuntime': 'deepseek-harness', 'dispatch': BOUND}
        proof = dict(ticket=TICKET, employee=EMPLOYEE, runtime='deepseek-harness', sessionId=SESSION, project=PROJECT,
                     provider='inferhub', model='combo/ds1017', reasoningEffort='max', reopened=True, status='idle',
                     toolCount=0, userInputs=0)
        for patch in ({'sessionId':'other'}, {'toolCount':1}, {'reopened':False}, {'userInputs':1}):
            with self.assertRaises(ValueError):
                register(self.db, bound, proof={**proof, **patch})
        register(self.db, bound, proof=proof)
        register(self.db, bound, proof=proof)
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'on hold'):
            self.assign(EMPLOYEE, TICKET, REQUEST)
