import { useEffect, useState } from 'react'
import {
  ArrowRightLeft,
  BookOpen,
  Clock,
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
  X,
} from 'lucide-react'
import type {
  HubCanvasNodeMeta,
  HubCanvasTopic,
  HubDirEntry,
  HubKnowledgePage,
  HubLinkedFolder,
  HubProjectCanvasMeta,
} from '../bridge/hub'
import type { ContextMenuItem } from './ContextMenu'
import { FileTypeIcon } from './FileTypeIcon'

export type NodeColorSpec = {
  id: string
  zh: string
  en: string
  hex: string
}

export const NODE_COLORS: readonly NodeColorSpec[] = [
  { id: 'blue', zh: '蓝', en: 'Blue', hex: '#3b82f6' },
  { id: 'green', zh: '绿', en: 'Green', hex: '#22c55e' },
  { id: 'amber', zh: '琥珀', en: 'Amber', hex: '#f59e0b' },
  { id: 'orange', zh: '橙', en: 'Orange', hex: '#f97316' },
  { id: 'red', zh: '红', en: 'Red', hex: '#ef4444' },
  { id: 'pink', zh: '粉', en: 'Pink', hex: '#ec4899' },
  { id: 'purple', zh: '紫', en: 'Purple', hex: '#a855f7' },
  { id: 'indigo', zh: '靛蓝', en: 'Indigo', hex: '#6366f1' },
  { id: 'cyan', zh: '青', en: 'Cyan', hex: '#06b6d4' },
  { id: 'gray', zh: '灰', en: 'Gray', hex: '#64748b' },
]

