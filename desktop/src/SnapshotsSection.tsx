import { useId, useRef, useState, type FormEvent } from 'react'
import { Camera, ChevronLeft, ChevronRight, File, ShieldCheck } from 'lucide-react'
import type { SnapshotEntry, SnapshotFileOption, SnapshotsView } from './bridge/snapshots'
import { formatBytes, snapshotsCopy, type SnapshotsLanguage, type SnapshotsWords } from './SnapshotsCopy'
import './styles/snapshots.css'

export type SnapshotIssue =
  | 'failed'
  | 'insufficientSpace'
  | 'limit'
  | 'changed'
  | 'operationConflict'
  | 'readonlyError'
  | 'noteError'
  | 'rejected'

export type SnapshotVerifyState = 'ok' | 'failed' | 'error'

const pageSize = 100
const maxNoteChars = 120
const controlChars = /\p{Cc}/u

export function isValidSnapshotNote(note: string) {
  return Array.from(note.trim()).length <= maxNoteChars && !controlChars.test(note)
}

function samePath(left: string[], right: string[]) {
  return left.length === right.length && left.every((part, index) => part === right[index])
}

function formatPath(path: string[], id: string, t: SnapshotsWords) {
  return path.length ? path.join(' / ') : t.record(id)
}

export function SnapshotsSection({
  view,
  loading,
  issue,
  showIssue,
  language,
  busy,
  verifyingIds,
  verifyResults,
  onStartCapture,
  onVerify,
}: {
  view?: SnapshotsView
  loading: boolean
  issue?: SnapshotIssue
  showIssue: boolean
  language: SnapshotsLanguage
  busy: boolean
  verifyingIds: string[]
  verifyResults: Record<string, SnapshotVerifyState>
  onStartCapture: () => void
  onVerify: (snapshotId: string) => void
}) {
  const t = snapshotsCopy[language]
  const number = new Intl.NumberFormat(language)
  return <section className="snapshots-section" aria-label={t.title}>
    <div className="snapshots-head">
      <h2>{t.title}</h2>
      {view?.canCapture && <button type="button" disabled={busy} onClick={onStartCapture}>
        <Camera aria-hidden="true"/>{t.capture}
      </button>}
    </div>
    {showIssue && issue && <p className="versions-message" role="alert">{t[issue]}</p>}
    {loading && !view && !issue && <p className="versions-message" role="status">{t.loading}</p>}
    {view && <>
      {!view.canCapture && <p className="versions-message" role="status">{t.readonly}</p>}
      <div className="snapshots-summary">
        <span className="snapshots-summary-primary">{t.dedupUsage(formatBytes(view.summary.dedupBytes, language))}</span>
        <span>{t.protectedCount(number.format(view.summary.protectedSnapshots), number.format(view.summary.uniqueBlobs))}</span>
        {view.summary.savedBytes > 0 && <span className="snapshots-saved">{t.saved(formatBytes(view.summary.savedBytes, language))}</span>}
        <span className="snapshots-auto">{view.summary.autoEnabled ? t.autoOn : t.autoOff}</span>
      </div>
      <SnapshotHistoryList
        snapshots={view.snapshots}
        language={language}
        busy={busy}
        verifyingIds={verifyingIds}
        verifyResults={verifyResults}
        onVerify={onVerify}
        emptyText={t.empty}
      />
    </>}
  </section>
}

export function SnapshotHistoryList({
  snapshots,
  language,
  busy,
  verifyingIds,
  verifyResults,
  onVerify,
  emptyText,
}: {
  snapshots: SnapshotEntry[]
  language: SnapshotsLanguage
  busy: boolean
  verifyingIds: string[]
  verifyResults: Record<string, SnapshotVerifyState>
  onVerify: (snapshotId: string) => void
  emptyText?: string
}) {
  const sorted = snapshots.slice().sort((left, right) => right.capturedAtMs - left.capturedAtMs)
  if (!sorted.length) {
    return emptyText ? <p className="versions-message">{emptyText}</p> : null
  }
  return <ul className="snapshots-list">
    {sorted.map(entry => <SnapshotRow
      key={entry.id}
      entry={entry}
      language={language}
      busy={busy}
      verifying={verifyingIds.includes(entry.id)}
      verifyState={verifyResults[entry.id]}
      onVerify={onVerify}
    />)}
  </ul>
}

