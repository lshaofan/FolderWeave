import { useEffect, useId, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import {
  Columns2, Ellipsis, ExternalLink, File, FolderClosed, PanelBottom, PanelLeftClose, PanelLeftOpen,
  Pin, RotateCcw, Rows2, Search, X,
} from 'lucide-react'
import { Folder, folderId, formatSize, type useFolder } from './Folder'
import { errorCode } from './bridge/errors'
import { detachWindow, resolveFile, restoreFolder, type FileLocation, type FilePage, type Layout } from './bridge/layout'
import type { CommandTarget, LayoutCommands } from './commands/model'
import { layoutDefaults as defaults, useLayoutPreferences } from './useLayoutPreferences'
import type { FolderPage } from './bridge/folder'
import './styles/layout.css'

const copy = {
  zh: {
    pages: '文件标签页', files: '目录', details: '文件信息', name: '名称', size: '大小', location: '所在目录',
    single: '单页', horizontal: '左右分屏', vertical: '上下分屏', split: '分屏方式', options: '标签页操作',
    pin: '固定当前页', unpin: '设为临时页', close: '关闭', closeOthers: '关闭其他标签页', restore: '恢复关闭页',
    earlier: '向左移动', later: '向右移动', detach: '在新窗口打开', search: '搜索标签页', noTabs: '没有匹配的标签页',
    collapse: '折叠项目栏', expand: '展开项目栏', bottom: '固定底部信息', reset: '复位布局', resize: '调整分屏',
    resizeRail: '调整项目栏', closeFolder: '关闭文件夹', untitled: '请选择文件', folderChanged: '项目已在其他窗口更新',
    reload: '刷新项目', reloadLayout: '重新读取布局', loadFailed: '无法读取布局', saveFailed: '无法保存布局，请重试',
    conflict: '另一窗口已更新布局，请重读后再调整', removed: '文件不可用，请在目录中重新选择',
    detachFailed: '无法打开窗口，请重试', count: '项', draft: '草稿未保存',
  },
  en: {
    pages: 'File tabs', files: 'Directory', details: 'File information', name: 'Name', size: 'Size', location: 'Folder',
    single: 'Single pane', horizontal: 'Side by side', vertical: 'Stacked panes', split: 'Split mode', options: 'Tab actions',
    pin: 'Pin current tab', unpin: 'Make temporary', close: 'Close', closeOthers: 'Close other tabs', restore: 'Restore closed tab',
    earlier: 'Move left', later: 'Move right', detach: 'Open in new window', search: 'Search tabs', noTabs: 'No matching tabs',
    collapse: 'Collapse projects', expand: 'Expand projects', bottom: 'Keep information bar visible', reset: 'Reset layout', resize: 'Resize split',
    resizeRail: 'Resize project sidebar', closeFolder: 'Close folder', untitled: 'Select a file', folderChanged: 'This project changed in another window',
    reload: 'Refresh project', reloadLayout: 'Reload layout', loadFailed: 'Could not read the layout', saveFailed: 'Could not save the layout. Try again.',
    conflict: 'Another window updated the layout. Reload before editing.', removed: 'File unavailable. Select it again in the directory.',
    detachFailed: 'Could not open the window. Try again.', count: 'items', draft: 'Unsaved draft',
  },
}
type Language = keyof typeof copy
type Tab = { file: FilePage; pinned: boolean }
type SavedTab = { file: FileLocation; pinned: boolean }
type Memory = { tabs: SavedTab[]; closed: SavedTab[]; directory: string[]; selected: string }

const directory = 'directory'
const tabLimit = 24
const historyLimit = 12
const fileKey = ({ name, location }: FileLocation) => JSON.stringify([location, name])

function validLocation(value: unknown): value is string[] {
  return Array.isArray(value) && value.length <= 64 && value.every(part =>
    typeof part === 'string' && part.length > 0 && part.length <= 1024 &&
    part !== '.' && part !== '..' && !part.includes('/') && !part.includes('\0'))
}

function validTab(value: unknown): value is SavedTab {
  if (!value || typeof value !== 'object' || !('file' in value) || !('pinned' in value) ||
    typeof value.pinned !== 'boolean') return false
  const file = value.file
  return !!file && typeof file === 'object' && 'location' in file && validLocation(file.location) &&
    'name' in file && validLocation([file.name])
}

function readMemory(key: string): Memory | null {
  try {
    const encoded = localStorage.getItem(key)
    if (!encoded || encoded.length > 192_000) return null
    const value = JSON.parse(encoded)
    if (!value || !validLocation(value.directory) || typeof value.selected !== 'string' ||
      !Array.isArray(value.tabs) || !Array.isArray(value.closed)) return null
    return { ...value, tabs: value.tabs.filter(validTab).slice(0, tabLimit),
      closed: value.closed.filter(validTab).slice(-historyLimit) }
  } catch { return null }
}

function identity(file: FileLocation): FileLocation {
  return { location: file.location, name: file.name }
}

export function LayoutWorkspace({ locateCursor, folder, page, session, language, active, busy, drafts, initialTab, detached,
  projectSession, onExpired, onBusy, onDirty, rail, capabilities, onManage, onCatalog, readOnly, revision = 0,
  registerCommands }: {
  locateCursor?: string
  onCatalog?: () => void
  onManage?: (generation?: string) => void
  readOnly?: boolean
  revision?: number
  folder: ReturnType<typeof useFolder>
  page: FolderPage
  session: string
  language: Language
  active: boolean
  busy: boolean
  drafts: { topic?: boolean; rules?: boolean } | undefined
  initialTab?: FilePage | null
  detached: boolean
  projectSession?: string
  onExpired: () => void
  onBusy: (busy: boolean) => void
  onDirty: (dirty: boolean, source: 'topic' | 'rules') => void
  rail: ReactNode
  capabilities: string[]
  registerCommands?: (source: () => LayoutCommands) => () => void
}) {
  const t = copy[language]
  const dirty = !!(drafts?.topic || drafts?.rules)
  const detailId = useId()
  const [tabs, setTabs] = useState<Tab[]>(() => initialTab ? [{ file: initialTab, pinned: true }] : [])
  const [selected, setSelected] = useState(initialTab ? fileKey(initialTab) : directory)
  const [closed, setClosed] = useState<SavedTab[]>([])
  const layout = useLayoutPreferences(session, page.cursor, page.layoutKey, page.tabId, onExpired)
  const prefs = layout.layout
  useEffect(()=>{if(locateCursor)setSelected(directory)},[locateCursor])
  const skipRestore = useRef(!active)
  const [ready, setReady] = useState(() => detached || !page.layoutKey || !readMemory('folderweave.tabs.v1.' + page.layoutKey))
  const [notice, setNotice] = useState<'removed' | 'detachFailed' | null>(null)
  const [changed, setChanged] = useState(false)
  const [projectEpoch, setProjectEpoch] = useState(0)
  const [tabAccessEpoch, setTabAccessEpoch] = useState(0)
  const [filter, setFilter] = useState('')
  const [findOpen, setFindOpen] = useState(false)
  const [movingSize, setMovingSize] = useState<number | null>(null)
  const [movingRail, setMovingRail] = useState<number | null>(null)
  const drag = useRef<{ key: string; used: boolean } | null>(null)
  const focusSelected = useRef(false)
  const fileTimer = useRef<number | undefined>(undefined)
  const initial = useRef({ page, replace: folder.replace })
  const tabBar = useRef<HTMLDivElement>(null)
  const search = useRef<HTMLInputElement>(null)
  const menu = useRef<HTMLDetailsElement>(null)
  const searchPanel = useRef<HTMLDivElement>(null)
  const findTrigger = useRef<HTMLButtonElement>(null)
  const layoutCommands = useRef<LayoutCommands | null>(null)
  const currentPage = useRef<{ cursor: string; session: string } | null>(null)
  const resolvingTab = useRef(false)
  useEffect(() => {
    const singlePane = prefs.split === 'off' || window.matchMedia?.('(max-width: 1039px)').matches
    if (!focusSelected.current && !(active && selected !== directory && singlePane && document.activeElement === document.body)) return
    focusSelected.current = false
    tabBar.current?.querySelector<HTMLButtonElement>('[role="tab"][aria-selected="true"]')?.focus()
  }, [active, prefs.split, selected])
  const activeTab = tabs.find(tab => fileKey(tab.file) === selected)
  const index = tabs.findIndex(tab => fileKey(tab.file) === selected)
  const memoryKey = page.layoutKey ? 'folderweave.tabs.v1.' + page.layoutKey : null
  const canOpen = tabs.length < tabLimit || tabs.some(tab => !tab.pinned)
  useEffect(() => {
    currentPage.current = { cursor: page.cursor, session }
    return () => { currentPage.current = null }
  }, [page.cursor, session])

  useEffect(() => {
    let live = true
    if (detached || skipRestore.current || !memoryKey) { setReady(true); return }
    const remembered = readMemory(memoryKey)
    if (!remembered) { setReady(true); return }
    const { page: first, replace } = initial.current
    void Promise.resolve().then(async () => {
      if (!live) return
      const reopened = await Promise.allSettled(remembered.tabs.map(async tab => {
        const file = await resolveFile(session, first.cursor, tab.file)
        return file && { ...tab, file: { ...file, location: tab.file.location } }
      }))
      if (!live) return
      for (const result of reopened) {
        if (result.status === 'rejected' && errorCode(result.reason) === 'STALE_SESSION') throw result.reason
      }
      if (!locateCursor && remembered.directory.length) {
        try {
          const restored = await restoreFolder(session, first.cursor, remembered.directory)
          if (!live) return
          replace(restored, false)
        } catch (reason) {
          if (!live) return
          if (errorCode(reason) === 'STALE_SESSION') throw reason
          setNotice('removed')
        }
      }
      const seen = new Set<string>()
      const valid = reopened.flatMap(result => {
        const tab = result.status === 'fulfilled' ? result.value : null
        if (!tab) return []
        const key = fileKey(tab.file)
        if (seen.has(key)) return []
        seen.add(key)
        return [tab]
      })
      setTabs(valid)
      setClosed(remembered.closed)
      if (!locateCursor && seen.has(remembered.selected)) setSelected(remembered.selected)
      if (valid.length < remembered.tabs.length) setNotice('removed')
    }).catch(reason => {
      if (!live) return
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setNotice('removed')
    }).finally(() => { if (live) setReady(true) })
    return () => { live = false }
  }, [detached, memoryKey, onExpired, session])

  useEffect(() => {
    if (!ready || detached || !memoryKey) return
    try {
      localStorage.setItem(memoryKey, JSON.stringify({
        tabs: tabs.map(tab => ({ ...tab, file: identity(tab.file) })),
        closed: closed.map(tab => ({ ...tab, file: identity(tab.file) })),
        selected, directory: page.breadcrumbs.slice(1),
      }))
    } catch { /* Storage is optional for tab history. */ }
  }, [closed, detached, memoryKey, page.breadcrumbs, ready, selected, tabs])

  useEffect(() => {
    function remote(event: Event) {
      const { kind, layoutKey, tabId } = (event as CustomEvent).detail ?? {}
      if (tabId === page.tabId || (layoutKey !== page.layoutKey && layoutKey !== '')) return
      if (kind === 'sharing') setProjectEpoch(n => n + 1)
      if (kind === 'project' || kind === 'rules') setChanged(true)
    }
    window.addEventListener('folderweave-change', remote)
    return () => { window.removeEventListener('folderweave-change', remote) }
  }, [page.layoutKey, page.tabId])

  useEffect(() => {
    function dismiss(event: PointerEvent) {
      const target = event.target as Node | null
      if (menu.current?.open && !menu.current.contains(target)) menu.current.open = false
      if (!searchPanel.current?.contains(target) && !findTrigger.current?.contains(target)) setFindOpen(false)
    }
    document.addEventListener('pointerdown', dismiss)
    return () => { document.removeEventListener('pointerdown', dismiss); window.clearTimeout(fileTimer.current) }
  }, [])

  function changeLayout(next: Layout) {
    if (ready && !busy && !folder.busy) void layout.save(next)
  }

  function openFile(file: FilePage, pinned: boolean) {
    const key = fileKey(file)
    const existing = tabs.find(tab => fileKey(tab.file) === key)
    const temporary = tabs.findIndex(tab => !tab.pinned)
    if (!existing && temporary < 0 && !canOpen) return
    if (existing) {
      setTabs(tabs.map(tab => tab === existing ? { file, pinned: pinned || tab.pinned } : tab))
    } else {
      const tab = { file, pinned }
      const next = [...tabs]
      if (temporary >= 0) next[temporary] = tab
      else next.push(tab)
      setTabs(next)
    }
    setSelected(key)
  }

  function openRow(item: FolderPage['entries'][number], pinned: boolean) {
    if (!ready || item.kind !== 'file') return
    const file = { kind: 'file' as const, name: item.name, size: item.size, location: page.breadcrumbs.slice(1) }
    window.clearTimeout(fileTimer.current)
    const singlePane = prefs.split === 'off' || window.matchMedia?.('(max-width: 1039px)').matches
    if (!pinned && singlePane) {
      fileTimer.current = window.setTimeout(() => {
        focusSelected.current = true
        openFile(file, false)
      }, 260)
    } else {
      if (singlePane) focusSelected.current = true
      openFile(file, pinned)
    }
  }

  function close(remove: Tab[]) {
    const next = tabs.filter(tab => !remove.includes(tab))
    setClosed(previous => [...previous, ...remove].slice(-historyLimit))
    setTabs(next)
    if (activeTab && remove.includes(activeTab)) {
      setSelected(directory)
      tabBar.current?.querySelector<HTMLButtonElement>('[role="tab"]')?.focus()
    }
  }

  async function withCheckedFile(tab: SavedTab, act: (file: FilePage) => void) {
    if (resolvingTab.current || !ready || folder.busy || busy || dirty) return false
    resolvingTab.current = true
    onBusy(true)
    setNotice(null)
    const requestedPage = currentPage.current
    try {
      const file = await resolveFile(session, page.cursor, tab.file)
      if (currentPage.current !== requestedPage) return false
      if (!file) {
        setNotice('removed')
        setTabAccessEpoch(epoch => epoch + 1)
        return false
      }
      act({ ...file, location: tab.file.location })
      return true
    } catch (reason) {
      if (currentPage.current !== requestedPage) return false
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else {
        setNotice('removed')
        setTabAccessEpoch(epoch => epoch + 1)
      }
      return false
    } finally { resolvingTab.current = false; onBusy(false) }
  }

  function canRestore(tab?: SavedTab) {
    return !!tab && (canOpen || tabs.some(item => fileKey(item.file) === fileKey(tab.file)))
  }

  async function restore(tab = closed.at(-1)) {
    if (!tab || !closed.includes(tab) || !canRestore(tab)) return false
    return withCheckedFile(tab, file => {
      folder.select(folderId(page))
      focusSelected.current = true
      openFile(file, tab.pinned)
      setClosed(previous => previous.filter(item => fileKey(item.file) !== fileKey(tab.file)))
    })
  }

  function move(key: string, to: number) {
    const from = tabs.findIndex(tab => fileKey(tab.file) === key)
    if (from < 0 || to < 0 || to >= tabs.length || to === from) return
    const next = [...tabs]
    const [moving] = next.splice(from, 1)
    if (!moving) return
    next.splice(to, 0, moving)
    setTabs(next)
  }

  async function detach(file: FilePage | null, moveTab?: Tab) {
    if (busy || folder.busy || !ready) return
    onBusy(true)
    setNotice(null)
    try {
      await detachWindow(session, page.cursor, file)
      if (moveTab) close([moveTab])
    } catch (reason) {
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setNotice('detachFailed')
    } finally { onBusy(false) }
  }

  const showDetails = !!activeTab
  const disabled = !ready || busy || folder.busy
  const prefsDisabled = disabled || layout.pending || layout.mustReload
  const style = {
    '--folder-rail': `${movingRail ?? prefs.directoryWidth}px`,
    '--file-detail': `${movingSize ?? prefs.detailWidth}px`,
  } as CSSProperties
  const findResults = tabs.filter(tab => tab.file.name.toLocaleLowerCase().includes(filter.trim().toLocaleLowerCase()))
  function selectTab(key: string) {
    setSelected(key)
    setFindOpen(false)
  }

  useEffect(() => {
    layoutCommands.current = {
      active,
      canFind: active && !disabled && !dirty,
      find: () => { if (!disabled && !dirty) { setFilter(''); setFindOpen(true); search.current?.focus() } },
      canRestore: active && !disabled && !dirty && canRestore(closed.at(-1)),
      restoreLatest: () => restore(),
      load: async () => {
        if (!ready) return { open: [], closed: [] }
        const detail = page.breadcrumbs[0]
        const checked = [...tabs.map(tab => ({ tab, closed: false })),
          ...[...closed].reverse().filter(tab => canRestore(tab)).map(tab => ({ tab, closed: true }))]
        const seen = new Set<string>()
        const requestedPage = currentPage.current
        const results = await Promise.allSettled(checked.filter(({ tab, closed }) => {
          const key = fileKey(tab.file)
          if (closed && seen.has(key)) return false
          seen.add(key)
          return true
        }).map(async entry => ({ ...entry, file: await resolveFile(session, page.cursor, entry.tab.file) })))
        const open: CommandTarget[] = []
        const closedTabs: CommandTarget[] = []
        if (currentPage.current !== requestedPage) return { open, closed: closedTabs }
        if (results.some(result => result.status === 'rejected' && errorCode(result.reason) === 'STALE_SESSION')) {
          onExpired()
          return { open, closed: closedTabs }
        }
        for (const result of results) {
          if (result.status !== 'fulfilled') continue
          const entry = result.value
          if (!entry.file) continue
          if (entry.closed) closedTabs.push({ label: entry.file.name, detail,
            run: () => layoutCommands.current?.restoreTab(fileKey(entry.tab.file)) ?? false })
          else open.push({ label: entry.file.name, detail,
            run: () => layoutCommands.current?.selectTab(fileKey(entry.tab.file)) ?? false })
        }
        return { open, closed: closedTabs, failed: results.some(result => result.status === 'rejected') }
      },
      restoreTab: key => {
        const tab = [...closed].reverse().find(tab => fileKey(tab.file) === key)
        return tab ? restore(tab) : false
      },
      selectTab: key => {
        const tab = tabs.find(tab => fileKey(tab.file) === key)
        if (!tab) return false
        return withCheckedFile(tab, () => {
          folder.select(folderId(page))
          focusSelected.current = true
          selectTab(key)
        })
      },
    }
  })
  useEffect(() => {
    if (!registerCommands) return
    return registerCommands(() => layoutCommands.current!)
  }, [registerCommands, active, page.cursor, ready, tabs, closed, tabAccessEpoch])

  return <div className="layout-workspace" hidden={!active} style={style} data-collapsed={prefs.collapsed}>
    <div className="layout-sidebar">
      <div className="layout-sidebar-actions">
        <button className="layout-icon" title={prefs.collapsed ? t.expand : t.collapse} aria-label={prefs.collapsed ? t.expand : t.collapse}
          disabled={prefsDisabled} onClick={() => changeLayout({ ...prefs, collapsed: !prefs.collapsed })}>
          {prefs.collapsed ? <PanelLeftOpen /> : <PanelLeftClose />}
        </button>
      </div>
      {rail}
    </div>
    {!prefs.collapsed && <Divider label={t.resizeRail} value={prefs.directoryWidth} min={208} max={336}
      disabled={prefsDisabled} preview={setMovingRail} commit={width => changeLayout({ ...prefs, directoryWidth: width })} />}
    <div className="layout-main">
      <div className="tab-tools">
        <div className="folder-tabs" role="tablist" aria-label={t.pages} ref={tabBar} onKeyDown={event => {
          const items = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]')]
          const i = items.indexOf(event.target as HTMLButtonElement)
          if (i < 0 || event.nativeEvent.isComposing) return
          if (event.altKey && i > 0 && (event.key === 'ArrowLeft' || event.key === 'ArrowRight')) {
            event.preventDefault()
            const moving = tabs[i - 1]
            if (moving) move(fileKey(moving.file), i - 1 + (event.key === 'ArrowLeft' ? -1 : 1))
            return
          }
          const next = { ArrowLeft: (i + items.length - 1) % items.length, ArrowRight: (i + 1) % items.length,
            Home: 0, End: items.length - 1 }[event.key]
          if (next !== undefined) { event.preventDefault(); items[next]?.focus(); items[next]?.click() }
        }}>
          <button role="tab" aria-selected={!showDetails} tabIndex={!showDetails ? 0 : -1} onClick={() => selectTab(directory)}>
            <FolderClosed />{t.files}{dirty && <span className="draft-mark" role="img" title={t.draft} aria-label={t.draft} />}
          </button>
          {tabs.map((tab, i) => {
            const key = fileKey(tab.file)
            return <div className="file-tab" key={key} data-selected={key === selected}
              onDragOver={event => { if (drag.current) { event.preventDefault(); event.dataTransfer.dropEffect = 'move' } }}
              onDrop={event => {
                if (!drag.current) return
                event.preventDefault()
                move(drag.current.key, i)
                drag.current.used = true
              }}>
              <button role="tab" aria-selected={key === selected} aria-controls={detailId} tabIndex={key === selected ? 0 : -1}
                title={tab.file.name} draggable={!disabled} onDragStart={event => {
                  drag.current = { key, used: false }
                  event.dataTransfer.setData('text/plain', 'folderweave-tab')
                  event.dataTransfer.effectAllowed = 'move'
                }} onDragEnd={event => {
                  const current = drag.current
                  drag.current = null
                  if (!current || current.used || event.dataTransfer.dropEffect !== 'none') return
                  if (event.clientX < 0 || event.clientX >= window.innerWidth || event.clientY < 0 || event.clientY >= window.innerHeight) {
                    void detach(tab.file, tab)
                  }
                }}
                onClick={() => selectTab(key)} onDoubleClick={() => setTabs(tabs.map(item => item === tab ? { ...tab, pinned: true } : item))}>
                {tab.pinned ? <Pin /> : <File />}<bdi data-temporary={!tab.pinned}>{tab.file.name}</bdi>
              </button>
              <button className="layout-icon" aria-label={`${t.close} ${tab.file.name}`} onClick={() => close([tab])}><X /></button>
            </div>
          })}
        </div>
        <button className="layout-icon" type="button" aria-label={t.search} title={t.search} aria-expanded={findOpen}
          ref={findTrigger} onClick={() => setFindOpen(!findOpen)}><Search /></button>
        <details className="layout-menu" ref={menu} onKeyDown={event => {
          if (event.key === 'Escape' && menu.current) { menu.current.open = false; menu.current.querySelector('summary')?.focus() }
        }}>
          <summary aria-label={t.options} title={t.options}><Ellipsis /></summary>
          <div className="layout-popover">
            {activeTab && <button onClick={() => setTabs(tabs.filter(tab => activeTab.pinned ? tab.pinned : true)
              .map(tab => tab === activeTab ? { ...tab, pinned: !tab.pinned } : tab))}>
              <Pin />{activeTab.pinned ? t.unpin : t.pin}
            </button>}
            <button disabled={index < 1} onClick={() => move(selected, index - 1)}>{t.earlier}</button>
            <button disabled={index < 0 || index >= tabs.length - 1} onClick={() => move(selected, index + 1)}>{t.later}</button>
            <button disabled={!tabs.some(tab => tab !== activeTab)} onClick={() => close(tabs.filter(tab => tab !== activeTab))}>{t.closeOthers}</button>
            <button disabled={!closed.length || disabled} onClick={() => void restore()}>{t.restore}</button>
            <button disabled={disabled} onClick={() => detach(activeTab?.file ?? null)}><ExternalLink />{t.detach}</button>
            <div className="layout-menu-rule" />
            <button disabled={prefsDisabled} aria-pressed={prefs.split === 'off'}
              onClick={() => changeLayout({ ...prefs, split: 'off' })}>{t.single}</button>
            <button disabled={prefsDisabled} aria-pressed={prefs.split === 'horizontal'}
              onClick={() => changeLayout({ ...prefs, split: 'horizontal' })}><Columns2 />{t.horizontal}</button>
            <button disabled={prefsDisabled} aria-pressed={prefs.split === 'vertical'}
              onClick={() => changeLayout({ ...prefs, split: 'vertical' })}><Rows2 />{t.vertical}</button>
            <button disabled={prefsDisabled} aria-pressed={prefs.bottom === 'fixed'}
              onClick={() => changeLayout({ ...prefs, bottom: prefs.bottom === 'fixed' ? 'auto' : 'fixed' })}>
              <PanelBottom />{t.bottom}
            </button>
            <button disabled={prefsDisabled} onClick={() => changeLayout(defaults)}><RotateCcw />{t.reset}</button>
          </div>
        </details>
        {findOpen && <div className="layout-popover layout-search" ref={searchPanel} onKeyDown={event => {
          if (event.nativeEvent.isComposing) return
          if (event.key === 'Escape') { setFindOpen(false); findTrigger.current?.focus() }
          if (event.key === 'Enter' && event.target === search.current && findResults[0]) {
            selectTab(fileKey(findResults[0].file))
            findTrigger.current?.focus()
          }
        }}>
          <input ref={search} autoFocus type="search" aria-label={t.search} placeholder={t.search} value={filter}
            onChange={event => setFilter(event.target.value)} />
          {findResults.map(tab => <button key={fileKey(tab.file)} onClick={() => {
            selectTab(fileKey(tab.file))
            findTrigger.current?.focus()
          }}><bdi>{tab.file.name}</bdi></button>)}
          {!findResults.length && <p role="status">{t.noTabs}</p>}
        </div>}
      </div>
      {layout.issue && <div className="layout-notice" role="alert">{t[layout.issue]}
        {layout.mustReload ? <button disabled={disabled || layout.pending} onClick={layout.reload}>{t.reloadLayout}</button>
          : <button className="layout-icon" aria-label={t.close} onClick={layout.dismiss}><X /></button>}
      </div>}
      {notice && <div className="layout-notice" role="alert">{t[notice]}
        <button className="layout-icon" aria-label={t.close} onClick={() => setNotice(null)}><X /></button>
      </div>}
      {changed && <div className="layout-notice" role="status">{t.folderChanged}<button disabled={disabled || dirty} onClick={() => {
        void folder.run('refresh')
        setChanged(false)
      }}>{t.reload}</button></div>}
      <div className="layout-panes" data-split={prefs.split} data-details={showDetails}>
        <div className="layout-directory">
          <Folder {...folder} page={page} status={null} busy={disabled} language={language} active={active}
            projectSession={projectSession} onExpired={onExpired} savingProject={busy} onProjectSaving={onBusy}
            onFile={openRow} selectedName={activeTab && fileKey(activeTab.file) === fileKey({ name: activeTab.file.name, location: page.breadcrumbs.slice(1) })
              ? activeTab.file.name : page.locatedName} onDirty={onDirty} closeLabel={t.closeFolder} projectEpoch={projectEpoch + revision} onManage={onManage} onCatalog={onCatalog} readOnly={readOnly}
            capabilities={capabilities} drafts={drafts} coordination={{ session, refreshProject: () => setProjectEpoch(n => n + 1) }} />
        </div>
        {showDetails && prefs.split !== 'off' && <Divider label={t.resize} value={prefs.detailWidth} min={160} max={720}
          vertical={prefs.split === 'vertical'} reverse disabled={prefsDisabled}
          preview={setMovingSize} commit={width => changeLayout({ ...prefs, detailWidth: width })} />}
        {activeTab && <section id={detailId} role="tabpanel" aria-label={t.details} className="file-information">
          <h2><bdi>{activeTab.file.name}</bdi></h2>
          <dl>
            <dt>{t.size}</dt><dd>{formatSize(activeTab.file.size)}</dd>
            <dt>{t.location}</dt><dd><bdi>{[page.breadcrumbs[0], ...activeTab.file.location].join(' / ')}</bdi></dd>
          </dl>
        </section>}
      </div>
      <div className="layout-info" data-autohide={prefs.bottom === 'auto' && !folder.status && ready}
        tabIndex={prefs.bottom === 'auto' && !folder.status && ready ? 0 : undefined}>
        {!ready ? <span role="status">{folder.t.loading}</span> : folder.status || <span>{page.entries.length} {t.count}</span>}
      </div>
    </div>
  </div>
}

