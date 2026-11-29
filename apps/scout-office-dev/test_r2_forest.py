import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import re
import secrets
import runpy
from uuid import uuid4
from zipfile import ZipFile
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

from playwright.sync_api import expect, sync_playwright
from werkzeug.serving import make_server, WSGIRequestHandler

import build_r2_forest
from build_r2_forest import MANIFEST, build, previous_files, sha
from r2_forest import CASE, ORDERS, CHAT, SESSION, STAFF
import forest_bridge
import forest_office
from village_reader import VillageServer, BoardOriginHandler


class LocalData(BoardOriginHandler):
    def run_request(self, write):
        self.server.hits.append((self.path, set(self.headers)))
        if self.path in self.server.results:
            self.check_local_request()
            return self.send(200, self.server.results[self.path])
        return super().run_request(write)


class LegacyBoard:
    expect_fixture = True

    def state(self):
        return {'projects': [{'id': 'ai-management'}]}


class QuietWSGI(WSGIRequestHandler):
    def log(self, *args):
        pass


class R2ForestTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        scratch = Path(cls.enterClassContext(tempfile.TemporaryDirectory()))
        cls.output = scratch / 'delta'
        if build_r2_forest.RELEASE:
            cls.report = build(cls.output)
        else:
            source=build_r2_forest.REPO/'codex-design-handoff/work/build.py'
            archive=scratch/'ui.zip'
            with ZipFile(archive,'w') as z:
                for name,data in runpy.run_path(str(source))['build_files']().items():
                    z.writestr(name,data)
            cls.report=build(cls.output,archive,sha(archive.read_bytes()))
        cls.product = scratch / 'password-product'
        previous=previous_files()
        for name in json.loads((cls.output/MANIFEST).read_bytes()):
            candidate=cls.output/'password-product'/name
            dest=cls.product/name
            dest.parent.mkdir(parents=True,exist_ok=True)
            dest.write_bytes(candidate.read_bytes() if candidate.is_file() else previous[name])
        sys.path.insert(0, str(cls.product))
        cls.addClassCleanup(sys.path.remove, str(cls.product))
        import office_gateway
        from owner_login import AdminAuth, make_record
        cls.gateway = office_gateway
        cls.password = secrets.token_urlsafe(32)
        cls.admin = AdminAuth(make_record(cls.password))

    def setUp(self):
        tmp=Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(forest_office,'DATABASE',tmp/'office.sqlite3'))
        key=tmp/'bridge.key'
        key.write_bytes(secrets.token_urlsafe(32).encode())
        self.enterContext(patch.object(forest_bridge,'KEY_FILE',key))
        self.enterContext(patch('village_reader.model_answer',return_value={'answer':'격리 응답 완료'}))
        self.origin = self.enterContext(VillageServer({},board_origin=True))
        self.origin.RequestHandlerClass=LocalData
        self.origin.results = {CASE: {'source': 'operating', 'record': None}, ORDERS: {'orders': []}}
        self.origin.hits = []
        self.start(self.origin)
        self.clock = 10000
        self.app = self.app_for('board.example.test')
        self.base = 'https://board.example.test'
        self.client = self.app.test_client()

    def app_for(self, host, fixture=False):
        reader = self.gateway.LocalBoard(self.origin.server_port)
        with patch.object(self.gateway, 'LocalBoard', return_value=reader) as constructor:
            app = self.gateway.create_app(host, None, LegacyBoard(), lambda: self.clock,
                                          admin=self.admin, fixture_http=fixture)
        constructor.assert_called_once_with(17886)
        return app

    def start(self, server):
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)

    def get(self, path, **kw):
        return self.client.get(path, base_url=self.base, **kw)

    def login(self):
        form = self.get('/login')
        token = re.search(rb'name="csrf" value="([A-Za-z0-9_-]{43})"', form.data).group(1).decode()
        response = self.client.post('/login', base_url=self.base, headers={'Origin': self.base},
                                    data={'csrf': token, 'owner': 'admin', 'password': self.password})
        self.assertEqual((response.status_code, response.location), (303, '/forest.html'))
        self.assertIn('HttpOnly', response.headers['Set-Cookie'])

    def test_delta_reconstructs_exact_boot_manifest(self):
        actual = {p.relative_to(self.product).as_posix(): sha(p.read_bytes())
                  for p in self.product.rglob('*') if p.is_file()}
        new = (self.output / MANIFEST).read_bytes()
        self.assertEqual(json.loads(new), actual)
        self.assertEqual(self.report['newManifestSha256'], sha(new))
        for name, change in self.report['files'].items():
            if change['old'] and not change['new']:
                self.assertTrue(name.startswith('password-product/forest/'))
        self.assertEqual(len(list((self.product / 'forest').glob('*.png'))), 2)

    def test_existing_login_gates_all_forest_content(self):
        self.assertEqual(self.get('/').location, '/login')
        self.assertEqual(self.get('/forest.html').location, '/login')
        for path in [CASE, ORDERS, '/forest-session.js', '/assets/paper-bold.woff2']:
            response = self.get(path, headers={'Tailscale-User-Login': 'admin', 'X-User': 'admin'})
            self.assertEqual(response.status_code, 401)
            self.assertIn('no-store', response.headers['Cache-Control'])
        self.assertFalse(self.origin.hits)
        self.login()
        self.assertEqual(self.get('/').location, '/forest.html')
        self.assertEqual(self.get('/login').location, '/forest.html')
        self.assertEqual(self.get('/office').location, '/forest.html')
        for path in ('/shell.js','/private.js','/api/state','/app.js','/welcome.js','/offline.html'):
            self.assertEqual(self.get(path).status_code,404)
        self.assertEqual(self.get('/ui/body').location, '/forest.html')
        for path in ('/api/tasks','/api/objects','/session/view'):
            self.assertEqual(self.client.post(path,base_url=self.base,json={},headers={'Origin':self.base}).status_code,404)
        self.assertIn(b'data-office-telegram', self.get('/forest.html').data)
        self.assertEqual(self.get('/api/village/build').status_code, 404)
        self.assertEqual(self.get('/index.html').location, '/forest.html')
        self.clock += 901
        self.assertEqual(self.get(CASE).status_code, 401)

    def test_read_only_paths_and_request_boundaries(self):
        self.login()
        for path in (CASE, ORDERS):
            self.assertEqual(self.get(path).json, self.origin.results[path])
            received = self.origin.hits[-1][1]
            self.assertNotIn('Cookie', received)
            self.assertIn('Host', received)
            self.assertEqual(self.get(path + '?copy=1').status_code, 403)
            self.assertEqual(self.get(path, headers={'Origin': 'https://other.test'}).status_code, 403)
            self.assertEqual(self.get(path, headers={'Host': 'other.test'}).status_code, 403)
            self.assertIn(self.client.post(path, base_url=self.base, json={},
                headers={'Origin': self.base}).status_code, (404, 405))
        self.assertEqual([p for p, _ in self.origin.hits], [CASE, ORDERS])
        self.origin.results[ORDERS] = {'error': 'unexpected upstream data'}
        self.assertEqual(self.get(ORDERS).status_code, 503)
        self.assertEqual(self.client.post('/session/logout', base_url=self.base, json={},
                         headers={'Origin': self.base,'X-Scout-CSRF':self.get(SESSION).json['csrf']}).status_code, 200)
        self.assertEqual(self.get(ORDERS).status_code, 401)

    def test_owner_writes_reach_only_the_authenticated_origin(self):
        for path in (SESSION,STAFF,CHAT):
            self.assertEqual(self.get(path).status_code,401)
        self.login()
        hdr={'Origin':self.base, 'X-Scout-CSRF':self.get(SESSION).json['csrf']}
        staff=self.get(STAFF).json['staff'][0]
        post=lambda p,data,h: self.client.post(p,base_url=self.base,json=data,headers=h)
        for bad in ({'Origin':self.base},{'X-Scout-CSRF':hdr['X-Scout-CSRF']},dict(hdr,Origin='https://other.test'),
                    dict(hdr,**{'Sec-Fetch-Site':'cross-site'}),dict(hdr,**{'X-Scout-CSRF':'forged'})):
            self.assertEqual(post(STAFF,staff,bad).status_code,403)
        self.assertEqual(post(STAFF,dict(staff,extra=True),hdr).status_code,400)
        self.assertEqual(post(CHAT,{'id':'x','text':'bad'},hdr).status_code,400)
        self.assertFalse(any(path=='/api/village/bridge-ready' for path,_ in self.origin.hits))
        doc=dict(staff,instructions='테스트 지침')
        self.assertEqual(post(STAFF,doc,hdr).json['staff']['instructions'],doc['instructions'])
        self.assertEqual(post(STAFF,doc,hdr).status_code,409)
        message={'id':str(uuid4()),'text':'격리 문의'}
        self.assertEqual(post(CHAT,message,hdr).status_code,202)
        for _ in range(60):
            result=self.get(CHAT).json['turns']
            if result and result[0]['status']=='answered': break
            threading.Event().wait(.05)
        self.assertEqual(result[0]['answer'],'격리 응답 완료')
        for path,headers in self.origin.hits:
            self.assertFalse({'Cookie','Origin','X-Scout-CSRF','Sec-Fetch-Site'} & headers)
        # A listener without the bridge key must never see private POST content.
        before=sum(path==CHAT for path,_ in self.origin.hits)
        with patch('r2_forest.load_key', return_value=secrets.token_urlsafe(32).encode()):
            self.assertEqual(post(CHAT,message,hdr).status_code,503)
        self.assertEqual(sum(path==CHAT for path,_ in self.origin.hits),before)
        self.client=self.app.test_client()
        self.login()
        self.assertEqual(post(STAFF,doc,hdr).status_code,403)

    def test_mobile_browser_uses_both_authenticated_apis_and_logout(self):
        self.origin.results[ORDERS] = {'orders': [{'ticket': 'LOCAL-FIXTURE', 'state': 'posted',
            'origin': 1, 'posted': 2, 'worker': 'sasha', 'text': '격리 검증 안건',
            'body': '검토한 문구', 'verdict': 'passed', 'evidence': '격리 검증 통과'}]}
        server = self.enterContext(make_server('127.0.0.1', 0, self.app, threaded=True,
                                               request_handler=QuietWSGI, ssl_context='adhoc'))
        host = f'127.0.0.1:{server.server_port}'
        server.app = self.app_for(host)
        self.start(server)
        pw = self.enterContext(sync_playwright())
        browser = pw.chromium.launch(channel='chrome', headless=True)
        self.addCleanup(browser.close)
        context = browser.new_context(viewport={'width': 390, 'height': 844}, service_workers='block',
                                      ignore_https_errors=True)
        self.addCleanup(context.close)
        origin = 'https://' + host
        errors = []
        def allow_local(route):
            if route.request.url.startswith(origin + '/'):
                route.continue_()
            else:
                errors.append('unexpected origin')
                route.abort()
        context.route('**/*', allow_local)
        page = context.new_page()
        flow = []
        page.on('response', lambda res: flow.append((res.request.method, res.url.split(host)[-1],
            res.status, res.request.headers.get('origin'), res.request.headers.get('sec-fetch-site'))))
        page.on('pageerror', lambda error: errors.append(str(error)))
        page.goto(origin + '/')
        page.get_by_label('아이디').fill('admin')
        page.get_by_label('비밀번호').fill(self.password)
        page.get_by_role('button', name='로그인', exact=True).click()
        self.assertEqual(page.url, origin + '/forest.html', flow)
        expect(page.locator('#boardSource')).to_contain_text('운영 원장에 접수 기록 없음')
        page.locator('#groups .project-job').click()
        expect(page.locator('#detailBody')).to_contain_text('검토한 문구')
        page.get_by_role('button', name='상세 기록 닫기').click()
        expect(page.get_by_role('combobox', name='대원 찾기')).to_be_visible()
        labels = page.get_by_role('button', name='이름표')
        labels.click()
        expect(labels).to_have_attribute('aria-pressed', 'false')
        expand = page.get_by_role('button', name='광장 넓게 보기')
        expand.click()
        expect(page.locator('#expand')).to_have_attribute('aria-pressed', 'true')
        self.assertTrue({CASE, ORDERS}.issubset({p for p, _ in self.origin.hits}))
        page.locator('#staffLink').click()
        page.locator('#staffInstructions').fill('브라우저에서 수정한 지침')
        page.locator('#staffSave').click()
        expect(page.locator('#staffStatus')).to_contain_text('저장')
        persisted=context.request.get(origin+STAFF).json()
        self.assertTrue(any(i['instructions']=='브라우저에서 수정한 지침' for i in persisted['staff']))
        page.goto(origin+'/office')
        expect(page).to_have_url(origin+'/forest.html')
        page.locator('#member').select_option('erwin')
        if not page.locator('#chatInput').is_visible(): page.locator('#openMember').click()
        page.locator('#chatInput').fill('브라우저 격리 문의')
        page.locator('#sendChat').click()
        expect(page.locator('#chatHistory')).to_contain_text('격리 응답 완료',timeout=15000)
        if page.locator('#memberDrawer').is_visible(): page.locator('#closeMember').click()
        page.get_by_role('button', name='로그아웃').click()
        expect(page).to_have_url(origin + '/login')
        self.assertEqual(context.request.get(origin + ORDERS).status, 401)
        self.assertEqual(errors, [])


if __name__ == '__main__':
    unittest.main()
