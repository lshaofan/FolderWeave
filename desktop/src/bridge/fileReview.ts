import { invoke } from '@tauri-apps/api/core'

export type FileReviewItem = {
  id: string
  path: string[]
  kind: 'file' | 'folder'
  state: 'present' | 'missing' | 'replaced' | 'replacement' | 'disconnected' | 'hardLink'
  available: boolean
  canTarget: boolean
}

export type FileReviewView = {
  version: 1
  revision: string
  canReconnect: boolean
  items: FileReviewItem[]
  history: { from: string[]; to: string[]; kind: 'renamed' | 'reconnected' }[]
  historyLimited?: boolean
}

const version = 1

export async function readFileReview(session: string, cursor: string) {
  const view = await invoke<FileReviewView>('file_review', { version, session, cursor })
  if (view?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return view
}

export function reconnectFile(session: string, cursor: string, revision: string, source: string, target: string) {
  return invoke<void>('file_reconnect', { version, session, cursor, revision, source, target })
}

export async function compareFiles(session: string, cursor: string, revision: string, source: string, target: string) {
  const result = await invoke<{ version: 1; sameContent: boolean }>('file_compare', { version, session, cursor, revision, source, target })
  if (result?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return result
}
