"""Authenticated forest UI and fixed local board routes for the R2 password gateway."""
from http.client import HTTPConnection, HTTPException
import hmac
import json
import re
from uuid import UUID

from flask import Response, jsonify, redirect, request
from forest_bridge import load_key, sign_request, sign_reply

CASE = '/api/village/operating-case-a'
ORDERS = '/api/village/project-orders'
STAFF = '/api/village/staff'
CHAT = '/api/village/elvin-chat'
SESSION = '/api/village/session'
ASSET = re.compile(r'(?:forest-[0-9a-f]{12}\.(?:css|js|png)|avatars/[a-z0-9-]+\.png|assets/paper-(?:bold|regular)\.woff2)')
MIME = {'html': 'text/html', 'css': 'text/css', 'js': 'text/javascript', 'png': 'image/png', 'woff2': 'font/woff2'}
RETRY = '''<!doctype html><html lang="ko"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>로그아웃 다시 시도</title>
<main><h1>로그아웃을 확인하지 못했습니다</h1><button id="forest-logout">로그아웃 다시 시도</button></main>
<script src="/forest-session.js" defer></script></html>'''
RETIRE_SW = """self.addEventListener('install', e=>e.waitUntil(self.skipWaiting()));
self.addEventListener('activate', e=>e.waitUntil((async()=>{
  for(const name of await caches.keys()) if(name.startsWith('scout-office-private-public-')||
    name.startsWith('scout-mobile-public-r1-')) await caches.delete(name);
  await self.registration.unregister();
})()));"""


def text(value, limit, *, empty=False):
    return isinstance(value, str) and (empty or bool(value.strip())) and len(value) <= limit and not re.search(r'[\x00-\x08\x0b\x0c\x0e-\x1f\x7f\ud800-\udfff]',value)


def valid_write(path, data):
    if not isinstance(data, dict):
        return False
    if path == STAFF:
        return (set(data) == {'id', 'instructions', 'model', 'reasoningEffort', 'revision'} and text(data['id'], 80)
                and text(data['instructions'], 2000, empty=True) and text(data['model'], 128)
                and re.fullmatch(r'(?:low|medium|high|xhigh|max)', data['reasoningEffort'])
                and type(data['revision']) is int and 0 <= data['revision'] < 2**53)
    if set(data) != {'id', 'text'} or not text(data['id'], 36) or not text(data['text'], 2000):
        return False
    try:
        parsed = UUID(data['id'])
        return parsed.version == 4 and str(parsed) == data['id']
    except ValueError:
        return False


def valid_reply(path, method, data):
    if not isinstance(data, dict):
        return False
    def staff(row):
        return (isinstance(row, dict) and set(row) == {'id','instructions','model','reasoningEffort','revision','avatar','avatarAlt','modelProvider','modelStatus'}
                and text(row['id'],80) and text(row['instructions'],2000,empty=True) and text(row['model'],128)
                and re.fullmatch(r'(?:low|medium|high|xhigh|max)', row['reasoningEffort'])
                and re.fullmatch(r'avatars/[a-z0-9-]+\.png', row['avatar']) and text(row['avatarAlt'],160)
                and row['modelProvider'] in ('inferhub','codex_subscription') and text(row['modelStatus'],160)
                and type(row['revision']) is int and row['revision'] >= 0)
    def turn(row):
        return (isinstance(row, dict) and set(row) == {'id','text','answer','status','createdAt'}
                and text(row['id'], 36) and text(row['text'],2000) and
                (row['answer'] is None or text(row['answer'],32768,empty=True)) and
                row['status'] in ('pending','answered','failed') and type(row['createdAt']) in (int,float))
    if path == STAFF and method == 'POST':
        return set(data) == {'staff'} and staff(data['staff'])
    if path == STAFF:
        return (set(data) == {'staff','models','effortOptions'} and isinstance(data['staff'],list) and all(map(staff,data['staff']))
                and isinstance(data['models'],list) and all(isinstance(m,dict) and set(m)=={'id','name','provider','status','efforts','defaultEffort'} and
                text(m['id'],128) and text(m['name'],160) and m['provider'] in ('inferhub','codex_subscription') and
                text(m['status'],160) and isinstance(m['efforts'],list) and all(isinstance(x,str) and re.fullmatch(r'(?:low|medium|high|xhigh|max)',x) for x in m['efforts']) and
                m['defaultEffort'] in m['efforts'] for m in data['models']) and
                isinstance(data['effortOptions'],list) and all(isinstance(e,dict) and set(e)=={'id','name'} and
                re.fullmatch(r'(?:low|medium|high|xhigh|max)',e['id']) and text(e['name'],80) for e in data['effortOptions']))
    if method == 'POST':
        return set(data) == {'turn'} and turn(data['turn'])
    return set(data) == {'turns'} and isinstance(data['turns'],list) and len(data['turns'])<=50 and all(map(turn,data['turns']))


