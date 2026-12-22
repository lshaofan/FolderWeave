import { useEffect, useMemo, useRef, useState, type ChangeEvent, type ReactNode } from 'react'
import {
  BookOpen,
  ChevronDown,
  ChevronRight,
  Download,
  Eye,
  FilePlus2,
  FileText,
  History,
  Home,
  LayoutGrid,
  List,
  Maximize2,
  Minimize2,
  PanelLeftClose,
  PanelLeftOpen,
  Pencil,
  Plus,
  RotateCcw,
  Save,
  Sparkles,
  Star,
  Trash2,
  Upload,
} from 'lucide-react'
import type {
  HubKnowledgeInput,
  HubKnowledgePage,
  HubState,
} from '../bridge/hub'

export type KnowledgeViewProps = {
  state: HubState
  readOnly: boolean
  suspended?: boolean
  language: 'zh' | 'en'
  onUpsertPage: (input: HubKnowledgeInput) => Promise<void>
  onTrashPage: (pageId: string, restore: boolean) => Promise<void>
  onDeletePage: (pageId: string) => Promise<void>
  onRestoreVersion: (pageId: string, versionId: string) => Promise<void>
  onSeedSamples: () => Promise<void>
}

type HomeTab = 'recent' | 'all' | 'favorite'
type HomeLayout = 'card' | 'list'
type OutlineHeading = {
  id: string
  level: 1 | 2 | 3
  text: string
  lineIndex: number
}

const ICON_CHOICES = ['📄', '📝', '📘', '📐', '🏗️', '📋', '💡', '✅', '📊', '🗂️', '🔒', '⭐']
const COVER_PRESETS: ReadonlyArray<{ id: string; label: string; bg: string }> = [
  { id: 'slate', label: '素灰', bg: 'linear-gradient(120deg, #dde3ee 0%, #eef2f8 100%)' },
  { id: 'indigo', label: '靛青', bg: 'linear-gradient(120deg, #4654c8 0%, #7d8be8 100%)' },
  { id: 'pine', label: '松青', bg: 'linear-gradient(120deg, #226b5c 0%, #5ea898 100%)' },
  { id: 'warm', label: '纸墨', bg: 'linear-gradient(120deg, #8c5a20 0%, #d4a96a 100%)' },
]

const MS_PER_DAY = 86_400_000
const TRASH_RETENTION_DAYS = 30

function formatTimestamp(ts: number): string {
  if (!ts) return ''
  const ms = ts < 1e12 ? ts * 1000 : ts
  const d = new Date(ms)
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  const h = String(d.getHours()).padStart(2, '0')
  const min = String(d.getMinutes()).padStart(2, '0')
  return `${d.getFullYear()}-${m}-${day} ${h}:${min}`
}

function parseOutline(content: string): OutlineHeading[] {
  const lines = content.split('\n')
  const headings: OutlineHeading[] = []
  let inFence = false
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i] ?? ''
    if (/^\s*```/.test(line)) {
      inFence = !inFence
      continue
    }
    if (inFence) continue
    const match = /^(#{1,3})\s+(.+?)\s*$/.exec(line)
    if (match) {
      const hashes = match[1] ?? '#'
      const text = match[2] ?? ''
      headings.push({
        id: `heading-${i}`,
        level: Math.min(3, hashes.length) as 1 | 2 | 3,
        text,
        lineIndex: i,
      })
    }
  }
  return headings
}

function downloadTextFile(filename: string, content: string) {
  const blob = new Blob([content], { type: 'text/markdown;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = filename
  document.body.appendChild(link)
  link.click()
  document.body.removeChild(link)
  URL.revokeObjectURL(url)
}

function renderInlineMarkdown(text: string): ReactNode[] {
  const nodes: ReactNode[] = []
  const tokenRe = /(\*\*[^*]+\*\*|`[^`]+`|\*[^*]+\*)/g
  let lastIndex = 0
  let match: RegExpExecArray | null
  let key = 0
  while ((match = tokenRe.exec(text)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index))
    }
    const token = match[0]
    if (token.startsWith('**') && token.endsWith('**')) {
      nodes.push(<strong key={`b-${key++}`}>{token.slice(2, -2)}</strong>)
    } else if (token.startsWith('`') && token.endsWith('`')) {
      nodes.push(
        <code
          key={`c-${key++}`}
          style={{
            padding: '1px 5px',
            borderRadius: 4,
            background: 'var(--hover)',
            fontSize: '0.9em',
            fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          }}
        >
          {token.slice(1, -1)}
        </code>,
      )
    } else if (token.startsWith('*') && token.endsWith('*')) {
      nodes.push(<em key={`i-${key++}`}>{token.slice(1, -1)}</em>)
    }
    lastIndex = match.index + token.length
  }
  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex))
  }
  return nodes
}

