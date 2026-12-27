import { useLayoutEffect, useRef, type RefObject } from 'react'
import { errorCode } from '../bridge/errors'
import { hubTargetResolve, type HubFilePreviewProof, type HubFilePreviewReply, type HubResolvedTarget } from '../bridge/hub'

type Source = Pick<HubResolvedTarget, 'folderId' | 'relPath'>
export type BoundPreview = { reply: HubFilePreviewReply; proof?: HubResolvedTarget }
type Cached = Source & { fileKey?: string; stableId?: string }
type Change = Pick<HubResolvedTarget, 'spaceId' | 'projectId' | 'folderId' | 'stableId'> & { fileKey?: string }
type Scope = {
  session: string; spaceId: string; projectId: string; revision: number
  access: RefObject<Map<string, symbol>>
  expire: (source: Source) => void
  refresh: (previous: Source, next: HubResolvedTarget) => void
  invalidate: (folderId: string, code: string) => void
}
const matches = (cached: Cached, change: Change) => cached.folderId === change.folderId &&
  (cached.stableId === change.stableId || (!!change.fileKey && cached.fileKey === change.fileKey))

export function previewProof(target: HubResolvedTarget): HubFilePreviewProof {
  const { spaceId, stableId, revision: expectedRevision, catalogRevision } = target
  return { spaceId, stableId, expectedRevision, catalogRevision }
}

// fileKey 只用于失效内存缓存。收到其他窗口的事件后重新核实稳定记录，不转发 recheck。
export function usePreviewChanges(scope: Scope) {
  const { session, projectId, spaceId, revision, access } = scope
  const latest = useRef(scope)
  useLayoutEffect(() => { latest.current = scope })
  const known = useRef(new Map<string, Cached>())
  const resolving = useRef(new Map<string, symbol>())
  const reads = useRef(new Set<{ key: string; folderId: string; changes: Change[] }>())

  const update = async (key: string, source: Cached, { stableId, folderId }: Change) => {
    const grant = access.current.get(folderId)
    if (!grant) return
    const request = Symbol()
    resolving.current.set(key, request)
    const current = () => resolving.current.get(key) === request && access.current.get(folderId) === grant
    latest.current.expire(source)
    try {
      const proof = await hubTargetResolve(session, { spaceId, projectId, folderId, kind: 'file',
        expectedRevision: revision, selector: { by: 'record', stableId } })
      if (current()) latest.current.refresh(source, proof)
    } catch (err) {
      if (current()) latest.current.invalidate(folderId, String(errorCode(err)))
    } finally {
      if (current()) resolving.current.delete(key)
    }
  }
  useLayoutEffect(() => {
    const changed = (event: Event) => {
      const detail = (event as CustomEvent<Change>).detail
      if (detail?.spaceId !== spaceId || detail.projectId !== projectId || !access.current.has(detail.folderId) ||
          typeof detail.stableId !== 'string' || !detail.stableId) return
      for (const read of reads.current) if (read.folderId === detail.folderId) read.changes.push(detail)
      for (const [key, cached] of known.current) if (matches(cached, detail)) void update(key, cached, detail)
    }
    window.addEventListener('folderweave-hub-file-changed', changed)
    return () => {
      window.removeEventListener('folderweave-hub-file-changed', changed)
      resolving.current.clear()
    }
  }, [session, projectId, spaceId, revision])
  useLayoutEffect(() => () => { known.current.clear(); reads.current.clear() }, [session, projectId, spaceId])

  const track = (key: string, folderId: string, stableId?: string) => {
    const read = { key, folderId, changes: [] as Change[] }
    reads.current.add(read)
    return {
      active: () => reads.current.has(read),
      accept(reply: HubFilePreviewReply, resolved = stableId) {
        if (!reads.current.has(read)) return false
        const cached = { folderId, relPath: reply.relPath, fileKey: reply.fileKey, stableId: resolved }
        // 无凭据缩略图只能提供失效线索，不能替换抽屉的绑定记录。
        if (resolved || !known.current.get(key)?.stableId) known.current.set(key, cached)
        // 首次读取时尚无 fileKey，回执到达后再检查读取期间的通知。
        const change = read.changes.reverse().find(item => matches(cached, item))
        if (!change) return true
        void update(key, cached, change)
        return false
      },
      finish: () => reads.current.delete(read),
    }
  }
  const expire = (key: string) => {
    for (const read of reads.current) if (read.key === key) reads.current.delete(read)
  }
  const forget = (key: string) => known.current.delete(key)
  const removeRoot = (folderId: string) => {
    for (const [key, item] of known.current) if (item.folderId === folderId) {
      forget(key)
      resolving.current.delete(key)
    }
    for (const read of reads.current) if (read.folderId === folderId) reads.current.delete(read)
  }
  return { track, expire, forget, removeRoot }
}
