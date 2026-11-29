"""User-selectable model identities for offline code work. No inference clients or credentials."""
import json
import os
from pathlib import Path
import tomllib

from engine import require


MAX = 'combo/ds1017'
FLASH = 'deepseek-v4.1-flash'
DEEPSEEK = {FLASH: 'DeepSeek 4.1 Flash', MAX: 'DeepSeek 4.1 Max'}


def catalog():
    home = Path(os.environ.get('CODEX_HOME') or Path.home() / '.codex')
    # A DeepSeek-launched session has a different CODEX_HOME; use the GPT catalog.
    custom = Path(os.environ.get('LOCALAPPDATA', Path.home() / 'AppData/Local')) / 'Codex-DeepSeek' / 'profile'
    if home.resolve() == custom.resolve() or not (home / 'models_cache.json').is_file():
        home = Path.home() / '.codex'
    models = {}
    try:
        cache = json.loads((home / 'models_cache.json').read_bytes())
        for item in cache['models']:
            slug = item['slug']
            if not slug.startswith('gpt-') or item.get('visibility') != 'list':
                continue
            efforts = [level['effort'] for level in item['supported_reasoning_levels']]
            if efforts:
                default = item.get('default_reasoning_level')
                models[slug] = {'name': item.get('display_name') or slug, 'efforts': efforts,
                                'default': default if default in efforts else efforts[0]}
    except (OSError, ValueError, TypeError, AttributeError, KeyError):
        models.clear()
    try:
        with (home / 'config.toml').open('rb') as stream:
            config = tomllib.load(stream)
    except (OSError, ValueError):
        config = {}
    slug = config.get('model')
    if slug not in models:
        slug = next(iter(models), '')
    effort = config.get('model_reasoning_effort')
    if slug and effort not in models[slug]['efforts']:
        effort = models[slug]['default']
    return {'gpt': models, 'deepseek': DEEPSEEK, 'default': {
        'gpt': slug, 'effort': effort if slug else '', 'deepseek': MAX}}


def preferences(db, options):
    row = db.execute("SELECT value FROM meta WHERE key='code_model_preferences'").fetchone()
    return json.loads(row['value']) if row else options['default']


def validate(selection, options):
    require(isinstance(selection, dict) and set(selection) == {'gpt', 'effort', 'deepseek'}
            and all(isinstance(v, str) for v in selection.values()), '모델·사고 수준 선택값을 확인하세요.', 400)
    require(bool(options['gpt']), '이 PC의 Codex GPT 모델 목록을 읽을 수 없습니다.', 503)
    model = options['gpt'].get(selection['gpt'])
    require(model and selection['effort'] in model['efforts'], 'GPT 모델이 지원하는 사고 수준을 선택하세요.', 400)
    require(selection['deepseek'] in DEEPSEEK, 'DeepSeek 4.1 Flash 또는 Max를 선택하세요.', 400)


def members(selection):
    return ({'family': 'GPT', 'provider': 'openai', 'model': selection['gpt'], 'effort': selection['effort']},
            {'family': 'DeepSeek', 'model': selection['deepseek'],
             'provider': 'inferhub-deepseek-max' if selection['deepseek'] == MAX else None,
             'effort': 'max' if selection['deepseek'] == MAX else None})
