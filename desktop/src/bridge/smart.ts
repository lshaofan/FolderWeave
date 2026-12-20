import { invoke } from '@tauri-apps/api/core'

export type SmartFolder = { id: string; name: string; query: string }
export type SmartView = { version: 1; revision: string; canEdit: boolean; folders: SmartFolder[] }
export type SmartEdit =
  | { action: 'create'; name: string; query: string }
  | { action: 'update'; id: string; name: string; query: string }
  | { action: 'remove'; id: string }

export async function readSmart(session: string, change?: { revision: string; edit: SmartEdit }) {
  const view = change
    ? await invoke<SmartView>('smart_apply', { version: 1, session, edit: { revision: change.revision, ...change.edit } })
    : await invoke<SmartView>('smart_current', { version: 1, session })
  if (view.version !== 1) throw { code: 'INCOMPATIBLE_HOST' }
  return view
}
