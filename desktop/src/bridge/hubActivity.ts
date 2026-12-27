import { invoke } from '@tauri-apps/api/core'
import {
  checkState, HUB_PROTOCOL_VERSION as version, type HubState, type HubTodoTarget, type HubWriteGuard,
} from './hub'

export const activityKinds = ['project', 'stage', 'version', 'file', 'completion', 'review', 'delivery', 'manual'] as const
export type ActivityKind = typeof activityKinds[number]
export type ActivityScope = { spaceId: string; projectId: string; expectedRevision: number }
type ActivityQuery = ActivityScope & { from?: string; to?: string; kinds?: ActivityKind[] }
export type ReportFormat = 'markdown' | 'pdf' | 'docx'
export type ActivityEvent = {
  id: string; kind: ActivityKind; action: string; at: number; date: string; title: string; reason: string
  objectKind: 'project' | 'todo' | 'versionGroup' | 'transfer' | 'review' | 'delivery' | 'manual'
  objectId: string; revision: number | null; available: boolean; attachments: HubTodoTarget[]
  versionId: string | null; relatedEventId: string | null
}
export type ActivityView = { events: ActivityEvent[]; today: string }
export type ActivitySelection = HubTodoTarget & { catalogRevision: string }
export type ActivityInput = {
  projectId: string; title: string; reason: string; date?: string; relatedEventId?: string
  attachments: ActivitySelection[]
}
export type ActivityReport = { previewId: string; count: number; lines: string[]; suggestedName: string }
export type ActivityReview = { title: string; stage: string; submittedSnapshotId: string; round: number }

export async function readActivityToday(session: string, query: ActivityScope) {
  const result = await invoke<{ today: string }>('hub_activity_today', { version, session, query })
  if (typeof result?.today === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(result.today)) {
    const day = new Date(result.today + 'T00:00:00Z')
    if (Number.isFinite(day.getTime()) && day.toISOString().slice(0, 10) === result.today) return result
  }
  throw { code: 'DATE_UNAVAILABLE' }
}
export async function readActivity(session: string, query: ActivityQuery) {
  const result = await invoke<ActivityView>('hub_activity_read', { version, session, query })
  if (!Array.isArray(result?.events) || !/^\d{4}-\d{2}-\d{2}$/.test(result.today))
    throw { code: 'IDENTITY_CHANGED' }
  return result
}
export function addActivity(session: string, input: ActivityInput, guard: HubWriteGuard) {
  return checkState(invoke<HubState>('hub_activity_add', { version, session, input, guard }), guard.spaceId)
}
export function readActivityReview(session: string, query: ActivityScope & { eventId: string }) {
  return invoke<ActivityReview>('hub_activity_review_read', { version, session, query })
}
export async function previewActivityReport(session: string,
  query: ActivityQuery & { from: string; to: string; format: ReportFormat }) {
  const result = await invoke<ActivityReport>('hub_activity_report_preview', { version, session, query })
  if (!result?.previewId || !Number.isSafeInteger(result.count) || result.count < 0 ||
      !Array.isArray(result.lines) || result.lines.some(line => typeof line !== 'string'))
    throw { code: 'IDENTITY_CHANGED' }
  return result
}
export async function exportActivityReport(session: string, previewId: string, guard: HubWriteGuard) {
  const result = await invoke<{ saved: boolean; fileName: string }>('hub_activity_report_export',
    { version, session, input: { previewId }, guard })
  if (result?.saved !== true || typeof result.fileName !== 'string' || !/^[^/\\]+\.(md|pdf|docx)$/i.test(result.fileName))
    throw { code: 'IDENTITY_CHANGED' }
  return result.fileName
}
