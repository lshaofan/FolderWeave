import { ArrowUpRight } from 'lucide-react'
import { useDirectoryLinks } from '../../bridge/directoryLinks'
import type { GraphHit } from '../../bridge/graphSearch'
import type { Copy } from '../copy'
import type { InspectorCopy } from './copy'

export function EntryLinks({ session, tabId, recordId, revision, kind, p, t, onExpired, onJump }: {
  session: string; tabId: string; recordId: string; revision: string; kind: 'attachments' | 'backlinks'
  p: InspectorCopy; t: Copy; onExpired: () => void; onJump?: (hit: GraphHit) => void
}) {
  const result = useDirectoryLinks(session, { tabId, recordId, revision, kind }, onExpired)

  if (result.loading) return <p role="status">{p.loading}</p>
  if (result.failed) return <div className="ov-inspector-error" role="alert">
    {p.failed}<button type="button" onClick={result.retry}>{t.retry}</button>
  </div>
  if (!result.hits.length) return <p role="status">{kind === 'attachments' ? p.noAttachments : p.noBacklinks}</p>
  return <>
    <ul className="ov-inspector-links">
      {result.hits.map(hit => {
        const description = <div><bdi>{hit.label}</bdi>{hit.detail && <small><bdi>{hit.detail}</bdi></small>}</div>
        return <li key={JSON.stringify([hit.tabId, hit.canvasId, hit.nodeId, hit.edgeId])}>
          {onJump ? <button type="button" onClick={() => onJump(hit)}>
            {description}<ArrowUpRight aria-hidden="true"/>
          </button> : description}
        </li>
      })}
    </ul>
    {result.truncated && <p role="status">{p.truncated}</p>}
  </>
}
