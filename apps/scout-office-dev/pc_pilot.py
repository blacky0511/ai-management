"""Local PC development entry point for the synthetic editorial roster task."""
import csv
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

import case_a_route
from case_a_route import DIRECTOR, INSPECTOR, LEAD, PROJECT, REQUEST, SOURCE, SOURCE_HASH, inspect_submission
from engine import Engine, ROOT, StaleVersion, digest, require
from fixtures import seed
from server import Server


def work_folder(engine, task):
    # All path components come from the local engine, never from request text.
    folder = task['id']
    if engine.route and folder == engine.route.TICKET:
        folder = 'PILOT-71040934-A'  # The official ticket contains a colon, invalid in Windows filenames.
    else:
        require(re.fullmatch(r'FUN-[0-9a-f]{16}', folder), 'invalid stored task ID')
    path = engine.path.parent / 'work' / folder / f"r{task['revision']}-g{task['generation']}"
    require(path.resolve() == path, 'unexpected redirected work folder')
    return path


def write_submission(folder, task, source=None):
    """Only the caller who committed 'started' may create the working copy."""
    folder.mkdir(parents=True, exist_ok=False)
    if source is None:
        source = SOURCE.read_bytes()
    require(hashlib.sha256(source).hexdigest() == SOURCE_HASH, 'fixture input changed')
    (folder / 'input-A.json').write_bytes(source)
    data = json.loads(source)
    latest = {}
    for values in data['rows']:
        row = dict(zip(data['columns'], values, strict=True))
        content = row['content']
        if content not in latest or row['revision'] > latest[content]['revision']:
            latest[content] = row

    filename = folder / 'candidates.csv'
    with filename.open('x', newline='', encoding='utf-8') as output:
        writer = csv.writer(output, lineterminator='\n')
        writer.writerow(['draft', 'content', 'revision'])
        for content, row in sorted(latest.items()):
            if (content not in data['publishedKeys'] and row['approval'] == 'approved'
                    and row['approvalRef'] and row['dueDateKST'] <= data['cutoffKST']):
                writer.writerow([row['draft'], content, row['revision']])

    body = filename.read_bytes().decode('utf-8')
    reader = csv.DictReader(io.StringIO(body))
    rows = list(reader)
    require(reader.fieldnames == ['draft', 'content', 'revision'], 'worker CSV header check failed')
    require(rows and len({r['content'] for r in rows}) == len(rows), 'worker CSV uniqueness check failed')
    result = {
        'taskId': task['id'], 'revision': task['revision'], 'generation': task['generation'],
        'author': task['owner'], 'sourceSha256': SOURCE_HASH, 'file': filename.name,
        'sha256': digest(body), 'checks': {'header': 'pass', 'uniqueContentRows': len(rows)},
        'body': body,
    }
    # Publication follows writing and testing. A partial checkpoint cannot be submitted.
    pending = folder / 'submission.tmp'
    with pending.open('x', encoding='utf-8') as stream:
        json.dump(result, stream, ensure_ascii=False, indent=2)
        stream.flush()
        os.fsync(stream.fileno())
    pending.rename(folder / 'submission.json')


def transition(engine, task, actor, action, **fields):
    stamp = {key: task[key] for key in ('revision', 'generation', 'version')}
    return engine.action(actor, task['id'], action, {**stamp, **fields})['task']


