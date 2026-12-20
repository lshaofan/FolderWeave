import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { ArrowLeft, ChevronLeft, ChevronRight, File, FolderClosed, RefreshCw } from 'lucide-react'
import { errorCode } from './bridge/errors'
import { compareFiles, readFileReview, reconnectFile, type FileReviewItem, type FileReviewView } from './bridge/fileReview'
import { fileReviewCopy, type FileReviewLanguage, type FileReviewWords } from './FileReviewCopy'
import './styles/file-review.css'

type Props = {
  session: string
  cursor: string
  layoutKey?: string
  tabId?: string
  language: FileReviewLanguage
  onBack: () => void
  onBusy: (value: boolean) => void
  onChanged: () => void
  onExpired: () => void
}

type Issue = 'conflict' | 'failed' | 'reconnectFailed' | 'compareLimit' | 'compareFailed'
const pageSize = 100

function itemPath(item: FileReviewItem, t: FileReviewWords) {
  return item.path.length ? item.path.join(' / ') : t.recordId(item.id)
}

export function FileReviewPage(props: Props) {
  return <FileReviewWorkspace key={JSON.stringify([props.session, props.cursor, props.layoutKey])} {...props}/>
}

function FileReviewWorkspace({ session, cursor, layoutKey, tabId, language, onBack, onBusy, onChanged, onExpired }: Props) {
  const t = fileReviewCopy[language]
  const [view, setView] = useState<FileReviewView>()
  const [issue, setIssue] = useState<Issue>()
  const [saved, setSaved] = useState(false)
  const [working, setWorking] = useState(false)
  const [sourceId, setSourceId] = useState<string>()
  const [targetId, setTargetId] = useState<string>()
  const [compareOpen, setCompareOpen] = useState(false)
  const [comparisonIds, setComparisonIds] = useState<string[]>([])
  const [sameContent, setSameContent] = useState<boolean>()
  const [checking, setChecking] = useState(false)
  const title = useRef<HTMLHeadingElement>(null)
  const back = useRef<HTMLButtonElement>(null)
  const epoch = useRef(0)
  const writing = useRef(false)
  const comparisonRequest = useRef<number>(undefined)
  const callbacks = useRef({ onBusy, onChanged, onExpired })
  callbacks.current = { onBusy, onChanged, onExpired }
  const source = view?.items.find(item => item.id === sourceId)
  const shortIds = useMemo(() => ambiguousRecordIds(view?.items ?? []), [view?.items])
  const sourceNumber = source && shortIds.get(source.id)
  const candidates = source && view?.canReconnect
    ? view.items.filter(item => item.id !== source.id && item.kind === source.kind && item.available && item.canTarget && item.state !== 'hardLink')
    : []
  const target = candidates.find(item => item.id === targetId)
  const comparable = view?.items.filter(item => item.kind === 'file' && item.available && item.state !== 'hardLink') ?? []
  const comparison = comparisonIds.flatMap(id => {
    const item = comparable.find(candidate => candidate.id === id)
    return item ? [item] : []
  })

  function clearSelection() {
    setSourceId(undefined)
    setTargetId(undefined)
    setCompareOpen(false)
    setComparisonIds([])
    setSameContent(undefined)
    setChecking(false)
    comparisonRequest.current = undefined
  }

  async function reload(preserveSaved = false) {
    const current = ++epoch.current
    setView(undefined)
    setIssue(undefined)
    if (!preserveSaved) setSaved(false)
    clearSelection()
    try {
      const next = await readFileReview(session, cursor)
      if (current === epoch.current) setView(next)
    } catch (error) {
      if (current !== epoch.current) return
      if (errorCode(error) === 'STALE_SESSION') callbacks.current.onExpired()
      else setIssue('failed')
    }
  }

  useEffect(() => {
    back.current?.focus()
    void reload()
    const invalidate = (event: Event) => {
      const detail = (event as CustomEvent).detail
      if (!detail || (tabId && detail.tabId === tabId) || (detail.layoutKey && detail.layoutKey !== layoutKey) ||
          !['rules', 'project', 'sharing', 'metadata', 'graph'].includes(detail.kind)) return
      epoch.current++
      setView(undefined)
      clearSelection()
      setIssue('conflict')
      setSaved(false)
    }
    window.addEventListener('folderweave-change', invalidate)
    return () => {
      epoch.current++
      window.removeEventListener('folderweave-change', invalidate)
    }
  }, [cursor, layoutKey, session, tabId])

  async function submitReconnect() {
    if (!view?.canReconnect || !source || !target || !canReconnect(source) || writing.current) return
    const current = ++epoch.current
    writing.current = true
    setWorking(true)
    callbacks.current.onBusy(true)
    try {
      await reconnectFile(session, cursor, view.revision, source.id, target.id)
      if (current !== epoch.current) return
      setSaved(true)
      callbacks.current.onChanged()
      void reload(true)
      title.current?.focus()
    } catch (error) {
      if (current !== epoch.current) return
      const code = errorCode(error)
      if (code === 'STALE_SESSION') callbacks.current.onExpired()
      else {
        clearSelection()
        setView(undefined)
        setIssue(isConflict(code) ? 'conflict' : 'reconnectFailed')
      }
    } finally {
      writing.current = false
      setWorking(false)
      callbacks.current.onBusy(false)
    }
  }

  async function compare() {
    const [first, second] = comparison
    if (!view || !first || !second || first.id === second.id || comparisonRequest.current !== undefined) return
    const current = ++epoch.current
    comparisonRequest.current = current
    setChecking(true)
    setSameContent(undefined)
    setIssue(undefined)
    try {
      const result = await compareFiles(session, cursor, view.revision, first.id, second.id)
      if (current === epoch.current) setSameContent(result.sameContent)
    } catch (error) {
      if (current !== epoch.current) return
      const code = errorCode(error)
      if (code === 'STALE_SESSION') callbacks.current.onExpired()
      else if (isConflict(code)) {
        setView(undefined)
        clearSelection()
        setIssue('conflict')
      } else setIssue(code === 'COMPARE_LIMIT' ? 'compareLimit' : 'compareFailed')
    } finally {
      if (comparisonRequest.current === current) {
        comparisonRequest.current = undefined
        setChecking(false)
      }
    }
  }

  const inSubpage = !!source || compareOpen
  const heading = source ? t.reconnect : compareOpen ? t.compare : t.title
  return <section className="file-review" aria-label={heading}>
    <div className="file-review-head">
      <button type="button" ref={back} disabled={working} onClick={() => {
        if (inSubpage) {
          epoch.current++
          clearSelection()
          setIssue(undefined)
          title.current?.focus()
        }
        else onBack()
      }}><ArrowLeft/>{inSubpage ? t.listBack : t.back}</button>
      <h1 tabIndex={-1} ref={title}>{heading}</h1>
      {view && !inSubpage && comparable.length > 1 && <button type="button" onClick={() => {
        setCompareOpen(true)
        setSaved(false)
        title.current?.focus()
      }}>{t.compare}</button>}
      <button type="button" disabled={working} onClick={() => void reload()}><RefreshCw/>{t.refresh}</button>
    </div>
    <div className="file-review-body">
      {issue && <p className="file-review-message" role="alert">{t[issue]}</p>}
      {working && <p className="file-review-message" role="status">{t.working}</p>}
      {saved && <p className="file-review-message" role="status">{t.done}</p>}
      {!view && !issue && <p className="file-review-message" role="status">{t.loading}</p>}
      {view && (source ? <>
        <section className="file-review-confirm" aria-label={t.verify}>
          <dl>
            <dt>{t.source}</dt><dd>
              <bdi>{itemPath(source, t)}</bdi><small data-state={source.state}>{t[source.state]}</small>
              {sourceNumber && <small title={source.id}>{t.recordId(sourceNumber)}</small>}
            </dd>
            <dt>{t.target}</dt><dd>{target ? <>
              <bdi>{itemPath(target, t)}</bdi><small data-state={target.state}>{t[target.state]}</small>
            </> : t.noTarget}</dd>
          </dl>
          <button type="button" className="file-review-primary" disabled={!target || working} onClick={() => void submitReconnect()}>
            {t.confirm}
          </button>
        </section>
        <RecordList key={source.id} items={candidates} t={t} empty={t.noneEligible} label={t.candidates}
          row={item => <label className="file-review-choice">
            <input type="radio" name="reconnect-target" disabled={working} checked={targetId === item.id}
              onChange={() => setTargetId(item.id)}/>
            <RecordLabel item={item} t={t}/>
          </label>}/>
      </> : compareOpen ? <>
        <section className="file-review-confirm" aria-label={t.compare}>
          {comparison.length < 2 && <p>{t.selectTwo}</p>}
          {!!comparison.length && <ol>{comparison.map(item => <li key={item.id}><bdi>{itemPath(item, t)}</bdi></li>)}</ol>}
          <button type="button" className="file-review-primary" disabled={comparison.length !== 2 || checking}
            onClick={() => void compare()}>{t.compareSelected}</button>
          {(checking || sameContent !== undefined) && <p role="status">{checking ? t.comparing : sameContent ? t.same : t.different}</p>}
        </section>
        <RecordList key="compare" items={comparable} t={t} empty={t.noComparable} label={t.comparisonFiles}
          row={item => {
            const selected = comparisonIds.includes(item.id)
            return <label className="file-review-choice">
              <input type="checkbox" disabled={checking || (!selected && comparisonIds.length === 2)} checked={selected}
                onChange={() => {
                  setComparisonIds(ids => selected ? ids.filter(id => id !== item.id) : [...ids, item.id])
                  setSameContent(undefined)
                  setIssue(undefined)
                }}/>
              <RecordLabel item={item} t={t}/>
            </label>
          }}/>
      </> : <>
        {!view.canReconnect && <p className="file-review-message" role="status">{t.readonly}</p>}
        <RecordList items={view.items} t={t} empty={t.empty} label={t.records} row={item => {
          const number = shortIds.get(item.id)
          return <>
            <RecordLabel item={item} t={t} number={number}/>
            {view.canReconnect && canReconnect(item) && <button type="button"
              aria-label={number ? `${t.choose} · ${t.recordId(number)}` : undefined} onClick={() => {
                setSourceId(item.id)
                setSaved(false)
                title.current?.focus()
              }}>{t.choose}</button>}
          </>
        }}/>
        {(view.history.length > 0 || view.historyLimited) &&
          <LocationHistory entries={view.history} limited={view.historyLimited} t={t}/>}
      </>)}
    </div>
  </section>
}

