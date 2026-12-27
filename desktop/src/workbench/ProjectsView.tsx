import { needsRescheduling, RestoreConflicts } from './schedule/RestoreConflicts'
import { Schedule, type ProjectPlan, type ScheduleAccess } from './schedule/Schedule'
import { ScheduleBar } from './schedule/ScheduleBar'
import { projectCards } from './projectTree'
import {
  ProjectActions, ProjectDate, ProjectOwner, ProjectProgress, ProjectStage, ProjectStatusField,
  ProjectSummary, ownerOptions, projectOwners, type UpdateProject,
} from './ProjectFields'
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  AlertTriangle,
  ArrowUpDown,
  ChevronDown,
  ChevronRight,
  Download,
  ExternalLink,
  Folder,
  FolderKanban,
  GanttChart,
  Kanban,
  LayoutGrid,
  List,
  Pin,
  Plus,
  Search,
  Settings2,
  Trash2,
  Users,
  X,
} from 'lucide-react'
import {
  isProjectActive,
  isProjectNeedsAttention,
  serializeProjectsCsv,
  type HubProject,
  type HubStage,
  type HubState,
} from '../bridge/hub'
import { formatIsoDate, parseIsoDate } from './lunarCalendar'

export type ProjectsViewProps = {
  schedule: ScheduleAccess
  state: HubState
  readOnly: boolean
  busy: boolean
  suspended?: boolean
  initialFilter?: string
  language: 'zh' | 'en'
  onAnnualLedger?: () => void
  onWordTemplate?: () => void
  onProjectTemplate?: () => void
  onRegions?: () => void
  onNewProject: () => void
  onFamily: (projectId: string) => void
  onOpenProject: (projectId: string) => void
  onUpdateProject: UpdateProject
  lastRemoved: string | null
  onRestoreProject: (id: string) => Promise<boolean>
  onDeleteProject: (projectId: string, revision: number) => Promise<string | void>
  onOpenStageSettings: () => void
  onExportCsv: (defaultName: string, csv: string) => Promise<void>
}

type ViewMode = 'cards' | 'list' | 'kanban' | 'timeline'
type StatusFilter = 'all' | 'active' | 'attention'
type SortKey = 'updated' | 'dueDate' | 'progress' | 'name' | 'code' | 'startDate' | 'owner'

const MS_PER_DAY = 86_400_000

function getProjectYear(project: HubProject): string | null {
  const source = project.dueDate ?? project.startDate
  if (source && /^\d{4}-/.test(source)) {
    return source.slice(0, 4)
  }
  if (project.createdAt > 0) {
    const ms = project.createdAt < 1e12 ? project.createdAt * 1000 : project.createdAt
    return String(new Date(ms).getFullYear())
  }
  return null
}

function isoToUtcMs(iso: string): number {
  const d = parseIsoDate(iso)
  return Date.UTC(d.getFullYear(), d.getMonth(), d.getDate())
}

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  const tag = target.tagName
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true
  if (target.isContentEditable) return true
  return false
}