function Divider({ label, value, min, max, vertical, reverse, disabled, preview, commit }: {
  label: string
  value: number
  min: number
  max: number
  vertical?: boolean
  reverse?: boolean
  disabled: boolean
  preview: (value: number | null) => void
  commit: (value: number) => void
}) {
  const pointer = useRef<{ origin: number; value: number } | null>(null)
  function renderedValue(handle: HTMLElement) {
    const rect = handle.nextElementSibling?.getBoundingClientRect()
    return reverse && rect ? (vertical ? rect.height : rect.width) || value : value
  }
  const clamp = (next: number) => Math.min(max, Math.max(min, Math.round(next)))
  return <div className="layout-divider" role="separator" tabIndex={disabled ? -1 : 0} aria-label={label}
    aria-orientation={vertical ? 'horizontal' : 'vertical'} aria-valuenow={value} aria-valuemin={min} aria-valuemax={max}
    onPointerDown={event => {
      if (disabled || event.button !== 0) return
      event.currentTarget.setPointerCapture(event.pointerId)
      pointer.current = { origin: vertical ? event.clientY : event.clientX, value: renderedValue(event.currentTarget) }
    }} onPointerMove={event => {
      if (!pointer.current) return
      const distance = (vertical ? event.clientY : event.clientX) - pointer.current.origin
      preview(clamp(pointer.current.value + (reverse ? -distance : distance)))
    }} onLostPointerCapture={() => { pointer.current = null; preview(null) }} onPointerUp={event => {
      if (!pointer.current) return
      const distance = (vertical ? event.clientY : event.clientX) - pointer.current.origin
      const initialValue = pointer.current.value
      pointer.current = null
      preview(null)
      if (distance) commit(clamp(initialValue + (reverse ? -distance : distance)))
    }} onDoubleClick={() => { if (!disabled) commit(reverse ? defaults.detailWidth : defaults.directoryWidth) }}
    onKeyDown={event => {
      const directions: Record<string, number> = vertical ? { ArrowUp: -16, ArrowDown: 16 } : { ArrowLeft: -16, ArrowRight: 16 }
      const step = directions[event.key]
      if (!disabled && step !== undefined) { event.preventDefault(); commit(clamp(renderedValue(event.currentTarget) + (reverse ? -step : step))) }
    }} />
}
