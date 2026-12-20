import { invoke } from '@tauri-apps/api/core'
import type { FolderPage } from './folder'

export type Preview = {
  version: 1
  token: string
  project: { id: string; topic: string; formatVersion: number }
  canFork: boolean
  canRelocate: boolean
  recovery: boolean
}
export type Choice = 'fork' | 'relocate' | 'readOnly'

export async function previewIdentity(session: string, cursor: string) {
  const view = await invoke<Preview>('identity_preview', { version: 1, session, cursor })
  if (view?.version !== 1 || !view.token || !view.project?.topic || view.project.formatVersion !== 1 ||
      typeof view.canFork !== 'boolean' || typeof view.canRelocate !== 'boolean' || typeof view.recovery !== 'boolean')
    throw { code: 'UNSUPPORTED_VERSION' }
  return view
}

export async function applyIdentity(session: string, page: FolderPage, token: string, action: Choice) {
  const next = await invoke<FolderPage>('identity_apply', { version: 1, session, cursor: page.cursor, token, action })
  if (!next?.cursor || next.cursor === page.cursor || next.tabId !== page.tabId ||
      next.identity !== (action === 'readOnly' ? 'readOnly' : undefined))
    throw { code: 'STORAGE_CHANGED' }
  return next
}
