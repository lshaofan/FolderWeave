import { TodoCalendarReminders } from './TodoCalendarReminders'
import './quickStart.css'
import { hubTransferApply, type TransferConsent } from '../bridge/hubTransfer'
import { flushSync } from 'react-dom'
import { useCallback, useEffect, useEffectEvent, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  Folder,
  FolderOpen,
  FileText,
  Archive,
  ContactRound,
  ArrowUpCircle,
  BookOpen,
  CheckSquare,
  FolderKanban,
  Languages,
  LayoutDashboard,
  Moon,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Pin,
  Plus,
  Search,
  Settings,
  Sun,
} from 'lucide-react'
import type { FolderPage } from '../bridge/folder'
import { errorCode } from '../bridge/errors'
import {
  createDefaultHubState,
  hubBackupCreate,
  hubBackupRestore,
  hubExportCsv,
  hubImportLegacyProject,
  hubKnowledgeDelete,
  hubKnowledgeRestoreVersion,
  hubKnowledgeTrash,
  hubKnowledgeUpsert,
  hubLibraryAttachFile,
  hubLibraryTypeUpsert,
  hubNoteDelete,
  hubNoteToTodo,
  hubNoteUpsert,
  hubPackageExport,
  hubPackageImport,
  hubPickParentFolder,
  hubProjectCanvasMetaSave,
  hubProjectCreate,
  hubProjectCreateFolder,
  hubProjectDelete,
  hubProjectRestore,
  hubProjectFilePreview,
  hubProjectFolderEntries,
  hubProjectFolderSaveTemplate,
  hubProjectFolderSummary,
  hubProjectLinkFolder,
  hubProjectOpenFolder,
  hubProjectTouch,
  hubProjectUnlinkFolder,
  hubProjectUpdate,
  hubSeedSamples,
  hubStateRead,
  hubTodoDelete,
  hubTodoUpsert,
  serializeCompletedTodosCsv,
  type HubKnowledgeInput,
  type HubLibraryTypeInput,
  type HubNoteInput,
  type HubPackageExportOptions,
  type HubProject,
  type HubProjectCreateInput,
  type HubProjectUpdateInput,
  type HubState,
  type HubTodo,
  type HubTodoInput,
  type HubWriteGuard,
} from '../bridge/hub'
import type { Host } from '../bridge/host'
import { THEME_IDS, type ThemeChange, type ThemeId, type ThemePreferencesState } from '../bridge/platform'
import {
  autoCheckIntervalMs,
  claimStartupCheck,
  loadSavedAutoCheckInterval,
  loadSavedUpdateSourceMode,
  subscribeUpdateSettings,
  syncUpdateSourceMode,
  UPDATE_SOURCE_STORAGE_KEY,
  updaterCheck,
  type UpdateCheckResult,
} from '../bridge/updater'
import {
  appQuitNow,
  loadClosePromptRemembered,
  saveClosePromptRemembered,
  windowHideToTray,
} from '../bridge/windowControl'
import type { Workspace } from '../bridge/workspace'
import mark from '../mark.svg'
import type { SuiteId } from '../SuiteDrawer'
import { WorkspacePicker } from '../WorkspacePicker'
import { watchSearchChanges } from './useHubSearch'
import { SearchReview } from './SearchNavigation'
import type { SearchHit, SearchJump } from '../bridge/hubSearch'
import { hubInboxEdit, type InboxPlacement } from '../bridge/hubInbox'
import { ContactsView, type ContactTrail, type ContactEntry } from './contacts/ContactsView'
import { HubCommandPalette } from './HubCommandPalette'
import { KnowledgeView } from './KnowledgeView'
import { KnowledgeClose,useKnowledgeClose } from './knowledge/useKnowledgeClose'
import { useWorkspacePreferences } from './useWorkspacePreferences'
import type { ThemePersistence } from '../theme/useThemePreferences'
import { LibraryView } from './LibraryView'
import { standardRejections } from './library/standardsModel'
import { importErrors } from './library/importModel'
import { NoteDrafts } from './NoteDrafts'
import { NotesPage } from './NotesPage'
import { ProjectDelivery } from './delivery/ProjectDelivery'
import type { DeliveryStart } from './delivery/sources'
import { applyDelivery } from '../bridge/hubDelivery'
import { applyProjectTemplate } from '../bridge/hubProjectTemplate'
import { addActivity } from '../bridge/hubActivity'
import { ProjectFamily } from './ProjectFamily'
import { ProjectVersions } from './versions/ProjectVersions'
import { ProjectDetailView } from './ProjectDetailView'
import { ProjectActivity } from './ProjectActivity'
import { AnnualLedger } from './AnnualLedger'
import { Handoff } from './handoff/Handoff'
import { CreateProjectFolderModal, NewProjectPage } from './ProjectModals'
import { Schedule } from './schedule/Schedule'
import { WordTemplate } from './WordTemplate'
import { ProjectTemplate, SavedTemplatePlan, templateConflict } from './ProjectTemplate'
import { ProjectsView } from './ProjectsView'
import { SettingsView, transferRestoreConflict, type SettingsSection } from './SettingsView'
import { useTodoEntry } from './TodoEntry'
import { TodoDetail } from './TodoDetail'
import { TodosView } from './TodosView'
import { RegionDirectory } from './regions/RegionDirectory'
import { WorkbenchView } from './WorkbenchView'
import '../styles/hub.css'

type NavigationSource = 'direct' | 'palette'

export type HubRoute =
  | 'workbench'
  | 'regions'
  | 'projects'
  | 'annualLedger'
  | 'projectDetail'
  | 'projectActivity'
  | 'projectSchedule'
  | 'projectFamily'
  | 'projectWord'
  | 'projectTemplate'
  | 'projectTemplatePlan'
  | 'projectVersions'
  | 'projectDelivery'
  | 'searchReview'
  | 'todos'
  | 'handoff'
  | 'notes'
  | 'knowledge'
  | 'library'
  | 'contacts'
  | 'settings'

export type HubShellProps = {
  onKnowledgeDirty?:(dirty:boolean)=>void
  host: Host
  workspace: Workspace
  language: 'zh' | 'en'
  restoreFocus: boolean
  suspended?: boolean
  themePrefs: ThemePreferencesState
  onThemeChange: ThemeChange
  themePersistence?: ThemePersistence
  onWorkspaceChange: (next: Workspace | null) => void
  onToggleLanguage: () => void
  onExpired: () => void
  launcher?: {
    intro: boolean; busy: boolean; status: React.ReactNode
    folder?: () => void; project?: () => void; sample?: () => void; toggle: () => void
  }
  onOpenFolderPage: (page: FolderPage, project: HubProject) => void
  onOpenLegacySuite: (suite: SuiteId, projectId?: string) => void
  onOpenSpaceFile: () => void
}

const THEME_LABELS: Record<ThemeId, { zh: string; en: string }> = {
  su_bai: { zh: '素白（浅色）', en: 'Su Bai (Light)' },
  mo_ye: { zh: '墨夜（深色）', en: 'Mo Ye (Dark)' },
  zhi_mo: { zh: '纸墨（暖纸）', en: 'Zhi Mo (Paper)' },
  song_qing: { zh: '松青（护眼）', en: 'Song Qing (Pine)' },
}

const HUB_REJECTIONS = new Map<string, [string, string]>([
  ...importErrors,
  ...standardRejections,
  ['TRANSFER_RESTORE_CONFLICT', transferRestoreConflict],
  ['SCHEDULE_CONFLICT', ['日期冲突，请先在甘特图调整后继任务。', 'Schedule conflict. Adjust the successor in Gantt first.']],
  ['TEMPLATE_CONFLICT', [...templateConflict]],
  ['DATE_UNAVAILABLE', ['暂时无法核实本机日期。', 'The local date is unavailable.']],
  ['INVALID_PREVIEW', ['排期预览已失效，请重新预览。', 'Schedule preview expired. Preview again.']],
  ['DEPENDENCY_IN_USE', ['任务仍有关联，请先在甘特图解除依赖。', 'Remove linked dependencies in Gantt first.']],
  ['PROJECT_CYCLE', ['父子项目不能形成循环。', 'This would create a project cycle.']],
  ['PROJECT_ALREADY_LINKED', ['项目已有上级，请先拆出。', 'Detach this project from its parent first.']],
  ['DUPLICATE_REFERENCE', ['这个版本已共享给该子项目。', 'This version is already shared with the subproject.']],
  ['PROJECT_RESTORE_CONFLICT', ['项目或目录关联发生冲突，请刷新工作台并核对后重试。', 'Project or folder link conflict. Refresh the workspace and review the links before retrying.']],
  ['TRANSFER_TRASH_HELD', ['请先从文件操作记录的回收站恢复原件。', 'Restore originals from Trash in File history first.']],
  ['TRANSFER_PENDING', ['文件操作未完成，请从文件操作记录核对后继续。', 'A file operation is pending. Review file history to continue.']],
  ['INBOX_LIMIT', ['收集箱容量已满。', 'Inbox capacity reached.']],
  ['DUPLICATE_SOURCE', ['来源已在收集箱中。', 'Source already collected.']],
  ['WATCH_LIMIT', ['目录已监听或已达 8 个目录上限。', 'Folder already watched or limit reached.']],
  ['VERSION_CONFLICT', ['版本组冲突或定稿已变化，请刷新后重新选择。', 'Version conflict or final changed. Refresh and choose again.']],
  ['DUPLICATE_CONTACT', ['此单位已存在同名联系人。', 'This organization already has a contact with that name.']],
  ['CONTACT_IN_USE', ['此联系人仍有指派或评审记录，无法删除。', 'Contact is linked to an assignment or review.']],
  ['DUPLICATE_ASSIGNMENT', ['此指派已存在。', 'Assignment already exists.']],
  ['CATALOG_LIMIT', ['目录超过可读取上限。', 'Folder exceeds the reading limit.']],
  ['TASK_LIMIT', ['目录读取繁忙，请稍后重试。', 'Folder busy. Try again shortly.']],
  ['CANCELLED', ['核验已取消，请重试。', 'Verification cancelled. Try again.']],
  ['KNOWLEDGE_LIMIT', ['知识页或附件超出容量限制，请缩小后重试。', 'Page or attachment too large. Reduce its size and retry.']],
  ['CANVAS_LIMIT', ['画布内容超过大小限制，请缩小后再试。', 'Canvas item is too large.']],
  ['READ_ONLY', ['当前处于完全只读模式，无法修改数据。', 'Read-only mode prevents changes.']],
  ['ROOTS_REVOKED', ['目录授权已撤销，请核实关联后重试。', 'Folder access revoked. Check the link and retry.']],
  ['ACCESS_DENIED', ['访问权限已失效，请重新授权。', 'Access denied. Grant access again.']],
  ['VOLUME_OFFLINE', ['存储卷已离线，请连接后重试。', 'Volume offline. Reconnect it and try again.']],
  ['NOT_FOUND', ['目标已失联，请重新选择。', 'Target not found. Select it again.']],
  ['AMBIGUOUS', ['有多个可能的目标，请重新选择。', 'Multiple matches. Select the target again.']],
  ['IDENTITY_CHANGED', ['目录身份已变化，请重新选择。', 'Folder identity changed. Select it again.']],
  ['UNBOUND', ['尚未绑定目录身份，请重新选择原目录。', 'Select the original folder to confirm its identity.']],
  ['SOURCE_CHANGED', ['来源已变化，请重新打开预览。', 'Source changed. Reopen the preview.']],
  ['INVALID_INPUT', ['输入有误，请检查后重试。', 'Check your input and try again.']],
  ['NEWER_FORMAT', ['数据版本较新，请使用兼容版本打开。', 'Open this data with a compatible version.']],
  ['UNSUPPORTED_VERSION', ['数据版本不兼容，请使用兼容版本打开。', 'Open this data with a compatible version.']],
])

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  const tag = target.tagName
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable
}

export function HubShell(props: HubShellProps) {
  const { session, activeId, mode } = props.workspace
  // 空间、授权和会话切换均销毁旧视图，隔离草稿、浮层、锁及异步回执。
  return <WorkspaceHub key={JSON.stringify([session, activeId, mode])} {...props} />
}

