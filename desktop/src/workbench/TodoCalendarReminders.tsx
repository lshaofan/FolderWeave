import { useEffect, useState } from 'react'
import { readCalendarReminders, type CalendarReminder } from '../bridge/hubCalendar'

const systemNoticeKey = (spaceId: string) => `folderweave-calendar-system-notices:${spaceId}`

function systemNoticesEnabled(spaceId: string) {
  return typeof Notification !== 'undefined' && Notification.permission === 'granted' &&
    localStorage.getItem(systemNoticeKey(spaceId)) === 'enabled'
}

export function TodoCalendarNotificationSetting({ spaceId, language }: { spaceId: string; language: 'zh' | 'en' }) {
  const [enabled, setEnabled] = useState(() => systemNoticesEnabled(spaceId))
  const [blocked, setBlocked] = useState(false)
  const zh = language === 'zh'
  if (typeof Notification === 'undefined' || typeof Notification.requestPermission !== 'function') return null
  return <button type="button" className="hub-btn" aria-pressed={enabled} disabled={blocked}
    onClick={async () => {
      if (enabled) {
        localStorage.removeItem(systemNoticeKey(spaceId))
        setEnabled(false)
      } else {
        try {
          if (await Notification.requestPermission() !== 'granted') { setBlocked(true); return }
          localStorage.setItem(systemNoticeKey(spaceId), 'enabled')
          setEnabled(true)
        } catch {
          setBlocked(true)
        }
      }
    }}>{blocked ? (zh ? '系统通知不可用' : 'System notifications unavailable') : (zh ? '系统通知' : 'System notifications')}</button>
}

export function TodoCalendarReminders({ session, spaceId, enabled, language }: {
  session: string
  spaceId: string
  enabled: boolean
  language: 'zh' | 'en'
}) {
  const [notice, setNotice] = useState<{ missed: boolean; items: CalendarReminder[] }>()
  const zh = language === 'zh'

  useEffect(() => {
    if (!enabled) return
    let active = true
    let waiting = false
    let missed = true
    async function check() {
      if (waiting || document.visibilityState === 'hidden') return
      waiting = true
      try {
        const result = await readCalendarReminders(session, spaceId, missed)
        if (!active) return
        missed = false
        if (result.items.length) {
          if (!result.missed && !document.hidden && systemNoticesEnabled(spaceId)) {
            for (const item of result.items) {
              try { new Notification(item.title, { tag: item.deliveryKey }) } catch {
                // WebView 不允许系统通知时仍显示应用内提醒。
              }
            }
          }
          setNotice(previous => previous ? {
            missed: previous.missed || result.missed,
            items: [...previous.items, ...result.items].slice(-20),
          } : result)
        }
      } catch {
        // 工作区切换或只读状态不产生提醒，下一次前台复核会重新核对授权。
      } finally {
        waiting = false
      }
    }
    const initial = window.setTimeout(() => void check(), 3000)
    const timer = window.setInterval(() => void check(), 30_000)
    window.addEventListener('focus', check)
    document.addEventListener('visibilitychange', check)
    return () => {
      active = false
      window.clearTimeout(initial)
      window.clearInterval(timer)
      window.removeEventListener('focus', check)
      document.removeEventListener('visibilitychange', check)
    }
  }, [enabled, session, spaceId])

  if (!enabled || !notice) return null
  return <aside className="hub-card" style={{ padding: 8, maxHeight: "28vh", overflow: "auto", flexShrink: 0, overflowWrap: "anywhere" }}>
    <div role="status">
      <strong>{notice.missed ? (zh ? '错过的日历提醒' : 'Missed calendar reminders') : (zh ? '日历提醒' : 'Calendar reminders')}</strong>
      <ul>{notice.items.map(item => <li key={item.deliveryKey}>{item.title}</li>)}</ul>
    </div>
    <button type="button" className="hub-btn" onClick={() => setNotice(undefined)}>{zh ? '关闭提醒' : 'Dismiss reminders'}</button>
  </aside>
}
