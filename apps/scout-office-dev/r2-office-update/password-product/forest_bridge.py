"""Authenticate a fixed loopback request and its exact response without transmitting the key."""
import hashlib
import hmac
from pathlib import Path
import re
import secrets
import threading
import time

KEY_FILE = Path(r'C:\ProgramData\ScoutOfficeR2\ForestBridge\bridge.key')
AUTH = re.compile(r'v1\.([0-9]{10})\.([0-9a-f]{32})\.([0-9a-f]{64})')


def load_key(path=None):
    with (path or KEY_FILE).open('rb') as file:
        key = file.read(129)
    if not re.fullmatch(b'[A-Za-z0-9_-]{43}', key):
        raise ValueError('bridge unavailable')
    return key


def mac(key, *fields):
    return hmac.new(key, '\n'.join(fields).encode('ascii'), hashlib.sha256).hexdigest()


def sign_request(key, method, path, body):
    timestamp, nonce = str(int(time.time())), secrets.token_hex(16)
    signature = mac(key, method, path, timestamp, nonce, hashlib.sha256(body).hexdigest())
    return '.'.join(('v1',timestamp,nonce,signature)), nonce


def verify_request(key, method, path, raw_body, header):
    match = AUTH.fullmatch(header or '')
    if not match:
        raise ValueError('invalid bridge authentication')
    timestamp, nonce, received = match.groups()
    expected = mac(key, method, path, timestamp, nonce, hashlib.sha256(raw_body).hexdigest())
    if abs(int(time.time())-int(timestamp)) > 30 or not hmac.compare_digest(expected, received):
        raise ValueError('invalid bridge authentication')
    return nonce


class ReplayGuard:
    def __init__(self):
        self.seen = {}
        self.lock = threading.Lock()

    def accept(self, nonce):
        with self.lock:
            now = time.monotonic()
            self.seen = {k:until for k,until in self.seen.items() if until >= now}
            if nonce in self.seen or len(self.seen) >= 4096:
                raise ValueError('replayed or saturated bridge')
            self.seen[nonce] = now + 65


def sign_reply(key, nonce, status, body):
    return mac(key,nonce,str(status),hashlib.sha256(body).hexdigest())
