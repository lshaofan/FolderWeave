import { versionLabels } from './versions/useVisibleVersions'
import { useEffect, useState } from 'react'
import {
  ArrowRightLeft,
  BookOpen,
  Copy,
  Crosshair,
  Eye,
  EyeOff,
  FilePlus,
  FileText,
  Film,
  FolderInput,
  FolderOpen,
  FolderPlus,
  Hash,
  Image as ImageIcon,
  Layers,
  Link2,
  ListChecks,
  ListOrdered,
  Package,
  Palette,
  PanelTopOpen,
  Pencil,
  Pin,
  Plus,
  StickyNote,
  Table2,
  Trash2,
  UnfoldVertical,
  UserPlus,
  X,
} from 'lucide-react'
import type {
  HubCanvasNodeMeta,
  HubDirEntry,
  HubKnowledgePage,
  HubLinkedFolder,
  HubProjectCanvasMeta,
} from '../bridge/hub'
import { createKinds, type CreateKind } from '../bridge/hubTransfer'
import { createLabel } from './CanvasCreate'
import type { ExternalAction } from '../bridge/hubExternal'
import type { ContextMenuItem } from './ContextMenu'
import { FileTypeIcon } from './FileTypeIcon'
import { branchPalette, type ColorChange } from './BranchColors'

export function emptyCanvasMeta(): HubProjectCanvasMeta {
  return {
    nodeStyles: {},
    hiddenExts: [],
    topics: [],
    freeCards: [],
    links: [],
  }
}

export function defaultNodeMeta(): HubCanvasNodeMeta {
  return {
    pinned: false,
    note: '',
    color: null,
    versionStatus: null,
    sortMode: null,
    hidden: false,
  }
}

export function getNodeMeta(meta: HubProjectCanvasMeta, key: string): HubCanvasNodeMeta {
  return meta.nodeStyles[key] ?? defaultNodeMeta()
}

export function sortAndFilterEntries(
  entries: HubDirEntry[],
  folderId: string,
  parentKey: string,
  meta: HubProjectCanvasMeta,
  showHidden: boolean,
  hostOrdered = false,
): { entries: HubDirEntry[]; sortMode: 'name' | 'timeline' | 'sequence' } {
  const parentMeta = getNodeMeta(meta, parentKey)
  const sortMode = parentMeta.sortMode ?? 'name'
  // 分页前宿主已统一执行过滤、置顶和全目录排序。再次按本机区域排序会打乱页边界。
  if (hostOrdered) return { entries, sortMode }
  const hiddenExtSet = new Set(meta.hiddenExts.map(e => e.toLowerCase()))

  const filtered = entries.filter(entry => {
    if (showHidden) return true
    const key = `${folderId}::${entry.relPath.join('/')}`
    const st = meta.nodeStyles[key]
    if (st?.hidden) return false
    if (entry.kind === 'file' && entry.ext && hiddenExtSet.has(entry.ext.toLowerCase())) {
      return false
    }
    return true
  })

  const sorted = [...filtered].sort((a, b) => {
    const ka = `${folderId}::${a.relPath.join('/')}`
    const kb = `${folderId}::${b.relPath.join('/')}`
    const pa = meta.nodeStyles[ka]?.pinned ? 1 : 0
    const pb = meta.nodeStyles[kb]?.pinned ? 1 : 0
    if (pa !== pb) return pb - pa

    if (sortMode === 'timeline') {
      const ta = a.modifiedAt ?? 0
      const tb = b.modifiedAt ?? 0
      if (ta !== tb) return tb - ta
    }
    const fa = a.kind === 'folder' ? 1 : 0
    const fb = b.kind === 'folder' ? 1 : 0
    if (fa !== fb) return fb - fa
    return a.name.localeCompare(b.name, 'zh-CN', { numeric: true })
  })

  return { entries: sorted, sortMode }
}

export type ShareVisibility = NonNullable<HubCanvasNodeMeta['visibility']>

export function shareVisibilityMenu(isZh: boolean, visibility: ShareVisibility | undefined, disabled: boolean,
  select: (value: ShareVisibility) => void): ContextMenuItem {
  const labels: [ShareVisibility, string, string][] = [
    ['public', '公开', 'Public'], ['internal', '内部', 'Internal'], ['private', '私密', 'Private'],
  ]
  return {
    id: 'share-visibility', label: isZh ? '外发可见性' : 'Outbound visibility',
    icon: <Eye size={14} />, disabled,
    children: [
      ...labels.map(([value, cn, en]) => ({
        id: 'share-visibility-' + value, label: isZh ? cn : en, checked: (visibility ?? 'public') === value,
        onSelect: () => select(value),
      })),
      { id: 'local-visibility-note', label: isZh ? '本机仍按原样浏览' : 'Local browsing stays the same', disabled: true },
    ],
  }
}

export type CanvasContextActionHandlers = {
  isZh: boolean
  readOnly: boolean
  canManageOriginals: boolean
  onlyTodos: boolean
  pendingAnnotations: Set<string>
  meta: HubProjectCanvasMeta
  projectFolders: HubLinkedFolder[]
  moveTargets: Array<{ folderId: string; relPath: string[]; label: string; key: string }>
  onToggleOnlyTodos: () => void
  onCreateStickyNote: (canvasX: number, canvasY: number) => void
  onCreateOriginal: (folderId: string, parent: string[], kind: CreateKind) => void
  onOpenModal: (modal: CanvasModalState) => void
  onAssignContact: (folderId: string, entry: HubDirEntry) => void
  onAddLinkedTodo: (folderId: string, relPath: string[], kind: 'file' | 'folder') => void
  onFocusFolder: (folderId: string, relPath: string[], name: string) => void
  onExpandAllFolder: (folderId: string, relPath: string[]) => void
  onPreviewFolder: (folderId: string, relPath: string[], name: string) => void
  onExternal: (item: ReferenceSource, action: ExternalMenuAction) => void
  onPreviewFile: (folderId: string, entry: HubDirEntry) => void
  onOriginal: (action: 'rename' | 'trash', folderId: string, entry: HubDirEntry) => void
  onBatchRename: (folderId: string, relPath: string[], names: string[]) => void
  onOrder: (folderId: string, relPath: string[]) => void
  orderDisabled: boolean
  onPatchNodeMeta: (key: string, patch: Partial<HubCanvasNodeMeta>) => void
  onStartLinkFrom: (folderId: string, path: string[], kind: 'file' | 'folder', label: string) => void
  onPullFolderCard: (folderId: string, relPath: string[], name: string) => void
  onMoveItem: (
    srcFolderId: string,
    srcRelPath: string[],
    dstFolderId: string,
    dstRelPath: string[],
    hint: 'copy' | 'move',
  ) => void
  onAddToCanvas: (sources: ReferenceSource[]) => void
  onAddToTopic: (topicId: string, sources: ReferenceSource[]) => void
  onAddToInbox: (sources: ReferenceSource[]) => void
  onOpenDelivery: (sources: ReferenceSource[]) => void
  onShareVisibility?: (target: ReferenceSource, value: ShareVisibility) => void
  onOpenVersions: (folderId: string) => void
  onHideExt: (ext: string) => void
}

