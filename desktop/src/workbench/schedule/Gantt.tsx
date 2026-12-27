import { useRef, useState } from 'react'
import { Link2, Diamond } from 'lucide-react'
import { DAY, rangeLabel, rowKey, type Edit, type ScheduleRow } from './model'
import { ScheduleBar } from './ScheduleBar'

type Props = {
  rows: ScheduleRow[]
  zh: boolean
  selected: string
  label: (r: ScheduleRow) => string
  disabled: boolean
  readOnly: boolean
  choose: (r: ScheduleRow) => void
  edit: (row: ScheduleRow, patch: Edit) => void
  attach: (from: string, to: ScheduleRow) => void
}
export function Gantt({ rows, zh, label, selected, disabled, readOnly, choose, edit, attach }: Props) {
  const from = useRef<string | undefined>(undefined)
  const [over, setOver] = useState('')
  const dated = rows
    .flatMap((row) => [row.startDate, row.dueDate])
    .filter((d): d is string => !!d)
    .map((d) => Date.parse(d))
    .filter(Number.isFinite)
  let first = dated[0] ?? Date.now(),
    end = first
  for (const value of dated) {
    first = Math.min(first, value)
    end = Math.max(end, value)
  }
  const left = first - DAY * 2
  const days = Math.max(14, Math.ceil((end - left) / DAY) + 3)
  const pos = (day: string) => (100 * (Date.parse(day) - left)) / (DAY * days)
  const taskIndex = new Map(rows.flatMap((row, i) => (row.kind === 'todo' ? [[row.id, i] as const] : [])))
  const clear = () => {
    from.current = undefined
    setOver('')
  }
  return (
    <div className="gantt-scroll">
      <div className="gantt-header">
        <strong>{zh ? '项目与任务' : 'Project and tasks'}</strong>
        <div>
          {[0, 1, 2, 3].map((i) => (
            <span key={i}>{new Date(left + Math.floor((i * days) / 4) * DAY).toISOString().slice(0, 10)}</span>
          ))}
        </div>
      </div>
      <div className="gantt-body">
        <svg
          aria-hidden="true"
          className="gantt-wires"
          viewBox={'0 0 1000 ' + rows.length * 72}
          preserveAspectRatio="none"
        >
          {rows.flatMap((row, i) =>
            !row.startDate && !row.dueDate
              ? []
              : row.dependencies.map((id) => {
                  const j = taskIndex.get(id)
                  if (j === undefined || !rows[j]!.dueDate) return null
                  const x = pos(rows[j]!.dueDate!) * 10,
                    y = j * 72 + 36,
                    a = pos(row.startDate ?? row.dueDate!) * 10,
                    b = i * 72 + 36
                  return (
                    <path
                      key={JSON.stringify([id, i])}
                      d={
                        'M' +
                        x +
                        ' ' +
                        y +
                        ' H' +
                        (x + 12) +
                        ' V' +
                        (y + (b - y) / 2) +
                        ' H' +
                        (a - 12) +
                        ' V' +
                        b +
                        ' H' +
                        a +
                        ' m-8 -4 l8 4 -8 4'
                      }
                    />
                  )
                }),
          )}
        </svg>
        {rows.map((row) => {
          const key = rowKey(row),
            start = row.startDate ?? row.dueDate,
            due = row.dueDate ?? row.startDate
          const canDrop = () => !!from.current && row.kind === 'todo' && row.id !== from.current && !disabled
          return (
            <div
              className="gantt-row"
              key={key}
              data-selected={selected === key}
              data-drop={over === key}
              data-schedule-key={key}
              onDragOver={(e) => {
                if (canDrop()) {
                  e.preventDefault()
                  e.dataTransfer.dropEffect = 'link'
                  setOver(key)
                }
              }}
              onDrop={(e) => {
                if (canDrop()) {
                  e.preventDefault()
                  attach(from.current!, row)
                }
                clear()
              }}
            >
              <div className="gantt-label">
                <button
                  type="button"
                  className="gantt-choose"
                  aria-pressed={selected === key}
                  title={label(row)}
                  aria-label={(zh ? '编辑排期 · ' : 'Edit schedule · ') + label(row)}
                  onClick={() => choose(row)}
                >
                  <strong>{label(row)}</strong>
                  <span>{rangeLabel(row)}</span>
                  <span>
                    {row.progress}%{row.kind === 'todo' && ' · ' + (zh ? '权重 ' : 'Weight ') + row.weight}
                    {row.milestone && (zh ? ' · 里程碑' : ' · Milestone')}
                    {!!row.dependencies.length && ' · ' + (zh ? '前置 ' : 'After ') + row.dependencies.length}
                  </span>
                </button>
                {row.kind === 'todo' && !readOnly && (
                  <button
                    className="hub-icon-btn"
                    type="button"
                    title={zh ? '拉出依赖，拖到后继任务' : 'Drag to the successor'}
                    aria-label={(zh ? '拉出依赖 · ' : 'Link from · ') + label(row)}
                    draggable={!disabled}
                    disabled={disabled}
                    onDragStart={(e) => {
                      if (disabled) {
                        e.preventDefault()
                        return
                      }
                      from.current = row.id
                      e.dataTransfer.setData('application/x-folderweave-dependency', 'link')
                      e.dataTransfer.effectAllowed = 'link'
                    }}
                    onDragEnd={clear}
                    onClick={() => choose(row)}
                  >
                    <Link2 size={16} />
                  </button>
                )}
              </div>
              <div className="hub-timeline-track gantt-track">
                {start && due ? (
                  <ScheduleBar
                    title={label(row)}
                    dates={row}
                    days={days}
                    left={pos(start)}
                    width={Math.max(1, Math.min(100 - pos(start), pos(due) - pos(start) + 100 / days))}
                    disabled={disabled}
                    zh={zh}
                    onEdit={(dates) => edit(row, { startDate: dates.startDate, dueDate: dates.dueDate })}
                  />
                ) : !readOnly ? (
                  <button className="hub-btn" disabled={disabled} onClick={() => choose(row)}>
                    {zh ? '补排期' : 'Schedule'}
                  </button>
                ) : (
                  <small>{zh ? '未排期' : 'Unscheduled'}</small>
                )}
                {row.milestone && row.dueDate && (
                  <Diamond className="gantt-milestone" size={18} style={{ left: pos(row.dueDate) + '%' }} />
                )}
              </div>
            </div>
          )
        })}
      </div>
    </div>
  )
}
