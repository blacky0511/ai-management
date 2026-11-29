'use strict';
// Execute the original POST /api/inbox branch unchanged with isolated file adapters.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const source = fs.readFileSync('C:/work/hq-board/server.js', 'utf8');
const sourceHash = crypto.createHash('sha256').update(source).digest('hex');
const expected = '2db0c9702b1bdaeda0d2e0ca55c5a7a17c9abff4ddca23d13eaadafb78b18389';
if (sourceHash !== expected) throw new Error('baseline changed; do not claim previous baseline');
const start = source.indexOf("    if (pn === '/api/inbox' && req.method === 'POST') {");
const end = source.indexOf('    const mDecide =', start);
if (start < 0 || end < start) throw new Error('baseline handler not found');
const branch = source.slice(start, end);
const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;
const handler = new AsyncFunction('pn', 'req', 'body', 'send', 'readJson', 'writeJson', 'inboxAppend', 'uid', 'BOARD', branch);
const root = path.join(__dirname, 'test-runs', 'red-' + crypto.randomUUID());
fs.mkdirSync(root, { recursive: true });
const board = path.join(root, 'board.json');
const inbox = path.join(root, 'inbox.jsonl');
let serial = 0;
(async () => {
  const adapters = [
    '/api/inbox', { method: 'POST' },
    async () => ({ kind: 'request', project: 'ai-management', text: 'Synthetic internal document request', clientRequestId: 'same-delivery-fixture-01' }),
    (status, body) => ({ status, body }),
    async (file, fallback) => fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : fallback,
    async (file, value) => fs.writeFileSync(file, JSON.stringify(value)),
    async entry => fs.appendFileSync(inbox, JSON.stringify(entry) + '\n'),
    prefix => prefix + (++serial), board
  ];
  await handler(...adapters);
  await handler(...adapters);
  const result = {
    case: 'FOLD-UI-20261124-01:FUN-R1', sourceSHA256: sourceHash,
    handlerSHA256: crypto.createHash('sha256').update(branch).digest('hex'),
    fixtureOnly: true, operatingDataRead: false, cards: JSON.parse(fs.readFileSync(board)).cards.length,
    inbox: fs.readFileSync(inbox, 'utf8').trim().split('\n').length,
    expectedDedupCards: 1, expectedDedupInbox: 1,
    redReproduced: false, originalUnchanged: crypto.createHash('sha256').update(fs.readFileSync('C:/work/hq-board/server.js')).digest('hex') === expected
  };
  result.redReproduced = result.cards === 2 && result.inbox === 2;
  fs.writeFileSync(path.join(root, 'red.json'), JSON.stringify(result, null, 2));
  console.log(JSON.stringify(result));
  process.exitCode = process.argv.includes('--expect-dedup') ? (result.cards === 1 && result.inbox === 1 ? 0 : 1) : (result.redReproduced && result.originalUnchanged ? 0 : 2);
})();
