import { useCallback, useLayoutEffect, useRef, useState } from 'react'
import { cancelHubSearch, resolveHit, searchHub, type SearchReply, type SearchHit, type SearchKind } from '../bridge/hubSearch'
import { errorCode } from '../bridge/errors'

// 工作空间暂停与恢复由旧检索控制入口广播，统一检索结果和跳转票据必须同时失效。
export function watchSearchChanges(changed: () => void) {
  const events = ['folderweave-search', 'folderweave-hub-search-changed']
  for (const event of events) window.addEventListener(event, changed)
  return () => { for (const event of events) window.removeEventListener(event, changed) }
}

export type RefreshWorkspace = (current: () => boolean) => Promise<boolean>
type Job = { id: string; done: boolean }
type Result = { view?: SearchReply; error?: string; pending?: boolean; resolving?: boolean }
export function useHubSearch(session: string, spaceId: string, revision: number, open: boolean,
  expression: string, kind?: SearchKind) {
  const job = useRef<Job | undefined>(undefined)
  const refresh = useRef<symbol | undefined>(undefined)
  const [result, setResult] = useState<Result>({})
  const [attempt, setAttempt] = useState(0)
  const timer = useRef<number | undefined>(undefined)
  const cancel = useCallback((error?: string) => {
    window.clearTimeout(timer.current)
    refresh.current = undefined
    const current = job.current
    job.current = undefined
    if (current) void cancelHubSearch(session, current.id).catch(() => {})
    if (error) setResult({ error })
  }, [session])
  useLayoutEffect(() => {
    const changed = () => cancel('CHANGED')
    const unwatch = watchSearchChanges(changed)
    window.addEventListener('folderweave-hub-roots-changed', changed)
    return () => {
      cancel()
      unwatch()
      window.removeEventListener('folderweave-hub-roots-changed', changed)
    }
  }, [cancel, spaceId, revision])
  useLayoutEffect(() => {
    if (!open || !expression.trim()) {
      cancel()
      setResult({})
      return
    }
    // 完成的同范围任务交给下一次检索接管，保留宿主的暖索引。未完成的一律取消。
    if (job.current && !job.current.done) cancel()
    setResult({ pending: true })
    timer.current = window.setTimeout(() => {
      const current = { id: crypto.randomUUID(), done: false }
      job.current = current
      void searchHub(session, { spaceId, expectedRevision: revision, jobId: current.id, expression, kind })
        .then(view => {
          if (job.current !== current) return
          current.done = true
          setResult({ view })
        }).catch(err => {
          if (job.current === current) cancel(String(errorCode(err) ?? 'FAILED'))
        })
    }, 150)
    return () => {
      refresh.current = undefined
      window.clearTimeout(timer.current)
    }
  }, [open, session, spaceId, revision, kind, expression, attempt, cancel])

  // 关闭面板、切词或跨窗失效后，不得把晚到的工作台数据写回编辑中的页面。
  const refreshAndRetry = async (read: RefreshWorkspace) => {
    if (refresh.current) return
    const ticket = Symbol()
    refresh.current = ticket
    setResult({ pending: true })
    const current = () => refresh.current === ticket
    const loaded = await read(current)
    if (!current()) return
    refresh.current = undefined
    if (loaded) setAttempt(n => n + 1)
    else setResult({ error: result.error })
  }

  const resolve = async (hit: SearchHit, run: (target: SearchHit) => void) => {
    const ticket = job.current
    if (!ticket?.done || result.resolving || !result.view?.hits.includes(hit) || result.view.jobId !== ticket.id) return
    ticket.done = false
    setResult({ view: result.view, resolving: true })
    try {
      const resolved = await resolveHit(session, result.view, hit)
      if (job.current !== ticket) return
      ticket.done = true
      setResult({ view: result.view })
      run(resolved)
    } catch (err) {
      if (job.current === ticket) cancel(String(errorCode(err) ?? 'FAILED'))
    }
  }
  return { ...result, resolve, refreshAndRetry, cancel: () => cancel('CANCELLED'), retry: () => setAttempt(n => n + 1) }
}
