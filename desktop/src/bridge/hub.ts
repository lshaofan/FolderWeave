import { invoke } from '@tauri-apps/api/core'
import type { FolderPage } from './folder'
import { formatIsoDate, parseIsoDate } from '../workbench/lunarCalendar'

export const HUB_PROTOCOL_VERSION = 1 as const

export type HubMemberRole = 'owner' | 'participant' | 'contact'

export type HubMember = {
  id: string
  name: string
  role: HubMemberRole
  note: string
}

export type HubLinkedFolder = {
  id: string
  name: string
  displayPath: string
  kind: 'primary' | 'linked'
  status: 'available' | 'offline'
  linkedAt: number
}

export type HubInboxItem = {
  id: string
  title: string
  sourceKind: string
  addedAt: number
  note: string
}

export type HubProject = {
  id: string
  name: string
  notes: string
  department: string
  code: string
  projectType: string
  stageId: string
  progress: number
  manualProgress: boolean
  startDate: string | null
  dueDate: string | null
  members: HubMember[]
  folders: HubLinkedFolder[]
  inboxItems: HubInboxItem[]
  pinned: boolean
  canvasMeta?: HubProjectCanvasMeta
  lastOpenedAt: number
  updatedAt: number
  createdAt: number
}

export type HubCanvasNodeMeta = {
  pinned: boolean
  note: string
  color: string | null
  versionStatus: 'final' | 'review' | 'draft' | null
  sortMode: 'name' | 'timeline' | 'sequence' | null
  hidden: boolean
}

export type HubCanvasTopic = {
  id: string
  name: string
  color: string
  itemKeys: string[]
}

export type HubCanvasFreeCard = {
  id: string
  kind: 'note' | 'image' | 'video' | 'knowledge' | 'pulled'
  title: string
  content: string
  color: string
  refFolderId?: string | null
  refRelPath?: string[]
  refKnowledgeId?: string | null
  x: number
  y: number
  createdAt: number
}

export type HubCanvasLink = {
  id: string
  fromKey: string
  toKey: string
  label: string
}

export type HubProjectCanvasMeta = {
  nodeStyles: Record<string, HubCanvasNodeMeta>
  hiddenExts: string[]
  topics: HubCanvasTopic[]
  freeCards: HubCanvasFreeCard[]
  links: HubCanvasLink[]
}

export type HubSubtask = {
  id: string
  title: string
  done: boolean
}

export type HubTodoPriority = 'low' | 'medium' | 'high' | 'urgent'

export type HubTodo = {
  id: string
  title: string
  completed: boolean
  dueDate: string | null
  projectId: string | null
  priority: HubTodoPriority
  tags: string[]
  kind: 'todo' | 'task'
  progress: number
  subtasks: HubSubtask[]
  sourceNoteId: string | null
  completedAt: number | null
  createdAt: number
  updatedAt: number
}

export type HubNoteColor = 'yellow' | 'blue' | 'mint' | 'pink'

export type HubStickyNote = {
  id: string
  content: string
  color: HubNoteColor
  pinned: boolean
  convertedTodoId: string | null
  createdAt: number
  updatedAt: number
}

export type HubKnowledgeVersion = {
  id: string
  label: string
  content: string
  savedAt: number
}

export type HubKnowledgePage = {
  id: string
  parentId: string | null
  title: string
  icon: string
  cover: string | null
  content: string
  favorite: boolean
  trashedAt: number | null
  versions: HubKnowledgeVersion[]
  createdAt: number
  updatedAt: number
}

export type HubLibraryType = {
  id: string
  name: string
  icon: string
  subcategories: string[]
}

export type HubLibraryValidity = 'unverified' | 'effective' | 'superseded' | 'obsolete'

export type HubLibraryItem = {
  id: string
  title: string
  typeId: string
  subcategory: string
  date: string
  sourceOrg: string
  region: string
  code: string
  validity: HubLibraryValidity
  tags: string[]
  notes: string
  storageMode: 'reference' | 'managed_copy'
  attachedFileName: string | null
  projectIds: string[]
  createdAt: number
  updatedAt: number
}

export type HubStage = {
  id: string
  name: string
  color: string
  defaultProgress: number
  isDone?: boolean
}

export type HubProjectType = {
  id: string
  name: string
}

export type HubFieldDisplay = {
  label: string
  visibility: 'always' | 'nonEmpty' | 'hidden'
}

export type HubFolderTemplate = {
  id: string
  name: string
  folders: string[]
}

export type HubFileDisplayPrefs = {
  hideCadBackup: boolean
  hideCadPlugins: boolean
  hideOfficeTemp: boolean
  hideLogsCache: boolean
  customRules: string[]
  dropPolicy: 'ask' | 'copy' | 'move'
}

export type HubLibraryPolicy = {
  importPolicy: 'ask' | 'copy' | 'move'
  customLocation: string | null
}

