import { StandardReminders } from './library/StandardReminders'
import { progressBasis } from './ProjectFields'
import type { SaveNote } from './NoteDrafts'
import { TodoEntry, todoRow } from './TodoEntry'
import { useMemo, useState } from 'react'
import {
  ArrowRight,
  Calendar as CalendarIcon,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  FolderKanban,
  Plus,
  StickyNote,
} from 'lucide-react'
import {
  computeWorkbenchMetrics,
  isProjectDone,
  isProjectActive,
  isProjectNeedsAttention,
  type HubProject,
  type HubStage,
  type HubState,
  type HubTodo,
} from '../bridge/hub'
import {
  formatIsoDate,
  getGreeting,
  getLunarDayInfo,
  getMonthGrid,
  getNextHolidayCountdown,
  getWeekDays,
  parseIsoDate,
} from './lunarCalendar'
import { StickyNoteCard } from './NotesPage'
import { useCalendarDayFocus } from './useCalendarDayFocus'
import { useLocalToday } from './useLocalToday'

export type WorkbenchViewProps = {
  session: string
  openLibrary: (id: string) => void
  stale: () => void
  state: HubState
  readOnly: boolean
  busy: boolean
  language: 'zh' | 'en'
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

const WEEKDAYS_ZH = ['一', '二', '三', '四', '五', '六', '日'] as const
const WEEKDAYS_EN = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] as const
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
  session, openLibrary, stale,
  state,
  readOnly,
  busy,
  language,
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
  const todayLunar = useMemo(() => getLunarDayInfo(today), [today])
  const holiday = useMemo(() => getNextHolidayCountdown(today), [today])
  const metrics = useMemo(() => computeWorkbenchMetrics(state, todayIso), [state, todayIso])
  const weekBounds = useMemo(() => getWeekBoundsIso(todayIso), [todayIso])

  // Sticky notes strip: auto-open if pinned notes exist, user toggle overrides
  const [notesStripOverride, setNotesStripOverride] = useState<boolean | null>(null)
  const hasPinnedNotes = useMemo(() => state.notes.some(n => n.pinned), [state.notes])
  const notesStripOpen = notesStripOverride ?? hasPinnedNotes

  // Todo card state
  const [todoTab, setTodoTab] = useState<TodoTab>('today')
  const [quickTodoTitle, setQuickTodoTitle] = useState('')
  const [quickTodoProjectId, setQuickTodoProjectId] = useState<string>('')
  const [addingTodo, setAddingTodo] = useState(false)

  // Project card state
  const [projectTab, setProjectTab] = useState<ProjectTab>('attention')

  // Calendar state
  const [calendarDate, setCalendarDate] = useState<string | null>(null)
  const [calMonthExpanded, setCalMonthExpanded] = useState(false)
  const selectedIso = calendarDate ?? todayIso
  const calAnchor = useMemo(() => parseIsoDate(selectedIso), [selectedIso])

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

  // Todos segmented lists
  const { todayTodos, weekTodos, allOpenTodos } = useMemo(() => {
    const open = state.todos.filter(t => !t.completed)
    const todayList = open.filter(t => t.dueDate !== null && t.dueDate <= todayIso)
    const weekList = open.filter(
      t => t.dueDate !== null && t.dueDate <= weekBounds.endIso,
    )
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

  // Projects segmented lists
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

  // Sticky notes sorted (pinned first, then updatedAt desc)
  const stripNotes = useMemo(() => {
    return state.notes
      .slice()
      .sort((a, b) => {
        if (a.pinned !== b.pinned) return a.pinned ? -1 : 1
        return b.updatedAt - a.updatedAt
      })
      .slice(0, 6)
  }, [state.notes])

  // Calendar cells & event counts by date
  const eventCountByIso = useMemo(() => {
    const counts = new Map<string, number>()
    for (const p of state.projects) {
      if (isProjectDone(p, state.prefs.stages)) continue
      if (p.dueDate) counts.set(p.dueDate, (counts.get(p.dueDate) ?? 0) + 1)
    }
    for (const t of state.todos) {
      if (!t.completed && t.dueDate) {
        counts.set(t.dueDate, (counts.get(t.dueDate) ?? 0) + 1)
      }
    }
    return counts
  }, [state.projects, state.todos, state.prefs.stages])

  const calendarCells = useMemo(() => {
    if (calMonthExpanded) {
      return getMonthGrid(calAnchor.getFullYear(), calAnchor.getMonth(), today)
    }
    return getWeekDays(calAnchor, today)
  }, [calAnchor, calMonthExpanded, today])
  const calendarFocus = useCalendarDayFocus(calendarCells, selectedIso, language)

  const selectedDayInfo = useMemo(() => {
    const d = parseIsoDate(selectedIso)
    const lunar = getLunarDayInfo(d)
    const dayItems: { id: string; title: string; kind: 'due' | 'todo'; projectId?: string }[] = []
    for (const p of state.projects) {
      if (!isProjectDone(p, state.prefs.stages) && p.dueDate === selectedIso) {
        dayItems.push({ id: `p-${p.id}`, title: p.name, kind: 'due', projectId: p.id })
      }
    }
    for (const t of state.todos) {
      if (!t.completed && t.dueDate === selectedIso) {
        dayItems.push({
          id: `t-${t.id}`,
          title: t.title,
          kind: 'todo',
          ...(t.projectId ? { projectId: t.projectId } : {}),
        })
      }
    }
    return { date: d, lunar, dayItems }
  }, [selectedIso, state.projects, state.todos, state.prefs.stages])

  const handleToggleNotesBtn = async () => {
    const nextOpen = !notesStripOpen
    setNotesStripOverride(nextOpen)
    if (nextOpen && state.notes.length === 0 && !readOnly) {
      await onUpsertNote({ content: '', color: 'yellow' })
    }
  }

  const handleQuickAddSubmit = async () => {
    const trimmed = quickTodoTitle.trim()
    if (!trimmed || readOnly || addingTodo) return
    setAddingTodo(true)
    try {
      const submittedToday = refreshToday()
      const targetDue = todoTab === 'today' || todoTab === 'week' ? submittedToday : null
      const targetProject = quickTodoProjectId || null
      if (await onQuickAddTodo(trimmed, targetProject, targetDue)) setQuickTodoTitle('')
    } finally {
      setAddingTodo(false)
    }
  }

  const stepCalendar = (delta: number) => {
    const next = calMonthExpanded
      ? new Date(calAnchor.getFullYear(), calAnchor.getMonth() + delta, 1)
      : new Date(calAnchor.getFullYear(), calAnchor.getMonth(), calAnchor.getDate() + delta * 7)
    setCalendarDate(formatIsoDate(next))
  }

  const jumpCalendarToday = () => {
    refreshToday()
    setCalendarDate(null)
  }

  // Greeting date line
  const dateSubtitle = useMemo(() => {
    const mm = String(today.getMonth() + 1).padStart(2, '0')
    const dd = String(today.getDate()).padStart(2, '0')
    const weekday = FULL_WEEKDAY_ZH[today.getDay()] ?? ''
    if (!isZh) {
      const enDate = today.toLocaleDateString('en-US', {
        weekday: 'short',
        month: 'short',
        day: 'numeric',
      })
      return todayLunar.solarTerm ? `${enDate} · ${todayLunar.solarTerm}` : enDate
    }
    const base = `${mm}月${dd}日 ${weekday} · 农历${todayLunar.lunarFull}`
    return todayLunar.solarTerm ? `${base} · ${todayLunar.solarTerm}` : base
  }, [isZh, today, todayLunar])

  // Stage bar chart max
  const maxStageCount = useMemo(
    () => Math.max(1, ...metrics.stageDistribution.map(s => s.count)),
    [metrics.stageDistribution],
  )

  // Donut ring SVG geometry
  const donutRadius = 35
  const donutCircumference = 2 * Math.PI * donutRadius
  const weekTotal = metrics.weekCompleted + metrics.weekPending + metrics.weekOverdue
  const completedArc = weekTotal > 0 ? (metrics.weekCompleted / weekTotal) * donutCircumference : 0
  const pendingArc = weekTotal > 0 ? (metrics.weekPending / weekTotal) * donutCircumference : 0
  const overdueArc = weekTotal > 0 ? (metrics.weekOverdue / weekTotal) * donutCircumference : 0

  return (
    <section data-search-dirty={!!quickTodoTitle} className="hub-page" aria-label={isZh ? '工作台' : 'Workbench'}>
      {/* 顶部问候与快捷操作 */}
      <header className="hub-topbar">
        <div className="hub-topbar-left">
          <div className="hub-topbar-title-row">
            <h1 className="hub-title">{getGreeting(hour, language)}</h1>
            <span className="hub-subtitle">{dateSubtitle}</span>
          </div>
        </div>

        <div className="hub-topbar-actions">
          {state.prefs.showHolidayCountdown && holiday && (
            <div className="hub-holiday-pill" title={`${holiday.name} ${holiday.rangeText}`}>
              <span className="hub-holiday-days">
                {holiday.daysUntil === 0
                  ? (isZh ? '假期中' : 'On Holiday')
                  : (isZh ? `${holiday.daysUntil} 天` : `${holiday.daysUntil}d`)}
              </span>
              <span className="hub-holiday-sep" aria-hidden="true" />
              <span className="hub-holiday-desc">
                {isZh
                  ? `距${holiday.name} ${holiday.rangeText} · 放 ${holiday.offDays} 天`
                  : `${holiday.name} ${holiday.rangeText} · ${holiday.offDays}d off`}
              </span>
            </div>
          )}

          <button
            type="button"
            className={`hub-btn${notesStripOpen ? ' hub-btn--active' : ''}`}
            aria-pressed={notesStripOpen}
            onClick={() => void handleToggleNotesBtn()}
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

      {state.libraryItems.some(item => item.expiryDate || item.validity === 'superseded' || item.validity === 'obsolete') &&
        <StandardReminders key={state.revision} state={state} session={session} open={openLibrary} zh={isZh} stale={stale} />}

      {/* 三张核心 KPI 卡片 */}
      <div className="hub-kpi-grid">
        <button
          type="button"
          className="hub-kpi-card"
          onClick={() => onNavigate('projects', 'active')}
        >
          <div className="hub-kpi-info">
            <span className="hub-kpi-label">{isZh ? '进行中项目' : 'Active Projects'}</span>
            <div className="hub-kpi-value-row">
              <span className="hub-kpi-value">{metrics.activeProjectsCount}</span>
              <span className="hub-kpi-unit">{isZh ? '个' : ''}</span>
            </div>
            <span className="hub-kpi-sub">
              {isZh
                ? `其中 ${metrics.attentionProjectsCount} 个需要关注`
                : `${metrics.attentionProjectsCount} need attention`}
            </span>
          </div>
          <div className="hub-kpi-visual" aria-hidden="true">
            <div className="hub-kpi-bars">
              {metrics.stageDistribution.map(item => {
                const heightPx =
                  item.count === 0 ? 5 : Math.max(8, Math.round((item.count / maxStageCount) * 36))
                return (
                  <span
                    key={item.stageId}
                    className="hub-kpi-bar"
                    title={`${item.name}: ${item.count}`}
                    style={{
                      height: `${heightPx}px`,
                      backgroundColor: item.count > 0 ? item.color : 'var(--dot, var(--line))',
                    }}
                  />
                )
              })}
            </div>
          </div>
        </button>

        <button
          type="button"
          className="hub-kpi-card"
          onClick={() => onNavigate('projects', 'attention')}
        >
          <div className="hub-kpi-info">
            <span className="hub-kpi-label">{isZh ? '需要关注' : 'Needs Attention'}</span>
            <div className="hub-kpi-value-row">
              <span className="hub-kpi-value">{metrics.attentionProjectsCount}</span>
              <span className="hub-kpi-unit">{isZh ? '个' : ''}</span>
            </div>
            <span className="hub-kpi-sub">
              {isZh
                ? `两周内 ${metrics.dueWithin14DaysCount} 项到期`
                : `${metrics.dueWithin14DaysCount} due in 14d`}
            </span>
          </div>
          <div className="hub-kpi-visual" aria-hidden="true">
            <div className="hub-kpi-dots14">
              {metrics.fourteenDayDots.map((dot, idx) => (
                <span
                  key={dot.date}
                  title={`${dot.date}: ${dot.count}`}
                  className={
                    dot.hasDue
                      ? idx <= 2 || dot.count > 1
                        ? 'hub-kpi-dot14 hub-kpi-dot14--urgent'
                        : 'hub-kpi-dot14 hub-kpi-dot14--due'
                      : 'hub-kpi-dot14'
                  }
                />
              ))}
            </div>
          </div>
        </button>

        <button
          type="button"
          className="hub-kpi-card"
          onClick={() => onNavigate('todos')}
        >
          <div className="hub-kpi-info">
            <span className="hub-kpi-label">{isZh ? '待办' : 'Todos'}</span>
            <div className="hub-kpi-value-row">
              <span className="hub-kpi-value">{metrics.openTodosCount}</span>
              <span className="hub-kpi-unit">{isZh ? '项' : ''}</span>
            </div>
            <span className="hub-kpi-sub">
              {isZh
                ? `今天 ${metrics.todayTodosCount} · 逾期 ${metrics.overdueTodosCount} · 本周完成 ${metrics.weekCompletedCount}`
                : `Today ${metrics.todayTodosCount} · Overdue ${metrics.overdueTodosCount} · Done ${metrics.weekCompletedCount}`}
            </span>
          </div>
          <div className="hub-kpi-visual" aria-hidden="true">
            <div className="hub-kpi-dots7">
              {metrics.sevenDayDots.map(dot => (
                <span
                  key={dot.date}
                  title={`${dot.date}: ${dot.completedCount}`}
                  className={
                    dot.completedCount >= 3
                      ? 'hub-kpi-dot7 hub-kpi-dot7--strong'
                      : dot.completedCount > 0
                        ? 'hub-kpi-dot7 hub-kpi-dot7--active'
                        : 'hub-kpi-dot7'
                  }
                />
              ))}
            </div>
          </div>
        </button>
      </div>

      {/* 可折叠随手记纸质便签条 */}
      {notesStripOpen && (
        <section className="hub-notes-strip" aria-label={isZh ? '随手记' : 'Sticky Notes'}>
          <div className="hub-notes-strip-header">
            <div className="hub-notes-strip-left">
              <button
                type="button"
                className="hub-notes-strip-toggle"
                onClick={() => setNotesStripOverride(false)}
              >
                <ChevronDown size={15} />
                <span>{isZh ? '随手记' : 'Sticky Notes'}</span>
              </button>
              <button
                type="button"
                className="hub-btn hub-btn--ghost hub-btn--sm hub-btn--icon"
                disabled={readOnly}
                title={isZh ? '新建便签' : 'New note'}
                aria-label={isZh ? '新建便签' : 'New note'}
                onClick={() => void onUpsertNote({ content: '', color: 'yellow' })}
              >
                <Plus />
              </button>
            </div>
            <button
              type="button"
              className="hub-link-btn"
              onClick={() => onNavigate('notes')}
            >
              <span>
                {isZh ? `全部 ${state.notes.length} 张` : `All ${state.notes.length} notes`}
              </span>
              <ArrowRight />
            </button>
          </div>

          {stripNotes.length === 0 ? (
            <div className="hub-empty" style={{ padding: '12px 0' }}>
              <span>{isZh ? '点击上方 + 记下第一张随手便签' : 'Click + to jot a quick note'}</span>
            </div>
          ) : (
            <div className="hub-notes-wrap">
              {stripNotes.map((note, idx) => (
                <StickyNoteCard
                  key={note.id}
                  note={note}
                  readOnly={readOnly}
                  language={language}
                  autoFocus={idx === 0 && note.content === ''}
                  onUpsertNote={onUpsertNote}
                  onDeleteNote={onDeleteNote}
                  onNoteToTodo={onNoteToTodo}
                />
              ))}
            </div>
          )}
        </section>
      )}

      {/* 主两列内容区 */}
      <div className="hub-wb-main">
        {/* 左列：待办 + 项目 */}
        <div className="hub-wb-col">
          {/* 左上：待办卡片 */}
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

          {/* 左下：项目卡片 */}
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
                    <span>{isZh ? '项目' : 'Project'}</span>
                    <span>{isZh ? '截止' : 'Due'}</span>
                    <span>{isZh ? '进度' : 'Progress'}</span>
                  </div>
                  {visibleProjects.slice(0, 7).map(project => {
                    const stage = stageMap.get(project.stageId)
                    const dueTone = getDueTone(project.dueDate, todayIso)
                    return (
                      <button
                        key={project.id}
                        type="button"
                        className="hub-proj-table-row"
                        onClick={() => onOpenProject(project.id)}
                      >
                        <div className="hub-proj-name-cell">
                          <span
                            className="hub-stage-ring"
                            style={{ borderColor: project.color ?? stage?.color ?? 'var(--accent)' }}
                            aria-hidden="true"
                          />
                          <div className="hub-proj-name-text">
                            <span className="hub-proj-name-main">{project.name}</span>
                            <span className="hub-proj-stage-sub">
                              {stage?.name ?? (isZh ? '未分阶段' : 'Unstaged')}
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
                          <span className="hub-progress-pct" title={progressBasis(project, isZh)}>{project.progress}%</span>
                        </div>
                      </button>
                    )
                  })}
                </div>
              )}
            </div>
          </article>
        </div>

        {/* 右列：日历 + 近期日程 & 本周待办环形统计 */}
        <div className="hub-wb-col">
          {/* 右上：日历 + 近期日程 */}
          <article className="hub-card">
            <header className="hub-card-header">
              <div className="hub-card-title-group">
                <h2 className="hub-card-title hub-num">
                  <CalendarIcon />
                  <span>
                    {isZh
                      ? `${calAnchor.getFullYear()}年${calAnchor.getMonth() + 1}月`
                      : `${calAnchor.getFullYear()}-${String(calAnchor.getMonth() + 1).padStart(2, '0')}`}
                  </span>
                </h2>
              </div>
              <div className="hub-cal-controls">
                <button
                  type="button"
                  className="hub-btn hub-btn--ghost hub-btn--sm hub-btn--icon"
                  aria-label={isZh ? '上一周期' : 'Previous'}
                  onClick={() => stepCalendar(-1)}
                >
                  <ChevronLeft />
                </button>
                <button
                  type="button"
                  className="hub-btn hub-btn--ghost hub-btn--sm"
                  onClick={jumpCalendarToday}
                >
                  {isZh ? '今天' : 'Today'}
                </button>
                <button
                  type="button"
                  className="hub-btn hub-btn--ghost hub-btn--sm hub-btn--icon"
                  aria-label={isZh ? '下一周期' : 'Next'}
                  onClick={() => stepCalendar(1)}
                >
                  <ChevronRight />
                </button>
                <button
                  type="button"
                  className="hub-btn hub-btn--sm"
                  aria-pressed={calMonthExpanded}
                  onClick={() => setCalMonthExpanded(v => !v)}
                >
                  {calMonthExpanded
                    ? (isZh ? '收起整月' : 'Week')
                    : (isZh ? '展开整月' : 'Month')}
                </button>
              </div>
            </header>

            <div className="hub-card-body">
              <div className="hub-cal-weekdays" aria-hidden="true">
                {(isZh ? WEEKDAYS_ZH : WEEKDAYS_EN).map(wd => (
                  <span key={wd}>{wd}</span>
                ))}
              </div>

              <div className="hub-cal-grid" ref={calendarFocus.gridRef} role="group" aria-label={isZh ? '选择日期' : 'Choose a date'}>
                {calendarCells.map(cell => {
                  const hasEvent = (eventCountByIso.get(cell.iso) ?? 0) > 0
                  const isSelected = cell.iso === selectedIso
                  const classes = [
                    'hub-cal-cell',
                    !cell.inMonth && calMonthExpanded ? 'hub-cal-cell--outside' : '',
                    cell.isWeekend ? 'hub-cal-cell--weekend' : '',
                    cell.isToday ? 'hub-cal-cell--today' : '',
                    isSelected ? 'hub-cal-cell--selected' : '',
                  ]
                    .filter(Boolean)
                    .join(' ')

                  return (
                    <button
                      key={cell.iso}
                      type="button"
                      className={classes}
                      {...calendarFocus.dayProps(cell)}
                      onClick={() => setCalendarDate(cell.iso)}
                    >
                      <span className="hub-cal-day">{cell.day}</span>
                      <span
                        className={`hub-cal-lunar${cell.solarTerm ? ' hub-cal-lunar--term' : ''}`}
                      >
                        {cell.lunarShort}
                      </span>
                      {hasEvent && <span className="hub-cal-dot" aria-hidden="true" />}
                    </button>
                  )
                })}
              </div>

              <div className="hub-cal-selected-bar">
                <span>
                  {formatShortMd(selectedIso)}
                  {isZh && selectedDayInfo.lunar.lunarFull
                    ? ` · ${selectedDayInfo.lunar.lunarFull}`
                    : ''}
                  {selectedDayInfo.lunar.solarTerm ? ` · ${selectedDayInfo.lunar.solarTerm}` : ''}
                  {isZh
                    ? ` · ${selectedDayInfo.dayItems.length} 项日程`
                    : ` · ${selectedDayInfo.dayItems.length} item${selectedDayInfo.dayItems.length === 1 ? '' : 's'}`}
                </span>
                <button
                  type="button"
                  className="hub-link-btn"
                  onClick={() => onNavigate('todoCalendar')}
                >
                  <span>{isZh ? '去日历' : 'Calendar'}</span>
                  <ChevronRight />
                </button>
              </div>

              {selectedDayInfo.dayItems.length > 0 && (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  {selectedDayInfo.dayItems.slice(0, 3).map(item => (
                    <button
                      key={item.id}
                      data-todo-row={item.kind==='todo' ? item.id.slice(2) : undefined}
                      data-todo-open={item.kind==='todo' ? '' : undefined}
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
                          ? (isZh ? '截止' : 'Due')
                          : (isZh ? '待办' : 'Todo')}
                      </span>
                      <span className="hub-upcoming-title">{item.title}</span>
                    </button>
                  ))}
                </div>
              )}

              <div className="hub-upcoming-section">
                <span className="hub-upcoming-heading">
                  {isZh ? '近期日程' : 'Upcoming (30d)'}
                </span>
                {metrics.upcomingEvents.length === 0 ? (
                  <div className="hub-subtitle" style={{ padding: '4px 0' }}>
                    {isZh ? '30 天内没有项目截止和审查' : 'No deadlines in the next 30 days'}
                  </div>
                ) : (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
                    {metrics.upcomingEvents.slice(0, 5).map(ev => (
                      <button
                        key={ev.id}
                        data-todo-row={ev.kind==='todo' ? ev.id.slice('todo:'.length) : undefined}
                        data-todo-open={ev.kind==='todo' ? '' : undefined}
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
                              : ev.kind === 'start'
                                ? 'hub-badge hub-badge--success'
                                : 'hub-badge hub-badge--accent'
                          }
                        >
                          {ev.kind === 'due'
                            ? (isZh ? '截止' : 'Due')
                            : ev.kind === 'start'
                              ? (isZh ? '启动' : 'Start')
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

          {/* 右下：本周待办环形统计 */}
          <article className="hub-card">
            <header className="hub-card-header">
              <h2 className="hub-card-title">{isZh ? '本周待办' : 'This Week'}</h2>
              <span className="hub-subtitle hub-num">{metrics.weekRangeLabel}</span>
            </header>

            <div className="hub-card-body">
              <div className="hub-donut-wrap">
                <div className="hub-donut-svg-box">
                  <svg width="92" height="92" viewBox="0 0 92 92" aria-hidden="true">
                    <circle
                      cx="46"
                      cy="46"
                      r={donutRadius}
                      fill="none"
                      stroke="var(--line)"
                      strokeWidth="9"
                    />
                    {weekTotal > 0 && (
                      <>
                        <circle
                          cx="46"
                          cy="46"
                          r={donutRadius}
                          fill="none"
                          stroke="var(--success)"
                          strokeWidth="9"
                          strokeDasharray={`${completedArc} ${donutCircumference}`}
                          strokeDashoffset={0}
                          transform="rotate(-90 46 46)"
                        />
                        <circle
                          cx="46"
                          cy="46"
                          r={donutRadius}
                          fill="none"
                          stroke="var(--blue, var(--accent))"
                          strokeWidth="9"
                          strokeDasharray={`${pendingArc} ${donutCircumference}`}
                          strokeDashoffset={-completedArc}
                          transform="rotate(-90 46 46)"
                        />
                        <circle
                          cx="46"
                          cy="46"
                          r={donutRadius}
                          fill="none"
                          stroke="var(--danger)"
                          strokeWidth="9"
                          strokeDasharray={`${overdueArc} ${donutCircumference}`}
                          strokeDashoffset={-(completedArc + pendingArc)}
                          transform="rotate(-90 46 46)"
                        />
                      </>
                    )}
                  </svg>
                  <div className="hub-donut-center">
                    <span className="hub-donut-pct">
                      {metrics.weekCompletionRate !== null ? `${metrics.weekCompletionRate}%` : '—'}
                    </span>
                    <span className="hub-donut-lbl">{isZh ? '已完成' : 'Done'}</span>
                  </div>
                </div>

                <div className="hub-donut-legend">
                  <div className="hub-donut-legend-row">
                    <span className="hub-donut-legend-left">
                      <span className="hub-legend-dot" style={{ background: 'var(--success)' }} />
                      <span>{isZh ? '已完成' : 'Completed'}</span>
                    </span>
                    <span className="hub-donut-legend-val">{metrics.weekCompleted}</span>
                  </div>
                  <div className="hub-donut-legend-row">
                    <span className="hub-donut-legend-left">
                      <span
                        className="hub-legend-dot"
                        style={{ background: 'var(--blue, var(--accent))' }}
                      />
                      <span>{isZh ? '待完成' : 'Pending'}</span>
                    </span>
                    <span className="hub-donut-legend-val">{metrics.weekPending}</span>
                  </div>
                  <div className="hub-donut-legend-row">
                    <span className="hub-donut-legend-left">
                      <span className="hub-legend-dot" style={{ background: 'var(--danger)' }} />
                      <span>{isZh ? '已逾期' : 'Overdue'}</span>
                    </span>
                    <span className="hub-donut-legend-val">{metrics.weekOverdue}</span>
                  </div>
                </div>
              </div>
            </div>
          </article>
        </div>
      </div>
    </section>
  )
}

export default WorkbenchView