function SnapshotRow({
  entry,
  language,
  busy,
  verifying,
  verifyState,
  onVerify,
}: {
  entry: SnapshotEntry
  language: SnapshotsLanguage
  busy: boolean
  verifying: boolean
  verifyState?: SnapshotVerifyState
  onVerify: (snapshotId: string) => void
}) {
  const t = snapshotsCopy[language]
  const labelId = useId()
  const date = new Intl.DateTimeFormat(language, { dateStyle: 'medium', timeStyle: 'short' })
  const capturedPath = formatPath(entry.path, entry.recordId, t)
  const fileName = entry.path.at(-1) ?? capturedPath
  const directory = entry.path.slice(0, -1).join(' / ')
  const movedPath = entry.available && entry.currentPath?.length && !samePath(entry.path, entry.currentPath)
    ? entry.currentPath.join(' / ')
    : undefined
  const capturedAt = new Date(entry.capturedAtMs)
  const digestShort = entry.sha256.slice(0, 8)

  return <li>
    <div className="snapshots-entry-main">
      <div className="snapshots-entry-head" id={labelId}>
        <span className="versions-file" title={capturedPath}>
          <File aria-hidden="true"/>
          <span>
            <bdi>{fileName}</bdi>
            {directory && <small><bdi>{directory}</bdi></small>}
          </span>
        </span>
        {!entry.available && <small className="snapshots-state" data-state="missing">{t.missingOriginal}</small>}
        {movedPath && <small className="snapshots-moved" title={movedPath}><bdi>{t.movedTo(movedPath)}</bdi></small>}
      </div>
      <div className="snapshots-entry-meta">
        {Number.isFinite(capturedAt.getTime()) && <time dateTime={capturedAt.toISOString()}>{date.format(capturedAt)}</time>}
        <span>{formatBytes(entry.size, language)}</span>
        <code className="snapshots-digest" title={entry.sha256}>{digestShort}</code>
        <span className="snapshots-badge" data-protected={entry.protected}>
          {entry.protected ? t.manualProtected : t.manual}
        </span>
      </div>
      {entry.note && <p className="snapshots-note"><bdi>{entry.note}</bdi></p>}
    </div>
    <div className="snapshots-entry-actions">
      <button type="button" disabled={busy || verifying} aria-describedby={labelId} onClick={() => onVerify(entry.id)}>
        <ShieldCheck aria-hidden="true"/>{verifying ? t.verifying : t.verify}
      </button>
      {verifyState === 'ok' && <span className="snapshots-verify-result" data-verified="true" role="status">{t.verifiedOk}</span>}
      {verifyState === 'failed' && <span className="snapshots-verify-result" data-verified="false" role="alert">{t.verifiedFail}</span>}
      {verifyState === 'error' && <span className="snapshots-verify-result" data-verified="error" role="alert">{t.verifyFailed}</span>}
    </div>
  </li>
}