export function ProjectsView({
  schedule,
  state,
  readOnly,
  busy,
  suspended = false,
  initialFilter,
  language,
  onAnnualLedger, onWordTemplate, onProjectTemplate, onRegions, onNewProject,
  onFamily, onOpenProject,
  onUpdateProject,
  onDeleteProject,
  lastRemoved,
  onRestoreProject,
  onOpenStageSettings,
  onExportCsv,
}: ProjectsViewProps) {
  const isZh = language === 'zh'
  const todayIso = useMemo(() => formatIsoDate(new Date()), [])

  const [viewMode, setViewMode] = useState<ViewMode>('cards')
  const [query, setQuery] = useState('')
  const [statusFilter, setStatusFilter] = useState<StatusFilter>(() => {
    if (initialFilter === 'active' || initialFilter === 'attention') return initialFilter
    return 'all'
  })
  const [stageFilter, setStageFilter] = useState<string>('all')
  const [ownerFilter, setOwnerFilter] = useState<string>('all')
  const [yearFilter, setYearFilter] = useState<string>('all')
  const [sortKey, setSortKey] = useState<SortKey>('updated')
  const [sortAsc, setSortAsc] = useState(false)

  const [selectedProjectId, setSelectedProjectId] = useState<string | null>(null)
  const [drawerOpen, setDrawerOpen] = useState(false)
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null)
  const [deleting, setDeleting] = useState(false)
  const [plan, setPlan] = useState<ProjectPlan>()
  const [deleteFailure, setDeleteFailure] = useState<{ id: string; message: string }>()
  const [collapsedGroups, setCollapsedGroups] = useState<Record<string, boolean>>({})
  const [dragOverStageId, setDragOverStageId] = useState<string | null>(null)
  const [draggingProjectId, setDraggingProjectId] = useState<string | null>(null)

  // 导航条件仅在入口变化时应用，保存回执重新生成的阶段列表不能覆盖手选条件。
  useLayoutEffect(() => {
    if (!initialFilter) return
    const status = initialFilter === 'active' || initialFilter === 'attention'
    setStatusFilter(status ? initialFilter : 'all')
    setStageFilter(status ? 'all' : initialFilter)
  }, [initialFilter])

  // Keyboard: Space opens/toggles quick-view drawer; Escape closes drawer
  useEffect(() => {
    if (suspended || plan) return
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && drawerOpen) {
        e.preventDefault()
        setDrawerOpen(false)
        setConfirmDeleteId(null)
        return
      }
      if (e.code === 'Space' && selectedProjectId && !isEditableElement(e.target)) {
        // Also avoid intercepting Space when a button/link has focus
        if (
          e.target instanceof HTMLElement &&
          (e.target.tagName === 'BUTTON' || e.target.tagName === 'A')
        ) {
          return
        }
        e.preventDefault()
        setDrawerOpen(prev => !prev)
      }
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [drawerOpen, selectedProjectId, suspended, plan])

  const stageMap = useMemo(() => {
    const map = new Map<string, HubStage>()
    for (const s of state.prefs.stages) map.set(s.id, s)
    return map
  }, [state.prefs.stages])

  const [removedOpen, setRemovedOpen] = useState(false)
  const removed = state.removedProjects ?? []
  const undo = removed.find(p => p.id === lastRemoved)
  const removalRevision = useRef(state.revision)
  const dragRevision = useRef(state.revision)
  const owners = useMemo(() => ownerOptions(state), [state.contacts])
  const allOwners = useMemo(() => {
    const assigned = new Map(state.projects.flatMap(p => projectOwners(p, owners, isZh)))
    return [...assigned].sort((a,b) => a[1].localeCompare(b[1]))
  }, [state.projects, owners, isZh])
  const fields = (project: HubProject) => ({project, state, readOnly, zh:isZh, update:onUpdateProject})
  const summary = (project: HubProject) => <ProjectSummary project={project} owners={owners} zh={isZh} />
  const remove = (id: string) => {
    removalRevision.current = state.revision
    setSelectedProjectId(id)
    setDeleteFailure(undefined)
    setConfirmDeleteId(id)
    setDrawerOpen(true)
  }

  const allYears = useMemo(() => {
    const set = new Set<string>()
    for (const p of state.projects) {
      const y = getProjectYear(p)
      if (y) set.add(y)
    }
    return Array.from(set).sort((a, b) => b.localeCompare(a))
  }, [state.projects])

  // 以全部可用选项核对，不能因其他筛选暂时没有结果而清掉有效条件。
  useLayoutEffect(() => {
    if (ownerFilter !== 'all' && !allOwners.some(([id]) => id === ownerFilter)) setOwnerFilter('all')
    if (yearFilter !== 'all' && !allYears.includes(yearFilter)) setYearFilter('all')
    if (stageFilter !== 'all' && !stageMap.has(stageFilter)) setStageFilter('all')
  }, [allOwners, allYears, stageMap, ownerFilter, yearFilter, stageFilter])

  const openTodoCounts = useMemo(() => {
    const map = new Map<string, { open: number; total: number }>()
    for (const t of state.todos) {
      if (!t.projectId) continue
      const cur = map.get(t.projectId) ?? { open: 0, total: 0 }
      cur.total += 1
      if (!t.completed) cur.open += 1
      map.set(t.projectId, cur)
    }
    return map
  }, [state.todos])

  const filteredProjects = useMemo(() => {
    const q = query.trim().toLowerCase()
    const filtered = state.projects.filter(project => {
      if (statusFilter === 'active' && !isProjectActive(project, state.prefs.stages)) {
        return false
      }
      if (
        statusFilter === 'attention' &&
        !isProjectNeedsAttention(project, state.todos, state.prefs.stages, todayIso)
      ) {
        return false
      }
      if (stageFilter !== 'all' && project.stageId !== stageFilter) {
        return false
      }
      if (ownerFilter !== 'all' && !projectOwners(project, owners, isZh).some(([id]) => id === ownerFilter)) {
        return false
      }
      if (yearFilter !== 'all' && getProjectYear(project) !== yearFilter) {
        return false
      }
      if (q) {
        const hay = `${project.name} ${project.code} ${project.department} ${project.projectType}`.toLowerCase()
        if (!hay.includes(q)) return false
      }
      return true
    })

    const dir = sortAsc ? 1 : -1
    return filtered.slice().sort((a, b) => {
      if (a.pinned !== b.pinned) return a.pinned ? -1 : 1
      switch (sortKey) {
        case 'dueDate': {
          const ad = a.dueDate ?? '9999-12-31'
          const bd = b.dueDate ?? '9999-12-31'
          return ad.localeCompare(bd) * (sortAsc ? 1 : -1)
        }
        case 'startDate': {
          const as = a.startDate ?? '9999-12-31'
          const bs = b.startDate ?? '9999-12-31'
          return as.localeCompare(bs) * dir
        }
        case 'progress':
          return (a.progress - b.progress) * dir
        case 'name':
          return a.name.localeCompare(b.name) * dir
        case 'code':
          return a.code.localeCompare(b.code) * dir
        case 'owner': {
          const ao = projectOwners(a, owners, isZh)[0]?.[1] ?? ''
          const bo = projectOwners(b, owners, isZh)[0]?.[1] ?? ''
          return ao.localeCompare(bo) * dir
        }
        case 'updated':
        default:
          return (a.updatedAt - b.updatedAt) * dir
      }
    })
  }, [
    state.projects,
    state.todos,
    state.prefs.stages,
    todayIso,
    statusFilter,
    stageFilter,
    ownerFilter, owners, isZh,
    yearFilter,
    query,
    sortKey,
    sortAsc,
  ])

  const [expandedProjects, expandProjects] = useState(new Set<string>())
  const cards = useMemo(() => projectCards(filteredProjects,expandedProjects),[filteredProjects, expandedProjects])
  const selectedProject = useMemo(
    () => state.projects.find(p => p.id === selectedProjectId) ?? null,
    [state.projects, selectedProjectId],
  )

  // 以工作台返回的项目列表为准。失败或撤权刷新只更新目录时保留当前速览。
  useEffect(() => {
    if (!selectedProjectId || selectedProject) return
    setDrawerOpen(false)
    setSelectedProjectId(null)
    setConfirmDeleteId(null)
    setDeleteFailure(undefined)
  }, [selectedProject, selectedProjectId])

  const handleSortColumn = (key: SortKey) => {
    if (sortKey === key) {
      setSortAsc(prev => !prev)
    } else {
      setSortKey(key)
      setSortAsc(key === 'name' || key === 'code' || key === 'dueDate' || key === 'startDate')
    }
  }

  const handleExport = async () => {
    const csv = serializeProjectsCsv(filteredProjects, state.prefs.stages, state.contacts)
    await onExportCsv(`织档项目台账_${todayIso}.csv`, csv)
  }

  // Timeline calculations
  const timelineData = useMemo(() => {
    const scheduled: HubProject[] = []
    const unscheduled: HubProject[] = []
    for (const p of filteredProjects) {
      if (p.startDate || p.dueDate) scheduled.push(p)
      else unscheduled.push(p)
    }

    const todayMs = isoToUtcMs(todayIso)
    let minMs = todayMs - 14 * MS_PER_DAY
    let maxMs = todayMs + 45 * MS_PER_DAY

    for (const p of scheduled) {
      const sMs = p.startDate ? isoToUtcMs(p.startDate) : isoToUtcMs(p.dueDate!) - 14 * MS_PER_DAY
      const eMs = p.dueDate ? isoToUtcMs(p.dueDate) : isoToUtcMs(p.startDate!) + 14 * MS_PER_DAY
      if (sMs - 7 * MS_PER_DAY < minMs) minMs = sMs - 7 * MS_PER_DAY
      if (eMs + 10 * MS_PER_DAY > maxMs) maxMs = eMs + 10 * MS_PER_DAY
    }

    const spanMs = Math.max(MS_PER_DAY * 30, maxMs - minMs)
    const todayPct = ((todayMs - minMs) / spanMs) * 100

    // Generate 6 evenly spaced date ticks
    const ticks: { label: string; leftPct: number }[] = []
    const tickCount = 6
    for (let i = 0; i < tickCount; i++) {
      const pct = (i / tickCount) * 100
      const d = new Date(minMs + (spanMs * i) / tickCount)
      const label = `${d.getUTCFullYear()}/${String(d.getUTCMonth() + 1).padStart(2, '0')}/${String(d.getUTCDate()).padStart(2, '0')}`
      ticks.push({ label, leftPct: pct })
    }

    return { scheduled, unscheduled, minMs, spanMs, todayPct, ticks }
  }, [filteredProjects, todayIso])

  const groupedByStage = useMemo(() => {
    const groups: { stage: HubStage; projects: HubProject[] }[] = state.prefs.stages.map(stage => ({
      stage,
      projects: filteredProjects.filter(p => p.stageId === stage.id),
    }))
    const knownIds = new Set(state.prefs.stages.map(s => s.id))
    const orphans = filteredProjects.filter(p => !knownIds.has(p.stageId))
    if (orphans.length > 0) {
      groups.push({
        stage: {
          id: '__unclassified',
          name: isZh ? '未归类阶段' : 'Unclassified',
          color: '#64748b',
          defaultProgress: 0,
        },
        projects: orphans,
      })
    }
    return groups
  }, [filteredProjects, state.prefs.stages, isZh])

  if (plan) return <Schedule {...schedule} state={state} plan={plan} close={() => setPlan(undefined)} />
  const scheduleProject = (project: HubProject, dates: ProjectPlan['dates'] = {}) => {
    if (!readOnly) setPlan({project, revision: state.revision, epoch: schedule.epoch, dates})
  }

  return (
    <section className="hub-page hub-project-center" aria-busy={busy} aria-label={isZh ? '项目中心' : 'Projects'}>
      {/* 顶栏 */}
      <header className="hub-topbar">
        <div className="hub-topbar-left">
          <div className="hub-topbar-title-row">
            <h1 className="hub-title">{isZh ? '项目' : 'Projects'}</h1>
            <span className="hub-subtitle" role="status">
              {busy ? (isZh ? '正在更新…' : 'Updating…') : isZh
                ? (viewMode === 'cards' && cards.some(c=>c.count) ? '双击叠卡展开 · 空格看详情' : '单击选中 · 双击打开 · 空格看详情')
                : (viewMode === 'cards' && cards.some(c=>c.count) ? 'Double-click stacks to expand · Space for details' : 'Click to select · Double-click to open · Space to quick view')}
            </span>
          </div>
        </div>

        <div className="hub-topbar-actions">
          {onProjectTemplate && <button type="button" className="hub-btn" disabled={busy}
            onClick={onProjectTemplate}>{isZh ? '项目模板' : 'Project templates'}</button>}
          {onWordTemplate && <button type="button" className="hub-btn" disabled={busy || !state.projects.length}
            onClick={onWordTemplate}>{isZh ? 'Word 模板' : 'Word template'}</button>}
          {onRegions && <button type="button" className="hub-btn" onClick={onRegions}>{isZh ? '按地区' : 'By location'}</button>}
          <button type="button" className="hub-btn" aria-expanded={removedOpen}
            onClick={() => setRemovedOpen(open => !open)}>
            <Trash2 size={14}/>{isZh ? '已移除' : 'Removed'}
          </button>
          <div className="hub-segmented" role="group" aria-label={isZh ? '视图切换' : 'View mode'}>
            <button
              type="button"
              className="hub-segmented-btn"
              aria-pressed={viewMode === 'cards'}
              onClick={() => setViewMode('cards')}
            >
              <LayoutGrid />
              <span>{isZh ? '卡片' : 'Cards'}</span>
            </button>
            <button
              type="button"
              className="hub-segmented-btn"
              aria-pressed={viewMode === 'list'}
              onClick={() => setViewMode('list')}
            >
              <List />
              <span>{isZh ? '列表' : 'List'}</span>
            </button>
            <button
              type="button"
              className="hub-segmented-btn"
              aria-pressed={viewMode === 'kanban'}
              onClick={() => setViewMode('kanban')}
            >
              <Kanban />
              <span>{isZh ? '看板' : 'Board'}</span>
            </button>
            <button
              type="button"
              className="hub-segmented-btn"
              aria-pressed={viewMode === 'timeline'}
              onClick={() => setViewMode('timeline')}
            >
              <GanttChart />
              <span>{isZh ? '时间轴' : 'Timeline'}</span>
            </button>
          </div>

          {onAnnualLedger && <button type="button" className="hub-btn" disabled={busy || suspended} onClick={onAnnualLedger}>
            {isZh ? '年度 Excel 台账' : 'Annual Excel ledger'}
          </button>}
          <button
            type="button"
            className="hub-btn"
            disabled={filteredProjects.length === 0}
            onClick={() => void handleExport()}
          >
            <Download />
            <span>{isZh ? '导出台账' : 'Export CSV'}</span>
          </button>

          <button
            type="button"
            className="hub-btn hub-btn--primary"
            disabled={readOnly}
            onClick={onNewProject}
          >
            <Plus />
            <span>{isZh ? '新建项目' : 'New Project'}</span>
          </button>
        </div>
      </header>

      {undo && !removedOpen && <div className="hub-project-undo" role="status">
        <span>{isZh ? '已移除' : 'Removed'}</span><strong>{undo.name}</strong>
        {needsRescheduling(undo) ? (
          <button type="button" className="hub-btn hub-btn--sm" onClick={() => setRemovedOpen(true)}>
            {isZh ? '查看排期冲突' : 'View schedule conflicts'}
          </button>
        ) : (
          <button type="button" className="hub-btn hub-btn--sm" disabled={readOnly}
            onClick={() => void onRestoreProject(undo.id)}>{isZh ? '撤销移除' : 'Undo removal'}</button>
        )}
      </div>}
      {removedOpen && <section className="hub-project-removed" aria-label={isZh ? '已移除项目' : 'Removed projects'}>
        {!removed.length && <div className="hub-empty">{isZh ? '没有已移除的项目' : 'No removed projects'}</div>}
        {removed.map(p => <div key={p.id} className="hub-project-removal">
          <strong>{p.name}</strong><time>{new Date(p.removedAt).toLocaleString(isZh ? 'zh-CN' : 'en')}</time>
          <button className="hub-btn hub-btn--sm" type="button" disabled={readOnly || needsRescheduling(p)}
            onClick={async () => { if (await onRestoreProject(p.id)) setRemovedOpen(false) }}>
            {isZh ? '恢复项目' : 'Restore project'}
          </button>
          <RestoreConflicts removed={p} todos={state.todos} zh={isZh} />
        </div>)}
      </section>}

      {/* 筛选栏 */}
      <div className="hub-filter-bar">
        <div className="hub-search-wrap">
          <Search />
          <input
            type="search"
            className="hub-input hub-input--sm"
            style={{ minWidth: 236 }}
            value={query}
            onChange={e => setQuery(e.target.value)}
            placeholder={isZh ? '搜索名称、编号、对接部门' : 'Search name, code, dept'}
            aria-label={isZh ? '搜索项目' : 'Search projects'}
          />
        </div>

        <div className="hub-inline-tabs" role="group" aria-label={isZh ? '状态筛选' : 'Status filter'}>
          <button
            type="button"
            className="hub-inline-tab"
            aria-pressed={statusFilter === 'all'}
            onClick={() => setStatusFilter('all')}
          >
            {isZh ? '全部' : 'All'}
          </button>
          <button
            type="button"
            className="hub-inline-tab"
            aria-pressed={statusFilter === 'active'}
            onClick={() => setStatusFilter('active')}
          >
            {isZh ? '进行中' : 'Active'}
          </button>
          <button
            type="button"
            className="hub-inline-tab"
            aria-pressed={statusFilter === 'attention'}
            onClick={() => setStatusFilter('attention')}
          >
            {isZh ? '需要关注' : 'Attention'}
          </button>
        </div>

        <select
          className="hub-select hub-select--sm"
          value={stageFilter}
          aria-label={isZh ? '按阶段筛选' : 'Filter by stage'}
          onChange={e => setStageFilter(e.target.value)}
        >
          <option value="all">{isZh ? '全部阶段' : 'All stages'}</option>
          {state.prefs.stages.map(s => (
            <option key={s.id} value={s.id}>
              {s.name}
            </option>
          ))}
        </select>

        <select
          className="hub-select hub-select--sm"
          value={ownerFilter}
          title={allOwners.find(([id]) => id === ownerFilter)?.[1]}
          aria-label={isZh ? '按负责人筛选' : 'Filter by owner'}
          onChange={e => setOwnerFilter(e.target.value)}
        >
          <option value="all">{isZh ? '全部负责人' : 'All owners'}</option>
          {allOwners.map(([id,name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>

        <select
          className="hub-select hub-select--sm"
          value={yearFilter}
          aria-label={isZh ? '按年度筛选' : 'Filter by year'}
          onChange={e => setYearFilter(e.target.value)}
        >
          <option value="all">{isZh ? '全部年度' : 'All years'}</option>
          {allYears.map(y => (
            <option key={y} value={y}>
              {y}
            </option>
          ))}
        </select>

        <select
          className="hub-select hub-select--sm"
          value={sortKey}
          aria-label={isZh ? '排序方式' : 'Sort by'}
          onChange={e => {
            const next = e.target.value as SortKey
            setSortKey(next)
            setSortAsc(next === 'dueDate' || next === 'name' || next === 'code' || next === 'startDate')
          }}
        >
          <option value="updated">{isZh ? '排序：最近修改' : 'Sort: Updated'}</option>
          <option value="code">{isZh ? '排序：编号' : 'Sort: Code'}</option>
          <option value="startDate">{isZh ? '排序：开始日期' : 'Sort: Start date'}</option>
          <option value="owner">{isZh ? '排序：负责人' : 'Sort: Owner'}</option>
          <option value="dueDate">{isZh ? '排序：截止日期' : 'Sort: Due Date'}</option>
          <option value="progress">{isZh ? '排序：进度' : 'Sort: Progress'}</option>
          <option value="name">{isZh ? '排序：名称' : 'Sort: Name'}</option>
        </select>

        <span className="hub-filter-spacer">
          {isZh ? `${filteredProjects.length} 个项目` : `${filteredProjects.length} project${filteredProjects.length === 1 ? '' : 's'}`}
        </span>
      </div>

      {/* 空态 */}
      {filteredProjects.length === 0 && viewMode !== 'kanban' ? (
        <div className="hub-card">
          <div className="hub-empty">
            <FolderKanban />
            <div>
              {state.projects.length === 0
                ? (isZh ? '还没有项目，点击右上角「+ 新建项目」开始' : 'No projects yet')
                : (isZh ? '当前筛选条件下没有匹配的项目' : 'No projects match the current filters')}
            </div>
            {state.projects.length === 0 && (
              <button
                type="button"
                className="hub-btn hub-btn--primary hub-btn--sm"
                disabled={readOnly}
                onClick={onNewProject}
              >
                <Plus />
                <span>{isZh ? '新建项目' : 'New Project'}</span>
              </button>
            )}
          </div>
        </div>
      ) : null}

      {/* 视图 1：卡片 */}
      {viewMode === 'cards' && filteredProjects.length > 0 && (
        <div className="hub-cards-grid">
          {cards.map(({project, count, color, parent}) => {
            const expanded = expandedProjects.has(project.id)
            const activate = () => {
              if (!count) return onOpenProject(project.id)
              expandProjects(old => {
                const next = new Set(old)
                if (next.has(project.id)) next.delete(project.id)
                else next.add(project.id)
                return next
              })
            }
            const attention = isProjectNeedsAttention(project, state.todos, state.prefs.stages, todayIso)
            const todosInfo = openTodoCounts.get(project.id) ?? { open: 0, total: 0 }
            const selected = selectedProjectId === project.id

            return (
              <article
                key={project.id}
                className="hub-proj-card"
                data-selected={selected ? 'true' : 'false'}
                onClick={() => setSelectedProjectId(project.id)}
                tabIndex={0}
                aria-label={project.name}
                aria-expanded={count ? expanded : undefined}
                data-stack={count && !expanded ? 'closed' : undefined}
                style={parent || count ? {'--family-color':color, borderInlineStart:'4px solid '+color} as React.CSSProperties : undefined}
                onFocus={e => { if (e.target === e.currentTarget) setSelectedProjectId(project.id) }}
                onKeyDown={e => {
                  if (e.key === 'Enter' && e.target === e.currentTarget && !e.repeat && !e.nativeEvent.isComposing) {
                    e.preventDefault()
                    activate()
                  }
                }}
                onDoubleClick={e => { if (!(e.target as Element).closest('input,button,select')) activate() }}
              >
                {parent && <span className="hub-project-ellipsis hub-subtitle" title={parent.name}>
                  {isZh ? '上级' : 'Parent'} · {parent.name}
                </span>}
                <div className="hub-proj-card-head">
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <h3 title={project.name} className="hub-proj-card-title" style={{borderInlineStart:project.color ? '4px solid '+project.color : undefined,paddingInlineStart:project.color ? 6 : undefined}}>{project.name}</h3>
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 5, marginTop: 4 }}>
                      {project.code && <span className="hub-badge hub-num">{project.code}</span>}
                      {project.department && <span className="hub-badge">{project.department}</span>}
                      {attention && (
                        <span className="hub-badge hub-badge--warning">
                          <AlertTriangle size={10} />
                          {isZh ? '关注' : 'Attention'}
                        </span>
                      )}
                    </div>
                  </div>
                  {count > 0 && <button type="button" className="hub-btn hub-btn--sm" aria-expanded={expanded}
                    aria-label={(expanded ? (isZh?'收起':'Collapse') : (isZh?'展开':'Expand'))+' · '+project.name}
                    onDoubleClick={e => e.stopPropagation()}
                    onClick={e => {e.stopPropagation();if (e.detail < 2) activate()}}>
                    {expanded ? <ChevronDown size={14}/> : <ChevronRight size={14}/>}{count}
                  </button>}
                  {project.pinned && <Pin size={14} style={{ color: 'var(--accent)', flex: 'none' }} />}
                </div>

                <div className="hub-project-edit" onClick={e => e.stopPropagation()} onDoubleClick={e => e.stopPropagation()}>
                  <ProjectStage {...fields(project)} />
                  <ProjectStatusField {...fields(project)} />
                  <ProjectOwner {...fields(project)} owners={owners}/>
                  <ProjectDate {...fields(project)} field="startDate"/>
                  <ProjectDate {...fields(project)} field="dueDate"/>
                </div>
                <div onClick={e => e.stopPropagation()} onDoubleClick={e => e.stopPropagation()}>
                  <ProjectProgress {...fields(project)} />
                </div>
                <div className="hub-proj-card-footer" style={{flexWrap:'wrap'}}>
                  <button type="button" className="hub-btn hub-btn--sm" aria-label={(isZh?'子项目':'Subprojects')+' · '+project.name}
                    onClick={e=>{e.stopPropagation();onFamily(project.id)}}>{isZh?'子项目':'Subprojects'}</button>
                  <div style={{ display: 'inline-flex', alignItems: 'center', gap: 10 }}>
                    <span className="hub-num">
                      {isZh ? `目录 ${project.folders.length}` : `${project.folders.length} folders`}
                    </span>
                    <span className="hub-num">
                      {isZh ? `待办 ${todosInfo.open}` : `${todosInfo.open} todos`}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="hub-btn hub-btn--sm"
                    onClick={e => {
                      e.stopPropagation()
                      onOpenProject(project.id)
                    }}
                  >
                    <span>{isZh ? '打开' : 'Open'}</span>
                    <ExternalLink size={12} />
                  </button>
                </div>
              </article>
            )
          })}
        </div>
      )}

      {/* 视图 2：按阶段分组的列表 */}
      {viewMode === 'list' && filteredProjects.length > 0 && (
        <div className="hub-list-groups">
          {groupedByStage.map(({ stage, projects }) => {
            const collapsed = Boolean(collapsedGroups[stage.id])
            return (
              <div key={stage.id} className="hub-list-group">
                <div className="hub-list-group-header">
                  <button
                    type="button"
                    className="hub-list-group-toggle"
                    aria-expanded={!collapsed}
                    onClick={() =>
                      setCollapsedGroups(prev => ({ ...prev, [stage.id]: !prev[stage.id] }))
                    }
                  >
                    {collapsed ? <ChevronRight size={15} /> : <ChevronDown size={15} />}
                    <span
                      className="hub-stage-ring"
                      style={{ borderColor: stage.color }}
                      aria-hidden="true"
                    />
                    <span>{stage.name}</span>
                    <span className="hub-badge">{projects.length}</span>
                  </button>

                  <button
                    type="button"
                    className="hub-link-btn"
                    disabled={readOnly}
                    onClick={onNewProject}
                  >
                    <Plus />
                    <span>{isZh ? '新建项目' : 'New Project'}</span>
                  </button>
                </div>

                {!collapsed && projects.length > 0 && (
                  <div style={{ overflowX: 'auto' }}>
                    <table className="hub-list-table">
                      <thead>
                        <tr>
                          <th>
                            <button
                              type="button"
                              className="hub-list-sort-btn"
                              onClick={() => handleSortColumn('code')}
                            >
                              {isZh ? '编号' : 'Code'}
                              <ArrowUpDown size={11} />
                            </button>
                          </th>
                          <th>
                            <button
                              type="button"
                              className="hub-list-sort-btn"
                              onClick={() => handleSortColumn('name')}
                            >
                              {isZh ? '项目名称' : 'Project'}
                              <ArrowUpDown size={11} />
                            </button>
                          </th>
                          <th>
                            <button
                              type="button"
                              className="hub-list-sort-btn"
                              onClick={() => handleSortColumn('startDate')}
                            >
                              {isZh ? '开始日期' : 'Start'}
                              <ArrowUpDown size={11} />
                            </button>
                          </th>
                          <th>
                            <button
                              type="button"
                              className="hub-list-sort-btn"
                              onClick={() => handleSortColumn('dueDate')}
                            >
                              {isZh ? '截止日期' : 'Due'}
                              <ArrowUpDown size={11} />
                            </button>
                          </th>
                          <th>
                            <button
                              type="button"
                              className="hub-list-sort-btn"
                              onClick={() => handleSortColumn('progress')}
                            >
                              {isZh ? '进度' : 'Progress'}
                              <ArrowUpDown size={11} />
                            </button>
                          </th>
                          <th>
                            <button
                              type="button"
                              className="hub-list-sort-btn"
                              onClick={() => handleSortColumn('owner')}
                            >
                              {isZh ? '负责人' : 'Owner'}
                              <ArrowUpDown size={11} />
                            </button>
                          </th>
                          <th style={{ width: 68 }} />
                        </tr>
                      </thead>
                      <tbody>
                        {projects.map(project => {
                          const selected = selectedProjectId === project.id
                          const field = fields(project)
                          return (
                            <tr
                              key={project.id}
                              data-selected={selected ? 'true' : 'false'}
                              onClick={() => setSelectedProjectId(project.id)}
                              onDoubleClick={e => { if (!(e.target as Element).closest('input,button,select')) onOpenProject(project.id) }}
                            >
                              <td className="hub-num hub-project-ellipsis" title={project.code} style={{ color: 'var(--muted)', maxWidth: 135 }}>
                                {project.code || '—'}
                              </td>
                              <td>
                                <div className="hub-project-stack">
                                  <strong title={project.name}>{project.name}</strong>
                                  {project.department && <span className="hub-subtitle">{project.department}</span>}
                                  <ProjectStage {...field} />
                                </div>
                              </td>
                              <td><ProjectDate {...field} field="startDate" /></td>
                              <td><ProjectDate {...field} field="dueDate" /></td>
                              <td><ProjectProgress {...field} /></td>
                              <td><div className="hub-project-stack">
                                <ProjectOwner {...field} owners={owners} />
                                <ProjectStatusField {...field} />
                              </div></td>
                              <td>
                                <ProjectActions {...field} />
                                <div className="hub-project-actions">
                                  <button className="hub-btn hub-btn--sm" type="button" onClick={() => onOpenProject(project.id)}>
                                    {isZh ? '打开' : 'Open'}
                                  </button>
                                  <button className="hub-btn hub-btn--sm hub-btn--ghost" type="button" disabled={readOnly}
                                    aria-label={isZh ? '移除项目' : 'Remove project'} title={isZh ? '移除项目' : 'Remove project'}
                                    onClick={() => remove(project.id)}><Trash2 size={14}/></button>
                                </div>
                              </td>
                            </tr>
                          )
                        })}
                      </tbody>
                    </table>
                  </div>
                )}
              </div>
            )
          })}
        </div>
      )}

      {/* 视图 3：看板（支持拖拽 + 阶段快捷切换 + 末尾管理阶段） */}
      {viewMode === 'kanban' && (
        <div className="hub-kanban-board">
          {groupedByStage.map(({stage, projects:stageProjects}) => {
            const isOver = dragOverStageId === stage.id
            return (
              <div
                key={stage.id}
                className="hub-kanban-col"
                data-drag-over={isOver ? 'true' : 'false'}
                onDragOver={e => {
                  if (readOnly || !draggingProjectId || !stageMap.has(stage.id)) return
                  e.preventDefault()
                  if (dragOverStageId !== stage.id) setDragOverStageId(stage.id)
                }}
                onDragLeave={e => {
                  if (e.currentTarget.contains(e.relatedTarget as Node | null)) return
                  setDragOverStageId(null)
                }}
                onDrop={e => {
                  e.preventDefault()
                  setDragOverStageId(null)
                  const droppedId = draggingProjectId
                  setDraggingProjectId(null)
                  if (!droppedId || readOnly || !stageMap.has(stage.id)) return
                  const targetProj = state.projects.find(p => p.id === droppedId)
                  if (targetProj && targetProj.stageId !== stage.id) {
                    void onUpdateProject(droppedId, { stageId: stage.id }, dragRevision.current)
                  }
                }}
              >
                <div className="hub-kanban-col-head">
                  <div style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                    <span
                      className="hub-stage-ring"
                      style={{ borderColor: stage.color }}
                      aria-hidden="true"
                    />
                    <strong className="hub-project-ellipsis" title={stage.name} style={{ fontSize: 13 }}>{stage.name}</strong>
                    <span className="hub-badge">{stageProjects.length}</span>
                  </div>
                </div>

                {stageProjects.map(project => {
                  const selected = selectedProjectId === project.id
                  const attention = isProjectNeedsAttention(
                    project,
                    state.todos,
                    state.prefs.stages,
                    todayIso,
                  )
                  return (
                    <article
                      key={project.id}
                      className="hub-kanban-card"
                      data-selected={selected ? 'true' : 'false'}
                      draggable={!readOnly}
                      onDragStart={e => {
                        dragRevision.current = state.revision
                        setDraggingProjectId(project.id)
                        e.dataTransfer.setData('text/plain', project.id)
                        e.dataTransfer.effectAllowed = 'move'
                      }}
                      onDragEnd={() => {
                        setDraggingProjectId(null)
                        setDragOverStageId(null)
                      }}
                      onClick={() => setSelectedProjectId(project.id)}
                      onDoubleClick={() => onOpenProject(project.id)}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', gap: 6 }}>
                        <span className="hub-project-ellipsis" title={project.name} style={{ fontWeight: 600, fontSize: 13.5 }}>{project.name}</span>
                        {attention && (
                          <span className="hub-badge hub-badge--warning">
                            {isZh ? '关注' : '!'}
                          </span>
                        )}
                      </div>

                      {summary(project)}
                      <div className="hub-progress-cell">
                        <div className="hub-progress-track">
                          <div
                            className="hub-progress-fill"
                            style={{
                              width: `${Math.min(100, Math.max(0, project.progress))}%`,
                              backgroundColor: project.color ?? stage.color,
                            }}
                          />
                        </div>
                        <span className="hub-progress-pct">{project.progress}%</span>
                      </div>

                      <div
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: 6,
                        }}
                        onClick={e => e.stopPropagation()}
                        onDoubleClick={e => e.stopPropagation()}
                      >
                        <span className="hub-subtitle hub-num" style={{ fontSize: 11.5 }}>
                          {project.startDate && <>{project.startDate} –<br /></>}
                          {project.dueDate ?? (isZh ? '未设截止' : 'No due')}
                        </span>
                        <select
                          className="hub-select hub-select--sm"
                          style={{ maxWidth: 108 }}
                          value={project.stageId}
                          disabled={readOnly}
                          aria-label={isZh ? '移动到阶段' : 'Move to stage'}
                          onChange={e =>
                            void onUpdateProject(project.id, { stageId: e.target.value })
                          }
                        >
                          {!stageMap.has(project.stageId) && <option disabled value={project.stageId}>{stage.name}</option>}
                          {state.prefs.stages.map(s => (
                            <option key={s.id} value={s.id}>
                              {s.name}
                            </option>
                          ))}
                        </select>
                      </div>
                    </article>
                  )
                })}
              </div>
            )
          })}

          <button
            type="button"
            className="hub-kanban-manage-col"
            onClick={onOpenStageSettings}
          >
            <Settings2 size={15} />
            <span>{isZh ? '管理阶段…' : 'Manage stages…'}</span>
          </button>
        </div>
      )}

      {/* 视图 4：时间轴 + 未排期项目区 */}
      {viewMode === 'timeline' && filteredProjects.length > 0 && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
          <div className="hub-timeline-card hub-project-timeline">
            <div className="hub-timeline-header">
              <div className="hub-timeline-header-label">
                {isZh ? '已排期项目' : 'Scheduled Projects'} ({timelineData.scheduled.length})
              </div>
              <div className="hub-timeline-ruler">
                {timelineData.ticks.map(tick => (
                  <span
                    key={tick.label}
                    className="hub-timeline-tick"
                    style={{ left: `${tick.leftPct}%` }}
                  >
                    {tick.label}
                  </span>
                ))}
                {timelineData.todayPct >= 0 && timelineData.todayPct <= 100 && (
                  <span
                    className="hub-timeline-today-tag"
                    style={{ left: `clamp(24px, ${timelineData.todayPct}%, 100% - 24px)` }}
                  >
                    {isZh ? '今天' : 'Today'}
                  </span>
                )}
              </div>
            </div>

            {timelineData.scheduled.length === 0 ? (
              <div className="hub-empty">
                <span>
                  {isZh
                    ? '暂无已排期项目，可在下方补排期'
                    : 'No scheduled projects yet. Set start or due dates below.'}
                </span>
              </div>
            ) : (
              <div className="hub-timeline-body">
                {timelineData.scheduled.map(project => {
                  const stage = stageMap.get(project.stageId)
                  const sMs = project.startDate
                    ? isoToUtcMs(project.startDate)
                    : isoToUtcMs(project.dueDate!) - 14 * MS_PER_DAY
                  const eMs = project.dueDate
                    ? isoToUtcMs(project.dueDate)
                    : isoToUtcMs(project.startDate!) + 14 * MS_PER_DAY
                  const leftPct = Math.max(
                    0,
                    Math.min(94, ((Math.min(sMs, eMs) - timelineData.minMs) / timelineData.spanMs) * 100),
                  )
                  const rawWidthPct =
                    ((Math.max(eMs, sMs + MS_PER_DAY) - Math.min(sMs, eMs)) / timelineData.spanMs) *
                    100
                  const widthPct = Math.max(6, Math.min(100 - leftPct, rawWidthPct))
                  const selected = selectedProjectId === project.id

                  return (
                    <div
                      key={project.id}
                      className="hub-timeline-row"
                      data-selected={selected ? 'true' : 'false'}
                      onClick={() => setSelectedProjectId(project.id)}
                      onDoubleClick={() => onOpenProject(project.id)}
                    >
                      <div className="hub-timeline-name">
                        <span
                          className="hub-stage-ring"
                          style={{ borderColor: project.color ?? stage?.color ?? 'var(--accent)' }}
                        />
                        <div className="hub-project-timeline-label">
                          <strong title={project.name}>{project.name}</strong>
                          <span className="hub-project-stage-summary">
                            {project.progress}% · {stage?.name ?? (isZh ? '未归类阶段' : 'Unclassified')}
                          </span>
                          <span className="hub-project-dates">{project.startDate ?? '—'} – {project.dueDate ?? '—'}</span>
                          {summary(project)}
                        </div>
                      </div>
                      <div className="hub-timeline-track">
                        {timelineData.todayPct >= 0 && timelineData.todayPct <= 100 && (
                          <div
                            className="hub-timeline-today-line"
                            style={{ left: `${timelineData.todayPct}%` }}
                            aria-hidden="true"
                          />
                        )}
                        <ScheduleBar dates={project} days={timelineData.spanMs / MS_PER_DAY}
                          title={project.name} left={leftPct} width={widthPct} disabled={readOnly} zh={isZh}
                          color={project.color ?? stage?.color} onEdit={({startDate,dueDate}) => scheduleProject(project, {startDate,dueDate})} />
                      </div>
                    </div>
                  )
                })}
              </div>
            )}
          </div>

          {/* 专属：未排期项目列表（支持直接设开始/截止日期） */}
          <div className="hub-card">
            <header className="hub-card-header">
              <div className="hub-card-title-group">
                <h2 className="hub-card-title">
                  {isZh ? '未排期项目' : 'Unscheduled Projects'}
                </h2>
                <span className="hub-badge">{timelineData.unscheduled.length}</span>
              </div>
              <span className="hub-subtitle">
                {isZh ? '确认排期后进入上方时间轴' : 'Confirm a date to add to the timeline'}
              </span>
            </header>

            {timelineData.unscheduled.length === 0 ? (
              <div className="hub-empty" style={{ padding: '14px 16px' }}>
                <span>{isZh ? '所有项目都已排期' : 'All projects are scheduled'}</span>
              </div>
            ) : (
              <div>
                {timelineData.unscheduled.map(project => {
                  const stage = stageMap.get(project.stageId)
                  return (
                    <div key={project.id} className="hub-unscheduled-row hub-project-unscheduled">
                      <button
                        type="button"
                        className="hub-link-btn"
                        style={{ color: 'var(--text)', fontSize: 13, fontWeight: 500 }}
                        onClick={() => onOpenProject(project.id)}
                      >
                        <span
                          className="hub-stage-ring"
                          style={{ borderColor: project.color ?? stage?.color ?? 'var(--accent)' }}
                        />
                        <span className="hub-project-ellipsis" title={project.name}>{project.name}</span>
                      </button>
                      <div className="hub-project-timeline-label">{project.progress}% · {stage?.name}{summary(project)}</div>
                      <button type="button" className="hub-btn" disabled={readOnly} onClick={() => scheduleProject(project)}>
                        {isZh ? '补排期' : 'Schedule'}
                      </button>
                    </div>
                  )
                })}
              </div>
            )}
          </div>
        </div>
      )}

      {/* 右侧项目速览抽屉（空格键触发） */}
      {drawerOpen && selectedProject && (
        <div
          className="hub-drawer-backdrop"
          role="presentation"
          onMouseDown={e => {
            if (e.target === e.currentTarget) {
              setDrawerOpen(false)
              setConfirmDeleteId(null)
            }
          }}
        >
          <aside
            className="hub-drawer"
            role="dialog"
            aria-modal="true"
            aria-label={selectedProject.name}
          >
            <header className="hub-drawer-header">
              <div style={{ minWidth: 0 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                  <span
                    className="hub-stage-ring"
                    style={{
                      borderColor: selectedProject.color ?? stageMap.get(selectedProject.stageId)?.color ?? 'var(--accent)',
                    }}
                  />
                  <span className="hub-badge">
                    {stageMap.get(selectedProject.stageId)?.name ?? (isZh ? '未分阶段' : 'Unstaged')}
                  </span>
                  {selectedProject.code && (
                    <span className="hub-badge hub-num">{selectedProject.code}</span>
                  )}
                </div>
                <h2 style={{ margin: '8px 0 0', fontSize: 17, fontWeight: 700 }}>
                  {selectedProject.name}
                </h2>
              </div>
              <button
                type="button"
                className="hub-btn hub-btn--ghost hub-btn--sm hub-btn--icon"
                aria-label={isZh ? '关闭速览' : 'Close quick view'}
                onClick={() => {
                  setDrawerOpen(false)
                  setConfirmDeleteId(null)
                }}
              >
                <X />
              </button>
            </header>

            <div className="hub-drawer-body">
              {summary(selectedProject)}
              {/* 进度与日期 */}
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div className="hub-progress-cell">
                  <div className="hub-progress-track">
                    <div
                      className="hub-progress-fill"
                      style={{
                        width: `${Math.min(100, Math.max(0, selectedProject.progress))}%`,
                        backgroundColor:
                          selectedProject.color ?? stageMap.get(selectedProject.stageId)?.color ?? 'var(--accent)',
                      }}
                    />
                  </div>
                  <span className="hub-progress-pct">{selectedProject.progress}%</span>
                </div>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8, fontSize: 12.5 }}>
                  <div>
                    <div className="hub-subtitle">{isZh ? '开始日期' : 'Start'}</div>
                    <div className="hub-num">{selectedProject.startDate ?? '—'}</div>
                  </div>
                  <div>
                    <div className="hub-subtitle">{isZh ? '截止日期' : 'Due'}</div>
                    <div className="hub-num">{selectedProject.dueDate ?? '—'}</div>
                  </div>
                  <div>
                    <div className="hub-subtitle">{isZh ? '对接部门' : 'Department'}</div>
                    <div>{selectedProject.department || '—'}</div>
                    <div className="hub-subtitle">{isZh?'地点':'Location'}</div>
                    <div style={{overflowWrap:'anywhere'}}>{selectedProject.location || '—'}</div>
                  </div>
                  <div>
                    <div className="hub-subtitle">{isZh ? '项目类型' : 'Type'}</div>
                    <div>{selectedProject.projectType || '—'}</div>
                  </div>
                </div>
              </div>

              {selectedProject.notes && (
                <div>
                  <div className="hub-subtitle" style={{ marginBottom: 4 }}>
                    {isZh ? '备注' : 'Notes'}
                  </div>
                  <p style={{ margin: 0, fontSize: 13, lineHeight: 1.55, whiteSpace: 'pre-wrap' }}>
                    {selectedProject.notes}
                  </p>
                </div>
              )}

              {/* 人员 */}
              <div>
                <div className="hub-subtitle" style={{ marginBottom: 6, display: 'flex', alignItems: 'center', gap: 5 }}>
                  <Users size={13} />
                  <span>
                    {isZh
                      ? `参与人员 (${selectedProject.members.length})`
                      : `Members (${selectedProject.members.length})`}
                  </span>
                </div>
                {selectedProject.members.length === 0 ? (
                  <div className="hub-subtitle">—</div>
                ) : (
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                    {selectedProject.members.map(m => (
                      <span key={m.id} className="hub-badge">
                        {m.name} ·{' '}
                        {m.role === 'owner'
                          ? (isZh ? '负责人' : 'Owner')
                          : m.role === 'participant'
                            ? (isZh ? '参与人' : 'Member')
                            : (isZh ? '联系人' : 'Contact')}
                      </span>
                    ))}
                  </div>
                )}
              </div>

              {/* 关联待办统计 */}
              <div>
                <div className="hub-subtitle" style={{ marginBottom: 6 }}>
                  {isZh ? '关联待办' : 'Project Todos'}
                </div>
                {(() => {
                  const counts = openTodoCounts.get(selectedProject.id) ?? { open: 0, total: 0 }
                  return (
                    <div className="hub-num" style={{ fontSize: 13 }}>
                      {isZh
                        ? `未完成 ${counts.open} 项 / 共 ${counts.total} 项`
                        : `${counts.open} open / ${counts.total} total`}
                    </div>
                  )
                })()}
              </div>

              {/* 关联文件夹 */}
              <div>
                <div className="hub-subtitle" style={{ marginBottom: 6, display: 'flex', alignItems: 'center', gap: 5 }}>
                  <Folder size={13} />
                  <span>
                    {isZh
                      ? `项目文件夹 (${selectedProject.folders.length})`
                      : `Folders (${selectedProject.folders.length})`}
                  </span>
                </div>
                {selectedProject.folders.length === 0 ? (
                  <div className="hub-subtitle">
                    {isZh ? '尚未关联本地项目目录' : 'No linked local folders'}
                  </div>
                ) : (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                    {selectedProject.folders.map(f => (
                      <div key={f.id} className="hub-member-row">
                        <span style={{ fontSize: 12.5, fontWeight: 500 }}>{f.name}</span>
                        <span
                          className={
                            f.status === 'available'
                              ? 'hub-badge hub-badge--success'
                              : 'hub-badge hub-badge--danger'
                          }
                        >
                          {f.status === 'available'
                            ? (isZh ? '可用' : 'Available')
                            : (isZh ? '离线' : 'Offline')}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>

            {confirmDeleteId === selectedProject.id && <p className="hub-subtitle">
              {isZh ? '项目可从「已移除」恢复，原目录和文件不变。' : 'Restore this project from Removed. Original folders and files stay intact.'}
            </p>}
            {confirmDeleteId === selectedProject.id && deleteFailure?.id === selectedProject.id &&
              <div className="hub-alert-danger" role="alert">{deleteFailure.message}</div>}
            <footer className="hub-drawer-footer">
              {confirmDeleteId === selectedProject.id ? (
                <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <button
                    type="button"
                    className="hub-btn hub-btn--danger hub-btn--sm"
                    disabled={readOnly || deleting}
                    onClick={async () => {
                      const id = selectedProject.id
                      setDeleting(true)
                      try {
                        const message = await onDeleteProject(id, removalRevision.current)
                        if (message) setDeleteFailure({ id, message })
                      } finally {
                        setDeleting(false)
                      }
                    }}
                  >
                    {isZh ? '确认移除' : 'Confirm removal'}
                  </button>
                  <button
                    type="button"
                    className="hub-btn hub-btn--sm"
                    onClick={() => setConfirmDeleteId(null)}
                  >
                    {isZh ? '取消' : 'Cancel'}
                  </button>
                </div>
              ) : (
                <button
                  type="button"
                  className="hub-btn hub-btn--ghost hub-btn--sm"
                  disabled={readOnly}
                  onClick={() => { remove(selectedProject.id) }}
                >
                  <Trash2 />
                  <span>{isZh ? '移除项目' : 'Remove project'}</span>
                </button>
              )}

              <button
                type="button"
                className="hub-btn hub-btn--primary"
                onClick={() => {
                  setDrawerOpen(false)
                  onOpenProject(selectedProject.id)
                }}
              >
                <span>{isZh ? '进入项目' : 'Open Project'}</span>
                <ExternalLink />
              </button>
            </footer>
          </aside>
        </div>
      )}
    </section>
  )
}

export default ProjectsView
