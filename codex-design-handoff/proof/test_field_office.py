"""Exercise the shared forest UI against isolated, in-memory API responses."""
import sys
import threading
import unittest
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

HANDOFF = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(HANDOFF.parent / 'apps/scout-office-dev'))
from village_reader import VillageServer, packaged_files


class FieldOfficeUI(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = cls.enterClassContext(VillageServer(packaged_files()))
        thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        thread.start()
        cls.addClassCleanup(thread.join)
        cls.addClassCleanup(cls.server.shutdown)
        driver = cls.enterClassContext(sync_playwright())
        cls.browser = driver.chromium.launch(channel='chrome', headless=True)
        cls.addClassCleanup(cls.browser.close)

    def run_width(self, width, height):
        origin = f'http://127.0.0.1:{self.server.server_port}'
        page = self.browser.new_page(viewport={'width':width, 'height':height})
        self.addCleanup(page.close)
        errors = []
        page.on('pageerror', lambda exc: errors.append(str(exc)))
        staff = {'id':'jean','model':'test-a','instructions':'검토 후 제출','revision':1}
        models = [{'id':'test-a','name':'검증 모델 A'}, {'id':'test-b','name':'검증 모델 B'}]
        turns, posts = [], []
        launch = 'local-fixture-key-'.ljust(43, 'x')
        order = {'worker':'jean','project':'selfpost-py','state':'posted','ticket':'TEST-4',
                 'origin':6,'posted':9,'verdict':'pass','text':'초안 대조\n원본 문구 확인',
                 'body':'고정 제출본','sha':'격리 해시','evidence':'항목 일치'}
        def route(req):
            request = req.request
            if not request.url.startswith(origin + '/'):
                errors.append('external origin'); return req.abort()
            name = urlsplit(request.url).path
            if not name.startswith('/api/'):
                return req.continue_()
            def respond(body, status=200):
                req.fulfill(status=status, json=body)
            if name.endswith('/operating-case-a'):
                return respond({'source':'operating','record':None})
            if name.endswith('/project-orders'):
                return respond({'orders':[order]})
            if name.endswith('/session'):
                self.assertEqual(request.headers.get('x-scout-launch'), launch)
                return respond({'csrf':'test-csrf'})
            self.assertEqual(request.headers.get('x-scout-csrf'), 'test-csrf')
            self.assertNotIn('x-scout-launch', request.headers)
            if name.endswith('/staff'):
                if request.method == 'POST':
                    data = request.post_data_json
                    self.assertEqual(data['revision'], staff['revision'])
                    posts.append(name)
                    staff.update(data, revision=data['revision']+1)
                    return respond({'staff':staff})
                return respond({'staff':[staff,dict(staff, id='team-3')], 'models':models})
            if name.endswith('/elvin-chat'):
                if request.method == 'POST':
                    data = request.post_data_json
                    posts.append(name)
                    turns.append(dict(data, status='answered', answer='격리 접수 확인', createdAt=100))
                    return respond({'turn':turns[-1]}, 202)
                return respond({'turns':turns})
            errors.append(name); return req.abort()
        page.route('**/*', route)
        page.goto(origin+'/forest.html#launch='+launch)
        self.assertEqual(page.url, origin+'/forest.html')
        card = page.locator('#groups .project-job')
        expect(card.locator('svg')).to_be_visible()
        expect(card).to_contain_text('셀프배포 · 장')
        card.click()
        detail = page.locator('#detail')
        expect(detail).to_contain_text('원본 문구 확인')
        expect(detail).to_contain_text('고정 제출본')
        page.mouse.click(2, 2)
        expect(detail).not_to_be_visible()
        expect(card).to_be_focused()
        page.locator('.pin[data-id=erwin]').click()
        expect(page.locator('#chatPanel')).to_be_visible()
        expect(page.locator('#chatHistory')).to_contain_text('아직 대화가 없습니다')
        if width <= 950:
            box=page.locator('#memberDrawer').bounding_box()
            self.assertAlmostEqual(box['x']+box['width'],width,delta=2)
        else:
            panel=page.locator('#inspector').bounding_box(); plaza=page.locator('.plaza').bounding_box()
            self.assertGreaterEqual(panel['x'], plaza['x']+plaza['width'])
        page.get_by_label('엘빈에게 보낼 메시지').fill('격리 대화')
        page.get_by_role('button', name='보내기', exact=True).click()
        expect(page.locator('#chatHistory')).to_contain_text('격리 접수 확인')
        if width <= 950:
            page.keyboard.press('Escape')
            expect(page.locator('.pin[data-id=erwin]')).to_be_focused()
        page.locator('#member').select_option('jean')
        expect(page.locator('#reading')).to_contain_text('완료한 업무')
        expect(page.locator('#reading')).to_contain_text('배정된 현재 업무가 없습니다.')
        expect(page.locator('#chatPanel')).not_to_be_visible()
        if width <= 950:
            page.mouse.click(2, 2)
            expect(page.locator('#memberDrawer')).not_to_be_visible()
        page.get_by_role('link', name='직원 관리').click()
        expect(page.locator('#staffSelect')).to_contain_text('팀장 3 · 독립 검수')
        page.get_by_label('업무 지침').fill('격리 저장 확인')
        page.get_by_label('사용 모델').select_option('test-b')
        page.get_by_role('button',name='저장',exact=True).click()
        expect(page.get_by_role('status').filter(has_text='직원 설정을 저장했습니다')).to_be_visible()
        self.assertEqual(staff['model'], 'test-b')
        page.reload()
        expect(page.get_by_label('업무 지침')).to_have_value('격리 저장 확인')
        expect(page.get_by_label('사용 모델')).to_have_value('test-b')
        self.assertTrue(page.evaluate('document.documentElement.scrollWidth <= innerWidth'))
        self.assertEqual(posts, ['/api/village/elvin-chat','/api/village/staff'])
        self.assertEqual(errors, [])

    def test_laptop(self):
        self.run_width(1024, 768)

    def test_tall_desktop(self):
        self.run_width(1240, 1440)

    def test_phone(self):
        self.run_width(390, 844)


if __name__ == '__main__':
    unittest.main()
