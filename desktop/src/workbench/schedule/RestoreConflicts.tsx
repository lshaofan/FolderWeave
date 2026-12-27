import { taskLabels } from './model'
import type { HubRemovedProject, HubTodo } from '../../bridge/hub'

export function needsRescheduling(project: HubRemovedProject) {
  return !!(project.scheduleConflicts?.length || project.missingMilestoneTodoIds?.length)
}

export function RestoreConflicts({
  removed,
  todos,
  zh,
}: {
  removed: HubRemovedProject
  todos: HubTodo[]
  zh: boolean
}) {
  if (!needsRescheduling(removed)) return null
  const tasks = todos.filter((t) => !t.projectId && t.kind === 'task')
  const byId = new Map(tasks.map((t) => [t.id, t]))
  const labels = taskLabels(tasks)
  const title = (id: string) => labels.get(id) ?? (zh ? '任务不可用' : 'Task unavailable')
  const open = (id: string, action: string) =>
    byId.has(id) ? (
      <button
        type="button"
        className="hub-btn hub-btn--sm"
        data-todo-row={id}
        data-todo-open={id}
        aria-label={action + ' · ' + title(id)}
      >
        {action}
      </button>
    ) : null
  return (
    <section className="schedule-restore">
      <strong>{zh ? '恢复前请先修正排期' : 'Update the schedule before restoring'}</strong>
      {removed.scheduleConflicts?.map((c) => (
        <div className="schedule-line" key={JSON.stringify([c.predecessorId, c.successorId])}>
          <span>
            {title(c.predecessorId)} · {c.predecessorDueDate} → {title(c.successorId)} · {c.successorStartDate} ·{' '}
            {zh ? '后继需顺延 ' + c.delayDays + ' 天' : 'Delay successor by ' + c.delayDays + ' days'}
          </span>
          {open(c.successorId, zh ? '调整后继' : 'Adjust successor')}
        </div>
      ))}
      {removed.missingMilestoneTodoIds?.map((id) => (
        <div key={id} className="schedule-line">
          <span>
            {title(id)} · {zh ? '里程碑缺少截止日期' : 'Milestone needs a due date'}
          </span>
          {open(id, zh ? '补截止日期' : 'Add due date')}
        </div>
      ))}
    </section>
  )
}
