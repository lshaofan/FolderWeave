import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import type { FolderPage } from '../bridge/folder'
import { nodeKinds, readGraphTargets, type Edit, type NodeKind, type Target, type TargetKind } from '../bridge/graph'
import { errorCode } from '../bridge/errors'
import type { GraphCopy } from './copy'

const inputByKind = {
  project: 'project', folder: 'folder', file: 'file', fileReference: 'file', folderReference: 'folder',
  versionGroup: 'placeholder', topic: 'label', text: 'label', note: 'label', image: 'file', video: 'file',
  audio: 'file', webLink: 'label', todo: 'placeholder', knowledge: 'placeholder', library: 'placeholder',
  excerpt: 'placeholder', canvasReference: 'canvas', group: 'label',
} satisfies Record<NodeKind, TargetKind | 'label' | 'placeholder'>

export function sourceBacked(kind: NodeKind) {
  return inputByKind[kind] !== 'label' && inputByKind[kind] !== 'placeholder'
}

type Props = {
  scope: Parameters<typeof readGraphTargets>[0]
  page: FolderPage
  pages: FolderPage[]
  revision: string | undefined
  serial: number
  obscured: boolean
  subscriptionId: string | undefined
  disabled: boolean
  busy: boolean
  t: GraphCopy
  onAdd: (edit: Edit) => void
  onCancel: () => void
  onExpired: () => void
}

export function NodeEditor({ scope, page, pages, revision, serial, obscured, subscriptionId, disabled, busy, t, onAdd, onCancel, onExpired }: Props) {
  const [kind, setKind] = useState<NodeKind>('topic')
  const [label, setLabel] = useState('')
  const [tab, setTab] = useState(page.tabId)
  const [selection, setSelection] = useState<{ key: string; id: string }>()
  const tabs = pages.filter((folder): folder is FolderPage & { tabId: string } => !!folder.tabId)
  const source = tabs.find(folder => folder.tabId === tab) ?? tabs.find(folder => folder.tabId === page.tabId) ?? tabs[0]
  const input = inputByKind[kind]
  const key = JSON.stringify([input, source?.tabId, source?.cursor, revision, serial])
  const target = selection?.key === key ? selection.id : ''
  const composing = useRef(false)
  const text = label.trim()
  const valid = !!text && [...text].length <= 200 && !/[\p{Cc}\p{Cs}]/u.test(text)
  const invalid = input === 'label' ? !valid : input !== 'placeholder' && !target

  if (obscured) return null

  return <form className="fw-graph-panel" aria-label={t.addNode}
    onKeyDown={event => {
      if (event.nativeEvent.isComposing || composing.current) {
        if (event.key === 'Enter') event.preventDefault()
        return
      }
      dismissOnEscape(event, busy, onCancel)
    }}
    onSubmit={event => {
      event.preventDefault()
      if (disabled || invalid || composing.current) return
      if (input === 'label') onAdd({ op: 'add', kind, label: text })
      else if (input === 'placeholder') onAdd({ op: 'add', kind })
      else onAdd({ op: 'add', kind, target })
    }}>
    <h4>{t.addNode}</h4>
    <label>{t.type}<select value={kind} disabled={busy} onChange={event => {
      setKind(event.currentTarget.value as NodeKind)
      setLabel('')
      setSelection(undefined)
    }}>
      {nodeKinds.map(value => <option key={value} value={value}>{t[value]}</option>)}
    </select></label>
    {input === 'label' ?
      <label>{t.name}<input autoFocus autoComplete="off" value={label} disabled={busy}
        aria-invalid={!!label && !valid} onChange={event => setLabel(event.currentTarget.value)}
        onCompositionStart={() => { composing.current = true }} onCompositionEnd={() => { composing.current = false }}/>
      </label> : input === 'placeholder' ? <p role="status">{t.placeholder}</p> : <>
        <label>{t.source}<select value={source?.tabId ?? ''} disabled={busy || !tabs.length}
          onChange={event => { setTab(event.currentTarget.value); setSelection(undefined) }}>
          {tabs.map(folder => <option key={folder.tabId} value={folder.tabId}>
            {folder.breadcrumbs.join(' / ') || t.folder}
          </option>)}
        </select></label>
        {source && revision && subscriptionId ? <TargetPicker key={key} {...{ scope, t, subscriptionId }} kind={input} tabId={source.tabId} selected={target}
          disabled={disabled} onExpired={onExpired} onSelect={id => setSelection({ key, id })}/>
          : <p role="status">{t.noTargets}</p>}
      </>}
    {input === 'label' && !!label && !valid && <p className="fw-graph-alert" role="status">{t.nameError}</p>}
    <FormActions t={t} busy={busy} disabled={disabled || invalid} onCancel={onCancel}/>
  </form>
}

const targetsPerPage = 100

