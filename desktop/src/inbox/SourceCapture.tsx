import { useEffect, useState } from 'react'
import { errorCode } from '../bridge/errors'
import type { FolderPage } from '../bridge/folder'
import { inboxSources, type InboxEdit, type SourceEntry } from '../bridge/inbox'
import { fitsImage } from '../graph/imageSize'
import type { Payload } from '../graph/transfer'
import type { Words } from './copy'

type Entry = Extract<Payload, { type: 'entry' }>
type Props = {
  item: Entry; session: string; pages: FolderPage[]; active?: FolderPage; locked: boolean; verification: number; verified: boolean; t: Words
  onPick: () => Promise<FolderPage | undefined>; onExpired: () => void; onSave: (edit: InboxEdit) => void
}

export function SourceCapture({ item, session, pages, active, locked, verification, verified, t, onPick, onExpired, onSave }: Props) {
  const [source, setSource] = useState(active?.tabId ?? pages.find(page => page.tabId)?.tabId ?? '')
  const [attach, setAttach] = useState(item.attach)
  const [picking, setPicking] = useState(false)
  const [failure, setFailure] = useState(false)
  const [name, setName] = useState(item.name)
  const [query, setQuery] = useState(item.name)
  const current = pages.find(page => page.tabId === source)

  async function pick() {
    setPicking(true)
    setFailure(false)
    try {
      const picked = await onPick()
      if (picked?.tabId) setSource(picked.tabId)
    } catch (error) {
      if (errorCode(error) === 'STALE_SESSION') onExpired()
      else setFailure(true)
    } finally { setPicking(false) }
  }

  return <>
    {item.name && <bdi>{item.name}</bdi>}
    {item.image && <label className="inbox-check"><input type="checkbox" checked={attach} disabled={locked}
      onChange={event => setAttach(event.target.checked)}/>{t.attach}</label>}
    {attach && item.image && item.file ? <ImageCapture file={item.file} format={item.image} locked={locked} t={t} onSave={onSave}/> : <>
      <label>{t.source}<select autoFocus={!!item.name} value={verified ? current?.tabId ?? '' : ''} disabled={locked || picking}
        onChange={event => { setSource(event.target.value); setFailure(false) }}>
        <option value="">{t.choose}</option>
        {verified && pages.map((page, index) => page.tabId && <option key={page.tabId} value={page.tabId}>{index + 1}. {page.breadcrumbs[0]}</option>)}
      </select></label>
      <button disabled={locked || picking} onClick={() => void pick()}>{t.pick}</button>
      {failure && <p role="alert">{t.sourceFailed}</p>}
      {!item.name && <form className="inbox-fields" onSubmit={event => {
        event.preventDefault()
        if (!locked && !picking) setQuery(name)
      }}>
        <label>{t.name}<input value={name} autoFocus onChange={event => setName(event.target.value)} disabled={locked || picking}/></label>
        <button disabled={locked || picking || !name.trim()}>{t.reload}</button>
      </form>}
      {verified && current?.tabId && query && query === name && !picking && <SourceOptions
        key={JSON.stringify([verification, current.tabId, current.cursor, query])} {...{ session, name: query, t, locked, onExpired, onSave }}
        tabId={current.tabId} kind={item.kind}/>}
    </>}
  </>
}

function SourceOptions({ session, tabId, name, kind, t, locked, onExpired, onSave }:
  Pick<Props, 'session' | 't' | 'locked' | 'onExpired' | 'onSave'> & { tabId: string; name: string; kind: Entry['kind'] }) {
  const [entries, setEntries] = useState<SourceEntry[]>()
  const [failed, setFailed] = useState(false)
  const [value, setValue] = useState('')
  const [retry, setRetry] = useState(0)
  useEffect(() => {
    let live = true
    void inboxSources(session, tabId, name, kind).then(next => {
      if (live) setEntries(next)
    }).catch(error => {
      if (!live) return
      if (errorCode(error) === 'STALE_SESSION') onExpired()
      else setFailed(true)
    })
    return () => { live = false }
  }, [session, tabId, name, kind, onExpired, retry])

  if (failed) return <><p role="alert">{t.sourceFailed}</p><button disabled={locked} onClick={() => {
    setFailed(false); setRetry(count => count + 1)
  }}>{t.reload}</button></>
  if (!entries) return <p role="status">{t.sourceLoading}</p>
  if (!entries.length) return <p role="status">{t.sourceEmpty}</p>
  const selected = entries.find(entry => entry.id === value)
  return <>
    <label>{t.sourcePath}<select value={value} disabled={locked} onChange={event => setValue(event.target.value)}>
      <option value="">{t.choose}</option>
      {entries.map(entry => <option value={entry.id} key={entry.id}>{entry.path.join(' / ')}</option>)}
    </select></label>
    {selected && <bdi>{selected.path.join(' / ')}</bdi>}
    <button className="primary" disabled={!selected || locked}
      onClick={() => { if (selected) onSave({ op: 'source', tabId, recordId: selected.id }) }}>{t.add}</button>
  </>
}

function ImageCapture({ file, format, t, locked, onSave }:
  Pick<Props, 't' | 'locked' | 'onSave'> & { file: File; format: 'png' | 'jpeg' }) {
  const [content, setContent] = useState<string>()
  const [decoded, setDecoded] = useState(false)
  useEffect(() => {
    if (file.size > 6 * 1024 * 1024) { setContent(''); return }
    const reader = new FileReader()
    reader.onload = () => {
      const bytes = typeof reader.result === 'string' ? reader.result.split(',')[1] ?? '' : ''
      setContent(fitsImage(bytes, format) ? bytes : '')
    }
    reader.onerror = () => setContent('')
    reader.readAsDataURL(file)
    return () => { reader.onload = reader.onerror = null; reader.abort() }
  }, [file, format])
  if (content === undefined) return <p role="status">{t.sourceLoading}</p>
  if (!content) return <p role="alert">{t.imageFailed}</p>
  return <>
    <img alt={file.name} className="inbox-image" src={`data:image/${format};base64,${content}`}
      onLoad={() => setDecoded(true)} onError={() => { setDecoded(false); setContent('') }}/>
    <button className="primary" disabled={!decoded || locked} onClick={() => onSave({ op: 'capture', format, content })}>{t.add}</button>
  </>
}
