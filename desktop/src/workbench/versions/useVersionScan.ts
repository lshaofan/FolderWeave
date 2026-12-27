import { useLayoutEffect, useRef, useState } from 'react'
import { errorCode } from '../../bridge/errors'
import {
  cancelVersionScan, readProjectVersions, versionProgress, type ProjectVersionsView, type VersionProgress,
} from '../../bridge/hubVersions'

type Scope = {
  session: string; spaceId: string; projectId: string; revision: number; onExpired: () => void; onStale: () => void
}
const eventName = 'folderweave-versions-progress'
// 每个 WebView 只有一个预览槽。宿主登记旧任务取消后再开新任务，避免阻塞池乱序启动。
let released: Promise<unknown> = Promise.resolve()
function validProgress(detail: VersionProgress | null, jobId: string, projectId: string, session: string, spaceId: string): detail is VersionProgress {
  return detail?.version === 1 && detail.session === session && detail.spaceId === spaceId &&
    detail.jobId === jobId && detail.projectId === projectId &&
    typeof detail.generation === 'string' && !!detail.generation &&
    Number.isSafeInteger(detail.scanned) && detail.scanned >= 0 &&
    Number.isSafeInteger(detail.sequence) && detail.sequence > 0 &&
    (detail.state === 'running' || detail.state === 'completed')
}

export function useVersionScan({ session, spaceId, projectId, revision, onExpired, onStale }: Scope) {
  const [view, setView] = useState<ProjectVersionsView>()
  const [progress, setProgress] = useState<VersionProgress>()
  const [failure, setFailure] = useState<string>()
  const stop = useRef<() => void>(() => {})

  useLayoutEffect(() => {
    const jobId = crypto.randomUUID()
    const controller = new AbortController()
    const { signal } = controller
    let started = false
    let settled = false
    let status: VersionProgress | undefined
    let generation: string | undefined
    let checking = false
    setProgress(undefined)
    setView(undefined)
    setFailure(undefined)

    const receive = (next: VersionProgress | null, snapshot = false) => {
      if (signal.aborted || settled || !validProgress(next, jobId, projectId, session, spaceId) ||
          (generation && next.generation !== generation) || status?.state === 'completed' ||
          next.sequence <= (status?.sequence ?? 0) || next.scanned < (status?.scanned ?? 0)) return
      if (!snapshot && next.sequence > (status?.sequence ?? 0) + 1) {
        if (!checking) {
          checking = true
          void versionProgress(session, jobId).then(reply => receive(reply, true))
            .catch(() => { /* 扫描本身仍由读取回执判定，后续事件可再次校准。 */ })
            .finally(() => { checking = false })
        }
        return
      }
      generation = next.generation
      status = next
      setProgress(next)
    }
    const update = (event: Event) => receive((event as CustomEvent<VersionProgress>).detail)
    const release = () => {
      if (signal.aborted) return
      controller.abort()
      window.removeEventListener(eventName, update)
      if (started) released = cancelVersionScan(session, jobId).catch(() => false)
    }
    stop.current = release
    window.addEventListener(eventName, update)
    // React 严格模式会同步挂载、清理、重挂载。只让仍然存活的挂载占用窗口扫描任务。
    void released.then(() => {
      if (signal.aborted) return
      started = true
      void readProjectVersions(session, { spaceId, projectId, expectedRevision: revision, jobId }, signal, value => {
        if (generation && generation !== value) throw { code: 'IDENTITY_CHANGED' }
        generation = value
      }).then(next => {
        if (signal.aborted) return
        settled = true
        window.removeEventListener(eventName, update)
        setView(next)
      }).catch(err => {
        if (signal.aborted) return
        release()
        const code = errorCode(err)
        setFailure(typeof code === 'string' ? code : 'READ_FAILED')
        if (code === 'STALE_SESSION') onExpired()
        if (code === 'STALE_REVISION') onStale()
      })
    })
    // 成功读取后仍需保留宿主的目录预览，供用户确认组版时验证。
    return release
  }, [session, spaceId, projectId, revision])

  const abandon = (code: string) => {
    stop.current()
    setView(undefined)
    setFailure(code)
  }
  return { view, progress, failure, abandon }
}