export type HubPrefs = {
  sidebarCollapsed: boolean
  sidebarShowTodos: boolean
  sidebarShowKnowledge: boolean
  sidebarShowLibrary: boolean
  showHolidayCountdown: boolean
  closeBehavior: 'quit' | 'hide'
  autoStageProgress: boolean
  stages: HubStage[]
  projectTypes: HubProjectType[]
  fieldLabels: Record<string, HubFieldDisplay>
  folderTemplates: HubFolderTemplate[]
  reviewStages: string[]
  todoTags: string[]
  fileDisplay: HubFileDisplayPrefs
  libraryPolicy: HubLibraryPolicy
  autoBackupEnabled: boolean
}

export type HubBackupRecord = {
  id: string
  filename: string
  sizeBytes: number
  createdAt: number
}

export type HubStorageStats = {
  hubDataBytes: number
  backupsBytes: number
  libraryBytes: number
  totalBytes: number
  dataDirDisplay: string
}

export type HubState = {
  version: 1
  spaceId: string
  projects: HubProject[]
  todos: HubTodo[]
  notes: HubStickyNote[]
  knowledgePages: HubKnowledgePage[]
  libraryTypes: HubLibraryType[]
  libraryItems: HubLibraryItem[]
  prefs: HubPrefs
  backups: HubBackupRecord[]
  storageStats: HubStorageStats
}

export type HubParentPick = {
  token: string
  displayPath: string
}

export type HubProjectCreateInput = {
  name: string
  notes?: string
  department?: string
  code?: string
  projectType?: string
  stageId?: string
  progress?: number
  startDate?: string | null
  dueDate?: string | null
  members?: HubMember[]
  pinned?: boolean
  ownerName?: string
  participants?: string[]
}

export type HubProjectUpdateInput = {
  id?: string
  name?: string
  notes?: string
  department?: string
  code?: string
  projectType?: string
  stageId?: string
  progress?: number
  manualProgress?: boolean
  startDate?: string | null
  dueDate?: string | null
  clearStartDate?: boolean
  clearDueDate?: boolean
  pinned?: boolean
  members?: HubMember[]
  inboxItems?: HubInboxItem[]
}

export type HubTodoInput = {
  id?: string
  title?: string
  completed?: boolean
  dueDate?: string | null
  clearDueDate?: boolean
  projectId?: string | null
  clearProjectId?: boolean
  priority?: HubTodoPriority
  tags?: string[]
  kind?: 'todo' | 'task'
  progress?: number
  subtasks?: HubSubtask[]
  sourceNoteId?: string | null
}

export type HubNoteInput = {
  id?: string
  content?: string
  color?: HubNoteColor
  pinned?: boolean
}

export type HubKnowledgeInput = {
  id?: string
  parentId?: string | null
  clearParentId?: boolean
  title?: string
  icon?: string
  cover?: string | null
  clearCover?: boolean
  content?: string
  favorite?: boolean
  saveVersion?: boolean
  versionLabel?: string
  saveVersionLabel?: string
}

export type HubLibraryTypeInput = {
  id?: string
  name: string
  icon?: string
  subcategories?: string[]
}

export type HubLibraryItemInput = {
  id?: string
  title?: string
  typeId?: string
  subcategory?: string
  date?: string
  sourceOrg?: string
  region?: string
  code?: string
  validity?: HubLibraryValidity
  tags?: string[]
  notes?: string
  storageMode?: 'reference' | 'managed_copy'
  projectIds?: string[]
}

export type HubPackageCounts = {
  projects: number
  todos: number
  notes: number
  knowledgePages: number
  libraryItems: number
}

export type HubPackageExportOptions = {
  includeKnowledgeAttachments?: boolean
  includeLibraryFiles?: boolean
  includeKnowledgeHistory?: boolean
  includeProjectFolders?: boolean
  passphrase?: string | null
}

export type HubPackageExportFlags = {
  includeKnowledgeAttachments: boolean
  includeLibraryFiles: boolean
  includeKnowledgeHistory: boolean
  includeProjectFolders: boolean
}

export type HubPackageExportReply = {
  displayPath: string
  encrypted: boolean
  incremental: boolean
  dataSha256: string
  counts: HubPackageCounts
  options: HubPackageExportFlags
  bundledLibraryFiles: number
  bundledProjectFiles: number
  bundledFiles: number
}

export type HubPackageImportReply = {
  backupId: string
  counts: HubPackageCounts
  state: HubState
}

export type HubCsvExportReply = {
  displayPath: string
  bytesWritten: number
}

export type HubStageDistributionItem = {
  stageId: string
  name: string
  color: string
  count: number
}

export type HubFourteenDayDot = {
  date: string
  hasDue: boolean
  count: number
}

export type HubSevenDayDot = {
  date: string
  completedCount: number
}

export type HubUpcomingEvent = {
  id: string
  date: string
  title: string
  kind: 'due' | 'todo' | 'start'
  projectId?: string
}

export type WorkbenchMetrics = {
  activeProjectsCount: number
  attentionProjectsCount: number
  dueWithin14DaysCount: number
  stageDistribution: HubStageDistributionItem[]
  fourteenDayDots: HubFourteenDayDot[]
  openTodosCount: number
  todayTodosCount: number
  overdueTodosCount: number
  weekCompletedCount: number
  sevenDayDots: HubSevenDayDot[]
  weekRangeLabel: string
  weekCompleted: number
  weekPending: number
  weekOverdue: number
  weekCompletionRate: number | null
  upcomingEvents: HubUpcomingEvent[]
}

