import { useLayoutEffect, useRef } from 'react'
import { hubTargetResolve, type HubResolvedTarget } from '../bridge/hub'
import { searchBranch } from './searchCanvasJump'
import type { ViewMemory } from './projectViewMemory'

type Branch = NonNullable<Awaited<ReturnType<typeof searchBranch>>>
type Options = {
  session: string; spaceId: string; projectId: string; revision: number
  target: ViewMemory['target']; ready: boolean; unavailable: boolean; bypass: boolean
  valid: () => boolean
  restore: (branch: Branch, proof: HubResolvedTarget) => void
  discard: () => void
}

// 恢复只接受稳定记录。逐层补读后复核目录修订，用户先操作、授权改变或项目失活就放弃旧请求。
export function useProjectTarget(options: Options) {
  const { session, spaceId, projectId, revision, target, ready, unavailable, bypass } = options
  const cancelled = useRef(false)
  useLayoutEffect(() => {
    if (!target) return
    const cancel = () => { cancelled.current = true }
    const controller = new AbortController()
    for (const type of ['pointerdown', 'keydown', 'click', 'change', 'wheel', 'folderweave-hub-roots-changed']) {
      window.addEventListener(type, cancel, { capture: true, signal: controller.signal })
    }
    return () => controller.abort()
  }, [target])

  useLayoutEffect(() => {
    if (!target || cancelled.current) return
    if (bypass || unavailable) {
      if (unavailable) options.discard()
      cancelled.current = true
      return
    }
    if (!ready) return
    const { folderId, stableId, kind } = target
    let live = true
    const valid = () => live && !cancelled.current && options.valid()
    void hubTargetResolve(session, {
      spaceId, projectId, folderId, expectedRevision: revision, kind, selector: { by: 'record', stableId },
    }).then(async proof => {
      if (!valid()) return
      const branch = await searchBranch(session, spaceId, {
        projectId, folderId, revision, kind, id: stableId, hitId: stableId,
        relPath: proof.relPath, catalogRevision: proof.catalogRevision,
      }, valid)
      if (!valid() || !branch) return
      cancelled.current = true
      if (branch.entry?.stableId && branch.entry.stableId !== proof.stableId &&
          branch.entry.stableId !== proof.currentStableId) options.discard()
      else options.restore(branch, proof)
    }).catch(() => {
      if (!valid()) return
      cancelled.current = true
      options.discard()
    })
    return () => { live = false }
  }, [session, spaceId, projectId, revision, target, ready, unavailable, bypass])
}
