"""Trusted local coding exercises. Requests select work; they cannot supply executable code."""
import ast
import json
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory
from types import ModuleType


INITIAL = {
    'pricing.py': 'def total(unit, count):\n    return unit + count\n',
    'refund.py': 'from pricing import total\n\ndef refund(unit, count):\n    return total(unit, count)\n',
    'guide.txt': '주문 안네\n',
    'refund-guide.txt': '환불 입력값 확인\n',
    'ledger.py': 'def posted(value):\n    return value\n',
    'display.py': 'from ledger import posted\n\ndef shown(value):\n    return abs(posted(value))\n',
    'policy.txt': '환불 반올림 정책 미결정\n',
    'budget.txt': '추가 비용 미결정\n',
    'permissions.txt': '권한 확대 미결정\n',
    'delivery.txt': '외부 발송 미결정\n',
}


@dataclass(frozen=True)
class Part:
    name: str
    file: str
    before: str = ''
    after: str = ''

    def output(self, source):
        if not self.before or self.before not in source and self.after in source:
            return source
        if source.count(self.before) != 1:
            raise ValueError(f'{self.file} 수정 위치를 다시 확인해야 합니다.')
        return source.replace(self.before, self.after, 1)


@dataclass(frozen=True)
class OwnerQuestion:
    file: str
    reason: str
    choices: tuple
    recommendation: str
    basis: str


@dataclass(frozen=True)
class Job:
    parts: tuple
    checks: tuple = ()
    owner: OwnerQuestion | None = None


AMOUNT = Part('주문 금액 수정', 'pricing.py', 'unit + count', 'unit * count')
GUIDE = Part('도움말 오탈자 수정', 'guide.txt', '안네', '안내')
REFUND_NOTE = Part('환불 입력 안내', 'refund-guide.txt', '환불 입력값', '환불 단가·수량 입력값')
REFUND = Part('환불 수량 검증', 'refund.py', 'total(unit, count)', 'total(unit, max(count, 0))')
DISPLAY = Part('음수 표시 수정', 'display.py', 'abs(posted(value))', 'posted(value)')
LOOKUP = Part('계산 경로 조사', 'refund.py')
DISPLAY_TRACE = Part('표시 함수 호출 경로 조사', 'display.py')
JOBS = {
    '코드 시험 A': Job((AMOUNT,)),
    '코드 시험 B': Job((GUIDE,)),
    '코드 시험 C': Job((REFUND, REFUND_NOTE)),
    '표시 오류 원인 조사': Job((DISPLAY,), ('원장 부호 보존', '화면 부호 보존')),
    '금액 표시 점검': Job((DISPLAY_TRACE,), ('원장 부호 보존', '화면 부호 보존')),
    '환불 계산 경로 찾기': Job((LOOKUP,)),
    '공용 계산 구조 검토': Job((LOOKUP,)),
    '환불 반올림 정책 결정': Job((), owner=OwnerQuestion('policy.txt', '환불 소수점 처리 기준을 선택해 주세요.',
                        ('원 단위 반올림', '원 단위 절사'), '원 단위 반올림', '10.8원은 반올림하면 11원, 절사하면 10원입니다.')),
    '추가 비용 승인 검토': Job((), owner=OwnerQuestion('budget.txt', '승인된 예산을 초과하는 지출입니다.',
                        ('보류', '시험 예산 승인 기록'), '보류', '승인 범위 밖 금액이며 이 시험은 결정만 기록합니다.')),
    '권한 확대 승인 검토': Job((), owner=OwnerQuestion('permissions.txt', '프로젝트 접근 권한을 넓힐지 결정해 주세요.',
                        ('현 권한 유지', '확대 승인 기록'), '현 권한 유지', '공유 범위가 달라지며 이 시험은 결정만 기록합니다.')),
    '외부 발송 승인 검토': Job((), owner=OwnerQuestion('delivery.txt', '결과를 외부에 보낼지 결정해 주세요.',
                        ('내부 보관', '발송 승인 기록'), '내부 보관', '대상이 외부 수신자이며 이 시험은 결정만 기록합니다.')),
}


