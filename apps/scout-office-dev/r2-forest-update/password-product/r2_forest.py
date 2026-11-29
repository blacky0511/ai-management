"""Add the PC forest view to the existing single-owner R2 gateway."""
from http.client import HTTPException
import re

from flask import Response, jsonify, redirect, request


CASE = '/api/village/operating-case-a'
ORDERS = '/api/village/project-orders'
ASSET = re.compile(r'forest-[0-9a-f]{12}\.(?:css|js|png)|assets/paper-(?:bold|regular)\.woff2')
MIME = {'html': 'text/html', 'css': 'text/css', 'js': 'text/javascript',
        'png': 'image/png', 'woff2': 'font/woff2'}
RETRY = '''<!doctype html><html lang="ko"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>로그아웃 다시 시도</title>
<main><h1>로그아웃을 확인하지 못했습니다</h1><p role="status">연결을 확인하고 다시 시도해 주세요.</p>
<button id="forest-logout">로그아웃 다시 시도</button></main><script src="/forest-session.js" defer></script></html>'''


def mount_forest(app, directory, host, origin, authenticated):
    # The supervisor checks the entire protected product against its manifest before boot.
    from office_gateway import LocalBoard, Stop
    reader = LocalBoard(17886)
    files = {p.relative_to(directory).as_posix(): p for p in directory.rglob('*') if p.is_file()}
    if 'forest.html' not in files or 'forest-session.js' not in files or any(
            name not in ('forest.html', 'forest-session.js') and not ASSET.fullmatch(name) for name in files):
        raise ValueError('invalid forest release')

    def forest_read():
        if (request.host != host or request.query_string or
                request.headers.get('Origin') not in (None, origin) or
                request.headers.get('Sec-Fetch-Site') in ('same-site', 'cross-site')):
            raise Stop(403)
        if not authenticated():
            if request.path in ('/forest.html', '/forest-signout'):
                return redirect('/login', 303)
            raise Stop(401)
        if request.path == '/forest-signout':
            return Response(RETRY, mimetype='text/html')
        if request.path in (CASE, ORDERS):
            try:
                # Never forward request headers, cookies, query strings, or arbitrary paths.
                data = reader._read('GET', request.path)
            except (HTTPException, RecursionError, Stop):
                raise Stop(503) from None
            if request.path == CASE:
                if (set(data) != {'source', 'record'} or data['source'] != 'operating' or
                        data['record'] is not None and not isinstance(data['record'], dict)):
                    raise Stop(503)
            elif set(data) != {'orders'} or not isinstance(data['orders'], list):
                raise Stop(503)
            return jsonify(data)
        asset = files[request.path[1:]]
        return Response(asset.read_bytes(), mimetype=MIME[asset.suffix[1:]])

    for path in (CASE, ORDERS, '/forest-signout', *('/' + name for name in files)):
        app.add_url_rule(path, 'forest_read', forest_read, methods=['GET'])

    @app.after_request
    def forest_home(response):
        if request.path == '/login' and response.mimetype == 'text/html':
            # Keep the real Origin on same-origin form POSTs, including retries after a typo.
            # Browsers otherwise send Origin: null for navigation from a no-referrer page.
            response.headers['Referrer-Policy'] = 'same-origin'
        # Keep the old /office bookmark and all existing login/session checks.
        if (response.status_code == 303 and (
                request.path == '/login' and response.location == '/office' or
                request.path == '/' and response.location == '/login' and authenticated())):
            response.location = '/forest.html'
        return response
