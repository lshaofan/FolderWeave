import { invoke } from '@tauri-apps/api/core'
import { checkState, HUB_PROTOCOL_VERSION as version, type HubState, type HubWriteGuard } from './hub'

export type ScheduleChange = {
  kind: 'project' | 'todo'
  id: string
  startDate?: string | null
  dueDate?: string | null
  dependencies?: string[]
  milestone?: boolean
  weight?: number
}
export type ScheduleConflict = {
  predecessorId: string
  successorId: string
  predecessorDueDate: string
  successorStartDate: string
  delayDays: number
}
export type SchedulePreview = { previewId: string; changes: ScheduleChange[]; conflicts: ScheduleConflict[] }

export async function previewSchedule(
  session: string,
  query: { spaceId: string; expectedRevision: number; changes: ScheduleChange[] },
) {
  const preview = await invoke<SchedulePreview>('hub_schedule_preview', { session, version, query })
  // 回执必须与本次逐项编辑相同，包括缺省和明确清空的区别。字段顺序由宿主决定。
  if (
    !preview?.previewId ||
    !Array.isArray(preview.changes) ||
    preview.changes.length !== query.changes.length ||
    preview.changes.some((value, i) => {
      const requested = query.changes[i]!
      return (
        !value ||
        Object.keys(value).length !== Object.keys(requested).length ||
        Object.entries(requested).some(
          ([key, v]) => JSON.stringify(v) !== JSON.stringify(value[key as keyof ScheduleChange]),
        )
      )
    }) ||
    !Array.isArray(preview.conflicts) ||
    preview.conflicts.some(
      (c) =>
        !c?.predecessorId ||
        !c.successorId ||
        !c.predecessorDueDate ||
        !c.successorStartDate ||
        !Number.isSafeInteger(c.delayDays) ||
        c.delayDays < 1,
    )
  )
    throw { code: 'INVALID_PREVIEW' }
  return preview
}
export function applySchedule(session: string, { previewId, changes }: SchedulePreview, guard: HubWriteGuard) {
  return checkState(
    invoke<HubState>('hub_schedule_apply', { version, session, input: { previewId, changes }, guard }),
    guard.spaceId,
  )
}