function buildColorChildren(
  current: string | null,
  isZh: boolean,
  onPick: (color: string | null) => void,
  root = false,
): ContextMenuItem[] {
  const list: ContextMenuItem[] = branchPalette.map(c => ({
    id: `color-${c.id}`,
    label: isZh ? c.zh : c.en,
    swatch: c.ink,
    checked: current === c.id,
    onSelect: () => onPick(c.id),
  }))
  if (current) {
    list.push({ type: 'divider', id: 'color-div' })
    list.push({
      id: 'color-clear',
      label: root ? (isZh ? '恢复自动配色' : 'Use automatic color') : (isZh ? '恢复继承' : 'Inherit color'),
      icon: <X size={13} />,
      onSelect: () => onPick(null),
    })
  }
  return list
}

export type ReferenceSource = Pick<SelectedCanvasItem, 'folderId' | 'kind' | 'relPath'>

export type ExternalMenuAction = Exclude<ExternalAction, 'recheck' | 'openPreferred' | 'dragOut'>

export function externalMenuItems(kind: 'folder' | 'file', zh: boolean, perform: (action: ExternalMenuAction) => void) {
  const item = (action: ExternalMenuAction, cn: string, en: string, shortcut?: string): ContextMenuItem => ({
    id: kind + '-' + action, label: zh ? cn : en, shortcut,
    icon: action.startsWith('copy') ? <Copy size={14} /> : <FolderOpen size={14} />,
    onSelect: () => perform(action),
  })
  return {
    open: kind === 'folder' ? item('open', '系统默认打开', 'Open with default app') : item('open', '打开', 'Open', 'Enter'),
    other: [item('openWith', '选择应用打开…', 'Choose an app…'), item('reveal', '在访达中显示', 'Reveal in Finder')],
    copy: [
      ...(kind === 'file' ? [item('copyFile', '复制文件', 'Copy file')] : []),
      item('copyName', '复制名称', 'Copy name', '⌘+C'),
      item('copyRelativePath', '复制相对路径', 'Copy relative path'),
      item('copyPath', '复制路径', 'Copy path'),
    ],
  }
}

function canvasReferenceItem(sources: ReferenceSource[], h: CanvasContextActionHandlers): ContextMenuItem {
  return {
    id: 'canvas-reference',
    label: h.isZh ? '引用到画布' : 'Reference on canvas',
    icon: <Link2 size={14} />,
    disabled: h.readOnly || sources.length > 100,
    onSelect: () => h.onAddToCanvas(sources),
  }
}

function buildTopicChildren(sources: ReferenceSource[], h: CanvasContextActionHandlers): ContextMenuItem[] {
  const { isZh, readOnly, meta: { topics } } = h
  const items: ContextMenuItem[] = []
  const disabled = readOnly || sources.length > 100
  if (sources.length === 1) {
    items.push({
      id: 'topic-new',
      label: isZh ? '新建主题…' : 'New topic…',
      icon: <Plus size={13} />,
      disabled,
      onSelect: () => h.onOpenModal({ kind: 'createTopic', source: sources[0] }),
    })
  }
  if (topics.length && items.length) items.push({ type: 'divider', id: 'topic-div-1' })
  for (const topic of topics) {
    items.push({
      id: `topic-${topic.id}`,
      label: topic.name,
      icon: <Hash size={13} style={{ color: topic.color || 'var(--accent)' }} />,
      disabled,
      onSelect: () => h.onAddToTopic(topic.id, sources),
    })
  }
  if (items.length) items.push({ type: 'divider', id: 'topic-div-2' })
  items.push({
    id: 'topic-inbox',
    label: isZh ? '收集箱' : 'Inbox',
    icon: <FolderInput size={13} />,
    disabled: disabled || sources.some(source => !source.relPath.length),
    onSelect: () => h.onAddToInbox(sources),
  })
  return items
}

export function buildReferenceChoices(sources: ReferenceSource[], h: CanvasContextActionHandlers): ContextMenuItem[] {
  return [canvasReferenceItem(sources, h), { type: 'divider', id: 'canvas-ref-div' }, ...buildTopicChildren(sources, h)]
}