const version = HUB_PROTOCOL_VERSION
const MS_PER_DAY = 86_400_000
const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/

/** 与 Rust `workbench_hub::HubState::new` 保持 1-to-1 对齐的默认初始态 */
export function createDefaultHubState(spaceId = 'default'): HubState {
  return {
    version: 1,
    spaceId,
    projects: [],
    todos: [],
    notes: [],
    knowledgePages: [],
    libraryTypes: [
      { id: 'type-standards', name: '标准制度', icon: 'book', subcategories: ['国家标准', '行业规范', '内部制度'] },
      { id: 'type-contracts', name: '合同范本', icon: 'file-text', subcategories: ['采购合同', '服务协议', '保密协议'] },
      { id: 'type-products', name: '产品资料', icon: 'package', subcategories: ['规格书', '画册手册', '报价清单'] },
      { id: 'type-templates', name: '模板', icon: 'layout', subcategories: ['汇报模板', '表格模板', '目录模板'] },
      { id: 'type-media', name: '图片照片', icon: 'image', subcategories: ['现场照片', '设计素材', '证件扫描'] },
      { id: 'type-other', name: '其他资料', icon: 'folder', subcategories: ['通用资料'] },
    ],
    libraryItems: [],
    prefs: {
      sidebarCollapsed: false,
      sidebarShowTodos: true,
      sidebarShowKnowledge: true,
      sidebarShowLibrary: true,
      showHolidayCountdown: true,
      closeBehavior: 'quit',
      autoStageProgress: true,
      stages: [
        { id: 'stage-plan', name: '计划', color: '#6366f1', defaultProgress: 25 },
        { id: 'stage-progress', name: '推进', color: '#3b82f6', defaultProgress: 50 },
        { id: 'stage-summary', name: '总结', color: '#f59e0b', defaultProgress: 75 },
        { id: 'stage-done', name: '已完成', color: '#10b981', defaultProgress: 100, isDone: true },
      ],
      projectTypes: [{ id: 'type-daily', name: '日常工作' }],
      fieldLabels: {},
      folderTemplates: [
        {
          id: 'tpl-default',
          name: '项目总目录',
          folders: ['01 计划', '02 过程材料', '03 汇报', '04 总结'],
        },
      ],
      reviewStages: ['初审', '复审', '终审'],
      todoTags: [],
      fileDisplay: {
        hideCadBackup: true,
        hideCadPlugins: true,
        hideOfficeTemp: true,
        hideLogsCache: true,
        customRules: [],
        dropPolicy: 'ask',
      },
      libraryPolicy: {
        importPolicy: 'ask',
        customLocation: null,
      },
      autoBackupEnabled: false,
    },
    backups: [],
    storageStats: {
      hubDataBytes: 0,
      backupsBytes: 0,
      libraryBytes: 0,
      totalBytes: 0,
      dataDirDisplay: '',
    },
  }
}

function isIsoDate(value: string | null | undefined): value is string {
  return typeof value === 'string' && ISO_DATE_RE.test(value)
}

function diffIsoDays(fromIso: string, toIso: string): number {
  const from = parseIsoDate(fromIso)
  const to = parseIsoDate(toIso)
  const fromUtc = Date.UTC(from.getFullYear(), from.getMonth(), from.getDate())
  const toUtc = Date.UTC(to.getFullYear(), to.getMonth(), to.getDate())
  return Math.round((toUtc - fromUtc) / MS_PER_DAY)
}

function addIsoDays(baseIso: string, deltaDays: number): string {
  const base = parseIsoDate(baseIso)
  return formatIsoDate(new Date(base.getFullYear(), base.getMonth(), base.getDate() + deltaDays))
}

function timestampToIsoDate(ts: number): string {
  const ms = ts > 0 && ts < 1e12 ? ts * 1000 : ts
  return formatIsoDate(new Date(ms))
}

function getTodoCompletedIso(todo: HubTodo): string | null {
  if (!todo.completed) return null
  if (typeof todo.completedAt === 'number' && todo.completedAt > 0) {
    return timestampToIsoDate(todo.completedAt)
  }
  if (typeof todo.updatedAt === 'number' && todo.updatedAt > 0) {
    return timestampToIsoDate(todo.updatedAt)
  }
  return isIsoDate(todo.dueDate) ? todo.dueDate : null
}

/** 判断项目是否已完成：处于末阶段、阶段标记 isDone，或进度 >= 100 */
export function isProjectDone(project: HubProject, stages: HubStage[]): boolean {
  if (project.progress >= 100) return true
  const matched = stages.find(stage => stage.id === project.stageId)
  if (matched?.isDone) return true
  const lastStage = stages.length > 0 ? stages[stages.length - 1] : undefined
  return lastStage !== undefined && project.stageId === lastStage.id
}

/**
 * T02 三合一关注判定：
 * 1) 未完成且已逾期，或
 * 2) 未完成且 14 天内到期，或
 * 3) 存在未完成的逾期关联待办，或
 * 4) 存在离线关联文件夹
 */
