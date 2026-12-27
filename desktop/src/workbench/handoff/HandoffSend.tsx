import { useEffect, useState } from 'react'
import { hubTargetResolve, type HubState, type HubTodo } from '../../bridge/hub'
import type { HandoffEntry, HandoffSelection, HandoffTask } from '../../bridge/hubHandoff'
import { versionLabels } from '../versions/useVisibleVersions'
import { handoffProjectLabel, packageName, shortHandoffId, type Translate } from './HandoffParts'

type Selection = Omit<HandoffSelection, 'spaceId' | 'expectedRevision'>
type DraftTask = HandoffTask & { createdAt: number }
type Choice = { id: string; label: string; createdAt: number }
type Props = { state: HubState; session: string; t: Translate; entries: HandoffEntry[]; busy: boolean; blocked: boolean
  changed: () => void; review: (selection: Selection) => void; dirty: (value: boolean) => void }

function choices(todo: HubTodo, state: HubState) {
  if (!todo.projectId) return []
  const project = state.projects.find(item => item.id === todo.projectId)
  const styles = project?.canvasMeta?.nodeStyles
  const items = [...(todo.attachments ?? []), ...(todo.target ? [todo.target] : [])]
  return [...new Map(items.filter(item => item.kind === 'file' && item.spaceId === state.spaceId && item.projectId === project?.id &&
    project.folders.some(folder => folder.id === item.folderId && folder.status === 'available') &&
    !restricted(styles?.[item.folderId + '::']) && !restricted(styles?.['target:' + item.stableId])).map(item => [item.stableId, item])).values()]
}

function restricted(style: { hidden?: boolean; visibility?: string; versionStatus?: string | null } | undefined) {
  return style?.hidden || style?.visibility === 'internal' || style?.visibility === 'private' ||
    (style?.versionStatus && style.versionStatus !== 'final')
}

function TaskOptions({ task, todo, state, session, t, blocked, change }: { task: DraftTask; todo: HubTodo; state: HubState
  session: string; t: Translate; blocked: boolean; change: (value: DraftTask) => void }) {
  const [labels, setLabels] = useState(new Map<string, string>())
  const [checked, setChecked] = useState(false)
  const candidates = choices(todo, state)
  useEffect(() => {
    if (blocked) return
    let active = true
    const styles = state.projects.find(project => project.id === todo.projectId)?.canvasMeta?.nodeStyles
    setLabels(new Map())
    setChecked(false)
    void (async () => {
      const resolved: { id: string; name: string }[] = []
      for (const item of choices(todo, state)) {
        if (!active) return
        try {
          const { relPath } = await hubTargetResolve(session, { spaceId: item.spaceId, projectId: item.projectId,
            folderId: item.folderId, kind: 'file', expectedRevision: state.revision, selector: { by: 'record', stableId: item.stableId } })
          if (!relPath.some((_, index) => restricted(styles?.[item.folderId + '::' + relPath.slice(0, index + 1).join('/')]))) {
            const name = relPath.at(-1)
            if (name) resolved.push({ id: item.stableId, name })
          }
        } catch { /* 无法核验的附件不提供名称或选择。 */ }
      }
      if (active) { setLabels(versionLabels(resolved)); setChecked(true) }
    })()
    return () => { active = false }
  }, [session, todo, state, blocked])

  return <div className="handoff-task-options">
    <label>{t('角色', 'Role')}<input className="hub-input" value={task.role ?? ''} maxLength={128}
      onChange={event => change({ ...task, role: event.target.value })} /></label>
    <label>{t('期限', 'Due date')}<input type="date" className="hub-input" value={(task.dueDate === undefined ? todo.dueDate : task.dueDate) ?? ''}
      onChange={event => change({ ...task, dueDate: event.target.value || null })} /></label>
    {!!(candidates.length || task.attachmentIds.length) && <div className="handoff-attachments">
      <strong>{t('已有附件', 'Existing attachments')}</strong>
      {!checked ? <p role="status">{t('正在核对附件…', 'Checking attachments…')}</p> : <>
        {[...labels].map(([id, name]) => <label className="handoff-check" key={id}>
          <input type="checkbox" aria-label={t('附件 ', 'Attachment ') + name} checked={task.attachmentIds.includes(id)}
            onChange={event => change({ ...task, attachmentIds: event.target.checked ? [...task.attachmentIds, id] : task.attachmentIds.filter(item => item !== id) })} />
          <span>{name}</span>
        </label>)}
        {labels.size < candidates.length && <p>{t('部分附件不可用或限制外发。', 'Some attachments are unavailable or restricted.')}</p>}
        {task.attachmentIds.some(id => !labels.has(id)) && <button type="button" className="hub-btn hub-btn--sm"
          onClick={() => change({ ...task, attachmentIds: task.attachmentIds.filter(id => labels.has(id)) })}>
          {t('清除不可核实的附件选择', 'Clear unverified attachment selections')}
        </button>}
      </>}
    </div>}
  </div>
}

