import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  Archive,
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
  hubLibraryItemDelete,
  hubLibraryItemUpsert,
  hubLibraryTypeUpsert,
  hubNoteDelete,
  hubNoteToTodo,
  hubNoteUpsert,
  hubPackageExport,
  hubPackageImport,
  hubPickParentFolder,
  hubPrefsSave,
  hubProjectCanvasMetaSave,
  hubProjectCreate,
  hubProjectCreateFolder,
  hubProjectDelete,
  hubProjectFilePreview,
  hubProjectFolderCreateItem,
  hubProjectFolderEntries,
  hubProjectFolderReveal,
  hubProjectFolderSaveTemplate,
  hubProjectFolderSummary,
  hubProjectItemCopyText,
  hubProjectItemMove,
  hubProjectItemTrash,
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
  type HubLibraryItemInput,
  type HubLibraryTypeInput,
  type HubNoteInput,
  type HubPackageExportOptions,
  type HubPrefs,
  type HubProject,
  type HubProjectCreateInput,
  type HubProjectUpdateInput,
  type HubState,
  type HubTodo,
  type HubTodoInput,
} from '../bridge/hub'
import type { Host } from '../bridge/host'
import { THEME_IDS, type ThemeId, type ThemePreferencesState } from '../bridge/platform'
import {
  autoCheckIntervalMs,
  loadSavedAutoCheckInterval,
  loadSavedUpdateSourceMode,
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
import { HubCommandPalette } from './HubCommandPalette'
import { KnowledgeView } from './KnowledgeView'
import { LibraryView } from './LibraryView'
import { NotesPage } from './NotesPage'
import { ProjectDetailView } from './ProjectDetailView'
import { CreateProjectFolderModal, NewProjectModal } from './ProjectModals'
import { ProjectsView } from './ProjectsView'
import { SettingsView, type SettingsSection } from './SettingsView'
import { TodosView } from './TodosView'
import { WorkbenchView } from './WorkbenchView'
import '../styles/hub.css'

export type HubRoute =
  | 'workbench'
  | 'projects'
  | 'projectDetail'
  | 'todos'
  | 'notes'
  | 'knowledge'
  | 'library'
  | 'settings'

export type HubShellProps = {
  host: Host
  workspace: Workspace
  language: 'zh' | 'en'
  restoreFocus: boolean
  suspended?: boolean
  themePrefs: ThemePreferencesState
  onThemeChange: (next: ThemePreferencesState) => void
  onWorkspaceChange: (next: Workspace | null) => void
  onToggleLanguage: () => void
  onExpired: () => void
  onOpenFolderPage: (page: FolderPage, project: HubProject) => void
  onOpenLegacySuite: (suite: SuiteId) => void
  onOpenSpaceFile: () => void
}

const THEME_LABELS: Record<ThemeId, { zh: string; en: string }> = {
  su_bai: { zh: '素白（浅色）', en: 'Su Bai (Light)' },
  mo_ye: { zh: '墨夜（深色）', en: 'Mo Ye (Dark)' },
  zhi_mo: { zh: '纸墨（暖纸）', en: 'Zhi Mo (Paper)' },
  song_qing: { zh: '松青（护眼）', en: 'Song Qing (Pine)' },
}

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  const tag = target.tagName
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable
}

