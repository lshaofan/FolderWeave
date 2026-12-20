import assert from 'node:assert/strict'
import { fork } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { test } from 'node:test'

function snapshot(root) {
  return readdirSync(root, { recursive: true }).sort().map(name => {
    const file = join(root, name)
    const stat = statSync(file, { bigint: true })
    if (stat.isDirectory()) return [name]
    return [name, stat.mtimeNs, createHash('sha256').update(readFileSync(file)).digest('hex')]
  })
}

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'fw-volume-'))
  const clients = []
  const protectedFiles = () => snapshot(root).filter(([name]) => name !== join('合成卷', 'model.sqlite'))
  let before
  t.after(async () => {
    await Promise.all(clients.map(client => client.stop()))
    try {
      if (before) assert.deepEqual(protectedFiles(), before)
    } finally {
      rmSync(root, { recursive: true })
    }
  })
  const volume = join(root, '合成卷')
  mkdirSync(volume)
  writeFileSync(join(root, '卷外.txt'), '不可改')
  writeFileSync(join(volume, '原件.txt'), '不可改')
  const db = new DatabaseSync(join(volume, 'model.sqlite'))
  try {
    db.exec(`
      CREATE TABLE shared (volume TEXT, holder TEXT, session TEXT, epoch INTEGER, revision INTEGER, content TEXT);
      INSERT INTO shared VALUES ('V1', NULL, NULL, 0, 0, '初稿');
    `)
  } finally {
    db.close()
  }
  before = protectedFiles()
  // 控制方持有已授权的绑定，重启时也不能从待检查的卷推断它。
  const expectedVolume = 'V1'
  function start(name) {
    const child = fork(new URL('./client.mjs', import.meta.url), [name, expectedVolume], {
      cwd: volume, timeout: 15_000,
    })
    const exited = once(child, 'exit')
    let pending
    child.on('exit', () => pending?.reject(new Error('客户端意外退出')))
    child.on('message', result => {
      pending.resolve(result)
      pending = undefined
    })
    const client = {
      send(action, args) {
        assert.ok(!pending && child.connected)
        return new Promise((resolve, reject) => {
          pending = { resolve, reject }
          child.send({ action, args })
        })
      },
      async stop() {
        if (child.connected) child.kill('SIGKILL')
        await exited
      },
    }
    clients.push(client)
    return client
  }
  // 由测试控制方显式回收，客户端不能自行抢占。
  function revoke(grant) {
    const control = new DatabaseSync(join(volume, 'model.sqlite'))
    try {
      const result = control.prepare(`
        UPDATE shared SET holder = NULL, session = NULL
        WHERE volume = ? AND holder = ? AND epoch = ? AND revision = ?
      `).run(grant.volume, grant.holder, grant.epoch, grant.revision)
      return result.changes ? 'revoked' : 'conflict'
    } finally {
      control.close()
    }
  }
  // 保留会话、基线与代次，单独检验绑定身份。
  function replaceVolume() {
    const control = new DatabaseSync(join(volume, 'model.sqlite'))
    try {
      control.exec("UPDATE shared SET volume = 'V2'")
    } finally {
      control.close()
    }
  }
  return { start, revoke, replaceVolume, snapshot: () => snapshot(root) }
}

test('两个进程争用写权，只有一方成功，双方可读同一份内容', async t => {
  const f = fixture(t)
  const a = f.start('甲')
  const b = f.start('乙')
  const before = f.snapshot()
  for (const view of await Promise.all([a.send('read'), b.send('read')])) {
    assert.deepEqual(view, { volume: 'V1', holder: null, epoch: 0, revision: 0, content: '初稿' })
  }
  assert.deepEqual(f.snapshot(), before)
  const grants = await Promise.all([a.send('claim'), b.send('claim')])
  assert.deepEqual(grants.map(g => g.status).sort(), ['busy', 'granted'])
  const holder = grants[0].status === 'granted' ? '甲' : '乙'
  for (const client of [a, b]) {
    assert.deepEqual(await client.send('read'), { volume: 'V1', holder, epoch: 1, revision: 0, content: '初稿' })
  }
})

test('发布时核验持有者和共享基线，拒绝不改卷内外文件', async t => {
  const f = fixture(t)
  const a = f.start('甲')
  const b = f.start('乙')
  const { grant } = await a.send('claim')
  const before = f.snapshot()
  const edit = { grant, content: '确认稿' }
  assert.equal(await b.send('publish', edit), 'conflict')
  assert.deepEqual(f.snapshot(), before)
  assert.equal(await a.send('publish', edit), 'published')
  const published = f.snapshot()
  assert.equal(await a.send('publish', { grant, content: '过期草稿' }), 'conflict')
  assert.deepEqual(f.snapshot(), published)
  assert.deepEqual(await b.send('read'), { volume: 'V1', holder: '甲', epoch: 1, revision: 1, content: '确认稿' })
})

