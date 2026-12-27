import { KnowledgeExchange } from './knowledge/KnowledgeExchange'
import { toMarkdown } from './knowledge/blocks'
import { KnowledgeEditor } from './knowledge/KnowledgeEditor'
import { formatTimestamp, downloadTextFile } from './knowledge/Markdown'
import { type SearchSelection } from './SearchNavigation'
import { useEffect, useMemo, useRef, useState, type ChangeEvent, type ReactNode } from 'react'
import {
  BookOpen,
  ChevronDown,
  ChevronRight,
  Download,
  FilePlus2,
  FileText,
  Home,
  LayoutGrid,
  List,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  RotateCcw,
  Sparkles,
  Star,
  Trash2,
  Upload,
} from 'lucide-react'
import type { HubKnowledgeInput, HubKnowledgePage, HubState } from '../bridge/hub'

export type KnowledgeViewProps = {
  onMigration?: () => void
  canEditExternal?: boolean
  canvas?: {pageId: string; close: () => void}
  selection?: SearchSelection
  state: HubState
  readOnly: boolean
  suspended?: boolean
  language: 'zh' | 'en'
  refreshKey: number
  session: string
  openReference: (kind: 'contact' | 'project' | 'library', id: string) => void
  onUpsertPage: (input: HubKnowledgeInput, revision?: number) => Promise<HubState | undefined>
  onTrashPage: (pageId: string, restore: boolean) => Promise<boolean>
  onDeletePage: (pageId: string) => Promise<boolean>
  onRestoreVersion: (pageId: string, versionId: string, revision: number) => Promise<boolean>
  onSeedSamples: () => Promise<void>
}

function pageIcon(icon: string) {
  return !icon || /^[a-z0-9_-]+$/i.test(icon) ? '📄' : icon
}
type HomeTab = 'recent' | 'all' | 'favorite'
type HomeLayout = 'card' | 'list'
const MS_PER_DAY = 86_400_000
const TRASH_RETENTION_DAYS = 30

