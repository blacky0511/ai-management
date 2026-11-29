// Offline regression probe for the v1 runtime used by all three designated sessions.
// Read the installed image as data. Evaluate only the reviewed functions of this exact build.
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const { createHash, randomUUID } = require('node:crypto');
const { mkdirSync, readFileSync, rmSync } = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { test } = require('node:test');
const { withCaseAInbox } = require('./aside_runner_local.cjs');

const version = '1.26.1126.1736';
const filename = process.argv[2] ?? path.join(process.env.LOCALAPPDATA, 'Aside', 'User Data', 'AsideDaemon',
  'win-x64', version, 'aside-daemon.exe');
const image = readFileSync(filename);
assert.equal(createHash('sha256').update(image).digest('hex'),
  'c07cbce9eff92c869c874e587daf18d21bbf490004ae1a76b22d89f76b81a164', 'unreviewed runtime');
const ticket = 'FOLD-UI-20261124-01:PILOT-71040934';

function sourceBetween(start, end) {
  const first = image.indexOf(start);
  const last = image.indexOf(end, first + start.length);
  assert.ok(first >= 0 && last > first && last - first < 15000, start);
  return image.subarray(first, last).toString('utf8');
}

const projection = [
  sourceBetween('async function runWithBoundChannelProjection(', 'var activeProjections,'),
  sourceBetween('function attachChannelProjection(', 'async function runWithBoundChannelProjection('),
  sourceBetween('async function deliverAssistantSnapshot(', 'function classifyDeliveryFailure('),
  sourceBetween('function extractAssistantText(', 'var STATUS_MAX_LENGTH,'),
].join('\n');

test('idle v1 prompts and queue use startRun, which attaches the session channel', () => {
  const route = sourceBetween('await this.startRun(dn,Xn,async dn=>{switch(ei.type)', 'async startRun(');
  assert.ok(route.includes('case`prompt`:await dn.prompt('));
  assert.ok(route.includes('case`queue`:await dn.followUp('));
  assert.ok(sourceBetween('async startRun(', 'await ri.agent.endComputerRun()')
    .includes('await runWithBoundChannelProjection(dn,Xn,ri.agent,()=>ei(ri.agent,ni))'));
});

test('installed channel ingress treats both trial A phrases as ordinary messages with automatic replies', () => {
  const parse = vm.runInNewContext('(' + sourceBetween('function parseChannelCommand(', 'function formatChannelModelOverview(') + ')');
  for (const command of ['시험 A', '시험 A의 편집 후보표를 만들어 주세요.']) assert.equal(parse(command), null);
  const ingress = sourceBetween('async function processInboundEvents(', 'async function modelCommand(');
  const attach = ingress.indexOf('attachChannelProjection(');
  const prompt = ingress.indexOf('ei.prompt(ji)', attach);
  assert.ok(attach >= 0 && prompt > attach && ingress.indexOf('ii.flushFinal()', prompt) > prompt);
});

