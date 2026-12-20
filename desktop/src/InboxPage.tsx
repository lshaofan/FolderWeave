import { useEffect, useRef, useState, type RefObject } from 'react'
import { ArrowLeft, Inbox, Plus, RefreshCw } from 'lucide-react'
import { errorCode } from './bridge/errors'
import type { FolderPage } from './bridge/folder'
import { applyInbox, readInbox, type InboxEdit, type InboxState, type InboxView } from './bridge/inbox'
import { captureTransfer, validContent, type Payload } from './graph/transfer'
import { copy, type Language, type Words } from './inbox/copy'
import { SourceCapture } from './inbox/SourceCapture'
import { ReferenceTarget, type InboxDestination } from './inbox/ReferenceTarget'
import { categoryFor } from './inbox/category'
import { navigateList } from './keyboard'
import { EntryLabel } from './overview/EntryLabel'
import './styles/inbox.css'

export type InboxProps = {
  destination?: InboxDestination
  session: string; pages: FolderPage[]; active?: FolderPage; language: Language; readOnly: boolean
  onExpired: () => void; onDirty: (value: boolean) => void; onBusy: (value: boolean) => void; onClose: () => void
  onPick: () => Promise<FolderPage | undefined>
}

const states = { pending: 'emptyPending', classified: 'emptyClassified', ignored: 'emptyIgnored' } as const
const textFormats = ['text', 'rich', 'code', 'link'] as const
const authorityKinds = new Set(['rules', 'project', 'metadata', 'sharing'])
const editor = 'input, textarea, select, [contenteditable]:not([contenteditable=false])'

export function InboxPage(props: InboxProps) {
  return <InboxWorkspace key={props.session} {...props}/>
}

