import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, FolderClosed, FolderOpen, Save } from 'lucide-react'
import { errorCode } from './bridge/errors'
import type { FolderPage } from './bridge/folder'
import { openSpaceFile, reconnectSpaceRoot, saveSpaceFile, type SpaceView } from './bridge/spaceFile'
import './styles/space-file.css'

const copy = {
  zh: {
    title: '工作区文件', back: '返回', open: '打开 .fwspace', save: '另存为新文件',
    discardBack: '放弃修改并返回', discardOpen: '放弃修改并打开 .fwspace',
    roots: '目录', folder: '文件夹', empty: '打开文件夹后可保存工作区文件。', noLink: '无关联',
    link: (name: string) => `${name}的关联目录`,
    linkedOffline: (name: string) => `${name}（离线）`,
    offline: '离线', reconnect: '重新连接', reconnectRoot: (name: string) => `重新连接 ${name}`,
    offlineBlock: '请重新连接所有离线目录后再另存。', readOnly: '完全只读，无法另存。',
    conflict: '同名文件已存在。请换一个文件名。', denied: '无法访问所选文件或目录，请重新选择。',
    failed: '无法完成此操作，请重试。', invalid: '工作区文件或目录配置无效。',
    changed: '工作区文件或目录已变化，请重新打开。', badName: '请选择有效的 .fwspace 文件。',
    cancelled: '已取消选择', done: '已保存工作区文件', opened: '已打开工作区文件',
    connected: '已重新连接目录', busy: '等待文件选择…',
  },
  en: {
    title: 'Workspace file', back: 'Back', open: 'Open .fwspace', save: 'Save as new file',
    discardBack: 'Discard changes and go back', discardOpen: 'Discard changes and open .fwspace',
    roots: 'Folders', folder: 'Folder', empty: 'Open a folder to save a workspace file.', noLink: 'No link',
    link: (name: string) => `Linked folder for ${name}`,
    linkedOffline: (name: string) => `${name} (offline)`,
    offline: 'Offline', reconnect: 'Reconnect', reconnectRoot: (name: string) => `Reconnect ${name}`,
    offlineBlock: 'Reconnect all offline folders before saving a copy.', readOnly: 'Read-only mode prevents saving a copy.',
    conflict: 'A file with this name already exists. Choose another name.', denied: 'Access to the selected file or folder was lost. Select it again.',
    failed: 'Could not complete this action. Try again.', invalid: 'The workspace file or folder configuration is invalid.',
    changed: 'The workspace file or folders changed. Open the workspace file again.', badName: 'Select a valid .fwspace file.',
    cancelled: 'Selection cancelled', done: 'Workspace file saved', opened: 'Workspace file opened',
    connected: 'Folder reconnected', busy: 'Waiting for file selection…',
  },
}

type Props = {
  session: string
  pages: FolderPage[]
  language: keyof typeof copy
  document: SpaceView | null
  onChange: (next: SpaceView) => void
  onClose: () => void
  onExpired: () => void
  onBusy: (busy: boolean) => void
  onDirty?: (dirty: boolean) => void
  readOnly: boolean
}

const pageKey = (page: FolderPage) => page.tabId ?? page.cursor

function failure(reason: unknown) {
  switch (errorCode(reason)) {
    case 'TARGET_EXISTS': return 'conflict'
    case 'ACCESS_DENIED': case 'LINK_BLOCKED': return 'denied'
    case 'INVALID_LAYOUT': return 'invalid'
    case 'INVALID_NAME': return 'badName'
    case 'STALE_REVISION': case 'STALE_PAGE': return 'changed'
    default: return 'failed'
  }
}