export function buildCanvasBlankMenu(
  canvasX: number,
  canvasY: number,
  h: CanvasContextActionHandlers,
): ContextMenuItem[] {
  const { isZh, readOnly, onlyTodos } = h
  return [
    {
      id: 'canvas-topic',
      label: isZh ? '新建主题…' : 'New topic…',
      icon: <Hash size={14} />,
      disabled: readOnly,
      onSelect: () => h.onOpenModal({ kind: 'createTopic', point: { x: canvasX, y: canvasY } }),
    },
    {
      id: 'canvas-note',
      label: isZh ? '便笺' : 'Sticky note',
      icon: <StickyNote size={14} />,
      shortcut: isZh ? '双击' : 'Dbl-click',
      disabled: readOnly,
      onSelect: () => h.onCreateStickyNote(canvasX, canvasY),
    },
    {
      id: 'canvas-image',
      label: isZh ? '图片…' : 'Image card…',
      icon: <ImageIcon size={14} />,
      disabled: readOnly,
      onSelect: () => h.onOpenModal({ kind: 'pickMedia', mediaType: 'image', x: canvasX, y: canvasY }),
    },
    {
      id: 'canvas-video',
      label: isZh ? '视频…' : 'Video card…',
      icon: <Film size={14} />,
      disabled: readOnly,
      onSelect: () => h.onOpenModal({ kind: 'pickMedia', mediaType: 'video', x: canvasX, y: canvasY }),
    },
    {
      id: 'canvas-knowledge',
      label: isZh ? '知识库页面…' : 'Knowledge page…',
      icon: <BookOpen size={14} />,
      disabled: readOnly,
      onSelect: () => h.onOpenModal({ kind: 'pickKnowledge', x: canvasX, y: canvasY }),
    },
    { type: 'divider', id: 'canvas-div-1' },
    {
      id: 'canvas-only-todos',
      label: isZh ? '只看要做的' : 'Focus todos only',
      icon: <ListChecks size={14} />,
      shortcut: 'Shift T',
      checked: onlyTodos,
      onSelect: h.onToggleOnlyTodos,
    },
  ]
}

export function buildFolderContextMenu(
  folderId: string,
  relPath: string[],
  name: string,
  h: CanvasContextActionHandlers,
): ContextMenuItem[] {
  const external = externalMenuItems('folder', h.isZh, action =>
    h.onExternal({ folderId, relPath, kind: 'folder' }, action))
  const { isZh, readOnly, meta } = h
  const key = `${folderId}::${relPath.join('/')}`
  const nodeMeta = getNodeMeta(meta, key)
  const isRoot = relPath.length === 0

  return [
    {
      id: 'folder-focus',
      label: isZh ? '聚焦此文件夹' : 'Focus folder',
      icon: <Crosshair size={14} />,
      shortcut: 'Enter',
      onSelect: () => h.onFocusFolder(folderId, relPath, name),
    },
    {
      id: 'folder-expand-all',
      label: isZh ? '全部展开' : 'Expand all',
      icon: <UnfoldVertical size={14} />,
      shortcut: 'Shift+Tab',
      onSelect: () => h.onExpandAllFolder(folderId, relPath),
    },
    {
      id: 'folder-preview',
      label: isZh ? '预览' : 'Preview',
      icon: <Eye size={14} />,
      shortcut: isZh ? '空格' : 'Space',
      onSelect: () => h.onPreviewFolder(folderId, relPath, name),
    },
    ...(h.onShareVisibility ? [shareVisibilityMenu(isZh, nodeMeta.visibility, readOnly || h.pendingAnnotations.has(folderId),
      value => h.onShareVisibility?.({ folderId, relPath, kind: 'folder' }, value))] : []),
    external.open,
    ...external.other,
    { type: 'divider', id: 'f-div-1' },
    {
      id: 'folder-new',
      label: isZh ? '新建' : 'New',
      icon: <Plus size={14} />,
      disabled: readOnly,
      children: [
        ...createKinds.map(itemKind => ({
          id: 'new-' + itemKind,
          disabled: !h.canManageOriginals,
          label: (isZh ? '新建' : 'New ') + createLabel(itemKind, isZh),
          icon: itemKind === 'folder' ? <FolderPlus size={14} /> :
            itemKind === 'csv' || itemKind === 'xlsx' ? <Table2 size={14} /> :
              itemKind === 'txt' ? <FilePlus size={14} /> : <FileText size={14} />,
          onSelect: () => h.onCreateOriginal(folderId, relPath, itemKind),
        })),
        { type: 'divider', id: 'new-div' },
        {
          id: 'new-topic-from-folder',
          label: isZh ? '新建主题' : 'New topic',
          icon: <Hash size={14} />,
          onSelect: () => h.onOpenModal({ kind: 'createTopic', source: { folderId, relPath, kind: 'folder' } }),
        },
      ],
    },
    {
      id: 'folder-rename',
      disabled: true,
      label: isZh ? '重命名（受保护）' : 'Protected rename',
      icon: <Pencil size={14} />,
      shortcut: 'F2',

    },
    {
      id: 'folder-pin',
      label: nodeMeta.pinned ? (isZh ? '取消置顶' : 'Unpin') : (isZh ? '置顶' : 'Pin'),
      icon: <Pin size={14} />,
      checked: nodeMeta.pinned,
      disabled: readOnly,
      onSelect: () => h.onPatchNodeMeta(key, { pinned: !nodeMeta.pinned }),
    },
    {
      id: 'folder-note',
      label: nodeMeta.note ? (isZh ? '编辑备注…' : 'Edit note…') : (isZh ? '添加备注…' : 'Add note…'),
      icon: <StickyNote size={14} />,
      shortcut: 'E',
      disabled: readOnly || h.pendingAnnotations.has(folderId),
      onSelect: () => h.onOpenModal({ kind: 'editNote', source: { folderId, relPath, kind: 'folder' }, nodeKey: key, name, initialNote: nodeMeta.note }),
    },
    {
      id: 'folder-color',
      label: isZh ? '颜色' : 'Color',
      icon: <Palette size={14} />,
      disabled: readOnly || h.pendingAnnotations.has(folderId),
      children: buildColorChildren(nodeMeta.color, isZh, color => h.onOpenModal({
        kind: 'color', color, items: [{ folderId, relPath, kind: 'folder' }],
      }), isRoot),
    },
    {
      id: 'folder-order', requiresRoot: folderId,
      label: isZh ? '顺序与编号…' : 'Order and numbering…',
      icon: <ListOrdered size={14} />,
      disabled: readOnly || h.orderDisabled || meta.omittedOrderFolders?.includes(folderId) ||
        [...relPath, ''].some((_, i) => meta.nodeStyles[folderId + '::' + relPath.slice(0, i).join('/')]?.hidden),
      onSelect: () => h.onOrder(folderId, relPath),
    },
    {
      id: 'folder-batch-rename', requiresRoot: folderId,
      label: isZh ? '批量编号与改名…' : 'Batch numbering and rename…',
      icon: <Hash size={14} />,
      disabled: !h.canManageOriginals || readOnly || h.orderDisabled ||
        [...relPath, ''].some((_, i) => meta.nodeStyles[folderId + '::' + relPath.slice(0, i).join('/')]?.hidden),
      onSelect: () => h.onBatchRename(folderId, relPath, []),
    },
    {
      id: 'folder-save-template',
      label: isZh ? '存为文件夹模板…' : 'Save as folder template…',
      icon: <FolderPlus size={14} />,
      disabled: readOnly,
      onSelect: () =>
        h.onOpenModal({ kind: 'saveTemplate', folderId, relPath, defaultName: `${name}模板` }),
    },
    { type: 'divider', id: 'f-div-2' },
    {
      id: 'folder-link',
      label: isZh ? '连线到…' : 'Link to…',
      icon: <Link2 size={14} />,
      shortcut: 'L',
      disabled: readOnly,
      onSelect: () => h.onStartLinkFrom(folderId, relPath, 'folder', name),
    },
    {
      id: 'folder-pull-card',
      label: isZh ? '拉出卡片' : 'Pull out card',
      icon: <PanelTopOpen size={14} />,
      disabled: readOnly,
      onSelect: () => h.onPullFolderCard(folderId, relPath, name),
    },
    {
      id: 'folder-todo',
      label: isZh ? '待办' : 'Todo',
      icon: <ListChecks size={14} />,
      disabled: readOnly,
      children: [
        {
          id: 'folder-todo-add',
          label: isZh ? '加一件…' : 'Add todo…',
          icon: <Plus size={13} />,
          shortcut: 'T',
          onSelect: () => h.onAddLinkedTodo(folderId, relPath, 'folder'),
        },
      ],
    },
    canvasReferenceItem([{ folderId, relPath, kind: 'folder' }], h),
    {
      id: 'folder-topic',
      label: isZh ? '添加引用到主题' : 'Reference in topic',
      icon: <Link2 size={14} />,
      shortcut: 'R',
      disabled: readOnly,
      children: buildTopicChildren([{ folderId, relPath, kind: 'folder' }], h),
    },
    { type: 'divider', id: 'f-div-3' },
    ...external.copy,
    {
      id: 'folder-delivery',
      label: isZh ? '打包交付…' : 'Package delivery…',
      icon: <Package size={14} />,
      requiresRoot: folderId, disabled: readOnly || h.orderDisabled,
      onSelect: () => h.onOpenDelivery([{folderId,relPath,kind:'folder'}]),
    },
    { type: 'divider', id: 'f-div-4' },
    {
      id: 'folder-hide',
      label: nodeMeta.hidden
        ? (isZh ? '取消隐藏此文件夹' : 'Unhide folder')
        : (isZh ? '隐藏此文件夹' : 'Hide folder'),
      icon: <EyeOff size={14} />,
      disabled: readOnly || isRoot,
      onSelect: () => h.onPatchNodeMeta(key, { hidden: !nodeMeta.hidden }),
    },
    {
      id: 'folder-trash',
      label: isZh ? '移入回收站' : 'Move to Trash',
      icon: <Trash2 size={14} />,
      shortcut: '⌘⌫',
      danger: true,
      disabled: true,
    },
  ]
}

