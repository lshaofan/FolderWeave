import { invoke } from '@tauri-apps/api/core'

export type SharingView =
  | { state: 'local' | 'unverified' | 'available'; editor: null; generation: null }
  | { state: 'busy'; editor: string; generation: null }
  | { state: 'editing'; editor: string; generation: string }

export function canWrite(view: SharingView | null) {
  return view?.state === 'local' || view?.state === 'editing'
}

export function validEditor(editor: string) {
  return !!editor.trim() && [...editor.trim()].length <= 40 && !/[\p{Cc}\p{Cs}]/u.test(editor)
}

type Action = { type: 'status' } | { type: 'acquire'; editor: string } | { type: 'release'; generation: string }

export async function sharing(session: string, cursor: string, action: Action): Promise<SharingView> {
  const { type, ...args } = action
  const value = await invoke<SharingView>('sharing_' + type, { session, cursor, ...args })
  switch (value?.state) {
    case 'local': case 'unverified': case 'available':
      if (value.editor === null && value.generation === null) return value
      break
    case 'busy': case 'editing':
      if (typeof value.editor !== 'string' || !validEditor(value.editor)) break
      if (value.state === 'busy' ? value.generation === null :
        typeof value.generation === 'string' && /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(value.generation)) return value
  }
  throw { code: 'READ_ONLY' }
}