function InboxWorkspace({ destination, session, language, readOnly, onExpired, onDirty, onBusy, onClose, active, pages, onPick }: InboxProps) {
  const t = copy[language]
  const [view, setView] = useState<InboxView>()
  const [verification, setVerification] = useState(0)
  const [state, setState] = useState<InboxState>('pending')
  const [queue, setQueue] = useState<Payload[]>([])
  const [checked, setChecked] = useState<string[]>([])
  const [action, setAction] = useState<'classify' | 'watch' | 'reference'>()
  const [watchRoot, setWatchRoot] = useState('')
  const [category, setCategory] = useState('')
  const [problem, setProblem] = useState<'readFailed' | 'writeFailed' | 'changed'>()
  const [loading, setLoading] = useState(true)
  const [busy, setBusy] = useState(false)
  const page = useRef<HTMLElement>(null)
  const trigger = useRef<HTMLElement>(null)
  const composing = useRef(false)
  const live = useRef(false)
  const suspended = useRef(false)
  const running = useRef(false)
  const queuedRead = useRef(false)
  const reading = useRef(0)
  const accessEpoch = useRef(0)
  const callbacks = useRef({ onExpired, onDirty, onBusy })
  callbacks.current = { onExpired, onDirty, onBusy }
  const item = queue[0]
  const writable = !readOnly && !!view?.canEdit

  async function reload(showLoading = true) {
    if (suspended.current) return
    if (running.current) { queuedRead.current = true; return }
    const serial = ++reading.current
    if (showLoading) setLoading(true)
    try {
      const next = await readInbox(session)
      if (!live.current || reading.current !== serial) return
      setView(next)
      setProblem(current => current === 'readFailed' ? undefined : current)
    } catch (error) {
      if (!live.current || reading.current !== serial) return
      if (errorCode(error) === 'STALE_SESSION') callbacks.current.onExpired()
      else { setView(undefined); setProblem('readFailed') }
    } finally {
      if (live.current && reading.current === serial) setLoading(false)
    }
  }

  function invalidate() {
    setVerification(++accessEpoch.current)
    reading.current++
    setView(undefined)
    setLoading(true)
    void reload()
  }

  useEffect(() => {
    live.current = true
    let focused = true
    suspended.current = document.visibilityState === 'hidden'
    if (!suspended.current) {
      page.current?.focus()
      void reload()
    }
    const change = () => { void reload(false) }
    const authority = (event: Event) => {
      if (authorityKinds.has((event as CustomEvent<{ kind?: string }>).detail?.kind ?? '')) invalidate()
    }
    const suspend = () => {
      if (suspended.current) return
      suspended.current = true
      invalidate()
    }
    const resume = () => {
      if (document.visibilityState === 'hidden') return
      suspended.current = false
      invalidate()
    }
    const focus = () => { focused = true; resume() }
    const blur = () => { focused = false; suspend() }
    const visibility = () => {
      if (document.visibilityState === 'hidden') suspend()
      else if (focused && suspended.current) resume()
    }
    window.addEventListener('folderweave-inbox', change)
    window.addEventListener('folderweave-change', authority)
    window.addEventListener('focus', focus)
    window.addEventListener('blur', blur)
    document.addEventListener('visibilitychange', visibility)
    return () => {
      live.current = false
      reading.current++
      window.removeEventListener('folderweave-inbox', change)
      window.removeEventListener('folderweave-change', authority)
      window.removeEventListener('focus', focus)
      window.removeEventListener('blur', blur)
      document.removeEventListener('visibilitychange', visibility)
      callbacks.current.onDirty(false)
      callbacks.current.onBusy(false)
    }
  }, [session])

  function updateQueue(next: Payload[]) {
    setQueue(next)
    callbacks.current.onDirty(next.length > 0)
    if (!next.length) requestAnimationFrame(() => (trigger.current ?? page.current)?.focus())
  }

  function nextCapture() {
    setState('pending')
    setChecked([])
    updateQueue(queue.slice(1))
  }

  function updateAction(next?: typeof action) {
    composing.current = false
    setAction(next)
    callbacks.current.onDirty(!!next && next !== 'watch')
    if (!next) requestAnimationFrame(() => page.current?.focus())
  }

  async function submit(edit: InboxEdit, done: () => void) {
    if (!view || loading || !writable || running.current || suspended.current || verification !== accessEpoch.current) return false
    running.current = true
    reading.current++
    callbacks.current.onBusy(true)
    setBusy(true)
    setProblem(undefined)
    try {
      const next = await applyInbox(session, view.revision, edit)
      if (!live.current) return false
      // 成功回执结束操作。权限变化前生成的视图需重新读取。
      if (verification === accessEpoch.current) setView(next)
      done()
      return true
    } catch (error) {
      if (!live.current) return false
      switch (errorCode(error)) {
        case 'STALE_SESSION': callbacks.current.onExpired(); break
        case 'STALE_PAGE': case 'READ_ONLY': setProblem('changed'); invalidate(); break
        case 'STALE_REVISION': setProblem('changed'); queuedRead.current = true; break
        default: setProblem('writeFailed')
      }
      return false
    } finally {
      running.current = false
      if (live.current) {
        setBusy(false)
        callbacks.current.onBusy(false)
        if (queuedRead.current) { queuedRead.current = false; void reload(false) }
      }
    }
  }

  const available = view?.items.filter(entry => entry.state === state) ?? []
  const selected = new Set(checked)
  const chosen = available.filter(entry => selected.has(entry.id))
  const ids = chosen.map(entry => entry.id)
  const selectedIds = new Set(ids)
  const disabled = !writable || loading || busy
  const missing = !!view && !!action && ids.length !== checked.length
  const text = category.trim()
  const categoryValid = !!text && [...text].length <= 80 && !/[\p{Cc}\p{Cs}]/u.test(text)
  const editing = !!item || !!action
  const watchers = pages.filter(root => root.tabId && view?.watching.includes(root.tabId))
  const watchOptions = view ? pages.filter(root => root.tabId && !view.watching.includes(root.tabId)) : []
  return <section className="inbox-page" aria-label={t.title} tabIndex={-1} ref={page}
    onPaste={event => {
      if (editing || !writable || loading || busy || (event.target as Element).closest(editor)) return
      event.preventDefault()
      updateQueue(captureTransfer(event.clipboardData, true))
    }}
    onDragOver={event => {
      event.preventDefault()
      event.dataTransfer.dropEffect = !editing && writable && !loading && !busy ? 'copy' : 'none'
    }}
    onDrop={event => {
      event.preventDefault()
      if (!editing && writable && !loading && !busy && !(event.target as Element).closest(editor)) {
        updateQueue(captureTransfer(event.dataTransfer, false))
      }
    }}>
    <header className="inbox-header">
      <button onClick={onClose} aria-label={t.back} title={t.back} disabled={busy || editing}><ArrowLeft/></button>
      <h1>{t.title}</h1>
      {!editing && writable && <button className="inbox-watch-trigger" disabled={disabled} onClick={() => {
        setWatchRoot(''); updateAction('watch')
      }}>{t.watch}{watchers.length > 0 && <small>{watchers.length}</small>}</button>}
      {!editing && writable && <CaptureMenu words={t} disabled={disabled} focusRef={trigger} onChoose={item => updateQueue([item])}/>}
    </header>
    {problem && <div className="inbox-feedback" role="alert">{t[problem]}
      {problem === 'readFailed' && <button disabled={loading || busy} onClick={() => void reload()}><RefreshCw/>{t.reload}</button>}
    </div>}
    {view && !writable && <div className="inbox-feedback" role="status">{t.readOnly}</div>}
    {loading && <div className="inbox-feedback" role="status">{t.loading}</div>}
    {action === 'watch' ? <div className="inbox-body">
      <section className="inbox-form" aria-label={t.watch} onKeyDown={event => {
        if (event.key === 'Escape' && !event.nativeEvent.isComposing && !busy) { event.stopPropagation(); updateAction() }
      }}>
        <h2>{t.watch}</h2>
        <p className="inbox-note">{t.watchNote}</p>
        {watchers.length ? <ul className="inbox-watch-list">{watchers.map(root => <li key={root.tabId}>
          <div><bdi>{root.breadcrumbs[0]}</bdi><small>{t.watchActive}</small></div>
          <button disabled={disabled} onClick={() => { if (root.tabId) void submit({ op: 'watch', tabId: root.tabId, enabled: false }, () => {}) }}>
            {t.watchDisable}
          </button>
        </li>)}</ul> : view && <p role="status">{t.watchOff}</p>}
        {watchOptions.length ? <label>{t.watchRoot}<select value={watchRoot} autoFocus disabled={disabled}
          onChange={event => setWatchRoot(event.target.value)}>
          <option value="">{t.choose}</option>
          {watchOptions.map(root => <option key={root.tabId} value={root.tabId}>{pages.indexOf(root) + 1}. {root.breadcrumbs[0]}</option>)}
        </select></label> : !pages.length && <p>{t.noRoots}</p>}
        <div className="inbox-buttons">
          {!!watchOptions.length && <button className="primary" disabled={disabled || !watchOptions.some(root => root.tabId === watchRoot)}
            onClick={() => void submit({ op: 'watch', tabId: watchRoot, enabled: true }, () => setWatchRoot(''))}>{t.watchEnable}</button>}
          <button autoFocus={!watchOptions.length} disabled={busy} onClick={() => updateAction()}>{t.done}</button>
        </div>
      </section>
    </div> : action === 'reference' ? <div className="inbox-body">
      <section className="inbox-form" aria-label={t.reference} onKeyDown={event => {
        if (event.key === 'Escape' && !event.nativeEvent.isComposing && !busy) { event.stopPropagation(); updateAction() }
      }}>
        <h2>{t.reference} · {t.selected(checked.length)}</h2>
        {missing && <p role="alert">{t.changed}</p>}
        <details><summary>{t.review}</summary><ul>{chosen.map(entry => <li key={entry.id}><bdi>{entry.label || t.sourceUnavailable}</bdi></li>)}</ul></details>
        <ReferenceTarget {...{ destination, session, pages, ids, t, onExpired, verification }} verified={!!view}
          locked={disabled || missing || chosen.some(entry => !entry.label)}
          onSave={edit => submit(edit, () => { setChecked([]); updateAction() })}/>
        <button disabled={busy} onClick={() => updateAction()}>{t.cancel}</button>
      </section>
    </div> : action === 'classify' ? <div className="inbox-body">
      <form className="inbox-form" aria-label={t.classify} onSubmit={event => {
        event.preventDefault()
        if (!composing.current && !missing && ids.length && categoryValid) void submit({ op: 'classify', ids, category: text }, () => {
          setChecked([]); updateAction()
        })
      }} onKeyDown={event => {
        if (event.key === 'Escape' && !event.nativeEvent.isComposing && !composing.current && !busy) {
          event.stopPropagation(); updateAction()
        }
      }}>
        <h2>{t.classify} · {t.selected(checked.length)}</h2>
        {missing && <p role="alert">{t.changed}</p>}
        <details><summary>{t.review}</summary><ul>{chosen.map(entry => <li key={entry.id}><bdi>{entry.label || t.sourceUnavailable}</bdi></li>)}</ul></details>
        <label>{t.category}<input autoFocus value={category} disabled={disabled}
          onCompositionStart={() => { composing.current = true }} onCompositionEnd={() => { composing.current = false }}
          onChange={event => setCategory(event.target.value)}/></label>
        {category && !categoryValid && <p role="alert">{t.categoryHint}</p>}
        <div className="inbox-buttons">
          <button type="submit" className="primary" disabled={disabled || missing || !ids.length || !categoryValid}>{t.classifySave}</button>
          <button type="button" disabled={busy} onClick={() => { composing.current = false; updateAction() }}>{t.cancel}</button>
        </div>
      </form>
    </div> : item ? <div className="inbox-body">
      <section className="inbox-form" aria-label={t.capture} onKeyDown={event => {
        if (event.key === 'Escape' && !event.nativeEvent.isComposing && !busy) {
          event.stopPropagation(); updateQueue([])
        }
      }}>
        <h2>{t.capture}</h2>
        {item.type === 'text' ? <>
          <label>{t.format}<select value={item.format} disabled={busy || !writable} onChange={event => {
            setQueue([{ ...item, format: event.target.value as typeof item.format }, ...queue.slice(1)])
          }}>{textFormats.map(format => <option key={format} value={format}>{t[format]}</option>)}</select></label>
          <label>{t.body}<textarea autoFocus value={item.content} rows={6} spellCheck={false} disabled={busy || !writable}
            onChange={event => setQueue([{ ...item, content: event.target.value }, ...queue.slice(1)])}/></label>
          {item.content && !validContent(item.format, item.content) && <p role="alert">{t.invalid}</p>}
          <button className="primary" disabled={!writable || busy || loading || !validContent(item.format, item.content)}
            onClick={() => void submit({ op: 'capture', format: item.format, content: item.content }, nextCapture)}>{t.add}</button>
        </> : item.type === 'entry' ? <SourceCapture key={queue.length} {...{ item, session, pages, active, onPick, onExpired, t, verification }}
          verified={!!view} locked={busy || loading || !writable} onSave={edit => void submit(edit, nextCapture)}/>
        : <p role="alert">{item.type === 'invalid' ? t[item.reason] : t.unsupported}</p>}
        {queue.length > 1 && <button disabled={busy} onClick={() => updateQueue(queue.slice(1))}>{t.skip}</button>}
        <button disabled={busy} onClick={() => updateQueue([])}>{t.cancel}</button>
      </section>
    </div> : view && <>
      <nav className="inbox-groups" aria-label={t.title}>
        {(Object.keys(states) as InboxState[]).map(group => <button key={group} aria-pressed={state === group}
          disabled={busy} onClick={() => { setState(group); setChecked([]) }}>{t[group]} <small>{view.items.filter(entry => entry.state === group).length}</small></button>)}
      </nav>
      {!!available.length && writable && <div className="inbox-tools">
        <label className="inbox-check"><input type="checkbox" checked={ids.length === Math.min(available.length, 100)} disabled={disabled}
          onChange={event => setChecked(event.target.checked ? available.slice(0, 100).map(entry => entry.id) : [])}/>{available.length > 100 ? t.selectFirst : t.selectAll}</label>
        {!!ids.length && <span role="status">{t.selected(ids.length)}</span>}
        {state === 'pending' && <button disabled={disabled || !ids.length} onClick={() => {
          setCategory(categoryFor(chosen, t)); updateAction('classify')
        }}>{t.classify}</button>}
        {state === 'pending' && <button disabled={disabled || !ids.length || chosen.some(entry => !entry.label)}
          onClick={() => updateAction('reference')}>{t.reference}</button>}
        {state === 'pending' && <button disabled={disabled || !ids.length}
          onClick={() => void submit({ op: 'ignore', ids }, () => setChecked([]))}>{t.ignore}</button>}
        {state !== 'pending' && <button disabled={disabled || !ids.length}
          onClick={() => void submit({ op: 'restore', ids }, () => setChecked([]))}>{t.restore}</button>}
      </div>}
      <div className="inbox-body">
        {available.length ? <ul className="inbox-items" onKeyDown={event => navigateList(event, 'input:not(:disabled)')}>{available.map(entry => <li key={entry.id}>
          {writable && <input type="checkbox" aria-label={entry.label || t.sourceUnavailable} checked={selectedIds.has(entry.id)}
            disabled={disabled || (ids.length === 100 && !selectedIds.has(entry.id))} onChange={event => setChecked(event.target.checked
              ? [...ids, entry.id] : ids.filter(id => id !== entry.id))}/>}
          <div><EntryLabel name={entry.label || t.sourceUnavailable} file={entry.format === 'file' || entry.format === 'link'}/>
            <small>{t[entry.format]}{entry.category && <> · <bdi>{entry.category}</bdi></>}</small></div>
        </li>)}</ul> : <div className="inbox-empty">
          <Inbox/><strong>{t[states[state]]}</strong>{state === 'pending' && writable && <span>{t.hint}</span>}
        </div>}
      </div>
    </>}
  </section>
}