test('Telegram replies to identical text retain parent IDs at intake but lose them in v1 session views', () => {
  const service = sourceBetween('TelegramConnectionService=class extends PlatformService{',
    'async createConnection(dn){let{botToken:Xn,logger:ei}');
  const source = [
    sourceBetween('function isTelegramForumTopic(', 'function isChannelResetCommand('),
    'const ' + service + '};',
    sourceBetween('function senderContext(', 'var import_dist$4,init_input='),
    sourceBetween('function projectAuthor(', 'var ChannelRepl,init_channel='),
    '({ adapter: new TelegramConnectionService(), buildChannelAgentMessages, projectMessage })',
  ].join('\n');
  const { adapter, buildChannelAgentMessages, projectMessage } = vm.runInNewContext(source, {
    PlatformService: class {},
    // No control syntax in these fixtures. Only the sender summary needs a serializer.
    neutralizeChannelText: text => text, import_dist$4: { stringify: JSON.stringify },
  }, { contextCodeGeneration: { strings: false, wasm: false } });

  const text = '  일정 확인\n"변경 없음"  ';
  const threadId = 'telegram:77';
  function observe(messageId, parentId) {
    const raw = { chat: { id: 77 }, message_id: messageId, text,
      reply_to_message: { message_id: parentId, text: '확인 부탁합니다.' } };
    const message = { id: '77:' + messageId, threadId, text, raw, author: {}, metadata: {} };
    const normalized = adapter.normalizeMessage({ message, thread: { id: threadId } });
    const event = { platform: 'telegram', conversation: { kind: 'direct' },
      sender: { id: 'test-sender', displayName: '테스트' }, receivedAt: 1000,
      message: { ...normalized, id: message.id, replyToText: raw.reply_to_message.text } };
    return { normalized, prompt: buildChannelAgentMessages(event, []),
      history: projectMessage({ ...message, replyToId: normalized.replyToMessageId }) };
  }
  const first = observe(201, 101);
  const second = observe(202, 102);
  assert.deepEqual([first.normalized.replyToMessageId, second.normalized.replyToMessageId], ['77:101', '77:102']);
  assert.equal(first.normalized.text, text);
  assert.deepEqual(first.prompt, second.prompt);
  const promptText = first.prompt.find(message => message.role === 'user').content[0].text;
  assert.ok(promptText.includes('확인 부탁합니다.') && promptText.endsWith(text.trim()));
  assert.ok(!promptText.includes(text));
  assert.deepEqual([first.history.id, second.history.id], ['77:201', '77:202']);
  assert.equal(first.history.text, text);
  // Change only the parent. Even this message's complete history record stays identical.
  assert.deepEqual(first.history, observe(201, 102).history);
});

// Fake addresses, transcript events, artifact directory, and transport. No Aside client,
// live DB, credentials, daemon process, real timers, or network adapter are used here.
async function probe(role, bound, outcome, { useLocalRunner = false, makeReply } = {}) {
  const events = [];
  const pending = new Map();
  const connection = { id: role + '-conversation', connectionId: role + '-bot',
    transportThreadId: role + '-dm', platform: 'telegram' };
  const transport = {
    async post(target, payload) {
      assert.equal(target.platform, 'telegram');
      events.push(['post', target.connectionId, target.transportThreadId, payload.markdown]);
      return { messageId: 'test-message' };
    },
    async setTyping(target) {
      assert.equal(target.platform, 'telegram');
      events.push(['typing', target.connectionId, target.transportThreadId]);
    },
  };
  let listener;
  const agent = {
    session: {}, agent: { state: { messages: [] } },
    subscribe(callback) { listener = callback; return () => { listener = undefined; }; },
  };
  const context = vm.createContext({
    SessionStore: { get: () => ({ channelRouteKey: bound ? 'test-route' : null }) },
    getConversationByRouteKey: (_, key) => key === 'test-route' ? connection : undefined,
    activeProjections: new Map(), lastProgressInChat: new Map(), EventBus: { on: () => () => {} },
    crypto: { randomUUID: () => 'test-run' }, WorkLogRecorder: class {},
    setInterval: () => ({}), clearInterval() {},
    getSessionStorageDir: () => 'test-dir', path$6: path, SESSION_ARTIFACTS_DIR: 'test-artifacts',
    readdir: async () => [], extractReferencedImagePaths: () => [], readChannelUploads: async () => [],
    formatChannelResponse: text => text, channelErrorText: text => text,
    getOutboundTransport: () => transport, chunkChannelText: (_, text) => [text],
    waitOutRateLimit: operation => operation(),
    enqueueAssistantResponse(record) {
      assert.equal(record.sessionId, role);
      assert.equal(record.final, true);
      pending.set(record.runId, { state: 'pending' });
      return record.runId;
    },
    getOutbox: (_, id) => pending.get(id),
    updateOutbox: (_, id, patch) => Object.assign(pending.get(id), patch),
    markOutboxPosted: (_, id) => { pending.get(id).state = 'posted'; },
    markOutboxSent: (_, id) => { pending.get(id).state = 'sent'; },
  }, { codeGeneration: { strings: false, wasm: false } });
  const run = vm.runInContext(projection + '\nrunWithBoundChannelProjection', context);
  let text = ticket + ' ' + outcome;
  const emit = async () => {
    listener?.({ type: 'agent_start' });
    if (makeReply) text = await makeReply();
    if (outcome === 'error') {
      listener?.({ type: 'agent_error', errorMessage: text });
    } else {
      listener?.({ type: 'turn_end', message: { role: 'assistant', content: [{ type: 'text', text }] } });
    }
  };
  if (useLocalRunner) {
    // The regular task still uses the original projection, even if its text mentions the ticket.
    const Local = withCaseAInbox(class {
      startRun(account, session, callback) { return run(account, session, agent, callback); }
    }, () => assert.fail('ordinary task intercepted'));
    await new Local().startRun('test-account', role, emit, { origin: 'cli' });
  } else {
    await run('test-account', role, agent, emit);
  }
  assert.equal(listener, undefined);
  const address = [connection.connectionId, connection.transportThreadId];
  assert.deepEqual(events, bound ? [['typing', ...address], ['post', ...address, text]] : []);
  assert.deepEqual([...pending.values()].map(row => row.state), bound ? ['sent'] : []);
  return events;
}