export function SnapshotCaptureForm({
  files,
  language,
  selectedId,
  note,
  busy,
  onSelectFile,
  onNoteChange,
  onSubmit,
}: {
  files: SnapshotFileOption[]
  language: SnapshotsLanguage
  selectedId: string
  note: string
  busy: boolean
  onSelectFile: (id: string) => void
  onNoteChange: (note: string) => void
  onSubmit: () => void
}) {
  const t = snapshotsCopy[language]
  const number = new Intl.NumberFormat(language)
  const radioName = useId()
  const noteErrorId = useId()
  const composing = useRef(false)
  const available = files.filter(file => file.available)
  const initialIndex = selectedId ? available.findIndex(file => file.id === selectedId) : -1
  const [query, setQuery] = useState('')
  const [page, setPage] = useState(initialIndex >= 0 ? Math.floor(initialIndex / pageSize) : 0)

  const validNote = isValidSnapshotNote(note)
  const noteInvalid = !!note && !validNote
  const selectedValid = !!selectedId && available.some(file => file.id === selectedId)
  const normalizedQuery = query.trim().toLocaleLowerCase()
  const visible = available.filter(file => formatPath(file.path, file.id, t).toLocaleLowerCase().includes(normalizedQuery))
  const pages = Math.ceil(visible.length / pageSize)
  const safePage = pages > 0 ? Math.min(page, pages - 1) : 0

  function handleSubmit(event: FormEvent) {
    event.preventDefault()
    if (composing.current) return
    if (!selectedValid || !validNote || busy) return
    onSubmit()
  }

  return <form
    className="versions-form snapshots-form"
    onSubmit={handleSubmit}
    onCompositionStart={() => { composing.current = true }}
    onCompositionEnd={() => { composing.current = false }}
    onKeyDown={event => {
      if (event.key === 'Enter' && (event.nativeEvent.isComposing || composing.current)) {
        event.preventDefault()
        event.stopPropagation()
      }
    }}
  >
    <label>
      {t.note}
      <input
        type="text"
        value={note}
        readOnly={busy}
        placeholder={t.notePlaceholder}
        onChange={event => onNoteChange(event.currentTarget.value)}
        aria-invalid={noteInvalid}
        aria-describedby={noteInvalid ? noteErrorId : undefined}
      />
    </label>
    {noteInvalid && <p id={noteErrorId} className="snapshots-field-error" role="alert">{t.noteError}</p>}
    <div className="versions-submit">
      {available.length > 0 && !selectedValid && <span>{t.needsFile}</span>}
      <button className="versions-primary" type="submit" disabled={busy || !selectedValid || !validNote}>
        {t.saveCapture}
      </button>
    </div>
    <section className="versions-picker snapshots-picker" aria-label={t.files}>
      {!!available.length && <div className="versions-search">
        <input
          type="search"
          placeholder={t.search}
          aria-label={t.search}
          value={query}
          onChange={event => {
            setQuery(event.currentTarget.value)
            setPage(0)
          }}
        />
      </div>}
      {visible.length ? <ul>
        {visible.slice(safePage * pageSize, (safePage + 1) * pageSize).map(file => {
          const fullPath = formatPath(file.path, file.id, t)
          const directory = file.path.slice(0, -1).join(' / ')
          return <li key={file.id}>
            <label>
              <input
                type="radio"
                name={radioName}
                checked={selectedId === file.id}
                disabled={busy}
                onChange={() => onSelectFile(file.id)}
              />
              <span className="versions-file" title={fullPath}>
                <File aria-hidden="true"/>
                <span>
                  <bdi>{file.path.at(-1) ?? fullPath}</bdi>
                  {directory && <small><bdi>{directory}</bdi></small>}
                </span>
              </span>
              <span className="snapshots-picker-meta">
                {file.size != null && <span>{formatBytes(file.size, language)}</span>}
                <span>{t.fileSnapshotCount(number.format(file.snapshotCount))}</span>
              </span>
            </label>
          </li>
        })}
      </ul> : <p>{available.length ? t.noMatches : t.noFiles}</p>}
      {pages > 1 && <div className="versions-pagination">
        <button type="button" aria-label={t.previous} disabled={!safePage} onClick={() => setPage(safePage - 1)}>
          <ChevronLeft aria-hidden="true"/>
        </button>
        <span>{safePage + 1} / {pages}</span>
        <button type="button" aria-label={t.next} disabled={safePage + 1 >= pages} onClick={() => setPage(safePage + 1)}>
          <ChevronRight aria-hidden="true"/>
        </button>
      </div>}
    </section>
  </form>
}
