import { useEffect, useMemo, useState } from 'react'
import { standardReminders, type StandardReminder } from '../../bridge/standards'
import type { HubState } from '../../bridge/hub'
import { standardLabels } from './standardsModel'
import './standards.css'

type Props = { session: string; state: HubState; zh: boolean; open: (id: string) => void; stale: () => void }
export function StandardReminders({ session, state, zh, open, stale }: Props) {
  const [items, setItems] = useState<StandardReminder[]>([])
  const [retry, setRetry] = useState(0)
  const [failed, setFailed] = useState(false)
  const labels = useMemo(() => standardLabels(state.libraryItems), [state.libraryItems])
  useEffect(() => {
    let sequence = 0
    let timer: number | undefined
    const refresh = () => {
      if (document.hidden) return
      const attempt = ++sequence
      setFailed(false)
      window.clearTimeout(timer)
      const midnight = new Date()
      midnight.setHours(24, 0, 0, 0)
      timer = window.setTimeout(refresh, Math.max(1000, midnight.valueOf() - Date.now()))
      void standardReminders(session, { spaceId: state.spaceId, expectedRevision: state.revision }).then(reply => {
        if (sequence !== attempt) return
        const unique = new Map(reply.items.filter(r => labels.has(r.itemId)).map(r => [r.itemId, r]))
        setItems([...unique.values()])
      }, error => {
        if (sequence !== attempt) return
        setItems([])
        setFailed(true)
        if (error?.code === 'STALE_REVISION') stale()
      })
    }
    refresh()
    document.addEventListener('visibilitychange', refresh)
    window.addEventListener('focus', refresh)
    return () => {
      sequence++
      window.clearTimeout(timer)
      document.removeEventListener('visibilitychange', refresh)
      window.removeEventListener('focus', refresh)
    }
  }, [session, state.spaceId, state.revision, labels, retry])
  const title = zh ? '资料提醒' : 'Library reminders'
  if (!failed && !items.length) return null
  return <section className="standard-reminders" aria-label={title}>
    <strong>{title} · {items.length}</strong>
    {failed && <button className="hub-btn" onClick={() => setRetry(n => n + 1)}>{zh ? '未能核对，重试' : 'Could not check. Retry'}</button>}
    {items.map(item => {
      const reason = { superseded: zh ? '已被替代' : 'Superseded', obsolete: zh ? '已废止' : 'Obsolete',
        expiring: zh ? item.daysUntilExpiry + ' 天内失效' : 'Expires in ' + item.daysUntilExpiry + ' days',
        expired: zh ? '已失效' : 'Expired' }[item.reason]
      return <button className="hub-btn" key={item.itemId} onClick={() => open(item.itemId)}>
        <span>{labels.get(item.itemId)}</span><span>{reason} · {zh ? '影响 ' + item.impactCount + ' 项' : item.impactCount + ' references'}</span>
      </button>
    })}
  </section>
}
