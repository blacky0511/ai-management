"""Serve the desktop forest and the fixed, authenticated gateway bridge."""
import argparse
import hashlib
import hmac
import http.client
import json
import mimetypes
import os
import re
import runpy
import secrets
import socket
import sqlite3
import subprocess
import sys
import threading
import time
from http.server import ThreadingHTTPServer
from pathlib import Path
from zipfile import ZipFile

from case_a_board import snapshot
import forest_office
import forest_bridge
from office_telegram import DATABASE as TELEGRAM_DATABASE, model_answer, snapshot as telegram_snapshot
from engine import ROOT, Fault, require
from server import Handler
from project_orders import board_orders


PORT = 17882
BOARD_ORIGIN_PORT = 17886
BOARD_API = frozenset(('/api/village/project-orders', '/api/village/operating-case-a'))
DESIGN = ROOT.parents[1] / 'codex-design-handoff' / 'work'
BRIDGE_READY = '/api/village/bridge-ready'
OWNER_API = frozenset((forest_office.PEOPLE, forest_office.CHAT))
FOREST_ASSET = re.compile(r'forest-[0-9a-f]{12}\.(?:css|js|png)|assets/paper-(?:bold|regular)\.woff2')


class VillageHandler(Handler):
    def private_request(self, write):
        path = self.path
        if not self.server.board_origin:
            require(self.server.desktop_owner and path != BRIDGE_READY, 'route not found', 404)
            host = f'127.0.0.1:{self.server.server_port}'
            require(self.headers.get_all('Host') == [host] and self.client_address[0] == '127.0.0.1',
                    'local desktop required', 403)
            if path == forest_office.SESSION:
                require(not write, 'method not allowed', 405)
                self.require_token('X-Scout-Launch', self.server.launch.encode())
                return self.send(200, {'csrf': self.server.csrf})
            self.require_token('X-Scout-CSRF', self.server.csrf.encode())
            if write:
                require(self.headers.get_all('Origin') == ['http://' + host], 'invalid origin', 403)
        raw = self.read_json_bytes() if write else b''
        if self.server.board_origin:
            require(write or ('Transfer-Encoding' not in self.headers and
                              self.headers.get_all('Content-Length', []) in ([], ['0'])), 'invalid body', 400)
            key = forest_bridge.load_key()
            auth = self.headers.get_all('X-Scout-Bridge', [])
            require(len(auth) == 1, 'gateway authorization required', 403)
            try:
                nonce = forest_bridge.verify_request(key, self.command, path, raw, auth[0])
                self.server.replays.accept(nonce)
            except ValueError:
                raise Fault(403, 'gateway authorization required') from None
            self.reply_auth = (key, nonce)
            if path == BRIDGE_READY:
                require(not write, 'method not allowed', 405)
                return self.send(200, {'ok': True})
        self.server.last_seen = time.monotonic()
        database = forest_office.DATABASE
        if not write:
            view = forest_office.list_staff if path == forest_office.PEOPLE else forest_office.chat_history
            return self.send(200, view(database))
        try:
            body = json.loads(raw.decode('utf-8'))
        except (ValueError, RecursionError):
            raise Fault(400, 'invalid JSON') from None
        require(isinstance(body, dict), 'object required', 400)
        if path == forest_office.PEOPLE:
            return self.send(200, forest_office.save_staff(database, body))
        status, data = forest_office.post_chat(database, body, model_answer)
        return self.send(status, data)

    def read_json_bytes(self):
        sizes = self.headers.get_all('Content-Length', [])
        require(self.headers.get_all('Content-Type') == ['application/json'] and 'Transfer-Encoding' not in self.headers,
                'JSON required', 415)
        require(len(sizes) == 1 and re.fullmatch('[0-9]{1,5}', sizes[0]) and 0 < int(sizes[0]) <= 16384,
                'invalid body length', 413)
        self.connection.settimeout(8)
        raw = self.rfile.read(int(sizes[0]))
        require(len(raw) == int(sizes[0]), 'incomplete JSON', 400)
        return raw

    def require_token(self, name, expected):
        values = self.headers.get_all(name, [])
        require(len(values) == 1 and values[0].isascii() and hmac.compare_digest(values[0].encode(), expected),
                'owner authorization required', 403)

    def run_request(self, write):
        try:
            self.check_local_request()
            if self.path in OWNER_API or self.path in (forest_office.SESSION, BRIDGE_READY):
                try:
                    return self.private_request(write)
                except Fault as error:
                    return self.send(error.status, {'error': str(error)})
            if write:
                return self.send(405, {'error': 'read only'})
            path = self.path
            if path == '/api/village/project-orders':
                self.server.last_seen = time.monotonic()
                orders = (board_orders(TELEGRAM_DATABASE, required=self.server.board_origin)
                          if self.server.database is None and self.server.operating_database is None else [])
                return self.send(200, {'orders': orders})
            if path == '/api/village/operating-case-a':
                self.server.last_seen = time.monotonic()
                return self.send(200, self.server.read_operating())
            if path == '/api/village/case-a':
                self.server.last_seen = time.monotonic()
                record = (self.server.read_operating()['record'] if self.server.database is None
                          else snapshot(self.server.database))
                return self.send(200, {'record': record})
            if path == '/api/village/build':
                return self.send(200, self.server.build_id)
            name = 'index.html' if path == '/' else path.removeprefix('/')
            if name not in self.server.files:
                return self.send(404, {'error': 'not found'})
            self.server.last_seen = time.monotonic()
            mime = mimetypes.guess_type(name)[0] or 'application/octet-stream'
            if name.endswith('.js'):
                mime = 'text/javascript'
            return self.send(200, self.server.files[name], mime)
        except Fault as error:
            self.send(error.status if error.status in (403,404) else 503, {'error': 'internal record unavailable'})
        except (ValueError, KeyError, TypeError, AttributeError):
            self.send(503, {'error': 'internal record unavailable'})
        except (sqlite3.Error, OSError) as error:
            if not isinstance(error, (ConnectionError, BrokenPipeError)):
                self.send(503, {'error': 'internal record unavailable'})


