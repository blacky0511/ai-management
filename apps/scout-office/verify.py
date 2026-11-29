"""Synchronous acceptance runner: raw outputs, exit codes, source hashes, scoped diff."""
import difflib
import hashlib
import json
import os
import re
import socket
import subprocess
import sys
import time
import uuid
from pathlib import Path

ROOT=Path(__file__).resolve().parent
REVISION='FUN-R1-local-r1'
BASELINE='2db0c9702b1bdaeda0d2e0ca55c5a7a17c9abff4ddca23d13eaadafb78b18389'


def main():
    began=time.time()
    out=ROOT/'acceptance'/('run-'+uuid.uuid4().hex[:12])
    out.mkdir(parents=True)
    env=os.environ.copy()
    env['PYTHONIOENCODING']='utf-8'
    commands=[
        ('RED',['node',str(ROOT/'baseline_red.js'),'--expect-dedup'],1),
        ('JS',['node','--check',str(ROOT/'static'/'app.js')],0),
        ('HTTP_SQLITE',[sys.executable,str(ROOT/'test_app.py')],0),
        ('BROWSER',[sys.executable,str(ROOT/'test_browser.py')],0),
    ]
    runs=[]
    for label,command,expected in commands:
        p=subprocess.run(command,cwd=ROOT,env=env,capture_output=True,text=True,encoding='utf-8',errors='replace',timeout=180)
        (out/(label+'.stdout.txt')).write_text(p.stdout,encoding='utf-8')
        (out/(label+'.stderr.txt')).write_text(p.stderr,encoding='utf-8')
        item={'name':label,'command':command,'exitCode':p.returncode,'expectedExitCode':expected,'passed':p.returncode==expected}
        if label=='RED' and p.returncode==1:
            red=json.loads(p.stdout)
            item['passed']=red['redReproduced'] and red['originalUnchanged'] and red['sourceSHA256']==BASELINE
            item['counts']={'cards':red['cards'],'inbox':red['inbox']}
        if label=='HTTP_SQLITE':
            m=re.search(r'Ran (\d+) tests',p.stderr)
            item['tests']=int(m[1]) if m else 0
        if label=='BROWSER' and p.returncode==0:
            item['evidence']=json.loads(p.stdout)
        runs.append(item)
        print(label+': exit '+str(p.returncode)+' / '+('PASS' if item['passed'] else 'FAIL'),flush=True)
    files=[]
    patch=[]
    for file in sorted(ROOT.rglob('*')):
        rel=file.relative_to(ROOT)
        if not file.is_file() or rel.parts[0] in ['test-runs','acceptance','data','__pycache__'] or '__pycache__' in rel.parts:
            continue
        raw=file.read_bytes()
        files.append({'path':rel.as_posix(),'sha256':hashlib.sha256(raw).hexdigest(),'bytes':len(raw)})
        if file.suffix in ['.py','.js','.html','.css','.json','.sql','.md','.cmd']:
            patch.extend(difflib.unified_diff([],raw.decode('utf-8').splitlines(True),fromfile='/dev/null',tofile='apps/scout-office/'+rel.as_posix()))
    source_hash=hashlib.sha256(json.dumps(files,sort_keys=True,separators=(',',':')).encode()).hexdigest()
    (out/'source-manifest.json').write_text(json.dumps({'revision':REVISION,'aggregateSHA256':source_hash,'baselineSHA256':BASELINE,'files':files},ensure_ascii=False,indent=2),encoding='utf-8')
    (out/'new-app.diff').write_text(''.join(patch),encoding='utf-8')
    receipts=[]
    for file in (ROOT/'test-runs').rglob('*owner*.json'):
        record=json.loads(file.read_text(encoding='utf-8'))
        if record.get('created',0)<began:
            continue
        closed=record.get('stopped') is True
        if file.name!='browser-owner.json':
            with socket.socket() as s:
                s.settimeout(.1)
                closed=closed and s.connect_ex(('127.0.0.1',record['port']))!=0
        receipts.append({'file':str(file.relative_to(ROOT)),'stopped':closed})
    summary={'case':'FOLD-UI-20261124-01:FUN-R1','revision':REVISION,'sourceSHA256':source_hash,'baselineSHA256':BASELINE,'runs':runs,'ownedReceipts':len(receipts),'allOwnedStopped':all(r['stopped'] for r in receipts),'scope':'apps/scout-office/** only','actualDevice':'unknown','realEmployeeReceipt':'unknown','independentTeamReview':'not_performed','externalSends':0,'supervisorPaused':True}
    summary['ok']=all(r['passed'] for r in runs) and summary['allOwnedStopped']
    (out/'ownership-check.json').write_text(json.dumps(receipts,indent=2),encoding='utf-8')
    (out/'result.json').write_text(json.dumps(summary,ensure_ascii=False,indent=2),encoding='utf-8')
    (ROOT/'acceptance'/'LATEST.json').write_text(json.dumps({'directory':str(out),'ok':summary['ok'],'revision':REVISION,'sourceSHA256':source_hash},ensure_ascii=False,indent=2),encoding='utf-8')
    print(json.dumps({'ok':summary['ok'],'httpTests':next(r['tests'] for r in runs if r['name']=='HTTP_SQLITE'),'allOwnedStopped':summary['allOwnedStopped'],'evidence':str(out),'sourceSHA256':source_hash},ensure_ascii=False))
    return 0 if summary['ok'] else 1


if __name__=='__main__':
    sys.exit(main())