export function isProjectNeedsAttention(
  project: HubProject,
  todos: HubTodo[],
  stages: HubStage[],
  todayIso: string,
): boolean {
  const done = isProjectDone(project, stages)
  if (!done && isIsoDate(project.dueDate)) {
    const daysUntilDue = diffIsoDays(todayIso, project.dueDate)
    if (daysUntilDue <= 14) return true
  }
  const hasOverdueTodo = todos.some(
    todo =>
      todo.projectId === project.id &&
      !todo.completed &&
      isIsoDate(todo.dueDate) &&
      todo.dueDate < todayIso,
  )
  if (hasOverdueTodo) return true

  return project.folders.some(folder => folder.status === 'offline')
}

export function computeWorkbenchMetrics(state: HubState, todayIso: string): WorkbenchMetrics {
  const stages = state.prefs.stages
  const projects = state.projects
  const todos = state.todos

  let activeProjectsCount = 0
  let attentionProjectsCount = 0
  let dueWithin14DaysCount = 0

  const stageCounts = new Map<string, number>()
  const dueDateCounts = new Map<string, number>()

  for (const project of projects) {
    stageCounts.set(project.stageId, (stageCounts.get(project.stageId) ?? 0) + 1)
    const done = isProjectDone(project, stages)
    if (!done) {
      activeProjectsCount += 1
      if (isIsoDate(project.dueDate)) {
        const diff = diffIsoDays(todayIso, project.dueDate)
        if (diff >= 0 && diff <= 14) {
          dueWithin14DaysCount += 1
        }
        dueDateCounts.set(project.dueDate, (dueDateCounts.get(project.dueDate) ?? 0) + 1)
      }
    }
    if (isProjectNeedsAttention(project, todos, stages, todayIso)) {
      attentionProjectsCount += 1
    }
  }

  const stageDistribution: HubStageDistributionItem[] = stages.map(stage => ({
    stageId: stage.id,
    name: stage.name,
    color: stage.color,
    count: stageCounts.get(stage.id) ?? 0,
  }))

  const fourteenDayDots: HubFourteenDayDot[] = []
  for (let offset = 0; offset < 14; offset++) {
    const date = addIsoDays(todayIso, offset)
    const count = dueDateCounts.get(date) ?? 0
    fourteenDayDots.push({ date, hasDue: count > 0, count })
  }

  const todayDate = parseIsoDate(todayIso)
  const dow = todayDate.getDay()
  const offsetToMonday = dow === 0 ? -6 : 1 - dow
  const weekStartDate = new Date(
    todayDate.getFullYear(),
    todayDate.getMonth(),
    todayDate.getDate() + offsetToMonday,
  )
  const weekEndDate = new Date(
    weekStartDate.getFullYear(),
    weekStartDate.getMonth(),
    weekStartDate.getDate() + 6,
  )
  const weekStartIso = formatIsoDate(weekStartDate)
  const weekEndIso = formatIsoDate(weekEndDate)
  const weekRangeLabel =
    `${weekStartDate.getMonth() + 1}/${weekStartDate.getDate()} – ${weekEndDate.getMonth() + 1}/${weekEndDate.getDate()}`

  let openTodosCount = 0
  let todayTodosCount = 0
  let overdueTodosCount = 0
  let weekCompleted = 0
  let weekPending = 0
  let weekOverdue = 0

  const completedByDate = new Map<string, number>()

  for (const todo of todos) {
    if (todo.completed) {
      const doneIso = getTodoCompletedIso(todo)
      if (doneIso !== null) {
        completedByDate.set(doneIso, (completedByDate.get(doneIso) ?? 0) + 1)
        if (doneIso >= weekStartIso && doneIso <= weekEndIso) {
          weekCompleted += 1
        }
      }
    } else {
      openTodosCount += 1
      if (isIsoDate(todo.dueDate)) {
        if (todo.dueDate === todayIso) {
          todayTodosCount += 1
        }
        if (todo.dueDate < todayIso) {
          overdueTodosCount += 1
          weekOverdue += 1
        } else if (todo.dueDate <= weekEndIso) {
          weekPending += 1
        }
      }
    }
  }

  const sevenDayDots: HubSevenDayDot[] = []
  for (let offset = -6; offset <= 0; offset++) {
    const date = addIsoDays(todayIso, offset)
    sevenDayDots.push({
      date,
      completedCount: completedByDate.get(date) ?? 0,
    })
  }

  const weekTotal = weekCompleted + weekPending + weekOverdue
  const weekCompletionRate = weekTotal === 0 ? null : Math.round((weekCompleted / weekTotal) * 100)

  const horizon30Iso = addIsoDays(todayIso, 30)
  const upcomingEvents: HubUpcomingEvent[] = []

  for (const project of projects) {
    if (isProjectDone(project, stages)) continue
    if (isIsoDate(project.dueDate) && project.dueDate >= todayIso && project.dueDate <= horizon30Iso) {
      upcomingEvents.push({
        id: `project-due:${project.id}`,
        date: project.dueDate,
        title: project.name,
        kind: 'due',
        projectId: project.id,
      })
    }
    if (isIsoDate(project.startDate) && project.startDate >= todayIso && project.startDate <= horizon30Iso) {
      upcomingEvents.push({
        id: `project-start:${project.id}`,
        date: project.startDate,
        title: project.name,
        kind: 'start',
        projectId: project.id,
      })
    }
  }

  for (const todo of todos) {
    if (todo.completed) continue
    if (isIsoDate(todo.dueDate) && todo.dueDate >= todayIso && todo.dueDate <= horizon30Iso) {
      upcomingEvents.push({
        id: `todo:${todo.id}`,
        date: todo.dueDate,
        title: todo.title,
        kind: 'todo',
        ...(todo.projectId ? { projectId: todo.projectId } : {}),
      })
    }
  }

  const kindOrder: Record<HubUpcomingEvent['kind'], number> = { due: 0, todo: 1, start: 2 }
  upcomingEvents.sort((a, b) => {
    if (a.date !== b.date) return a.date.localeCompare(b.date)
    if (a.kind !== b.kind) return kindOrder[a.kind] - kindOrder[b.kind]
    return a.title.localeCompare(b.title)
  })

  return {
    activeProjectsCount,
    attentionProjectsCount,
    dueWithin14DaysCount,
    stageDistribution,
    fourteenDayDots,
    openTodosCount,
    todayTodosCount,
    overdueTodosCount,
    weekCompletedCount: weekCompleted,
    sevenDayDots,
    weekRangeLabel,
    weekCompleted,
    weekPending,
    weekOverdue,
    weekCompletionRate,
    upcomingEvents,
  }
}

