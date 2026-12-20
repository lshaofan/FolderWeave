import { randomUUID } from 'node:crypto'
import { DatabaseSync } from 'node:sqlite'

const [holder, binding] = process.argv.slice(2)
if (!process.send || !holder || !binding) throw new Error('仅供已指定绑定的合成卷测试使用')
const session = randomUUID()
const connect = () => new DatabaseSync('file:model.sqlite?mode=rw', { timeout: 3000 })
let db = connect()
const matchesBinding = () => Boolean(db.prepare('SELECT 1 FROM shared WHERE volume = ?').get(binding))

function run(action, args) {
  if (action === 'reconnect') {
    db ??= connect()
    return matchesBinding() ? 'online' : 'wrong-volume'
  }
  if (!db) return 'offline'
  if (action === 'disconnect') {
    db.close()
    db = undefined
    return 'offline'
  }
  if (action === 'release') {
    if (args.volume !== binding || args.holder !== holder) return 'conflict'
    const result = db.prepare(`
      UPDATE shared SET holder = NULL, session = NULL
      WHERE volume = ? AND holder = ? AND session = ? AND epoch = ?
    `).run(binding, holder, session, args.epoch)
    return result.changes ? 'released' : 'conflict'
  }
  if (action === 'read') {
    return db.prepare('SELECT volume, holder, epoch, revision, content FROM shared WHERE volume = ?')
      .get(binding) ?? 'wrong-volume'
  }
  if (action === 'claim') {
    if (!matchesBinding()) return { status: 'wrong-volume' }
    const grant = db.prepare(`
      UPDATE shared SET holder = ?, session = ?, epoch = epoch + 1
      WHERE volume = ? AND holder IS NULL RETURNING volume, holder, epoch, revision, content
    `).get(holder, session, binding)
    if (grant) return { status: 'granted', grant }
    return { status: matchesBinding() ? 'busy' : 'wrong-volume' }
  }
  if (action === 'publish' || action === 'stage') {
    const { grant, content } = args
    if (grant.volume !== binding || grant.holder !== holder) return 'conflict'
    // 故障注入只停在更新后、提交前，等待测试控制方终止进程。
    if (action === 'stage') db.exec('BEGIN IMMEDIATE')
    const result = db.prepare(`
      UPDATE shared SET content = ?, revision = revision + 1
      WHERE volume = ? AND holder = ? AND session = ? AND epoch = ? AND revision = ?
    `).run(content, binding, holder, session, grant.epoch, grant.revision)
    if (action === 'stage') {
      if (result.changes) return 'staged'
      db.exec('ROLLBACK')
    }
    return result.changes ? 'published' : 'conflict'
  }
  throw new Error('未知测试操作')
}
process.on('message', ({ action, args }) => process.send(run(action, args)))
