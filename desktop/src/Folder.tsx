import { errorCode } from './bridge/errors'
import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, ArrowUp, ChevronLeft, ChevronRight, File, FolderClosed, Link, RefreshCw, GitBranch, Eye, EyeOff, LockKeyhole } from 'lucide-react'
import { closeFolder, navigateFolder, pickFolder, pickPrimaryRepository, type Action, type FolderPage } from './bridge/folder'
import { navigateList } from './keyboard'
import { canWrite, type SharingView } from './bridge/sharing'
import { Sharing } from './Sharing'
import { Project } from './Project'
import { IgnoreRules } from './IgnoreRules'
import { Migration } from './Migration'
import './styles/folder.css'

const text = {
  zh: {
    changes: 'Git 状态', tracked: '已跟踪', clean: '未更改', added: '新增', modified: '已修改', untracked: '未跟踪', ignored: '已忽略', unknown: '未确定',
    detached: '分离的 HEAD', worktree: '关联工作树', readonly: 'Git 只读', unavailable: '无法读取 Git 状态',
    pending: '工作树待授权', authorize: '选择主仓库', show: '显示忽略项', hide: '隐藏忽略项',
    private: '首次保存默认使用本机私有存储', REPOSITORY_MISMATCH: '主仓库不匹配或无法读取，请重新选择',
    path: '当前目录', back: '返回工作台', up: '上一级', refresh: '刷新', previous: '上一页', next: '下一页', empty: '此文件夹为空',
    name: '名称', size: '大小', folder: '文件夹', file: '文件', link: '链接', other: '其他', type: '类型',
    draft: '请先保存或取消主题草稿',
    loading: '正在读取…', cancelled: '已取消选择', ACCESS_DENIED: '没有访问权限，请检查系统设置',
    VOLUME_OFFLINE: '文件夹已移动或设备已断开，请重新选择', LINK_BLOCKED: '为保护访问范围，无法打开链接',
    READ_FAILED: '无法读取文件夹，请重试', STALE_PAGE: '目录已变化，请重新打开',
  },
  en: {
    changes: 'Git status', tracked: 'Tracked', clean: 'Unchanged', added: 'Added', modified: 'Modified', untracked: 'Untracked', ignored: 'Ignored', unknown: 'Unknown',
    detached: 'Detached HEAD', worktree: 'Linked worktree', readonly: 'Git read only', unavailable: 'Git status unavailable',
    pending: 'Worktree needs access', authorize: 'Select main repository', show: 'Show ignored', hide: 'Hide ignored',
    private: 'First save defaults to private storage on this device', REPOSITORY_MISMATCH: 'Cannot verify this repository. Select the matching one.',
    path: 'Current folder', back: 'Back to workbench', up: 'Up', refresh: 'Refresh', previous: 'Previous', next: 'Next', empty: 'This folder is empty',
    name: 'Name', size: 'Size', folder: 'Folder', file: 'File', link: 'Link', other: 'Other', type: 'Type',
    draft: 'Save or cancel the topic draft first.',
    loading: 'Reading…', cancelled: 'Selection cancelled', ACCESS_DENIED: 'Access denied. Check system permissions.',
    VOLUME_OFFLINE: 'Folder moved or drive disconnected. Select it again.', LINK_BLOCKED: 'Links are blocked to keep access within this folder.',
    READ_FAILED: 'Cannot read this folder. Try again.', STALE_PAGE: 'The folder changed. Open it again.',
  },
}
type Language = keyof typeof text
type Notice = 'draft' | 'REPOSITORY_MISMATCH' | 'cancelled' | 'ACCESS_DENIED' | 'VOLUME_OFFLINE' | 'LINK_BLOCKED' | 'READ_FAILED' | 'STALE_PAGE'

export function folderId(page: FolderPage) {
  return page.tabId ?? 'folder'
}

