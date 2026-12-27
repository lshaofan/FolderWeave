import { SearchFileRead } from './SearchFileRead'
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  BookOpen,
  CheckSquare,
  ContactRound,
  Download,
  FileArchive,
  Folder,
  FolderOpen,
  LayoutDashboard,
  Moon,
  Plus,
  Search,
  SlidersHorizontal,
  Settings,
  StickyNote,
  Sun,
} from 'lucide-react'
import { SearchFilters, Highlight } from '../SearchFilters'
import { searchKinds, type SearchHit, type SearchKind } from '../bridge/hubSearch'
import { names, searchContext, SearchPreview, SearchStatus } from './HubSearchResults'
import { useHubSearch, type RefreshWorkspace } from './useHubSearch'
import type { HubState } from '../bridge/hub'
import type { SettingsSection } from './SettingsView'

export type HubCommandPaletteProps = {
  seed?: { value: string }
  session: string
  onHit: (hit: SearchHit, reference: boolean) => void
  refreshState: RefreshWorkspace
  hasDraft: () => boolean
  saving: boolean
  open: boolean
  state: HubState
  readOnly: boolean
  isDark: boolean
  language: 'zh' | 'en'
  onClose: () => void
  onNewProject: () => void
  onQuickTodo: () => void
  onNewNote: () => void
  onToggleDark: () => void
  onExportCompletedTodos: () => void
  onNavigate: (
    route: 'workbench' | 'projects' | 'todos' | 'notes' | 'knowledge' | 'library' | 'contacts' | 'settings',
    section?: SettingsSection,
  ) => void
  onOpenProject: (projectId: string) => void
}

type PaletteGroupKey = 'actions' | 'projects' | 'matches' | 'navigate'

type PaletteItem = {
  id: string
  group: PaletteGroupKey
  label: string
  subtitle?: string
  shortcut?: string
  keywords: string
  icon: ReactNode
  disabled?: boolean
  hit?: SearchHit
  run: () => void
}

