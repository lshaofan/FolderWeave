import { useLayoutEffect, useRef, useState } from 'react'
import { ArrowLeft } from 'lucide-react'
import { errorCode } from '../../bridge/errors'
import type { HubState, HubProject, HubWriteGuard } from '../../bridge/hub'
import { applySchedule, previewSchedule, type SchedulePreview } from '../../bridge/hubSchedule'
import {
  invalid,
  message,
  projectRow,
  taskRow,
  taskLabels,
  rowKey,
  scheduleChanges,
  type Edit,
  type ScheduleRow,
} from './model'
import { Gantt } from './Gantt'
import { ScheduleReview, ScheduleConflicts } from './ScheduleReview'
import { progressBasis } from '../ProjectFields'
import './schedule.css'

export type ScheduleAccess = {
  session: string
  busy: boolean
  blocked: boolean
  epoch: number
  readOnly: boolean
  zh: boolean
  save: (
    revision: number,
    send: (guard: HubWriteGuard) => Promise<HubState>,
    reject?: (code: string) => void,
  ) => Promise<boolean>
  onStale: () => void
  onExpired: () => void
}
export type ProjectPlan = { project: HubProject; revision: number; epoch: number; dates: Edit }
type Props = ScheduleAccess & { state: HubState; project?: HubProject; plan?: ProjectPlan; close: () => void }

