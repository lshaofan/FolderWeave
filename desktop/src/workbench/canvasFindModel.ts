import type {
  CanvasEndpoint, HubCanvasTargets, HubFileDisplayPrefs, HubProject,
  HubProjectCanvasMeta, HubReferenceEntries, HubState,
} from '../bridge/hub'
import type { FolderListing } from '../bridge/hubFolderPage'
import { sortAndFilterEntries } from './projectContextMenus'

export type FindSource = {
  project: HubProject
  state: HubState
  meta: HubProjectCanvasMeta
  listings: Record<string, FolderListing>
  loading: Record<string, boolean>
  batches: Map<string, HubCanvasTargets>
}
export type FindPath = { folderId: string; relPath: string[]; target?: CanvasEndpoint }
export type FindHit = {
  key: string
  label: string
  fileName?: boolean
  paths?: FindPath[]
  verify?: FindPath[]
  relationId?: string
  left?: boolean
  topics?: string[]
}
const node = (root: string, parts: string[]) => root + '::' + parts.join('/')
export const referenceRowKey = (id: string, path: string[]) => 'reference-item:' + JSON.stringify([id, path])

// 与宿主 str::trim 和 to_ascii_lowercase 保持一致，普通搜索仍用 Unicode 大小写匹配。
const asciiLower = (value: string) => value.replace(/[A-Z]/g, letter => letter.toLowerCase())
const trimRule = (value: string) => value.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '')

// 对“显示隐藏文件”期间读取的目录及引用路径也执行宿主的隐藏规则。
function excluded(name: string, dir: boolean, prefs: HubFileDisplayPrefs) {
  const s = asciiLower(name)
  if (name.startsWith('.') || name === 'Thumbs.db') return true
  if (prefs.hideCadBackup && (/\.(bak|sv\$|ac\$|err|dmp)$/.test(s) || s === 'plot.log')) return true
  if (prefs.hideCadPlugins && /\.(fas|vlx|lsp|mnl|arx|dvb|cuix)$/.test(s)) return true
  if (prefs.hideOfficeTemp && (/\.(tmp|wbk|asd|xlk)$/.test(s) || s.startsWith('~$') || s.includes('.~'))) return true
  if (prefs.hideLogsCache && (dir ? /^(temp|tmp|cache|缓存|临时文件)$/.test(s) : s.endsWith('.log'))) return true
  return prefs.customRules.some(raw => {
    const rule = asciiLower(trimRule(raw))
    if (!rule) return false
    return rule.endsWith('/') ? dir && s === rule.slice(0, -1)
      : rule.startsWith('*.') ? !dir && s.endsWith(rule.slice(1)) : s === rule
  })
}

