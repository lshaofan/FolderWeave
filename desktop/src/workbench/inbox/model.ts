import type { InboxItem, InboxReason, InboxRoot } from '../../bridge/hubInbox'
import type { HubProject } from '../../bridge/hub'

export const batchLimit = 100
export const watchLimit = 8
export type Root = InboxRoot & { name: string; available: boolean }
export const rootsOf = (projects: HubProject[]) => projects.flatMap(p => p.folders.map(f => ({
  projectId: p.id, folderId: f.id, name: p.name + ' / ' + f.name, available: f.status === 'available',
})))
export function topicsOf(project?: HubProject) {
  const meta = project?.canvasMeta
  if (!meta) return []
  const cards = meta.freeCards.filter(c => c.kind === 'topic')
  return [...cards.map(c => ({ key: 'card:' + c.id, name: c.title })),
    ...meta.topics.filter(t => !cards.some(c => c.id === t.id)).map(t => ({ key: 'topic:' + t.id, name: t.name }))]
}
export const reasons: Record<InboxReason, [string, string]> = {
  projectName: ['项目名称', 'Project name'], projectCode: ['项目编号', 'Project code'],
  department: ['部门', 'Department'], sourceProject: ['来源项目', 'Source project'],
}
export function problem(code: string, zh: boolean) {
  const messages: Record<string, [string, string]> = {
    NOT_FOUND: ['来源失联', 'Source missing'], AMBIGUOUS: ['来源身份有歧义', 'Ambiguous source'],
    ACCESS_DENIED: ['无权查看来源', 'Access denied'], UNBOUND: ['来源未授权或不可用', 'Source unavailable or not authorized'],
    IDENTITY_CHANGED: ['来源身份已变化', 'Source has changed'], VOLUME_OFFLINE: ['来源离线', 'Source offline'],
    STALE_SESSION: ['空间已切换', 'Workspace changed'], STALE_REVISION: ['资料已变化，请刷新后重新核对', 'Refresh to review the latest changes'],
    DUPLICATE_SOURCE: ['来源已在收集箱中', 'Source already collected'], INBOX_LIMIT: ['收集箱容量已满', 'Inbox capacity reached'],
    WATCH_LIMIT: ['此目录已监听或已达 8 个目录上限', 'Already watched or limit of 8 folders reached'],
    INVALID_INPUT: ['请核对输入和来源', 'Check the input and source'],
    IMAGE: ['请使用 6 MiB 内的有效 PNG 或 JPEG 图片', 'Use a valid PNG or JPEG up to 6 MiB'],
    EXTERNAL: ['请在授权目录中核对原件，不能仅按文件名收集', 'Verify the original in an authorized folder. A name alone is insufficient.'],
    TOO_MANY: ['每批最多 100 项', 'Select up to 100 items'],
    NO_ACCESS: ['目标项目未授权同一来源目录', 'Destination needs access to the same source folder'],
  }
  return messages[code]?.[zh ? 0 : 1] ?? (zh ? '无法核实，请刷新后再试' : 'Cannot verify. Refresh and try again.')
}
export function safeItem(item: InboxItem, roots: Root[]): InboxItem {
  if (!item.sourceFolderId || item.unavailable) return item
  const root = roots.find(r => r.folderId === item.sourceFolderId && r.projectId === item.sourceProjectId)
  return root?.available ? item : { ...item, unavailable: root ? 'VOLUME_OFFLINE' : 'ACCESS_DENIED',
    label: '', relPath: null, catalogRevision: null, suggestions: [], eligibleProjectIds: [] }
}
export function labelOf(item: InboxItem, roots: Root[], zh: boolean) {
  if (item.unavailable) return problem(item.unavailable, zh)
  if (!item.relPath) return item.label
  const root = roots.find(r => r.folderId === item.sourceFolderId && r.projectId === item.sourceProjectId)
  return [root?.name, ...item.relPath].join(' / ')
}
