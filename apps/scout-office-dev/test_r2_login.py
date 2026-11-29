"""Exercise the actual login and anonymous routes using an isolated copy and generated fixture credentials."""
from base64 import b64decode
import hashlib
import json
from pathlib import Path
import re
import secrets
import sys
import tempfile
import time
import unittest
from contextlib import contextmanager
from html.parser import HTMLParser
from werkzeug.serving import make_server, WSGIRequestHandler

from build_r2_login import BASE, HERE, MANIFEST, PHOTO, installed_files, sha

CANDIDATE=HERE/'r2-login-update'


class Board:
    expect_fixture=True
    def state(self):
        return {'projects':[{'id':'ai-management'}]}


class Quiet(WSGIRequestHandler):
    def log(self,*args): pass


class Elements(HTMLParser):
    def __init__(self,html):
        super().__init__()
        self.tags=[]
        self.feed(html)
    def handle_starttag(self,tag,attrs):
        self.tags.append((tag,dict(attrs)))


@contextmanager
def product():
    with tempfile.TemporaryDirectory(prefix='scout-login-preview-') as temp:
        root=Path(temp)
        files=installed_files()
        report=json.loads((CANDIDATE/'update.json').read_bytes())
        manifest=(CANDIDATE/MANIFEST).read_bytes()
        assert report['baseManifestSha256']==BASE and sha(manifest)==report['newManifestSha256']
        assert set(report['files'])=={'password-product/pwa/admin-login.css','password-product/pwa/admin-login.html',MANIFEST}
        for name in ('pwa/admin-login.css','pwa/admin-login.html'):
            files[name]=(CANDIDATE/'password-product'/name).read_bytes()
        assert {k:sha(v) for k,v in files.items()}==json.loads(manifest)
        for name,data in files.items():
            dest=root/name
            dest.parent.mkdir(parents=True,exist_ok=True)
            dest.write_bytes(data)
        sys.path.insert(0,temp)
        loaded={name:sys.modules.pop(name) for name in ('office_gateway','owner_login','r2_forest','forest_bridge') if name in sys.modules}
        try:
            import office_gateway,owner_login
            pw=secrets.token_urlsafe(32)
            yield lambda host:office_gateway.create_app(host,None,Board(),admin=owner_login.AdminAuth(owner_login.make_record(pw)),fixture_http=True),pw
        finally:
            sys.path.remove(temp)
            for name in ('office_gateway','owner_login','r2_forest','forest_bridge'):
                sys.modules.pop(name,None)
            sys.modules.update(loaded)


class LoginUpdate(unittest.TestCase):
    def test_public_photo_form_and_access(self):
        with product() as (create,pw):
            host='127.0.0.1:17600'
            client=create(host).test_client()
            url='http://'+host
            page=client.get('/login',base_url=url)
            self.assertEqual(page.status_code,200)
            self.assertIn("img-src 'self' data:",page.headers['Content-Security-Policy'])
            dom=Elements(page.get_data(as_text=True))
            img=next(a for tag,a in dom.tags if tag=='img' and a.get('class')=='login-banner')
            self.assertEqual(img['width']+'x'+img['height'],'1440x620')
            self.assertTrue(img['alt'].strip())
            self.assertEqual(sha(b64decode(img['src'].split(',',1)[1],validate=True)),PHOTO)
            self.assertLess([tag for tag,_ in dom.tags].index('img'),[tag for tag,_ in dom.tags].index('form'))
            self.assertEqual([(a['method'],a['action']) for tag,a in dom.tags if tag=='form'],[('post','/login')])
            fields={a['name']:a for tag,a in dom.tags if tag=='input'}
            self.assertEqual(set(fields),{'owner','password','csrf'})
            self.assertEqual(client.get('/api/village/staff',base_url=url).status_code,401)
            self.assertEqual(client.get('/api/village/elvin-chat',base_url=url).status_code,401)
            self.assertEqual(client.get('/forest.html',base_url=url).location,'/login')
            self.assertEqual(client.get('/admin-login.css',base_url=url).status_code,200)
            post=lambda origin,payload:client.post('/login',base_url=url,headers={'Origin':origin},data=payload)
            valid={'owner':'admin','password':pw,'csrf':fields['csrf']['value']}
            self.assertEqual(post('http://other.test',valid).status_code,403)
            self.assertEqual(post(url,dict(valid,csrf='forged')).status_code,403)
            fresh=Elements(client.get('/login',base_url=url).get_data(as_text=True))
            valid['csrf']=next(a['value'] for tag,a in fresh.tags if tag=='input' and a.get('name')=='csrf')
            accepted=post(url,valid)
            self.assertEqual((accepted.status_code,accepted.location),(303,'/forest.html'))


def preview():
    with product() as (create,_), make_server('127.0.0.1',0,lambda env,start:[],threaded=True,request_handler=Quiet) as server:
        host=f'127.0.0.1:{server.server_port}'
        server.app=create(host)
        server.timeout=1
        print(f'http://{host}/login',flush=True)
        end=time.monotonic()+900
        while time.monotonic()<end:
            server.handle_request()


if __name__=='__main__':
    if sys.argv[1:]==['--preview']: preview()
    else: unittest.main()

