import { useCallback, useEffect, useRef, useState } from 'react'
import { errorCode } from '../bridge/errors'
import { readTasks, watchTaskProgress, type TaskView } from '../bridge/tasks'

type Failure = 'readFailed' | 'actionFailed' | 'changed'

export function useTasks(session: string, cursor: string | undefined, onExpired: () => void) {
  const [view, setView] = useState<TaskView>()
  const [failure, setFailure] = useState<Failure>()
  const [busy, setBusy] = useState(false)
  const epoch = useRef(0)
  const reading = useRef<symbol | undefined>(undefined)
  const updating = useRef(false)
  const revision = useRef(-1n)
  const expired = useRef(onExpired)
  expired.current = onExpired

  const reload = useCallback(async () => {
    if (reading.current) return
    const ticket = Symbol()
    reading.current = ticket
    try {
      const next = await readTasks(session, cursor)
      if (reading.current !== ticket) return
      const nextRevision = BigInt(next.revision)
      if (nextRevision < revision.current) return
      revision.current = nextRevision
      setView(next)
      setFailure(current => current === 'readFailed' ? undefined : current)
    } catch (error) {
      if (reading.current !== ticket) return
      if (errorCode(error) === 'STALE_SESSION') expired.current()
      else {
        setView(undefined)
        setFailure('readFailed')
      }
    } finally {
      if (reading.current === ticket) reading.current = undefined
    }
  }, [session, cursor])

  useEffect(() => {
    let progressTimer: number | undefined
    let newestSequence = -1n
    const visible = () => document.visibilityState !== 'hidden'
    const refresh = () => { if (!updating.current && visible()) void reload() }
    const stop = cursor ? watchTaskProgress(cursor, sequence => {
      if (sequence <= revision.current || !visible()) return
      if (sequence > newestSequence) newestSequence = sequence
      if (progressTimer !== undefined) return
      progressTimer = window.setTimeout(() => {
        progressTimer = undefined
        if (newestSequence > revision.current) refresh()
      }, 250)
    }) : undefined
    void reload()
    const fallbackTimer = window.setInterval(refresh, 1500)
    window.addEventListener('focus', refresh)
    document.addEventListener('visibilitychange', refresh)
    return () => {
      clearInterval(fallbackTimer)
      clearTimeout(progressTimer)
      stop?.()
      window.removeEventListener('focus', refresh)
      document.removeEventListener('visibilitychange', refresh)
      reading.current = undefined
      epoch.current++
    }
  }, [cursor, reload])

  async function perform(operation: () => Promise<unknown>) {
    if (updating.current) return
    const current = epoch.current
    updating.current = true
    reading.current = undefined
    setBusy(true)
    setFailure(undefined)
    try {
      await operation()
    } catch (error) {
      if (epoch.current !== current) return
      switch (errorCode(error)) {
        case 'STALE_SESSION':
          expired.current()
          return
        case 'STALE_PAGE':
        case 'STALE_REVISION':
        case 'INVALID_TASK_ACTION':
          setFailure('changed')
          break
        default:
          setFailure('actionFailed')
      }
    } finally {
      if (epoch.current === current) {
        await reload()
        updating.current = false
        if (epoch.current === current) setBusy(false)
      }
    }
  }

  return { view, failure, busy, reload, perform }
}
