// Extra controls for the isolated code-work database on the existing PC board.
labels.owner_decision = '대표 결정 대기';
labels.elvin_review = '엘빈 검토 대기';
function codeSelection() {
  return {gpt: $('code-gpt').value, effort: $('code-effort').value, deepseek: $('code-deepseek').value};
}
function showModelPicker() {
  const catalog = state.codeModels;
  const existing = $('code-models');
  if (existing) existing.hidden = !catalog || project !== 'selfpost-py';
  if (!catalog || project !== 'selfpost-py' || existing) return;
  const panel = el('fieldset');
  panel.id = 'code-models';
  panel.append(el('legend', '이 업무에 쓸 모델 · 로컬 시험'));
  function select(id, label) {
    const group = el('label', label);
    const input = el('select');
    input.id = id;
    group.htmlFor = id;
    panel.append(group, input);
    return input;
  }
  const gpt = select('code-gpt', 'GPT 모델');
  const effort = select('code-effort', 'GPT 사고 수준');
  const deepseek = select('code-deepseek', 'DeepSeek 모델');
  opts(gpt, Object.entries(catalog.gpt).map(([id, model]) => ({id, name: model.name})), catalog.selected.gpt);
  function updateEfforts(preferred) {
    const model = catalog.gpt[gpt.value];
    const levels = model?.efforts || [];
    opts(effort, levels.map(id => ({id, name: id})), levels.includes(preferred) ? preferred : model?.default);
  }
  updateEfforts(catalog.selected.effort);
  gpt.onchange = () => updateEfforts(effort.value);
  opts(deepseek, Object.entries(catalog.deepseek).map(([id, name]) => ({id, name})), catalog.selected.deepseek);
  panel.append(button('다음 업무의 기본값으로 저장', async () => {
    await api('models', {modelSelection: codeSelection()});
    msg('다음 코드 업무의 기본 모델을 저장했습니다.');
  }));
  $('submit').closest('.actions').before(panel);
}
const renderStandard = render;
render = function () {
  renderStandard();
  showModelPicker();
};
const renderStandardPerson = renderPerson;
renderPerson = function () {
  renderStandardPerson();
  const label = $('model')?.closest('label');
  if (label) {
    label.nextElementSibling?.remove();
    label.remove();
  }
};
const standardApi = api;
api = function (path, body) {
  if (path === 'tasks' && body && $('code-models') && project === 'selfpost-py') {
    body = {...body, modelSelection: codeSelection()};
  }
  return standardApi(path, body);
};
const openStandardTask = openTask;
openTask = async function (tid) {
  await openStandardTask(tid);
  const detail = await api('tasks/' + tid);
  if (selectedTask !== tid) return;
  const root = $('taskDetail');
  const models = detail.modelSelection;
  const team = models ? '두 모델' : '세 팀장';
  if (models) root.append(el('p', '접수 시 선택 · ' + models.gpt + ' / ' + models.effort + ' · ' +
                              (state.codeModels?.deepseek[models.deepseek] || models.deepseek)));
  if (detail.directive) {
    const issues = detail.directive.discussions.map(d => d.topic);
    root.append(el('p', issues.length ? team + '의 토의 쟁점 · ' + issues.join(', ') : team + ' 독립 의견 일치'));
    root.append(el('p', '엘빈의 판단 · ' + detail.directive.instruction));
  }
  const status = { ready: '준비', running: '진행 중', waiting: '겹치는 코드 대기', done: '검증 완료', held: '엘빈 검토' };
  for (const part of detail.codeParts) {
    const blockers = part.blockers.map(b => b.task + ' · ' + b.files.join(', '));
    root.append(el('p', [part.name, status[part.state], ...blockers].join(' · ')));
  }
  const request = detail.ownerRequest;
  if (!request || state.user.id !== 'local-owner') return;
  root.append(el('h3', '엘빈의 결정 요청'), el('p', request.reason),
              el('p', request.basis + ' 엘빈의 추천은 ' + request.recommendation + '입니다.'));
  for (const choice of request.choices) {
    root.append(button(choice, async () => {
      const { version, revision, generation } = detail.task;
      await api('tasks/' + tid + '/owner-choice', { choice, version, revision, generation });
      await load();
      await openTask(tid);
    }));
  }
};
