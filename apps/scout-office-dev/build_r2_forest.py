"""Make an exact update from the deployed FF03 forest to the approved PC release."""
import argparse
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

from r2_forest import ASSET


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
BASELINE = (REPO / 'reports/작전실-검토-20261124/work/FOLD-UI-20261124-01/mobile-direct-71843859/'
            'install-staging-81274308/payload/release-8E5AE1A0')
PREVIOUS = HERE / 'r2-forest-update'
BASE_HASH = 'FF03A84310EF1A5CB828F04C4DAE181C1C2672A8BF87115A20E302E2BA3132A3'
MANIFEST = 'password-product.sha256.json'
# Set only to the reviewed, immutable ZIP. Build/test callers may explicitly select another pinned fixture.
RELEASE = REPO / 'codex-design-handoff/design-release/city-hq-9149caa2b591.zip'
ZIP_HASH = 'FE644971E4F248EF335553485D0B222B669271517180C14514586084FBD95328'


def sha(data):
    return hashlib.sha256(data).hexdigest().upper()


def once(data, before, after):
    if data.count(before) != 1:
        raise ValueError('unexpected release contents: ' + before[:48].decode())
    return data.replace(before, after, 1)


def previous_files():
    raw = (PREVIOUS / MANIFEST).read_bytes()
    if sha(raw) != BASE_HASH:
        raise ValueError('deployed manifest mismatch')
    base = json.loads(raw)
    files = {}
    for name, expected in base.items():
        path = PREVIOUS / 'password-product' / name
        if not path.is_file():
            path = BASELINE / 'password-product' / name
        value = path.read_bytes()
        if sha(value) != expected:
            raise ValueError('previous product differs: '+name)
        files[name] = value
    return files


def build(output, release=None, zip_hash=None):
    release, zip_hash = release or RELEASE, zip_hash or ZIP_HASH
    if not release or sha(release.read_bytes()) != zip_hash:
        raise ValueError('approved UI archive SHA-256 required')
    old = previous_files()
    files = {k:v for k,v in old.items() if not k.startswith('forest/')}
    gateway = once(old['office_gateway.py'], b"mount_forest(app, ROOT / 'forest', host, origin, authenticated)",
                   b"mount_forest(app, ROOT / 'forest', host, origin, lambda:auth(identity()))")
    files['office_gateway.py'] = once(gateway, b"sessions[digest]={'sub':", b"sessions[digest]={'csrf':secrets.token_urlsafe(32),'sub':")
    files['forest_bridge.py'] = (HERE / 'forest_bridge.py').read_bytes()
    files['r2_forest.py'] = (HERE / 'r2_forest.py').read_bytes()
    files['forest/forest-session.js'] = (HERE / 'r2_forest_session.js').read_bytes()
    with ZipFile(release) as archive:
        html = archive.read('forest.html')
        html = once(html, b'<html ', b'<html data-internal-case-a data-operating-case-a data-office-telegram ')
        html = once(html, b'<body>', b'<body hidden>')
        html = once(html, b'</head>', b'<script src="/forest-session.js" defer></script>\n</head>')
        html = once(html, b'<span id="account-controls"></span>',
                    '<span id="account-controls"><button type="button" id="forest-logout">로그아웃</button></span>'.encode())
        for name in sorted(archive.namelist()):
            if not ASSET.fullmatch(name):
                continue
            data = archive.read(name)
            if name.endswith(('.css','.js')):
                if name.endswith('.css'):
                    data += b'\nbody[hidden]{display:none!important}\n'
                else:
                    # The shared, read-only board poller also needs the owner session on HTTPS.
                    data = data.replace(b"credentials:'omit'", b"credentials:'same-origin'")
                fingerprint = f'forest-{sha(data)[:12].lower()}{Path(name).suffix}'
                html = once(html, name.encode(), fingerprint.encode())
                name = fingerprint
            files['forest/' + name] = data
        files['forest/forest.html'] = html
    objects = {}
    delta = {}
    for name in sorted(old.keys() | files.keys()):
        if old.get(name) == files.get(name):
            continue
        key = 'password-product/' + name
        if name in files:
            objects[key] = files[name]
        delta[key] = {'old':sha(old[name]) if name in old else None, 'new':sha(files[name]) if name in files else None}
    objects[MANIFEST] = json.dumps({k:sha(v) for k,v in files.items()}, sort_keys=True, indent=2).encode('ascii')+b'\n'
    new_hash = sha(objects[MANIFEST])
    delta[MANIFEST] = {'old':BASE_HASH,'new':new_hash}
    report = {'baseManifestSha256':BASE_HASH,'newManifestSha256':new_hash,'files':delta}
    objects['update.json'] = json.dumps(report, sort_keys=True, indent=2).encode('ascii')+b'\n'
    output.mkdir(parents=True, exist_ok=False)
    for name, data in objects.items():
        path = output / name
        path.parent.mkdir(parents=True,exist_ok=True)
        path.write_bytes(data)
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--release', type=Path)
    parser.add_argument('--zip-sha256')
    args = parser.parse_args()
    print(build(args.output, args.release, args.zip_sha256)['newManifestSha256'])

