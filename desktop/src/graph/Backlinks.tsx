import { ArrowUpRight } from 'lucide-react'
import { useGraphSearch, type GraphHit } from '../bridge/graphSearch'

type Origin = { tabId: string; canvasId: string; nodeId: string; revision: string }
export type BacklinkNavigation = { tabId: string; onJump: (hit: GraphHit) => void; onExpired: () => void }

const copy = {
  zh: { loading: '正在查找反向引用…', failed: '无法读取反向引用。', retry: '重新读取',
    empty: '当前工作空间没有反向引用。', truncated: '仅显示前 256 条反向引用。' },
  en: { loading: 'Finding backlinks…', failed: 'Could not read backlinks.', retry: 'Reload',
    empty: 'No backlinks in the current workspace.', truncated: 'Showing the first 256 backlinks.' },
}

export function Backlinks({ language, session, origin, navigation, disabled }: {
  language: 'zh' | 'en'; session: string; origin: Origin; navigation: BacklinkNavigation; disabled: boolean
}) {
  const t = copy[language]
  const { hits, truncated, loading, failed, retry } = useGraphSearch(session, '', navigation.onExpired, origin)
  if (loading) return <p role="status">{t.loading}</p>
  if (failed) return <div role="alert"><p>{t.failed}</p><button type="button" onClick={retry}>{t.retry}</button></div>
  if (!hits.length) return <p role="status">{t.empty}</p>
  return <>
    <ul className="fw-graph-backlinks fw-workspace-backlinks">{hits.map(hit =>
      <li key={JSON.stringify([hit.tabId, hit.canvasId, hit.revision, hit.nodeId, hit.edgeId])}>
        <button type="button" disabled={disabled} onClick={() => navigation.onJump(hit)}
          aria-label={hit.label} title={hit.detail}>
          <span><bdi>{hit.label}</bdi><small><bdi>{hit.detail}</bdi></small></span><ArrowUpRight aria-hidden="true"/>
        </button>
      </li>)}</ul>
    {truncated && <p role="status">{t.truncated}</p>}
  </>
}
