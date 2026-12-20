import { useId, useLayoutEffect, useRef, useState, type CSSProperties } from 'react'
import { ArrowLeft, Crosshair, File, FolderClosed, Inbox, ListTree, Pin, PinOff, X } from 'lucide-react'
import type { FolderPage } from '../bridge/folder'
import type { GraphHit } from '../bridge/graphSearch'
import { formatSize } from '../Folder'
import { PanelResize, usePanelWidth } from '../graph/panel/PanelResize'
import { overviewCopy, type Language } from './copy'
import { dateOf, extension, type DirectoryEntry } from './directory'
import { EntryLinks } from './inspector/EntryLinks'
import { EntryPreview } from './inspector/EntryPreview'
import { EntryTags } from './inspector/EntryTags'
import { inspectorCopy } from './inspector/copy'
import '../styles/directory-inspector.css'

type Props = {
  session: string
  page: FolderPage
  entry: DirectoryEntry
  revision: string
  language: Language
  metadata: boolean
  links: boolean
  locked: boolean
  pinned: boolean
  onPin: (value: boolean) => void
  onClose: () => void
  onLocate: () => void
  onTree: () => void
  onCollect?: () => void
  onJump?: (hit: GraphHit) => void
  onExpired: () => void
}

type Section = 'properties' | 'attachments' | 'tags' | 'backlinks' | 'preview'