class BoardOriginHandler(VillageHandler):
    protocol_version = 'HTTP/1.1'
    timeout = 8

    def send(self, status, body, mime='application/json; charset=utf-8'):
        raw = body if isinstance(body, bytes) else json.dumps(body, ensure_ascii=False).encode('utf-8')
        headers = []
        if self.reply_auth:
            headers.append(('X-Scout-Reply', forest_bridge.sign_reply(*self.reply_auth, status, raw)))
        if self.path != BRIDGE_READY or status != 200:
            self.close_connection = True
            headers.append(('Connection', 'close'))
        super().send(status, raw, mime, headers=headers)

    def check_local_request(self):
        self.reply_auth = None
        super().check_local_request()
        require(self.client_address[0] == '127.0.0.1'
                and self.headers.get_all('Host') == [f'127.0.0.1:{self.server.server_port}']
                and 'Origin' not in self.headers and 'Sec-Fetch-Site' not in self.headers,
                'local gateway required', 403)
        require(self.path in BOARD_API or self.path in OWNER_API or self.path == BRIDGE_READY, 'unknown board route', 404)


def packaged_files(release=None, *, operating=True, forest_only=False):
    if release is None:
        files = runpy.run_path(str(DESIGN / 'build.py'))['build_files']()
    else:
        release = release.resolve()
        if release.parent != DESIGN.parent / 'design-release' or not release.match('city-hq-*.zip'):
            raise ValueError('expected a local village release')
        with ZipFile(release) as archive:
            files = {name: archive.read(name) for name in archive.namelist()
                     if not forest_only or name == 'forest.html' or FOREST_ASSET.fullmatch(name)}
    if forest_only:
        files = {k:v for k,v in files.items() if k == 'forest.html' or FOREST_ASSET.fullmatch(k)}
        files['index.html'] = files['forest.html']
    for entry in ('index.html', 'forest.html'):
        if entry in files:
            extra = b'data-operating-case-a data-office-telegram ' if operating else b''
            files[entry] = files[entry].replace(b'<html ', b'<html data-internal-case-a ' + extra, 1)
    return files


