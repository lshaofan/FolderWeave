import { useEffect, useId, useRef, useState, type FormEvent } from 'react'
import { ArrowLeft, ChevronLeft, ChevronRight, File, Plus, RefreshCw } from 'lucide-react'
import { errorCode } from './bridge/errors'
import { editVersions, readVersions, type VersionAction, type VersionFile, type VersionGroup, type VersionSuggestion, type VersionsView } from './bridge/versions'
import { versionsCopy, type VersionsLanguage, type VersionsWords } from './VersionsCopy'
import './styles/versions.css'

type Props = {
  session: string
  cursor: string
  language: VersionsLanguage
  tabId?: string
  layoutKey?: string
  onClose: () => void
  onExpired: () => void
  onBusy: (value: boolean) => void
  onDirty: (value: boolean) => void
  onChanged: () => void
}

type Issue = 'changed' | 'failed' | 'rejected' | 'limit' | 'nameError' | 'readonly' | 'operationConflict'
const maxMembers = 256
const pageSize = 100

export function VersionsPage(props: Props) {
  return <VersionsWorkspace key={JSON.stringify([props.session, props.cursor, props.layoutKey, props.tabId])} {...props}/>
}

function VersionsWorkspace({ session, cursor, language, tabId, layoutKey, onClose, onExpired, onBusy, onDirty, onChanged }: Props) {
  const t = versionsCopy[language]
  const [view, setView] = useState<VersionsView>()
  const [issue, setIssue] = useState<Issue>()
  const [saved, setSaved] = useState(false)
  const [busy, setBusy] = useState(false)
  const [form, setForm] = useState<'create' | 'add'>()
  const [name, setName] = useState('')
  const [selected, setSelected] = useState<string[]>([])
  const [openId, setOpenId] = useState<string>()
  const request = useRef(0)
  const writing = useRef(false)
  const composing = useRef(false)
  const back = useRef<HTMLButtonElement>(null)
  const refresh = useRef<HTMLButtonElement>(null)
  const title = useRef<HTMLHeadingElement>(null)
  const body = useRef<HTMLDivElement>(null)
  const callbacks = useRef({ onExpired, onBusy, onDirty, onChanged })
  callbacks.current = { onExpired, onBusy, onDirty, onChanged }
  const files = new Map(view?.files.map(file => [file.id, file]))
  const available = view?.files.filter(file => file.available) ?? []
  const group = view?.groups.find(group => group.id === openId)
  const candidates = form === 'add' ? available.filter(file => !group?.members.includes(file.id)) : available
  const remaining = form === 'add' ? maxMembers - (group?.members.length ?? 0) : maxMembers
  const dirty = !!form && (!!name || !!selected.length)
  const number = new Intl.NumberFormat(language)
  const normalizedName = name.trim()
  const validName = normalizedName.length > 0 && Array.from(normalizedName).length <= 80 && !/\p{Cc}/u.test(name)

  function clearForm() {
    composing.current = false
    setForm(undefined)
    setName('')
    setSelected([])
  }

  async function load(keepSaved = false) {
    const serial = ++request.current
    setView(undefined)
    setIssue(undefined)
    if (!keepSaved) setSaved(false)
    clearForm()
    try {
      const next = await readVersions(session, cursor)
      if (request.current !== serial) return
      setView(next)
    } catch (reason) {
      if (request.current !== serial) return
      if (errorCode(reason) === 'STALE_SESSION') callbacks.current.onExpired()
      else setIssue('failed')
    }
  }

  useEffect(() => {
    back.current?.focus()
    void load()
    const change = (event: Event) => {
      const detail = (event as CustomEvent).detail
      if (!detail || (tabId && detail.tabId === tabId) || (detail.layoutKey && detail.layoutKey !== layoutKey) ||
          !['versions', 'rules', 'project', 'sharing'].includes(detail.kind)) return
      request.current++
      setView(undefined)
      clearForm()
      setSaved(false)
      setIssue('changed')
    }
    window.addEventListener('folderweave-change', change)
    return () => {
      request.current++
      window.removeEventListener('folderweave-change', change)
      callbacks.current.onDirty(false)
    }
  }, [session, cursor, tabId, layoutKey])

  useEffect(() => { callbacks.current.onDirty(dirty) }, [dirty])
  useEffect(() => { if (body.current) body.current.scrollTop = 0 }, [form, openId])
  useEffect(() => { if (!busy && !view && issue) refresh.current?.focus() }, [busy, issue, view])

  async function save(action: VersionAction) {
    if (!view?.canEdit || writing.current) return
    const serial = ++request.current
    writing.current = true
    callbacks.current.onBusy(true)
    setBusy(true)
    setSaved(false)
    setIssue(undefined)
    try {
      await editVersions(session, cursor, { revision: view.revision, operationId: crypto.randomUUID(), action })
      if (request.current !== serial) return
      setSaved(true)
      callbacks.current.onChanged()
      void load(true)
      title.current?.focus()
    } catch (reason) {
      if (request.current !== serial) return
      const code = errorCode(reason)
      switch (code) {
        case 'STALE_SESSION': callbacks.current.onExpired(); break
        case 'STALE_PAGE':
        case 'STALE_REVISION':
        case 'STORAGE_CHANGED':
        case 'OP_CONFLICT':
          clearForm()
          setView(undefined)
          setIssue(code === 'OP_CONFLICT' ? 'operationConflict' : 'changed')
          break
        case 'READ_ONLY':
        case 'GRANT_LOST':
          clearForm()
          setView(undefined)
          setIssue('readonly')
          break
        case 'INVALID_NAME': setIssue('nameError'); break
        case 'CATALOG_LIMIT': setIssue('limit'); break
        default: setIssue('rejected')
      }
    } finally {
      writing.current = false
      callbacks.current.onBusy(false)
      setBusy(false)
    }
  }

  function showCreate(suggestion?: VersionSuggestion) {
    setForm('create')
    setName(suggestion?.name ?? '')
    setSelected(suggestion?.members.filter(id => files.get(id)?.available) ?? [])
    setOpenId(undefined)
    setSaved(false)
    setIssue(undefined)
    title.current?.focus()
  }

  function submit(event: FormEvent) {
    event.preventDefault()
    if (composing.current) return
    if (!selected.length || selected.length > remaining || !selected.every(id => files.get(id)?.available)) return
    if (form === 'create' && validName && selected.length >= 2) {
      void save({ op: 'create', name: normalizedName, members: selected })
    }
    if (form === 'add' && group && selected.every(id => !group.members.includes(id))) {
      void save({ op: 'add', groupId: group.id, members: selected })
    }
  }

  const heading = form ? (form === 'create' ? t.create : t.add) : group?.name ?? t.title
  return <section className="versions-page" aria-label={heading}>
    <div className="versions-head">
      <button type="button" ref={back} disabled={busy} onClick={() => {
        if (!form && !group) { onClose(); return }
        clearForm()
        if (!form) setOpenId(undefined)
        setIssue(undefined)
        title.current?.focus()
      }}><ArrowLeft/>{dirty ? t.discard : form || group ? t.listBack : t.back}</button>
      <h1 ref={title} tabIndex={-1} title={heading}><bdi>{heading}</bdi></h1>
      {!form && !group && view?.canEdit && <button type="button" onClick={() => showCreate()}><Plus/>{t.create}</button>}
      <button type="button" ref={refresh} disabled={busy || dirty} onClick={() => void load()}><RefreshCw/>{t.reload}</button>
    </div>
    <div className="versions-body" ref={body}>
      {issue && <p className="versions-message" role="alert">{t[issue]}</p>}
      {saved && <p className="versions-message" role="status">{t.saved}</p>}
      {busy && <p className="versions-message" role="status">{t.saving}</p>}
      {!view && !issue && <p className="versions-message" role="status">{t.loading}</p>}
      {view && (form ? <form onSubmit={submit} className="versions-form"
        onCompositionStart={() => { composing.current = true }}
        onCompositionEnd={() => { composing.current = false }}
        onKeyDown={event => {
          if (event.key === 'Enter' && (event.nativeEvent.isComposing || composing.current)) {
            event.preventDefault()
            event.stopPropagation()
          }
        }}>
        {form==='create' && <>
          <label>{t.name}
            <input type="text" value={name} readOnly={busy} onChange={event => setName(event.currentTarget.value)}
              aria-invalid={!!name && !validName}/>
          </label>
          {!!name && !validName && <p>{t.nameError}</p>}
        </>}
        {form==='add' && group && <p className="versions-form-group"><bdi>{group.name}</bdi></p>}
        <div className="versions-submit">
          {form==='create' && selected.length < 2 && <span>{t.needsTwo}</span>}
          <button className="versions-primary" type="submit"
            disabled={busy || (form==='create' ? !validName || selected.length < 2 : !selected.length)}>
            {form==='create' ? t.saveCreate : t.saveMembers}
          </button>
        </div>
        <FilePicker files={candidates} t={t} chosen={selected} select={setSelected} limit={remaining} busy={busy}/>
      </form> : group ? <GroupDetails group={group} files={files} t={t} language={language}
        editing={view.canEdit} busy={busy} save={save} add={() => {
          setForm('add')
          setSaved(false)
          setIssue(undefined)
          title.current?.focus()
        }}/> : <>
        {!view.canEdit && <p className="versions-message" role="status">{t.readonly}</p>}
        {view.groups.length ? <ul className="versions-groups">{view.groups.map(item => <li key={item.id}>
          <button type="button" title={item.name} onClick={() => {
            setOpenId(item.id)
            setSaved(false)
            title.current?.focus()
          }}><bdi>{item.name}</bdi></button>
          <GroupSummary group={item} files={files} t={t}/>
          <small>{t.count(number.format(item.members.length))}</small>
        </li>)}</ul> : <p className="versions-message">{t.empty}</p>}
        {view.canEdit && !!view.suggestions.length && <section className="versions-suggestions" aria-label={t.suggestions}>
          <h2>{t.suggestions}</h2>
          <ul>{view.suggestions.map(suggestion => <li key={JSON.stringify(suggestion.members)}>
            <div>
              <strong><bdi>{suggestion.name}</bdi></strong>
              <ul>{suggestion.members.map(id => <li key={id}><bdi>{filePath(files.get(id), id, t)}</bdi></li>)}</ul>
            </div>
            <button type="button" onClick={() => showCreate(suggestion)}>{t.reviewSuggestion}</button>
          </li>)}</ul>
        </section>}
      </>)}
    </div>
  </section>
}

