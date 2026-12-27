import { invoke } from '@tauri-apps/api/core'
import { checkState, HUB_PROTOCOL_VERSION as version, type HubLibraryItem, type HubLibraryType, type HubState, type HubWriteGuard } from './hub'

export type LibraryScope = { spaceId: string; expectedRevision: number }
export type LibraryPick = { pickId: string; name: string }
export type LibraryChoice = {
  rowId: string; title: string; code: string; typeId: string; storageMode: HubLibraryItem['storageMode']
}
export type LibraryRow = Omit<LibraryChoice, 'storageMode'> & {
  relPath: string[]; size: number; duplicateOf: string | null; existingItemId: string | null; sameNameConflict: boolean
}
export type LibraryPreview = {
  previewId: string; sourceName: string; types: HubLibraryType[]; ignored: number; items: LibraryRow[]
}
export type LibraryImportInput = {
  previewId: string; managedPickId?: string; projectIds: string[]; items: LibraryChoice[]
}
export type LibraryReceipt = { rowId: string; itemId: string; status: 'created' | 'linked' | 'unchanged' }
type Origin = { rootName: string; relPath: string[]; status: 'current' | 'changed' | 'missing' }
export type LibrarySources = { sources: Origin[]; managed: Origin | null }
export type LibrarySave = (
  revision: number, send: (guard: HubWriteGuard) => Promise<HubState>, reject?: (code: string) => void,
) => Promise<boolean>

export function libraryPick(session: string, query: LibraryScope & { purpose: 'source' | 'managed'; drop?: boolean }) {
  return invoke<LibraryPick | null>('hub_library_pick', { version, session, query })
}

export function libraryPreview(session: string, query: LibraryScope & { sourcePickId: string }) {
  return invoke<LibraryPreview>('hub_library_import_preview', { version, session, query })
}

export async function libraryApply(session: string, input: LibraryImportInput, guard: HubWriteGuard) {
  const reply = await invoke<{ state: HubState; items: LibraryReceipt[] }>('hub_library_import_apply', {
    version, session, input, guard,
  })
  const state = await checkState(Promise.resolve(reply.state), guard.spaceId)
  if (!Array.isArray(reply.items) || !input.items.every(i => reply.items.some(row => row.rowId === i.rowId))) {
    throw new Error('Incomplete import receipt')
  }
  return { state, items: reply.items }
}

export async function librarySources(session: string, query: LibraryScope & { itemId: string }) {
  const result = await invoke<LibrarySources>('hub_library_sources', { version, session, query })
  if (!Array.isArray(result?.sources)) throw new Error('Invalid source information')
  return result
}