export function useFolder(session: string | undefined, language: Language, onExpired: () => void,
  projectSaving: boolean, multi = false, dirty?: ReadonlySet<string>, initial?: FolderPage) {
  const [pages, setPages] = useState<FolderPage[]>(() => initial ? [initial] : [])
  const [selected, setSelected] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState<Notice | null>(null)
  const live = useRef(true)
  const pending = useRef(false)
  const page = pages.find(item => folderId(item) === selected) ?? pages.at(-1) ?? null
  useEffect(() => {
    live.current = true
    return () => { live.current = false }
  }, [])

  function replace(next: FolderPage, select = true) {
    const id = folderId(next)
    setPages(current => multi
      ? current.some(item => folderId(item) === id)
        ? current.map(item => folderId(item) === id ? next : item)
        : [...current, next]
      : [next])
    if (select) setSelected(id)
  }

  // 宿主已换页但导航意图已失效。只同步仍持有旧游标的页，不重开标签或抢焦点。
  function syncPage(next: FolderPage, previousCursor: string) {
    if (!live.current || !next.tabId) return
    setPages(current => current.map(item =>
      item.tabId === next.tabId && item.cursor === previousCursor ? next : item))
  }

  async function run(action: Action | 'pick' | 'authorize' | 'close', entry?: string, keepSelection = false) {
    if (!session || pending.current || projectSaving) return
    if (multi && page && dirty?.has(folderId(page)) && action !== 'pick') {
      setNotice('draft')
      return
    }
    pending.current = true
    setBusy(true)
    setNotice(null)
    try {
      if (action === 'close') {
        await closeFolder(session, multi ? page?.cursor : undefined)
        setPages(current => current.filter(item => item !== page))
      } else if (action === 'pick' || action === 'authorize') {
        const next = action === 'authorize' && page
          ? await pickPrimaryRepository(session, page.cursor)
          : await pickFolder(session)
        if (!next) setNotice('cancelled')
        else { replace(next, !keepSelection); return next }
      } else if (page) {
        replace(await navigateFolder(session, page.cursor, action, entry))
      }
    } catch (reason) {
      const code = errorCode(reason)
      if (code === 'STALE_SESSION') {
        if (live.current) onExpired()
        return
      }
      if (action !== 'pick' && (code === 'VOLUME_OFFLINE' || code === 'STALE_PAGE' || code === 'ACCESS_DENIED' || !multi && action === 'close')) {
        setPages(current => current.filter(item => item !== page))
        if (page) await closeFolder(session, multi ? page.cursor : undefined).catch(() => {})
      }
      setNotice(code === 'REPOSITORY_MISMATCH' || code === 'VOLUME_OFFLINE' || code === 'ACCESS_DENIED' || code === 'LINK_BLOCKED' ||
        code === 'STALE_PAGE' ? code : 'READ_FAILED')
    } finally {
      pending.current = false
      setBusy(false)
    }
  }
  const t = text[language]
  const status = busy ? <span role="status">{t.loading}</span> :
    notice && <span role={notice === 'cancelled' ? 'status' : 'alert'}>{t[notice]}</span>
  return { page, pages, select: setSelected, replace, syncPage, run, status, busy, t }
}

export function formatSize(bytes: number | null) {
  if (bytes === null || !Number.isFinite(bytes) || bytes < 0) return '—'
  const scale = Math.min(4, Math.floor(Math.log2(Math.max(1, bytes)) / 10))
  return Number((bytes / 1024 ** scale).toFixed(1)) + ' ' + ['B', 'KB', 'MB', 'GB', 'TB'][scale]
}

