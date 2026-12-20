import { useRecordTags } from '../../bridge/useRecordTags'
import type { Copy } from '../copy'
import type { InspectorCopy } from './copy'

const scopes = ['project', 'space'] as const
export function EntryTags({ session, cursor, recordId, t, p, onExpired }: {
  session: string; cursor: string; recordId: string; t: Copy; p: InspectorCopy; onExpired: () => void
}) {
  const { result, retry } = useRecordTags(session, cursor, recordId, onExpired)
  if (result.state === 'loading') return <p role="status">{p.loading}</p>
  if (result.state === 'error') return <div className="ov-inspector-error" role="alert">
    {p.failed}<button type="button" onClick={retry}>{t.retry}</button>
  </div>
  const groups = scopes.filter(scope => result[scope].length)
  if (!groups.length) return <p role="status">{p.noTags}</p>
  return <div className="ov-inspector-tags">{groups.map(scope =>
    <section key={scope}><h4>{p[scope]}</h4>
      <ul>{result[scope].map(name => <li key={name}><bdi>{name}</bdi></li>)}</ul>
    </section>
  )}</div>
}
