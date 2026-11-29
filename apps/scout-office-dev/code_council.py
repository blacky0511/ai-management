"""Offline team-lead opinions and Elvin's evidence-based decision for the code pilot."""
from dataclasses import dataclass

import code_jobs as jobs


@dataclass(frozen=True)
class Check:
    module: str
    function: str
    repair: jobs.Part | None = None

    def run(self, files, values):
        function = getattr(jobs.fixture_module(self.module, files), self.function)
        return [{'input': value, 'expected': value, 'actual': function(value)} for value in values]


CHECKS = {
    '원장 부호 보존': Check('ledger', 'posted'),
    '화면 부호 보존': Check('display', 'shown', jobs.DISPLAY),
}
SAMPLES = (7, 0, -7)
OWNER_TOPIC = '대표 결정 권한'
LEGACY_LEADS = ('fixture-reviewer-1', 'fixture-reviewer-2', 'fixture-reviewer-3')
LEADS = LEGACY_LEADS[1:]  # Reuse the lead and independent inspector identities on existing tasks.


def failures(results):
    return [row for row in results if row['actual'] != row['expected']]


def check_work(part, files, perspective):
    if perspective == 0:
        return '진행', {'코드 범위': jobs.footprint(part, files)}
    output = part.output(files[part.file])
    if perspective == 1:
        return '진행', {'대상 파일': part.file, '변경 필요': output != files[part.file]}
    passed = jobs.verify(part, {**files, part.file: output})
    return ('진행' if passed else '재진단'), {'후보 검증 통과': passed}


def independent_opinion(job, files, perspective):
    # The caller supplies only the immutable request and code snapshot, never another ballot.
    topics = {}
    for part in job.parts:
        try:
            position, evidence = check_work(part, files, perspective)
        except (ValueError, SyntaxError) as exc:
            position, evidence = '재진단', str(exc)
        topics[part.name] = {'position': position, 'evidence': evidence}
    for key in job.checks:
        observations = CHECKS[key].run(files, [SAMPLES[perspective]])
        topics[key] = {'position': '수정' if failures(observations) else '유지', 'evidence': observations}
    if job.owner:
        topics[OWNER_TOPIC] = {'position': '대표 선택', 'evidence': job.owner.reason}
    return topics


def validate_opinion(job, vote):
    expected = {part.name: ('진행', '재진단') for part in job.parts}
    expected.update({key: ('유지', '수정') for key in job.checks})
    if job.owner:
        expected[OWNER_TOPIC] = ('대표 선택',)
    if not isinstance(vote, dict) or set(vote) != set(expected):
        raise ValueError('독립 의견 항목 누락')
    for topic, allowed in expected.items():
        entry = vote[topic]
        if not isinstance(entry, dict) or entry.get('position') not in allowed or 'evidence' not in entry:
            raise ValueError('판단 또는 근거 누락 · ' + topic)
        if topic in CHECKS:
            observations = entry['evidence']
            if not isinstance(observations, list) or not observations or not all(
                isinstance(row, dict) and all(type(row.get(k)) is int for k in ('input', 'expected', 'actual'))
                for row in observations
            ):
                raise ValueError('재현 입력 또는 관측값 누락 · ' + topic)


def reconsider(lead, topic, arguments, files, part):
    """Each local lead receives only this disputed topic and tests the competing evidence."""
    own = arguments[lead]['position']
    peers = {other: entry for other, entry in arguments.items() if entry['position'] != own}
    if topic in CHECKS:
        witnesses = {row['input'] for entry in [arguments[lead], *peers.values()] for row in entry['evidence']}
        evidence = CHECKS[topic].run(files, sorted(witnesses))
        position = '수정' if failures(evidence) else '유지'
    else:
        try:
            jobs.footprint(part, files)
            position, evidence = check_work(part, files, 2)
        except (ValueError, SyntaxError) as exc:
            position, evidence = '재진단', str(exc)
    return {'다른 의견': peers, '재검증 후 판단': position, '대조 결과': evidence,
            '응답': '근거 확인 후 유지' if own == position else '근거 확인 후 수정'}


def resolve(job, files, opinions, leads=LEADS):
    """Compare structured proposals per topic. Reproduce a reported defect on the shared source."""
    base = {part.name: part for part in job.parts}
    topics = [*base, *job.checks] + ([OWNER_TOPIC] if job.owner else [])
    if set(opinions) != set(leads) or any(set(vote) != set(topics) for vote in opinions.values()):
        raise ValueError('지정된 담당자 전원의 독립 의견이 필요합니다.')
    directive = {'work': list(base), 'checks': {}, 'findings': [], 'discussions': [],
                 'authority': 'owner' if job.owner else 'elvin', 'blocked': []}
    for topic in topics:
        arguments = {lead: opinion[topic] for lead, opinion in opinions.items()}
        positions = {lead: argument['position'] for lead, argument in arguments.items()}
        disputed = len(set(positions.values())) > 1
        if disputed:
            replies = {lead: reconsider(lead, topic, arguments, files, base.get(topic)) for lead in opinions}
        if topic in CHECKS:
            check = CHECKS[topic]
            witnesses = {row['input'] for entry in arguments.values() for row in entry['evidence']}
            values = sorted(witnesses.union(SAMPLES))
            directive['checks'][topic] = values
            result = check.run(files, values)
            failed = failures(result)
            resolution = '유지'
            if failed:
                resolution = '수정'
                directive['findings'].append({'topic': topic, 'failed': failed, 'reportedBy': [
                    lead for lead, position in positions.items() if position == '수정']})
                repair = check.repair
                if repair is None or failures(check.run({**files, repair.file: repair.output(files[repair.file])}, values)):
                    directive['blocked'].append(topic)
                elif repair.name not in directive['work']:
                    directive['work'].append(repair.name)
        elif topic == OWNER_TOPIC:
            resolution, result = '대표 선택', job.owner.reason
        else:
            resolution, result = '진행', '독립 의견이 같은 실행 범위에 합의'
            if disputed or '재진단' in positions.values():
                part = base[topic]
                try:
                    jobs.footprint(part, files)
                    resolution, result = check_work(part, files, 2)
                except (ValueError, SyntaxError) as exc:
                    resolution, result = '재진단', str(exc)
                if resolution == '재진단':
                    directive['blocked'].append(topic)
        if disputed:
            directive['discussions'].append({'topic': topic, 'positions': positions, 'retest': result,
                                             'replies': replies, 'resolution': resolution})
    return directive


def planned_parts(job, directive, choice):
    if job.owner or directive is None:
        return jobs.parts_for(job, choice)
    allowed = {part.name: part for part in job.parts}
    for key in job.checks:
        repair = CHECKS[key].repair
        if repair:
            allowed[repair.name] = repair
    return tuple(allowed[name] for name in directive['work'])