function GroupDetails({ group, files, t, language, editing, busy, save, add }: {
  group: VersionGroup
  files: Map<string, VersionFile>
  t: VersionsWords
  language: VersionsLanguage
  editing: boolean
  busy: boolean
  save: (action: VersionAction) => void
  add: () => void
}) {
  const date = new Intl.DateTimeFormat(language, { dateStyle: 'medium', timeStyle: 'short' })
  return <>
    {!editing && <p className="versions-message" role="status">{t.readonly}</p>}
    <section className="versions-members" aria-label={t.members}>
      <div className="versions-section-head">
        <h2>{t.members}</h2>
        {!group.finalId && <small>{t.noFinal}</small>}
        {editing && <button type="button" disabled={busy || group.members.length >= maxMembers} onClick={add}><Plus/>{t.add}</button>}
      </div>
      <ul>{group.members.map(id => <GroupMember key={id} file={files.get(id)} id={id} t={t}
        final={group.finalId===id} editing={editing} busy={busy} removable={group.members.length>1}
        setFinal={recordId => save({ op: 'setFinal', groupId: group.id, recordId })}
        remove={() => save({ op: 'remove', groupId: group.id, recordId: id })}/>)}</ul>
    </section>
    {!!group.history.length && <section className="versions-history" aria-label={t.history}>
      <h2>{t.history}</h2>
      <ol>{group.history.slice().reverse().map(({ from, to, atMs }, index) => {
        const at = new Date(atMs)
        return <li key={index}>
          {Number.isFinite(at.getTime()) && <time dateTime={at.toISOString()}>{date.format(at)}</time>}
          <HistoryFile id={from} files={files} t={t}/>
          <span aria-hidden="true">→</span>
          <HistoryFile id={to} files={files} t={t}/>
        </li>
      })}</ol>
    </section>}
  </>
}

