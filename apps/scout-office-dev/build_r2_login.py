"""Build the photograph-only login delta from the deployed 506F office product."""
import argparse
from base64 import b64encode
import json
from pathlib import Path

from build_r2_forest import HERE, MANIFEST, once, previous_files, sha

INSTALLED = HERE / 'r2-office-update'
BASE = '506FE65A88713873DF7E3FD083441EF8221958E4562FD3453930B0C63913B1F0'
ASSETS = HERE / 'r2-login'
PHOTO = '454C69C94B9C0D00294C5361B1779B98B35134D9081C0DD492E4BFDFDE3DE6F9'
# Source PNG 2160 x 930, SHA-256 9224A32AFE1B2CFB505D2ED0F3DE30737D08D91355D882C399224EACEF107F83.
# WebP 1440 x 620, full frame. No crop or creative edits.


def installed_files():
    raw = (INSTALLED / MANIFEST).read_bytes()
    if sha(raw) != BASE:
        raise ValueError('installed release manifest mismatch')
    old = previous_files()
    result = {}
    for k, digest in json.loads(raw).items():
        overlay = INSTALLED / 'password-product' / k
        data = overlay.read_bytes() if overlay.is_file() else old[k]
        if sha(data) != digest:
            raise ValueError('installed file mismatch: ' + k)
        result[k] = data
    return result


def changed_files(files):
    photo = (ASSETS / 'login-salute.webp').read_bytes()
    if sha(photo) != PHOTO:
        raise ValueError('login photo hash mismatch')
    image = (b'<img class="login-banner" width="1440" height="620" fetchpriority="high" src="data:image/webp;base64,'
             + b64encode(photo) + '" alt="조사병단 대원들이 나란히 서서 경례하는 모습">'.encode())
    markup = once(files['pwa/admin-login.html'], b'<div class="brand">', image + b'<div class="login-fields"><div class="brand">')
    markup = once(markup, b'</form></main>', b'</form></div></main>')
    return {'pwa/admin-login.html': markup,
            'pwa/admin-login.css': files['pwa/admin-login.css'].rstrip() + b'\n' + (ASSETS / 'banner.css').read_bytes()}


def build(output):
    files = installed_files()
    manifest = {k:sha(v) for k,v in files.items()}
    writes = {}
    delta = {}
    for k,value in changed_files(files).items():
        path = 'password-product/'+k
        delta[path] = {'old':manifest[k], 'new':sha(value)}
        manifest[k] = sha(value)
        writes[path] = value
    writes[MANIFEST] = json.dumps(manifest,sort_keys=True,indent=2).encode('ascii')+b'\n'
    pin = sha(writes[MANIFEST])
    delta[MANIFEST] = {'old':BASE,'new':pin}
    writes['update.json'] = json.dumps({'baseManifestSha256':BASE,'newManifestSha256':pin,'files':delta},
                                       sort_keys=True,indent=2).encode('ascii')+b'\n'
    output.mkdir(parents=True,exist_ok=False)
    for path,data in writes.items():
        dst=output/path
        dst.parent.mkdir(parents=True,exist_ok=True)
        dst.write_bytes(data)
    return pin


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--output',type=Path,required=True)
    print(build(parser.parse_args().output))