test('断开期间不写，显式回收后可重授，失效客户端重连不能提交或释放新写权', async t => {
  const f = fixture(t)
  const a = f.start('甲')
  const b = f.start('乙')
  const { grant } = await a.send('claim')
  const before = f.snapshot()
  const stale = { grant, content: '甲的旧草稿' }
  assert.equal(await a.send('disconnect'), 'offline')
  assert.equal(await a.send('publish', stale), 'offline')
  assert.equal((await b.send('claim')).status, 'busy')
  assert.deepEqual(f.snapshot(), before)
  assert.equal(f.revoke(grant), 'revoked')
  const next = await b.send('claim')
  assert.equal(next.grant.epoch, 2)
  assert.equal(await b.send('publish', { grant: next.grant, content: '乙的版本' }), 'published')
  const after = f.snapshot()
  assert.equal(await a.send('reconnect'), 'online')
  assert.equal(await a.send('publish', stale), 'conflict')
  assert.equal(await a.send('release', grant), 'conflict')
  assert.equal(f.revoke(grant), 'conflict')
  assert.deepEqual(f.snapshot(), after)
  assert.deepEqual(await a.send('read'), { volume: 'V1', holder: '乙', epoch: 2, revision: 1, content: '乙的版本' })
})

test('同一持有者再次获权，基线不变时仍拒绝旧代发布和释放', async t => {
  const f = fixture(t)
  const a = f.start('甲')
  const { grant } = await a.send('claim')
  assert.equal(await a.send('release', grant), 'released')
  const { grant: next } = await a.send('claim')
  assert.equal(next.epoch, 2)
  const before = f.snapshot()
  assert.equal(await a.send('publish', { grant, content: '旧代' }), 'conflict')
  assert.equal(await a.send('release', grant), 'conflict')
  assert.deepEqual(f.snapshot(), before)
  assert.equal(await a.send('publish', { grant: next, content: '新代' }), 'published')
})

test('进程异常退出后，重启不能凭同名继承旧写权，回收重授后可继续', async t => {
  const f = fixture(t)
  const first = f.start('甲')
  const { grant } = await first.send('claim')
  assert.equal(await first.send('publish', { grant, content: '崩溃前已发布' }), 'published')
  const retained = await first.send('read')
  await first.stop()
  const before = f.snapshot()
  const restarted = f.start('甲')
  assert.deepEqual(await restarted.send('read'), retained)
  assert.equal((await restarted.send('claim')).status, 'busy')
  assert.equal(await restarted.send('publish', { grant: retained, content: '自动续写' }), 'conflict')
  assert.equal(await restarted.send('release', retained), 'conflict')
  assert.deepEqual(f.snapshot(), before)
  assert.equal(f.revoke(grant), 'conflict')
  assert.equal(f.revoke(retained), 'revoked')
  const { grant: next } = await restarted.send('claim')
  assert.equal(next.epoch, 2)
  assert.equal(await restarted.send('publish', { grant: next, content: '恢复后已发布' }), 'published')
  assert.equal(await restarted.send('release', next), 'released')
  assert.deepEqual(await restarted.send('read'), { volume: 'V1', holder: null, epoch: 2, revision: 2, content: '恢复后已发布' })
})

test('同路径换卷后，旧计划不能在替换卷上写入或解除写权', async t => {
  const f = fixture(t)
  const a = f.start('甲')
  const { grant } = await a.send('claim')
  assert.equal(await a.send('disconnect'), 'offline')
  f.replaceVolume()
  const before = f.snapshot()
  assert.equal(await a.send('reconnect'), 'wrong-volume')
  assert.equal(await a.send('read'), 'wrong-volume')
  assert.deepEqual(await a.send('claim'), { status: 'wrong-volume' })
  assert.equal(await a.send('publish', { grant, content: '误写' }), 'conflict')
  assert.equal(await a.send('release', grant), 'conflict')
  assert.deepEqual(f.snapshot(), before)
})

test('发布事务提交前进程被终止，重启仅见上一版', async t => {
  const f = fixture(t)
  const a = f.start('甲')
  const { grant } = await a.send('claim')
  assert.equal(await a.send('stage', { grant, content: '未提交' }), 'staged')
  assert.equal((await a.send('read')).content, '未提交')
  await a.stop()
  const b = f.start('乙')
  assert.deepEqual(await b.send('read'), grant)
  assert.equal(f.revoke(grant), 'revoked')
  const { grant: next } = await b.send('claim')
  assert.equal(await b.send('publish', { grant: next, content: '已恢复' }), 'published')
  assert.deepEqual(await b.send('read'), { volume: 'V1', holder: '乙', epoch: 2, revision: 1, content: '已恢复' })
})

test('释放写权后同路径换卷，重启不能自动接受空闲的替换卷', async t => {
  const f = fixture(t)
  const a = f.start('甲')
  const { grant } = await a.send('claim')
  assert.equal(await a.send('release', grant), 'released')
  await a.stop()
  f.replaceVolume()
  const before = f.snapshot()
  const restarted = f.start('甲')
  const view = await restarted.send('read')
  const result = await restarted.send('claim')
  assert.deepEqual({ view, result }, { view: 'wrong-volume', result: { status: 'wrong-volume' } })
  assert.equal(await restarted.send('publish', { grant, content: '误写' }), 'conflict')
  assert.deepEqual(f.snapshot(), before)
})
