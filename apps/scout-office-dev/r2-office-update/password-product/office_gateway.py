"""Private mobile facade. No fixture login, arbitrary proxy, database or live credentials in this package."""
from pathlib import Path
from http.client import HTTPConnection
from threading import RLock
from time import time
import hashlib, hmac, json, re, secrets
import jwt
from flask import Flask, Response, jsonify, redirect, request
from werkzeug.exceptions import HTTPException

ROOT = Path(__file__).resolve().parent
COOKIE = '__Host-office-session'
LIMIT = 128 * 1024
CSP = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' data:; connect-src 'self'; manifest-src 'self'; worker-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'; object-src 'none'"
PUBLIC = {'/sw.js':('pwa/sw.js','text/javascript'),'/manifest.webmanifest':('pwa/manifest.webmanifest','application/manifest+json'),'/offline.html':('pwa/offline.html','text/html'),'/welcome.js':('pwa/welcome.js','text/javascript'),'/welcome.css':('pwa/welcome.css','text/css'),'/app-192.png':('pwa/app-192.png','image/png'),'/app-512.png':('pwa/app-512.png','image/png'),'/public-font.ttf':('static/assets/paper.ttf','font/ttf')}
PRIVATE = {'/office':('pwa/shell.html','text/html'),'/ui/body':('static/index.html','text/html'),'/shell.js':('pwa/shell.js','text/javascript'),'/private.js':('static/private.js','text/javascript'),'/app.js':('static/app.js','text/javascript'),'/style.css':('static/style.css','text/css'),'/assets/village.png':('static/assets/village.png','image/webp'),'/assets/elvin.png':('static/assets/elvin.png','image/webp'),'/assets/paper.ttf':('static/assets/paper.ttf','font/ttf')}
class Stop(Exception):
    def __init__(self,status): self.status=status

def must(ok,code):
    if not ok: raise Stop(code)

def eq(a,b):
    return isinstance(a,str) and isinstance(b,str) and hmac.compare_digest(a.encode('utf-8'),b.encode('utf-8'))

class Trust:
    def __init__(self, issuer, audience, owner_email, owner_sub, keys):
        if not issuer or not audience or not owner_sub or not owner_email: raise ValueError('미지정 인증 정책')
        self.issuer,self.aud,self.email,self.sub,self.keys=issuer,audience,owner_email.strip().casefold(),owner_sub,keys
    def verify(self,raw):
        must(raw and len(raw)<16384,401)
        try:
            h=jwt.get_unverified_header(raw); must(h.get('alg')=='RS256' and isinstance(h.get('kid'),str),401)
            k=self.keys(h['kid']); must(k is not None,401)
            v=jwt.decode(raw,k,algorithms=['RS256'],issuer=self.issuer,audience=self.aud,options={'require':['exp','iat','iss','sub','aud','email','type']})
            must(v.get('type')=='app' and isinstance(v['email'],str) and eq(v['email'].casefold(),self.email) and eq(v['sub'],self.sub),403)
            return v
        except jwt.InvalidTokenError: raise Stop(401) from None
        except (TypeError,ValueError): raise Stop(401) from None

class KeyFile:
    """Only approved public Access keys, refreshed out of band. An old/unavailable set cannot authorize anyone."""
    def __init__(self, file):self.file=Path(file)
    def __call__(self,kid):
        try:
            s=self.file.stat();must(0<=time()-s.st_mtime<=86400 and s.st_size<=65536,503)
            keys=json.loads(self.file.read_text(encoding='utf-8-sig'))['keys']
            match=[k for k in keys if k.get('kty')=='RSA' and k.get('use','sig')=='sig' and k.get('alg','RS256')=='RS256' and k.get('kid')==kid and not ('d' in k)]
            if len(match)!=1:return None
            key=jwt.PyJWK.from_dict(match[0],algorithm='RS256').key
            return key if key.key_size>=2048 else None
        except Stop:raise
        except (OSError,ValueError,TypeError,KeyError,jwt.PyJWTError):raise Stop(503) from None

