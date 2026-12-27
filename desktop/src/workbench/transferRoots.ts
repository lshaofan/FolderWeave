import type { HubLinkedFolder, HubState } from '../bridge/hub'
import type { TransferRoute } from '../bridge/hubTransfer'

// 只接受宿主提供的脱敏展示路径。旧数据中的绝对路径不得写进标题、按钮或错误提示。
function caption(folder: HubLinkedFolder) {
  const value = folder.displayPath
  return value && !/^(?:[\\/]|[A-Za-z]:)/.test(value) ? value : folder.name
}

export function transferRoots(state: Pick<HubState, 'projects'>) {
  const entries = state.projects.flatMap(p => p.folders.filter(f => f.status === 'available').map(f => ({
    projectId: p.id, folderId: f.id, label: p.name + ' · ' + caption(f),
  })))
  const counts = new Map<string, number>()
  const index = new Map<string, typeof entries[number]>()
  for (const root of entries) {
    const label = root.label.normalize('NFC')
    counts.set(label, (counts.get(label) ?? 0) + 1)
    index.set(root.folderId, root)
  }
  // 从 6 位起逐位延长冲突的后缀。依据工作空间内的授权而非页面排序生成。
  const suffixes = new Map<string, string>()
  let pending = [...index.keys()]
  for (let size = 6; pending.length; size++) {
    const seen = new Set<string>()
    const collisions = new Set<string>()
    for (const id of pending) {
      const suffix = id.slice(-size)
      if (seen.has(suffix)) collisions.add(suffix)
      seen.add(suffix)
      suffixes.set(id, suffix)
    }
    pending = pending.filter(id => collisions.has(id.slice(-size)))
  }
  const shortId = (id: string) => suffixes.get(id) ?? id
  const get = (route: TransferRoute) => {
    const root = index.get(route.folderId)
    return root?.projectId === route.projectId ? root : undefined
  }
  const path = (route: TransferRoute) => {
    const root = get(route)
    if (!root) return
    return '#' + shortId(root.folderId) + ' · ' + [root.label, ...route.relPath].join('/')
  }
  const ambiguous = (route: TransferRoute) => {
    const root = get(route)
    return !root || (counts.get(root.label.normalize('NFC')) ?? 0) > 1
  }
  return { path, ambiguous, shortId }
}
