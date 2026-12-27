import type { SchedulePreview } from '../../bridge/hubSchedule'
import type { HubProject } from '../../bridge/hub'
import { projectedProgress, rowKey, rangeLabel, type ScheduleRow } from './model'

export function ScheduleReview({
  source,
  rows,
  preview,
  zh,
  label,
  adjust,
  projects,
}: {
  projects: HubProject[]
  source: ScheduleRow[]
  rows: ScheduleRow[]
  preview: SchedulePreview
  zh: boolean
  label: (row: ScheduleRow) => string
  adjust: (id: string) => void
}) {
  const byKey = new Map(rows.map((row, i) => [rowKey(row), { row, original: source[i]! }]))
  const task = (id: string) => {
    const row = byKey.get('todo:' + id)?.row
    return row ? label(row) : '—'
  }
  const changed = new Set(preview.changes.map(rowKey))
  const affected = rows.filter(
    (row) =>
      row.kind === 'todo' && !changed.has(rowKey(row)) && row.dependencies.some((id) => changed.has('todo:' + id)),
  )
  const describe = (row: ScheduleRow) => row.dependencies.map(task).join('、') || '—'
  const changedWeights = preview.changes.some((change) => change.weight !== undefined)
  const projection = changedWeights ? projectedProgress(projects, source[0]!.id, rows) : undefined
  return (
    <div className="schedule-review">
      {changedWeights &&
        (projection ? (
          <section>
            <h2>{zh ? '预计项目进度' : 'Estimated project progress'}</h2>
            <p>
              {projection.total === 0
                ? zh
                  ? '总权重为 0，项目进度按 0% 计算。'
                  : 'Total weight is zero. Project progress is 0%.'
                : (zh ? '总权重 ' : 'Total weight ') + projection.total}
            </p>
            {projection.affected.map(({ id, name, before, after }, index) => (
              <div key={id}>
                {name} · {before}% → {after}%
                {index > 0 && (zh ? ' · 按直属子项目平均' : ' · Average of direct subprojects')}
              </div>
            ))}
          </section>
        ) : (
          <p>
            {zh
              ? '本项目不按权重计算进度，更改权重不改变项目进度。'
              : 'This project does not use weighted progress. Changing weights will not affect its progress.'}
          </p>
        ))}
      <ScheduleConflicts conflicts={preview.conflicts} task={task} zh={zh} adjust={adjust} />
      <h2>
        {zh ? '待更改' : 'Changes'} · {preview.changes.length}
      </h2>
      {preview.changes.map((change) => {
        const { row, original } = byKey.get(rowKey(change))!
        return (
          <div className="schedule-review-row" key={rowKey(row)}>
            <strong>
              {change.kind === 'project' ? (zh ? '项目' : 'Project') : zh ? '任务' : 'Task'} · {label(row)}
            </strong>
            <div>
              {rangeLabel(original)}
              {(change.startDate !== undefined || change.dueDate !== undefined) && ' → ' + rangeLabel(row)}
            </div>
            {change.weight !== undefined && (
              <div>
                {zh ? '权重' : 'Weight'} · {original.weight} → {row.weight}{' '}
                {row.weight === 0 && (zh ? '不计入加权进度' : 'Excluded from weighted progress')}
              </div>
            )}
            {change.milestone !== undefined && (
              <div>
                {row.milestone ? (zh ? '设为里程碑' : 'Set milestone') : zh ? '取消里程碑' : 'Remove milestone'}
              </div>
            )}
            {change.dependencies && (
              <div>
                {zh ? '前置任务' : 'Predecessors'} · {describe(original)} → {describe(row)}
              </div>
            )}
          </div>
        )
      })}
      {affected.length > 0 && (
        <section>
          <h2>{zh ? '关联后继 · 不自动改期' : 'Linked successors · dates unchanged'}</h2>
          {affected.map((row) => (
            <div key={row.id}>
              {label(row)} · {rangeLabel(row)}
            </div>
          ))}
        </section>
      )}
    </div>
  )
}

export function ScheduleConflicts({
  conflicts,
  task,
  zh,
  adjust,
}: {
  conflicts: SchedulePreview['conflicts']
  task: (id: string) => string
  zh: boolean
  adjust?: ((id: string) => void) | undefined
}) {
  if (!conflicts.length) return null
  return (
    <section role="alert">
      <h2>{zh ? '日期冲突，请先调整后继任务' : 'Date conflict. Adjust the successor first.'}</h2>
      {conflicts.map((c) => (
        <div className="schedule-line" key={JSON.stringify([c.predecessorId, c.successorId])}>
          <span>
            {task(c.predecessorId)} · {c.predecessorDueDate} → {task(c.successorId)} · {c.successorStartDate} ·{' '}
            {zh ? '后继需顺延 ' + c.delayDays + ' 天' : 'Delay successor by ' + c.delayDays + ' days'}
          </span>
          {adjust && (
            <button className="hub-btn" onClick={() => adjust(c.successorId)}>
              {zh ? '调整后继' : 'Adjust successor'}
            </button>
          )}
        </div>
      ))}
    </section>
  )
}