export function buildFileContextMenu(
  folderId: string,
  entry: HubDirEntry,
  h: CanvasContextActionHandlers,
): ContextMenuItem[] {
  const external = externalMenuItems('file', h.isZh, action =>
    h.onExternal({ folderId, relPath: entry.relPath, kind: 'file' }, action))
  const { isZh, readOnly, meta } = h
  const key = `${folderId}::${entry.relPath.join('/')}`
  const nodeMeta = getNodeMeta(meta, key)
  const parentKey = `${folderId}::${entry.relPath.slice(0, -1).join('/')}`

  const versionLabel =
    nodeMeta.versionStatus === 'final'
      ? (isZh ? '定稿' : 'Final')
      : nodeMeta.versionStatus === 'review'
        ? (isZh ? '送审' : 'Review')
        : nodeMeta.versionStatus === 'draft'
          ? (isZh ? '草稿' : 'Draft')
          : undefined

  const fileDestinations = (hint: 'copy' | 'move'): ContextMenuItem[] => h.moveTargets
    .filter(t => t.key !== parentKey)
    .map(t => ({
      id: `${hint}-${t.key}`,
      label: t.label,
      icon: <FileTypeIcon kind="folder" name={t.label} size={14} />,
      disabled: !h.canManageOriginals,
      onSelect: () => h.onMoveItem(folderId, entry.relPath, t.folderId, t.relPath, hint),
    }))

  const moveChildren = fileDestinations('move')
  const hideChildren: ContextMenuItem[] = [
    {
      id: 'hide-single',
      label: nodeMeta.hidden
        ? (isZh ? '取消隐藏这个文件' : 'Unhide this file')
        : (isZh ? '只隐藏这个文件' : 'Hide only this file'),
      onSelect: () => h.onPatchNodeMeta(key, { hidden: !nodeMeta.hidden }),
    },
  ]
  if (entry.ext) {
    const extLower = entry.ext.toLowerCase()
    const extHidden = meta.hiddenExts.includes(extLower)
    hideChildren.push({
      id: 'hide-ext',
      label: extHidden
        ? (isZh ? `取消隐藏所有 .${extLower} 文件` : `Unhide all .${extLower} files`)
        : (isZh ? `隐藏所有 .${extLower} 文件` : `Hide all .${extLower} files`),
      onSelect: () => h.onHideExt(extLower),
    })
  }

  return [
    ...(h.onShareVisibility ? [shareVisibilityMenu(isZh, nodeMeta.visibility, readOnly || h.pendingAnnotations.has(folderId),
      value => h.onShareVisibility?.({ folderId, relPath: entry.relPath, kind: 'file' }, value))] : []),
    external.open,
    {
      id: 'file-preview',
      label: isZh ? '预览' : 'Preview',
      icon: <Eye size={14} />,
      shortcut: isZh ? '空格' : 'Space',
      onSelect: () => h.onPreviewFile(folderId, entry),
    },
    ...external.other,
    { type: 'divider', id: 'file-div-1' },
    {
      id: 'file-rename',
      disabled: !h.canManageOriginals || (entry.sizeBytes ?? 0) > 64 * 1024 * 1024,
      label: isZh ? '重命名（受保护）' : 'Protected rename',
      icon: <Pencil size={14} />,
      shortcut: 'F2',
      onSelect: () => h.onOriginal('rename', folderId, entry),
    },
    {
      id: 'file-batch-rename', requiresRoot: folderId,
      label: isZh ? '批量编号与改名…' : 'Batch numbering and rename…',
      icon: <Hash size={14} />,
      disabled: !h.canManageOriginals || readOnly || h.orderDisabled || (entry.sizeBytes ?? 0) > 64 * 1024 * 1024,
      onSelect: () => h.onBatchRename(folderId, entry.relPath.slice(0, -1), [entry.name]),
    },
    {
      id: 'file-pin',
      label: nodeMeta.pinned ? (isZh ? '取消置顶' : 'Unpin') : (isZh ? '置顶' : 'Pin'),
      icon: <Pin size={14} />,
      checked: nodeMeta.pinned,
      disabled: readOnly,
      onSelect: () => h.onPatchNodeMeta(key, { pinned: !nodeMeta.pinned }),
    },
    {
      id: 'file-note',
      label: nodeMeta.note ? (isZh ? '编辑备注…' : 'Edit note…') : (isZh ? '添加备注…' : 'Add note…'),
      icon: <StickyNote size={14} />,
      shortcut: 'E',
      disabled: readOnly || h.pendingAnnotations.has(folderId),
      onSelect: () => h.onOpenModal({ kind: 'editNote', source: { folderId, relPath: entry.relPath, kind: 'file' }, nodeKey: key, name: entry.name, initialNote: nodeMeta.note }),
    },
    {
      id: 'file-color',
      label: isZh ? '颜色' : 'Color',
      icon: <Palette size={14} />,
      disabled: readOnly || h.pendingAnnotations.has(folderId),
      children: buildColorChildren(nodeMeta.color, isZh, color => h.onOpenModal({
        kind: 'color', color, items: [{ folderId, relPath: entry.relPath, kind: 'file' }],
      })),
    },
    {
      id: 'file-version',
      label: isZh ? '版本' : 'Version',
      icon: <Layers size={14} />,
      badge: versionLabel,
      children: [
        {
          id: 'ver-final',
          label: isZh ? '设为定稿' : 'Mark as Final',
          checked: nodeMeta.versionStatus === 'final',
          disabled: readOnly,
          onSelect: () => h.onPatchNodeMeta(key, { versionStatus: 'final' }),
        },
        {
          id: 'ver-review',
          label: isZh ? '标为送审' : 'Mark for Review',
          checked: nodeMeta.versionStatus === 'review',
          disabled: readOnly,
          onSelect: () => h.onPatchNodeMeta(key, { versionStatus: 'review' }),
        },
        {
          id: 'ver-draft',
          label: isZh ? '标为草稿' : 'Mark as Draft',
          checked: nodeMeta.versionStatus === 'draft',
          disabled: readOnly,
          onSelect: () => h.onPatchNodeMeta(key, { versionStatus: 'draft' }),
        },
        {
          id: 'ver-clear',
          label: isZh ? '清除状态' : 'Clear status',
          disabled: readOnly || !nodeMeta.versionStatus,
          onSelect: () => h.onPatchNodeMeta(key, { versionStatus: null }),
        },
        { type: 'divider', id: 'ver-div' },
        {
          id: 'ver-snapshot',
          label: isZh ? '存为受保护快照 / 建立版本组…' : 'Snapshot / Version group…',
          icon: <Layers size={13} />,
          onSelect: () => h.onOpenVersions(folderId),
        },
      ],
    },
    { type: 'divider', id: 'file-div-2' },
    {
      id: 'file-link',
      label: isZh ? '连线到…' : 'Link to…',
      icon: <Link2 size={14} />,
      shortcut: 'L',
      disabled: readOnly,
      onSelect: () => h.onStartLinkFrom(folderId, entry.relPath, 'file', entry.name),
    },
    {
      id: 'file-move',
      label: isZh ? '移动到' : 'Move to',
      icon: <ArrowRightLeft size={14} />,
      disabled: !h.canManageOriginals || moveChildren.length === 0,
      children: moveChildren,
    },
    {
      id: 'file-copy-to',
      label: isZh ? '复制到' : 'Copy to',
      icon: <Copy size={14} />,
      disabled: !h.canManageOriginals || !moveChildren.length,
      children: fileDestinations('copy'),
    },
    {
      id: 'file-contact',
      label: isZh ? '指派联系人' : 'Assign contact',
      icon: <UserPlus size={14} />,
      disabled: readOnly,
      onSelect: () => h.onAssignContact(folderId, entry),
    },
    {
      id: 'file-todo',
      label: isZh ? '待办' : 'Todo',
      icon: <ListChecks size={14} />,
      disabled: readOnly,
      children: [
        {
          id: 'file-todo-add',
          label: isZh ? '加一件…' : 'Add todo…',
          icon: <Plus size={13} />,
          shortcut: 'T',
          onSelect: () => h.onAddLinkedTodo(folderId, entry.relPath, 'file'),
        },
      ],
    },
    canvasReferenceItem([{ folderId, relPath: entry.relPath, kind: 'file' }], h),
    {
      id: 'file-topic',
      label: isZh ? '添加引用到主题' : 'Reference in topic',
      icon: <Link2 size={14} />,
      shortcut: 'R',
      disabled: readOnly,
      children: buildTopicChildren([{ folderId, relPath: entry.relPath, kind: 'file' }], h),
    },
    { type: 'divider', id: 'file-div-3' },
    ...external.copy,
    {
      id: 'file-delivery',
      label: isZh ? '打包交付…' : 'Package delivery…',
      icon: <Package size={14} />,
      requiresRoot: folderId, disabled: readOnly || h.orderDisabled,
      onSelect: () => h.onOpenDelivery([{folderId,relPath:entry.relPath,kind:'file'}]),
    },
    { type: 'divider', id: 'file-div-4' },
    {
      id: 'file-hide',
      label: isZh ? '隐藏' : 'Hide',
      icon: <EyeOff size={14} />,
      disabled: readOnly,
      children: hideChildren,
    },
    {
      id: 'file-trash',
      label: isZh ? '移入回收站' : 'Move to Trash',
      icon: <Trash2 size={14} />,
      shortcut: '⌘⌫',
      danger: true,
      disabled: !h.canManageOriginals || (entry.sizeBytes ?? 0) > 64 * 1024 * 1024,
      onSelect: () => h.onOriginal('trash', folderId, entry),
    },
  ]
}