function CaptureMenu({ words: t, disabled, focusRef, onChoose }:
  { words: Words; disabled: boolean; focusRef: RefObject<HTMLElement | null>; onChoose: (item: Payload) => void }) {
  const menu = useRef<HTMLDetailsElement>(null)
  function close() { if (menu.current) menu.current.open = false }
  return <details className="inbox-menu" ref={menu} onBlur={event => {
    if (!event.currentTarget.contains(event.relatedTarget)) close()
  }} onKeyDown={event => {
    if (!menu.current || disabled || event.nativeEvent.isComposing) return
    if (!menu.current.open && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) menu.current.open = true
    if (!menu.current.open) return
    if (event.key === 'Escape' && !event.nativeEvent.isComposing) {
      event.stopPropagation(); close(); focusRef.current?.focus()
    } else navigateList(event)
  }}>
    <summary ref={focusRef} aria-disabled={disabled} onClick={event => { if (disabled) event.preventDefault() }}><Plus/>{t.newItem}</summary>
    <div className="inbox-menu-items">
      <button disabled={disabled} onClick={() => { close(); onChoose({ type: 'text', format: 'text', content: '' }) }}>{t.text}</button>
      {(['file', 'folder'] as const).map(kind => <button key={kind} disabled={disabled} onClick={() => {
        close(); onChoose({ type: 'entry', kind, name: '', attach: false })
      }}>{t[kind]}</button>)}
    </div>
  </details>
}
