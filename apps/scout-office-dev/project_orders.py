"""Project orders received in the paired Elvin private chat."""
import json
import re
import sqlite3
from contextlib import closing

from engine import ROOT, digest, require

# Project IDs in catalog.json and the corresponding plaza crew owners.
OWNERS = {
    'selfpost-py': 'jean', 'portfolio-selfmarketing-lab': 'mikasa',
    'coupang-partners-v-2': 'eren', 'adspower-global': 'petra',
    'adspower-packet': 'oluo', 'reward-offerwall': 'connie',
    'portfolio-place-traffic': 'eld', 'naver-autocomplete': 'historia',
    'coupang-traffic': 'miche', 'naver-shopping': 'sasha',
    'naver-website': 'moblit', 'antidetect-browser': 'armin',
}
PROJECTS = {p['id']: p['name'] for p in json.loads((ROOT / 'catalog.json').read_text(encoding='utf-8'))
            if p['id'] in OWNERS}
ALIASES = {'셀프마케팅': 'portfolio-selfmarketing-lab', '플레이스': 'portfolio-place-traffic',
           '쿠팡파트너스': 'coupang-partners-v-2', '안티디텍트': 'antidetect-browser'}
NAMES = {**{k: k for k in PROJECTS}, **{v: k for k, v in PROJECTS.items()}, **ALIASES}
SCHEMA = """CREATE TABLE IF NOT EXISTS project_orders(
    origin INTEGER PRIMARY KEY REFERENCES messages(origin), ticket TEXT NOT NULL UNIQUE,
    project TEXT NOT NULL, worker TEXT NOT NULL, request_key TEXT NOT NULL,
    body TEXT, sha TEXT, verdict TEXT, evidence TEXT);
    CREATE INDEX IF NOT EXISTS project_request_key ON project_orders(request_key);"""


def explicit_project(text):
    label, sep, order = re.sub(r'^[ \t]*(?:업무|지시)\s*[:：]\s*', '', text).replace('：', ':').partition(':')
    return NAMES.get(label.strip()) if sep and order.strip() else None


def small_text(value, limit):
    return isinstance(value, str) and bool(value.strip()) and len(value.encode('utf-16-le')) <= 2 * limit


def check_product_title(project, instruction, quote, body, review):
    if (review['verdict'] != 'pass' or project not in ('naver-shopping','coupang-partners-v-2')
            or not re.search(r'상품\s*(?:명|제목)', instruction)):
        return review
    # Verify concrete size/quantity claims in catalog copy against the supplied source.
    specs = re.compile(r'(?<![a-z0-9])(?:[ab][0-9](?![a-z0-9])|\d+(?:\.\d+)?\s*(?:매|리터|kg|ml|mm|cm))', re.I)
    def values(text):
        return {re.sub(r'\s+', '', value).upper() for value in specs.findall(text)}
    missing = values(body) - values(instruction + '\n' + (quote or ''))
    if missing:
        return {'verdict':'reject', 'evidence':'제공한 자료에서 확인할 수 없는 상품 규격·수량: '+', '.join(sorted(missing))[:450]}
    return review


def reviewed_answer(job):
    require(job['worker'] == OWNERS.get(job['project']) and job['verdict'] in ('pass', 'reject')
            and small_text(job['body'], 2400) and digest(job['body']) == job['sha']
            and small_text(job['evidence'], 700), 'invalid reviewed project submission')
    verdict = '검수 통과' if job['verdict'] == 'pass' else '검수 반려'
    return (f"{job['ticket']} · {PROJECTS[job['project']]} · 팀장 3 {verdict}\n"
            f"{job['body']}\n\n검수 근거 · {job['evidence']}")


def run_order(office, row, project, ask, connect):
    require(project in PROJECTS, 'unknown project')
    origin, worker = row['origin'], OWNERS[project]
    key = digest(json.dumps([project, row['text'].strip(), row['parent']], ensure_ascii=False))
    ticket = f'OF-{office.room.bot}-{origin}'
    with connect(office.path) as db:
        db.execute('BEGIN IMMEDIATE')
        # A repeated instruction in the same reply context shortly after the original
        # reuses that order. Transport redelivery is already deduplicated indefinitely.
        prior = db.execute("""SELECT p.ticket FROM project_orders p JOIN messages m USING(origin)
            WHERE p.request_key=? AND abs(m.created-?)<=600 LIMIT 1""", (key,row['created'])).fetchone()
        if prior:
            db.execute("UPDATE messages SET state='duplicate' WHERE origin=?", (origin,))
            return
        db.execute('INSERT INTO project_orders(origin,ticket,project,worker,request_key) VALUES(?,?,?,?,?)',
                   (origin,ticket,project,worker,key))
    payload = dict(ticket=ticket, projectId=project, project=PROJECTS[project], worker=worker, instruction=row['text'],
                   reply_to_text=row['quote'])
    submission = ask('project-worker', payload)
    body = submission.get('body')
    require(small_text(body, 2400), 'invalid project submission')
    sha = digest(body)
    with connect(office.path) as db:
        db.execute('UPDATE project_orders SET body=?,sha=? WHERE origin=?', (body,sha,origin))
    review = ask('project-review', {**payload, 'submission': body, 'sha256': sha})
    require(review.get('verdict') in ('pass', 'reject') and small_text(review.get('evidence'), 700),
            'invalid project review')
    review = check_product_title(project, row['text'], row['quote'], body, review)
    with connect(office.path) as db:
        db.execute('BEGIN IMMEDIATE')
        changed = db.execute("""UPDATE project_orders SET verdict=?,evidence=? WHERE origin=? AND sha=?
                                AND body=? AND verdict IS NULL""",
                             (review['verdict'], review['evidence'], origin, sha, body))
        require(changed.rowcount == 1, 'submission changed before review')
        job = db.execute('SELECT * FROM project_orders WHERE origin=?', (origin,)).fetchone()
        db.execute("UPDATE messages SET answer=?,state='ready' WHERE origin=?", (reviewed_answer(job),origin))


def board_orders(path, fixture=False, *, required=False):
    if not required and not path.exists():
        return []
    with closing(sqlite3.connect(path.as_uri() + '?mode=ro', uri=True)) as db:
        db.row_factory = sqlite3.Row
        db.execute('BEGIN')
        binding = db.execute('SELECT fixture FROM office_bot WHERE singleton=1').fetchone()
        require(binding and binding[0] == int(fixture), 'wrong board source')
        if not required and not db.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='project_orders'").fetchone():
            return []
        jobs = db.execute("""SELECT p.*,m.text,m.state,m.posted FROM project_orders p JOIN messages m USING(origin)
                             ORDER BY origin DESC""")
        records = []
        for j in jobs:
            if j['verdict']:
                reviewed_answer(j)
            records.append({k:j[k] for k in ('origin','ticket','project','worker','text','state','body','sha',
                                            'verdict','evidence','posted')})
        return records