export type SelectedCanvasItem = {
  folderId: string
  relPath: string[]
  name: string
  kind: 'folder' | 'file'
  key: string
}

export function buildBatchContextMenu(
  items: SelectedCanvasItem[],
  h: CanvasContextActionHandlers & {
    onBatchMove: (items: SelectedCanvasItem[], dstFolderId: string, dstRelPath: string[], dstLabel: string) => void
    onBatchCopy: (items: SelectedCanvasItem[], mode: 'name' | 'fullPath' | 'relativePath') => void
    onBatchPatchMeta: (keys: string[], patch: Partial<HubCanvasNodeMeta>) => void
  },
): ContextMenuItem[] {
  const { isZh, readOnly, meta } = h
  const keys = items.map(i => i.key)
  const movable = items.filter(i => i.relPath.length > 0)
  const unsupportedBatch = items.length > 100 || items.some(i => !i.relPath.length || i.kind !== 'file')
  const allPinned = keys.every(k => getNodeMeta(meta, k).pinned)

  const moveChildren: ContextMenuItem[] = h.moveTargets
    .filter(t => !movable.some(m => t.key === m.key || t.key.startsWith(`${m.key}/`)))
    .map(t => ({
      id: `batch-move-${t.key}`,
      label: t.label,
      icon: <FileTypeIcon kind="folder" name={t.label} size={14} />,
      disabled: !h.canManageOriginals || unsupportedBatch,
      onSelect: () => h.onBatchMove(movable, t.folderId, t.relPath, t.label),
    }))

  return [
    {
      id: 'batch-header',
      label: isZh ? `已选中 ${items.length} 项` : `${items.length} items selected`,
      icon: <Layers size={14} />,
      disabled: true,
    },
    { type: 'divider', id: 'batch-div-0' },
    {
      id: 'selection-batch-rename', requiresRoot: items[0]?.folderId,
      label: isZh ? '批量编号与改名…' : 'Batch numbering and rename…',
      icon: <Hash size={14} />,
      disabled: !h.canManageOriginals || h.orderDisabled || readOnly || unsupportedBatch ||
        items.some(item => item.folderId !== items[0]!.folderId ||
          JSON.stringify(item.relPath.slice(0,-1)) !== JSON.stringify(items[0]!.relPath.slice(0,-1))),
      onSelect: () => h.onBatchRename(items[0]!.folderId, items[0]!.relPath.slice(0,-1), items.map(i => i.name)),
    },
    {
      id: 'batch-delivery', requiresRoot: items[0]?.folderId,
      label: isZh ? '打包交付…' : 'Package delivery…',
      icon: <Package size={14} />,
      disabled: readOnly || h.orderDisabled || items.length > 100,
      onSelect: () => h.onOpenDelivery(items),
    },
    {
      id: 'batch-move',
      label: isZh ? `复制或移动到 (${items.length} 项)` : `Copy or move ${items.length} items to`,
      icon: <ArrowRightLeft size={14} />,
      disabled: !h.canManageOriginals || unsupportedBatch || moveChildren.length === 0,
      children: moveChildren,
    },
    {
      id: 'batch-pin',
      label: allPinned ? (isZh ? '批量取消置顶' : 'Unpin all') : (isZh ? '批量置顶' : 'Pin all'),
      icon: <Pin size={14} />,
      disabled: readOnly,
      onSelect: () => h.onBatchPatchMeta(keys, { pinned: !allPinned }),
    },
    {
      id: 'batch-color',
      label: isZh ? '批量设置颜色' : 'Set color for all',
      icon: <Palette size={14} />,
      disabled: readOnly || items.some(item => h.pendingAnnotations.has(item.folderId)),
      children: buildColorChildren(keys.some(k => meta.nodeStyles[k]?.color) ? 'mixed' : null, isZh,
        color => h.onOpenModal({ kind: 'color', color, items })),
    },
    canvasReferenceItem(items, h),
    {
      id: 'batch-topic',
      label: isZh ? '批量添加引用到主题' : 'Reference all in topic',
      icon: <Hash size={14} />,
      disabled: readOnly,
      children: buildTopicChildren(items, h),
    },
    { type: 'divider', id: 'batch-div-1' },
    {
      id: 'batch-copy-name',
      label: isZh ? `复制全部名称 (${items.length})` : `Copy ${items.length} names`,
      icon: <Copy size={14} />,
      shortcut: '⌘+C',
      onSelect: () => h.onBatchCopy(items, 'name'),
    },
    {
      id: 'batch-copy-path',
      label: isZh ? `复制全部路径 (${items.length})` : `Copy ${items.length} paths`,
      icon: <Copy size={14} />,
      onSelect: () => h.onBatchCopy(items, 'fullPath'),
    },
    {
      id: 'batch-copy-relative',
      label: isZh ? `复制全部相对路径 (${items.length})` : `Copy ${items.length} relative paths`,
      icon: <Copy size={14} />,
      onSelect: () => h.onBatchCopy(items, 'relativePath'),
    },
    { type: 'divider', id: 'batch-div-2' },
    {
      id: 'batch-hide',
      label: isZh ? `隐藏已选 ${movable.length} 项` : `Hide ${movable.length} items`,
      icon: <EyeOff size={14} />,
      disabled: readOnly || movable.length === 0,
      onSelect: () => h.onBatchPatchMeta(movable.map(m => m.key), { hidden: true }),
    },
    {
      id: 'batch-trash',
      label: isZh ? `批量移入回收站 (${movable.length})` : `Move ${movable.length} to Trash`,
      icon: <Trash2 size={14} />,
      shortcut: '⌘⌫',
      danger: true,
      disabled: true,
    },
  ]
}