export function HubShell({
  host,
  workspace,
  language,
  restoreFocus,
  suspended = false,
  themePrefs,
  onThemeChange,
  onWorkspaceChange,
  onToggleLanguage,
  onExpired,
  onOpenFolderPage,
  onOpenLegacySuite,
  onOpenSpaceFile,
}: HubShellProps) {
  const zh = language === 'zh'
  const session = workspace.session
  const readOnly = workspace.mode === 'readOnly'

  const [state, setState] = useState<HubState>(() => createDefaultHubState(workspace.activeId))
  const [loading, setLoading] = useState(true)
  const [busy, setBusy] = useState(false)
  const [toast, setToast] = useState<{ kind: 'info' | 'error'; text: string } | null>(null)

  const [route, setRoute] = useState<HubRoute>('workbench')
  const [activeProjectId, setActiveProjectId] = useState<string | null>(null)
  const [projectsFilter, setProjectsFilter] = useState<string | undefined>(undefined)
  const [todosInitialMode, setTodosInitialMode] = useState<'list' | 'calendar'>('list')
  const [settingsSection, setSettingsSection] = useState<SettingsSection>('projectTypes')

  const [newProjectOpen, setNewProjectOpen] = useState(false)
  const [createFolderProjectId, setCreateFolderProjectId] = useState<string | null>(null)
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

  const showToast = useCallback((text: string, kind: 'info' | 'error' = 'info') => {
    setToast({ text, kind })
  }, [])

  useEffect(() => {
    if (!toast) return
    const timer = window.setTimeout(() => setToast(null), 4200)
    return () => window.clearTimeout(timer)
  }, [toast])

  const handleError = useCallback(
    (err: unknown, fallbackZh: string, fallbackEn: string) => {
      const code = errorCode(err)
      if (code === 'STALE_SESSION') {
        onExpired()
        return
      }
      if (code === 'READ_ONLY') {
        showToast(zh ? '当前处于完全只读模式，无法修改数据。' : 'Read-only mode prevents changes.', 'error')
        return
      }
      if (code === 'VOLUME_OFFLINE') {
        showToast(zh ? '关联目录当前离线或已移动，请重新关联。' : 'Linked folder is offline or moved.', 'error')
        return
      }
      showToast(zh ? fallbackZh : fallbackEn, 'error')
    },
    [onExpired, showToast, zh],
  )

  useEffect(() => {
    let active = true
    setLoading(true)
    void hubStateRead(session)
      .then((loaded) => {
        if (!active) return
        setState(loaded)
      })
      .catch((err) => {
        if (!active) return
        if (errorCode(err) === 'STALE_SESSION') onExpired()
        else setState(createDefaultHubState(workspace.activeId))
      })
      .finally(() => {
        if (active) setLoading(false)
      })
    return () => {
      active = false
    }
  }, [session, workspace.activeId, onExpired])

  const runMutation = useCallback(
    async <T,>(op: () => Promise<T>, fallbackZh = '操作失败，请重试', fallbackEn = 'Operation failed'): Promise<T | undefined> => {
      setBusy(true)
      try {
        return await op()
      } catch (err) {
        handleError(err, fallbackZh, fallbackEn)
        return undefined
      } finally {
        setBusy(false)
      }
    },
    [handleError],
  )

  const activeProject = useMemo(
    () => (activeProjectId ? state.projects.find((p) => p.id === activeProjectId) ?? null : null),
    [activeProjectId, state.projects],
  )

  useEffect(() => {
    if (!loading && route === 'projectDetail' && !activeProject) {
      setActiveProjectId(null)
      setRoute('workbench')
    }
  }, [loading, route, activeProject])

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

  const openProject = useCallback(
    (projectId: string) => {
      setActiveProjectId(projectId)
      setRoute('projectDetail')
      if (!readOnly) {
        void hubProjectTouch(session, projectId)
          .then((next) => setState(next))
          .catch(() => { /* best effort touch */ })
      }
    },
    [readOnly, session],
  )

  const handleToggleDark = useCallback(() => {
    const nextDark = !isDark
    onThemeChange({
      ...themePrefs,
      followSystem: false,
      activeTheme: nextDark ? 'mo_ye' : 'su_bai',
    })
  }, [isDark, onThemeChange, themePrefs])

  const handleToggleSidebar = useCallback(() => {
    const nextPrefs: HubPrefs = {
      ...state.prefs,
      sidebarCollapsed: !state.prefs.sidebarCollapsed,
    }
    setState((prev) => ({ ...prev, prefs: nextPrefs }))
    if (!readOnly) {
      void hubPrefsSave(session, nextPrefs)
        .then((next) => setState(next))
        .catch(() => { /* keep optimistic UI */ })
    }
  }, [readOnly, session, state.prefs])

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
    window.addEventListener('folderweave-updater-settings-changed', onSettingsChanged)
    return () => {
      window.removeEventListener('folderweave-open-updater', onOpenUpdater)
      window.removeEventListener('folderweave-updater-settings-changed', onSettingsChanged)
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
        const res = await updaterCheck(mode)
        if (cancelled) return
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
      void runSilentCheck()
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
    const onWindowCloseRequested = () => {
      if (loadClosePromptRemembered()) {
        if (closeBehaviorRef.current === 'quit') {
          void appQuitNow()
        } else {
          void windowHideToTray()
        }
        return
      }
      setClosePromptChoice(closeBehaviorRef.current)
      setClosePromptRemember(true)
      setClosePromptOpen(true)
    }
    window.addEventListener('folderweave-window-close-requested', onWindowCloseRequested)
    return () => window.removeEventListener('folderweave-window-close-requested', onWindowCloseRequested)
  }, [])

  const handleConfirmClosePrompt = useCallback(async () => {
    setClosePromptOpen(false)
    saveClosePromptRemembered(closePromptRemember)
    if (!readOnly && state.prefs.closeBehavior !== closePromptChoice) {
      const nextPrefs: HubPrefs = { ...state.prefs, closeBehavior: closePromptChoice }
      setState((prev) => ({ ...prev, prefs: nextPrefs }))
      try {
        await hubPrefsSave(session, nextPrefs)
      } catch {
        // 不阻塞用户关闭/最小化动作
      }
    }
    if (closePromptChoice === 'quit') {
      await appQuitNow()
    } else {
      await windowHideToTray()
    }
  }, [closePromptChoice, closePromptRemember, readOnly, session, state.prefs])

  // Global keyboard shortcuts (T01)
  useEffect(() => {
    if (suspended) return
    function onKeyDown(e: KeyboardEvent) {
      const mod = e.metaKey || e.ctrlKey
      if (mod && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setPaletteOpen((v) => !v)
        return
      }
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
        if (e.key === '5' && state.prefs.sidebarShowLibrary) { e.preventDefault(); setRoute('library'); return }
      }
      if (paletteOpen || newProjectOpen || createFolderProjectId || isEditableElement(e.target)) return
      if (!mod && !e.altKey && !e.ctrlKey && e.key.toLowerCase() === 'c' && !readOnly) {
        e.preventDefault()
        setNewProjectOpen(true)
      } else if (!mod && !e.altKey && !e.ctrlKey && e.key.toLowerCase() === 't' && state.prefs.sidebarShowTodos) {
        e.preventDefault()
        setTodosInitialMode('list')
        setRoute('todos')
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [
    suspended,
    createFolderProjectId,
    newProjectOpen,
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
        setNewProjectOpen(false)
        const created = next.projects[next.projects.length - 1]
        if (created) {
          setActiveProjectId(created.id)
          setRoute('projectDetail')
        }
        showToast(zh ? `已创建项目「${input.name}」` : `Created project "${input.name}"`)
      } catch (err) {
        handleError(err, '创建项目失败', 'Failed to create project')
        throw err
      } finally {
        setBusy(false)
      }
    },
    [handleError, session, showToast, zh],
  )

  const handleUpdateProject = useCallback(
    async (projectId: string, patch: HubProjectUpdateInput) => {
      const next = await runMutation(() => hubProjectUpdate(session, projectId, patch), '更新项目失败', 'Failed to update project')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleDeleteProject = useCallback(
    async (projectId: string) => {
      const next = await runMutation(() => hubProjectDelete(session, projectId), '删除项目失败', 'Failed to delete project')
      if (next) {
        setState(next)
        if (activeProjectId === projectId) {
          setActiveProjectId(null)
          setRoute('projects')
        }
        showToast(zh ? '已删除项目记录（本地原文件夹未改动）' : 'Project record deleted (local folders untouched)')
      }
    },
    [activeProjectId, runMutation, session, showToast, zh],
  )

  const handleLinkFolder = useCallback(
    async (projectId: string) => {
      const next = await runMutation(() => hubProjectLinkFolder(session, projectId), '关联文件夹失败', 'Failed to link folder')
      if (next) {
        setState(next)
        showToast(zh ? '已关联本地文件夹（零写入原目录）' : 'Linked local folder without modifying originals')
      }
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

  const handleUpsertTodo = useCallback(
    async (input: HubTodoInput) => {
      const next = await runMutation(() => hubTodoUpsert(session, input), '保存待办失败', 'Failed to save todo')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleDeleteTodo = useCallback(
    async (todoId: string) => {
      const next = await runMutation(() => hubTodoDelete(session, todoId), '删除待办失败', 'Failed to delete todo')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleQuickAddTodo = useCallback(
    async (title: string, projectId: string | null, dueDate: string | null) => {
      await handleUpsertTodo({ title, projectId, dueDate })
    },
    [handleUpsertTodo],
  )

  const handleToggleTodo = useCallback(
    async (todo: HubTodo) => {
      await handleUpsertTodo({
        id: todo.id,
        title: todo.title,
        completed: !todo.completed,
        dueDate: todo.dueDate,
        projectId: todo.projectId,
        priority: todo.priority,
        tags: todo.tags,
        kind: todo.kind,
        progress: !todo.completed ? 100 : todo.progress,
        subtasks: todo.subtasks,
      })
    },
    [handleUpsertTodo],
  )

  const handleUpsertNote = useCallback(
    async (input: HubNoteInput) => {
      const next = await runMutation(() => hubNoteUpsert(session, input), '保存便签失败', 'Failed to save note')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleDeleteNote = useCallback(
    async (noteId: string) => {
      const next = await runMutation(() => hubNoteDelete(session, noteId), '删除便签失败', 'Failed to delete note')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleNoteToTodo = useCallback(
    async (noteId: string) => {
      const next = await runMutation(() => hubNoteToTodo(session, noteId), '转成待办失败', 'Failed to convert note')
      if (next) {
        setState(next)
        showToast(zh ? '已转为待办，原便签已保留并打标' : 'Converted to todo; original note kept')
      }
    },
    [runMutation, session, showToast, zh],
  )

  const handleUpsertKnowledge = useCallback(
    async (input: HubKnowledgeInput) => {
      const next = await runMutation(() => hubKnowledgeUpsert(session, input), '保存知识页失败', 'Failed to save page')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleTrashKnowledge = useCallback(
    async (pageId: string, restore: boolean) => {
      const next = await runMutation(() => hubKnowledgeTrash(session, pageId, restore), '更新回收站状态失败', 'Failed to update trash')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleDeleteKnowledge = useCallback(
    async (pageId: string) => {
      const next = await runMutation(() => hubKnowledgeDelete(session, pageId), '永久删除知识页失败', 'Failed to delete page')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleRestoreKnowledgeVersion = useCallback(
    async (pageId: string, versionId: string) => {
      const next = await runMutation(
        () => hubKnowledgeRestoreVersion(session, pageId, versionId),
        '恢复知识页版本失败',
        'Failed to restore version',
      )
      if (next) {
        setState(next)
        showToast(zh ? '已恢复至所选历史版本（当前版已留底）' : 'Restored version')
      }
    },
    [runMutation, session, showToast, zh],
  )

  const handleUpsertLibraryType = useCallback(
    async (input: HubLibraryTypeInput) => {
      const next = await runMutation(() => hubLibraryTypeUpsert(session, input), '保存资料类型失败', 'Failed to save type')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleUpsertLibraryItem = useCallback(
    async (input: HubLibraryItemInput) => {
      const next = await runMutation(() => hubLibraryItemUpsert(session, input), '保存资料失败', 'Failed to save item')
      if (next) setState(next)
    },
    [runMutation, session],
  )

  const handleDeleteLibraryItem = useCallback(
    async (itemId: string) => {
      const next = await runMutation(() => hubLibraryItemDelete(session, itemId), '删除资料失败', 'Failed to delete item')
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

  const handleSavePrefs = useCallback(
    async (prefs: HubPrefs) => {
      const next = await runMutation(() => hubPrefsSave(session, prefs), '保存设置失败', 'Failed to save settings')
      if (next) setState(next)
    },
    [runMutation, session],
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
  }, [handleError, session, showToast, zh])

  const handleRestoreBackup = useCallback(
    async (backupId: string) => {
      setBusy(true)
      try {
        const next = await hubBackupRestore(session, backupId)
        setState(next)
        showToast(zh ? '已恢复本地备份' : 'Backup restored')
      } catch (err) {
        handleError(err, '恢复备份失败', 'Restore failed')
        throw err
      } finally {
        setBusy(false)
      }
    },
    [handleError, session, showToast, zh],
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
        if (errorCode(err) === 'STALE_SESSION') onExpired()
        throw err
      } finally {
        setBusy(false)
      }
    },
    [onExpired, session, showToast, zh],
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
        if (errorCode(err) === 'STALE_SESSION') onExpired()
        throw err
      } finally {
        setBusy(false)
      }
    },
    [onExpired, session, showToast, zh],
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
      if (errorCode(err) === 'STALE_SESSION') onExpired()
      throw err
    } finally {
      setBusy(false)
    }
  }, [onExpired, session, showToast, zh])

  const createFolderProject = createFolderProjectId
    ? state.projects.find((p) => p.id === createFolderProjectId) ?? null
    : null

  const collapsed = state.prefs.sidebarCollapsed

  const navItems: {
    id: HubRoute
    label: string
    icon: typeof LayoutDashboard
    badge?: number
    shortcut: string
    visible: boolean
  }[] = [
    { id: 'workbench', label: zh ? '工作台' : 'Workbench', icon: LayoutDashboard, shortcut: '⌘1', visible: true },
    {
      id: 'projects',
      label: zh ? '项目' : 'Projects',
      icon: FolderKanban,
      badge: state.projects.length,
      shortcut: '⌘2',
      visible: true,
    },
    {
      id: 'todos',
      label: zh ? '待办' : 'Todos',
      icon: CheckSquare,
      badge: openTodosCount > 0 ? openTodosCount : undefined,
      shortcut: '⌘3',
      visible: state.prefs.sidebarShowTodos,
    },
    {
      id: 'knowledge',
      label: zh ? '知识库' : 'Knowledge',
      icon: BookOpen,
      shortcut: '⌘4',
      visible: state.prefs.sidebarShowKnowledge,
    },
    {
      id: 'library',
      label: zh ? '资料库' : 'Library',
      icon: Archive,
      shortcut: '⌘5',
      visible: state.prefs.sidebarShowLibrary,
    },
  ]

  return (
    <div className={`hub-shell ${collapsed ? 'hub-shell-collapsed' : ''}`}>
      <aside className="hub-sidebar" aria-label={zh ? '主导航' : 'Primary navigation'}>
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
                onClick={() => setNewProjectOpen(true)}
              >
                <Plus size={16} />
              </button>
            )}
            <button
              type="button"
              className="hub-icon-btn"
              title={collapsed ? (zh ? '展开侧边栏' : 'Expand sidebar') : (zh ? '收起侧边栏' : 'Collapse sidebar')}
              aria-label={collapsed ? (zh ? '展开侧边栏' : 'Expand sidebar') : (zh ? '收起侧边栏' : 'Collapse sidebar')}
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
              disabled={busy}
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
              onClick={() => setNewProjectOpen(true)}
            >
              <Plus size={17} />
            </button>
          )}
          <button
            type="button"
            className={collapsed ? 'hub-nav-item hub-nav-item-icon' : 'hub-search-trigger'}
            title={zh ? '搜索 ⌘K' : 'Search ⌘K'}
            aria-label={zh ? '搜索 ⌘K' : 'Search ⌘K'}
            onClick={() => setPaletteOpen(true)}
          >
            <Search size={15} />
            {!collapsed && (
              <>
                <span>{zh ? '搜索' : 'Search'}</span>
                <kbd>⌘K</kbd>
              </>
            )}
          </button>
        </div>

        <nav className="hub-nav-list" aria-label={zh ? '功能页面' : 'Pages'}>
          {navItems
            .filter((item) => item.visible)
            .map((item) => {
              const Icon = item.icon
              const isActive =
                route === item.id || (item.id === 'projects' && route === 'projectDetail')
              return (
                <button
                  key={item.id}
                  type="button"
                  className={`hub-nav-item ${isActive ? 'hub-nav-item-active' : ''} ${collapsed ? 'hub-nav-item-icon' : ''}`}
                  aria-current={isActive ? 'page' : undefined}
                  title={collapsed ? `${item.label} (${item.shortcut})` : undefined}
                  onClick={() => {
                    if (item.id === 'projects') setProjectsFilter(undefined)
                    if (item.id === 'todos') setTodosInitialMode('list')
                    setRoute(item.id)
                  }}
                >
                  <Icon size={17} />
                  {!collapsed && <span className="hub-nav-label">{item.label}</span>}
                  {!collapsed && item.badge !== undefined && (
                    <span className="hub-nav-badge">{item.badge}</span>
                  )}
                </button>
              )
            })}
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
                  const color = stageColorMap.get(project.stageId) ?? '#6366f1'
                  const selected = route === 'projectDetail' && activeProjectId === project.id
                  return (
                    <div
                      key={project.id}
                      className={`hub-recent-row ${selected ? 'hub-recent-row-active' : ''}`}
                    >
                      <button
                        type="button"
                        className="hub-recent-btn"
                        title={project.name}
                        onClick={() => openProject(project.id)}
                      >
                        <span className="hub-stage-ring" style={{ borderColor: color }} aria-hidden />
                        <span className="hub-recent-name">{project.name}</span>
                      </button>
                      <button
                        type="button"
                        className={`hub-recent-pin ${project.pinned ? 'hub-recent-pin-on' : ''}`}
                        disabled={readOnly}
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
                  onClick={() => onThemeChange({ ...themePrefs, followSystem: false, activeTheme: 'su_bai' })}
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
                  onClick={() => onThemeChange({ ...themePrefs, followSystem: false, activeTheme: 'mo_ye' })}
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
                        onThemeChange({ ...themePrefs, followSystem: true })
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
                          onThemeChange({ ...themePrefs, followSystem: false, activeTheme: tid })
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

      <section className="hub-main-frame" aria-busy={loading || busy}>
        {toast && (
          <div className={`hub-toast ${toast.kind === 'error' ? 'hub-toast-error' : ''}`} role={toast.kind === 'error' ? 'alert' : 'status'}>
            {toast.text}
          </div>
        )}

        {loading ? (
          <div className="hub-loading-state" role="status">
            {zh ? '正在载入工作台…' : 'Loading workbench…'}
          </div>
        ) : route === 'workbench' ? (
          <WorkbenchView
            state={state}
            readOnly={readOnly}
            busy={busy}
            language={language}
            onNewProject={() => setNewProjectOpen(true)}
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
        ) : route === 'projects' ? (
          <ProjectsView
            state={state}
            readOnly={readOnly}
            suspended={suspended}
            initialFilter={projectsFilter}
            language={language}
            onNewProject={() => setNewProjectOpen(true)}
            onOpenProject={openProject}
            onUpdateProject={handleUpdateProject}
            onDeleteProject={handleDeleteProject}
            onOpenStageSettings={() => {
              setSettingsSection('projectStages')
              setRoute('settings')
            }}
            onExportCsv={handleExportCsv}
          />
        ) : route === 'projectDetail' && activeProject ? (
          <ProjectDetailView
            project={activeProject}
            state={state}
            readOnly={readOnly}
            busy={busy}
            language={language}
            onBack={() => setRoute('projects')}
            onUpdateProject={handleUpdateProject}
            onDeleteProject={handleDeleteProject}
            onLinkFolder={handleLinkFolder}
            onOpenCreateFolder={() => setCreateFolderProjectId(activeProject.id)}
            onUnlinkFolder={handleUnlinkFolder}
            onOpenFolderBrowser={handleOpenFolderBrowser}
            onLoadFolderEntries={(projectId, folderId, relPath, showHidden) =>
              hubProjectFolderEntries(session, projectId, folderId, relPath, showHidden)
            }
            onLoadFilePreview={(projectId, folderId, relPath) =>
              hubProjectFilePreview(session, projectId, folderId, relPath)
            }
            onLoadFolderSummary={(projectId, folderId, relPath, showHidden) =>
              hubProjectFolderSummary(session, projectId, folderId, relPath, showHidden)
            }
            onSaveCanvasMeta={async (projectId, canvasMeta) => {
              await runMutation(
                () => hubProjectCanvasMetaSave(session, projectId, canvasMeta),
              )
            }}
            onCreateFolderItem={(projectId, folderId, parentRelPath, kind, name) =>
              hubProjectFolderCreateItem(session, projectId, folderId, parentRelPath, kind, name)
            }
            onCopyItemText={(projectId, folderId, relPath, mode) =>
              hubProjectItemCopyText(session, projectId, folderId, relPath, mode)
            }
            onMoveItem={(projectId, srcFolderId, srcRelPath, dstFolderId, dstRelPath) =>
              hubProjectItemMove(session, projectId, srcFolderId, srcRelPath, dstFolderId, dstRelPath)
            }
            onTrashItem={(projectId, folderId, relPath) =>
              hubProjectItemTrash(session, projectId, folderId, relPath)
            }
            onSaveFolderTemplate={async (projectId, folderId, relPath, templateName) => {
              await runMutation(
                () => hubProjectFolderSaveTemplate(session, projectId, folderId, relPath, templateName),
                language === 'zh' ? `已保存文件夹模板「${templateName}」` : `Saved template "${templateName}"`,
              )
            }}
            onOpenKnowledgePage={pageId => {
              setRoute('knowledge')
              void pageId
            }}
            onRevealFolderItem={(projectId, folderId, relPath, action) =>
              hubProjectFolderReveal(session, projectId, folderId, relPath, action)
            }
            onUpsertTodo={handleUpsertTodo}
            onDeleteTodo={handleDeleteTodo}
            onOpenLegacySuite={(suite) => onOpenLegacySuite(suite)}
          />
        ) : route === 'todos' ? (
          <TodosView
            state={state}
            readOnly={readOnly}
            initialMode={todosInitialMode}
            language={language}
            onUpsertTodo={handleUpsertTodo}
            onDeleteTodo={handleDeleteTodo}
            onOpenProject={openProject}
            onExportCsv={handleExportCsv}
          />
        ) : route === 'notes' ? (
          <NotesPage
            notes={state.notes}
            readOnly={readOnly}
            language={language}
            onUpsertNote={handleUpsertNote}
            onDeleteNote={handleDeleteNote}
            onNoteToTodo={handleNoteToTodo}
          />
        ) : route === 'knowledge' ? (
          <KnowledgeView
            state={state}
            readOnly={readOnly}
            suspended={suspended}
            language={language}
            onUpsertPage={handleUpsertKnowledge}
            onTrashPage={handleTrashKnowledge}
            onDeletePage={handleDeleteKnowledge}
            onRestoreVersion={handleRestoreKnowledgeVersion}
            onSeedSamples={() => handleSeedSamples('knowledge')}
          />
        ) : route === 'library' ? (
          <LibraryView
            state={state}
            readOnly={readOnly}
            language={language}
            onUpsertType={handleUpsertLibraryType}
            onUpsertItem={handleUpsertLibraryItem}
            onDeleteItem={handleDeleteLibraryItem}
            onAttachFile={handleAttachLibraryFile}
            onOpenProject={openProject}
            onSeedSamples={() => handleSeedSamples('library')}
          />
        ) : route === 'settings' ? (
          <SettingsView
            state={state}
            session={session}
            readOnly={readOnly}
            initialSection={settingsSection}
            onSectionChange={setSettingsSection}
            language={language}
            currentVersion={host.version}
            availableUpdate={availableUpdate}
            onUpdateResult={setAvailableUpdate}
            themePrefs={themePrefs}
            onThemeChange={onThemeChange}
            onSavePrefs={handleSavePrefs}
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
            state={state}
            readOnly={readOnly}
            busy={busy}
            language={language}
            onNewProject={() => setNewProjectOpen(true)}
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
      </section>

      <NewProjectModal
        open={newProjectOpen}
        stages={state.prefs.stages}
        projectTypes={state.prefs.projectTypes}
        busy={busy}
        language={language}
        onClose={() => setNewProjectOpen(false)}
        onSubmit={handleCreateProject}
      />

      {createFolderProject && (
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
              if (errorCode(err) === 'STALE_SESSION') onExpired()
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
              if (errorCode(err) === 'STALE_SESSION') onExpired()
              throw err
            }
          }}
        />
      )}

      <HubCommandPalette
        open={paletteOpen}
        state={state}
        readOnly={readOnly}
        isDark={isDark}
        language={language}
        onClose={() => setPaletteOpen(false)}
        onNewProject={() => {
          setPaletteOpen(false)
          setNewProjectOpen(true)
        }}
        onQuickTodo={() => {
          setPaletteOpen(false)
          setTodosInitialMode('list')
          setRoute('todos')
        }}
        onNewNote={() => {
          setPaletteOpen(false)
          setRoute('notes')
          if (!readOnly) {
            void handleUpsertNote({ content: '', color: 'yellow' })
          }
        }}
        onToggleDark={handleToggleDark}
        onExportCompletedTodos={() => {
          setPaletteOpen(false)
          void handleExportCsv('织档-已完成待办.csv', serializeCompletedTodosCsv(state.todos, state.projects))
        }}
        onNavigate={(target, section) => {
          setPaletteOpen(false)
          if (target === 'settings' && section) setSettingsSection(section)
          setRoute(target)
        }}
        onOpenProject={(pid) => {
          setPaletteOpen(false)
          openProject(pid)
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