class LocalBoard:
    def __init__(self,port,expect_fixture=False):
        if not isinstance(port,int) or not 1<=port<=65535:raise ValueError('게시판 포트')
        self.port,self.expect_fixture=port,expect_fixture
    def _read(self,method,route,body=None):
        conn=HTTPConnection('127.0.0.1',self.port,timeout=4)
        try:
            raw=None if body is None else json.dumps(body,ensure_ascii=False).encode();headers={'Accept':'application/json','Connection':'close'}
            if raw is not None:headers['Content-Type']='application/json'
            conn.request(method,route,body=raw,headers=headers);res=conn.getresponse();b=res.read(8*1024*1024+1)
            must(len(b)<=8*1024*1024 and res.getheader('Content-Type','').split(';')[0]=='application/json',502)
            if res.status!=200:raise Stop(res.status if res.status in (400,403,404,409,413,415,503) else 502)
            v=json.loads(b);must(isinstance(v,dict),502);return v
        except Stop:raise
        except (OSError,ValueError,ConnectionError):raise Stop(503) from None
        finally:conn.close()
    def state(self):
        v=self._read('GET','/api/state');u=v.get('user') or {}
        must(u.get('id')=='local-owner' and u.get('role')=='director' and isinstance(v.get('projects'),list) and v.get('paused') is True,503)
        must(v.get('mode')==('explicit_local_fixture' if self.expect_fixture else 'local_only_unconnected'),503)
        return v
    def call(self,s,method,p,b):
        if method=='GET' and p=='/api/state':return s
        if method=='GET' and p=='/api/health':return self._read('GET',p)
        if method=='GET' and re.fullmatch(r'/api/tasks/[A-Za-z0-9_-]{1,120}',p):return self._read('GET',p)
        if method=='POST' and p in ('/api/tasks','/api/objects'):
            allowed={x['id'] for x in s['projects']};must(isinstance(b.get('projectId'),str) and b['projectId'] in allowed,403)
            if p=='/api/tasks':must(set(b)<={'projectId','clientRequestId','text','receiver','instructions'} and isinstance(b.get('clientRequestId'),str) and bool(b.get('text')),400)
            else:must(set(b)<={'projectId','kind','body','taskId','id','version'} and b.get('kind') in ('draft','note','opinion'),400)
            return self._read('POST',p,b)
        raise Stop(404)

