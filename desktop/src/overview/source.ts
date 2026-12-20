import { useEffect, useRef, useState } from 'react'
import { readCatalog, watchCatalog, type Catalog } from '../bridge/catalog'
import { errorCode } from '../bridge/errors'
import type { FolderPage } from '../bridge/folder'
import { readOverview, type OverviewState } from '../bridge/overview'
import { watchScanIntent } from '../bridge/tasks'

type Notice = 'preferencesError' | 'saveError' | 'canvasError' | 'canvasSelectedError' | 'stale' | 'denied' | 'nameError' | 'limit'
type Scope = Pick<FolderPage, 'cursor' | 'layoutKey' | 'tabId'>

function matches(event: Event, layoutKey?: string) {
  const change = (event as CustomEvent).detail
  if (!change || (change.layoutKey && change.layoutKey !== layoutKey)) return null
  return change as { kind: string; tabId?: string }
}

export function useDirectoryCatalog(session: string, { cursor, layoutKey }: Scope, onExpired: () => void) {
  const expired = useRef(onExpired)
  expired.current = onExpired
  const [catalog, setCatalog] = useState<Catalog>()
  const [issue, setIssue] = useState<'catalogError' | 'catalogLimit' | 'catalogCancelled'>()
  const refresh = useRef<() => void>(() => {})

  useEffect(() => {
    let live = true
    let running = false
    let requested = false
    let epoch = 0
    let known: string | undefined
    let retriedCancel = false
    let stoppedByUser = false
    let lastIntentRevision = -1n
    setCatalog(undefined)
    setIssue(undefined)

    async function load() {
      if (!live || stoppedByUser) return
      if (running) { requested = true; return }
      running = true
      const current = epoch
      try {
        const next = await readCatalog(session, cursor, known)
        if (!live || current !== epoch) return
        if (next) {
          known = next.revision
          setCatalog(next)
        }
        setIssue(undefined)
        retriedCancel = false
      } catch (reason) {
        if (!live || current !== epoch) return
        known = undefined
        const code = errorCode(reason)
        if (code === 'TASK_CANCELLED') {
          stopScan()
          return
        }
        if (code === 'CANCELLED' && !retriedCancel) {
          retriedCancel = true
          requested = true
          return
        }
        setCatalog(undefined)
        if (code === 'STALE_SESSION') expired.current()
        else setIssue(code === 'CATALOG_LIMIT' ? 'catalogLimit' : 'catalogError')
      } finally {
        running = false
        if (requested) {
          requested = false
          void load()
        }
      }
    }

    function stopScan() {
      epoch++
      known = undefined
      requested = false
      stoppedByUser = true
      setIssue('catalogCancelled')
    }

    function invalidate() {
      epoch++
      known = undefined
      retriedCancel = false
      setCatalog(undefined)
      setIssue(stoppedByUser ? 'catalogCancelled' : undefined)
      void load()
    }

    refresh.current = () => {
      stoppedByUser = false
      invalidate()
    }
    function remote(event: Event) {
      const change = matches(event, layoutKey)
      if (change?.kind === 'rules' || change?.kind === 'project') invalidate()
    }
    const stop = watchCatalog(session, cursor, () => { void load() })
    const stopWatchingIntent = watchScanIntent(session, cursor, (intent, revision) => {
      if (revision <= lastIntentRevision) return
      lastIntentRevision = revision
      if (intent === 'cancelled') {
        stopScan()
        return
      }
      const needsRead = stoppedByUser || running
      // 新扫描已获宿主确认，之前的目录读取可能仍返回老任务的取消错误。
      epoch++
      stoppedByUser = false
      retriedCancel = false
      setIssue(undefined)
      if (needsRead) void load()
    })
    window.addEventListener('folderweave-change', remote)
    void Promise.resolve().then(load)
    return () => {
      live = false
      refresh.current = () => {}
      stop()
      stopWatchingIntent()
      window.removeEventListener('folderweave-change', remote)
    }
  }, [cursor, layoutKey, session])

  return { catalog, issue, retry: () => refresh.current() }
}

export function useOverviewState(session: string, { cursor, layoutKey, tabId }: Scope, onExpired: () => void, editingGraph = false) {
  // 画布独立监听授权变化，总览等编辑结束后再切换，避免卸载草稿。
  const editing = useRef(editingGraph)
  editing.current = editingGraph
  const deferred = useRef(false)
  const expired = useRef(onExpired)
  expired.current = onExpired
  const [state, setState] = useState<OverviewState>()
  const [pending, setPending] = useState(true)
  const [notice, setNotice] = useState<Notice>()
  const run = useRef<{
    reload: () => void
    mutate: (task: (accept: (next: OverviewState) => boolean) => Promise<void>, failure: Notice) => Promise<void>
  } | undefined>(undefined)

  useEffect(() => {
    let live = true
    let running = false
    let requested = false
    let epoch = 0
    setState(undefined)

    async function start(task: (accept: (next: OverviewState) => boolean) => Promise<void>, failure: Notice, reload = false) {
      if (!live || running) {
        if (live && reload) requested = true
        return
      }
      running = true
      setPending(true)
      setNotice(undefined)
      const current = epoch
      const active = () => live && current === epoch
      try {
        await task(next => {
          if (!active()) return false
          if (next.version !== 1) throw { code: 'UNSUPPORTED_VERSION' }
          if (editing.current) { deferred.current = true; return false }
          setState(next)
          return true
        })
      } catch (reason) {
        if (active()) {
          const code = errorCode(reason)
          if (code === 'STALE_SESSION') expired.current()
          else if (code === 'STALE_REVISION' || code === 'STALE_PAGE' || code === 'STORAGE_CHANGED') setNotice('stale')
          else if (code === 'READ_ONLY' || code === 'GRANT_LOST') setNotice('denied')
          else if (code === 'INVALID_NAME') setNotice('nameError')
          else if (code === 'CANVAS_LIMIT') setNotice('limit')
          else if (code === 'CANVAS_SELECTION_FAILED') setNotice('canvasSelectedError')
          else setNotice(failure)
        }
      } finally {
        running = false
        if (live) {
          if (requested) { requested = false; reloadState() }
          else setPending(false)
        }
      }
    }

    function reloadState() {
      void start(async accept => { accept(await readOverview(session, cursor)) }, 'preferencesError', true)
    }

    function remote(event: Event) {
      const change = matches(event, layoutKey)
      if (!change || (tabId && tabId === change.tabId)) return
      if (change.kind === 'overview' || change.kind === 'project' || change.kind === 'sharing') {
        if (editing.current) { deferred.current = true; return }
        if (change.kind === 'project') {
          epoch++
          setState(undefined)
        }
        reloadState()
      }
    }

    run.current = { reload: reloadState, mutate: start }
    window.addEventListener('folderweave-change', remote)
    reloadState()
    return () => {
      live = false
      run.current = undefined
      window.removeEventListener('folderweave-change', remote)
    }
  }, [cursor, layoutKey, session, tabId])

  useEffect(() => {
    if (!editingGraph && deferred.current) {
      deferred.current = false
      run.current?.reload()
    }
  }, [editingGraph])

  return {
    state, pending, notice, reload: () => run.current?.reload(),
    mutate: (task: (accept: (next: OverviewState) => boolean) => Promise<void>, failure: Notice) => run.current?.mutate(task, failure),
  }
}
