"""Foreground child used only to prove persistence across actual process exits."""
import json
import sys
from engine import Engine
from fixtures import seed
from harness import Harness

engine=Engine(sys.argv[1],fixture=True)
seed(engine)
with Harness(engine,'FUN-R1-process-restart') as h:
    status,value=h.call('tasks',{'projectId':'ai-management','clientRequestId':'process-restart-key','text':'Isolated restart fixture document'})
    assert status==200,(status,value)
    with engine.connect() as db:
        counts={table:db.execute('SELECT count(*) FROM '+table).fetchone()[0] for table in ['tasks','inbox']}
    print(json.dumps({'taskId':value['task']['id'],'replayed':value['replayed'],'counts':counts}))
