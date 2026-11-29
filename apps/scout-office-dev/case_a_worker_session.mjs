// Fixed DeepSeek Harness composition for the registered selfpost worker. No host tools,
// chat adapters, shell, MCP client, agent team, profile autoloading, or browser plugins.
import assert from 'node:assert/strict';
import { readFileSync, realpathSync } from 'node:fs';
import { homedir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { model, textContext } from './office_agent.mjs';

const project = path.join(homedir(), 'workspace', 'selfpost_py');
const office = fileURLToPath(new URL('../scout-office/data/', import.meta.url));
const storage = path.join(office, 'selfpost-case-a', 'sessions');
const sessionId = 'selfpost-case-a-PILOT-71040934';
const ticket = 'FOLD-UI-20261124-01:PILOT-71040934';
async function inspectSession(mode, sessionRoot) {
  assert.ok(['create', 'resume'].includes(mode));
  const { root, mount } = await textContext('셀프배포 시험 A 담당자입니다. 제출물은 내부 수신함에만 반환합니다.');
  try {
    await mount('session-persistence-jsonl', { root: sessionRoot, compression: 'none' });
    await mount('agent-loop', { agents: [] });

    const cwd = realpathSync(project);
    const snapshot = await root.sessionPersistence.stat(sessionId);
    async function verifyUnused() {
      const reader = await root.sessionPersistence.open(sessionId, 'read');
      try {
        const { events } = await reader.read();
        for (const event of events) {
          assert.ok(['model/selection', 'session/end-seed'].includes(event.type), 'session already used; do not replay');
        }
      } finally {
        await reader.close();
      }
    }
    if (snapshot) {
      assert.equal(snapshot.header.cwd, cwd);
      await verifyUnused();
    } else {
      assert.equal(mode, 'create', 'registered worker session is missing');
      if (sessionRoot === storage) {
        const registry = new URL('../../state/cto-council.json', import.meta.url);
        const rule = JSON.parse(readFileSync(registry, 'utf8')).ticketEmployees[ticket];
        assert.equal(rule.employee, 'selfpost-case-a-internal');
        assert.equal(rule.sessionId, null, 'bound session is missing; do not replace it');
      }
    }
    const setup = (ctx, agent) => {
      ctx.tools.restrict({ allow: [] });
      ctx.tools.guard(() => 'Trial A worker has no tool execution rights');
      if (!snapshot) agent.model.select(model);
    };
    const handle = snapshot
      ? await root.agents.resume({ resumeSessionId: sessionId, agentOptions: model, setup })
      : await root.agents.create({ sessionId, agentOptions: model, meta: { cwd }, setup });
    try {
      const agent = handle.agent;
      await agent.whenIdle();
      assert.equal(agent.session.id, sessionId);
      assert.equal(agent.status, 'idle');
      assert.deepEqual(root.tools.schemas(agent), []);
      const selection = agent.model.current() ?? agent.options;
      for (const key of Object.keys(model)) assert.equal(selection[key], model[key]);
      await root.sessionPersistence.flush();
      await verifyUnused();
      return { ticket, employee: 'selfpost-case-a-internal', runtime: 'deepseek-harness',
        sessionId, project: 'selfpost-py', ...model, reopened: Boolean(snapshot),
        status: agent.status, toolCount: 0, userInputs: 0 };
    } finally {
      await handle.dispose();
    }
  } finally {
    await root.fiber.dispose();
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  console.log(JSON.stringify(await inspectSession(process.argv[2], storage)));
}

export { inspectSession };