export function getNodeColorHex(colorId: string | null | undefined): string | null {
  if (!colorId) return null
  return NODE_COLORS.find(c => c.id === colorId)?.hex ?? null
}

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
): { entries: HubDirEntry[]; sortMode: 'name' | 'timeline' | 'sequence' } {
  const parentMeta = getNodeMeta(meta, parentKey)
  const sortMode = parentMeta.sortMode ?? 'name'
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

export type CanvasContextActionHandlers = {
  isZh: boolean
  readOnly: boolean
  onlyTodos: boolean
  meta: HubProjectCanvasMeta
  projectFolders: HubLinkedFolder[]
  moveTargets: Array<{ folderId: string; relPath: string[]; label: string; key: string }>
  onToggleOnlyTodos: () => void
  onCreateStickyNote: (canvasX: number, canvasY: number) => void
  onOpenModal: (modal: CanvasModalState) => void
  onFocusFolder: (folderId: string, relPath: string[], name: string) => void
  onExpandAllFolder: (folderId: string, relPath: string[]) => void
  onPreviewFolder: (folderId: string, relPath: string[], name: string) => void
  onOpenFile: (folderId: string, relPath: string[]) => void
  onPreviewFile: (folderId: string, entry: HubDirEntry) => void
  onRevealFinder: (folderId: string, relPath: string[]) => void
  onProtectedRename: (folderId: string) => void
  onPatchNodeMeta: (key: string, patch: Partial<HubCanvasNodeMeta>) => void
  onStartLinkFrom: (key: string, label: string) => void
  onPullFolderCard: (folderId: string, relPath: string[], name: string) => void
  onMoveItem: (
    srcFolderId: string,
    srcRelPath: string[],
    dstFolderId: string,
    dstRelPath: string[],
    dstLabel: string,
  ) => void
  onAddToTopic: (topicId: string, itemKey: string) => void
  onAddToInbox: (title: string, note: string) => void
  onCopyText: (folderId: string, relPath: string[], mode: 'name' | 'fullPath') => void
  onOpenDelivery: () => void
  onOpenVersions: (folderId: string) => void
  onHideExt: (ext: string) => void
}

function buildColorChildren(
  current: string | null,
  isZh: boolean,
  onPick: (color: string | null) => void,
): ContextMenuItem[] {
  const list: ContextMenuItem[] = NODE_COLORS.map(c => ({
    id: `color-${c.id}`,
    label: isZh ? c.zh : c.en,
    swatch: c.hex,
    checked: current === c.id,
    onSelect: () => onPick(c.id),
  }))
  if (current) {
    list.push({ type: 'divider', id: 'color-div' })
    list.push({
      id: 'color-clear',
      label: isZh ? '清除颜色' : 'Clear color',
      icon: <X size={13} />,
      onSelect: () => onPick(null),
    })
  }
  return list
}

function buildTopicChildren(
  itemKey: string,
  itemName: string,
  topics: HubCanvasTopic[],
  isZh: boolean,
  readOnly: boolean,
  onNewTopic: () => void,
  onAddToTopic: (topicId: string, key: string) => void,
  onAddToInbox: (title: string, note: string) => void,
): ContextMenuItem[] {
  const items: ContextMenuItem[] = [
    {
      id: 'topic-new',
      label: isZh ? '新建主题…' : 'New topic…',
      icon: <Plus size={13} />,
      disabled: readOnly,
      onSelect: onNewTopic,
    },
  ]
  if (topics.length > 0) {
    items.push({ type: 'divider', id: 'topic-div-1' })
    for (const topic of topics) {
      const exists = topic.itemKeys.includes(itemKey)
      items.push({
        id: `topic-${topic.id}`,
        label: topic.name,
        icon: <Hash size={13} style={{ color: topic.color || 'var(--accent)' }} />,
        checked: exists,
        disabled: readOnly,
        onSelect: () => onAddToTopic(topic.id, itemKey),
      })
    }
  }
  items.push({ type: 'divider', id: 'topic-div-2' })
  items.push({
    id: 'topic-inbox',
    label: isZh ? '收集箱' : 'Inbox',
    icon: <FolderInput size={13} style={{ color: '#38bdf8' }} />,
    disabled: readOnly,
    onSelect: () => onAddToInbox(itemName, isZh ? '来自画布右键加入收集箱' : 'Added from canvas'),
  })
  return items
}

export function buildCanvasBlankMenu(
  canvasX: number,
  canvasY: number,
  h: CanvasContextActionHandlers,
): ContextMenuItem[] {
  const { isZh, readOnly, onlyTodos } = h
  return [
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
  const { isZh, readOnly, meta } = h
  const key = `${folderId}::${relPath.join('/')}`
  const nodeMeta = getNodeMeta(meta, key)
  const isRoot = relPath.length === 0
  const parentKey = isRoot ? '' : `${folderId}::${relPath.slice(0, -1).join('/')}`

  const moveChildren: ContextMenuItem[] = h.moveTargets
    .filter(t => t.key !== key && !t.key.startsWith(`${key}/`))
    .map(t => ({
      id: `move-${t.key}`,
      label: t.label,
      icon: <FileTypeIcon kind="folder" name={t.label} size={14} />,
      disabled: readOnly || isRoot || t.key === parentKey,
      onSelect: () => h.onMoveItem(folderId, relPath, t.folderId, t.relPath, t.label),
    }))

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
    {
      id: 'folder-reveal',
      label: isZh ? '在访达中显示' : 'Reveal in Finder',
      icon: <FolderOpen size={14} />,
      onSelect: () => h.onRevealFinder(folderId, relPath),
    },
    { type: 'divider', id: 'f-div-1' },
    {
      id: 'folder-new',
      label: isZh ? '新建' : 'New',
      icon: <Plus size={14} />,
      disabled: readOnly,
      children: [
        {
          id: 'new-folder',
          label: isZh ? '新建文件夹' : 'New folder',
          icon: <FolderPlus size={14} />,
          onSelect: () => h.onOpenModal({ kind: 'createItem', folderId, parentRelPath: relPath, itemKind: 'folder' }),
        },
        {
          id: 'new-md',
          label: isZh ? '新建 Markdown 文档' : 'New Markdown (.md)',
          icon: <FileText size={14} />,
          onSelect: () => h.onOpenModal({ kind: 'createItem', folderId, parentRelPath: relPath, itemKind: 'md' }),
        },
        {
          id: 'new-csv',
          label: isZh ? '新建表格 (CSV)' : 'New table (.csv)',
          icon: <Table2 size={14} />,
          onSelect: () => h.onOpenModal({ kind: 'createItem', folderId, parentRelPath: relPath, itemKind: 'csv' }),
        },
        {
          id: 'new-txt',
          label: isZh ? '新建文本文档' : 'New text file (.txt)',
          icon: <FilePlus size={14} />,
          onSelect: () => h.onOpenModal({ kind: 'createItem', folderId, parentRelPath: relPath, itemKind: 'txt' }),
        },
        { type: 'divider', id: 'new-div' },
        {
          id: 'new-topic-from-folder',
          label: isZh ? '新建主题' : 'New topic',
          icon: <Hash size={14} />,
          onSelect: () => h.onOpenModal({ kind: 'createTopic', initialItemKey: key }),
        },
      ],
    },
    {
      id: 'folder-rename',
      label: isZh ? '重命名（受保护）' : 'Protected rename',
      icon: <Pencil size={14} />,
      shortcut: 'F2',
      onSelect: () => h.onProtectedRename(folderId),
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
      disabled: readOnly,
      onSelect: () => h.onOpenModal({ kind: 'editNote', nodeKey: key, name, initialNote: nodeMeta.note }),
    },
    {
      id: 'folder-color',
      label: isZh ? '颜色' : 'Color',
      icon: <Palette size={14} />,
      disabled: readOnly,
      children: buildColorChildren(nodeMeta.color, isZh, color => h.onPatchNodeMeta(key, { color })),
    },
    {
      id: 'folder-timeline',
      label: isZh ? '按时间线排' : 'Sort by timeline',
      icon: <Clock size={14} />,
      checked: nodeMeta.sortMode === 'timeline',
      disabled: readOnly,
      onSelect: () =>
        h.onPatchNodeMeta(key, { sortMode: nodeMeta.sortMode === 'timeline' ? 'name' : 'timeline' }),
    },
    {
      id: 'folder-order',
      label: isZh ? '顺序' : 'Order',
      icon: <ListOrdered size={14} />,
      disabled: readOnly,
      children: [
        {
          id: 'order-name',
          label: isZh ? '默认名称排序' : 'Default (Name)',
          checked: !nodeMeta.sortMode || nodeMeta.sortMode === 'name',
          onSelect: () => h.onPatchNodeMeta(key, { sortMode: 'name' }),
        },
        {
          id: 'order-timeline',
          label: isZh ? '按时间线排（最新在前）' : 'Timeline (Newest first)',
          checked: nodeMeta.sortMode === 'timeline',
          onSelect: () => h.onPatchNodeMeta(key, { sortMode: 'timeline' }),
        },
        {
          id: 'order-seq',
          label: isZh ? '按顺序编号显示 (01, 02…)' : 'Numbered sequence (01, 02…)',
          checked: nodeMeta.sortMode === 'sequence',
          onSelect: () => h.onPatchNodeMeta(key, { sortMode: 'sequence' }),
        },
      ],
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
      onSelect: () => h.onStartLinkFrom(key, name),
    },
    {
      id: 'folder-pull-card',
      label: isZh ? '拉出卡片' : 'Pull out card',
      icon: <PanelTopOpen size={14} />,
      disabled: readOnly,
      onSelect: () => h.onPullFolderCard(folderId, relPath, name),
    },
    ...(isRoot
      ? []
      : [
          {
            id: 'folder-move',
            label: isZh ? '移动到' : 'Move to',
            icon: <ArrowRightLeft size={14} />,
            disabled: readOnly || moveChildren.length === 0,
            children: moveChildren,
          } satisfies ContextMenuItem,
        ]),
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
          onSelect: () => h.onOpenModal({ kind: 'addTodo', refName: name }),
        },
      ],
    },
    {
      id: 'folder-topic',
      label: isZh ? '添加到主题' : 'Add to topic',
      icon: <Hash size={14} />,
      disabled: readOnly,
      children: buildTopicChildren(
        key,
        name,
        meta.topics,
        isZh,
        readOnly,
        () => h.onOpenModal({ kind: 'createTopic', initialItemKey: key }),
        h.onAddToTopic,
        h.onAddToInbox,
      ),
    },
    { type: 'divider', id: 'f-div-3' },
    {
      id: 'folder-copy-name',
      label: isZh ? '复制名称' : 'Copy name',
      icon: <Copy size={14} />,
      shortcut: '⌘+C',
      onSelect: () => h.onCopyText(folderId, relPath, 'name'),
    },
    {
      id: 'folder-copy-path',
      label: isZh ? '复制路径' : 'Copy path',
      icon: <Copy size={14} />,
      onSelect: () => h.onCopyText(folderId, relPath, 'fullPath'),
    },
    {
      id: 'folder-delivery',
      label: isZh ? '打包交付…' : 'Package delivery…',
      icon: <Package size={14} />,
      onSelect: h.onOpenDelivery,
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
      disabled: readOnly || isRoot,
      onSelect: () =>
        h.onOpenModal({
          kind: 'confirmTrash',
          items: [{ folderId, relPath, name, isFolder: true }],
        }),
    },
  ]
}

