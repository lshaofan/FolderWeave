import './projectCanvasUx.css'
import { useProjectTarget } from './useProjectTarget'
import { projectViewMemory, type ViewMemory, type ProjectViewMode } from './projectViewMemory'
import { useProjectPreviewFocus } from './useProjectPreviewFocus'
import { CanvasShare, captureShareDirectories, type CanvasShareCapture } from './CanvasShare'
import { canvasShareOptions } from './canvasShareOptions'
import { versionLabels } from './versions/useVisibleVersions'
import {
  ProjectActions, ProjectDate, ProjectOwner, ProjectProgress, ProjectStage, ProjectStatusField,
  ownerOptions, progressBasis, useProjectText, type UpdateProject,
} from './ProjectFields'
import { TodoEntry, todoRow } from './TodoEntry'
import type { DeliveryInput } from './delivery/sources'
import { VisibleFilters } from './CanvasOriginals'
import type { TransferConsent, OriginalOperation } from '../bridge/hubTransfer'
import { CreateHandle } from './CanvasCreate'
import { previewProof, type BoundPreview } from './usePreviewChanges'
import { usePreviewDoubleClick } from './usePreviewDoubleClick'
import { ExternalFileTools, useExternalActions, type ExternalEntry } from './useExternalActions'
import { useCanvasEditorFocus } from './useCanvasEditorFocus'
import { revealDrop, useCanvasNavigation } from './CanvasNavigation'
import { branchAttrs, BranchPreview, NoteMarker } from './BranchColors'
import type { SearchJump } from '../bridge/hubSearch'
import { canvasSelection, searchBranch } from './searchCanvasJump'
import { folderPageSize, hubFolderPage, type FolderListing, type PageOptions } from '../bridge/hubFolderPage'
import { FolderPages } from './FolderPages'
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import {
  ArrowLeft,
  ArrowUp,
  BookOpen,
  Calendar,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ExternalLink,
  Eye,
  EyeOff,
  Film,
  FolderOpen,
  FolderPlus,
  GitFork,
  Hash,
  Image as ImageIcon,
  Network,
  GanttChart,
  Inbox,
  Info,
  LayoutGrid,
  LayoutList,
  Link2,
  ListChecks,
  ListTodo,
  Lock,
  Maximize2,
  Minus,
  Package,
  PanelRight,
  Pin,
  Plus,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Share2,
  SlidersHorizontal,
  StickyNote,
  Table2,
  Trash2,
  Unlink,
  UserPlus,
  Users,
  X,
} from 'lucide-react'
import { hubTargetResolve, type HubResolvedTarget, type HubTodoTarget } from '../bridge/hub'
import { errorCode } from '../bridge/errors'
import { displayAnnotations, useNodeAnnotations } from './useNodeAnnotations'
import { useCanvasHistory, type CanvasSave } from './useCanvasHistory'
import { CanvasTools, fileNode, RelationEditor, RelationList, useCanvasRelations } from './CanvasRelations'
import { CandidatePicker, CanvasReference, LegacyTopicItems } from './CanvasReference'
import { History as FileHistory } from 'lucide-react'
import { BranchOrderPage, ReasonMark } from './BranchOrder'
import { sequenceLabel } from './branchOrderModel'
import type { BranchQuery } from '../bridge/hubFolderPage'
import { CanvasTransfer } from './CanvasTransfer'
import { dragChoice, inboxSources, useCanvasTransfer } from './useCanvasTransfer'
import { useReferenceActions } from './useReferenceActions'
import { PrivateImage, useCanvasPaste } from './CanvasCards'
import { useCanvasFind } from './CanvasFind'
import { CanvasWires, useCanvasTargets } from './CanvasWires'
import { LinkedTodoForm, NodeTodos, TodoBadge, useTodoTargets, useTodoJump, type TodoChoice } from './LinkedTodos'
import { FileTypeIcon } from './FileTypeIcon'
import { FilePreviewDrawer, type PreviewDrawerMode } from './FilePreviewDrawer'
import { ContextMenu, type ContextMenuItem, type FocusScroll } from './ContextMenu'
import {
  buildBatchContextMenu,
  buildCanvasBlankMenu,
  shareVisibilityMenu,
  type ShareVisibility,
  buildFileContextMenu,
  externalMenuItems,
  buildFolderContextMenu,
  defaultNodeMeta,
  buildReferenceChoices,
  CanvasActionModal,
  emptyCanvasMeta,
  getNodeMeta,
  sortAndFilterEntries,
  type CanvasContextActionHandlers,
  type CanvasModalState,
  type SelectedCanvasItem,
  type ReferenceSource,
} from './projectContextMenus'
import type {
  HubCanvasFreeCard,
  HubCanvasNodeMeta,
  HubDirEntry,
  HubFilePreviewReply,
  HubFilePreviewProof,
  HubFolderEntriesReply,
  HubFolderSummaryReply,
  HubMember,
  HubMemberRole,
  HubProject,
  HubProjectCanvasMeta,
  HubState,
  HubTodoInput,
} from '../bridge/hub'
import { formatIsoDate } from './lunarCalendar'
import { ProjectInbox } from './inbox/ProjectInbox'
import { CanvasExcerpt, CaptureButton } from './excerpt/CanvasExcerpt'
import { useInbox, type InboxProps } from './inbox/useInbox'
import { useInboxCapture } from './inbox/InboxCapture'
import type { InboxPlacement } from '../bridge/hubInbox'

type DirectoryRequest = {
  folderId: string; relPath: string[]; retry: boolean; revision: number; options: PageOptions; locate: boolean
  result?: Promise<FolderListing | undefined>
}

export type ProjectDetailViewProps = {
  opening?: boolean
  openHistory?: () => void
  searchJump?: SearchJump
  project: HubProject
  session: string
  inboxEpoch: number
  saveInbox: InboxProps['save']
  inboxJump?: InboxPlacement
  onInboxJump: (place: InboxPlacement) => void
  onInboxLocated: () => void
  locateTodoId?: string
  findSuspended?: boolean
  searchSpace?: (value: string) => void
  sourceBlocked?: boolean
  onShareStale?: () => void
  onShareExpired?: () => void
  state: HubState
  readOnly: boolean
  canManageOriginals: boolean
  busy: boolean
  language: 'zh' | 'en'
  onBack: () => void
  onSchedule: () => void
  onActivity?: () => void
  onTemplatePlan?: () => void
  onFamily: () => void
  onVersions: () => void
  onDelivery: (inputs?: DeliveryInput[]) => void
  onContacts: (id?: string, target?: HubTodoTarget) => void
  onUpdateProject: UpdateProject
  onDeleteProject: (projectId: string, revision:number) => Promise<string | void>
  onLinkFolder: (projectId: string) => Promise<boolean>
  onRefreshFolders: () => Promise<void>
  onStaleFolder: () => void
  onOpenCreateFolder: () => void
  onUnlinkFolder: (projectId: string, folderId: string) => Promise<void>
  onOpenFolderBrowser: (projectId: string, folderId: string) => Promise<void>
  onLoadFolderEntries?: (
    projectId: string,
    folderId: string,
    relPath?: string[],
    showHidden?: boolean,
    includeName?: string,
  ) => Promise<HubFolderEntriesReply>
  onLoadFilePreview?: (
    projectId: string,
    folderId: string,
    relPath: string[],
    proof?: HubFilePreviewProof,
  ) => Promise<HubFilePreviewReply>
  onLoadFolderSummary?: (
    projectId: string,
    folderId: string,
    relPath?: string[],
    showHidden?: boolean,
  ) => Promise<HubFolderSummaryReply>
  onSaveCanvasMeta?: CanvasSave
  onApplyTransfer: (previewId: string, revision: number, consent?: TransferConsent) => Promise<void>
  onSaveFolderTemplate?: (
    projectId: string,
    folderId: string,
    relPath: string[],
    templateName: string,
  ) => Promise<void>
  onOpenKnowledgePage?: (pageId: string) => void
  onUpsertTodo: (input: HubTodoInput, revision?: number, onRejected?: (code: string) => void) => Promise<boolean>
  onDeleteTodo: (todoId: string, onRejected?: (code: string) => void) => Promise<void>
  onOpenLegacySuite?: (suite: 'safety' | 'proPreview' | 'delivery') => void
}