def plan_request(title, instructions):
    if not instructions:
        keys = [title]
    else:
        spec = json.loads(instructions)
        if not isinstance(spec, dict) or set(spec) != {'업무'} or not isinstance(spec['업무'], list):
            raise ValueError('업무 목록을 지정해야 합니다.')
        keys = spec['업무']
    if not keys or len(keys) > len(JOBS) or not all(isinstance(k, str) and k in JOBS for k in keys):
        raise ValueError('등록된 로컬 코드 업무 범위를 확인해 주세요.')
    selected = [JOBS[k] for k in dict.fromkeys(keys)]
    if len(selected) == 1:
        return selected[0]
    if any(job.owner for job in selected):
        raise ValueError('대표의 정책 선택은 독립된 업무번호로 접수해야 합니다.')
    return Job(tuple(dict.fromkeys(p for job in selected for p in job.parts)),
               tuple(dict.fromkeys(check for job in selected for check in job.checks)))


def parts_for(job, choice):
    if not job.owner:
        return job.parts
    if choice not in job.owner.choices:
        raise ValueError('대표가 선택한 정책이 필요합니다.')
    return (Part('대표 결정 기록', job.owner.file, '미결정', choice),)


def footprint(part, files):
    """A flat Python fixture package. Reserve both original and proposed local import trees."""
    access = {part.file: 'write' if part.before else 'read'}
    pending = [(part.file, files[part.file])]
    if part.before:
        pending.append((part.file, part.output(files[part.file])))
    visited = set()
    while pending:
        path, source = pending.pop()
        if not path.endswith('.py') or (path, source) in visited:
            continue
        visited.add((path, source))
        for node in ast.walk(ast.parse(source)):
            if isinstance(node, ast.Import):
                modules = [alias.name for alias in node.names]
            elif isinstance(node, ast.ImportFrom) and not node.level and node.module:
                modules = [node.module]
            elif isinstance(node, ast.ImportFrom) or isinstance(node, ast.Name) and node.id in {
                '__import__', 'importlib', 'eval', 'exec', 'open', 'globals', 'getattr'
            }:
                raise ValueError('동적·상대 의존성을 판별할 수 없어 엘빈 검토가 필요합니다.')
            else:
                continue
            for module in modules:
                dependency = module + '.py'
                if dependency not in files:
                    raise ValueError('등록되지 않은 코드 의존성 ' + module)
                access.setdefault(dependency, 'read')
                pending.append((dependency, files[dependency]))
    return access


def perform(part, files):
    # Each parallel execution has a private working copy. Only the reviewed bytes reach SQLite.
    with TemporaryDirectory(prefix='scout-code-', dir=Path(__file__).resolve().parent / 'pilot-runs') as directory:
        folder = Path(directory)
        for name in footprint(part, files):
            (folder / name).write_bytes(files[name].encode('utf-8'))
        target = folder / part.file
        if part.before:
            target.write_bytes(part.output(target.read_bytes().decode('utf-8')).encode('utf-8'))
        return target.read_bytes().decode('utf-8')


def fixture_module(name, files, loaded=None):
    """Execute only the enumerated, repository-owned Python fixture bytes."""
    loaded = {} if loaded is None else loaded
    if name in loaded:
        return loaded[name]
    path = name + '.py'
    allowed = {INITIAL[path]}
    for part in (AMOUNT, REFUND, DISPLAY):
        if path == part.file:
            allowed.add(part.output(INITIAL[path]))
    if files[path] not in allowed:
        raise ValueError('등록된 시험 코드와 바이트가 다릅니다. ' + path)
    module = loaded[name] = ModuleType(name)
    def local_import(module_name, *args):
        return fixture_module(module_name, files, loaded)
    module.__dict__['__builtins__'] = {'__import__': local_import, 'abs': abs, 'max': max}
    exec(compile(files[path], path, 'exec'), module.__dict__)
    return module


def verify(part, files):
    if part == AMOUNT:
        return fixture_module('pricing', files).total(7, 3) == 21
    if part == REFUND:
        refund = fixture_module('refund', files).refund
        total = fixture_module('pricing', files).total
        return refund(7, -2) == total(7, 0) and refund(7, 3) == total(7, 3)
    if part == DISPLAY:
        shown = fixture_module('display', files).shown
        return all(shown(value) == value for value in (-7, 0, 7))
    if part == LOOKUP:
        return 'pricing.py' in footprint(part, files)
    if part == DISPLAY_TRACE:
        return 'ledger.py' in footprint(part, files)
    return part.after in files[part.file]
