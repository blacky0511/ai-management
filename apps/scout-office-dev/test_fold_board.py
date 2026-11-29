import http.client
import json
import threading
import unittest
from contextlib import closing
from unittest.mock import patch

from fold_board import fold_server
from village_reader import packaged_files, VillageServer


class FoldBoardTests(unittest.TestCase):
    def test_authenticated_owner_can_read_only_the_board(self):
        server = self.enterContext(fold_server(packaged_files(), 'owner@example.test', 'pc.example.ts.net'))
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)

        def request(path, *, method='GET', user='owner@example.test', **headers):
            headers.setdefault('Host',server.authority)
            if user:
                headers['Tailscale-User-Login']=user
            with closing(http.client.HTTPConnection('127.0.0.1',server.server_port)) as client:
                client.request(method,path,headers=headers)
                response=client.getresponse()
                return response.status,response.read()

        status,html=request('/')
        self.assertEqual(status,200)
        self.assertIn(b'data-office-telegram',html)
        self.assertNotIn(b'href="index.html#',html)
        self.assertTrue(any(key.endswith('.js') for key in server.files))
        with patch('village_reader.board_orders',return_value=[{'ticket':'fixture'}]):
            status,data=request('/api/village/project-orders')
            self.assertEqual((status,json.loads(data)),(200,{'orders':[{'ticket':'fixture'}]}))
        for user in (None,'someone@example.test'):
            self.assertEqual(request('/api/village/project-orders',user=user)[0],403)
        self.assertEqual(request('/',Host='other.invalid')[0],403)
        self.assertEqual(request('/',Origin='https://other.invalid')[0],403)
        self.assertEqual(request('/api/village/project-orders',method='POST')[0],405)
        self.assertEqual(request('/api/village/case-a')[0],404)
        self.assertEqual(request('/index.html')[0],404)

    def test_two_board_builds_cannot_share_a_listening_port(self):
        with VillageServer({'index.html':b'old'}) as old:
            with self.assertRaises(OSError):
                VillageServer({'index.html':b'new'},port=old.server_port)
