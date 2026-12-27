import { invoke } from '@tauri-apps/api/core'
import { checkState, HUB_PROTOCOL_VERSION as version, type HubState, type HubWriteGuard } from './hub'
import type { VersionAction, VersionGroup, VersionSuggestion } from './versions'

export type VersionProof = { folderId: string; stableId: string; catalogRevision: string }
export type ProjectVersionFile = VersionProof & { relPath: string[]; modifiedMs: number | null; size: number | null }
export type ContinuationRecord = { baseId: string; recordId: string; reason: string; feedbackSource: string; atMs: number }
export type ProjectGroup = VersionGroup & {
  continuations?: ContinuationRecord[]
  memberStatus: Record<string, 'missing' | 'review'>
  source: 'project' | 'hub'; timeline: string[]; conflict: boolean; finalAvailable: boolean; deliveryId: string | null
}
export type ProjectSuggestion = VersionSuggestion & { reasons: ('name' | 'version' | 'date' | 'draft' | 'revision' | 'final')[] }
export type ProjectVersionsView = {
  spaceId: string; projectId: string; revision: number
  files: ProjectVersionFile[]; groups: ProjectGroup[]; suggestions: ProjectSuggestion[]
  unavailable: { folderId: string; code: string }[]
}

type Scope = { spaceId: string; projectId: string; expectedRevision: number; jobId: string }
type Page = ProjectVersionsView & { jobId: string; generation: string; offset: number; nextOffset: number | null }
export type VersionProgress = {
  version: 1; session: string; spaceId: string
  jobId: string; projectId: string; generation: string; sequence: number; scanned: number; state: 'running' | 'completed'
}

export function cancelVersionScan(session: string, jobId: string) {
  return invoke<boolean>('hub_versions_cancel', { version, session, jobId })
}

export function versionProgress(session: string, jobId: string) {
  return invoke<VersionProgress | null>('hub_versions_progress', { version, session, jobId })
}

export async function readProjectVersions(
  session: string, scope: Scope, signal?: AbortSignal, onGeneration?: (generation: string) => void,
) {
  const data: ProjectVersionsView = {
    projectId: scope.projectId, spaceId: scope.spaceId, revision: scope.expectedRevision,
    files: [], groups: [], suggestions: [], unavailable: [],
  }
  let offset = 0
  let generation: string | undefined
  for (;;) {
    signal?.throwIfAborted()
    const query = { ...scope, offset, ...(generation && { generation }) }
    const page: Page = await invoke<Page>('hub_versions_read', { version, session, query })
    signal?.throwIfAborted()
    if (page?.spaceId !== scope.spaceId || page.projectId !== scope.projectId || page.jobId !== scope.jobId ||
        page.offset !== offset || typeof page.generation !== 'string' || !page.generation ||
        (generation && page.generation !== generation)) throw { code: 'IDENTITY_CHANGED' }
    if (page.revision !== scope.expectedRevision) throw { code: 'STALE_REVISION' }
    if (!Array.isArray(page.files) || !Array.isArray(page.groups) || !Array.isArray(page.suggestions) ||
        !Array.isArray(page.unavailable)) throw { code: 'UNSUPPORTED_VERSION' }
    const count = page.files.length + page.groups.length + page.suggestions.length + page.unavailable.length
    if (count > 200 || (page.nextOffset !== null && (!count || page.nextOffset !== offset + count))) {
      throw { code: 'IDENTITY_CHANGED' }
    }
    if (!generation) onGeneration?.(page.generation)
    generation = page.generation
    data.files.push(...page.files)
    // 旧回复不含成员证据时，只能显示暂不可核实。
    data.groups.push(...page.groups.map(({ memberStatus = {}, ...group }) => ({ ...group, memberStatus })))
    data.suggestions.push(...page.suggestions)
    data.unavailable.push(...page.unavailable)
    if (page.nextOffset === null) break
    offset = page.nextOffset
  }
  // 版本组、建议和目录不可用信息可能在文件所在页之后才返回。
  const ids = new Set(data.files.map(f => f.stableId))
  const unavailable = new Set(data.unavailable.map(f => f.folderId))
  const verified = new Set(data.files.filter(f => !unavailable.has(f.folderId)).map(f => f.stableId))
  if (ids.size !== data.files.length || data.files.some(f => !f.stableId || !f.folderId || !f.catalogRevision ||
      !Array.isArray(f.relPath) || !f.relPath.length || !f.relPath.every(segment => typeof segment === 'string' && !!segment)) ||
      data.groups.some(g => !['hub', 'project'].includes(g.source) || !Array.isArray(g.members) ||
        !Array.isArray(g.timeline) || !Array.isArray(g.history) || g.timeline.length !== g.members.length ||
        new Set(g.timeline).size !== g.members.length || !g.timeline.every(id => g.members.includes(id)) ||
        !g.memberStatus || typeof g.memberStatus !== 'object' || Array.isArray(g.memberStatus) ||
        Object.entries(g.memberStatus).some(([id, status]) => !g.members.includes(id) || ids.has(id) ||
          (status !== 'missing' && status !== 'review')) ||
        typeof g.conflict !== 'boolean' || typeof g.finalAvailable !== 'boolean' ||
        (g.finalId !== null && (!g.finalId || !g.members.includes(g.finalId))) ||
        (g.finalAvailable && (!g.finalId || !verified.has(g.finalId))) ||
        (g.deliveryId !== null && (g.conflict || !g.finalAvailable || g.deliveryId !== g.finalId))) ||
      data.suggestions.some(s => !Array.isArray(s.members) || !Array.isArray(s.reasons) || !s.members.every(id => ids.has(id)))) {
    throw { code: 'IDENTITY_CHANGED' }
  }
  for (const group of data.groups) {
    const receipts = group.continuations ?? []
    if (!Array.isArray(receipts) || new Set(receipts.map(r => r?.recordId)).size !== receipts.length ||
        receipts.some(r => !r || group.source !== 'hub' || group.conflict || r.baseId === r.recordId ||
          ![r.baseId, r.recordId].every(id => verified.has(id) && group.members.includes(id)) ||
          typeof r.reason !== 'string' || !r.reason.trim() || [...r.reason].length > 512 ||
          typeof r.feedbackSource !== 'string' || [...r.feedbackSource].length > 256 ||
          !Number.isSafeInteger(r.atMs) || r.atMs < 0)) throw { code: 'IDENTITY_CHANGED' }
  }
  return data
}

export function editProjectVersions(
  session: string, projectId: string, action: VersionAction, selections: VersionProof[], guard: HubWriteGuard,
) {
  return checkState(invoke<HubState>('hub_versions_edit', {
    version, session, input: { projectId, action, selections }, guard,
  }), guard.spaceId)
}
