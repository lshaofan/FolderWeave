import { useCallback, useEffect, useRef, useState } from 'react'
import { errorCode } from './bridge/errors'
import { getLayout, saveLayout, type Layout } from './bridge/layout'

export const layoutDefaults: Layout = {
  directoryWidth: 248, detailWidth: 416, collapsed: false, bottom: 'fixed', split: 'horizontal',
}

type Issue = 'loadFailed' | 'conflict' | 'saveFailed'

export function useLayoutPreferences(session: string, cursor: string, layoutKey: string | undefined,
  tabId: string | undefined, onExpired: () => void) {
  const [layout, setLayout] = useState(layoutDefaults)
  const [issue, setIssue] = useState<Issue | null>(null)
  const [pending, setPending] = useState(true)
  const revision = useRef<string | null>(null)
  const latestCursor = useRef(cursor)
  latestCursor.current = cursor
  const operation = useRef<{ id: number; running: boolean; queuedRead: boolean }>({
    id: 0, running: false, queuedRead: false,
  })

  const accept = useCallback((next: Layout, newRevision: string) => {
    if (revision.current !== null && BigInt(newRevision) < BigInt(revision.current)) {
      throw new Error('STALE_LAYOUT_REPLY')
    }
    revision.current = newRevision
    setLayout(next)
    setIssue(null)
  }, [])

  const reload = useCallback(async function readLayout() {
    const slot = operation.current
    if (slot.running) {
      slot.queuedRead = true
      return
    }
    slot.running = true
    const id = ++slot.id
    setPending(true)
    try {
      const reply = await getLayout(session, latestCursor.current)
      if (slot.id === id) accept(reply.layout ?? layoutDefaults, reply.revision)
    } catch (reason) {
      if (slot.id !== id) return
      if (errorCode(reason) === 'STALE_SESSION') onExpired()
      else setIssue('loadFailed')
    } finally {
      if (slot.id === id) {
        slot.running = false
        if (slot.queuedRead) {
          slot.queuedRead = false
          void readLayout()
        } else setPending(false)
      }
    }
  }, [accept, onExpired, session])

  useEffect(() => {
    void reload()
    function remote(event: Event) {
      const change = (event as CustomEvent).detail
      if (change?.kind === 'layout' && change.layoutKey === layoutKey && change.tabId !== tabId) void reload()
    }
    window.addEventListener('folderweave-change', remote)
    return () => {
      const slot = operation.current
      slot.id++
      slot.running = false
      slot.queuedRead = false
      window.removeEventListener('folderweave-change', remote)
    }
  }, [layoutKey, reload, tabId])

  const mustReload = issue === 'conflict' || issue === 'loadFailed'
  async function save(next: Layout) {
    const slot = operation.current
    const expectedRevision = revision.current
    if (slot.running || expectedRevision === null || mustReload) return
    slot.running = true
    const id = ++slot.id
    setPending(true)
    setIssue(null)
    try {
      const reply = await saveLayout(session, cursor, expectedRevision, next)
      if (slot.id === id) accept(next, reply.revision)
    } catch (reason) {
      if (slot.id !== id) return
      const code = errorCode(reason)
      if (code === 'STALE_SESSION') onExpired()
      else setIssue(code === 'STALE_REVISION' ? 'conflict' : 'saveFailed')
    } finally {
      if (slot.id === id) {
        slot.running = false
        if (slot.queuedRead) {
          slot.queuedRead = false
          void reload()
        } else setPending(false)
      }
    }
  }

  return { layout, pending, issue, mustReload, reload, save, dismiss: () => setIssue(null) }
}
