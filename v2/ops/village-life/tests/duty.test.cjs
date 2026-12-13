'use strict'
const test = require('node:test')
const assert = require('node:assert/strict')
const { readFileSync } = require('node:fs')
const { join } = require('node:path')
const vm = require('node:vm')

// Exercise the same global scripts bundled by server.rs, without a DOM or a live ledger.
const scripts = ['people', 'drawing', 'walk', 'activity', 'craft', 'living', 'duty']
const code = scripts.map(name => readFileSync(join(__dirname, '..', name + '.js'), 'utf8')).join('\n')
const { people, setupDuty, setupLiving } = vm.runInNewContext(
  code + '\n;({people,setupDuty,setupLiving})', { Path2D: class {} }
)
const task = (id, employeeId, runState, extras = {}) => ({ id, employeeId, runState, ...extras })

function stage() {
  const duty = setupDuty(people)
  const living = setupLiving(duty)
  let t = 0
  function frame(seconds = 0) {
    let pose
    for (let i = 0; i <= seconds * 30; ++i) pose = living.update(t + i / 30)
    t += seconds
    assert.equal(pose.length, 31)
    assert.ok(pose.every(p => [p.x, p.y, p.h].every(Number.isFinite)))
    return Object.fromEntries(pose.map(p => [p.p.id, p]))
  }
  return { frame, sync: (jobs, ...args) => duty.sync(jobs, t, ...args) }
}

test('only Elvin prepares a request, then the assigned employee takes a desk', () => {
  const { sync, frame } = stage()
  sync([], true)
  const start = frame().mikasa
  sync([task('a', 'mikasa', '', {pending:true})])
  assert.equal(frame().elvin.job.kind, 'submit')
  sync([task('a', 'mikasa', 'failed', {activeStage:'briefing'})])
  assert.equal(frame().elvin.job.kind, 'command')
  assert.equal(frame().mikasa.job, undefined)
  sync([task('a', 'mikasa', 'failed', {activeStage:'work'})])
  const moving = frame(1).mikasa
  assert.ok(moving.dir && moving.x < start.x)
  sync([task('a', 'mikasa', 'running'), task('b', 'mikasa', 'queued')])
  const seated = frame(10).mikasa
  assert.equal(seated.job.id, 'a')
  assert.ok(seated.atGoal && seated.sit === 1)
  sync([task('a', 'mikasa', 'running', {hasReview:true})])
  assert.equal(frame().mikasa.job.kind, 'checking')
})

test('no false report on reload, cancellation, lost connection, hold or reallocation', () => {
  const { sync, frame } = stage()
  const active = task('a', 'levi', 'running')
  const done = task('a', 'levi', 'merged')
  for (const end of ['cancelled','handed_over','reverted','blocked','failed','ready_for_human_merge']) {
    sync([active])
    sync([{...active, runState:end}])
    assert.notEqual(frame().levi.job?.action, 'report')
  }
  sync([active])
  sync([done], true)
  assert.notEqual(frame().levi.job?.action, 'report')
  sync([active])
  sync([], true)
  sync([done])
  assert.notEqual(frame().levi.job?.action, 'report')
  sync([active])
  sync([{...done, employeeId:'hange'}])
  assert.notEqual(frame().hange.job?.action, 'report')
  sync([active])
  sync([done, task('b','levi','running')])
  assert.equal(frame().levi.job.id, 'b')
})

test('reports use separate slots, survive polling, and finish once at the table', () => {
  const { sync, frame } = stage()
  const jobs = ['mikasa', 'levi', 'hange', 'ymir'].map(id => task(id, id, 'running'))
  const old = task('old', 'levi', 'blocked')
  sync([...jobs, old], true)
  const working = frame()
  assert.equal(new Set(jobs.map(j => working[j.id].job.desk)).size, 4)
  const done = [...jobs.map(j => ({...j, runState:'merged'})), old]
  sync(done)
  const reports = frame()
  assert.equal(new Set(jobs.map(j => reports[j.id].job.slot)).size, 4)
  const arrived = new Set()
  for (let i = 0; i < 24; i++) {
    if (i % 3 === 0) sync(done)
    const now = frame(1)
    for (const { id } of jobs) if (now[id].letter) arrived.add(id)
  }
  assert.equal(arrived.size, 4)
  assert.equal(frame().levi.job.kind, 'blocked')
  sync(done, false, new Set(['old']))
  assert.equal(frame().levi.job, undefined)
})