export function searchCanvas({ project, state, meta, listings, loading, batches }: FindSource,
  query: string, referenceRows: Map<string, HubReferenceEntries>, exactKey?: string) {
  const hits: FindHit[] = []
  const term = query.trim().normalize().toLowerCase()
  if (!term && !exactKey) return hits
  const seen = new Set<string>()
  const endpoints = new Map<string, Pick<FindHit, 'paths' | 'topics' | 'verify'>>()
  const add = (key: string, fields: (string | undefined)[], extra: Omit<FindHit, 'key' | 'label'> = {}) => {
    if (seen.has(key) || (exactKey && key !== exactKey)) return
    const label = exactKey ? '' : fields.find(field => field?.normalize().toLowerCase().includes(term))
    if (!exactKey && !label) return
    seen.add(key)
    hits.push({ key, label: label ?? '', ...extra })
  }
  const busy = new Set(Object.keys(loading).map(k => k.split('::')[0]))
  const roots = new Map(project.folders.filter(f => f.status === 'available' && listings[node(f.id, [])] &&
    !busy.has(f.id) && !meta.nodeStyles[node(f.id, [])]?.hidden).map(f => [f.id, f.name]))
  const hiddenExts = new Set(meta.hiddenExts.map(ext => ext.toLowerCase()))
  function allowed(id: string, path: string[], kind: string) {
    return roots.has(id) && path.every((part, i) => {
      const dir = i < path.length - 1 || kind === 'folder'
      return !meta.nodeStyles[node(id, path.slice(0, i + 1))]?.hidden &&
        !excluded(part, dir, state.prefs.fileDisplay) &&
        (dir || !part.includes('.') || !hiddenExts.has(part.split('.').pop()!.toLowerCase()))
    })
  }
  const file = (path: FindPath, name: string) => {
    const { folderId, relPath } = path
    const k = node(folderId, relPath)
    const key = relPath.length ? 'node:' + k : 'folder:' + folderId
    add(key, [name], { paths: [path], fileName: true })
    add(key, [meta.nodeStyles[k]?.note], { paths: [path] })
  }
  // 从仍可达的根开始，只走当前画布已载入的层级。折叠和每层 28 项的绘制上限不影响命中。
  const visit = (folderId: string, parent: string[]) => {
    const key = node(folderId, parent)
    const data = listings[key]
    if (!data) return
    for (const entry of sortAndFilterEntries(data.entries, folderId, key, meta, false, !!data.page).entries) {
      if (entry.relPath.length !== parent.length + 1 || !allowed(folderId, entry.relPath, entry.kind)) continue
      file({ folderId, relPath: entry.relPath }, entry.name)
      if (entry.kind === 'folder') visit(folderId, entry.relPath)
    }
  }
  // 统一检索已提供画布对象 ID，无需重扫目录和人员。仍需核实卡片与关系端点。
  if (!exactKey) for (const [id, name] of roots) {
    file({ folderId: id, relPath: [] }, name)
    visit(id, [])
    // 备注本身就是已保存的画布内容。只在命中后定向补读祖先，不枚举未展开的目录。
    for (const entry of batches.get(id)?.entries ?? []) {
      const key = node(id, entry.relPath)
      const style = meta.nodeStyles[key]
      if (!style?.note || style.target?.stableId !== entry.stableId || !entry.relPath.length ||
          !allowed(id, entry.relPath, entry.kind)) continue
      add('node:' + key, [style.note], { paths: [{ folderId: id, relPath: entry.relPath, target: style.target }] })
    }
  }
  function resolve(target?: CanvasEndpoint): FindPath | undefined {
    if (!target || target.spaceId !== state.spaceId || target.projectId !== project.id) return
    const batch = batches.get(target.folderId)
    const entry = batch?.entries.find(e => e.stableId === target.stableId && e.kind === target.kind)
    if (!entry || !allowed(target.folderId, entry.relPath, target.kind)) return
    return { target, folderId: target.folderId, relPath: entry.relPath }
  }
  endpoints.set('project:' + project.id, {})
  add('project:' + project.id, [project.name, project.code])
  add('project-notes', [project.notes], { left: true })
  const placed = new Set<string>()
  for (const card of meta.freeCards) {
    const k = 'card:' + card.id
    if (card.refFolderId && !allowed(card.refFolderId, card.refRelPath ?? [], card.kind === 'pulled' ? 'folder' : 'file')) continue
    if (card.kind === 'reference') {
      const path = resolve(card.reference)
      if (!path) continue
      const verify = exactKey ? [path] : undefined
      endpoints.set(k, { verify })
      add(k, [path.relPath.at(-1) ?? roots.get(path.folderId)], { fileName: true, verify })
      const rows = referenceRows.get(card.id)
      if (rows?.folderId === path.folderId && rows.revision === state.revision &&
          rows.catalogRevision === batches.get(path.folderId)?.catalogRevision) {
        for (const row of rows.entries) {
          if (allowed(path.folderId, row.relPath, row.kind)) add(referenceRowKey(card.id, row.relPath), [row.name], { fileName: true })
        }
      }
    } else {
      if (card.kind === 'excerpt') continue
      if (card.kind === 'knowledge') {
        const page=state.knowledgePages.find(p=>p.id===card.refKnowledgeId&&!p.trashedAt)
        if(page){add(k,[page.title,page.content]);endpoints.set(k,{})}
        continue
      }
      if (card.kind === 'topic') placed.add(card.id)
      add(k, [card.title, ['note', 'text', 'url'].includes(card.kind) ? card.content : undefined], { fileName: !!card.refFolderId })
    }
    if (card.kind !== 'reference') endpoints.set(k, {})
  }
  for (const topic of meta.topics) {
    const k = 'topic:' + topic.id
    const topics = placed.has(topic.id) ? [] : [topic.id]
    endpoints.set(k, { topics })
    if (topics.length) add(k, [topic.name], { topics })
  }
  function endpoint(key: string, target?: CanvasEndpoint) {
    if (!key.startsWith('target:')) return endpoints.get(key)
    const path = resolve(target)
    if (path && key === 'target:' + target?.stableId) return { paths: [path] }
  }
  for (const link of meta.links) {
    if (link.hidden) continue
    const a = endpoint(link.fromKey, link.fromTarget)
    const b = endpoint(link.toKey, link.toTarget)
    if (!a || !b) continue
    const paths = [...(a.paths ?? []), ...(b.paths ?? [])]
    for (const path of paths) file(path, path.relPath.at(-1) ?? roots.get(path.folderId)!)
    add('relation:' + link.id, [link.label], {
      verify: exactKey ? [...paths, ...(a.verify ?? []), ...(b.verify ?? [])] : undefined,
      relationId: link.id, paths, topics: [...new Set([...(a.topics ?? []), ...(b.topics ?? [])])],
    })
  }
  if (exactKey) return hits
  const assigned = (state.contactAssignments ?? []).filter(a => a.projectId === project.id)
  for (const contact of state.contacts ?? []) {
    const roles = assigned.filter(a => a.contactId === contact.id).map(a => a.role)
    if (roles.length) add('contact:' + contact.id, [contact.name, contact.org, ...roles], { left: true })
  }
  for (const member of project.members) add('member:' + member.id, [member.name, member.note], { left: true })
  return hits
}

export function findBranches(paths: FindPath[] = []) {
  const branches = new Map<string, Set<string>>()
  for (const { folderId, relPath } of paths) {
    relPath.forEach((name, i) => {
      const key = node(folderId, relPath.slice(0, i))
      const names = branches.get(key) ?? new Set<string>()
      names.add(name)
      branches.set(key, names)
    })
  }
  return branches
}