export function buildFileContextMenu(
  folderId: string,
  entry: HubDirEntry,
  h: CanvasContextActionHandlers,
): ContextMenuItem[] {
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

  const moveChildren: ContextMenuItem[] = h.moveTargets
    .filter(t => t.key !== parentKey)
    .map(t => ({
      id: `move-${t.key}`,
      label: t.label,
      icon: <FileTypeIcon kind="folder" name={t.label} size={14} />,
      disabled: readOnly,
      onSelect: () => h.onMoveItem(folderId, entry.relPath, t.folderId, t.relPath, t.label),
    }))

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
    {
      id: 'file-open',
      label: isZh ? '打开' : 'Open',
      icon: <FolderOpen size={14} />,
      shortcut: 'Enter',
      onSelect: () => h.onOpenFile(folderId, entry.relPath),
    },
    {
      id: 'file-preview',
      label: isZh ? '预览' : 'Preview',
      icon: <Eye size={14} />,
      shortcut: isZh ? '空格' : 'Space',
      onSelect: () => h.onPreviewFile(folderId, entry),
    },
    {
      id: 'file-reveal',
      label: isZh ? '在访达中显示' : 'Reveal in Finder',
      icon: <FolderOpen size={14} />,
      onSelect: () => h.onRevealFinder(folderId, entry.relPath),
    },
    { type: 'divider', id: 'file-div-1' },
    {
      id: 'file-rename',
      label: isZh ? '重命名（受保护）' : 'Protected rename',
      icon: <Pencil size={14} />,
      shortcut: 'F2',
      onSelect: () => h.onProtectedRename(folderId),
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
      disabled: readOnly,
      onSelect: () => h.onOpenModal({ kind: 'editNote', nodeKey: key, name: entry.name, initialNote: nodeMeta.note }),
    },
    {
      id: 'file-color',
      label: isZh ? '颜色' : 'Color',
      icon: <Palette size={14} />,
      disabled: readOnly,
      children: buildColorChildren(nodeMeta.color, isZh, color => h.onPatchNodeMeta(key, { color })),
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
      onSelect: () => h.onStartLinkFrom(key, entry.name),
    },
    {
      id: 'file-move',
      label: isZh ? '移动到' : 'Move to',
      icon: <ArrowRightLeft size={14} />,
      disabled: readOnly || moveChildren.length === 0,
      children: moveChildren,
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
          onSelect: () => h.onOpenModal({ kind: 'addTodo', refName: entry.name }),
        },
      ],
    },
    {
      id: 'file-topic',
      label: isZh ? '添加到主题' : 'Add to topic',
      icon: <Hash size={14} />,
      disabled: readOnly,
      children: buildTopicChildren(
        key,
        entry.name,
        meta.topics,
        isZh,
        readOnly,
        () => h.onOpenModal({ kind: 'createTopic', initialItemKey: key }),
        h.onAddToTopic,
        h.onAddToInbox,
      ),
    },
    { type: 'divider', id: 'file-div-3' },
    {
      id: 'file-copy-name',
      label: isZh ? '复制名称' : 'Copy name',
      icon: <Copy size={14} />,
      shortcut: '⌘+C',
      onSelect: () => h.onCopyText(folderId, entry.relPath, 'name'),
    },
    {
      id: 'file-copy-path',
      label: isZh ? '复制路径' : 'Copy path',
      icon: <Copy size={14} />,
      onSelect: () => h.onCopyText(folderId, entry.relPath, 'fullPath'),
    },
    {
      id: 'file-delivery',
      label: isZh ? '打包交付…' : 'Package delivery…',
      icon: <Package size={14} />,
      onSelect: h.onOpenDelivery,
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
      disabled: readOnly,
      onSelect: () =>
        h.onOpenModal({
          kind: 'confirmTrash',
          items: [{ folderId, relPath: entry.relPath, name: entry.name, isFolder: false }],
        }),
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
    onBatchCopy: (items: SelectedCanvasItem[], mode: 'name' | 'fullPath') => void
    onBatchPatchMeta: (keys: string[], patch: Partial<HubCanvasNodeMeta>) => void
    onBatchAddToTopic: (topicId: string, keys: string[]) => void
    onBatchAddToInbox: (items: SelectedCanvasItem[]) => void
  },
): ContextMenuItem[] {
  const { isZh, readOnly, meta } = h
  const keys = items.map(i => i.key)
  const movable = items.filter(i => i.relPath.length > 0)
  const allPinned = keys.every(k => getNodeMeta(meta, k).pinned)

  const moveChildren: ContextMenuItem[] = h.moveTargets
    .filter(t => !movable.some(m => t.key === m.key || t.key.startsWith(`${m.key}/`)))
    .map(t => ({
      id: `batch-move-${t.key}`,
      label: t.label,
      icon: <FileTypeIcon kind="folder" name={t.label} size={14} />,
      disabled: readOnly || movable.length === 0,
      onSelect: () => h.onBatchMove(movable, t.folderId, t.relPath, t.label),
    }))

  const topicChildren: ContextMenuItem[] = [
    ...meta.topics.map(topic => ({
      id: `batch-topic-${topic.id}`,
      label: topic.name,
      icon: <Hash size={13} style={{ color: topic.color || 'var(--accent)' }} />,
      disabled: readOnly,
      onSelect: () => h.onBatchAddToTopic(topic.id, keys),
    })),
    ...(meta.topics.length > 0 ? [{ type: 'divider' as const, id: 'batch-topic-div' }] : []),
    {
      id: 'batch-topic-inbox',
      label: isZh ? '收集箱' : 'Inbox',
      icon: <FolderInput size={13} style={{ color: '#38bdf8' }} />,
      disabled: readOnly,
      onSelect: () => h.onBatchAddToInbox(items),
    },
  ]

  return [
    {
      id: 'batch-header',
      label: isZh ? `已选中 ${items.length} 项` : `${items.length} items selected`,
      icon: <Layers size={14} />,
      disabled: true,
    },
    { type: 'divider', id: 'batch-div-0' },
    {
      id: 'batch-move',
      label: isZh ? `移动到 (${movable.length} 项)` : `Move ${movable.length} items to`,
      icon: <ArrowRightLeft size={14} />,
      disabled: readOnly || movable.length === 0 || moveChildren.length === 0,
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
      disabled: readOnly,
      children: buildColorChildren(null, isZh, color => h.onBatchPatchMeta(keys, { color })),
    },
    {
      id: 'batch-topic',
      label: isZh ? '批量添加到主题' : 'Add all to topic',
      icon: <Hash size={14} />,
      disabled: readOnly,
      children: topicChildren,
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
      disabled: readOnly || movable.length === 0,
      onSelect: () =>
        h.onOpenModal({
          kind: 'confirmTrash',
          items: movable.map(m => ({
            folderId: m.folderId,
            relPath: m.relPath,
            name: m.name,
            isFolder: m.kind === 'folder',
          })),
        }),
    },
  ]
}

