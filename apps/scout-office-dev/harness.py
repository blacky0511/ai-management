"""Synchronous owned HTTP harness. Every server is joined before returning."""
import json
import os
import threading
import urllib.error
import urllib.request
from server import Server
from ownership import process_created


class Harness:
    def __init__(self, engine, marker='FUN-R1-test'):
        self.engine=engine
        self.marker=marker
        self.instances={}
        self.local_http=urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def server(self, actor='local-owner'):
        if actor not in self.instances:
            server=Server(self.engine,0,actor,self.marker)
            thread=threading.Thread(target=server.serve_forever,kwargs={'poll_interval':0.02},name='owned-scout-http')
            # Server already persisted PID/time/project/marker/port before start.
            thread.start()
            self.instances[actor]=(server,thread)
        return self.instances[actor][0]

    def url(self,actor='local-owner'):
        return 'http://127.0.0.1:'+str(self.server(actor).server_port)

    def call(self,path,body=None,actor='local-owner',headers=None):
        request=urllib.request.Request(self.url(actor)+'/api/'+path,data=json.dumps(body).encode() if body is not None else None,headers={'Content-Type':'application/json',**(headers or {})})
        try:
            with self.local_http.open(request,timeout=15) as r:
                return r.status,json.load(r)
        except urllib.error.HTTPError as e:
            return e.code,json.load(e)

    def close(self):
        for server,thread in self.instances.values():
            receipt=json.loads(server.receipt_path.read_text(encoding='utf-8'))
            if receipt['pid']!=os.getpid() or receipt['processCreated']!=process_created(os.getpid()) or receipt['marker']!=self.marker or receipt['port']!=server.server_port or receipt['created']!=server.created:
                raise RuntimeError('ownership mismatch; refusing unrelated shutdown')
            server.shutdown()
            thread.join(timeout=10)
            if thread.is_alive():
                raise RuntimeError('owned server thread did not exit')
            server.server_close()
        self.instances.clear()

    def __enter__(self):
        return self

    def __exit__(self,*args):
        self.close()