function targetOptions(targets: Target[]) {
  const options = targets.map(({ id, path }) => ({
    id, path: path.join(' / '), name: path.at(-1) ?? '', parent: path.slice(0, -1).join(' / '),
  }))
  const counts = new Map<string, number>()
  const seen = new Map<string, number>()
  for (const { path } of options) counts.set(path, (counts.get(path) ?? 0) + 1)
  return options.map(({ id, path, name, parent }) => {
    const index = (seen.get(path) ?? 0) + 1
    seen.set(path, index)
    const count = counts.get(path)
    const occurrence = count && count > 1 ? `(${index}/${count})` : ''
    const displayName = occurrence ? `${occurrence} ${name}` : name
    return {
      id, text: parent ? `${displayName} · ${parent}` : displayName,
      description: occurrence ? `${path} ${occurrence}` : path, parent, searchable: path.toLowerCase(),
    }
  })
}

function TargetPicker({ scope, kind, tabId, subscriptionId, selected, disabled, t, onSelect, onExpired }: {
  scope: Props['scope']; kind: TargetKind; tabId: string; subscriptionId: string; selected: string; disabled: boolean
  t: GraphCopy; onSelect: (id: string) => void; onExpired: () => void
}) {
  const descriptionId = useId()
  const [targets, setTargets] = useState<Target[]>()
  const [error, setError] = useState(false)
  const [attempt, setAttempt] = useState(0)
  const [filter, setFilter] = useState('')
  const [page, setPage] = useState(0)
  const expired = useRef(onExpired)
  expired.current = onExpired
  const { session, cursor, canvasId } = scope
  useEffect(() => {
    let current = true
    setTargets(undefined)
    setError(false)
    void Promise.resolve().then(async () => {
      if (!current) return
      const result = await readGraphTargets({ session, cursor, canvasId }, tabId, subscriptionId)
      if (current) setTargets(result.targets.filter(target => target.kind === kind))
    }).catch(reason => {
      if (!current) return
      if (errorCode(reason) === 'STALE_SESSION') expired.current()
      else setError(true)
    })
    return () => { current = false }
  }, [session, cursor, canvasId, tabId, subscriptionId, kind, attempt])

  const options = useMemo(() => targets && targetOptions(targets), [targets])
  const query = filter.trim().toLowerCase()
  const matches = useMemo(() => options?.filter(option => option.searchable.includes(query)) ?? [], [options, query])
  const totalPages = Math.ceil(matches.length / targetsPerPage)
  const pageOptions = matches.slice(page * targetsPerPage, (page + 1) * targetsPerPage)
  const chosen = pageOptions.find(option => option.id === selected)

  if (error) return <div role="alert">{t.targetsError} <button type="button" onClick={() => setAttempt(n => n + 1)}>{t.retry}</button></div>
  if (!options) return <p role="status">{t.loadingTargets}</p>
  if (!options.length) return <p role="status">{t.noTargets}</p>

  function turn(next: number) {
    onSelect('')
    setPage(next)
  }

  return <>
    {options.length > targetsPerPage && <label>{t.filterTargets}<input type="search" disabled={disabled} value={filter}
      onChange={event => { setFilter(event.currentTarget.value); turn(0) }}/></label>}
    {matches.length ? <div className="fw-graph-target">
      <label>{t.target}<select value={selected} disabled={disabled} title={chosen?.description}
        aria-describedby={chosen?.parent ? descriptionId : undefined} onChange={event => onSelect(event.currentTarget.value)}>
        <option value="">{t.chooseTarget}</option>
        {pageOptions.map(option => <option key={option.id} value={option.id} aria-label={option.description}
          title={option.description}>{option.text}</option>)}
      </select></label>
      {chosen?.parent && <small id={descriptionId}><bdi>{chosen.description}</bdi></small>}
    </div> : <p role="status">{t.noMatches}</p>}
    {totalPages > 1 && <div className="fw-graph-target-pages">
      <button type="button" disabled={disabled || page === 0} onClick={() => turn(page - 1)}>{t.previousPage}</button>
      <output>{page + 1} / {totalPages}</output>
      <button type="button" disabled={disabled || page + 1 === totalPages} onClick={() => turn(page + 1)}>{t.nextPage}</button>
    </div>}
  </>
}

export function FormActions({ t, busy, disabled, onCancel }: {
  t: GraphCopy; busy: boolean; disabled: boolean; onCancel: () => void
}) {
  return <div className="fw-graph-actions">
    <button type="button" disabled={busy} onClick={onCancel}>{t.cancel}</button>
    <button className="fw-graph-primary" type="submit" disabled={disabled}>{t.add}</button>
  </div>
}

export function dismissOnEscape(event: KeyboardEvent, busy: boolean, onCancel: () => void) {
  if (!event.nativeEvent.isComposing && event.key === 'Escape' && !busy) {
    event.preventDefault()
    event.stopPropagation()
    onCancel()
  }
}
