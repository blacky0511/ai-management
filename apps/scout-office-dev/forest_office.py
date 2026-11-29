"""The owner's local staff preferences and web-only Elvin conversation."""
import json
import re
import sqlite3
import threading
import time
from contextlib import closing
from uuid import UUID

from engine import ROOT, require
from project_orders import OWNERS


DATABASE = ROOT / 'data' / 'forest-office.sqlite3'
MODEL_CATALOG = json.loads((ROOT / 'office_models.json').read_bytes())
MODELS = {m['id']: m for m in MODEL_CATALOG}
DEFAULT_MODEL = MODEL_CATALOG[0]['id']
DEFAULT_EFFORT = MODELS[DEFAULT_MODEL]['defaultEffort']
AVATARS = {
    'erwin': {'path':'avatars/erwin.png','alt':'엘빈 스미스'}, 'team-3': {'path':'avatars/team-3.png','alt':'한지 조에 · 팀장 3'},
    'jean': {'path':'avatars/jean.png','alt':'장 키르슈타인'}, 'mikasa': {'path':'avatars/mikasa.png','alt':'미카사 아커만'},
    'eren': {'path':'avatars/eren.png','alt':'에렌 예거'}, 'petra': {'path':'avatars/petra.png','alt':'페트라 랄'},
    'oluo': {'path':'avatars/oluo.png','alt':'오르오 보자드'}, 'connie': {'path':'avatars/connie.png','alt':'코니 스프링거'},
    'eld': {'path':'avatars/eld.png','alt':'엘드 진'}, 'historia': {'path':'avatars/historia.png','alt':'히스토리아 레이스'},
    'miche': {'path':'avatars/miche.png','alt':'미케 자카리아스'}, 'sasha': {'path':'avatars/sasha.png','alt':'사샤 브라우스'},
    'moblit': {'path':'avatars/moblit.png','alt':'모블릿 베르너'}, 'armin': {'path':'avatars/armin.png','alt':'아르민 알레르토'},
}
EFFORTS = {'low':'간단','medium':'표준','high':'높음','xhigh':'매우 높음','max':'최대'}
STAFF = ('erwin', 'team-3', *OWNERS.values())
SESSION = '/api/village/session'
PEOPLE = '/api/village/staff'
CHAT = '/api/village/elvin-chat'
PENDING_SECONDS = 300  # The runner enforces a 240-second deadline.


def read_db(path):
    db = sqlite3.connect(path.resolve().as_uri() + '?mode=ro', uri=True)
    db.row_factory = sqlite3.Row
    return db