export type CanvasModalState =
  | ColorChange
  | null
  | { kind: 'detached' }
  | { kind: 'editNote'; source: ReferenceSource; nodeKey: string; name: string; initialNote: string }
  | { kind: 'saveTemplate'; folderId: string; relPath: string[]; defaultName: string }
  | { kind: 'createTopic'; source?: ReferenceSource; point?: { x: number; y: number } }
  | { kind: 'pickMedia'; mediaType: 'image' | 'video'; x: number; y: number }
  | { kind: 'pickKnowledge'; x: number; y: number }

type CanvasActionModalProps = {
  verified: boolean
  panel: React.RefObject<HTMLDivElement | null>
  modal: Exclude<CanvasModalState, ColorChange>
  isZh: boolean
  knowledgePages: HubKnowledgePage[]
  mediaCandidates: Array<{ folderId: string; entry: HubDirEntry }>
  onClose: () => void
  onSaveNote: (nodeKey: string, note: string) => Promise<void | boolean>
  onSaveTemplate: (folderId: string, relPath: string[], templateName: string) => Promise<void>
  onCreateTopic: (name: string, source?: ReferenceSource) => Promise<void | boolean>
  onPinMediaCard: (mediaType: 'image' | 'video', folderId: string, entry: HubDirEntry, x: number, y: number) => Promise<void | boolean>
  draggingPage?: boolean
  onDragPage?: (id: string, transfer: DataTransfer) => void
  onEndPage?: () => void
  onPinKnowledgeCard: (page: HubKnowledgePage, x: number, y: number) => Promise<void | boolean>
}

