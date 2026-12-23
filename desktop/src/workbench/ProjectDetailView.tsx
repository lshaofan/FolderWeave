import { useEffect, useMemo, useRef, useState } from 'react'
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
  FileBox,
  Film,
  FolderOpen,
  FolderPlus,
  GitFork,
  Hash,
  Image as ImageIcon,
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
  PanelRight,
  Pin,
  Plus,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  SlidersHorizontal,
  StickyNote,
  Table2,
  Trash2,
  Unlink,
  UserPlus,
  Users,
  X,
} from 'lucide-react'
import { FileTypeIcon } from './FileTypeIcon'
import { FilePreviewDrawer, type PreviewDrawerMode } from './FilePreviewDrawer'
import { ContextMenu, type ContextMenuItem } from './ContextMenu'
import {
  buildBatchContextMenu,
  buildCanvasBlankMenu,
  buildFileContextMenu,
  buildFolderContextMenu,
  CanvasActionModal,
  emptyCanvasMeta,
  getNodeColorHex,
  getNodeMeta,
  sortAndFilterEntries,
  type CanvasContextActionHandlers,
  type CanvasModalState,
  type SelectedCanvasItem,
} from './projectContextMenus'
import type {
  HubCanvasFreeCard,
  HubCanvasNodeMeta,
  HubDirEntry,
  HubFilePreviewReply,
  HubFolderEntriesReply,
  HubFolderSummaryReply,
  HubInboxItem,
  HubMember,
  HubMemberRole,
  HubProject,
  HubProjectCanvasMeta,
  HubProjectUpdateInput,
  HubState,
  HubTodoInput,
} from '../bridge/hub'
import { formatIsoDate } from './lunarCalendar'
import { formatRelativeTime } from './NotesPage'

export type ProjectDetailViewProps = {
  project: HubProject
  state: HubState
  readOnly: boolean
  busy: boolean
  language: 'zh' | 'en'
  onBack: () => void
  onUpdateProject: (projectId: string, patch: HubProjectUpdateInput) => Promise<void>
  onDeleteProject: (projectId: string) => Promise<void>
  onLinkFolder: (projectId: string) => Promise<void>
  onOpenCreateFolder: () => void
  onUnlinkFolder: (projectId: string, folderId: string) => Promise<void>
  onOpenFolderBrowser: (projectId: string, folderId: string) => Promise<void>
  onLoadFolderEntries?: (
    projectId: string,
    folderId: string,
    relPath?: string[],
    showHidden?: boolean,
  ) => Promise<HubFolderEntriesReply>
  onLoadFilePreview?: (
    projectId: string,
    folderId: string,
    relPath: string[],
  ) => Promise<HubFilePreviewReply>
  onLoadFolderSummary?: (
    projectId: string,
    folderId: string,
    relPath?: string[],
    showHidden?: boolean,
  ) => Promise<HubFolderSummaryReply>
  onRevealFolderItem?: (
    projectId: string,
    folderId: string,
    relPath: string[],
    action: 'open' | 'reveal',
  ) => Promise<void>
  onSaveCanvasMeta?: (projectId: string, canvasMeta: HubProjectCanvasMeta) => Promise<void>
  onCreateFolderItem?: (
    projectId: string,
    folderId: string,
    parentRelPath: string[],
    kind: 'folder' | 'txt' | 'md' | 'csv',
    name: string,
  ) => Promise<HubDirEntry>
  onCopyItemText?: (
    projectId: string,
    folderId: string,
    relPath: string[],
    mode: 'name' | 'relativePath' | 'fullPath',
  ) => Promise<string>
  onMoveItem?: (
    projectId: string,
    srcFolderId: string,
    srcRelPath: string[],
    dstFolderId: string,
    dstRelPath: string[],
  ) => Promise<void>
  onTrashItem?: (
    projectId: string,
    folderId: string,
    relPath: string[],
  ) => Promise<void>
  onSaveFolderTemplate?: (
    projectId: string,
    folderId: string,
    relPath: string[],
    templateName: string,
  ) => Promise<void>
  onOpenKnowledgePage?: (pageId: string) => void
  onUpsertTodo: (input: HubTodoInput) => Promise<void>
  onDeleteTodo: (todoId: string) => Promise<void>
  onOpenLegacySuite?: (suite: 'safety' | 'proPreview' | 'delivery') => void
}

function makeLocalId(prefix: string): string {
  return `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`
}

