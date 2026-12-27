import { invoke } from '@tauri-apps/api/core'
import { checkState, HUB_PROTOCOL_VERSION as version, type HubState, type HubWriteGuard } from './hub'

export type HandoffScope = Omit<HubWriteGuard, 'operationId'>
export type HandoffTask = { todoId: string; role?: string; dueDate?: string | null; attachmentIds: string[] }
export type HandoffSelection = HandoffScope & { tasks: HandoffTask[]; projectIds: string[]; libraryIds: string[]; knowledgeIds: string[]; basePackageId?: string }
export type HandoffImport = HandoffScope & { text: string; roleMappings?: Record<string, string>; projectId?: string }
export type HandoffKind = 'full' | 'delta' | 'receipt'
export type HandoffItemKind = 'task' | 'project' | 'knowledge' | 'library'
export type HandoffAttachment = { id: string; name: string; size: number; sha256: string }
export type HandoffItem = { key: string; kind: HandoffItemKind; title: string; change: string; localTitle: string | null;
  localProjectId: string | null; localAssigneeId: string | null; localTaskId: string | null;
  sourceProjectKey?: string | null;
  role: string | null; dueDate: string | null; detail: string; attachments: HandoffAttachment[] }
export type HandoffPreview = { previewId: string; packageId: string; kind: HandoffKind; basePackageId: string | null; receiptFor: string | null;
  items: HandoffItem[]; warnings: string[]; canApply: boolean; alreadyImported: boolean; recoverExport: boolean; suggestedName: string }
export type HandoffHistoryItem = { key: string; kind: HandoffItemKind; localId: string | null; title: string; attachments: HandoffAttachment[] }
export type HandoffEntry = { packageId: string; kind: HandoffKind; basePackageId: string | null; receiptFor: string | null;
  direction: 'sent' | 'received'; createdAt: number; pending: boolean; rolledBack: boolean; items: HandoffHistoryItem[] }
export type HandoffWrite = { kind: 'export'; previewId: string; packageId: string } |
  { kind: 'apply'; previewId: string; packageId: string; keepBoth: boolean; recoverExport?: boolean } |
  { kind: 'abandon'; packageId: string } |
  { kind: 'attachment'; packageId: string; todoId: string; attachmentId: string }

export const handoffLimit = 24 * 1024 * 1024
let previewQueue = Promise.resolve()

// 交接命令共用一张宿主预览票据，跨页面也要按顺序处理。
export function runHandoffRequest<T>(work: () => Promise<T>) {
  const next = previewQueue.then(work)
  previewQueue = next.then(() => undefined, () => undefined)
  return next
}

function textOrNull(value: unknown) { return value === null || typeof value === 'string' }
function packageKind(value: unknown) { return value === 'full' || value === 'delta' || value === 'receipt' }
function itemKind(value: unknown) { return value === 'task' || value === 'project' || value === 'knowledge' || value === 'library' }
function leaf(value: unknown): value is string { return typeof value === 'string' && /^[^/\\\p{Cc}]+$/u.test(value) }
function attachments(items: HandoffAttachment[]) {
  return Array.isArray(items) && items.every(file => file && typeof file.id === 'string' && !!file.id && leaf(file.name) &&
    Number.isSafeInteger(file.size) && file.size > 0 && typeof file.sha256 === 'string' && /^[a-f0-9]{64}$/.test(file.sha256))
}

async function preview(command: string, session: string, query: HandoffScope) {
  const value = await invoke<HandoffPreview>(command, { version, session, query })
  if (!value || typeof value.previewId !== 'string' || !value.previewId || typeof value.packageId !== 'string' || !value.packageId ||
    !packageKind(value.kind) || !textOrNull(value.basePackageId) || !textOrNull(value.receiptFor) || !leaf(value.suggestedName) ||
    !/\.fwhandoff$/i.test(value.suggestedName) || typeof value.canApply !== 'boolean' || typeof value.alreadyImported !== 'boolean' ||
    typeof value.recoverExport !== 'boolean' || (value.recoverExport && command !== 'hub_handoff_import_preview') ||
    !Array.isArray(value.warnings) || value.warnings.some(item => typeof item !== 'string') || !Array.isArray(value.items) ||
    value.items.some(item => !item || typeof item.key !== 'string' || !itemKind(item.kind) || typeof item.title !== 'string' ||
      typeof item.change !== 'string' || !textOrNull(item.localTitle) || !textOrNull(item.role) || !textOrNull(item.dueDate) ||
      !textOrNull(item.localProjectId) || !textOrNull(item.localAssigneeId) || !textOrNull(item.localTaskId) ||
      typeof item.detail !== 'string' || !attachments(item.attachments)) || (value.recoverExport && value.items.length > 0) ||
    new Set(value.items.map(item => item.key)).size !== value.items.length) {
    throw { code: 'IDENTITY_CHANGED' }
  }
  const projectKeys = new Set(value.items.filter(item => item.kind === 'project' && item.change !== 'removed').map(item => item.key))
  if (value.items.some(item => item.sourceProjectKey != null && (typeof item.sourceProjectKey !== 'string' || !item.sourceProjectKey ||
    item.kind !== 'task' || item.change === 'removed' || item.localProjectId !== null || !projectKeys.has(item.sourceProjectKey)))) {
    throw { code: 'IDENTITY_CHANGED' }
  }
  return value
}

