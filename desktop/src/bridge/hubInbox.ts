import { invoke } from '@tauri-apps/api/core'
import { checkState, HUB_PROTOCOL_VERSION as version, type HubState, type HubTodoTarget, type HubWriteGuard } from './hub'

export type InboxCaptureFormat = 'png' | 'jpeg' | 'text' | 'link' | 'code' | 'rich'
export type InboxSource = HubTodoTarget & { catalogRevision: string }
export type InboxRoot = { projectId: string; folderId: string }
export type InboxPlacement = { projectId: string; topicKey: string; cardId: string }
export type InboxReason = 'projectName' | 'projectCode' | 'department' | 'sourceProject'
export type InboxItem = {
  id: string
  state: 'pending' | 'classified' | 'ignored'
  format: InboxCaptureFormat | 'file' | 'folder'
  label: string
  addedAt: number
  sourceProjectId: string | null
  sourceFolderId: string | null
  relPath: string[] | null
  catalogRevision: string | null
  unavailable: string | null
  suggestions: { projectId: string; reasons: InboxReason[] }[]
  eligibleProjectIds: string[]
  placed: InboxPlacement | null
}
export const inboxPageLimit = 2000
export type InboxView = { spaceId: string; revision: number; total: number; items: InboxItem[]; watching: InboxRoot[] }
export type InboxEdit =
  | { op: 'capture'; format: InboxCaptureFormat; content: string }
  | { op: 'source'; selections: InboxSource[] }
  | { op: 'ignore' | 'restore'; ids: string[] }
  | { op: 'reference'; projectId: string; topicKey: string; items: { id: string; catalogRevision?: string }[]; x: number; y: number }

const text = (v: unknown) => typeof v === 'string' && !!v
function validItem(item: InboxItem) {
  if (!item || !text(item.id) || !['pending', 'classified', 'ignored'].includes(item.state) ||
      !['text', 'code', 'rich', 'link', 'png', 'jpeg', 'file', 'folder'].includes(item.format) ||
      typeof item.label !== 'string' || !Number.isSafeInteger(item.addedAt) ||
      !Array.isArray(item.suggestions) || !Array.isArray(item.eligibleProjectIds) ||
      !item.eligibleProjectIds.every(text) || !item.suggestions.every(s => s && text(s.projectId) &&
        Array.isArray(s.reasons) && s.reasons.every(r => ['projectName', 'projectCode', 'department', 'sourceProject'].includes(r)))) return false
  // 真实文件归类只登记私有批次，没有画布卡片。
  if (item.placed ? item.state !== 'classified' || ![item.placed.cardId, item.placed.projectId, item.placed.topicKey].every(text)
    : item.state === 'classified' && (item.format !== 'file' || item.placed !== null)) return false
  if (item.format !== 'file' && item.format !== 'folder') return item.relPath == null && item.catalogRevision == null
  if (!text(item.sourceProjectId) || !text(item.sourceFolderId)) return false
  if (item.unavailable != null) return text(item.unavailable) && !item.label && item.relPath == null &&
    item.catalogRevision == null && !item.suggestions.length && !item.eligibleProjectIds.length
  return text(item.catalogRevision) && Array.isArray(item.relPath) && item.relPath.length > 0 &&
    item.relPath.every(part => text(part) && part !== '.' && part !== '..' && !part.includes('/')) &&
    item.label === item.relPath.at(-1)
}

export async function hubInboxRead(session: string, query: { spaceId: string; expectedRevision: number; offset?: number }) {
  const reply = await invoke<InboxView>('hub_inbox_read', { version, session, query })
  if (reply?.spaceId !== query.spaceId) throw { code: 'STALE_SESSION' }
  if (reply.revision !== query.expectedRevision) throw { code: 'STALE_REVISION' }
  if (!Array.isArray(reply.items) || reply.items.length > inboxPageLimit || !reply.items.every(validItem) ||
      new Set(reply.items.map(item => item.id)).size !== reply.items.length || !Array.isArray(reply.watching) ||
      !reply.watching.every(w => w && text(w.projectId) && text(w.folderId))) throw { code: 'UNSUPPORTED_VERSION' }
  const end = (query.offset ?? 0) + reply.items.length
  const total = reply.total ?? end
  if (!Number.isSafeInteger(total) || total < end || (end < total && !reply.items.length)) {
    throw { code: 'UNSUPPORTED_VERSION' }
  }
  return { ...reply, total }
}

export function hubInboxEdit(session: string, input: InboxEdit, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_inbox_edit', { version, session, input, guard }), guard.spaceId)
}

export function hubInboxWatch(session: string, root: InboxRoot, enabled: boolean, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_inbox_watch', {
    version, session, projectId: root.projectId, folderId: root.folderId, enabled, guard,
  }), guard.spaceId)
}