function makeLocalId(prefix: string): string {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`
}

function CanvasNote({
  content, revision, disabled, placeholder, save,
}: {
  content: string
  revision: number
  disabled: boolean
  placeholder: string
  save: (text: string, revision: number) => Promise<boolean>
}) {
  const [draft, setDraft] = useState<{ text: string; revision: number } | null>(null)
  return (
    <textarea
      data-search-dirty={!!draft}
      className="hub-free-card-note"
      value={draft?.text ?? content}
      disabled={disabled}
      placeholder={placeholder}
      onChange={event => {
        const text = event.target.value
        setDraft(text === content ? null : { text, revision: draft?.revision ?? revision })
      }}
      onBlur={async () => {
        if (disabled || !draft) return
        if (draft.text === content || await save(draft.text, draft.revision)) {
          setDraft(current => current === draft ? null : current)
        }
      }}
    />
  )
}

const folderErrors = new Map<string, [string, string]>([
  ['CATALOG_LIMIT', ['目录超过可读取上限', 'Folder exceeds the reading limit']],
  ['TASK_LIMIT', ['目录读取繁忙，请稍后重试', 'Folder busy. Try again shortly']],
  ['STALE_REVISION', ['工作台已变化', 'Workspace changed']],
  ['ACCESS_DENIED', ['访问权限已失效', 'Access denied']],
  ['VOLUME_OFFLINE', ['目录已离线', 'Folder offline']],
  ['IDENTITY_CHANGED', ['目录身份已变化', 'Folder identity changed']],
  ['UNBOUND', ['请重新选择原目录', 'Select the original folder']],
  ['STALE_SESSION', ['授权已过期', 'Authorization expired']],
  ['LINK_BLOCKED', ['无法访问此链接', 'Link blocked']],
  ['NOT_FOUND', ['目录已失联', 'Folder not found']],
])

function withoutRoot<T>(entries: Record<string, T>, prefix: string) {
  return Object.fromEntries(Object.entries(entries).filter(([key]) => !key.startsWith(prefix)))
}

export function ProjectDetailView({
  project: sourceProject,
  opening, openHistory, searchJump,
  session,
  inboxEpoch, saveInbox, inboxJump, onInboxJump, onInboxLocated,
  locateTodoId,
  findSuspended, searchSpace, sourceBlocked, onShareStale, onShareExpired,
  state,
  readOnly,
  canManageOriginals,
  busy,
  language,
  onBack,
  onSchedule, onActivity, onTemplatePlan, onFamily, onVersions, onDelivery,
  onContacts,
  onUpdateProject,
  onDeleteProject,
  onLinkFolder,
  onRefreshFolders,
  onStaleFolder,
  onOpenCreateFolder,
  onUnlinkFolder,
  onOpenFolderBrowser,
  onLoadFolderEntries,
  onLoadFilePreview,
  onLoadFolderSummary,
  onSaveCanvasMeta,
  onApplyTransfer,
  onSaveFolderTemplate,
  onOpenKnowledgePage,
  onUpsertTodo: saveTodo,
  onDeleteTodo,
  onOpenLegacySuite,
}: ProjectDetailViewProps) {
  const isZh = language === 'zh'
  const [blocked, setBlocked] = useState<Record<string, string>>({})
  const project = useMemo(() => ({
    ...sourceProject,
    folders: sourceProject.folders.map(folder => folder.status === 'offline' || blocked[folder.id]
      ? { ...folder, status: 'offline' as const, displayPath: '' }
      : folder),
  }), [sourceProject, blocked])
  const access = useRef(new Map<string, symbol>())
  const requests = useRef(new Map<string, DirectoryRequest>())
  const refreshedListings = useRef(new WeakSet<FolderListing>())
  const previewRoot = useRef<string | undefined>(undefined)
  const thumbRoot = useRef<string | undefined>(undefined)
  const todayIso = useMemo(() => formatIsoDate(new Date()), [])

  const memory = useMemo(() => projectViewMemory(state.spaceId, project.id, readOnly), [state.spaceId, project.id, readOnly])
  const [initial] = useState<ViewMemory>(() => searchJump || locateTodoId || inboxJump || openHistory ? {} : memory.read())
  const [viewMode, setViewMode] = useState<ProjectViewMode>(initial.mode ?? 'canvas')
  const [thumbFolderId, setThumbFolderId] = useState<string | null>(null)
  const [thumbPath, setThumbPath] = useState<string[]>([])
  const [outlinePreference, setOutlineOpen] = useState(initial.outline ?? true)
  const [showLeftCards, setShowLeftCards] = useState(true)
  const [focusedCard, setFocusedCard] = useState<string | null>(null)
  const [zoom, setZoom] = useState(initial.camera?.zoom ?? (project.folders.length ? 0.85 : 1))
  const [pan, setPan] = useState({ x: initial.camera?.x ?? 0, y: initial.camera?.y ?? 0 })
  const [panning, setPanning] = useState(false)
  const panOriginRef = useRef<{ x: number; y: number; panX: number; panY: number } | null>(null)
  const viewportRef = useRef<HTMLDivElement | null>(null)
  const livePanRef = useRef(pan)
  const liveZoomRef = useRef(zoom)
  const transformRafRef = useRef<number | null>(null)
  const wheelCommitTimerRef = useRef<number | null>(null)

  // Keep imperative GPU transform refs synced whenever React state updates (e.g. zoom bar / focus node / reset)
  useEffect(() => {
    livePanRef.current = pan
    liveZoomRef.current = zoom
    if (viewportRef.current) {
      viewportRef.current.style.transform = `translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})`
    }
  }, [pan, zoom])

  const scheduleViewportTransform = () => {
    if (transformRafRef.current !== null) return
    transformRafRef.current = window.requestAnimationFrame(() => {
      transformRafRef.current = null
      const el = viewportRef.current
      if (!el) return
      const p = livePanRef.current
      const z = liveZoomRef.current
      el.style.transform = `translate3d(${p.x}px, ${p.y}px, 0) scale(${z})`
    })
  }

  useEffect(() => {
    return () => {
      if (transformRafRef.current !== null) {
        window.cancelAnimationFrame(transformRafRef.current)
      }
      if (wheelCommitTimerRef.current !== null) {
        window.clearTimeout(wheelCommitTimerRef.current)
      }
    }
  }, [])

  // Built-in collapsible right-side File & Folder Preview Drawer state
  const stageRef = useRef<HTMLDivElement | null>(null)
  const [outlineExpanded, setOutlineExpanded] = useState<Record<string, boolean>>({})
  const [previewTarget, setPreviewTarget] = useState<
    | { kind: 'file'; folderId: string; entry: HubDirEntry }
    | { kind: 'folder'; folderId: string; relPath: string[]; name: string }
    | null
  >(null)
  const [previewMode, setPreviewMode] = useState<PreviewDrawerMode>('closed')
  const [previewData, setPreviewData] = useState<BoundPreview | null>(null)
  const [folderSummaryData, setFolderSummaryData] = useState<HubFolderSummaryReply | null>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [previewError, setPreviewError] = useState<string | null>(null)
  useLayoutEffect(() => { previewRoot.current = previewTarget?.folderId }, [previewTarget])
  const previewReqSeq = useRef(0)
  // 选区可在抽屉关闭或收起时切换。只有真正发起的读取才能拥有正文、错误及加载状态。
  const previewRead = useRef<{ kind: 'file' | 'folder'; key: string; proof?: HubResolvedTarget } | null>(null)
  useLayoutEffect(() => {
    const read = previewRead.current
    if (!read) return
    if (previewTarget?.kind === read.kind && read.key === nodeKey(previewTarget.folderId,
      previewTarget.kind === 'file' ? previewTarget.entry.relPath : previewTarget.relPath)) return
    discardPreviewRead()
  }, [previewTarget])
  const openingFile = useRef<{ seq: number; key: string; proof: Promise<HubResolvedTarget> } | null>(null)
  const previewCacheRef = useRef<Map<string, BoundPreview>>(new Map())
  const [thumbImages, setThumbImages] = useState<Record<string, string>>({})

  // Live inline directory tree inside the canvas (auto-loaded for bound folders!)
  const [showHiddenFiles, setShowHiddenFiles] = useState(false)
  const [expandedNodes, setExpandedNodes] = useState<Record<string, boolean>>(() =>
    Object.fromEntries(project.folders.filter(f => initial.collapsed?.includes(f.id)).map(f => [f.id + '::', false])))
  const [dirEntriesMap, setDirEntriesMap] = useState<Record<string, FolderListing>>({})
  const [loadingNodes, setLoadingNodes] = useState<Record<string, boolean>>({})
  const [selectedFile, setSelectedFile] = useState<{ folderId: string; entry: HubDirEntry } | null>(null)

  const nodeKey = (folderId: string, relPath: string[]) => `${folderId}::${relPath.join('/')}`

  // Right-click Context Menus, Canvas Metadata (colors/pins/notes/versions/topics/freeCards/links), & Shortcuts
  const [dragPreview, setDragPreview] = useState<HubProjectCanvasMeta | null>(null)
  const canvasMeta = useMemo(() => dragPreview ?? project.canvasMeta ?? emptyCanvasMeta(), [dragPreview, project.canvasMeta])

  // 只过滤展示，不把暂时失联的卡片或连线从用户保存的画布中删除。
  const visibleRoots = useMemo(() => new Set(project.folders.filter(f => f.status === 'available').map(f => f.id)), [project.folders])
  const activeKnowledgePages = useMemo(() => state.knowledgePages.filter(p => !p.trashedAt), [state.knowledgePages])
  const knowledge = new Map(activeKnowledgePages.map(p => [p.id,p]))
  const knowledgeLabels = versionLabels(activeKnowledgePages.map(p=>({id:p.id,name:p.title})))
  const visibleCards = canvasMeta.freeCards.filter(card => !card.refFolderId || visibleRoots.has(card.refFolderId)).map(card=>{
    if(card.kind==='excerpt')return {...card,title:isZh?'摘录':'Excerpt',content:''}
    if(card.kind!=='knowledge')return card
    const page=knowledge.get(card.refKnowledgeId ?? '')
    return {...card,title:page?knowledgeLabels.get(page.id)!:(isZh?'知识页不可用':'Page unavailable'),content:page?.content.slice(0,100)??''}
  })
  const visibleCardKeys = new Set(visibleCards.map(card => 'card:' + card.id))
  const visibleLinks = canvasMeta.links.filter(link => [link.fromKey, link.toKey].every(key =>
    key.startsWith('card:') ? visibleCardKeys.has(key) : !key.includes('::') || visibleRoots.has(key.split('::')[0]!),
  ))

  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; trigger: HTMLElement; items: ContextMenuItem[]; focusScroll?: FocusScroll } | null>(null)
  const closeContextMenu = useCallback(() => setCtxMenu(null), [])
  const [actionModal, showActionModal] = useState<CanvasModalState>(null)
  const relationTargets = useCanvasTargets(session, project, state, dirEntriesMap, loadingNodes, invalidateRoot)
  const { displayMeta, pendingRoots } = useMemo(() => displayAnnotations(canvasMeta, relationTargets.batches, dirEntriesMap, visibleRoots),
    [canvasMeta, relationTargets.batches, dirEntriesMap, visibleRoots])
  // 菜单项会保留打开时的回调。点击时仍要核对最新批次，不能以空备注覆盖刚返回的标记。
  const latestAnnotations = useRef({ pendingRoots, displayMeta })
  useLayoutEffect(() => { latestAnnotations.current = { pendingRoots, displayMeta } }, [pendingRoots, displayMeta])
  const colorMeta = useMemo(() => {
    if (actionModal?.kind !== 'color') return displayMeta
    const nodeStyles = { ...displayMeta.nodeStyles }
    for (const item of actionModal.items) {
      const key = nodeKey(item.folderId, item.relPath)
      nodeStyles[key] = { ...getNodeMeta(displayMeta, key), color: actionModal.color }
    }
    return { ...displayMeta, nodeStyles }
  }, [actionModal, displayMeta])
  const modalRevision = useRef(state.revision)
  const editorFocus = useCanvasEditorFocus(actionModal?.kind === 'editNote' || actionModal?.kind === 'color' ||
    actionModal?.kind === 'detached', ctxMenu?.trigger)
  const setActionModal = (modal: CanvasModalState, trigger?: HTMLElement) => {
    if (modal?.kind === 'editNote' || modal?.kind === 'color') {
      const items = modal.kind === 'editNote' ? [modal.source] : modal.items
      const latest = latestAnnotations.current
      if (items.some(({ folderId, relPath }) => {
        const key = nodeKey(folderId, relPath)
        return !access.current.has(folderId) || latest.pendingRoots.has(folderId) ||
          latest.displayMeta.nodeStyles[key]?.target?.stableId !== displayMeta.nodeStyles[key]?.target?.stableId
      })) {
        showToast(isZh ? '节点标记尚未核实，请稍后重试或刷新目录' : 'Node labels are not verified yet. Retry or refresh the folder.')
        return
      }
      editorFocus.remember(trigger)
    }
    modalRevision.current = state.revision
    showActionModal(modal)
  }
  const noteMarker = (key: string, name: string, source: ReferenceSource) => {
    const note = displayMeta.nodeStyles[key]?.note
    return note && <NoteMarker note={note} name={name} zh={isZh} edit={readOnly ? undefined : trigger =>
      setActionModal({ kind: 'editNote', source, nodeKey: key, name, initialNote: note }, trigger)} />
  }
  const [jumpId, setJumpId] = useState(locateTodoId)
  const jumpTodo = jumpId ? state.todos.find(t => t.id === jumpId && t.projectId === project.id &&
    t.target?.spaceId === state.spaceId && t.target.projectId === project.id) : undefined
  const [reconnecting, setReconnecting] = useState(false)
  const [located, setLocated] = useState<TodoChoice | null>(null)
  const [todoChoice, setTodoChoice] = useState<TodoChoice | null>(null)
  const [todoListKey, setTodoListKey] = useState<string | null>(null)
  const addLinkedTodo = (folderId: string, relPath: string[], kind: 'file' | 'folder') => {
    if (readOnly || busy || reconnecting || !access.current.has(folderId)) return
    setJumpId(undefined)
    setTodoListKey(null)
    setTodoChoice({ draftId: crypto.randomUUID(), folderId, relPath, kind, revision: state.revision })
  }
  const [onlyTodosMode, setOnlyTodosMode] = useState(false)
  const [activeTopicId, setActiveTopicId] = useState<string | null>(null)
  const activeTopic = canvasMeta.topics.find(topic => topic.id === activeTopicId)
  const [pickerId, setPickerId] = useState<string | null>(null)
  const pickerCard = canvasMeta.freeCards.find(c => c.kind === 'reference' && c.id === pickerId)
  const availableRoots = project.folders.filter(f => f.status === 'available' && dirEntriesMap[f.id + '::'] &&
    !Object.keys(loadingNodes).some(key => key.startsWith(f.id + '::')))
  const [canvasToast, setCanvasToast] = useState<string | null>(null)
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  // 画布多选、目录拖放和独立卡片拖动
  const [selectedItems, setSelectedItems] = useState<SelectedCanvasItem[]>([])
  const [draggingItems, setDraggingItems] = useState<SelectedCanvasItem[]>([])
  const [dropTargetKey, setDropTargetKey] = useState<string | null>(null)
  const [draggingCard, setDraggingCard] = useState<{
    id: string
    startX: number
    startY: number
    origX: number
    origY: number
    revision: number
  } | null>(null)

  const selectedKeySet = useMemo(() => new Set(selectedItems.map(i => i.key)), [selectedItems])

  const toggleMultiSelect = (
    item: SelectedCanvasItem,
    e: { metaKey?: boolean; ctrlKey?: boolean; shiftKey?: boolean },
    siblingList?: SelectedCanvasItem[],
  ): boolean => {
    if (e.metaKey || e.ctrlKey) {
      setSelectedItems(prev => {
        const exists = prev.some(i => i.key === item.key)
        return exists ? prev.filter(i => i.key !== item.key) : [...prev, item]
      })
      return true
    }
    if (e.shiftKey && siblingList && siblingList.length > 0 && selectedItems.length > 0) {
      const anchor = selectedItems[selectedItems.length - 1]!
      const idxA = siblingList.findIndex(s => s.key === anchor.key)
      const idxB = siblingList.findIndex(s => s.key === item.key)
      if (idxA >= 0 && idxB >= 0) {
        const [lo, hi] = idxA <= idxB ? [idxA, idxB] : [idxB, idxA]
        const slice = siblingList.slice(lo, hi + 1)
        setSelectedItems(slice)
        return true
      }
    }
    if (selectedItems.length > 0) {
      setSelectedItems([item])
    }
    return false
  }

  const filesOnly = (items: SelectedCanvasItem[]) => items.length > 0 && items.length <= 100 &&
    items.every(i => i.kind === 'file' && i.relPath.length && access.current.has(i.folderId))
  const fileSources = (items: SelectedCanvasItem[]) => items.map(({ folderId, relPath }) => ({
    projectId: project.id, folderId, relPath,
  }))
  const performBatchMove = (items: SelectedCanvasItem[], folderId: string, relPath: string[]) => {
    if (!filesOnly(items) || busy || !canManageOriginals) return
    transfer.start({ sources: fileSources(items), prepared: references.prepare(items), destination: { projectId: project.id, folderId, relPath } })
  }

  // null 表示该原件正在重新核实。期间单击与缩略图都不能按同一路径重新取得旧流。
  const previewProofs = useRef(new Map<string, HubResolvedTarget | null>())
  // 目录项通常没有 ID。定位回执持有原记录，用户下一步操作仍须核实这份记录。
  const locatedFile = useRef<HubResolvedTarget | undefined>(undefined)
  const expiredProofs = useRef(new WeakSet<HubResolvedTarget>())
  const requiredRecord = (key: string) => {
    const proof = locatedFile.current
    if (proof && nodeKey(proof.folderId, proof.relPath) === key) return proof
    const old = previewProofs.current.get(key)
    return old && expiredProofs.current.has(old) ? old : undefined
  }
  useLayoutEffect(() => {
    for (const [key, proof] of previewProofs.current) {
      if (proof && (proof.revision === state.revision || expiredProofs.current.has(proof))) continue
      previewProofs.current.delete(key)
      if (!proof && previewTarget?.kind === 'file' && nodeKey(previewTarget.folderId, previewTarget.entry.relPath) === key) {
        clearPreview()
      }
    }
  }, [state.revision])
  const external = useExternalActions({
    session, spaceId: state.spaceId, projectId: project.id, revision: state.revision, zh: isZh, access,
    invalidate: invalidateRoot, preview: (folderId, entry) => selectFileAndPreview(folderId, entry),
    fileBinding: ({ folderId, relPath }) => {
      const key = nodeKey(folderId, relPath)
      const opening = openingFile.current
      if (opening?.key === key && opening.seq === previewReqSeq.current) {
        return opening.proof.then(proof => opening.seq === previewReqSeq.current ? proof : null, () => null)
      }
      const checked = previewProofs.current.get(key)
      if (checked === null) return null
      const linked = requiredRecord(key)
      if (linked) {
        const grant = access.current.get(folderId)
        const current = () => !!grant && access.current.get(folderId) === grant && requiredRecord(key) === linked
        return hubTargetResolve(session, {
          spaceId: state.spaceId, projectId: project.id, folderId, kind: 'file', expectedRevision: state.revision,
          selector: { by: 'record', stableId: linked.stableId },
        }).then(proof => current() && nodeKey(folderId, proof.relPath) === key ? proof : null, err => {
          if (current()) invalidateRoot(folderId, errorCode(err))
          return null
        })
      }
      const cached = previewCacheRef.current.get(key)
      if (cached) return cached.proof ?? null
      if (previewData && nodeKey(previewData.reply.folderId, previewData.reply.relPath) === key) return previewData.proof ?? null
      if (previewRead.current?.kind === 'file' && previewRead.current.key === key && (previewLoading || previewError)) return null
      return checked
    },
    expire: ({ folderId, relPath }) => {
      const key = nodeKey(folderId, relPath)
      external.previews.expire(key)
      previewProofs.current.set(key, null)
      previewCacheRef.current.delete(key)
      setThumbImages(prev => { const next = { ...prev }; delete next[key]; return next })
      if (previewTarget?.kind === 'file' && nodeKey(previewTarget.folderId, previewTarget.entry.relPath) === key) {
        ++previewReqSeq.current
        setPreviewData(null)
        setPreviewError(null)
        setPreviewLoading(true)
      }
    },
    refresh: (old, next) => {
      const { folderId, relPath } = next
      if (next.kind === 'folder') {
        void loadDirNode(folderId, relPath)
        if (previewTarget?.kind === 'folder' && previewTarget.folderId === folderId &&
            nodeKey(folderId, previewTarget.relPath) === nodeKey(folderId, relPath)) loadFolderSummary(folderId, relPath)
        return
      }
      const previous = nodeKey(folderId, old.relPath)
      const current = nodeKey(folderId, relPath)
      external.previews.expire(previous)
      external.previews.expire(current)
      if (previous !== current) external.previews.forget(previous)
      previewProofs.current.delete(previous)
      previewProofs.current.set(current, next)
      previewCacheRef.current.delete(previous)
      previewCacheRef.current.delete(current)
      setThumbImages(prev => { const map = { ...prev }; delete map[previous]; delete map[current]; return map })
      const parent = relPath.slice(0, -1)
      const name = relPath.at(-1)!
      if (previous !== current) {
        setSelectedItems(items => items.filter(item => item.key !== previous && item.key !== current))
        const oldParent = old.relPath.slice(0, -1)
        if (nodeKey(folderId, oldParent) !== nodeKey(folderId, parent)) void loadDirNode(folderId, oldParent)
      }
      void loadDirNode(folderId, parent, showHiddenFiles, false, { includeName: name })
      if (previewTarget?.folderId !== folderId) return
      if (previewTarget.kind === 'folder') {
        if (nodeKey(folderId, previewTarget.relPath) === nodeKey(folderId, parent)) loadFolderSummary(folderId, parent)
        return
      }
      if (nodeKey(folderId, previewTarget.entry.relPath) !== previous) return
      const entry = { ...previewTarget.entry, name, relPath, proof: next, expectedCatalogRevision: undefined }
      setPreviewTarget({ folderId, kind: 'file', entry })
      setSelectedFile(prev => prev && nodeKey(prev.folderId, prev.entry.relPath) === previous ? { folderId, entry } : prev)
      loadFilePreview(folderId, entry)
    },
  })
  const performBatchCopy = (items: SelectedCanvasItem[], mode: 'name' | 'fullPath' | 'relativePath') =>
    external.copy(items, mode === 'name' ? 'copyName' : mode === 'relativePath' ? 'copyRelativePath' : 'copyPath')

  const performBatchPatchMeta = async (keys: string[], patch: Partial<HubCanvasNodeMeta>) => {
    const nextStyles = { ...canvasMeta.nodeStyles }
    for (const k of keys) {
      nextStyles[k] = { ...getNodeMeta(canvasMeta, k), ...patch }
    }
    if (!await persistCanvasMeta({ ...canvasMeta, nodeStyles: nextStyles })) return
    showToast(isZh ? `已批量更新 ${keys.length} 项` : `Updated ${keys.length} items`)
  }

  const performBatchAddToInbox = (items: SelectedCanvasItem[]) => { void inbox.verify(items) }

  const startDragItems = (e: React.DragEvent, item: SelectedCanvasItem) => {
    if (busy || readOnly || !access.current.has(item.folderId)) {
      e.preventDefault()
      return
    }
    const batch =
      selectedItems.length > 1 && selectedKeySet.has(item.key)
        ? selectedItems
        : [item]
    if (batch.length > 100) {
      e.preventDefault()
      showToast(isZh ? '每批最多处理 100 项' : 'Select up to 100 items')
      return
    }
    setDraggingItems(batch)
    references.begin(batch)
    e.dataTransfer.effectAllowed = canManageOriginals && filesOnly(batch) ? 'all' : 'link'
    if (canManageOriginals && item.relPath.length) e.dataTransfer.setData('application/x-folderweave-items', '1')
    if (canManageOriginals) e.dataTransfer.setData('text/plain', batch.map(i => i.name).join('\n'))
    else e.dataTransfer.setData('application/x-folderweave-reference', '1')
  }

  const finishDrag = () => {
    transfer.leave()
    references.end()
    setDraggingItems([])
    setDropTargetKey(null)
  }

  const handleFolderDragOver = (e: React.DragEvent, targetKey: string) => {
    if (!canManageOriginals || busy || (!filesOnly(draggingItems) && !inboxSources(inbox.dragged()).length)) return
    e.preventDefault()
    e.stopPropagation()
    const mode = dragChoice(e)
    e.dataTransfer.dropEffect = mode ?? 'copy'
    const label = moveTargets.find(t => t.key === targetKey)?.label
    const action = mode === 'move' ? (isZh ? '移动' : 'Move') : mode === 'copy' ? (isZh ? '复制' : 'Copy')
      : (isZh ? '复制或移动' : 'Copy or move')
    transfer.hint(e, action + ' → ' + (label ?? (isZh ? '此目录' : 'This folder')))
    if (dropTargetKey !== targetKey) setDropTargetKey(targetKey)
  }

  const handleFolderDrop = (
    e: React.DragEvent, folderId: string, relPath: string[], _label: string,
  ) => {
    e.preventDefault()
    e.stopPropagation()
    const fromInbox = inboxSources(inbox.dragged())
    const prepared = references.pendingSources()
    finishDrag()
    inbox.end()
    if (!canManageOriginals || busy || !access.current.has(folderId)) return
    const destination = { projectId: project.id, folderId, relPath }
    const hint = dragChoice(e)
    if (fromInbox.length) transfer.start({ sources: fromInbox, destination, hint })
    else if (prepared && filesOnly(draggingItems)) transfer.start({ sources: fileSources(draggingItems), destination, hint, prepared })
  }

  const openItemContextMenu = (
    e: React.MouseEvent<HTMLElement>,
    item: SelectedCanvasItem,
    entry?: HubDirEntry,
    trigger: HTMLElement = e.currentTarget,
  ) => {
    e.preventDefault()
    e.stopPropagation()
    if (selectedItems.length > 1 && selectedKeySet.has(item.key)) {
      setCtxMenu({
        trigger,
        x: e.clientX,
        y: e.clientY,
        items: buildBatchContextMenu(selectedItems, {
          ...ctxHandlers,
          onBatchMove: performBatchMove,
          onBatchCopy: (items, mode) => void performBatchCopy(items, mode),
          onBatchPatchMeta: performBatchPatchMeta,
        }),
      })
      return
    }
    setCtxMenu({
      trigger,
      x: e.clientX,
      y: e.clientY,
      items:
        item.kind === 'folder' || !entry
          ? buildFolderContextMenu(item.folderId, item.relPath, item.name, ctxHandlers)
          : buildFileContextMenu(item.folderId, entry, ctxHandlers),
    })
  }

  // Free Canvas Card pointer drag repositioning
  useEffect(() => {
    if (!draggingCard) return
    let moved: HubProjectCanvasMeta | null = null
    const onMove = (e: PointerEvent) => {
      const dx = Math.round((e.clientX - draggingCard.startX) / zoom)
      const dy = Math.round((e.clientY - draggingCard.startY) / zoom)
      const nextX = draggingCard.origX + dx
      const nextY = draggingCard.origY + dy
      moved = {
        ...canvasMeta,
        freeCards: canvasMeta.freeCards.map(c => (c.id === draggingCard.id ? { ...c, x: nextX, y: nextY } : c)),
      }
      setDragPreview(moved)
    }
    const onUp = () => {
      setDraggingCard(null)
      setDragPreview(null)
      if (moved) void persistCanvasMeta(moved, draggingCard.revision)
    }
    const cancel = () => { setDragPreview(null); setDraggingCard(null) }
    window.addEventListener('pointercancel', cancel)
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onUp)
    return () => {
      window.removeEventListener('pointercancel', cancel)
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draggingCard, zoom, project.id, readOnly])

  const showToast = (msg: string) => {
    setCanvasToast(msg)
    if (toastTimerRef.current) clearTimeout(toastTimerRef.current)
    toastTimerRef.current = setTimeout(() => setCanvasToast(null), 2400)
  }

  // 最近访问写入会推进空间修订，等它结束后再进入真实文件操作。
  const transferEnabled = canManageOriginals && !readOnly && !opening
  const transfer = useCanvasTransfer({
    session, state, projectId: project.id, epoch: inboxEpoch, enabled: transferEnabled,
    zh: isZh, apply: onApplyTransfer, toast: showToast, allowed: id => access.current.has(id),
    done: () => { setSelectedItems([]); setSelectedFile(null); clearPreview() },
  })
  useEffect(() => {
    if (!openHistory || !transferEnabled) return
    openHistory()
    void transfer.history()
  }, [openHistory, transferEnabled])
  const committed = useMemo(() => project.canvasMeta ?? emptyCanvasMeta(), [project.canvasMeta])
  const history = useCanvasHistory(session, project.id, committed, state.revision, readOnly ? undefined : onSaveCanvasMeta,
    invalidateRoot, () => showToast(isZh ? '无法核实原节点，请刷新后再试' : 'Cannot verify the previous node'))
  const persistCanvasMeta = history.commit
  const orderKeys = useRef(new Map<string, string>())
  const [orderPage, setOrderPage] = useState<BranchQuery | null>(null)
  const [share, setShare] = useState<CanvasShareCapture>()
  const shareTrigger = useRef<HTMLButtonElement>(null)
  const subpage = !!transfer.page || !!orderPage || !!share
  const orderExpired = !!orderPage && (state.revision !== orderPage.expectedRevision || readOnly ||
    blocked[orderPage.folderId] !== undefined || !!committed.omittedOrderFolders?.includes(orderPage.folderId) ||
    !project.folders.some(f => f.id === orderPage.folderId && f.status === 'available'))
  useLayoutEffect(() => {
    if (orderPage && (orderPage.projectId !== project.id || orderPage.spaceId !== state.spaceId)) setOrderPage(null)
  }, [orderPage, project.id, state.spaceId])
  const annotations = useNodeAnnotations(actionModal, session, state.spaceId, project.id, modalRevision.current,
    access, canvasMeta, displayMeta, invalidateRoot, persistCanvasMeta)
  const relations = useCanvasRelations(session, state.spaceId, project, committed, state.revision,
    busy || readOnly || history.restoring, persistCanvasMeta, invalidateRoot)

  const moveForSearch = useCallback((next: { x: number; y: number }, scale: number) => {
    if (wheelCommitTimerRef.current !== null) window.clearTimeout(wheelCommitTimerRef.current)
    if (transformRafRef.current !== null) window.cancelAnimationFrame(transformRafRef.current)
    transformRafRef.current = null
    setPan(next)
    setZoom(scale)
  }, [])
  const selectedHit = useMemo(() => canvasSelection(searchJump, {
    project, state, meta: committed, listings: dirEntriesMap, loading: loadingNodes, batches: relationTargets.batches,
  }), [searchJump, project, state, committed, dirEntriesMap, loadingNodes, relationTargets.batches])
  const find = useCanvasFind({
    project, state, meta: displayMeta, listings: dirEntriesMap, loading: loadingNodes, batches: relationTargets.batches,
  }, {
    session, searchSpace, selection: selectedHit, invalidate: invalidateRoot, zh: isZh, enabled: !external.choosing && viewMode === 'canvas' && !findSuspended && !subpage,
    blocked: !!(actionModal || ctxMenu || todoChoice || pickerId || reconnecting || relations.draft),
    stage: stageRef, livePan: livePanRef, liveZoom: liveZoomRef, move: moveForSearch,
  })
  const pageEpoch = useRef(0)
  const navigation = useCanvasNavigation({
    spaceId: state.spaceId, projectId: project.id, title: project.name, zh: isZh, readOnly,
    stage: stageRef, viewport: viewportRef, pan: livePanRef, zoom: liveZoomRef, move: moveForSearch, notify: showToast,
    enabled: viewMode === 'canvas', finding: find.open, preview: previewMode === 'open' || previewMode === 'wide',
    blocked: !!(external.choosing || subpage || findSuspended || actionModal || ctxMenu || todoChoice || pickerId || reconnecting || relations.draft),
    allowed: id => access.current.has(id),
    snapshot: { selectedItems, focusedCard, selectedFile, expandedNodes, previewTarget, onlyTodosMode, pageEpoch: pageEpoch.current },
    restore: saved => {
      // 更换或刷新已加载的页后，原路径可能对应另一件原件。只恢复导航视口。
      if (saved.pageEpoch !== pageEpoch.current) {
        setSelectedItems([])
        setSelectedFile(null)
        setFocusedCard(null)
        clearPreview()
        return
      }
      setSelectedItems(saved.selectedItems)
      setSelectedFile(saved.selectedFile)
      setFocusedCard(saved.focusedCard)
      setExpandedNodes(saved.expandedNodes)
      setPreviewTarget(saved.previewTarget)
      setOnlyTodosMode(saved.onlyTodosMode)
      setPreviewMode('closed')
    },
    enter: ({ folderId, relPath, name }) => {
      setExpandedNodes(prev => ({ ...prev, [nodeKey(folderId, relPath)]: true }))
      ensureListing(folderId, relPath)
      setSelectedItems([])
      setSelectedFile(null)
      setOnlyTodosMode(false)
      clearPreview()
      setPreviewTarget({ kind: 'folder', folderId, relPath, name })
      setFocusedCard(relPath.length ? 'node:' + nodeKey(folderId, relPath) : 'folder:' + folderId)
    },
    choose: el => {
      const [folderId, ...relPath] = JSON.parse(el.dataset.navPath!) as string[]
      if (!folderId || !access.current.has(folderId)) return
      setSelectedFile(null)
      if (el.dataset.navFolder) selectFolderTarget(folderId, relPath, el.dataset.navFolder)
      else {
        const entry = dirEntriesMap[nodeKey(folderId, relPath.slice(0, -1))]?.entries.find(row => row.name === relPath.at(-1))
        if (!entry) return
        setSelectedFile({ folderId, entry })
        setFocusedCard('node:' + nodeKey(folderId, relPath))
        setPreviewTarget({ kind: 'file', folderId, entry })
        if (previewMode === 'open' || previewMode === 'wide') loadFilePreview(folderId, entry)
      }
    },
  })
  // 从统一检索、待办或收集箱跨分支跳转时，原聚焦范围不应遮住目标。
  useLayoutEffect(() => { if (searchJump || inboxJump || locateTodoId) navigation.clear() }, [searchJump, inboxJump, locateTodoId])
  const scope = navigation.current
  const { workspace, exclusive } = useProjectPreviewFocus(
    previewMode === 'open' || previewMode === 'wide',
    previewTarget ? [previewTarget.folderId, ...(previewTarget.kind === 'file' ? previewTarget.entry.relPath : previewTarget.relPath)] : undefined,
    !find.open && !subpage && viewMode !== 'detail',
  )
  const outlineOpen = outlinePreference && !find.open && !scope && !exclusive
  const activeTopicNodes = new Set(canvasMeta.freeCards.filter(c => c.kind === 'reference' &&
    (c.topicKey === 'card:' + activeTopicId || c.topicKey === 'topic:' + activeTopicId))
    .map(c => relationTargets.keys.get('target:' + c.reference?.stableId)))
  const patchNodeMeta = (key: string, patch: Partial<HubCanvasNodeMeta>, revision = state.revision) => {
    const prev = getNodeMeta(canvasMeta, key)
    const nextMeta: HubProjectCanvasMeta = {
      ...canvasMeta,
      nodeStyles: {
        ...canvasMeta.nodeStyles,
        [key]: { ...prev, ...patch },
      },
    }
    return persistCanvasMeta(nextMeta, revision)
  }

  const visibilitySnapshot = useRef<{ projectId: string; revision: number; epoch: number } | undefined>(undefined)
  useLayoutEffect(() => {
    visibilitySnapshot.current = { projectId: project.id, revision: state.revision, epoch: inboxEpoch }
    return () => { visibilitySnapshot.current = undefined }
  }, [project.id, state.revision, inboxEpoch])

  function storedVisibility(key: string, visibility: ShareVisibility, snapshot = visibilitySnapshot.current) {
    if (!snapshot || snapshot !== visibilitySnapshot.current || readOnly || busy || sourceBlocked) return
    const [type, id] = key.split(':')
    const pairedTopic = committed.topics.some(topic => topic.id === id) &&
      committed.freeCards.some(card => card.kind === 'topic' && card.id === id)
    const keys = pairedTopic ? [key, (type === 'card' ? 'topic:' : 'card:') + id] : [key]
    const nodeStyles = { ...committed.nodeStyles }
    for (const nodeKey of keys) nodeStyles[nodeKey] = { ...getNodeMeta(committed, nodeKey), visibility }
    void persistCanvasMeta({ ...committed, nodeStyles }, snapshot.revision)
  }

  async function setDirectoryVisibility(source: ReferenceSource, visibility: ShareVisibility) {
    if (readOnly || busy || sourceBlocked || pendingRoots.has(source.folderId)) return
    const snapshot = visibilitySnapshot.current
    if (!snapshot || snapshot.projectId !== project.id || snapshot.revision !== state.revision || snapshot.epoch !== inboxEpoch)
      return
    const { folderId, relPath, kind } = source
    const accessToken = access.current.get(folderId)
    if (!accessToken) return
    const key = nodeKey(folderId, relPath)
    const parent = relPath.length ? nodeKey(folderId, relPath.slice(0, -1)) : undefined
    const entry = parent ? dirEntriesMap[parent]?.entries.find(row => row.name === relPath.at(-1) && row.kind === kind) : undefined
    const oldId = displayMeta.nodeStyles[key]?.target?.stableId ?? entry?.stableId
    const active = () => visibilitySnapshot.current === snapshot && access.current.get(folderId) === accessToken
    try {
      const target = await hubTargetResolve(session, { spaceId: state.spaceId, projectId: project.id,
        expectedRevision: snapshot.revision, folderId, kind,
        selector: oldId ? { by: 'record', stableId: oldId } : { by: 'entry', relPath } })
      if (!active()) return
      if (JSON.stringify(target.relPath) !== JSON.stringify(relPath)) throw { code: 'IDENTITY_CHANGED' }
      const styles = { ...committed.nodeStyles }
      const stableKey = 'target:' + target.stableId
      const { spaceId, projectId, stableId, catalogRevision } = target
      styles[stableKey] = { ...defaultNodeMeta(), ...styles[stableKey],
        target: { spaceId, projectId, folderId, stableId, kind, catalogRevision }, visibility }
      if (styles[key]?.visibility) styles[key] = { ...styles[key], visibility: undefined }
      await persistCanvasMeta({ ...committed, nodeStyles: styles }, snapshot.revision)
    } catch (error) {
      if (!active()) return
      if (errorCode(error) === 'STALE_SESSION') onShareExpired?.()
      else if (errorCode(error) === 'STALE_REVISION') onShareStale?.()
      else showToast(isZh ? '文件身份无法核实，请刷新后重试。' : 'The file could not be verified. Refresh and try again.')
    }
  }

  function openShareVisibilityMenu(event: React.MouseEvent<HTMLElement>, key: string) {
    if (readOnly || busy || sourceBlocked) return
    event.preventDefault()
    event.stopPropagation()
    const snapshot = visibilitySnapshot.current
    setCtxMenu({
      trigger: event.currentTarget, x: event.clientX, y: event.clientY,
      items: [shareVisibilityMenu(isZh, canvasMeta.nodeStyles[key]?.visibility, false,
        value => { if (snapshot) storedVisibility(key, value, snapshot) })],
    })
  }

  const moveTargets = useMemo(() => {
    const targets: Array<{ folderId: string; relPath: string[]; label: string; key: string }> = []
    for (const f of project.folders) {
      if (f.status !== 'available') continue
      const rk = nodeKey(f.id, [])
      const rootName = project.folders.some(other => other.id !== f.id && other.name === f.name)
        ? '#' + transfer.roots.shortId(f.id) + ' · ' + f.name : f.name
      targets.push({ folderId: f.id, relPath: [], label: rootName, key: rk })
      for (const listing of Object.values(dirEntriesMap)) {
        if (listing.folderId !== f.id) continue
        for (const e of listing.entries) {
          if (e.kind === 'folder') {
            targets.push({
              folderId: f.id,
              relPath: e.relPath,
              label: [rootName, ...e.relPath].join(' / '),
              key: nodeKey(f.id, e.relPath),
            })
          }
        }
      }
    }
    return targets
  }, [project.folders, dirEntriesMap, transfer.roots])

  const mediaCandidates = useMemo(() => {
    if (actionModal?.kind !== 'pickMedia') return []
    const imgExts = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp', 'avif', 'heic', 'svg'])
    const vidExts = new Set(['mp4', 'mov', 'm4v', 'webm'])
    const targetSet = actionModal.mediaType === 'image' ? imgExts : vidExts
    const seen = new Set<string>()
    const out: Array<{ folderId: string; entry: HubDirEntry }> = []
    for (const [k, reply] of Object.entries(dirEntriesMap)) {
      const fid = k.split('::')[0]!
      for (const entry of reply.entries) {
        if (entry.kind !== 'file') continue
        if (!targetSet.has(entry.ext.toLowerCase())) continue
        const ek = nodeKey(fid, entry.relPath)
        if (seen.has(ek)) continue
        seen.add(ek)
        out.push({ folderId: fid, entry })
      }
    }
    return out
  }, [actionModal, dirEntriesMap])


  // 每次只处理当前页下一层。折叠、换页或换修订时停掉队列，已发出的读取沿用目录票据校验。
  const expanding = useRef<{ folderId: string; relPath: string[] } | undefined>(undefined)
  const stopExpansionUnder = (folderId: string, relPath: string[]) => {
    const active = expanding.current
    if (active?.folderId === folderId && relPath.every((part, i) => active.relPath[i] === part)) {
      expanding.current = undefined
    }
  }
  useLayoutEffect(() => () => { expanding.current = undefined }, [project.id, session, state.revision, showHiddenFiles, viewMode])
  const expandAllUnderFolder = async (folderId: string, relPath: string[]) => {
    const key = nodeKey(folderId, relPath)
    setExpandedNodes(prev => ({ ...prev, [key]: true }))
    const read = ensureListing(folderId, relPath)
    const ticket = { folderId, relPath }
    expanding.current = ticket
    const data = await read
    if (!data || expanding.current !== ticket || !access.current.has(folderId)) return
    // includeName 为定位补入的第 201 项不属于当前页。
    const children = data.entries.slice(0, folderPageSize).filter(entry => entry.kind === 'folder')
    // 等待中的父页可能已更新快照，旧渲染闭包里的同名子页随之作废。
    const changed = data.page && data.page.snapshotId !== dirEntriesMap[key]?.page?.snapshotId
    const worker = async () => {
      while (expanding.current === ticket && access.current.has(folderId)) {
        const entry = children.shift()
        if (!entry) break
        const child = nodeKey(folderId, entry.relPath)
        setExpandedNodes(prev => ({ ...prev, [child]: true }))
        if (changed) await loadDirNode(folderId, entry.relPath)
        else await ensureListing(folderId, entry.relPath)
      }
    }
    await Promise.all([worker(), worker()])
    if (expanding.current === ticket) expanding.current = undefined
  }

  const createFreeCard = (card: Omit<HubCanvasFreeCard, 'id' | 'createdAt'>, revision = state.revision) => {
    const nextCard: HubCanvasFreeCard = {
      ...card,
      id: makeLocalId('card'),
      createdAt: Date.now(),
    }
    return persistCanvasMeta({
      ...canvasMeta,
      freeCards: [...canvasMeta.freeCards, nextCard],
    }, revision)
  }

  const viewportPoint = (clientX?: number, clientY?: number) => {
    const rect = viewportRef.current?.getBoundingClientRect()
    const canvasArea = stageRef.current?.querySelector('.hub-pcanvas-canvas-area')?.getBoundingClientRect()
    const stage = canvasArea?.width && canvasArea?.height ? canvasArea : stageRef.current?.getBoundingClientRect()
    const spread = (canvasMeta.freeCards.length % 5) * 24
    const scale = liveZoomRef.current
    return {
      x: Math.round(((clientX ?? (stage?.left ?? 0) + (stage?.width ?? 0) / 2) - (rect?.left ?? 0)) / scale -
        (clientX === undefined ? 112 - spread : 0)),
      y: Math.round(((clientY ?? (stage?.top ?? 0) + (stage?.height ?? 0) / 2) - (rect?.top ?? 0)) / scale -
        (clientY === undefined ? 65 - spread : 0)),
    }
  }

  useCanvasPaste(stageRef, viewMode === 'canvas' && !subpage && !readOnly && !busy && !actionModal && !relations.draft,
    isZh, viewportPoint, card => createFreeCard(card), showToast)

  const references = useReferenceActions(session, state.spaceId, project.id, state.revision, canvasMeta, access,
    busy || readOnly || history.restoring, isZh, persistCanvasMeta, invalidateRoot, showToast, viewportPoint,
    (id, origin) => {
      if (origin === 'menu') {
        navigation.clear()
        setSelectedItems([])
        setSelectedFile(null)
        clearPreview()
        setFocusedCard('card:' + id)
      } else setPreviewMode('closed')
      setViewMode('canvas')
      panCanvasToNode('card:' + id, origin === 'menu', origin !== 'topic' && viewMode === 'canvas')
    })
  const inbox = useInbox({
    transfer: canManageOriginals ? items => transfer.start({ sources: inboxSources(items) }) : undefined,
    session, state, project, zh: isZh, busy, readOnly, epoch: inboxEpoch, save: saveInbox,
    refresh: onRefreshFolders, jump: onInboxJump, invalidate: invalidateRoot,
    showCanvas: () => { setViewMode('canvas'); setPreviewMode('closed'); setOutlineOpen(false) },
  })
  const capture = useInboxCapture(inbox, draggingItems, finishDrag, references.pendingSources)
  // 画布图层本身不接收指针。只认空白画布舞台（外层 stage 或内部 canvas-area），绝不接管档案带、子控件或外部拖放。
  const isCanvasBlankTarget = (e: React.DragEvent) =>
    e.target === e.currentTarget ||
    (e.target instanceof HTMLElement && e.target.classList.contains('hub-pcanvas-canvas-area'))
  const [pageDrag, dragPage] = useState<{id:string;token:string}>()
  const knowledgeType = 'application/x-folderweave-knowledge'
  const canDropPage = (e: React.DragEvent) => isCanvasBlankTarget(e) && !scope && !find.open &&
    actionModal?.kind === 'pickKnowledge' && !busy && !readOnly && !subpage && !history.restoring &&
    !relations.draft && !!pageDrag && knowledge.has(pageDrag.id)
  const pinPage = async (page: HubState['knowledgePages'][number], x:number, y:number) => {
    if (!await createFreeCard({
      kind: 'knowledge', title: '', content: '', color: '#6366f1', refKnowledgeId: page.id, x, y,
    }, modalRevision.current)) return false
    showToast(isZh ? `已关联知识库页面「${page.title}」` : `Pinned "${page.title}"`)
    return true
  }
  const blankReference = (e: React.DragEvent) => isCanvasBlankTarget(e) && !scope && !find.open &&
    !busy && !readOnly && !actionModal && !relations.draft && !subpage && !history.restoring &&
    !!references.pendingSources()?.valid()
  const topicDrop = (key: string) => {
    const handlers = inbox.target(key, setDropTargetKey, references.target(key, setDropTargetKey))
    return { ...handlers,
      onDragLeave: () => { handlers.onDragLeave(); transfer.leave() },
      onDragOver: (e: React.DragEvent) => {
        handlers.onDragOver(e)
        if (e.defaultPrevented) {
          const label = key.startsWith('topic:') ? canvasMeta.topics.find(t => 'topic:' + t.id === key)?.name
            : canvasMeta.freeCards.find(c => 'card:' + c.id === key)?.title
          transfer.hint(e, (isZh ? '引用 → ' : 'Reference → ') + label)
        }
      },
    }
  }
  const originalShortcut = (e: Pick<KeyboardEvent, 'key'|'altKey'|'metaKey'|'ctrlKey'|'shiftKey'>) =>
    !e.shiftKey && !e.altKey && e.key === 'F2' && !e.metaKey && !e.ctrlKey ? 'rename'
      : !e.shiftKey && !e.altKey && e.key === 'Backspace' && (e.metaKey || e.ctrlKey) ? 'trash' : undefined
  const openOriginal = (action: OriginalOperation, folderId: string, entry: HubDirEntry) => {
    if (busy || readOnly || !canManageOriginals || entry.kind !== 'file' || !entry.relPath.length ||
        !access.current.has(folderId) || subpage || reconnecting || relations.draft || actionModal) return
    if ((entry.sizeBytes ?? 0) > 64 * 1024 * 1024) {
      showToast(isZh ? '仅支持不超过 64 MiB 的普通文件' : 'Only regular files up to 64 MiB are supported.')
      return
    }
    const binding = external.fileBinding({folderId,kind:'file',relPath:entry.relPath})
    void transfer.startOriginal(action,folderId,entry.relPath,binding)
  }
  const nodeShortcut = (e: React.KeyboardEvent, item: SelectedCanvasItem, entry?: HubDirEntry) => {
    const operation = originalShortcut(e)
    if (operation && e.currentTarget === e.target && !e.defaultPrevented && !e.nativeEvent.isComposing &&
        e.keyCode !== 229 && !e.repeat && !findSuspended && !ctxMenu && !todoChoice && !external.choosing) {
      e.preventDefault()
      if (entry && selectedItems.length < 2) openOriginal(operation,item.folderId,entry)
      return
    }
    if (e.currentTarget === e.target && e.key === 'Enter' && entry?.kind === 'file' && !e.defaultPrevented &&
        !e.nativeEvent.isComposing && e.keyCode !== 229 && !e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey &&
        !actionModal && !findSuspended && !relations.draft?.picking && !reconnecting) {
      e.preventDefault()
      if (!e.repeat) external.file(item.folderId, entry, 'openPreferred')
      return
    }
    if (readOnly || busy || actionModal || findSuspended || e.nativeEvent.isComposing || e.keyCode === 229 ||
      e.altKey || e.metaKey || e.ctrlKey || e.shiftKey || !['r', 'e'].includes(e.key.toLowerCase())) return
    e.preventDefault()
    e.stopPropagation()
    if (e.key.toLowerCase() === 'e') {
      if (access.current.has(item.folderId)) setActionModal({
        kind: 'editNote', source: item, nodeKey: item.key, name: item.name, initialNote: getNodeMeta(displayMeta, item.key).note,
      }, e.currentTarget as HTMLElement)
      return
    }
    const trigger = e.currentTarget as HTMLElement
    const { left, bottom } = trigger.getBoundingClientRect()
    const sources = selectedItems.length > 1 && selectedKeySet.has(item.key) ? selectedItems : [item]
    const stage = stageRef.current
    const canvasArea = stage?.querySelector<HTMLElement>('.hub-pcanvas-canvas-area')
    const scroller = canvasArea && canvasArea.contains(trigger) && (canvasArea.scrollLeft || canvasArea.scrollTop)
      ? canvasArea
      : stage?.contains(trigger) && (stage.scrollLeft || stage.scrollTop)
        ? stage
        : null
    const focusScroll = scroller ? { stage: scroller, left: scroller.scrollLeft, top: scroller.scrollTop } : undefined
    setCtxMenu({ trigger, focusScroll, x: left, y: bottom, items: buildReferenceChoices(sources, ctxHandlers) })
  }
  const referenceCount = (id: string) => canvasMeta.freeCards.filter(c =>
    c.kind === 'reference' && (c.topicKey === 'card:' + id || c.topicKey === 'topic:' + id)).length
  const dropLabel = <><Link2 size={13} />{isZh ? '添加引用' : 'Add reference'}</>

  const removeFreeCard = (cardId: string) => {
    const hasMembers = canvasMeta.freeCards.some(c => c.topicKey === 'card:' + cardId)
    if (hasMembers && !canvasMeta.topics.some(t => t.id === cardId)) {
      showToast(isZh ? '请先移除主题下的引用' : 'Remove references in this topic first')
      return
    }
    void persistCanvasMeta({
      ...canvasMeta,
      freeCards: canvasMeta.freeCards.filter(c => c.id !== cardId)
        .map(c => c.topicKey === 'card:' + cardId ? { ...c, topicKey: 'topic:' + cardId } : c),
      links: canvasMeta.links.filter(l => l.fromKey !== 'card:' + cardId && l.toKey !== 'card:' + cardId),
    })
  }

  const updateFreeCard = (cardId: string, patch: Partial<HubCanvasFreeCard>, revision: number) => {
    return persistCanvasMeta({
      ...canvasMeta,
      freeCards: canvasMeta.freeCards.map(c => (c.id === cardId ? { ...c, ...patch } : c)),
    }, revision)
  }

  const assignmentTicket = useRef<symbol | undefined>(undefined)
  useLayoutEffect(() => () => { assignmentTicket.current = undefined }, [state.revision])
  // 根菜单可能先于最近访问写入和目录首屏打开，恢复可点时必须使用当前空间修订及目录凭据。
  const branchActions = useRef<Pick<CanvasContextActionHandlers,'onOrder'|'onBatchRename'|'onOpenDelivery'> | null>(null)
  useLayoutEffect(() => {
    branchActions.current = {
      onOpenDelivery: sources => {
        if (busy || opening || subpage || readOnly || sources.some(s => !access.current.has(s.folderId))) return
        onDelivery(sources.map(({folderId, kind, relPath}) => {
          const row = relPath.length ? dirEntriesMap[nodeKey(folderId, relPath.slice(0,-1))]?.entries
            .find(e => e.kind === kind && e.name === relPath.at(-1)) : undefined
          return {folderId, kind, relPath, listedId:row?.stableId, currentId:row?.currentStableId,
            binding:kind==='file' ? external.fileBinding({folderId,kind,relPath}) : undefined}
        }))
      },
      onBatchRename: (folderId, relPath, names) => {
        if (!transferEnabled || busy || subpage || !access.current.has(folderId)) return
        const prior = new Map(dirEntriesMap[nodeKey(folderId, relPath)]?.entries.map(e => [e.name, e.stableId]))
        void transfer.startBatchRename(folderId, relPath, names, row => ({
          listedId: prior.get(row.name),
          preview: external.fileBinding({ folderId, relPath:row.relPath, kind:'file' }),
        }))
      },
      onOrder: (folderId, relPath) => {
        if (readOnly || busy || opening || !access.current.has(folderId) || committed.omittedOrderFolders?.includes(folderId)) return
        setOrderPage({ spaceId: state.spaceId, projectId: project.id, folderId, relPath, expectedRevision: state.revision })
      },
    }
  })
  const ctxHandlers: CanvasContextActionHandlers = {
    onCreateOriginal: (id, path, kind) => void transfer.create(id, path, kind),
    isZh,
    readOnly,
    canManageOriginals,
    onlyTodos: onlyTodosMode,
    pendingAnnotations: pendingRoots,
    meta: displayMeta,
    projectFolders: project.folders,
    moveTargets,
    onToggleOnlyTodos: () => setOnlyTodosMode(v => !v),
    onCreateStickyNote: async (x, y) => {
      if (!await createFreeCard({
        kind: 'note',
        title: isZh ? '画布便笺' : 'Sticky Note',
        content: '',
        color: '#f59e0b',
        x,
        y,
      })) return
      showToast(isZh ? '已在画布添加便笺' : 'Added sticky note')
    },
    onOpenModal: setActionModal,
    onAddLinkedTodo: addLinkedTodo,
    onAssignContact: async (folderId, entry) => {
      const { relPath } = entry
      const token = access.current.get(folderId)
      if (readOnly || busy || !token) return
      const ticket = Symbol()
      assignmentTicket.current = ticket
      const current = () => assignmentTicket.current === ticket && access.current.get(folderId) === token
      const scope = { spaceId: state.spaceId, projectId: project.id, folderId, kind: 'file' as const }
      try {
        const key = nodeKey(folderId, relPath)
        const binding = previewProofs.current.get(key) === null ? null :
          requiredRecord(key) ?? external.fileBinding({ folderId, relPath, kind: 'file' })
        const prior = binding instanceof Promise ? await binding : binding
        if (!current()) return
        if (prior === null) throw { code: 'UNVERIFIED' }
        const id = prior?.stableId ?? entry.stableId
        const proof = await hubTargetResolve(session, {
          ...scope, expectedRevision: state.revision,
          selector: id ? { by: 'record', stableId: id } : { by: 'entry', relPath },
        })
        if (nodeKey(folderId, proof.relPath) !== key ||
            (entry.stableId && entry.stableId !== proof.stableId && entry.stableId !== proof.currentStableId)) {
          throw { code: 'IDENTITY_CHANGED' }
        }
        if (current()) onContacts(undefined, { ...scope, stableId: proof.stableId })
      } catch (err) {
        if (!current()) return
        const code = String(errorCode(err))
        if (folderErrors.has(code) && code !== 'NOT_FOUND') invalidateRoot(folderId, code)
        else showToast(isZh ? '无法核实文件，请刷新目录后再试' : 'Cannot verify file. Refresh the folder.')
      }
    },
    onFocusFolder: (fid, rel, name) => {
      if (viewMode === 'canvas') {
        navigation.enter({ folderId: fid, relPath: rel, name })
      } else {
        browseDirectory(fid, rel)
      }
    },
    onExpandAllFolder: expandAllUnderFolder,
    onPreviewFolder: (fid, rel, name) => selectFolderTarget(fid, rel, name, true),
    onExternal: external.run,
    onPreviewFile: (fid, entry) => selectFileAndPreview(fid, entry),
    onOriginal: openOriginal,
    orderDisabled: history.restoring,
    onBatchRename: (...args) => branchActions.current?.onBatchRename(...args),
    onOrder: (...args) => branchActions.current?.onOrder(...args),
    onPatchNodeMeta: async (key, patch) => {
      if (!await patchNodeMeta(key, patch)) return
      if (patch.hidden !== undefined) {
        showToast(patch.hidden ? (isZh ? '已隐藏（点击顶栏「隐藏文件」可重新显示）' : 'Hidden') : (isZh ? '已取消隐藏' : 'Unhidden'))
      }
    },
    onStartLinkFrom: (id, path, kind) => {
      setPreviewMode('closed')
      setViewMode('canvas')
      relations.start(fileNode(id, path, kind))
    },
    onPullFolderCard: async (fid, rel, name) => {
      if (!await createFreeCard({
        kind: 'pulled',
        title: name,
        content: rel.join(' / '),
        color: '#3b82f6',
        refFolderId: fid,
        refRelPath: rel,
        x: 40 + (canvasMeta.freeCards.length % 4) * 28,
        y: 260 + (canvasMeta.freeCards.length % 3) * 24,
      })) return
      showToast(isZh ? `已拉出「${name}」为独立卡片` : `Pulled "${name}" as card`)
    },
    onMoveItem: (srcFid, srcRel, dstFid, dstRel, hint) => {
      if (!canManageOriginals || busy || !srcRel.length) return
      transfer.start({ hint, prepared: references.prepare([{ folderId: srcFid, relPath: srcRel, kind: 'file' }]),
        sources: [{ projectId: project.id, folderId: srcFid, relPath: srcRel }],
        destination: { projectId: project.id, folderId: dstFid, relPath: dstRel } })
    },
    onAddToCanvas: sources => void references.add(undefined, sources),
    onAddToTopic: (topicId, sources) => void references.add('topic:' + topicId, sources),
    onAddToInbox: sources => { void inbox.verify(sources) },
    onShareVisibility: (target, value) => void setDirectoryVisibility(target, value),
    onOpenDelivery: sources => branchActions.current?.onOpenDelivery(sources),
    onOpenVersions: fid => void onOpenFolderBrowser(project.id, fid),
    onHideExt: async ext => {
      const exists = canvasMeta.hiddenExts.includes(ext)
      const nextExts = exists
        ? canvasMeta.hiddenExts.filter(e => e !== ext)
        : [...canvasMeta.hiddenExts, ext]
      if (!await persistCanvasMeta({ ...canvasMeta, hiddenExts: nextExts })) return
      showToast(exists ? (isZh ? `已恢复显示 .${ext} 文件` : `Unhid .${ext}`) : (isZh ? `已隐藏所有 .${ext} 文件` : `Hid all .${ext}`))
    },
  }

  // Global keyboard shortcuts for Canvas Context Menu actions (Shift+T, Escape, F2, E, L, T, Cmd+Backspace)
  useEffect(() => {
    if (external.choosing || subpage || viewMode === 'detail' || todoChoice || reconnecting || findSuspended || actionModal || navigation.legend) return
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null
      if (e.defaultPrevented || e.isComposing || e.keyCode === 229 ||
          (target instanceof Element && target.closest('input,textarea,select,[contenteditable=true]'))) return
      // 按键来自节点时交给节点本身，避免把备注写到上一次点选的文件。
      if (e.key.toLowerCase() === 'e' && target instanceof Element && target.closest('button, tr, [contenteditable=true]')) return
      if (e.key === 'Escape') {
        if (previewMode === 'open' || previewMode === 'wide') { setPreviewMode('closed'); return }
        if (pickerId) { setPickerId(null); return }
        if (selectedItems.length > 0) {
          setSelectedItems([])
          return
        }
        if (relations.draft) {
          relations.cancel()
          return
        }
        if (onlyTodosMode) {
          setOnlyTodosMode(false)
          return
        }
      }
      if (e.shiftKey && !e.metaKey && !e.ctrlKey && e.key.toUpperCase() === 'T') {
        e.preventDefault()
        setOnlyTodosMode(v => !v)
        return
      }
      if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'c' && !window.getSelection()?.toString()) {
        const node = target instanceof Element ? target.closest<HTMLElement>('[data-nav-path]') : null
        if (selectedItems.length > 1) {
          e.preventDefault()
          performBatchCopy(selectedItems, 'name')
        } else if (node?.dataset.navPath) {
          const [folderId, ...relPath] = JSON.parse(node.dataset.navPath) as string[]
          if (!folderId) return
          e.preventDefault()
          external.run({ folderId, relPath, kind: node.hasAttribute('data-nav-folder') ? 'folder' : 'file' }, 'copyName')
        }
        return
      }
      const operation = originalShortcut(e)
      if (operation) {
        // 节点按键交给节点本身，不能把焦点行的操作发给上一次预览的文件。
        if (target instanceof Element && target.closest('button,tr,[role=menu],[role=dialog]')) return
        e.preventDefault()
        if (e.repeat || ctxMenu || selectedItems.length > 1) return
        const single = selectedItems[0]
        if (single) {
          if (single.kind !== 'file') return
          const entry = dirEntriesMap[nodeKey(single.folderId, single.relPath.slice(0, -1))]?.entries
            .find(row => row.name === single.relPath.at(-1))
          if (entry) openOriginal(operation, single.folderId, entry)
        } else if (previewTarget?.kind === 'file') {
          openOriginal(operation, previewTarget.folderId, previewTarget.entry)
        }
        return
      }
      if (!previewTarget) return
      const fid = previewTarget.folderId
      const rel = previewTarget.kind === 'file' ? previewTarget.entry.relPath : previewTarget.relPath
      const name = previewTarget.kind === 'file' ? previewTarget.entry.name : previewTarget.name
      const key = nodeKey(fid, rel)
      if (!e.metaKey && !e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'e' && !readOnly && !busy) {
        e.preventDefault()
        setActionModal({ kind: 'editNote', source: { folderId: fid, relPath: rel, kind: previewTarget.kind }, nodeKey: key, name, initialNote: getNodeMeta(displayMeta, key).note })
      } else if (!e.metaKey && !e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 'l' && !readOnly) {
        e.preventDefault()
        ctxHandlers.onStartLinkFrom(fid, rel, previewTarget.kind, name)
      } else if (!e.metaKey && !e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 't' && !readOnly) {
        e.preventDefault()
        addLinkedTodo(fid, rel, previewTarget.kind)

      }
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [external.choosing, subpage, viewMode, findSuspended, actionModal, !!navigation.legend, previewMode, previewTarget, relations.draft, pickerId, onlyTodosMode, readOnly, canManageOriginals, canvasMeta, displayMeta, selectedItems, dirEntriesMap, ctxMenu, state.revision, todoChoice, reconnecting, busy])

  // 撤权和掉盘先废弃该根所有在途读取，再清除目录、选区和预览。其他根的同名条目继续可用。
  useLayoutEffect(() => {
    if (orderPage) return
    if (!transfer.page && (findSuspended || actionModal || ctxMenu || todoChoice || reconnecting || navigation.legend ||
        relations.draft || pickerId || find.open || viewMode === 'detail')) return
    const commands = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229 || e.defaultPrevented || e.altKey) return
      if (transfer.page) {
        if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); transfer.close() }
        return
      }
      if (busy || readOnly || history.restoring ||
          (e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable=true], [role=dialog], [role=menu]'))) return
      const apple = /Mac/i.test(navigator.platform)
      if (apple ? !e.metaKey || e.ctrlKey : !e.ctrlKey || e.metaKey) return
      const key = e.key.toLowerCase()
      const mode = key === 'z' ? e.shiftKey ? 'redo' : 'undo' : !apple && key === 'y' && !e.shiftKey ? 'redo' : null
      if (!mode) return
      e.preventDefault()
      if (mode === 'undo' ? history.canUndo : history.canRedo) void history.restore(mode)
      else if (transferEnabled) void transfer.history(mode)
    }
    window.addEventListener('keydown', commands, true)
    return () => window.removeEventListener('keydown', commands, true)
  })

  function invalidateRoot(folderId: string, code: unknown) {
    navigation.clear()
    if (memory.read().target?.folderId === folderId) memory.update({ target: undefined })
    if (code === 'STALE_REVISION') onStaleFolder()
    discardBatch(folderId)
    access.current.delete(folderId)
    if (locatedFile.current?.folderId === folderId) locatedFile.current = undefined
    references.discardRoot(folderId)
    setTodoChoice(prev => {
      if (prev?.folderId !== folderId) return prev
      return prev.draftId ? { ...prev, detached: true, folderId: '', relPath: [] } : null
    })
    setLocated(prev => prev?.folderId === folderId ? null : prev)
    setTodoListKey(prev => prev?.startsWith(nodeKey(folderId, [])) ? null : prev)
    const prefix = nodeKey(folderId, [])
    for (const [id, key] of orderKeys.current) if (key.startsWith(prefix)) orderKeys.current.delete(id)
    stopExpansionUnder(folderId, [])
    for (const key of requests.current.keys()) if (key.startsWith(prefix)) requests.current.delete(key)
    external.previews.removeRoot(folderId)
    for (const key of previewProofs.current.keys()) if (key.startsWith(prefix)) previewProofs.current.delete(key)
    for (const key of previewCacheRef.current.keys()) if (key.startsWith(prefix)) previewCacheRef.current.delete(key)
    setBlocked(prev => ({ ...prev, [folderId]: typeof code === 'string' && folderErrors.has(code) ? code : 'READ_FAILED' }))
    setDirEntriesMap(prev => withoutRoot(prev, prefix))
    setLoadingNodes(prev => withoutRoot(prev, prefix))
    setExpandedNodes(prev => withoutRoot(prev, prefix))
    setOutlineExpanded(prev => withoutRoot(prev, prefix))
    setThumbImages(prev => withoutRoot(prev, prefix))
    setSelectedFile(prev => prev?.folderId === folderId ? null : prev)
    setSelectedItems(prev => prev.filter(item => item.folderId !== folderId))
    setDraggingItems(prev => prev.filter(item => item.folderId !== folderId))
    setDropTargetKey(prev => prev?.startsWith(prefix) ? null : prev)
    setFocusedCard(prev => prev === `folder:${folderId}` || prev?.startsWith(`node:${prefix}`) ? null : prev)
    relations.discardRoot(folderId)
    relationTargets.discardBatch(folderId)
    setCtxMenu(null)
    setPickerId(null)
    showActionModal(prev => {
      if (!prev) return null
      if (prev.kind === 'color') return prev.items.some(item => item.folderId === folderId) ? null : prev
      if (prev.kind === 'pickMedia') return null
      const id = prev.kind === 'createTopic' ? prev.source?.folderId
        : prev.kind === 'editNote' ? prev.nodeKey.split('::')[0]
          : prev.kind === 'saveTemplate' ? prev.folderId : undefined
      return id === folderId ? { kind: 'detached' } : prev
    })
    setCanvasToast(null)
    if (thumbRoot.current === folderId) setThumbPath([])
    if (previewRoot.current === folderId) clearPreview()
  }

  function discardPreviewRead() {
    ++previewReqSeq.current
    previewRead.current = null
    openingFile.current = null
    setPreviewLoading(false)
    setPreviewData(null)
    setFolderSummaryData(null)
    setPreviewError(null)
  }

  function clearPreview() {
    discardPreviewRead()
    setPreviewTarget(null)
    setPreviewMode('closed')
  }

  const { rows: todoRows, batches, discardBatch } = useTodoTargets(session, project, state, dirEntriesMap, loadingNodes, invalidateRoot)
  const rejectExistingTodo = (id: string, code: string) => {
    const target = state.todos.find(todo => todo.id === id)?.target
    if (target && target.projectId === project.id && target.spaceId === state.spaceId && folderErrors.has(code)) {
      invalidateRoot(target.folderId, code)
    }
  }
  const onUpsertTodo: ProjectDetailViewProps['onUpsertTodo'] = (input, revision, onRejected) =>
    saveTodo(input, revision, code => {
      if (input.id && (!input.target || code === 'STALE_REVISION')) rejectExistingTodo(input.id, code)
      onRejected?.(code)
    })
  const linkedIds = todoListKey ? todoRows.get(todoListKey)?.todoIds : undefined
  const linkedTodos = linkedIds ? state.todos.filter(todo => !todo.completed && linkedIds.includes(todo.id)) : []
  const renderTodoBadge = (key: string, kind: 'file' | 'folder') => {
    const row = todoRows.get(key)
    if (!row || row.kind !== kind) return null
    return <TodoBadge row={row} zh={isZh} onClick={() => setTodoListKey(prev => prev === key ? null : key)} />
  }

  const loadDirNode = async (
    folderId: string, relPath: string[], hidden = showHiddenFiles, retry = false, locate?: { includeName: string },
    options?: PageOptions,
  ) => {
    if (!onLoadFolderEntries || (!retry && !access.current.has(folderId))) return
    const key = nodeKey(folderId, relPath)
    stopExpansionUnder(folderId, relPath)
    const old = dirEntriesMap[key]?.page
    if (!locate && dirEntriesMap[key] && !old?.summaryOnly) ++pageEpoch.current
    const page: PageOptions = options ?? { groupBy: locate ? 'none' : old?.groupBy ?? 'none' }
    const request: DirectoryRequest = { folderId, relPath, retry, revision: state.revision, options: page, locate: !!locate }
    requests.current.set(key, request)
    // 普通目录刷新使整个根的旧徽标失效。回跳补读沿用当前批次，最后按稳定 ID 和目录修订复核。
    if (!locate) {
      references.discardRoot(folderId)
      setPickerId(null)
      discardBatch(folderId)
      relationTargets.discardBatch(folderId)
      setTodoListKey(prev => prev?.startsWith(nodeKey(folderId, [])) ? null : prev)
      setLoadingNodes(prev => ({ ...prev, [key]: true }))
    }
    const read = (params: PageOptions) => hubFolderPage(session, {
      spaceId: state.spaceId, projectId: project.id, folderId, relPath, expectedRevision: state.revision,
      showHidden: hidden, ...params, ...locate,
    }, () => onLoadFolderEntries(project.id, folderId, relPath, hidden, locate?.includeName))
    request.result = publishDirectory(key, request, read)
    return request.result
  }

  // 共享经过授权和当前请求校验的结果，旧回包不能重新触发展开。
  const publishDirectory = async (key: string, request: DirectoryRequest, read: (params: PageOptions) => Promise<FolderListing>) => {
    const { folderId, relPath, options: page, retry, locate } = request
    const old = dirEntriesMap[key]?.page
    try {
      let reply: FolderListing
      try {
        if (page.snapshotId && old?.revision !== state.revision) throw { code: 'STALE_REVISION' }
        reply = await read(page)
      } catch (err) {
        // 目录变更或快照被淘汰时仅重读一次首页，不复用旧偏移和筛选条件。
        if (!page.snapshotId || errorCode(err) !== 'STALE_REVISION' || requests.current.get(key) !== request) throw err
        reply = await read({ groupBy: page.groupBy })
        if (requests.current.get(key) === request) showToast(isZh ? '目录快照已更新，已返回首页' : 'Folder refreshed. Returned to the first page.')
      }
      if (requests.current.get(key) !== request) return
      if (reply.folderId !== folderId || nodeKey(reply.folderId, reply.relPath) !== key) {
        invalidateRoot(folderId, 'IDENTITY_CHANGED')
        return
      }
      if (retry) {
        access.current.set(folderId, Symbol())
        setBlocked(prev => {
          const next = { ...prev }
          delete next[folderId]
          return next
        })
        setExpandedNodes(prev => ({ ...prev, [key]: prev[key] ?? true }))
        setOutlineExpanded(prev => ({ ...prev, [key]: prev[key] ?? true }))
      }
      // 加载期间再次进入聚焦，也不能把这一段时间里捕获的旧选区带回新页。
      if (!locate && dirEntriesMap[key] && !old?.summaryOnly) ++pageEpoch.current
      // 换页时缓存和目录树共用同一移除范围，防止回到子目录后命中父层刷新前的原件。
      const prefix = key + (relPath.length ? '/' : '')
      const retained = reply.page && reply.page.snapshotId === old?.snapshotId
        ? new Set(reply.entries.filter(e => e.kind === 'folder').map(e => e.name)) : new Set<string>()
      const removed = (k: string) => !!reply.page && k !== key && k.startsWith(prefix) &&
        !retained.has(k.slice(prefix.length).split('/')[0]!)
      if (!locate && !retry) {
        refreshedListings.current.add(reply)
        const files = new Set<string>()
        for (const [parent, listing] of Object.entries(currentListings.current)) {
          if (parent !== key && !removed(parent)) continue
          for (const row of listing.entries) if (row.kind === 'file') files.add(nodeKey(folderId, row.relPath))
        }
        for (const file of previewCacheRef.current.keys()) if (removed(file)) files.add(file)
        for (const file of files) {
          external.previews.expire(file)
          const reading = previewRead.current
          const proof = (reading?.key === file ? reading.proof : undefined) ??
            previewCacheRef.current.get(file)?.proof ?? previewProofs.current.get(file)
          if (proof && previewProofs.current.get(file) !== null) {
            expiredProofs.current.add(proof)
            previewProofs.current.set(file, proof)
          }
          previewCacheRef.current.delete(file)
        }
        setThumbImages(prev => {
          const stale = Object.keys(prev).filter(file => files.has(file) || removed(file))
          if (!stale.length) return prev
          const next = { ...prev }
          for (const file of stale) delete next[file]
          return next
        })
      }
      if (reply.page && !locate && !retry) {
        const prune = <T,>(map: Record<string, T>) => Object.fromEntries(Object.entries(map).filter(([k]) => !removed(k)))
        for (const k of requests.current.keys()) if (removed(k)) requests.current.delete(k)
        setLoadingNodes(prune)
        setExpandedNodes(prune)
        setOutlineExpanded(prune)
        setDirEntriesMap(prev => ({ ...prune(prev), [key]: reply }))
        setSelectedItems(prev => prev.filter(item => !removed(item.key)))
        setSelectedFile(prev => prev && removed(nodeKey(prev.folderId, prev.entry.relPath)) ? null : prev)
      } else setDirEntriesMap(prev => ({ ...prev, [key]: reply }))
      return reply
    } catch (err) {
      if (requests.current.get(key) === request) invalidateRoot(folderId, errorCode(err))
    } finally {
      if (requests.current.get(key) === request) {
        requests.current.delete(key)
        if (!locate) setLoadingNodes(prev => {
          const next = { ...prev }
          delete next[key]
          return next
        })
      }
    }
  }

  const folderSignature = sourceProject.folders.map(f => `${f.id}:${f.status}`).join(',')
  const knownRoots = useRef(new Map<string, string>())
  const rules = useMemo(() => JSON.stringify([showHiddenFiles, state.prefs.fileDisplay, canvasMeta.hiddenExts,
    Object.entries(canvasMeta.nodeStyles).filter(([, v]) => v.hidden || v.pinned || v.sortMode || v.versionStatus)
      .map(([key, v]) => [key, v.hidden, v.pinned, v.sortMode, v.versionStatus])]),
    [showHiddenFiles, state.prefs.fileDisplay, canvasMeta.hiddenExts, canvasMeta.nodeStyles])
  const orderRules = useMemo(() => new Map((committed.orders ?? []).map(o => [o.root.stableId, JSON.stringify(o)])), [committed.orders])
  const lastOrders = useRef(orderRules)
  const lastRules = useRef(rules)
  useLayoutEffect(() => () => { requests.current.clear(); knownRoots.current.clear() }, [])
  useLayoutEffect(() => {
    if (opening) return
    const current = new Map(sourceProject.folders.map(f => [f.id, f.status]))
    for (const id of knownRoots.current.keys()) {
      if (!current.has(id) || (current.get(id) === 'offline' && knownRoots.current.get(id) !== 'offline')) {
        invalidateRoot(id, 'VOLUME_OFFLINE')
      }
    }
    // 排序只影响同父级。首次保存尚无 orderRootId，使用本次取证记录的目录键；撤销和重做沿用该键。
    const affected = new Set<string>()
    let changed = lastRules.current !== rules
    if (lastOrders.current !== orderRules) {
      for (const [key, listing] of Object.entries(dirEntriesMap)) {
        if (listing.page?.orderRootId) orderKeys.current.set(listing.page.orderRootId, key)
      }
      for (const id of new Set([...lastOrders.current.keys(), ...orderRules.keys()])) {
        if (lastOrders.current.get(id) === orderRules.get(id)) continue
        const key = orderKeys.current.get(id)
        if (key) affected.add(key)
        else changed = true
      }
      lastOrders.current = orderRules
    }
    if (!changed && affected.size) {
      for (const key of affected) {
        const listing = dirEntriesMap[key]
        if (!listing || !access.current.has(listing.folderId)) continue
        setDirEntriesMap(prev => { const next = { ...prev }; delete next[key]; return next })
        void loadDirNode(listing.folderId, listing.relPath, showHiddenFiles, false, undefined,
          { groupBy: listing.page?.groupBy ?? 'none', summaryOnly: listing.page?.summaryOnly })
      }
    }
    if (changed) {
      ++pageEpoch.current
      expanding.current = undefined
      requests.current.clear()
      setLoadingNodes({})
      setDirEntriesMap({})
    }
    for (const folder of sourceProject.folders) {
      if (folder.status !== 'available') continue
      if (knownRoots.current.get(folder.id) !== 'available' || (changed && !access.current.has(folder.id) && !blocked[folder.id])) {
        void loadDirNode(folder.id, [], showHiddenFiles, true)
      } else if (changed && access.current.has(folder.id)) {
        const k = nodeKey(folder.id, [])
        void loadDirNode(folder.id, [], showHiddenFiles, false, undefined,
          { groupBy: dirEntriesMap[k]?.page?.groupBy ?? 'none', summaryOnly: viewMode === 'canvas' && !expandedNodes[k] })
      }
    }
    for (const [k, pending] of [...requests.current]) {
      if (pending.revision === state.revision) continue
      requests.current.delete(k)
      if (!pending.locate) void loadDirNode(pending.folderId, pending.relPath, showHiddenFiles, pending.retry, undefined,
        { groupBy: pending.options.groupBy, summaryOnly: pending.options.summaryOnly })
    }
    knownRoots.current = current
    lastRules.current = rules
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [folderSignature, rules, orderRules, state.revision, opening])

  const folderRecovery = (folderId: string) => {
    const hostOffline = sourceProject.folders.find(f => f.id === folderId)?.status !== 'available'
    const code = blocked[folderId] ?? 'VOLUME_OFFLINE'
    if (code === 'STALE_REVISION') return <span>{isZh ? '工作台已变化' : 'Workspace changed'}</span>
    const reason = folderErrors.get(code)?.[isZh ? 0 : 1] ?? (isZh ? '无法读取目录' : 'Could not read folder')
    return (
      <div role="alert" style={{ display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: 6 }}>
        <span>{reason}</span>
        <button type="button" className="hub-btn hub-btn--sm" disabled={busy || loadingNodes[nodeKey(folderId, [])]}
          onClick={() => hostOffline ? void onRefreshFolders() : void loadDirNode(folderId, [], showHiddenFiles, true)}>
          {isZh ? '重试' : 'Retry'}
        </button>
        {!readOnly && (
          <button type="button" className="hub-btn hub-btn--sm" disabled={busy} onClick={async () => {
            if (await onLinkFolder(project.id) && !hostOffline) void loadDirNode(folderId, [], showHiddenFiles, true)
          }}>
            {isZh ? '重新选择' : 'Select again'}
          </button>
        )}
      </div>
    )
  }

  const ensureListing = (id: string, path: string[]) => {
    const key = nodeKey(id, path)
    const listing = dirEntriesMap[key]
    const pending = requests.current.get(key)
    if (pending) {
      // 展开意图晚于摘要请求，后发的完整页会使摘要票据失效。
      if (pending.options.summaryOnly) return loadDirNode(id, path, showHiddenFiles, false, undefined,
        { groupBy: pending.options.groupBy })
      return pending.result
    }
    if (!listing) return loadDirNode(id, path)
    if (listing.page?.summaryOnly) return loadDirNode(id, path, showHiddenFiles, false, undefined,
      { groupBy: listing.page.groupBy, snapshotId: listing.page.snapshotId })
    return listing
  }

  const toggleDirNode = (folderId: string, relPath: string[]) => {
    const key = nodeKey(folderId, relPath)
    const nextOpen = !expandedNodes[key]
    if (!relPath.length && !find.open && !scope) memory.root(folderId, nextOpen)
    if (!nextOpen) stopExpansionUnder(folderId, relPath)
    setExpandedNodes(prev => ({ ...prev, [key]: nextOpen }))
    if (nextOpen) ensureListing(folderId, relPath)
  }

  const formatBytes = (bytes: number | null) => {
    if (bytes === null) return ''
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  }

  const renderEntryIcon = (entry: HubDirEntry, size = 18) => (
    <FileTypeIcon kind={entry.kind} name={entry.name} ext={entry.ext} size={size} />
  )

  const formatTileTimestamp = (ts: number | null) => {
    if (!ts) return ''
    const d = new Date(ts * 1000)
    const pad = (n: number) => String(n).padStart(2, '0')
    return `${d.getFullYear()}/${d.getMonth() + 1}/${d.getDate()} ${pad(d.getHours())}:${pad(d.getMinutes())}`
  }

  const [browsing, setBrowsing] = useState<{ folderId: string; relPath: string[]; kind: 'folder' } | null>(null)
  // 画布、查找、回跳和抽屉共用当前目标。浏览根与面包屑跟随目标，不能根据同名文件猜测根。
  useLayoutEffect(() => {
    if (!previewTarget) return
    setBrowsing(null)
    const { folderId } = previewTarget
    const path = previewTarget.kind === 'file' ? previewTarget.entry.relPath : previewTarget.relPath
    setThumbFolderId(folderId)
    setThumbPath(path.slice(0, -1))
  }, [previewTarget])

  function browseDirectory(folderId: string, relPath: string[]) {
    if (!find.open && !searchJump && !scope) {
      memory.update({ target: undefined })
      setBrowsing({ folderId, relPath, kind: 'folder' })
    } else setBrowsing(null)
    clearPreview()
    setSelectedFile(null)
    setSelectedItems([])
    setFocusedCard(null)
    setThumbFolderId(folderId)
    setThumbPath(relPath)
  }

  const activeThumbFolder = useMemo(() => {
    if (thumbFolderId) {
      const found = project.folders.find(f => f.id === thumbFolderId)
      if (found) return found
    }
    return project.folders.find(f => f.status === 'available') ?? project.folders[0] ?? null
  }, [project.folders, thumbFolderId])

  useLayoutEffect(() => { thumbRoot.current = activeThumbFolder?.id }, [activeThumbFolder?.id])

  const activeThumbKey = activeThumbFolder ? nodeKey(activeThumbFolder.id, thumbPath) : ''
  const thumbListing = dirEntriesMap[activeThumbKey]
  const thumbRootReady = activeThumbFolder && !!dirEntriesMap[nodeKey(activeThumbFolder.id, [])]
  useEffect(() => {
    if ((viewMode !== 'thumbnails' && viewMode !== 'list') || !activeThumbFolder || activeThumbFolder.status !== 'available') return
    // 显示规则变化会废弃已加载子树。父层读完再补读当前列表，避免被它的旧结果清除。
    if (!thumbRootReady || (thumbListing && !thumbListing.page?.summaryOnly)) return
    ensureListing(activeThumbFolder.id, thumbPath)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewMode, activeThumbKey, activeThumbFolder?.status, thumbListing, thumbRootReady])

  useEffect(() => {
    if (findSuspended || actionModal || subpage || (viewMode !== 'thumbnails' && viewMode !== 'list')) return
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || e.keyCode === 229 || e.altKey || e.metaKey || e.ctrlKey || e.shiftKey ||
          (e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable=true], [role=dialog], [role=menu]'))) return
      if (e.key === 'Backspace' && thumbPath.length > 0) {
        e.preventDefault()
        if (activeThumbFolder) browseDirectory(activeThumbFolder.id, thumbPath.slice(0, -1))
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [viewMode, activeThumbKey, actionModal, subpage, findSuspended])

  function toggleHiddenFiles() {
    setShowHiddenFiles(!showHiddenFiles)
    if (showHiddenFiles) {
      setSelectedFile(null)
      setSelectedItems([])
      setThumbPath([])
      setCtxMenu(null)
      clearPreview()
    }
  }

  // Reset preview & selection when switching projects
  useEffect(() => {
    setShowHiddenFiles(false)
    setSelectedFile(null)
    clearPreview()
    previewCacheRef.current.clear()
    previewProofs.current.clear()
    setThumbImages({})
  }, [project.id])

  const handlePreviewFailure = (folderId: string, token: symbol, err: unknown) => {
    if (access.current.get(folderId) !== token) return true
    const code = errorCode(err)
    if (typeof code !== 'string' || !folderErrors.has(code)) return false
    invalidateRoot(folderId, code)
    return true
  }

  const loadFilePreview = (folderId: string, entry: ExternalEntry, recheck = false) => {
    const token = access.current.get(folderId)
    if (!token || !onLoadFilePreview || entry.kind !== 'file') return
    const seq = ++previewReqSeq.current
    const key = nodeKey(folderId, entry.relPath)
    previewRead.current = { kind: 'file', key }
    const bound = previewProofs.current.get(key)
    if (entry.proof && (entry.proof.spaceId !== state.spaceId || entry.proof.projectId !== project.id ||
        entry.proof.folderId !== folderId || entry.proof.kind !== 'file' || nodeKey(folderId, entry.proof.relPath) !== key)) {
      clearPreview()
      return
    }
    const cached = !entry.proof ? previewCacheRef.current.get(key) : undefined
    const linked = requiredRecord(key)
    const previous = linked ?? entry.proof ?? cached?.proof ?? bound
    const renew = previous && (linked || recheck || previous.revision !== state.revision)
    if (recheck && cached && !previous) {
      // 仅允许在原位置查看无凭据的受限预览，跨视图不能按旧路径推断身份。
      browseDirectory(folderId, entry.relPath.slice(0, -1))
      return
    }
    if (bound !== null && cached && !renew) {
      setFolderSummaryData(null)
      setPreviewData(cached)
      setPreviewError(null)
      setPreviewLoading(false)
      return
    }
    setPreviewLoading(true)
    setPreviewError(null)
    setPreviewData(null)
    setFolderSummaryData(null)
    if (bound === null) return
    const read = external.previews.track(key, folderId)
    const current = () => read.active() && seq === previewReqSeq.current && access.current.get(folderId) === token
    // 只有实际打开抽屉才按条目取证。缩略图不扫描整个授权根，不能作为外发凭据。
    const resolving = previous && !renew ? Promise.resolve(previous) : hubTargetResolve(session, {
      spaceId: state.spaceId, projectId: project.id, folderId, expectedRevision: state.revision, kind: 'file',
      selector: previous ? { by: 'record', stableId: previous.stableId } : { by: 'entry', relPath: entry.relPath },
    })
    openingFile.current = { seq, key, proof: resolving }
    const load = async () => {
      let proof: HubResolvedTarget | undefined
      try {
        proof = await resolving
      } catch (err) {
        // 目录过大、繁忙或存在歧义时仍允许受限预览，外发入口必须保持关闭。
        if (previous || !['AMBIGUOUS', 'CATALOG_LIMIT', 'TASK_LIMIT'].includes(String(errorCode(err)))) throw err
      }
      if (!current()) return
      if (proof && nodeKey(folderId, proof.relPath) !== key) throw { code: 'IDENTITY_CHANGED' }
      previewRead.current = { kind: 'file', key, proof }
      // 用户切到其他文件时正文可能还在途。缓存接管前按文件保留凭据，供父目录刷新的失效逻辑核对。
      if (proof && !bound) previewProofs.current.set(key, proof)
      const reply = await onLoadFilePreview(project.id, folderId, entry.relPath, proof && previewProof(proof))
      if (!current()) return
      return { proof, reply }
    }
    void load()
      .then(result => {
        if (!result || !current()) return
        const { reply, proof } = result
        if (reply.folderId !== folderId || nodeKey(reply.folderId, reply.relPath) !== key) {
          invalidateRoot(folderId, 'IDENTITY_CHANGED')
          return
        }
        if (!read.accept(reply, proof?.stableId)) return
        if (proof && !bound && previewProofs.current.get(key) === proof) previewProofs.current.delete(key)
        else if (proof && previewProofs.current.has(key)) previewProofs.current.set(key, proof)
        previewCacheRef.current.set(key, result)
        if (previewCacheRef.current.size > 20) {
          const oldest = previewCacheRef.current.keys().next().value
          if (oldest) {
            previewCacheRef.current.delete(oldest)
            if (!thumbImages[oldest]) external.previews.forget(oldest)
          }
        }
        if (proof && !find.open && !searchJump && !scope) {
          memory.update({ target: { folderId, kind: 'file', stableId: proof.stableId } })
        }
        setPreviewData(result)
        setPreviewLoading(false)
      })
      .catch(err => {
        if (!read.active() || seq !== previewReqSeq.current || handlePreviewFailure(folderId, token, err)) return
        if (recheck || linked) {
          invalidateRoot(folderId, errorCode(err) === 'AMBIGUOUS' ? 'IDENTITY_CHANGED' : errorCode(err))
          return
        }
        setPreviewError(isZh ? '无法读取该文件预览，请检查文件是否仍存在。' : 'Unable to load file preview.')
        setPreviewLoading(false)
      })
      .finally(() => {
        read.finish()
        if (openingFile.current?.seq === seq) openingFile.current = null
      })
  }

  const loadFolderSummary = (folderId: string, relPath: string[]) => {
    const token = access.current.get(folderId)
    if (!token || !onLoadFolderSummary) return
    const key = nodeKey(folderId, relPath)
    const seq = ++previewReqSeq.current
    previewRead.current = { kind: 'folder', key }
    setPreviewLoading(true)
    setPreviewError(null)
    setPreviewData(null)
    setFolderSummaryData(null)
    void onLoadFolderSummary(project.id, folderId, relPath, showHiddenFiles)
      .then(reply => {
        if (seq !== previewReqSeq.current || access.current.get(folderId) !== token) return
        if (reply.folderId !== folderId || nodeKey(reply.folderId, reply.relPath) !== key) {
          invalidateRoot(folderId, 'IDENTITY_CHANGED')
          return
        }
        setFolderSummaryData(reply)
        setPreviewLoading(false)
      })
      .catch(err => {
        if (seq !== previewReqSeq.current || handlePreviewFailure(folderId, token, err)) return
        setPreviewError(isZh ? '无法读取该文件夹内容，请检查目录是否在线。' : 'Unable to load folder preview.')
        setPreviewLoading(false)
      })
  }

  const chooseReconnect = (folderId: string, relPath: string[], kind: 'file' | 'folder') => {
    if (!reconnecting || readOnly || busy || jumpTodo?.target?.kind !== kind) return false
    setTodoChoice({ folderId, relPath, kind, revision: state.revision })
    return true
  }

  const folderToRemember = useRef<typeof previewTarget>(null)
  const directory = previewTarget ?? browsing
  useLayoutEffect(() => {
    if (directory?.kind !== 'folder' || readOnly || find.open || searchJump || scope) return
    const browse = directory === browsing
    if (!browse && (directory !== folderToRemember.current || !directory.relPath.length)) return
    const { folderId, relPath } = directory
    const grant = access.current.get(folderId)
    if (!grant) return
    let live = true
    void hubTargetResolve(session, {
      spaceId: state.spaceId, projectId: project.id, folderId, expectedRevision: state.revision,
      kind: 'folder', selector: { by: 'entry', relPath },
    }).then(proof => {
      if (!live || access.current.get(folderId) !== grant) return
      memory.update({ target: { folderId, kind: 'folder', stableId: proof.stableId, browse } })
    }).catch(() => { /* 缺少可靠身份时不恢复目录。 */ })
    return () => { live = false }
  }, [directory, session, state.spaceId, state.revision, project.id, readOnly, find.open, searchJump, scope])

  const selectFolderTarget = (folderId: string, relPath: string[], name: string, openDrawer = false) => {
    if (!access.current.has(folderId)) return
    if (chooseReconnect(folderId, relPath, 'folder')) return
    const key = nodeKey(folderId, relPath)
    const target = { kind: 'folder' as const, folderId, relPath, name }
    if (!find.open && !searchJump && !scope) {
      folderToRemember.current = target
      memory.update({ target: undefined })
    }
    setSelectedFile(prev => prev?.folderId === folderId && prev.entry.kind === 'folder' &&
      nodeKey(folderId, prev.entry.relPath) === key ? prev : null)
    setFocusedCard(relPath.length === 0 ? `folder:${folderId}` : `node:${key}`)
    setPreviewTarget(target)
    if (openDrawer) {
      setPreviewMode(prev => (prev === 'closed' || prev === 'minimized' ? 'open' : prev))
      loadFolderSummary(folderId, relPath)
    } else if (previewMode === 'open' || previewMode === 'wide') {
      loadFolderSummary(folderId, relPath)
    }
  }

  const drawerFile = previewTarget?.kind === 'file' && previewData?.proof &&
    nodeKey(previewTarget.folderId, previewTarget.entry.relPath) === nodeKey(previewData.proof.folderId, previewData.proof.relPath)
    ? { ...previewTarget.entry, proof: previewData.proof } : undefined
  const previewDouble = usePreviewDoubleClick(state.revision, (id, entry) => external.file(id, entry, 'openPreferred'),
    (id, entry) => !external.choosing && !reconnecting && !findSuspended && !actionModal && !relations.draft?.picking &&
      previewTarget?.kind === 'file' && previewTarget.entry === entry && previewTarget.folderId === id)
  const selectFileAndPreview = (folderId: string, entry: HubDirEntry, click?: React.MouseEvent) => {
    if (click?.detail === 2 && previewTarget?.kind === 'file' && previewTarget.folderId === folderId &&
        previewTarget.entry === entry && previewMode !== 'closed') return
    if (click && previewMode === 'closed') {
      const token = access.current.get(folderId)
      const page = pageEpoch.current
      previewDouble.begin(click, folderId, entry, () => !!token && token === access.current.get(folderId) &&
        page === pageEpoch.current)
    }
    if (!access.current.has(folderId)) return
    if (entry.kind === 'file' && chooseReconnect(folderId, entry.relPath, 'file')) return
    setSelectedFile({ folderId, entry })
    if (entry.kind === 'file') {
      if (!find.open && !searchJump && !scope) {
        const proof = previewCacheRef.current.get(nodeKey(folderId, entry.relPath))?.proof
        memory.update({ target: proof ? { folderId, kind: 'file', stableId: proof.stableId } : undefined })
      }
      setFocusedCard(`node:${nodeKey(folderId, entry.relPath)}`)
      setPreviewTarget({ kind: 'file', folderId, entry })
      setPreviewMode(prev => (prev === 'closed' ? 'open' : prev))
      loadFilePreview(folderId, entry)
    } else {
      selectFolderTarget(folderId, entry.relPath, entry.name, false)
    }
  }

  // Smoothly pan infinite canvas so target node sits comfortably centered in the stage
  const panCanvasToNode = (canvasKey: string, focus = false, revealOnly = false) => {
    let cancelled = false
    const attempt = (retriesLeft: number) => {
      requestAnimationFrame(() => {
        if (cancelled) return
        const stage = stageRef.current
        if (!stage) return
        const el = Array.from(stage.querySelectorAll<HTMLElement>('[data-canvas-node-key]'))
          .find(node => node.dataset.canvasNodeKey === canvasKey)
        if (!el) {
          if (retriesLeft > 0) setTimeout(() => attempt(retriesLeft - 1), 60)
          return
        }
        if (focus) {
          const target = canvasKey.startsWith('card:') ? el : el.querySelector<HTMLButtonElement>('button') ?? el
          target.focus({ preventScroll: true })
        }
        if (viewportRef.current && !viewportRef.current.contains(el)) return
        const stageRect = stage.getBoundingClientRect()
        const elRect = el.getBoundingClientRect()
        if (revealOnly) {
          const outline = stage.querySelector('.hub-pcanvas-outline:not(.hub-pcanvas-outline--collapsed)')?.getBoundingClientRect()
          if (outline && stageRect.right - outline.right < elRect.width + 16 && retriesLeft > 0) {
            setOutlineOpen(false)
            attempt(retriesLeft - 1)
            return
          }
          const delta = revealDrop(stage, stageRect, elRect)
          if (delta.x || delta.y) setPan(prev => ({ x: prev.x + delta.x, y: prev.y + delta.y }))
          return
        }
        const ledger = stage.querySelector('.hub-pcanvas-ledger')?.getBoundingClientRect()
        const topGuard = ledger?.height ? ledger.height : 0
        const leftGuard = outlineOpen ? 236 : 24
        const visibleCenterX = stageRect.left + leftGuard + (stageRect.width - leftGuard) / 2
        const visibleCenterY = stageRect.top + topGuard + (stageRect.height - topGuard) / 2
        const dx = visibleCenterX - (elRect.left + elRect.width / 2)
        const dy = visibleCenterY - (elRect.top + elRect.height / 2)
        setPan(prev => ({
          x: Math.round(prev.x + dx),
          y: Math.round(prev.y + dy),
        }))
      })
    }
    attempt(4)
    return () => { cancelled = true }
  }

  function bindLocatedFile(proof: HubResolvedTarget) {
    const key = nodeKey(proof.folderId, proof.relPath)
    discardPreviewRead()
    external.previews.expire(key)
    external.previews.forget(key)
    previewCacheRef.current.delete(key)
    setThumbImages(prev => { const next = { ...prev }; delete next[key]; return next })
    previewProofs.current.set(key, proof)
    locatedFile.current = proof
  }

  const focusLinkedNode = (choice: TodoChoice, entry?: HubDirEntry, verified?: HubResolvedTarget) => {
    const { folderId, relPath, kind } = choice
    if (!access.current.has(folderId)) return
    navigation.clear()
    const ancestors = Object.fromEntries(relPath.map((_, i) => [nodeKey(folderId, relPath.slice(0, i)), true]))
    setExpandedNodes(prev => ({ ...prev, ...ancestors }))
    setOutlineExpanded(prev => ({ ...prev, ...ancestors }))
    setLocated(choice)
    setViewMode('canvas')
    setOnlyTodosMode(false)
    setPreviewMode('closed')
    if (stageRef.current && stageRef.current.clientWidth < 720) setOutlineOpen(false)
    const key = relPath.length ? 'node:' + nodeKey(folderId, relPath) : 'folder:' + folderId
    setFocusedCard(key)
    const item = entry ?? dirEntriesMap[nodeKey(folderId, relPath.slice(0, -1))]?.entries
      .find(e => e.kind === kind && nodeKey(folderId, e.relPath) === nodeKey(folderId, relPath))
    if (kind === 'file' && item) {
      if (verified) bindLocatedFile(verified)
      setSelectedFile({ folderId, entry: item })
      setPreviewTarget({ kind: 'file', folderId, entry: item })
    } else if (kind === 'folder') {
      setSelectedFile(null)
      setPreviewTarget({ kind, folderId, relPath, name: item?.name ?? project.folders.find(f => f.id === folderId)?.name ?? '' })
    }
  }

  useLayoutEffect(() => {
    if (!located || viewMode !== 'canvas') return
    return panCanvasToNode(located.relPath.length ? 'node:' + nodeKey(located.folderId, located.relPath) : 'folder:' + located.folderId, true)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [located])

  const rememberedRoot = initial.target?.folderId
  const rememberedGrant = rememberedRoot && access.current.get(rememberedRoot)
  useProjectTarget({
    session, spaceId: state.spaceId, projectId: project.id, revision: state.revision, target: initial.target,
    ready: !!rememberedGrant && !opening && !sourceBlocked,
    unavailable: !!rememberedRoot && !visibleRoots.has(rememberedRoot),
    bypass: !!(searchJump || locateTodoId || inboxJump || subpage || find.open),
    valid: () => !!rememberedRoot && access.current.get(rememberedRoot) === rememberedGrant &&
      ![...requests.current.keys()].some(key => key.startsWith(nodeKey(rememberedRoot, []))),
    discard: () => memory.update({ target: undefined }),
    restore: ({ rows, entry, target, verified }) => {
      const { folderId, relPath } = target
      const parents = Object.fromEntries(relPath.map((_, i) => [nodeKey(folderId, relPath.slice(0, i)), true]))
      setDirEntriesMap(prev => ({ ...prev, ...rows }))
      setExpandedNodes(prev => ({ ...prev, ...parents }))
      setOutlineExpanded(prev => ({ ...prev, ...parents }))
      // 进入目录与在父级选中目录是两个位置。前者直接展示该目录，不自动选中任何一行。
      if (initial.target?.browse && target.kind === 'folder') {
        setThumbFolderId(folderId)
        setThumbPath(relPath)
        return
      }
      setFocusedCard('node:' + nodeKey(folderId, relPath))
      if (!entry) return
      setSelectedFile({ folderId, entry })
      if (entry.kind === 'file') {
        bindLocatedFile(verified)
        setPreviewTarget({ kind: 'file', folderId, entry })
      } else setPreviewTarget({ kind: 'folder', folderId, relPath, name: entry.name })
    },
  })

  const searchRoot = searchJump?.folderId
  const searchReady = !!searchRoot && !!dirEntriesMap[nodeKey(searchRoot, [])] && visibleRoots.has(searchRoot) &&
    !Object.keys(loadingNodes).some(k => k.startsWith(nodeKey(searchRoot, [])))
  // 连续定位时第二次补读开始前，前一次临时目录可能刚排入恢复队列。采用回包时已提交的目录页。
  const currentListings = useRef(dirEntriesMap)
  useLayoutEffect(() => {
    const previous = currentListings.current
    currentListings.current = dirEntriesMap
    if (previewTarget?.kind !== 'file') return
    const { folderId, entry } = previewTarget
    const parent = nodeKey(folderId, entry.relPath.slice(0, -1))
    const listing = dirEntriesMap[parent]
    if (!previous[parent] || previous[parent] === listing || !access.current.has(folderId)) return
    const key = nodeKey(folderId, entry.relPath)
    const row = listing?.entries.find(item => item.kind === 'file' && nodeKey(folderId, item.relPath) === key)
    const reading = previewRead.current
    const proof = (reading?.key === key ? reading.proof : undefined) ??
      previewCacheRef.current.get(key)?.proof ?? previewProofs.current.get(key)
    const changed = row?.stableId && proof && row.stableId !== proof.stableId && row.stableId !== proof.currentStableId
    // 整页旧缓存已作废。仍在本页的当前项须按原记录重新读取，定位补读已有独立核验。
    if (listing && row && refreshedListings.current.has(listing) && !changed) {
      if (!proof) {
        invalidateRoot(folderId, 'IDENTITY_CHANGED')
        return
      }
      previewProofs.current.set(key, proof)
      loadFilePreview(folderId, { ...row, proof }, true)
      return
    }
    // 外部编辑改名后，已验证的新位置可能还未出现在旧目录页中。不能把首次补读当作从旧页移除。
    const wasListed = previous[parent].entries.some(item => item.kind === 'file' && nodeKey(folderId, item.relPath) === key)
    if (!changed && (row || !wasListed)) return
    // 换页、移除或同名换件不能继续显示上一条记录，也不能把旧操作凭据交给新行。
    external.previews.expire(key)
    external.previews.forget(key)
    previewProofs.current.delete(key)
    previewCacheRef.current.delete(key)
    setThumbImages(prev => { const next = { ...prev }; delete next[key]; return next })
    setSelectedItems(prev => prev.filter(item => item.key !== key))
    setSelectedFile(null)
    setFocusedCard(null)
    setCtxMenu(null)
    clearPreview()
    if (proof && memory.read().target?.stableId === proof.stableId) memory.update({ target: undefined })
  }, [dirEntriesMap])
  const lastSearch = useRef<SearchJump | undefined>(undefined)
  const restoreSearchPages = useRef<(() => void) | undefined>(undefined)
  useLayoutEffect(() => {
    if (lastSearch.current && lastSearch.current !== searchJump) {
      const { folderId, relPath } = lastSearch.current
      lastSearch.current = undefined
      restoreSearchPages.current?.()
      restoreSearchPages.current = undefined
      if (folderId && relPath) {
        const key = nodeKey(folderId, relPath)
        const focus = relPath.length ? 'node:' + key : 'folder:' + folderId
        setFocusedCard(prev => prev === focus ? null : prev)
        setLocated(prev => prev && nodeKey(prev.folderId, prev.relPath) === key ? null : prev)
        setSelectedFile(prev => prev && nodeKey(prev.folderId, prev.entry.relPath) === key ? null : prev)
        if (previewTarget && nodeKey(previewTarget.folderId, previewTarget.kind === 'file'
          ? previewTarget.entry.relPath : previewTarget.relPath) === key) clearPreview()
      }
    }
    if (!searchJump || searchJump === lastSearch.current || searchJump.projectId !== project.id) return
    setViewMode('canvas')
    setOnlyTodosMode(false)
    setPreviewMode('closed')
    setJumpId(undefined)
    setReconnecting(false)
    if (!searchRoot) {
      lastSearch.current = searchJump
      setLocated(null)
      setFocusedCard(null)
      if (stageRef.current && stageRef.current.clientWidth < 720) setOutlineOpen(false)
      return
    }
    if (!searchReady) return
    let live = true
    const ticket = access.current.get(searchRoot)
    const valid = () => live && !!ticket && access.current.get(searchRoot) === ticket &&
      ![...requests.current.keys()].some(k => k.startsWith(nodeKey(searchRoot, [])))
    void searchBranch(session, state.spaceId, searchJump, valid).then(result => {
      if (!result || !valid()) return
      lastSearch.current = searchJump
      // 检索补读可能带有第 200 项之外的文件，仅恢复未发生后续操作、且授权仍是原票据的目录。
      const previous = Object.keys(result.rows).map(key => [key, currentListings.current[key]] as const)
      restoreSearchPages.current = () => {
        if (access.current.get(searchRoot) !== ticket) return
        setDirEntriesMap(prev => {
          const next = { ...prev }
          for (const [key, row] of previous) {
            if (prev[key] !== result.rows[key]) continue
            if (row) next[key] = row
            else delete next[key]
          }
          return next
        })
      }
      setDirEntriesMap(prev => ({ ...prev, ...result.rows }))
      focusLinkedNode(result.target, result.entry, result.verified)
    }).catch(err => {
      if (!valid()) return
      lastSearch.current = searchJump
      invalidateRoot(searchRoot, errorCode(err))
    })
    return () => { live = false }
  }, [searchJump, searchReady, searchRoot, session, state.spaceId, project.id])

  const jumpRoot = jumpTodo?.target?.folderId
  const jumpError = useTodoJump(session, reconnecting ? undefined : jumpTodo, jumpRoot ? batches.get(jumpRoot) : undefined,
    Boolean(jumpRoot && visibleRoots.has(jumpRoot)), {
      load: async (id, path, name) => {
        const current = dirEntriesMap[nodeKey(id, path)]
        if (current && (current.entries.some(entry => entry.name === name) ||
          (!current.truncated && !current.page?.offset && !current.page?.groupKey && !current.page?.summaryOnly && current.page?.complete !== false))) return current
        return loadDirNode(id, path, showHiddenFiles, false, { includeName: name })
      },
      onFound: (target, entry) => {
        setJumpId(undefined)
        focusLinkedNode(target, entry)
      },
      onFailure: (id, code) => {
        if (folderErrors.has(code) && code !== 'NOT_FOUND') invalidateRoot(id, code)
      },
    })

  const refreshJump = jumpError === 'CATALOG_CHANGED' || jumpError === 'TRUNCATED'
  // Clicking a folder in the left Outline expands all its ancestors on the canvas, focuses & centers it!
  const focusOutlineFolder = (folderId: string, relPath: string[], name: string) => {
    const ancestors: string[][] = [[]]
    for (let i = 0; i < relPath.length; i++) {
      ancestors.push(relPath.slice(0, i + 1))
    }
    setExpandedNodes(prev => {
      const next = { ...prev }
      for (const anc of ancestors) {
        next[nodeKey(folderId, anc)] = true
      }
      return next
    })
    for (const anc of ancestors) {
      ensureListing(folderId, anc)
    }
    const targetCanvasKey = relPath.length === 0 ? `folder:${folderId}` : `node:${nodeKey(folderId, relPath)}`
    selectFolderTarget(folderId, relPath, name, false)
    panCanvasToNode(targetCanvasKey)
  }

  const toggleOutlineFolder = (folderId: string, relPath: string[]) => {
    const key = nodeKey(folderId, relPath)
    const nextOpen = !outlineExpanded[key]
    setOutlineExpanded(prev => ({ ...prev, [key]: nextOpen }))
    if (nextOpen) ensureListing(folderId, relPath)
  }

  const renderOutlineFolderChildren = (folderId: string, relPath: string[], depth = 1) => {
    const key = nodeKey(folderId, relPath)
    const data = dirEntriesMap[key]
    if (!data) return null
    const subFolders = data.entries.filter(e => e.kind === 'folder')
    if (subFolders.length === 0) return null
    return (
      <div className="hub-pcanvas-outline-tree-children">
        {subFolders.map(sub => {
          const subKey = nodeKey(folderId, sub.relPath)
          const isExpanded = !!outlineExpanded[subKey]
          const isFocused = focusedCard === `node:${subKey}`
          return (
            <div key={subKey}>
              <div
                className={`hub-pcanvas-outline-tree-row ${isFocused ? 'hub-pcanvas-outline-item--active' : ''} ${
                  dropTargetKey === subKey ? 'hub-drop-target-active' : ''
                }`}
                style={{ paddingLeft: 8 + depth * 14 }}
                onDragOver={e => handleFolderDragOver(e, subKey)}
                onDragLeave={() => { if (dropTargetKey === subKey) setDropTargetKey(null); transfer.leave() }}
                onDrop={e => handleFolderDrop(e, folderId, sub.relPath, sub.name)}
              >
                <button
                  type="button"
                  className="hub-pcanvas-outline-chevron"
                  aria-label={isExpanded ? (isZh ? '折叠子目录' : 'Collapse') : (isZh ? '展开子目录' : 'Expand')}
                  onClick={e => {
                    e.stopPropagation()
                    toggleOutlineFolder(folderId, sub.relPath)
                  }}
                >
                  {isExpanded ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                </button>
                <button
                  type="button"
                  className="hub-pcanvas-outline-tree-btn"
                  title={sub.name}
                  onClick={() => focusOutlineFolder(folderId, sub.relPath, sub.name)}
                  onContextMenu={e => {
                    e.preventDefault()
                    e.stopPropagation()
                    setCtxMenu({
                      trigger: e.currentTarget,
                      x: e.clientX,
                      y: e.clientY,
                      items: buildFolderContextMenu(folderId, sub.relPath, sub.name, ctxHandlers),
                    })
                  }}
                >
                  <FileTypeIcon kind="folder" name={sub.name} size={14} />
                  <span className="hub-pcanvas-outline-tree-name">{sub.name}</span>
                  {sub.childCount !== null && (
                    <span className="hub-pcanvas-outline-count">{sub.childCount}</span>
                  )}
                </button>
              </div>
              {isExpanded && depth < 6 && renderOutlineFolderChildren(folderId, sub.relPath, depth + 1)}
            </div>
          )
        })}
      </div>
    )
  }

  // Space key quick toggle preview drawer (macOS Quick Look)
  useEffect(() => {
    if (external.choosing || subpage || viewMode === 'detail' || find.open || actionModal || findSuspended || ctxMenu) return
    const onSpace = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null
      if (e.isComposing || e.keyCode === 229 || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey ||
          (target instanceof Element && target.closest('input,textarea,select,[contenteditable=true],button:not([data-nav-path])'))) return
      if (e.key !== ' ') return
      const button = target instanceof Element ? target.closest<HTMLButtonElement>('button[data-nav-path]') : null
      if (button?.classList.contains('hub-thumbs-crumb')) return
      if (button && stageRef.current?.contains(button)) {
        e.preventDefault()
        const [folderId, ...path] = JSON.parse(button.dataset.navPath!) as string[]
        if (!folderId || !access.current.has(folderId) || reconnecting || relations.draft || todoChoice) return
        const previous = previewTarget && (previewTarget.kind === 'folder' ? previewTarget.relPath : previewTarget.entry.relPath)
        if (!previous || previewTarget?.folderId !== folderId || (previewTarget.kind === 'folder') !== !!button.dataset.navFolder ||
            previous.join('/') !== path.join('/')) {
          setSelectedFile(null)
          if (button.dataset.navFolder) selectFolderTarget(folderId, path, button.dataset.navFolder, true)
          else {
            const row = dirEntriesMap[nodeKey(folderId, path.slice(0, -1))]?.entries.find(item => item.name === path.at(-1))
            if (row?.kind === 'file') {
              selectFileAndPreview(folderId, row)
              setPreviewMode('open')
            }
          }
          return
        }
      }
      if (previewTarget) {
        e.preventDefault()
        setPreviewMode(prev => {
          if (prev === 'open' || prev === 'wide') return 'minimized'
          if (previewTarget.kind === 'folder') {
            loadFolderSummary(previewTarget.folderId, previewTarget.relPath)
          } else {
            loadFilePreview(previewTarget.folderId, previewTarget.entry)
          }
          return 'open'
        })
      }
    }
    window.addEventListener('keydown', onSpace)
    return () => window.removeEventListener('keydown', onSpace)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [external.choosing, subpage, viewMode, find.open, actionModal, findSuspended, ctxMenu, previewTarget, dirEntriesMap, reconnecting, relations.draft, todoChoice])

  // Lazy load real image thumbnails for BOTH 缩略图 view AND Folder Preview drawer!
  const activeThumbEntries = dirEntriesMap[activeThumbKey]?.entries
  useEffect(() => {
    if (!onLoadFilePreview) return
    const imageExts = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp', 'ico', 'avif', 'heic', 'heif', 'tif', 'tiff'])
    const batch: Array<{ folderId: string; entry: HubDirEntry }> = []
    if (viewMode === 'thumbnails' && activeThumbFolder && activeThumbEntries) {
      for (const entry of activeThumbEntries) {
        batch.push({ folderId: activeThumbFolder.id, entry })
      }
    }
    if ((previewMode === 'open' || previewMode === 'wide') && folderSummaryData) {
      for (const entry of folderSummaryData.entries) {
        batch.push({ folderId: folderSummaryData.folderId, entry })
      }
    }
    const pending = batch.filter(({ folderId, entry }) => {
      if (entry.kind !== 'file') return false
      if (!imageExts.has(entry.ext.toLowerCase())) return false
      if (entry.sizeBytes !== null && entry.sizeBytes > 8 * 1024 * 1024) return false
      const k = nodeKey(folderId, entry.relPath)
      return !thumbImages[k]
    })
    if (pending.length === 0) return
    let cancelled = false
    const queue = [...pending.slice(0, 32)]
    const workers = Array.from({ length: Math.min(3, queue.length) }, async () => {
      while (!cancelled && queue.length > 0) {
        const next = queue.shift()
        if (!next) break
        const k = nodeKey(next.folderId, next.entry.relPath)
        const token = access.current.get(next.folderId)
        if (!token) continue
        let proof = previewProofs.current.get(k)
        if (proof === null) continue
        if (proof && expiredProofs.current.has(proof)) {
          proof = await external.fileBinding({ folderId: next.folderId, relPath: next.entry.relPath, kind: 'file' })
          if (!proof || cancelled || access.current.get(next.folderId) !== token) continue
        }
        const read = external.previews.track(k, next.folderId, proof?.stableId)
        try {
          const reply = await onLoadFilePreview(project.id, next.folderId, next.entry.relPath, proof && previewProof(proof))
          if (cancelled || access.current.get(next.folderId) !== token) continue
          if (reply.folderId !== next.folderId || nodeKey(reply.folderId, reply.relPath) !== k) {
            invalidateRoot(next.folderId, 'IDENTITY_CHANGED')
            continue
          }
          const src = reply.streamUrl ?? reply.dataUrl
          if (!cancelled && reply.kind === 'image' && src && read.accept(reply)) {
            setThumbImages(prev => (prev[k] ? prev : { ...prev, [k]: src }))
          }
        } catch (err) {
          if (!cancelled && read.active()) handlePreviewFailure(next.folderId, token, err)
        } finally {
          read.finish()
        }
      }
    })
    void Promise.all(workers)
    return () => { cancelled = true }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewMode, activeThumbFolder?.id, activeThumbKey, activeThumbEntries, previewMode, folderSummaryData])

  function switchView(mode: typeof viewMode) {
    if (mode === viewMode) return
    setViewMode(mode)
    memory.update({ mode })
    if (previewTarget?.kind !== 'file') return
    const { folderId, entry } = previewTarget
    const key = nodeKey(folderId, entry.relPath)
    if (mode === 'canvas') {
      const parents = Object.fromEntries(entry.relPath.map((_, i) => [nodeKey(folderId, entry.relPath.slice(0, i)), true]))
      setExpandedNodes(prev => ({ ...prev, ...parents }))
    }
    if (previewCacheRef.current.has(key) || previewProofs.current.get(key)) {
      loadFilePreview(folderId, entry, true)
    }
  }

  const openPageList = (folderId: string, relPath: string[]) => {
    browseDirectory(folderId, relPath)
    memory.update({ mode: 'list' })
    setViewMode('list')
  }

  const renderPages = (folderId: string, relPath: string[], name: string, open: boolean, list = false) => {
    const key = nodeKey(folderId, relPath)
    const listing = dirEntriesMap[key]
    if (listing && !listing.page) return null
    return <FolderPages page={listing?.page} name={name} zh={isZh} open={open} child={!!relPath.length}
      loading={!!loadingNodes[key]} list={list} showList={() => openPageList(folderId, relPath)}
      read={options => void loadDirNode(folderId, relPath, showHiddenFiles, false, undefined, options)} />
  }

  const renderTreeChildren = (folderId: string, relPath: string[], depth = 0, anchor?: string) => {
    const key = nodeKey(folderId, relPath)
    const loading = !!loadingNodes[key]
    const data = find.extra[key] ?? dirEntriesMap[key]
    const page = dirEntriesMap[key]?.page
    if (loading && (!data || page?.summaryOnly)) {
      return (
        <div className="hub-pcanvas-tree-children hub-pcanvas-tree-children--single">
          <div className="hub-pcanvas-tree-row">
            <span className="hub-pcanvas-node-pill" style={{ color: 'var(--muted)', cursor: 'default' }}>
              {isZh ? '正在读取目录…' : 'Loading…'}
            </span>
          </div>
        </div>
      )
    }
    if (!data) return null
    if (data.entries.length === 0) {
      if (page && (!page.complete || page.summaryOnly)) return null
      return (
        <div className="hub-pcanvas-tree-children hub-pcanvas-tree-children--single">
          <div className="hub-pcanvas-tree-row">
            <span className="hub-pcanvas-node-pill" style={{ color: 'var(--muted)', cursor: 'default' }}>
              {isZh ? '空文件夹' : 'Empty folder'}
            </span>
          </div>
        </div>
      )
    }
    const { entries: sortedEntries, sortMode } = sortAndFilterEntries(
      data.entries,
      folderId,
      key,
      canvasMeta,
      showHiddenFiles,
      !!page,
    )
    const visibleEntries = anchor ? sortedEntries.filter(entry => entry.name === anchor && entry.kind === 'folder') : sortedEntries.slice(0, 28)
    const matched = find.branches.get(key)
    if (matched) {
      for (const entry of sortedEntries) {
        if (matched.has(entry.name) && !visibleEntries.includes(entry)) visibleEntries.push(entry)
      }
    }
    // 定位的祖先与目标可能位于折叠的第 29 项以后。只临时补入已核实的这一条分支。
    const pinnedPath = selectedFile?.folderId === folderId ? selectedFile.entry.relPath
      : located?.folderId === folderId ? located.relPath : undefined
    const branch = pinnedPath && relPath.every((part, i) => pinnedPath[i] === part)
      ? pinnedPath[relPath.length] : undefined
    const pinned = branch && data.entries.find(entry => entry.name === branch)
    if (!anchor && pinned && !visibleEntries.includes(pinned)) visibleEntries.push(pinned)
    const hiddenMore = anchor ? 0 : sortedEntries.filter(item => !visibleEntries.includes(item)).length
    return (
      <div
        className={`hub-pcanvas-tree-children ${
          visibleEntries.length === 1 && hiddenMore <= 0 ? 'hub-pcanvas-tree-children--single' : ''
        }`}
      >
        {visibleEntries.map(entry => {
          const sequence = sequenceLabel(canvasMeta, page, entry, sortMode === 'sequence', sortedEntries.indexOf(entry))
          const childKey = nodeKey(folderId, entry.relPath)
          const isFolder = entry.kind === 'folder'
          const isOpen = isFolder && (!!expandedNodes[childKey] || find.branches.has(childKey))
          const nodeMeta = getNodeMeta(displayMeta, childKey)
          const isTopicHit = activeTopicNodes.has('node:' + childKey)
          const isMultiSelected = selectedKeySet.has(childKey)
          const isDropHere = isFolder && dropTargetKey === childKey
          const itemObj: SelectedCanvasItem = {
            folderId,
            relPath: entry.relPath,
            name: entry.name,
            kind: isFolder ? 'folder' : 'file',
            key: childKey,
          }
          const isSelected =
            isMultiSelected ||
            (!isFolder &&
              selectedFile?.folderId === folderId &&
              selectedFile.entry.relPath.join('/') === entry.relPath.join('/')) ||
            focusedCard === `node:${childKey}` ||
            isTopicHit
          return (
            <div key={childKey} className="hub-pcanvas-tree-row" {...branchAttrs(colorMeta, folderId, entry.relPath)}>
              <div className={isFolder ? 'hub-page-child' : undefined}
                onContextMenu={isFolder ? e => {
                  if ((e.target as HTMLElement).closest('button, input, select, textarea, a')) {
                    e.stopPropagation()
                    return
                  }
                  const title = e.currentTarget.querySelector<HTMLElement>('.hub-pcanvas-node-pill')
                  openItemContextMenu(e, itemObj, entry, title ?? e.currentTarget)
                } : undefined}>
              <div className="hub-pcanvas-pill-wrap" data-canvas-node-key={`node:${childKey}`}
                data-share-directory={nodeMeta.hidden ? undefined : childKey} data-share-folder={folderId}>
                <button
                  type="button"
                  draggable={!readOnly && !busy}
                  className={`hub-pcanvas-node-pill ${isFolder ? 'hub-pcanvas-node-pill--folder' : ''} ${
                    isSelected ? 'hub-pcanvas-node-pill--selected' : ''
                  } ${isMultiSelected ? 'hub-multi-selected' : ''} ${
                    isDropHere ? 'hub-drop-target-active' : ''
                  } ${nodeMeta.hidden ? 'hub-pcanvas-node-pill--dimmed' : ''}`}
                  title={nodeMeta.note ? `${entry.name}\n${isZh ? '备注：' : 'Note · '}${nodeMeta.note}` : entry.name}
                  data-nav-path={JSON.stringify([folderId, ...entry.relPath])}
                  data-nav-folder={isFolder ? entry.name : undefined}
                  aria-expanded={isFolder ? isOpen : undefined}
                  onKeyDown={e => nodeShortcut(e, itemObj, entry)}
                  onDragStart={e => startDragItems(e, itemObj)}
                  onDragEnd={finishDrag}
                  onDragOver={e => { if (isFolder) handleFolderDragOver(e, childKey) }}
                  onDragLeave={() => { if (isFolder && dropTargetKey === childKey) setDropTargetKey(null); transfer.leave() }}
                  onDrop={e => { if (isFolder) handleFolderDrop(e, folderId, entry.relPath, entry.name) }}
                  onClick={e => {
                    if (relations.draft?.picking) {
                      relations.choose(fileNode(folderId, entry.relPath, itemObj.kind))
                      return
                    }
                    if (toggleMultiSelect(itemObj, e)) return
                    if (isFolder) {
                      toggleDirNode(folderId, entry.relPath)
                      selectFolderTarget(folderId, entry.relPath, entry.name, false)
                    } else {
                      selectFileAndPreview(folderId, entry, e)
                    }
                  }}
                  onDoubleClick={() => {
                    if (!isFolder && !reconnecting && !relations.draft?.picking) external.file(folderId, entry, 'openPreferred')
                  }}
                  onContextMenu={e => openItemContextMenu(e, itemObj, entry)}
                >
                  {isFolder ? (
                    isOpen ? (
                      <ChevronDown size={13} style={{ color: 'var(--muted)', flexShrink: 0 }} />
                    ) : (
                      <ChevronRight size={13} style={{ color: 'var(--muted)', flexShrink: 0 }} />
                    )
                  ) : null}
                  {sequence && <span className="hub-pcanvas-seq-num">{sequence}</span>}
                  {nodeMeta.pinned && <Pin size={11} style={{ color: '#f59e0b', flexShrink: 0 }} />}
                  {renderEntryIcon(entry)}
                  <span className="hub-pcanvas-node-name">{entry.name}</span>
                  <ReasonMark text={entry.reasonBefore} zh={isZh} />
                  {nodeMeta.versionStatus && (
                    <span className={`hub-node-ver-badge hub-node-ver-badge--${nodeMeta.versionStatus}`}>
                      {nodeMeta.versionStatus === 'final'
                        ? (isZh ? '定稿' : 'Final')
                        : nodeMeta.versionStatus === 'review'
                          ? (isZh ? '送审' : 'Review')
                          : (isZh ? '草稿' : 'Draft')}
                    </span>
                  )}
                  {isFolder && entry.childCount !== null ? (
                    <span className="hub-pcanvas-node-meta">{entry.childCount}</span>
                  ) : !isFolder && entry.sizeBytes !== null ? (
                    <span className="hub-pcanvas-node-meta">{formatBytes(entry.sizeBytes)}</span>
                  ) : null}
                </button>
                {canManageOriginals && !readOnly && <CreateHandle name={entry.name} zh={isZh} sibling={!isFolder}
                  disabled={busy || !!relations.draft?.picking || reconnecting}
                  open={() => void transfer.create(folderId, isFolder ? entry.relPath : relPath)} />}
                {noteMarker(childKey, entry.name, itemObj)}
                {renderTodoBadge(childKey, isFolder ? 'folder' : 'file')}
                {isFolder && (
                  <button
                    type="button"
                    className="hub-pcanvas-pill-preview-btn"
                    title={isZh ? '在右侧预览该文件夹内容' : 'Preview folder contents'}
                    aria-label={isZh ? `预览文件夹 ${entry.name}` : `Preview folder ${entry.name}`}
                    onClick={e => {
                      e.stopPropagation()
                      selectFolderTarget(folderId, entry.relPath, entry.name, true)
                    }}
                  >
                    <Eye size={12} />
                  </button>
                )}
              </div>
              {isFolder && page && renderPages(folderId, entry.relPath, entry.name, isOpen)}
              </div>
              {isFolder && isOpen && (depth < 5 || entry === pinned || matched?.has(entry.name)) && renderTreeChildren(folderId, entry.relPath, depth + 1)}
            </div>
          )
        })}
        {hiddenMore > 0 && (
          <div className="hub-pcanvas-tree-row">
            <button
              type="button"
              className="hub-pcanvas-node-pill"
              style={{ color: 'var(--accent)' }}
              onClick={() => page ? openPageList(folderId, relPath) : void onOpenFolderBrowser(project.id, folderId)}
            >
              <span>{page ? (isZh ? `本页另有 ${hiddenMore} 项，查看列表` : `${hiddenMore} more on this page · View list`)
                : (isZh ? `还有 ${hiddenMore} 项，打开完整目录查看…` : `${hiddenMore} more items…`)}</span>
            </button>
          </div>
        )}
      </div>
    )
  }

  const text = useProjectText(project, state.revision, onUpdateProject)
  const projectFields = {project, state, zh:isZh, readOnly:readOnly || busy || !!opening, update:onUpdateProject}
  const owners = useMemo(() => ownerOptions(state), [state.contacts])
  const [confirmDelete, setConfirmDelete] = useState<number | null>(null)
  const [deleteError, setDeleteError] = useState('')

  // Scoped todo inline form
  const [newTodoTitle, setNewTodoTitle] = useState('')
  const [newTodoDue, setNewTodoDue] = useState('')
  const [addingTodo, setAddingTodo] = useState(false)
  const [showCompletedTodos, setShowCompletedTodos] = useState(false)

  // 旧项目成员原样保留。通讯录指派按空间联系人 ID 展示，不复制联系方式。
  const assigned = (state.contactAssignments ?? []).filter(a => a.projectId === project.id)
  const people = (state.contacts ?? []).filter(c => assigned.some(a => a.contactId === c.id))
  const peopleCount = people.length + project.members.length
  const displayField = (key: string, fallback: string, hasValue: boolean) => {
    const field = state.prefs.fieldLabels[key]
    return {
      label: field?.label.trim() || fallback,
      visible: field?.visibility !== 'hidden' && (field?.visibility !== 'nonEmpty' || hasValue),
    }
  }
  const departmentField = displayField('department', isZh ? '对接部门' : 'Department', !!project.department.trim())
  const codeField = displayField('code', isZh ? '项目编号' : 'Project code', !!project.code.trim())
  const notesField = displayField('notes', isZh ? '项目备注' : 'Notes', !!project.notes.trim())
  const typeField = displayField('projectType', isZh ? '项目类型' : 'Type', !!project.projectType.trim())
  const startField = displayField('startDate', isZh ? '开始日期' : 'Start date', !!project.startDate)
  const dueField = displayField('dueDate', isZh ? '截止日期' : 'Due date', !!project.dueDate)
  const membersField = displayField('members', isZh ? '人员' : 'Members', peopleCount > 0)
  const assignContact = !readOnly && membersField.visible && (
    <button className="hub-btn hub-btn--sm" type="button" disabled={busy} onClick={() => onContacts()}>
      <UserPlus size={13} />{isZh ? '从通讯录指派' : 'Assign contact'}
    </button>
  )
  // 人员档案区已提升至画布顶部非缩放档案带，不再随画布缩放而缩小。
  const compactContacts = false
  const projectContacts = <div className="hub-project-contacts">
    {assignContact}
    {people.map(c => <button type="button" key={c.id} data-canvas-node-key={'contact:' + c.id}
      className="hub-btn hub-btn--sm" onClick={() => onContacts(c.id)}>
      {[c.name, c.org, ...new Set(assigned.filter(a => a.contactId === c.id).map(a => a.role))].filter(Boolean).join(' · ')}
    </button>)}
  </div>
  const [memberName, setMemberName] = useState('')
  const [memberRole, setMemberRole] = useState<HubMemberRole>('participant')
  const [memberNote, setMemberNote] = useState('')
  const [showMemberForm, setShowMemberForm] = useState(false)

  const memberRevision = useRef<number | null>(null)

  // 图与根目录异步到达。只在首次交互前跟随可用空间，不能覆盖手动缩放、平移或定位。
  useLayoutEffect(() => {
    const stage = stageRef.current
    const graph = viewportRef.current?.querySelector('.hub-pcanvas-graph')
    if (!stage || !graph || initial.camera || searchJump || locateTodoId || inboxJump) return
    const fit = () => {
      if (stage.clientWidth || stage.getBoundingClientRect().width) navigation.fit()
    }
    const observer = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(fit)
    observer?.observe(stage)
    observer?.observe(graph)
    fit()
    const controller = new AbortController()
    const stop = () => {
      observer?.disconnect()
      controller.abort()
    }
    for (const event of ['pointerdown', 'keydown', 'wheel', 'click']) {
      stage.closest('.hub-pcanvas-page')?.addEventListener(event, stop, { capture: true, signal: controller.signal })
    }
    return stop
  }, [project.id])

  useEffect(() => {
    if (!inboxJump || inboxJump.projectId !== project.id || viewMode !== 'canvas') return
    onInboxLocated()
    setPreviewMode('closed')
    setOnlyTodosMode(false)
    const key = 'card:' + inboxJump.cardId
    setFocusedCard(key)
    panCanvasToNode(key, true)
  }, [project.id, inboxJump, viewMode])

  const currentStage = useMemo(
    () => state.prefs.stages.find(s => s.id === project.stageId) ?? null,
    [state.prefs.stages, project.stageId],
  )

  const projectTodos = useMemo(
    () => state.todos.filter(t => t.projectId === project.id),
    [state.todos, project.id],
  )

  const openTodos = useMemo(
    () =>
      projectTodos
        .filter(t => !t.completed)
        .slice()
        .sort((a, b) => (a.dueDate ?? '9999-12-31').localeCompare(b.dueDate ?? '9999-12-31')),
    [projectTodos],
  )

  const completedTodos = useMemo(
    () =>
      projectTodos
        .filter(t => t.completed)
        .slice()
        .sort((a, b) => (b.completedAt ?? b.updatedAt) - (a.completedAt ?? a.updatedAt)),
    [projectTodos],
  )

  const handleAddTodo = async () => {
    const trimmed = newTodoTitle.trim()
    if (!trimmed || readOnly || addingTodo) return
    setAddingTodo(true)
    try {
      const saved = await onUpsertTodo({
        title: trimmed,
        projectId: project.id,
        dueDate: newTodoDue || null,
      })
      if (!saved) return
      setNewTodoTitle('')
      setNewTodoDue('')
    } finally {
      setAddingTodo(false)
    }
  }

  const handleAddMember = async () => {
    const trimmed = memberName.trim()
    if (!trimmed || readOnly) return
    const nextMember: HubMember = {
      id: makeLocalId('mem'),
      name: trimmed,
      role: memberRole,
      note: memberNote.trim(),
    }
    if (!await onUpdateProject(project.id, {
      members: [...project.members, nextMember],
    }, memberRevision.current ?? state.revision)) return
    memberRevision.current = null
    setMemberName('')
    setMemberNote('')
    setShowMemberForm(false)
  }

  const handleRemoveMember = async (memberId: string) => {
    if (readOnly) return
    await onUpdateProject(project.id, {
      members: project.members.filter(m => m.id !== memberId),
    })
  }

  const roleLabel = (role: HubMemberRole) => {
    if (role === 'owner') return isZh ? '负责人' : 'Owner'
    if (role === 'participant') return isZh ? '参与人' : 'Participant'
    return isZh ? '联系人' : 'Contact'
  }

  const ledgerFocusRafRef = useRef<number | null>(null)
  useEffect(() => () => {
    if (ledgerFocusRafRef.current !== null) cancelAnimationFrame(ledgerFocusRafRef.current)
  }, [])

  const focusNode = (card: string) => {
    if (card === 'todos' || card === 'info' || card === 'members') {
      if (!showLeftCards) setShowLeftCards(true)
      setFocusedCard(card)
      if (ledgerFocusRafRef.current !== null) cancelAnimationFrame(ledgerFocusRafRef.current)
      const beforeActive = document.activeElement
      ledgerFocusRafRef.current = requestAnimationFrame(() => {
        ledgerFocusRafRef.current = null
        const pane = stageRef.current?.querySelector<HTMLElement>(`[data-ledger-pane="${card}"]`)
        if (!pane) return
        if (typeof pane.scrollIntoView === 'function') {
          pane.scrollIntoView({ block: 'nearest', inline: 'nearest' })
        }
        // 若用户在同一帧已切换到其他输入控件（包括同面板内的后续字段），绝不抢回焦点。
        const currentActive = document.activeElement
        if (currentActive && currentActive !== beforeActive && currentActive !== document.body) {
          return
        }
        const focusable = pane.querySelector<HTMLElement>('input:not(:disabled), textarea:not(:disabled), button:not(:disabled)')
        ;(focusable ?? pane).focus({ preventScroll: true })
      })
      return
    }
    setFocusedCard(card)
    setPan({ x: -80, y: 0 })
  }

  const handleStagePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return
    const target = e.target as HTMLElement
    if (
      target.closest(
        'button, input, textarea, select, a, .hub-pcanvas-ledger, .hub-free-card, .hub-pcanvas-card, .hub-pcanvas-center, .hub-page-child, .hub-pcanvas-folder-root, .hub-pcanvas-node-pill, .hub-pcanvas-outline, .hub-pcanvas-zoombar, .hub-preview-minimized-pill',
      )
    ) {
      return
    }
    setFocusedCard(null)
    e.preventDefault()
    e.currentTarget.setPointerCapture?.(e.pointerId)
    setPanning(true)
    panOriginRef.current = {
      x: e.clientX,
      y: e.clientY,
      panX: livePanRef.current.x,
      panY: livePanRef.current.y,
    }
  }

  const handleStagePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!panning || !panOriginRef.current) return
    const dx = e.clientX - panOriginRef.current.x
    const dy = e.clientY - panOriginRef.current.y
    livePanRef.current = {
      x: panOriginRef.current.panX + dx,
      y: panOriginRef.current.panY + dy,
    }
    scheduleViewportTransform()
  }

  const handleStagePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (panning) {
      try {
        e.currentTarget.releasePointerCapture?.(e.pointerId)
      } catch {
        // ignore if not captured
      }
      setPan({ ...livePanRef.current })
      if (!scope && !find.open) memory.camera(livePanRef.current, liveZoomRef.current)
    }
    setPanning(false)
    panOriginRef.current = null
  }

  // 非 passive 原生 wheel 监听：双指滑动/滚轮平移与捏合缩放直接写 GPU translate3d（零 React 重渲染，120fps 丝滑）
  useEffect(() => {
    if (viewMode !== 'canvas') return
    const stage = stageRef.current
    if (!stage) return

    const canInnerScroll = (el: HTMLElement | null, dx: number, dy: number): boolean => {
      if (!el) return false
      const scrollY = Math.abs(dy) >= Math.abs(dx)
      if (scrollY) {
        if (el.scrollHeight <= el.clientHeight + 1) return false
        if (dy < 0 && el.scrollTop <= 0) return false
        if (dy > 0 && el.scrollTop + el.clientHeight >= el.scrollHeight - 1) return false
        return true
      }
      if (el.scrollWidth <= el.clientWidth + 1) return false
      if (dx < 0 && el.scrollLeft <= 0) return false
      if (dx > 0 && el.scrollLeft + el.clientWidth >= el.scrollWidth - 1) return false
      return true
    }

    const onWheel = (e: WheelEvent) => {
      const target = e.target as HTMLElement | null
      if (target?.closest('.hub-pcanvas-ledger')) return
      const scrollable = target?.closest('.hub-reference-entries, .hub-pcanvas-card-body, .hub-pcanvas-outline, .hub-pcanvas-file-bar') as HTMLElement | null
      if (!e.ctrlKey && !e.metaKey && canInnerScroll(scrollable, e.deltaX, e.deltaY)) {
        return
      }
      e.preventDefault()

      // 规范化不同设备/滚轮行模式下的 delta 像素值
      const scaleFactor = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? stage.clientHeight : 1
      const dx = e.deltaX * scaleFactor
      const dy = e.deltaY * scaleFactor

      if (e.ctrlKey || e.metaKey) {
        // Mac 触控板捏合缩放 / Ctrl+滚轮：指数平滑连续缩放
        const factor = Math.exp(-dy * 0.008)
        const nextZoom = Math.max(0.01, Math.min(1.6, liveZoomRef.current * factor))
        liveZoomRef.current = Number(nextZoom.toFixed(3))
      } else {
        livePanRef.current = {
          x: livePanRef.current.x - dx,
          y: livePanRef.current.y - dy,
        }
      }

      scheduleViewportTransform()

      if (wheelCommitTimerRef.current !== null) {
        window.clearTimeout(wheelCommitTimerRef.current)
      }
      wheelCommitTimerRef.current = window.setTimeout(() => {
        wheelCommitTimerRef.current = null
        setPan({ ...livePanRef.current })
        const scale = Math.max(0.01, Number(liveZoomRef.current.toFixed(2)))
        setZoom(scale)
        if (!find.open && !scope) memory.camera(livePanRef.current, scale)
      }, 140)
    }

    stage.addEventListener('wheel', onWheel, { passive: false })
    return () => {
      stage.removeEventListener('wheel', onWheel)
    }
  }, [viewMode, memory, find.open, scope])

  const changeZoom = (scale: number) => {
    setZoom(scale)
    if (!find.open && !scope) memory.camera(livePanRef.current, scale)
  }

  const renderBranch = (folder: HubProject['folders'][number], side: 'left' | 'right') => {
    if (scope && scope.folderId !== folder.id) return null
    if (scope?.relPath.length) {
      return <div key={folder.id} className="hub-pcanvas-folder-branch hub-branch-anchor"
        {...branchAttrs(colorMeta, folder.id, scope.relPath)}>
        {renderTreeChildren(folder.id, scope.relPath.slice(0, -1), -1, scope.name)}
      </div>
    }
    const offline = folder.status === 'offline'
    const rootKey = nodeKey(folder.id, [])
    const rootOpen = !offline && (!!expandedNodes[rootKey] || find.branches.has(rootKey))
    const rootData = dirEntriesMap[rootKey]
    return (
      <div key={folder.id} data-branch-side={side} className="hub-pcanvas-folder-branch"
        {...(offline ? {} : branchAttrs(colorMeta, folder.id, []))}>
        <div
          data-canvas-node-key={`folder:${folder.id}`}
          data-share-directory={offline || getNodeMeta(displayMeta, rootKey).hidden ? undefined : rootKey}
          data-share-folder={folder.id}
          tabIndex={-1}
          className={`hub-pcanvas-folder-root ${focusedCard === `folder:${folder.id}` || activeTopicNodes.has('folder:' + folder.id) ? 'hub-pcanvas-card--focused' : ''} ${
            dropTargetKey === rootKey ? 'hub-drop-target-active' : ''
          }`}
          onDragOver={e => handleFolderDragOver(e, rootKey)}
          onDragLeave={() => { if (dropTargetKey === rootKey) setDropTargetKey(null); transfer.leave() }}
          onDrop={e => handleFolderDrop(e, folder.id, [], folder.name)}
          onPointerDown={() => {
            if (offline) return
            if (relations.draft?.picking) return
            selectFolderTarget(folder.id, [], folder.name, false)
          }}
          onClickCapture={e => {
            if (!offline && relations.draft?.picking && !(e.target as Element).closest('.hub-icon-btn, .hub-folder-page')) {
              e.stopPropagation()
              relations.choose(fileNode(folder.id, [], 'folder'))
            }
          }}
          onFocusCapture={() => setFocusedCard(`folder:${folder.id}`)}
          onContextMenu={e => {
            e.preventDefault()
            e.stopPropagation()
            if (offline) return
            setCtxMenu({
              trigger: e.currentTarget,
              x: e.clientX,
              y: e.clientY,
              items: buildFolderContextMenu(folder.id, [], folder.name, ctxHandlers),
            })
          }}
        >
          <div className="hub-pcanvas-folder-root-head">
            <button
              type="button"
              className="hub-pcanvas-folder-toggle"
              data-nav-path={JSON.stringify([folder.id])}
              data-nav-folder={folder.name}
              aria-expanded={rootOpen}
              disabled={offline}
              draggable={!offline && !readOnly && !busy}
              onKeyDown={e => nodeShortcut(e, { folderId: folder.id, relPath: [], kind: 'folder', key: rootKey, name: folder.name })}
              onDragStart={e => startDragItems(e, { folderId: folder.id, relPath: [], kind: 'folder', key: rootKey, name: folder.name })}
              onDragEnd={finishDrag}
              onClick={() => {
                toggleDirNode(folder.id, [])
                selectFolderTarget(folder.id, [], folder.name, false)
              }}
            >
              {rootOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
              <FileTypeIcon kind="folder" name={folder.name} size={17} />
              <span title={folder.name} style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                {folder.name}
              </span>
              {rootData && !rootData.page && (
                <span className="hub-pcanvas-node-meta">{rootData.totalCount}</span>
              )}
            </button>
            {!offline && renderTodoBadge(rootKey, 'folder')}
            <button
              type="button"
              className="hub-icon-btn"
              style={{ width: 24, height: 24 }}
              disabled={offline}
              title={isZh ? '在右侧预览该文件夹内容' : 'Preview folder contents'}
              aria-label={isZh ? `预览文件夹 ${folder.name}` : `Preview ${folder.name}`}
              onClick={e => {
                e.stopPropagation()
                selectFolderTarget(folder.id, [], folder.name, true)
              }}
            >
              <Eye size={12} />
            </button>
            <button
              type="button"
              className="hub-icon-btn"
              style={{ width: 24, height: 24 }}
              disabled={offline}
              title={isZh ? '刷新目录' : 'Refresh'}
              aria-label={isZh ? '刷新目录' : 'Refresh'}
              onClick={() => void loadDirNode(folder.id, [], showHiddenFiles, false, undefined,
                { groupBy: rootData?.page?.groupBy ?? 'none', summaryOnly: !rootOpen })}
            >
              <RefreshCw size={12} />
            </button>
            <button
              type="button"
              className="hub-icon-btn"
              style={{ width: 24, height: 24 }}
              disabled={offline || busy}
              title={isZh ? '打开目录管理（版本组 / 快照 / 改名）' : 'Open catalog / snapshots / rename'}
              aria-label={isZh ? '目录管理与快照' : 'Catalog & snapshots'}
              onClick={() => void onOpenFolderBrowser(project.id, folder.id)}
            >
              <SlidersHorizontal size={12} />
            </button>
            <button
              type="button"
              className="hub-icon-btn"
              style={{ width: 24, height: 24 }}
              disabled={readOnly || busy}
              title={isZh ? '解除关联（不删除本地原件）' : 'Unlink folder'}
              aria-label={isZh ? '解除关联' : 'Unlink folder'}
              onClick={() => void onUnlinkFolder(project.id, folder.id)}
            >
              <Unlink size={12} />
            </button>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
            <span
              style={{ fontSize: 11, color: 'var(--muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
              title={folder.displayPath}
            >
              {folder.displayPath}
            </span>
            {!offline && canManageOriginals && !readOnly && <CreateHandle name={folder.name} zh={isZh}
              disabled={busy || !!relations.draft?.picking || reconnecting}
              open={() => void transfer.create(folder.id, [])} />}
            {!offline && noteMarker(rootKey, folder.name, { folderId: folder.id, kind: 'folder', relPath: [] })}
            <span className={`hub-badge ${offline ? 'hub-badge--danger' : 'hub-badge--success'}`} style={{ fontSize: 10.5, padding: '1px 6px' }}>
              {offline ? (isZh ? '离线' : 'Offline') : (isZh ? '在线' : 'Live')}
            </span>
          </div>
          {offline ? folderRecovery(folder.id) : renderPages(folder.id, [], folder.name, rootOpen)}
        </div>
        {rootOpen && renderTreeChildren(folder.id, [], 0)}
      </div>
    )
  }

  function openShare() {
    const stage = stageRef.current
    if (!stage || sourceBlocked || busy || viewMode !== 'canvas' || subpage) return
    const directories = captureShareDirectories(stage, id => access.current.has(id) && visibleRoots.has(id))
    const { choices, aliases } = canvasShareOptions(canvasMeta, visibleCards, directories)
    const available = new Set(choices)
    const canonical = (key: string) => aliases.get(key) ?? key
    const originalFocus = focusedCard?.startsWith('node:') ? focusedCard.slice(5)
      : focusedCard?.startsWith('folder:') ? nodeKey(focusedCard.slice(7), []) : focusedCard
    const focused = originalFocus ? canonical(originalFocus) : undefined
    const selected = selectedItems.map(item => canonical(item.key)).filter(key => available.has(key))
    if (!selected.length && focused && available.has(focused)) selected.push(focused)
    const folderIds = new Set(directories.map(row => row.folderId))
    for (const card of visibleCards) {
      const folderId = card.reference?.folderId
      if (folderId && visibleRoots.has(folderId) && access.current.has(folderId)) folderIds.add(folderId)
    }
    closeContextMenu()
    setShare({
      spaceId: state.spaceId, projectId: project.id, expectedRevision: state.revision, epoch: inboxEpoch,
      choices, aliases,
      visibleKeys: [...new Set(directories.map(row => row.id))], selected: [...new Set(selected)],
      folderIds: [...folderIds],
      focused: focused && available.has(focused) ? focused : undefined,
    })
  }
  const shareBlocked = !!share && (share.spaceId !== state.spaceId || share.expectedRevision !== state.revision ||
    share.epoch !== inboxEpoch || share.projectId !== project.id || !!sourceBlocked ||
    share.folderIds.some(id => !visibleRoots.has(id) || !access.current.has(id)))

  return (<>
    {share && <CanvasShare session={session} capture={share} zh={isZh}
      busy={busy} readOnly={readOnly} blocked={shareBlocked} expired={() => onShareExpired?.()} stale={() => onShareStale?.()}
      back={() => {
        setShare(undefined)
        requestAnimationFrame(() => shareTrigger.current?.focus())
      }} />}
    <section className="hub-pcanvas-page" aria-label={project.name} hidden={!!share} inert={!!share}
      style={share ? { display: 'none' } : undefined}
      onClickCapture={previewDouble.capture} onDoubleClickCapture={previewDouble.capture}
      data-search-dirty={!!(transfer.renameForm || transfer.original?.name || transfer.original?.path || transfer.creation?.draft.name || newTodoTitle || newTodoDue || memberName || memberNote || relations.draft || actionModal ||
        text.dirty)}>
      {orderPage && orderPage.spaceId === state.spaceId && orderPage.projectId === project.id &&
        <BranchOrderPage session={session} scope={orderPage} zh={isZh} busy={busy} meta={committed} expired={orderExpired}
          folderName={project.folders.find(folder => folder.id === orderPage.folderId)?.name ?? ''}
          close={() => setOrderPage(null)} revoke={invalidateRoot} save={(meta, revision, rootId) => {
            orderKeys.current.set(rootId, nodeKey(orderPage.folderId, orderPage.relPath))
            return persistCanvasMeta(meta, revision)
          }} />}
      <CanvasTransfer flow={transfer} />
      {/* 顶栏面包屑、导图/表单切换与织档专业套件入口 */}
      <header className="hub-topbar" style={{ flexShrink: 0, padding: '10px 18px', borderBottom: '1px solid var(--line)' }}>
        <div className="hub-breadcrumb">
          <button
            type="button"
            className="hub-btn hub-btn--ghost hub-btn--sm"
            onClick={onBack}
          >
            <ArrowLeft />
            <span>{isZh ? '项目' : 'Projects'}</span>
          </button>
          <ChevronRight size={15} />
          <h1 className="hub-breadcrumb-current" style={{ margin: 0, fontSize: 15 }}>
            {project.name}
          </h1>
          {codeField.visible && project.code && <span className="hub-badge hub-num">{project.code}</span>}
        </div>

        <div className="hub-topbar-actions hub-canvas-actions">
          {find.tool}
          <button type="button" className="hub-btn hub-btn--sm" aria-label={isZh ? '跨项目收集箱' : 'Workspace inbox'}
            title={isZh ? '跨项目收集箱' : 'Workspace inbox'} aria-expanded={inbox.open}
            onClick={inbox.open && viewMode === 'canvas' ? inbox.close : inbox.show}><Inbox size={14} /></button>
          <button type="button" className="hub-btn hub-btn--sm" disabled={busy || opening} onClick={() => onDelivery()}
            title={isZh ? '交付记录' : 'Delivery history'} aria-label={isZh ? '交付记录' : 'Delivery history'}>
            <Package size={14} />
          </button>
          {viewMode === 'canvas' && <button type="button" ref={shareTrigger} className="hub-btn hub-btn--sm"
            disabled={busy || opening || subpage || sourceBlocked} onClick={openShare}>
            <Share2 size={14} /><span>{isZh ? '离线分享' : 'Offline share'}</span>
          </button>}
          {onActivity && <button type="button" className="hub-btn hub-btn--sm" disabled={busy || opening}
            onClick={onActivity}>{isZh ? '项目动态' : 'Project activity'}</button>}
          {onTemplatePlan && <button type="button" className="hub-btn hub-btn--sm" onClick={onTemplatePlan}>
            {isZh ? '模板计划' : 'Template plan'}
          </button>}
          <button type="button" className="hub-btn hub-btn--sm" disabled={busy || opening} onClick={onSchedule}
            title={isZh ? '甘特图' : 'Gantt chart'} aria-label={isZh ? '甘特图' : 'Gantt chart'}>
            <GanttChart size={14} />
          </button>
          <button type="button" className="hub-btn hub-btn--sm" disabled={busy || opening} onClick={onFamily}
            title={isZh ? '子项目' : 'Subprojects'} aria-label={isZh ? '子项目' : 'Subprojects'}>
            <Network size={14} />
          </button>
          <button type="button" className="hub-btn hub-btn--sm" disabled={busy} onClick={onVersions}>
            <RotateCcw size={14} />{isZh ? '版本组' : 'Versions'}
          </button>
          <button
            type="button"
            className={`hub-btn hub-btn--sm ${showHiddenFiles ? 'hub-btn--primary' : ''}`}
            title={isZh ? '显示已隐藏的文件' : 'Show hidden files'}
            onClick={toggleHiddenFiles}
          >
            {showHiddenFiles ? <Eye size={14} /> : <EyeOff size={14} />}
            <span>{isZh ? '隐藏文件' : 'Hidden'}</span>
          </button>
          <div className="hub-seg" role="group" aria-label={isZh ? '项目视图' : 'Project view'}>
            <button
              type="button"
              className={viewMode === 'canvas' ? 'hub-seg-active' : ''}
              aria-pressed={viewMode === 'canvas'}
              onClick={() => switchView('canvas')}
              title={isZh ? '导图画布' : 'Canvas'}
            >
              <GitFork size={14} />
              <span>{isZh ? '导图画布' : 'Canvas'}</span>
            </button>
            <button
              type="button"
              className={viewMode === 'thumbnails' ? 'hub-seg-active' : ''}
              aria-pressed={viewMode === 'thumbnails'}
              onClick={() => switchView('thumbnails')}
              title={isZh ? '缩略图' : 'Thumbnails'}
            >
              <LayoutGrid size={14} />
              <span>{isZh ? '缩略图' : 'Thumbnails'}</span>
            </button>
            <button
              type="button"
              className={viewMode === 'list' ? 'hub-seg-active' : ''}
              aria-pressed={viewMode === 'list'}
              onClick={() => switchView('list')}
              title={isZh ? '详细列表' : 'List'}
            >
              <Table2 size={14} />
              <span>{isZh ? '详细列表' : 'List'}</span>
            </button>
            <button
              type="button"
              className={viewMode === 'detail' ? 'hub-seg-active' : ''}
              aria-pressed={viewMode === 'detail'}
              onClick={() => switchView('detail')}
              title={isZh ? '详情表单' : 'Details'}
            >
              <LayoutList size={14} />
              <span>{isZh ? '详情表单' : 'Details'}</span>
            </button>
          </div>

          {viewMode !== 'detail' && (
            <button
              type="button"
              className={`hub-btn hub-btn--sm ${previewMode === 'open' || previewMode === 'wide' ? 'hub-btn--primary' : ''}`}
              title={isZh ? '打开或关闭右侧文件/文件夹预览面板 (Space)' : 'Toggle preview panel (Space)'}
              onClick={() => {
                if (previewMode === 'open' || previewMode === 'wide') {
                  setPreviewMode('closed')
                  return
                }
                setPreviewMode('open')
                if (previewTarget) {
                  if (previewTarget.kind === 'folder') {
                    loadFolderSummary(previewTarget.folderId, previewTarget.relPath)
                  } else {
                    loadFilePreview(previewTarget.folderId, previewTarget.entry)
                  }
                } else {
                  const defaultFolder = activeThumbFolder ?? project.folders.find(f => f.status === 'available')
                  if (defaultFolder?.status === 'available' && access.current.has(defaultFolder.id)) {
                    const rel = viewMode === 'canvas' ? [] : thumbPath
                    const name = rel.length > 0 ? rel[rel.length - 1]! : defaultFolder.name
                    setPreviewTarget({ kind: 'folder', folderId: defaultFolder.id, relPath: rel, name })
                    loadFolderSummary(defaultFolder.id, rel)
                  }
                }
              }}
            >
              <PanelRight size={14} />
              <span>{isZh ? '文件预览' : 'Preview'}</span>
            </button>
          )}

          {onOpenLegacySuite && (
            <>
              <button
                type="button"
                className="hub-btn hub-btn--sm"
                title={isZh ? '安全与快照' : 'Safety'}
                onClick={() => onOpenLegacySuite('safety')}
              >
                <ShieldCheck size={14} />
                <span>{isZh ? '安全与快照' : 'Safety'}</span>
              </button>
              <button
                type="button"
                className="hub-btn hub-btn--sm"
                title={isZh ? '交付加密' : 'Delivery'}
                onClick={() => onOpenLegacySuite('delivery')}
              >
                <Lock size={14} />
                <span>{isZh ? '交付加密' : 'Delivery'}</span>
              </button>
            </>
          )}
        </div>
      </header>

      {showHiddenFiles && <VisibleFilters prefs={state.prefs.fileDisplay} zh={isZh} restore={toggleHiddenFiles} />}
      {find.bar}
      {viewMode === 'canvas' && activeTopic && activeTopic.itemKeys.length > 0 && <LegacyTopicItems
        keys={activeTopic.itemKeys} roots={availableRoots} zh={isZh} readOnly={readOnly}
        disabled={busy || history.restoring} remove={index => void persistCanvasMeta({
          ...canvasMeta,
          topics: canvasMeta.topics.map(t => t.id === activeTopic.id
            ? { ...t, itemKeys: t.itemKeys.filter((_, i) => i !== index) } : t),
        })} />}
      {viewMode === 'canvas' && pickerCard?.reference && !readOnly && <CandidatePicker
        key={JSON.stringify([pickerCard.id, pickerCard.reference.stableId, state.revision])}
        session={session} revision={state.revision} card={pickerCard} zh={isZh} roots={availableRoots}
        disabled={busy || history.restoring} formatBytes={formatBytes} invalidate={invalidateRoot}
        cancel={() => setPickerId(null)} confirm={async reference => {
          if (!access.current.has(reference.folderId) || !pickerCard.reference) return false
          const { spaceId, projectId, folderId, kind, stableId } = pickerCard.reference
          return updateFreeCard(pickerCard.id, { reference, reconnectFrom: { spaceId, projectId, folderId, kind, stableId } }, state.revision)
        }} />}
      {viewMode === 'canvas' && <RelationEditor actions={relations} zh={isZh}
        disabled={busy || readOnly || history.restoring} names={relationTargets.names} />}
      {jumpTodo && !todoChoice && (!jumpRoot || blocked[jumpRoot] !== 'STALE_REVISION') && (
        <div className="hub-linked-bar" role="status">
          <strong className="hub-linked-name">{jumpTodo.title}</strong>
          <span>{reconnecting
            ? (jumpTodo.target?.kind === 'file' ? (isZh ? '请选择新文件' : 'Select a new file') : (isZh ? '请选择新目录' : 'Select a new folder'))
            : jumpError === 'TRUNCATED'
              ? (isZh ? '目标超出目录显示范围，请打开完整目录查看。' : 'Target outside listing. Open the full folder.')
              : jumpError === 'CATALOG_CHANGED'
                ? (isZh ? '目录已变化，请刷新后定位。' : 'Folder changed. Refresh to locate.')
                : jumpError
                  ? (isZh ? '无法确认原目标' : 'Original target unavailable')
                  : (isZh ? '正在定位…' : 'Locating…')}</span>
          {jumpRoot && refreshJump && !reconnecting && (
            <button type="button" className="hub-btn hub-btn--sm" disabled={busy || loadingNodes[nodeKey(jumpRoot, [])]}
              onClick={() => {
                setDirEntriesMap(prev => withoutRoot(prev, nodeKey(jumpRoot, [])))
                void loadDirNode(jumpRoot, [], showHiddenFiles)
              }}>
              {isZh ? '刷新后定位' : 'Refresh and locate'}
            </button>
          )}
          {jumpError && !refreshJump && !reconnecting && !readOnly && (
            <button type="button" className="hub-btn hub-btn--sm" onClick={() => setReconnecting(true)}>
              {isZh ? '重新关联' : 'Reconnect'}
            </button>
          )}
          <button type="button" className="hub-btn hub-btn--sm" onClick={() => { setJumpId(undefined); setReconnecting(false) }}>
            {isZh ? '取消' : 'Cancel'}
          </button>
        </div>
      )}
      {todoChoice && (!reconnecting || jumpTodo) && (
        <LinkedTodoForm key={todoChoice.draftId ?? JSON.stringify(todoChoice)} session={session} spaceId={state.spaceId} project={project}
          choice={todoChoice} reconnect={reconnecting ? jumpTodo : undefined} zh={isZh} disabled={busy || readOnly} save={onUpsertTodo}
          onFailure={code => {
            if (folderErrors.has(code) && code !== 'NOT_FOUND') invalidateRoot(todoChoice.folderId, code)
          }}
          close={saved => {
            setTodoChoice(prev => prev === todoChoice ? null : prev)
            if (saved && access.current.has(todoChoice.folderId) && !todoChoice.detached) {
              setJumpId(undefined)
              setReconnecting(false)
              focusLinkedNode(todoChoice)
              showToast(reconnecting ? (isZh ? '已重新关联' : 'Reconnected') : (isZh ? '已添加关联待办' : 'Linked todo added'))
            }
          }} />
      )}
      {linkedTodos.length > 0 && (
        <NodeTodos todos={linkedTodos} zh={isZh} disabled={busy || readOnly}
          complete={id => void onUpsertTodo({ id, completed: true })} close={() => setTodoListKey(null)} />
      )}

      {external.feedback}
      {navigation.crumbs}
      {viewMode !== 'detail' ? (
      <div className="hub-pcanvas-workspace" ref={workspace} data-preview-only={exclusive || undefined}>
      {viewMode === 'canvas' ? (
        /* ==================== 织档经纬档案画布（默认） ==================== */
        <div
          ref={stageRef}
          inert={exclusive}
          tabIndex={-1}
          className={`hub-pcanvas-stage ${panning ? 'hub-pcanvas-stage--panning' : ''} ${
            onlyTodosMode && !find.open ? 'hub-pcanvas-stage--only-todos' : ''
          }`}
          data-focus-mode={scope ? 'true' : undefined}
          data-layout={navigation.both ? 'mindMap' : 'tree'}
          data-low-zoom={zoom < 0.45 ? 'true' : undefined}
          onPointerDownCapture={navigation.pointerDown}
          onClickCapture={navigation.click}
          onDoubleClickCapture={navigation.double}
          onDragOver={e => {
            if (canDropPage(e)) {
              e.preventDefault()
              e.dataTransfer.dropEffect = 'link'
              transfer.hint(e, isZh ? '关联知识页' : 'Pin knowledge page')
              return
            }
            if (!blankReference(e)) return
            e.preventDefault()
            e.dataTransfer.dropEffect = 'link'
            setDropTargetKey(null)
            transfer.hint(e, isZh ? '引用到画布' : 'Reference on canvas')
          }}
          onDragLeave={e => { if (isCanvasBlankTarget(e)) transfer.leave() }}
          onDrop={e => {
            if (canDropPage(e) && pageDrag && e.dataTransfer.getData(knowledgeType) === pageDrag.token) {
              e.preventDefault()
              e.stopPropagation()
              const point = viewportPoint(e.clientX,e.clientY)
              dragPage(undefined)
              transfer.leave()
              void pinPage(knowledge.get(pageDrag.id)!,point.x,point.y).then(ok=>{
                if(ok)showActionModal(prev=>prev===actionModal?null:prev)
              })
              return
            }
            if (!blankReference(e)) return
            e.preventDefault()
            e.stopPropagation()
            references.dropOnCanvas(viewportPoint(e.clientX, e.clientY))
            finishDrag()
          }}
          onPointerDown={handleStagePointerDown}
          onPointerMove={handleStagePointerMove}
          onPointerUp={handleStagePointerUp}
          onPointerCancel={handleStagePointerUp}
          onDoubleClick={e => {
            const target = e.target as HTMLElement
            if (
              readOnly || scope ||
              target.closest(
                'button, input, textarea, select, a, .hub-pcanvas-ledger, .hub-free-card, .hub-pcanvas-card, .hub-pcanvas-center, .hub-page-child, .hub-pcanvas-folder-root, .hub-pcanvas-pill-wrap, .hub-pcanvas-outline, .hub-pcanvas-zoombar',
              )
            ) {
              return
            }
            const { x: cx, y: cy } = viewportPoint(e.clientX, e.clientY)
            ctxHandlers.onCreateStickyNote(cx, cy)
          }}
          onContextMenu={e => {
            const target = e.target as HTMLElement
            if (
              target.closest(
                '.hub-pcanvas-ledger, .hub-pcanvas-folder-root, .hub-pcanvas-pill-wrap, .hub-pcanvas-outline, .hub-free-card, input, textarea',
              )
            ) {
              return
            }
            e.preventDefault()
            const { x: cx, y: cy } = viewportPoint(e.clientX, e.clientY)
            setCtxMenu({
              trigger: e.currentTarget,
              x: e.clientX,
              y: e.clientY,
              items: buildCanvasBlankMenu(cx, cy, ctxHandlers),
            })
          }}
        >
          {/* 顶部紧凑项目档案摘要带 + 可折叠三栏抽屉面板（替代左侧彩色分支卡） */}
          {(() => {
            const showLedger = !scope || (onlyTodosMode && !find.open)
            const ledgerForcedOpen = !!find.hit?.left || (onlyTodosMode && !find.open)
            const ledgerExpanded = showLeftCards || ledgerForcedOpen
            if (!showLedger) return null
            const toggleLabel = ledgerExpanded
              ? (isZh ? '收起档案带' : 'Collapse project strip')
              : (isZh ? '展开档案带' : 'Expand project strip')
            const handleToggleLedger = () => {
              if (ledgerExpanded) {
                setShowLeftCards(false)
                if (onlyTodosMode) setOnlyTodosMode(false)
              } else {
                setShowLeftCards(true)
              }
            }
            return (
            <section className="hub-pcanvas-ledger" aria-label={isZh ? '项目档案带' : 'Project ledger'}>
              <div className="hub-pcanvas-ledger-bar">
                <div className="hub-pcanvas-ledger-tabs">
                  <button
                    type="button"
                    className={`hub-ledger-chip ${focusedCard === 'todos' ? 'hub-ledger-chip--active' : ''}`}
                    onClick={() => focusNode('todos')}
                  >
                    <ListTodo size={13} />
                    <span>{isZh ? '待办' : 'Todos'}</span>
                    <span className="hub-num">{openTodos.length}</span>
                  </button>
                  <button
                    type="button"
                    className={`hub-ledger-chip ${focusedCard === 'info' ? 'hub-ledger-chip--active' : ''}`}
                    onClick={() => focusNode('info')}
                  >
                    <Info size={13} />
                    <span>{isZh ? '项目信息' : 'Info'}</span>
                  </button>
                  {membersField.visible && (
                    <button
                      type="button"
                      className={`hub-ledger-chip ${focusedCard === 'members' ? 'hub-ledger-chip--active' : ''}`}
                      onClick={() => focusNode('members')}
                    >
                      <Users size={13} />
                      <span>{membersField.label}</span>
                      <span className="hub-num">{peopleCount}</span>
                    </button>
                  )}
                </div>

                <div className="hub-pcanvas-ledger-meta">
                  <span
                    className={`hub-badge ${canManageOriginals ? 'hub-badge--warning' : 'hub-badge--success'}`}
                    title={
                      canManageOriginals
                        ? (isZh ? '文件管理模式已开启，支持显式目录操作' : 'Original file actions enabled')
                        : (isZh ? '默认资料整理模式，不会改动本地原件' : 'Default archive mode preserves original files')
                    }
                  >
                    <ShieldCheck size={12} />
                    <span>
                      {readOnly
                        ? (isZh ? '只读浏览' : 'Read-only')
                        : canManageOriginals
                          ? (isZh ? '可管理原件' : 'Originals writable')
                          : (isZh ? '原件只读保护' : 'Originals protected')}
                    </span>
                  </span>
                  <button
                    type="button"
                    className="hub-btn hub-btn--ghost hub-btn--sm"
                    aria-expanded={ledgerExpanded}
                    disabled={!!find.hit?.left}
                    title={toggleLabel}
                    onClick={handleToggleLedger}
                  >
                    {ledgerExpanded ? <ChevronDown size={13} style={{ transform: 'rotate(180deg)' }} /> : <ChevronDown size={13} />}
                    <span>{ledgerExpanded ? (isZh ? '收起档案带' : 'Collapse') : (isZh ? '展开档案带' : 'Expand')}</span>
                  </button>
                </div>
              </div>

              {ledgerExpanded && (
                <div className="hub-pcanvas-ledger-grid">
                  {/* 1. 待办栏 */}
                  <section
                    tabIndex={-1}
                    data-ledger-pane="todos"
                    className={`hub-pcanvas-ledger-pane hub-pcanvas-card--amber ${focusedCard === 'todos' ? 'hub-pcanvas-card--focused' : ''}`}
                    onPointerDown={() => setFocusedCard('todos')}
                    onFocusCapture={() => setFocusedCard('todos')}
                  >
                    <div className="hub-pcanvas-ledger-pane-head">
                      <span className="hub-pcanvas-ledger-pane-title">
                        <ListTodo size={13} />
                        <span>{isZh ? '待办' : 'Todos'}</span>
                        <span className="hub-num hub-pcanvas-ledger-count">{openTodos.length}</span>
                      </span>
                    </div>
                    <div className="hub-pcanvas-ledger-pane-body">
                      {openTodos.length === 0 ? (
                        <div className="hub-pcanvas-ledger-empty">
                          {isZh ? '没有待办，在下方直接添加' : 'No todos yet'}
                        </div>
                      ) : (
                        <div className="hub-pcanvas-ledger-todos">
                          {openTodos.slice(0, 6).map(todo => {
                            const overdue = Boolean(todo.dueDate && todo.dueDate < todayIso)
                            return (
                              <div key={todo.id} {...todoRow(todo.id)} className="hub-pcanvas-ledger-todo-row">
                                <button
                                  type="button"
                                  className="hub-check"
                                  disabled={readOnly}
                                  aria-label={isZh ? '完成待办' : 'Complete'}
                                  onClick={() => void onUpsertTodo({ id: todo.id, completed: true })}
                                />
                                <span className="hub-pcanvas-ledger-todo-title">{todo.title}</span>
                                <TodoEntry todo={todo} zh={isZh} />
                                {todo.dueDate && (
                                  <span className={`hub-num ${overdue ? 'hub-ledger-overdue' : 'hub-ledger-date'}`}>
                                    {todo.dueDate.slice(5)}
                                  </span>
                                )}
                              </div>
                            )
                          })}
                        </div>
                      )}
                      <div className="hub-pcanvas-ledger-input-row">
                        <input
                          className="hub-input"
                          value={newTodoTitle}
                          disabled={readOnly || addingTodo}
                          placeholder={isZh ? '+ 添加待办，回车保存' : '+ Add todo'}
                          onChange={e => setNewTodoTitle(e.target.value)}
                          onKeyDown={e => {
                            if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                              e.preventDefault()
                              void handleAddTodo()
                            }
                          }}
                        />
                      </div>
                    </div>
                  </section>

                  {/* 2. 项目信息栏 */}
                  <section
                    tabIndex={-1}
                    data-ledger-pane="info"
                    data-canvas-node-key="project-notes"
                    className={`hub-pcanvas-ledger-pane hub-pcanvas-card--indigo ${focusedCard === 'info' ? 'hub-pcanvas-card--focused' : ''}`}
                    onPointerDown={() => setFocusedCard('info')}
                    onFocusCapture={() => setFocusedCard('info')}
                  >
                    <div className="hub-pcanvas-ledger-pane-head">
                      <span className="hub-pcanvas-ledger-pane-title">
                        <Info size={13} />
                        <span>{isZh ? '项目信息' : 'Project Info'}</span>
                      </span>
                    </div>
                    <div className="hub-pcanvas-ledger-pane-body">
                      {(departmentField.visible || codeField.visible) && (
                        <div className="hub-pcanvas-info-fields">
                          {departmentField.visible && (
                            <input
                              className="hub-input"
                              {...text.field('department')}
                              disabled={readOnly}
                              aria-label={departmentField.label}
                              placeholder={departmentField.label}
                            />
                          )}
                          {codeField.visible && (
                            <input
                              className="hub-input"
                              {...text.field('code')}
                              disabled={readOnly}
                              aria-label={codeField.label}
                              placeholder={codeField.label}
                            />
                          )}
                        </div>
                      )}
                      <input
                        className="hub-input"
                        {...text.field('location')}
                        maxLength={512}
                        disabled={readOnly}
                        aria-label={isZh ? '地点' : 'Location'}
                        title={isZh ? '按地区查询请填省 / 市 / 区县' : 'For location filters use Province / City / District'}
                        placeholder={isZh ? '地点 · 省 / 市 / 区县' : 'Province / City / District'}
                      />
                      {notesField.visible && (
                        <textarea
                          className="hub-textarea"
                          {...text.field('notes')}
                          disabled={readOnly}
                          aria-label={notesField.label}
                          placeholder={`${notesField.label}…`}
                        />
                      )}
                    </div>
                  </section>

                  {/* 3. 人员与指派栏 */}
                  {membersField.visible && (
                    <section
                      tabIndex={-1}
                      data-ledger-pane="members"
                      className={`hub-pcanvas-ledger-pane hub-pcanvas-card--emerald ${focusedCard === 'members' ? 'hub-pcanvas-card--focused' : ''}`}
                      onPointerDown={() => setFocusedCard('members')}
                      onFocusCapture={() => setFocusedCard('members')}
                    >
                      <div className="hub-pcanvas-ledger-pane-head">
                        <span className="hub-pcanvas-ledger-pane-title">
                          <Users size={13} />
                          <span>{membersField.label}</span>
                          <span className="hub-num hub-pcanvas-ledger-count">{peopleCount}</span>
                        </span>
                        <button
                          type="button"
                          className="hub-btn hub-btn--ghost hub-btn--sm"
                          style={{ height: 22, padding: '0 6px', fontSize: 11.5 }}
                          disabled={readOnly}
                          onClick={() => setShowMemberForm(v => !v)}
                        >
                          <UserPlus size={12} />
                          <span>{isZh ? '+ 成员' : '+ Add'}</span>
                        </button>
                      </div>
                      <div className="hub-pcanvas-ledger-pane-body">
                        {projectContacts}
                        {peopleCount === 0 ? (
                          <div className="hub-pcanvas-ledger-empty">
                            {isZh ? '还没有负责人、参与人和联系人' : 'No project members yet'}
                          </div>
                        ) : (
                          <div className="hub-pcanvas-ledger-members">
                            {project.members.map(m => (
                              <span key={m.id} data-canvas-node-key={'member:' + m.id} className="hub-pill" style={{ gap: 5 }}>
                                <strong>{m.name}</strong>
                                <span style={{ opacity: 0.78 }}>{roleLabel(m.role)}</span>
                                {!readOnly && (
                                  <button
                                    type="button"
                                    style={{ padding: 0, width: 14, height: 14, fontSize: 11 }}
                                    aria-label={isZh ? '移除人员' : 'Remove member'}
                                    onClick={() => void handleRemoveMember(m.id)}
                                  >
                                    ×
                                  </button>
                                )}
                              </span>
                            ))}
                          </div>
                        )}
                        {showMemberForm && !readOnly && (
                          <div style={{ display: 'flex', gap: 5 }}>
                            <input
                              className="hub-input"
                              style={{ flex: 1, height: 26, fontSize: 12, padding: '0 8px' }}
                              value={memberName}
                              placeholder={isZh ? '姓名' : 'Name'}
                              onChange={e => { memberRevision.current ??= state.revision; setMemberName(e.target.value) }}
                              onKeyDown={e => {
                                if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                                  e.preventDefault()
                                  void handleAddMember()
                                }
                              }}
                            />
                            <select
                              className="hub-select hub-select--sm"
                              style={{ height: 26, fontSize: 11.5 }}
                              value={memberRole}
                              onChange={e => { memberRevision.current ??= state.revision; setMemberRole(e.target.value as HubMemberRole) }}
                            >
                              <option value="owner">{isZh ? '负责人' : 'Owner'}</option>
                              <option value="participant">{isZh ? '参与人' : 'Participant'}</option>
                              <option value="contact">{isZh ? '联系人' : 'Contact'}</option>
                            </select>
                            <button
                              type="button"
                              className="hub-btn hub-btn--primary hub-btn--sm"
                              style={{ height: 26 }}
                              disabled={!memberName.trim()}
                              onClick={() => void handleAddMember()}
                            >
                              {isZh ? '加' : '+'}
                            </button>
                          </div>
                        )}
                      </div>
                    </section>
                  )}
                </div>
              )}
            </section>
            )
          })()}

          <div className="hub-pcanvas-canvas-area">
          {/* 模式提示条：只看要做的 / 正在连线 / 快捷反馈 Toast */}
          {(onlyTodosMode || canvasToast || activeTopicId) && (
            <div className="hub-pcanvas-banners">
              {onlyTodosMode && (
                <div className="hub-pcanvas-banner hub-pcanvas-banner--amber">
                  <ListChecks size={14} />
                  <span>{isZh ? '只看要做的（Shift+T）' : 'Focus: Todos only'}</span>
                  <button type="button" onClick={() => setOnlyTodosMode(false)}>
                    {isZh ? '退出' : 'Exit'}
                  </button>
                </div>
              )}
              {activeTopicId && (() => {
                const t = canvasMeta.topics.find(x => x.id === activeTopicId)
                if (!t) return null
                return (
                  <div className="hub-pcanvas-banner hub-pcanvas-banner--accent">
                    <Hash size={14} />
                    <span>{isZh ? `主题高亮：${t.name}（${referenceCount(t.id)} 项）` : `Topic: ${t.name}`}</span>
                    <button type="button" onClick={() => setActiveTopicId(null)}>
                      {isZh ? '清除' : 'Clear'}
                    </button>
                  </div>
                )
              })()}
              {canvasToast && (
                <div className="hub-pcanvas-banner" role="status">
                  <span>{canvasToast}</span>
                </div>
              )}
            </div>
          )}
          <div className="hub-canvas-quick-actions">
            {compactContacts && assignContact}
            {!project.folders.length && (
              <button type="button" className="hub-btn hub-btn--primary"
                disabled={readOnly || busy || !!opening} onClick={() => void onLinkFolder(project.id)}>
                <FolderPlus size={15} />
                <span>{isZh ? '关联项目文件夹' : 'Link project folder'}</span>
              </button>
            )}
          </div>
          {/* 左上角浮动可折叠「目录」卡 */}
          <aside className={`hub-pcanvas-outline ${outlineOpen ? '' : 'hub-pcanvas-outline--collapsed'}`}>
            <div className="hub-pcanvas-outline-head">
              <span>
                {isZh ? '目录' : 'Outline'}{' '}
                <span style={{ color: 'var(--muted)', fontWeight: 400 }}>
                  {1 + project.folders.length}
                </span>
              </span>
              <button
                type="button"
                className="hub-icon-btn"
                title={outlineOpen ? (isZh ? '收起目录' : 'Collapse outline') : (isZh ? '展开目录' : 'Expand outline')}
                onClick={() => {
                  setOutlineOpen(!outlinePreference)
                  memory.update({ outline: !outlinePreference })
                }}
              >
                {outlineOpen ? <ChevronLeft size={14} /> : <ChevronRight size={14} />}
              </button>
            </div>

            {outlineOpen && (
              <>
                <div className="hub-pcanvas-outline-group">
                  <div className="hub-pcanvas-outline-label">
                    <span>{isZh ? '项目' : 'Project'}</span>
                    <button
                      type="button"
                      className="hub-icon-btn"
                      style={{ width: 22, height: 22 }}
                      disabled={!!find.hit?.left}
                      aria-expanded={showLeftCards || !!find.hit?.left || (onlyTodosMode && !find.open)}
                      aria-label={
                        showLeftCards || !!find.hit?.left || (onlyTodosMode && !find.open)
                          ? (isZh ? '收起档案带' : 'Collapse project strip')
                          : (isZh ? '展开档案带' : 'Expand project strip')
                      }
                      title={
                        showLeftCards || !!find.hit?.left || (onlyTodosMode && !find.open)
                          ? (isZh ? '收起档案带' : 'Collapse project strip')
                          : (isZh ? '展开档案带' : 'Expand project strip')
                      }
                      onClick={() => {
                        if (showLeftCards || (onlyTodosMode && !find.open)) {
                          setShowLeftCards(false)
                          if (onlyTodosMode) setOnlyTodosMode(false)
                        } else {
                          setShowLeftCards(true)
                        }
                      }}
                    >
                      {showLeftCards || !!find.hit?.left || (onlyTodosMode && !find.open) ? <Eye size={13} /> : <EyeOff size={13} />}
                    </button>
                  </div>
                  <button
                    type="button"
                    className={`hub-pcanvas-outline-item ${focusedCard === 'todos' ? 'hub-pcanvas-outline-item--active' : ''}`}
                    onClick={() => focusNode('todos')}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                      <ListTodo size={14} style={{ color: 'var(--warning)' }} />
                      {isZh ? '待办' : 'Todos'}
                    </span>
                    <span className="hub-num" style={{ color: 'var(--muted)', fontSize: 11.5 }}>{openTodos.length}</span>
                  </button>
                  <button
                    type="button"
                    className={`hub-pcanvas-outline-item ${focusedCard === 'info' ? 'hub-pcanvas-outline-item--active' : ''}`}
                    onClick={() => focusNode('info')}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                      <Info size={14} style={{ color: 'var(--accent)' }} />
                      {isZh ? '项目信息' : 'Info'}
                    </span>
                  </button>
                  {membersField.visible && <button
                    type="button"
                    className={`hub-pcanvas-outline-item ${focusedCard === 'members' ? 'hub-pcanvas-outline-item--active' : ''}`}
                    onClick={() => focusNode('members')}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                      <Users size={14} style={{ color: 'var(--success)' }} />
                      {membersField.label}
                    </span>
                    <span className="hub-num" style={{ color: 'var(--muted)', fontSize: 11.5 }}>{peopleCount}</span>
                  </button>}
                </div>

                <div className="hub-pcanvas-outline-group">
                  <div className="hub-pcanvas-outline-label">
                    <span>{isZh ? '文件' : 'Files'}</span>
                  </div>
                  <button
                    type="button"
                    className={`hub-pcanvas-outline-item ${focusedCard === 'inbox' ? 'hub-pcanvas-outline-item--active' : ''}`}
                    onClick={inbox.show}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                      <Inbox size={14} style={{ color: 'var(--accent)' }} />
                      {isZh ? '收集箱' : 'Inbox'}
                    </span>
                  </button>
                  {canvasMeta.topics.map(topic => (
                    <div
                      key={topic.id}
                      {...topicDrop('topic:' + topic.id)}
                      onContextMenu={event => openShareVisibilityMenu(event, 'topic:' + topic.id)}
                      className={`hub-pcanvas-outline-tree-row ${activeTopicId === topic.id ? 'hub-pcanvas-outline-item--active' : ''}`}
                      style={{ paddingLeft: 10 }}
                    >
                      <button
                        type="button"
                        className="hub-pcanvas-outline-tree-btn"
                        onClick={() => setActiveTopicId(prev => (prev === topic.id ? null : topic.id))}
                      >
                        <Hash size={13} style={{ color: topic.color || 'var(--accent)', flexShrink: 0 }} />
                        <span className="hub-pcanvas-outline-tree-name">{topic.name}</span>
                        <span className="hub-pcanvas-outline-count">{dropTargetKey === 'topic:' + topic.id
                          ? dropLabel : referenceCount(topic.id)}</span>
                      </button>
                      {!readOnly && (
                        <button className="hub-icon-btn" type="button" disabled={busy}
                          aria-label={(isZh ? '拉出主题 ' : 'Pull topic ') + topic.name} title={isZh ? '拉出主题' : 'Pull topic'}
                          onClick={() => {
                            if (canvasMeta.freeCards.some(card => card.kind === 'topic' && card.id === topic.id)) {
                              panCanvasToNode('card:' + topic.id)
                              return
                            }
                            const card: HubCanvasFreeCard = { id: topic.id, title: topic.name, color: topic.color,
                              content: '', kind: 'topic', createdAt: Date.now(), ...viewportPoint() }
                            void persistCanvasMeta({ ...canvasMeta, freeCards: [...canvasMeta.freeCards, card] })
                          }}><Plus size={13} /></button>
                      )}
                    </div>
                  ))}
                  {project.folders.map(folder => {
                    const rootKey = nodeKey(folder.id, [])
                    const isOutlineOpen = !!outlineExpanded[rootKey]
                    const rootData = dirEntriesMap[rootKey]
                    const isFocused = focusedCard === `folder:${folder.id}`
                    return (
                      <div key={folder.id}>
                        <div
                          className={`hub-pcanvas-outline-tree-row ${isFocused ? 'hub-pcanvas-outline-item--active' : ''} ${
                            dropTargetKey === rootKey ? 'hub-drop-target-active' : ''
                          }`}
                          style={{ paddingLeft: 6 }}
                          onDragOver={e => handleFolderDragOver(e, rootKey)}
                          onDragLeave={() => { if (dropTargetKey === rootKey) setDropTargetKey(null); transfer.leave() }}
                          onDrop={e => handleFolderDrop(e, folder.id, [], folder.name)}
                        >
                          <button
                            type="button"
                            className="hub-pcanvas-outline-chevron"
                            disabled={folder.status === 'offline'}
                            aria-label={isOutlineOpen ? (isZh ? '折叠文件夹' : 'Collapse') : (isZh ? '展开文件夹' : 'Expand')}
                            onClick={e => {
                              e.stopPropagation()
                              toggleOutlineFolder(folder.id, [])
                            }}
                          >
                            {isOutlineOpen ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                          </button>
                          <button
                            type="button"
                            className="hub-pcanvas-outline-tree-btn"
                            title={folder.name}
                            disabled={folder.status === 'offline'}
                            onClick={() => focusOutlineFolder(folder.id, [], folder.name)}
                            onContextMenu={e => {
                              e.preventDefault()
                              e.stopPropagation()
                              setCtxMenu({
                                trigger: e.currentTarget,
                                x: e.clientX,
                                y: e.clientY,
                                items: buildFolderContextMenu(folder.id, [], folder.name, ctxHandlers),
                              })
                            }}
                          >
                            <FileTypeIcon kind="folder" name={folder.name} size={14} />
                            <span className="hub-pcanvas-outline-tree-name">{folder.name}</span>
                            {rootData && rootData.page?.complete !== false && (
                              <span className="hub-pcanvas-outline-count">{rootData.totalCount}</span>
                            )}
                          </button>
                        </div>
                        {isOutlineOpen && renderOutlineFolderChildren(folder.id, [], 1)}
                      </div>
                    )
                  })}
                </div>
              </>
            )}
          </aside>

          {/* 画布主视口（GPU translate3d 平移与缩放） */}
          <div
            ref={viewportRef}
            data-todo-focus={scope || find.open || located && !outlineOpen ? 'true' : undefined}
            className={`hub-pcanvas-viewport ${outlineOpen ? 'hub-pcanvas-viewport--with-outline' : ''}`}
            style={{ transform: `translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})` }}
          >
            {!scope && visibleLinks.length > 0 && <CanvasWires links={visibleLinks} viewport={viewportRef}
              keys={relationTargets.keys} edit={relations.edit} selected={relations.draft?.link.id} zh={isZh} />}
            <div className="hub-pcanvas-graph">
              {/* 双侧展开模式下的左翼目录分支（默认左根右枝单向展开，不出现左侧三彩卡） */}
              {navigation.both && !scope && project.folders.length > 1 && (
                <>
                  <div className="hub-branch-left">
                    {project.folders.map((folder, index) => index % 2 ? renderBranch(folder, 'left') : null)}
                  </div>
                  <svg className="hub-pcanvas-wires hub-pcanvas-wires--left" viewBox="0 0 68 260" aria-hidden="true">
                    <path vectorEffect="non-scaling-stroke" d="M 68 130 H 0" />
                  </svg>
                </>
              )}

              {/* 项目根节点（位于左根起点，左缘 3px 语义色标 + 原件保护徽章） */}
              <div
                data-canvas-node-key={'project:' + project.id}
                onClickCapture={e => {
                  if (relations.draft?.picking) {
                    e.stopPropagation()
                    relations.choose({ key: 'project:' + project.id })
                  }
                }}
                className={`hub-pcanvas-center ${focusedCard === 'center' ? 'hub-pcanvas-card--focused' : ''}`}
                style={{ '--hub-root-accent': project.color ?? currentStage?.color ?? 'var(--accent)' } as React.CSSProperties}
                onPointerDown={() => setFocusedCard('center')}
                onFocusCapture={() => setFocusedCard('center')}
              >
                {find.hit?.topics?.map(id => <span key={id} className="hub-find-topic" data-canvas-node-key={'topic:' + id}>
                  {canvasMeta.topics.find(topic => topic.id === id)?.name}
                </span>)}
                <div className="hub-pcanvas-center-kicker">
                  <span className="hub-pcanvas-root-tag">
                    <span className="hub-stage-pip" style={{ background: project.color ?? currentStage?.color ?? 'var(--accent)' }} />
                    <span>{isZh ? `目录 ${project.folders.length}` : `${project.folders.length} folders`}</span>
                  </span>
                  <span className="hub-pcanvas-root-guard">
                    <ShieldCheck size={11} />
                    <span>{canManageOriginals ? (isZh ? '可写原件' : 'Writable') : (isZh ? '原件只读' : 'Protected')}</span>
                  </span>
                </div>
                <div className="hub-pcanvas-center-head">
                  <div className="hub-pcanvas-center-title">{project.name}</div>
                  <button
                    type="button"
                    className={`hub-icon-btn ${project.pinned ? 'hub-recent-pin-on' : ''}`}
                    style={{ width: 24, height: 24 }}
                    disabled={readOnly}
                    aria-label={project.pinned ? (isZh ? '取消置顶' : 'Unpin') : (isZh ? '置顶项目' : 'Pin')}
                    title={project.pinned ? (isZh ? '取消置顶' : 'Unpin') : (isZh ? '置顶项目' : 'Pin')}
                    onClick={() => void onUpdateProject(project.id, { pinned: !project.pinned })}
                  >
                    <Pin size={13} />
                  </button>
                </div>

                <div className="hub-pcanvas-center-meta">
                  <select
                    className="hub-select hub-select--sm"
                    style={{ height: 24, fontSize: 11.5, padding: '0 6px' }}
                    value={project.stageId}
                    disabled={readOnly || busy}
                    aria-label={isZh ? '阶段' : 'Stage'}
                    onChange={e => void onUpdateProject(project.id, { stageId: e.target.value })}
                  >
                    {state.prefs.stages.map(st => (
                      <option key={st.id} value={st.id}>{st.name}</option>
                    ))}
                  </select>
                  {dueField.visible && <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 11.5 }}>
                    <Calendar size={12} />
                    <ProjectDate {...projectFields} field="dueDate" label={dueField.label} />
                  </label>}
                </div>

                <div className="hub-pcanvas-center-progress" title={progressBasis(project, isZh)}>
                  <div className="hub-pcanvas-center-bar">
                    <i style={{ width: `${project.progress}%` }} />
                  </div>
                  <span>{project.progress}%</span>
                </div>
              </div>

              {/* 右侧正交微圆角连线 SVG（项目根节点 -> 收集箱 & 关联目录枝） */}
              <svg className="hub-pcanvas-wires" viewBox="0 0 68 260" aria-hidden="true">
                <path vectorEffect="non-scaling-stroke" d="M 0 130 H 28 Q 34 130 34 124 V 68 Q 34 62 40 62 H 68" />
                <path
                  vectorEffect="non-scaling-stroke"
                  className={project.folders.length === 0 ? 'hub-wire-dashed' : ''}
                  d="M 0 130 H 28 Q 34 130 34 136 V 190 Q 34 196 40 196 H 68"
                />
              </svg>

              {/* 右侧分支：收集箱 + 直接展开的真实目录导图树（零额外跳转） */}
              <div className="hub-pcanvas-right hub-pcanvas-right--wide">
                {/* 收集箱节点 */}
                <section
                  className={`hub-pcanvas-card hub-pcanvas-card--slate ${focusedCard === 'inbox' ? 'hub-pcanvas-card--focused' : ''}`}
                  onPointerDown={() => setFocusedCard('inbox')}
                  onFocusCapture={() => setFocusedCard('inbox')}
                >
                  <div className="hub-pcanvas-card-head">
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                      <Inbox size={14} />
                      <span>{isZh ? '收集箱' : 'Inbox'}</span>
                    </span>
                    <button type="button" className="hub-btn hub-btn--sm" onClick={inbox.show}>
                      {isZh ? '打开收集箱' : 'Open inbox'}</button>
                  </div>
                  <div className="hub-pcanvas-card-body">
                    <button type="button" className="hub-pcanvas-inbox-drop" onClick={inbox.show}
                      disabled={readOnly} onPaste={capture.paste}
                      onDragOver={e => { e.preventDefault(); e.dataTransfer.dropEffect = 'link' }} onDrop={capture.drop}>
                      {isZh ? '拖入资料或粘贴，核对后收集' : 'Drop or paste here to review'}
                    </button>
                  </div>
                </section>

                {/* 关联项目文件夹 / 新建项目文件夹 / 已关联真实目录节点 */}
                <div className="hub-pcanvas-link-wrap">
                  {project.folders.length === 0 ? (
                    <>
                      <button
                        type="button"
                        className="hub-pcanvas-create-link"
                        disabled={!canManageOriginals || busy}
                        onClick={onOpenCreateFolder}
                      >
                        {isZh ? '或者新建一个项目文件夹…' : 'Or create a new project folder…'}
                      </button>
                    </>
                  ) : (
                    <>
                      {project.folders.map((folder, index) => navigation.both && !scope && index % 2 ? null : renderBranch(folder, 'right'))}
                      {!scope && <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                        <button
                          type="button"
                          className="hub-pcanvas-create-link"
                          disabled={readOnly || busy}
                          onClick={() => void onLinkFolder(project.id)}
                        >
                          {isZh ? '+ 追加关联文件夹' : '+ Link another folder'}
                        </button>
                        <button
                          type="button"
                          className="hub-pcanvas-create-link"
                          disabled={!canManageOriginals || busy}
                          onClick={onOpenCreateFolder}
                        >
                          {isZh ? '+ 新建项目文件夹…' : '+ Create new folder…'}
                        </button>
                      </div>}
                    </>
                  )}
                </div>
              </div>
            </div>

            {/* 画布自由卡片（空白处右键新建的便笺、图片、视频、知识库页面、拉出文件夹卡片） */}
            {visibleCards.length > 0 && (
              <div className="hub-free-cards-layer">
                {visibleCards.map(card => {
                  const lock = navigation.prefs.locked.get('card:' + card.id)
                  const thumbUrl =
                    card.kind === 'image' && card.refFolderId && card.refRelPath
                      ? thumbImages[nodeKey(card.refFolderId, card.refRelPath)]
                      : undefined
                  return (
                    <article
                      key={card.id}
                      {...(card.kind === 'topic' ? topicDrop('card:' + card.id) : {})}
                      data-canvas-node-key={'card:' + card.id}
                      data-inbox-focused={focusedCard === 'card:' + card.id || undefined}
                      onContextMenu={['topic', 'text', 'reference'].includes(card.kind)
                        ? event => openShareVisibilityMenu(event, 'card:' + card.id) : undefined}
                      tabIndex={-1}
                      onClickCapture={e => {
                        if (relations.draft?.picking) {
                          e.stopPropagation()
                          relations.choose({ key: 'card:' + card.id })
                        }
                      }}
                      className={`hub-free-card hub-free-card--${card.kind} ${dropTargetKey === 'card:' + card.id ? 'hub-drop-target-active' : ''}`}
                      data-position-locked={!!lock}
                      style={{ left: lock?.x ?? card.x, top: lock?.y ?? card.y }}
                    >
                      <header
                        className="hub-free-card-head hub-free-card-head--draggable"
                        onPointerDown={e => {
                          if (readOnly || lock || busy || relations.draft?.picking || (e.target as HTMLElement).closest('button')) return
                          e.stopPropagation()
                          setDraggingCard({
                            id: card.id,
                            startX: e.clientX,
                            startY: e.clientY,
                            origX: card.x,
                            origY: card.y,
                            revision: state.revision,
                          })
                        }}
                      >
                        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
                          {card.kind === 'topic' && <Hash size={13} />}
                          {card.kind === 'reference' && <Link2 size={13} />}
                          {card.kind === 'url' && <Link2 size={13} />}
                          {card.kind === 'note' && <StickyNote size={13} style={{ color: '#f59e0b' }} />}
                          {card.kind === 'image' && <ImageIcon size={13} style={{ color: '#0ea5e9' }} />}
                          {card.kind === 'video' && <Film size={13} style={{ color: '#a855f7' }} />}
                          {card.kind === 'knowledge' && <BookOpen size={13} style={{ color: 'var(--accent)' }} />}
                          {card.kind === 'pulled' && <FileTypeIcon kind="folder" name={card.title} size={14} />}
                          <strong style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                            {card.kind === 'reference'
                              ? (isZh ? '引用' : 'Reference') + (card.topicKey && relationTargets.names.get(card.topicKey)
                                ? ' · ' + relationTargets.names.get(card.topicKey) : '')
                              : card.title}
                          </strong>
                        </span>
                        {!readOnly && navigation.lockButton('card:' + card.id, card)}
                        {!readOnly && (
                          <button
                            type="button"
                            className="hub-icon-btn"
                            style={{ width: 20, height: 20 }}
                            title={isZh ? '从卡片连线' : 'Link from card'}
                            onClick={() => relations.start({ key: 'card:' + card.id })}
                          ><Link2 size={13} /></button>
                        )}
                        {!readOnly && (
                          <button type="button" className="hub-icon-btn" style={{ width: 20, height: 20 }}
                            aria-label={card.kind === 'reference' ? (isZh ? '移除引用' : 'Remove reference') : (isZh ? '移除画布卡片' : 'Remove card')}
                            onClick={() => removeFreeCard(card.id)}
                          >
                            <X size={12} />
                          </button>
                        )}
                      </header>
                      {card.kind === 'excerpt' ? (
                        !sourceBlocked && <CanvasExcerpt key={JSON.stringify([card.id,state.revision,inboxEpoch])}
                          session={session} spaceId={state.spaceId} projectId={project.id} revision={state.revision}
                          cardId={card.id} roots={visibleRoots} zh={isZh} />
                      ) : card.kind === 'note' ? (
                        <CanvasNote
                          content={card.content}
                          revision={state.revision}
                          disabled={readOnly}
                          placeholder={isZh ? '写下临时想法或项目备忘…' : 'Write a note…'}
                          save={(content, revision) => updateFreeCard(card.id, { content }, revision)}
                        />
                      ) : card.kind === 'text' || card.kind === 'url' ? (
                        <div className="hub-card-plain">{card.content}</div>
                      ) : card.kind === 'reference' ? (
                        <CanvasReference session={session} revision={state.revision} card={card} zh={isZh}
                          open={proof => { if (!relations.draft?.picking) external.reference(proof, 'openPreferred') }}
                          openChild={(id, row, catalog) => {
                            if (!relations.draft?.picking) external.file(id, { ...row, expectedCatalogRevision: catalog }, 'openPreferred')
                          }}
                          menu={(event, proof) => {
                            event.preventDefault()
                            event.stopPropagation()
                            const items = externalMenuItems(proof.kind, isZh, action => external.reference(proof, action))
                            setCtxMenu({ trigger: event.currentTarget, x: event.clientX, y: event.clientY,
                              items: [items.open, ...items.other, { type: 'divider', id: 'ref-divider' }, ...items.copy] })
                          }}
                          publishRows={find.publishRows} name={relationTargets.names.get('card:' + card.id)} batch={relationTargets.batches.get(card.reference?.folderId ?? '')}
                          online={!!card.reference && visibleRoots.has(card.reference.folderId)} showHidden={showHiddenFiles}
                          canReconnect={!readOnly && availableRoots.length > 0} disabled={busy || history.restoring}
                          reconnect={() => { setPickerId(card.id); setPreviewMode('closed') }} invalidate={invalidateRoot}
                          refresh={id => {
                            void loadDirNode(id, [])
                            showToast(isZh ? '目录已变化，请重新展开' : 'Folder changed. Expand it again.')
                          }} />
                      ) : card.kind === 'topic' ? (
                        <button type="button" className="hub-free-card-action" onClick={() => setActiveTopicId(card.id)}>
                          {dropTargetKey === 'card:' + card.id ? dropLabel : (isZh ? '高亮主题成员' : 'Highlight topic members')}
                        </button>
                      ) : card.kind === 'image' && card.attachmentId ? (
                        <PrivateImage key={card.attachmentId} session={session} projectId={project.id} card={card} zh={isZh} />
                      ) : card.kind === 'image' ? (
                        <button
                          type="button"
                          className="hub-free-card-media-btn"
                          onClick={() => {
                            if (card.refFolderId && card.refRelPath) {
                              selectFileAndPreview(card.refFolderId, {
                                name: card.title,
                                kind: 'file',
                                ext: card.title.split('.').pop() ?? '',
                                sizeBytes: null,
                                childCount: null,
                                modifiedAt: null,
                                relPath: card.refRelPath,
                              })
                            }
                          }}
                        >
                          {thumbUrl ? (
                            <img src={thumbUrl} alt={card.title} />
                          ) : (
                            <FileTypeIcon kind="file" name={card.title} size={42} />
                          )}
                          <span>{isZh ? '点击右侧放大预览' : 'Click to preview'}</span>
                        </button>
                      ) : card.kind === 'video' ? (
                        <button
                          type="button"
                          className="hub-free-card-media-btn"
                          onClick={() => {
                            if (card.refFolderId && card.refRelPath) {
                              selectFileAndPreview(card.refFolderId, {
                                name: card.title,
                                kind: 'file',
                                ext: card.title.split('.').pop() ?? 'mp4',
                                sizeBytes: null,
                                childCount: null,
                                modifiedAt: null,
                                relPath: card.refRelPath,
                              })
                            }
                          }}
                        >
                          <FileTypeIcon kind="file" name={card.title} ext="mp4" size={42} />
                          <span>{isZh ? '点击播放视频' : 'Play video'}</span>
                        </button>
                      ) : card.kind === 'knowledge' ? (
                        <button
                          type="button"
                          className="hub-free-card-action"
                          disabled={!knowledge.has(card.refKnowledgeId ?? '')}
                          aria-label={(isZh?'打开知识页 · ':'Open knowledge page · ')+card.title}
                          onClick={() => card.refKnowledgeId && onOpenKnowledgePage?.(card.refKnowledgeId)}
                        >
                          <span>{card.content || card.title}</span>
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="hub-free-card-action"
                          onClick={() => {
                            if (card.refFolderId) {
                              selectFolderTarget(card.refFolderId, card.refRelPath ?? [], card.title, true)
                            }
                          }}
                        >
                          <span>{card.content || (isZh ? '点击在右侧预览此文件夹' : 'Preview folder')}</span>
                        </button>
                      )}
                    </article>
                  )
                })}
              </div>
            )}
          </div>

          {!scope && <RelationList actions={relations} links={visibleLinks} names={relationTargets.names} zh={isZh} />}

          {/* 左下角缩放与重置工具条 */}
          <div className="hub-pcanvas-zoombar" role="toolbar" aria-label={isZh ? '画布缩放' : 'Canvas zoom'}>
            {navigation.tools}
            {canManageOriginals && <button type="button" className="hub-icon-btn" disabled={!transferEnabled || busy || history.restoring}
              title={isZh ? '文件操作记录' : 'File history'} onClick={() => void transfer.history()}>
              <FileHistory size={15} /></button>}
            <CanvasTools actions={relations} history={history} zh={isZh} disabled={readOnly || busy || history.restoring} />
            <button
              type="button"
              className="hub-icon-btn"
              title={isZh ? '缩小' : 'Zoom out'}
              aria-label={isZh ? '缩小' : 'Zoom out'}
              onClick={() => changeZoom(Math.max(Math.min(0.01, zoom), Number((zoom - Math.min(0.1, zoom / 2)).toFixed(3))))}
            >
              <Minus size={14} />
            </button>
            <span style={{ padding: '0 6px', minWidth: 42, textAlign: 'center' }}>{Math.round(zoom * 100)}%</span>
            <button
              type="button"
              className="hub-icon-btn"
              title={isZh ? '放大' : 'Zoom in'}
              aria-label={isZh ? '放大' : 'Zoom in'}
              onClick={() => changeZoom(Math.min(1.6, Number((zoom + 0.1).toFixed(2))))}
            >
              <Plus size={14} />
            </button>
            <button
              type="button"
              className="hub-icon-btn"
              title={isZh ? '适应全图 (Shift+1)' : 'Fit all (Shift+1)'}
              aria-label={isZh ? '适应全图' : 'Fit all'}
              onClick={navigation.fit}
            >
              <Maximize2 size={13} />
            </button>
          </div>

          {navigation.legend}
          {/* 底部操作提示条 */}
          <div className="hub-pcanvas-hint">
            {canManageOriginals && (isZh ? '拖动时 Alt 复制 · Shift 移动 · ' : 'While dragging, Alt copies · Shift moves · ')}
            {isZh ? '⌘/Ctrl 点击多选 · 右键打开菜单 · Space 预览' : '⌘/Ctrl click to multi-select · Right-click for menu · Space previews'}
          </div>

          {/* 右下角迷你缩略图（左根右枝经纬简图） */}
          {navigation.prefs.minimap && !scope && <div className="hub-pcanvas-minimap" aria-hidden="true">
            <svg width="132" height="72" viewBox="0 0 132 72">
              <path d="M 42 36 H 56 V 21 H 70 M 56 36 V 51 H 70" fill="none" stroke="var(--line)" strokeWidth="1.5" />
              <rect x="8" y="24" width="34" height="24" rx="3" fill="var(--accent)" opacity="0.82" />
              <rect x="70" y="12" width="52" height="18" rx="3" fill="var(--muted)" opacity="0.45" />
              <rect
                x="70"
                y="42"
                width="52"
                height="18"
                rx="3"
                fill={project.folders.length > 0 ? 'var(--accent)' : 'none'}
                stroke={project.folders.length > 0 ? 'none' : 'var(--accent)'}
                strokeDasharray={project.folders.length > 0 ? undefined : '2 2'}
                opacity="0.55"
              />
            </svg>
          </div>}
          </div>
        </div>
      ) : viewMode === 'thumbnails' || viewMode === 'list' ? (
        /* ==================== 标准化档案缩略卡片 / 详细列表视图 ==================== */
        <div className="hub-thumbs-page" inert={exclusive}>
          {!activeThumbFolder ? (
            <div className="hub-thumbs-empty">
              <FileTypeIcon kind="folder" name="folder" size={60} />
              <p>{isZh ? '该项目尚未关联本地文件夹' : 'No local folder linked yet'}</p>
              <div style={{ display: 'flex', gap: 10 }}>
                <button
                  type="button"
                  className="hub-pcanvas-link-dashed"
                  disabled={readOnly || busy}
                  onClick={() => void onLinkFolder(project.id)}
                >
                  <FolderPlus size={15} />
                  <span>{isZh ? '关联项目文件夹' : 'Link project folder'}</span>
                </button>
                <button
                  type="button"
                  className="hub-btn"
                  disabled={!canManageOriginals || busy}
                  onClick={onOpenCreateFolder}
                >
                  <span>{isZh ? '或者新建一个项目文件夹…' : 'Create folder…'}</span>
                </button>
              </div>
            </div>
          ) : (() => {
            const curKey = nodeKey(activeThumbFolder.id, thumbPath)
            const curData = dirEntriesMap[curKey]
            const isLoading = !!loadingNodes[curKey] && (!curData || !!curData.page?.summaryOnly)
            const displayedCount = !curData || curData.page?.complete === false || curData.page?.summaryOnly
              ? '—' : curData.page?.matchedCount ?? curData.totalCount
            const { entries, sortMode } = sortAndFilterEntries(
              curData?.entries ?? [],
              activeThumbFolder.id,
              curKey,
              canvasMeta,
              showHiddenFiles,
              !!curData?.page,
            )
            const siblingItems: SelectedCanvasItem[] = entries.map(entry => ({
              folderId: activeThumbFolder.id, relPath: entry.relPath, name: entry.name, kind: entry.kind,
              key: nodeKey(activeThumbFolder.id, entry.relPath),
            }))
            return (
              <>
                <div className="hub-thumbs-bar">
                  <button
                    type="button"
                    className="hub-icon-btn"
                    disabled={thumbPath.length === 0}
                    title={isZh ? '返回上一级 (Backspace)' : 'Up one level'}
                    aria-label={isZh ? '返回上一级' : 'Up'}
                    onClick={() => browseDirectory(activeThumbFolder.id, thumbPath.slice(0, -1))}
                  >
                    <ArrowUp size={15} />
                  </button>
                  {project.folders.length > 1 ? (
                    <select
                      className="hub-select hub-select--sm"
                      value={activeThumbFolder.id}
                      aria-label={isZh ? '关联根目录' : 'Linked root'}
                      onChange={e => browseDirectory(e.target.value, [])}
                    >
                      {project.folders.map(f => (
                        <option key={f.id} value={f.id}>{f.name}</option>
                      ))}
                    </select>
                  ) : (
                    <button
                      type="button"
                      className="hub-thumbs-crumb"
                      data-nav-path={JSON.stringify([activeThumbFolder.id])}
                      data-nav-folder={activeThumbFolder.name}
                      onClick={() => browseDirectory(activeThumbFolder.id, [])}
                    >
                      {activeThumbFolder.name}
                    </button>
                  )}
                  {thumbPath.map((seg, idx) => (
                    <span key={`${seg}-${idx}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
                      <ChevronRight size={13} style={{ color: 'var(--muted)' }} />
                      <button
                        type="button"
                        className="hub-thumbs-crumb"
                        data-nav-path={JSON.stringify([activeThumbFolder.id, ...thumbPath.slice(0, idx + 1)])}
                        data-nav-folder={seg}
                        onClick={() => browseDirectory(activeThumbFolder.id, thumbPath.slice(0, idx + 1))}
                      >
                        {seg}
                      </button>
                    </span>
                  ))}
                  <div style={{ marginLeft: 'auto', display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                    <button
                      type="button"
                      className="hub-icon-btn"
                      disabled={activeThumbFolder.status === 'offline'}
                      title={isZh ? '刷新当前目录' : 'Refresh'}
                      onClick={() => void loadDirNode(activeThumbFolder.id, thumbPath, showHiddenFiles, false, undefined,
                        { groupBy: curData?.page?.groupBy ?? 'none' })}
                    >
                      <RefreshCw size={14} />
                    </button>
                    <button
                      type="button"
                      className="hub-btn hub-btn--sm"
                      disabled={activeThumbFolder.status === 'offline'}
                      onClick={() => void onOpenFolderBrowser(project.id, activeThumbFolder.id)}
                    >
                      <SlidersHorizontal size={13} />
                      <span>{isZh ? '版本组 / 快照 / 改名' : 'Versions / Snapshots'}</span>
                    </button>
                  </div>
                </div>

                {activeThumbFolder.status === 'available' && renderPages(activeThumbFolder.id, thumbPath,
                  thumbPath.at(-1) ?? activeThumbFolder.name, true, true)}
                <div className={viewMode === 'list' ? 'hub-thumbs-scroll hub-thumbs-scroll--list' : 'hub-thumbs-scroll'}
                  key={JSON.stringify([curKey, curData?.page?.groupKey, curData?.page?.offset])}>
                  {activeThumbFolder.status === 'offline' ? folderRecovery(activeThumbFolder.id) : isLoading ? (
                    <div className="hub-thumbs-empty">{isZh ? '正在读取目录…' : 'Loading…'}</div>
                  ) : entries.length === 0 ? (
                    <div className="hub-thumbs-empty">{!curData || curData.page?.summaryOnly || curData.page?.complete === false
                      ? (isZh ? '尚未读取到条目' : 'No entries read yet') : (isZh ? '当前文件夹为空' : 'This folder is empty')}</div>
                  ) : viewMode === 'thumbnails' ? (
                    <div className="hub-thumbs-grid" role="list">
                      {entries.map((entry, idx) => {
                        const isFolder = entry.kind === 'folder'
                        const itemObj = siblingItems[idx]!
                        const thumbKey = itemObj.key
                        const isMultiSelected = selectedKeySet.has(thumbKey)
                        const isDropHere = isFolder && dropTargetKey === thumbKey
                        const isSelected =
                          isMultiSelected ||
                          (selectedFile?.folderId === activeThumbFolder.id &&
                            selectedFile.entry.relPath.join('/') === entry.relPath.join('/'))
                        const metaText = formatTileTimestamp(entry.modifiedAt) || formatBytes(entry.sizeBytes)
                        const thumbUrl = !isFolder ? thumbImages[thumbKey] : undefined
                        const nodeMeta = getNodeMeta(displayMeta, thumbKey)
                        const extLabel = isFolder
                          ? (isZh ? '目录' : 'DIR')
                          : (entry.ext ? entry.ext.toUpperCase() : (isZh ? '文件' : 'FILE'))
                        const versionLabel = nodeMeta.versionStatus === 'final'
                          ? (isZh ? '定稿' : 'Final')
                          : nodeMeta.versionStatus === 'review'
                            ? (isZh ? '送审' : 'Review')
                            : nodeMeta.versionStatus === 'draft'
                              ? (isZh ? '草稿' : 'Draft')
                              : ''
                        return (
                          <div key={entry.relPath.join('/')} role="listitem" className="hub-thumb-item">
                          <button
                            type="button"
                            aria-pressed={isSelected}
                            data-preview-path={JSON.stringify([activeThumbFolder.id, ...entry.relPath])}
                            draggable={!readOnly && !busy}
                            className={`hub-thumb-tile ${isSelected ? 'hub-thumb-tile--selected' : ''} ${
                              isMultiSelected ? 'hub-multi-selected' : ''
                            } ${isDropHere ? 'hub-drop-target-active' : ''}`}
                            {...branchAttrs(colorMeta, activeThumbFolder.id, entry.relPath)}
                            title={nodeMeta.note ? `${entry.name}\n${isZh ? '备注：' : 'Note · '}${nodeMeta.note}` : entry.name}
                            onDragStart={e => startDragItems(e, itemObj)}
                            onDragEnd={finishDrag}
                            onDragOver={e => { if (isFolder) handleFolderDragOver(e, thumbKey) }}
                            onDragLeave={() => { if (isFolder && dropTargetKey === thumbKey) setDropTargetKey(null); transfer.leave() }}
                            onDrop={e => { if (isFolder) handleFolderDrop(e, activeThumbFolder.id, entry.relPath, entry.name) }}
                            onClick={e => {
                              if (toggleMultiSelect(itemObj, e, siblingItems)) return
                              selectFileAndPreview(activeThumbFolder.id, entry, e)
                            }}
                            onContextMenu={e => openItemContextMenu(e, itemObj, entry)}
                            onDoubleClick={() => {
                              if (isFolder) {
                                browseDirectory(activeThumbFolder.id, entry.relPath)
                              } else {
                                external.file(activeThumbFolder.id, entry, 'openPreferred')
                              }
                            }}
                            onKeyDown={e => {
                              nodeShortcut(e, itemObj, entry)
                              if (isFolder && e.key === 'Enter' && !e.nativeEvent.isComposing) {
                                e.preventDefault()
                                browseDirectory(activeThumbFolder.id, entry.relPath)
                              }
                            }}
                          >
                            <span className="hub-thumb-stage">
                              <span className="hub-thumb-badges">
                                {nodeMeta.versionStatus ? (
                                  <span className={`hub-node-ver-badge hub-node-ver-badge--${nodeMeta.versionStatus}`}>
                                    {versionLabel}
                                  </span>
                                ) : <span />}
                                <span className="hub-thumb-ext" title={extLabel}>{extLabel}</span>
                              </span>
                              <span className="hub-thumb-icon-box">
                                {thumbUrl ? (
                                  <img src={thumbUrl} alt="" className="hub-thumb-img-preview" />
                                ) : (
                                  <FileTypeIcon kind={entry.kind} name={entry.name} ext={entry.ext} size={44} />
                                )}
                              </span>
                            </span>
                            <span className="hub-thumb-body">
                              <span className="hub-thumb-name">
                                {sequenceLabel(canvasMeta, curData?.page, entry, sortMode === 'sequence', idx)}{' '}
                                <ReasonMark text={entry.reasonBefore} zh={isZh} />
                                {nodeMeta.pinned ? <Pin size={11} className="hub-thumb-pin-icon" aria-hidden="true" /> : null}
                                {entry.name}
                              </span>
                              <span className="hub-thumb-footer">
                                <span className="hub-thumb-meta">
                                  {[extLabel, versionLabel, metaText].filter(Boolean).join(' · ') || (isFolder ? (isZh ? '本地目录' : 'Folder') : '—')}
                                </span>
                                {nodeMeta.note && <NoteMarker note={nodeMeta.note} name={entry.name} zh={isZh} />}
                              </span>
                            </span>
                          </button>
                          </div>
                        )
                      })}
                    </div>
                  ) : (
                    <table className="hub-dir-table">
                      <thead>
                        <tr>
                          <th>{isZh ? '名称' : 'Name'}</th>
                          <th>{isZh ? '类型' : 'Type'}</th>
                          <th>{isZh ? '大小' : 'Size'}</th>
                          <th>{isZh ? '修改时间' : 'Modified'}</th>
                          <th style={{ width: 92 }}>{isZh ? '操作' : 'Action'}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {entries.map((entry, idx) => {
                          const isFolder = entry.kind === 'folder'
                          const itemObj = siblingItems[idx]!
                          const rowKey = itemObj.key
                          const isMultiSelected = selectedKeySet.has(rowKey)
                          const isDropHere = isFolder && dropTargetKey === rowKey
                          const isSelected =
                            isMultiSelected ||
                            (selectedFile?.folderId === activeThumbFolder.id &&
                              selectedFile.entry.relPath.join('/') === entry.relPath.join('/'))
                          return (
                            <tr
                              key={entry.relPath.join('/')}
                              {...branchAttrs(colorMeta, activeThumbFolder.id, entry.relPath)}
                              draggable={!readOnly && !busy}
                              tabIndex={-1}
                              data-preview-path={JSON.stringify([activeThumbFolder.id, ...entry.relPath])}
                              className={`${isSelected ? 'hub-dir-row--selected' : ''} ${
                                isDropHere ? 'hub-drop-target-active' : ''
                              }`}
                              onKeyDown={e => nodeShortcut(e, itemObj, entry)}
                              onDragStart={e => startDragItems(e, itemObj)}
                              onDragEnd={finishDrag}
                              onDragOver={e => { if (isFolder) handleFolderDragOver(e, rowKey) }}
                              onDragLeave={() => { if (isFolder && dropTargetKey === rowKey) setDropTargetKey(null); transfer.leave() }}
                              onDrop={e => { if (isFolder) handleFolderDrop(e, activeThumbFolder.id, entry.relPath, entry.name) }}
                              onClick={e => {
                                if (toggleMultiSelect(itemObj, e, siblingItems)) return
                                selectFileAndPreview(activeThumbFolder.id, entry, e)
                              }}
                              onContextMenu={e => openItemContextMenu(e, itemObj, entry)}
                              onDoubleClick={e => {
                                if ((e.target as Element).closest('button')) return
                                if (isFolder) {
                                  browseDirectory(activeThumbFolder.id, entry.relPath)
                                } else {
                                  external.file(activeThumbFolder.id, entry, 'openPreferred')
                                }
                              }}
                            >
                              <td>
                                <div className="hub-dir-name-cell">
                                  <FileTypeIcon kind={entry.kind} name={entry.name} ext={entry.ext} size={18} />
                                  {sequenceLabel(canvasMeta, curData?.page, entry, sortMode === 'sequence', idx)}
                                  <ReasonMark text={entry.reasonBefore} zh={isZh} />
                                  <span className="hub-dir-name-text" title={entry.name}>{entry.name}</span>
                                  {noteMarker(rowKey, entry.name, itemObj)}
                                </div>
                              </td>
                              <td>{isFolder ? (isZh ? '文件夹' : 'Folder') : (entry.ext ? entry.ext.toUpperCase() : (isZh ? '文件' : 'File'))}</td>
                              <td className="hub-num">{isFolder ? '—' : formatBytes(entry.sizeBytes) || '—'}</td>
                              <td className="hub-num">{formatTileTimestamp(entry.modifiedAt) || '—'}</td>
                              <td>
                                {isFolder ? (
                                  <button
                                    type="button"
                                    className="hub-btn hub-btn--ghost hub-btn--sm"
                                    onClick={e => {
                                      e.stopPropagation()
                                      browseDirectory(activeThumbFolder.id, entry.relPath)
                                    }}
                                  >
                                    <span>{isZh ? '进入' : 'Open'}</span>
                                    <ChevronRight size={13} />
                                  </button>
                                ) : (
                                  <button
                                    type="button"
                                    className="hub-btn hub-btn--ghost hub-btn--sm"
                                    onClick={e => {
                                      e.stopPropagation()
                                      if (e.detail < 2) external.file(activeThumbFolder.id, entry, 'open')
                                    }}
                                  >
                                    <ExternalLink size={12} />
                                    <span>{isZh ? '打开' : 'Open'}</span>
                                  </button>
                                )}
                              </td>
                            </tr>
                          )
                        })}
                      </tbody>
                    </table>
                  )}
                </div>

                {selectedFile && (
                  <div className="hub-thumbs-footer-bar">
                    <span>
                      {isZh ? `${displayedCount} 项` : `${displayedCount} items`}
                      {' · '}
                      <strong>{selectedFile.entry.name}</strong>
                    </span>
                    <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                      {selectedFile.entry.kind === 'folder' ? (
                        <button
                          type="button"
                          className="hub-btn hub-btn--primary hub-btn--sm"
                          onClick={() => {
                            browseDirectory(selectedFile.folderId, selectedFile.entry.relPath)
                          }}
                        >
                          {isZh ? '进入文件夹' : 'Open folder'}
                        </button>
                      ) : (
                        <>
                          <button
                            type="button"
                            className="hub-btn hub-btn--primary hub-btn--sm"
                            onClick={() =>
                              external.file(selectedFile.folderId, selectedFile.entry, 'open')
                            }
                          >
                            <ExternalLink size={13} />
                            <span>{isZh ? '打开文件' : 'Open'}</span>
                          </button>
                          <button
                            type="button"
                            className="hub-btn hub-btn--sm"
                            onClick={() =>
                              external.file(selectedFile.folderId, selectedFile.entry, 'reveal')
                            }
                          >
                            <FolderOpen size={13} />
                            <span>{isZh ? '访达显示' : 'Reveal'}</span>
                          </button>
                        </>
                      )}
                    </div>
                  </div>
                )}

                {!selectedFile && (
                  <div className="hub-thumbs-footer-bar">
                    <span>
                      {isZh ? `${displayedCount} 项` : `${displayedCount} items`}
                    </span>
                    <span style={{ color: 'var(--muted)' }}>
                      {isZh ? '双击打开文件夹或文件 · Backspace 返回上一级 · 单击选中查看操作' : 'Double-click to open · Backspace to go up'}
                    </span>
                  </div>
                )}
              </>
            )
          })()}
        </div>
      ) : null}
      {viewMode === 'canvas' && <ProjectInbox box={inbox} capture={capture.form} drop={capture.drop} paste={capture.paste} />}
      <FilePreviewDrawer
        mode={find.open ? 'closed' : previewMode}
        targetKind={previewTarget?.kind ?? null}
        entry={previewTarget?.kind === 'file' ? previewTarget.entry : null}
        folderId={previewTarget?.folderId ?? null}
        folderName={previewTarget?.kind === 'folder' ? previewTarget.name : undefined}
        folderRelPath={previewTarget?.kind === 'folder' ? previewTarget.relPath : undefined}
        preview={previewData?.reply ?? null}
        folderSummary={folderSummaryData}
        thumbImages={thumbImages}
        loading={previewLoading}
        error={previewError}
        language={language}
        onModeChange={mode => {
          if (mode === 'open' && previewMode === 'minimized' && previewTarget && !previewRead.current) {
            if (previewTarget.kind === 'file') loadFilePreview(previewTarget.folderId, previewTarget.entry)
            else loadFolderSummary(previewTarget.folderId, previewTarget.relPath)
          }
          setPreviewMode(mode)
        }}
        onNavigateUp={() => {
          if (!previewTarget) return
          if (previewTarget.kind === 'file') {
            const parentRel = previewTarget.entry.relPath.slice(0, -1)
            const rootName = project.folders.find(f => f.id === previewTarget.folderId)?.name ?? (isZh ? '文件夹' : 'Folder')
            const parentName = parentRel.length > 0 ? parentRel[parentRel.length - 1]! : rootName
            selectFolderTarget(previewTarget.folderId, parentRel, parentName, true)
          } else if (previewTarget.relPath.length > 0) {
            const parentRel = previewTarget.relPath.slice(0, -1)
            const rootName = project.folders.find(f => f.id === previewTarget.folderId)?.name ?? (isZh ? '文件夹' : 'Folder')
            const parentName = parentRel.length > 0 ? parentRel[parentRel.length - 1]! : rootName
            selectFolderTarget(previewTarget.folderId, parentRel, parentName, true)
          }
        }}
        onSelectEntry={(fid, item) => {
          if (item.kind === 'folder') {
            selectFolderTarget(fid, item.relPath, item.name, true)
          } else {
            selectFileAndPreview(fid, item)
          }
        }}
        externalTools={drawerFile ? (<>
          {!readOnly && !sourceBlocked && previewData && drawerFile.proof.revision===state.revision &&
            <CaptureButton key={JSON.stringify([drawerFile.proof,previewData.reply.sourceVersion])} session={session}
              proof={drawerFile.proof} reply={previewData.reply} save={saveInbox} zh={isZh} busy={busy || history.restoring} point={viewportPoint}
              reject={code=>{if(folderErrors.has(code)) invalidateRoot(drawerFile.proof.folderId,code)}}
              done={id=>{
                history.recordPin()
                navigation.clear()
                setSelectedItems([])
                setSelectedFile(null)
                clearPreview()
                setViewMode('canvas')
                setFocusedCard('card:' + id)
                panCanvasToNode('card:' + id,true)
              }}/>}
          <ExternalFileTools key={drawerFile.proof.stableId} zh={isZh}
            perform={(action, held) => external.file(drawerFile.proof.folderId, drawerFile, action, held)} />
        </>) : previewTarget?.kind === 'file' && previewData ? <span role="status">
          {isZh ? '未能核实原件身份，仅可预览。' : 'File identity unverified. Preview only.'}
        </span> : null}
        onOpenExternal={drawerFile ? () => external.file(drawerFile.proof.folderId, drawerFile, 'open') : undefined}
        onRevealFinder={drawerFile ? () => external.file(drawerFile.proof.folderId, drawerFile, 'reveal')
          : previewTarget?.kind === 'folder' ? () => external.run(previewTarget, 'reveal') : undefined}
        onOpenFolderSuite={
          previewTarget
            ? () => void onOpenFolderBrowser(project.id, previewTarget.folderId)
            : undefined
        }
        onOpenProStudio={
          onOpenLegacySuite
            ? () => onOpenLegacySuite('proPreview')
            : undefined
        }
      />
      </div>
      ) : (
        /* ==================== 详情表单模式（可随时切换） ==================== */
        <div className="hub-detail-page">
          <div className="hub-detail-container">
            <div className="hub-detail-quickbar">
              <div className="hub-project-stack">
                <ProjectStage {...projectFields} />
                <ProjectStatusField {...projectFields} />
              </div>
              <ProjectProgress {...projectFields} />
              <div className="hub-project-stack">
                <ProjectOwner {...projectFields} owners={owners}/>
                {dueField.visible && <label>{dueField.label} <ProjectDate {...projectFields} field="dueDate" label={dueField.label} /></label>}
              </div>
              <div className="hub-project-edit">
                <ProjectActions {...projectFields} />
                {!readOnly &&
                  (confirmDelete !== null ? (
                    <>
                      <button
                        type="button"
                        className="hub-btn hub-btn--danger hub-btn--sm"
                        disabled={busy}
                        onClick={async () => setDeleteError(await onDeleteProject(project.id, confirmDelete) || '')}
                      >
                        <Trash2 size={13} />
                        <span>{isZh ? '确认移除' : 'Confirm removal'}</span>
                      </button>
                      <button
                        type="button"
                        className="hub-btn hub-btn--ghost hub-btn--sm"
                        onClick={() => setConfirmDelete(null)}
                      >
                        <RotateCcw size={13} />
                        <span>{isZh ? '取消' : 'Cancel'}</span>
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      className="hub-btn hub-btn--ghost hub-btn--sm"
                      disabled={busy}
                      onClick={() => { setDeleteError(''); setConfirmDelete(state.revision) }}
                    >
                      <Trash2 size={13} />
                      <span>{isZh ? '移除项目' : 'Remove project'}</span>
                    </button>
                  ))}
              </div>
            </div>

            {confirmDelete !== null && <div className="hub-subtitle">
              {isZh ? '项目可从「已移除」恢复，原目录和文件不变。' : 'Restore this project from Removed. Original folders and files stay intact.'}
            </div>}
            {confirmDelete !== null && deleteError && <div className="hub-alert-danger" role="alert">{deleteError}</div>}
            <div className="hub-detail-grid">
              <div className="hub-detail-col">
                {/* 项目信息 */}
                <section className="hub-card">
                  <div className="hub-card-header">
                    <div className="hub-card-title">
                      <Info size={15} style={{ color: 'var(--accent)' }} />
                      <span>{isZh ? '项目信息' : 'Project Info'}</span>
                    </div>
                  </div>
                  <div className="hub-card-body" style={{ padding: '16px 18px' }}>
                    <div className="hub-detail-form">
                      <label className="hub-modal-field hub-detail-form--wide">
                        <span>{isZh ? '项目名称' : 'Project name'}</span>
                        <input
                          className="hub-input"
                          {...text.field('name')}
                          disabled={readOnly}
                        />
                      </label>
                      {departmentField.visible && <label className="hub-modal-field">
                        <span>{departmentField.label}</span>
                        <input
                          className="hub-input"
                          {...text.field('department')}
                          disabled={readOnly}
                          placeholder={isZh ? '未填写' : 'Not set'}
                        />
                      </label>}
                      <label className="hub-modal-field">
                        <span>{isZh ? '地点' : 'Location'}</span>
                        <input className="hub-input" {...text.field('location')} maxLength={512} disabled={readOnly} />
                      </label>
                      {codeField.visible && <label className="hub-modal-field">
                        <span>{codeField.label}</span>
                        <input
                          className="hub-input"
                          {...text.field('code')}
                          disabled={readOnly}
                          placeholder={isZh ? '未填写' : 'Not set'}
                        />
                      </label>}
                      {startField.visible && <label className="hub-modal-field">
                        <span>{startField.label}</span>
                        <ProjectDate {...projectFields} field="startDate" label={startField.label} />
                      </label>}
                      {typeField.visible && <label className="hub-modal-field">
                        <span>{typeField.label}</span>
                        <select
                          className="hub-select"
                          value={project.projectType}
                          disabled={readOnly}
                          onChange={e => void onUpdateProject(project.id, { projectType: e.target.value })}
                        >
                          {state.prefs.projectTypes.map(pt => (
                            <option key={pt.id} value={pt.name}>{pt.name}</option>
                          ))}
                        </select>
                      </label>}
                      {notesField.visible && <label className="hub-modal-field hub-detail-form--wide">
                        <span>{notesField.label}</span>
                        <textarea
                          className="hub-textarea"
                          rows={3}
                          {...text.field('notes')}
                          disabled={readOnly}
                          placeholder={isZh ? '记录项目背景、范围、关键约束…' : 'Notes…'}
                        />
                      </label>}
                    </div>
                  </div>
                </section>

                {/* 待办 */}
                <section className="hub-card">
                  <div className="hub-card-header">
                    <div className="hub-card-title">
                      <ListTodo size={15} style={{ color: 'var(--success)' }} />
                      <span>{isZh ? '待办' : 'Todos'}</span>
                      <span className="hub-badge hub-num">{openTodos.length}</span>
                    </div>
                    {completedTodos.length > 0 && (
                      <button
                        type="button"
                        className="hub-btn hub-btn--ghost hub-btn--sm"
                        onClick={() => setShowCompletedTodos(v => !v)}
                      >
                        {showCompletedTodos
                          ? (isZh ? `隐藏已完成 (${completedTodos.length})` : `Hide done (${completedTodos.length})`)
                          : (isZh ? `查看已完成 (${completedTodos.length})` : `Show done (${completedTodos.length})`)}
                      </button>
                    )}
                  </div>
                  <div className="hub-card-body" style={{ padding: '14px 16px' }}>
                    {openTodos.length === 0 && !showCompletedTodos && (
                      <div className="hub-detail-empty-hint">
                        {isZh ? '暂无待办事项，在下方输入内容按回车即可快速添加。' : 'No open todos yet. Type below and press Enter to add.'}
                      </div>
                    )}
                    {openTodos.map(todo => (
                      <div key={todo.id} {...todoRow(todo.id)} className="hub-todo-row">
                        <button
                          type="button"
                          className="hub-check"
                          disabled={readOnly}
                          aria-label={isZh ? '标记完成' : 'Complete'}
                          onClick={() => void onUpsertTodo({ id: todo.id, completed: true })}
                        />
                        <span className="hub-todo-title">{todo.title}</span>
                        <TodoEntry todo={todo} zh={isZh} />
                        {todo.dueDate && <span className="hub-todo-meta hub-num">{todo.dueDate}</span>}
                        {!readOnly && (
                          <button
                            type="button"
                            className="hub-icon-btn"
                            aria-label={isZh ? '删除待办' : 'Delete todo'}
                            onClick={() => void onDeleteTodo(todo.id, code => rejectExistingTodo(todo.id, code))}
                          >
                            <Trash2 size={14} />
                          </button>
                        )}
                      </div>
                    ))}
                    {showCompletedTodos &&
                      completedTodos.map(todo => (
                        <div key={todo.id} {...todoRow(todo.id)} className="hub-todo-row">
                          <button
                            type="button"
                            className="hub-check hub-check--done"
                            disabled={readOnly}
                            aria-label={isZh ? '恢复未完成' : 'Reopen'}
                            onClick={() => void onUpsertTodo({ id: todo.id, completed: false })}
                          >
                            <Check size={12} />
                          </button>
                          <span className="hub-todo-title hub-todo-title--done">{todo.title}</span>
                        <TodoEntry todo={todo} zh={isZh} />
                        </div>
                      ))}
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 4 }}>
                      <input
                        className="hub-input"
                        style={{ flex: 1, minWidth: 0 }}
                        value={newTodoTitle}
                        disabled={readOnly || addingTodo}
                        placeholder={isZh ? '添加项目待办，回车保存…' : 'Add project todo, press Enter…'}
                        onChange={e => setNewTodoTitle(e.target.value)}
                        onKeyDown={e => {
                          if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                            e.preventDefault()
                            void handleAddTodo()
                          }
                        }}
                      />
                      <input
                        type="date"
                        className="hub-input"
                        style={{ width: 138 }}
                        value={newTodoDue}
                        disabled={readOnly || addingTodo}
                        onChange={e => setNewTodoDue(e.target.value)}
                      />
                      <button
                        type="button"
                        className="hub-btn hub-btn--primary"
                        disabled={readOnly || !newTodoTitle.trim() || addingTodo}
                        onClick={() => void handleAddTodo()}
                      >
                        <Plus size={14} />
                        <span>{isZh ? '添加' : 'Add'}</span>
                      </button>
                    </div>
                  </div>
                </section>
              </div>

              <div className="hub-detail-col">
                {/* 人员 */}
                {membersField.visible && <section className="hub-card">
                  <div className="hub-card-header">
                    <div className="hub-card-title">
                      <Users size={15} style={{ color: 'var(--success)' }} />
                      <span>{membersField.label}</span>
                      <span className="hub-badge hub-num">{peopleCount}</span>
                    </div>
                  </div>
                  <div className="hub-card-body" style={{ padding: '14px 16px' }}>
                    {projectContacts}
                        {peopleCount === 0 ? (
                      <div className="hub-detail-empty-hint">
                        {isZh ? '记录项目负责人、参与人或对接联系人，仅本地保存。' : 'Track project owners, participants, and contacts locally.'}
                      </div>
                    ) : (
                      project.members.map(m => (
                        <div key={m.id} className="hub-member-row">
                          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                            <span className="hub-member-avatar" aria-hidden="true">
                              {m.name.trim().slice(0, 1).toUpperCase()}
                            </span>
                            <strong style={{ fontSize: 13 }}>{m.name}</strong>
                            <span className="hub-badge">{roleLabel(m.role)}</span>
                            {m.note && <span style={{ color: 'var(--muted)', fontSize: 12 }}>{m.note}</span>}
                          </div>
                          {!readOnly && (
                            <button
                              type="button"
                              className="hub-icon-btn"
                              aria-label={isZh ? '移除人员' : 'Remove member'}
                              onClick={() => void handleRemoveMember(m.id)}
                            >
                              <Trash2 size={14} />
                            </button>
                          )}
                        </div>
                      ))
                    )}
                    {!readOnly && (
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 4 }}>
                        <input
                          className="hub-input"
                          style={{ flex: 1, minWidth: 0 }}
                          value={memberName}
                          placeholder={isZh ? '输入姓名' : 'Member name'}
                          onChange={e => { memberRevision.current ??= state.revision; setMemberName(e.target.value) }}
                          onKeyDown={e => {
                            if (e.key === 'Enter' && !e.nativeEvent.isComposing && memberName.trim()) {
                              e.preventDefault()
                              void handleAddMember()
                            }
                          }}
                        />
                        <select
                          className="hub-select"
                          style={{ width: 96 }}
                          value={memberRole}
                          onChange={e => { memberRevision.current ??= state.revision; setMemberRole(e.target.value as HubMemberRole) }}
                        >
                          <option value="owner">{isZh ? '负责人' : 'Owner'}</option>
                          <option value="participant">{isZh ? '参与人' : 'Participant'}</option>
                          <option value="contact">{isZh ? '联系人' : 'Contact'}</option>
                        </select>
                        <button
                          type="button"
                          className="hub-btn hub-btn--primary"
                          disabled={!memberName.trim()}
                          aria-label={isZh ? '添加人员' : 'Add member'}
                          onClick={() => void handleAddMember()}
                        >
                          <UserPlus size={14} />
                        </button>
                      </div>
                    )}
                  </div>
                </section>}

                {/* 项目文件夹 */}
                <section className="hub-card">
                  <div className="hub-card-header">
                    <div className="hub-card-title">
                      <FolderOpen size={15} style={{ color: 'var(--warning)' }} />
                      <span>{isZh ? '项目文件夹' : 'Project Folders'}</span>
                      <span className="hub-badge hub-num">{project.folders.length}</span>
                    </div>
                    {project.folders.length > 0 && !readOnly && (
                      <button
                        type="button"
                        className="hub-btn hub-btn--ghost hub-btn--sm"
                        disabled={busy}
                        onClick={() => void onLinkFolder(project.id)}
                      >
                        <FolderPlus size={13} />
                        <span>{isZh ? '关联目录' : 'Link'}</span>
                      </button>
                    )}
                  </div>
                  <div className="hub-card-body" style={{ padding: '14px 16px' }}>
                    {project.folders.length === 0 ? (
                      <div className="hub-pcanvas-link-wrap">
                        <button
                          type="button"
                          className="hub-pcanvas-link-dashed"
                          disabled={readOnly || busy}
                          onClick={() => void onLinkFolder(project.id)}
                        >
                          <FolderPlus size={15} />
                          <span>{isZh ? '关联项目文件夹' : 'Link project folder'}</span>
                        </button>
                        <button
                          type="button"
                          className="hub-pcanvas-create-link"
                          disabled={!canManageOriginals || busy}
                          onClick={onOpenCreateFolder}
                        >
                          {isZh ? '或者新建一个项目文件夹…' : 'Or create a new project folder…'}
                        </button>
                      </div>
                    ) : (
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                        {project.folders.map(folder => (
                          <div key={folder.id} className="hub-detail-folder-item">
                            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                              <div style={{ display: 'inline-flex', alignItems: 'center', gap: 7, minWidth: 0 }}>
                                <FolderOpen size={15} style={{ color: 'var(--warning)', flexShrink: 0 }} />
                                <strong style={{ fontSize: 13.5, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                                  {folder.name}
                                </strong>
                              </div>
                              <span className={`hub-badge ${folder.status === 'offline' ? 'hub-badge--warning' : 'hub-badge--success'}`}>
                                {folder.status === 'offline' ? (isZh ? '离线' : 'Offline') : (isZh ? '可用' : 'Online')}
                              </span>
                            </div>
                            <div
                              style={{
                                fontSize: 12,
                                color: 'var(--muted)',
                                overflow: 'hidden',
                                textOverflow: 'ellipsis',
                                whiteSpace: 'nowrap',
                              }}
                              title={folder.displayPath}
                            >
                              {folder.displayPath}
                            </div>
                            {folder.status === 'offline' && folderRecovery(folder.id)}
                            <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 2 }}>
                              <button
                                type="button"
                                className="hub-btn hub-btn--primary hub-btn--sm"
                                disabled={folder.status === 'offline' || busy}
                                onClick={() => void onOpenFolderBrowser(project.id, folder.id)}
                              >
                                {isZh ? '进入目录画布与文件' : 'Open directory canvas'}
                              </button>
                              <button
                                type="button"
                                className="hub-btn hub-btn--ghost hub-btn--sm"
                                disabled={readOnly || busy}
                                onClick={() => void onUnlinkFolder(project.id, folder.id)}
                              >
                                {isZh ? '解除关联' : 'Unlink'}
                              </button>
                            </div>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                </section>

                <button type="button" className="hub-btn" onClick={inbox.show}>
                  <Inbox size={15} />{isZh ? '收集箱' : 'Inbox'}</button>
              </div>
            </div>
          </div>
        </div>
      )}
      {selectedItems.length > 1 && viewMode !== 'detail' && !navigation.legend && (
        <div className="hub-batch-bar" role="toolbar" aria-label={isZh ? '多选批量操作' : 'Batch actions'}>
          <strong className="hub-batch-count">
            {isZh ? `已选 ${selectedItems.length} 项` : `${selectedItems.length} selected`}
          </strong>
          {canManageOriginals && moveTargets.length > 0 && (
            <select
              className="hub-select hub-select--sm"
              style={{ height: 28, fontSize: 12, maxWidth: 180 }}
              defaultValue=""
              disabled={busy || !filesOnly(selectedItems)}
              aria-label={isZh ? '批量移动到文件夹' : 'Move selected to folder'}
              onChange={e => {
                const target = moveTargets.find(t => t.key === e.target.value)
                e.currentTarget.value = ''
                if (target) {
                  performBatchMove(selectedItems, target.folderId, target.relPath)
                }
              }}
            >
              <option value="" disabled>{isZh ? '复制或移动到…' : 'Copy or move to…'}</option>
              {moveTargets.map(t => (
                <option key={t.key} value={t.key}>{t.label}</option>
              ))}
            </select>
          )}
          <button
            type="button"
            className="hub-btn hub-btn--sm"
            onClick={() => void performBatchCopy(selectedItems, 'name')}
          >
            <span>{isZh ? '复制名称' : 'Copy names'}</span>
          </button>
          <button
            type="button"
            className="hub-btn hub-btn--sm"
            onClick={() => void performBatchCopy(selectedItems, 'fullPath')}
          >
            <span>{isZh ? '复制路径' : 'Copy paths'}</span>
          </button>
          {!readOnly && (
            <>
              <button
                type="button"
                className="hub-btn hub-btn--sm"
                onClick={() => performBatchAddToInbox(selectedItems)}
              >
                <span>{isZh ? '加入收集箱' : 'To Inbox'}</span>
              </button>
              <button
                type="button"
                className="hub-btn hub-btn--danger hub-btn--sm"
                disabled
                title={isZh ? '请逐个文件预演回收' : 'Review one file at a time'}
              >
                <Trash2 size={13} />
                <span>{isZh ? '移入回收站' : 'Trash'}</span>
              </button>
            </>
          )}
          <button
            type="button"
            className="hub-icon-btn"
            title={isZh ? '取消多选 (Esc)' : 'Clear selection (Esc)'}
            aria-label={isZh ? '取消多选' : 'Clear selection'}
            onClick={() => setSelectedItems([])}
          >
            <X size={14} />
          </button>
        </div>
      )}
      {ctxMenu && (
        <ContextMenu
          x={ctxMenu.x}
          y={ctxMenu.y}
          trigger={ctxMenu.trigger}
          focusScroll={ctxMenu.focusScroll}
          items={ctxMenu.items.map(item => item.type !== 'divider' && item.requiresRoot &&
            (busy || opening || !access.current.has(item.requiresRoot)) ? { ...item, disabled: true } : item)}
          onClose={closeContextMenu}
        />
      )}
      {actionModal?.kind === 'color' && <BranchPreview panel={editorFocus.panel} change={actionModal} verified={annotations.ready} before={displayMeta} after={colorMeta}
        project={project} listings={dirEntriesMap} showHidden={showHiddenFiles} zh={isZh} busy={busy || readOnly}
        close={() => showActionModal(prev => prev === actionModal ? null : prev)}
        apply={() => annotations.save(modalRevision.current)} />}
      <CanvasActionModal
        verified={annotations.ready}
        panel={editorFocus.panel}
        modal={actionModal?.kind === 'color' ? null : actionModal}
        isZh={isZh}
        knowledgePages={activeKnowledgePages}
        mediaCandidates={mediaCandidates}
        onClose={() => showActionModal(prev => prev === actionModal ? null : prev)}
        onSaveNote={async (_key, note) => {
          if (!await annotations.save(modalRevision.current, note)) return false
          showToast(note ? (isZh ? '已保存节点备注' : 'Saved note') : (isZh ? '已清除节点备注' : 'Cleared note'))
        }}
        onSaveTemplate={async (fid, rel, templateName) => {
          if (!onSaveFolderTemplate) return
          await onSaveFolderTemplate(project.id, fid, rel, templateName)
        }}
        onCreateTopic={async (name, source) => {
          const nextTopic = {
            id: makeLocalId('topic'),
            name,
            color: '#6366f1',
            itemKeys: [],
          }
          const point = actionModal?.kind === 'createTopic' && actionModal.point
          const card: HubCanvasFreeCard | undefined = point ? { ...point, id: nextTopic.id, kind: 'topic',
            title: name, color: nextTopic.color, content: '', createdAt: Date.now() } : undefined
          const next = {
            ...canvasMeta, ...(card && { freeCards: [...canvasMeta.freeCards, card] }),
            topics: [...canvasMeta.topics, nextTopic],
          }
          if (source) {
            if (modalRevision.current !== state.revision ||
                !await references.add('topic:' + nextTopic.id, [source], next)) return false
          } else if (!await persistCanvasMeta(next, modalRevision.current)) return false
          showToast(isZh ? `已新建主题「${name}」` : `Created topic "${name}"`)
        }}
        onPinMediaCard={async (mediaType, fid, entry, x, y) => {
          if (!await createFreeCard({
            kind: mediaType,
            title: entry.name,
            content: entry.relPath.join(' / '),
            color: mediaType === 'image' ? '#0ea5e9' : '#a855f7',
            refFolderId: fid,
            refRelPath: entry.relPath,
            x,
            y,
          }, modalRevision.current)) return false
          showToast(isZh ? `已将「${entry.name}」放到画布` : `Pinned "${entry.name}"`)
        }}
        draggingPage={!!pageDrag && actionModal?.kind==='pickKnowledge'}
        onDragPage={(id,data)=>{
          const token=crypto.randomUUID()
          data.setData(knowledgeType,token)
          data.effectAllowed='link'
          dragPage({id,token})
        }}
        onEndPage={()=>{dragPage(undefined);transfer.leave()}}
        onPinKnowledgeCard={pinPage}
      />
    </section></>
  )
}
