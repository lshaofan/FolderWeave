import { TodoEntry, todoRow } from './TodoEntry'
import { useSearchSelection, type SearchSelection } from './SearchNavigation'
import { useEffect, useMemo, useRef, useState } from 'react'
import {
  Calendar as CalendarIcon,
  Check,
  CheckSquare,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Download,
  ListTodo,
  PanelRightClose,
  PanelRightOpen,
  Plus,
  Rocket,
  Trash2,
} from 'lucide-react'
import {
  serializeCompletedTodosCsv,
  taskProgress,
  type HubProject,
  type HubState,
  type HubSubtask,
  type HubTodo,
  type HubTodoInput,
  type HubTodoPriority,
} from '../bridge/hub'
import {
  exportCalendar, readCalendar, saveCalendarEvent,
  type CalendarView, type LocalCalendarEvent,
} from '../bridge/hubCalendar'
import {
  formatIsoDate,
  getMonthGrid,
  getWeekDays,
  parseIsoDate,
  type CalendarCell,
} from './lunarCalendar'
import { useCalendarDayFocus } from './useCalendarDayFocus'
import { useLocalToday } from './useLocalToday'
import { TodoCalendarDay, type ScheduledItem } from './TodoCalendarDay'
import { CALENDAR_DAY_MS, newCalendarEvent, TodoCalendarEditor, utcCalendarDate } from './TodoCalendarEditor'
import { calendarError, TodoCalendarExchange } from './TodoCalendarExchange'
import { TodoCalendarNotificationSetting } from './TodoCalendarReminders'

export type TodosViewProps = {
  session?: string
  selection?: SearchSelection
  state: HubState
  readOnly: boolean
  initialMode?: 'list' | 'calendar'
  language: 'zh' | 'en'
  onUpsertTodo: (input: HubTodoInput, revision?: number) => Promise<boolean>
  onDeleteTodo: (todoId: string) => Promise<void>
  onOpenProject: (projectId: string, todoId?: string) => void
  onOpenReview?: (projectId: string, reviewId: string) => void
  onExportCsv: (defaultName: string, csv: string) => Promise<void>
  onHandoff?: () => void
}

type SortMode = 'date' | 'project' | 'priority'
type StatusFilter = 'all' | 'open' | 'completed' | 'task'
type CalendarScale = 'day' | 'week' | 'month'

type CalendarEventItem = {
  id: string
  date: string
  title: string
  category: 'project_due' | 'review' | 'task' | 'todo' | 'project_start' | 'event' | 'holiday'
  completed?: boolean
  projectId?: string
  todoId?: string
  reviewId?: string
  scheduled?: ScheduledItem
}

const PRIORITY_WEIGHT: Record<HubTodoPriority, number> = {
  urgent: 0,
  high: 1,
  medium: 2,
  low: 3,
}

const PRIORITY_META: Record<
  HubTodoPriority,
  { zh: string; en: string; color: string; bg: string }
> = {
  urgent: { zh: '紧急', en: 'Urgent', color: 'var(--danger)', bg: 'color-mix(in srgb, var(--danger) 14%, transparent)' },
  high: { zh: '高', en: 'High', color: 'var(--warning)', bg: 'color-mix(in srgb, var(--warning) 14%, transparent)' },
  medium: { zh: '中', en: 'Medium', color: 'var(--accent)', bg: 'color-mix(in srgb, var(--accent) 12%, transparent)' },
  low: { zh: '低', en: 'Low', color: 'var(--muted)', bg: 'var(--hover)' },
}

const EVENT_COLORS: Record<CalendarEventItem['category'], string> = {
  project_due: 'var(--danger)',
  review: 'var(--purple)',
  task: 'var(--blue)',
  todo: 'var(--accent)',
  project_start: 'var(--success)',
  event: 'var(--accent)',
  holiday: 'var(--warning)',
}

function addDays(base: Date, days: number): Date {
  return new Date(base.getFullYear(), base.getMonth(), base.getDate() + days)
}

function formatMonthDayZh(iso: string): string {
  const d = parseIsoDate(iso)
  if (Number.isNaN(d.getTime())) return iso
  return `${d.getMonth() + 1}月${d.getDate()}日`
}

function makeSubtaskId(): string {
  return `st-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`
}