export function Schedule({
  state,
  project,
  plan,
  session,
  busy,
  blocked,
  epoch,
  readOnly,
  zh,
  save,
  onStale,
  onExpired,
  close,
}: Props) {
  const base = project ?? plan!.project
  const source = [
    projectRow(base),
    ...(project ? state.todos.filter((t) => t.kind === 'task' && t.projectId === project.id).map(taskRow) : []),
  ]
  const [start, setStart] = useState({ revision: plan?.revision ?? state.revision, epoch: plan?.epoch ?? epoch })
  const [edits, setEdits] = useState(() => new Map<string, Edit>(plan ? [[rowKey(source[0]!), plan.dates]] : []))
  const [selection, select] = useState(rowKey(source[1] ?? source[0]!))
  const [preview, setPreview] = useState<SchedulePreview>()
  const [checking, setChecking] = useState(false)
  const [error, setError] = useState('')
  const [saved, showSaved] = useState(false)
  const generation = useRef(0)
  const page = useRef<HTMLElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  const rows = source.map((row) => ({ ...row, ...edits.get(rowKey(row)) }))
  const current = rows.find((r) => rowKey(r) === selection) ?? rows[0]!
  const changed = scheduleChanges(source, edits)
  const stale = start.revision !== state.revision || start.epoch !== epoch
  const disabled = readOnly || busy || blocked || stale || checking
  const tasks = rows.filter((r) => r.kind === 'todo')
  const predecessors = new Map(tasks.map((t) => [t.id, t]))
  const labels = taskLabels(tasks)
  const projectLabel = [...labels.values()].includes(base.name)
    ? (zh ? '项目 · ' : 'Project · ') + base.name
    : base.name
  const label = (row: ScheduleRow) => (row.kind === 'project' ? projectLabel : (labels.get(row.id) ?? row.title))
  const existing =
    state.scheduleConflicts?.filter((c) => {
      const successor = predecessors.get(c.successorId)
      return (
        predecessors.get(c.predecessorId)?.dueDate === c.predecessorDueDate &&
        successor?.dependencies.includes(c.predecessorId) &&
        (successor.startDate ?? successor.dueDate) === c.successorStartDate
      )
    }) ?? []
  const adjustment = useRef<string | undefined>(undefined)
  const adjust = (id: string) => {
    adjustment.current = id
    select('todo:' + id)
    setPreview(undefined)
    if (!preview && selection === 'todo:' + id) focusDate()
  }
  function focusDate() {
    const id = adjustment.current
    if (!id) return
    const dueOnly = predecessors.get(id)?.startDate === null
    const fields = page.current?.querySelectorAll<HTMLInputElement>('.schedule-editor input[type=date]')
    fields?.[dueOnly ? 1 : 0]?.focus()
    adjustment.current = undefined
  }
  const invalidRow = rows.find((r) => edits.has(rowKey(r)) && invalid(r, zh))
  const warning = stale
    ? message('STALE_REVISION', zh)
    : invalidRow
      ? label(invalidRow) + ' · ' + invalid(invalidRow, zh)
      : changed.length > 1000
        ? zh
          ? '每批最多调整 1000 项。'
          : 'Change up to 1000 items at once.'
        : error
  useLayoutEffect(() => {
    if (page.current) page.current.scrollTop = 0
    if (adjustment.current) focusDate()
    else heading.current?.focus({ preventScroll: true })
  }, [!!preview])
  useLayoutEffect(() => {
    if (!preview && adjustment.current) focusDate()
  }, [selection])
  useLayoutEffect(
    () => () => {
      generation.current++
    },
    [state.revision, epoch, session],
  )
  useLayoutEffect(() => {
    if (!stale) return
    setChecking(false)
    setPreview(undefined)
    if (!plan && !edits.size) setStart({ revision: state.revision, epoch })
  }, [stale, state.revision, epoch, plan, edits])
  const edit = (row: ScheduleRow, patch: Edit) => {
    if (disabled || preview) return
    const key = rowKey(row)
    setEdits((previous) => new Map(previous).set(key, { ...previous.get(key), ...patch }))
    setError('')
    showSaved(false)
    select(key)
  }
  const check = async () => {
    if (disabled || invalidRow || !changed.length || changed.length > 1000) return
    const ticket = ++generation.current
    setChecking(true)
    setError('')
    try {
      const result = await previewSchedule(session, {
        spaceId: state.spaceId,
        expectedRevision: start.revision,
        changes: changed,
      })
      if (ticket !== generation.current) return
      if (result.conflicts.some((c) => !predecessors.has(c.predecessorId) || !predecessors.has(c.successorId)))
        throw { code: 'INVALID_PREVIEW' }
      setPreview(result)
    } catch (e) {
      if (ticket !== generation.current) return
      const code = errorCode(e)
      if (code === 'STALE_SESSION') onExpired()
      if (code === 'STALE_REVISION') onStale()
      setError(message(code, zh))
    } finally {
      if (ticket === generation.current) setChecking(false)
    }
  }
  const confirm = async () => {
    if (!preview || preview.conflicts.length || disabled) return
    let next: HubState | undefined
    const accepted = await save(
      start.revision,
      async (guard) => {
        const reply = await applySchedule(session, preview, guard)
        next = reply
        return reply
      },
      (code) => {
        setPreview(undefined)
        setError(message(code, zh))
      },
    )
    if (!accepted || !next) return
    if (plan) {
      close()
      return
    }
    setStart({ revision: next.revision, epoch })
    setPreview(undefined)
    setEdits(new Map())
    setError('')
    showSaved(true)
  }
  const reset = () => {
    generation.current++
    if (plan) {
      close()
      return
    }
    setPreview(undefined)
    setChecking(false)
    setError('')
    setEdits(new Map())
    showSaved(false)
    setStart({ revision: state.revision, epoch })
  }
  const attach = (from: string, to: ScheduleRow) => {
    if (!from || from === to.id || !predecessors.has(from) || to.kind !== 'todo' || to.dependencies.includes(from))
      return
    edit(to, { dependencies: [...to.dependencies, from] })
  }
  return (
    <section className="hub-page schedule" ref={page} data-search-dirty={changed.length > 0}>
      <header className="schedule-line">
        <button
          className="hub-btn"
          disabled={busy}
          onClick={() => {
            if (preview) {
              setPreview(undefined)
              return
            }
            close()
          }}
        >
          <ArrowLeft size={15} />
          {preview ? (zh ? '返回调整' : 'Edit changes') : zh ? '返回' : 'Back'}
        </button>
        <h1 className="hub-title" tabIndex={-1} ref={heading}>
          {preview
            ? zh
              ? '排期预览'
              : 'Review schedule'
            : project
              ? zh
                ? '甘特图'
                : 'Gantt chart'
              : zh
                ? '项目排期'
                : 'Project schedule'}
        </h1>
        <span className="schedule-name" title={base.name}>
          {base.name}
        </span>
        {(!readOnly || plan) && (
          <>
            <button className="hub-btn" disabled={busy} onClick={reset}>
              {zh ? '取消' : 'Cancel'}
            </button>
            {preview ? (
              <button
                className="hub-btn hub-btn--primary"
                disabled={disabled || !!preview.conflicts.length}
                onClick={() => void confirm()}
              >
                {zh ? '确认应用' : 'Apply changes'}
              </button>
            ) : (
              <button
                className="hub-btn hub-btn--primary"
                disabled={disabled || !changed.length || !!invalidRow || changed.length > 1000}
                onClick={() => void check()}
              >
                {checking ? (zh ? '正在预览…' : 'Checking…') : zh ? '预览排期' : 'Preview schedule'}
              </button>
            )}
          </>
        )}
      </header>
      {warning && <p role="alert">{warning}</p>}
      {saved && <p role="status">{zh ? '已应用排期' : 'Schedule applied'}</p>}
      {preview && !stale ? (
        <ScheduleReview projects={state.projects} {...{ source, rows, preview, zh, label }} adjust={adjust} />
      ) : (
        <>
          {project && (
            <>
              <div className="schedule-line hub-subtitle">
                <span>
                  {base.progress}% · {progressBasis(base, zh)}
                </span>
                {!readOnly && (
                  <span>
                    {zh
                      ? '拖动时间条改期，从前置任务的连线柄拖到后继任务。'
                      : 'Drag bars to reschedule. Drag a link handle to a successor.'}
                  </span>
                )}
              </div>
              <ScheduleConflicts
                conflicts={existing}
                zh={zh}
                task={(id) => labels.get(id)!}
                adjust={disabled ? undefined : adjust}
              />
              <Gantt
                {...{ rows, zh, label, disabled, edit, attach, readOnly }}
                choose={(r) => select(rowKey(r))}
                selected={rowKey(current)}
              />
              {!tasks.length && (
                <p className="hub-subtitle">
                  {zh
                    ? '暂无任务。可在待办详情中将本项目待办升级为任务。'
                    : 'No tasks yet. Upgrade a project todo to a task in its details.'}
                </p>
              )}
            </>
          )}
          <section className="schedule-editor">
            <h2>
              {label(current)} · {current.progress}%
            </h2>
            <fieldset disabled={disabled}>
              {(['startDate', 'dueDate'] as const).map((key) => (
                <label key={key}>
                  {key === 'startDate' ? (zh ? '开始日期' : 'Start date') : zh ? '截止日期' : 'Due date'}
                  <input
                    className="hub-input"
                    type="date"
                    min="1970-01-01"
                    max="9999-12-31"
                    value={current[key] ?? ''}
                    onChange={(e) => edit(current, { [key]: e.target.value || null })}
                  />
                </label>
              ))}
              {current.kind === 'todo' && (
                <>
                  <label>
                    {zh ? '权重' : 'Weight'}
                    <input
                      className="hub-input"
                      type="number"
                      min={0}
                      max={10000}
                      value={current.weight < 0 ? '' : current.weight}
                      onChange={(e) => edit(current, { weight: e.target.value === '' ? -1 : +e.target.value })}
                    />
                  </label>
                  <label className="schedule-check">
                    <input
                      type="checkbox"
                      checked={current.milestone}
                      onChange={(e) => edit(current, { milestone: e.target.checked })}
                    />
                    {zh ? '里程碑' : 'Milestone'}
                  </label>
                  <label className="schedule-dep">
                    {zh ? '添加前置任务' : 'Add predecessor'}
                    <select className="hub-select" value="" onChange={(e) => attach(e.target.value, current)}>
                      <option value="">{zh ? '选择同项目任务' : 'Choose a task'}</option>
                      {tasks
                        .filter((r) => r.id !== current.id && !current.dependencies.includes(r.id))
                        .map((r) => (
                          <option key={r.id} value={r.id}>
                            {label(r)}
                          </option>
                        ))}
                    </select>
                  </label>
                  {current.dependencies.map((id) => (
                    <button
                      key={id}
                      type="button"
                      className="hub-btn schedule-remove"
                      aria-label={(zh ? '移除前置 · ' : 'Remove predecessor · ') + (labels.get(id) ?? '—')}
                      onClick={() =>
                        edit(current, { dependencies: current.dependencies.filter((other) => other !== id) })
                      }
                    >
                      {labels.get(id) ?? '—'} ×
                    </button>
                  ))}
                </>
              )}
            </fieldset>
            {current.kind === 'todo' && (
              <p className="hub-subtitle">
                {zh
                  ? '权重为 0 的任务不计入加权进度。里程碑以截止日期标记。'
                  : 'Zero weight excludes a task from weighted progress. Milestones mark due dates.'}
              </p>
            )}
          </section>
        </>
      )}
    </section>
  )
}
