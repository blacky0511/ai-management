"""Explicit synthetic internal users only; never imports sessions or operating data."""
from engine import require


def seed(engine):
    require(engine.fixture, 'fixture registration requires explicit fixture mode')
    with engine.tx() as db:
        db.execute("INSERT OR IGNORE INTO meta VALUES('fixture','true')")
        for uid, name, role in [
            ('fixture-worker-a','리바이 · 가상 직원 A','worker'),
            ('fixture-worker-b','한지 · 가상 직원 B','worker'),
            ('fixture-reviewer-1','가상 팀장 1','reviewer'),
            ('fixture-reviewer-2','가상 팀장 2','reviewer'),
            ('fixture-reviewer-3','가상 팀장 3','reviewer'),
            ('fixture-receiver','가상 내부 수신자','receiver'),
            ('fixture-reader','가상 읽기 사용자','reader'),
            ('fixture-outsider','다른 프로젝트 가상 사용자','reader'),
        ]:
            db.execute('INSERT OR IGNORE INTO users VALUES(?,?,?)',(uid,name,role))
            project='selfpost-py' if uid=='fixture-outsider' else 'ai-management'
            db.execute("INSERT OR IGNORE INTO scopes VALUES(?,?,1,?,'docs/')",(uid,project,int(role!='reader')))
            if role=='worker':
                db.execute('INSERT OR IGNORE INTO employees VALUES(?,?,1)',(uid,project))