export function CanvasActionModal({
  panel, modal, verified,
  isZh,
  knowledgePages,
  mediaCandidates,
  onClose,
  onSaveNote,
  onSaveTemplate,
  onCreateTopic,
  onPinMediaCard,
  onPinKnowledgeCard, draggingPage, onDragPage, onEndPage,
}: CanvasActionModalProps) {
  // 只记录实际输入。默认模板名仅作提示，原备注仅在未编辑时显示。
  const [draft, setDraft] = useState<string>()
  const pageLabels = versionLabels(knowledgePages.map(p=>({id:p.id,name:p.title})))
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    setError(null)
    setSubmitting(false)
    if (modal?.kind !== 'detached') setDraft(undefined)
  }, [modal])

  if (!modal) return null

  const text = draft ?? (modal.kind === 'editNote' ? modal.initialNote : '')
  const verifying = modal.kind === 'editNote' && !verified
  const invalidNote = modal.kind === 'editNote' && (Array.from(text.trim()).length > 4096 || text.includes('\0'))
  const submitted = text.trim() || (modal.kind === 'saveTemplate' ? modal.defaultName : '')

  const run = async (fn: () => Promise<void | boolean>) => {
    setSubmitting(true)
    setError(null)
    try {
      if (await fn() !== false) onClose()
      else if (modal.kind === 'editNote') setError(isZh ? '备注未保存' : 'Note was not saved')
    } catch (e) {
      const code = (e as { code?: string })?.code
      setError(
        code === 'TARGET_EXISTS'
          ? (isZh ? '同名文件或文件夹已存在，请换一个名称。' : 'Target already exists.')
          : (isZh ? '操作未完成，请检查目录权限或名称是否合法。' : 'Operation failed.'),
      )
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <div data-dragging-page={draggingPage || undefined} className={modal.kind === 'editNote' ? 'hub-modal-backdrop hub-note-backdrop' : 'hub-modal-backdrop'}
      onKeyDown={e => {
        if ((modal.kind === 'editNote' || modal.kind === 'detached') && e.key === 'Escape' && !e.nativeEvent.isComposing && e.keyCode !== 229 && !submitting) {
          e.stopPropagation()
          onClose()
        }
      }}
      onMouseDown={e => { if (e.target === e.currentTarget && !submitting) onClose() }}>
      <div className="hub-modal" ref={panel} tabIndex={-1} style={{ maxWidth: 440 }} role="dialog" aria-modal="true">
        <div className="hub-modal-header">
          <strong style={{ overflowWrap: 'anywhere', maxHeight: '20vh', overflow: 'auto' }}>
            {modal.kind === 'detached'
              ? (isZh ? '目标不可用，可复制下方草稿' : 'Target unavailable. You can copy the draft.')
              : modal.kind === 'editNote'
                ? (isZh ? `节点备注 · ${modal.name}` : `Note · ${modal.name}`)
                : modal.kind === 'saveTemplate'
                  ? (isZh ? '存为文件夹模板' : 'Save as Folder Template')
                  : modal.kind === 'createTopic'
                    ? (isZh ? '新建画布主题' : 'New Canvas Topic')
                      : modal.kind === 'pickMedia'
                        ? (modal.mediaType === 'image' ? (isZh ? '选择项目图片放到画布' : 'Pin Image to Canvas') : (isZh ? '选择项目视频放到画布' : 'Pin Video to Canvas'))
                        : (isZh ? '关联知识库页面到画布' : 'Pin Knowledge Page')}
          </strong>
          <button type="button" className="hub-icon-btn" aria-label={isZh ? '关闭' : 'Close'} onClick={onClose} disabled={submitting}>
            <X size={15} />
          </button>
        </div>

        <div className="hub-modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {modal.kind === 'detached' ? (
            <textarea className="hub-textarea" rows={4} readOnly autoFocus value={text} aria-label={isZh ? '未保存的草稿' : 'Unsaved draft'} />
          ) : modal.kind === 'pickMedia' ? (
            mediaCandidates.length === 0 ? (
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {isZh
                  ? `当前已展开的项目目录中暂未找到${modal.mediaType === 'image' ? '图片' : '视频'}文件，请先展开包含该素材的文件夹。`
                  : 'No media files found in expanded project folders.'}
              </p>
            ) : (
              <div className="hub-fp-list" style={{ maxHeight: 280, overflowY: 'auto' }}>
                {mediaCandidates.map(({ folderId, entry }) => (
                  <button
                    key={`${folderId}::${entry.relPath.join('/')}`}
                    type="button"
                    className="hub-fp-list-row"
                    disabled={submitting}
                    onClick={() => void run(() => onPinMediaCard(modal.mediaType, folderId, entry, modal.x, modal.y))}
                  >
                    <FileTypeIcon kind="file" name={entry.name} ext={entry.ext} size={18} />
                    <span className="hub-fp-list-name">{entry.name}</span>
                    <span className="hub-fp-list-meta">{entry.relPath.slice(0, -1).join('/')}</span>
                  </button>
                ))}
              </div>
            )
          ) : modal.kind === 'pickKnowledge' ? (
            knowledgePages.length === 0 ? (
              <p style={{ margin: 0, fontSize: 13, color: 'var(--muted)' }}>
                {isZh ? '知识库中暂无页面，可先在左侧「知识库」新建页面。' : 'No knowledge pages available yet.'}
              </p>
            ) : (
              <div className="hub-fp-list" style={{ maxHeight: 280, overflowY: 'auto' }}>
                {knowledgePages.map(page => (
                  <button
                    key={page.id}
                    type="button"
                    draggable={!!onDragPage && !submitting}
                    title={isZh ? '点选或拖到画布空白处' : 'Select or drag onto the blank canvas'}
                    onDragStart={e => onDragPage?.(page.id, e.dataTransfer)}
                    onDragEnd={onEndPage}
                    className="hub-fp-list-row"
                    disabled={submitting}
                    onClick={() => void run(() => onPinKnowledgeCard(page, modal.x, modal.y))}
                  >
                    <BookOpen size={15} style={{ color: 'var(--accent)', flexShrink: 0 }} />
                    <span className="hub-fp-list-name">{pageLabels.get(page.id)}</span>
                    <small className="hub-project-ellipsis">{page.content.slice(0,42)}</small>
                  </button>
                ))}
              </div>
            )
          ) : modal.kind === 'editNote' ? (
            <><textarea
              readOnly={verifying}
              aria-busy={verifying}
              aria-invalid={invalidNote}
              className="hub-textarea"
              autoFocus
              rows={4}
              aria-label={isZh ? '节点备注' : 'Node note'}
              value={text}
              placeholder={isZh ? '输入关于该文件或文件夹的说明、交付提醒或版本备注…' : 'Enter a note…'}
              onChange={e => { if (!verifying) setDraft(e.target.value) }}
            />
            {verifying && <small role="status">{isZh ? '正在核实原件…' : 'Verifying original…'}</small>}
            {invalidNote && <span role="alert">{isZh ? '备注最多 4096 个字符，不能包含空字符' : 'Use up to 4096 characters without null characters'}</span>}</>
          ) : (
            <input
              className="hub-input"
              autoFocus
              value={text}
              aria-label={modal.kind === 'saveTemplate' ? (isZh ? '输入文件夹模板名称' : 'Template name') : undefined}
              placeholder={
                modal.kind === 'saveTemplate'
                    ? modal.defaultName
                    : (isZh ? '例如：合同材料 / 交付归档 / 审批资料' : 'Topic name')
              }
              onChange={e => setDraft(e.target.value)}
              onKeyDown={e => {
                if (e.key === 'Enter' && !e.nativeEvent.isComposing && !submitting && submitted) {
                  e.preventDefault()
                  if (modal.kind === 'saveTemplate') {
                    void run(() => onSaveTemplate(modal.folderId, modal.relPath, submitted))
                  } else if (modal.kind === 'createTopic') {
                    void run(() => onCreateTopic(text.trim(), modal.source))
                  }
                }
              }}
            />
          )}

          {error && <div className="hub-alert hub-alert--danger" role="alert">{error}</div>}
        </div>

        {modal.kind !== 'pickMedia' && modal.kind !== 'pickKnowledge' && (
          <div className="hub-modal-footer">
            {modal.kind === 'editNote' && modal.initialNote && <button type="button" className="hub-btn"
              disabled={submitting || verifying} onClick={() => void run(() => onSaveNote(modal.nodeKey, ''))}>
              {isZh ? '清除备注' : 'Clear note'}
            </button>}
            <button type="button" className="hub-btn" onClick={onClose} disabled={submitting}>
              {isZh ? '取消' : 'Cancel'}
            </button>
              <button
                type="button"
                className="hub-btn hub-btn--primary"
                disabled={submitting || verifying || invalidNote || modal.kind === 'detached' || (modal.kind !== 'editNote' && !submitted)}
                onClick={() => {
                  if (modal.kind === 'editNote') {
                    void run(() => onSaveNote(modal.nodeKey, text.trim()))
                  } else if (modal.kind === 'saveTemplate') {
                    void run(() => onSaveTemplate(modal.folderId, modal.relPath, submitted))
                  } else if (modal.kind === 'createTopic') {
                    void run(() => onCreateTopic(text.trim(), modal.source))
                  }
                }}
              >
                {isZh ? '确定' : 'Save'}
              </button>
          </div>
        )}
      </div>
    </div>
  )
}
