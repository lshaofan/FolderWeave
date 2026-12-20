import { useEffect, useRef, useState } from 'react'
import { errorCode } from '../bridge/errors'
import type { FolderPage } from '../bridge/folder'
import { applyGraph, cancelGraph, locateGraphNode, readGraph, type Drawing, type Edit, type GraphNode, type Location } from '../bridge/graph'
import { canWrite, sharing } from '../bridge/sharing'

type Notice = 'readError' | 'saveError' | 'stale' | 'sessionExpired' | 'pageExpired' | 'limit' |
  'invalid' | 'locateError' | 'sourceChanged' | 'readOnly' | 'savedRefreshError'
type View = {
  drawing?: Drawing; sources?: string; subscriptionId?: string; notice?: Notice
  pending: boolean; serial: number; needsPageRefresh?: boolean
}
type Operation = 'readError' | 'saveError' | 'locateError'
type Props = {
  session: string; page: FolderPage; pages: FolderPage[]; canvasId: string
  onBusy: (busy: boolean) => void
  onExpired: () => void
  onLocate: (target: Location, kind: GraphNode['kind']) => void | Promise<void>
  onLocationAdvanced?: (target: Location, previousCursor: string) => void
}
type Actions = {
  reload: () => void
  expire: () => void
  apply: (revision: string, edit: Edit, saved: () => void) => void
  locate: (node: GraphNode) => void
}