export function ProjectDetailView({
  project,
  state,
  readOnly,
  busy,
  language,
  onBack,
  onUpdateProject,
  onDeleteProject,
  onLinkFolder,
  onOpenCreateFolder,
  onUnlinkFolder,
  onOpenFolderBrowser,
  onLoadFolderEntries,
  onLoadFilePreview,
  onLoadFolderSummary,
  onRevealFolderItem,
  onSaveCanvasMeta,
  onCreateFolderItem,
  onCopyItemText,
  onMoveItem,
  onTrashItem,
  onSaveFolderTemplate,
  onOpenKnowledgePage,
  onUpsertTodo,
  onDeleteTodo,
  onOpenLegacySuite,
}: ProjectDetailViewProps) {
  const isZh = language === 'zh'
  const todayIso = useMemo(() => formatIsoDate(new Date()), [])

  // Default to Anxu-style dot-grid mindmap canvas! User can also switch to 缩略图, 详细列表, or 详情表单 anytime.
  const [viewMode, setViewMode] = useState<'canvas' | 'thumbnails' | 'list' | 'detail'>('canvas')
  const [thumbFolderId, setThumbFolderId] = useState<string | null>(null)
  const [thumbPath, setThumbPath] = useState<string[]>([])
  const [outlineOpen, setOutlineOpen] = useState(true)
  const [showLeftCards, setShowLeftCards] = useState(true)
  const [focusedCard, setFocusedCard] = useState<string | null>(null)
  const [zoom, setZoom] = useState(1)
  const [pan, setPan] = useState({ x: 0, y: 0 })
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
  const [previewData, setPreviewData] = useState<HubFilePreviewReply | null>(null)
  const [folderSummaryData, setFolderSummaryData] = useState<HubFolderSummaryReply | null>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [previewError, setPreviewError] = useState<string | null>(null)
  const previewReqSeq = useRef(0)
  const previewCacheRef = useRef<Map<string, HubFilePreviewReply>>(new Map())
  const [thumbImages, setThumbImages] = useState<Record<string, string>>({})

  // Live inline directory tree inside the canvas (auto-loaded for bound folders!)
  const [showHiddenFiles, setShowHiddenFiles] = useState(false)
  const [expandedNodes, setExpandedNodes] = useState<Record<string, boolean>>({})
  const [dirEntriesMap, setDirEntriesMap] = useState<Record<string, HubFolderEntriesReply>>({})
  const [loadingNodes, setLoadingNodes] = useState<Record<string, boolean>>({})
  const [selectedFile, setSelectedFile] = useState<{ folderId: string; entry: HubDirEntry } | null>(null)

  const nodeKey = (folderId: string, relPath: string[]) => `${folderId}::${relPath.join('/')}`

  // Right-click Context Menus, Canvas Metadata (colors/pins/notes/versions/topics/freeCards/links), & Shortcuts
  const [canvasMeta, setCanvasMeta] = useState<HubProjectCanvasMeta>(() => project.canvasMeta ?? emptyCanvasMeta())
  useEffect(() => {
    setCanvasMeta(project.canvasMeta ?? emptyCanvasMeta())
  }, [project.id, project.canvasMeta])

  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; items: ContextMenuItem[] } | null>(null)
  const [actionModal, setActionModal] = useState<CanvasModalState>(null)
  const [onlyTodosMode, setOnlyTodosMode] = useState(false)
  const [activeTopicId, setActiveTopicId] = useState<string | null>(null)
  const [linkingFrom, setLinkingFrom] = useState<{ key: string; label: string } | null>(null)
  const [canvasToast, setCanvasToast] = useState<string | null>(null)
  const toastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  // Cmd/Ctrl multi-selection + HTML5 Drag-and-Drop move + Free Card dragging
  const [selectedItems, setSelectedItems] = useState<SelectedCanvasItem[]>([])
  const [draggingItems, setDraggingItems] = useState<SelectedCanvasItem[]>([])
  const [dropTargetKey, setDropTargetKey] = useState<string | null>(null)
  const [draggingCard, setDraggingCard] = useState<{
    id: string
    startX: number
    startY: number
    origX: number
    origY: number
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

  const performBatchMove = async (
    items: SelectedCanvasItem[],
    dstFolderId: string,
    dstRelPath: string[],
    dstLabel: string,
  ) => {
    if (!onMoveItem || readOnly) return
    const dstKey = nodeKey(dstFolderId, dstRelPath)
    const movable = items.filter(
      it =>
        it.relPath.length > 0 &&
        it.key !== dstKey &&
        !dstKey.startsWith(`${it.key}/`) &&
        nodeKey(it.folderId, it.relPath.slice(0, -1)) !== dstKey,
    )
    if (movable.length === 0) return
    let moved = 0
    let failed = 0
    const refreshDirs = new Set<string>([`${dstFolderId}::${dstRelPath.join('/')}`])
    for (const it of movable) {
      try {
        await onMoveItem(project.id, it.folderId, it.relPath, dstFolderId, dstRelPath)
        moved += 1
        refreshDirs.add(`${it.folderId}::${it.relPath.slice(0, -1).join('/')}`)
      } catch {
        failed += 1
      }
    }
    for (const dirKey of refreshDirs) {
      const [fid, relStr] = dirKey.split('::')
      if (fid) {
        void loadDirNode(fid, relStr ? relStr.split('/') : [], showHiddenFiles)
      }
    }
    setSelectedItems([])
    if (moved > 0 && failed === 0) {
      showToast(isZh ? `已移动 ${moved} 项到「${dstLabel}」` : `Moved ${moved} items to "${dstLabel}"`)
    } else if (moved > 0 && failed > 0) {
      showToast(
        isZh
          ? `已移动 ${moved} 项到「${dstLabel}」，另有 ${failed} 项因同名或权限跳过`
          : `Moved ${moved}, skipped ${failed}`,
      )
    } else {
      showToast(isZh ? '移动失败：目标目录已存在同名项或无法移动' : 'Move failed')
    }
  }

  const performBatchCopy = async (items: SelectedCanvasItem[], mode: 'name' | 'fullPath') => {
    if (!onCopyItemText || items.length === 0) return
    const results: string[] = []
    for (const it of items) {
      try {
        results.push(await onCopyItemText(project.id, it.folderId, it.relPath, mode))
      } catch {
        if (mode === 'name') results.push(it.name)
      }
    }
    if (results.length > 0) {
      void navigator.clipboard?.writeText(results.join('\n'))
      showToast(
        mode === 'name'
          ? (isZh ? `已复制 ${results.length} 项名称` : `Copied ${results.length} names`)
          : (isZh ? `已复制 ${results.length} 项路径` : `Copied ${results.length} paths`),
      )
    }
  }

  const performBatchPatchMeta = (keys: string[], patch: Partial<HubCanvasNodeMeta>) => {
    const nextStyles = { ...canvasMeta.nodeStyles }
    for (const k of keys) {
      nextStyles[k] = { ...getNodeMeta(canvasMeta, k), ...patch }
    }
    void persistCanvasMeta({ ...canvasMeta, nodeStyles: nextStyles })
    showToast(isZh ? `已批量更新 ${keys.length} 项` : `Updated ${keys.length} items`)
  }

  const performBatchAddToTopic = (topicId: string, keys: string[]) => {
    const nextTopics = canvasMeta.topics.map(t => {
      if (t.id !== topicId) return t
      const merged = Array.from(new Set([...t.itemKeys, ...keys]))
      return { ...t, itemKeys: merged }
    })
    void persistCanvasMeta({ ...canvasMeta, topics: nextTopics })
    showToast(isZh ? `已将 ${keys.length} 项加入主题` : `Added ${keys.length} items to topic`)
  }

  const performBatchAddToInbox = (items: SelectedCanvasItem[]) => {
    for (const it of items) {
      void handleAddInboxItem(it.name, isZh ? '批量加入收集箱，原文件不动' : 'Added to inbox', 'note')
    }
    showToast(isZh ? `已将 ${items.length} 项加入收集箱` : `Added ${items.length} items to Inbox`)
  }

  const startDragItems = (e: React.DragEvent, item: SelectedCanvasItem) => {
    if (readOnly || item.relPath.length === 0) {
      e.preventDefault()
      return
    }
    const batch =
      selectedItems.length > 1 && selectedKeySet.has(item.key)
        ? selectedItems.filter(i => i.relPath.length > 0)
        : [item]
    setDraggingItems(batch)
    e.dataTransfer.effectAllowed = 'move'
    e.dataTransfer.setData('application/x-folderweave-items', JSON.stringify(batch))
    e.dataTransfer.setData('text/plain', batch.map(i => i.name).join('\n'))
  }

  const handleFolderDragOver = (e: React.DragEvent, targetKey: string) => {
    if (readOnly || draggingItems.length === 0) return
    const valid = draggingItems.some(
      it =>
        it.relPath.length > 0 &&
        it.key !== targetKey &&
        !targetKey.startsWith(`${it.key}/`) &&
        nodeKey(it.folderId, it.relPath.slice(0, -1)) !== targetKey,
    )
    if (!valid) return
    e.preventDefault()
    e.stopPropagation()
    e.dataTransfer.dropEffect = 'move'
    if (dropTargetKey !== targetKey) setDropTargetKey(targetKey)
  }

  const handleFolderDrop = (
    e: React.DragEvent,
    dstFolderId: string,
    dstRelPath: string[],
    dstLabel: string,
  ) => {
    e.preventDefault()
    e.stopPropagation()
    setDropTargetKey(null)
    let items = draggingItems
    if (items.length === 0) {
      try {
        const raw = e.dataTransfer.getData('application/x-folderweave-items')
        if (raw) items = JSON.parse(raw) as SelectedCanvasItem[]
      } catch {
        // ignore
      }
    }
    setDraggingItems([])
    if (items.length > 0) {
      void performBatchMove(items, dstFolderId, dstRelPath, dstLabel)
    }
  }

  const openItemContextMenu = (
    e: React.MouseEvent,
    item: SelectedCanvasItem,
    entry?: HubDirEntry,
  ) => {
    e.preventDefault()
    e.stopPropagation()
    if (selectedItems.length > 1 && selectedKeySet.has(item.key)) {
      setCtxMenu({
        x: e.clientX,
        y: e.clientY,
        items: buildBatchContextMenu(selectedItems, {
          ...ctxHandlers,
          onBatchMove: (items, df, dr, dl) => void performBatchMove(items, df, dr, dl),
          onBatchCopy: (items, mode) => void performBatchCopy(items, mode),
          onBatchPatchMeta: performBatchPatchMeta,
          onBatchAddToTopic: performBatchAddToTopic,
          onBatchAddToInbox: performBatchAddToInbox,
        }),
      })
      return
    }
    setCtxMenu({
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
    const onMove = (e: PointerEvent) => {
      const dx = Math.round((e.clientX - draggingCard.startX) / zoom)
      const dy = Math.round((e.clientY - draggingCard.startY) / zoom)
      const nextX = Math.max(16, draggingCard.origX + dx)
      const nextY = Math.max(16, draggingCard.origY + dy)
      setCanvasMeta(prev => ({
        ...prev,
        freeCards: prev.freeCards.map(c => (c.id === draggingCard.id ? { ...c, x: nextX, y: nextY } : c)),
      }))
    }
    const onUp = () => {
      setDraggingCard(null)
      setCanvasMeta(latest => {
        if (onSaveCanvasMeta && !readOnly) {
          void onSaveCanvasMeta(project.id, latest)
        }
        return latest
      })
    }
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onUp)
    return () => {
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

  const persistCanvasMeta = async (next: HubProjectCanvasMeta) => {
    setCanvasMeta(next)
    if (onSaveCanvasMeta && !readOnly) {
      await onSaveCanvasMeta(project.id, next)
    }
  }

  const patchNodeMeta = (key: string, patch: Partial<HubCanvasNodeMeta>) => {
    const prev = getNodeMeta(canvasMeta, key)
    const nextMeta: HubProjectCanvasMeta = {
      ...canvasMeta,
      nodeStyles: {
        ...canvasMeta.nodeStyles,
        [key]: { ...prev, ...patch },
      },
    }
    void persistCanvasMeta(nextMeta)
  }

  const moveTargets = useMemo(() => {
    const targets: Array<{ folderId: string; relPath: string[]; label: string; key: string }> = []
    for (const f of project.folders) {
      if (f.status !== 'available') continue
      const rk = nodeKey(f.id, [])
      targets.push({ folderId: f.id, relPath: [], label: f.name, key: rk })
      const rootData = dirEntriesMap[rk]
      if (rootData) {
        for (const e of rootData.entries) {
          if (e.kind === 'folder') {
            targets.push({
              folderId: f.id,
              relPath: e.relPath,
              label: `${f.name} / ${e.name}`,
              key: nodeKey(f.id, e.relPath),
            })
          }
        }
      }
    }
    return targets
  }, [project.folders, dirEntriesMap])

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

  const activeKnowledgePages = useMemo(
    () => state.knowledgePages.filter(p => !p.trashedAt),
    [state.knowledgePages],
  )

  const expandAllUnderFolder = (folderId: string, relPath: string[]) => {
    const rootK = nodeKey(folderId, relPath)
    setExpandedNodes(prev => {
      const next = { ...prev, [rootK]: true }
      const data = dirEntriesMap[rootK]
      if (data) {
        for (const entry of data.entries) {
          if (entry.kind === 'folder') {
            const ck = nodeKey(folderId, entry.relPath)
            next[ck] = true
            if (!dirEntriesMap[ck]) void loadDirNode(folderId, entry.relPath, showHiddenFiles)
          }
        }
      }
      return next
    })
    if (!dirEntriesMap[rootK]) void loadDirNode(folderId, relPath, showHiddenFiles)
  }

  const completeLinkTo = (targetKey: string, targetLabel: string) => {
    if (!linkingFrom) return false
    if (linkingFrom.key === targetKey) {
      setLinkingFrom(null)
      return true
    }
    const exists = canvasMeta.links.some(
      l =>
        (l.fromKey === linkingFrom.key && l.toKey === targetKey) ||
        (l.fromKey === targetKey && l.toKey === linkingFrom.key),
    )
    if (!exists) {
      const next: HubProjectCanvasMeta = {
        ...canvasMeta,
        links: [
          ...canvasMeta.links,
          {
            id: makeLocalId('link'),
            fromKey: linkingFrom.key,
            toKey: targetKey,
            label: `${linkingFrom.label} ↔ ${targetLabel}`,
          },
        ],
      }
      void persistCanvasMeta(next)
      showToast(isZh ? `已连线：${linkingFrom.label} ↔ ${targetLabel}` : `Linked ${linkingFrom.label} ↔ ${targetLabel}`)
    }
    setLinkingFrom(null)
    return true
  }

  const createFreeCard = (card: Omit<HubCanvasFreeCard, 'id' | 'createdAt'>) => {
    const nextCard: HubCanvasFreeCard = {
      ...card,
      id: makeLocalId('card'),
      createdAt: Date.now(),
    }
    void persistCanvasMeta({
      ...canvasMeta,
      freeCards: [...canvasMeta.freeCards, nextCard],
    })
  }

  const removeFreeCard = (cardId: string) => {
    void persistCanvasMeta({
      ...canvasMeta,
      freeCards: canvasMeta.freeCards.filter(c => c.id !== cardId),
    })
  }

  const updateFreeCard = (cardId: string, patch: Partial<HubCanvasFreeCard>) => {
    void persistCanvasMeta({
      ...canvasMeta,
      freeCards: canvasMeta.freeCards.map(c => (c.id === cardId ? { ...c, ...patch } : c)),
    })
  }

  const ctxHandlers: CanvasContextActionHandlers = {
    isZh,
    readOnly,
    onlyTodos: onlyTodosMode,
    meta: canvasMeta,
    projectFolders: project.folders,
    moveTargets,
    onToggleOnlyTodos: () => setOnlyTodosMode(v => !v),
    onCreateStickyNote: (x, y) => {
      createFreeCard({
        kind: 'note',
        title: isZh ? '画布便笺' : 'Sticky Note',
        content: '',
        color: '#f59e0b',
        x,
        y,
      })
      showToast(isZh ? '已在画布添加便笺' : 'Added sticky note')
    },
    onOpenModal: setActionModal,
    onFocusFolder: (fid, rel, name) => {
      if (viewMode === 'canvas') {
        focusOutlineFolder(fid, rel, name)
      } else {
        setThumbFolderId(fid)
        setThumbPath(rel)
      }
    },
    onExpandAllFolder: expandAllUnderFolder,
    onPreviewFolder: (fid, rel, name) => selectFolderTarget(fid, rel, name, true),
    onOpenFile: (fid, rel) => {
      if (onRevealFolderItem) void onRevealFolderItem(project.id, fid, rel, 'open')
    },
    onPreviewFile: (fid, entry) => selectFileAndPreview(fid, entry),
    onRevealFinder: (fid, rel) => {
      if (onRevealFolderItem) void onRevealFolderItem(project.id, fid, rel, 'reveal')
    },
    onProtectedRename: fid => void onOpenFolderBrowser(project.id, fid),
    onPatchNodeMeta: (key, patch) => {
      patchNodeMeta(key, patch)
      if (patch.hidden !== undefined) {
        showToast(patch.hidden ? (isZh ? '已隐藏（点击顶栏「隐藏文件」可重新显示）' : 'Hidden') : (isZh ? '已取消隐藏' : 'Unhidden'))
      }
    },
    onStartLinkFrom: (key, label) => {
      setLinkingFrom({ key, label })
      showToast(isZh ? `请点击画布中的目标节点以完成与「${label}」的连线` : `Click another node to link with ${label}`)
    },
    onPullFolderCard: (fid, rel, name) => {
      createFreeCard({
        kind: 'pulled',
        title: name,
        content: rel.join(' / '),
        color: '#3b82f6',
        refFolderId: fid,
        refRelPath: rel,
        x: 40 + (canvasMeta.freeCards.length % 4) * 28,
        y: 260 + (canvasMeta.freeCards.length % 3) * 24,
      })
      showToast(isZh ? `已拉出「${name}」为独立卡片` : `Pulled "${name}" as card`)
    },
    onMoveItem: (srcFid, srcRel, dstFid, dstRel, dstLabel) => {
      if (!onMoveItem) return
      void onMoveItem(project.id, srcFid, srcRel, dstFid, dstRel)
        .then(() => {
          void loadDirNode(srcFid, srcRel.slice(0, -1), showHiddenFiles)
          void loadDirNode(dstFid, dstRel, showHiddenFiles)
          showToast(isZh ? `已移动到「${dstLabel}」` : `Moved to "${dstLabel}"`)
        })
        .catch(() => {
          showToast(isZh ? '移动失败：目标可能已存在同名项或无写入权限' : 'Move failed')
        })
    },
    onAddToTopic: (topicId, itemKey) => {
      const nextTopics = canvasMeta.topics.map(t => {
        if (t.id !== topicId) return t
        const exists = t.itemKeys.includes(itemKey)
        return {
          ...t,
          itemKeys: exists ? t.itemKeys.filter(k => k !== itemKey) : [...t.itemKeys, itemKey],
        }
      })
      void persistCanvasMeta({ ...canvasMeta, topics: nextTopics })
      showToast(isZh ? '已更新主题归类' : 'Updated topic')
    },
    onAddToInbox: (title, note) => {
      void handleAddInboxItem(title, note, 'note')
      showToast(isZh ? `已加入收集箱：${title}` : `Added to Inbox`)
    },
    onCopyText: (fid, rel, mode) => {
      if (!onCopyItemText) return
      void onCopyItemText(project.id, fid, rel, mode).then(val => {
        void navigator.clipboard?.writeText(val)
        showToast(mode === 'name' ? (isZh ? `已复制名称：${val}` : 'Copied name') : (isZh ? '已复制路径到剪贴板' : 'Copied path'))
      })
    },
    onOpenDelivery: () => onOpenLegacySuite?.('delivery'),
    onOpenVersions: fid => void onOpenFolderBrowser(project.id, fid),
    onHideExt: ext => {
      const exists = canvasMeta.hiddenExts.includes(ext)
      const nextExts = exists
        ? canvasMeta.hiddenExts.filter(e => e !== ext)
        : [...canvasMeta.hiddenExts, ext]
      void persistCanvasMeta({ ...canvasMeta, hiddenExts: nextExts })
      showToast(exists ? (isZh ? `已恢复显示 .${ext} 文件` : `Unhid .${ext}`) : (isZh ? `已隐藏所有 .${ext} 文件` : `Hid all .${ext}`))
    },
  }

  // Global keyboard shortcuts for Canvas Context Menu actions (Shift+T, Escape, F2, E, L, T, Cmd+Backspace)
  useEffect(() => {
    if (viewMode === 'detail') return
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null
      if (target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName)) return
      if (e.key === 'Escape') {
        if (selectedItems.length > 0) {
          setSelectedItems([])
          return
        }
        if (linkingFrom) {
          setLinkingFrom(null)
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
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'c' && selectedItems.length > 1) {
        e.preventDefault()
        void performBatchCopy(selectedItems, 'name')
        return
      }
      if ((e.metaKey || e.ctrlKey) && e.key === 'Backspace' && !readOnly && selectedItems.length > 1) {
        const movable = selectedItems.filter(i => i.relPath.length > 0)
        if (movable.length > 0) {
          e.preventDefault()
          setActionModal({
            kind: 'confirmTrash',
            items: movable.map(m => ({
              folderId: m.folderId,
              relPath: m.relPath,
              name: m.name,
              isFolder: m.kind === 'folder',
            })),
          })
          return
        }
      }
      if (!previewTarget) return
      const fid = previewTarget.folderId
      const rel = previewTarget.kind === 'file' ? previewTarget.entry.relPath : previewTarget.relPath
      const name = previewTarget.kind === 'file' ? previewTarget.entry.name : previewTarget.name
      const key = nodeKey(fid, rel)
      if (e.key === 'F2') {
        e.preventDefault()
        void onOpenFolderBrowser(project.id, fid)
      } else if (!e.metaKey && !e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 'e' && !readOnly) {
        e.preventDefault()
        setActionModal({ kind: 'editNote', nodeKey: key, name, initialNote: getNodeMeta(canvasMeta, key).note })
      } else if (!e.metaKey && !e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 'l' && !readOnly) {
        e.preventDefault()
        setLinkingFrom({ key, label: name })
      } else if (!e.metaKey && !e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 't' && !readOnly) {
        e.preventDefault()
        setActionModal({ kind: 'addTodo', refName: name })
      } else if ((e.metaKey || e.ctrlKey) && e.key === 'Backspace' && !readOnly && rel.length > 0) {
        e.preventDefault()
        setActionModal({
          kind: 'confirmTrash',
          items: [{ folderId: fid, relPath: rel, name, isFolder: previewTarget.kind === 'folder' }],
        })
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewMode, previewTarget, linkingFrom, onlyTodosMode, readOnly, canvasMeta, selectedItems])

  const loadDirNode = async (folderId: string, relPath: string[], hidden = showHiddenFiles) => {
    if (!onLoadFolderEntries) return
    const key = nodeKey(folderId, relPath)
    setLoadingNodes(prev => ({ ...prev, [key]: true }))
    try {
      const reply = await onLoadFolderEntries(project.id, folderId, relPath, hidden)
      setDirEntriesMap(prev => ({ ...prev, [key]: reply }))
    } catch {
      // Offline or unreadable folder is already reflected in folder status badge.
    } finally {
      setLoadingNodes(prev => {
        const next = { ...prev }
        delete next[key]
        return next
      })
    }
  }

  // Automatically expand and load all online bound folders right on the Project Canvas!
  const folderSignature = project.folders.map(f => `${f.id}:${f.status}`).join(',')
  useEffect(() => {
    setSelectedFile(null)
    if (!onLoadFolderEntries) return
    const initialExpanded: Record<string, boolean> = {}
    for (const f of project.folders) {
      if (f.status === 'available') {
        const k = nodeKey(f.id, [])
        initialExpanded[k] = true
        void loadDirNode(f.id, [], showHiddenFiles)
      }
    }
    setExpandedNodes(initialExpanded)
    setOutlineExpanded(initialExpanded)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [project.id, folderSignature, showHiddenFiles])

  const toggleDirNode = (folderId: string, relPath: string[]) => {
    const key = nodeKey(folderId, relPath)
    const nextOpen = !expandedNodes[key]
    setExpandedNodes(prev => ({ ...prev, [key]: nextOpen }))
    if (nextOpen && !dirEntriesMap[key]) {
      void loadDirNode(folderId, relPath)
    }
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

  const activeThumbFolder = useMemo(() => {
    if (thumbFolderId) {
      const found = project.folders.find(f => f.id === thumbFolderId)
      if (found) return found
    }
    return project.folders.find(f => f.status === 'available') ?? project.folders[0] ?? null
  }, [project.folders, thumbFolderId])

  useEffect(() => {
    if ((viewMode !== 'thumbnails' && viewMode !== 'list') || !activeThumbFolder || activeThumbFolder.status !== 'available') return
    const key = nodeKey(activeThumbFolder.id, thumbPath)
    if (!dirEntriesMap[key]) {
      void loadDirNode(activeThumbFolder.id, thumbPath, showHiddenFiles)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewMode, activeThumbFolder?.id, thumbPath.join('/'), showHiddenFiles])

  useEffect(() => {
    if (viewMode !== 'thumbnails' && viewMode !== 'list') return
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null
      if (target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName)) return
      if (e.key === 'Backspace' && thumbPath.length > 0) {
        e.preventDefault()
        setThumbPath(prev => prev.slice(0, -1))
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [viewMode, thumbPath.length])

  // Reset preview & selection when switching projects
  useEffect(() => {
    setSelectedFile(null)
    setPreviewTarget(null)
    setPreviewMode('closed')
    setPreviewData(null)
    setFolderSummaryData(null)
    setPreviewError(null)
    previewCacheRef.current.clear()
    setThumbImages({})
  }, [project.id])

  const loadFilePreview = (folderId: string, entry: HubDirEntry) => {
    if (!onLoadFilePreview || entry.kind !== 'file') return
    const key = nodeKey(folderId, entry.relPath)
    const cached = previewCacheRef.current.get(key)
    if (cached) {
      setFolderSummaryData(null)
      setPreviewData(cached)
      setPreviewError(null)
      setPreviewLoading(false)
      return
    }
    const seq = ++previewReqSeq.current
    setPreviewLoading(true)
    setPreviewError(null)
    setPreviewData(null)
    setFolderSummaryData(null)
    void onLoadFilePreview(project.id, folderId, entry.relPath)
      .then(reply => {
        if (seq !== previewReqSeq.current) return
        previewCacheRef.current.set(key, reply)
        if (previewCacheRef.current.size > 20) {
          const oldest = previewCacheRef.current.keys().next().value
          if (oldest) previewCacheRef.current.delete(oldest)
        }
        setPreviewData(reply)
        setPreviewLoading(false)
      })
      .catch(() => {
        if (seq !== previewReqSeq.current) return
        setPreviewError(isZh ? '无法读取该文件预览，请检查文件是否仍存在或直接点击「打开」。' : 'Unable to load file preview.')
        setPreviewLoading(false)
      })
  }

  const loadFolderSummary = (folderId: string, relPath: string[]) => {
    if (!onLoadFolderSummary) return
    const seq = ++previewReqSeq.current
    setPreviewLoading(true)
    setPreviewError(null)
    setPreviewData(null)
    setFolderSummaryData(null)
    void onLoadFolderSummary(project.id, folderId, relPath, showHiddenFiles)
      .then(reply => {
        if (seq !== previewReqSeq.current) return
        setFolderSummaryData(reply)
        setPreviewLoading(false)
      })
      .catch(() => {
        if (seq !== previewReqSeq.current) return
        setPreviewError(isZh ? '无法读取该文件夹内容，请检查目录是否在线。' : 'Unable to load folder preview.')
        setPreviewLoading(false)
      })
  }

  const selectFolderTarget = (folderId: string, relPath: string[], name: string, openDrawer = false) => {
    const key = nodeKey(folderId, relPath)
    setFocusedCard(relPath.length === 0 ? `folder:${folderId}` : `node:${key}`)
    setPreviewTarget({ kind: 'folder', folderId, relPath, name })
    if (openDrawer) {
      setPreviewMode(prev => (prev === 'closed' || prev === 'minimized' ? 'open' : prev))
      loadFolderSummary(folderId, relPath)
    } else if (previewMode === 'open' || previewMode === 'wide') {
      loadFolderSummary(folderId, relPath)
    }
  }

  const selectFileAndPreview = (folderId: string, entry: HubDirEntry) => {
    setSelectedFile({ folderId, entry })
    if (entry.kind === 'file') {
      setFocusedCard(`node:${nodeKey(folderId, entry.relPath)}`)
      setPreviewTarget({ kind: 'file', folderId, entry })
      setPreviewMode(prev => (prev === 'closed' ? 'open' : prev))
      loadFilePreview(folderId, entry)
    } else {
      selectFolderTarget(folderId, entry.relPath, entry.name, false)
    }
  }

  // Smoothly pan infinite canvas so target node sits comfortably centered in the stage
  const panCanvasToNode = (canvasKey: string) => {
    const attempt = (retriesLeft: number) => {
      requestAnimationFrame(() => {
        const stage = stageRef.current
        if (!stage) return
        const el = stage.querySelector<HTMLElement>(`[data-canvas-node-key="${CSS.escape(canvasKey)}"]`)
        if (!el) {
          if (retriesLeft > 0) setTimeout(() => attempt(retriesLeft - 1), 60)
          return
        }
        const stageRect = stage.getBoundingClientRect()
        const elRect = el.getBoundingClientRect()
        const leftGuard = outlineOpen ? 236 : 24
        const visibleCenterX = stageRect.left + leftGuard + (stageRect.width - leftGuard) / 2
        const visibleCenterY = stageRect.top + stageRect.height / 2
        const dx = visibleCenterX - (elRect.left + elRect.width / 2)
        const dy = visibleCenterY - (elRect.top + elRect.height / 2)
        setPan(prev => ({
          x: Math.round(prev.x + dx),
          y: Math.round(prev.y + dy),
        }))
      })
    }
    attempt(4)
  }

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
      const k = nodeKey(folderId, anc)
      if (!dirEntriesMap[k]) {
        void loadDirNode(folderId, anc, showHiddenFiles)
      }
    }
    const targetCanvasKey = relPath.length === 0 ? `folder:${folderId}` : `node:${nodeKey(folderId, relPath)}`
    selectFolderTarget(folderId, relPath, name, false)
    panCanvasToNode(targetCanvasKey)
  }

  const toggleOutlineFolder = (folderId: string, relPath: string[]) => {
    const key = nodeKey(folderId, relPath)
    const nextOpen = !outlineExpanded[key]
    setOutlineExpanded(prev => ({ ...prev, [key]: nextOpen }))
    if (nextOpen && !dirEntriesMap[key]) {
      void loadDirNode(folderId, relPath, showHiddenFiles)
    }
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
                onDragLeave={() => { if (dropTargetKey === subKey) setDropTargetKey(null) }}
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

  // Space key quick toggle preview drawer (macOS Quick Look / Anxu feel)
  useEffect(() => {
    if (viewMode === 'detail') return
    const onSpace = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null
      if (target && ['INPUT', 'TEXTAREA', 'SELECT', 'BUTTON'].includes(target.tagName)) return
      if (e.key === ' ' && previewTarget) {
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
  }, [viewMode, previewTarget])

  // Lazy load real image thumbnails for BOTH 缩略图 view AND Folder Preview drawer!
  const activeThumbKey = activeThumbFolder ? nodeKey(activeThumbFolder.id, thumbPath) : ''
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
        try {
          const reply = await onLoadFilePreview(project.id, next.folderId, next.entry.relPath)
          const src = reply.streamUrl ?? reply.dataUrl
          if (!cancelled && reply.kind === 'image' && src) {
            setThumbImages(prev => (prev[k] ? prev : { ...prev, [k]: src }))
          }
        } catch {
          // fallback to FileTypeIcon
        }
      }
    })
    void Promise.all(workers)
    return () => { cancelled = true }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [viewMode, activeThumbFolder?.id, activeThumbKey, activeThumbEntries, previewMode, folderSummaryData])

  const renderTreeChildren = (folderId: string, relPath: string[], depth = 0) => {
    const key = nodeKey(folderId, relPath)
    const loading = !!loadingNodes[key]
    const data = dirEntriesMap[key]
    if (loading && !data) {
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
    )
    const activeTopic = activeTopicId ? canvasMeta.topics.find(t => t.id === activeTopicId) : null
    const visibleEntries = sortedEntries.slice(0, 28)
    const hiddenMore = sortedEntries.length - visibleEntries.length
    return (
      <div
        className={`hub-pcanvas-tree-children ${
          visibleEntries.length === 1 && hiddenMore <= 0 ? 'hub-pcanvas-tree-children--single' : ''
        }`}
      >
        {visibleEntries.map((entry, idx) => {
          const childKey = nodeKey(folderId, entry.relPath)
          const isFolder = entry.kind === 'folder'
          const isOpen = isFolder && !!expandedNodes[childKey]
          const nodeMeta = getNodeMeta(canvasMeta, childKey)
          const colorHex = getNodeColorHex(nodeMeta.color)
          const isTopicHit = activeTopic ? activeTopic.itemKeys.includes(childKey) : false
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
            <div key={childKey} className="hub-pcanvas-tree-row">
              <div className="hub-pcanvas-pill-wrap" data-canvas-node-key={`node:${childKey}`}>
                <button
                  type="button"
                  draggable={!readOnly && entry.relPath.length > 0}
                  className={`hub-pcanvas-node-pill ${isFolder ? 'hub-pcanvas-node-pill--folder' : ''} ${
                    isSelected ? 'hub-pcanvas-node-pill--selected' : ''
                  } ${isMultiSelected ? 'hub-multi-selected' : ''} ${
                    isDropHere ? 'hub-drop-target-active' : ''
                  } ${nodeMeta.hidden ? 'hub-pcanvas-node-pill--dimmed' : ''}`}
                  style={
                    colorHex
                      ? {
                          borderColor: colorHex,
                          background: `color-mix(in srgb, ${colorHex}, var(--surface) 88%)`,
                        }
                      : undefined
                  }
                  title={nodeMeta.note ? `${entry.name}\n备注：${nodeMeta.note}` : entry.name}
                  onDragStart={e => startDragItems(e, itemObj)}
                  onDragEnd={() => { setDraggingItems([]); setDropTargetKey(null) }}
                  onDragOver={e => { if (isFolder) handleFolderDragOver(e, childKey) }}
                  onDragLeave={() => { if (isFolder && dropTargetKey === childKey) setDropTargetKey(null) }}
                  onDrop={e => { if (isFolder) handleFolderDrop(e, folderId, entry.relPath, entry.name) }}
                  onClick={e => {
                    if (linkingFrom && completeLinkTo(childKey, entry.name)) return
                    if (toggleMultiSelect(itemObj, e)) return
                    if (isFolder) {
                      toggleDirNode(folderId, entry.relPath)
                      selectFolderTarget(folderId, entry.relPath, entry.name, false)
                    } else {
                      selectFileAndPreview(folderId, entry)
                    }
                  }}
                  onDoubleClick={() => {
                    if (isFolder) {
                      selectFolderTarget(folderId, entry.relPath, entry.name, true)
                    } else if (onRevealFolderItem) {
                      void onRevealFolderItem(project.id, folderId, entry.relPath, 'open')
                    }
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
                  {sortMode === 'sequence' && (
                    <span className="hub-pcanvas-seq-num">{String(idx + 1).padStart(2, '0')}</span>
                  )}
                  {nodeMeta.pinned && <Pin size={11} style={{ color: '#f59e0b', flexShrink: 0 }} />}
                  {renderEntryIcon(entry)}
                  <span className="hub-pcanvas-node-name">{entry.name}</span>
                  {nodeMeta.versionStatus && (
                    <span className={`hub-node-ver-badge hub-node-ver-badge--${nodeMeta.versionStatus}`}>
                      {nodeMeta.versionStatus === 'final'
                        ? (isZh ? '定稿' : 'Final')
                        : nodeMeta.versionStatus === 'review'
                          ? (isZh ? '送审' : 'Review')
                          : (isZh ? '草稿' : 'Draft')}
                    </span>
                  )}
                  {nodeMeta.note && (
                    <StickyNote size={11} style={{ color: 'var(--accent)', flexShrink: 0 }} />
                  )}
                  {isFolder && entry.childCount !== null ? (
                    <span className="hub-pcanvas-node-meta">{entry.childCount}</span>
                  ) : !isFolder && entry.sizeBytes !== null ? (
                    <span className="hub-pcanvas-node-meta">{formatBytes(entry.sizeBytes)}</span>
                  ) : null}
                </button>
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
              {isFolder && isOpen && depth < 5 && renderTreeChildren(folderId, entry.relPath, depth + 1)}
            </div>
          )
        })}
        {hiddenMore > 0 && (
          <div className="hub-pcanvas-tree-row">
            <button
              type="button"
              className="hub-pcanvas-node-pill"
              style={{ color: 'var(--accent)' }}
              onClick={() => void onOpenFolderBrowser(project.id, folderId)}
            >
              <span>{isZh ? `还有 ${hiddenMore} 项，打开完整目录查看…` : `${hiddenMore} more items…`}</span>
            </button>
          </div>
        )}
      </div>
    )
  }

  // Editable project metadata drafts synced with current project
  const [nameDraft, setNameDraft] = useState(project.name)
  const [notesDraft, setNotesDraft] = useState(project.notes)
  const [departmentDraft, setDepartmentDraft] = useState(project.department)
  const [codeDraft, setCodeDraft] = useState(project.code)
  const [confirmDelete, setConfirmDelete] = useState(false)

  // Scoped todo inline form
  const [newTodoTitle, setNewTodoTitle] = useState('')
  const [newTodoDue, setNewTodoDue] = useState('')
  const [addingTodo, setAddingTodo] = useState(false)
  const [showCompletedTodos, setShowCompletedTodos] = useState(false)

  // Local members inline form (NO global contacts)
  const [memberName, setMemberName] = useState('')
  const [memberRole, setMemberRole] = useState<HubMemberRole>('participant')
  const [memberNote, setMemberNote] = useState('')
  const [showMemberForm, setShowMemberForm] = useState(false)

  // Inbox inline form & drag state
  const [inboxTitle, setInboxTitle] = useState('')
  const [inboxNote, setInboxNote] = useState('')
  const [inboxDragOver, setInboxDragOver] = useState(false)

  useEffect(() => {
    setNameDraft(project.name)
    setNotesDraft(project.notes)
    setDepartmentDraft(project.department)
    setCodeDraft(project.code)
    setConfirmDelete(false)
    setPan({ x: 0, y: 0 })
    setZoom(project.folders.length > 0 ? 0.85 : 1)
    setFocusedCard(null)
  }, [project.id, project.name, project.notes, project.department, project.code, project.folders.length])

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

  const commitTextField = async (
    field: 'name' | 'notes' | 'department' | 'code',
    nextVal: string,
    prevVal: string,
  ) => {
    if (readOnly) return
    const trimmed = field === 'notes' ? nextVal : nextVal.trim()
    if (field === 'name' && !trimmed) {
      setNameDraft(project.name)
      return
    }
    if (trimmed === prevVal) return
    await onUpdateProject(project.id, { [field]: trimmed })
  }

  const handleAddTodo = async () => {
    const trimmed = newTodoTitle.trim()
    if (!trimmed || readOnly || addingTodo) return
    setAddingTodo(true)
    try {
      await onUpsertTodo({
        title: trimmed,
        projectId: project.id,
        dueDate: newTodoDue || null,
      })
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
    await onUpdateProject(project.id, {
      members: [...project.members, nextMember],
    })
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

  const handleAddInboxItem = async (
    titleRaw: string,
    noteRaw: string,
    sourceKind: 'note' | 'drop' = 'note',
  ) => {
    const trimmed = titleRaw.trim()
    if (!trimmed || readOnly) return
    const nextItem: HubInboxItem = {
      id: makeLocalId('inbox'),
      title: trimmed,
      sourceKind,
      addedAt: Date.now(),
      note: noteRaw.trim(),
    }
    await onUpdateProject(project.id, {
      inboxItems: [nextItem, ...project.inboxItems],
    })
  }

  const handleRemoveInboxItem = async (itemId: string) => {
    if (readOnly) return
    await onUpdateProject(project.id, {
      inboxItems: project.inboxItems.filter(item => item.id !== itemId),
    })
  }

  const roleLabel = (role: HubMemberRole) => {
    if (role === 'owner') return isZh ? '负责人' : 'Owner'
    if (role === 'participant') return isZh ? '参与人' : 'Participant'
    return isZh ? '联系人' : 'Contact'
  }

  const focusNode = (card: string) => {
    if ((card === 'todos' || card === 'info' || card === 'members') && !showLeftCards) {
      setShowLeftCards(true)
    }
    setFocusedCard(card)
    if (card === 'todos' || card === 'info' || card === 'members') {
      setPan({ x: 80, y: 0 })
    } else {
      setPan({ x: -80, y: 0 })
    }
  }

  const handleStagePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return
    const target = e.target as HTMLElement
    if (
      target.closest(
        'button, input, textarea, select, a, .hub-pcanvas-card, .hub-pcanvas-center, .hub-pcanvas-folder-root, .hub-pcanvas-node-pill, .hub-pcanvas-outline, .hub-pcanvas-zoombar, .hub-preview-minimized-pill',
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
      const scrollable = target?.closest('.hub-pcanvas-card-body, .hub-pcanvas-outline, .hub-pcanvas-file-bar') as HTMLElement | null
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
        const nextZoom = Math.max(0.45, Math.min(1.6, liveZoomRef.current * factor))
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
        setZoom(Number(liveZoomRef.current.toFixed(2)))
      }, 140)
    }

    stage.addEventListener('wheel', onWheel, { passive: false })
    return () => {
      stage.removeEventListener('wheel', onWheel)
    }
  }, [viewMode])

  const handleInboxDrop = (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault()
    setInboxDragOver(false)
    if (readOnly) return
    if (draggingItems.length > 0) {
      performBatchAddToInbox(draggingItems)
      setDraggingItems([])
      return
    }
    try {
      const raw = e.dataTransfer.getData('application/x-folderweave-items')
      if (raw) {
        const parsed = JSON.parse(raw) as SelectedCanvasItem[]
        if (parsed.length > 0) {
          performBatchAddToInbox(parsed)
          return
        }
      }
    } catch {
      // ignore
    }
    const files = Array.from(e.dataTransfer.files)
    if (files.length > 0) {
      for (const f of files) {
        void handleAddInboxItem(f.name, isZh ? '仅记下位置，原文件不动' : 'Reference only', 'drop')
      }
      return
    }
    const text = e.dataTransfer.getData('text/plain').trim()
    if (text) {
      void handleAddInboxItem(text.slice(0, 120), '', 'drop')
    }
  }

  return (
    <section className="hub-pcanvas-page" aria-label={project.name}>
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
          {project.code && <span className="hub-badge hub-num">{project.code}</span>}
        </div>

        <div className="hub-topbar-actions" style={{ gap: 8 }}>
          {/* 顶栏右侧：显示隐藏文件 + 导图/表单切换 + 套件入口 */}
          <button
            type="button"
            className={`hub-btn hub-btn--sm ${showHiddenFiles ? 'hub-btn--primary' : ''}`}
            title={isZh ? '显示已隐藏的文件' : 'Show hidden files'}
            onClick={() => setShowHiddenFiles(v => !v)}
          >
            {showHiddenFiles ? <Eye size={14} /> : <EyeOff size={14} />}
            <span>{isZh ? '隐藏文件' : 'Hidden'}</span>
          </button>
          <div className="hub-seg" role="group" aria-label={isZh ? '项目视图' : 'Project view'}>
            <button
              type="button"
              className={viewMode === 'canvas' ? 'hub-seg-active' : ''}
              aria-pressed={viewMode === 'canvas'}
              onClick={() => setViewMode('canvas')}
            >
              <GitFork size={14} />
              <span>{isZh ? '导图画布' : 'Canvas'}</span>
            </button>
            <button
              type="button"
              className={viewMode === 'thumbnails' ? 'hub-seg-active' : ''}
              aria-pressed={viewMode === 'thumbnails'}
              onClick={() => {
                setViewMode('thumbnails')
              }}
            >
              <LayoutGrid size={14} />
              <span>{isZh ? '缩略图' : 'Thumbnails'}</span>
            </button>
            <button
              type="button"
              className={viewMode === 'list' ? 'hub-seg-active' : ''}
              aria-pressed={viewMode === 'list'}
              onClick={() => {
                setViewMode('list')
              }}
            >
              <Table2 size={14} />
              <span>{isZh ? '详细列表' : 'List'}</span>
            </button>
            <button
              type="button"
              className={viewMode === 'detail' ? 'hub-seg-active' : ''}
              aria-pressed={viewMode === 'detail'}
              onClick={() => setViewMode('detail')}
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
                  if (defaultFolder) {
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
                onClick={() => onOpenLegacySuite('safety')}
              >
                <ShieldCheck size={14} />
                <span>{isZh ? '安全与快照' : 'Safety'}</span>
              </button>
              <button
                type="button"
                className="hub-btn hub-btn--sm"
                onClick={() => onOpenLegacySuite('delivery')}
              >
                <Lock size={14} />
                <span>{isZh ? '交付加密' : 'Delivery'}</span>
              </button>
            </>
          )}
        </div>
      </header>

      {viewMode !== 'detail' ? (
      <div className="hub-pcanvas-workspace">
      {viewMode === 'canvas' ? (
        /* ==================== 案序风格点阵交互画布（默认） ==================== */
        <div
          ref={stageRef}
          className={`hub-pcanvas-stage ${panning ? 'hub-pcanvas-stage--panning' : ''} ${
            onlyTodosMode ? 'hub-pcanvas-stage--only-todos' : ''
          }`}
          onPointerDown={handleStagePointerDown}
          onPointerMove={handleStagePointerMove}
          onPointerUp={handleStagePointerUp}
          onPointerCancel={handleStagePointerUp}
          onDoubleClick={e => {
            const target = e.target as HTMLElement
            if (
              readOnly ||
              target.closest(
                'button, input, textarea, select, a, .hub-pcanvas-card, .hub-pcanvas-center, .hub-pcanvas-folder-root, .hub-pcanvas-pill-wrap, .hub-pcanvas-outline, .hub-pcanvas-zoombar, .hub-free-card',
              )
            ) {
              return
            }
            const rect = e.currentTarget.getBoundingClientRect()
            const cx = Math.round((e.clientX - rect.left - livePanRef.current.x) / liveZoomRef.current)
            const cy = Math.round((e.clientY - rect.top - livePanRef.current.y) / liveZoomRef.current)
            ctxHandlers.onCreateStickyNote(cx, cy)
          }}
          onContextMenu={e => {
            const target = e.target as HTMLElement
            if (
              target.closest(
                '.hub-pcanvas-folder-root, .hub-pcanvas-pill-wrap, .hub-pcanvas-outline, .hub-free-card, input, textarea',
              )
            ) {
              return
            }
            e.preventDefault()
            const rect = e.currentTarget.getBoundingClientRect()
            const cx = Math.round((e.clientX - rect.left - livePanRef.current.x) / liveZoomRef.current)
            const cy = Math.round((e.clientY - rect.top - livePanRef.current.y) / liveZoomRef.current)
            setCtxMenu({
              x: e.clientX,
              y: e.clientY,
              items: buildCanvasBlankMenu(cx, cy, ctxHandlers),
            })
          }}
        >
          {/* 模式提示条：只看要做的 / 正在连线 / 快捷反馈 Toast */}
          {(onlyTodosMode || linkingFrom || canvasToast || activeTopicId) && (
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
              {linkingFrom && (
                <div className="hub-pcanvas-banner hub-pcanvas-banner--accent">
                  <Link2 size={14} />
                  <span>
                    {isZh
                      ? `正在从「${linkingFrom.label}」连线 — 点击任意另一个节点完成连线`
                      : `Linking from "${linkingFrom.label}" — click target node`}
                  </span>
                  <button type="button" onClick={() => setLinkingFrom(null)}>
                    {isZh ? '取消 (Esc)' : 'Cancel'}
                  </button>
                </div>
              )}
              {activeTopicId && (() => {
                const t = canvasMeta.topics.find(x => x.id === activeTopicId)
                if (!t) return null
                return (
                  <div className="hub-pcanvas-banner hub-pcanvas-banner--accent">
                    <Hash size={14} />
                    <span>{isZh ? `主题高亮：${t.name}（${t.itemKeys.length} 项）` : `Topic: ${t.name}`}</span>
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
                onClick={() => setOutlineOpen(v => !v)}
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
                      title={showLeftCards ? (isZh ? '隐藏左侧卡片' : 'Hide left cards') : (isZh ? '显示左侧卡片' : 'Show left cards')}
                      onClick={() => setShowLeftCards(v => !v)}
                    >
                      {showLeftCards ? <Eye size={13} /> : <EyeOff size={13} />}
                    </button>
                  </div>
                  <button
                    type="button"
                    className={`hub-pcanvas-outline-item ${focusedCard === 'todos' ? 'hub-pcanvas-outline-item--active' : ''}`}
                    onClick={() => focusNode('todos')}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                      <ListTodo size={14} style={{ color: '#f59e0b' }} />
                      {isZh ? '待办' : 'Todos'}
                    </span>
                    <span style={{ color: 'var(--muted)', fontSize: 11.5 }}>{openTodos.length}</span>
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
                  <button
                    type="button"
                    className={`hub-pcanvas-outline-item ${focusedCard === 'members' ? 'hub-pcanvas-outline-item--active' : ''}`}
                    onClick={() => focusNode('members')}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                      <Users size={14} style={{ color: '#10b981' }} />
                      {isZh ? '人员' : 'Members'}
                    </span>
                    <span style={{ color: 'var(--muted)', fontSize: 11.5 }}>{project.members.length}</span>
                  </button>
                </div>

                <div className="hub-pcanvas-outline-group">
                  <div className="hub-pcanvas-outline-label">
                    <span>{isZh ? '文件' : 'Files'}</span>
                  </div>
                  <button
                    type="button"
                    className={`hub-pcanvas-outline-item ${focusedCard === 'inbox' ? 'hub-pcanvas-outline-item--active' : ''}`}
                    onClick={() => focusNode('inbox')}
                  >
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}>
                      <Inbox size={14} style={{ color: '#38bdf8' }} />
                      {isZh ? '收集箱' : 'Inbox'}
                    </span>
                    {project.inboxItems.length > 0 && (
                      <span style={{ color: 'var(--muted)', fontSize: 11.5 }}>{project.inboxItems.length}</span>
                    )}
                  </button>
                  {canvasMeta.topics.map(topic => (
                    <div
                      key={topic.id}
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
                        <span className="hub-pcanvas-outline-count">{topic.itemKeys.length}</span>
                      </button>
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
                          onDragLeave={() => { if (dropTargetKey === rootKey) setDropTargetKey(null) }}
                          onDrop={e => handleFolderDrop(e, folder.id, [], folder.name)}
                        >
                          <button
                            type="button"
                            className="hub-pcanvas-outline-chevron"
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
                            onClick={() => focusOutlineFolder(folder.id, [], folder.name)}
                            onContextMenu={e => {
                              e.preventDefault()
                              e.stopPropagation()
                              setCtxMenu({
                                x: e.clientX,
                                y: e.clientY,
                                items: buildFolderContextMenu(folder.id, [], folder.name, ctxHandlers),
                              })
                            }}
                          >
                            <FileTypeIcon kind="folder" name={folder.name} size={14} />
                            <span className="hub-pcanvas-outline-tree-name">{folder.name}</span>
                            {rootData && (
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
            className={`hub-pcanvas-viewport ${outlineOpen ? 'hub-pcanvas-viewport--with-outline' : ''}`}
            style={{ transform: `translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})` }}
          >
            <div className="hub-pcanvas-graph">
              {/* 左侧三张必在卡片：待办、项目信息、人员 */}
              {showLeftCards && (
                <>
                  <div className="hub-pcanvas-left">
                    {/* 1. 待办卡 */}
                    <section
                      className={`hub-pcanvas-card hub-pcanvas-card--amber ${focusedCard === 'todos' ? 'hub-pcanvas-card--focused' : ''}`}
                      onPointerDown={() => setFocusedCard('todos')}
                      onFocusCapture={() => setFocusedCard('todos')}
                    >
                      <div className="hub-pcanvas-card-head">
                        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                          <ListTodo size={14} />
                          <span>{isZh ? '待办' : 'Todos'}</span>
                          <span style={{ opacity: 0.75 }}>{openTodos.length}</span>
                        </span>
                      </div>
                      <div className="hub-pcanvas-card-body">
                        {openTodos.length === 0 ? (
                          <div style={{ color: 'var(--muted)', fontSize: 12 }}>
                            {isZh ? '没有待办，在下方直接添加' : 'No todos yet'}
                          </div>
                        ) : (
                          <div style={{ display: 'flex', flexDirection: 'column', gap: 5, maxHeight: 132, overflowY: 'auto' }}>
                            {openTodos.slice(0, 6).map(todo => {
                              const overdue = Boolean(todo.dueDate && todo.dueDate < todayIso)
                              return (
                                <div key={todo.id} style={{ display: 'flex', alignItems: 'center', gap: 7 }}>
                                  <button
                                    type="button"
                                    className="hub-check"
                                    disabled={readOnly}
                                    aria-label={isZh ? '完成待办' : 'Complete'}
                                    onClick={() => void onUpsertTodo({ id: todo.id, title: todo.title, completed: true })}
                                  />
                                  <span style={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                                    {todo.title}
                                  </span>
                                  {todo.dueDate && (
                                    <span style={{ fontSize: 11, color: overdue ? 'var(--danger)' : 'var(--muted)' }}>
                                      {todo.dueDate.slice(5)}
                                    </span>
                                  )}
                                </div>
                              )
                            })}
                          </div>
                        )}
                        <div style={{ display: 'flex', gap: 5 }}>
                          <input
                            className="hub-input"
                            style={{ flex: 1, height: 28, fontSize: 12, padding: '0 8px' }}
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

                    {/* 2. 项目信息卡 */}
                    <section
                      className={`hub-pcanvas-card hub-pcanvas-card--indigo ${focusedCard === 'info' ? 'hub-pcanvas-card--focused' : ''}`}
                      onPointerDown={() => setFocusedCard('info')}
                      onFocusCapture={() => setFocusedCard('info')}
                    >
                      <div className="hub-pcanvas-card-head">
                        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                          <Info size={14} />
                          <span>{isZh ? '项目信息' : 'Project Info'}</span>
                        </span>
                      </div>
                      <div className="hub-pcanvas-card-body">
                        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6 }}>
                          <input
                            className="hub-input"
                            style={{ height: 28, fontSize: 12, padding: '0 8px' }}
                            value={departmentDraft}
                            disabled={readOnly}
                            placeholder={isZh ? '对接部门' : 'Department'}
                            onChange={e => setDepartmentDraft(e.target.value)}
                            onBlur={() => void commitTextField('department', departmentDraft, project.department)}
                          />
                          <input
                            className="hub-input"
                            style={{ height: 28, fontSize: 12, padding: '0 8px' }}
                            value={codeDraft}
                            disabled={readOnly}
                            placeholder={isZh ? '项目编号' : 'Code'}
                            onChange={e => setCodeDraft(e.target.value)}
                            onBlur={() => void commitTextField('code', codeDraft, project.code)}
                          />
                        </div>
                        <textarea
                          className="hub-textarea"
                          style={{ minHeight: 46, fontSize: 12, padding: '6px 8px' }}
                          value={notesDraft}
                          disabled={readOnly}
                          placeholder={isZh ? '填写对接部门、项目编号、范围备注…' : 'Project notes…'}
                          onChange={e => setNotesDraft(e.target.value)}
                          onBlur={() => void commitTextField('notes', notesDraft, project.notes)}
                        />
                      </div>
                    </section>

                    {/* 3. 人员卡 */}
                    <section
                      className={`hub-pcanvas-card hub-pcanvas-card--emerald ${focusedCard === 'members' ? 'hub-pcanvas-card--focused' : ''}`}
                      onPointerDown={() => setFocusedCard('members')}
                      onFocusCapture={() => setFocusedCard('members')}
                    >
                      <div className="hub-pcanvas-card-head">
                        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                          <Users size={14} />
                          <span>{isZh ? '人员' : 'Members'}</span>
                          <span style={{ opacity: 0.75 }}>{project.members.length}</span>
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
                      <div className="hub-pcanvas-card-body">
                        {project.members.length === 0 ? (
                          <div style={{ color: 'var(--muted)', fontSize: 12 }}>
                            {isZh ? '还没有负责人、参与人和联系人' : 'No project members yet'}
                          </div>
                        ) : (
                          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                            {project.members.map(m => (
                              <span key={m.id} className="hub-pill" style={{ gap: 5 }}>
                                <strong>{m.name}</strong>
                                <span style={{ opacity: 0.75 }}>{roleLabel(m.role)}</span>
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
                              style={{ flex: 1, height: 28, fontSize: 12, padding: '0 8px' }}
                              value={memberName}
                              placeholder={isZh ? '姓名' : 'Name'}
                              onChange={e => setMemberName(e.target.value)}
                              onKeyDown={e => {
                                if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                                  e.preventDefault()
                                  void handleAddMember()
                                }
                              }}
                            />
                            <select
                              className="hub-select hub-select--sm"
                              style={{ height: 28, fontSize: 11.5 }}
                              value={memberRole}
                              onChange={e => setMemberRole(e.target.value as HubMemberRole)}
                            >
                              <option value="owner">{isZh ? '负责人' : 'Owner'}</option>
                              <option value="participant">{isZh ? '参与人' : 'Participant'}</option>
                              <option value="contact">{isZh ? '联系人' : 'Contact'}</option>
                            </select>
                            <button
                              type="button"
                              className="hub-btn hub-btn--primary hub-btn--sm"
                              style={{ height: 28 }}
                              disabled={!memberName.trim()}
                              onClick={() => void handleAddMember()}
                            >
                              {isZh ? '加' : '+'}
                            </button>
                          </div>
                        )}
                      </div>
                    </section>
                  </div>

                  {/* 左侧连线 SVG（中心节点 <-> 待办/项目信息/人员） */}
                  <svg className="hub-pcanvas-wires" viewBox="0 0 68 260" aria-hidden="true">
                    <path d="M 68 130 C 34 130, 34 38, 0 38" />
                    <path d="M 68 130 C 34 130, 34 130, 0 130" />
                    <path d="M 68 130 C 34 130, 34 222, 0 222" />
                  </svg>
                </>
              )}

              {/* 中心项目主节点 */}
              <div
                className={`hub-pcanvas-center ${focusedCard === 'center' ? 'hub-pcanvas-card--focused' : ''}`}
                onPointerDown={() => setFocusedCard('center')}
                onFocusCapture={() => setFocusedCard('center')}
              >
                <button
                  type="button"
                  className="hub-pcanvas-collapse-left"
                  title={showLeftCards ? (isZh ? '隐藏左侧卡片' : 'Hide left cards') : (isZh ? '展开左侧卡片' : 'Show left cards')}
                  onClick={() => setShowLeftCards(v => !v)}
                >
                  {showLeftCards ? '−' : '+'}
                </button>
                <div className="hub-pcanvas-center-head">
                  <span
                    className="hub-stage-ring"
                    style={{ borderColor: currentStage?.color ?? 'var(--accent)', marginTop: 4 }}
                  />
                  <div className="hub-pcanvas-center-title">{project.name}</div>
                  <button
                    type="button"
                    className={`hub-icon-btn ${project.pinned ? 'hub-recent-pin-on' : ''}`}
                    style={{ width: 24, height: 24 }}
                    disabled={readOnly}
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
                  <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 11.5 }}>
                    <Calendar size={12} />
                    <input
                      type="date"
                      className="hub-input"
                      style={{ height: 24, width: 116, fontSize: 11.5, padding: '0 5px' }}
                      value={project.dueDate ?? ''}
                      disabled={readOnly || busy}
                      aria-label={isZh ? '截止日期' : 'Due date'}
                      onChange={e =>
                        void onUpdateProject(
                          project.id,
                          e.target.value ? { dueDate: e.target.value } : { clearDueDate: true },
                        )
                      }
                    />
                  </label>
                </div>

                <div className="hub-pcanvas-center-progress">
                  <div className="hub-pcanvas-center-bar">
                    <i style={{ width: `${project.progress}%` }} />
                  </div>
                  <span>{project.progress}%</span>
                </div>
              </div>

              {/* 右侧连线 SVG（中心节点 <-> 收集箱 & 项目文件夹） */}
              <svg className="hub-pcanvas-wires" viewBox="0 0 68 260" aria-hidden="true">
                <path d="M 0 130 C 34 130, 34 62, 68 62" />
                <path
                  className={project.folders.length === 0 ? 'hub-wire-dashed' : ''}
                  d="M 0 130 C 34 130, 34 196, 68 196"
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
                      {project.inboxItems.length > 0 && (
                        <span style={{ opacity: 0.75 }}>{project.inboxItems.length}</span>
                      )}
                    </span>
                  </div>
                  <div className="hub-pcanvas-card-body">
                    <div
                      className={`hub-pcanvas-inbox-drop ${inboxDragOver ? 'hub-pcanvas-inbox-drop--over' : ''}`}
                      onDragOver={e => { e.preventDefault(); if (!readOnly) setInboxDragOver(true) }}
                      onDragLeave={() => setInboxDragOver(false)}
                      onDrop={handleInboxDrop}
                    >
                      <span style={{ fontSize: 12.5, fontWeight: 500, color: 'var(--text)' }}>
                        {isZh ? '拿不准放哪的文件，先拖到这里' : 'Drop uncertain files here first'}
                      </span>
                      <span style={{ fontSize: 11.5, color: 'var(--muted)' }}>
                        {isZh ? '只记下位置，原文件不动' : 'Records references only, originals stay put'}
                      </span>
                    </div>

                    {project.inboxItems.length > 0 && (
                      <div style={{ display: 'flex', flexDirection: 'column', gap: 5, maxHeight: 110, overflowY: 'auto' }}>
                        {project.inboxItems.slice(0, 5).map(item => (
                          <div key={item.id} style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12 }}>
                            <FileBox size={13} style={{ color: 'var(--muted)', flexShrink: 0 }} />
                            <span style={{ flex: 1, minWidth: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                              {item.title}
                            </span>
                            {!readOnly && (
                              <button
                                type="button"
                                className="hub-icon-btn"
                                style={{ width: 20, height: 20 }}
                                aria-label={isZh ? '移除收集项' : 'Remove item'}
                                onClick={() => void handleRemoveInboxItem(item.id)}
                              >
                                <Trash2 size={12} />
                              </button>
                            )}
                          </div>
                        ))}
                      </div>
                    )}

                    <div style={{ display: 'flex', gap: 5 }}>
                      <input
                        className="hub-input"
                        style={{ flex: 1, height: 28, fontSize: 12, padding: '0 8px' }}
                        value={inboxTitle}
                        disabled={readOnly}
                        placeholder={isZh ? '+ 记录待归类文件或线索，回车加入' : '+ Quick inbox note'}
                        onChange={e => setInboxTitle(e.target.value)}
                        onKeyDown={e => {
                          if (e.key === 'Enter' && !e.nativeEvent.isComposing && inboxTitle.trim()) {
                            e.preventDefault()
                            void handleAddInboxItem(inboxTitle, inboxNote, 'note').then(() => {
                              setInboxTitle('')
                              setInboxNote('')
                            })
                          }
                        }}
                      />
                    </div>
                  </div>
                </section>

                {/* 关联项目文件夹 / 新建项目文件夹 / 已关联真实目录节点 */}
                <div className="hub-pcanvas-link-wrap">
                  {project.folders.length === 0 ? (
                    <>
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
                        disabled={readOnly || busy}
                        onClick={onOpenCreateFolder}
                      >
                        {isZh ? '或者新建一个项目文件夹…' : 'Or create a new project folder…'}
                      </button>
                    </>
                  ) : (
                    <>
                      {project.folders.map(folder => {
                        const offline = folder.status === 'offline'
                        const rootKey = nodeKey(folder.id, [])
                        const rootOpen = !offline && !!expandedNodes[rootKey]
                        const rootData = dirEntriesMap[rootKey]
                        return (
                          <div key={folder.id} className="hub-pcanvas-folder-branch">
                            <div
                              data-canvas-node-key={`folder:${folder.id}`}
                              className={`hub-pcanvas-folder-root ${focusedCard === `folder:${folder.id}` ? 'hub-pcanvas-card--focused' : ''} ${
                                dropTargetKey === rootKey ? 'hub-drop-target-active' : ''
                              }`}
                              style={(() => {
                                const hex = getNodeColorHex(getNodeMeta(canvasMeta, rootKey).color)
                                return hex
                                  ? { borderColor: hex, background: `color-mix(in srgb, ${hex}, var(--surface) 90%)` }
                                  : undefined
                              })()}
                              onDragOver={e => handleFolderDragOver(e, rootKey)}
                              onDragLeave={() => { if (dropTargetKey === rootKey) setDropTargetKey(null) }}
                              onDrop={e => handleFolderDrop(e, folder.id, [], folder.name)}
                              onPointerDown={() => {
                                if (linkingFrom && completeLinkTo(rootKey, folder.name)) return
                                selectFolderTarget(folder.id, [], folder.name, false)
                              }}
                              onFocusCapture={() => setFocusedCard(`folder:${folder.id}`)}
                              onContextMenu={e => {
                                e.preventDefault()
                                e.stopPropagation()
                                setCtxMenu({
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
                                  disabled={offline}
                                  onClick={() => {
                                    toggleDirNode(folder.id, [])
                                    selectFolderTarget(folder.id, [], folder.name, false)
                                  }}
                                >
                                  {rootOpen ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                                  <FileTypeIcon kind="folder" name={folder.name} size={17} />
                                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                                    {folder.name}
                                  </span>
                                  {rootData && (
                                    <span className="hub-pcanvas-node-meta">{rootData.totalCount}</span>
                                  )}
                                </button>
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
                                  onClick={() => void loadDirNode(folder.id, [])}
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
                                <span className={`hub-badge ${offline ? 'hub-badge--danger' : 'hub-badge--success'}`} style={{ fontSize: 10.5, padding: '1px 6px' }}>
                                  {offline ? (isZh ? '离线' : 'Offline') : (isZh ? '已展开' : 'Live')}
                                </span>
                              </div>
                            </div>
                            {rootOpen && renderTreeChildren(folder.id, [], 0)}
                          </div>
                        )
                      })}
                      <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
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
                          disabled={readOnly || busy}
                          onClick={onOpenCreateFolder}
                        >
                          {isZh ? '+ 新建项目文件夹…' : '+ Create new folder…'}
                        </button>
                      </div>
                    </>
                  )}
                </div>
              </div>
            </div>

            {/* 画布自由卡片（空白处右键新建的便笺、图片、视频、知识库页面、拉出文件夹卡片） */}
            {canvasMeta.freeCards.length > 0 && (
              <div className="hub-free-cards-layer">
                {canvasMeta.freeCards.map(card => {
                  const thumbUrl =
                    card.kind === 'image' && card.refFolderId && card.refRelPath
                      ? thumbImages[nodeKey(card.refFolderId, card.refRelPath)]
                      : undefined
                  return (
                    <article
                      key={card.id}
                      className={`hub-free-card hub-free-card--${card.kind}`}
                      style={{ left: Math.max(24, card.x), top: Math.max(24, card.y) }}
                    >
                      <header
                        className="hub-free-card-head hub-free-card-head--draggable"
                        onPointerDown={e => {
                          if (readOnly || (e.target as HTMLElement).closest('button')) return
                          e.stopPropagation()
                          setDraggingCard({
                            id: card.id,
                            startX: e.clientX,
                            startY: e.clientY,
                            origX: card.x,
                            origY: card.y,
                          })
                        }}
                      >
                        <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
                          {card.kind === 'note' && <StickyNote size={13} style={{ color: '#f59e0b' }} />}
                          {card.kind === 'image' && <ImageIcon size={13} style={{ color: '#0ea5e9' }} />}
                          {card.kind === 'video' && <Film size={13} style={{ color: '#a855f7' }} />}
                          {card.kind === 'knowledge' && <BookOpen size={13} style={{ color: 'var(--accent)' }} />}
                          {card.kind === 'pulled' && <FileTypeIcon kind="folder" name={card.title} size={14} />}
                          <strong style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                            {card.title}
                          </strong>
                        </span>
                        {!readOnly && (
                          <button
                            type="button"
                            className="hub-icon-btn"
                            style={{ width: 20, height: 20 }}
                            aria-label={isZh ? '移除画布卡片' : 'Remove card'}
                            onClick={() => removeFreeCard(card.id)}
                          >
                            <X size={12} />
                          </button>
                        )}
                      </header>
                      {card.kind === 'note' ? (
                        <textarea
                          className="hub-free-card-note"
                          defaultValue={card.content}
                          disabled={readOnly}
                          placeholder={isZh ? '写下临时想法或项目备忘…' : 'Write a note…'}
                          onBlur={e => {
                            if (e.target.value !== card.content) {
                              updateFreeCard(card.id, { content: e.target.value })
                            }
                          }}
                        />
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
                          onClick={() => card.refKnowledgeId && onOpenKnowledgePage?.(card.refKnowledgeId)}
                        >
                          <span>{card.content || (isZh ? '点击打开知识库页面' : 'Open knowledge page')}</span>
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

          {/* 节点连线清单悬浮条（存在自定义关系连线时显示） */}
          {canvasMeta.links.length > 0 && (
            <div className="hub-pcanvas-links-bar" aria-label={isZh ? '自定义连线' : 'Links'}>
              <span className="hub-pcanvas-links-title">
                <Link2 size={12} />
                <span>{isZh ? `连线 ${canvasMeta.links.length}` : `Links ${canvasMeta.links.length}`}</span>
              </span>
              {canvasMeta.links.map(link => (
                <span key={link.id} className="hub-pcanvas-link-chip">
                  <button
                    type="button"
                    onClick={() => panCanvasToNode(`node:${link.toKey}`)}
                    title={isZh ? '点击聚焦目标节点' : 'Focus target'}
                  >
                    {link.label}
                  </button>
                  {!readOnly && (
                    <button
                      type="button"
                      aria-label={isZh ? '删除连线' : 'Remove link'}
                      onClick={() =>
                        void persistCanvasMeta({
                          ...canvasMeta,
                          links: canvasMeta.links.filter(l => l.id !== link.id),
                        })
                      }
                    >
                      <X size={11} />
                    </button>
                  )}
                </span>
              ))}
            </div>
          )}

          {/* 左下角缩放与重置工具条 */}
          <div className="hub-pcanvas-zoombar" role="toolbar" aria-label={isZh ? '画布缩放' : 'Canvas zoom'}>
            <button
              type="button"
              className="hub-icon-btn"
              title={isZh ? '缩小' : 'Zoom out'}
              aria-label={isZh ? '缩小' : 'Zoom out'}
              onClick={() => setZoom(z => Math.max(0.55, Number((z - 0.1).toFixed(2))))}
            >
              <Minus size={14} />
            </button>
            <span style={{ padding: '0 6px', minWidth: 42, textAlign: 'center' }}>{Math.round(zoom * 100)}%</span>
            <button
              type="button"
              className="hub-icon-btn"
              title={isZh ? '放大' : 'Zoom in'}
              aria-label={isZh ? '放大' : 'Zoom in'}
              onClick={() => setZoom(z => Math.min(1.5, Number((z + 0.1).toFixed(2))))}
            >
              <Plus size={14} />
            </button>
            <button
              type="button"
              className="hub-icon-btn"
              title={isZh ? '适应窗口' : 'Fit to view'}
              aria-label={isZh ? '适应窗口' : 'Fit to view'}
              onClick={() => { setZoom(1); setPan({ x: 0, y: 0 }); setFocusedCard(null) }}
            >
              <Maximize2 size={13} />
            </button>
          </div>

          {/* 底部操作提示条 */}
          <div className="hub-pcanvas-hint">
            {isZh
              ? '拖拽文件/文件夹到目录可移动 · ⌘/Ctrl 点击多选批量操作 · 右键菜单全功能 · Space 收起/展开预览'
              : 'Drag items onto folders to move · ⌘/Ctrl click to multi-select · Right-click for menu · Space previews'}
          </div>

          {/* 右下角迷你缩略图 */}
          <div className="hub-pcanvas-minimap" aria-hidden="true">
            <svg width="132" height="72" viewBox="0 0 132 72">
              {showLeftCards && (
                <>
                  <rect x="6" y="8" width="28" height="14" rx="2.5" fill="#f59e0b" opacity="0.55" />
                  <rect x="6" y="29" width="28" height="14" rx="2.5" fill="var(--accent)" opacity="0.55" />
                  <rect x="6" y="50" width="28" height="14" rx="2.5" fill="#10b981" opacity="0.55" />
                </>
              )}
              <rect x="52" y="26" width="28" height="20" rx="3" fill="var(--accent)" opacity="0.85" />
              <rect x="96" y="12" width="30" height="18" rx="2.5" fill="#38bdf8" opacity="0.55" />
              <rect
                x="96"
                y="42"
                width="30"
                height="16"
                rx="2.5"
                fill={project.folders.length > 0 ? '#f59e0b' : 'none'}
                stroke={project.folders.length > 0 ? 'none' : 'var(--accent)'}
                strokeDasharray={project.folders.length > 0 ? undefined : '2 2'}
                opacity="0.7"
              />
            </svg>
          </div>
        </div>
      ) : viewMode === 'thumbnails' || viewMode === 'list' ? (
        /* ==================== 案序风格无边框彩色图标缩略图 / 详细列表视图 ==================== */
        <div className="hub-thumbs-page">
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
                  disabled={readOnly || busy}
                  onClick={onOpenCreateFolder}
                >
                  <span>{isZh ? '或者新建一个项目文件夹…' : 'Create folder…'}</span>
                </button>
              </div>
            </div>
          ) : (() => {
            const curKey = nodeKey(activeThumbFolder.id, thumbPath)
            const curData = dirEntriesMap[curKey]
            const isLoading = !!loadingNodes[curKey] && !curData
            const { entries, sortMode } = sortAndFilterEntries(
              curData?.entries ?? [],
              activeThumbFolder.id,
              curKey,
              canvasMeta,
              showHiddenFiles,
            )
            return (
              <>
                <div className="hub-thumbs-bar">
                  <button
                    type="button"
                    className="hub-icon-btn"
                    disabled={thumbPath.length === 0}
                    title={isZh ? '返回上一级 (Backspace)' : 'Up one level'}
                    aria-label={isZh ? '返回上一级' : 'Up'}
                    onClick={() => setThumbPath(prev => prev.slice(0, -1))}
                  >
                    <ArrowUp size={15} />
                  </button>
                  {project.folders.length > 1 ? (
                    <select
                      className="hub-select hub-select--sm"
                      value={activeThumbFolder.id}
                      onChange={e => {
                        setThumbFolderId(e.target.value)
                        setThumbPath([])
                      }}
                    >
                      {project.folders.map(f => (
                        <option key={f.id} value={f.id}>{f.name}</option>
                      ))}
                    </select>
                  ) : (
                    <button
                      type="button"
                      className="hub-thumbs-crumb"
                      onClick={() => setThumbPath([])}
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
                        onClick={() => setThumbPath(thumbPath.slice(0, idx + 1))}
                      >
                        {seg}
                      </button>
                    </span>
                  ))}
                  <div style={{ marginLeft: 'auto', display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                    <button
                      type="button"
                      className="hub-icon-btn"
                      title={isZh ? '刷新当前目录' : 'Refresh'}
                      onClick={() => void loadDirNode(activeThumbFolder.id, thumbPath, showHiddenFiles)}
                    >
                      <RefreshCw size={14} />
                    </button>
                    <button
                      type="button"
                      className="hub-btn hub-btn--sm"
                      onClick={() => void onOpenFolderBrowser(project.id, activeThumbFolder.id)}
                    >
                      <SlidersHorizontal size={13} />
                      <span>{isZh ? '版本组 / 快照 / 改名' : 'Versions / Snapshots'}</span>
                    </button>
                  </div>
                </div>

                <div className="hub-thumbs-scroll">
                  {isLoading ? (
                    <div className="hub-thumbs-empty">{isZh ? '正在读取目录…' : 'Loading…'}</div>
                  ) : entries.length === 0 ? (
                    <div className="hub-thumbs-empty">{isZh ? '当前文件夹为空' : 'This folder is empty'}</div>
                  ) : viewMode === 'thumbnails' ? (
                    <div className="hub-thumbs-grid" role="list">
                      {entries.map((entry, idx) => {
                        const isFolder = entry.kind === 'folder'
                        const thumbKey = nodeKey(activeThumbFolder.id, entry.relPath)
                        const itemObj: SelectedCanvasItem = {
                          folderId: activeThumbFolder.id,
                          relPath: entry.relPath,
                          name: entry.name,
                          kind: isFolder ? 'folder' : 'file',
                          key: thumbKey,
                        }
                        const siblingItems: SelectedCanvasItem[] = entries.map(en => ({
                          folderId: activeThumbFolder.id,
                          relPath: en.relPath,
                          name: en.name,
                          kind: en.kind === 'folder' ? 'folder' : 'file',
                          key: nodeKey(activeThumbFolder.id, en.relPath),
                        }))
                        const isMultiSelected = selectedKeySet.has(thumbKey)
                        const isDropHere = isFolder && dropTargetKey === thumbKey
                        const isSelected =
                          isMultiSelected ||
                          (selectedFile?.folderId === activeThumbFolder.id &&
                            selectedFile.entry.relPath.join('/') === entry.relPath.join('/'))
                        const metaText = formatTileTimestamp(entry.modifiedAt) || formatBytes(entry.sizeBytes)
                        const thumbUrl = !isFolder ? thumbImages[thumbKey] : undefined
                        const nodeMeta = getNodeMeta(canvasMeta, thumbKey)
                        const colorHex = getNodeColorHex(nodeMeta.color)
                        return (
                          <button
                            key={entry.relPath.join('/')}
                            type="button"
                            role="listitem"
                            draggable={!readOnly && entry.relPath.length > 0}
                            className={`hub-thumb-tile ${isSelected ? 'hub-thumb-tile--selected' : ''} ${
                              isMultiSelected ? 'hub-multi-selected' : ''
                            } ${isDropHere ? 'hub-drop-target-active' : ''}`}
                            style={colorHex ? { borderColor: colorHex } : undefined}
                            title={nodeMeta.note ? `${entry.name}\n备注：${nodeMeta.note}` : entry.name}
                            onDragStart={e => startDragItems(e, itemObj)}
                            onDragEnd={() => { setDraggingItems([]); setDropTargetKey(null) }}
                            onDragOver={e => { if (isFolder) handleFolderDragOver(e, thumbKey) }}
                            onDragLeave={() => { if (isFolder && dropTargetKey === thumbKey) setDropTargetKey(null) }}
                            onDrop={e => { if (isFolder) handleFolderDrop(e, activeThumbFolder.id, entry.relPath, entry.name) }}
                            onClick={e => {
                              if (toggleMultiSelect(itemObj, e, siblingItems)) return
                              selectFileAndPreview(activeThumbFolder.id, entry)
                            }}
                            onContextMenu={e => openItemContextMenu(e, itemObj, entry)}
                            onDoubleClick={() => {
                              if (isFolder) {
                                setSelectedFile(null)
                                setThumbPath(entry.relPath)
                              } else if (onRevealFolderItem) {
                                void onRevealFolderItem(project.id, activeThumbFolder.id, entry.relPath, 'open')
                              }
                            }}
                            onKeyDown={e => {
                              if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                                e.preventDefault()
                                if (isFolder) {
                                  setSelectedFile(null)
                                  setThumbPath(entry.relPath)
                                } else if (onRevealFolderItem) {
                                  void onRevealFolderItem(project.id, activeThumbFolder.id, entry.relPath, 'open')
                                }
                              }
                            }}
                          >
                            <span className="hub-thumb-icon-box">
                              {thumbUrl ? (
                                <img src={thumbUrl} alt="" className="hub-thumb-img-preview" />
                              ) : (
                                <FileTypeIcon kind={entry.kind} name={entry.name} ext={entry.ext} size={68} />
                              )}
                            </span>
                            <span className="hub-thumb-name">
                              {sortMode === 'sequence' ? `${String(idx + 1).padStart(2, '0')} ` : ''}
                              {nodeMeta.pinned ? '📌 ' : ''}
                              {entry.name}
                            </span>
                            {metaText && <span className="hub-thumb-meta">{metaText}</span>}
                          </button>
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
                        {entries.map(entry => {
                          const isFolder = entry.kind === 'folder'
                          const rowKey = nodeKey(activeThumbFolder.id, entry.relPath)
                          const itemObj: SelectedCanvasItem = {
                            folderId: activeThumbFolder.id,
                            relPath: entry.relPath,
                            name: entry.name,
                            kind: isFolder ? 'folder' : 'file',
                            key: rowKey,
                          }
                          const siblingItems: SelectedCanvasItem[] = entries.map(en => ({
                            folderId: activeThumbFolder.id,
                            relPath: en.relPath,
                            name: en.name,
                            kind: en.kind === 'folder' ? 'folder' : 'file',
                            key: nodeKey(activeThumbFolder.id, en.relPath),
                          }))
                          const isMultiSelected = selectedKeySet.has(rowKey)
                          const isDropHere = isFolder && dropTargetKey === rowKey
                          const isSelected =
                            isMultiSelected ||
                            (selectedFile?.folderId === activeThumbFolder.id &&
                              selectedFile.entry.relPath.join('/') === entry.relPath.join('/'))
                          return (
                            <tr
                              key={entry.relPath.join('/')}
                              draggable={!readOnly && entry.relPath.length > 0}
                              className={`${isSelected ? 'hub-dir-row--selected' : ''} ${
                                isDropHere ? 'hub-drop-target-active' : ''
                              }`}
                              onDragStart={e => startDragItems(e, itemObj)}
                              onDragEnd={() => { setDraggingItems([]); setDropTargetKey(null) }}
                              onDragOver={e => { if (isFolder) handleFolderDragOver(e, rowKey) }}
                              onDragLeave={() => { if (isFolder && dropTargetKey === rowKey) setDropTargetKey(null) }}
                              onDrop={e => { if (isFolder) handleFolderDrop(e, activeThumbFolder.id, entry.relPath, entry.name) }}
                              onClick={e => {
                                if (toggleMultiSelect(itemObj, e, siblingItems)) return
                                selectFileAndPreview(activeThumbFolder.id, entry)
                              }}
                              onContextMenu={e => openItemContextMenu(e, itemObj, entry)}
                              onDoubleClick={() => {
                                if (isFolder) {
                                  setSelectedFile(null)
                                  setThumbPath(entry.relPath)
                                } else if (onRevealFolderItem) {
                                  void onRevealFolderItem(project.id, activeThumbFolder.id, entry.relPath, 'open')
                                }
                              }}
                            >
                              <td>
                                <div className="hub-dir-name-cell">
                                  <FileTypeIcon kind={entry.kind} name={entry.name} ext={entry.ext} size={18} />
                                  <span className="hub-dir-name-text" title={entry.name}>{entry.name}</span>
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
                                      setSelectedFile(null)
                                      setThumbPath(entry.relPath)
                                    }}
                                  >
                                    <span>{isZh ? '进入' : 'Open'}</span>
                                    <ChevronRight size={13} />
                                  </button>
                                ) : onRevealFolderItem ? (
                                  <button
                                    type="button"
                                    className="hub-btn hub-btn--ghost hub-btn--sm"
                                    onClick={e => {
                                      e.stopPropagation()
                                      void onRevealFolderItem(project.id, activeThumbFolder.id, entry.relPath, 'open')
                                    }}
                                  >
                                    <ExternalLink size={12} />
                                    <span>{isZh ? '打开' : 'Open'}</span>
                                  </button>
                                ) : null}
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
                      {isZh ? `${curData?.totalCount ?? entries.length} 项` : `${curData?.totalCount ?? entries.length} items`}
                      {' · '}
                      <strong>{selectedFile.entry.name}</strong>
                    </span>
                    <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                      {selectedFile.entry.kind === 'folder' ? (
                        <button
                          type="button"
                          className="hub-btn hub-btn--primary hub-btn--sm"
                          onClick={() => {
                            const nextPath = selectedFile.entry.relPath
                            setSelectedFile(null)
                            setThumbPath(nextPath)
                          }}
                        >
                          {isZh ? '进入文件夹' : 'Open folder'}
                        </button>
                      ) : onRevealFolderItem ? (
                        <>
                          <button
                            type="button"
                            className="hub-btn hub-btn--primary hub-btn--sm"
                            onClick={() =>
                              void onRevealFolderItem(project.id, selectedFile.folderId, selectedFile.entry.relPath, 'open')
                            }
                          >
                            <ExternalLink size={13} />
                            <span>{isZh ? '打开文件' : 'Open'}</span>
                          </button>
                          <button
                            type="button"
                            className="hub-btn hub-btn--sm"
                            onClick={() =>
                              void onRevealFolderItem(project.id, selectedFile.folderId, selectedFile.entry.relPath, 'reveal')
                            }
                          >
                            <FolderOpen size={13} />
                            <span>{isZh ? '访达显示' : 'Reveal'}</span>
                          </button>
                        </>
                      ) : null}
                    </div>
                  </div>
                )}

                {!selectedFile && (
                  <div className="hub-thumbs-footer-bar">
                    <span>
                      {isZh ? `${curData?.totalCount ?? entries.length} 项` : `${curData?.totalCount ?? entries.length} items`}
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
      <FilePreviewDrawer
        mode={previewMode}
        targetKind={previewTarget?.kind ?? null}
        entry={previewTarget?.kind === 'file' ? previewTarget.entry : null}
        folderId={previewTarget?.folderId ?? null}
        folderName={previewTarget?.kind === 'folder' ? previewTarget.name : undefined}
        folderRelPath={previewTarget?.kind === 'folder' ? previewTarget.relPath : undefined}
        preview={previewData}
        folderSummary={folderSummaryData}
        thumbImages={thumbImages}
        loading={previewLoading}
        error={previewError}
        language={language}
        onModeChange={setPreviewMode}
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
        onOpenExternal={
          previewTarget?.kind === 'file' && onRevealFolderItem
            ? () => void onRevealFolderItem(project.id, previewTarget.folderId, previewTarget.entry.relPath, 'open')
            : undefined
        }
        onRevealFinder={
          previewTarget && onRevealFolderItem
            ? () =>
                void onRevealFolderItem(
                  project.id,
                  previewTarget.folderId,
                  previewTarget.kind === 'file' ? previewTarget.entry.relPath : previewTarget.relPath,
                  'reveal',
                )
            : undefined
        }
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
              <div style={{ display: 'inline-flex', alignItems: 'center', gap: 8 }}>
                <span
                  className="hub-stage-ring"
                  style={{ borderColor: currentStage?.color ?? 'var(--accent)' }}
                  aria-hidden="true"
                />
                <select
                  className="hub-select hub-select--sm"
                  value={project.stageId}
                  disabled={readOnly || busy}
                  aria-label={isZh ? '项目阶段' : 'Stage'}
                  onChange={e => void onUpdateProject(project.id, { stageId: e.target.value })}
                >
                  {state.prefs.stages.map(st => (
                    <option key={st.id} value={st.id}>{st.name}</option>
                  ))}
                </select>
              </div>

              <span className="hub-detail-divider" aria-hidden="true" />

              <div className="hub-detail-progress-wrap">
                <span style={{ fontSize: 12.5, color: 'var(--muted)' }}>{isZh ? '进度' : 'Progress'}</span>
                <input
                  type="range"
                  min={0}
                  max={100}
                  step={5}
                  value={project.progress}
                  style={{ '--slider-progress': `${project.progress}%` } as React.CSSProperties}
                  disabled={readOnly || busy}
                  aria-label={isZh ? '项目进度' : 'Progress'}
                  onChange={e =>
                    void onUpdateProject(project.id, {
                      progress: Number(e.target.value),
                      manualProgress: true,
                    })
                  }
                />
                <strong className="hub-num" style={{ minWidth: 36, fontSize: 12.5, color: 'var(--accent)' }}>
                  {project.progress}%
                </strong>
              </div>

              <span className="hub-detail-divider" aria-hidden="true" />

              <label style={{ display: 'inline-flex', alignItems: 'center', gap: 6, fontSize: 12.5, color: 'var(--muted)' }}>
                <span>{isZh ? '截止' : 'Due'}</span>
                <input
                  type="date"
                  className="hub-input hub-input--sm"
                  style={{ width: 138 }}
                  value={project.dueDate ?? ''}
                  disabled={readOnly || busy}
                  onChange={e =>
                    void onUpdateProject(
                      project.id,
                      e.target.value ? { dueDate: e.target.value } : { clearDueDate: true },
                    )
                  }
                />
              </label>

              <div style={{ marginLeft: 'auto', display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                <button
                  type="button"
                  className={`hub-btn hub-btn--sm ${project.pinned ? 'hub-btn--active' : ''}`}
                  disabled={readOnly || busy}
                  onClick={() => void onUpdateProject(project.id, { pinned: !project.pinned })}
                >
                  <Pin size={13} />
                  <span>{project.pinned ? (isZh ? '已置顶' : 'Pinned') : (isZh ? '置顶' : 'Pin')}</span>
                </button>

                {!readOnly &&
                  (confirmDelete ? (
                    <>
                      <button
                        type="button"
                        className="hub-btn hub-btn--danger hub-btn--sm"
                        disabled={busy}
                        onClick={() => void onDeleteProject(project.id)}
                      >
                        <Trash2 size={13} />
                        <span>{isZh ? '确认删除项目' : 'Confirm delete'}</span>
                      </button>
                      <button
                        type="button"
                        className="hub-btn hub-btn--ghost hub-btn--sm"
                        onClick={() => setConfirmDelete(false)}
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
                      onClick={() => setConfirmDelete(true)}
                    >
                      <Trash2 size={13} />
                      <span>{isZh ? '删除' : 'Delete'}</span>
                    </button>
                  ))}
              </div>
            </div>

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
                          value={nameDraft}
                          disabled={readOnly}
                          onChange={e => setNameDraft(e.target.value)}
                          onBlur={() => void commitTextField('name', nameDraft, project.name)}
                        />
                      </label>
                      <label className="hub-modal-field">
                        <span>{isZh ? '对接部门' : 'Department'}</span>
                        <input
                          className="hub-input"
                          value={departmentDraft}
                          disabled={readOnly}
                          placeholder={isZh ? '未填写' : 'Not set'}
                          onChange={e => setDepartmentDraft(e.target.value)}
                          onBlur={() => void commitTextField('department', departmentDraft, project.department)}
                        />
                      </label>
                      <label className="hub-modal-field">
                        <span>{isZh ? '项目编号' : 'Project code'}</span>
                        <input
                          className="hub-input"
                          value={codeDraft}
                          disabled={readOnly}
                          placeholder={isZh ? '未填写' : 'Not set'}
                          onChange={e => setCodeDraft(e.target.value)}
                          onBlur={() => void commitTextField('code', codeDraft, project.code)}
                        />
                      </label>
                      <label className="hub-modal-field">
                        <span>{isZh ? '开始日期' : 'Start date'}</span>
                        <input
                          type="date"
                          className="hub-input"
                          value={project.startDate ?? ''}
                          disabled={readOnly}
                          onChange={e =>
                            void onUpdateProject(
                              project.id,
                              e.target.value ? { startDate: e.target.value } : { clearStartDate: true },
                            )
                          }
                        />
                      </label>
                      <label className="hub-modal-field">
                        <span>{isZh ? '项目类型' : 'Type'}</span>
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
                      </label>
                      <label className="hub-modal-field hub-detail-form--wide">
                        <span>{isZh ? '项目备注' : 'Notes'}</span>
                        <textarea
                          className="hub-textarea"
                          rows={3}
                          value={notesDraft}
                          disabled={readOnly}
                          placeholder={isZh ? '记录项目背景、范围、关键约束…' : 'Notes…'}
                          onChange={e => setNotesDraft(e.target.value)}
                          onBlur={() => void commitTextField('notes', notesDraft, project.notes)}
                        />
                      </label>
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
                      <div key={todo.id} className="hub-todo-row">
                        <button
                          type="button"
                          className="hub-check"
                          disabled={readOnly}
                          aria-label={isZh ? '标记完成' : 'Complete'}
                          onClick={() => void onUpsertTodo({ id: todo.id, title: todo.title, completed: true })}
                        />
                        <span className="hub-todo-title">{todo.title}</span>
                        {todo.dueDate && <span className="hub-todo-meta hub-num">{todo.dueDate}</span>}
                        {!readOnly && (
                          <button
                            type="button"
                            className="hub-icon-btn"
                            aria-label={isZh ? '删除待办' : 'Delete todo'}
                            onClick={() => void onDeleteTodo(todo.id)}
                          >
                            <Trash2 size={14} />
                          </button>
                        )}
                      </div>
                    ))}
                    {showCompletedTodos &&
                      completedTodos.map(todo => (
                        <div key={todo.id} className="hub-todo-row">
                          <button
                            type="button"
                            className="hub-check hub-check--done"
                            disabled={readOnly}
                            aria-label={isZh ? '恢复未完成' : 'Reopen'}
                            onClick={() => void onUpsertTodo({ id: todo.id, title: todo.title, completed: false })}
                          >
                            <Check size={12} />
                          </button>
                          <span className="hub-todo-title hub-todo-title--done">{todo.title}</span>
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
                <section className="hub-card">
                  <div className="hub-card-header">
                    <div className="hub-card-title">
                      <Users size={15} style={{ color: 'var(--success)' }} />
                      <span>{isZh ? '人员' : 'Members'}</span>
                      <span className="hub-badge hub-num">{project.members.length}</span>
                    </div>
                  </div>
                  <div className="hub-card-body" style={{ padding: '14px 16px' }}>
                    {project.members.length === 0 ? (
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
                          onChange={e => setMemberName(e.target.value)}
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
                          onChange={e => setMemberRole(e.target.value as HubMemberRole)}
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
                </section>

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
                          disabled={readOnly || busy}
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

                {/* 收集箱 */}
                <section className="hub-card">
                  <div className="hub-card-header">
                    <div className="hub-card-title">
                      <Inbox size={15} style={{ color: 'var(--blue)' }} />
                      <span>{isZh ? '收集箱' : 'Inbox'}</span>
                      <span className="hub-badge hub-num">{project.inboxItems.length}</span>
                    </div>
                  </div>
                  <div className="hub-card-body" style={{ padding: '14px 16px' }}>
                    {project.inboxItems.length === 0 ? (
                      <div className="hub-detail-empty-hint">
                        {isZh ? '暂无待整理条目，可从导图画布或目录中将资料暂存至本项目收集箱。' : 'No inbox items yet. Stage files here from the canvas or folder view.'}
                      </div>
                    ) : (
                      project.inboxItems.map(item => (
                        <div key={item.id} className="hub-todo-row">
                          <FileBox size={14} style={{ color: 'var(--muted)', flexShrink: 0 }} />
                          <span className="hub-todo-title">{item.title}</span>
                          <span className="hub-todo-meta">{formatRelativeTime(Math.floor(item.addedAt / 1000), language)}</span>
                          {!readOnly && (
                            <button
                              type="button"
                              className="hub-icon-btn"
                              aria-label={isZh ? '移除条目' : 'Remove item'}
                              onClick={() => void handleRemoveInboxItem(item.id)}
                            >
                              <Trash2 size={13} />
                            </button>
                          )}
                        </div>
                      ))
                    )}
                  </div>
                </section>
              </div>
            </div>
          </div>
        </div>
      )}
      {selectedItems.length > 1 && viewMode !== 'detail' && (
        <div className="hub-batch-bar" role="toolbar" aria-label={isZh ? '多选批量操作' : 'Batch actions'}>
          <strong className="hub-batch-count">
            {isZh ? `已选 ${selectedItems.length} 项` : `${selectedItems.length} selected`}
          </strong>
          {!readOnly && moveTargets.length > 0 && (
            <select
              className="hub-select hub-select--sm"
              style={{ height: 28, fontSize: 12, maxWidth: 180 }}
              defaultValue=""
              aria-label={isZh ? '批量移动到文件夹' : 'Move selected to folder'}
              onChange={e => {
                const target = moveTargets.find(t => t.key === e.target.value)
                e.currentTarget.value = ''
                if (target) {
                  void performBatchMove(selectedItems, target.folderId, target.relPath, target.label)
                }
              }}
            >
              <option value="" disabled>{isZh ? '移动到文件夹…' : 'Move to…'}</option>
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
                onClick={() => {
                  const movable = selectedItems.filter(i => i.relPath.length > 0)
                  if (movable.length > 0) {
                    setActionModal({
                      kind: 'confirmTrash',
                      items: movable.map(m => ({
                        folderId: m.folderId,
                        relPath: m.relPath,
                        name: m.name,
                        isFolder: m.kind === 'folder',
                      })),
                    })
                  }
                }}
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
          items={ctxMenu.items}
          onClose={() => setCtxMenu(null)}
        />
      )}
      <CanvasActionModal
        modal={actionModal}
        isZh={isZh}
        knowledgePages={activeKnowledgePages}
        mediaCandidates={mediaCandidates}
        onClose={() => setActionModal(null)}
        onCreateItem={async (fid, parentRel, kind, name) => {
          if (!onCreateFolderItem) return
          await onCreateFolderItem(project.id, fid, parentRel, kind, name)
          void loadDirNode(fid, parentRel, showHiddenFiles)
          showToast(isZh ? `已新建「${name}」` : `Created "${name}"`)
        }}
        onSaveNote={async (key, note) => {
          patchNodeMeta(key, { note })
          showToast(note ? (isZh ? '已保存节点备注' : 'Saved note') : (isZh ? '已清除节点备注' : 'Cleared note'))
        }}
        onSaveTemplate={async (fid, rel, templateName) => {
          if (!onSaveFolderTemplate) return
          await onSaveFolderTemplate(project.id, fid, rel, templateName)
        }}
        onCreateTopic={async (name, initialItemKey) => {
          const nextTopic = {
            id: makeLocalId('topic'),
            name,
            color: '#6366f1',
            itemKeys: initialItemKey ? [initialItemKey] : [],
          }
          await persistCanvasMeta({
            ...canvasMeta,
            topics: [...canvasMeta.topics, nextTopic],
          })
          showToast(isZh ? `已新建主题「${name}」` : `Created topic "${name}"`)
        }}
        onAddTodo={async title => {
          await onUpsertTodo({
            title,
            projectId: project.id,
            priority: 'medium',
          })
          showToast(isZh ? `已添加项目待办：${title}` : `Added todo`)
        }}
        onPinMediaCard={async (mediaType, fid, entry, x, y) => {
          createFreeCard({
            kind: mediaType,
            title: entry.name,
            content: entry.relPath.join(' / '),
            color: mediaType === 'image' ? '#0ea5e9' : '#a855f7',
            refFolderId: fid,
            refRelPath: entry.relPath,
            x,
            y,
          })
          showToast(isZh ? `已将「${entry.name}」放到画布` : `Pinned "${entry.name}"`)
        }}
        onPinKnowledgeCard={async (page, x, y) => {
          createFreeCard({
            kind: 'knowledge',
            title: page.title,
            content: page.content.slice(0, 80),
            color: '#6366f1',
            refKnowledgeId: page.id,
            x,
            y,
          })
          showToast(isZh ? `已关联知识库页面「${page.title}」` : `Pinned "${page.title}"`)
        }}
        onConfirmTrash={async items => {
          if (!onTrashItem || items.length === 0) return
          let trashed = 0
          let failed = 0
          const refreshDirs = new Set<string>()
          for (const it of items) {
            try {
              await onTrashItem(project.id, it.folderId, it.relPath)
              trashed += 1
              refreshDirs.add(`${it.folderId}::${it.relPath.slice(0, -1).join('/')}`)
            } catch {
              failed += 1
            }
          }
          for (const dirKey of refreshDirs) {
            const [fid, relStr] = dirKey.split('::')
            if (fid) void loadDirNode(fid, relStr ? relStr.split('/') : [], showHiddenFiles)
          }
          setSelectedItems([])
          if (previewTarget && items.some(it => it.folderId === previewTarget.folderId)) {
            setPreviewMode('closed')
            setPreviewTarget(null)
          }
          if (failed === 0) {
            showToast(
              trashed === 1
                ? (isZh ? '已安全移入 macOS 废纸篓' : 'Moved to Trash')
                : (isZh ? `已将 ${trashed} 项安全移入 macOS 废纸篓` : `Moved ${trashed} items to Trash`),
            )
          } else {
            showToast(isZh ? `已移入废纸篓 ${trashed} 项，${failed} 项失败` : `Trashed ${trashed}, failed ${failed}`)
          }
        }}
      />
    </section>
  )
}
