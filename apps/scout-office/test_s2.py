"""S2 regression: real v1 migration, scoped rosters and concurrent single-task claims."""
import concurrent.futures
import json
import sqlite3
import unittest
from engine import Engine, ROOT
from harness import Harness
import test_app as base
from test_app import PROJECT, REVIEWERS


class S2Tests(unittest.TestCase):
    setUp=base.ContractTests.setUp
    call=base.ContractTests.call
    create=base.ContractTests.create
    detail=base.ContractTests.detail
    action=base.ContractTests.action
    gate=base.ContractTests.gate
    counts=base.ContractTests.counts

    def test_migrate_real_v1_preserves_every_business_row(self):
        # This fixture was produced by the unchanged independent acceptance against
        # the saved pre-fix v1 engine. Never read or clone an operating database.
        candidates=sorted((ROOT/'test-runs').glob('s2-red-*/source/qa-*/fixture.sqlite3'))
        self.assertTrue(candidates,'run check_s2.py red before first migration acceptance')
        source=candidates[0]
        destination=self.directory/'migrated.sqlite3'
        with sqlite3.connect(source.as_uri()+'?mode=ro',uri=True) as src:
            self.assertEqual(src.execute("SELECT value FROM meta WHERE key='schema_version'").fetchone()[0],'1')
            self.assertTrue(src.execute("SELECT 1 FROM sqlite_master WHERE type='index' AND name='one_active_project'").fetchone())
            with sqlite3.connect(destination) as dst:
                src.backup(dst)
        with sqlite3.connect(destination) as db:
            tables=[x[0] for x in db.execute("SELECT name FROM sqlite_master WHERE type='table' AND name<>'meta' ORDER BY name")]
            before={t:db.execute('SELECT * FROM '+t+' ORDER BY rowid').fetchall() for t in tables}
            self.assertTrue(before['receipts']);self.assertTrue(before['reviews']);self.assertTrue(before['assignments'])
            version_rows=db.execute("SELECT * FROM meta WHERE key<>'schema_version' ORDER BY key").fetchall()
        self.h.close()
        self.engine=Engine(destination,fixture=True)
        self.h=Harness(self.engine,'S2-migrated-fixture')
        self.addCleanup(self.h.close)
        with self.engine.connect() as db:
            for table in tables:
                self.assertEqual([tuple(x) for x in db.execute('SELECT * FROM '+table+' ORDER BY rowid')],before[table],table)
            self.assertEqual([tuple(x) for x in db.execute("SELECT * FROM meta WHERE key<>'schema_version' ORDER BY key")],version_rows)
            self.assertEqual(db.execute("SELECT value FROM meta WHERE key='schema_version'").fetchone()[0],'2')
            indices={x[0] for x in db.execute("SELECT name FROM sqlite_master WHERE type='index'")}
            self.assertNotIn('one_active_project',indices)
            self.assertTrue({'one_active_task','one_active_employee'}<=indices)
            self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])
            completed=db.execute("SELECT id FROM tasks WHERE state='completed'").fetchone()[0]
        self.assertEqual(self.call('tasks/'+completed)['task']['state'],'completed')
        # Reopening is idempotent and cannot reinstate the old partial UNIQUE.
        Engine(destination,fixture=True)
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
            self.h.server()
            claims=list(pool.map(lambda _:self.h.call('claim',{'projectId':PROJECT}),range(4)))
        self.assertEqual(sum(x[1]['claimed'] for x in claims),3)
        with self.engine.connect() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM assignments WHERE project_id=? AND active=1',(PROJECT,)).fetchone()[0],3)
        result={'schemaBefore':1,'schemaAfter':2,'preservedTables':len(tables),'cards':len(before['tasks']),'receipts':len(before['receipts']),'assignments':len(before['assignments']),'reviews':len(before['reviews']),'activeAfter':3,'allBusinessRowsPreserved':True}
        (self.directory/'migration.json').write_text(json.dumps(result,indent=2),encoding='utf-8')
        print('MIGRATION '+json.dumps(result))

    def test_roster_project_inclusion_exclusion_and_candidates(self):
        with self.engine.tx() as db:
            for uid,role,read,write in [('q-receiver','receiver',1,1),('q-reviewer','reviewer',1,1),('q-hidden','worker',0,1),('q-readonly-reviewer','reviewer',1,0),('q-readonly-receiver','receiver',1,0)]:
                db.execute('INSERT INTO users VALUES(?,?,?)',(uid,uid,role))
                db.execute("INSERT INTO scopes VALUES(?,'selfpost-py',?,?,'docs/')",(uid,read,write))
        state=self.call('state')
        p={x['id']:x for x in state['peopleByProject'][PROJECT]}
        q={x['id']:x for x in state['peopleByProject']['selfpost-py']}
        self.assertIn('fixture-worker-a',p);self.assertNotIn('fixture-worker-a',q)
        self.assertNotIn('fixture-outsider',p);self.assertIn('fixture-outsider',q)
        self.assertNotIn('q-receiver',p);self.assertTrue(q['q-receiver']['canReceive'])
        self.assertTrue(p['fixture-receiver']['canReceive']);self.assertNotIn('fixture-receiver',q)
        self.assertTrue(q['q-reviewer']['canReview']);self.assertFalse(q['q-readonly-reviewer']['canReview'])
        self.assertNotIn('q-hidden',q)
        self.assertFalse(q['q-readonly-receiver']['canReceive'])
        self.call('tasks',{'projectId':'selfpost-py','clientRequestId':'readonly-receiver','text':'fixture','receiver':'q-readonly-receiver'},status=403)
        limited=self.call('state',actor='fixture-outsider')
        self.assertEqual(set(limited['peopleByProject']),{'selfpost-py'})
        self.assertNotIn('fixture-worker-a',{x['id'] for x in limited['people']})
        t=self.create()
        self.assertEqual(self.detail(t)['roster'],state['peopleByProject'][PROJECT])
        self.call('tasks',{'projectId':PROJECT,'clientRequestId':'wrong-recipient','text':'fixture','receiver':'q-receiver'},status=403)
        for r in REVIEWERS:self.action(t,'council',r,opinion='fixture opinion',crossReview='fixture comparison')
        self.action(t,'decision',status=403,lead=REVIEWERS[0],inspector='q-reviewer',evidence='wrong-project reviewer')

    def test_same_task_parallel_claim_does_not_consume_second_employee(self):
        t=self.gate(self.create())
        self.h.server()
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            claims=list(pool.map(lambda _:self.h.call('claim',{'projectId':PROJECT}),range(12)))
        self.assertEqual({x[0] for x in claims},{200})
        self.assertEqual(sum(x[1]['claimed'] for x in claims),1)
        self.assertEqual(self.counts()['assignments'],1)
        with self.engine.connect() as db:
            self.assertEqual(db.execute("SELECT count(*) FROM outbox WHERE task_id=? AND kind='assignment'",(t['id'],)).fetchone()[0],1)
        self.assertFalse(self.detail(t)['verification']['session_received'])


if __name__=='__main__':
    unittest.main(verbosity=2)