function HistoryFile({ id, files, t }: { id: string | null; files: Map<string, VersionFile>; t: VersionsWords }) {
  const path = id ? filePath(files.get(id), id, t) : t.noFinal
  return <bdi title={path}>{path}</bdi>
}

function GroupMember({ file, id, t, final, editing, busy, removable, setFinal, remove }: {
  file?: VersionFile
  id: string
  t: VersionsWords
  final: boolean
  editing: boolean
  busy: boolean
  removable: boolean
  setFinal: (recordId: string | null) => void
  remove: () => void
}) {
  const label = useId()
  return <li>
    <span className="versions-member-label" id={label}>
      <FileLabel file={file} id={id} t={t}/>
      {final ? <small className="versions-member-state" data-missing={!file?.available}>{file?.available ? t.final : t.missingFinal}</small>
        : !file?.available && <small className="versions-member-state" data-missing>{t.missing}</small>}
    </span>
    {editing && <div className="versions-actions">
      {(final || file?.available) && <button type="button" disabled={busy} aria-describedby={label}
        onClick={() => setFinal(final ? null : id)}>{final ? t.clearFinal : t.setFinal}</button>}
      {!final && removable && <button type="button" disabled={busy} aria-describedby={label} onClick={remove}>{t.remove}</button>}
    </div>}
  </li>
}

