import { useEffect, useRef, useState } from 'react'
import { errorCode } from '../../bridge/errors'
import { readThumbnail } from '../../bridge/overview'
import type { Copy } from '../copy'
import type { DirectoryEntry } from '../directory'
import type { InspectorCopy } from './copy'

type Result = { state: 'loading' | 'failed' | 'empty' } | { state: 'ready'; url: string }

export function EntryPreview({ session, cursor, revision, entry, p, t, onExpired }: {
  session: string; cursor: string; revision: string; entry: DirectoryEntry
  p: InspectorCopy; t: Copy; onExpired: () => void
}) {
  const [result, setResult] = useState<Result>({ state: 'loading' })
  const [attempt, setAttempt] = useState(0)
  const expire = useRef(onExpired)
  expire.current = onExpired
  const { id, name } = entry

  useEffect(() => {
    let live = true
    void readThumbnail(session, cursor, id, revision).then(url => {
      if (!live) return
      setResult(url && /^data:image\/(?:png|jpeg);base64,[A-Za-z0-9+/]+={0,2}$/.test(url)
        ? { state: 'ready', url } : { state: 'empty' })
    }, reason => {
      if (!live) return
      setResult({ state: 'failed' })
      if (errorCode(reason) === 'STALE_SESSION') expire.current()
    })
    return () => { live = false }
  }, [session, cursor, revision, id, attempt])

  if (result.state === 'ready') return <img className="ov-inspector-preview" src={result.url} alt={name}
    draggable={false} onError={() => setResult({ state: 'failed' })}/>
  if (result.state === 'loading') return <p role="status">{p.loading}</p>
  if (result.state === 'failed') return <div className="ov-inspector-error" role="alert">
    {p.failed}<button type="button" onClick={() => { setResult({ state: 'loading' }); setAttempt(n => n + 1) }}>{t.retry}</button>
  </div>
  return <p role="status">{p.noPreview}</p>
}
