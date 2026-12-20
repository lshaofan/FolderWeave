import { invoke } from '@tauri-apps/api/core'

export type VersionFile = { id: string; path: string[]; available: boolean }
export type VersionGroup = {
  id: string
  name: string
  members: string[]
  finalId: string | null
  history: { from: string | null; to: string | null; atMs: number }[]
}
export type VersionSuggestion = { name: string; members: string[] }
export type VersionsView = {
  version: 1
  revision: string
  canEdit: boolean
  files: VersionFile[]
  groups: VersionGroup[]
  suggestions: VersionSuggestion[]
}
export type VersionAction =
  | { op: 'create'; name: string; members: string[] }
  | { op: 'add'; groupId: string; members: string[] }
  | { op: 'setFinal'; groupId: string; recordId: string | null }
  | { op: 'remove'; groupId: string; recordId: string }

type VersionEdit = { revision: string; operationId: string; action: VersionAction }

const version = 1
export async function readVersions(session: string, cursor: string) {
  const view = await invoke<VersionsView>('versions_read', { version, session, cursor })
  if (view?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return view
}

export function editVersions(session: string, cursor: string, edit: VersionEdit) {
  return invoke<void>('versions_edit', { session, cursor, edit: { version, ...edit } })
}