function escapeCsvCell(value: string | number | null | undefined): string {
  const raw = value === null || value === undefined ? '' : String(value)
  if (/[",\r\n]/.test(raw)) {
    return `"${raw.replace(/"/g, '""')}"`
  }
  return raw
}

function buildCsvRows(rows: (string | number | null | undefined)[][]): string {
  return rows.map(row => row.map(escapeCsvCell).join(',')).join('\r\n')
}

/** 为浏览器端兜底下载添加 UTF-8 BOM（Rust 端导出会自动写入 BOM） */
export function withUtf8Bom(csv: string): string {
  return csv.startsWith('\uFEFF') ? csv : `\uFEFF${csv}`
}

/** 将项目清单序列化为 RFC-4180 CSV（不含 BOM） */
export function serializeProjectsCsv(projects: HubProject[], stages: HubStage[]): string {
  const stageMap = new Map(stages.map(stage => [stage.id, stage.name]))
  const header = [
    '项目名称',
    '项目编号',
    '所属部门',
    '项目类型',
    '当前阶段',
    '进度(%)',
    '开始日期',
    '截止日期',
    '负责人',
    '关联文件夹数',
    '备注',
  ]
  const rows = projects.map(project => {
    const owners = project.members
      .filter(member => member.role === 'owner')
      .map(member => member.name)
      .join(' / ')
    return [
      project.name,
      project.code,
      project.department,
      project.projectType,
      stageMap.get(project.stageId) ?? project.stageId,
      project.progress,
      project.startDate ?? '',
      project.dueDate ?? '',
      owners,
      project.folders.length,
      project.notes,
    ]
  })
  return buildCsvRows([header, ...rows])
}

/** 将已完成待办清单序列化为 RFC-4180 CSV（不含 BOM） */
export function serializeCompletedTodosCsv(todos: HubTodo[], projects: HubProject[]): string {
  const projectMap = new Map(projects.map(project => [project.id, project.name]))
  const priorityLabels: Record<HubTodoPriority, string> = {
    low: '低',
    medium: '中',
    high: '高',
    urgent: '紧急',
  }
  const completedTodos = todos
    .filter(todo => todo.completed)
    .slice()
    .sort((a, b) => (b.completedAt ?? b.updatedAt) - (a.completedAt ?? a.updatedAt))

  const header = ['标题', '类型', '所属项目', '优先级', '截止日期', '完成日期', '标签', '进度(%)']
  const rows = completedTodos.map(todo => [
    todo.title,
    todo.kind === 'task' ? '任务' : '待办',
    todo.projectId ? (projectMap.get(todo.projectId) ?? '') : '',
    priorityLabels[todo.priority],
    todo.dueDate ?? '',
    getTodoCompletedIso(todo) ?? '',
    todo.tags.join(' / '),
    todo.progress,
  ])
  return buildCsvRows([header, ...rows])
}

function assertHubStateVersion(state: HubState): HubState {
  if (state?.version !== version) {
    throw { code: 'UNSUPPORTED_VERSION' }
  }
  return state
}

async function checkState(promise: Promise<HubState>): Promise<HubState> {
  return assertHubStateVersion(await promise)
}

async function checkNullableState(promise: Promise<HubState | null>): Promise<HubState | null> {
  const reply = await promise
  return reply === null ? null : assertHubStateVersion(reply)
}

function buildCreateProjectPayload(input: HubProjectCreateInput): Record<string, unknown> {
  const { ownerName, participants, members, ...rest } = input
  const resolvedMembers: HubMember[] = members ? [...members] : []
  if (!members) {
    const trimmedOwner = ownerName?.trim()
    if (trimmedOwner) {
      resolvedMembers.push({ id: '', name: trimmedOwner, role: 'owner', note: '' })
    }
    for (const participant of participants ?? []) {
      const trimmed = participant.trim()
      if (trimmed) {
        resolvedMembers.push({ id: '', name: trimmed, role: 'participant', note: '' })
      }
    }
  }
  return {
    ...rest,
    ...(resolvedMembers.length > 0 ? { members: resolvedMembers } : {}),
  }
}

function buildUpdateProjectPayload(input: HubProjectUpdateInput): Record<string, unknown> {
  const { id: _ignoredId, clearStartDate, clearDueDate, ...rest } = input
  const payload: Record<string, unknown> = { ...rest }
  if (clearStartDate) payload.startDate = null
  if (clearDueDate) payload.dueDate = null
  return payload
}

function buildTodoPayload(input: HubTodoInput): Record<string, unknown> {
  const { clearDueDate, clearProjectId, ...rest } = input
  const payload: Record<string, unknown> = { ...rest }
  if (clearDueDate) payload.dueDate = null
  if (clearProjectId) payload.projectId = null
  return payload
}

function buildKnowledgePayload(input: HubKnowledgeInput): Record<string, unknown> {
  const { clearParentId, clearCover, saveVersionLabel, ...rest } = input
  const payload: Record<string, unknown> = { ...rest }
  if (clearParentId) payload.parentId = null
  if (clearCover) payload.cover = null
  if (saveVersionLabel !== undefined) {
    payload.saveVersion = true
    payload.versionLabel = saveVersionLabel
  }
  return payload
}

// ============================================================================
// 31 个 Tauri IPC 命令封装（与 desktop/src-tauri/src/hub_commands.rs 1-to-1 对齐）
// ============================================================================

export function hubStateRead(session: string): Promise<HubState> {
  return checkState(invoke<HubState>('hub_state_read', { version, session }))
}

export function hubProjectCreate(
  session: string,
  input: HubProjectCreateInput,
): Promise<HubState> {
  return checkState(
    invoke<HubState>('hub_project_create', {
      version,
      session,
      input: buildCreateProjectPayload(input),
    }),
  )
}

export function hubProjectUpdate(
  session: string,
  projectId: string,
  input: Omit<HubProjectUpdateInput, 'id'>,
): Promise<HubState>
export function hubProjectUpdate(
  session: string,
  input: HubProjectUpdateInput & { id: string },
): Promise<HubState>
export function hubProjectUpdate(
  session: string,
  projectIdOrInput: string | (HubProjectUpdateInput & { id: string }),
  maybeInput?: Omit<HubProjectUpdateInput, 'id'>,
): Promise<HubState> {
  const projectId =
    typeof projectIdOrInput === 'string' ? projectIdOrInput : projectIdOrInput.id
  const rawInput =
    typeof projectIdOrInput === 'string' ? (maybeInput ?? {}) : projectIdOrInput
  return checkState(
    invoke<HubState>('hub_project_update', {
      version,
      session,
      projectId,
      input: buildUpdateProjectPayload(rawInput),
    }),
  )
}

export function hubProjectDelete(session: string, projectId: string): Promise<HubState> {
  return checkState(invoke<HubState>('hub_project_delete', { version, session, projectId }))
}

export function hubProjectTouch(session: string, projectId: string): Promise<HubState> {
  return checkState(invoke<HubState>('hub_project_touch', { version, session, projectId }))
}

export function hubProjectLinkFolder(
  session: string,
  projectId: string,
  kind?: 'primary' | 'linked',
): Promise<HubState | null> {
  return checkNullableState(
    invoke<HubState | null>('hub_project_link_folder', {
      version,
      session,
      projectId,
      ...(kind ? { kind } : {}),
    }),
  )
}

export function hubPickParentFolder(session: string): Promise<HubParentPick | null> {
  return invoke<HubParentPick | null>('hub_pick_parent_folder', { version, session })
}

export function hubProjectCreateFolder(
  session: string,
  projectId: string,
  parentToken: string,
  folderName: string,
  subfolders: string[] = [],
): Promise<HubState> {
  return checkState(
    invoke<HubState>('hub_project_create_folder', {
      version,
      session,
      projectId,
      parentToken,
      folderName,
      subfolders,
    }),
  )
}

export function hubProjectUnlinkFolder(
  session: string,
  projectId: string,
  folderId: string,
): Promise<HubState> {
  return checkState(
    invoke<HubState>('hub_project_unlink_folder', { version, session, projectId, folderId }),
  )
}

export function hubProjectOpenFolder(
  session: string,
  projectId: string,
  folderId: string,
): Promise<FolderPage> {
  return invoke<FolderPage>('hub_project_open_folder', {
    version,
    session,
    projectId,
    folderId,
  })
}

export function hubTodoUpsert(session: string, input: HubTodoInput): Promise<HubState> {
  return checkState(
    invoke<HubState>('hub_todo_upsert', {
      version,
      session,
      input: buildTodoPayload(input),
    }),
  )
}

export function hubTodoDelete(session: string, todoId: string): Promise<HubState> {
  return checkState(invoke<HubState>('hub_todo_delete', { version, session, todoId }))
}

export function hubNoteUpsert(session: string, input: HubNoteInput): Promise<HubState> {
  return checkState(invoke<HubState>('hub_note_upsert', { version, session, input }))
}

export function hubNoteDelete(session: string, noteId: string): Promise<HubState> {
  return checkState(invoke<HubState>('hub_note_delete', { version, session, noteId }))
}

export function hubNoteToTodo(
  session: string,
  noteId: string,
  projectId?: string | null,
  dueDate?: string | null,
  priority?: HubTodoPriority | null,
): Promise<HubState> {
  return checkState(
    invoke<HubState>('hub_note_to_todo', {
      version,
      session,
      noteId,
      projectId: projectId ?? null,
      ...(dueDate !== undefined ? { dueDate } : {}),
      ...(priority !== undefined ? { priority } : {}),
    }),
  )
}

export function hubKnowledgeUpsert(
  session: string,
  input: HubKnowledgeInput,
): Promise<HubState> {
  return checkState(
    invoke<HubState>('hub_knowledge_upsert', {
      version,
      session,
      input: buildKnowledgePayload(input),
    }),
  )
}

export function hubKnowledgeTrash(
  session: string,
  pageId: string,
  restore = false,
): Promise<HubState> {
  return checkState(
    invoke<HubState>('hub_knowledge_trash', { version, session, pageId, restore }),
  )
}

export function hubKnowledgeDelete(session: string, pageId: string): Promise<HubState> {
  return checkState(invoke<HubState>('hub_knowledge_delete', { version, session, pageId }))
}

export function hubKnowledgeRestoreVersion(
  session: string,
  pageId: string,
  versionId: string,
): Promise<HubState> {
  return checkState(
    invoke<HubState>('hub_knowledge_restore_version', { version, session, pageId, versionId }),
  )
}

export function hubLibraryTypeUpsert(
  session: string,
  input: HubLibraryTypeInput,
): Promise<HubState> {
  return checkState(invoke<HubState>('hub_library_type_upsert', { version, session, input }))
}

export function hubLibraryItemUpsert(
  session: string,
  input: HubLibraryItemInput,
): Promise<HubState> {
  return checkState(invoke<HubState>('hub_library_item_upsert', { version, session, input }))
}

export function hubLibraryItemDelete(session: string, itemId: string): Promise<HubState> {
  return checkState(invoke<HubState>('hub_library_item_delete', { version, session, itemId }))
}

export function hubLibraryAttachFile(
  session: string,
  itemId: string,
  storageMode?: 'reference' | 'managed_copy',
): Promise<HubState | null> {
  return checkNullableState(
    invoke<HubState | null>('hub_library_attach_file', {
      version,
      session,
      itemId,
      ...(storageMode ? { storageMode } : {}),
    }),
  )
}

export function hubSeedSamples(
  session: string,
  _target?: 'knowledge' | 'library',
): Promise<HubState> {
  return checkState(invoke<HubState>('hub_seed_samples', { version, session }))
}

export function hubPrefsSave(session: string, prefs: HubPrefs): Promise<HubState> {
  return checkState(invoke<HubState>('hub_prefs_save', { version, session, prefs }))
}

export function hubBackupCreate(
  session: string,
  label?: string | null,
): Promise<HubBackupRecord> {
  return invoke<HubBackupRecord>('hub_backup_create', {
    version,
    session,
    ...(label !== undefined ? { label } : {}),
  })
}

export function hubBackupRestore(session: string, backupId: string): Promise<HubState> {
  return checkState(invoke<HubState>('hub_backup_restore', { version, session, backupId }))
}

export function hubPackageExport(
  session: string,
  optionsOrPassphrase?: HubPackageExportOptions | string | null,
): Promise<HubPackageExportReply | null> {
  const rawOptions: HubPackageExportOptions =
    typeof optionsOrPassphrase === 'string'
      ? { passphrase: optionsOrPassphrase }
      : (optionsOrPassphrase ?? {})
  const options = {
    includeKnowledgeAttachments: rawOptions.includeKnowledgeAttachments ?? true,
    includeLibraryFiles: rawOptions.includeLibraryFiles ?? true,
    includeKnowledgeHistory: rawOptions.includeKnowledgeHistory ?? false,
    includeProjectFolders: rawOptions.includeProjectFolders ?? false,
    passphrase: rawOptions.passphrase ?? null,
  }
  return invoke<HubPackageExportReply | null>('hub_package_export', {
    version,
    session,
    options,
  })
}

export async function hubPackageImport(
  session: string,
  passphrase?: string | null,
): Promise<HubPackageImportReply | null> {
  const reply = await invoke<HubPackageImportReply | null>('hub_package_import', {
    version,
    session,
    passphrase: passphrase ?? null,
  })
  if (reply === null) return null
  assertHubStateVersion(reply.state)
  return reply
}

export function hubImportLegacyProject(session: string): Promise<HubState | null> {
  return checkNullableState(
    invoke<HubState | null>('hub_import_legacy_project', { version, session }),
  )
}

export function hubExportCsv(
  session: string,
  defaultName: string,
  content: string,
): Promise<HubCsvExportReply | null> {
  return invoke<HubCsvExportReply | null>('hub_export_csv', {
    version,
    session,
    defaultName,
    content,
  })
}

export type HubDirEntry = {
  name: string
  kind: 'folder' | 'file'
  ext: string
  sizeBytes: number | null
  childCount: number | null
  modifiedAt: number | null
  relPath: string[]
}

export type HubFolderEntriesReply = {
  folderId: string
  relPath: string[]
  totalCount: number
  truncated: boolean
  entries: HubDirEntry[]
}

export function hubProjectFolderEntries(
  session: string,
  projectId: string,
  folderId: string,
  relPath: string[] = [],
  showHidden = false,
): Promise<HubFolderEntriesReply> {
  return invoke<HubFolderEntriesReply>('hub_project_folder_entries', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    folderId,
    relPath,
    showHidden,
  })
}

