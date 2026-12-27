import { invoke } from '@tauri-apps/api/core'
import {
  checkState,
  HUB_PROTOCOL_VERSION as version,
  type HubState,
  type HubResolvedTarget,
  type HubProject,
  type HubWriteGuard,
} from './hub'
import type { VersionProof } from './hubVersions'

type Inherit = { department: boolean; location: boolean; members: boolean }
export type SharingMode = 'follow' | 'fixed'
export type ProjectRelation = { parentId: string } & (
  | { op: 'create'; name: string; inherit: Inherit }
  | { op: 'attach'; projectId: string; inherit: Inherit }
  | { op: 'detach'; projectId: string }
  | ({ op: 'share'; projectId: string; groupId: string; mode: SharingMode } & VersionProof)
  | { op: 'unshare'; projectId: string; id: string }
)

export async function changeRelation(session: string, input: ProjectRelation, guard: HubWriteGuard) {
  const state = await checkState(
    invoke<HubState>('hub_project_relation', { session, version, input, guard }),
    guard.spaceId,
  )
  if (!state.relatedProjectId || (input.op !== 'create' && state.relatedProjectId !== input.projectId))
    throw { code: 'IDENTITY_CHANGED' }
  return state
}

export type PublicMaterial = {
  id: string
  mode: SharingMode
  groupId: string
  groupName: string | null
  status: 'available' | 'unavailable' | 'conflict' | 'noFinal'
  target: HubResolvedTarget | null
}
export async function readPublic(
  session: string,
  query: { spaceId: string; expectedRevision: number; projectId: string },
  parent: HubProject,
) {
  const { items } = await invoke<{ items: PublicMaterial[] }>('hub_project_public', { version, session, query })
  if (!Array.isArray(items) || new Set(items.map((i) => i.id)).size !== items.length)
    throw { code: 'IDENTITY_CHANGED' }
  return items.map((item): PublicMaterial => {
    const t = item.target
    if (!item.id || !item.groupId || !['follow', 'fixed'].includes(item.mode)) throw { code: 'IDENTITY_CHANGED' }
    if (
      item.status === 'available' &&
      t &&
      t.spaceId === query.spaceId &&
      t.revision === query.expectedRevision &&
      t.projectId === parent.id &&
      t.kind === 'file' &&
      t.stableId &&
      t.catalogRevision &&
      parent.folders.some((f) => f.id === t.folderId && f.status === 'available') &&
      Array.isArray(t.relPath) &&
      t.relPath.length &&
      t.relPath.every((n) => typeof n === 'string' && !!n && n !== '.' && n !== '..' && !n.includes('/'))
    )
      return item
    return {
      ...item,
      groupName: null,
      target: null,
      status: item.status === 'noFinal' || item.status === 'conflict' ? item.status : 'unavailable',
    }
  })
}
