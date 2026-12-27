import { taskProgress, type HubProject, type HubTodo } from '../../bridge/hub'
import { versionLabels } from '../versions/useVisibleVersions'
import type { ScheduleChange } from '../../bridge/hubSchedule'

// 只依据同一项目内的任务分配序号，不能因甘特额外展示项目行而改变编号。
export function taskLabels(tasks: { id: string; title: string }[]) {
  return versionLabels(tasks.map(({ id, title }) => ({ id, name: title })))
}

export const DAY = 86400000
export type Dates = { startDate: string | null; dueDate: string | null }
export type ScheduleRow = Dates & {
  kind: 'project' | 'todo'
  id: string
  title: string
  progress: number
  dependencies: string[]
  weight: number
  milestone: boolean
}
export type Edit = Partial<Pick<ScheduleRow, 'startDate' | 'dueDate' | 'weight' | 'dependencies' | 'milestone'>>
export const rowKey = ({ kind, id }: Pick<ScheduleRow, 'kind' | 'id'>) => kind + ':' + id
export const taskRow = (t: HubTodo): ScheduleRow => ({
  id: t.id,
  kind: 'todo',
  title: t.title,
  progress: taskProgress(t),
  startDate: t.startDate ?? null,
  dueDate: t.dueDate,
  dependencies: t.dependencies ?? [],
  weight: t.weight ?? 1,
  milestone: !!t.milestone,
})
export const projectRow = (p: HubProject): ScheduleRow => ({
  id: p.id,
  kind: 'project',
  title: p.name,
  progress: p.progress,
  startDate: p.startDate,
  dueDate: p.dueDate,
  dependencies: [],
  weight: 1,
  milestone: false,
})

export function scheduleChanges(rows: ScheduleRow[], edits: Map<string, Edit>) {
  const changes: ScheduleChange[] = []
  for (const row of rows) {
    const patch = edits.get(rowKey(row))
    if (!patch) continue
    const fields = Object.entries(patch).filter(
      ([key, v]) => JSON.stringify(v) !== JSON.stringify(row[key as keyof Edit]),
    )
    if (fields.length) changes.push({ kind: row.kind, id: row.id, ...Object.fromEntries(fields) })
  }
  return changes
}
export function dayShift(dates: Dates, days: number): Dates | undefined {
  if (
    !validDate(dates.startDate) ||
    !validDate(dates.dueDate) ||
    !Number.isSafeInteger(days) ||
    Math.abs(days) > 3000000
  )
    return
  const shift = (day: string | null) =>
    day ? new Date(Date.parse(day) + days * DAY).toISOString().slice(0, 10) : null
  const startDate = shift(dates.startDate),
    dueDate = shift(dates.dueDate)
  if (!validDate(startDate) || !validDate(dueDate)) return
  return { startDate, dueDate }
}
function validDate(date: string | null) {
  if (!date) return true
  const time = Date.parse(date)
  return (
    date >= '1970-01-01' &&
    date <= '9999-12-31' &&
    Number.isFinite(time) &&
    new Date(time).toISOString().slice(0, 10) === date
  )
}
export function invalid(row: ScheduleRow, zh: boolean) {
  if (
    !validDate(row.startDate) ||
    !validDate(row.dueDate) ||
    (row.startDate && row.dueDate && row.startDate > row.dueDate)
  )
    return zh
      ? '开始日期不能晚于截止日期，年份须在 1970–9999 之间。'
      : 'Start must not follow the due date. Use years 1970–9999.'
  if (row.milestone && !row.dueDate) return zh ? '里程碑需要截止日期。' : 'A milestone needs a due date.'
  if (!Number.isInteger(row.weight) || row.weight < 0 || row.weight > 10000)
    return zh ? '权重须为 0–10000 的整数。' : 'Enter a whole weight from 0 to 10000.'
  if (row.dependencies.length > 256) return zh ? '前置任务最多 256 项。' : 'Choose at most 256 predecessors.'
}
export const rangeLabel = (row: Dates) => [row.startDate ?? '—', row.dueDate ?? '—'].join(' – ')
export function message(code: unknown, zh: boolean) {
  switch (code) {
    case 'PROJECT_CYCLE':
      return zh
        ? '前置任务不能形成循环，请移除造成循环的依赖。'
        : 'Dependencies cannot form a cycle. Remove the circular link.'
    case 'INVALID_PREVIEW':
      return zh ? '预览与当前修改不一致，请重新预览。' : 'Preview does not match these edits. Preview again.'
    case 'SCHEDULE_CONFLICT':
      return zh
        ? '日期冲突，请先调整后继任务再预览。'
        : 'Date conflict. Adjust successor tasks first, then preview again.'
    case 'STALE_REVISION':
      return zh ? '工作台已变化，请刷新工作台后重新排期。' : 'Workspace changed. Refresh it and reschedule.'
    default:
      return zh
        ? '排期无法核实，请检查日期、任务和依赖后重试。'
        : 'Cannot verify schedule. Check dates, tasks and dependencies.'
  }
}

// 与本机 refresh_progress 一致，每层按直属子项目等权、四舍五入后再向上汇总。
export function projectedProgress(projects: HubProject[], projectId: string, rows: ScheduleRow[]) {
  const byId = new Map(projects.map((p) => [p.id, p]))
  let current = byId.get(projectId)
  if (current?.progressMode !== 'byWeight') return
  const labels = versionLabels(projects)
  let total = 0,
    weighted = 0
  for (const row of rows) {
    if (row.kind !== 'todo') continue
    total += row.weight
    weighted += row.weight * row.progress
  }
  let next = total ? Math.round(weighted / total) : 0
  const affected: { id: string; name: string; before: number; after: number }[] = []
  const seen = new Set<string>()
  const sums = new Map<string, { count: number; sum: number }>()
  for (const { parentId, progress } of projects) {
    if (!parentId) continue
    const input = sums.get(parentId) ?? { count: 0, sum: 0 }
    input.count++
    input.sum += progress
    sums.set(parentId, input)
  }
  while (current && !seen.has(current.id)) {
    seen.add(current.id)
    if (next === current.progress && current.id !== projectId) break
    affected.push({ id: current.id, name: labels.get(current.id)!, before: current.progress, after: next })
    if (!current.parentId || next === current.progress) break
    const parent: HubProject | undefined = byId.get(current.parentId)
    const siblings = sums.get(current.parentId)
    if (parent?.progressMode !== 'bySubprojects' || !siblings) break
    next = Math.round((siblings.sum - current.progress + next) / siblings.count)
    current = parent
  }
  return { total, affected }
}