export function HubCommandPalette({
  open,
  seed, session, onHit, refreshState, hasDraft, saving,
  state,
  readOnly,
  isDark,
  language,
  onClose,
  onNewProject,
  onQuickTodo,
  onNewNote,
  onToggleDark,
  onExportCompletedTodos,
  onNavigate,
  onOpenProject,
}: HubCommandPaletteProps) {
  const zh = language === 'zh'
  const [query, setQuery] = useState('')
  const [activeIndex, setActiveIndex] = useState(0)
  const [departure, setDeparture] = useState<{ kind: 'item'; id: string } | { kind: 'refresh' }>()
  const [filters, setFilters] = useState(false)
  const [kind, setKind] = useState<SearchKind | 'commands' | ''>('')
  const [composing, setComposing] = useState(false)
  const searching = open && kind !== 'commands' && query.trim() !== '' && !composing
  const search = useHubSearch(session, state.spaceId, state.revision, searching, query,
    kind && kind !== 'commands' ? kind : undefined)
  const previousSeed = useRef(seed)
  useEffect(() => {
    if (seed && seed !== previousSeed.current) {
      previousSeed.current = seed
      setQuery(seed.value)
      setKind('file')
      setActiveIndex(0)
    }
  }, [seed])
  const [reading, setReading] = useState<SearchHit>()
  const returnTo = useRef<{ id: string; folderId: string | null; scroll: number } | undefined>(undefined)
  const list = useRef<HTMLDivElement>(null)
  const activeRef = useRef<HTMLButtonElement>(null)
  const inputRef = useRef<HTMLInputElement | null>(null)

  useEffect(() => {
    if (open) {
      setDeparture(undefined)
      setComposing(false)
      if (!returnTo.current) setActiveIndex(0)
      const frame = requestAnimationFrame(() => inputRef.current?.focus())
      return () => cancelAnimationFrame(frame)
    }
  }, [open])

  const stageMap = useMemo(
    () => new Map(state.prefs.stages.map(s => [s.id, s.name])),
    [state.prefs.stages],
  )

  const allItems = useMemo<PaletteItem[]>(() => {
    if (!open) return []
    const q = query.trim().toLowerCase()
    const matchesQuery = (text: string) => !q || text.toLowerCase().includes(q)

    const rawActions: PaletteItem[] = [
      {
        id: 'act-new-project',
        group: 'actions',
        label: zh ? '新建项目' : 'New Project',
        subtitle: zh ? '创建项目卡片并关联本地文件夹' : 'Create project and link local folder',
        shortcut: 'C',
        keywords: '新建项目 create project xinjian xiangmu',
        icon: <Plus size={15} />,
        disabled: readOnly,
        run: onNewProject,
      },
      {
        id: 'act-quick-todo',
        group: 'actions',
        label: zh ? '快速添加待办' : 'Quick Add Todo',
        subtitle: zh ? '记录一条待办事项或任务' : 'Capture a todo item',
        shortcut: 'T',
        keywords: '快速添加待办 todo task daiban',
        icon: <CheckSquare size={15} />,
        disabled: readOnly,
        run: onQuickTodo,
      },
      {
        id: 'act-new-note',
        group: 'actions',
        label: zh ? '新建便签' : 'New Sticky Note',
        subtitle: zh ? '随手记录并可一键转为待办' : 'Quick local sticky note',
        keywords: '新建便签 note bianqian',
        icon: <StickyNote size={15} />,
        disabled: readOnly,
        run: onNewNote,
      },
      {
        id: 'act-toggle-dark',
        group: 'actions',
        label: isDark
          ? zh
            ? '切换为浅色外观（素白）'
            : 'Switch to Light Theme'
          : zh
            ? '切换为深色外观（墨夜）'
            : 'Switch to Dark Theme',
        keywords: '切换深浅外观 theme dark light 墨夜 素白',
        icon: isDark ? <Sun size={15} /> : <Moon size={15} />,
        run: onToggleDark,
      },
      {
        id: 'act-export-todos',
        group: 'actions',
        label: zh ? '导出已完成待办 CSV' : 'Export Completed Todos CSV',
        keywords: '导出已完成待办 csv export todos',
        icon: <Download size={15} />,
        run: onExportCompletedTodos,
      },
      {
        id: 'act-import-export',
        group: 'actions',
        label: zh ? '导入 / 导出织档数据包' : 'Import / Export Data Package',
        keywords: '导入 导出 数据包 package backup migration',
        icon: <FileArchive size={15} />,
        run: () => onNavigate('settings', 'importExport'),
      },
    ]
    const actions = rawActions.filter(
      item => !item.disabled && matchesQuery(`${item.label} ${item.subtitle ?? ''} ${item.keywords}`),
    )

    const projectItems: PaletteItem[] = q || kind ? [] : state.projects
      .filter(p =>
        matchesQuery(`${p.name} ${p.code} ${p.department} ${p.projectType} ${p.notes}`),
      )
      .slice(0, q ? 8 : 5)
      .map(p => ({
        id: `proj-${p.id}`,
        group: 'projects' as const,
        label: p.name,
        subtitle: [stageMap.get(p.stageId) ?? '', `${p.progress}%`, p.code, p.department]
          .filter(Boolean)
          .join(' · '),
        keywords: `${p.name} ${p.code} ${p.department}`,
        icon: <Folder size={15} />,
        run: () => onOpenProject(p.id),
      }))

    const liveMatches: PaletteItem[] = (search.view?.hits ?? []).map(hit => ({
      id: 'hit-' + hit.hitId, group: 'matches', label: hit.title || (zh ? '未命名' : 'Untitled'),
      subtitle: searchContext(state, hit, zh), keywords: '', hit, icon: <Search size={15} />,
      run: () => void search.resolve(hit, resolved => {
        returnTo.current = { id: hit.id, folderId: hit.folderId, scroll: list.current?.scrollTop ?? 0 }
        onHit(resolved, false)
      }),
    }))

    const navItems: PaletteItem[] = [
      {
        id: 'nav-workbench',
        group: 'navigate' as const,
        label: zh ? '工作台' : 'Workbench',
        shortcut: '⌘1',
        keywords: '工作台 workbench home gongzuotai',
        icon: <LayoutDashboard size={15} />,
        run: () => onNavigate('workbench'),
      },
      {
        id: 'nav-projects',
        group: 'navigate' as const,
        label: zh ? '项目' : 'Projects',
        shortcut: '⌘2',
        keywords: '项目 projects xiangmu',
        icon: <Folder size={15} />,
        run: () => onNavigate('projects'),
      },
      {
        id: 'nav-todos',
        group: 'navigate' as const,
        label: zh ? '待办' : 'Todos',
        shortcut: '⌘3',
        keywords: '待办 日历 todos calendar daiban',
        icon: <CheckSquare size={15} />,
        run: () => onNavigate('todos'),
      },
      {
        id: 'nav-notes',
        group: 'navigate' as const,
        label: zh ? '便签' : 'Notes',
        keywords: '便签 sticky notes bianqian',
        icon: <StickyNote size={15} />,
        run: () => onNavigate('notes'),
      },
      {
        id: 'nav-knowledge',
        group: 'navigate' as const,
        label: zh ? '知识库' : 'Knowledge Base',
        shortcut: '⌘4',
        keywords: '知识库 文档 knowledge wiki zhishiku',
        icon: <BookOpen size={15} />,
        run: () => onNavigate('knowledge'),
      },
      {
        id: 'nav-library',
        group: 'navigate' as const,
        label: zh ? '资料库' : 'Resource Library',
        shortcut: '⌘5',
        keywords: '资料库 标准 模板 library ziliaoku',
        icon: <FolderOpen size={15} />,
        run: () => onNavigate('library'),
      },
      {
        id: 'nav-contacts',
        group: 'navigate' as const,
        label: zh ? '通讯录' : 'Contacts',
        shortcut: '⌘6',
        keywords: '联系人 通讯录 contacts address book',
        icon: <ContactRound size={15} />,
        run: () => onNavigate('contacts'),
      },
      {
        id: 'nav-settings',
        group: 'navigate' as const,
        label: zh ? '设置' : 'Settings',
        shortcut: '⌘,',
        keywords: '设置 偏好 备份 settings shezhi',
        icon: <Settings size={15} />,
        run: () => onNavigate('settings'),
      },
    ].filter(item => matchesQuery(`${item.label} ${item.keywords}`))

    return kind && kind !== 'commands' ? liveMatches : [...actions, ...projectItems, ...liveMatches, ...navItems]
  }, [
    query, open,
    zh,
    readOnly,
    isDark,
    state.projects,
    state, search, kind, onHit,
    state.knowledgePages,
    state.libraryItems,
    stageMap,
    onNewProject,
    onQuickTodo,
    onNewNote,
    onToggleDark,
    onExportCompletedTodos,
    onNavigate,
    onOpenProject,
  ])

  useEffect(() => {
    setActiveIndex(prev => (allItems.length === 0 ? 0 : Math.min(prev, allItems.length - 1)))
  }, [allItems.length])

  const current = allItems[activeIndex]?.hit
  useEffect(() => { setReading(undefined) }, [current, open, search.view])
  useEffect(() => {
    if (!open || !search.view || !returnTo.current) return
    const { id, folderId, scroll } = returnTo.current
    returnTo.current = undefined
    const index = allItems.findIndex(item => item.hit?.id === id && item.hit.folderId === folderId)
    if (index >= 0) {
      setActiveIndex(index)
      if (list.current) list.current.scrollTop = scroll
    }
  }, [allItems, open, search.view])
  useEffect(() => { activeRef.current?.scrollIntoView?.({ block: 'nearest' }) }, [activeIndex, search.view])
  const needsRefresh = search.error === 'STALE_REVISION' || search.error === 'CHANGED'
  const pending = departure?.kind === 'item' ? allItems.find(item => item.id === departure.id)
    : departure?.kind === 'refresh' && needsRefresh ? 'refresh' : undefined
  const retry = (confirmed = false) => {
    if (!needsRefresh) return search.retry()
    if (!confirmed && hasDraft()) {
      setDeparture({ kind: 'refresh' })
      return
    }
    setDeparture(undefined)
    void search.refreshAndRetry(refreshState)
  }
  const executeItem = (item: PaletteItem | undefined, confirmed = false) => {
    if (!item || search.resolving) return
    if (!confirmed && item.id !== 'act-toggle-dark' && item.id !== 'act-export-todos' && hasDraft()) {
      setDeparture({ kind: 'item', id: item.id })
      return
    }
    setDeparture(undefined)
    if (!item.hit) onClose()
    item.run()
  }

  useEffect(() => {
    if (!open) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing || composing || e.defaultPrevented) return
      if (e.key === 'Escape' && reading) {
        e.preventDefault()
        setReading(undefined)
        inputRef.current?.focus()
      } else if (e.key === 'Enter' && e.altKey && current?.kind === 'file' && !pending) {
        e.preventDefault()
        void search.resolve(current, setReading)
      } else if (e.key === 'Escape') {
        e.preventDefault()
        onClose()
      } else if (pending) return
      else if (e.target !== inputRef.current && e.target !== window) return
      else if (e.key === 'ArrowDown') {
        e.preventDefault()
        if (allItems.length > 0) {
          setActiveIndex(prev => (prev + 1) % allItems.length)
        }
      } else if (e.key === 'ArrowUp') {
        e.preventDefault()
        if (allItems.length > 0) {
          setActiveIndex(prev => (prev - 1 + allItems.length) % allItems.length)
        }
      } else if (e.key === 'Enter' && !e.isComposing) {
        e.preventDefault()
        executeItem(allItems[activeIndex])
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [open, allItems, activeIndex, onClose, composing, reading, current, pending, search])

  if (!open) return null
  const active = allItems[activeIndex]
  const selected = active?.hit

  const groups: ReadonlyArray<{ key: PaletteGroupKey; title: string }> = [
    { key: 'actions', title: zh ? '操作' : 'Actions' },
    { key: 'projects', title: zh ? '项目' : 'Projects' },
    { key: 'matches', title: zh ? '当前空间' : 'Current space' },
    { key: 'navigate', title: zh ? '前往' : 'Navigate' },
  ]

  let flatCursor = 0

  return (
    <div
      className="hub-palette-backdrop"
      onClick={onClose}
      style={{
        position: 'fixed',
        inset: 0,
        zIndex: 90,
        background: 'var(--scrim)',
        display: 'flex',
        alignItems: 'flex-start',
        justifyContent: 'center',
        paddingTop: '7vh',
      }}
    >
      <div
        className="hub-palette-dialog hub-card"
        role="dialog"
        aria-modal="true"
        aria-label={zh ? '命令面板' : 'Command Palette'}
        onClick={e => e.stopPropagation()}
        style={{
          width: 'min(820px, calc(100vw - 32px))',
          height: pending ? 'auto' : 'min(660px, 86vh)',
          maxHeight: '86vh',
          display: 'flex',
          flexDirection: 'column',
          overflow: 'hidden',
          boxShadow: 'var(--panel-shadow)',
          background: 'var(--surface)',
          border: '1px solid var(--line)',
          borderRadius: 12,
        }}
      >
        {pending ? <section role="alertdialog" aria-label={zh ? '未保存的输入' : 'Unsaved changes'} className="hub-search-departure">
          <strong>{zh ? '当前页面有未保存的输入' : 'There are unsaved changes'}</strong>
          <p>{pending === 'refresh'
            ? (zh ? '重新检索需要刷新工作台，可能丢失这些输入。你可以取消刷新，返回当前页面保存。'
              : 'Retrying reloads the workspace and may discard these changes. Cancel to save them first.')
            : (zh ? '离开后可能丢失这些输入。你可以取消离开，返回当前页面保存。'
              : 'Leaving may discard your changes. Stay to save them first.')}</p>
          <div>
            <button type="button" autoFocus className="hub-btn hub-btn--primary" onClick={onClose}>
              {pending === 'refresh' ? (zh ? '取消刷新' : 'Cancel refresh') : (zh ? '取消离开' : 'Stay on page')}</button>
            <button type="button" className="hub-btn" disabled={saving}
              onClick={() => pending === 'refresh' ? retry(true) : executeItem(pending, true)}>
              {pending === 'refresh' ? (zh ? '继续刷新' : 'Refresh workspace') : (zh ? '继续离开' : 'Leave page')}</button>
          </div>
        </section> : <>
        {/* Search Input */}
        <div
          className="hub-palette-search"
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 10,
            padding: '12px 14px',
            borderBottom: '1px solid var(--line)',
          }}
        >
          <Search size={16} style={{ color: 'var(--muted)', flexShrink: 0 }} />
          <input
            ref={inputRef}
            aria-label={zh ? '搜索当前空间' : 'Search current space'}
            onCompositionStart={() => setComposing(true)}
            onCompositionEnd={() => setComposing(false)}
            value={query}
            onChange={e => {
              setQuery(e.target.value)
              setActiveIndex(0)
            }}
            placeholder={zh ? '搜索项目、文件、联系人或命令…' : 'Search files, projects, contacts or commands…'}
            style={{
              flex: 1,
              border: 'none',
              outline: 'none',
              background: 'transparent',
              color: 'var(--text)',
              fontSize: 14,
            }}
          />
          <select className="hub-select hub-select--sm" aria-label={zh ? '检索范围' : 'Search scope'}
            value={kind} onChange={e => { setKind(e.target.value as typeof kind); setActiveIndex(0) }}>
            <option value="">{zh ? '全部' : 'All'}</option>
            {searchKinds.map(k => <option key={k} value={k}>{names[k][zh ? 0 : 1]}</option>)}
            <option value="commands">{zh ? '命令' : 'Commands'}</option>
          </select>
          <button type="button" className="hub-icon-btn" aria-expanded={filters} aria-label={zh ? '筛选条件' : 'Filters'}
            disabled={kind === 'commands'} onClick={() => setFilters(v => !v)}><SlidersHorizontal size={16} /></button>
          <kbd
            style={{
              fontSize: 11,
              padding: '2px 6px',
              borderRadius: 4,
              border: '1px solid var(--line)',
              color: 'var(--muted)',
              background: 'var(--shell)',
            }}
          >
            Esc
          </kbd>
        </div>

        {filters && kind !== 'commands' && <SearchFilters query={query} language={language} update={value => {
          setQuery(value); setActiveIndex(0)
        }} />}
        {searching && <SearchStatus zh={zh} search={search} retry={() => retry()} disabled={needsRefresh && saving} />}
        <div className="hub-search-body">
        <div
          ref={list} className="hub-palette-list"
          style={{ flex: 1, overflowY: 'auto', padding: 8, display: 'flex', flexDirection: 'column', gap: 10 }}
        >
          {allItems.length === 0 && (search.pending || search.error || search.view?.paused) ? null : allItems.length === 0 ? (
            <div style={{ padding: 28, textAlign: 'center', fontSize: 13, color: 'var(--muted)' }}>
              {search.view?.partial
                ? (zh ? '已查范围内未找到。请缩小范围或在目标目录内查找，并检查目录授权和连接。' : 'No matches in searched locations. Narrow the scope or search inside the folder. Check access and connectivity.')
                : (zh ? '没有匹配的结果' : 'No matching commands or records')}
            </div>
          ) : (
            groups.map(group => {
              const items = allItems.filter(i => i.group === group.key)
              if (items.length === 0) return null
              return (
                <div key={group.key} className="hub-palette-group" style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
                  <div
                    style={{
                      fontSize: 11,
                      fontWeight: 700,
                      color: 'var(--muted)',
                      padding: '4px 10px',
                    }}
                  >
                    {group.title}
                  </div>
                  {items.map(item => {
                    const idx = flatCursor++
                    const active = idx === activeIndex
                    return (
                      <button
                        key={item.id}
                        ref={active ? activeRef : undefined}
                        data-search-kind={item.hit?.kind}
                        title={item.label}
                        type="button"
                        className={active ? 'hub-palette-item hub-palette-item-active' : 'hub-palette-item'}
                        onMouseEnter={() => setActiveIndex(idx)}
                        onClick={() => executeItem(item)}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          gap: 10,
                          width: '100%',
                          padding: '8px 10px',
                          borderRadius: 8,
                          border: 'none',
                          background: active ? 'var(--selected)' : 'transparent',
                          color: active ? 'var(--accent)' : 'var(--text)',
                          cursor: 'pointer',
                          textAlign: 'left',
                        }}
                      >
                        <span style={{ display: 'inline-flex', color: active ? 'var(--accent)' : 'var(--muted)' }}>
                          {item.icon}
                        </span>
                        <div style={{ flex: 1, minWidth: 0 }}>
                          <div style={{ fontSize: 13, fontWeight: 500, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                            {item.hit && item.hit.excerpt === item.label
                              ? <Highlight value={item.label} ranges={item.hit.ranges} /> : item.label}
                          </div>
                          {item.subtitle && (
                            <div style={{ fontSize: 11, color: 'var(--muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                              {item.subtitle}
                            </div>
                          )}
                        </div>
                        {item.shortcut && (
                          <kbd
                            style={{
                              fontSize: 11,
                              padding: '2px 6px',
                              borderRadius: 4,
                              border: '1px solid var(--line)',
                              color: 'var(--muted)',
                              background: 'var(--shell)',
                              fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
                            }}
                          >
                            {item.shortcut}
                          </kbd>
                        )}
                      </button>
                    )
                  })}
                </div>
              )
            })
          )}
        </div>

        {selected && <SearchPreview zh={zh} hit={selected} state={state} locked={!!search.resolving}
          open={() => executeItem(active)}
          reference={!readOnly && !!selected.relPath?.length
            ? () => void search.resolve(selected, resolved => onHit(resolved, true)) : undefined}>
          {selected.kind === 'file' && (reading && reading.hitId === selected.hitId
            ? <SearchFileRead key={reading.hitId} hit={reading} session={session} spaceId={state.spaceId} revision={state.revision} zh={zh} />
            : <button type="button" className="hub-btn" disabled={!!search.resolving}
                onClick={() => void search.resolve(selected, setReading)}>{zh ? '预览正文' : 'Preview content'} · Alt ↵</button>)}
        </SearchPreview>}
        </div>
        {/* Footer Hints */}
        <div
          className="hub-palette-footer"
          style={{
            padding: '7px 14px',
            borderTop: '1px solid var(--line)',
            background: 'var(--shell)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            fontSize: 11,
            color: 'var(--muted)',
          }}
        >
          <span>{zh ? '↑↓ 选择 · ↵ 执行 · Esc 关闭' : '↑↓ Select · ↵ Run · Esc Close'}</span>
          <span>{zh ? '纯本地离线检索' : 'Local Offline Search'}</span>
        </div>
        </>}
      </div>
    </div>
  )
}

export default HubCommandPalette
