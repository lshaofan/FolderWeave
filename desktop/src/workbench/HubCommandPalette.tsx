import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  BookOpen,
  CheckSquare,
  Download,
  FileArchive,
  Folder,
  FolderOpen,
  LayoutDashboard,
  Moon,
  Plus,
  Search,
  Settings,
  StickyNote,
  Sun,
} from 'lucide-react'
import type { HubState } from '../bridge/hub'
import type { SettingsSection } from './SettingsView'

export type HubCommandPaletteProps = {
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
    route: 'workbench' | 'projects' | 'todos' | 'notes' | 'knowledge' | 'library' | 'settings',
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
  run: () => void
}

export function HubCommandPalette({
  open,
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
  const inputRef = useRef<HTMLInputElement | null>(null)

  useEffect(() => {
    if (open) {
      setQuery('')
      setActiveIndex(0)
      requestAnimationFrame(() => inputRef.current?.focus())
    }
  }, [open])

  const stageMap = useMemo(
    () => new Map(state.prefs.stages.map(s => [s.id, s.name])),
    [state.prefs.stages],
  )

  const allItems = useMemo<PaletteItem[]>(() => {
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

    const projectItems: PaletteItem[] = state.projects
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

    const liveMatches: PaletteItem[] = []
    if (q) {
      for (const todo of state.todos) {
        if (matchesQuery(`${todo.title} ${todo.tags.join(' ')}`)) {
          liveMatches.push({
            id: `todo-${todo.id}`,
            group: 'matches',
            label: todo.title,
            subtitle: `${zh ? '待办' : 'Todo'}${todo.dueDate ? ` · ${todo.dueDate}` : ''}${todo.completed ? (zh ? ' · 已完成' : ' · Done') : ''}`,
            keywords: todo.title,
            icon: <CheckSquare size={15} />,
            run: () => onNavigate('todos'),
          })
          if (liveMatches.length >= 6) break
        }
      }
      for (const page of state.knowledgePages) {
        if (page.trashedAt !== null) continue
        if (matchesQuery(`${page.title} ${page.content}`)) {
          liveMatches.push({
            id: `kb-${page.id}`,
            group: 'matches',
            label: `${page.icon || '📄'} ${page.title}`,
            subtitle: zh ? '知识库页面' : 'Knowledge Page',
            keywords: page.title,
            icon: <BookOpen size={15} />,
            run: () => onNavigate('knowledge'),
          })
          if (liveMatches.length >= 10) break
        }
      }
      for (const item of state.libraryItems) {
        if (matchesQuery(`${item.title} ${item.code} ${item.sourceOrg} ${item.tags.join(' ')}`)) {
          liveMatches.push({
            id: `lib-${item.id}`,
            group: 'matches',
            label: item.title,
            subtitle: `${zh ? '资料库' : 'Library'}${item.code ? ` · ${item.code}` : ''}`,
            keywords: `${item.title} ${item.code}`,
            icon: <FolderOpen size={15} />,
            run: () => onNavigate('library'),
          })
          if (liveMatches.length >= 14) break
        }
      }
    }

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
        id: 'nav-settings',
        group: 'navigate' as const,
        label: zh ? '设置' : 'Settings',
        shortcut: '⌘,',
        keywords: '设置 偏好 备份 settings shezhi',
        icon: <Settings size={15} />,
        run: () => onNavigate('settings'),
      },
    ].filter(item => matchesQuery(`${item.label} ${item.keywords}`))

    return [...actions, ...projectItems, ...liveMatches, ...navItems]
  }, [
    query,
    zh,
    readOnly,
    isDark,
    state.projects,
    state.todos,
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

  const executeItem = (item: PaletteItem | undefined) => {
    if (!item) return
    onClose()
    item.run()
  }

  useEffect(() => {
    if (!open) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault()
        onClose()
      } else if (e.key === 'ArrowDown') {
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
  }, [open, allItems, activeIndex, onClose])

  if (!open) return null

  const groups: ReadonlyArray<{ key: PaletteGroupKey; title: string }> = [
    { key: 'actions', title: zh ? '操作' : 'Actions' },
    { key: 'projects', title: zh ? '项目' : 'Projects' },
    { key: 'matches', title: zh ? '待办 / 知识库 / 资料库' : 'Todos / Knowledge / Library' },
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
        paddingTop: '12vh',
      }}
    >
      <div
        className="hub-palette-dialog hub-card"
        role="dialog"
        aria-modal="true"
        aria-label={zh ? '命令面板' : 'Command Palette'}
        onClick={e => e.stopPropagation()}
        style={{
          width: 'min(620px, calc(100vw - 32px))',
          maxHeight: '70vh',
          display: 'flex',
          flexDirection: 'column',
          overflow: 'hidden',
          boxShadow: 'var(--panel-shadow)',
          background: 'var(--surface)',
          border: '1px solid var(--line)',
          borderRadius: 12,
        }}
      >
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
            value={query}
            onChange={e => {
              setQuery(e.target.value)
              setActiveIndex(0)
            }}
            placeholder={zh ? '搜索项目、待办、知识库、资料库或执行操作…' : 'Search projects, todos, knowledge, library, or run actions…'}
            style={{
              flex: 1,
              border: 'none',
              outline: 'none',
              background: 'transparent',
              color: 'var(--text)',
              fontSize: 14,
            }}
          />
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

        {/* Results */}
        <div
          className="hub-palette-list"
          style={{ flex: 1, overflowY: 'auto', padding: 8, display: 'flex', flexDirection: 'column', gap: 10 }}
        >
          {allItems.length === 0 ? (
            <div style={{ padding: 28, textAlign: 'center', fontSize: 13, color: 'var(--muted)' }}>
              {zh ? '没有匹配的结果' : 'No matching commands or records'}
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
                            {item.label}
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
      </div>
    </div>
  )
}

export default HubCommandPalette
