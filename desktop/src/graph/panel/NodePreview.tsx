import { useEffect, useState } from 'react'
import { errorCode } from '../../bridge/errors'
import { readGraphThumbnail, type GraphNode } from '../../bridge/graph'
import { graphCaptureImage } from '../Appearance'
import type { GraphCopy } from '../copy'
import { RichText } from '../richText'
import type { PanelCopy } from './copy'

type Scope = Parameters<typeof readGraphThumbnail>[0]
type PreviewResult = { state: 'empty' | 'loading' | 'error' } | { state: 'ready'; url: string }

export function NodePreview({ node, scope, revision, p, t }: {
  node: GraphNode; scope?: Scope; revision: string; p: PanelCopy; t: GraphCopy
}) {
  if (node.state !== 'ready') return <p role="status">{node.state === 'unavailable' ? t.unavailable : t.placeholder}</p>
  const image = graphCaptureImage(node)
  if (image) return <AttachmentPreview key={JSON.stringify([node.id, revision])} image={image} label={node.label ?? ''} error={p.previewError}/>
  if (node.capture?.format === 'png' || node.capture?.format === 'jpeg') return <p role="alert">{p.previewError}</p>
  if (node.capture?.format === 'rich') return <RichText content={node.capture.content}/>
  if (node.capture) return <pre className="fw-graph-preview-text">{node.capture.content}</pre>
  if (scope && !node.capture && (node.kind === 'file' || node.kind === 'fileReference' || node.kind === 'image')
      && /\.(?:png|jpe?g)$/i.test(node.label ?? '')) {
    return <SourcePreview key={JSON.stringify([scope.session, scope.cursor, scope.canvasId, node.id, revision])}
      {...{ scope, node, revision, p, t }}/>
  }
  return <p role="status">{p.noPreview}</p>
}

function AttachmentPreview({ image, label, error }: { image: string; label: string; error: string }) {
  const [failed, setFailed] = useState(false)
  if (failed) return <p role="alert">{error}</p>
  return <img className="fw-graph-preview-image" src={image} alt={label} draggable={false} onError={() => setFailed(true)}/>
}

function SourcePreview({ scope, node, revision, p, t }: {
  scope: Scope; node: GraphNode; revision: string; p: PanelCopy; t: GraphCopy
}) {
  const { session, cursor, canvasId } = scope
  const { id } = node
  const [result, setResult] = useState<PreviewResult>({ state: 'loading' })
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    let live = true
    void Promise.resolve().then(async () => {
      if (!live) return
      const url = await readGraphThumbnail({ session, cursor, canvasId }, id, revision)
      if (!live) return
      setResult(url && /^data:image\/(png|jpeg);base64,[A-Za-z0-9+/]+={0,2}$/.test(url)
        ? { state: 'ready', url } : { state: 'empty' })
    }).catch(reason => {
      if (!live) return
      const code = errorCode(reason)
      setResult({ state: code === 'STALE_SESSION' || code === 'STALE_PAGE' || code === 'STALE_REVISION' || code === 'SOURCE_CHANGED'
        ? 'empty' : 'error' })
    })
    return () => { live = false }
  }, [session, cursor, canvasId, id, revision, attempt])

  if (result.state === 'ready') return <img className="fw-graph-preview-image" alt={node.label ?? ''} src={result.url}
    draggable={false} onError={() => setResult({ state: 'error' })}/>
  if (result.state === 'loading') return <p role="status">{p.loadingPreview}</p>
  if (result.state === 'error') return <div className="fw-graph-preview-error" role="alert">{p.previewError}
    <button type="button" onClick={() => { setResult({ state: 'loading' }); setAttempt(count => count + 1) }}>{t.retry}</button>
  </div>
  return <p role="status">{p.noPreview}</p>
}
