'use strict';

const { execFile } = require('node:child_process');
const { createHash } = require('node:crypto');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const { promisify } = require('node:util');
const vm = require('node:vm');

const exec = promisify(execFile);
const ticket = 'FOLD-UI-20261124-01:PILOT-71040934';
const account = 'local-development-copy';
const sessions = Object.freeze({
  employee: 's472hRORELasBNaV',
  'reviewer-3': 'EYR9TVdHpC7ZLpwW',
  elvin: '5qn9cSya8HkeQeez',
});
const inboxRun = Symbol('local case A inbox');

// Materialize the installed class in memory. Do not open the native executable for writing
// or load its bootstrap, plugins, accounts, stores, telemetry, or transport adapters.
function readSessionServer(filename) {
  const image = readFileSync(filename);
  const marker = 'AgentSessionServer=';
  const offset = image.indexOf(marker + 'class{');
  const end = image.indexOf(',GlobalAgentSessionServer=new AgentSessionServer(', offset);
  if (offset < 0 || end < 0) throw Error('unsupported Aside session server');
  const source = image.subarray(offset + marker.length, end);
  if (createHash('sha256').update(source).digest('hex') !==
      '90093ec752b4f632df29e300b60cacbd2b8e71605a4a5accba34a7334622ee11') {
    throw Error('unverified Aside session server version');
  }
  return vm.runInNewContext('(' + source.toString('utf8') + ')', {}, {
    filename: 'local-copy/AgentSessionServer.js',
    contextCodeGeneration: { strings: false, wasm: false },
  });
}

function withCaseAInbox(SessionServer, runStage) {
  return class LocalSessionServer extends SessionServer {
    runInboxStage(stage) {
      if (!Object.hasOwn(sessions, stage)) throw Error('unknown case A mailbox');
      return this.startRun(account, sessions[stage], inboxRun, { officeInbox: { ticket, stage } });
    }

    async startRun(accountId, sessionId, operation, options) {
      if (operation !== inboxRun && !Object.hasOwn(options ?? {}, 'officeInbox')) {
        return super.startRun(accountId, sessionId, operation, options);
      }
      const mail = options?.officeInbox;
      if (operation !== inboxRun || accountId !== account || mail?.ticket !== ticket ||
          !Object.hasOwn(sessions, mail.stage) || sessions[mail.stage] !== sessionId) {
        throw Error('unverified private run');
      }
      // Branch before agent creation, tool refresh, channel projection and parent completion.
      // Only a fixed mailbox handler can run here. Propagate errors without a legacy retry.
      return runStage(mail.stage);
    }
  };
}

function openLocalRunner(image, python, runName = 'pc-internal-a') {
  if (!path.isAbsolute(image) || !path.isAbsolute(python)) throw Error('absolute local runtime paths required');
  if (runName !== 'pc-internal-a' && !/^runner-case-a-[a-z0-9_-]{1,40}$/.test(runName)) {
    throw Error('invalid local database name');
  }
  const script = path.join(__dirname, 'aside_inbox_stage.py');
  const LocalServer = withCaseAInbox(readSessionServer(image), async stage => {
    const { stdout } = await exec(python, ['-I', '-S', '-B', '-X', 'utf8', script, runName, stage],
      { windowsHide: true, cwd: __dirname, encoding: 'utf8' }).catch(error => {
      throw Error(error.stderr?.trim() || 'local mailbox handler unavailable');
    });
    const reply = JSON.parse(stdout);
    if (reply.taskId !== ticket || reply.stage !== stage || reply.revision !== 1 || reply.generation !== 1) {
      throw Error('unexpected local mailbox receipt');
    }
    if (reply.ready && (!/^[a-f0-9]{64}$/.test(reply.submissionHash) ||
        (stage !== 'employee' && reply.reviewedHash !== reply.submissionHash) ||
        (stage === 'elvin' && reply.receiptHash !== reply.reviewedHash))) {
      throw Error('local mailbox revision hash mismatch');
    }
    return reply;
  });
  // Local inbox runs never enter the inherited session lifecycle or instantiate an online agent.
  return new LocalServer({ idleTtlMs: 0, keepAliveMs: 0, eventBufferLimit: 0 });
}

async function runCaseA(runner) {
  const replies = [];
  for (const stage of Object.keys(sessions)) {
    const reply = await runner.runInboxStage(stage);
    if (replies.length && reply.submissionHash !== replies[0].submissionHash) {
      throw Error('submission changed between local mailbox stages');
    }
    replies.push(reply);
    if (!reply.ready) break;
  }
  return replies;
}

module.exports = { openLocalRunner, runCaseA, withCaseAInbox };

if (require.main === module) {
  const [image, python, runName] = process.argv.slice(2);
  (async () => {
    const replies = await runCaseA(openLocalRunner(image, python, runName));
    console.log(JSON.stringify(replies, null, 2));
    if (!replies.at(-1)?.ready || replies.at(-1).stage !== 'elvin') process.exitCode = 2;
  })().catch(error => { console.error(error.message); process.exitCode = 1; });
}
