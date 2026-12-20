import { useEffect, useState } from 'react'
import { errorCode } from '../bridge/errors'
import type { FolderPage } from '../bridge/folder'
import type { Drawing } from '../bridge/graph'
import { readInboxDestination, type InboxEdit } from '../bridge/inbox'
import { readOverview, type Canvas } from '../bridge/overview'
import { canWrite, sharing } from '../bridge/sharing'
import type { Words } from './copy'

export type InboxDestination = { tabId: string; canvasId: string; parent?: string }

type Props = {
  destination?: InboxDestination
  session: string; t: Words; pages: FolderPage[]; ids: string[]; locked: boolean; verification: number; verified: boolean
  onSave: (edit: InboxEdit) => Promise<boolean>; onExpired: () => void
}

export function ReferenceTarget({ pages, verification, verified, destination, ...props }: Props) {
  const [root, setRoot] = useState(destination?.tabId ?? '')
  const [canvas, setCanvas] = useState(destination?.canvasId ?? '')
  const [parent, setParent] = useState(destination?.parent ?? '')
  const page = pages.find(page => page.tabId === root)
  return <>
    <p className="inbox-note">{props.t.referencesNote}</p>
    <label>{props.t.project}<select value={verified ? page?.tabId ?? '' : ''} autoFocus disabled={props.locked}
      onChange={event => { setRoot(event.target.value); setCanvas(''); setParent('') }}>
      <option value="">{props.t.choose}</option>
      {verified && pages.map((option, index) => option.tabId && <option key={option.tabId} value={option.tabId}>{index + 1}. {option.breadcrumbs[0]}</option>)}
    </select></label>
    {!pages.some(option => option.tabId) && <p>{props.t.noRoots}</p>}
    {verified && page && <CanvasTarget key={JSON.stringify([verification, page.cursor])} {...props}
      {...{ canvas, parent, setParent }} cursor={page.cursor} setCanvas={next => { setCanvas(next); setParent('') }}/>}
  </>
}

type DestinationProps = Omit<Props, 'pages' | 'verification' | 'verified'> & {
  cursor: string; parent: string; setParent: (next: string) => void
}
function CanvasTarget({ session, cursor, t, locked, onExpired, canvas, setCanvas, ...props }:
  DestinationProps & { canvas: string; setCanvas: (next: string) => void }) {
  const [canvases, setCanvases] = useState<Canvas[]>()
  const [failed, setFailed] = useState(false)
  const [retry, setRetry] = useState(0)

  useEffect(() => {
    let current = true
    void readOverview(session, cursor).then(result => {
      if (result?.version !== 1) throw { code: 'UNSUPPORTED_VERSION' }
      if (current) setCanvases(result.canvases)
    }).catch(error => {
      if (!current) return
      if (errorCode(error) === 'STALE_SESSION') onExpired()
      else setFailed(true)
    })
    return () => { current = false }
  }, [session, cursor, onExpired, retry])

  if (failed) return <><p role="alert">{t.targetFailed}</p><button disabled={locked} onClick={() => {
    setFailed(false); setCanvases(undefined); setRetry(count => count + 1)
  }}>{t.reload}</button></>
  if (!canvases) return <p role="status">{t.loadingTarget}</p>
  if (!canvases.length) return <p role="status">{t.noCanvas}</p>
  const selectedCanvas = canvases.find(option => option.id === canvas)
  return <>
    <label>{t.canvas}<select value={selectedCanvas?.id ?? ''} disabled={locked} onChange={event => setCanvas(event.target.value)}>
      <option value="">{t.choose}</option>
      {canvases.map(option => <option value={option.id} key={option.id}>{option.name}</option>)}
    </select></label>
    {selectedCanvas && <TopicTarget key={canvas} {...{ session, cursor, t, locked, onExpired }} {...props} canvasId={canvas}/>}
  </>
}

function TopicTarget({ session, cursor, canvasId, t, ids, locked, onExpired, onSave, parent, setParent }:
  DestinationProps & { canvasId: string }) {
  const [target, setTarget] = useState<{ drawing: Drawing; generation?: string; writable: boolean }>()
  const [failed, setFailed] = useState(false)
  const [retry, setRetry] = useState(0)
  const [saving, setSaving] = useState(false)

  useEffect(() => {
    let current = true
    void Promise.all([readInboxDestination(session, cursor, canvasId), sharing(session, cursor, { type: 'status' })])
      .then(([drawing, lease]) => {
        if (current) setTarget({ drawing, generation: lease.generation ?? undefined, writable: drawing.canSave && canWrite(lease) })
      }).catch(error => {
        if (!current) return
        if (errorCode(error) === 'STALE_SESSION') onExpired()
        else setFailed(true)
      })
    return () => { current = false }
  }, [session, cursor, canvasId, retry, onExpired])

  function reload() {
    setFailed(false)
    setTarget(undefined)
    setRetry(count => count + 1)
  }

  if (failed) return <><p role="alert">{t.targetFailed}</p><button disabled={locked} onClick={reload}>{t.reload}</button></>
  if (!target) return <p role="status">{t.loadingTarget}</p>
  if (!target.writable) return <p role="status">{t.targetReadOnly}</p>
  const topics = target.drawing.nodes.filter(node => node.kind === 'topic' && node.state === 'ready' && node.label)
  const missing = !!parent && !topics.some(node => node.id === parent)
  return <>
    <label>{t.topic}<select value={missing ? '' : parent} disabled={locked || saving} onChange={event => setParent(event.target.value)}>
      <option value="">{t.canvasRoot}</option>
      {topics.map((topic, index) => <option key={topic.id} value={topic.id}>{index + 1}. {topic.label}</option>)}
    </select></label>
    {missing && <p role="alert">{t.targetFailed} <button disabled={locked} onClick={() => setParent('')}>{t.canvasRoot}</button></p>}
    <button className="primary" disabled={locked || saving || missing || !ids.length} onClick={async () => {
      setSaving(true)
      const saved = await onSave({ op: 'reference', ids, cursor, canvasId, graphRevision: target.drawing.revision,
        ...(parent ? { parent } : {}), ...(target.generation ? { generation: target.generation } : {}) })
      if (!saved) reload()
      setSaving(false)
    }}>{t.referenceSave}</button>
  </>
}