export type CanvasModalState =
  | null
  | { kind: 'createItem'; folderId: string; parentRelPath: string[]; itemKind: 'folder' | 'txt' | 'md' | 'csv' }
  | { kind: 'editNote'; nodeKey: string; name: string; initialNote: string }
  | { kind: 'saveTemplate'; folderId: string; relPath: string[]; defaultName: string }
  | { kind: 'createTopic'; initialItemKey?: string }
  | { kind: 'addTodo'; refName: string }
  | { kind: 'pickMedia'; mediaType: 'image' | 'video'; x: number; y: number }
  | { kind: 'pickKnowledge'; x: number; y: number }
  | { kind: 'confirmTrash'; items: Array<{ folderId: string; relPath: string[]; name: string; isFolder: boolean }> }

type CanvasActionModalProps = {
  modal: CanvasModalState
  isZh: boolean
  knowledgePages: HubKnowledgePage[]
  mediaCandidates: Array<{ folderId: string; entry: HubDirEntry }>
  onClose: () => void
  onCreateItem: (folderId: string, parentRelPath: string[], kind: 'folder' | 'txt' | 'md' | 'csv', name: string) => Promise<void>
  onSaveNote: (nodeKey: string, note: string) => Promise<void>
  onSaveTemplate: (folderId: string, relPath: string[], templateName: string) => Promise<void>
  onCreateTopic: (name: string, initialItemKey?: string) => Promise<void>
  onAddTodo: (title: string) => Promise<void>
  onPinMediaCard: (mediaType: 'image' | 'video', folderId: string, entry: HubDirEntry, x: number, y: number) => Promise<void>
  onPinKnowledgeCard: (page: HubKnowledgePage, x: number, y: number) => Promise<void>
  onConfirmTrash: (items: Array<{ folderId: string; relPath: string[]; name: string; isFolder: boolean }>) => Promise<void>
}

