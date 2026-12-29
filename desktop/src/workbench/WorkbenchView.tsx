import { StandardReminders } from './library/StandardReminders'
import { progressBasis } from './ProjectFields'
import type { SaveNote } from './NoteDrafts'
import { TodoEntry, todoRow } from './TodoEntry'
import { useEffect, useMemo, useRef, useState } from 'react'
import {
  ArrowRight,
  Calendar as CalendarIcon,
  Check,
  ChevronRight,
  FileText,
  Folder,
  FolderKanban,
  Plus,
  StickyNote,
} from 'lucide-react'
import {
  computeWorkbenchMetrics,
  isProjectActive,
  isProjectDone,
  isProjectNeedsAttention,
  type HubProject,
  type HubStage,
  type HubState,
  type HubTodo,
} from '../bridge/hub'
import { formatIsoDate, getGreeting, parseIsoDate } from './lunarCalendar'
import { StickyNoteCard } from './NotesPage'
import { useLocalToday } from './useLocalToday'

export type WorkbenchViewProps = {
  session: string
  openLibrary: (id: string) => void
  stale: () => void
  state: HubState
  readOnly: boolean
  busy: boolean
  language: 'zh' | 'en'
  quickTodoDraft?: { title: string; projectId: string; tab: 'today' | 'week' | 'all' }
  quickTodoSaving?: boolean
  onQuickTodoDraftChange?: (next: { title: string; projectId: string; tab: 'today' | 'week' | 'all' }) => void
  onNewProject: () => void
  onOpenProject: (projectId: string) => void
  onNavigate: (route: 'projects' | 'todos' | 'notes' | 'todoCalendar', filter?: string) => void
  onQuickAddTodo: (title: string, projectId: string | null, dueDate: string | null) => Promise<boolean>
  onToggleTodo: (todo: HubTodo) => Promise<void>
  onUpsertNote: SaveNote
  onDeleteNote: (noteId: string, revision: number) => Promise<void>
  onNoteToTodo: (noteId: string, revision?: number) => Promise<void>
}

type TodoTab = 'today' | 'week' | 'all'
type ProjectTab = 'attention' | 'active' | 'recent'

const FULL_WEEKDAY_ZH = ['周日', '周一', '周二', '周三', '周四', '周五', '周六'] as const

function getWeekBoundsIso(todayIso: string): { startIso: string; endIso: string } {
  const today = parseIsoDate(todayIso)
  const dow = today.getDay()
  const offsetToMonday = dow === 0 ? -6 : 1 - dow
  const start = new Date(today.getFullYear(), today.getMonth(), today.getDate() + offsetToMonday)
  const end = new Date(start.getFullYear(), start.getMonth(), start.getDate() + 6)
  return {
    startIso: formatIsoDate(start),
    endIso: formatIsoDate(end),
  }
}

function formatShortMd(iso: string): string {
  const parts = iso.split('-')
  if (parts.length !== 3) return iso
  return `${Number(parts[1])}/${Number(parts[2])}`
}

function getDueTone(dueDate: string | null, todayIso: string): 'normal' | 'soon' | 'overdue' {
  if (!dueDate) return 'normal'
  if (dueDate < todayIso) return 'overdue'
  const today = parseIsoDate(todayIso)
  const due = parseIsoDate(dueDate)
  const diffDays = Math.round(
    (Date.UTC(due.getFullYear(), due.getMonth(), due.getDate()) -
      Date.UTC(today.getFullYear(), today.getMonth(), today.getDate())) /
      86_400_000,
  )
  return diffDays <= 7 ? 'soon' : 'normal'
}

