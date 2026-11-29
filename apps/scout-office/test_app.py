import concurrent.futures
import json
import socket
import sqlite3
import subprocess
import sys
import time
import unittest
import uuid
from pathlib import Path
from engine import Engine, ROOT, digest, restore
from fixtures import seed
from harness import Harness

PROJECT='ai-management'
WORKER='fixture-worker-a'
REVIEWERS=['fixture-reviewer-1','fixture-reviewer-2','fixture-reviewer-3']


class ContractTests(unittest.TestCase):
    def setUp(self):
        self.directory=ROOT/'test-runs'/('green-'+self._testMethodName+'-'+uuid.uuid4().hex[:8])
        self.engine=Engine(self.directory/'office.sqlite3',fixture=True)
        seed(self.engine)
        self.h=Harness(self.engine)
        self.addCleanup(self.h.close)

    def call(self,path,body=None,actor='local-owner',status=200,headers=None):
        code,data=self.h.call(path,body,actor,headers)
        self.assertEqual(code,status,(path,code,data))
        return data

    def create(self,key=None,**extra):
        return self.call('tasks',{'projectId':PROJECT,'clientRequestId':key or uuid.uuid4().hex,'text':'Synthetic internal document',**extra})['task']

    def detail(self,t,actor='local-owner'):
        return self.call('tasks/'+t['id'],actor=actor)

    def action(self,t,action,actor='local-owner',status=200,**extra):
        return self.call('tasks/'+t['id']+'/'+action,{'revision':t['revision'],'version':t['version'],'generation':t['generation'],**extra},actor,status)

    def gate(self,t):
        for reviewer in REVIEWERS:
            self.action(t,'council',reviewer,opinion='fixture independent opinion '+reviewer,crossReview='fixture comparison with other opinions')
        return self.action(t,'decision',lead=REVIEWERS[0],inspector=REVIEWERS[2],evidence='fixture CTO decision')['task']

    def assigned(self,t):
        t=self.gate(t)
        r=self.call('claim',{'projectId':PROJECT})
        self.assertTrue(r['claimed'])
        return self.detail(t)['task']

    def started(self,t):
        t=self.action(t,'session_received',t['owner'],evidence='fixture recipient receipt')['task']
        return self.action(t,'started',t['owner'],evidence='fixture task-specific start')['task']

    def submitted(self,t):
        t=self.started(self.assigned(t))
        return self.action(t,'submit',t['owner'],body='fixture artifact revision '+str(t['revision']),evidence='fixture author evidence')['task']

    def passed(self,t):
        a=self.detail(t)['artifacts'][-1]
        return self.action(t,'review',REVIEWERS[2],hash=a['hash'],verdict='pass',evidence='fixture independent comparison')['task'],a

    def counts(self):
        with self.engine.connect() as db:
            return {name:db.execute('SELECT count(*) FROM '+name).fetchone()[0] for name in ['tasks','inbox','outbox','assignments','revisions','audit']}

    def test_01_sequential_duplicate_and_conflict(self):
        t=self.create('same')
        same=self.create('same')
        self.assertEqual(t['id'],same['id'])
        self.call('tasks',{'projectId':PROJECT,'clientRequestId':'same','text':'different'},status=409)
        counts=self.counts()
        self.assertEqual((counts['tasks'],counts['inbox'],counts['revisions'],counts['outbox'],counts['audit']),(1,1,1,1,1))

    def test_02_concurrent_intake_and_independent_counts(self):
        self.h.server()
        body={'projectId':PROJECT,'clientRequestId':'parallel','text':'same internal task'}
        with concurrent.futures.ThreadPoolExecutor(max_workers=10) as pool:
            result=list(pool.map(lambda _:self.h.call('tasks',body),range(12)))
        self.assertEqual({r[0] for r in result},{200})
        self.assertEqual(len({r[1]['task']['id'] for r in result}),1)
        self.assertEqual((self.counts()['tasks'],self.counts()['inbox']),(1,1))
        for key in ['independent-1','independent-2','independent-3']:
            self.create(key,text='same internal task')
        self.assertEqual((self.counts()['tasks'],self.counts()['inbox']),(4,4))
        self.create('parallel',projectId='selfpost-py',text='same internal task')
        self.assertEqual(self.counts()['tasks'],5)

    def test_03_canonical_payload_but_immutable_original(self):
        t=self.create('unicode',text='e\u0301\r\nnext')
        t2=self.create('unicode',text='é\nnext')
        self.assertEqual(t['id'],t2['id'])
        self.assertEqual(t2['original'],'e\u0301\r\nnext')
        with self.engine.connect() as db:
            with self.assertRaises(sqlite3.IntegrityError):
                db.execute("UPDATE tasks SET original='changed' WHERE id=?",(t['id'],))

    def test_04_atomic_rollback(self):
        with self.engine.connect() as db:
            db.execute("CREATE TRIGGER fail_outbox BEFORE INSERT ON outbox BEGIN SELECT RAISE(ABORT,'fixture fail'); END")
        self.call('tasks',{'projectId':PROJECT,'clientRequestId':'rollback','text':'fixture'},status=409)
        self.assertTrue(all(v==0 for v in self.counts().values()))
        with self.engine.connect() as db:
            db.execute('DROP TRIGGER fail_outbox')
        self.create('rollback')
        self.assertEqual(self.counts()['tasks'],1)

    def test_05_parallel_claim_and_lease_no_reassign(self):
        with self.engine.tx() as db:
            db.execute("INSERT INTO users VALUES('fixture-worker-c','가상 직원 C','worker')")
            db.execute("INSERT INTO scopes VALUES('fixture-worker-c',?,1,1,'docs/')",(PROJECT,))
            db.execute("INSERT INTO employees VALUES('fixture-worker-c',?,1)",(PROJECT,))
        tasks=[self.gate(self.create()) for _ in range(4)]
        self.h.server()
        with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
            result=list(pool.map(lambda _:self.h.call('claim',{'projectId':PROJECT}),range(8)))
        self.assertEqual({r[0] for r in result},{200})
        self.assertEqual(sum(r[1]['claimed'] for r in result),3)
        with self.engine.connect() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM assignments WHERE active=1').fetchone()[0],3)
            self.assertEqual(db.execute("SELECT count(*) FROM tasks WHERE state='pending'").fetchone()[0],1)
            self.assertEqual(db.execute("SELECT count(*) FROM outbox WHERE kind='assignment'").fetchone()[0],3)
            self.assertFalse(db.execute('SELECT task_id FROM assignments WHERE active=1 GROUP BY task_id HAVING count(*)>1').fetchall())
            self.assertFalse(db.execute('SELECT employee FROM assignments WHERE active=1 GROUP BY employee HAVING count(*)>1').fetchall())
            self.assertEqual([r[0] for r in db.execute('SELECT task_id FROM assignments ORDER BY id')],[t['id'] for t in tasks[:3]])
            db.execute('UPDATE assignments SET lease_until=0')
        self.assertFalse(self.call('claim',{'projectId':PROJECT})['claimed'])
        self.assertEqual(self.counts()['assignments'],3)
        t=self.detail(tasks[0])['task']
        self.assertEqual(t['state'],'assigned')
        self.assertFalse(self.detail(t)['verification']['session_received'])

    def test_06_no_staff_and_council_pending(self):
        t=self.create()
        self.assertIsNone(self.call('claim',{'projectId':PROJECT})['assignment'])
        self.action(t,'decision',status=409,lead=REVIEWERS[0],inspector=REVIEWERS[2],evidence='cannot invent council')
        self.gate(t)
        with self.engine.connect() as db:
            db.execute('UPDATE employees SET eligible=0')
        self.assertIsNone(self.call('claim',{'projectId':PROJECT})['assignment'])
        self.assertEqual(self.detail(t)['task']['state'],'pending')
        self.assertEqual(self.counts()['assignments'],0)

    def test_07_commit_then_lost_http_response(self):
        server=self.h.server()
        body=json.dumps({'projectId':PROJECT,'clientRequestId':'lost-response','text':'fixture lost response'}).encode()
        request=(f'POST /api/tasks HTTP/1.0\r\nHost: 127.0.0.1:{server.server_port}\r\nContent-Type: application/json\r\nContent-Length: {len(body)}\r\n\r\n').encode()+body
        sock=socket.create_connection(('127.0.0.1',server.server_port),timeout=5)
        sock.sendall(request)
        sock.close()
        for _ in range(100):
            if self.counts()['tasks']==1:break
            time.sleep(.02)
        t=self.call('tasks',json.loads(body))
        self.assertTrue(t['replayed'])
        self.assertEqual((self.counts()['tasks'],self.counts()['inbox']),(1,1))

    def test_08_real_process_restart(self):
        path=self.directory/'restart.sqlite3'
        outputs=[]
        for _ in range(2):
            proc=subprocess.run([sys.executable,str(ROOT/'restart_probe.py'),str(path)],capture_output=True,text=True,timeout=30)
            self.assertEqual(proc.returncode,0,proc.stderr)
            outputs.append(json.loads(proc.stdout))
        self.assertEqual(outputs[0]['taskId'],outputs[1]['taskId'])
        self.assertFalse(outputs[0]['replayed']);self.assertTrue(outputs[1]['replayed'])
        self.assertEqual(outputs[1]['counts'],{'tasks':1,'inbox':1})

    def test_09_roles_projects_employees_and_headers(self):
        t=self.create()
        self.call('tasks/'+t['id'],actor='fixture-outsider',status=403)
        self.call('tasks/'+t['id'],actor=WORKER,status=403)
        self.call('tasks',{'projectId':PROJECT,'clientRequestId':'denied','text':'x'},actor='fixture-reader',status=403)
        self.call('state',headers={'X-Role':'director'},status=403)
        self.call('state',headers={'X-User':'local-owner'},status=403)
        self.call('state',headers={'Origin':'http://evil.invalid'},status=403)
        self.call('state',headers={'Host':'evil.invalid'},status=403)
        self.call('tasks',{'projectId':PROJECT,'clientRequestId':'role','text':'x','role':'director'},status=400)
        self.assertFalse(any(x['id']==t['id'] for x in self.call('state',actor='fixture-outsider')['tasks']))
        t=self.assigned(t)
        self.call('tasks/'+t['id'],actor='fixture-worker-b',status=403)

    def test_10_virtual_file_boundaries_and_no_links(self):
        t=self.assigned(self.create())
        base={'projectId':PROJECT,'taskId':t['id'],'body':'allowed internal document'}
        self.call('documents',{**base,'path':'docs/allowed.txt'},WORKER)
        for path in ['docs/../outside','docs//x','docs/./x','docs/evil:stream','C:/private','/etc/passwd','docs/\\outside','docs/%2e%2e/outside','docs/link/../../outside']:
            self.call('documents',{**base,'path':path},WORKER,status=400)
        self.call('documents',{**base,'path':'docs/x.txt'},'fixture-worker-b',status=403)
        self.call('documents',{**base,'path':'docs/x.txt'},'fixture-reader',status=403)
        # Link-shaped virtual names are only SQLite strings; no host filesystem resolver exists.
        self.call('documents',{**base,'path':'docs/link/file.txt'},WORKER)
        self.assertFalse((self.directory/'docs').exists())
        with self.engine.connect() as db:
            db.execute("UPDATE scopes SET file_prefix='docs/limited/' WHERE user_id=?",(WORKER,))
        self.call('documents',{**base,'path':'docs/x.txt'},WORKER,status=403)

    def test_11_stale_generation_and_stage_evidence(self):
        t=self.assigned(self.create())
        self.action(t,'submit',WORKER,status=409,body='premature',evidence='HTTP200 is not started')
        self.action(t,'started',WORKER,status=409,evidence='generic session running')
        self.action(t,'session_received',WORKER,status=409,generation=t['generation']-1,evidence='old')
        received=self.action(t,'session_received',WORKER,evidence='fixture receipt')['task']
        self.action(t,'started',WORKER,status=409,evidence='old version')
        started=self.action(received,'started',WORKER,evidence='fixture task start')['task']
        self.assertEqual(started['state'],'started')

    def test_12_self_review_and_missing_receipt_rejected(self):
        t=self.submitted(self.create(receiver='fixture-receiver'))
        a=self.detail(t)['artifacts'][0]
        self.action(t,'review',WORKER,status=403,hash=a['hash'],verdict='pass',evidence='self')
        self.action(t,'review',REVIEWERS[0],status=403,hash=a['hash'],verdict='pass',evidence='not designated')
        t,a=self.passed(t)
        self.action(t,'complete',status=409)
        self.action(t,'receipt',status=403,hash=a['hash'],evidence='wrong recipient')
        self.action(t,'receipt','fixture-receiver',status=409,hash='wrong',evidence='wrong hash')
        t=self.action(t,'receipt','fixture-receiver',hash=a['hash'],evidence='fixture actual local receiver HTTP acknowledgement')['task']
        t=self.action(t,'complete')['task']
        self.assertEqual(t['state'],'completed')

    def test_13_reject_original_owner_new_revision_reinspection(self):
        t=self.submitted(self.create())
        a=self.detail(t)['artifacts'][0]
        old=dict(t)
        t=self.action(t,'review',REVIEWERS[2],hash=a['hash'],verdict='reject',evidence='fixture missing item')['task']
        self.assertEqual((t['revision'],t['owner'],t['state']),(2,WORKER,'correction_pending'))
        self.action(old,'submit',WORKER,status=409,body='late v1',evidence='late')
        self.assertIsNone(self.call('claim',{'projectId':PROJECT})['assignment'])
        t=self.submitted(t)
        self.action(t,'receipt',status=409,hash=a['hash'],evidence='v1 is not accepted')
        t,new=self.passed(t)
        self.assertNotEqual(a['hash'],new['hash'])
        self.action(t,'receipt',status=409,hash=a['hash'],evidence='old hash')
        t=self.action(t,'receipt',hash=new['hash'],evidence='fixture v2 received')['task']
        self.assertEqual(self.action(t,'complete')['task']['state'],'completed')
        self.assertEqual(len(self.detail(t)['reviews']),2)

    def test_14_passed_old_revision_is_not_reused(self):
        t,a=self.passed(self.submitted(self.create()))
        t=self.action(t,'revise',body='new requested version')['task']
        self.assertEqual(t['revision'],2)
        self.action(t,'receipt',status=409,hash=a['hash'],evidence='old pass')
        self.action(t,'complete',status=409)
        self.assertEqual(self.detail(t)['task']['original'],'Synthetic internal document')

    def test_15_submission_releases_project_for_next_work(self):
        first=self.create();second=self.gate(self.create())
        first=self.submitted(first)
        claim=self.call('claim',{'projectId':PROJECT})
        self.assertEqual(claim['assignment']['task_id'],second['id'])
        self.assertEqual(self.detail(first)['task']['state'],'review_pending')

    def test_16_draft_notes_reload_recovery_no_delivery(self):
        before=self.counts()
        draft=self.call('objects',{'kind':'draft','projectId':PROJECT,'body':'not sent'})
        self.call('objects',{'kind':'note','projectId':PROJECT,'body':'not a task'})
        with Harness(Engine(self.engine.path,fixture=True),'reload-fixture') as reopened:
            code,state=reopened.call('state')
            self.assertEqual(code,200);self.assertEqual(len(state['objects']),2)
        self.call('objects',{'id':draft['id'],'version':draft['version'],'kind':'draft','projectId':PROJECT,'body':'recovered draft'})
        self.call('objects',{'id':draft['id'],'version':draft['version'],'kind':'draft','projectId':PROJECT,'body':'stale draft'},status=409)
        self.assertEqual(before,self.counts())
        t=self.create()
        self.call('objects',{'kind':'opinion','projectId':PROJECT,'taskId':t['id'],'body':'CEO one-line supplement'})
        self.assertEqual(self.counts()['tasks'],1)
        self.assertEqual(self.counts()['assignments'],0)

    def test_17_models_selection_application_response_and_snapshot(self):
        m=self.call('models',{'person':WORKER,'selected':'키미 3.1 프로'})
        self.assertIsNone(m['applied']);self.assertIsNone(m['response_model'])
        applied=self.call('model-evidence',{'person':WORKER,'stage':'applied','model':'키미 3.1 프로','evidence':'fixture model adapter confirmation'},WORKER)
        self.assertEqual(applied['applied'],'키미 3.1 프로');self.assertIsNone(applied['response_model'])
        response=self.call('model-evidence',{'person':WORKER,'stage':'response','model':'키미 3.1 프로','evidence':'fixture response metadata'},WORKER)
        self.assertEqual(response['response_model'],'키미 3.1 프로')
        t=self.assigned(self.create())
        before=self.detail(t)['assignments'][0]['model_snapshot']
        self.call('models',{'person':WORKER,'selected':'GPT-6.1 Sol'})
        self.assertEqual(self.detail(t)['assignments'][0]['model_snapshot'],before)
        self.assertEqual(self.detail(t)['task']['owner'],WORKER)

    def test_18_consult_conditions_missing_response_and_attempt_memory(self):
        t=self.create()
        self.action(t,'consult',condition='conflicting_evidence',evaluation=True,evaluationEvidence='fixture conflicting sources')
        c=self.detail(t)['consultations'][0]
        self.assertEqual(c['status'],'unknown_unconnected');self.assertIsNone(c['response'])
        self.action(t,'attempt',method='read-table',conditions='same',outcome='failed',evidence='fixture failure')
        self.action(t,'attempt',status=409,method='read-table',conditions='same',outcome='proposed',evidence='repeat')
        self.action(t,'attempt',method='read-table',conditions='changed',outcome='unknown',evidence='fixture new attempt',changedEvidence='fixture new version',signal='row count')
        self.action(t,'attempt',status=409,method='read-table',conditions='changed-again',outcome='unknown',evidence='repeat retry',changedEvidence='v3',signal='row count')

    def test_19_outbox_unknown_not_business_inbox(self):
        t=self.assigned(self.create())
        before=self.counts()['inbox']
        r=self.call('dispatch',{'taskId':t['id']})
        self.assertEqual(r['attempted'],1);self.assertFalse(r['sent'])
        self.assertEqual(self.call('dispatch',{'taskId':t['id']})['attempted'],0)
        self.assertEqual(self.counts()['inbox'],before)
        detail=self.detail(t)
        self.assertEqual(sum(a['kind']=='delivery_attempt' for a in detail['audit']),1)
        self.assertFalse(detail['verification']['session_received'])

    def test_20_three_hour_cursor_targets_and_dedupe_paused(self):
        a=self.create()
        b=self.create(projectId='selfpost-py')
        r=self.call('reports',{'target':'local-owner'})
        self.assertFalse(r['sent']);self.assertTrue(r['paused'])
        self.assertEqual({x['task_id'] for x in r['changes']},{a['id'],b['id']})
        self.assertEqual(self.call('reports',{'target':'local-owner'})['status'],'not_due')
        scoped=self.call('reports',{'target':'fixture-reader'})
        self.assertEqual({x['task_id'] for x in scoped['changes']},{a['id']})
        # Advance only the isolated fixture clock cursor, then exercise real HTTP route.
        with self.engine.connect() as db:
            db.execute('UPDATE report_cursors SET last_at=last_at-10801')
        self.assertEqual(self.call('reports',{'target':'local-owner'})['changes'],[])
        c=self.create()
        with self.engine.connect() as db:
            db.execute('UPDATE report_cursors SET last_at=last_at-10801')
        latest=self.call('reports',{'target':'local-owner'})
        self.assertEqual({x['task_id'] for x in latest['changes']},{c['id']})
        self.assertEqual(self.engine.health()['paused'],True)

    def test_21_backup_restore_consistency_no_overwrite(self):
        t=self.create()
        backup=self.call('backup',{})
        dest=self.directory/'restored.sqlite3'
        restore(self.directory/backup['file'],dest)
        restored=Engine(dest,fixture=True)
        self.assertTrue(restored.health()['ok'])
        with restored.connect() as db:
            self.assertEqual(db.execute('SELECT id FROM tasks').fetchone()[0],t['id'])
            self.assertEqual(db.execute('SELECT count(*) FROM inbox').fetchone()[0],1)
            self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])
        with self.assertRaises(Exception):restore(self.directory/backup['file'],dest)
        self.call('backup',{},'fixture-reader',status=403)

    def test_22_start_check_and_readiness_failure(self):
        proc=subprocess.run([sys.executable,str(ROOT/'server.py'),'--db',str(self.engine.path),'--fixture','--check'],capture_output=True,text=True,timeout=15)
        self.assertEqual(proc.returncode,0,proc.stderr)
        self.assertEqual(json.loads(proc.stdout)['journal'],'wal')
        server=self.h.server()
        blocked=subprocess.run([sys.executable,str(ROOT/'server.py'),'--db',str(self.engine.path),'--fixture','--port',str(server.server_port)],capture_output=True,text=True,timeout=15)
        self.assertNotEqual(blocked.returncode,0)
        self.assertNotIn('READY',blocked.stdout);self.assertNotIn('http://',blocked.stdout)

    def test_23_live_adapter_not_fabricated(self):
        local=Engine(self.directory/'local-only.sqlite3')
        with Harness(local,'local-unconnected') as h:
            code,state=h.call('state')
            self.assertEqual(code,200);self.assertEqual(len(state['people']),1)
            self.assertEqual(state['mode'],'local_only_unconnected')
            self.assertEqual(h.call('model-evidence',{'person':'local-owner'})[0],503)
            code,created=h.call('tasks',{'projectId':PROJECT,'clientRequestId':'local','text':'local document'})
            self.assertEqual(code,200)
            tid=created['task']['id']
            self.assertEqual(h.call('tasks/'+tid+'/session_received',{'evidence':'invented'})[0],503)
            self.assertIsNone(h.call('claim',{'projectId':PROJECT})[1]['assignment'])

    def test_24_database_invariants_and_health(self):
        health=self.call('health')
        self.assertEqual((health['schema'],health['journal'],health['foreignKeys']),('2','wal',1))
        self.assertTrue(health['ok'])
        with self.engine.connect() as db:
            with self.assertRaises(sqlite3.IntegrityError):
                db.execute("INSERT INTO inbox(task_id) VALUES('absent')")
        self.assertEqual(len(self.call('state')['projects']),13)
    def test_25_projects_progress_independently(self):
        first=self.assigned(self.create())
        with self.engine.connect() as db:
            for user in REVIEWERS+['fixture-worker-b']:
                db.execute("INSERT INTO scopes VALUES(?,'selfpost-py',1,1,'docs/')",(user,))
            db.execute("INSERT INTO employees VALUES('fixture-worker-b','selfpost-py',1)")
        second=self.gate(self.create(projectId='selfpost-py'))
        claimed=self.call('claim',{'projectId':'selfpost-py'})
        self.assertTrue(claimed['claimed'])
        self.assertEqual(claimed['assignment']['task_id'],second['id'])
        self.assertEqual(claimed['assignment']['employee'],'fixture-worker-b')
        self.assertEqual(self.detail(first)['task']['state'],'assigned')
        with self.engine.connect() as db:
            self.assertEqual(db.execute('SELECT count(*) FROM assignments WHERE active=1').fetchone()[0],2)
            self.assertFalse(db.execute('SELECT employee FROM assignments WHERE active=1 GROUP BY employee HAVING count(*)>1').fetchall())

    def test_26_fixture_mode_and_scope_change_report(self):
        with self.assertRaises(Exception):
            Engine(self.engine.path,fixture=False)
        a=self.create()
        b=self.create(projectId='selfpost-py')
        initial=self.call('reports',{'target':'fixture-reader'})
        self.assertEqual({c['task_id'] for c in initial['changes']},{a['id']})
        with self.engine.connect() as db:
            db.execute("INSERT INTO scopes VALUES('fixture-reader','selfpost-py',1,0,'docs/')")
        changed=self.call('reports',{'target':'fixture-reader'})
        self.assertEqual({c['task_id'] for c in changed['changes']},{a['id'],b['id']})
        self.assertNotEqual(initial['id'],changed['id'])
        self.assertFalse(changed['sent'])

    def test_27_user_cmd_launchers_and_restore(self):
        isolated=self.directory/'launcher.sqlite3'
        for command in ['start.cmd','check.cmd']:
            proc=subprocess.run(['cmd.exe','/d','/c',str(ROOT/command),'--check','--db',str(isolated)],capture_output=True,text=True,timeout=20)
            self.assertEqual(proc.returncode,0,proc.stderr)
            self.assertTrue(json.loads(proc.stdout)['ok'])
        local=Engine(isolated)
        backup=local.backup('local-owner')
        destination=self.directory/'launcher-restored.sqlite3'
        proc=subprocess.run([sys.executable,str(ROOT/'server.py'),'--restore',str(self.directory/backup['file']),'--db',str(destination)],capture_output=True,text=True,timeout=20)
        self.assertEqual(proc.returncode,0,proc.stderr)
        self.assertTrue(json.loads(proc.stdout)['ok'])
        self.assertTrue(Engine(destination).health()['ok'])


if __name__=='__main__':
    unittest.main(verbosity=2)