export function TodosView({
  session,
  selection,
  state,
  readOnly,
  initialMode = 'list',
  language,
  onUpsertTodo,
  onDeleteTodo,
  onOpenProject,
  onOpenReview,
  onExportCsv,
  onHandoff,
}: TodosViewProps) {
  const zh = language === 'zh'
  const { today, todayIso, refreshToday } = useLocalToday()

  const [mode, setMode] = useState<'list' | 'calendar'>(initialMode)
  const [filterProject, setFilterProject] = useState<string>('all')
  const [filterPriority, setFilterPriority] = useState<string>('all')
  const [filterTag, setFilterTag] = useState<string>('all')
  const [filterStatus, setFilterStatus] = useState<StatusFilter>('all')
  const [sortBy, setSortBy] = useState<SortMode>('date')

  // Quick-add state
  const [quickTitle, setQuickTitle] = useState('')
  const [quickDate, setQuickDate] = useState('')
  const [quickProject, setQuickProject] = useState('')
  const [quickPriority, setQuickPriority] = useState<HubTodoPriority>('medium')
  const [quickTag, setQuickTag] = useState('')
  const listEdit = useRef(0)
  const calendarEdit = useRef(0)
  const [submitting, setSubmitting] = useState(false)

  // List UI state
  const [completedOpen, setCompletedOpen] = useState(false)
  const [subtaskDrafts, setSubtaskDrafts] = useState<Record<string, { value: string; revision: number }>>({})
  const [progressDrafts, setProgressDrafts] = useState<Record<string, { value: number; revision: number }>>({})
  const [editingTodoId, setEditingTodoId] = useState<string | null>(null)
  const [savingRename, setSavingRename] = useState(false)
  const [editingRevision, setEditingRevision] = useState(state.revision)
  const [editingTitle, setEditingTitle] = useState('')

  // Calendar UI state
  const [calScale, setCalScale] = useState<CalendarScale>('week')
  const [calendarDate, setCalendarDate] = useState<string | null>(null)
  const selectedDateIso = calendarDate ?? todayIso
  const anchorDate = useMemo(() => parseIsoDate(selectedDateIso), [selectedDateIso])
  const [drawerOpen, setDrawerOpen] = useState(true)
  const [calQuickTitle, setCalQuickTitle] = useState('')
  const [calendarReload, setCalendarReload] = useState(0)
  const [calendarResult, setCalendarResult] = useState<{ key: string; view?: CalendarView; error?: string }>()
  const [calendarEditor, setCalendarEditor] = useState<{
    event: LocalCalendarEvent; scope: { spaceId: string; revision: number }; session: string; isNew: boolean
  }>()
  const [importOpen, setImportOpen] = useState<'ics' | { holidayRevision: number }>()
  const [exporting, setExporting] = useState(false)
  const [calendarNotice, setCalendarNotice] = useState<{ message: string; error?: boolean }>()

  useEffect(() => {
    setMode(initialMode)
  }, [initialMode])
  useSearchSelection(selection)
  useEffect(() => {
    if (!selection) return
    setMode('list')
    setFilterProject('all')
    setFilterPriority('all')
    setFilterStatus('all')
    setFilterTag('all')
    setCompletedOpen(true)
  }, [selection])

  const projectMap = useMemo(() => {
    const map = new Map<string, HubProject>()
    for (const p of state.projects) map.set(p.id, p)
    return map
  }, [state.projects])

  const allTags = useMemo(() => {
    const set = new Set<string>(state.prefs.todoTags)
    for (const todo of state.todos) {
      for (const tag of todo.tags) set.add(tag)
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b))
  }, [state.prefs.todoTags, state.todos])

  const filteredTodos = useMemo(() => {
    const list = state.todos.filter(todo => {
      if (filterProject !== 'all') {
        if (filterProject === 'none' && todo.projectId !== null) return false
        if (filterProject !== 'none' && todo.projectId !== filterProject) return false
      }
      if (filterPriority !== 'all' && todo.priority !== filterPriority) return false
      if (filterTag !== 'all' && !todo.tags.includes(filterTag)) return false
      if (filterStatus === 'open' && todo.completed) return false
      if (filterStatus === 'completed' && !todo.completed) return false
      if (filterStatus === 'task' && todo.kind !== 'task') return false
      return true
    })

    const sorted = [...list]
    sorted.sort((a, b) => {
      if (sortBy === 'priority') {
        const diff = PRIORITY_WEIGHT[a.priority] - PRIORITY_WEIGHT[b.priority]
        if (diff !== 0) return diff
      } else if (sortBy === 'project') {
        const nameA = a.projectId ? (projectMap.get(a.projectId)?.name ?? '') : '\uffff'
        const nameB = b.projectId ? (projectMap.get(b.projectId)?.name ?? '') : '\uffff'
        const diff = nameA.localeCompare(nameB)
        if (diff !== 0) return diff
      }
      const dateA = a.dueDate ?? '9999-12-31'
      const dateB = b.dueDate ?? '9999-12-31'
      if (dateA !== dateB) return dateA.localeCompare(dateB)
      return b.updatedAt - a.updatedAt
    })
    return sorted
  }, [state.todos, filterProject, filterPriority, filterTag, filterStatus, sortBy, projectMap])

  const grouped = useMemo(() => {
    const overdue: HubTodo[] = []
    const dueToday: HubTodo[] = []
    const upcoming: HubTodo[] = []
    const undated: HubTodo[] = []
    const completed: HubTodo[] = []

    for (const todo of filteredTodos) {
      if (todo.completed) {
        completed.push(todo)
      } else if (!todo.dueDate) {
        undated.push(todo)
      } else if (todo.dueDate < todayIso) {
        overdue.push(todo)
      } else if (todo.dueDate === todayIso) {
        dueToday.push(todo)
      } else {
        upcoming.push(todo)
      }
    }
    return { overdue, dueToday, upcoming, undated, completed }
  }, [filteredTodos, todayIso])

  const completedCount = useMemo(
    () => state.todos.filter(t => t.completed).length,
    [state.todos],
  )

  const handleQuickAdd = async () => {
    const submitted = listEdit.current
    const title = quickTitle.trim()
    if (!title || readOnly || submitting) return
    setSubmitting(true)
    try {
      const saved = await onUpsertTodo({
        title,
        dueDate: quickDate || null,
        projectId: quickProject || null,
        priority: quickPriority,
        tags: quickTag ? [quickTag] : [],
        kind: 'todo',
      })
      if (!saved || listEdit.current !== submitted) return
      setQuickTitle('')
      setQuickTag('')
    } finally {
      setSubmitting(false)
    }
  }

  const handleCalendarQuickAdd = async () => {
    const submitted = calendarEdit.current
    const title = calQuickTitle.trim()
    if (!title || readOnly || submitting) return
    setSubmitting(true)
    try {
      const saved = await onUpsertTodo({
        title,
        dueDate: calendarDate ?? refreshToday(),
        projectId: filterProject !== 'all' && filterProject !== 'none' ? filterProject : null,
        priority: 'medium',
        kind: 'todo',
      })
      if (saved && calendarEdit.current === submitted) setCalQuickTitle('')
    } finally {
      setSubmitting(false)
    }
  }

  const handleExportCompleted = async () => {
    const csv = serializeCompletedTodosCsv(state.todos, state.projects)
    await onExportCsv('织档-已完成待办.csv', csv)
  }

  const clearProgressDraft = (todoId: string) => {
    setProgressDrafts(prev => {
      if (!(todoId in prev)) return prev
      const next = { ...prev }
      delete next[todoId]
      return next
    })
  }

  const handleToggleTodo = async (todo: HubTodo) => {
    if (readOnly) return
    clearProgressDraft(todo.id)
    await onUpsertTodo({
      id: todo.id,
      completed: !todo.completed,
    })
  }

  const handleUpgradeToTask = async (todo: HubTodo) => {
    if (readOnly) return
    await onUpsertTodo({
      id: todo.id,
      kind: 'task',
    })
  }

  const handleCommitProgress = async (todo: HubTodo, nextProgress: number) => {
    if (readOnly) return
    const draft = progressDrafts[todo.id]
    if (!draft) return
    if (await onUpsertTodo({ id: todo.id, progress: nextProgress }, draft.revision)) {
      setProgressDrafts(prev => {
        if (prev[todo.id] !== draft) return prev
        const next = { ...prev }
        delete next[todo.id]
        return next
      })
    }
  }

  const handleAddSubtask = async (todo: HubTodo) => {
    if (readOnly) return
    const draft = subtaskDrafts[todo.id]
    const text = draft?.value.trim()
    if (!draft || !text) return
    const nextSubtasks: HubSubtask[] = [
      ...todo.subtasks,
      { id: makeSubtaskId(), title: text, done: false },
    ]
    const saved = await onUpsertTodo({
      id: todo.id,
      subtasks: nextSubtasks,
    }, draft.revision)
    if (saved) setSubtaskDrafts(prev => {
      if (prev[todo.id] !== draft) return prev
      const next = { ...prev }
      delete next[todo.id]
      return next
    })
  }

  const handleToggleSubtask = async (todo: HubTodo, subtaskId: string) => {
    if (readOnly) return
    const nextSubtasks = todo.subtasks.map(s =>
      s.id === subtaskId ? { ...s, done: !s.done } : s,
    )
    await onUpsertTodo({
      id: todo.id,
      subtasks: nextSubtasks,
    })
  }

  const handleRemoveSubtask = async (todo: HubTodo, subtaskId: string) => {
    if (readOnly) return
    const nextSubtasks = todo.subtasks.filter(s => s.id !== subtaskId)
    await onUpsertTodo({
      id: todo.id,
      subtasks: nextSubtasks,
    })
  }

  const handleSaveRename = async (todo: HubTodo) => {
    if (savingRename || readOnly) return
    const trimmed = editingTitle.trim()
    if (!trimmed || trimmed === todo.title) {
      setEditingTodoId(null)
      return
    }
    setSavingRename(true)
    try {
      if (await onUpsertTodo({ id: todo.id, title: trimmed }, editingRevision)) {
        setEditingTodoId(current => current === todo.id ? null : current)
      }
    } finally {
      setSavingRename(false)
    }
  }

  // Calendar computations
  const calendarCells: CalendarCell[] = useMemo(() => {
    if (calScale === 'month') return getMonthGrid(anchorDate.getFullYear(), anchorDate.getMonth(), today)
    const week = getWeekDays(anchorDate, today)
    if (calScale === 'day') return week.filter(cell => cell.iso === selectedDateIso)
    return week
  }, [calScale, anchorDate, selectedDateIso, today])
  const calendarFocus = useCalendarDayFocus(calendarCells, selectedDateIso, language)
  const firstCalendarDate = calendarCells[0]?.iso ?? selectedDateIso
  const lastCalendarDate = calendarCells[calendarCells.length - 1]?.iso ?? selectedDateIso
  const calendarKey = JSON.stringify([session, state.spaceId, firstCalendarDate, lastCalendarDate, calendarReload, state.revision])
  const calendarView = calendarResult?.key === calendarKey ? calendarResult.view : undefined
  const calendarLoadError = calendarResult?.key === calendarKey ? calendarResult.error : undefined

  useEffect(() => {
    if (!session || mode !== 'calendar') return
    let current = true
    // 全天事项按 UTC 日表示，时段按本地日期显示。查询窗口保留两端的时区余量。
    void readCalendar(session, state.spaceId, {
      rangeStartMs: Math.max(0, Date.parse(firstCalendarDate) - CALENDAR_DAY_MS),
      rangeEndMs: Date.parse(lastCalendarDate) + 2 * CALENDAR_DAY_MS - 1,
    }).then(view => {
      if (current) setCalendarResult({ key: calendarKey, view })
    }).catch(error => {
      if (current) setCalendarResult({ key: calendarKey, error: calendarError(error, language) })
    })
    return () => { current = false }
  }, [calendarKey, firstCalendarDate, language, lastCalendarDate, mode, session, state.spaceId])

  const calendarRangeLabel = useMemo(() => {
    if (calScale === 'day') {
      return anchorDate.toLocaleDateString(zh ? 'zh-CN' : 'en-US', { dateStyle: 'full' })
    }
    if (calScale === 'month') {
      return zh
        ? `${anchorDate.getFullYear()}年${anchorDate.getMonth() + 1}月`
        : `${anchorDate.getFullYear()}-${String(anchorDate.getMonth() + 1).padStart(2, '0')}`
    }
    const first = calendarCells[0]
    const last = calendarCells[calendarCells.length - 1]
    if (!first || !last) return ''
    if (zh) {
      return `${first.year}年${first.monthIndex0 + 1}月${first.day}日 – ${last.monthIndex0 + 1}月${last.day}日`
    }
    return `${first.iso} – ${last.iso}`
  }, [calScale, anchorDate, calendarCells, zh])

  const eventsByDate = useMemo(() => {
    const map = new Map<string, CalendarEventItem[]>()
    const push = (ev: CalendarEventItem) => {
      const arr = map.get(ev.date)
      if (arr) arr.push(ev)
      else map.set(ev.date, [ev])
    }

    for (const proj of state.projects) {
      if (filterProject !== 'all' && filterProject !== proj.id) continue
      if (proj.dueDate) {
        push({
          id: `proj-due-${proj.id}`,
          date: proj.dueDate,
          title: proj.name,
          category: 'project_due',
          projectId: proj.id,
        })
      }
      if (proj.startDate) {
        push({
          id: `proj-start-${proj.id}`,
          date: proj.startDate,
          title: proj.name,
          category: 'project_start',
          projectId: proj.id,
        })
      }
    }

    for (const todo of filteredTodos) {
      if (todo.startDate && todo.startDate !== todo.dueDate) {
        push({
          id: `start-${todo.id}`, date: todo.startDate,
          title: (zh ? '开始 · ' : 'Start · ') + todo.title,
          category: todo.kind, completed: todo.completed, todoId: todo.id,
          ...(todo.projectId ? { projectId: todo.projectId } : {}),
        })
      }
      if (!todo.dueDate) continue
      push({
        id: `todo-${todo.id}`,
        date: todo.dueDate,
        title: todo.milestone ? (zh ? '里程碑 · ' : 'Milestone · ') + todo.title : todo.title,
        category: todo.kind,
        completed: todo.completed,
        ...(todo.projectId ? { projectId: todo.projectId } : {}),
        todoId: todo.id,
      })
    }

    for (const review of calendarView?.reviews ?? []) {
      if (!projectMap.has(review.projectId) || (filterProject !== 'all' && filterProject !== review.projectId)) continue
      push({ id: `review-${review.id}`, title: review.title, date: formatIsoDate(new Date(review.scheduledAtMs)),
        projectId: review.projectId, reviewId: review.id, category: 'review' })
    }

    if (filterProject === 'all' || filterProject === 'none') {
      for (const { event, occurrences } of calendarView?.entries ?? []) {
        if (filterStatus === 'task' || (filterStatus === 'open' && event.completed) ||
          (filterStatus === 'completed' && !event.completed)) continue
        for (const occurrence of occurrences) {
          const dateOf = event.allDay ? utcCalendarDate : (ms: number) => formatIsoDate(new Date(ms))
          const start = dateOf(occurrence.occurrenceStartMs)
          const end = dateOf(occurrence.occurrenceEndMs - 1)
          for (const cell of calendarCells) {
            if (cell.iso < start || cell.iso > end) continue
            push({ id: occurrence.occurrenceKey, date: cell.iso, title: event.title, category: 'event',
              completed: event.completed, scheduled: { event, occurrence } })
          }
        }
      }
    }
    for (const holiday of calendarView?.holidays ?? []) {
      if (!calendarCells.some(cell => cell.iso === holiday.date)) continue
      const prefix = holiday.kind === 'adjustedWorkday' ? (zh ? '补班 · ' : 'Workday · ') : ''
      push({ id: `holiday-${holiday.date}-${holiday.name}-${map.get(holiday.date)?.length ?? 0}`,
        date: holiday.date, title: prefix + holiday.name, category: 'holiday' })
    }

    return map
  }, [state.projects, filteredTodos, filterProject, filterStatus, zh, calendarView, calendarCells, projectMap])

  const selectedDateTodos = useMemo(
    () =>
      filteredTodos.filter(t => t.dueDate === selectedDateIso || t.startDate === selectedDateIso).sort((a, b) => Number(a.completed) - Number(b.completed)),
    [filteredTodos, selectedDateIso],
  )

  const upcomingTwoWeeks = useMemo(() => {
    const endIso = formatIsoDate(addDays(today, 14))
    return filteredTodos
      .filter(t => !t.completed && t.dueDate !== null && t.dueDate >= todayIso && t.dueDate <= endIso)
      .sort((a, b) => (a.dueDate ?? '').localeCompare(b.dueDate ?? ''))
  }, [filteredTodos, today, todayIso])

  const navigateCalendar = (delta: number) => {
    const next = calScale === 'month'
      ? new Date(anchorDate.getFullYear(), anchorDate.getMonth() + delta, 1)
      : addDays(anchorDate, delta * (calScale === 'week' ? 7 : 1))
    setCalendarDate(formatIsoDate(next))
  }

  const jumpToday = () => {
    refreshToday()
    setCalendarDate(null)
  }

  const switchMode = (next: 'list' | 'calendar') => {
    refreshToday()
    setMode(next)
  }

  function openCalendarEvent(event: LocalCalendarEvent, isNew = false) {
    if (!session || readOnly || !calendarView) return
    setCalendarEditor({ event, isNew, session, scope: { spaceId: state.spaceId, revision: calendarView.revision } })
  }

  function activateCalendarItem(item: CalendarEventItem) {
    setCalendarDate(item.date)
    if (item.scheduled) openCalendarEvent(item.scheduled.event)
    else if (item.reviewId && item.projectId) onOpenReview?.(item.projectId, item.reviewId)
    else if (!item.todoId && item.projectId) onOpenProject(item.projectId)
  }

  async function exportLocalCalendar() {
    if (!session || !calendarView || exporting) return
    if (!window.confirm(zh ? '导出整个工作空间的手动和导入日程，包含标题、重复规则和提醒，不受当前筛选限制。不含描述、待办和评审。同时包含原始 UID，可能带有邮箱。请确认可以分享。' : 'Export all manual and imported events in this workspace, including titles, recurrence and reminders, regardless of filters? Descriptions, todos and reviews are excluded. Original UIDs may contain email addresses. Check before sharing.')) return
    setExporting(true)
    setCalendarNotice(undefined)
    try {
      const result = await exportCalendar(session, { spaceId: state.spaceId, revision: calendarView.revision })
      if (result) setCalendarNotice({ message: zh ? `已导出 ${result.fileName}` : `Exported ${result.fileName}` })
    } catch (error) {
      setCalendarNotice({ message: calendarError(error, language), error: true })
    } finally {
      setExporting(false)
    }
  }

  const renderSource = (todo: HubTodo) => {
    const target = todo.target
    if (!target || target.spaceId !== state.spaceId || target.projectId !== todo.projectId || !projectMap.has(target.projectId)) return null
    return (
      <button type="button" className="hub-btn hub-btn--sm" onClick={() => onOpenProject(target.projectId, todo.id)}>
        {target.kind === 'file' ? (zh ? '定位文件' : 'Find file') : (zh ? '定位目录' : 'Find folder')}
      </button>
    )
  }

  const renderTodoRow = (todo: HubTodo) => {
    const project = todo.projectId ? projectMap.get(todo.projectId) : undefined
    const isOverdue = !todo.completed && todo.dueDate !== null && todo.dueDate < todayIso
    const pMeta = PRIORITY_META[todo.priority]
    const currentProgress = progressDrafts[todo.id]?.value ?? taskProgress(todo)
    const subtaskDone = todo.subtasks.filter(s => s.done).length

    return (
      <div
        key={todo.id}
        data-search-object={todo.id} {...todoRow(todo.id)}
        className="hub-card"
        style={{
          padding: '10px 12px',
          display: 'flex',
          flexDirection: 'column',
          gap: 8,
          opacity: todo.completed ? 0.72 : 1,
          borderColor: isOverdue ? 'color-mix(in srgb, var(--danger) 45%, var(--line))' : undefined,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
          <button
            type="button"
            className={`hub-check${todo.completed ? ' hub-check--done' : ''}`}
            aria-label={todo.completed ? (zh ? '标为未完成' : 'Mark incomplete') : (zh ? '标为已完成' : 'Mark complete')}
            disabled={readOnly}
            onClick={() => void handleToggleTodo(todo)}
          >
            {todo.completed && <Check size={12} strokeWidth={2.5} />}
          </button>

          <div style={{ flex: 1, minWidth: 160 }}>
            {editingTodoId === todo.id ? (
              <input
                className="hub-input"
                autoFocus
                value={editingTitle}
                readOnly={savingRename || readOnly}
                onChange={e => setEditingTitle(e.target.value)}
                onBlur={() => void handleSaveRename(todo)}
                onKeyDown={e => {
                  if (e.key === 'Enter' && !e.nativeEvent.isComposing) void handleSaveRename(todo)
                  if (e.key === 'Escape') setEditingTodoId(null)
                }}
                style={{ width: '100%', padding: '2px 8px' }}
              />
            ) : (
              <span
                onDoubleClick={() => {
                  if (readOnly || savingRename) return
                  setEditingRevision(state.revision)
                  setEditingTodoId(todo.id)
                  setEditingTitle(todo.title)
                }}
                style={{
                  fontWeight: 500,
                  textDecoration: todo.completed ? 'line-through' : 'none',
                  color: todo.completed ? 'var(--muted)' : 'var(--text)',
                  cursor: readOnly ? 'default' : 'text',
                }}
              >
                {todo.title}
              </span>
            )}
          </div>

          {todo.kind === 'task' && (
            <span
              className="hub-badge"
              style={{
                color: 'var(--blue)',
                background: 'color-mix(in srgb, var(--blue) 14%, transparent)',
              }}
            >
              {zh ? '任务' : 'Task'} {currentProgress}%
            </span>
          )}

          {project && (
            <button
              type="button"
              className="hub-pill"
              onClick={() => onOpenProject(project.id)}
              title={zh ? '打开所属项目' : 'Open project'}
              style={{ cursor: 'pointer' }}
            >
              {project.name}
            </button>
          )}

          <TodoEntry todo={todo} zh={zh} />
          {renderSource(todo)}
          {todo.dueDate && (
            <span
              className="hub-badge"
              style={{
                color: isOverdue ? 'var(--danger)' : 'var(--muted)',
                background: isOverdue
                  ? 'color-mix(in srgb, var(--danger) 12%, transparent)'
                  : 'var(--hover)',
              }}
            >
              {todo.dueDate}
            </span>
          )}

          <span
            className="hub-badge"
            style={{ color: pMeta.color, background: pMeta.bg }}
          >
            {zh ? pMeta.zh : pMeta.en}
          </span>

          {todo.tags.map(tag => (
            <span key={tag} className="hub-pill">
              #{tag}
            </span>
          ))}

          {!readOnly && todo.kind !== 'task' && !todo.completed && (
            <button
              type="button"
              className="hub-btn"
              onClick={() => void handleUpgradeToTask(todo)}
              title={zh ? '升级为可拆解子任务与进度的任务' : 'Upgrade to task'}
              style={{ fontSize: 12, padding: '3px 8px', gap: 4, display: 'inline-flex', alignItems: 'center' }}
            >
              <Rocket size={12} />
              {zh ? '升级为任务' : 'Upgrade'}
            </button>
          )}

          {!readOnly && (
            <button
              type="button"
              className="hub-btn"
              aria-label={zh ? '删除待办' : 'Delete todo'}
              onClick={() => void onDeleteTodo(todo.id)}
              style={{ padding: '4px 6px', color: 'var(--muted)' }}
            >
              <Trash2 size={14} />
            </button>
          )}
        </div>

        {todo.kind === 'task' && (
          <div
            style={{
              paddingLeft: 30,
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
              borderTop: '1px dashed var(--line)',
              paddingTop: 8,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
              <span style={{ fontSize: 12, color: 'var(--muted)', minWidth: 52 }}>
                {zh ? '任务进度' : 'Progress'}
              </span>
              <input
                type="range"
                min={0}
                max={100}
                step={5}
                disabled={readOnly}
                value={currentProgress}
                onChange={e =>
                  setProgressDrafts(prev => ({ ...prev, [todo.id]: { value: Number(e.target.value), revision: prev[todo.id]?.revision ?? state.revision } }))
                }
                onMouseUp={e => void handleCommitProgress(todo, Number((e.target as HTMLInputElement).value))}
                onTouchEnd={e => void handleCommitProgress(todo, Number((e.target as HTMLInputElement).value))}
                onKeyUp={e => void handleCommitProgress(todo, Number((e.target as HTMLInputElement).value))}
                style={{
                  flex: 1,
                  maxWidth: 220,
                  '--slider-progress': `${currentProgress}%`,
                } as React.CSSProperties}
              />
              <span style={{ fontSize: 12, fontWeight: 600, minWidth: 36 }}>{currentProgress}%</span>
              {todo.subtasks.length > 0 && (
                <span style={{ fontSize: 12, color: 'var(--muted)' }}>
                  {zh ? `子任务 ${subtaskDone}/${todo.subtasks.length}` : `Subtasks ${subtaskDone}/${todo.subtasks.length}`}
                </span>
              )}
            </div>

            {todo.subtasks.length > 0 && (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                {todo.subtasks.map(sub => (
                  <div
                    key={sub.id}
                    style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 13 }}
                  >
                    <input
                      type="checkbox"
                      checked={sub.done}
                      disabled={readOnly}
                      onChange={() => void handleToggleSubtask(todo, sub.id)}
                    />
                    <span
                      style={{
                        flex: 1,
                        textDecoration: sub.done ? 'line-through' : 'none',
                        color: sub.done ? 'var(--muted)' : 'var(--text)',
                      }}
                    >
                      {sub.title}
                    </span>
                    {!readOnly && (
                      <button
                        type="button"
                        className="hub-btn"
                        onClick={() => void handleRemoveSubtask(todo, sub.id)}
                        style={{ padding: '1px 5px', fontSize: 11, color: 'var(--muted)' }}
                      >
                        ×
                      </button>
                    )}
                  </div>
                ))}
              </div>
            )}

            {!readOnly && (
              <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                <input
                  className="hub-input"
                  value={subtaskDrafts[todo.id]?.value ?? ''}
                  onChange={e => {
                    const value = e.target.value
                    setSubtaskDrafts(prev => ({ ...prev, [todo.id]: {
                      value, revision: prev[todo.id]?.value ? prev[todo.id]!.revision : state.revision,
                    } }))
                  }}
                  onKeyDown={e => {
                    if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                      e.preventDefault()
                      void handleAddSubtask(todo)
                    }
                  }}
                  placeholder={zh ? '+ 添加子任务，按 Enter 确认…' : '+ Add subtask, press Enter…'}
                  style={{ flex: 1, maxWidth: 320, fontSize: 12, padding: '4px 8px' }}
                />
                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => void handleAddSubtask(todo)}
                  style={{ fontSize: 12, padding: '4px 8px' }}
                >
                  {zh ? '添加' : 'Add'}
                </button>
              </div>
            )}
          </div>
        )}
      </div>
    )
  }

  const renderGroup = (
    key: string,
    label: string,
    items: HubTodo[],
    accent?: string,
    collapsible = false,
  ) => {
    if (items.length === 0) return null
    const isOpen = collapsible ? completedOpen : true
    return (
      <section key={key} style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 8,
            cursor: collapsible ? 'pointer' : 'default',
            userSelect: 'none',
          }}
          onClick={collapsible ? () => setCompletedOpen(v => !v) : undefined}
        >
          {collapsible && (isOpen ? <ChevronDown size={15} /> : <ChevronRight size={15} />)}
          <h3 style={{ margin: 0, fontSize: 13, fontWeight: 600, color: accent ?? 'var(--muted)' }}>
            {label}
          </h3>
          <span className="hub-badge">{items.length}</span>
        </div>
        {isOpen && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
            {items.map(renderTodoRow)}
          </div>
        )}
      </section>
    )
  }

  const hasAnyFiltered = filteredTodos.length > 0
  const selectedEvents = eventsByDate.get(selectedDateIso) ?? []
  if (calendarEditor && calendarEditor.session === session && calendarEditor.scope.spaceId === state.spaceId && !readOnly) {
    return <TodoCalendarEditor event={calendarEditor.event} isNew={calendarEditor.isNew} language={language}
      close={() => setCalendarEditor(undefined)}
      save={async event => {
        try {
          await saveCalendarEvent(calendarEditor.session, calendarEditor.scope, event)
          setCalendarEditor(undefined)
          setCalendarReload(previous => previous + 1)
          return undefined
        } catch (error) {
          return calendarError(error, language)
        }
      }} />
  }
  if (importOpen && session && !readOnly) {
    const holidayRevision = typeof importOpen === 'object' ? importOpen.holidayRevision : undefined
    return <TodoCalendarExchange session={session} spaceId={state.spaceId} language={language}
      holidayRevision={holidayRevision} close={() => setImportOpen(undefined)} finish={count => {
        setImportOpen(undefined)
        setCalendarReload(previous => previous + 1)
        setCalendarNotice({ message: holidayRevision === undefined
          ? (zh ? `已导入 ${count} 项日程` : `Imported ${count} calendar event${count === 1 ? '' : 's'}`)
          : (zh ? `已导入 ${count} 个调休日期` : `Imported ${count} holiday date${count === 1 ? '' : 's'}`) })
      }} />
  }

  return (
    <div data-search-dirty={!!(quickTitle || calQuickTitle || editingTodoId || submitting ||
      Object.values(subtaskDrafts).some(row => row.value) || Object.keys(progressDrafts).length)}
      className="hub-page hub-page--flush" style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
      {/* Header */}
      <header className="hub-header">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <h1 style={{ margin: 0, fontSize: 19, fontWeight: 650, letterSpacing: '-0.01em' }}>
            {zh ? '待办' : 'Todos'}
          </h1>
          <span className="hub-badge">
            {state.todos.filter(t => !t.completed).length} {zh ? '项进行中' : 'open'}
          </span>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          {onHandoff && <button type="button" className="hub-btn hub-btn--sm" onClick={onHandoff}>{zh ? '离线交接' : 'Offline handoff'}</button>}
          <button
            type="button"
            className="hub-btn hub-btn--sm"
            disabled={completedCount === 0}
            onClick={() => void handleExportCompleted()}
          >
            <Download size={14} />
            {zh ? '导出已完成' : 'Export Completed'}
            {completedCount > 0 ? ` (${completedCount})` : ''}
          </button>

          <div className="hub-seg" role="tablist" aria-label={zh ? '视图切换' : 'View mode'}>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'calendar'}
              className={mode === 'calendar' ? 'hub-seg-active' : undefined}
              onClick={() => switchMode('calendar')}
            >
              <CalendarIcon size={14} />
              {zh ? '日历' : 'Calendar'}
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'list'}
              className={mode === 'list' ? 'hub-seg-active' : undefined}
              onClick={() => switchMode('list')}
            >
              <ListTodo size={14} />
              {zh ? '列表' : 'List'}
            </button>
          </div>
        </div>
      </header>

      <div
        style={{
          flex: 1,
          minHeight: 0,
          display: 'flex',
          flexDirection: 'column',
          gap: 14,
          padding: '16px 24px 24px',
          background: 'color-mix(in srgb, var(--surface), var(--shell) 44%)',
          overflow: 'hidden',
        }}
      >
      {/* Filter & Sort toolbar */}
      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
        <select
          className="hub-select hub-select--sm"
          aria-label={zh ? '按项目筛选' : 'Filter by project'}
          value={filterProject}
          onChange={e => setFilterProject(e.target.value)}
        >
          <option value="all">{zh ? '全部项目' : 'All projects'}</option>
          <option value="none">{zh ? '未关联项目' : 'No project'}</option>
          {state.projects.map(p => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>

        <select
          className="hub-select hub-select--sm"
          aria-label={zh ? '按优先级筛选' : 'Filter by priority'}
          value={filterPriority}
          onChange={e => setFilterPriority(e.target.value)}
        >
          <option value="all">{zh ? '全部优先级' : 'All priorities'}</option>
          <option value="urgent">{zh ? '紧急' : 'Urgent'}</option>
          <option value="high">{zh ? '高' : 'High'}</option>
          <option value="medium">{zh ? '中' : 'Medium'}</option>
          <option value="low">{zh ? '低' : 'Low'}</option>
        </select>

        <select
          className="hub-select hub-select--sm"
          aria-label={zh ? '按标签筛选' : 'Filter by tag'}
          value={filterTag}
          onChange={e => setFilterTag(e.target.value)}
        >
          <option value="all">{zh ? '全部标签' : 'All tags'}</option>
          {allTags.map(tag => (
            <option key={tag} value={tag}>
              #{tag}
            </option>
          ))}
        </select>

        <select
          className="hub-select hub-select--sm"
          aria-label={zh ? '按状态筛选' : 'Filter by status'}
          value={filterStatus}
          onChange={e => setFilterStatus(e.target.value as StatusFilter)}
        >
          <option value="all">{zh ? '全部状态' : 'All status'}</option>
          <option value="open">{zh ? '未完成' : 'Open'}</option>
          <option value="completed">{zh ? '已完成' : 'Completed'}</option>
          <option value="task">{zh ? '仅任务' : 'Tasks only'}</option>
        </select>

        <div style={{ marginLeft: 'auto', display: 'flex', alignItems: 'center', gap: 6 }}>
          <span style={{ fontSize: 12, color: 'var(--muted)' }}>{zh ? '排序' : 'Sort'}</span>
          <select
            className="hub-select hub-select--sm"
            aria-label={zh ? '排序方式' : 'Sort order'}
            value={sortBy}
            onChange={e => setSortBy(e.target.value as SortMode)}
          >
            <option value="date">{zh ? '按日期' : 'By date'}</option>
            <option value="project">{zh ? '按项目' : 'By project'}</option>
            <option value="priority">{zh ? '按优先级' : 'By priority'}</option>
          </select>
        </div>
      </div>

      {mode === 'list' ? (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 14, flex: 1, minHeight: 0, overflowY: 'auto' }}>
          {/* Quick-add bar */}
          <div className="hub-card hub-todo-quickbar" onChangeCapture={() => { listEdit.current++ }}>
            <Plus size={16} style={{ color: 'var(--accent)', flexShrink: 0 }} />
            <input
              className="hub-input"
              disabled={readOnly}
              value={quickTitle}
              onChange={e => setQuickTitle(e.target.value)}
              onKeyDown={e => {
                if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                  e.preventDefault()
                  void handleQuickAdd()
                }
              }}
              placeholder={zh ? '添加待办，按 Enter 保存…' : 'Add todo, press Enter…'}
              style={{ flex: 1, minWidth: 200 }}
            />
            <input
              type="date"
              className="hub-input"
              disabled={readOnly}
              value={quickDate}
              onChange={e => setQuickDate(e.target.value)}
              aria-label={zh ? '截止日期' : 'Due date'}
            />
            <select
              className="hub-select"
              disabled={readOnly}
              value={quickProject}
              onChange={e => setQuickProject(e.target.value)}
              aria-label={zh ? '关联项目' : 'Project'}
            >
              <option value="">{zh ? '无项目' : 'No project'}</option>
              {state.projects.map(p => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
            <select
              className="hub-select"
              disabled={readOnly}
              value={quickPriority}
              onChange={e => setQuickPriority(e.target.value as HubTodoPriority)}
              aria-label={zh ? '优先级' : 'Priority'}
            >
              <option value="low">{zh ? '低优先级' : 'Low'}</option>
              <option value="medium">{zh ? '中优先级' : 'Medium'}</option>
              <option value="high">{zh ? '高优先级' : 'High'}</option>
              <option value="urgent">{zh ? '紧急' : 'Urgent'}</option>
            </select>
            {allTags.length > 0 && (
              <select
                className="hub-select"
                disabled={readOnly}
                value={quickTag}
                onChange={e => setQuickTag(e.target.value)}
                aria-label={zh ? '标签' : 'Tag'}
              >
                <option value="">{zh ? '无标签' : 'No tag'}</option>
                {allTags.map(t => (
                  <option key={t} value={t}>
                    #{t}
                  </option>
                ))}
              </select>
            )}
            <button
              type="button"
              className="hub-btn hub-btn-primary"
              disabled={readOnly || !quickTitle.trim() || submitting}
              onClick={() => void handleQuickAdd()}
            >
              {zh ? '添加' : 'Add'}
            </button>
          </div>

          {!hasAnyFiltered ? (
            <div
              className="hub-card"
              style={{
                padding: '48px 24px',
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                justifyContent: 'center',
                gap: 8,
                textAlign: 'center',
                color: 'var(--muted)',
              }}
            >
              <CheckSquare size={36} strokeWidth={1.5} style={{ color: 'var(--muted)', opacity: 0.7 }} />
              <div style={{ fontSize: 15, fontWeight: 600, color: 'var(--text)' }}>
                {zh ? '没有待办' : 'No todos'}
              </div>
              <div style={{ fontSize: 13 }}>
                {zh ? '在上面添加，或在项目详情里添加项目的待办' : 'Add one above or inside a project detail view'}
              </div>
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 18 }}>
              {renderGroup('overdue', zh ? '已逾期' : 'Overdue', grouped.overdue, 'var(--danger)')}
              {renderGroup('today', zh ? '今天' : 'Today', grouped.dueToday, 'var(--accent)')}
              {renderGroup('upcoming', zh ? '接下来' : 'Upcoming', grouped.upcoming)}
              {renderGroup('undated', zh ? '未设日期' : 'No date', grouped.undated)}
              {renderGroup('completed', zh ? '已完成' : 'Completed', grouped.completed, 'var(--success)', true)}
            </div>
          )}
        </div>
      ) : (
        /* Calendar Mode */
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12, flex: 1, minHeight: 0 }}>
          {/* Calendar top bar */}
          <div
            className="hub-card"
            style={{
              padding: '8px 12px',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              flexWrap: 'wrap',
              gap: 10,
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
              <strong style={{ fontSize: 15 }}>{calendarRangeLabel}</strong>
              <div style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => navigateCalendar(-1)}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 2, padding: '4px 8px' }}
                >
                  <ChevronLeft size={14} />
                  {zh ? { day: '上一日', week: '上一周', month: '上一月' }[calScale] : 'Prev'}
                </button>
                <button type="button" className="hub-btn" onClick={jumpToday} style={{ padding: '4px 10px' }}>
                  {zh ? '今天' : 'Today'}
                </button>
                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => navigateCalendar(1)}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 2, padding: '4px 8px' }}
                >
                  {zh ? { day: '下一日', week: '下一周', month: '下一月' }[calScale] : 'Next'}
                  <ChevronRight size={14} />
                </button>
              </div>
            </div>

            {/* 5-item color legend */}
            <div style={{ display: 'flex', alignItems: 'center', gap: 12, flexWrap: 'wrap', fontSize: 12, color: 'var(--muted)' }}>
              {(
                [
                  ['project_due', zh ? '项目截止' : 'Project Due'],
                  ['review', zh ? '审查' : 'Review'],
                  ['task', zh ? '任务' : 'Task'],
                  ['todo', zh ? '待办' : 'Todo'],
                  ['project_start', zh ? '项目开始' : 'Project Start'],
                ] as const
              ).map(([cat, label]) => (
                <span key={cat} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                  <span
                    style={{
                      width: 8,
                      height: 8,
                      borderRadius: '50%',
                      background: EVENT_COLORS[cat],
                      display: 'inline-block',
                    }}
                  />
                  {label}
                </span>
              ))}
            </div>

            <div style={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
              <div className="hub-seg">
                <button type="button" className={calScale === 'day' ? 'hub-seg-active' : undefined}
                  aria-pressed={calScale === 'day'} onClick={() => setCalScale('day')}>
                  {zh ? '日' : 'Day'}
                </button>
                <button
                  type="button"
                  className={calScale === 'week' ? 'hub-seg-active' : undefined}
                  aria-pressed={calScale === 'week'}
                  onClick={() => setCalScale('week')}
                >
                  {zh ? '周' : 'Week'}
                </button>
                <button
                  type="button"
                  className={calScale === 'month' ? 'hub-seg-active' : undefined}
                  aria-pressed={calScale === 'month'}
                  onClick={() => setCalScale('month')}
                >
                  {zh ? '月' : 'Month'}
                </button>
              </div>
              <button
                type="button"
                className="hub-btn"
                onClick={() => setDrawerOpen(v => !v)}
                style={{ display: 'inline-flex', alignItems: 'center', gap: 5, fontSize: 12 }}
              >
                {drawerOpen ? <PanelRightClose size={14} /> : <PanelRightOpen size={14} />}
                {drawerOpen ? (zh ? '收起待办清单' : 'Hide list') : (zh ? '展开待办清单' : 'Show list')}
              </button>
              {session && <>
                <button type="button" className="hub-btn" disabled={readOnly || !calendarView}
                  onClick={() => openCalendarEvent(newCalendarEvent(selectedDateIso, crypto.randomUUID()), true)}>
                  {zh ? '新建日程' : 'New event'}
                </button>
                <button type="button" className="hub-btn" disabled={readOnly} onClick={() => setImportOpen('ics')}>
                  {zh ? '导入 ICS' : 'Import ICS'}
                </button>
                <button type="button" className="hub-btn" disabled={!calendarView || exporting} onClick={() => void exportLocalCalendar()}>
                  {zh ? '导出 ICS' : 'Export ICS'}
                </button>
                <button type="button" className="hub-btn" disabled={readOnly || !calendarView}
                  onClick={() => { if (calendarView) setImportOpen({ holidayRevision: calendarView.revision }) }}>
                  {zh ? '导入调休包' : 'Import holiday pack'}
                </button>
                {!readOnly && <TodoCalendarNotificationSetting spaceId={state.spaceId} language={language} />}
              </>}
            </div>
          </div>
          {calendarNotice && <p role={calendarNotice.error ? 'alert' : 'status'}>{calendarNotice.message}</p>}
          {calendarLoadError && <div role="alert">{calendarLoadError}
            <button type="button" className="hub-btn" onClick={() => setCalendarReload(value => value + 1)}>{zh ? '重试' : 'Retry'}</button>
          </div>}

          {/* Calendar body + collapsible drawer */}
          <div style={{ display: 'flex', gap: 12, flex: 1, minHeight: 0 }}>
            {/* Calendar grid */}
            <div
              className="hub-card"
              style={{
                flex: 1,
                minWidth: 0,
                display: 'flex',
                flexDirection: 'column',
                overflow: 'hidden',
              }}
            >
              {/* Weekday header for month view */}
              {calScale === 'month' && (
                <div
                  style={{
                    display: 'grid',
                    gridTemplateColumns: 'repeat(7, minmax(0, 1fr))',
                    borderBottom: '1px solid var(--line)',
                    background: 'var(--shell)',
                    fontSize: 12,
                    fontWeight: 600,
                    color: 'var(--muted)',
                  }}
                >
                  {(zh ? ['周一', '周二', '周三', '周四', '周五', '周六', '周日'] : ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']).map(d => (
                    <div key={d} style={{ padding: '6px 8px', textAlign: 'center' }}>
                      {d}
                    </div>
                  ))}
                </div>
              )}

              {calScale === 'day' ? (
                <TodoCalendarDay date={selectedDateIso} language={language} open={openCalendarEvent}
                  proposeMove={readOnly || !calendarView ? undefined : openCalendarEvent}
                  timed={selectedEvents.flatMap(item => item.scheduled && !item.scheduled.event.allDay ? [item.scheduled] : [])}
                  allDay={selectedEvents.filter(event => !event.scheduled || event.scheduled.event.allDay).map(event => event.category === 'holiday'
                    ? <p key={event.id}>{event.title}</p> : (
                    <button key={event.id} type="button" className="hub-btn"
                      data-todo-row={event.todoId} data-todo-open={event.todoId}
                      onClick={() => activateCalendarItem(event)}>
                      {event.title}
                    </button>
                  ))} />
              ) : <div
                ref={calendarFocus.gridRef}
                role="group"
                aria-label={zh ? '选择日期' : 'Choose a date'}
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(7, minmax(0, 1fr))',
                  gridAutoRows: calScale === 'week' ? '1fr' : 'minmax(96px, 1fr)',
                  flex: 1,
                  overflowY: 'auto',
                }}
              >
                {calendarCells.map(cell => {
                  const events = eventsByDate.get(cell.iso) ?? []
                  const isSelected = cell.iso === selectedDateIso
                  return (
                    <div
                      key={cell.iso}
                      onClick={() => setCalendarDate(cell.iso)}
                      style={{
                        borderRight: '1px solid var(--line)',
                        borderBottom: '1px solid var(--line)',
                        padding: 8,
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 6,
                        cursor: 'pointer',
                        background: isSelected
                          ? 'var(--selected)'
                          : cell.isWeekend
                            ? 'color-mix(in srgb, var(--shell) 60%, var(--surface))'
                            : 'var(--surface)',
                        opacity: calScale === 'month' && !cell.inMonth ? 0.5 : 1,
                        minHeight: calScale === 'week' ? 280 : 96,
                      }}
                    >
                      <button
                        type="button"
                        {...calendarFocus.dayProps(cell)}
                        style={{ alignItems: 'baseline', justifyContent: 'space-between', gap: 4, padding: 0, outlineOffset: -2 }}
                      >
                        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                          {calScale === 'week' && (
                            <span style={{ fontSize: 12, color: 'var(--muted)' }}>{cell.weekdayLabel}</span>
                          )}
                          <span
                            style={{
                              fontSize: 13,
                              fontWeight: cell.isToday ? 700 : 600,
                              width: 24,
                              height: 24,
                              borderRadius: '50%',
                              display: 'inline-flex',
                              alignItems: 'center',
                              justifyContent: 'center',
                              background: cell.isToday ? 'var(--accent)' : 'transparent',
                              color: cell.isToday ? 'var(--on-accent)' : 'var(--text)',
                            }}
                          >
                            {cell.day}
                          </span>
                        </div>
                        <span
                          style={{
                            fontSize: 11,
                            color: cell.solarTerm ? 'var(--accent)' : 'var(--muted)',
                            fontWeight: cell.solarTerm ? 600 : 400,
                          }}
                        >
                          {cell.lunarShort}
                        </span>
                      </button>

                      <div style={{ display: 'flex', flexDirection: 'column', gap: 4, overflowY: 'auto' }}>
                        {events.map(ev => ev.category === 'holiday' ? <span key={ev.id} className="hub-subtitle">{ev.title}</span> : (
                          <button
                            key={ev.id}
                            data-todo-row={ev.todoId} data-todo-open={ev.todoId}
                            type="button"
                            onClick={e => {
                              e.stopPropagation()
                              activateCalendarItem(ev)
                            }}
                            style={{
                              textAlign: 'left',
                              fontSize: 11,
                              padding: '3px 6px',
                              borderRadius: 4,
                              border: 'none',
                              borderLeft: `3px solid ${EVENT_COLORS[ev.category]}`,
                              background: `color-mix(in srgb, ${EVENT_COLORS[ev.category]} 12%, var(--surface))`,
                              color: 'var(--text)',
                              textDecoration: ev.completed ? 'line-through' : 'none',
                              opacity: ev.completed ? 0.6 : 1,
                              cursor: 'pointer',
                              whiteSpace: 'nowrap',
                              overflow: 'hidden',
                              textOverflow: 'ellipsis',
                            }}
                            title={ev.title}
                          >
                            {ev.scheduled && !ev.scheduled.event.allDay &&
                              `${new Date(ev.scheduled.occurrence.occurrenceStartMs).toLocaleTimeString(zh ? 'zh-CN' : 'en-US', {
                                hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
                              })} · `}
                            {ev.title}
                          </button>
                        ))}
                      </div>
                    </div>
                  )
                })}
              </div>}
            </div>

            {/* Right collapsible 2-week drawer */}
            {drawerOpen && (
              <aside
                className="hub-drawer hub-card"
                style={{
                  width: 300,
                  flexShrink: 0,
                  padding: 12,
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 12,
                  overflowY: 'auto',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                  <strong style={{ fontSize: 14 }}>{zh ? '未来两周待办清单' : 'Next 14 Days'}</strong>
                  <span className="hub-badge">{selectedDateIso}</span>
                </div>

                {/* Inline add for selected calendar date */}
                <div style={{ display: 'flex', gap: 6 }}>
                  <input
                    className="hub-input"
                    aria-label={zh ? `添加待办到 ${formatMonthDayZh(selectedDateIso)}` : `Add todo to ${selectedDateIso}`}
                    disabled={readOnly}
                    value={calQuickTitle}
                    onChange={e => { calendarEdit.current++; setCalQuickTitle(e.target.value) }}
                    onKeyDown={e => {
                      if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                        e.preventDefault()
                        void handleCalendarQuickAdd()
                      }
                    }}
                    placeholder={
                      zh
                        ? `+ 添加待办到 ${formatMonthDayZh(selectedDateIso)}`
                        : `+ Add todo to ${selectedDateIso}`
                    }
                    style={{ flex: 1, fontSize: 12 }}
                  />
                  <button
                    type="button"
                    className="hub-btn hub-btn-primary"
                    aria-label={zh ? '添加待办' : 'Add todo'}
                    disabled={readOnly || !calQuickTitle.trim() || submitting}
                    onClick={() => void handleCalendarQuickAdd()}
                    style={{ padding: '4px 10px', fontSize: 12 }}
                  >
                    +
                  </button>
                </div>

                {/* Selected date items */}
                <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                  <div style={{ fontSize: 12, fontWeight: 600, color: 'var(--muted)' }}>
                    {zh ? `${formatMonthDayZh(selectedDateIso)} 当日事项` : `Items on ${selectedDateIso}`}
                  </div>
                  {selectedDateTodos.length === 0 ? (
                    <div style={{ fontSize: 12, color: 'var(--muted)', padding: '6px 0' }}>
                      {zh ? '该日暂无待办' : 'No todos on this day'}
                    </div>
                  ) : (
                    selectedDateTodos.map(todo => (
                      <div
                        key={todo.id} {...todoRow(todo.id)}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          gap: 8,
                          padding: '6px 8px',
                          borderRadius: 6,
                          background: 'var(--shell)',
                          fontSize: 13,
                        }}
                      >
                        <input
                          type="checkbox"
                          checked={todo.completed}
                          disabled={readOnly}
                          onChange={() => void handleToggleTodo(todo)}
                        />
                        <span
                          style={{
                            flex: 1,
                            textDecoration: todo.completed ? 'line-through' : 'none',
                            color: todo.completed ? 'var(--muted)' : 'var(--text)',
                          }}
                        >
                          {todo.dueDate !== selectedDateIso ? (zh ? '开始 · ' : 'Start · ') : todo.milestone ? (zh ? '里程碑 · ' : 'Milestone · ') : ''}{todo.title}
                        </span>
                        <TodoEntry todo={todo} zh={zh} />
                        {renderSource(todo)}
                      </div>
                    ))
                  )}
                </div>

                {/* Upcoming 14 days */}
                <div style={{ display: 'flex', flexDirection: 'column', gap: 6, borderTop: '1px solid var(--line)', paddingTop: 10 }}>
                  <div style={{ fontSize: 12, fontWeight: 600, color: 'var(--muted)' }}>
                    {zh ? `未来 14 天待办 (${upcomingTwoWeeks.length})` : `Upcoming 14 days (${upcomingTwoWeeks.length})`}
                  </div>
                  {upcomingTwoWeeks.length === 0 ? (
                    <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                      {zh ? '未来两周没有未完成待办' : 'All clear for the next 14 days'}
                    </div>
                  ) : (
                    upcomingTwoWeeks.map(todo => (
                      <div
                        key={todo.id} {...todoRow(todo.id)}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          gap: 8,
                          padding: '6px 8px',
                          borderRadius: 6,
                          border: '1px solid var(--line)',
                          fontSize: 12,
                        }}
                      >
                        <input
                          type="checkbox"
                          checked={todo.completed}
                          disabled={readOnly}
                          onChange={() => void handleToggleTodo(todo)}
                        />
                        <div style={{ flex: 1, minWidth: 0 }}>
                          <div style={{ fontWeight: 500, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                            {todo.title}
                          </div>
                          <div style={{ fontSize: 11, color: 'var(--muted)' }}>
                            {todo.dueDate}
                            {todo.projectId && projectMap.get(todo.projectId)
                              ? ` · ${projectMap.get(todo.projectId)?.name}`
                              : ''}
                          </div>
                        </div>
                        <TodoEntry todo={todo} zh={zh} />
                        {renderSource(todo)}
                      </div>
                    ))
                  )}
                </div>
              </aside>
            )}
          </div>
        </div>
      )}
      </div>
    </div>
  )
}

export default TodosView