test('ordinary Telegram completion and error remain on the original channel', async () => {
  await probe('ordinary', true, 'completion', { useLocalRunner: true });
  await probe('ordinary', true, 'error', { useLocalRunner: true });
});

test('ordinary Elvin reply around fixed offline mailbox stages uses only the original DM', async t => {
  const folder = path.join(__dirname, 'pilot-runs', 'runner-case-a-dm-' + randomUUID());
  mkdirSync(folder);
  t.after(() => rmSync(folder, { recursive: true }));
  const python = process.argv[3] || 'python';
  const stages = ['employee', 'reviewer-3', 'elvin'];
  const events = await probe('official-elvin', true, 'completion', { makeReply() {
    let submitted;
    for (const stage of stages) {
      // Invoke only the fixed offline scripts. No Aside worker, SDK, bot or live receipt here.
      const output = execFileSync(python, ['-I', '-S', '-B', '-X', 'utf8', 'aside_inbox_stage.py',
        path.basename(folder), stage], { cwd: __dirname, windowsHide: true, encoding: 'utf8' });
      const receipt = JSON.parse(output);
      assert.deepEqual([receipt.taskId, receipt.stage, receipt.revision, receipt.generation, receipt.ready],
        [ticket, stage, 1, 1, true]);
      submitted ??= receipt.submissionHash;
      assert.equal(receipt.submissionHash, submitted);
      if (stage !== 'employee') assert.equal(receipt.reviewedHash, submitted);
      if (stage === 'elvin') {
        assert.equal(receipt.state, 'completed');
        assert.equal(receipt.receiptHash, submitted);
      }
    }
    assert.equal(submitted, '9e5132945ea1335fa57b6b4992e4d18c484d0f8892bbd47d5956005a1873444c');
    return ticket + ' R1 ' + submitted;
  } });
  assert.deepEqual(events.filter(([type]) => type === 'post').map(([, bot, dm]) => [bot, dm]),
    [['official-elvin-bot', 'official-elvin-dm']]);
});

test('calling the Telegram-bound employee inside an ordinary Elvin turn also posts to the employee DM', async () => {
  const rooms = [];
  const elvin = await probe('official-elvin', true, 'completion', { async makeReply() {
    for (const [role, bound] of [['employee', true], ['reviewer-3', false]]) {
      const events = await probe(role, bound, 'completion');
      rooms.push(...events.filter(([type]) => type === 'post').map(event => event[2]));
    }
    return ticket + ' fixture result';
  } });
  rooms.push(...elvin.filter(([type]) => type === 'post').map(event => event[2]));
  assert.deepEqual(rooms, ['employee-dm', 'official-elvin-dm']);
});