export function hubProjectFolderReveal(
  session: string,
  projectId: string,
  folderId: string,
  relPath: string[],
  action: 'open' | 'reveal' = 'open',
): Promise<void> {
  return invoke<void>('hub_project_folder_reveal', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    folderId,
    relPath,
    action,
  })
}

export type HubArchiveEntry = {
  path: string
  sizeBytes: number
  isDir: boolean
}

export type HubPreviewDocPage = {
  page: number
  text: string
}

export type HubPreviewSheet = {
  name: string
  rows: string[][]
  totalRows: number
  truncated: boolean
}

export type HubFilePreviewReply = {
  folderId: string
  relPath: string[]
  name: string
  ext: string
  sizeBytes: number
  modifiedAt: number | null
  kind: 'image' | 'pdf' | 'audio' | 'video' | 'table' | 'markdown' | 'text' | 'document' | 'cad' | 'archive' | 'unsupported'
  mimeType: string | null
  streamUrl: string | null
  dataUrl: string | null
  dataBase64: string | null
  text: string | null
  language: string | null
  lineCount: number | null
  pageCount: number | null
  pages: HubPreviewDocPage[]
  rows: string[][]
  totalRows: number | null
  sheets?: HubPreviewSheet[]
  defaultSheetIndex?: number
  archiveEntries: HubArchiveEntry[]
  truncated: boolean
  warnings: string[]
  summary: string | null
}

