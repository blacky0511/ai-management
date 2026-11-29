import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { inspectSession } from './case_a_worker_session.mjs';

test('native worker reopens only its enrolled session without a prompt or messaging tools', async t => {
  const directory = await mkdtemp(path.join(tmpdir(), 'selfpost-case-a-test-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  await assert.rejects(inspectSession('resume', directory), /session is missing/);
  const first = await inspectSession('create', directory);
  assert.equal(first.reopened, false);
  assert.equal(first.sessionId, 'selfpost-case-a-PILOT-71040934');
  assert.deepEqual([first.status, first.userInputs, first.toolCount], ['idle', 0, 0]);
  assert.deepEqual(await inspectSession('resume', directory), { ...first, reopened: true });
});