export function DirectoryInspector({
  session, page, entry, revision, language, metadata, links, locked, pinned, onPin, onClose, onLocate, onTree, onCollect, onJump, onExpired,
}: Props) {
  const t = overviewCopy[language]
  const p = inspectorCopy[language]
  const resize = usePanelWidth(page.layoutKey && `directory:${page.layoutKey}`)
  const layout = useRef<HTMLDivElement>(null)
  const back = useRef<HTMLButtonElement>(null)
  const close = useRef<HTMLButtonElement>(null)
  const lastFocused = useRef<HTMLElement>(null)
  const available = !locked && entry.state === 'present'
  const [section, setSection] = useState<Section>('properties')
  const sections: Section[] = ['properties']
  const linkTab = available && links ? page.tabId : undefined
  if (linkTab) sections.push('attachments')
  if (available && metadata) sections.push('tags')
  if (linkTab) sections.push('backlinks')
  if (available && entry.kind === 'file' && entry.size !== null && entry.size <= 512 * 1024 &&
    /\.(?:png|jpe?g)$/i.test(entry.name)) sections.push('preview')
  const active = sections.includes(section) ? section : 'properties'
  const tabId = useId()
  const tabs = useRef<HTMLDivElement>(null)
  const recordKey = JSON.stringify([session, page.cursor, entry.id, revision])
  const Icon = entry.kind === 'folder' ? FolderClosed : File

  useLayoutEffect(() => {
    const container = layout.current?.parentElement
    if (!container) return
    const body = container.querySelector(':scope > .ov-body')
    function syncFocus() {
      const active = document.activeElement
      if (back.current?.offsetWidth) {
        if (active === document.body || body?.contains(active)) back.current.focus()
      } else if (back.current && (active === back.current ||
        (active === document.body && lastFocused.current === back.current))) {
        close.current?.focus()
      }
    }
    syncFocus()
    if (typeof ResizeObserver !== 'function') return
    const observer = new ResizeObserver(syncFocus)
    observer.observe(container)
    return () => observer.disconnect()
  }, [])

  return <div ref={layout} className="ov-inspector-layout"
    onFocusCapture={event => { lastFocused.current = event.target }}
    style={{ '--ov-inspector-width': `${resize.width}px` } as CSSProperties}
    onKeyDown={event => {
      if (event.key !== 'Escape' || event.defaultPrevented || event.nativeEvent.isComposing) return
      event.preventDefault()
      event.stopPropagation()
      onClose()
    }}>
    <PanelResize label={p.resize} {...resize}/>
    <aside className="ov-inspector" aria-label={p.details}>
      <div className="ov-inspector-heading">
        <button className="ov-inspector-back" ref={back} type="button" aria-label={p.back} title={p.back} onClick={onClose}>
          <ArrowLeft aria-hidden="true"/>
        </button>
        <Icon aria-hidden="true" className="ov-inspector-icon"/>
        <h3><bdi title={locked ? undefined : entry.name}>{locked ? p.details : entry.name}</bdi></h3>
        <button type="button" aria-label={p.pin} title={pinned ? p.unpin : p.pin} aria-pressed={pinned}
          disabled={!available && !pinned} onClick={() => onPin(!pinned)}>
          {pinned ? <PinOff aria-hidden="true"/> : <Pin aria-hidden="true"/>}
        </button>
        <button ref={close} type="button" aria-label={p.close} title={p.close} onClick={onClose}><X aria-hidden="true"/></button>
      </div>
      {!locked && <div className="ov-inspector-tabs" ref={tabs} role="tablist" aria-label={p.sections} onKeyDown={event => {
        const index = sections.indexOf(active)
        const length = sections.length
        const next = event.key === 'ArrowLeft' ? (index + length - 1) % length
          : event.key === 'ArrowRight' ? (index + 1) % length
          : event.key === 'Home' ? 0 : event.key === 'End' ? length - 1 : -1
        const target = sections[next]
        if (!target || event.nativeEvent.isComposing) return
        event.preventDefault()
        setSection(target)
        tabs.current?.querySelector<HTMLButtonElement>(`[data-tab="${target}"]`)?.focus()
      }}>
        {sections.map(key => <button key={key} type="button" role="tab" data-tab={key} id={`${tabId}-${key}`}
          aria-controls={tabId} aria-selected={active === key} tabIndex={active === key ? 0 : -1} onClick={() => setSection(key)}>
          {p[key]}
        </button>)}
      </div>}
      <div className="ov-inspector-content" role={locked ? undefined : 'tabpanel'}
        id={tabId} aria-labelledby={locked ? undefined : `${tabId}-${active}`} tabIndex={0}>
        {locked && <p role="status">{p.locked}</p>}
        {!locked && active === 'properties' && <Properties {...{ entry, language }}/>}
        {active === 'preview' && <EntryPreview key={recordKey} cursor={page.cursor} {...{ entry, session, revision, p, t, onExpired }}/>}
        {active === 'tags' && <EntryTags key={recordKey} cursor={page.cursor} recordId={entry.id} {...{ session, p, t, onExpired }}/>}
        {linkTab && (active === 'attachments' || active === 'backlinks') && <EntryLinks tabId={linkTab} recordId={entry.id}
          kind={active} {...{ session, revision, p, t, onExpired, onJump }}/>}
      </div>
      <div className="ov-inspector-actions">
        {!page.identity && <button type="button" disabled={!available} onClick={onLocate}><Crosshair aria-hidden="true"/>{t.locate}</button>}
        <button type="button" disabled={locked} onClick={onTree}><ListTree aria-hidden="true"/>{p.tree}</button>
        {onCollect && <button type="button" disabled={!available} onClick={onCollect}><Inbox aria-hidden="true"/>{p.collect}</button>}
      </div>
    </aside>
  </div>
}

function Properties({ entry, language }: { entry: DirectoryEntry; language: Language }) {
  const t = overviewCopy[language]
  const p = inspectorCopy[language]
  const modified = dateOf(entry)
  const ext = entry.kind === 'file' ? extension(entry.name) : ''
  return <dl className="ov-inspector-properties">
    <div><dt>{t.path}</dt><dd><bdi>{entry.path.slice(0, -1).join(' / ') || t.root}</bdi></dd></div>
    <div><dt>{t.type}</dt><dd>{ext ? `${t.file} · ${ext}` : t[entry.kind]}</dd></div>
    <div><dt>{p.state}</dt><dd data-state={entry.state}>{t[entry.state]}</dd></div>
    {entry.kind === 'file' && <div><dt>{t.size}</dt><dd>{formatSize(entry.size)}</dd></div>}
    <div><dt>{t.modified}</dt><dd>{modified
      ? <time dateTime={modified.toISOString()}>{new Intl.DateTimeFormat(language, { dateStyle: 'medium', timeStyle: 'short' }).format(modified)}</time>
      : '—'}</dd></div>
  </dl>
}