export const previewHandoff = (session: string, query: HandoffSelection) => preview('hub_handoff_preview', session, query)
export const previewHandoffImport = (session: string, query: HandoffImport) => preview('hub_handoff_import_preview', session, query)
export const previewHandoffReceipt = (session: string, query: HandoffScope & { packageId: string }) => preview('hub_handoff_receipt_preview', session, query)

export async function readHandoffHistory(session: string, query: HandoffScope) {
  const value = await invoke<{ entries: HandoffEntry[] }>('hub_handoff_history', { version, session, query })
  if (!Array.isArray(value?.entries) || value.entries.some(entry => !entry || typeof entry.packageId !== 'string' ||
    !entry.packageId || !packageKind(entry.kind) || !textOrNull(entry.basePackageId) || !textOrNull(entry.receiptFor) ||
    (entry.direction !== 'sent' && entry.direction !== 'received') || !Number.isSafeInteger(entry.createdAt) ||
    typeof entry.pending !== 'boolean' || typeof entry.rolledBack !== 'boolean' ||
    (entry.pending && entry.direction !== 'sent') || (entry.rolledBack && entry.direction !== 'received') ||
    !Array.isArray(entry.items) || entry.items.some(item => !item || typeof item.key !== 'string' || !itemKind(item.kind) ||
      typeof item.title !== 'string' || !textOrNull(item.localId) || !attachments(item.attachments))) ||
    new Set(value.entries.map(entry => entry.packageId)).size !== value.entries.length) throw { code: 'IDENTITY_CHANGED' }
  return value.entries
}

export async function writeHandoff(session: string, action: HandoffWrite, guard: HubWriteGuard) {
  if (action.kind === 'abandon') {
    await checkState(invoke<HubState>('hub_handoff_abandon', { version, session, guard, input: { packageId: action.packageId } }), guard.spaceId)
    return { kind: 'abandon' as const }
  }
  if (action.kind === 'apply') {
    const result = await invoke<{ state: HubState; packageId: string; alreadyImported: boolean }>('hub_handoff_apply', {
      version, session, guard, input: { previewId: action.previewId, keepBoth: action.keepBoth },
    })
    if (!result || result.packageId !== action.packageId || typeof result.alreadyImported !== 'boolean') throw { code: 'IDENTITY_CHANGED' }
    await checkState(Promise.resolve(result.state), guard.spaceId)
    return { kind: 'apply' as const, alreadyImported: result.alreadyImported }
  }
  const input = action.kind === 'attachment' ? { packageId: action.packageId, todoId: action.todoId, attachmentId: action.attachmentId }
    : { previewId: action.previewId }
  const result = await invoke<{ saved: boolean; fileName: string; packageId: string }>(
    action.kind === 'attachment' ? 'hub_handoff_attachment_export' : 'hub_handoff_export', { version, session, guard, input },
  )
  if (result?.saved !== true || result.packageId !== action.packageId || !leaf(result.fileName) ||
    (action.kind === 'export' && !/\.fwhandoff$/i.test(result.fileName))) throw { code: 'IDENTITY_CHANGED' }
  return { kind: 'save' as const, fileName: result.fileName }
}

export function readHandoffFile(file: File) {
  if (!/\.fwhandoff$/i.test(file.name) || !file.size) return Promise.reject({ code: 'BAD_FILE' })
  if (file.size > handoffLimit) return Promise.reject({ code: 'HANDOFF_LIMIT' })
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    const fail = () => reject({ code: 'BAD_FILE' })
    reader.onerror = reader.onabort = fail
    reader.onload = () => {
      if (!(reader.result instanceof ArrayBuffer)) return fail()
      if (reader.result.byteLength > handoffLimit) return reject({ code: 'HANDOFF_LIMIT' })
      // 待核补记按原 UTF-8 字节核对。保留 BOM，交给宿主按包格式判断。
      try { resolve(new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(reader.result)) } catch { fail() }
    }
    reader.readAsArrayBuffer(file)
  })
}