def build_id(files):
    entry = files['index.html']
    if 'forest.html' in files:
        entry += b'\0' + files['forest.html']
    return hashlib.sha256(entry).hexdigest()


class VillageServer(ThreadingHTTPServer):
    allow_reuse_address = False

    def server_bind(self):
        if os.name == 'nt':
            self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        super().server_bind()

    def __init__(self, files, database=None, port=0, *, operating_database=None, board_origin=False, desktop_owner=False):
        self.files = files
        self.board_origin = board_origin
        if board_origin:
            self.replays = forest_bridge.ReplayGuard()
        self.desktop_owner = desktop_owner
        if desktop_owner:
            self.launch = secrets.token_urlsafe(32)
            self.csrf = secrets.token_urlsafe(32)
        self.build_id = None if board_origin else build_id(files)
        self.database = database
        self.operating_database = operating_database
        self.last_seen = time.monotonic()
        super().__init__(('127.0.0.1', port), BoardOriginHandler if board_origin else VillageHandler)

    def read_operating(self):
        if self.operating_database is None:
            return telegram_snapshot(TELEGRAM_DATABASE, required=self.board_origin)
        # Explicit archived ledger viewer. The desktop entry opens only the new office.
        from operating_case_board import operating_snapshot
        return operating_snapshot(self.operating_database)


def open_window(port, files):
    candidates = [Path(os.environ[key]) / 'Google/Chrome/Application/chrome.exe'
                  for key in ('ProgramFiles', 'ProgramFiles(x86)', 'LOCALAPPDATA') if key in os.environ]
    chrome = next(path for path in candidates if path.is_file())
    home = 'forest.html' if 'forest.html' in files else '#crew'
    subprocess.Popen([str(chrome), f'--app=http://127.0.0.1:{port}/{home}'])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--release', type=Path, help='검증한 로컬 마을 빌드 ZIP')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--desktop-host', action='store_true', help='Windows 앱 전용 읽기 서버')
    mode.add_argument('--board-origin', action='store_true', help='게이트웨이 전용 로컬 원장 조회 서버')
    args = parser.parse_args()
    if args.board_origin:
        with VillageServer({}, port=BOARD_ORIGIN_PORT, board_origin=True) as server:
            server.serve_forever()
        return
    files = packaged_files(args.release, forest_only=True)
    if args.desktop_host:
        if 'forest.html' not in files:
            raise ValueError('지휘소 첫 화면이 없는 빌드입니다.')
        try:
            server = VillageServer(files, port=PORT, desktop_owner=True)
        except OSError:
            server = VillageServer(files, desktop_owner=True)
        with server:
            # The window owns the write end. EOF also cleans up after a window crash.
            def wait_for_window():
                sys.stdin.buffer.read(1)
                server.shutdown()
            threading.Thread(target=wait_for_window, daemon=True).start()
            print(f'http://127.0.0.1:{server.server_port}/forest.html#launch={server.launch}', flush=True)
            server.serve_forever()
        return
    try:
        server = VillageServer(files, port=PORT)
    except OSError:
        # Never open a different local application's window on a busy port.
        connection = http.client.HTTPConnection('127.0.0.1', PORT, timeout=1)
        try:
            connection.request('GET', '/api/village/build')
            response = connection.getresponse()
            expected = json.dumps(build_id(files)).encode()
            if response.status == 200 and response.read(256) == expected:
                return open_window(PORT, files)
        except (OSError, http.client.HTTPException):
            pass
        finally:
            connection.close()
        server = VillageServer(files)
    with server:
        open_window(server.server_port, files)
        server.timeout = 5
        while time.monotonic() - server.last_seen < 600:
            server.handle_request()


if __name__ == '__main__':
    main()
