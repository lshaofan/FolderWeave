import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { errorCode } from '../bridge/errors'
import type { HubFolderEntriesReply, HubProject, HubState, HubTargetsQuery } from '../bridge/hub'

type RootRead<T> = { revision: number; reply?: T }
export function useRootBatches<T>(
  session: string, project: HubProject, state: HubState, listings: Record<string, HubFolderEntriesReply>,
  loading: Record<string, boolean>, invalidate: (folderId: string, code: string) => void,
  wanted: Set<string>, fetchBatch: (session: string, query: HubTargetsQuery) => Promise<T>,
) {
  const pending = useRef(new Map<string, RootRead<T>>())
  const [results, setResults] = useState(new Map<string, RootRead<T>>())
  const onError = useRef(invalidate)
  useLayoutEffect(() => { onError.current = invalidate })
  const { spaceId, revision } = state
  const roots = useMemo(() => {
    const refreshing = new Set(Object.keys(loading).map(key => key.split('::')[0]))
    return project.folders.filter(f => f.status === 'available' && wanted.has(f.id) && !refreshing.has(f.id) && listings[f.id + '::'])
  }, [listings, loading, project, wanted])

  useLayoutEffect(() => () => pending.current.clear(), [])
  useLayoutEffect(() => {
    const requests = pending.current
    for (const id of requests.keys()) if (!roots.some(f => f.id === id)) requests.delete(id)
    for (const { id } of roots) {
      if (requests.get(id)?.revision === revision) continue
      const ticket: RootRead<T> = { revision }
      requests.set(id, ticket)
      void fetchBatch(session, { spaceId, projectId: project.id, folderId: id, expectedRevision: revision })
        .then(reply => {
          if (requests.get(id) === ticket) setResults(old => new Map(old).set(id, { ...ticket, reply }))
        })
        .catch(err => {
          if (requests.get(id) === ticket) onError.current(id, String(errorCode(err)))
        })
    }
    setResults(old => {
      const next = new Map([...old].filter(([id, read]) => read.revision === revision && requests.has(id)))
      return old.size === next.size ? old : next
    })
  }, [session, project.id, spaceId, revision, roots, fetchBatch])

  const batches = useMemo(() => {
    const index = new Map<string, T>()
    for (const { id } of roots) {
      const read = results.get(id)
      if (read?.revision === revision && read.reply) index.set(id, read.reply)
    }
    return index
  }, [results, roots, revision])
  // 读取开始时同步撤销票据，避免在 React 提交加载状态前接收旧批次。
  const discardBatch = (id: string) => {
    pending.current.delete(id)
    setResults(old => {
      if (!old.has(id)) return old
      const next = new Map(old)
      next.delete(id)
      return next
    })
  }
  return { batches, discardBatch }
}
