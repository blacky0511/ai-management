"""Serve only the read-only plaza to the PC owner's Tailscale identity."""
import argparse
import json
import os
import re
import subprocess
import threading
from pathlib import Path

from engine import require
from village_reader import BOARD_API, FOREST_ASSET, VillageHandler, VillageServer, packaged_files

PORT = 8443


class FoldHandler(VillageHandler):
    def check_local_request(self):
        authority = self.server.authority
        require(self.client_address[0] == '127.0.0.1' and
                self.headers.get_all('Tailscale-User-Login') == [self.server.owner],
                'owner tailnet identity required', 403)
        require(self.headers.get_all('Host') in ([authority], [f'127.0.0.1:{self.server.server_port}'])
                and self.headers.get('Origin') in (None, 'https://' + authority)
                and self.headers.get('Sec-Fetch-Site') != 'cross-site'
                and not any(k in self.headers for k in ('X-User','X-Role','X-Principal')),
                'wrong request origin', 403)
        if self.path == '/':
            self.path = '/forest.html'
        require(self.path in BOARD_API or self.path.removeprefix('/') in self.server.files, 'board only', 404)


def fold_server(files, owner, name):
    require(owner and re.fullmatch(r'[a-z0-9.-]+\.ts\.net', name), 'Tailscale owner and DNS name required')
    page = files['forest.html']
    # Preserve element IDs used by the plaza, while removing navigation off the board.
    page = re.sub(rb'<a\b([^>]*?)\s+href="[^"]*"([^>]*)>', rb'<a\1 hidden\2>', page)
    allowed = {key:value for key,value in files.items()
               if FOREST_ASSET.fullmatch(key)}
    server = VillageServer({**allowed, 'forest.html':page, 'index.html':page})
    del server.files['index.html']  # Only the forest entry and its assets are published.
    server.owner,server.authority = owner, f'{name}:{PORT}'
    server.RequestHandlerClass = FoldHandler
    return server


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--release',type=Path)
    args = parser.parse_args()
    cli = Path(os.environ['ProgramFiles'])/'Tailscale/tailscale.exe'
    if not cli.is_file():
        raise SystemExit('이 PC에서 Tailscale 설치와 로그인을 먼저 완료해 주세요.')
    def config(*parts):
        result = subprocess.run([str(cli),*parts,'--json'],capture_output=True,timeout=15)
        return json.loads(result.stdout or b'{}')
    status = config('status')
    if status.get('BackendState') == 'NeedsLogin':
        subprocess.run([str(cli),'up'],check=True)
        status = config('status')
    if status.get('BackendState') != 'Running':
        raise SystemExit('PC에서 Tailscale에 로그인한 후 다시 실행하세요.')
    me = status['Self']
    owner = status.get('User',{}).get(str(me['UserID']),{}).get('LoginName')
    name = me['DNSName'].rstrip('.')
    # Never replace an existing Serve/Funnel endpoint, including a foreground session.
    result = subprocess.run([str(cli),'serve','status','--json'],check=True,capture_output=True,timeout=15)
    previous = json.loads(result.stdout or b'{}') or {}
    def occupied(c):
        return (str(PORT) in (c.get('TCP') or {}) or
                any(k.endswith(f':{PORT}') for k in (c.get('Web') or {})) or
                any(k.endswith(f':{PORT}') and v for k,v in (c.get('AllowFunnel') or {}).items()) or
                any(occupied(v) for v in (c.get('Foreground') or {}).values()))
    require(not occupied(previous), '이 Tailscale 포트는 다른 서비스가 사용 중입니다.')
    with fold_server(packaged_files(args.release),owner,name) as server:
        thread = threading.Thread(target=server.serve_forever,daemon=True)
        thread.start()
        try:
            subprocess.run([str(cli),'serve',f'--https={PORT}',f'http://127.0.0.1:{server.server_port}'],check=True)
        finally:
            server.shutdown()
            thread.join()


if __name__ == '__main__':
    main()