function canReconnect(item: FileReviewItem) {
  return !item.available && (item.state === 'missing' || item.state === 'replaced' || item.state === 'disconnected')
}

function ambiguousRecordIds(items: FileReviewItem[]) {
  const groups = new Map<string, Set<string>>()
  for (const item of items) {
    if (!canReconnect(item) || !item.path.length) continue
    const key = JSON.stringify([item.path, item.kind, item.state])
    const ids = groups.get(key) ?? new Set<string>()
    ids.add(item.id)
    groups.set(key, ids)
  }
  const numbers = new Map<string, string>()
  for (const group of groups.values()) {
    if (group.size < 2) continue
    const ids = [...group]
    let length = 8
    while (new Set(ids.map(id => id.slice(0, length))).size < ids.length) length++
    for (const id of ids) numbers.set(id, id.slice(0, length))
  }
  return numbers
}

function isConflict(code: unknown) {
  return code === 'STORAGE_CHANGED' || code === 'STALE_REVISION' || code === 'STALE_PAGE'
    || code === 'READ_ONLY' || code === 'GRANT_LOST'
}

function RecordLabel({ item, t, number }: { item: FileReviewItem; t: FileReviewWords; number?: string }) {
  const Icon = item.kind === 'folder' ? FolderClosed : File
  const path = itemPath(item, t)
  const name = item.path.at(-1) ?? path
  const directory = item.path.slice(0, -1).join(' / ')
  return <span className="file-review-label">
    <Icon aria-label={t[item.kind]}/>
    <span className="file-review-location" title={path}>
      <bdi>{name}</bdi>
      {directory && <small><bdi>{directory}</bdi></small>}
      {number && <small className="file-review-record-id" title={item.id}>{t.recordId(number)}</small>}
    </span>
    <small data-state={item.state}>{t[item.state]}</small>
  </span>
}

