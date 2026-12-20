import { useRecordTags } from '../../bridge/useRecordTags'
import type { PanelCopy } from './copy'

type Source = { session: string; cursor: string; recordId: string }

export function NodeTags({ p, nodeTag, source, revision, onExpired }: {
  p: PanelCopy; nodeTag?: string; source?: Source; revision: string; onExpired?: () => void
}) {
  return <>
    {nodeTag && <TagGroup title={p.nodeTags} labels={[nodeTag]}/>}
    {source ? <SourceTags key={JSON.stringify([source.session, source.cursor, source.recordId, revision])}
      {...source} p={p} hasNodeTag={!!nodeTag} onExpired={onExpired}/> : !nodeTag && <p role="status">{p.noTags}</p>}
  </>
}

function SourceTags({ session, cursor, recordId, p, hasNodeTag, onExpired }: Source & {
  p: PanelCopy; hasNodeTag: boolean; onExpired?: () => void
}) {
  const { result } = useRecordTags(session, cursor, recordId, onExpired)
  if (result.state === 'loading') return <p role="status">{p.loadingTags}</p>
  if (result.state === 'error') return <p role="alert">{p.tagsError}</p>
  if (!hasNodeTag && !result.project.length && !result.space.length) return <p role="status">{p.noTags}</p>
  return <>
    {!!result.project.length && <TagGroup title={p.projectTags} labels={result.project}/>}
    {!!result.space.length && <TagGroup title={p.spaceTags} labels={result.space}/>}
  </>
}

function TagGroup({ title, labels }: { title: string; labels: string[] }) {
  return <section className="fw-graph-tag-group">
    <h4>{title}</h4>
    <ul aria-label={title}>{labels.map(label => <li key={label}><bdi>{label}</bdi></li>)}</ul>
  </section>
}
