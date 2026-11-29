"""Bounded independent acceptance: copy source only, never operating data."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import uuid
import time
import socket

ROOT=Path(__file__).resolve().parent
QA=ROOT.parents[1]/'reports'/'작전실-검토-20261124'/'work'/'FOLD-UI-20261124-01'/'source-room-qa-r1'


def main():
    began=time.time()
    tested_files=['engine.py','schema.sql','static/app.js','test_app.py','test_browser.py','test_s2.py','check_s2.py']
    tested_hashes={name:hashlib.sha256((ROOT/name).read_bytes()).hexdigest() for name in tested_files}
    phase=sys.argv[1] if len(sys.argv)>1 else 'green'
    out=ROOT/'test-runs'/('s2-'+phase+'-'+uuid.uuid4().hex[:10])
    snapshot=out/'source'
    snapshot.mkdir(parents=True)
    manifest={}
    for name in ['engine.py','schema.sql','server.py','fixtures.py','harness.py','ownership.py','catalog.json']:
        raw=(ROOT/name).read_bytes()
        (snapshot/name).write_bytes(raw)
        manifest[name]=hashlib.sha256(raw).hexdigest()
    protected={name:hashlib.sha256((QA/name).read_bytes()).hexdigest() for name in ['acceptance.py','findings-ko.md','frozen-acceptance.json']}
    (snapshot/'acceptance.py').write_bytes((QA/'acceptance.py').read_bytes())
    (out/'source-manifest.json').write_text(json.dumps(manifest,indent=2),encoding='utf-8')
    env=os.environ.copy()
    env.pop('PYTHONHOME',None);env.pop('PYTHONPATH',None)
    env['PYTHONIOENCODING']='utf-8'
    command=[sys.executable,'-B',str(snapshot/'acceptance.py')]
    p=subprocess.run(command,cwd=snapshot,env=env,capture_output=True,text=True,encoding='utf-8',timeout=120)
    (out/'stdout.txt').write_text(p.stdout,encoding='utf-8')
    (out/'stderr.txt').write_text(p.stderr,encoding='utf-8')
    evidence=json.loads((snapshot/'original-room-acceptance.json').read_text(encoding='utf-8')) if (snapshot/'original-room-acceptance.json').exists() else {}
    unchanged=all(hashlib.sha256((QA/n).read_bytes()).hexdigest()==v for n,v in protected.items())
    result={'phase':phase,'command':command,'exitCode':p.returncode,'originalSourcesUnchanged':unchanged,'originalSourceHashes':protected,'results':evidence.get('results',{}),'evidence':str(out)}
    if phase=='red':
        result['expectedResult']=p.returncode==1 and result['results'].get('I04',{}).get('activeInFirst')==1 and result['results']['I04']['pendingInFirst']==3
    else:
        result['expectedResult']=p.returncode==0 and len(result['results'])==9 and all(x['passed'] for x in result['results'].values())
    if '--full' in sys.argv:
        result['regressions']=[]
        commands=[['node','--check',str(ROOT/'static'/'app.js')]]+[[sys.executable,'-B',str(ROOT/name)] for name in ['test_app.py','test_s2.py','test_browser.py']]
        for index,cmd in enumerate(commands):
            trial=subprocess.run(cmd,cwd=ROOT,env=env,capture_output=True,text=True,encoding='utf-8',timeout=180)
            (out/f'regression-{index}.stdout.txt').write_text(trial.stdout,encoding='utf-8')
            (out/f'regression-{index}.stderr.txt').write_text(trial.stderr,encoding='utf-8')
            result['regressions'].append({'command':cmd,'exitCode':trial.returncode})
        result['expectedResult']=result['expectedResult'] and all(x['exitCode']==0 for x in result['regressions'])
    result['testedFiles']=tested_hashes
    result['testedFilesUnchanged']=all(hashlib.sha256((ROOT/n).read_bytes()).hexdigest()==v for n,v in tested_hashes.items())
    receipts=[]
    for file in (ROOT/'test-runs').rglob('*owner*.json'):
        record=json.loads(file.read_text(encoding='utf-8'))
        if record.get('created',0)<began:
            continue
        with socket.socket() as sock:
            sock.settimeout(.1)
            stopped=record.get('stopped') is True and sock.connect_ex(('127.0.0.1',record['port']))!=0
        receipts.append({'file':str(file.relative_to(ROOT)),'stopped':stopped})
    result['ownedReceipts']=len(receipts)
    result['allOwnedStopped']=all(r['stopped'] for r in receipts)
    result['expectedResult']=result['expectedResult'] and result['testedFilesUnchanged'] and result['allOwnedStopped']
    (out/'ownership.json').write_text(json.dumps(receipts,indent=2),encoding='utf-8')
    (out/'result.json').write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf-8')
    print(json.dumps(result,ensure_ascii=False))
    return 0 if result['expectedResult'] and unchanged else 1


if __name__=='__main__':
    sys.exit(main())
