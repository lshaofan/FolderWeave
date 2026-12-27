import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version } from './hub'

export const searchKinds = ['project', 'file', 'folder', 'contact', 'todo', 'knowledge', 'library', 'note',
  'topic', 'card', 'link', 'version', 'review', 'delivery'] as const
export type SearchKind = typeof searchKinds[number]
export type SearchHit = {
  hitId: string; kind: SearchKind; id: string; title: string; projectId: string | null; folderId: string | null
  relPath: string[] | null; catalogRevision: string | null; source: string; excerpt: string; ranges: [number, number][]
}
export type SearchJump = Pick<SearchHit, 'hitId' | 'id' | 'projectId' | 'kind' | 'folderId' | 'relPath' | 'catalogRevision'> & { revision: number; deliveredFinalId?: string; historicalVersionId?: string }
export type SearchReply = {
  spaceId: string; revision: number; jobId: string; generation: string; total: number; truncated: boolean
  partial: boolean; paused: boolean; hits: SearchHit[]
}
type Query = { spaceId: string; expectedRevision: number; jobId: string; expression: string; kind?: SearchKind }
const text = (v: unknown) => typeof v === 'string' && !!v
function valid(hit: SearchHit) {
  if (!hit || !text(hit.id) || !text(hit.hitId) || !searchKinds.includes(hit.kind) || typeof hit.title !== 'string' ||
    typeof hit.excerpt !== 'string' || typeof hit.source !== 'string' || !Array.isArray(hit.ranges) ||
    !hit.ranges.every(r => Array.isArray(r) && r.length === 2 && r.every(Number.isSafeInteger))) return false
  if (hit.kind === 'file' || hit.kind === 'folder') {
    return text(hit.projectId) && text(hit.folderId) && text(hit.catalogRevision) && Array.isArray(hit.relPath) &&
      (hit.kind === 'folder' || hit.relPath.length > 0) &&
      hit.relPath.every(p => text(p) && !['.', '..'].includes(p) && !/[\\/\0]/u.test(p))
  }
  return hit.folderId == null && hit.relPath == null && hit.catalogRevision == null &&
    (!['project', 'topic', 'card', 'link', 'version', 'review', 'delivery'].includes(hit.kind) || text(hit.projectId)) &&
    (hit.kind !== 'project' || hit.id === hit.projectId)
}
export async function searchHub(session: string, query: Query) {
  const view = await invoke<SearchReply>('hub_search', { version, session, query })
  if (!view || view.spaceId !== query.spaceId || view.jobId !== query.jobId || view.revision !== query.expectedRevision ||
    !text(view.generation) || !Array.isArray(view.hits) || view.hits.length > 100 || !Number.isSafeInteger(view.total) ||
    view.total < view.hits.length || view.truncated !== (view.total > view.hits.length) ||
    typeof view.partial !== 'boolean' || typeof view.paused !== 'boolean' || (view.paused && view.hits.length) ||
    view.hits.some(h => !valid(h) || (query.kind && h.kind !== query.kind)) ||
    new Set(view.hits.map(h => h.hitId)).size !== view.hits.length) throw { code: 'STALE_REVISION' }
  return view
}
export async function resolveHit(session: string, view: SearchReply, hit: SearchHit) {
  const resolved = await invoke<SearchHit>('hub_search_resolve', { version, session,
    jobId: view.jobId, generation: view.generation, hitId: hit.hitId })
  if (!valid(resolved) || resolved.hitId !== hit.hitId || resolved.kind !== hit.kind || resolved.id !== hit.id ||
    resolved.projectId !== hit.projectId || resolved.folderId !== hit.folderId || resolved.catalogRevision !== hit.catalogRevision ||
    JSON.stringify(resolved.relPath) !== JSON.stringify(hit.relPath)) throw { code: 'IDENTITY_CHANGED' }
  return resolved
}
export const cancelHubSearch = (session: string, jobId: string) =>
  invoke<boolean>('hub_search_cancel', { version, session, jobId })