function GroupSummary({ group, files, t }: { group: VersionGroup; files: Map<string, VersionFile>; t: VersionsWords }) {
  const current = group.finalId ? files.get(group.finalId) : undefined
  return group.finalId ? <span className="versions-final">
    <small data-missing={!current?.available}>{current?.available ? t.final : t.missingFinal}</small>
    <bdi title={filePath(current, group.finalId, t)}>{current?.path.at(-1) ?? t.record(group.finalId)}</bdi>
  </span> : <small>{t.noFinal}</small>
}

function filePath(file: VersionFile | undefined, id: string, t: VersionsWords) {
  return file?.path.length ? file.path.join(' / ') : t.record(id)
}

function FilePicker({ files, t, chosen, select, limit, busy }: {
  files: VersionFile[]
  t: VersionsWords
  chosen: string[]
  select: (ids: string[]) => void
  limit: number
  busy: boolean
}) {
  const [query, setQuery] = useState('')
  const [page, setPage] = useState(0)
  const visible = files.filter(file => filePath(file, file.id, t).toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()))
  const pages = Math.ceil(visible.length / pageSize)
  return <section className="versions-picker" aria-label={t.files}>
    {!!files.length && <div className="versions-search">
      <input type="search" placeholder={t.search} aria-label={t.search} value={query} onChange={event => {
        setQuery(event.currentTarget.value)
        setPage(0)
      }}/>
      <small>{t.selected(String(chosen.length))}</small>
    </div>}
    {visible.length ? <ul>{visible.slice(page * pageSize, (page + 1) * pageSize).map(file => {
      const checked = chosen.includes(file.id)
      return <li key={file.id}><label>
        <input type="checkbox" checked={checked} disabled={busy || (!checked && chosen.length >= limit)}
          onChange={() => select(checked ? chosen.filter(id => id !== file.id) : [...chosen, file.id])}/>
        <FileLabel file={file} id={file.id} t={t}/>
      </label></li>
    })}</ul> : <p>{files.length ? t.noMatches : t.noFiles}</p>}
    {pages > 1 && <div className="versions-pagination">
      <button type="button" aria-label={t.previous} disabled={!page} onClick={() => setPage(page - 1)}><ChevronLeft/></button>
      <span>{page + 1} / {pages}</span>
      <button type="button" aria-label={t.next} disabled={page + 1 >= pages} onClick={() => setPage(page + 1)}><ChevronRight/></button>
    </div>}
  </section>
}

function FileLabel({ file, id, t }: { file?: VersionFile; id: string; t: VersionsWords }) {
  const path = filePath(file, id, t)
  const directory = file?.path.slice(0, -1).join(' / ')
  return <span className="versions-file" title={path}>
    <File aria-hidden="true"/>
    <span><bdi>{file?.path.at(-1) ?? path}</bdi>
      {directory && <small><bdi>{directory}</bdi></small>}
    </span>
  </span>
}
