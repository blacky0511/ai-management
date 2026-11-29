"""Loopback-only HTTP entrypoint. Server-bound OS-local identity, no password/token store."""
import argparse
import json
import os
import sqlite3
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit
from engine import Engine, Fault, ROOT, require, restore
from ownership import process_created

STATIC = {'/':'index.html','/app.js':'app.js','/style.css':'style.css','/assets/paper.ttf':'assets/paper.ttf','/assets/village.png':'assets/village.png','/assets/elvin.png':'assets/elvin.png'}


class Server(ThreadingHTTPServer):
    daemon_threads = False
    block_on_close = True
    allow_reuse_address = False

    def __init__(self, engine, port=0, principal='local-owner', marker='manual'):
        with engine.connect() as db:
            engine.user(db, principal)
        self.engine, self.principal, self.marker = engine, principal, marker
        self.created = time.time()
        super().__init__(('127.0.0.1', port), Handler)
        # Registration precedes serving. Test instances share a foreground parent PID.
        self.receipt = {'pid':os.getpid(),'processCreated':process_created(os.getpid()),'created':self.created,'project':'scout-office','marker':marker,'port':self.server_port,'bind':'127.0.0.1','threadServer':True,'stopped':False}
        self.receipt_path = engine.path.parent / ('owner-' + str(self.server_port) + '.json')
        self.receipt_path.write_text(json.dumps(self.receipt,indent=2),encoding='utf-8')

    def server_close(self):
        super().server_close()
        self.receipt['stopped'] = True
        self.receipt_path.write_text(json.dumps(self.receipt,indent=2),encoding='utf-8')


class Handler(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.0'

    def log_message(self, *args):
        pass  # Do not log request bodies, headers, or user content.

    def send(self, status, body, mime='application/json; charset=utf-8', *, headers=()):
        raw = body if isinstance(body, bytes) else json.dumps(body,ensure_ascii=False).encode('utf-8')
        self.send_response(status)
        self.send_header('Content-Type',mime)
        self.send_header('Content-Length',str(len(raw)))
        self.send_header('Cache-Control','no-store')
        self.send_header('X-Content-Type-Options','nosniff')
        for name, value in headers:
            self.send_header(name, value)
        self.send_header('Content-Security-Policy',"default-src 'self'; connect-src 'self'; img-src 'self'; font-src 'self'; script-src 'self'; style-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'")
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self):
        self.run_request(False)

    def do_POST(self):
        self.run_request(True)

    def check_local_request(self):
        expected = '127.0.0.1:' + str(self.server.server_port)
        require(self.headers.get('Host') == expected,'invalid host',403)
        origin = self.headers.get('Origin')
        require(not origin or origin == 'http://' + expected,'cross-origin access denied',403)
        require(self.headers.get('Sec-Fetch-Site','none') != 'cross-site','cross-site access denied',403)
        require(not any(self.headers.get(h) for h in ['X-User','X-Role','X-Principal']),'client identity/role headers forbidden',403)

    def run_request(self, write):
        try:
            self.check_local_request()
            parts = urlsplit(self.path)
            path = parts.path
            if not write and path in STATIC:
                file = ROOT.with_name('scout-office') / 'static' / STATIC[path]
                if path == '/' and self.server.server_port != 7799:
                    file = file.with_name('pilot.html')
                require(file.is_file(),'asset not installed',404)
                mime={'.html':'text/html; charset=utf-8','.js':'text/javascript; charset=utf-8','.css':'text/css; charset=utf-8','.ttf':'font/ttf','.png':'image/png'}[file.suffix]
                raw=file.read_bytes()
                if path == '/app.js' and self.server.engine.fixture_mode == 'code_work_fixture':
                    raw += b'\n' + (ROOT / 'code_work_ui.js').read_bytes()
                if raw.startswith(b'RIFF') and raw[8:12]==b'WEBP':
                    mime='image/webp'
                return self.send(200,raw,mime)
            data = {k:v[0] for k,v in parse_qs(parts.query).items()}
            if write:
                require(self.headers.get('Content-Type','').split(';')[0]=='application/json','JSON content type required',415)
                length = int(self.headers.get('Content-Length','0'))
                require(0<length<=131072,'body too large or absent',413)
                data = json.loads(self.rfile.read(length).decode('utf-8'))
                require(isinstance(data,dict),'JSON object required',400)
            engine, actor = self.server.engine,self.server.principal
            if path == '/api/health' and not write:
                result=engine.health()
            elif path == '/api/state' and not write:
                result=engine.overview(actor)
            elif path == '/api/tasks' and write:
                result=engine.intake(actor,data)
            elif path.startswith('/api/tasks/'):
                segments=path.split('/')
                require(len(segments) in [4,5],'unknown route',404)
                result=engine.action(actor,segments[3],segments[4],data) if write and len(segments)==5 else engine.detail(actor,segments[3]) if not write and len(segments)==4 else None
                require(result is not None,'method not allowed',405)
            elif path == '/api/claim' and write:
                result=engine.claim(actor,data)
            elif path == '/api/objects' and write:
                result=engine.save_object(actor,data)
            elif path == '/api/models' and write:
                result=engine.model(actor,data)
            elif path == '/api/model-evidence' and write:
                result=engine.model_evidence(actor,data)
            elif path == '/api/dispatch' and write:
                result=engine.dispatch(actor,data)
            elif path == '/api/documents':
                result=engine.document(actor,data,write)
            elif path == '/api/reports' and write:
                result=engine.report(actor,data)
            elif path == '/api/backup' and write:
                result=engine.backup(actor)
            else:
                raise Fault(404,'route not found')
            self.send(200,result)
        except Fault as exc:
            self.send(exc.status,{'error':str(exc)})
        except (ValueError,UnicodeError,TypeError):
            self.send(400,{'error':'invalid request encoding or value'})
        except sqlite3.IntegrityError:
            self.send(409,{'error':'database invariant conflict'})
        except (BrokenPipeError,ConnectionResetError,ConnectionAbortedError):
            pass  # Commit remains durable even if the caller disappears.
        except Exception:
            self.send(500,{'error':'internal failure; no success assumed'})


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('--db',default=str(ROOT/'data'/'office.sqlite3'))
    parser.add_argument('--port',type=int,default=7799)
    parser.add_argument('--check',action='store_true')
    parser.add_argument('--restore',metavar='BACKUP')
    parser.add_argument('--fixture',action='store_true',help='Explicit isolated local fixture, never production staff')
    parser.add_argument('--fixture-user',default=None,help='Server-bound registered fixture identity; requires --fixture')
    args=parser.parse_args()
    try:
        if args.restore:
            print(json.dumps(restore(args.restore,args.db)))
            return 0
        require(not args.fixture_user or args.fixture, 'fixture identity requires explicit fixture mode', 403)
        engine=Engine(args.db,fixture=args.fixture)
        if args.fixture:
            from fixtures import seed
            seed(engine)
        if args.check:
            health=engine.health()
            print(json.dumps(health))
            return 0 if health['ok'] else 1
        require(engine.health()['ok'],'database readiness failed',503)
        server=Server(engine,args.port,marker='scout-office-manual')
        print('READY http://127.0.0.1:'+str(server.server_port)+' | local-only; supervisor paused; external adapter unknown',flush=True)
        try:
            server.serve_forever(poll_interval=0.1)
        except KeyboardInterrupt:
            pass
        finally:
            server.server_close()
        return 0
    except Exception as exc:
        # No misleading URL on failed readiness, and no credentials/path dumps.
        print('START FAILED: '+type(exc).__name__,file=sys.stderr)
        return 1


if __name__=='__main__':
    sys.exit(main())
