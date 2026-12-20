import { invoke } from '@tauri-apps/api/core'
import { readGraph, type CaptureFormat, type ContentFormat } from './graph'

export type InboxState = 'pending' | 'classified' | 'ignored'
export type InboxItem = { id: string; state: InboxState; format: CaptureFormat; label: string; category?: string }
export type InboxView = { version: 1; revision: string; canEdit: boolean; watching: string[]; items: InboxItem[] }
export type InboxEdit =
  | { op: 'capture'; format: ContentFormat; content: string }
  | { op: 'source'; tabId: string; recordId: string }
  | { op: 'classify'; ids: string[]; category: string }
  | { op: 'ignore' | 'restore'; ids: string[] }
  | { op: 'reference'; ids: string[]; cursor: string; canvasId: string; graphRevision: string; parent?: string; generation?: string }
  | { op: 'watch'; tabId: string; enabled: boolean }

export async function readInbox(session: string) {
  return checked(await invoke<InboxView>('inbox_current', { version: 1, session }))
}

export async function applyInbox(session: string, revision: string, edit: InboxEdit) {
  return checked(await invoke<InboxView>('inbox_apply', { version: 1, session, revision, edit }))
}

function checked<T extends { version: 1 }>(reply: T): T {
  if (reply?.version !== 1) throw { code: 'UNSUPPORTED_VERSION' }
  return reply
}

export type SourceEntry = { id: string; path: string[]; kind: 'file' | 'folder' }
export async function inboxSources(session: string, tabId: string, name: string, kind: SourceEntry['kind']) {
  return checked(await invoke<{ version: 1; entries: SourceEntry[] }>('inbox_sources', { version: 1, session, tabId, name, kind })).entries
}

export async function readInboxDestination(session: string, cursor: string, canvasId: string) {
  return readGraph({ session, cursor, canvasId })
}