export function KnowledgeView({
  state,
  readOnly,
  suspended = false,
  language,
  onUpsertPage,
  onTrashPage,
  onDeletePage,
  onRestoreVersion,
  onSeedSamples,
}: KnowledgeViewProps) {
  const zh = language === 'zh'

  const [sidebarOpen, setSidebarOpen] = useState(true)
  const [searchQuery, setSearchQuery] = useState('')
  const [viewMode, setViewMode] = useState<'home' | 'page' | 'trash'>('home')
  const [selectedPageId, setSelectedPageId] = useState<string | null>(null)
  const [homeTab, setHomeTab] = useState<HomeTab>('recent')
  const [homeLayout, setHomeLayout] = useState<HomeLayout>('card')
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({})

  // Editor state
  const [draftTitle, setDraftTitle] = useState('')
  const [draftIcon, setDraftIcon] = useState('📄')
  const [draftCover, setDraftCover] = useState<string | null>(null)
  const [draftContent, setDraftContent] = useState('')
  const [editorMode, setEditorMode] = useState<'edit' | 'preview'>('edit')
  const [focusMode, setFocusMode] = useState(false)
  const [showIconPicker, setShowIconPicker] = useState(false)
  const [showVersionInput, setShowVersionInput] = useState(false)
  const [versionLabel, setVersionLabel] = useState('')
  const [showHistoryDrawer, setShowHistoryDrawer] = useState(false)
  const [dirty, setDirty] = useState(false)
  const [saving, setSaving] = useState(false)

  const fileInputRef = useRef<HTMLInputElement | null>(null)
  const textareaRef = useRef<HTMLTextAreaElement | null>(null)
  const previewContainerRef = useRef<HTMLDivElement | null>(null)

  const activePages = useMemo(
    () => state.knowledgePages.filter(p => p.trashedAt === null),
    [state.knowledgePages],
  )
  const trashedPages = useMemo(
    () =>
      state.knowledgePages
        .filter(p => p.trashedAt !== null)
        .sort((a, b) => (b.trashedAt ?? 0) - (a.trashedAt ?? 0)),
    [state.knowledgePages],
  )

  const pageMap = useMemo(() => {
    const map = new Map<string, HubKnowledgePage>()
    for (const p of activePages) map.set(p.id, p)
    return map
  }, [activePages])

  const selectedPage = useMemo(
    () => (selectedPageId ? (pageMap.get(selectedPageId) ?? null) : null),
    [selectedPageId, pageMap],
  )

  // Sync draft when switching page or restoring a version
  useEffect(() => {
    if (!selectedPage) {
      setDirty(false)
      return
    }
    setDraftTitle(selectedPage.title)
    setDraftIcon(selectedPage.icon || '📄')
    setDraftCover(selectedPage.cover)
    setDraftContent(selectedPage.content)
    setDirty(false)
    setShowIconPicker(false)
    setShowVersionInput(false)
  }, [selectedPage?.id, selectedPage?.updatedAt])

  // Keyboard shortcut: Cmd/Ctrl + Shift + F for immersive writing; Escape exits
  useEffect(() => {
    if (suspended) return
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'f') {
        if (viewMode === 'page' && selectedPage) {
          e.preventDefault()
          setFocusMode(v => !v)
        }
      } else if (e.key === 'Escape' && focusMode) {
        e.preventDefault()
        setFocusMode(false)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [focusMode, viewMode, selectedPage, suspended])

  // If selected page gets trashed/deleted externally, return to home
  useEffect(() => {
    if (viewMode === 'page' && selectedPageId && !pageMap.has(selectedPageId)) {
      setSelectedPageId(null)
      setViewMode('home')
      setFocusMode(false)
    }
  }, [viewMode, selectedPageId, pageMap])

  const filteredTreePages = useMemo(() => {
    const q = searchQuery.trim().toLowerCase()
    if (!q) return activePages
    return activePages.filter(
      p => p.title.toLowerCase().includes(q) || p.content.toLowerCase().includes(q),
    )
  }, [activePages, searchQuery])

  const childrenByParent = useMemo(() => {
    const map = new Map<string | null, HubKnowledgePage[]>()
    const visibleSet = new Set(filteredTreePages.map(p => p.id))
    for (const p of filteredTreePages) {
      const parentKey = p.parentId && visibleSet.has(p.parentId) ? p.parentId : null
      const arr = map.get(parentKey)
      if (arr) arr.push(p)
      else map.set(parentKey, [p])
    }
    for (const arr of map.values()) {
      arr.sort((a, b) => b.updatedAt - a.updatedAt)
    }
    return map
  }, [filteredTreePages])

  const homePages = useMemo(() => {
    const list =
      homeTab === 'favorite' ? activePages.filter(p => p.favorite) : [...activePages]
    if (homeTab === 'all') {
      list.sort((a, b) => a.title.localeCompare(b.title))
    } else {
      list.sort((a, b) => b.updatedAt - a.updatedAt)
    }
    return list
  }, [activePages, homeTab])

  const outline = useMemo(() => parseOutline(draftContent), [draftContent])

  const openPage = (pageId: string) => {
    setSelectedPageId(pageId)
    setViewMode('page')
    setShowHistoryDrawer(false)
  }

  const pendingSelectRef = useRef<Set<string> | null>(null)

  const handleCreatePage = async (parentId: string | null = null) => {
    if (readOnly) return
    const existingIds = new Set(state.knowledgePages.map(p => p.id))
    const defaultTitle = parentId
      ? zh
        ? '未命名子页面'
        : 'Untitled Subpage'
      : zh
        ? '未命名页面'
        : 'Untitled Page'
    pendingSelectRef.current = existingIds
    try {
      await onUpsertPage({
        parentId,
        title: defaultTitle,
        icon: '📄',
        content: `# ${defaultTitle}\n\n`,
      })
      if (parentId) {
        setExpandedIds(prev => ({ ...prev, [parentId]: true }))
      }
    } catch {
      pendingSelectRef.current = null
    }
  }

  useEffect(() => {
    if (!pendingSelectRef.current) return
    const prevIds = pendingSelectRef.current
    const created = state.knowledgePages.find(p => p.trashedAt === null && !prevIds.has(p.id))
    if (created) {
      pendingSelectRef.current = null
      setSelectedPageId(created.id)
      setViewMode('page')
      setEditorMode('edit')
    }
  }, [state.knowledgePages])

  const handleSaveCurrent = async (extra?: Partial<HubKnowledgeInput>) => {
    if (!selectedPage || readOnly) return
    setSaving(true)
    try {
      await onUpsertPage({
        id: selectedPage.id,
        title: draftTitle.trim() || (zh ? '未命名页面' : 'Untitled'),
        icon: draftIcon,
        cover: draftCover,
        ...(draftCover === null ? { clearCover: true } : {}),
        content: draftContent,
        ...extra,
      })
      setDirty(false)
    } finally {
      setSaving(false)
    }
  }

  const handleSaveVersion = async () => {
    if (!selectedPage || readOnly) return
    const label = versionLabel.trim() || (zh ? '手动保存版本' : 'Manual snapshot')
    await handleSaveCurrent({ saveVersionLabel: label })
    setVersionLabel('')
    setShowVersionInput(false)
  }

  const handleImportMarkdown = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ''
    if (!file || readOnly) return
    const text = await file.text()
    const headingMatch = /^#\s+(.+)$/m.exec(text)
    const fallbackTitle = file.name.replace(/\.(md|markdown|txt)$/i, '') || (zh ? '导入页面' : 'Imported Page')
    const title = headingMatch?.[1]?.trim() || fallbackTitle
    const existingIds = new Set(state.knowledgePages.map(p => p.id))
    pendingSelectRef.current = existingIds
    try {
      await onUpsertPage({
        title,
        icon: '📝',
        content: text,
      })
    } catch {
      pendingSelectRef.current = null
    }
  }

  const handleExportMarkdown = () => {
    if (viewMode === 'page' && selectedPage) {
      const safeName = (draftTitle.trim() || 'knowledge-page').replace(/[\\/:*?"<>|]/g, '_')
      downloadTextFile(`${safeName}.md`, draftContent)
      return
    }
    if (activePages.length === 0) return
    const bundle = activePages
      .map(p => `# ${p.title}\n\n${p.content.trim()}\n`)
      .join('\n---\n\n')
    downloadTextFile('织档-知识库导出.md', bundle)
  }

  const handleToggleCheckboxLine = async (lineIndex: number) => {
    if (readOnly || !selectedPage) return
    const lines = draftContent.split('\n')
    const currentLine = lines[lineIndex]
    if (currentLine === undefined) return
    const toggled = currentLine.replace(/^(\s*[-*]\s+)\[([ xX])\]/, (_m, prefix: string, stateChar: string) =>
      stateChar.toLowerCase() === 'x' ? `${prefix}[ ]` : `${prefix}[x]`,
    )
    if (toggled === currentLine) return
    lines[lineIndex] = toggled
    const nextContent = lines.join('\n')
    setDraftContent(nextContent)
    await onUpsertPage({
      id: selectedPage.id,
      title: draftTitle.trim() || selectedPage.title,
      content: nextContent,
    })
  }

  const insertBlockSnippet = (snippet: string) => {
    if (readOnly) return
    const el = textareaRef.current
    if (!el) {
      setDraftContent(prev => `${prev}${prev.endsWith('\n') || !prev ? '' : '\n'}${snippet}`)
      setDirty(true)
      return
    }
    const start = el.selectionStart
    const end = el.selectionEnd
    const next = `${draftContent.slice(0, start)}${snippet}${draftContent.slice(end)}`
    setDraftContent(next)
    setDirty(true)
    requestAnimationFrame(() => {
      el.focus()
      const pos = start + snippet.length
      el.setSelectionRange(pos, pos)
    })
  }

  const jumpToHeading = (heading: OutlineHeading) => {
    if (editorMode === 'preview') {
      const target = previewContainerRef.current?.querySelector(`[data-heading-id="${heading.id}"]`)
      if (target && 'scrollIntoView' in target) {
        ;(target as HTMLElement).scrollIntoView({ behavior: 'smooth', block: 'start' })
      }
      return
    }
    const el = textareaRef.current
    if (!el) return
    const lines = draftContent.split('\n')
    let offset = 0
    for (let i = 0; i < heading.lineIndex && i < lines.length; i++) {
      offset += (lines[i]?.length ?? 0) + 1
    }
    el.focus()
    el.setSelectionRange(offset, offset)
  }

  const renderTreeNodes = (parentId: string | null, depth: number): ReactNode => {
    const nodes = childrenByParent.get(parentId) ?? []
    return nodes.map(page => {
      const children = childrenByParent.get(page.id) ?? []
      const hasChildren = children.length > 0
      const expanded = expandedIds[page.id] ?? true
      const isSelected = viewMode === 'page' && selectedPageId === page.id

      return (
        <div key={page.id}>
          <div
            onClick={() => openPage(page.id)}
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 4,
              padding: '5px 8px',
              paddingLeft: 8 + depth * 14,
              borderRadius: 6,
              cursor: 'pointer',
              background: isSelected ? 'var(--selected)' : 'transparent',
              color: isSelected ? 'var(--accent)' : 'var(--text)',
              fontSize: 13,
            }}
          >
            <button
              type="button"
              onClick={e => {
                e.stopPropagation()
                if (hasChildren) {
                  setExpandedIds(prev => ({ ...prev, [page.id]: !expanded }))
                }
              }}
              style={{
                width: 16,
                height: 16,
                padding: 0,
                border: 'none',
                background: 'transparent',
                color: 'var(--muted)',
                visibility: hasChildren ? 'visible' : 'hidden',
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                cursor: 'pointer',
              }}
              aria-label={expanded ? 'Collapse' : 'Expand'}
            >
              {expanded ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
            </button>
            <span style={{ fontSize: 13 }}>{page.icon || '📄'}</span>
            <span
              style={{
                flex: 1,
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
                fontWeight: isSelected ? 600 : 400,
              }}
            >
              {page.title}
            </span>
            {page.favorite && <Star size={11} fill="var(--warning)" color="var(--warning)" />}
            {!readOnly && (
              <button
                type="button"
                title={zh ? '新建子页面' : 'Add child page'}
                onClick={e => {
                  e.stopPropagation()
                  void handleCreatePage(page.id)
                }}
                style={{
                  border: 'none',
                  background: 'transparent',
                  color: 'var(--muted)',
                  cursor: 'pointer',
                  padding: '0 2px',
                  display: 'inline-flex',
                  alignItems: 'center',
                }}
              >
                <Plus size={12} />
              </button>
            )}
          </div>
          {hasChildren && expanded && renderTreeNodes(page.id, depth + 1)}
        </div>
      )
    })
  }

  const renderMarkdownPreview = () => {
    const lines = draftContent.split('\n')
    const blocks: ReactNode[] = []
    let inFence = false
    let fenceLines: string[] = []

    const flushFence = (idx: number) => {
      blocks.push(
        <pre
          key={`code-${idx}`}
          style={{
            background: 'var(--shell)',
            border: '1px solid var(--line)',
            borderRadius: 8,
            padding: '10px 12px',
            overflowX: 'auto',
            fontSize: 12,
            fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          }}
        >
          <code>{fenceLines.join('\n')}</code>
        </pre>,
      )
      fenceLines = []
    }

    for (let i = 0; i < lines.length; i++) {
      const line = lines[i] ?? ''
      if (/^\s*```/.test(line)) {
        if (inFence) {
          inFence = false
          flushFence(i)
        } else {
          inFence = true
          fenceLines = []
        }
        continue
      }
      if (inFence) {
        fenceLines.push(line)
        continue
      }

      const hMatch = /^(#{1,3})\s+(.+?)\s*$/.exec(line)
      if (hMatch) {
        const level = (hMatch[1] ?? '#').length
        const headingText = hMatch[2] ?? ''
        const Tag = level === 1 ? 'h1' : level === 2 ? 'h2' : 'h3'
        blocks.push(
          <Tag
            key={`h-${i}`}
            data-heading-id={`heading-${i}`}
            style={{
              margin: level === 1 ? '18px 0 8px' : '14px 0 6px',
              fontSize: level === 1 ? 22 : level === 2 ? 18 : 15,
              fontWeight: 700,
              borderBottom: level === 1 ? '1px solid var(--line)' : undefined,
              paddingBottom: level === 1 ? 6 : undefined,
            }}
          >
            {renderInlineMarkdown(headingText)}
          </Tag>,
        )
        continue
      }

      const taskMatch = /^(\s*)[-*]\s+\[([ xX])\]\s*(.*)$/.exec(line)
      if (taskMatch) {
        const checked = (taskMatch[2] ?? ' ').toLowerCase() === 'x'
        const label = taskMatch[3] ?? ''
        blocks.push(
          <label
            key={`task-${i}`}
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 8,
              padding: '3px 0',
              cursor: readOnly ? 'default' : 'pointer',
              textDecoration: checked ? 'line-through' : 'none',
              color: checked ? 'var(--muted)' : 'var(--text)',
            }}
          >
            <input
              type="checkbox"
              checked={checked}
              disabled={readOnly}
              onChange={() => void handleToggleCheckboxLine(i)}
            />
            <span>{renderInlineMarkdown(label)}</span>
          </label>,
        )
        continue
      }

      const bulletMatch = /^\s*[-*]\s+(.*)$/.exec(line)
      if (bulletMatch) {
        blocks.push(
          <div key={`ul-${i}`} style={{ display: 'flex', gap: 8, padding: '2px 0 2px 8px' }}>
            <span style={{ color: 'var(--muted)' }}>•</span>
            <span>{renderInlineMarkdown(bulletMatch[1] ?? '')}</span>
          </div>,
        )
        continue
      }

      const quoteMatch = /^>\s*(.*)$/.exec(line)
      if (quoteMatch) {
        blocks.push(
          <blockquote
            key={`q-${i}`}
            style={{
              margin: '6px 0',
              padding: '6px 12px',
              borderLeft: '3px solid var(--accent)',
              background: 'var(--shell)',
              color: 'var(--muted)',
              borderRadius: '0 6px 6px 0',
            }}
          >
            {renderInlineMarkdown(quoteMatch[1] ?? '')}
          </blockquote>,
        )
        continue
      }

      if (/^---+$/.test(line.trim())) {
        blocks.push(<hr key={`hr-${i}`} style={{ border: 'none', borderTop: '1px solid var(--line)', margin: '12px 0' }} />)
        continue
      }

      if (!line.trim()) {
        blocks.push(<div key={`sp-${i}`} style={{ height: 8 }} />)
        continue
      }

      blocks.push(
        <p key={`p-${i}`} style={{ margin: '4px 0', lineHeight: 1.7 }}>
          {renderInlineMarkdown(line)}
        </p>,
      )
    }

    if (inFence) flushFence(lines.length)
    return blocks
  }

  return (
    <div
      className={`hub-page hub-split${focusMode || !sidebarOpen ? ' hub-split--single' : ''}`}
      style={{
        height: '100%',
        minHeight: 0,
        gap: focusMode ? 0 : 12,
      }}
    >
      {/* Hidden local markdown file input */}
      <input
        ref={fileInputRef}
        type="file"
        accept=".md,.markdown,.txt"
        onChange={e => void handleImportMarkdown(e)}
        style={{ display: 'none' }}
      />

      {/* Left Sidebar */}
      {!focusMode && sidebarOpen && (
        <aside
          className="hub-split-nav hub-card"
          style={{
            padding: 10,
            display: 'flex',
            flexDirection: 'column',
            gap: 8,
            minHeight: 0,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <input
              className="hub-input"
              value={searchQuery}
              onChange={e => setSearchQuery(e.target.value)}
              placeholder={zh ? '搜索页面' : 'Search pages'}
              style={{ flex: 1, minWidth: 0, fontSize: 12, padding: '5px 8px' }}
            />
            <button
              type="button"
              className="hub-btn"
              title={zh ? '收起侧栏' : 'Collapse sidebar'}
              onClick={() => setSidebarOpen(false)}
              style={{ padding: 5 }}
            >
              <PanelLeftClose size={14} />
            </button>
          </div>

          <button
            type="button"
            className="hub-btn"
            onClick={() => {
              setViewMode('home')
              setSelectedPageId(null)
            }}
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 8,
              justifyContent: 'flex-start',
              background: viewMode === 'home' ? 'var(--selected)' : 'transparent',
              color: viewMode === 'home' ? 'var(--accent)' : 'var(--text)',
              borderColor: 'transparent',
              fontWeight: viewMode === 'home' ? 600 : 500,
            }}
          >
            <Home size={14} />
            {zh ? '首页' : 'Home'}
          </button>

          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              padding: '4px 6px 0',
              fontSize: 11,
              fontWeight: 600,
              color: 'var(--muted)',
            }}
          >
            <span>{zh ? '页面' : 'Pages'}</span>
            {!readOnly && (
              <button
                type="button"
                title={zh ? '新建页面' : 'New page'}
                onClick={() => void handleCreatePage(null)}
                style={{
                  border: 'none',
                  background: 'transparent',
                  color: 'var(--muted)',
                  cursor: 'pointer',
                  display: 'inline-flex',
                  padding: 2,
                }}
              >
                <Plus size={13} />
              </button>
            )}
          </div>

          <div style={{ flex: 1, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 2 }}>
            {filteredTreePages.length === 0 ? (
              <div style={{ fontSize: 12, color: 'var(--muted)', padding: '8px 6px' }}>
                {searchQuery ? (zh ? '无匹配页面' : 'No matches') : (zh ? '暂无页面' : 'No pages')}
              </div>
            ) : (
              renderTreeNodes(null, 0)
            )}
          </div>

          <button
            type="button"
            className="hub-btn"
            onClick={() => {
              setViewMode('trash')
              setSelectedPageId(null)
            }}
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              background: viewMode === 'trash' ? 'var(--selected)' : 'transparent',
              color: viewMode === 'trash' ? 'var(--accent)' : 'var(--muted)',
              borderColor: 'var(--line)',
              fontSize: 12,
            }}
          >
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
              <Trash2 size={13} />
              {zh ? `回收站 (${trashedPages.length})` : `Trash (${trashedPages.length})`}
            </span>
          </button>
        </aside>
      )}

      {/* Main Content Area */}
      <div style={{ flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column', gap: 12, minHeight: 0 }}>
        {viewMode === 'home' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 14, flex: 1, minHeight: 0, overflowY: 'auto' }}>
            <header
              className="hub-header"
              style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                {!sidebarOpen && (
                  <button
                    type="button"
                    className="hub-btn"
                    onClick={() => setSidebarOpen(true)}
                    title={zh ? '展开侧栏' : 'Expand sidebar'}
                    style={{ padding: 6 }}
                  >
                    <PanelLeftOpen size={14} />
                  </button>
                )}
                <h1 style={{ margin: 0, fontSize: 20, fontWeight: 700 }}>{zh ? '知识库' : 'Knowledge Base'}</h1>
                <span className="hub-badge">
                  {activePages.length} {zh ? '个页面' : 'pages'}
                </span>
              </div>

              <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="hub-btn"
                  disabled={readOnly}
                  onClick={() => fileInputRef.current?.click()}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                >
                  <Upload size={14} />
                  {zh ? '导入 Markdown' : 'Import Markdown'}
                </button>
                <button
                  type="button"
                  className="hub-btn"
                  disabled={activePages.length === 0}
                  onClick={handleExportMarkdown}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                >
                  <Download size={14} />
                  {zh ? '导出 Markdown' : 'Export Markdown'}
                </button>
                <button
                  type="button"
                  className="hub-btn hub-btn-primary"
                  disabled={readOnly}
                  onClick={() => void handleCreatePage(null)}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                >
                  <Plus size={14} />
                  {zh ? '+ 新建页面' : '+ New Page'}
                </button>
              </div>
            </header>

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
              <div className="hub-seg">
                {(
                  [
                    ['recent', zh ? '最近' : 'Recent'],
                    ['all', zh ? '全部' : 'All'],
                    ['favorite', zh ? '收藏' : 'Favorites'],
                  ] as const
                ).map(([tab, label]) => (
                  <button
                    key={tab}
                    type="button"
                    className={homeTab === tab ? 'hub-seg-active' : undefined}
                    onClick={() => setHomeTab(tab)}
                  >
                    {label}
                  </button>
                ))}
              </div>

              <div className="hub-seg">
                <button
                  type="button"
                  className={homeLayout === 'card' ? 'hub-seg-active' : undefined}
                  onClick={() => setHomeLayout('card')}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}
                >
                  <LayoutGrid size={13} />
                  {zh ? '卡片' : 'Cards'}
                </button>
                <button
                  type="button"
                  className={homeLayout === 'list' ? 'hub-seg-active' : undefined}
                  onClick={() => setHomeLayout('list')}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}
                >
                  <List size={13} />
                  {zh ? '列表' : 'List'}
                </button>
              </div>
            </div>

            {activePages.length === 0 ? (
              <div
                className="hub-card"
                style={{
                  padding: '52px 24px',
                  display: 'flex',
                  flexDirection: 'column',
                  alignItems: 'center',
                  gap: 10,
                  textAlign: 'center',
                }}
              >
                <BookOpen size={38} strokeWidth={1.5} style={{ color: 'var(--muted)', opacity: 0.7 }} />
                <div style={{ fontSize: 16, fontWeight: 600 }}>{zh ? '知识库为空' : 'Knowledge base is empty'}</div>
                <div style={{ fontSize: 13, color: 'var(--muted)', maxWidth: 400 }}>
                  {zh
                    ? '沉淀项目规范、会议纪要、审查清单与常用模板；支持 Markdown 导入导出与本地版本历史。'
                    : 'Capture notes, standards, and templates locally with Markdown import/export and version history.'}
                </div>
                <div style={{ display: 'flex', gap: 8, marginTop: 6 }}>
                  <button
                    type="button"
                    className="hub-btn hub-btn-primary"
                    disabled={readOnly}
                    onClick={() => void handleCreatePage(null)}
                  >
                    {zh ? '+ 新建页面' : '+ New Page'}
                  </button>
                  <button
                    type="button"
                    className="hub-btn"
                    disabled={readOnly}
                    onClick={() => void onSeedSamples()}
                    style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                  >
                    <Sparkles size={14} />
                    {zh ? '加载入门示例' : 'Load Starter Samples'}
                  </button>
                </div>
              </div>
            ) : homePages.length === 0 ? (
              <div className="hub-card" style={{ padding: 36, textAlign: 'center', color: 'var(--muted)' }}>
                {zh ? '该分类下暂无页面' : 'No pages in this tab'}
              </div>
            ) : homeLayout === 'card' ? (
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fill, minmax(230px, 1fr))',
                  gap: 12,
                }}
              >
                {homePages.map(page => (
                  <div
                    key={page.id}
                    className="hub-card"
                    onClick={() => openPage(page.id)}
                    style={{
                      padding: 14,
                      cursor: 'pointer',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 8,
                    }}
                  >
                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                      <span style={{ fontSize: 20 }}>{page.icon || '📄'}</span>
                      <button
                        type="button"
                        className="hub-btn"
                        disabled={readOnly}
                        onClick={e => {
                          e.stopPropagation()
                          void onUpsertPage({ id: page.id, favorite: !page.favorite })
                        }}
                        style={{ padding: 4, borderColor: 'transparent' }}
                        aria-label={zh ? '收藏' : 'Favorite'}
                      >
                        <Star
                          size={14}
                          fill={page.favorite ? 'var(--warning)' : 'none'}
                          color={page.favorite ? 'var(--warning)' : 'var(--muted)'}
                        />
                      </button>
                    </div>
                    <div style={{ fontWeight: 600, fontSize: 14 }}>{page.title}</div>
                    <div
                      style={{
                        fontSize: 12,
                        color: 'var(--muted)',
                        lineHeight: 1.5,
                        display: '-webkit-box',
                        WebkitLineClamp: 2,
                        WebkitBoxOrient: 'vertical',
                        overflow: 'hidden',
                        minHeight: 36,
                      }}
                    >
                      {page.content.replace(/^#+\s*/gm, '').trim() || (zh ? '空白文档' : 'Empty page')}
                    </div>
                    <div style={{ fontSize: 11, color: 'var(--muted)', marginTop: 'auto' }}>
                      {formatTimestamp(page.updatedAt)}
                    </div>
                  </div>
                ))}
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {homePages.map(page => (
                  <div
                    key={page.id}
                    className="hub-card"
                    onClick={() => openPage(page.id)}
                    style={{
                      padding: '10px 14px',
                      cursor: 'pointer',
                      display: 'flex',
                      alignItems: 'center',
                      gap: 10,
                    }}
                  >
                    <span>{page.icon || '📄'}</span>
                    <span style={{ fontWeight: 500, flex: 1 }}>{page.title}</span>
                    <span className="hub-badge">{page.versions.length} {zh ? '个版本' : 'versions'}</span>
                    <span style={{ fontSize: 12, color: 'var(--muted)' }}>{formatTimestamp(page.updatedAt)}</span>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {viewMode === 'trash' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 14, flex: 1, minHeight: 0, overflowY: 'auto' }}>
            <header className="hub-header" style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
              {!sidebarOpen && (
                <button type="button" className="hub-btn" onClick={() => setSidebarOpen(true)} style={{ padding: 6 }}>
                  <PanelLeftOpen size={14} />
                </button>
              )}
              <h1 style={{ margin: 0, fontSize: 20, fontWeight: 700 }}>{zh ? '回收站' : 'Trash'}</h1>
              <span className="hub-badge">{trashedPages.length}</span>
            </header>

            <div className="hub-card" style={{ padding: '10px 14px', fontSize: 13, color: 'var(--muted)' }}>
              {zh
                ? '回收站中的页面默认保留 30 天，期间可随时恢复或永久删除。'
                : 'Pages in Trash are retained for 30 days and can be restored or permanently deleted.'}
            </div>

            {trashedPages.length === 0 ? (
              <div className="hub-card" style={{ padding: 44, textAlign: 'center', color: 'var(--muted)' }}>
                {zh ? '回收站是空的' : 'Trash is empty'}
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {trashedPages.map(page => {
                  const trashedMs =
                    page.trashedAt && page.trashedAt < 1e12 ? page.trashedAt * 1000 : (page.trashedAt ?? Date.now())
                  const elapsedDays = Math.max(0, Math.floor((Date.now() - trashedMs) / MS_PER_DAY))
                  const leftDays = Math.max(0, TRASH_RETENTION_DAYS - elapsedDays)
                  return (
                    <div
                      key={page.id}
                      className="hub-card"
                      style={{ padding: '10px 14px', display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}
                    >
                      <span>{page.icon || '📄'}</span>
                      <div style={{ flex: 1, minWidth: 160 }}>
                        <div style={{ fontWeight: 600 }}>{page.title}</div>
                        <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                          {zh
                            ? `移入时间：${formatTimestamp(page.trashedAt ?? 0)} · 剩余约 ${leftDays} 天`
                            : `Trashed: ${formatTimestamp(page.trashedAt ?? 0)} · ${leftDays}d left`}
                        </div>
                      </div>
                      <button
                        type="button"
                        className="hub-btn"
                        disabled={readOnly}
                        onClick={() => void onTrashPage(page.id, true)}
                        style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}
                      >
                        <RotateCcw size={13} />
                        {zh ? '恢复' : 'Restore'}
                      </button>
                      <button
                        type="button"
                        className="hub-btn"
                        disabled={readOnly}
                        onClick={() => void onDeletePage(page.id)}
                        style={{ color: 'var(--danger)', borderColor: 'color-mix(in srgb, var(--danger) 40%, var(--line))' }}
                      >
                        {zh ? '永久删除' : 'Delete permanently'}
                      </button>
                    </div>
                  )
                })}
              </div>
            )}
          </div>
        )}

        {viewMode === 'page' && selectedPage && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10, flex: 1, minHeight: 0 }}>
            {/* Document Editor Toolbar */}
            <div
              className="hub-card"
              style={{
                padding: '8px 12px',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                flexWrap: 'wrap',
                gap: 8,
              }}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 13, minWidth: 0 }}>
                {!focusMode && !sidebarOpen && (
                  <button type="button" className="hub-btn" onClick={() => setSidebarOpen(true)} style={{ padding: 5 }}>
                    <PanelLeftOpen size={14} />
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => {
                    setViewMode('home')
                    setSelectedPageId(null)
                    setFocusMode(false)
                  }}
                  style={{
                    border: 'none',
                    background: 'transparent',
                    color: 'var(--muted)',
                    cursor: 'pointer',
                    padding: 0,
                    fontSize: 13,
                  }}
                >
                  {zh ? '知识库' : 'Knowledge'}
                </button>
                <span style={{ color: 'var(--muted)' }}>&gt;</span>
                <strong style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {draftTitle || selectedPage.title}
                </strong>
                {dirty && (
                  <span className="hub-badge" style={{ color: 'var(--warning)' }}>
                    {zh ? '未保存' : 'Unsaved'}
                  </span>
                )}
              </div>

              <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="hub-btn"
                  disabled={readOnly}
                  onClick={() => void onUpsertPage({ id: selectedPage.id, favorite: !selectedPage.favorite })}
                  title={zh ? '收藏页面' : 'Favorite'}
                  style={{ padding: '4px 8px' }}
                >
                  <Star
                    size={14}
                    fill={selectedPage.favorite ? 'var(--warning)' : 'none'}
                    color={selectedPage.favorite ? 'var(--warning)' : 'var(--muted)'}
                  />
                </button>

                {dirty && !readOnly && (
                  <button
                    type="button"
                    className="hub-btn hub-btn-primary"
                    disabled={saving}
                    onClick={() => void handleSaveCurrent()}
                    style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 12 }}
                  >
                    <Save size={13} />
                    {zh ? '保存' : 'Save'}
                  </button>
                )}

                <button
                  type="button"
                  className="hub-btn"
                  disabled={readOnly}
                  onClick={() => setShowVersionInput(v => !v)}
                  style={{ fontSize: 12 }}
                >
                  {zh ? '保存版本' : 'Save Version'}
                </button>

                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => setShowHistoryDrawer(v => !v)}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 12 }}
                >
                  <History size={13} />
                  {zh ? `版本历史 (${selectedPage.versions.length})` : `History (${selectedPage.versions.length})`}
                </button>

                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => setFocusMode(v => !v)}
                  style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 12 }}
                >
                  {focusMode ? <Minimize2 size={13} /> : <Maximize2 size={13} />}
                  {focusMode ? (zh ? '退出沉浸 (Esc)' : 'Exit Focus (Esc)') : (zh ? '沉浸写作 ⌘⇧F' : 'Focus ⌘⇧F')}
                </button>

                {!focusMode && (
                  <>
                    <button
                      type="button"
                      className="hub-btn"
                      onClick={handleExportMarkdown}
                      title={zh ? '导出当前页面为 Markdown' : 'Export Markdown'}
                      style={{ padding: '4px 8px' }}
                    >
                      <Download size={13} />
                    </button>
                    <button
                      type="button"
                      className="hub-btn"
                      disabled={readOnly}
                      onClick={() => void handleCreatePage(selectedPage.id)}
                      style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 12 }}
                    >
                      <FilePlus2 size={13} />
                      {zh ? '新建子页面' : 'Subpage'}
                    </button>
                    <button
                      type="button"
                      className="hub-btn"
                      disabled={readOnly}
                      onClick={() => void onTrashPage(selectedPage.id, false)}
                      style={{ display: 'inline-flex', alignItems: 'center', gap: 4, fontSize: 12, color: 'var(--danger)' }}
                    >
                      <Trash2 size={13} />
                      {zh ? '移入回收站' : 'Trash'}
                    </button>
                  </>
                )}
              </div>
            </div>

            {showVersionInput && !readOnly && (
              <div
                className="hub-card"
                style={{ padding: '8px 12px', display: 'flex', alignItems: 'center', gap: 8 }}
              >
                <input
                  className="hub-input"
                  autoFocus
                  value={versionLabel}
                  onChange={e => setVersionLabel(e.target.value)}
                  onKeyDown={e => {
                    if (e.key === 'Enter' && !e.nativeEvent.isComposing) void handleSaveVersion()
                    if (e.key === 'Escape') setShowVersionInput(false)
                  }}
                  placeholder={zh ? '输入版本说明（如：初审定稿）…' : 'Version label…'}
                  style={{ flex: 1 }}
                />
                <button
                  type="button"
                  className="hub-btn hub-btn-primary"
                  onClick={() => void handleSaveVersion()}
                >
                  {zh ? '确认保存版本' : 'Save Snapshot'}
                </button>
                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => setShowVersionInput(false)}
                >
                  {zh ? '取消' : 'Cancel'}
                </button>
              </div>
            )}

            {/* Editor + Outline + Version History Drawer */}
            <div style={{ display: 'flex', gap: 12, flex: 1, minHeight: 0 }}>
              {/* Editor Body */}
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
                {/* Optional Cover Strip */}
                {draftCover && (
                  <div
                    style={{
                      height: 64,
                      background:
                        COVER_PRESETS.find(c => c.id === draftCover)?.bg ?? draftCover,
                      position: 'relative',
                      flexShrink: 0,
                    }}
                  />
                )}

                <div
                  style={{
                    padding: focusMode ? '24px 48px' : '16px 24px',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 12,
                    flex: 1,
                    minHeight: 0,
                    overflowY: 'auto',
                  }}
                >
                  {/* Icon + Cover Controls */}
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <button
                      type="button"
                      className="hub-btn"
                      disabled={readOnly}
                      onClick={() => setShowIconPicker(v => !v)}
                      style={{ fontSize: 18, padding: '2px 8px' }}
                      title={zh ? '选择页面图标' : 'Pick icon'}
                    >
                      {draftIcon}
                    </button>
                    {!readOnly && (
                      <button
                        type="button"
                        className="hub-btn"
                        onClick={() => {
                          if (!draftCover) {
                            setDraftCover(COVER_PRESETS[0]?.id ?? 'slate')
                          } else {
                            const idx = COVER_PRESETS.findIndex(c => c.id === draftCover)
                            const next = COVER_PRESETS[idx + 1]
                            setDraftCover(next ? next.id : null)
                          }
                          setDirty(true)
                        }}
                        style={{ fontSize: 12, padding: '3px 8px' }}
                      >
                        {draftCover ? (zh ? '切换 / 移除封面' : 'Cycle / Remove Cover') : (zh ? '添加封面条' : 'Add Cover')}
                      </button>
                    )}

                    <div className="hub-seg" style={{ marginLeft: 'auto' }}>
                      <button
                        type="button"
                        className={editorMode === 'edit' ? 'hub-seg-active' : undefined}
                        onClick={() => setEditorMode('edit')}
                        style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}
                      >
                        <Pencil size={12} />
                        {zh ? '编辑' : 'Edit'}
                      </button>
                      <button
                        type="button"
                        className={editorMode === 'preview' ? 'hub-seg-active' : undefined}
                        onClick={() => setEditorMode('preview')}
                        style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}
                      >
                        <Eye size={12} />
                        {zh ? '预览' : 'Preview'}
                      </button>
                    </div>
                  </div>

                  {showIconPicker && !readOnly && (
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                      {ICON_CHOICES.map(ic => (
                        <button
                          key={ic}
                          type="button"
                          className="hub-btn"
                          onClick={() => {
                            setDraftIcon(ic)
                            setShowIconPicker(false)
                            setDirty(true)
                          }}
                          style={{
                            fontSize: 16,
                            padding: '4px 8px',
                            background: draftIcon === ic ? 'var(--selected)' : undefined,
                          }}
                        >
                          {ic}
                        </button>
                      ))}
                    </div>
                  )}

                  {/* Large Borderless Title Input */}
                  <input
                    value={draftTitle}
                    disabled={readOnly}
                    onChange={e => {
                      setDraftTitle(e.target.value)
                      setDirty(true)
                    }}
                    onBlur={() => {
                      if (dirty) void handleSaveCurrent()
                    }}
                    placeholder={zh ? '输入页面标题…' : 'Page title…'}
                    style={{
                      fontSize: 24,
                      fontWeight: 700,
                      border: 'none',
                      outline: 'none',
                      background: 'transparent',
                      color: 'var(--text)',
                      width: '100%',
                      padding: '4px 0',
                    }}
                  />

                  {/* Block Quick-Insert Bar in Edit mode */}
                  {editorMode === 'edit' && !readOnly && (
                    <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
                      {(
                        [
                          ['H1', '\n# '],
                          ['H2', '\n## '],
                          ['H3', '\n### '],
                          [zh ? '待办框' : 'Task', '\n- [ ] '],
                          [zh ? '列表' : 'List', '\n- '],
                          [zh ? '引用' : 'Quote', '\n> '],
                          [zh ? '代码块' : 'Code', '\n```\n\n```\n'],
                          [zh ? '分割线' : 'Divider', '\n---\n'],
                        ] as const
                      ).map(([label, snippet]) => (
                        <button
                          key={label}
                          type="button"
                          className="hub-btn"
                          onClick={() => insertBlockSnippet(snippet)}
                          style={{ fontSize: 11, padding: '2px 7px' }}
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  )}

                  {editorMode === 'edit' ? (
                    <textarea
                      ref={textareaRef}
                      disabled={readOnly}
                      value={draftContent}
                      onChange={e => {
                        setDraftContent(e.target.value)
                        setDirty(true)
                      }}
                      onBlur={() => {
                        if (dirty) void handleSaveCurrent()
                      }}
                      placeholder={zh ? '开始写作… 支持 # 标题、- [ ] 任务清单、> 引用、``` 代码块' : 'Start writing in Markdown…'}
                      style={{
                        flex: 1,
                        minHeight: 320,
                        width: '100%',
                        resize: 'none',
                        border: 'none',
                        outline: 'none',
                        background: 'transparent',
                        color: 'var(--text)',
                        fontSize: 14,
                        lineHeight: 1.75,
                        fontFamily: 'inherit',
                      }}
                    />
                  ) : (
                    <div ref={previewContainerRef} style={{ flex: 1, fontSize: 14 }}>
                      {draftContent.trim() ? (
                        renderMarkdownPreview()
                      ) : (
                        <div style={{ color: 'var(--muted)' }}>
                          {zh ? '暂无内容，切换到编辑模式开始输入。' : 'No content yet.'}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              </div>

              {/* Live Right-Side Outline */}
              {!focusMode && !showHistoryDrawer && (
                <aside
                  className="hub-card"
                  style={{
                    width: 200,
                    flexShrink: 0,
                    padding: 12,
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 8,
                    overflowY: 'auto',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, fontWeight: 600, color: 'var(--muted)' }}>
                    <FileText size={13} />
                    {zh ? '大纲' : 'Outline'}
                  </div>
                  {outline.length === 0 ? (
                    <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                      {zh ? '使用 # / ## / ### 标题自动生成目录大纲' : 'Add # / ## / ### headings to build an outline'}
                    </div>
                  ) : (
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                      {outline.map(h => (
                        <button
                          key={h.id}
                          type="button"
                          onClick={() => jumpToHeading(h)}
                          style={{
                            textAlign: 'left',
                            border: 'none',
                            background: 'transparent',
                            color: h.level === 1 ? 'var(--text)' : 'var(--muted)',
                            fontWeight: h.level === 1 ? 600 : 400,
                            fontSize: h.level === 1 ? 13 : 12,
                            padding: '3px 4px',
                            paddingLeft: (h.level - 1) * 12 + 4,
                            borderRadius: 4,
                            cursor: 'pointer',
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                            whiteSpace: 'nowrap',
                          }}
                          title={h.text}
                        >
                          {h.text}
                        </button>
                      ))}
                    </div>
                  )}
                </aside>
              )}

              {/* Version History Drawer */}
              {showHistoryDrawer && (
                <aside
                  className="hub-drawer hub-card"
                  style={{
                    width: 280,
                    flexShrink: 0,
                    padding: 12,
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 10,
                    overflowY: 'auto',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                    <strong style={{ fontSize: 14 }}>{zh ? '版本历史' : 'Version History'}</strong>
                    <button
                      type="button"
                      className="hub-btn"
                      onClick={() => setShowHistoryDrawer(false)}
                      style={{ padding: '2px 8px', fontSize: 12 }}
                    >
                      ×
                    </button>
                  </div>
                  {selectedPage.versions.length === 0 ? (
                    <div style={{ fontSize: 12, color: 'var(--muted)' }}>
                      {zh ? '暂无已保存的历史版本。点击顶部「保存版本」即可创建里程碑快照。' : 'No saved versions yet.'}
                    </div>
                  ) : (
                    [...selectedPage.versions]
                      .sort((a, b) => b.savedAt - a.savedAt)
                      .map(ver => (
                        <div
                          key={ver.id}
                          style={{
                            border: '1px solid var(--line)',
                            borderRadius: 8,
                            padding: 10,
                            display: 'flex',
                            flexDirection: 'column',
                            gap: 6,
                          }}
                        >
                          <div style={{ fontWeight: 600, fontSize: 13 }}>{ver.label}</div>
                          <div style={{ fontSize: 11, color: 'var(--muted)' }}>
                            {formatTimestamp(ver.savedAt)}
                          </div>
                          <div
                            style={{
                              fontSize: 12,
                              color: 'var(--muted)',
                              whiteSpace: 'pre-wrap',
                              maxHeight: 60,
                              overflow: 'hidden',
                            }}
                          >
                            {ver.content.slice(0, 140) || (zh ? '（空白）' : '(empty)')}
                          </div>
                          <button
                            type="button"
                            className="hub-btn"
                            disabled={readOnly}
                            onClick={() => void onRestoreVersion(selectedPage.id, ver.id)}
                            style={{ fontSize: 12, alignSelf: 'flex-start' }}
                          >
                            {zh ? '恢复此版本' : 'Restore version'}
                          </button>
                        </div>
                      ))
                  )}
                </aside>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  )
}

export default KnowledgeView