test('staggered shifts keep 31 walkers apart and let every worker finish reporting', () => {
  const groups = [
    ['mikasa', 'miche', 'ymir', 'levi'],
    ['armin', 'hange', 'moblit', 'floch', 'jean', 'bertholdt'],
    ['zeke', 'petra', 'eren', 'hitch', 'sasha', 'hange', 'levi', 'nile']
  ]
  const duty = setupDuty(people)
  const living = setupLiving(duty)
  const arrived = new Set(), reports = new Set()
  for (let i = 0; i < 108 * 30; ++i) {
    const t = i / 30, group = Math.floor(t / 36), second = t % 36
    if (i % 30 === 0) {
      const jobs = groups[group].map(id => task(id + group, id, second < 14 ? 'running' : 'merged'))
      duty.sync(second < 2 ? [] : jobs, t)
    }
    const poses = living.update(t)
    for (const a of poses) {
      if (a.job?.kind === 'work' && a.atGoal) arrived.add(a.job.id)
      if (a.letter) reports.add(a.job.id)
      for (const b of poses) {
        if (b.p.index <= a.p.index) continue
        const separation = Math.hypot(a.x - b.x, (a.y - b.y) * 1.68)
        if (separation < 24) assert.fail(`${a.p.id} and ${b.p.id} at ${t}s`)
      }
    }
  }
  assert.equal(arrived.size, 18)
  assert.deepEqual(reports, arrived)
})

test('three concurrent reviews share a single handoff each across repeated stage polls', () => {
  const pairs = [['mikasa', 'levi'], ['ymir', 'hange'], ['miche', 'elvin']]
  const duty = setupDuty(people)
  const living = setupLiving(duty)
  const transfers = new Map(), checked = new Set(), reported = new Set()
  let previous = new Map()
  for (let i = 0; i < 42 * 30; ++i) {
    const t = i / 30
    if (i % 30 === 0) duty.sync(pairs.map(([owner, reader], n) => {
      const start = 10 + n * 2
      return task(owner, owner, t < start ? 'running' : t < 29 ? 'ready_for_human_merge' : 'merged', {
        runId: 'run' + n, activeReviewerId: t >= start && t < 29 ? reader : ''
      })
    }), t)
    const poses = living.update(t)
    const now = new Map(poses.map(s => [s.p.id, s]))
    assert.equal(now.get('elvin').x, 836)
    for (const [owner, reader] of pairs) {
      const a = now.get(owner), b = now.get(reader)
      if (a.transfer !== undefined) {
        assert.equal(a.receiver, b)
        assert.equal(a.job.id, b.job.id)
        assert.equal(a.job.session, b.job.session)
        assert.ok(a.transfer >= (transfers.get(owner) || 0))
        transfers.set(owner, a.transfer)
      }
      if (a.job?.label === '공동 검수') {
        assert.equal(b.activity.kind, 'lens')
        assert.equal(a.activity.kind, 'pen')
        checked.add(owner)
      }
      if (a.letter) reported.add(owner)
    }
    for (const a of poses) {
      const before = previous.get(a.p.id)
      if (before) assert.ok(Math.hypot(a.x - before.x, a.y - before.y) < 8)
      for (const b of poses) {
        if (a.p.index < b.p.index && Math.hypot(a.x - b.x, (a.y - b.y) * 1.68) < 24)
          assert.fail(`${a.p.id} and ${b.p.id} at ${t}s`)
      }
    }
    previous = now
  }
  assert.deepEqual([...transfers.values()], [1, 1, 1])
  assert.equal(checked.size, 3)
  assert.deepEqual(reported, checked)
})

test('an unavailable, reassigned or busy reviewer cannot leave a phantom pair', () => {
  const { frame, sync } = stage()
  const change = id => task('a', 'mikasa', 'ready_for_human_merge', {runId:'r', activeReviewerId:id})
  sync([change('levi')], true)
  const boot = frame()
  assert.equal(boot.mikasa.transfer, undefined)
  assert.equal(boot.mikasa.job.label, '공동 검수')
  sync([change('hange')])
  const switched = frame(1)
  assert.equal(switched.mikasa.job.pair.id, 'hange')
  assert.equal(switched.levi.job?.session, undefined)
  sync([change('hange'), task('b', 'hange', 'running')])
  assert.equal(frame().hange.job.id, 'b')
  assert.equal(frame().mikasa.job.session, undefined)
  for (const id of ['', 'mikasa', 'unknown']) {
    sync([change(id)])
    assert.equal(frame().mikasa.job.session, undefined)
  }
  sync([change('levi')])
  sync([{...change('levi'), cancelled:true}])
  assert.equal(frame().levi.job?.session, undefined)
  assert.equal(frame().mikasa.job, undefined)
})