export function hubProjectFilePreview(
  session: string,
  projectId: string,
  folderId: string,
  relPath: string[],
): Promise<HubFilePreviewReply> {
  return invoke<HubFilePreviewReply>('hub_project_file_preview', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    folderId,
    relPath,
  })
}

export type HubFolderTypeCount = {
  category: string
  count: number
}

export type HubFolderSummaryReply = {
  folderId: string
  relPath: string[]
  name: string
  modifiedAt: number | null
  directFolderCount: number
  directFileCount: number
  recursiveFileCount: number
  recursiveTotalBytes: number
  recursiveTruncated: boolean
  recent14dCount: number
  typeCounts: HubFolderTypeCount[]
  entries: HubDirEntry[]
  totalCount: number
  truncated: boolean
}

export function hubProjectFolderSummary(
  session: string,
  projectId: string,
  folderId: string,
  relPath: string[] = [],
  showHidden = false,
): Promise<HubFolderSummaryReply> {
  return invoke<HubFolderSummaryReply>('hub_project_folder_summary', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    folderId,
    relPath,
    showHidden,
  })
}

export function hubProjectCanvasMetaSave(
  session: string,
  projectId: string,
  canvasMeta: HubProjectCanvasMeta,
): Promise<HubState> {
  return invoke<HubState>('hub_project_canvas_meta_save', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    canvasMeta,
  })
}