export function SpaceFile({ session, pages, language, document, onChange, onClose, onExpired, onBusy, onDirty, readOnly }: Props) {
  const t = copy[language]
  const heading = useRef<HTMLHeadingElement>(null)
  const pending = useRef(false)
  const lifetime = useRef<object | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<ReturnType<typeof failure>>()
  const [notice, setNotice] = useState<'cancelled' | 'done' | 'opened' | 'connected'>()
  const [edits, setEdits] = useState<Map<string, string>>(new Map())

  useEffect(() => { heading.current?.focus() }, [])
  useEffect(() => {
    lifetime.current = {}
    return () => { lifetime.current = null }
  }, [session])

  const openPages = new Map(pages.map(page => [pageKey(page), page]))
  const roots = document?.roots ?? []
  const attached = new Map(roots.flatMap(root => root.page && openPages.has(pageKey(root.page))
    ? [[pageKey(root.page), root] as const]
    : []))
  const offline = roots.filter(root => !root.page || !openPages.has(pageKey(root.page)))
  const cannotSave = readOnly || offline.length > 0

  function savedLink(key: string) {
    const linkedId = attached.get(key)?.linkedTo
    const linked = roots.find(root => root.id === linkedId)
    return linked?.page ? pageKey(linked.page) : ''
  }

  function updateLinks(next: Map<string, string>) {
    setEdits(next)
    onDirty?.(next.size > 0)
  }

  function changeLink(key: string, selected: string) {
    const next = new Map(edits)
    if (selected === savedLink(key)) next.delete(key)
    else next.set(key, selected)
    updateLinks(next)
  }

  const linkFor = (key: string) => edits.get(key) ?? savedLink(key)

  async function execute(action: () => Promise<SpaceView | null>, success: 'done' | 'opened' | 'connected') {
    if (pending.current) return
    const active = lifetime.current
    pending.current = true
    setBusy(true)
    onBusy(true)
    setError(undefined)
    setNotice(undefined)
    try {
      const next = await action()
      if (lifetime.current !== active) return
      if (next === null) {
        setNotice('cancelled')
      } else {
        if (success !== 'connected') updateLinks(new Map())
        onChange(next)
        setNotice(success)
      }
    } catch (reason) {
      if (lifetime.current !== active) return
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setError(failure(reason))
    } finally {
      pending.current = false
      if (lifetime.current !== null) setBusy(false)
      onBusy(false)
    }
  }

  function save() {
    if (cannotSave || !pages.length) return
    const inputs = pages.map((page, index) => {
      const selected = pages.findIndex(target => pageKey(target) === linkFor(pageKey(page)))
      return { cursor: page.cursor, linkedTo: selected < 0 || selected === index ? null : selected }
    })
    void execute(() => saveSpaceFile(session, inputs), 'done')
  }

  function name(page: FolderPage) {
    return attached.get(pageKey(page))?.label ?? page.breadcrumbs[0] ?? t.folder
  }

  return <section className="space-file" aria-labelledby="space-file-title">
    <div className="space-file-header">
      <button type="button" onClick={() => { updateLinks(new Map()); onClose() }} disabled={busy}>
        <ArrowLeft aria-hidden="true" />{edits.size ? t.discardBack : t.back}
      </button>
      <h1 ref={heading} tabIndex={-1} id="space-file-title">{t.title}</h1>
      <div className="space-file-actions">
        <button type="button" disabled={busy} onClick={() => void execute(() => openSpaceFile(session), 'opened')}>
          <FolderOpen aria-hidden="true" />{edits.size ? t.discardOpen : t.open}
        </button>
        <button type="button" className="primary" disabled={busy || cannotSave || !pages.length} onClick={save}>
          <Save aria-hidden="true" />{t.save}
        </button>
      </div>
    </div>
    <div className="space-file-body">
      <h2>{t.roots}</h2>
      {busy && <p role="status">{t.busy}</p>}
      {notice && <p role="status">{t[notice]}</p>}
      {error && <p role="alert">{t[error]}</p>}
      {readOnly && <p>{t.readOnly}</p>}
      {offline.length > 0 && <p>{t.offlineBlock}</p>}
      {!pages.length && !offline.length && <p>{t.empty}</p>}
      <ul className="space-file-roots">
        {pages.map(page => {
          const key = pageKey(page)
          const linked = linkFor(key)
          const offlineLink = edits.has(key) ? undefined : offline.find(root => root.id === attached.get(key)?.linkedTo)
          return <li key={key}>
            <span className="space-file-root"><FolderClosed aria-hidden="true" />{name(page)}</span>
            <select aria-label={t.link(name(page))} value={openPages.has(linked) ? linked : ''}
              disabled={busy || cannotSave || pages.length < 2}
              onChange={event => changeLink(key, event.target.value)}>
              <option value="">{offlineLink ? t.linkedOffline(offlineLink.label) : t.noLink}</option>
              {pages.filter(target => pageKey(target) !== key).map(target =>
                <option key={pageKey(target)} value={pageKey(target)}>{name(target)}</option>)}
            </select>
          </li>
        })}
        {offline.map(root => <li key={root.id}>
          <span className="space-file-root">
            <FolderClosed aria-hidden="true" />{root.label}<small>{t.offline}</small>
          </span>
          <button type="button" disabled={busy} aria-label={t.reconnectRoot(root.label)}
            onClick={() => document && void execute(() => reconnectSpaceRoot(session, document.id, root.id), 'connected')}>
            {t.reconnect}
          </button>
        </li>)}
      </ul>
    </div>
  </section>
}