export function useGraph({ session, page, pages, canvasId, onBusy, onExpired, onLocate, onLocationAdvanced }: Props) {
  const { cursor, tabId } = page
  const [view, setView] = useState<View>({ pending: true, serial: 0 })
  const [obscured, setObscured] = useState(document.hidden)
  const [busy, setBusy] = useState(false)
  const [locating, setLocating] = useState(false)
  const actions = useRef<Actions | undefined>(undefined)
  const sources = JSON.stringify(pages.map(folder => [folder.tabId, folder.cursor]).sort())
  const runtime = useRef({ sources, pages, page, onBusy, onExpired, onLocate, onLocationAdvanced })
  runtime.current = { sources, pages, page, onBusy, onExpired, onLocate, onLocationAdvanced }

  useEffect(() => {
    const scope = { session, cursor, canvasId }
    const subscriptionId = crypto.randomUUID()
    let live = true
    let expired = false
    let visible = !document.hidden
    let blurred = false
    let refreshAfterSave = false
    let revision = 0
    let reading = false
    let writing = false
    let finding = false
    let queued = false
    let current: Drawing | undefined
    let currentSources = runtime.current.sources

    const accepts = (epoch: number, sourcesAtStart: string) =>
      live && !expired && visible && epoch === revision && sourcesAtStart === runtime.current.sources

    function publish(drawing: Drawing, sourcesAtStart: string, notice?: Notice) {
      current = drawing
      currentSources = sourcesAtStart
      setView({ drawing, sources: sourcesAtStart, subscriptionId, notice, pending: false, serial: revision })
    }

    function hide(pending: boolean, notice?: Notice, needsPageRefresh?: boolean) {
      revision++
      current = undefined
      setView({ notice, pending, serial: revision, needsPageRefresh })
    }

    function expire(saved = false) {
      if (expired || !live) return
      expired = true
      hide(false, saved ? 'savedRefreshError' : 'sessionExpired')
      runtime.current.onExpired()
    }

    function fail(reason: unknown, operation: Operation) {
      switch (errorCode(reason)) {
        case 'STALE_SESSION': expire(); break
        case 'STALE_PAGE': hide(false, 'pageExpired', true); break
        case 'STALE_REVISION': case 'STORAGE_CHANGED': hide(false, 'stale'); break
        case 'IDENTITY_CHANGED': case 'GRANT_LOST':
          hide(false, 'sourceChanged')
          break
        case 'READ_ONLY':
          if (current) publish({ ...current, canSave: false }, currentSources)
          else hide(false, 'readOnly')
          break
        case 'CANVAS_LIMIT': setView(previous => ({ ...previous, notice: 'limit' })); break
        case 'INVALID_PROJECT':
          if (operation === 'saveError') setView(previous => ({ ...previous, notice: 'invalid' }))
          else hide(false, operation)
          break
        default:
          if (operation === 'readError') hide(false, operation)
          else setView(previous => ({ ...previous, notice: operation }))
      }
    }

    function failRefresh(reason: unknown) {
      if (!refreshAfterSave) { fail(reason, 'readError'); return }
      const code = errorCode(reason)
      if (code === 'STALE_SESSION') expire(true)
      else hide(false, 'savedRefreshError', code === 'STALE_PAGE')
    }

    async function read() {
      if (!live || expired || !visible) return
      if (reading || writing) { queued = true; return }
      reading = true
      const epoch = revision, sourcesAtStart = runtime.current.sources
      try {
        const next = await readGraph(scope, subscriptionId)
        if (accepts(epoch, sourcesAtStart)) {
          refreshAfterSave = false
          publish(next, sourcesAtStart)
        }
      } catch (reason) {
        if (accepts(epoch, sourcesAtStart)) failRefresh(reason)
      } finally {
        reading = false
        if (!live) void cancelGraph(session, cursor, subscriptionId).catch(() => {})
        if (queued) { queued = false; void read() }
      }
    }

    function reload() {
      if (!live || expired || !visible) return
      hide(true)
      void read()
    }

    async function apply(expected: string, edit: Edit, saved: () => void) {
      if (!live || expired || writing || finding || !current?.canSave || expected !== current.revision) return
      const sourcesAtStart = runtime.current.sources
      if (currentSources !== sourcesAtStart) return
      const epoch = ++revision
      writing = true
      setBusy(true)
      runtime.current.onBusy(true)
      setView(previous => ({ ...previous, notice: undefined }))
      try {
        const lease = await sharing(session, cursor, { type: 'status' })
        if (!accepts(epoch, sourcesAtStart)) return
        if (!canWrite(lease)) throw { code: 'READ_ONLY' }
        const next = await applyGraph(scope, expected, lease.generation, edit)
        if (live && !expired) {
          if (accepts(epoch, sourcesAtStart)) {
            if (next) publish(next, sourcesAtStart)
            else hide(true)
          }
          saved()
          refreshAfterSave = true
          queued = true
        }
      } catch (reason) {
        if (accepts(epoch, sourcesAtStart)) fail(reason, 'saveError')
      } finally {
        writing = false
        if (live) {
          setBusy(false)
          runtime.current.onBusy(false)
          if (queued) { queued = false; void read() }
        }
      }
    }

    async function locate(node: GraphNode) {
      if (!live || expired || writing || finding || !current || currentSources !== runtime.current.sources) return
      const epoch = revision, sourcesAtStart = currentSources
      const cursors = new Map(runtime.current.pages.map(folder => [folder.tabId, folder.cursor]))
      finding = true
      setLocating(true)
      setView(previous => ({ ...previous, notice: undefined }))
      try {
        const next = await locateGraphNode(scope, node.id)
        const previousCursor = cursors.get(next.tabId)
        if (next.page?.tabId !== next.tabId || !previousCursor) throw { code: 'IDENTITY_CHANGED' }
        if (!accepts(epoch, sourcesAtStart)) {
          // 宿主已换发游标。迟到回执只用于对齐仍有授权的标签，避免跳转。
          if (previousCursor !== next.page.cursor) runtime.current.onLocationAdvanced?.(next, previousCursor)
          return
        }
        await runtime.current.onLocate(next, node.kind)
      } catch (reason) {
        if (accepts(epoch, sourcesAtStart)) fail(reason, 'locateError')
      } finally {
        finding = false
        if (live) setLocating(false)
      }
    }

    function remote(event: Event) {
      const change = (event as CustomEvent<{ kind?: string; layoutKey?: string; tabId?: string }>).detail
      if (!change?.kind || !['project', 'rules', 'sharing', 'overview'].includes(change.kind)) return
      if (change.kind === 'project' && writing && tabId && tabId === change.tabId) return
      const { pages, page } = runtime.current
      if (!change.layoutKey || [page, ...pages].some(folder => folder.layoutKey === change.layoutKey)) reload()
    }

    function changed(event: Event) {
      if ((event as CustomEvent<{ subscriptionId?: string }>).detail?.subscriptionId === subscriptionId) reload()
    }

    function obscure() {
      if (!visible) return
      visible = false
      setObscured(true)
      hide(false)
    }

    function blur() {
      blurred = true
      obscure()
    }

    function resume() {
      if (blurred || document.hidden) return
      visible = true
      setObscured(false)
      reload()
    }

    function focus() {
      blurred = false
      resume()
    }

    function visibilityChanged() {
      if (document.hidden) obscure()
      else resume()
    }

    actions.current = { reload, expire, apply, locate }
    window.addEventListener('folderweave-change', remote)
    window.addEventListener('folderweave-graph', changed)
    window.addEventListener('focus', focus)
    window.addEventListener('blur', blur)
    document.addEventListener('visibilitychange', visibilityChanged)
    void Promise.resolve().then(read)
    return () => {
      live = false
      actions.current = undefined
      window.removeEventListener('folderweave-change', remote)
      window.removeEventListener('folderweave-graph', changed)
      window.removeEventListener('focus', focus)
      window.removeEventListener('blur', blur)
      document.removeEventListener('visibilitychange', visibilityChanged)
      if (writing) runtime.current.onBusy(false)
      void cancelGraph(session, cursor, subscriptionId).catch(() => {})
    }
  }, [session, cursor, canvasId, tabId])

  const visibleSources = useRef(sources)
  useEffect(() => {
    if (visibleSources.current === sources) return
    visibleSources.current = sources
    actions.current?.reload()
  }, [sources])

  return {
    drawing: !obscured && view.sources === sources ? view.drawing : undefined,
    obscured, subscriptionId: view.subscriptionId, needsPageRefresh: view.needsPageRefresh,
    notice: view.notice, pending: view.pending, serial: view.serial, busy, locating,
    reload: () => actions.current?.reload(),
    expire: () => actions.current?.expire(),
    apply: (revision: string, edit: Edit, saved: () => void) => actions.current?.apply(revision, edit, saved),
    locate: (node: GraphNode) => actions.current?.locate(node),
  }
}