export function HandoffSend({ state, session, t, entries, busy, blocked, changed, review, dirty }: Props) {
  const [tasks, setTasks] = useState(new Map<string, DraftTask>())
  const [projectChoices, setProjects] = useState<Choice[]>([])
  const [libraryChoices, setLibrary] = useState<Choice[]>([])
  const [knowledgeChoices, setKnowledge] = useState<Choice[]>([])
  const [baseId, setBase] = useState('')
  const [search, setSearch] = useState('')
  const bases = entries.filter(entry => entry.direction === 'sent' && !entry.pending && !entry.rolledBack && entry.kind !== 'receipt' &&
    !entries.some(other => other.direction === 'sent' && !other.rolledBack && other.basePackageId === entry.packageId))
  const titleCounts = new Map<string, number>()
  for (const todo of state.todos) titleCounts.set(todo.title, (titleCounts.get(todo.title) ?? 0) + 1)
  const todoIds = state.todos.map(todo => todo.id)
  const selected = state.todos.filter(item => tasks.get(item.id)?.createdAt === item.createdAt)
  const listed = state.todos.filter(item => tasks.has(item.id) || item.title.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase()))
  const projects = state.prefs.fieldLabels.name?.visibility === 'hidden' ? [] : state.projects.map(project => ({ id: project.id, label: project.name, createdAt: project.createdAt }))
  const library = state.libraryItems.filter(item => item.typeId === 'type-standards').map(item => ({ id: item.id, label: item.title, createdAt: item.createdAt }))
  const knowledge = state.knowledgePages.filter(item => !item.trashedAt && !!item.content.trim()).map(item => ({ id: item.id, label: item.title, createdAt: item.createdAt }))
  const currentChoices = (chosen: Choice[], items: Choice[]) => chosen.filter(item => items.some(current => current.id === item.id && current.createdAt === item.createdAt))
  const currentProjects = currentChoices(projectChoices, projects)
  const currentLibrary = currentChoices(libraryChoices, library)
  const currentKnowledge = currentChoices(knowledgeChoices, knowledge)
  const extraCount = projectChoices.length + libraryChoices.length + knowledgeChoices.length
  const count = tasks.size + extraCount
  const lost = count !== selected.length + currentProjects.length + currentLibrary.length + currentKnowledge.length
  const activeBase = bases.some(entry => entry.packageId === baseId)
  const valid = baseId ? activeBase : selected.length > 0

  useEffect(() => {
    dirty(!!(count || baseId))
  }, [dirty, count, baseId])

  function changeTask(id: string, value?: DraftTask) {
    setTasks(current => {
      const next = new Map(current)
      if (value) next.set(id, value)
      else next.delete(id)
      return next
    })
    changed()
  }

  function submit() {
    if (!valid || lost || busy || blocked || count > 500) return
    review({ tasks: selected.map(todo => {
      const task = tasks.get(todo.id)!
      const role = task.role?.trim()
      return { todoId: todo.id, ...(role ? { role } : {}), ...(task.dueDate !== undefined ? { dueDate: task.dueDate } : {}),
        attachmentIds: task.attachmentIds }
    }), projectIds: projectChoices.map(item => item.id), knowledgeIds: knowledgeChoices.map(item => item.id),
      libraryIds: libraryChoices.map(item => item.id), ...(baseId ? { basePackageId: baseId } : {}) })
  }

  return <form className="handoff-panel" onSubmit={event => { event.preventDefault(); submit() }}>
    <fieldset className="handoff-fields" disabled={busy || blocked}>
      <label>{t('包类型与基线', 'Package type and baseline')}
        <select className="hub-select" value={baseId} onChange={event => { setBase(event.target.value); changed() }}>
          <option value="">{t('完整包', 'Full package')}</option>
          {baseId && !activeBase && <option value={baseId} disabled>{t('基线已失效', 'Baseline unavailable')}</option>}
          {bases.map(entry => <option value={entry.packageId} key={entry.packageId}>
            {t('增量 · ', 'Incremental · ')}{packageName(entry.packageId)} · {new Date(entry.createdAt).toLocaleDateString()}
          </option>)}
        </select>
      </label>
      {!bases.length && <p>{t('另存完整包后可选择增量基线。', 'Save a full package to create an incremental baseline.')}</p>}
      {!!baseId && <p>{t('请选齐本次范围。增量预览会列出移出的条目，接收方保留本地记录。',
        'Select the full scope for this handoff. The preview lists items removed from the package. Recipients keep their local records.')}</p>}
      <fieldset className="handoff-fields">
        <legend>{t('任务', 'Tasks')} · {selected.length}</legend>
        <label>{t('查找任务', 'Find tasks')}<input className="hub-input" type="search" value={search} onChange={event => setSearch(event.target.value)} /></label>
        <div className="handoff-choices">
          {listed.map(todo => {
            const captured = tasks.get(todo.id)
            const selectedTask = captured?.createdAt === todo.createdAt ? captured : undefined
            const sameName = (titleCounts.get(todo.title) ?? 0) > 1
            const context = todo.projectId ? handoffProjectLabel(state, todo.projectId, t) : t('未关联项目', 'No project')
            const identifier = sameName ? ` · ${context} · #${shortHandoffId(todo.id, todoIds)}` : undefined
            return <div className="handoff-task" key={todo.id}>
              <label className="handoff-check"><input type="checkbox" checked={!!selectedTask} aria-label={identifier ? todo.title + identifier : undefined}
                onChange={event => changeTask(todo.id, event.target.checked ? { todoId: todo.id, createdAt: todo.createdAt, attachmentIds: [] } : undefined)} />
                <span>{todo.title}{identifier && <span className="hub-subtitle">{identifier}</span>}</span>
              </label>
              {selectedTask && <TaskOptions task={selectedTask} todo={todo} state={state} session={session} t={t} blocked={blocked}
                change={value => changeTask(todo.id, value)} />}
            </div>
          })}
          {!listed.length && <p>{t('没有匹配的任务。', 'No matching tasks.')}</p>}
        </div>
      </fieldset>
      <details className="handoff-extra">
        <summary>{t('可附资料', 'Optional materials')} · {extraCount}</summary>
        <div className="handoff-extra-grid">
          <OptionalList title={t('项目基本信息', 'Project details')} items={projects} selected={projectChoices} t={t} set={value => { setProjects(value); changed() }} />
          <OptionalList title={t('纯文字知识', 'Knowledge text')} items={knowledge} selected={knowledgeChoices} t={t} set={value => { setKnowledge(value); changed() }} />
          <OptionalList title={t('规范卡', 'Standard cards')} items={library} selected={libraryChoices} t={t} set={value => { setLibrary(value); changed() }} />
        </div>
      </details>
      {count > 500 && <p role="alert">{t('每个交接包最多选择 500 项。', 'Select up to 500 items per package.')}</p>}
      {lost && <div className="handoff-actions"><p role="alert">{t('部分所选条目已变化或失效，请核对范围。', 'Some selected items changed or are unavailable. Check the scope.')}</p>
        <button type="button" className="hub-btn hub-btn--sm" onClick={() => {
          setTasks(new Map(selected.map(todo => [todo.id, tasks.get(todo.id)!])))
          setProjects(currentProjects); setLibrary(currentLibrary); setKnowledge(currentKnowledge); changed()
        }}>{t('清除失效选择', 'Clear unavailable selections')}</button>
      </div>}
      <p>{t('预检会拒绝高风险附件和非定稿。请核对外发内容，自动筛查可能漏掉私人信息。',
        'Checks reject high-risk attachments and non-final versions. Review the contents for private information automated checks may miss.')}</p>
      <div className="handoff-actions"><button type="submit" className="hub-btn hub-btn--primary" disabled={!valid || lost || count > 500}>
        {t('生成出包预览', 'Preview outgoing package')}
      </button></div>
    </fieldset>
  </form>
}

function OptionalList({ title, items, selected, t, set }: { title: string; items: Choice[]
  selected: Choice[]; t: Translate; set: (value: Choice[]) => void }) {
  return <fieldset className="handoff-fields"><legend>{title}</legend>
    {items.map(item => <label className="handoff-check" key={item.id}>
      <input type="checkbox" checked={selected.some(value => value.id === item.id && value.createdAt === item.createdAt)}
        onChange={event => {
          const others = selected.filter(value => value.id !== item.id)
          set(event.target.checked ? [...others, item] : others)
        }} />{item.label}
    </label>)}
    {!items.length && <p>{t('暂无可选项。', 'No items available.')}</p>}
  </fieldset>
}
