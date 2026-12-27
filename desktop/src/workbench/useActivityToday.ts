import { useLayoutEffect, useRef, useState } from 'react'
import { readActivityToday, type ActivityScope } from '../bridge/hubActivity'
import { errorCode } from '../bridge/errors'

type Status = { scope: ActivityScope; today?: string; checking: boolean; error?: string }

function nextCheck() {
  const now = new Date()
  const midnight = new Date(now)
  midnight.setHours(24, 0, 0, 0)
  // 正常跨午夜立即复核。设备时区或时钟被修改时，前台最多一分钟再次核实。
  return Math.min(60_000, Math.max(100, midnight.getTime() - now.getTime() + 50))
}

export function useActivityToday(session: string, scope: ActivityScope, enabled: boolean) {
  const [status, setStatus] = useState<Status>()
  const request = useRef<(() => Promise<string | undefined>) | undefined>(undefined)

  useLayoutEffect(() => {
    if (!enabled) return
    let token = 0
    let active = true
    let timer: number | undefined

    async function check() {
      const version = ++token
      setStatus(previous => ({ scope, checking: true, today: previous?.scope === scope ? previous.today : undefined }))
      try {
        const { today } = await readActivityToday(session, scope)
        if (!active || version !== token) return
        setStatus({ scope, today, checking: false })
        return today
      } catch (error) {
        if (active && version === token) {
          setStatus({ scope, checking: false, error: String(errorCode(error) ?? 'DATE_UNAVAILABLE') })
        }
        return undefined
      }
    }

    function schedule() {
      window.clearTimeout(timer)
      if (document.visibilityState === 'hidden') return
      timer = window.setTimeout(() => {
        void check()
        schedule()
      }, nextCheck())
    }

    function resume() {
      schedule()
      if (document.visibilityState !== 'hidden') void check()
    }

    request.current = check
    window.addEventListener('focus', resume)
    document.addEventListener('visibilitychange', resume)
    resume()
    return () => {
      active = false
      request.current = undefined
      window.clearTimeout(timer)
      window.removeEventListener('focus', resume)
      document.removeEventListener('visibilitychange', resume)
    }
  }, [session, scope, enabled])

  const reported = enabled && status?.scope === scope ? status : undefined
  return {
    today: reported?.today ?? '',
    checking: enabled && (reported?.checking ?? true),
    error: reported?.error,
    verify: async () => request.current?.(),
  }
}
