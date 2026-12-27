import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version, type HubFolderEntriesReply, type BranchOrder, type HubDirEntry } from './hub'

export type GroupBy = 'none' | 'type' | 'date' | 'tag' | 'version'
export type PageOptions = { groupBy: GroupBy; summaryOnly?: boolean; snapshotId?: string; offset?: number; groupKey?: string }
export type FolderQuery = PageOptions & {
  spaceId: string; projectId: string; folderId: string; relPath: string[]; expectedRevision: number
  showHidden?: boolean; includeName?: string; includeOrder?: boolean
}
export type Count = { key: string; label: string; count: number }
type Stats = {
  orderRootId?: string
  orderProof?: Pick<BranchOrder, 'root' | 'members'>
  snapshotId: string; scope: 'direct'; complete: boolean; fileCount: number; folderCount: number
  types: Count[]; groups: Count[]; offset: number; groupBy: GroupBy; groupKey: string | null; matchedCount: number
}
export type FolderPage = Stats & { summaryOnly: boolean; revision: number }
export type FolderListing = HubFolderEntriesReply & { page?: FolderPage }
export const folderPageSize = 200

const count = (n: number) => Number.isSafeInteger(n) && n >= 0
const buckets = (rows: Count[], total: number) => Array.isArray(rows) &&
  rows.every(b => b && typeof b.key === 'string' && !!b.key && typeof b.label === 'string' &&
    count(b.count) && b.count > 0 && b.count <= total) && new Set(rows.map(b => b.key)).size === rows.length

export async function hubFolderPage(session: string, query: FolderQuery,
  legacy: () => Promise<HubFolderEntriesReply>): Promise<FolderListing> {
  let raw: HubFolderEntriesReply & Stats
  try {
    raw = await invoke('hub_folder_page', { version, session, query })
  } catch (err) {
    // 只有 Tauri 明确报告旧宿主缺少该命令才降级。权限、修订和协议错误均不得重试旧读取。
    if (err === 'Command hub_folder_page not found' && !query.snapshotId && !query.includeOrder) return legacy()
    throw err
  }
  const { folderId, relPath, entries, totalCount, truncated, ...page } = raw
  const { offset, groupKey, fileCount, folderCount, matchedCount, groups, types } = page
  const end = query.summaryOnly ? 0 : Math.min(offset + folderPageSize, matchedCount)
  const n = end - offset
  if (folderId !== query.folderId || JSON.stringify(relPath) !== JSON.stringify(query.relPath) ||
      typeof page.snapshotId !== 'string' || !page.snapshotId || (query.snapshotId && page.snapshotId !== query.snapshotId) ||
      page.scope !== 'direct' || typeof page.complete !== 'boolean' || page.groupBy !== query.groupBy ||
      offset !== (query.offset ?? 0) || groupKey !== (query.groupKey ?? null) ||
      ![totalCount, fileCount, folderCount, matchedCount].every(count) || fileCount + folderCount !== totalCount ||
      !buckets(types, fileCount) || types.reduce((sum, b) => sum + b.count, 0) !== fileCount ||
      !buckets(groups, totalCount) || matchedCount !== (groupKey ? groups.find(b => b.key === groupKey)?.count : totalCount) ||
      !Array.isArray(entries) || truncated !== (end < matchedCount) ||
      (entries.length !== n && !(query.includeName && truncated && entries.length === n + 1 && entries[n]?.name === query.includeName)) ||
      entries.some(e => !e || !e.name || typeof e.name !== 'string' || !['file', 'folder'].includes(e.kind) ||
        JSON.stringify(e.relPath) !== JSON.stringify([...relPath, e.name])) ||
      new Set(entries.map(e => e.name)).size !== entries.length) throw { code: 'IDENTITY_CHANGED' }
  return { folderId, relPath, entries, totalCount, truncated,
    page: { ...page, revision: query.expectedRevision, summaryOnly: !!query.summaryOnly } }
}

export type BranchQuery = Pick<FolderQuery, 'spaceId' | 'projectId' | 'folderId' | 'expectedRevision' | 'relPath'>
export type OrderRow = HubDirEntry & { stableId: string }
export async function readBranch(session: string, scope: BranchQuery, active: () => boolean) {
  const query = { ...scope, groupBy: 'none', showHidden: false, summaryOnly: false } as const
  const unavailable = async (): Promise<never> => { throw { code: 'IDENTITY_CHANGED' } }
  const first = await hubFolderPage(session, { ...query, offset: 0, includeOrder: true }, unavailable)
  const proof = first.page?.orderProof
  const root = proof?.root
  if (!proof || !root || root.kind !== 'folder' || !root.catalogRevision || !Array.isArray(proof.members) ||
      proof.members.length !== first.totalCount || first.totalCount > 2000 || !first.page?.complete) return unavailable()
  const used = new Set<string>()
  for (const e of [root, ...proof.members]) {
    if (!e || e.projectId !== scope.projectId || e.spaceId !== scope.spaceId || e.folderId !== scope.folderId ||
        e.catalogRevision !== root.catalogRevision || !e.stableId || used.has(e.stableId)) return unavailable()
    used.add(e.stableId)
  }
  const rows: OrderRow[] = []
  let listing = first
  for (;;) {
    if (!active()) throw { code: 'CANCELLED' }
    if (!listing.page?.complete || listing.page.orderRootId !== root.stableId || listing.totalCount !== first.totalCount) return unavailable()
    for (const row of listing.entries) {
      const member = proof.members[rows.length]
      if (!member || row.rank !== rows.length + 1 || row.stableId !== member.stableId || row.kind !== member.kind) return unavailable()
      // 别名只用于核对文件身份，不能串到另一成员或覆盖手排编号。
      if (row.currentStableId !== undefined) {
        if (typeof row.currentStableId !== 'string' || !row.currentStableId.trim() || used.has(row.currentStableId)) return unavailable()
        used.add(row.currentStableId)
      }
      rows.push({ ...row, stableId: member.stableId })
    }
    if (!listing.truncated) break
    listing = await hubFolderPage(session, { ...query, offset: rows.length, snapshotId: first.page.snapshotId }, unavailable)
  }
  if (new Set(rows.map(row => row.name)).size !== first.totalCount) return unavailable()
  return { proof, rows }
}
