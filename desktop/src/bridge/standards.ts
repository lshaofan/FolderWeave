import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version, checkState, type HubLibraryItem, type HubState, type HubWriteGuard } from './hub'
import type { LibraryScope } from './libraryImport'

export type StandardPreview = {
  previewId: string; sourceName: string; items: HubLibraryItem[]
  createdCount: number; updatedCount: number; linkedSupersessions: number
}
export type StandardTarget = { kind: 'project'; projectId: string } | { kind: 'knowledge'; pageId: string; blockId: string }
export type StandardImpact = { itemId: string; chain: string[]; latestId: string | null; targets: StandardTarget[] }
export type StandardReminder = {
  itemId: string; reason: 'superseded' | 'obsolete' | 'expired' | 'expiring'
  daysUntilExpiry: number | null; impactCount: number
}
export function standardsPreview(session: string, query: LibraryScope & { text: string }) {
  return invoke<StandardPreview>('hub_standards_preview', { version, session, query })
}
export function standardsApply(session: string, previewId: string, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_standards_apply', { version, session, input: { previewId }, guard }), guard.spaceId)
}
export async function standardImpact(session: string, query: LibraryScope & { itemId: string }) {
  const reply = await invoke<StandardImpact>('hub_standard_impact', { version, session, query })
  if (reply?.itemId !== query.itemId || !reply.chain.includes(query.itemId)) throw { code: 'NOT_FOUND' }
  return reply
}
export function standardReplace(session: string, input: { itemId: string; replacementId: string; targets: StandardTarget[] }, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_standard_replace', { version, session, input, guard }), guard.spaceId)
}
export async function standardReminders(session: string, query: LibraryScope) {
  const reply = await invoke<{ today: string; items: StandardReminder[] }>('hub_standard_reminders', { version, session, query })
  if (!Array.isArray(reply?.items)) throw { code: 'INVALID_INPUT' }
  return reply
}
