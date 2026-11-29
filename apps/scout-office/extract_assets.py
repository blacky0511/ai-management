"""One-time extract of approved embedded art/font, not operational content."""
import base64
import hashlib
import json
import re
from pathlib import Path

ROOT=Path(__file__).resolve().parent
source=ROOT.parents[1]/'reports'/'작전실-검토-20261124'/'village-idle.html'
html=source.read_text(encoding='utf-8')
assets=ROOT/'static'/'assets'
assets.mkdir(parents=True,exist_ok=True)
patterns={
    'paper.ttf':r'data:font/ttf;base64,([A-Za-z0-9+/=]+)',
    'village.png':r'id="asset-wall" src="data:image/[^;]+;base64,([A-Za-z0-9+/=]+)',
    'elvin.png':r'\.idleKey-p0\{background-image:url\(data:image/[^;]+;base64,([A-Za-z0-9+/=]+)',
}
manifest=[]
for name,pattern in patterns.items():
    match=re.search(pattern,html)
    if not match:
        raise RuntimeError('approved embedded asset missing: '+name)
    raw=base64.b64decode(match[1],validate=True)
    dest=assets/name
    if dest.exists():
        if dest.read_bytes()!=raw:
            raise RuntimeError('refuse overwriting changed asset')
    else:
        dest.write_bytes(raw)
    manifest.append({'file':name,'sha256':hashlib.sha256(raw).hexdigest(),'bytes':len(raw)})
print(json.dumps(manifest,ensure_ascii=False))
