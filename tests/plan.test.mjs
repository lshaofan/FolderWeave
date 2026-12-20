import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'

const root = new URL('../docs-dev/tasks/', import.meta.url)
const read = name => readFileSync(new URL(name, root), 'utf8')
const links = line => [...line.matchAll(/\(([A-J]\d\d)\.md\)/g)].map(m => m[1])
const cards = new Map(readdirSync(root).filter(f => /^[A-J]\d\d\.md$/.test(f)).map(f => {
  const body = read(f)
  const field = key => body.split('\n').find(s => s.startsWith('**'+key+'**'))
  const [version, role, , lock] = body.split('\n')[2].split(' · ')
  return [f.slice(0,-3), { body, version, role, lock: lock.startsWith('共享资源') ? lock : null,
    before: links(field('直接前置')), after: links(field('直接后继')) }]
}))

test('每项冻结决策恰有一张同版主跟踪卡', () => {
  const ids = [...read('../decisions.md').matchAll(/^\| Q(\d+) /gm)].map(m => m[1])
  assert.deepEqual(ids, Array.from({ length: 150 }, (_, i) => String(i+1)))
  const coverage = [...read('coverage.md').matchAll(/^\| Q(\d+) .*? \| (v[\d.]+) .+$/gm)]
  assert.deepEqual(coverage.map(m => m[1]), ids)
  for (const [row, q, version] of coverage) {
    const tracked = [...cards].filter(([, c]) => new RegExp('^- Q'+q+' .*（主跟踪）$', 'm').test(c.body))
    assert.deepEqual(tracked.map(([id,c]) => [id,c.version]), [[links(row)[0],version]], row)
  }
})

test('每张卡只调度一次，前置先完成，同轮不争用主责和共享资源', () => {
  const done = new Set()
  for (const [row] of read('waves.md').matchAll(/^\| \d+ \|.*$/gm)) {
    const busy = new Set()
    const ids = links(row)
    assert.ok(ids.length > 0 && ids.length <= 3, row)
    for (const id of ids) {
      const card = cards.get(id)
      assert.ok(card && !done.has(id), id)
      for (const d of card.before) assert.ok(done.has(d) && cards.get(d).after.includes(id), d+' → '+id)
      for (const d of card.after) assert.ok(cards.get(d)?.before.includes(id), id+' → '+d)
      for (const key of [card.role, card.lock].filter(Boolean)) {
        assert.ok(!busy.has(key), row)
        busy.add(key)
      }
    }
    ids.forEach(id => done.add(id))
  }
  assert.deepEqual(done, new Set(cards.keys()))
  assert.deepEqual([...cards].filter(([,c]) => !c.after.length).map(([id])=>id), ['J07'])
})