class PilotEngine(Engine):
    def __init__(self, run_name):
        require(re.fullmatch(r'[a-z0-9][a-z0-9_-]{0,63}', run_name), 'invalid pilot run name')
        path = ROOT / 'pilot-runs' / run_name / 'office.sqlite3'
        require(path.resolve() == path, 'unexpected redirected pilot database')
        super().__init__(path, fixture=True)
        if not self.route:
            seed(self, project_id=PROJECT, three_workers=True)

    def intake(self, actor, data):
        if self.route:
            require(actor == DIRECTOR, 'case A intake requires the local Elvin endpoint', 403)
        allowed = (data.get('projectId') == PROJECT and data.get('text') == REQUEST
                   and data.get('receiver', DIRECTOR) == DIRECTOR and data.get('instructions', '') == '')
        result = super().intake(actor, data, allow_new=allowed)
        require(allowed, '시험 A 외의 저장된 업무는 실행할 수 없습니다.', 400)
        result['task'], result['pilotStatus'] = self.advance(result['task']['id'])
        return result

    def advance(self, tid, *, allowed_states=None):
        while True:
            detail = self.detail(DIRECTOR, tid)
            task = detail['task']
            state = task['state']
            if task['revision'] != 1 or state == 'completed':
                return task, state
            if allowed_states is not None and state not in allowed_states:
                return task, state
            try:
                if state == 'pending':
                    if not detail['decisions']:
                        self.prepare(task, detail['council'])
                    elif not self.claim(DIRECTOR, {'projectId': PROJECT, 'taskId': tid})['claimed']:
                        latest = self.detail(DIRECTOR, tid)['task']
                        if latest['state'] == 'pending':
                            return latest, 'waiting_for_worker'
                elif state == 'assigned':
                    fields = {} if self.route else {'evidence': 'fixture worker received this assignment'}
                    transition(self, task, task['owner'], 'session_received', **fields)
                elif state == 'session_received':
                    started = transition(self, task, task['owner'], 'started', evidence='fixture worker obtained execution right')
                    self.run_worker(started)
                elif state == 'started':
                    checkpoint = work_folder(self, task) / 'submission.json'
                    if not checkpoint.is_file():
                        return task, 'awaiting_worker_checkpoint'
                    self.submit_checkpoint(task, checkpoint)
                elif state == 'review_pending':
                    if self.route:
                        transition(self, task, INSPECTOR, 'review')
                    else:
                        view = self.detail(INSPECTOR, tid)
                        artifact = next(a for a in view['artifacts'] if a['revision'] == task['revision'])
                        transition(self, task, INSPECTOR, 'review', **inspect_submission(artifact))
                elif state == 'receipt_pending':
                    if detail['receipts']:
                        transition(self, task, DIRECTOR, 'complete')
                    elif self.route:
                        transition(self, task, DIRECTOR, 'receipt')
                    else:
                        reviewed = next(r for r in detail['reviews'] if r['revision'] == task['revision'])
                        transition(self, task, DIRECTOR, 'receipt', hash=reviewed['hash'],
                                   evidence='fixture PC inbox received the reviewed revision and SHA-256')
                else:
                    return task, state
            except StaleVersion:
                # A concurrent request committed first. Read its result before continuing.
                continue

    def run_worker(self, task):
        write_submission(work_folder(self, task), task)

    def prepare(self, task, council):
        opinions = [
            ('fixture-reviewer-1', 'content별 최신 판본 선택', '보류된 최신본을 과거 승인본으로 대체하지 않음'),
            (LEAD, '발행 이력과 기준일 확인', '승인 근거가 비어 있는 후보도 제외'),
            (INSPECTOR, '제출 CSV 원문 대조', '담당자 결과와 별도로 원자료에서 기대 행 확인'),
        ]
        existing = {entry['reviewer'] for entry in council}
        for reviewer, opinion, comparison in opinions:
            if reviewer not in existing:
                transition(self, task, reviewer, 'council', opinion='[fixture] ' + opinion, crossReview=comparison)
        transition(self, task, DIRECTOR, 'decision', lead=LEAD, inspector=INSPECTOR,
                   evidence='fixture case A: lead 2 and separate inspector 3')

    def submit_checkpoint(self, task, checkpoint):
        require(checkpoint.resolve() == checkpoint, 'unexpected redirected checkpoint')
        record = json.loads(checkpoint.read_bytes())
        body = record.pop('body')
        require((record['taskId'], record['revision'], record['generation'], record['author']) ==
                (task['id'], task['revision'], task['generation'], task['owner'])
                and record['sourceSha256'] == SOURCE_HASH and digest(body) == record['sha256'],
                'checkpoint task, version or bytes mismatch')
        transition(self, task, task['owner'], 'submit', body=body, evidence=json.dumps(record))


class InternalCaseA(PilotEngine):
    route = case_a_route

    def run_worker(self, task):
        with self.tx() as db:
            mail = self.route.read_mail(db, task, 'assignment', task['owner'], already_received=True)
            source = mail['body'].encode('utf-8')
        write_submission(work_folder(self, task), task, source)


class RunnerCaseA(InternalCaseA):
    """PC requests enter the workspace session runner. The child handlers use InternalCaseA."""

    def advance(self, tid):
        require(tid == self.route.TICKET, 'wrong private runner ticket')
        image = (Path.home() / 'AppData/Local/Aside/User Data/AsideDaemon/win-x64'
                 / '1.26.1126.1736/aside-daemon.exe')
        node = shutil.which('node')
        require(node and image.is_file(), '시험 A 로컬 실행기를 열 수 없어 배정을 차단했습니다.', 503)
        result = subprocess.run([node, str(ROOT / 'aside_runner_local.cjs'), str(image),
                                 sys.executable, self.path.parent.name],
                                capture_output=True, encoding='utf-8', cwd=ROOT, check=False)
        require(result.returncode in (0, 2), f'{tid} / 내부 실행 중단 / {result.stderr.strip()}', 503)
        task = self.detail(DIRECTOR, tid)['task']
        return task, task['state']


if __name__ == '__main__':
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument('--code-work', action='store_true', help='로컬 코드 업무 병렬 처리 시험')
    options = parser.parse_args()
    if options.code_work:
        from code_office import CodeOffice
        engine = CodeOffice(ROOT / 'pilot-runs' / 'pc-code-work' / 'office.sqlite3')
        engine.drain()
    else:
        engine = RunnerCaseA('pc-internal-a')
    require(engine.health()['ok'], 'pilot database failed readiness check')
    with Server(engine, marker='local-pc-pilot') as server:
        example = '코드 시험 A' if options.code_work else REQUEST
        print(f'http://127.0.0.1:{server.server_port}  |  셀프배포 → 엘빈  |  {example}', flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
