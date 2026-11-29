"""Explicit synthetic internal users only; never imports sessions or operating data."""
from engine import require


def seed(engine, project_id='ai-management', three_workers=False):
    require(engine.fixture, 'fixture registration requires explicit fixture mode')
    with engine.tx() as db:
        seed_users(db, project_id, three_workers)


def seed_users(db, project_id, three_workers, single_worker=False):
    db.execute("INSERT OR IGNORE INTO meta VALUES('fixture','true')")
    people = [
        ('fixture-worker-a','리바이 · 가상 직원 A','worker'),
        ('fixture-worker-b','한지 · 가상 직원 B','worker'),
        ('fixture-reviewer-1','가상 팀장 1','reviewer'),
        ('fixture-reviewer-2','가상 팀장 2','reviewer'),
        ('fixture-reviewer-3','가상 팀장 3','reviewer'),
        ('fixture-receiver','가상 내부 수신자','receiver'),
        ('fixture-reader','가상 읽기 사용자','reader'),
        ('fixture-outsider','다른 프로젝트 가상 사용자','reader'),
    ]
    if three_workers:
        people.append(('fixture-worker-c','가상 직원 C','worker'))
    other_project = 'ai-management' if project_id == 'selfpost-py' else 'selfpost-py'
    for uid, name, role in people:
        if single_worker and role == 'worker' and uid != 'fixture-worker-a':
            continue
        db.execute('INSERT OR IGNORE INTO users VALUES(?,?,?)',(uid,name,role))
        project=other_project if uid=='fixture-outsider' else project_id
        db.execute("INSERT OR IGNORE INTO scopes VALUES(?,?,1,?,'docs/')",(uid,project,int(role!='reader')))
        if role=='worker':
            db.execute('INSERT OR IGNORE INTO employees VALUES(?,?,1)',(uid,project))