function WorkspaceHub({
  onKnowledgeDirty,
  host,
  workspace,
  language,
  restoreFocus,
  suspended = false,
  themePrefs,
  onThemeChange,
  themePersistence,
  onWorkspaceChange,
  onToggleLanguage,
  onExpired,
  launcher,
  onOpenFolderPage,
  onOpenLegacySuite,
  onOpenSpaceFile,
}: HubShellProps) {
  const zh = language === 'zh'
  const session = workspace.session
  const [readAttempt, setReadAttempt] = useState(0)
  const [loadFailed, setLoadFailed] = useState(false)
  const [loading, setLoading] = useState(true)
  const readOnly = workspace.mode === 'readOnly' || loading || loadFailed
  const [issue, setIssue] = useState<'stale' | 'staleFolder' | 'conflict' | 'uncertain' | null>(null)
  const retryDecision = useRef<((retry: boolean) => void) | null>(null)
  const saving = useRef(false)

  const active = useRef(true)
  useLayoutEffect(() => {
    active.current = true
    return () => {
      active.current = false
      retryDecision.current?.(false)
    }
  }, [])
  const [state, replaceState] = useState<HubState>(() => createDefaultHubState(workspace.activeId))
  const rootsEpoch = useRef(0)
  const epoch = rootsEpoch.current
  const mainFrame = useRef<HTMLElement>(null)
  const restoreAfterRefresh = useRef(false)
  const setState = useCallback((next: HubState | ((prev: HubState) => HubState), requestEpoch = epoch) => {
    if (requestEpoch !== rootsEpoch.current) return
    replaceState(prev => {
      if (requestEpoch !== rootsEpoch.current) return prev
      const value = typeof next === 'function' ? next(prev) : next
      return value.spaceId === prev.spaceId && value.revision >= prev.revision ? value : prev
    })
  }, [epoch])
  const [mutating, setBusy] = useState(false)
  const [rootsRefresh, setRootsRefresh] = useState<'pending' | 'failed' | null>(null)
  const busy = mutating || rootsRefresh !== null
  const [toast, setToast] = useState<{ kind: 'info' | 'error'; text: string } | null>(null)

  const showToast = useCallback((text: string, kind: 'info' | 'error' = 'info') => {
    setToast({ text, kind })
  }, [])
  const [hasKnowledgeDraft, setHasKnowledgeDraft] = useState(false)
  const markKnowledgeDirty = useCallback((dirty: boolean) => {
    setHasKnowledgeDraft(dirty)
    onKnowledgeDirty?.(dirty)
  }, [onKnowledgeDirty])
  const { gate: knowledgeGate, beforeClose, beforeLeave } = useKnowledgeClose(
    workspace.mode !== 'readOnly', zh, showToast, markKnowledgeDirty,
  )

  const [route, changeRoute] = useState<HubRoute>('workbench')
  const [quickTodoDraft, setQuickTodoDraft] = useState<{ title: string; projectId: string; tab: 'today' | 'week' | 'all' }>({ title: '', projectId: '', tab: 'today' })
  const [quickTodoSaving, setQuickTodoSaving] = useState(false)
  const [regionOrigin, setRegionOrigin] = useState<'contacts'|'projects'>('projects')
  const [familyOrigin, setFamilyOrigin] = useState<'projects'|'projectDetail'>('projects')
  const [delivery, setDelivery] = useState<DeliveryStart>()
  useLayoutEffect(() => { if (route !== 'projectDelivery') setDelivery(undefined) }, [route])
  const [jump, setJump] = useState<SearchJump>()
  const readingKnowledge = () => !!mainFrame.current?.querySelector('[data-knowledge-reading], [data-knowledge-clearing]')
  // 命令面板已在执行当前命令前确认离开。确认只适用于该命令，不留给下次导航。
  const setRoute = useCallback((next: HubRoute, enter?: () => void, source?: NavigationSource) => {
    if (readingKnowledge()) return
    const calendar = mainFrame.current?.querySelector('[data-calendar-editor]')
    if (calendar?.getAttribute('aria-busy') === 'true') return
    if (source !== 'palette' && (next !== 'todos' || enter)
      && calendar?.getAttribute('data-search-dirty') === 'true'
      && !window.confirm(zh ? '放弃未保存的日历更改？' : 'Discard unsaved calendar changes?')) return
    if (source !== 'palette' && (next !== 'library' || enter)
      && mainFrame.current?.querySelector('[data-verification-draft="true"]')
      && !window.confirm(zh ? '放弃本次未保存的核验更改？' : 'Discard unsaved verification changes?')) return
    beforeLeave(() => {
      setJump(undefined)
      changeRoute(next)
      enter?.()
    })
  }, [beforeLeave, zh])
  const openResource = (kind: 'library' | 'knowledge', id: string) => {
    setRoute(kind, () => setJump({ hitId: crypto.randomUUID(), id, kind, projectId: null, folderId: null,
      relPath: null, catalogRevision: null, revision: state.revision }))
  }
  const searchJump = jump?.revision === state.revision ? jump : undefined
  useLayoutEffect(() => {
    const clear = () => {
      setJump(undefined)
      changeRoute(prev => prev === 'searchReview' ? 'projectDetail' : prev)
    }
    return watchSearchChanges(clear)
  }, [])
  const [openHistory, setOpenHistory] = useState(false)
  const [inboxJump, setInboxJump] = useState<InboxPlacement>()
  const [inboxEpoch, setInboxEpoch] = useState(0)
  const [inboxRefresh, setInboxRefresh] = useState<'pending' | 'failed' | null>(null)
  const [locateTodoId, setLocateTodoId] = useState<string>()
  const [activeProjectId, setActiveProjectId] = useState<string | null>(null)
  const contactTrail = useRef<ContactTrail | undefined>(undefined)
  const [fromBook, setFromBook] = useState<string>()
  const [restoredBook, restoreBook] = useState<ContactTrail>()
  const rememberBook = useCallback((value: ContactTrail) => { contactTrail.current = value }, [])
  const returnBook = () => setRoute('contacts', () => {
    setContactEntry(undefined)
    restoreBook(contactTrail.current)
    setFromBook(undefined)
  })
  useLayoutEffect(() => {
    if (route !== 'contacts') restoreBook(undefined)
    if (route !== 'projectDetail' && route !== 'searchReview') setFromBook(undefined)
  }, [route])
  const [contactEntry, setContactEntry] = useState<ContactEntry>()
  const [projectsFilter, setProjectsFilter] = useState<string | undefined>(undefined)
  const [todosInitialMode, setTodosInitialMode] = useState<'list' | 'calendar'>('list')
  const [settingsSection, setSettingsSection] = useState<SettingsSection>('projectTypes')

  const [showStart, setShowStart] = useState(false)
  const startButton = useRef<HTMLButtonElement>(null)
  const firstAction = useRef<HTMLButtonElement>(null)
  const showActions = showStart || (route === 'workbench' && launcher?.intro && !state.projects.length)
  useLayoutEffect(() => {
    if (showStart && !suspended) firstAction.current?.focus()
  }, [showStart, suspended])
  const closeActions = () => {
    setShowStart(false)
    startButton.current?.focus()
  }
  const [newProjectSource, setNewProjectSource] = useState<NavigationSource>()
  const [draftTemplate, setDraftTemplate] = useState<string>()
  useLayoutEffect(() => { setShowStart(false) }, [route, newProjectSource])
  const newProjectOpen = !!newProjectSource && !draftTemplate
  const [templateEntry, setTemplateEntry] = useState<{ origin: HubRoute; id: string }>()
  const visibleTemplate = useRef<typeof templateEntry>(undefined)
  useLayoutEffect(() => {
    visibleTemplate.current = route === 'projectTemplate' && !suspended ? templateEntry : undefined
    return () => { visibleTemplate.current = undefined }
  }, [route, suspended, templateEntry])
  const openTemplate = (source?: NavigationSource) => setRoute('projectTemplate', () => {
    const origin = route === 'projectTemplate' ? templateEntry?.origin ?? 'projects' : route
    const id = crypto.randomUUID()
    setTemplateEntry({ origin, id })
    if (newProjectSource) setDraftTemplate(id)
  }, source)
  const [createFolderProjectId, setCreateFolderProjectId] = useState<string | null>(null)
  const [canvasQuery, setCanvasQuery] = useState<{ value: string }>()
  const [paletteOpen, setPaletteOpen] = useState(false)
  const [themeMenuOpen, setThemeMenuOpen] = useState(false)

  const [availableUpdate, setAvailableUpdate] = useState<UpdateCheckResult | null>(null)
  const [updaterSettingsTick, setUpdaterSettingsTick] = useState(0)
  const notifiedVersionRef = useRef<string | null>(null)

  const [closePromptOpen, setClosePromptOpen] = useState(false)
  const [closePromptChoice, setClosePromptChoice] = useState<'hide' | 'quit'>('hide')
  const [closePromptRemember, setClosePromptRemember] = useState(true)
  const closeBehaviorRef = useRef<'hide' | 'quit'>('hide')
  closeBehaviorRef.current = state.prefs.closeBehavior === 'quit' ? 'quit' : 'hide'


  useEffect(() => {
    if (!toast) return
    const timer = window.setTimeout(() => setToast(null), 4200)
    return () => window.clearTimeout(timer)
  }, [toast])

  const handleError = useCallback(
    (err: unknown, fallbackZh: string, fallbackEn: string) => {
      if (!active.current) return
      const code = errorCode(err)
      if (code === 'STALE_SESSION') {
        onExpired()
        return
      }
      const reason = typeof code === 'string' && HUB_REJECTIONS.get(code)
      if (reason) {
        showToast(reason[zh ? 0 : 1], 'error')
        return
      }
      showToast(zh ? fallbackZh : fallbackEn, 'error')
    },
    [onExpired, showToast, zh],
  )

  // 根授权变更只撤下目录数据和读取票据。保留当前路由、用户输入和未决重试。
  useLayoutEffect(() => {
    const changed = () => {
      rootsEpoch.current++
      setFamilyRefreshing(false)
      restoreAfterRefresh.current ||= !!mainFrame.current?.contains(document.activeElement)
      flushSync(() => {
        replaceState(previous => ({ ...previous, projects: previous.projects.map(project => ({
          ...project, folders: [],
        })) }))
        setToast(null)
        setLocateTodoId(undefined)
        setJump(undefined)
        setPaletteOpen(false)
        setInboxRefresh(null)
        setRootsRefresh('pending')
        setReadAttempt(count => count + 1)
      })
    }
    window.addEventListener('folderweave-hub-roots-changed', changed)
    return () => window.removeEventListener('folderweave-hub-roots-changed', changed)
  }, [])

  useLayoutEffect(() => {
    if (!loading && rootsRefresh !== 'pending' && restoreAfterRefresh.current) {
      if (document.activeElement === document.body && !suspended) {
        const target = loadFailed || rootsRefresh === 'failed' ? mainFrame.current?.querySelector('button') : mainFrame.current
        target?.focus({ preventScroll: true })
      }
      restoreAfterRefresh.current = false
    }
  }, [loading, suspended, loadFailed, rootsRefresh])

  useEffect(() => {
    let subscribed = true
    const background = rootsRefresh === 'pending' && !loading && !loadFailed
    if (!background) {
      setLoading(true)
      setLoadFailed(false)
    }
    void hubStateRead(session, workspace.activeId)
      .then((loaded) => {
        if (!subscribed || epoch !== rootsEpoch.current) return
        setState(loaded)
        setRootsRefresh(null)
      })
      .catch((err) => {
        if (!subscribed || epoch !== rootsEpoch.current) return
        setRootsRefresh(background ? 'failed' : null)
        if (!background) setLoadFailed(true)
        if (active.current && errorCode(err) === 'STALE_SESSION') onExpired()
      })
      .finally(() => {
        if (subscribed && epoch === rootsEpoch.current) setLoading(false)
      })
    return () => {
      subscribed = false
    }
  }, [session, workspace.activeId, onExpired, readAttempt, setState])

  const runMutation = useCallback(
    async <T,>(op: () => Promise<T>, fallbackZh = '操作失败，请重试', fallbackEn = 'Operation failed'): Promise<T | undefined> => {
      setBusy(true)
      try {
        const result = await op()
        return active.current && epoch === rootsEpoch.current ? result : undefined
      } catch (err) {
        handleError(err, fallbackZh, fallbackEn)
        return undefined
      } finally {
        setBusy(false)
      }
    },
    [handleError, epoch],
  )

  const [canvasPage, setCanvasPage] = useState<string>()
  const canvasTrigger = useRef<HTMLElement | null>(null)
  useLayoutEffect(()=>{setCanvasPage(undefined)},[route,activeProjectId])
  const activeProject = useMemo(
    () => (activeProjectId ? state.projects.find((p) => p.id === activeProjectId) ?? null : null),
    [activeProjectId, state.projects],
  )

  useEffect(() => {
    if (!loading && !loadFailed && (route === 'projectDetail' || route === 'projectActivity' || route === 'projectTemplatePlan' || route === 'projectSchedule' || route === 'projectFamily' || route === 'projectVersions' || route === 'projectDelivery') && !activeProject) {
      setActiveProjectId(null)
      setRoute(state.removedProjects?.some(p => p.id === activeProjectId) ? 'projects' : 'workbench')
    }
  }, [loading, loadFailed, route, activeProject, state.removedProjects, activeProjectId])

  const recentProjects = useMemo(() => {
    return [...state.projects]
      .sort((a, b) => {
        if (a.pinned !== b.pinned) return a.pinned ? -1 : 1
        return b.lastOpenedAt - a.lastOpenedAt
      })
      .slice(0, 8)
  }, [state.projects])

  const stageColorMap = useMemo(() => {
    const map = new Map<string, string>()
    for (const s of state.prefs.stages) map.set(s.id, s.color)
    return map
  }, [state.prefs.stages])

  const openTodosCount = useMemo(
    () => state.todos.filter((t) => !t.completed).length,
    [state.todos],
  )

  const isDark = useMemo(() => {
    if (themePrefs.followSystem && typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
      return window.matchMedia('(prefers-color-scheme: dark)').matches
    }
    return themePrefs.activeTheme === 'mo_ye'
  }, [themePrefs.activeTheme, themePrefs.followSystem])

  const reportInboxRefreshError = useEffectEvent((error: unknown) => {
    handleError(error, '收集箱有变动，请刷新', 'Inbox changed. Refresh to continue.')
  })
  // 监听跟随空间和根授权代次，语言切换只影响反馈文案。
  useLayoutEffect(() => {
    let ticket = 0
    const changed = () => {
      const current = ++ticket
      flushSync(() => {
        setInboxEpoch(i => i + 1)
        setInboxRefresh('pending')
      })
      void hubStateRead(session, workspace.activeId).then(next => {
        if (current === ticket && active.current && epoch === rootsEpoch.current) {
          setState(next)
          setInboxRefresh(null)
        }
      }).catch(err => {
        if (current === ticket && active.current && epoch === rootsEpoch.current) {
          setInboxRefresh('failed')
          reportInboxRefreshError(err)
        }
      })
    }
    window.addEventListener('folderweave-hub-inbox-changed', changed)
    return () => { ticket++; window.removeEventListener('folderweave-hub-inbox-changed', changed) }
  }, [epoch, session, workspace.activeId, setState])
  // 共享关系变化不重挂其他表单。先撤下原件身份与预览，再按当前空间重读关系。
  const [familyRefreshing, setFamilyRefreshing] = useState(false)
  useLayoutEffect(() => {
    let ticket = 0
    const changed = () => {
      const current = ++ticket
      flushSync(() => setFamilyRefreshing(true))
      void hubStateRead(session, workspace.activeId).then(next => {
        if (ticket === current && active.current && epoch === rootsEpoch.current) setState(next)
      }).catch(() => {
        if (ticket === current && active.current && epoch === rootsEpoch.current) setIssue('stale')
      }).finally(() => {
        if (ticket === current && active.current) setFamilyRefreshing(false)
      })
    }
    window.addEventListener('folderweave-hub-public-changed', changed)
    return () => { ticket++; window.removeEventListener('folderweave-hub-public-changed', changed) }
  }, [session, workspace.activeId, epoch, setState])
  const prefsUnverified = !!issue || !!rootsRefresh || !!inboxRefresh || familyRefreshing
  const preferences = useWorkspacePreferences({
    session, state, verified: !readOnly && !prefsUnverified && !suspended, epoch, rootsEpoch, saving,
    publish: setState,
    report: error => {
      const code = errorCode(error)
      if (code === 'STALE_REVISION' || code === 'OPERATION_CONFLICT') {
        showToast(zh ? '工作区偏好发生冲突，本次更改未保存。请核对后重新设置。'
          : 'Workspace preferences changed. Review the current settings and try again.', 'error')
      } else if (code === 'PREFERENCES_BUSY') {
        showToast(zh ? '正在保存，请稍后重试。' : 'Save in progress. Try again shortly.', 'error')
      } else handleError(error, '未能确认偏好已保存，请核对当前设置。', 'Preference save could not be confirmed. Review your settings.')
    },
    refreshFailed: error => {
      if (errorCode(error) === 'STALE_SESSION') onExpired()
      else setIssue(prev => prev ?? 'stale')
    },
  })
  const [readOnlySidebar, setReadOnlySidebar] = useState<boolean>()
  const [opening, setOpening] = useState<{ id: string }>()
  const openProject = useCallback(
    (projectId: string, todoId?: string, source?: NavigationSource) => {
      setRoute('projectDetail', () => {
        setLocateTodoId(todoId)
        setActiveProjectId(projectId)
        // 回跳使用待办选中时的修订，避免最近访问写入让正在核验的目标立即过期。
        if (!readOnly && !todoId) {
          // 最近访问也推进空间修订。首次目录读取应使用写入完成后的修订。
          const ticket = { id: projectId }
          setOpening(ticket)
          void hubProjectTouch(session, projectId)
            .then((next) => setState(next))
            .catch(() => { /* best effort touch */ })
            .finally(() => setOpening(prev => prev === ticket ? undefined : prev))
        }
      }, source)
    },
    [readOnly, session, setState, setRoute],
  )

  const handleToggleDark = useCallback(() => {
    const nextDark = !isDark
    onThemeChange({
      followSystem: false,
      activeTheme: nextDark ? 'mo_ye' : 'su_bai',
    })
  }, [isDark, onThemeChange])

  const handleToggleSidebar = () => {
    if (workspace.mode === 'readOnly') {
      setReadOnlySidebar(previous => !(previous ?? state.prefs.sidebarCollapsed))
      return
    }
    void preferences.save(prefs => ({ ...prefs, sidebarCollapsed: !prefs.sidebarCollapsed }))
  }

  const handleExportCsv = useCallback(
    async (defaultName: string, csv: string) => {
      const res = await runMutation(
        () => hubExportCsv(session, defaultName, csv),
        '导出 CSV 失败',
        'CSV export failed',
      )
      if (res) {
        showToast(zh ? `已导出至 ${res.displayPath}` : `Exported to ${res.displayPath}`)
      }
    },
    [runMutation, session, showToast, zh],
  )

  const openSoftwareUpdates = useCallback(() => {
    setSettingsSection('softwareUpdate')
    setRoute('settings')
  }, [])

  // 系统托盘「检查更新」与后台定时自动检查（仅提示，绝不静默下载安装）
  useEffect(() => {
    const onOpenUpdater = () => {
      openSoftwareUpdates()
    }
    const onSettingsChanged = () => {
      setUpdaterSettingsTick((n) => n + 1)
    }
    window.addEventListener('folderweave-open-updater', onOpenUpdater)
    const unsubscribe = subscribeUpdateSettings(onSettingsChanged)
    const syncMode = (event: StorageEvent) => {
      if (event.key === UPDATE_SOURCE_STORAGE_KEY || event.key === null) void syncUpdateSourceMode()
    }
    window.addEventListener('storage', syncMode)
    void syncUpdateSourceMode()
    return () => {
      window.removeEventListener('folderweave-open-updater', onOpenUpdater)
      unsubscribe()
      window.removeEventListener('storage', syncMode)
    }
  }, [openSoftwareUpdates])

  useEffect(() => {
    const hasTauriRuntime = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
    if (!hasTauriRuntime) return
    const mode = loadSavedUpdateSourceMode()
    const interval = loadSavedAutoCheckInterval()
    if (mode === 'offline' || interval === 'off') {
      if (mode === 'offline') setAvailableUpdate(null)
      return
    }
    let cancelled = false
    const runSilentCheck = async () => {
      try {
        if (cancelled || loadSavedUpdateSourceMode() !== mode || loadSavedAutoCheckInterval() !== interval) return
        const res = await updaterCheck(mode)
        if (cancelled || loadSavedUpdateSourceMode() !== mode) return
        if (res.status === 'update_available' && res.latestVersion) {
          setAvailableUpdate(res)
          if (notifiedVersionRef.current !== res.latestVersion) {
            notifiedVersionRef.current = res.latestVersion
            showToast(
              zh
                ? `发现新版本 v${res.latestVersion}，可在设置 → 软件更新中升级`
                : `Update v${res.latestVersion} available in Settings → Software Updates`,
            )
          }
        } else {
          setAvailableUpdate(null)
        }
      } catch {
        // 定时后台检查失败时静默忽略，不打扰用户工作
      }
    }
    const startupTimer = window.setTimeout(() => {
      if (!cancelled && claimStartupCheck()) void runSilentCheck()
    }, 5000)
    const periodMs = autoCheckIntervalMs(interval)
    const periodicTimer = periodMs ? window.setInterval(() => void runSilentCheck(), periodMs) : null
    return () => {
      cancelled = true
      window.clearTimeout(startupTimer)
      if (periodicTimer !== null) window.clearInterval(periodicTimer)
    }
  }, [updaterSettingsTick, showToast, zh])


  // 主窗口关闭请求：首次关闭弹出询问框并可记住选择，后续直接执行最小化托盘或退出
  useEffect(() => {
    const onWindowCloseRequested = () => void beforeClose(async()=>{
      if (loadClosePromptRemembered()) {
        if (closeBehaviorRef.current === 'quit') {
          await appQuitNow()
        } else {
          await windowHideToTray()
        }
        return
      }
      setClosePromptChoice(closeBehaviorRef.current)
      setClosePromptRemember(true)
      setClosePromptOpen(true)
    })
    window.addEventListener('folderweave-window-close-requested', onWindowCloseRequested)
    return () => window.removeEventListener('folderweave-window-close-requested', onWindowCloseRequested)
  }, [beforeClose])

  const handleConfirmClosePrompt = async () => beforeClose(async () => {
    setClosePromptOpen(false)
    const remembered = readOnly || prefsUnverified
      ? !prefsUnverified && !loading && !loadFailed && closeBehaviorRef.current === closePromptChoice
      : await preferences.save(prefs => prefs.closeBehavior === closePromptChoice ? prefs : { ...prefs, closeBehavior: closePromptChoice })
    if (!active.current) return
    saveClosePromptRemembered(closePromptRemember && remembered)
    if (closePromptChoice === 'quit') {
      await appQuitNow()
    } else {
      await windowHideToTray()
    }
  })

  const detail = useTodoEntry(mainFrame, state.todos,
    suspended || loading || loadFailed || paletteOpen || newProjectOpen || !!createFolderProjectId || closePromptOpen || themeMenuOpen, zh)

  // Global keyboard shortcuts (T01)
  useEffect(() => {
    if (suspended || detail.todo) return
    function onKeyDown(e: KeyboardEvent) {
      const mod = e.metaKey || e.ctrlKey
      if (e.isComposing || e.keyCode === 229 || e.defaultPrevented) return
      // 保存重试可能把焦点移到编辑框外。只要工作区仍有模态操作，就不处理后台命令。
      const navigation = mod && (e.key === ',' || (!e.shiftKey && !e.altKey && /^[1-6]$/.test(e.key)))
      const palette = mod && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k'
      if (!palette && !navigation && (mod || e.altKey || !['c', 't'].includes(e.key.toLowerCase()))) return
      if (newProjectSource || readingKnowledge() || mainFrame.current?.querySelector('[role="dialog"][aria-modal="true"], .hub-transfer')) {
        if (navigation || palette) e.preventDefault()
        return
      }
      if (palette) {
        e.preventDefault()
        setPaletteOpen((v) => !v)
        return
      }
      if (paletteOpen || newProjectSource || createFolderProjectId || isEditableElement(e.target)) return
      if (mod && e.key === ',') {
        e.preventDefault()
        setPaletteOpen(false)
        setRoute('settings')
        return
      }
      if (mod && !e.shiftKey && !e.altKey) {
        if (e.key === '1') { e.preventDefault(); setRoute('workbench'); return }
        if (e.key === '2') { e.preventDefault(); setRoute('projects'); return }
        if (e.key === '3' && state.prefs.sidebarShowTodos) { e.preventDefault(); setRoute('todos'); return }
        if (e.key === '4' && state.prefs.sidebarShowKnowledge) { e.preventDefault(); setRoute('knowledge'); return }
        if (e.key === '6') { e.preventDefault(); setContactEntry(undefined); setRoute('contacts'); return }
        if (e.key === '5' && state.prefs.sidebarShowLibrary) { e.preventDefault(); setRoute('library'); return }
      }
      if (!mod && !e.altKey && !e.ctrlKey && e.key.toLowerCase() === 'c' && !readOnly) {
        e.preventDefault()
        setNewProjectSource('direct')
      } else if (!mod && !e.altKey && !e.ctrlKey && e.key.toLowerCase() === 't' && state.prefs.sidebarShowTodos) {
        e.preventDefault()
        setTodosInitialMode('list')
        setRoute('todos')
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [
    suspended, detail.todo,
    createFolderProjectId,
    newProjectOpen,
    newProjectSource,
    paletteOpen,
    readOnly,
    state.prefs.sidebarShowKnowledge,
    state.prefs.sidebarShowLibrary,
    state.prefs.sidebarShowTodos,
  ])

  const handleCreateProject = useCallback(
    async (input: HubProjectCreateInput) => {
      setBusy(true)
      try {
        const next = await hubProjectCreate(session, input)
        setState(next)
        setNewProjectSource(undefined)
        const created = next.projects[next.projects.length - 1]
        if (created) {
          setRoute('projectDetail', () => setActiveProjectId(created.id), newProjectSource)
        }
        showToast(zh ? `已创建项目「${input.name}」` : `Created project "${input.name}"`)
      } catch (err) {
        handleError(err, '创建项目失败', 'Failed to create project')
        throw err
      } finally {
        setBusy(false)
      }
    },
    [handleError, session, setState, showToast, zh, setRoute, newProjectSource],
  )

  const handleLinkFolder = useCallback(
    async (projectId: string) => {
      const next = await runMutation(() => hubProjectLinkFolder(session, projectId), '关联文件夹失败', 'Failed to link folder')
      if (next) {
        setState(next)
        showToast(zh ? '已关联本地文件夹（零写入原目录）' : 'Linked local folder without modifying originals')
      }
      return !!next
    },
    [runMutation, session, showToast, zh],
  )

  const handleUnlinkFolder = useCallback(
    async (projectId: string, folderId: string) => {
      const next = await runMutation(
        () => hubProjectUnlinkFolder(session, projectId, folderId),
        '解除关联失败',
        'Failed to unlink folder',
      )
      if (next) {
        setState(next)
        showToast(zh ? '已解除文件夹关联（本地原件未删除）' : 'Unlinked folder (originals untouched)')
      }
    },
    [runMutation, session, showToast, zh],
  )

  const handleOpenFolderBrowser = useCallback(
    async (projectId: string, folderId: string) => {
      const project = state.projects.find((p) => p.id === projectId)
      if (!project) return
      const page = await runMutation(
        () => hubProjectOpenFolder(session, projectId, folderId),
        '无法打开关联目录，请检查磁盘是否在线',
        'Could not open linked folder',
      )
      if (page) {
        onOpenFolderPage(page, project)
      }
    },
    [onOpenFolderPage, runMutation, session, state.projects],
  )

  const reloadHub = () => beforeLeave(() => {
    retryDecision.current?.(false)
    setIssue(null)
    setInboxRefresh(null)
    if (route === 'annualLedger' || route === 'handoff') {
      setRootsRefresh('pending')
    } else setLoading(true)
    setReadAttempt(n => n + 1)
  })

  const runGuarded = useCallback(async (
    expectedRevision: number,
    send: (guard: HubWriteGuard) => Promise<HubState>,
    onRejected?: (code: string) => void,
  ): Promise<boolean> => {
    if (readOnly || issue || rootsRefresh || !active.current || epoch !== rootsEpoch.current) return false
    if (saving.current) {
      showToast(zh ? '正在保存，请稍后重试。' : 'Save in progress. Try again shortly.', 'error')
      return false
    }
    const guard = { spaceId: workspace.activeId, expectedRevision, operationId: crypto.randomUUID() }
    saving.current = true
    setBusy(true)
    try {
      // 未收到确定回执时，只有用户明确重试才用同一请求重发。
      while (active.current) {
        const requestEpoch = rootsEpoch.current
        try {
          const next = await send(guard)
          if (!active.current || requestEpoch !== rootsEpoch.current) return false
          setState(next, requestEpoch)
          return true
        } catch (err) {
          if (!active.current || requestEpoch !== rootsEpoch.current) return false
          const code = errorCode(err)
          if (code === 'STALE_REVISION' || code === 'OPERATION_CONFLICT') {
            if (code === 'STALE_REVISION' && epoch === requestEpoch) onRejected?.(code)
            setIssue(code === 'STALE_REVISION' ? 'stale' : 'conflict')
            return false
          }
          if (code === 'STALE_SESSION' || (typeof code === 'string' && HUB_REJECTIONS.has(code))) {
            if (epoch === requestEpoch) onRejected?.(code)
            handleError(err, '保存失败，请检查内容并重新选择。', 'Save failed. Check the details and select again.')
            return false
          }
          setIssue('uncertain')
          const retry = await new Promise<boolean>(resolve => { retryDecision.current = resolve })
          retryDecision.current = null
          if (!retry) return false
          setIssue(null)
        }
      }
      return false
    } finally {
      saving.current = false
      setBusy(false)
    }
  }, [handleError, issue, rootsRefresh, readOnly, setState, showToast, workspace.activeId, zh])

  const scheduleAccess = {
    session, zh, readOnly, busy, epoch, blocked: !!issue || !!rootsRefresh,
    save: runGuarded, onExpired, onStale: () => setIssue(prev => prev ?? 'stale'),
  }
  const [lastRemoved, setLastRemoved] = useState<string | null>(null)
  const handleUpdateProject = (projectId: string, patch: HubProjectUpdateInput, revision = state.revision) =>
    runGuarded(revision, guard => hubProjectUpdate(session, projectId, patch, guard))

  const handleDeleteProject = async (projectId: string, revision = state.revision) => {
    let code = ''
    const ok = await runGuarded(revision, guard => hubProjectDelete(session, projectId, guard), reason => { code = reason })
    if (ok) {
      setLastRemoved(projectId)
      return
    }
    if (code === 'TRANSFER_PENDING' || code === 'TRANSFER_TRASH_HELD') {
      const step = code === 'TRANSFER_PENDING'
        ? (zh ? '文件操作尚未完成。请打开项目画布的「文件操作记录」，选择「预演继续」并确认完成。'
          : 'A file operation is pending. Open File history on the project canvas, select Preview resume and confirm.')
        : (zh ? '回收站中仍有原件。请打开项目画布的「文件操作记录」→「回收站」，选择「预演恢复」并确认。'
          : 'Files remain in Trash. Open File history on the project canvas, choose Trash, then Preview restore and confirm.')
      return step + (zh ? '若已解除关联，请先在原项目重新授权原目录。处理完成后再移除项目。'
        : 'If unlinked, first reauthorize the original folder in its original project. Then retry removal.')
    }
    return zh ? '未移除项目，请核对工作台状态后重试。' : 'Could not remove project. Review the workspace and try again.'
  }

  const handleRestoreProject = async (projectId: string) => {
    if (!await runGuarded(state.revision, guard => hubProjectRestore(session, projectId, guard))) return false
    setLastRemoved(id => id === projectId ? null : id)
    showToast(zh ? '已恢复项目和关联记录' : 'Project and links restored')
    return true
  }

  const applyTransfer = async (previewId: string, expectedRevision: number, consent?: TransferConsent) => {
    if (workspace.mode !== 'manage' || readOnly || issue || saving.current || rootsRefresh ||
        !active.current || epoch !== rootsEpoch.current || expectedRevision !== state.revision) throw { code: 'STALE_REVISION' }
    saving.current = true
    setBusy(true)
    try {
      const next = await hubTransferApply(session, previewId, {
        spaceId: workspace.activeId, expectedRevision, operationId: crypto.randomUUID(),
      }, consent)
      // 宿主会先通知所有窗口撤下旧根。已收到通知时由新一轮读取发布状态。
      if (active.current && epoch === rootsEpoch.current) setState(next, epoch)
    } catch (err) {
      if (active.current && errorCode(err) === 'STALE_SESSION') onExpired()
      throw err
    } finally {
      saving.current = false
      if (active.current) setBusy(false)
    }
  }

  const knowledgePending=useRef(false)
  const canLeaveKnowledge=issue==='uncertain' && knowledgePending.current && !!retryDecision.current
  const abandonKnowledgeRetry=()=>{
    if(canLeaveKnowledge){
      retryDecision.current?.(false)
      setIssue(null)
    }
  }
  const openHit = (hit: SearchHit, reference: boolean) => {
    if (readingKnowledge()) return
    if (!active.current || epoch !== rootsEpoch.current || rootsRefresh || readingKnowledge()) return
    const { hitId, id, kind, projectId, folderId, relPath, catalogRevision } = hit
    const revision = state.revision
    setPaletteOpen(false)
    if (reference) {
      if ((kind !== 'file' && kind !== 'folder') || !folderId || !projectId || !catalogRevision || !relPath?.length || readOnly) return
      const input = { spaceId: state.spaceId, projectId, folderId, kind, stableId: id, catalogRevision } as const
      void runGuarded(revision, guard => hubInboxEdit(session, { op: 'source', selections: [input] }, guard))
        .then(ok => { if (ok && active.current && epoch === rootsEpoch.current) {
          setInboxEpoch(n => n + 1)
          showToast(zh ? '已引用到收集箱' : 'Added to inbox')
        } })
      return
    }
    abandonKnowledgeRetry()
    if (projectId) setActiveProjectId(projectId)
    setLocateTodoId(undefined)
    setInboxJump(undefined)
    if (kind === 'contact') setContactEntry(undefined)
    if (kind === 'todo') setTodosInitialMode('list')
    const routes: Partial<Record<SearchHit['kind'], HubRoute>> = {
      todo: 'todos', knowledge: 'knowledge', library: 'library', note: 'notes', contact: 'contacts',
      version: 'projectVersions', review: 'searchReview', delivery: 'projectDelivery',
    }
    setDelivery(undefined)
    changeRoute(routes[kind] ?? 'projectDetail')
    setJump({ hitId, id, kind, projectId, folderId, relPath, catalogRevision, revision })
  }

  const handleUpsertTodo = useCallback(
    (input: HubTodoInput, revision = state.revision, onRejected?: (code: string) => void) =>
      runGuarded(revision, guard => hubTodoUpsert(session, input, guard), onRejected),
    [runGuarded, session, state.revision],
  )

  const handleDeleteTodo = useCallback(
    async (todoId: string, onRejected?: (code: string) => void) => {
      await runGuarded(state.revision, guard => hubTodoDelete(session, todoId, guard), onRejected)
    },
    [runGuarded, session, state.revision],
  )

  const handleQuickAddTodo = useCallback(
    async (title: string, projectId: string | null, dueDate: string | null) => {
      return handleUpsertTodo({ title, projectId, dueDate })
    },
    [handleUpsertTodo],
  )

  const handleToggleTodo = useCallback(
    async (todo: HubTodo) => {
      await handleUpsertTodo({ id: todo.id, completed: !todo.completed })
    },
    [handleUpsertTodo],
  )

  const handleUpsertNote = useCallback(
    async (input: HubNoteInput, revision = state.revision, onCreated?: (noteId: string) => void) => {
      let savedRevision: number | undefined
      let createdId: string | undefined
      const prevIds = !input.id ? new Set(state.notes.map(n => n.id)) : null
      const ok = await runGuarded(revision, async guard => {
        const next = await hubNoteUpsert(session, input, guard)
        // 幂等重试可返回更新的工作台。转换前仍须核实原便签及正文。
        if (!input.id || next.notes.some(n => n.id === input.id && (input.content === undefined || n.content === input.content))) {
          savedRevision = next.revision
        }
        if (prevIds && next.revision <= revision + 1) {
          const added = next.notes.filter(n => !prevIds.has(n.id))
          const exact = added.filter(
            n =>
              (input.content === undefined || n.content === input.content) &&
              (input.color === undefined || n.color === input.color),
          )
          // 仅在未跨多修订且唯一新增一条匹配便笺时自动聚焦；跨修订或并发场景不猜测、不误抢焦点。
          if (added.length === 1 && exact.length === 1) {
            createdId = exact[0]!.id
          }
        }
        return next
      })
      if (ok && savedRevision === undefined) setIssue('stale')
      if (ok && createdId && onCreated) onCreated(createdId)
      return ok ? savedRevision : undefined
    },
    [runGuarded, session, state.revision, state.notes],
  )

  const handleDeleteNote = useCallback(
    async (noteId: string, revision: number) => {
      await runGuarded(revision, guard => hubNoteDelete(session, noteId, guard))
    },
    [runGuarded, session],
  )

  const handleNoteToTodo = useCallback(
    async (noteId: string, revision = state.revision) => {
      if (await runGuarded(revision, guard => hubNoteToTodo(session, noteId, undefined, undefined, undefined, guard))) {
        showToast(zh ? '已转为待办，原便签已保留并打标' : 'Converted to todo; original note kept')
      }
    },
    [runGuarded, state.revision, session, showToast, zh],
  )

  const [knowledgeReset,setKnowledgeReset] = useState(0)
  const handleUpsertKnowledge = async (input: HubKnowledgeInput, revision = state.revision) => {
    let result: HubState | undefined
    const ok = await runGuarded(revision, async guard => {
      knowledgePending.current=true
      const reply = await hubKnowledgeUpsert(session, input, guard)
      result = reply
      return reply
    })
    knowledgePending.current=false
    return ok ? result : undefined
  }
  const handleTrashKnowledge = (id: string, restore: boolean) =>
    runGuarded(state.revision, guard => hubKnowledgeTrash(session, id, restore, guard))
  const handleDeleteKnowledge = (id: string) =>
    runGuarded(state.revision, guard => hubKnowledgeDelete(session, id, guard))
  const handleRestoreKnowledgeVersion = async (id: string, version: string, revision: number) => {
    const ok = await runGuarded(revision, guard => hubKnowledgeRestoreVersion(session, id, version, guard))
    if (ok) showToast(zh ? '已恢复至所选历史版本（当前版已留底）' : 'Version restored. Previous content saved.')
    return ok
  }

  const handleUpsertLibraryType = useCallback(
    async (input: HubLibraryTypeInput) => {
      const next = await runMutation(() => hubLibraryTypeUpsert(session, input), '保存资料类型失败', 'Failed to save type')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleAttachLibraryFile = useCallback(
    async (itemId: string) => {
      const next = await runMutation(() => hubLibraryAttachFile(session, itemId), '关联资料文件失败', 'Failed to attach file')
      if (next) {
        setState(next)
        showToast(zh ? '已关联资料文件' : 'Attached file')
      }
    },
    [runMutation, session, showToast, zh],
  )

  const handleSeedSamples = useCallback(
    async (target: 'knowledge' | 'library') => {
      const next = await runMutation(() => hubSeedSamples(session, target), '加载入门示例失败', 'Failed to load samples')
      if (next) {
        setState(next)
        showToast(zh ? '已加载入门示例，可随时编辑或删除' : 'Loaded starter examples')
      }
    },
    [runMutation, session, showToast, zh],
  )

  const handleCreateBackup = useCallback(async () => {
    setBusy(true)
    try {
      const rec = await hubBackupCreate(session)
      const refreshed = await hubStateRead(session).catch(() => null)
      if (refreshed) setState(refreshed)
      showToast(zh ? `已创建本地备份：${rec.filename}` : `Created backup: ${rec.filename}`)
    } catch (err) {
      handleError(err, '创建本地备份失败', 'Backup failed')
      throw err
    } finally {
      setBusy(false)
    }
  }, [handleError, session, setState, showToast, zh])

  const handleRestoreBackup = useCallback(
    async (backupId: string) => {
      setBusy(true)
      try {
        const next = await hubBackupRestore(session, backupId)
        setState(next)
        showToast(zh ? '已恢复本地备份' : 'Backup restored')
      } catch (err) {
        // 设置页保留完整的恢复指引，避免重复的浮层覆盖确认控件。
        const code = errorCode(err)
        if (code !== 'TRANSFER_RESTORE_CONFLICT' && code !== 'HANDOFF_BASE_MISMATCH' && code !== 'HANDOFF_CHECKSUM') {
          handleError(err, '恢复备份失败', 'Restore failed')
        }
        throw err
      } finally {
        setBusy(false)
      }
    },
    [handleError, session, setState, showToast, zh],
  )

  const handleExportPackage = useCallback(
    async (options: HubPackageExportOptions) => {
      setBusy(true)
      try {
        const res = await hubPackageExport(session, options)
        if (res) {
          showToast(zh ? `已导出数据包：${res.displayPath}` : `Exported package: ${res.displayPath}`)
        }
        return res
      } catch (err) {
        if (active.current && errorCode(err) === 'STALE_SESSION') onExpired()
        throw err
      } finally {
        setBusy(false)
      }
    },
    [onExpired, session, setState, showToast, zh],
  )

  const handleImportPackage = useCallback(
    async (passphrase?: string) => {
      setBusy(true)
      try {
        const res = await hubPackageImport(session, passphrase)
        if (res) {
          setState(res.state)
          showToast(zh ? `数据包导入完成（已自动备份原库 ${res.backupId.slice(0, 8)}）` : 'Package imported')
        }
        return res
      } catch (err) {
        if (active.current && errorCode(err) === 'STALE_SESSION') onExpired()
        throw err
      } finally {
        setBusy(false)
      }
    },
    [onExpired, session, setState, showToast, zh],
  )

  const handleImportLegacyProject = useCallback(async () => {
    setBusy(true)
    try {
      const next = await hubImportLegacyProject(session)
      if (next) {
        setState(next)
        showToast(zh ? '已导入织档历史项目目录' : 'Imported legacy FolderWeave project')
        return true
      }
      return false
    } catch (err) {
      if (active.current && errorCode(err) === 'STALE_SESSION') onExpired()
      throw err
    } finally {
      setBusy(false)
    }
  }, [onExpired, session, setState, showToast, zh])

  const createFolderProject = createFolderProjectId
    ? state.projects.find((p) => p.id === createFolderProjectId) ?? null
    : null

  const collapsed = workspace.mode === 'readOnly' ? readOnlySidebar ?? state.prefs.sidebarCollapsed : preferences.prefs.sidebarCollapsed

  const navItems: {
    id: HubRoute
    group: 'workspace' | 'archive'
    label: string
    icon: typeof LayoutDashboard
    badge?: number
    shortcut: string
    visible: boolean
  }[] = [
    { id: 'workbench', group: 'workspace', label: zh ? '工作台' : 'Workbench', icon: LayoutDashboard, shortcut: '⌘1', visible: true },
    {
      id: 'projects',
      group: 'workspace',
      label: zh ? '项目' : 'Projects',
      icon: FolderKanban,
      badge: state.projects.length,
      shortcut: '⌘2',
      visible: true,
    },
    {
      id: 'todos',
      group: 'workspace',
      label: zh ? '待办' : 'Todos',
      icon: CheckSquare,
      badge: openTodosCount > 0 ? openTodosCount : undefined,
      shortcut: '⌘3',
      visible: state.prefs.sidebarShowTodos,
    },
    {
      id: 'knowledge',
      group: 'archive',
      label: zh ? '知识库' : 'Knowledge',
      icon: BookOpen,
      shortcut: '⌘4',
      visible: state.prefs.sidebarShowKnowledge,
    },
    {
      id: 'library',
      group: 'archive',
      label: zh ? '资料库' : 'Library',
      icon: Archive,
      shortcut: '⌘5',
      visible: state.prefs.sidebarShowLibrary,
    },
    { id: 'contacts', group: 'archive', label: zh ? '通讯录' : 'Contacts', icon: ContactRound, shortcut: '⌘6', visible: true },
  ]
  const workspaceNavItems = navItems.filter((item) => item.visible && item.group === 'workspace')
  const archiveNavItems = navItems.filter((item) => item.visible && item.group === 'archive')

  const renderKnowledge = (canvas?: {pageId:string;close:()=>void}) => (
          <KnowledgeClose.Provider value={knowledgeGate}><KnowledgeView
            canEditExternal={workspace.mode === 'manage'}
            onMigration={() => setRoute('settings', () => setSettingsSection('importExport'))}
            refreshKey={knowledgeReset}
            session={session}
            openReference={(kind,id) => {
              if (kind === 'project') { openProject(id); return }
              if (kind === 'contact') setContactEntry(undefined)
              changeRoute(kind === 'contact' ? 'contacts' : 'library')
              setJump({hitId:crypto.randomUUID(),id,kind,projectId:null,folderId:null,relPath:null,
                catalogRevision:null,revision:state.revision})
            }}
            selection={canvas ? undefined : searchJump}
            canvas={canvas}
            state={state}
            readOnly={readOnly}
            suspended={suspended}
            language={language}
            onUpsertPage={handleUpsertKnowledge}
            onTrashPage={handleTrashKnowledge}
            onDeletePage={handleDeleteKnowledge}
            onRestoreVersion={handleRestoreKnowledgeVersion}
            onSeedSamples={() => handleSeedSamples('knowledge')}
          /></KnowledgeClose.Provider>
  )

  return (
    <div className={`hub-shell ${collapsed ? 'hub-shell-collapsed' : ''}`}>
      <aside inert={!!detail.todo || !!newProjectSource} className="hub-sidebar" aria-label={zh ? '主导航' : 'Primary navigation'}>
        <div className="hub-sidebar-top">
          <div className="hub-brand">
            <img src={mark} width="24" height="24" alt="" />
            {!collapsed && <strong>{zh ? '织档' : 'FolderWeave'}</strong>}
          </div>
          <div className="hub-sidebar-top-actions">
            {!collapsed && (
              <button
                type="button"
                className="hub-icon-btn"
                disabled={readOnly}
                title={zh ? '新建项目 (C)' : 'New project (C)'}
                aria-label={zh ? '新建项目' : 'New project'}
                onClick={() => setNewProjectSource('direct')}
              >
                <Plus size={16} />
              </button>
            )}
            <button
              type="button"
              className="hub-icon-btn"
              title={collapsed ? (zh ? '展开侧边栏' : 'Expand sidebar') : (zh ? '收起侧边栏' : 'Collapse sidebar')}
              aria-label={collapsed ? (zh ? '展开侧边栏' : 'Expand sidebar') : (zh ? '收起侧边栏' : 'Collapse sidebar')}
              disabled={workspace.mode !== 'readOnly' && (readOnly || prefsUnverified || preferences.recovering)}
              onClick={handleToggleSidebar}
            >
              {collapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
            </button>
          </div>
        </div>

        {!collapsed && (
          <div className="hub-sidebar-workspace">
            <WorkspacePicker
              allowManage={host.capabilities.includes('rename')}
              restoreFocus={restoreFocus}
              workspace={workspace}
              language={language}
              onChange={onWorkspaceChange}
              disabled={busy || hasKnowledgeDraft}
              disabledReason={hasKnowledgeDraft ? (zh ? '请先保存知识页或放弃编辑' : 'Save or discard your knowledge page first') : undefined}
            />
          </div>
        )}

        <div className="hub-sidebar-search-wrap">
          {collapsed && (
            <button
              type="button"
              className="hub-nav-item hub-nav-item-icon"
              disabled={readOnly}
              title={zh ? '新建项目 (C)' : 'New project (C)'}
              aria-label={zh ? '新建项目' : 'New project'}
              onClick={() => setNewProjectSource('direct')}
            >
              <Plus size={17} />
            </button>
          )}
          <button
            type="button"
            className={collapsed ? 'hub-nav-item hub-nav-item-icon' : 'hub-search-trigger'}
            title={jump ? (zh ? '返回检索结果 ⌘K' : 'Back to search results ⌘K') : (zh ? '搜索 ⌘K' : 'Search ⌘K')}
            aria-label={jump ? (zh ? '返回检索结果' : 'Back to search results') : (zh ? '搜索 ⌘K' : 'Search ⌘K')}
            onClick={() => { if (!readingKnowledge()) setPaletteOpen(true) }}
          >
            <Search size={15} />
            {!collapsed && (
              <>
                <span>{jump ? (zh ? '返回检索结果' : 'Back to search') : (zh ? '搜索' : 'Search')}</span>
                <kbd>⌘K</kbd>
              </>
            )}
          </button>
        </div>

        {launcher && <button className="hub-btn hub-launch" ref={startButton}
          aria-label={zh ? '开始使用' : 'Get started'} aria-expanded={!!showActions}
          disabled={busy || loading || loadFailed}
          onClick={() => showStart ? closeActions() : setShowStart(true)}>
          <FolderOpen size={16} />{!collapsed && <span>{zh ? '开始使用' : 'Get started'}</span>}
        </button>}
        <nav className="hub-nav-list" aria-label={zh ? '功能页面' : 'Pages'}>
          {[
            { key: 'workspace', title: zh ? '工作区' : 'Workspace', items: workspaceNavItems },
            { key: 'archive', title: zh ? '资料沉淀' : 'Archive', items: archiveNavItems },
          ].map((group, groupIndex) =>
            group.items.length === 0 ? null : (
              <div key={group.key} className={`hub-nav-group ${groupIndex > 0 ? 'hub-nav-group-sep' : ''}`}>
                {!collapsed && <div className="hub-nav-group-label">{group.title}</div>}
                {group.items.map((item) => {
                  const Icon = item.icon
                  const isActive =
                    route === item.id || (item.id === 'todos' && route === 'handoff') || (item.id === 'projects' && (route === 'annualLedger' || route === 'projectWord' || route === 'projectTemplate' || route === 'projectDetail' || route === 'projectActivity' || route === 'projectTemplatePlan' || route === 'projectSchedule' || route === 'projectFamily' || route === 'projectVersions' || route === 'projectDelivery'))
                  return (
                    <button
                      key={item.id}
                      type="button"
                      className={`hub-nav-item ${isActive ? 'hub-nav-item-active' : ''} ${collapsed ? 'hub-nav-item-icon' : ''}`}
                      aria-current={isActive ? 'page' : undefined}
                      aria-label={collapsed ? (item.badge !== undefined ? `${item.label} ${item.badge}` : item.label) : undefined}
                      title={collapsed ? `${item.label} (${item.shortcut})` : undefined}
                      onClick={() => {
                        if (item.id === 'contacts') setContactEntry(undefined)
                        if (item.id === 'projects') setProjectsFilter(undefined)
                        if (item.id === 'todos') setTodosInitialMode('list')
                        setRoute(item.id)
                      }}
                    >
                      <Icon size={16} />
                      {!collapsed && <span className="hub-nav-label">{item.label}</span>}
                      {!collapsed && item.badge !== undefined && (
                        <span className="hub-nav-badge">{item.badge}</span>
                      )}
                    </button>
                  )
                })}
              </div>
            ),
          )}
        </nav>

        {!collapsed && (
          <div className="hub-recent-section">
            <div className="hub-recent-title">{zh ? '最近项目' : 'Recent projects'}</div>
            {recentProjects.length === 0 ? (
              <div className="hub-recent-empty">
                {zh ? '新建项目后将显示在这里' : 'New projects appear here'}
              </div>
            ) : (
              <div className="hub-recent-list">
                {recentProjects.map((project) => {
                  const color = project.color ?? stageColorMap.get(project.stageId) ?? 'var(--accent)'
                  const hasFolder = project.folders.length > 0
                  const selected = (route === 'projectDetail' || route === 'projectActivity' || route === 'projectTemplatePlan' || route === 'projectSchedule' || route === 'projectFamily' || route === 'projectVersions' || route === 'projectDelivery') && activeProjectId === project.id
                  return (
                    <div
                      key={project.id}
                      className={`hub-recent-row ${selected ? 'hub-recent-row-active' : ''}`}
                    >
                      <button
                        type="button"
                        className="hub-recent-btn"
                        title={project.name}
                        aria-label={`${project.name}（${hasFolder ? (zh ? `已绑定 ${project.folders.length} 个目录` : `${project.folders.length} linked folder(s)`) : (zh ? '未绑定目录' : 'Unlinked')}）`}
                        onClick={() => openProject(project.id)}
                      >
                        <span
                          className={`hub-proj-bind-icon ${hasFolder ? 'hub-proj-bind-icon--linked' : ''}`}
                          aria-hidden="true"
                        >
                          {hasFolder ? <Folder size={13} /> : <FileText size={13} />}
                        </span>
                        <span className="hub-recent-name">{project.name}</span>
                        <span className="hub-stage-pip" style={{ backgroundColor: color }} aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        className={`hub-recent-pin ${project.pinned ? 'hub-recent-pin-on' : ''}`}
                        disabled={readOnly || busy || !!issue}
                        title={project.pinned ? (zh ? '取消置顶' : 'Unpin') : (zh ? '置顶项目' : 'Pin project')}
                        aria-label={project.pinned ? (zh ? '取消置顶' : 'Unpin') : (zh ? '置顶项目' : 'Pin project')}
                        onClick={() => void handleUpdateProject(project.id, { pinned: !project.pinned })}
                      >
                        <Pin size={12} />
                      </button>
                    </div>
                  )
                })}
              </div>
            )}
          </div>
        )}

        <div className="hub-sidebar-footer-wrap">
          {availableUpdate?.latestVersion ? (
            <button
              type="button"
              className={`hub-update-pill ${collapsed ? 'hub-update-pill-collapsed' : ''}`}
              title={
                zh
                  ? `发现新版本 v${availableUpdate.latestVersion}，点击前往更新`
                  : `Update v${availableUpdate.latestVersion} available`
              }
              aria-label={
                zh
                  ? `发现新版本 v${availableUpdate.latestVersion}`
                  : `Update v${availableUpdate.latestVersion} available`
              }
              onClick={openSoftwareUpdates}
            >
              <ArrowUpCircle size={14} aria-hidden="true" />
              {!collapsed && <span>{zh ? `发现 v${availableUpdate.latestVersion}` : `Update v${availableUpdate.latestVersion}`}</span>}
            </button>
          ) : (
            !collapsed && (
              <button
                type="button"
                className="hub-version-link"
                title={zh ? '查看软件更新与自动检查设置' : 'Software updates'}
                onClick={openSoftwareUpdates}
              >
                <span>v{host.version}</span>
                <span>{zh ? '检查更新' : 'Updates'}</span>
              </button>
            )
          )}

          <div className="hub-sidebar-footer">
            <button
              type="button"
              className={`hub-footer-btn ${route === 'settings' ? 'hub-footer-btn-active' : ''}`}
              title={zh ? '设置 (⌘,)' : 'Settings (⌘,)'}
              aria-label={zh ? '设置' : 'Settings'}
              onClick={() => setRoute('settings')}
            >
              <Settings size={15} />
              {!collapsed && <span>{zh ? '设置' : 'Settings'}</span>}
            </button>

          {!collapsed && (
            <div className="hub-footer-controls">
              <div className="hub-mode-toggle" role="radiogroup" aria-label={zh ? '浅色 / 深色' : 'Light / Dark'}>
                <button
                  type="button"
                  role="radio"
                  aria-checked={!isDark}
                  title={zh ? '浅色模式' : 'Light mode'}
                  aria-label={zh ? '浅色模式' : 'Light mode'}
                  className={!isDark ? 'active' : ''}
                  onClick={() => onThemeChange({ followSystem: false, activeTheme: 'su_bai' })}
                >
                  <Sun size={13} />
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={isDark}
                  title={zh ? '深色模式' : 'Dark mode'}
                  aria-label={zh ? '深色模式' : 'Dark mode'}
                  className={isDark ? 'active' : ''}
                  onClick={() => onThemeChange({ followSystem: false, activeTheme: 'mo_ye' })}
                >
                  <Moon size={13} />
                </button>
              </div>
              <div className="hub-theme-popover-wrap">
                <button
                  type="button"
                  className="hub-icon-btn"
                  title={zh ? '换一套外观' : 'Switch theme'}
                  aria-label={zh ? '换一套外观' : 'Switch theme'}
                  aria-expanded={themeMenuOpen}
                  onClick={() => setThemeMenuOpen((v) => !v)}
                >
                  <Palette size={14} />
                </button>
                {themeMenuOpen && (
                  <div className="hub-theme-popover" role="menu">
                    <button
                      type="button"
                      role="menuitem"
                      className={themePrefs.followSystem ? 'active' : ''}
                      onClick={() => {
                        onThemeChange({ followSystem: true })
                        setThemeMenuOpen(false)
                      }}
                    >
                      {zh ? '跟随系统' : 'Follow system'}
                    </button>
                    {THEME_IDS.map((tid) => (
                      <button
                        key={tid}
                        type="button"
                        role="menuitem"
                        className={!themePrefs.followSystem && themePrefs.activeTheme === tid ? 'active' : ''}
                        onClick={() => {
                          onThemeChange({ followSystem: false, activeTheme: tid })
                          setThemeMenuOpen(false)
                        }}
                      >
                        {zh ? THEME_LABELS[tid].zh : THEME_LABELS[tid].en}
                      </button>
                    ))}
                    <hr />
                    <button
                      type="button"
                      role="menuitem"
                      onClick={() => {
                        onToggleLanguage()
                        setThemeMenuOpen(false)
                      }}
                    >
                      <Languages size={13} />
                      <span>{zh ? 'Switch to English' : '切换为简体中文'}</span>
                    </button>
                  </div>
                )}
              </div>
            </div>
          )}
          </div>
        </div>
      </aside>

      <section style={newProjectOpen ? {display: 'none'} : undefined} className="hub-main-frame" ref={mainFrame} tabIndex={-1} aria-busy={loading || busy}>
        {fromBook && fromBook === activeProject?.id && <button type="button" className="hub-btn"
          style={{alignSelf:'start'}} onClick={returnBook}>{zh ? '返回通讯录' : 'Back to contacts'}</button>}
      <TodoCalendarReminders key={JSON.stringify([session,state.spaceId])} session={session} spaceId={state.spaceId}
        enabled={host.capabilities.includes('tasks') && !readOnly && !suspended && !loading && !loadFailed} language={language} />
        {toast && !issue && (
          <div className={`hub-toast ${toast.kind === 'error' ? 'hub-toast-error' : ''}`} role={toast.kind === 'error' ? 'alert' : 'status'}>
            {toast.text}
          </div>
        )}

        {rootsRefresh === 'failed' && (
          <div className="hub-save-alert hub-toast-error" role="alert">
            <span>{zh ? '无法核实目录授权，已隐藏目录内容。' : 'Unable to verify access. Folder contents are hidden.'}</span>
            <button className="hub-btn" type="button" onClick={() => {
              setRootsRefresh('pending')
              setReadAttempt(n => n + 1)
            }}>{zh ? '重新加载' : 'Reload'}</button>
          </div>
        )}
        {route === 'settings' && inboxRefresh === 'failed' && !issue && (
          <div className="hub-save-alert hub-toast-error" role="alert">
            <span>{zh ? '暂时无法核实工作区偏好。刷新后可继续修改。' : 'Workspace preferences could not be verified. Refresh to continue editing.'}</span>
            <button type="button" className="hub-btn" onClick={reloadHub}>{zh ? '刷新工作台' : 'Refresh workbench'}</button>
          </div>
        )}
        {issue && (
          <div className="hub-save-alert hub-toast-error" role="alert" data-save-decision={issue === 'uncertain' || undefined}>
            <span>{issue === 'uncertain'
              ? (zh ? '未能确认保存结果。' : 'Save could not be confirmed.')
              : issue === 'staleFolder'
                ? (zh ? '工作台已变化，请刷新工作台后再定位。' : 'Workspace changed. Refresh before locating the target.')
                : issue === 'stale'
                ? (zh ? '其他窗口已修改数据，本次更改未保存。' : 'Another window changed the data. Your edit was not saved.')
                : (zh ? '操作号冲突，本次更改未保存。' : 'Operation ID conflict. Your edit was not saved.')}
            {zh ? '刷新会清除未保存的输入。' : ' Refreshing discards unsaved input.'}</span>
            <div style={{ display: 'flex', gap: 8 }}>
              {issue === 'uncertain' && (
                <button type="button" className="hub-btn" disabled={!!rootsRefresh} onClick={() => retryDecision.current?.(true)}>
                  {zh ? '重试保存' : 'Retry save'}
                </button>
              )}
              {canLeaveKnowledge && (
                <button type="button" className="hub-btn" onClick={abandonKnowledgeRetry}>
                  {zh ? '取消重试' : 'Cancel retry'}
                </button>
              )}
              <button type="button" className="hub-btn" onClick={reloadHub}>
                {zh ? '刷新工作台' : 'Refresh workbench'}
              </button>
            </div>
          </div>
        )}
        {detail.todo && !loading && !loadFailed && (
          <TodoDetail key={detail.todo.id} todo={detail.todo} state={state} session={session}
            disabled={busy || !!issue || readOnly} zh={zh} epoch={epoch} save={handleUpsertTodo}
            onStale={scheduleAccess.onStale} onExpired={onExpired}
            unverified={!!rootsRefresh || (!!issue && issue !== 'uncertain')}
            back={() => detail.leave()} locate={(projectId, todoId) => {
              if (detail.leave(false)) openProject(projectId, todoId)
            }}
            jump={target => {
              if (!detail.leave(false)) return
              setLocateTodoId(undefined)
              setInboxJump(undefined)
              if (target.projectId) setActiveProjectId(target.projectId)
              changeRoute(target.kind === 'note' ? 'notes' : 'projectDetail')
              setJump({ ...target, revision: state.revision, hitId: crypto.randomUUID() })
            }} />
        )}
        <div style={{ display: detail.todo && !loading && !loadFailed ? 'none' : 'contents' }}>
        {loading ? (
          <div className="hub-loading-state" role="status">
            {zh ? '正在载入工作台…' : 'Loading workbench…'}
          </div>
        ) : loadFailed ? (
          <div className="hub-loading-state" role="alert">
            {zh ? '无法读取工作台数据。' : 'Unable to load the workbench.'}
            <button className="hub-btn" type="button" onClick={reloadHub}>{zh ? '重新加载' : 'Reload'}</button>
          </div>
        ) : <NoteDrafts notes={state.notes} revision={state.revision} zh={zh} visible={route==='workbench' || route==='notes'}>
        {launcher && showActions && <nav className="hub-quick-start" aria-label={zh ? '快速开始' : 'Quick start'}
          onKeyDown={event => { if (event.key === 'Escape') closeActions() }}>
          <button ref={firstAction} className="hub-btn hub-btn-primary" disabled={!launcher.folder || busy || launcher.busy}
            onClick={() => { if (!readingKnowledge()) launcher.folder?.() }}>{zh ? '打开文件夹' : 'Open folder'}</button>
          <button className="hub-btn" disabled={readOnly || busy || launcher.busy || !!issue}
            onClick={() => setRoute('workbench', () => setNewProjectSource('direct'))}>{zh ? '新建项目' : 'New project'}</button>
          <button className="hub-btn" disabled={!launcher.project || busy || launcher.busy}
            onClick={() => { if (!readingKnowledge()) launcher.project?.() }}>{zh ? '打开已有项目' : 'Open project'}</button>
          <button className="hub-btn" disabled={!launcher.sample || busy || launcher.busy}
            onClick={launcher.sample}>{zh ? '体验示例' : 'Explore sample'}</button>
          <button className="hub-btn" onClick={() => { launcher.toggle(); closeActions() }}>
            {launcher.intro ? (zh ? '跳过引导' : 'Skip introduction') : (zh ? '恢复引导' : 'Show introduction')}
          </button>
          {launcher.status}
        </nav>}
        {route === 'workbench' ? (
          <WorkbenchView
            session={session} openLibrary={id => openResource('library', id)} stale={() => setIssue(prev => prev ?? 'stale')}
            state={state}
            readOnly={readOnly}
            busy={busy}
            language={language}
            quickTodoDraft={quickTodoDraft}
            quickTodoSaving={quickTodoSaving}
            onQuickTodoDraftChange={setQuickTodoDraft}
            onNewProject={() => setNewProjectSource('direct')}
            onOpenProject={openProject}
            onNavigate={(target, filter) => {
              if (target === 'projects') {
                setProjectsFilter(filter)
                setRoute('projects')
              } else if (target === 'todoCalendar') {
                setTodosInitialMode('calendar')
                setRoute('todos')
              } else if (target === 'todos') {
                setTodosInitialMode('list')
                setRoute('todos')
              } else {
                setRoute('notes')
              }
            }}
            onQuickAddTodo={async (title, projectId, dueDate) => {
              setQuickTodoSaving(true)
              try {
                const ok = await handleQuickAddTodo(title, projectId, dueDate)
                if (ok && active.current) {
                  setQuickTodoDraft(prev =>
                    prev.title.trim() === title && prev.projectId === (projectId ?? '')
                      ? { ...prev, title: '' }
                      : prev,
                  )
                }
                return ok
              } finally {
                if (active.current) setQuickTodoSaving(false)
              }
            }}
            onToggleTodo={handleToggleTodo}
            onUpsertNote={handleUpsertNote}
            onDeleteNote={handleDeleteNote}
            onNoteToTodo={handleNoteToTodo}
          />
        ) : route === 'regions' ? (
          <RegionDirectory state={state} zh={zh} back={() => setRoute(regionOrigin)} openProject={openProject}
            openContact={id => setRoute('contacts', () => {
              setContactEntry(undefined)
              setJump({kind:'contact',hitId:crypto.randomUUID(),id,projectId:null,folderId:null,relPath:null,
                catalogRevision:null,revision:state.revision})
            })} />
        ) : route === 'projectWord' ? (
          <WordTemplate key={JSON.stringify([session,state.spaceId,state.revision,epoch,!!issue,!!rootsRefresh])}
            session={session} state={state} zh={zh} busy={busy} readOnly={readOnly} blocked={!!rootsRefresh || !!issue}
            back={() => setRoute('projects')} expired={onExpired} stale={() => setIssue(prev => prev ?? 'stale')} />
        ) : route === 'annualLedger' ? (
          <AnnualLedger key={JSON.stringify([session, workspace.activeId])}
            session={session} state={state} zh={zh} busy={busy || !!detail.todo} readOnly={readOnly}
            verificationKey={JSON.stringify([epoch, inboxEpoch, state.revision])}
            blocked={!!rootsRefresh || !!inboxRefresh || familyRefreshing || !!issue || suspended}
            refreshFailed={rootsRefresh === 'failed' || inboxRefresh === 'failed'} back={() => setRoute('projects')}
            refresh={reloadHub} expired={onExpired} stale={scheduleAccess.onStale} />
        ) : route === 'projectTemplate' && templateEntry ? (
          <ProjectTemplate key={JSON.stringify([templateEntry.id, session, state.spaceId, state.revision, epoch, suspended])}
            session={session} state={state} zh={zh} busy={busy} readOnly={readOnly} blocked={!!rootsRefresh || !!issue || suspended}
            back={() => setRoute(templateEntry.origin, () => setDraftTemplate(undefined))} expired={onExpired} stale={() => setIssue(previous => previous ?? 'stale')}
            generate={async previewId => {
              const entry = templateEntry
              if (visibleTemplate.current !== entry) return false
              let created: string | undefined
              const ok = await runGuarded(state.revision, async guard => {
                const next = await applyProjectTemplate(session, previewId, guard)
                created = next.relatedProjectId
                return next
              })
              if (ok && created && visibleTemplate.current === entry) {
                setRoute('projectDetail', () => {
                  setDraftTemplate(undefined)
                  setNewProjectSource(undefined)
                  setLocateTodoId(undefined)
                  setActiveProjectId(created!)
                })
                showToast(zh ? '已从模板创建项目' : 'Project created from template')
              }
              return ok
            }} />
        ) : route === 'projectTemplatePlan' && activeProject?.templatePlan ? (
          <SavedTemplatePlan plan={activeProject.templatePlan} zh={zh} back={() => setRoute('projectDetail')} />
        ) : route === 'projects' ? (
          <ProjectsView
            onAnnualLedger={() => setRoute('annualLedger')}
            onProjectTemplate={() => openTemplate()}
            onWordTemplate={() => setRoute('projectWord')}
            onRegions={() => setRoute('regions', () => setRegionOrigin('projects'))}
            schedule={scheduleAccess}
            onFamily={id => {
              setActiveProjectId(id)
              setFamilyOrigin('projects')
              setRoute('projectFamily')
            }}
            lastRemoved={lastRemoved}
            busy={busy}
            onRestoreProject={handleRestoreProject}
            state={state}
            readOnly={readOnly || busy || !!issue}
            suspended={suspended}
            initialFilter={projectsFilter}
            language={language}
            onNewProject={() => setNewProjectSource('direct')}
            onOpenProject={openProject}
            onUpdateProject={handleUpdateProject}
            onDeleteProject={handleDeleteProject}
            onOpenStageSettings={() => {
              setSettingsSection('projectStages')
              setRoute('settings')
            }}
            onExportCsv={handleExportCsv}
          />
        ) : route === 'searchReview' && searchJump && activeProject ? (
          <SearchReview key={searchJump.hitId} target={searchJump} session={session} spaceId={state.spaceId}
            zh={zh} back={() => setRoute('projectDetail')} />
        ) : route === 'projectActivity' && activeProject ? (
          <ProjectActivity key={JSON.stringify([session, state.spaceId, activeProject.id, epoch, suspended])}
            session={session} spaceId={state.spaceId} revision={state.revision} project={activeProject} zh={zh}
            busy={busy || !!detail.todo} blocked={!!rootsRefresh || !!issue || suspended} readOnly={readOnly}
            expired={onExpired} stale={scheduleAccess.onStale} back={() => setRoute('projectDetail')}
            add={input => runGuarded(state.revision, guard => addActivity(session, input, guard))}
            locate={target => {
              if (!active.current || epoch !== rootsEpoch.current || target.revision !== state.revision ||
                target.projectId !== activeProject.id || target.spaceId !== state.spaceId) return
              setRoute('projectDetail', () => setJump({ hitId: crypto.randomUUID(), id: target.stableId,
                kind: 'file', projectId: target.projectId, folderId: target.folderId, relPath: target.relPath,
                revision: target.revision, catalogRevision: target.catalogRevision }))
            }}
            open={event => {
              if (!event.available || !active.current || epoch !== rootsEpoch.current) return
              const target = { hitId: crypto.randomUUID(), id: event.objectId, projectId: activeProject.id,
                folderId: null, relPath: null, catalogRevision: null, revision: state.revision }
              if (event.objectKind === 'project' && event.objectId === activeProject.id) setRoute('projectDetail')
              if (event.objectKind === 'todo' && state.todos.some(todo => todo.id === event.objectId && todo.projectId === activeProject.id)) {
                setRoute('todos', () => {
                  setTodosInitialMode('list')
                  setJump({ ...target, kind: 'todo' })
                })
              }
              if (event.objectKind === 'versionGroup') setRoute('projectVersions', () => {
                setJump({ ...target, kind: 'version', historicalVersionId: event.versionId ?? undefined })
              })
              if (event.objectKind === 'delivery') setRoute('projectDelivery', () => {
                setDelivery(undefined)
                setJump({ ...target, kind: 'delivery' })
              })
            }} />
        ) : route === 'projectSchedule' && activeProject ? (
          <Schedule key={activeProject.id} {...scheduleAccess} state={state} project={activeProject} close={() => setRoute('projectDetail')} />
        ) : route === 'projectFamily' && activeProject ? (
          <ProjectFamily key={activeProject.id} session={session} project={activeProject} state={state}
            readOnly={readOnly} blocked={!!issue || !!rootsRefresh || familyRefreshing} busy={busy} epoch={epoch} zh={zh}
            onBack={() => setRoute(familyOrigin)} open={openProject} select={id => {
              setFamilyOrigin('projects')
              setActiveProjectId(id)
            }} save={runGuarded} update={handleUpdateProject} onExpired={onExpired}
            onStale={() => setIssue(prev => prev ?? 'stale')} />
        ) : route === 'projectDelivery' && activeProject ? (
          <ProjectDelivery key={JSON.stringify([activeProject.id,searchJump?.hitId])} start={delivery} session={session} project={activeProject} state={state}
            epoch={epoch} zh={zh} busy={busy} blocked={!!rootsRefresh || !!issue} readOnly={readOnly} onExpired={onExpired}
            selection={searchJump} back={() => setRoute('projectDetail')}
            navigate={target => {
              if (!active.current || epoch !== rootsEpoch.current || target.projectId !== activeProject.id ||
                target.revision !== state.revision) return
              setJump(target)
              changeRoute(target.kind==='version'?'projectVersions':'projectDetail')
            }}
            publish={async (id, ack, guard, committed) => {
              if (readOnly || issue || saving.current || rootsRefresh || !active.current || epoch !== rootsEpoch.current ||
                guard.spaceId !== state.spaceId || guard.expectedRevision !== state.revision) throw {code:'STALE_REVISION'}
              saving.current = true
              setBusy(true)
              try {
                const next = await applyDelivery(session,id,ack,guard)
                if (!active.current || epoch !== rootsEpoch.current) throw {code:'STALE_REVISION'}
                // 同步切换成功回执与工作台修订，避免新修订先把交付表单当成过期选区。
                flushSync(() => { committed(); setState(next,epoch) })
              } finally {
                saving.current = false
                if (active.current) setBusy(false)
              }
            }} />
        ) : route === 'projectVersions' && activeProject ? (
          <ProjectVersions selection={searchJump} key={activeProject.id} session={session} project={activeProject} spaceId={state.spaceId}
            continuation={workspace.mode === 'manage' && !readOnly ? {
              state, apply: applyTransfer, history: () => { setOpenHistory(true); setRoute('projectDetail') },
            } : undefined}
            revision={state.revision} epoch={epoch} blocked={!!rootsRefresh || (!!issue && issue !== 'uncertain')}
            busy={busy} readOnly={readOnly} zh={zh} onBack={() => setRoute('projectDetail')}
            save={runGuarded} onExpired={onExpired} onStale={() => setIssue(prev => prev ?? 'stale')} />
        ) : route === 'projectDetail' && activeProject ? (
          <><div style={{display:'contents'}} inert={!!canvasPage}>
          <ProjectDetailView
            searchSpace={value => { setCanvasQuery({ value }); setPaletteOpen(true) }}
            key={activeProject.id}
            openHistory={openHistory ? () => setOpenHistory(false) : undefined}
            locateTodoId={locateTodoId}
            searchJump={searchJump}
            inboxEpoch={inboxEpoch + epoch}
            saveInbox={runGuarded}
            sourceBlocked={!!issue || !!rootsRefresh}
            onShareExpired={onExpired}
            onShareStale={() => setIssue(previous => previous ?? 'stale')}
            inboxJump={inboxJump}
            onInboxLocated={() => setInboxJump(undefined)}
            onInboxJump={place => {
              if (!active.current || epoch !== rootsEpoch.current) return
              setLocateTodoId(undefined)
              setInboxJump(place)
              setActiveProjectId(place.projectId)
            }}
            findSuspended={!!canvasPage || suspended || !!detail.todo || paletteOpen || newProjectOpen || !!createFolderProjectId}
            session={session}
            project={activeProject}
            opening={opening?.id === activeProject.id}
            canManageOriginals={workspace.mode === 'manage' && !readOnly}
            state={state}
            readOnly={readOnly}
            busy={busy}
            language={language}
            onBack={() => setRoute('projects')}
            onTemplatePlan={activeProject.templatePlan ? () =>
              setRoute('projectTemplatePlan', () => setLocateTodoId(undefined)) : undefined}
            onActivity={() => setRoute('projectActivity', () => setLocateTodoId(undefined))}
            onSchedule={() => { setLocateTodoId(undefined); setRoute('projectSchedule') }}
            onFamily={() => { setFamilyOrigin('projectDetail'); setLocateTodoId(undefined); setRoute('projectFamily') }}
            onVersions={() => { setLocateTodoId(undefined); setRoute('projectVersions') }}
            onDelivery={inputs => {
              if (!active.current || epoch !== rootsEpoch.current || busy || (inputs && readOnly)) return
              setLocateTodoId(undefined)
              setDelivery(inputs ? {inputs,epoch,scope:{spaceId:state.spaceId,projectId:activeProject.id,expectedRevision:state.revision}} : undefined)
              setRoute('projectDelivery')
            }}
            onContacts={(contactId, target) => {
              if (!active.current || epoch !== rootsEpoch.current) return
              setContactEntry({ projectId: activeProject.id, contactId, target })
              setRoute('contacts')
            }}
            onUpdateProject={handleUpdateProject}
            onDeleteProject={handleDeleteProject}
            onLinkFolder={handleLinkFolder}
            onStaleFolder={() => setIssue(prev => prev ?? 'staleFolder')}
            onRefreshFolders={async () => {
              const next = await runMutation(() => hubStateRead(session, workspace.activeId), '读取关联目录失败', 'Failed to refresh folders')
              if (next) setState(next)
            }}
            onOpenCreateFolder={() => setCreateFolderProjectId(activeProject.id)}
            onUnlinkFolder={handleUnlinkFolder}
            onOpenFolderBrowser={handleOpenFolderBrowser}
            onLoadFolderEntries={(projectId, folderId, relPath, showHidden, includeName) =>
              hubProjectFolderEntries(session, projectId, folderId, relPath, showHidden, includeName)
            }
            onLoadFilePreview={(projectId, folderId, relPath, proof) =>
              hubProjectFilePreview(session, projectId, folderId, relPath, proof)
            }
            onLoadFolderSummary={(projectId, folderId, relPath, showHidden) =>
              hubProjectFolderSummary(session, projectId, folderId, relPath, showHidden)
            }
            onSaveCanvasMeta={(projectId, canvasMeta, revision, reject) =>
              runGuarded(revision, guard => hubProjectCanvasMetaSave(session, projectId, canvasMeta, guard), reject)
            }
            onApplyTransfer={applyTransfer}
            onSaveFolderTemplate={async (projectId, folderId, relPath, templateName) => {
              const next = await runMutation(
                () => hubProjectFolderSaveTemplate(session, projectId, folderId, relPath, templateName),
                '保存文件夹模板失败', 'Failed to save folder template',
              )
              if (next) setState(next)
            }}
            onOpenKnowledgePage={pageId => {
              canvasTrigger.current=document.activeElement as HTMLElement
              setCanvasPage(pageId)
            }}
            onUpsertTodo={handleUpsertTodo}
            onDeleteTodo={handleDeleteTodo}
            onOpenLegacySuite={(suite) => onOpenLegacySuite(suite, activeProject.id)}
          /></div>
          {canvasPage && renderKnowledge({pageId:canvasPage, close:()=>beforeLeave(()=>{
            setCanvasPage(undefined)
            requestAnimationFrame(()=>canvasTrigger.current?.focus({preventScroll:true}))
          })})}</>
        ) : route === 'handoff' ? (
          <Handoff key={JSON.stringify([session, workspace.activeId])} session={session} state={state} zh={zh} busy={busy || !!detail.todo}
            readOnly={readOnly} blocked={!!rootsRefresh || !!inboxRefresh || familyRefreshing || !!issue || suspended}
            verificationKey={JSON.stringify([epoch, inboxEpoch, state.revision])} back={() => setRoute('todos')}
            retryVerification={inboxRefresh === 'failed' ? reloadHub : undefined}
            expired={onExpired} stale={scheduleAccess.onStale}
            refresh={async () => {
              try {
                const next = await hubStateRead(session, workspace.activeId)
                if (!active.current || epoch !== rootsEpoch.current) return false
                setState(next, epoch)
                return true
              } catch (error) {
                if (active.current && errorCode(error) === 'STALE_SESSION') onExpired()
                return false
              }
            }}
            locateTask={id => {
              const todo = state.todos.find(item => item.id === id)
              if (!todo) return
              setRoute('todos', () => {
                setTodosInitialMode('list')
                setJump({ hitId: crypto.randomUUID(), kind: 'todo', id, projectId: todo.projectId, folderId: null,
                  relPath: null, catalogRevision: null, revision: state.revision })
              })
            }} />
        ) : route === 'todos' ? (
          <TodosView
            key={JSON.stringify([session,state.spaceId])}
            session={session}
            onOpenReview={(projectId, id) => setRoute('searchReview', () => {
              setActiveProjectId(projectId)
              setJump({ kind:'review', projectId, id, hitId:crypto.randomUUID(), folderId:null, relPath:null,
                catalogRevision:null, revision:state.revision })
            })}
            selection={searchJump}
            state={state}
            readOnly={readOnly}
            initialMode={todosInitialMode}
            language={language}
            onUpsertTodo={handleUpsertTodo}
            onDeleteTodo={handleDeleteTodo}
            onOpenProject={openProject}
            onExportCsv={handleExportCsv}
            onHandoff={() => setRoute('handoff')}
          />
        ) : route === 'notes' ? (
          <NotesPage
            selection={searchJump}
            notes={state.notes}
            readOnly={readOnly}
            language={language}
            onUpsertNote={handleUpsertNote}
            onDeleteNote={handleDeleteNote}
            onNoteToTodo={handleNoteToTodo}
          />
        ) : route === 'knowledge' ? (
          renderKnowledge()
        ) : route === 'contacts' ? (
          <ContactsView remember={rememberBook} trail={restoredBook}
            locate={(projectId, target) => {
              if (!target) { setFromBook(projectId); openProject(projectId); return }
              setRoute(target?.kind === 'review' ? 'searchReview' : 'projectDetail', () => {
                setFromBook(projectId)
                setActiveProjectId(projectId)
                setLocateTodoId(undefined)
                setInboxJump(undefined)
                setOpenHistory(false)
                if (target) setJump({ folderId:null, catalogRevision:null, relPath:null, ...target, projectId,
                  hitId:crypto.randomUUID(), revision:state.revision })
              })
            }}
            onRegions={() => setRoute('regions', () => setRegionOrigin('contacts'))}
            selection={searchJump} key={contactEntry ? 'project' : 'book'} epoch={epoch} entry={contactEntry} session={session} state={state} save={runGuarded} readOnly={readOnly} busy={busy} zh={zh}
            openProject={openProject} stale={() => setIssue(prev => prev ?? 'stale')} expired={onExpired} />
        ) : route === 'library' ? (
          <LibraryView
            onOpenKnowledge={id => openResource('knowledge', id)}
            session={session} epoch={epoch} save={runGuarded} busy={busy}
            expired={onExpired} stale={() => setIssue(prev => prev ?? 'stale')}
            selection={searchJump}
            state={state}
            readOnly={readOnly}
            language={language}
            onUpsertType={handleUpsertLibraryType}
            onAttachFile={handleAttachLibraryFile}
            onOpenProject={openProject}
            onSeedSamples={() => handleSeedSamples('library')}
          />
        ) : route === 'settings' ? (
          <SettingsView
            state={preferences.prefs === state.prefs ? state : { ...state, prefs: preferences.prefs }}
            session={session}
            readOnly={readOnly || prefsUnverified || preferences.recovering}
            initialSection={settingsSection}
            onSectionChange={setSettingsSection}
            language={language}
            currentVersion={host.version}
            availableUpdate={availableUpdate}
            onUpdateResult={setAvailableUpdate}
            themePrefs={themePrefs}
            onThemeChange={onThemeChange}
            themePersistence={themePersistence}
            onSavePrefs={preferences.save}
            onCreateBackup={handleCreateBackup}
            onRestoreBackup={handleRestoreBackup}
            onExportPackage={handleExportPackage}
            onImportPackage={handleImportPackage}
            onImportLegacyProject={handleImportLegacyProject}
            onOpenLegacySuite={(suite) => onOpenLegacySuite(suite)}
            onOpenSpaceFile={onOpenSpaceFile}
          />
        ) : (
          <WorkbenchView
            session={session} openLibrary={id => openResource('library', id)} stale={() => setIssue(prev => prev ?? 'stale')}
            state={state}
            readOnly={readOnly}
            busy={busy}
            language={language}
            onNewProject={() => setNewProjectSource('direct')}
            onOpenProject={openProject}
            onNavigate={(target, filter) => {
              if (target === 'projects') {
                setProjectsFilter(filter)
                setRoute('projects')
              } else if (target === 'todoCalendar') {
                setTodosInitialMode('calendar')
                setRoute('todos')
              } else if (target === 'todos') {
                setTodosInitialMode('list')
                setRoute('todos')
              } else {
                setRoute('notes')
              }
            }}
            onQuickAddTodo={handleQuickAddTodo}
            onToggleTodo={handleToggleTodo}
            onUpsertNote={handleUpsertNote}
            onDeleteNote={handleDeleteNote}
            onNoteToTodo={handleNoteToTodo}
          />
        )}
        </NoteDrafts>}
        </div>
      </section>

      <NewProjectPage
        open={!!newProjectSource}
        previewing={!!draftTemplate}
        stages={state.prefs.stages}
        projectTypes={state.prefs.projectTypes}
        busy={busy}
        language={language}
        onClose={() => setNewProjectSource(undefined)}
        onTemplate={readOnly || issue ? undefined : () => openTemplate(newProjectSource)}
        onSubmit={handleCreateProject}
      />

      {createFolderProject && workspace.mode === 'manage' && !readOnly && (
        <CreateProjectFolderModal
          open={!!createFolderProject}
          projectName={createFolderProject.name}
          folderTemplates={state.prefs.folderTemplates}
          busy={busy}
          language={language}
          onClose={() => setCreateFolderProjectId(null)}
          onPickParent={async () => {
            try {
              return await hubPickParentFolder(session)
            } catch (err) {
              if (active.current && errorCode(err) === 'STALE_SESSION') onExpired()
              throw err
            }
          }}
          onSubmit={async (parentToken, folderName, subfolders) => {
            try {
              const next = await hubProjectCreateFolder(
                session,
                createFolderProject.id,
                parentToken,
                folderName,
                subfolders,
              )
              setState(next)
              setCreateFolderProjectId(null)
              showToast(zh ? `已新建并关联文件夹「${folderName}」` : `Created and linked "${folderName}"`)
            } catch (err) {
              if (active.current && errorCode(err) === 'STALE_SESSION') onExpired()
              throw err
            }
          }}
        />
      )}

      <HubCommandPalette seed={canvasQuery}
        key={JSON.stringify([epoch, session, state.spaceId])}
        open={paletteOpen && !suspended && !rootsRefresh}
        session={session}
        onHit={openHit}
        saving={busy && !canLeaveKnowledge}
        hasDraft={() => !!mainFrame.current?.querySelector('[data-search-dirty="true"]')}
        refreshState={async current => {
          const next = await runMutation(() => hubStateRead(session, workspace.activeId), '读取工作台失败', 'Cannot refresh workspace')
          if (!next || !current() || readingKnowledge()) return false
          abandonKnowledgeRetry()
          setKnowledgeReset(value=>value+1)
          setState(next)
          return true
        }}
        state={state}
        readOnly={readOnly}
        isDark={isDark}
        language={language}
        onClose={() => setPaletteOpen(false)}
        onNewProject={() => {
          setPaletteOpen(false)
          setNewProjectSource('palette')
        }}
        onQuickTodo={() => {
          setPaletteOpen(false)
          setTodosInitialMode('list')
          setRoute('todos', undefined, 'palette')
        }}
        onNewNote={() => {
          setPaletteOpen(false)
          setRoute('notes', () => {
            if (!readOnly) void handleUpsertNote({ content: '', color: 'yellow' })
          }, 'palette')
        }}
        onToggleDark={handleToggleDark}
        onExportCompletedTodos={() => {
          setPaletteOpen(false)
          void handleExportCsv('织档-已完成待办.csv', serializeCompletedTodosCsv(state.todos, state.projects))
        }}
        onNavigate={(target, section) => {
          setPaletteOpen(false)
          if (target === 'contacts') setContactEntry(undefined)
          if (target === 'settings' && section) setSettingsSection(section)
          setRoute(target, undefined, 'palette')
        }}
        onOpenProject={(pid) => {
          setPaletteOpen(false)
          openProject(pid, undefined, 'palette')
        }}
      />

      {closePromptOpen && (
        <div className="hub-modal-backdrop" role="presentation" onClick={() => setClosePromptOpen(false)}>
          <div
            className="hub-modal hub-close-prompt-modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="fw-close-prompt-title"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="hub-modal-header">
              <strong id="fw-close-prompt-title" style={{ fontSize: 15 }}>
                {zh ? '关闭主窗口' : 'Close Main Window'}
              </strong>
            </div>
            <div className="hub-modal-body" style={{ gap: 12 }}>
              <label className="hub-close-choice">
                <input
                  type="radio"
                  name="fw-close-prompt"
                  checked={closePromptChoice === 'hide'}
                  onChange={() => setClosePromptChoice('hide')}
                />
                <span>
                  <strong>{zh ? '最小化到系统托盘（推荐）' : 'Minimize to system tray (Recommended)'}</strong>
                  <small>{zh ? '在顶部菜单栏 / 系统托盘保持后台待命，可随时一键恢复窗口' : 'Stay ready in menu bar / system tray for instant restore'}</small>
                </span>
              </label>

              <label className="hub-close-choice">
                <input
                  type="radio"
                  name="fw-close-prompt"
                  checked={closePromptChoice === 'quit'}
                  onChange={() => setClosePromptChoice('quit')}
                />
                <span>
                  <strong>{zh ? '直接退出织档' : 'Quit FolderWeave'}</strong>
                  <small>{zh ? '完全结束应用进程，退出后台运行' : 'Exit the application completely'}</small>
                </span>
              </label>

              <label style={{ display: 'inline-flex', alignItems: 'center', gap: 8, fontSize: 13, cursor: 'pointer', marginTop: 2 }}>
                <input
                  type="checkbox"
                  checked={closePromptRemember}
                  onChange={(e) => setClosePromptRemember(e.target.checked)}
                />
                <span>{zh ? '记住我的选择，以后不再询问（可在设置 → 窗口与启动中修改）' : 'Remember my choice (changeable in Settings → Window & Startup)'}</span>
              </label>

              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 4 }}>
                <button type="button" className="hub-btn" onClick={() => setClosePromptOpen(false)}>
                  {zh ? '取消' : 'Cancel'}
                </button>
                <button
                  type="button"
                  className="hub-btn hub-btn-primary"
                  onClick={() => void handleConfirmClosePrompt()}
                >
                  {zh ? '确定' : 'Confirm'}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