export function hubProjectFolderCreateItem(
  session: string,
  projectId: string,
  folderId: string,
  parentRelPath: string[],
  kind: 'folder' | 'txt' | 'md' | 'csv',
  name: string,
): Promise<HubDirEntry> {
  return invoke<HubDirEntry>('hub_project_folder_create_item', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    folderId,
    parentRelPath,
    kind,
    name,
  })
}

export function hubProjectItemCopyText(
  session: string,
  projectId: string,
  folderId: string,
  relPath: string[],
  mode: 'name' | 'relativePath' | 'fullPath',
): Promise<string> {
  return invoke<string>('hub_project_item_copy_text', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    folderId,
    relPath,
    mode,
  })
}

export function hubProjectItemMove(
  session: string,
  projectId: string,
  srcFolderId: string,
  srcRelPath: string[],
  dstFolderId: string,
  dstRelPath: string[],
): Promise<void> {
  return invoke<void>('hub_project_item_move', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    srcFolderId,
    srcRelPath,
    dstFolderId,
    dstRelPath,
  })
}

export function hubProjectItemTrash(
  session: string,
  projectId: string,
  folderId: string,
  relPath: string[],
): Promise<void> {
  return invoke<void>('hub_project_item_trash', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    folderId,
    relPath,
  })
}

export function hubProjectFolderSaveTemplate(
  session: string,
  projectId: string,
  folderId: string,
  relPath: string[],
  templateName: string,
): Promise<HubState> {
  return invoke<HubState>('hub_project_folder_save_template', {
    version: HUB_PROTOCOL_VERSION,
    session,
    projectId,
    folderId,
    relPath,
    templateName,
  })
}