export function KnowledgeView({
  onMigration, canEditExternal,
  canvas,
  selection,
  session,
  openReference,
  refreshKey,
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

  const [sidebarOpen, setSidebarOpen] = useState(!canvas)
  const [searchQuery, setSearchQuery] = useState('')
  const [exchange, setExchange] = useState(false)
  const [viewMode, setViewMode] = useState<'home' | 'page' | 'trash'>(canvas ? 'page' : 'home')
  const [selectedPageId, setSelectedPageId] = useState<string | null>(canvas?.pageId ?? null)
  const [homeTab, setHomeTab] = useState<HomeTab>('recent')
  const [homeLayout, setHomeLayout] = useState<HomeLayout>('card')
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({})

  const [focusMode, setFocusMode] = useState(false)
  const fileInputRef = useRef<HTMLInputElement | null>(null)
  const activePages = useMemo(
    () => state.knowledgePages.filter((p) => p.trashedAt === null),
    [state.knowledgePages],
  )
  const [trashFilter, setTrashFilter] = useState('')
  const trashedPages = useMemo(
    () =>
      state.knowledgePages
        .filter((p) => p.trashedAt !== null)
        .sort((a, b) => (b.trashedAt ?? 0) - (a.trashedAt ?? 0)),
    [state.knowledgePages],
  )

  const visibleTrash = trashedPages.filter((p) =>
    [p.title, p.content].some((text) => text.toLowerCase().includes(trashFilter.trim().toLowerCase())),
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

  // Keyboard shortcut: Cmd/Ctrl + Shift + F for immersive writing; Escape exits
  useEffect(() => {
    if (suspended) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing || e.defaultPrevented) return
      if ((e.metaKey || e.ctrlKey) && e.shiftKey && e.key.toLowerCase() === 'f') {
        if (viewMode === 'page' && selectedPage) {
          e.preventDefault()
          setFocusMode((v) => !v)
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
    return activePages.filter((p) => p.title.toLowerCase().includes(q) || p.content.toLowerCase().includes(q))
  }, [activePages, searchQuery])

  const childrenByParent = useMemo(() => {
    const map = new Map<string | null, HubKnowledgePage[]>()
    const visibleSet = new Set(filteredTreePages.map((p) => p.id))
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
    const list = homeTab === 'favorite' ? filteredTreePages.filter((p) => p.favorite) : [...filteredTreePages]
    if (homeTab === 'all') {
      list.sort((a, b) => a.title.localeCompare(b.title))
    } else {
      list.sort((a, b) => b.updatedAt - a.updatedAt)
    }
    return list
  }, [filteredTreePages, homeTab])

  const leave = useRef<() => Promise<boolean>>(async () => true)
  const navigation = useRef(0)
  const created = useRef<(revision: number) => void>(() => {})
  const move = async (go: () => void) => {
    const key = ++navigation.current
    if ((await leave.current()) && navigation.current === key) go()
  }
  const showPage = (id: string) => {
    setFileError(false)
    setSelectedPageId(id)
    setViewMode('page')
  }
  const openPage = (id: string) => void move(() => showPage(id))
  useEffect(() => {
    if (selection && pageMap.has(selection.id)) {
      navigation.current++
      setSearchQuery('')
      showPage(selection.id)
    }
    return () => {
      navigation.current++
    }
  }, [selection])
  const write = useRef(onUpsertPage)
  write.current = onUpsertPage
  const create = async (input: HubKnowledgeInput) => {
    if (readOnly) return
    const key = ++navigation.current
    if (!(await leave.current()) || navigation.current !== key) return
    const acceptCreation = created.current
    const next = await write.current(input)
    if (navigation.current !== key) {
      // 新建已完成但用户继续在原页编辑，只接受这次新建产生的修订，不再抢走焦点。
      if (next?.knowledgePageId && next.knowledgePages.some((p) => p.id === next.knowledgePageId))
        acceptCreation(next.revision)
      return
    }
    const id = next?.knowledgePageId
    if (id && next?.knowledgePages.some((p) => p.id === id && p.trashedAt === null)) {
      if (input.parentId) setExpandedIds((old) => ({ ...old, [input.parentId!]: true }))
      showPage(id)
    }
  }
  const handleCreatePage = (parentId: string | null) =>
    create({
      parentId,
      content: '',
      title: parentId ? (zh ? '未命名子页面' : 'Untitled Subpage') : zh ? '未命名页面' : 'Untitled Page',
    })
  const [fileError, setFileError] = useState(false)
  const handleImportMarkdown = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ''
    if (!file || readOnly) return
    setFileError(false)
    try {
      if (file.size > 1024 * 1024) throw Error()
      await create({ title: file.name.replace(/\.[^.]+$/, '') || file.name, content: await file.text() })
    } catch {
      setFileError(true)
    }
  }
  const handleExportMarkdown = () => {
    if (activePages.length === 0) return
    if (
      !confirm(
        zh
          ? '导出可阅读的 Markdown 文本。附件仅保留名称，页面层级、引用目标和版本不会随文件导出。'
          : 'Export readable Markdown? Attachment names are retained. Hierarchy, reference targets and history are omitted.',
      )
    )
      return
    const bundle = activePages.map((p) => `# ${p.title}\n\n${toMarkdown(p).trim()}\n`).join('\n---\n\n')
    downloadTextFile('织档-知识库导出.md', bundle)
  }
  const renderTreeNodes = (parentId: string | null, depth: number): ReactNode => {
    const nodes = childrenByParent.get(parentId) ?? []
    return nodes.map((page) => {
      const children = childrenByParent.get(page.id) ?? []
      const hasChildren = children.length > 0
      const expanded = expandedIds[page.id] ?? true
      const isSelected = viewMode === 'page' && selectedPageId === page.id

      return (
        <div key={page.id}>
          <div
            role="button"
            tabIndex={0}
            onKeyDown={(e) => {
              if (e.currentTarget === e.target && e.key === 'Enter') openPage(page.id)
            }}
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
              onClick={(e) => {
                e.stopPropagation()
                if (hasChildren) {
                  setExpandedIds((prev) => ({ ...prev, [page.id]: !expanded }))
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
            <span style={{ fontSize: 13 }}>{pageIcon(page.icon)}</span>
            <span
              title={page.title}
              style={{
                minWidth: 0,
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
                onClick={(e) => {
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
  if (exchange) return <KnowledgeExchange session={session} spaceId={state.spaceId} revision={state.revision}
    key={state.spaceId} pages={activePages} zh={zh} canEdit={!!canEditExternal && !readOnly && !suspended}
    back={() => setExchange(false)} migration={onMigration} />
  const contents = (
    <div
      className={`hub-page hub-page--flush hub-split${focusMode || !sidebarOpen ? ' hub-split--single' : ''}`}
      style={{ height: '100%', minHeight: 0 }}
    >
      {/* Hidden local markdown file input */}
      <input
        ref={fileInputRef}
        type="file"
        accept=".md,.markdown,.txt"
        onChange={(e) => void handleImportMarkdown(e)}
        style={{ display: 'none' }}
      />

      {!focusMode && sidebarOpen && (
        <aside className="hub-split-nav">
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <input
              className="hub-input"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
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
              void move(() => {
                setViewMode('home')
                setSelectedPageId(null)
              })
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
                {searchQuery ? (zh ? '无匹配页面' : 'No matches') : zh ? '暂无页面' : 'No pages'}
              </div>
            ) : (
              renderTreeNodes(null, 0)
            )}
          </div>

          <button
            type="button"
            className="hub-btn"
            onClick={() => {
              void move(() => {
                setViewMode('trash')
                setSelectedPageId(null)
              })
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
      <div
        style={{
          flex: 1,
          minWidth: 0,
          display: 'flex',
          flexDirection: 'column',
          minHeight: 0,
          background: 'color-mix(in srgb, var(--surface), var(--shell) 40%)',
        }}
      >
        {fileError && (
          <p role="alert">{zh ? '请检查文件是否可读且小于 1 MiB' : 'Choose a readable file up to 1 MiB'}</p>
        )}
        {viewMode === 'home' && (
          <div style={{ display: 'flex', flexDirection: 'column', flex: 1, minHeight: 0, overflow: 'hidden' }}>
            <header className="hub-header" style={{ height: 'auto', flexShrink: 0, flexWrap: 'wrap', paddingBlock: 10 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                {!sidebarOpen && (
                  <button
                    type="button"
                    className="hub-btn hub-btn--sm"
                    onClick={() => setSidebarOpen(true)}
                    title={zh ? '展开侧栏' : 'Expand sidebar'}
                    style={{ padding: 6 }}
                  >
                    <PanelLeftOpen size={14} />
                  </button>
                )}
                <h1 style={{ margin: 0, fontSize: 19, fontWeight: 650, letterSpacing: '-0.01em' }}>
                  {zh ? '知识库' : 'Knowledge Base'}
                </h1>
                <span className="hub-badge">
                  {activePages.length} {zh ? '个页面' : 'pages'}
                </span>
              </div>

              <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="hub-btn hub-btn--sm"
                  disabled={readOnly}
                  onClick={() => fileInputRef.current?.click()}
                >
                  <Upload size={14} />
                  {zh ? '导入 Markdown' : 'Import Markdown'}
                </button>
                <button
                  type="button"
                  className="hub-btn hub-btn--sm"
                  disabled={activePages.length === 0}
                  onClick={handleExportMarkdown}
                >
                  <Download size={14} />
                  {zh ? '导出 Markdown' : 'Export Markdown'}
                </button>
                <button className="hub-btn hub-btn--sm" onClick={() => setExchange(true)}>
                  {zh ? '导出与外部笔记' : 'Export and external notes'}
                </button>
                <button
                  type="button"
                  className="hub-btn hub-btn--primary hub-btn--sm"
                  disabled={readOnly}
                  onClick={() => void handleCreatePage(null)}
                >
                  <Plus size={14} />
                  {zh ? '新建页面' : 'New Page'}
                </button>
              </div>
            </header>

            <div
              style={{
                display: 'flex',
                flexDirection: 'column',
                gap: 14,
                flex: 1,
                minHeight: 0,
                overflowY: 'auto',
                padding: '16px 24px 28px',
              }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  flexWrap: 'wrap',
                  gap: 8,
                }}
              >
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
                  <div style={{ fontSize: 16, fontWeight: 600 }}>
                    {zh ? '知识库为空' : 'Knowledge base is empty'}
                  </div>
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
                      {zh ? '新建页面' : 'New Page'}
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
                  {homePages.map((page) => (
                    <div
                      key={page.id}
                      className="hub-card"
                      role="button"
                      tabIndex={0}
                      onKeyDown={(e) => {
                        if (e.currentTarget === e.target && e.key === 'Enter') openPage(page.id)
                      }}
                      onClick={() => openPage(page.id)}
                      style={{
                        padding: 14,
                        cursor: 'pointer',
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 8,
                      }}
                    >
                      <div
                        style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}
                      >
                        <span style={{ fontSize: 20 }}>{pageIcon(page.icon)}</span>
                        <button
                          type="button"
                          className="hub-btn"
                          disabled={readOnly}
                          onClick={(e) => {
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
                      <div style={{ fontWeight: 600, fontSize: 14, overflowWrap: 'anywhere' }}>{page.title}</div>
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
                  {homePages.map((page) => (
                    <div
                      key={page.id}
                      className="hub-card"
                      role="button"
                      tabIndex={0}
                      onKeyDown={(e) => {
                        if (e.currentTarget === e.target && e.key === 'Enter') openPage(page.id)
                      }}
                      onClick={() => openPage(page.id)}
                      style={{
                        padding: '10px 14px',
                        cursor: 'pointer',
                        display: 'flex',
                        alignItems: 'center',
                        gap: 10,
                      }}
                    >
                      <span>{pageIcon(page.icon)}</span>
                      <span style={{ fontWeight: 500, flex: 1, overflowWrap: 'anywhere', minWidth: 0 }}>
                        {page.title}
                      </span>
                      <span className="hub-badge">
                        {page.versions.length} {zh ? '个版本' : 'versions'}
                      </span>
                      <span style={{ fontSize: 12, color: 'var(--muted)' }}>{formatTimestamp(page.updatedAt)}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        )}

        {viewMode === 'trash' && (
          <div
            style={{ display: 'flex', flexDirection: 'column', gap: 14, flex: 1, minHeight: 0, overflowY: 'auto' }}
          >
            <header className="hub-header" style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
              {!sidebarOpen && (
                <button
                  type="button"
                  className="hub-btn"
                  onClick={() => setSidebarOpen(true)}
                  style={{ padding: 6 }}
                >
                  <PanelLeftOpen size={14} />
                </button>
              )}
              <h1 style={{ margin: 0, fontSize: 20, fontWeight: 700 }}>{zh ? '回收站' : 'Trash'}</h1>
              <span className="hub-badge">{trashedPages.length}</span>
              <input
                className="hub-input"
                value={trashFilter}
                onChange={(e) => setTrashFilter(e.target.value)}
                placeholder={zh ? '搜索回收站' : 'Search trash'}
                style={{ minWidth: 0, flex: 1 }}
              />
            </header>

            <div className="hub-card" style={{ padding: '10px 14px', fontSize: 13, color: 'var(--muted)' }}>
              {zh
                ? '回收站中的页面默认保留 30 天，期间可随时恢复或永久删除。'
                : 'Pages in Trash are retained for 30 days and can be restored or permanently deleted.'}
            </div>

            {visibleTrash.length === 0 ? (
              <div className="hub-card" style={{ padding: 44, textAlign: 'center', color: 'var(--muted)' }}>
                {trashFilter
                  ? zh
                    ? '没有匹配的页面'
                    : 'No matching pages'
                  : zh
                    ? '回收站是空的'
                    : 'Trash is empty'}
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {visibleTrash.map((page) => {
                  const trashedMs =
                    page.trashedAt && page.trashedAt < 1e12 ? page.trashedAt * 1000 : (page.trashedAt ?? Date.now())
                  const elapsedDays = Math.max(0, Math.floor((Date.now() - trashedMs) / MS_PER_DAY))
                  const leftDays = Math.max(0, TRASH_RETENTION_DAYS - elapsedDays)
                  return (
                    <div
                      key={page.id}
                      className="hub-card"
                      style={{
                        padding: '10px 14px',
                        display: 'flex',
                        alignItems: 'center',
                        gap: 10,
                        flexWrap: 'wrap',
                      }}
                    >
                      <span>{pageIcon(page.icon)}</span>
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
                        onClick={() => {
                          if (
                            confirm(
                              zh ? '永久删除该页和所有版本？' : 'Permanently delete this page and its history?',
                            )
                          )
                            void onDeletePage(page.id)
                        }}
                        style={{
                          color: 'var(--danger)',
                          borderColor: 'color-mix(in srgb, var(--danger) 40%, var(--line))',
                        }}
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
          <KnowledgeEditor
            key={JSON.stringify([session, state.spaceId, selectedPage.id, refreshKey])}
            {...{
              session,
              state,
              page: selectedPage,
              zh,
              readOnly,
              suspended,
              leave,
              navigation,
              created,
              openPage,
              openReference,
              onUpsertPage,
              onRestoreVersion,
              onTrashPage,
              focusMode,
              setFocusMode,
              sidebarOpen,
              setSidebarOpen,
              createChild: () => handleCreatePage(selectedPage.id),
            }}
          />
        )}
      </div>
    </div>
  )
  if (!canvas) return contents
  return <aside aria-label={zh?'知识侧栏':'Knowledge sidebar'} className="hub-canvas-knowledge" onKeyDown={e=>{
    if(e.key==='Escape'&&!focusMode&&!e.nativeEvent.isComposing&&!e.defaultPrevented){e.preventDefault();void move(canvas.close)}
  }}>
    <div className="kb-row"><button type="button" className="hub-btn" onClick={()=>void move(canvas.close)}>
      {zh?'关闭知识侧栏':'Close knowledge sidebar'}
    </button></div>
    {contents}
  </aside>
}

export default KnowledgeView