export function CanvasActionModal({
  modal,
  isZh,
  knowledgePages,
  mediaCandidates,
  onClose,
  onCreateItem,
  onSaveNote,
  onSaveTemplate,
  onCreateTopic,
  onAddTodo,
  onPinMediaCard,
  onPinKnowledgeCard,
  onConfirmTrash,
}: CanvasActionModalProps) {
  const [text, setText] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    setError(null)
    setSubmitting(false)
    if (!modal) {
      setText('')
      return
    }
    if (modal.kind === 'editNote') setText(modal.initialNote)
    else if (modal.kind === 'saveTemplate') setText(modal.defaultName)
    else if (modal.kind === 'addTodo') setText(isZh ? `处理「${modal.refName}」` : `Review ${modal.refName}`)
    else setText('')
  }, [modal, isZh])

  if (!modal) return null

  const run = async (fn: () => Promise<void>) => {
    setSubmitting(true)
    setError(null)
    try {
      await fn()
      onClose()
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
    <div className="hub-modal-backdrop" onMouseDown={e => { if (e.target === e.currentTarget && !submitting) onClose() }}>
      <div className="hub-modal" style={{ maxWidth: 440 }} role="dialog" aria-modal="true">
        <div className="hub-modal-header">
          <strong>
            {modal.kind === 'createItem'
              ? modal.itemKind === 'folder'
                ? (isZh ? '新建文件夹' : 'New Folder')
                : modal.itemKind === 'md'
                  ? (isZh ? '新建 Markdown 文档' : 'New Markdown')
                  : modal.itemKind === 'csv'
                    ? (isZh ? '新建表格 (CSV)' : 'New CSV')
                    : (isZh ? '新建文本文档' : 'New Text File')
              : modal.kind === 'editNote'
                ? (isZh ? `节点备注 · ${modal.name}` : `Note · ${modal.name}`)
                : modal.kind === 'saveTemplate'
                  ? (isZh ? '存为文件夹模板' : 'Save as Folder Template')
                  : modal.kind === 'createTopic'
                    ? (isZh ? '新建画布主题' : 'New Canvas Topic')
                    : modal.kind === 'addTodo'
                      ? (isZh ? '添加关联待办' : 'Add Linked Todo')
                      : modal.kind === 'pickMedia'
                        ? (modal.mediaType === 'image' ? (isZh ? '选择项目图片放到画布' : 'Pin Image to Canvas') : (isZh ? '选择项目视频放到画布' : 'Pin Video to Canvas'))
                        : modal.kind === 'pickKnowledge'
                          ? (isZh ? '关联知识库页面到画布' : 'Pin Knowledge Page')
                          : (isZh ? '确认移入系统废纸篓' : 'Move to Trash')}
          </strong>
          <button type="button" className="hub-icon-btn" onClick={onClose} disabled={submitting}>
            <X size={15} />
          </button>
        </div>

        <div className="hub-modal-body" style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          {modal.kind === 'confirmTrash' ? (
            <>
              <p style={{ margin: 0, fontSize: 13.5, lineHeight: 1.6 }}>
                {modal.items.length === 1
                  ? (isZh
                      ? `确定将${modal.items[0]!.isFolder ? '文件夹' : '文件'}「${modal.items[0]!.name}」移入 macOS 废纸篓吗？`
                      : `Move "${modal.items[0]!.name}" to Trash?`)
                  : (isZh
                      ? `确定将已选中的 ${modal.items.length} 个项目移入 macOS 废纸篓吗？`
                      : `Move ${modal.items.length} selected items to Trash?`)}
              </p>
              {modal.items.length > 1 && (
                <ul style={{ margin: 0, paddingLeft: 18, maxHeight: 140, overflowY: 'auto', fontSize: 12, color: 'var(--muted)' }}>
                  {modal.items.slice(0, 12).map(it => (
                    <li key={`${it.folderId}::${it.relPath.join('/')}`}>{it.name}</li>
                  ))}
                  {modal.items.length > 12 && (
                    <li>{isZh ? `…等共 ${modal.items.length} 项` : `…and ${modal.items.length - 12} more`}</li>
                  )}
                </ul>
              )}
              <p style={{ margin: 0, fontSize: 12, color: 'var(--muted)' }}>
                {isZh
                  ? '此操作不会永久删除文件，您随时可以在系统废纸篓中还原。'
                  : 'This moves items to Trash and can be restored anytime.'}
              </p>
            </>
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
                    className="hub-fp-list-row"
                    disabled={submitting}
                    onClick={() => void run(() => onPinKnowledgeCard(page, modal.x, modal.y))}
                  >
                    <BookOpen size={15} style={{ color: 'var(--accent)', flexShrink: 0 }} />
                    <span className="hub-fp-list-name">{page.title}</span>
                  </button>
                ))}
              </div>
            )
          ) : modal.kind === 'editNote' ? (
            <textarea
              className="hub-textarea"
              autoFocus
              rows={4}
              value={text}
              placeholder={isZh ? '输入关于该文件或文件夹的说明、交付提醒或版本备注…' : 'Enter a note…'}
              onChange={e => setText(e.target.value)}
            />
          ) : (
            <input
              className="hub-input"
              autoFocus
              value={text}
              placeholder={
                modal.kind === 'createItem'
                  ? (isZh ? '输入名称（无需包含路径分隔符）' : 'Enter name')
                  : modal.kind === 'saveTemplate'
                    ? (isZh ? '输入文件夹模板名称' : 'Template name')
                    : modal.kind === 'createTopic'
                      ? (isZh ? '例如：合同材料 / 交付归档 / 审批资料' : 'Topic name')
                      : (isZh ? '输入待办标题' : 'Todo title')
              }
              onChange={e => setText(e.target.value)}
              onKeyDown={e => {
                if (e.key === 'Enter' && !e.nativeEvent.isComposing && text.trim()) {
                  e.preventDefault()
                  if (modal.kind === 'createItem') {
                    void run(() => onCreateItem(modal.folderId, modal.parentRelPath, modal.itemKind, text.trim()))
                  } else if (modal.kind === 'saveTemplate') {
                    void run(() => onSaveTemplate(modal.folderId, modal.relPath, text.trim()))
                  } else if (modal.kind === 'createTopic') {
                    void run(() => onCreateTopic(text.trim(), modal.initialItemKey))
                  } else if (modal.kind === 'addTodo') {
                    void run(() => onAddTodo(text.trim()))
                  }
                }
              }}
            />
          )}

          {error && <div className="hub-alert hub-alert--danger" role="alert">{error}</div>}
        </div>

        {modal.kind !== 'pickMedia' && modal.kind !== 'pickKnowledge' && (
          <div className="hub-modal-footer">
            <button type="button" className="hub-btn" onClick={onClose} disabled={submitting}>
              {isZh ? '取消' : 'Cancel'}
            </button>
            {modal.kind === 'confirmTrash' ? (
              <button
                type="button"
                className="hub-btn hub-btn--danger"
                disabled={submitting}
                onClick={() => void run(() => onConfirmTrash(modal.items))}
              >
                <Trash2 size={14} />
                <span>
                  {modal.items.length > 1
                    ? (isZh ? `确认移入回收站 (${modal.items.length})` : `Move ${modal.items.length} to Trash`)
                    : (isZh ? '确认移入回收站' : 'Move to Trash')}
                </span>
              </button>
            ) : (
              <button
                type="button"
                className="hub-btn hub-btn--primary"
                disabled={submitting || (modal.kind !== 'editNote' && !text.trim())}
                onClick={() => {
                  if (modal.kind === 'createItem') {
                    void run(() => onCreateItem(modal.folderId, modal.parentRelPath, modal.itemKind, text.trim()))
                  } else if (modal.kind === 'editNote') {
                    void run(() => onSaveNote(modal.nodeKey, text.trim()))
                  } else if (modal.kind === 'saveTemplate') {
                    void run(() => onSaveTemplate(modal.folderId, modal.relPath, text.trim()))
                  } else if (modal.kind === 'createTopic') {
                    void run(() => onCreateTopic(text.trim(), modal.initialItemKey))
                  } else if (modal.kind === 'addTodo') {
                    void run(() => onAddTodo(text.trim()))
                  }
                }}
              >
                {isZh ? '确定' : 'Save'}
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  )
}
