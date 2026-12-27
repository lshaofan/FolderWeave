import { useCallback, useEffect, useMemo, useState } from 'react'
import { formatIsoDate, parseIsoDate } from './lunarCalendar'

function localClock(now: Date) {
  return { todayIso: formatIsoDate(now), hour: now.getHours() }
}

export function useLocalToday() {
  const [clock, setClock] = useState(() => localClock(new Date()))
  const today = useMemo(() => parseIsoDate(clock.todayIso), [clock.todayIso])

  const refreshToday = useCallback((now = new Date()) => {
    const next = localClock(now)
    setClock(previous => previous.todayIso === next.todayIso && previous.hour === next.hour ? previous : next)
    return next.todayIso
  }, [])

  useEffect(() => {
    let timer: number | undefined
    function refresh() {
      window.clearTimeout(timer)
      const now = new Date()
      refreshToday(now)
      const midnight = new Date(now)
      midnight.setHours(24, 0, 0, 0)
      // 午夜即时更新。系统休眠唤醒没有切换窗口时，也会由计时器重新读取本地时钟。
      timer = window.setTimeout(refresh, Math.min(midnight.getTime() - now.getTime(), 60_000))
    }
    refresh()
    window.addEventListener('focus', refresh)
    window.addEventListener('pageshow', refresh)
    document.addEventListener('visibilitychange', refresh)
    return () => {
      window.clearTimeout(timer)
      window.removeEventListener('focus', refresh)
      window.removeEventListener('pageshow', refresh)
      document.removeEventListener('visibilitychange', refresh)
    }
  }, [refreshToday])

  return { ...clock, today, refreshToday }
}