function RecordList({ items, t, empty, label, row }: {
  items: FileReviewItem[]
  t: FileReviewWords
  empty: string
  label: string
  row: (item: FileReviewItem) => ReactNode
}) {
  const [query, setQuery] = useState('')
  const [offset, setOffset] = useState(0)
  const term = query.trim().toLocaleLowerCase()
  const visible = items.filter(item =>
    itemPath(item, t).toLocaleLowerCase().includes(term) || item.id.toLocaleLowerCase().includes(term))
  const start = Math.min(offset, Math.max(0, Math.floor((visible.length - 1) / pageSize) * pageSize))
  return <section className="file-review-records" aria-label={label}>
    {!!items.length && <input type="search" aria-label={t.search} placeholder={t.search} value={query}
      onChange={event => { setQuery(event.currentTarget.value); setOffset(0) }}/>}
    {visible.length ? <ul>{visible.slice(start, start + pageSize).map(item => <li key={item.id}>{row(item)}</li>)}</ul>
      : <p role="status">{items.length ? t.unmatched : empty}</p>}
    <Pager start={start} count={visible.length} onChange={setOffset} t={t}/>
  </section>
}

function LocationHistory({ entries, limited, t }: { entries: FileReviewView['history']; limited?: boolean; t: FileReviewWords }) {
  const [start, setStart] = useState(0)
  return <section className="file-review-history" aria-label={t.history}>
    <div className="file-review-history-head">
      <h2>{t.history}</h2>
      {limited && <p>{t.partialHistory}</p>}
      <Pager start={start} count={entries.length} onChange={setStart} t={t}/>
    </div>
    {!!entries.length && <ol start={start + 1}>{entries.slice(start, start + pageSize).map(({ from, to, kind }, index) =>
      <li key={start + index}>
        <span>{t[kind]}</span>
        <bdi>{from.join(' / ') || t.unknownPath}</bdi>
        <span aria-hidden="true">→</span>
        <bdi>{to.join(' / ') || t.unknownPath}</bdi>
      </li>)}</ol>}
  </section>
}

function Pager({ start, count, onChange, t }: { start: number; count: number; onChange: (start: number) => void; t: FileReviewWords }) {
  if (count <= pageSize) return null
  return <div className="file-review-pages">
    <button type="button" aria-label={t.previous} disabled={!start} onClick={() => onChange(start - pageSize)}><ChevronLeft/></button>
    <span aria-live="polite">{start / pageSize + 1} / {Math.ceil(count / pageSize)}</span>
    <button type="button" aria-label={t.next} disabled={start + pageSize >= count} onClick={() => onChange(start + pageSize)}><ChevronRight/></button>
  </div>
}