def write_db(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    db = sqlite3.connect(path)
    db.row_factory = sqlite3.Row
    try:
        db.execute('BEGIN IMMEDIATE')
        db.execute('''CREATE TABLE IF NOT EXISTS preferences(
            id TEXT PRIMARY KEY, instructions TEXT NOT NULL, model TEXT NOT NULL,
            reasoningEffort TEXT NOT NULL DEFAULT 'max', revision INTEGER NOT NULL)''')
        columns = {row[1] for row in db.execute('PRAGMA table_info(preferences)')}
        if 'reasoningEffort' not in columns:
            db.execute("ALTER TABLE preferences ADD COLUMN reasoningEffort TEXT NOT NULL DEFAULT 'max'")
        db.execute('''CREATE TABLE IF NOT EXISTS chat(
            id TEXT PRIMARY KEY, text TEXT NOT NULL, answer TEXT, status TEXT NOT NULL, createdAt REAL NOT NULL)''')
        # A rejected first operation must still leave a readable empty ledger.
        db.commit()
        db.execute('BEGIN IMMEDIATE')
        return db
    except BaseException:
        db.close()
        raise


def profile(actor, db=None):
    require(actor in STAFF, '등록되지 않은 직원입니다.', 400)
    row = db.execute('SELECT * FROM preferences WHERE id=?', (actor,)).fetchone() if db is not None else None
    data = dict(row) if row else {'id':actor,'instructions':'','model':DEFAULT_MODEL,'reasoningEffort':DEFAULT_EFFORT,'revision':0}
    model = data.get('model') if data.get('model') in MODELS else DEFAULT_MODEL
    effort = data.get('reasoningEffort') or MODELS[model]['defaultEffort']
    if effort not in MODELS[model]['efforts']:
        effort = MODELS[model]['defaultEffort']
    avatar = AVATARS.get(actor, {'path':'avatars/erwin.png','alt':actor})
    return {'id':actor,'instructions':data.get('instructions',''),'model':model,'reasoningEffort':effort,
            'revision':int(data.get('revision',0)),'avatar':avatar['path'],'avatarAlt':avatar['alt'],
            'modelProvider':MODELS[model]['provider'],'modelStatus':MODELS[model]['status']}


def runtime_profile(actor, path):
    if not path.exists():
        return profile(actor)
    with closing(read_db(path)) as db:
        return profile(actor, db)


def list_staff(path):
    if path.exists():
        with closing(read_db(path)) as db:
            db.execute('BEGIN')
            staff = [profile(actor, db) for actor in STAFF]
    else:
        staff = [profile(actor) for actor in STAFF]
    return dict(staff=staff, models=[{'id':m['id'],'name':m['name'],'provider':m['provider'],'status':m['status'],'efforts':m['efforts'],'defaultEffort':m['defaultEffort']} for m in MODEL_CATALOG], effortOptions=[{'id':k,'name':v} for k,v in EFFORTS.items()])


def valid_text(value, limit):
    return (isinstance(value, str) and len(value) <= limit and
            not re.search(r'[\x00-\x08\x0b\x0c\x0e-\x1f\x7f\ud800-\udfff]', value))


def save_staff(path, body):
    # Preserve old local callers while assigning the catalog default when effort was not sent.
    if set(body) == {'id','instructions','model','revision'} and body.get('model') in MODELS:
        body = dict(body, reasoningEffort=MODELS[body['model']]['defaultEffort'])
    require(set(body) == {'id','instructions','model','reasoningEffort','revision'} and body['id'] in STAFF and
            valid_text(body['instructions'],2000) and body['model'] in MODELS and
            body['reasoningEffort'] in MODELS[body['model']]['efforts'] and
            type(body['revision']) is int and body['revision'] >= 0, '직원 설정을 확인해 주세요.', 400)
    with closing(write_db(path)) as db, db:
        current = profile(body['id'], db)
        require(body['revision'] == current['revision'], '다른 창에서 직원 설정을 변경했습니다.', 409)
        db.execute('''INSERT INTO preferences (id,instructions,model,reasoningEffort,revision) VALUES (?,?,?,?,?)
            ON CONFLICT(id) DO UPDATE SET instructions=excluded.instructions, model=excluded.model,
            reasoningEffort=excluded.reasoningEffort, revision=excluded.revision''',
                   (body['id'],body['instructions'],body['model'],body['reasoningEffort'],current['revision']+1))
        return dict(staff=profile(body['id'], db))


def visible_turn(row):
    turn = dict(row)
    if turn['status'] == 'pending' and turn['createdAt'] < time.time() - PENDING_SECONDS:
        turn['status'] = 'failed'
    return turn


def chat_history(path):
    if not path.exists():
        return {'turns': []}
    with closing(read_db(path)) as db:
        rows = db.execute('SELECT * FROM chat ORDER BY rowid DESC LIMIT 50')
        return {'turns': [visible_turn(row) for row in rows][::-1]}


def reply(path, turn_id, ask, payload, settings):
    status, answer = 'failed', None
    try:
        result = ask('elvin-web-chat', payload, settings=settings)
        if isinstance(result, dict) and set(result) == {'answer'} and valid_text(result['answer'], 4000) and result['answer'].strip():
            status, answer = 'answered', result['answer']
    except Exception:
        pass  # Provider diagnostics, prompts, and credentials must stay out of history.
    with closing(write_db(path)) as db, db:
        db.execute("UPDATE chat SET status=?, answer=? WHERE id=? AND status='pending'",
                   (status, answer, turn_id))


def post_chat(path, body, ask):
    require(set(body) == {'id', 'text'} and isinstance(body['id'], str)
            and re.fullmatch('[0-9a-f-]{36}', body['id']) and valid_text(body['text'], 2000)
            and body['text'].strip(), '메시지와 요청 번호를 확인해 주세요.', 400)
    try:
        parsed = UUID(body['id'])
    except ValueError:
        parsed = None
    require(parsed and parsed.version == 4 and str(parsed) == body['id'], '요청 번호 형식 오류', 400)
    with closing(write_db(path)) as db, db:
        prior = db.execute('SELECT * FROM chat WHERE id=?', (body['id'],)).fetchone()
        if prior:
            require(prior['text'] == body['text'], '이 요청 번호를 이미 사용했습니다.', 409)
            turn = visible_turn(prior)
            return (202 if turn['status'] == 'pending' else 200), dict(turn=turn)
        now = time.time()
        db.execute("UPDATE chat SET status='failed' WHERE status='pending' AND createdAt<?", (now-PENDING_SECONDS,))
        require(not db.execute("SELECT 1 FROM chat WHERE status='pending' LIMIT 1").fetchone(),
                '이전 메시지 응답을 기다려 주세요.', 409)
        # Only the web conversation supplies context. Telegram and project dispatch are separate.
        history = [dict(row) for row in db.execute(
            "SELECT text, answer FROM chat WHERE status='answered' ORDER BY rowid DESC LIMIT 6")][::-1]
        settings = profile('erwin', db)
        db.execute("INSERT INTO chat VALUES (?, ?, NULL, 'pending', ?)", (body['id'], body['text'], now))
    task = threading.Thread(target=reply, args=(path, body['id'], ask, dict(text=body['text'], history=history), settings),
                            daemon=False)
    try:
        task.start()
    except RuntimeError:
        with closing(write_db(path)) as db, db:
            db.execute("UPDATE chat SET status='failed' WHERE id=?", (body['id'],))
        raise
    return 202, dict(turn=dict(**body, answer=None, status='pending', createdAt=now))