test('private runs and their errors never enter the original agent or parent callback', async () => {
  const seen = [];
  const Local = withCaseAInbox(class {
    startRun() { assert.fail('opened a channel, parent, tool or agent'); }
  }, stage => {
    seen.push(stage);
    if (stage === 'reviewer-3') throw Error('mailbox unavailable');
  });
  const server = new Local();
  await server.runInboxStage('employee');
  await assert.rejects(server.runInboxStage('reviewer-3'), /mailbox unavailable/);
  await server.runInboxStage('elvin');
  assert.deepEqual(seen, ['employee', 'reviewer-3', 'elvin']);
  assert.throws(() => server.runInboxStage('other'), /unknown/);
  await assert.rejects(server.startRun('u0', 'session', () => assert.fail(), {
    officeInbox: { ticket, stage: 'employee' },
  }), /unverified/);
  assert.equal(seen.length, 3);
});

test('a tracked background reviewer reports to its parent on completion, unless awaited', async () => {
  const member = sourceBetween(
    '"subagent.run.ended":async({parentSessionId:ti,childSession:ni,textContent:ri})=>{let ii=markTrackedSubagentDone',
    '})}));async function approveEscalation(');
  for (const [streaming, awaited, expected] of [[false, false, 'wake'], [true, false, 'steer'], [false, true, null]]) {
    const reports = [];
    function report(account, parent, content, options) {
      assert.match(content, /PILOT-71040934/);
      reports.push([account, parent, options.kind, options.wake ? 'wake' : options.mode]);
    }
    const hook = vm.runInNewContext('({' + member + '})["subagent.run.ended"]', {
      dn: 'test-account', Xn: { id: 'reviewer-3' }, ei: () => 'fixture-model',
      markTrackedSubagentDone: () => ({ subagent: { isBackground: true }, nextToolState: {} }),
      isAwaitedSubagent: () => awaited, formatModel: model => model,
      getSubagentResult: () => ({ status: 'idle', model: 'fixture-model', result: ticket }),
      GlobalAgentSessionServer: {
        getLoadedAgent: () => ({ acceptsSteering: streaming }),
        sendSystemMessage: report, whenRecovered: () => Promise.resolve(),
      },
      deliverReport: report,
    }, { contextCodeGeneration: { strings: false, wasm: false } });
    await hook({ parentSessionId: 'official-elvin', childSession: { status: 'idle' }, textContent: ticket });
    await new Promise(resolve => setImmediate(resolve));  // The idle-parent report runs after recovery.
    assert.deepEqual(reports, expected ? [['test-account', 'official-elvin', 'subagent_done', expected]] : []);
  }
});

// Match the three route shapes observed via a read-only lookup. These are independent
// counterfactual runs, never a handoff between production sessions.
for (const [role, bound] of [['employee', true], ['reviewer-3', false], ['official-elvin', true]]) {
  test(`the newer channel-task entry rejects the existing v1 ${role} before dispatch`, async () => {
    const source = sourceBetween('async function deliverChannelInput(', 'var deliveredIds,deliveries,');
    const session = Object.freeze({ harnessId: 'v1', trigger: { type: bound ? 'channel' : 'subagent' },
      channelRouteKey: bound ? 'fixture-telegram' : null });
    const calls = [];
    const deliveries = new Map();
    const deliver = vm.runInNewContext(source + '\ndeliverChannelInput', {
      deliveries,
      SessionStore: { get(account, id) { calls.push([account, id]); return session; } },
      // No writable store, global agent server, filesystem or transport is provided.
    }, { contextCodeGeneration: { strings: false, wasm: false } });
    await assert.rejects(deliver('test-account', {
      sessionId: role, channelId: 'fixture-inbox', commandId: ticket, mode: 'queue',
    }, 'worker', {}), /Session belongs to a different harness or channel/);
    assert.deepEqual(calls, [['test-account', role]]);
    assert.equal(deliveries.size, 0);
  });
  for (const outcome of ['completion', 'error']) {
    test(`${role} / ${outcome} / expected Telegram posts ${Number(bound)}`,
      () => probe(role, bound, outcome));
  }
}