def bridge(port, path, method, data):
    from office_gateway import Stop
    # Only server-generated headers and whitelisted paths cross the boundary.
    if path not in (STAFF, CHAT) or method not in ('GET','POST'):
        raise Stop(404)
    conn = HTTPConnection('127.0.0.1', port, timeout=5)
    try:
        key = load_key()
        headers = {'Accept':'application/json', 'Connection':'close'}
        body = None
        if method == 'POST':
            # Prove ownership before disclosing a private message. Pin the same open socket.
            conn.connect()
            socket = conn.sock
            conn.auto_open = 0
            proof = '/api/village/bridge-ready'
            auth, challenge = sign_request(key, 'GET', proof, b'')
            conn.request('GET', proof, headers={'X-Scout-Bridge':auth, 'Accept':'application/json'})
            res = conn.getresponse()
            raw = res.read(129)
            received = res.getheader('X-Scout-Reply','')
            if (res.status != 200 or res.will_close or conn.sock is not socket or len(raw)>128 or
                    not received.isascii() or not hmac.compare_digest(received, sign_reply(key,challenge,200,raw)) or
                    json.loads(raw) != {'ok':True}):
                raise Stop(503)
            body = json.dumps(data, ensure_ascii=False).encode()
            headers['Content-Type'] = 'application/json'
        headers['X-Scout-Bridge'], nonce = sign_request(key, method, path, body or b'')
        conn.request(method, path, body=body, headers=headers)
        response = conn.getresponse()
        raw = response.read(2*1024*1024+1)
        received = response.getheader('X-Scout-Reply','')
        if (len(raw)>2*1024*1024 or not received.isascii() or
                not hmac.compare_digest(received, sign_reply(key, nonce, response.status, raw))):
            raise Stop(503)
        if response.status not in ((200,202) if path == CHAT and method=='POST' else (200,)):
            raise Stop(response.status if response.status in (400,404,409,413,415,429) else 503)
        if response.getheader('Content-Type','').split(';')[0] != 'application/json':
            raise Stop(503)
        value = json.loads(raw)
        if not valid_reply(path,method,value):
            raise Stop(503)
        return jsonify(value), response.status
    except (OSError, HTTPException, ValueError, RecursionError):
        raise Stop(503) from None
    finally:
        conn.close()


def mount_forest(app, directory, host, origin, session):
    from office_gateway import LocalBoard, Stop
    reader = LocalBoard(17886)
    files = {p.relative_to(directory).as_posix(): p for p in directory.rglob('*') if p.is_file()}
    if 'forest.html' not in files or 'forest-session.js' not in files or any(
            name not in ('forest.html','forest-session.js') and not ASSET.fullmatch(name) for name in files):
        raise ValueError('invalid forest release')
    def logged_in():
        try:
            session()
            return True
        except Stop:
            return False

    @app.before_request
    def current_entrance():
        if request.host != host or request.query_string:
            raise Stop(403)
        path = request.path
        if path in ('/office', '/index.html', '/ui/body') and request.method in ('GET','HEAD'):
            return redirect('/forest.html' if logged_in() else '/login', 303)
        if path == '/session/logout' and request.method == 'POST':
            supplied = request.headers.get('X-Scout-CSRF','')
            if (request.headers.get('Origin') != origin or not supplied.isascii() or
                    not hmac.compare_digest(supplied,session()['csrf'])):
                raise Stop(403)
        if path == '/sw.js' and request.method in ('GET','HEAD'):
            return Response(RETIRE_SW, mimetype='text/javascript')
        # Keep only login resources, current session, and the original authenticated health probe.
        if request.endpoint in ('forest_read','forest_manage') or path in (
                '/', '/login', '/admin-login.css', '/app-192.png', '/public-font.ttf', '/session', '/session/logout', '/api/health'):
            return None
        if path.startswith('/api/') and not logged_in():
            raise Stop(401)
        raise Stop(404)

    def boundary():
        if (request.headers.get('Origin') not in (None,origin) or
                request.headers.get('Sec-Fetch-Site') in ('same-site','cross-site')):
            raise Stop(403)

    def forest_read():
        if not logged_in() and request.path in ('/forest.html', '/forest-signout'):
            return redirect('/login', 303)
        boundary()
        rec = session()
        path = request.path
        if path == SESSION:
            return jsonify({'csrf':rec['csrf']})
        if path == '/forest-signout':
            return Response(RETRY, mimetype='text/html')
        if path in (CASE, ORDERS):
            try:
                data = reader._read('GET', path)
            except (HTTPException, RecursionError, Stop):
                raise Stop(503) from None
            if path == CASE and (set(data) != {'source','record'} or data['source'] != 'operating' or
                                 data['record'] is not None and not isinstance(data['record'],dict)):
                raise Stop(503)
            if path == ORDERS and (set(data) != {'orders'} or not isinstance(data['orders'],list)):
                raise Stop(503)
            return jsonify(data)
        asset = files[path[1:]]
        return Response(asset.read_bytes(), mimetype=MIME[asset.suffix[1:]])

    def forest_manage():
        boundary()
        rec = session()
        data = None
        method = request.method
        if method == 'POST':
            supplied = request.headers.get('X-Scout-CSRF','')
            if (request.headers.get('Origin') != origin or not supplied.isascii() or
                    not hmac.compare_digest(supplied,rec['csrf'])):
                raise Stop(403)
            if request.mimetype != 'application/json':
                raise Stop(415)
            if request.content_length is None or not 0 < request.content_length <= 16384:
                raise Stop(413)
            data = request.get_json(silent=True)
            if not valid_write(request.path,data):
                raise Stop(400)
        elif method != 'GET':
            raise Stop(405)
        return bridge(reader.port, request.path, method, data)

    for path in (CASE, ORDERS, SESSION, '/forest-signout', *('/' + name for name in files)):
        app.add_url_rule(path, 'forest_read', forest_read, methods=['GET'], provide_automatic_options=False)
    for path in (STAFF, CHAT):
        app.add_url_rule(path, 'forest_manage', forest_manage, methods=['GET','POST'], provide_automatic_options=False)

    @app.after_request
    def forest_home(response):
        if request.path in ('/login','/forest.html','/forest-signout') and response.mimetype == 'text/html':
            response.headers['Referrer-Policy'] = 'same-origin'
        if (response.status_code == 303 and (
                request.path == '/login' and response.location == '/office' or
                request.path == '/' and response.location == '/login' and logged_in())):
            response.location = '/forest.html'
        return response