def create_app(host,trust,board,clock=time,*,admin=None,fixture_http=False):
    if (trust is None)==(admin is None):raise ValueError('exactly one authentication provider required')
    if fixture_http and (admin is None or not getattr(board,'expect_fixture',False) or not re.fullmatch(r'(?:localhost|127\.0\.0\.1):[0-9]{1,5}',host)):
        raise ValueError('HTTP allowed only for loopback test fixtures')
    app=Flask(__name__,static_folder=None);app.config.update(MAX_CONTENT_LENGTH=LIMIT,PROPAGATE_EXCEPTIONS=False)
    sessions={};lock=RLock();origin=('http://' if fixture_http else 'https://')+host
    def identity():
        if admin is None:return trust.verify(request.headers.get('Cf-Access-Jwt-Assertion',''))
        from owner_login import SUB
        with lock:rec=sessions.get(sid());must(rec and rec['end']>clock() and eq(rec['sub'],SUB),401)
        return {'sub':SUB,'exp':rec['end']}
    def sid():return hashlib.sha256((request.cookies.get(COOKIE) or '').encode()).hexdigest()
    def auth(v):
        now=clock()
        with lock:
            rec=sessions.get(sid());must(rec and rec['end']>now and eq(rec['sub'],v['sub']),401)
            return rec
    def issue_session(v):
        s=board.state();must(bool(s['projects']),403);end=min(float(v['exp']),clock()+900);must(end>clock(),401)
        raw=secrets.token_urlsafe(32);digest=hashlib.sha256(raw.encode()).hexdigest()
        with lock:
            for x in [i for i,a in sessions.items() if a['end']<=clock()]:sessions.pop(x,None)
            sessions.pop(sid(),None)
            if admin is not None:sessions.clear()
            must(len(sessions)<64,429)
            sessions[digest]={'csrf':secrets.token_urlsafe(32),'sub':v['sub'],'end':end,'project':'ai-management' if any(i['id']=='ai-management' for i in s['projects']) else s['projects'][0]['id']}
        r=redirect('/office',303) if admin is not None else jsonify({'ok':True})
        r.set_cookie(COOKIE,raw,max_age=max(1,int(end-clock())),path='/',secure=True,httponly=True,samesite='Strict');return r
    if admin is not None:
        from owner_login import SUB,mount
        def authenticated():
            try:identity();return True
            except Stop:return False
        mount(app,admin,ROOT,host,origin,lambda:issue_session({'sub':SUB,'exp':clock()+900}),authenticated)
        from r2_forest import mount_forest
        mount_forest(app, ROOT / 'forest', host, origin, lambda:auth(identity()))
    def asset(mapping):return Response((ROOT/mapping[0]).read_bytes(),mimetype=mapping[1])
    def neutral():return Response('업무 계정 인증이 필요합니다.',status=401,mimetype='text/plain')
    @app.errorhandler(Stop)
    def private_error(e):return (jsonify({'error':'인증 또는 입력을 확인하세요.' if e.status<500 else '연결을 확인하지 못했습니다.'}),e.status)
    @app.errorhandler(HTTPException)
    def http_error(e):return jsonify({'error':'요청을 처리하지 않았습니다.'}),e.code
    @app.after_request
    def secure(r):
        r.headers.update({'Cache-Control':'private, no-store, max-age=0','Vary':'Cookie, Cf-Access-Jwt-Assertion','Content-Security-Policy':CSP,'X-Frame-Options':'DENY','X-Content-Type-Options':'nosniff','Referrer-Policy':'no-referrer','Cross-Origin-Resource-Policy':'same-origin','Permissions-Policy':'camera=(), microphone=(), geolocation=()'})
        if admin is not None:r.headers['Vary']='Cookie'
        if admin is not None and not fixture_http:r.headers['Strict-Transport-Security']='max-age=31536000'
        if admin is None and request.path=='/office' and r.status_code==200 and request.method in ('GET','HEAD'):
            r.headers['Cache-Control']='private, no-cache, max-age=0, must-revalidate'
        return r
    @app.route('/',defaults={'tail':''},methods=['GET','POST'])
    @app.route('/<path:tail>',methods=['GET','POST'])
    def entry(tail):
        p='/'+tail;method=request.method
        must(request.host==host and not request.args,403)
        if method=='HEAD':method='GET'
        if admin is not None and method=='GET' and p=='/':return redirect('/login',303)
        if method=='GET' and p in PUBLIC:return asset(PUBLIC[p])
        if method=='POST':
            must(request.headers.get('Origin')==origin and request.headers.get('Sec-Fetch-Site','same-origin')=='same-origin',403)
            must(request.mimetype=='application/json',415);b=request.get_json(silent=True);must(isinstance(b,dict),400)
        else:b={}
        if p=='/' and method=='GET':
            try:v=identity()
            except Stop:return neutral()
            return Response((ROOT/'pwa'/'welcome.html').read_text(encoding='utf-8').replace('%%CONTROLS%%','<button id="open-office" type="button">내 업무 열기</button>'),mimetype='text/html')
        if p=='/session/logout' and method=='POST':
            with lock:sessions.pop(sid(),None)
            r=jsonify({'ok':True});r.delete_cookie(COOKIE,path='/',secure=True,httponly=True,samesite='Strict');return r
        if admin is not None and method=='POST' and p=='/session/start':raise Stop(404)
        try:v=identity()
        except Stop:
            if admin is not None and p=='/office' and method=='GET':return redirect('/login',303)
            raise
        if method=='POST' and p=='/session/start':return issue_session(v)
        try:rec=auth(v)
        except Stop:
            if p=='/office' and method=='GET':return redirect('/',303)
            raise
        if method=='GET' and p in PRIVATE:return asset(PRIVATE[p])
        if method=='GET' and p=='/session':return jsonify({'authenticated':True,'project':rec['project'],'remainingMs':max(0,int(1000*(min(rec['end'],v['exp'])-clock())))})
        if method=='POST' and p=='/session/view':
            s=board.state();must(set(b)=={'project'} and b['project'] in [x['id'] for x in s['projects']],400)
            with lock:rec['project']=b['project']
            return jsonify({'ok':True})
        if p.startswith('/api/'):
            must((method=='GET' and (p in ('/api/state','/api/health') or re.fullmatch(r'/api/tasks/[A-Za-z0-9_-]{1,120}',p))) or (method=='POST' and p in ('/api/tasks','/api/objects')),404)
            return jsonify(board.call(board.state(),method,p,b))
        raise Stop(404)
    return app
