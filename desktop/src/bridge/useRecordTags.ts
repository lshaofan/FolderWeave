import { useEffect, useRef, useState } from 'react'
import { readMetadata, type Scope } from './catalog'
import { errorCode } from './errors'

type Result = { state: 'loading' } | { state: 'error' } | { state: 'ready'; project: string[]; space: string[] }

export function useRecordTags(session: string, cursor: string, recordId: string, onExpired?: () => void) {
  const [attempt, setAttempt] = useState(0)
  const [result, setResult] = useState<Result>({ state: 'loading' })
  const expired = useRef(onExpired)
  expired.current = onExpired

  useEffect(() => {
    let epoch = 0
    async function read(scope: Scope) {
      const { data } = await readMetadata(session, cursor, scope)
      if (!data) return []
      if (data.version !== 1 || data.scope !== scope) throw { code: 'UNSUPPORTED_VERSION' }
      const ids = new Set(data.assignments.find(item => item.recordId === recordId)?.tagIds)
      return [...new Set(data.tags.filter(tag => ids.has(tag.id) && tag.name).map(tag => tag.name))]
    }
    async function load() {
      const request = ++epoch
      setResult({ state: 'loading' })
      const results = await Promise.allSettled([read('project'), read('space')])
      if (request !== epoch) return
      const [project, space] = results
      if (project.status === 'fulfilled' && space.status === 'fulfilled') {
        setResult({ state: 'ready', project: project.value, space: space.value })
      } else {
        setResult({ state: 'error' })
        if (results.some(item => item.status === 'rejected' && errorCode(item.reason) === 'STALE_SESSION')) expired.current?.()
      }
    }
    function changed(event: Event) {
      const kind = (event as CustomEvent).detail?.kind
      if (kind === 'metadata' || kind === 'project' || kind === 'sharing' || kind === 'rules') void load()
    }
    window.addEventListener('folderweave-change', changed)
    void load()
    return () => {
      epoch++
      window.removeEventListener('folderweave-change', changed)
    }
  }, [session, cursor, recordId, attempt])

  function retry() {
    setResult({ state: 'loading' })
    setAttempt(n => n + 1)
  }

  return { result, retry }
}