export function WorkbenchView({
  session,
  openLibrary,
  stale,
  state,
  readOnly,
  busy,
  language,
  quickTodoDraft,
  quickTodoSaving = false,
  onQuickTodoDraftChange,
  onNewProject,
  onOpenProject,
  onNavigate,
  onQuickAddTodo,
  onToggleTodo,
  onUpsertNote,
  onDeleteNote,
  onNoteToTodo,
}: WorkbenchViewProps) {
  const isZh = language === 'zh'
  const { today, todayIso, hour, refreshToday } = useLocalToday()
  const metrics = useMemo(() => computeWorkbenchMetrics(state, todayIso), [state, todayIso])
  const weekBounds = useMemo(() => getWeekBoundsIso(todayIso), [todayIso])

  const [localQuickTodo, setLocalQuickTodo] = useState<{ title: string; projectId: string; tab: TodoTab }>({
    title: '',
    projectId: '',
    tab: 'today',
  })
  const todoTab = quickTodoDraft ? quickTodoDraft.tab : localQuickTodo.tab
  const quickTodoTitle = quickTodoDraft ? quickTodoDraft.title : localQuickTodo.title
  const quickTodoProjectId = quickTodoDraft ? quickTodoDraft.projectId : localQuickTodo.projectId
  const setTodoTab = (tab: TodoTab) => {
    const next = { title: quickTodoTitle, projectId: quickTodoProjectId, tab }
    if (onQuickTodoDraftChange) onQuickTodoDraftChange(next)
    else setLocalQuickTodo(next)
  }
  const setQuickTodoTitle = (title: string) => {
    const next = { title, projectId: quickTodoProjectId, tab: todoTab }
    if (onQuickTodoDraftChange) onQuickTodoDraftChange(next)
    else setLocalQuickTodo(next)
  }
  const setQuickTodoProjectId = (projectId: string) => {
    const next = { title: quickTodoTitle, projectId, tab: todoTab }
    if (onQuickTodoDraftChange) onQuickTodoDraftChange(next)
    else setLocalQuickTodo(next)
  }
  const [localAddingTodo, setLocalAddingTodo] = useState(false)
  const addingTodo = quickTodoSaving || localAddingTodo
  const [projectTab, setProjectTab] = useState<ProjectTab>('attention')
  const [creatingNote, setCreatingNote] = useState(false)
  const [justCreatedNoteId, setJustCreatedNoteId] = useState<string | null>(null)
  const awaitingNewNote = useRef(false)
  const knownNoteIds = useRef<Set<string>>(new Set(state.notes.map(n => n.id)))

  useEffect(() => {
    if (awaitingNewNote.current) {
      const added = state.notes.find(n => !knownNoteIds.current.has(n.id))
      if (added) {
        setJustCreatedNoteId(added.id)
        awaitingNewNote.current = false
      }
    }
    knownNoteIds.current = new Set(state.notes.map(n => n.id))
  }, [state.notes])

  const stageMap = useMemo(() => {
    const map = new Map<string, HubStage>()
    for (const s of state.prefs.stages) map.set(s.id, s)
    return map
  }, [state.prefs.stages])

  const projectMap = useMemo(() => {
    const map = new Map<string, HubProject>()
    for (const p of state.projects) map.set(p.id, p)
    return map
  }, [state.projects])

  const { linkedFoldersCount, linkedProjectsCount } = useMemo(() => {
    let folders = 0
    let projects = 0
    for (const p of state.projects) {
      if (p.folders.length > 0) {
        folders += p.folders.length
        projects += 1
      }
    }
    return { linkedFoldersCount: folders, linkedProjectsCount: projects }
  }, [state.projects])

  const { todayTodos, weekTodos, allOpenTodos } = useMemo(() => {
    const open = state.todos.filter(t => !t.completed)
    const todayList = open.filter(t => t.dueDate !== null && t.dueDate <= todayIso)
    const weekList = open.filter(t => t.dueDate !== null && t.dueDate <= weekBounds.endIso)
    const sorter = (a: HubTodo, b: HubTodo) => {
      const aDue = a.dueDate ?? '9999-12-31'
      const bDue = b.dueDate ?? '9999-12-31'
      if (aDue !== bDue) return aDue.localeCompare(bDue)
      return b.updatedAt - a.updatedAt
    }
    return {
      todayTodos: todayList.slice().sort(sorter),
      weekTodos: weekList.slice().sort(sorter),
      allOpenTodos: open.slice().sort(sorter),
    }
  }, [state.todos, todayIso, weekBounds.endIso])

  const visibleTodos =
    todoTab === 'today' ? todayTodos : todoTab === 'week' ? weekTodos : allOpenTodos

  const { attentionProjects, activeProjects, recentProjects } = useMemo(() => {
    const attention = state.projects.filter(p =>
      isProjectNeedsAttention(p, state.todos, state.prefs.stages, todayIso),
    )
    const active = state.projects.filter(p => isProjectActive(p, state.prefs.stages))
    const recent = state.projects.slice().sort((a, b) => b.updatedAt - a.updatedAt)
    return {
      attentionProjects: attention.slice().sort((a, b) => {
        const aDue = a.dueDate ?? '9999-12-31'
        const bDue = b.dueDate ?? '9999-12-31'
        return aDue.localeCompare(bDue)
      }),
      activeProjects: active.slice().sort((a, b) => {
        if (a.pinned !== b.pinned) return a.pinned ? -1 : 1
        return b.updatedAt - a.updatedAt
      }),
      recentProjects: recent,
    }
  }, [state.projects, state.todos, state.prefs.stages, todayIso])

  const visibleProjects =
    projectTab === 'attention'
      ? attentionProjects
      : projectTab === 'active'
        ? activeProjects
        : recentProjects

  const compactNotes = useMemo(() => {
    const sorted = state.notes
      .slice()
      .sort((a, b) => {
        if (a.id === justCreatedNoteId) return -1
        if (b.id === justCreatedNoteId) return 1
        if (a.pinned !== b.pinned) return a.pinned ? -1 : 1
        return b.updatedAt - a.updatedAt
      })
    return sorted.slice(0, 3)
  }, [state.notes, justCreatedNoteId])

  const sevenDayCutoffIso = useMemo(() => {
    const d = parseIsoDate(todayIso)
    d.setDate(d.getDate() + 7)
    return formatIsoDate(d)
  }, [todayIso])

  const nextSevenDaysEvents = useMemo(() => {
    return metrics.upcomingEvents.filter(
      ev => ev.kind !== 'start' && ev.date > todayIso && ev.date <= sevenDayCutoffIso,
    )
  }, [metrics.upcomingEvents, todayIso, sevenDayCutoffIso])

  const todayScheduleItems = useMemo(() => {
    const items: { id: string; title: string; kind: 'due' | 'todo'; projectId?: string }[] = []
    for (const p of state.projects) {
      if (!isProjectDone(p, state.prefs.stages) && p.dueDate === todayIso) {
        items.push({ id: `p-${p.id}`, title: p.name, kind: 'due', projectId: p.id })
      }
    }
    for (const t of state.todos) {
      if (!t.completed && t.dueDate === todayIso) {
        items.push({
          id: `t-${t.id}`,
          title: t.title,
          kind: 'todo',
          ...(t.projectId ? { projectId: t.projectId } : {}),
        })
      }
    }
    return items
  }, [todayIso, state.projects, state.todos, state.prefs.stages])

  const handleQuickAddSubmit = async () => {
    const trimmed = quickTodoTitle.trim()
    if (!trimmed || readOnly || addingTodo) return
    setLocalAddingTodo(true)
    const submittedProject = quickTodoProjectId
    try {
      const submittedToday = refreshToday()
      const targetDue = todoTab === 'today' || todoTab === 'week' ? submittedToday : null
      const targetProject = submittedProject || null
      const ok = await onQuickAddTodo(trimmed, targetProject, targetDue)
      // 受控模式由父组件安全比对后清空，避免延迟回执覆盖用户在切页后输入的新草稿。
      if (ok && !onQuickTodoDraftChange) {
        setLocalQuickTodo(prev =>
          prev.title.trim() === trimmed && prev.projectId === submittedProject
            ? { ...prev, title: '' }
            : prev,
        )
      }
    } finally {
      setLocalAddingTodo(false)
    }
  }

  const handleQuickNewNote = async () => {
    if (readOnly || creatingNote) return
    setCreatingNote(true)
    awaitingNewNote.current = true
    try {
      const created = await onUpsertNote({ content: '', color: 'yellow' })
      if (created === undefined) awaitingNewNote.current = false
    } catch {
      awaitingNewNote.current = false
    } finally {
      setCreatingNote(false)
    }
  }

  const dateSubtitle = useMemo(() => {
    const yyyy = today.getFullYear()
    const mm = String(today.getMonth() + 1).padStart(2, '0')
    const dd = String(today.getDate()).padStart(2, '0')
    const weekday = FULL_WEEKDAY_ZH[today.getDay()] ?? ''
    if (!isZh) {
      return today.toLocaleDateString('en-US', {
        weekday: 'short',
        year: 'numeric',
        month: 'short',
        day: 'numeric',
      })
    }
    return `${yyyy}年${mm}月${dd}日 ${weekday}`
  }, [isZh, today])

  return (
    <section
      data-search-dirty={!!quickTodoTitle}
      className="hub-page hub-workbench-page"
      aria-label={isZh ? '工作台' : 'Workbench'}
    >
      {/* 顶部精简页头：纯公历日期与核心操作，无节日胶囊 */}
      <header className="hub-topbar">
        <div className="hub-topbar-left">
          <div className="hub-topbar-title-row">
            <h1 className="hub-title">{getGreeting(hour, language)}</h1>
            <span className="hub-subtitle">{dateSubtitle}</span>
          </div>
        </div>

        <div className="hub-topbar-actions">
          <button
            type="button"
            className="hub-btn"
            onClick={() => onNavigate('notes')}
          >
            <StickyNote />
            <span>{isZh ? '便签' : 'Notes'}</span>
            {state.notes.length > 0 && <span className="hub-badge">{state.notes.length}</span>}
          </button>

          <button
            type="button"
            className="hub-btn hub-btn--primary"
            disabled={readOnly || busy}
            onClick={onNewProject}
          >
            <Plus />
            <span>{isZh ? '新建项目' : 'New Project'}</span>
          </button>
        </div>
      </header>

      {/* 工作空间状态总览条（单行 4 格等宽紧凑指标） */}
      <div className="hub-metrics-strip" role="region" aria-label={isZh ? '工作空间概览' : 'Workspace summary'}>
        <button
          type="button"
          className="hub-metric-cell"
          onClick={() => onNavigate('projects', 'active')}
        >
          <span className="hub-metric-label">{isZh ? '进行中项目' : 'Active Projects'}</span>
          <div className="hub-metric-value-row">
            <strong className="hub-metric-value">{metrics.activeProjectsCount}</strong>
            <span className="hub-metric-unit">{isZh ? '个' : ''}</span>
          </div>
          <span className="hub-metric-sub">
            {isZh
              ? `其中 ${metrics.attentionProjectsCount} 个需要关注`
              : `${metrics.attentionProjectsCount} need attention`}
          </span>
        </button>

        <button
          type="button"
          className="hub-metric-cell"
          onClick={() => onNavigate('projects', 'attention')}
        >
          <span className="hub-metric-label">{isZh ? '需要关注' : 'Needs Attention'}</span>
          <div className="hub-metric-value-row">
            <strong className="hub-metric-value">{metrics.attentionProjectsCount}</strong>
            <span className="hub-metric-unit">{isZh ? '个' : ''}</span>
          </div>
          <span className="hub-metric-sub">
            {isZh
              ? `两周内 ${metrics.dueWithin14DaysCount} 项到期`
              : `${metrics.dueWithin14DaysCount} due in 14d`}
          </span>
        </button>

        <button
          type="button"
          className="hub-metric-cell"
          onClick={() => onNavigate('todos')}
        >
          <span className="hub-metric-label">{isZh ? '待办' : 'Todos'}</span>
          <div className="hub-metric-value-row">
            <strong className="hub-metric-value">{metrics.openTodosCount}</strong>
            <span className="hub-metric-unit">{isZh ? '项' : ''}</span>
          </div>
          <span className="hub-metric-sub">
            {isZh
              ? `今天 ${metrics.todayTodosCount} · 逾期 ${metrics.overdueTodosCount} · 本周完成 ${metrics.weekCompletedCount}`
              : `Today ${metrics.todayTodosCount} · Overdue ${metrics.overdueTodosCount} · Done ${metrics.weekCompletedCount}`}
          </span>
        </button>

        <button
          type="button"
          className="hub-metric-cell"
          onClick={() => onNavigate('projects')}
        >
          <span className="hub-metric-label">{isZh ? '已绑定目录' : 'Linked Folders'}</span>
          <div className="hub-metric-value-row">
            <strong className="hub-metric-value">{linkedFoldersCount}</strong>
            <span className="hub-metric-unit">{isZh ? '处' : ''}</span>
          </div>
          <span className="hub-metric-sub">
            {isZh
              ? `覆盖 ${linkedProjectsCount} / ${state.projects.length} 个项目`
              : `Across ${linkedProjectsCount} of ${state.projects.length} projects`}
          </span>
        </button>
      </div>

      {/* 非对称主两列：左主栏（项目档案 + 待办清单）/ 右辅栏（近期日程 + 速记便笺） */}
      <div className="hub-wb-main">
        <div className="hub-wb-col">
          {/* 左上：项目档案速览 */}
          <article className="hub-card">
            <header className="hub-card-header">
              <div className="hub-card-title-group">
                <h2 className="hub-card-title">{isZh ? '项目' : 'Projects'}</h2>
                <div className="hub-inline-tabs" role="group" aria-label={isZh ? '项目筛选' : 'Project filter'}>
                  <button
                    type="button"
                    className="hub-inline-tab"
                    aria-pressed={projectTab === 'attention'}
                    onClick={() => setProjectTab('attention')}
                  >
                    {isZh
                      ? `需要关注 ${attentionProjects.length}`
                      : `Attention ${attentionProjects.length}`}
                  </button>
                  <button
                    type="button"
                    className="hub-inline-tab"
                    aria-pressed={projectTab === 'active'}
                    onClick={() => setProjectTab('active')}
                  >
                    {isZh
                      ? `进行中 ${activeProjects.length}`
                      : `Active ${activeProjects.length}`}
                  </button>
                  <button
                    type="button"
                    className="hub-inline-tab"
                    aria-pressed={projectTab === 'recent'}
                    onClick={() => setProjectTab('recent')}
                  >
                    {isZh ? '最近更新' : 'Recent'}
                  </button>
                </div>
              </div>
              <button
                type="button"
                className="hub-link-btn"
                onClick={() => onNavigate('projects')}
              >
                <span>{isZh ? '全部' : 'All'}</span>
                <ArrowRight />
              </button>
            </header>

            <div className="hub-card-body">
              {visibleProjects.length === 0 ? (
                <div className="hub-empty">
                  <FolderKanban />
                  <span>
                    {projectTab === 'attention'
                      ? (isZh ? '当前没有需要特别关注的项目' : 'No projects currently need attention')
                      : (isZh ? '暂无项目，点击右上角新建项目' : 'No projects yet')}
                  </span>
                </div>
              ) : (
                <div>
                  <div className="hub-proj-table-head">
                    <span>{isZh ? '项目与目录' : 'Project & Folders'}</span>
                    <span>{isZh ? '截止' : 'Due'}</span>
                    <span>{isZh ? '进度' : 'Progress'}</span>
                  </div>
                  {visibleProjects.slice(0, 7).map(project => {
                    const stage = stageMap.get(project.stageId)
                    const dueTone = getDueTone(project.dueDate, todayIso)
                    const hasFolder = project.folders.length > 0
                    return (
                      <button
                        key={project.id}
                        type="button"
                        className="hub-proj-table-row"
                        onClick={() => onOpenProject(project.id)}
                      >
                        <div className="hub-proj-name-cell">
                          <span
                            className={`hub-proj-bind-icon ${hasFolder ? 'hub-proj-bind-icon--linked' : ''}`}
                            aria-hidden="true"
                          >
                            {hasFolder ? <Folder size={14} /> : <FileText size={14} />}
                          </span>
                          <div className="hub-proj-name-text">
                            <span className="hub-proj-name-main">{project.name}</span>
                            <span className="hub-proj-stage-sub">
                              {stage?.name ?? (isZh ? '未分阶段' : 'Unstaged')}
                              {hasFolder
                                ? (isZh ? ` · ${project.folders.length} 个目录` : ` · ${project.folders.length} folder${project.folders.length > 1 ? 's' : ''}`)
                                : (isZh ? ' · 未绑定目录' : ' · Unlinked')}
                            </span>
                          </div>
                        </div>
                        <span
                          className={`hub-proj-due${
                            dueTone === 'overdue'
                              ? ' hub-proj-due--overdue'
                              : dueTone === 'soon'
                                ? ' hub-proj-due--soon'
                                : ''
                          }`}
                        >
                          {project.dueDate ? formatShortMd(project.dueDate) : '—'}
                        </span>
                        <div className="hub-progress-cell">
                          <div className="hub-progress-track">
                            <div
                              className="hub-progress-fill"
                              style={{
                                width: `${Math.min(100, Math.max(0, project.progress))}%`,
                                backgroundColor: project.color ?? stage?.color ?? 'var(--accent)',
                              }}
                            />
                          </div>
                          <span className="hub-progress-pct" title={progressBasis(project, isZh)}>
                            {project.progress}%
                          </span>
                        </div>
                      </button>
                    )
                  })}
                </div>
              )}
            </div>
          </article>

          {/* 左下：待办快速清单（含本周待办摘要） */}
          <article className="hub-card">
            <header className="hub-card-header">
              <div className="hub-card-title-group">
                <h2 className="hub-card-title">{isZh ? '待办' : 'Todos'}</h2>
                <div className="hub-inline-tabs" role="group" aria-label={isZh ? '待办筛选' : 'Todo filter'}>
                  <button
                    type="button"
                    className="hub-inline-tab"
                    aria-pressed={todoTab === 'today'}
                    onClick={() => setTodoTab('today')}
                  >
                    {isZh ? `今天 ${todayTodos.length}` : `Today ${todayTodos.length}`}
                  </button>
                  <button
                    type="button"
                    className="hub-inline-tab"
                    aria-pressed={todoTab === 'week'}
                    onClick={() => setTodoTab('week')}
                  >
                    {isZh ? `本周 ${weekTodos.length}` : `Week ${weekTodos.length}`}
                  </button>
                  <button
                    type="button"
                    className="hub-inline-tab"
                    aria-pressed={todoTab === 'all'}
                    onClick={() => setTodoTab('all')}
                  >
                    {isZh ? `全部 ${allOpenTodos.length}` : `All ${allOpenTodos.length}`}
                  </button>
                </div>
              </div>
              <button
                type="button"
                className="hub-link-btn"
                onClick={() => onNavigate('todos')}
              >
                <span>{isZh ? '待办页' : 'All Todos'}</span>
                <ArrowRight />
              </button>
            </header>

            <div className="hub-week-summary-bar">
              <span className="hub-week-summary-label">
                <span>{isZh ? '本周待办' : 'This Week'}</span>
                <span className="hub-num"> · {metrics.weekRangeLabel}</span>
              </span>
              <span className="hub-week-summary-stats hub-num">
                {isZh
                  ? `已完成 ${metrics.weekCompleted} · 待完成 ${metrics.weekPending} · 逾期 ${metrics.weekOverdue}`
                  : `Done ${metrics.weekCompleted} · Open ${metrics.weekPending} · Overdue ${metrics.weekOverdue}`}
              </span>
            </div>

            <div className="hub-card-body">
              {visibleTodos.length === 0 ? (
                <div className="hub-empty">
                  <span>
                    {todoTab === 'today'
                      ? (isZh ? '今天没有要做的待办' : 'No todos due today')
                      : todoTab === 'week'
                        ? (isZh ? '本周暂无待办安排' : 'No todos due this week')
                        : (isZh ? '所有待办都已清空' : 'All caught up')}
                  </span>
                </div>
              ) : (
                <div className="hub-todo-list">
                  {visibleTodos.slice(0, 8).map(todo => {
                    const linkedProj = todo.projectId ? projectMap.get(todo.projectId) : undefined
                    const overdue = todo.dueDate !== null && todo.dueDate < todayIso
                    return (
                      <div key={todo.id} {...todoRow(todo.id)} className="hub-todo-row">
                        <button
                          type="button"
                          role="checkbox"
                          className="hub-todo-check"
                          aria-checked={todo.completed}
                          aria-label={todo.title}
                          disabled={readOnly || busy}
                          onClick={() => void onToggleTodo(todo)}
                        >
                          {todo.completed && <Check />}
                        </button>
                        <span className={`hub-todo-title${todo.completed ? ' hub-todo-title--done' : ''}`}>
                          {todo.title}
                        </span>
                        <TodoEntry todo={todo} zh={isZh} />
                        <div className="hub-todo-meta">
                          {linkedProj && (
                            <button
                              type="button"
                              className="hub-badge"
                              style={{ cursor: 'pointer' }}
                              onClick={() => onOpenProject(linkedProj.id)}
                            >
                              {linkedProj.name}
                            </button>
                          )}
                          {todo.dueDate && (
                            <span className={overdue ? 'hub-badge hub-badge--danger' : 'hub-num'}>
                              {formatShortMd(todo.dueDate)}
                            </span>
                          )}
                        </div>
                      </div>
                    )
                  })}
                </div>
              )}
            </div>

            <footer className="hub-card-footer">
              <input
                type="text"
                className="hub-quick-add-input"
                value={quickTodoTitle}
                disabled={readOnly || addingTodo}
                placeholder={
                  isZh ? '+ 添加今天的待办，回车保存' : '+ Add a todo for today, press Enter'
                }
                aria-label={isZh ? '快速添加待办' : 'Quick add todo'}
                onChange={e => setQuickTodoTitle(e.target.value)}
                onKeyDown={e => {
                  if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                    e.preventDefault()
                    void handleQuickAddSubmit()
                  }
                }}
              />
              <select
                className="hub-select hub-select--sm"
                value={quickTodoProjectId}
                disabled={readOnly || addingTodo}
                aria-label={isZh ? '关联项目' : 'Link project'}
                onChange={e => setQuickTodoProjectId(e.target.value)}
              >
                <option value="">{isZh ? '不属于项目' : 'No project'}</option>
                {state.projects.map(p => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
            </footer>
          </article>
        </div>

        {/* 右辅栏：资料规范提醒 + 近期日程摘要（今天及未来 7 天，无农历网格） + 速记便笺 */}
        <div className="hub-wb-col">
          {state.libraryItems.some(
            item => item.expiryDate || item.validity === 'superseded' || item.validity === 'obsolete',
          ) && (
            <StandardReminders
              key={state.revision}
              state={state}
              session={session}
              open={openLibrary}
              zh={isZh}
              stale={stale}
            />
          )}

          <article className="hub-card">
            <header className="hub-card-header">
              <div className="hub-card-title-group">
                <h2 className="hub-card-title">
                  <CalendarIcon />
                  <span>{isZh ? '近期日程' : 'Upcoming Schedule'}</span>
                </h2>
              </div>
              <button
                type="button"
                className="hub-link-btn"
                onClick={() => onNavigate('todoCalendar')}
              >
                <span>{isZh ? '去日历' : 'Calendar'}</span>
                <ChevronRight />
              </button>
            </header>

            <div className="hub-card-body">
              <div className="hub-schedule-today-bar">
                <span className="hub-num">
                  {formatShortMd(todayIso)} ·{' '}
                  {isZh
                    ? `今日 ${todayScheduleItems.length} 项日程`
                    : `${todayScheduleItems.length} due today`}
                </span>
              </div>

              {todayScheduleItems.length > 0 && (
                <div className="hub-schedule-list">
                  {todayScheduleItems.slice(0, 4).map(item => (
                    <button
                      key={item.id}
                      data-todo-row={item.kind === 'todo' ? item.id.slice(2) : undefined}
                      data-todo-open={item.kind === 'todo' ? '' : undefined}
                      type="button"
                      className="hub-upcoming-item"
                      onClick={() => {
                        if (item.projectId) onOpenProject(item.projectId)
                        else onNavigate('todos')
                      }}
                    >
                      <span
                        className={
                          item.kind === 'due'
                            ? 'hub-badge hub-badge--warning'
                            : 'hub-badge hub-badge--accent'
                        }
                      >
                        {item.kind === 'due'
                          ? (isZh ? '今日截止' : 'Due')
                          : (isZh ? '今日待办' : 'Todo')}
                      </span>
                      <span className="hub-upcoming-title">{item.title}</span>
                    </button>
                  ))}
                </div>
              )}

              <div className="hub-upcoming-section">
                <span className="hub-upcoming-heading">
                  {isZh ? '未来 7 天节点' : 'Next 7 Days'}
                </span>
                {nextSevenDaysEvents.length === 0 ? (
                  <div className="hub-subtitle" style={{ padding: '4px 0' }}>
                    {isZh ? '未来 7 天内没有新增截止或待办' : 'No upcoming deadlines in the next 7 days'}
                  </div>
                ) : (
                  <div className="hub-schedule-list">
                    {nextSevenDaysEvents.slice(0, 6).map(ev => (
                      <button
                        key={ev.id}
                        data-todo-row={ev.kind === 'todo' ? ev.id.slice('todo:'.length) : undefined}
                        data-todo-open={ev.kind === 'todo' ? '' : undefined}
                        type="button"
                        className="hub-upcoming-item"
                        onClick={() => {
                          if (ev.projectId) onOpenProject(ev.projectId)
                          else onNavigate('todos')
                        }}
                      >
                        <span className="hub-upcoming-date">{formatShortMd(ev.date)}</span>
                        <span
                          className={
                            ev.kind === 'due'
                              ? 'hub-badge hub-badge--warning'
                              : 'hub-badge hub-badge--accent'
                          }
                        >
                          {ev.kind === 'due'
                            ? (isZh ? '截止' : 'Due')
                            : (isZh ? '待办' : 'Todo')}
                        </span>
                        <span className="hub-upcoming-title">{ev.title}</span>
                      </button>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </article>

          {/* 右下：平面速记便笺卡（无拟真图钉） */}
          <article className="hub-card">
            <header className="hub-card-header">
              <div className="hub-card-title-group">
                <h2 className="hub-card-title">
                  <StickyNote />
                  <span>{isZh ? '速记便笺' : 'Quick Notes'}</span>
                </h2>
                <button
                  type="button"
                  className="hub-btn hub-btn--ghost hub-btn--sm hub-btn--icon"
                  disabled={readOnly || creatingNote}
                  title={isZh ? '新建便签' : 'New note'}
                  aria-label={isZh ? '新建便签' : 'New note'}
                  onClick={() => void handleQuickNewNote()}
                >
                  <Plus />
                </button>
              </div>
              <button
                type="button"
                className="hub-link-btn"
                onClick={() => onNavigate('notes')}
              >
                <span>{isZh ? `全部 ${state.notes.length} 条` : `All ${state.notes.length}`}</span>
                <ArrowRight />
              </button>
            </header>

            <div className="hub-card-body">
              {compactNotes.length === 0 ? (
                <div className="hub-empty" style={{ padding: '14px 0' }}>
                  <span>
                    {isZh
                      ? '暂无速记，点击右上角 + 记录项目备忘'
                      : 'No notes yet. Click + to jot down a project memo'}
                  </span>
                </div>
              ) : (
                <div className="hub-notes-compact-list">
                  {compactNotes.map(note => (
                    <StickyNoteCard
                      key={note.id}
                      note={note}
                      readOnly={readOnly}
                      language={language}
                      autoFocus={note.id === justCreatedNoteId}
                      onUpsertNote={onUpsertNote}
                      onDeleteNote={onDeleteNote}
                      onNoteToTodo={onNoteToTodo}
                    />
                  ))}
                </div>
              )}
            </div>
          </article>
        </div>
      </div>
    </section>
  )
}

export default WorkbenchView