export function Folder({ page, replace, run, busy, status, t, projectSession, language, onExpired, savingProject, onProjectSaving, onFile, selectedName, onDirty, closeLabel, active = true, projectEpoch, capabilities = [], coordination, drafts, onManage, onCatalog, readOnly }: ReturnType<typeof useFolder> & {
  onCatalog?: () => void
  onManage?: (generation?: string) => void
  readOnly?: boolean
  projectSession?: string
  language: Language
  onExpired: () => void
  savingProject: boolean
  onProjectSaving: (saving: boolean) => void
  selectedName?: string
  onFile?: (file: FolderPage['entries'][number], pinned: boolean) => void
  onDirty?: (dirty: boolean, source: 'topic' | 'rules') => void
  closeLabel?: string
  active?: boolean
  projectEpoch?: number
  capabilities?: string[]
  drafts?: { topic?: boolean; rules?: boolean }
  coordination?: { session: string; refreshProject: () => void }
}) {
  const [access, setAccess] = useState<{ cursor: string; view: SharingView | null }>()
  const [stepCursor, setStepCursor] = useState<string>()
  const step = !!page && page.cursor === stepCursor
  const list = useRef<HTMLDivElement>(null)
  const opened = useRef(false)
  useEffect(() => {
    if (!active) { opened.current = false; return }
    if (!step && (!opened.current || document.activeElement === document.body)) list.current?.focus()
    if (page?.locatedName) {
      const match=Array.from(list.current?.querySelectorAll<HTMLButtonElement>('button.entry')??[])
        .find(item=>item.getAttribute('aria-label')===page.locatedName)
      match?.focus()
      match?.scrollIntoView?.({block:'nearest'})
    }
    opened.current = true
  }, [page?.cursor, active, step])
  if (!page) return null
  const path = page.breadcrumbs.join(' / ')
  const git = page.git
  const detailed = git && git.kind !== 'unavailable'
  const branch = git?.branch ?? t.detached
  const navigationBlocked = busy || savingProject
  const trigger: typeof run = async (action, entry) => {
    if (!navigationBlocked) return run(action, entry)
  }
  const sharing = capabilities.includes('sharing')
  const grant = access?.cursor === page.cursor ? access.view : null
  const ignore = capabilities.includes('ignore')
  const showIgnored = page.showIgnored ?? git?.showIgnored ?? false
  const root = page.breadcrumbs.length === 1
  async function refreshMigration(session: string, cursor: string) {
    const next = await navigateFolder(session, cursor, 'refresh')
    replace(next, false)
    coordination?.refreshProject()
    return next.cursor
  }
  return <section className="folder" aria-label={path} aria-busy={busy}>
    <div className="migration-context" hidden={step}>
    <div className="folder-bar">
      <button aria-disabled={navigationBlocked} onClick={() => trigger('close')}><ArrowLeft />{closeLabel ?? t.back}</button>
      <button aria-disabled={navigationBlocked} disabled={page.breadcrumbs.length === 1} onClick={() => trigger('up')} aria-label={t.up} title={t.up}><ArrowUp /></button>
      <input readOnly aria-label={t.path} value={path} title={path} onFocus={event => event.currentTarget.select()} />
      <button aria-disabled={navigationBlocked} onClick={() => trigger('refresh')} aria-label={t.refresh} title={t.refresh}><RefreshCw /></button>
    </div>
    {git && <div className="repository">
      <span title={projectSession ? undefined : t.private}><LockKeyhole aria-hidden />{t.readonly}</span>
      {detailed ? <>
        <span className="branch"><GitBranch aria-hidden />
          <bdi title={branch}>{branch}</bdi>
        </span>
        {git.kind === 'worktree' && <small>{t.worktree}</small>}
        <button aria-disabled={navigationBlocked} onClick={() => trigger(git.showIgnored ? 'hideIgnored' : 'showIgnored')}>
          {git.showIgnored ? <EyeOff /> : <Eye />}{git.showIgnored ? t.hide : t.show}
        </button>
      </> : git.canAuthorize ? <>
        <span>{t.pending}</span>
        <button aria-disabled={navigationBlocked} onClick={() => trigger('authorize')}>{t.authorize}</button>
      </> : <span>{t.unavailable}</span>}
    </div>}
    </div>
    {coordination && ((root && (onCatalog || onManage || ignore || capabilities.includes('migration'))) || (ignore && !detailed)) &&
      <div className="folder-extensions" data-migration={step}>
        <div className="migration-context" hidden={step}>
        {ignore && !detailed && <button aria-disabled={navigationBlocked} onClick={() => trigger(showIgnored ? 'hideIgnored' : 'showIgnored')}>
          {showIgnored ? <EyeOff /> : <Eye />}{showIgnored ? t.hide : t.show}
        </button>}
        {root && onCatalog && <button disabled={navigationBlocked || !!drafts?.topic || !!drafts?.rules}
          onClick={onCatalog}>{language === 'zh' ? '目录与属性' : 'Catalog & properties'}</button>}
        {root && onManage && <button disabled={navigationBlocked || !!drafts?.topic || !!drafts?.rules}
          onClick={() => onManage(grant?.generation ?? undefined)}>{language === 'zh' ? '项目管理' : 'Manage project'}</button>}
        {root && ignore && <IgnoreRules key={`rules:${page.cursor}`} session={coordination.session} cursor={page.cursor} language={language}
          busy={navigationBlocked || !!drafts?.topic} onBusy={onProjectSaving} onExpired={onExpired} onDirty={value => onDirty?.(value, 'rules')} onChanged={next => replace(next, false)} />}
        </div>
        {root && capabilities.includes('migration') && <Migration key={`migration:${coordination.session}:${folderId(page)}`}
          active={active} onStep={open => setStepCursor(open ? page.cursor : undefined)}
          session={coordination.session} cursor={page.cursor} language={language}
          busy={navigationBlocked || !!(drafts?.rules || drafts?.topic)} onBusy={onProjectSaving} onExpired={onExpired}
          onChanged={() => refreshMigration(coordination.session, page.cursor)} />}
      </div>}
    <div className="migration-context" hidden={step}>
    {projectSession && root && sharing && <Sharing key={`access:${page.cursor}`} session={projectSession} cursor={page.cursor}
      language={language} readOnly={readOnly} disabled={navigationBlocked} epoch={projectEpoch}
      onChange={view => setAccess({ cursor: page.cursor, view })} />}
    {projectSession && root && <Project key={onDirty ? folderId(page) : `project:${page.cursor}`}
      session={projectSession} cursor={page.cursor} language={language} generation={grant?.generation ?? undefined} browsing={busy || !!drafts?.rules || (sharing && !canWrite(grant))} onExpired={onExpired}
      saving={savingProject} onSavingChange={onProjectSaving} onDirty={value => onDirty?.(value, 'topic')} epoch={projectEpoch} />}
    <div data-git={!!detailed} onKeyDown={e => navigateList(e, '.entry')} ref={list} className="folder-list" tabIndex={0} key={page.cursor}>
      <div className="row headings"><span>{t.name}</span>{detailed && <span>{t.changes}</span>}<span>{t.type}</span><span>{t.size}</span></div>
      {page.entries.map(item => {
        const Icon = item.kind === 'folder' ? FolderClosed : item.kind === 'link' ? Link : File
        const dot = item.name.lastIndexOf('.')
        const suffix = item.kind === 'file' && dot > 0 && item.name.length - dot <= 16 ? item.name.slice(dot) : ''
        const cells = <><span><Icon /><bdi title={item.name}><span>{suffix ? item.name.slice(0, dot) : item.name}</span>{suffix}</bdi></span>
          {detailed && <span data-status={item.gitStatus}>{item.kind === 'folder' && item.gitStatus === 'clean' ? t.tracked : t[item.gitStatus ?? 'unknown']}</span>}
          <span>{t[item.kind]}</span><span>{formatSize(item.size)}</span></>
        return item.kind === 'folder' || item.kind === 'link'
          ? <button key={item.id} className="row entry" tabIndex={-1} aria-disabled={navigationBlocked} onClick={() => trigger('enter', item.id)}>{cells}</button>
          : item.kind === 'file' && onFile
            ? <button key={item.id} className="row entry" tabIndex={-1} aria-disabled={navigationBlocked}
              aria-label={item.name} aria-pressed={selectedName === item.name} onClick={() => { if (!navigationBlocked) onFile(item, false) }}
              onDoubleClick={() => { if (!navigationBlocked) onFile(item, true) }}>{cells}</button>
            : <div key={item.id} className="row entry" tabIndex={-1}>{cells}</div>
      })}
      {!page.entries.length && <p role="status">{t.empty}</p>}
    </div>
    <div className="folder-bar pages">
      <div>{status}</div>
      <button aria-disabled={navigationBlocked} disabled={page.page <= 1} onClick={() => trigger('previous')}><ChevronLeft />{t.previous}</button>
      <span aria-live="polite">{page.page}</span>
      <button aria-disabled={navigationBlocked} disabled={!page.hasNext} onClick={() => trigger('next')}>{t.next}<ChevronRight /></button>
    </div>
    </div>
  </section>
}
