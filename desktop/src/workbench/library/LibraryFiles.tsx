import { useEffect, useState } from 'react'
import { Paperclip, RefreshCw } from 'lucide-react'
import { errorCode } from '../../bridge/errors'
import type { HubLibraryItem } from '../../bridge/hub'
import { librarySources, type LibrarySources } from '../../bridge/libraryImport'
import { importError } from './importModel'

type Props = {
  item: HubLibraryItem; session: string; spaceId: string; revision: number; readOnly: boolean; zh: boolean
  attach: () => void; changeMode: (mode: HubLibraryItem['storageMode']) => void; stale: () => void; expired: () => void
}

export function LibraryFiles({ item, session, spaceId, revision, readOnly, zh, attach, changeMode, stale, expired }: Props) {
  const [status, setStatus] = useState<LibrarySources>()
  const [failure, setFailure] = useState('')
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    let active = true
    setFailure('')
    setStatus(undefined)
    void librarySources(session, { spaceId, expectedRevision: revision, itemId: item.id }).then(reply => {
      if (active) setStatus(reply)
    }, error => {
      if (!active) return
      const code = String(errorCode(error) ?? 'UNKNOWN')
      if (code === 'STALE_SESSION') expired()
      if (code === 'STALE_REVISION') stale()
      setFailure(code)
    })
    return () => { active = false }
  }, [session, spaceId, revision, item.id, attempt])
  const refresh = <button type="button" className="hub-btn" onClick={() => setAttempt(n => n + 1)}>
    <RefreshCw size={13}/>{zh ? '核对来源' : 'Check sources'}</button>
  if (failure) return <div className="library-files"><div role="alert">{importError(failure, zh)}</div>{refresh}</div>
  if (!status) return <div className="library-files" role="status">{zh ? '正在核对来源…' : 'Checking sources…'}</div>
  if (!status.sources.length && !status.managed) return <div className="library-files">
    <div className="library-toolbar">
      <span><Paperclip size={13} /> {item.attachedFileName || (zh ? '这条记录没有文件' : 'No file attached')}</span>
      <button type="button" className="hub-btn" disabled={readOnly} onClick={attach}>{zh ? '附上文件…' : 'Attach file…'}</button>
    </div>
    <label>{zh ? '存储方式' : 'Storage'}
      <select className="hub-select" disabled={readOnly} value={item.storageMode}
        onChange={e => changeMode(e.target.value as HubLibraryItem['storageMode'])}>
        <option value="reference">{zh ? '引用（原文件不动）' : 'Reference'}</option>
        <option value="managed_copy">{zh ? '托管副本' : 'Managed copy'}</option>
      </select>
    </label>
  </div>
  function location(file: LibrarySources['sources'][number], index: number) {
    return <li key={index}><span>{[file.rootName, ...file.relPath].join(' / ')}</span>
      <strong data-status={file.status}>{{ current: zh ? '未变化' : 'Unchanged', changed: zh ? '已变化' : 'Changed',
        missing: zh ? '失联' : 'Unavailable' }[file.status]}</strong></li>
  }
  return <section className="library-files">
    <div className="library-toolbar"><strong>{zh ? '来源' : 'Sources'} ({status.sources.length})</strong>{refresh}</div>
    <ul>{status.sources.map(location)}</ul>
    {status.managed ? <><strong>{zh ? '托管副本' : 'Managed copy'}</strong><ul>{location(status.managed, 0)}</ul></>
      : <span>{zh ? '仅引用 · 未复制原件' : 'Reference only · original not copied'}</span>}
  </section>
}
