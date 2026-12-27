import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version, checkState, type HubState, type HubWriteGuard, type HubTodoTarget } from './hub'

export type ContactSummary = { id: string; name: string; org?: string; title?: string; group?: string; tags: string[] }
export type ContactInput = Omit<ContactSummary, 'id'> & {
  id?: string; phone?: string; wechat?: string; email?: string; customFields: Record<string, string>
}
export type ProjectReview = { id: string; projectId: string; title: string; stage: string }
export type ContactDetail = ContactInput & {
  id: string; workspaceId: string
  reviews: Array<ProjectReview & { role: string; idUnique: boolean }>
}
export type ContactAssignment = {
  id: string; contactId: string; projectId: string; role: string; kind: 'file' | 'review' | 'project' | 'mention'
  target?: HubTodoTarget; reviewTitle?: string; reviewId?: string
}
export type AssignmentInput = Omit<ContactAssignment, 'id' | 'target'> & {
  id?: string; target?: HubTodoTarget & { catalogRevision: string }
}
type Scope = { spaceId: string; expectedRevision: number }
export type SaveContact = (
  revision: number, send: (guard: HubWriteGuard) => Promise<HubState>, reject?: (code: string) => void,
) => Promise<boolean>

export async function hubContactRead(session: string, query: Scope & { contactId: string }): Promise<ContactDetail> {
  const reply = await invoke<ContactDetail>('hub_contact_read', { version, session, query })
  if (reply?.workspaceId !== query.spaceId) throw { code: 'STALE_SESSION' }
  if (reply.id !== query.contactId) throw { code: 'IDENTITY_CHANGED' }
  const { name, org, title, group, phone, email, wechat, reviews, tags = [], customFields = {} } = reply
  if (typeof name !== 'string' || ![org, title, group, phone, email, wechat].every(v => v == null || typeof v === 'string') ||
    !Array.isArray(reviews) || !reviews.every(r => r && [r.id, r.projectId, r.title, r.stage, r.role].every(v => typeof v === 'string')) ||
    !Array.isArray(tags) || !tags.every(t => typeof t === 'string') || !customFields || typeof customFields !== 'object' ||
    Array.isArray(customFields) || !Object.values(customFields).every(v => typeof v === 'string')) throw { code: 'UNSUPPORTED_VERSION' }
  // 旧宿主没有唯一性证明时保留参与记录，但不能据此挂接指派。
  return { ...reply, tags, customFields, reviews: reviews.map(r => ({ ...r, idUnique: r.idUnique === true })) }
}

export async function hubContactReviews(session: string, query: Scope & { projectId: string }) {
  const items = await invoke<ProjectReview[]>('hub_contact_reviews', { version, session, query })
  if (!Array.isArray(items) || !items.every(r => r && r.projectId === query.projectId &&
    typeof r.id === 'string' && !!r.id && typeof r.title === 'string' && typeof r.stage === 'string') ||
    new Set(items.map(r => r.id)).size !== items.length) throw { code: 'IDENTITY_CHANGED' }
  return items
}

export function hubContactUpsert(session: string, input: ContactInput, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_contact_upsert', { version, session, input, guard }), guard.spaceId)
}
export function hubContactDelete(session: string, contactId: string, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_contact_delete', { version, session, contactId, guard }), guard.spaceId)
}

export function hubContactAssign(session: string, input: AssignmentInput, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_contact_assign', { version, session, input, guard }), guard.spaceId)
}
export function hubContactUnassign(session: string, assignmentId: string, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_contact_unassign', { version, session, assignmentId, guard }), guard.spaceId)
}

export type ContactFormat = 'csv' | 'vcard'
export type ImportSource = { format: ContactFormat; text: string }
export type ImportPreview = {
  previewId: string; added: number; duplicates: number
  rows: (Omit<ContactSummary, 'id'> & { duplicate: boolean })[]
}

export async function hubContactsImportPreview(session: string, query: Scope & ImportSource) {
  const reply = await invoke<ImportPreview>('hub_contacts_import_preview', { version, session, query })
  if (typeof reply?.previewId !== 'string' || !reply.previewId || !Array.isArray(reply.rows) ||
    !reply.rows.length || reply.rows.length > 2000 || !reply.rows.every(r => r && typeof r.name === 'string' &&
      typeof r.duplicate === 'boolean' && Array.isArray(r.tags)) ||
    reply.duplicates !== reply.rows.filter(r => r.duplicate).length || reply.added !== reply.rows.length - reply.duplicates) {
    throw { code: 'UNSUPPORTED_VERSION' }
  }
  return reply
}
export function hubContactsImport(session: string, input: ImportSource & { previewId: string }, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_contacts_import', { version, session, input, guard }), guard.spaceId)
}
type ExportQuery = Scope & { format: ContactFormat; includePrivate: boolean }
export type ExportPreview = { previewId: string; count: number; text: string }
export async function hubContactsExportPreview(session: string, query: ExportQuery) {
  const reply = await invoke<ExportPreview>('hub_contacts_export_preview', { version, session, query })
  if (typeof reply?.previewId !== 'string' || !reply.previewId || !Number.isSafeInteger(reply.count) ||
    reply.count < 1 || typeof reply.text !== 'string' || !reply.text) throw { code: 'UNSUPPORTED_VERSION' }
  return reply
}
export async function hubContactsExport(session: string, query: ExportQuery & { previewId: string }) {
  const reply = await invoke<{ count: number; bytesWritten: number } | null>('hub_contacts_export', { version, session, query })
  if (reply !== null && (!Number.isSafeInteger(reply?.count) || reply.count < 1 ||
    !Number.isSafeInteger(reply.bytesWritten) || reply.bytesWritten < 1)) throw { code: 'UNSUPPORTED_VERSION' }
  return reply
}
