import { useLayoutEffect, useRef, useState } from 'react'
import { endpointRoot } from './CanvasRelations'
import { errorCode } from '../bridge/errors'
import { hubTargetResolve, type HubProjectCanvasMeta as Meta } from '../bridge/hub'

type History = { revision: number; undo: Meta[]; redo: Meta[] }
export type CanvasSave = (projectId: string, meta: Meta, revision: number, reject: (code: string) => void) => Promise<boolean>

// 记录宿主已提交的快照。图片只保留附件 ID，跨修订的外部修改不能被旧历史覆盖。
export function useCanvasHistory(
  session: string, projectId: string, meta: Meta, revision: number, save: CanvasSave | undefined,
  invalidate: (id: string, code: string) => void, reportFailure: () => void,
) {
  const [history, setHistory] = useState<History>({ revision, undo: [], redo: [] })
  const [restoring, setRestoring] = useState(false)
  const active = useRef(true)
  useLayoutEffect(() => {
    active.current = true
    return () => { active.current = false }
  }, [])
  const current = history.revision === revision ? history : { revision, undo: [], redo: [] }
  // 专用钉选命令和普通画布保存都推进同一份宿主历史，成功后记录提交前的实际快照。
  const record = (expected: number, mode?: 'undo' | 'redo') => {
    if (!active.current || expected !== revision) return
    setHistory({
      revision: expected + 1,
      undo: mode === 'undo' ? current.undo.slice(0, -1) : [...current.undo.slice(-29), meta],
      redo: mode === 'undo' ? [...current.redo, meta] : mode === 'redo' ? current.redo.slice(0, -1) : [],
    })
  }
  const commit = async (next: Meta, expected = revision, mode?: 'undo' | 'redo') => {
    if (!save || !active.current || (restoring && !mode)) return false
    const saved = await save(projectId, next, expected, code => {
      if (!active.current || !['STALE_REVISION', 'ACCESS_DENIED', 'VOLUME_OFFLINE', 'UNBOUND', 'IDENTITY_CHANGED', 'NOT_FOUND', 'AMBIGUOUS', 'STALE_SESSION', 'CANCELLED', 'CATALOG_LIMIT', 'TASK_LIMIT', 'ROOTS_REVOKED'].includes(code)) return
      const roots = new Set<string>()
      // 备注与颜色也指向受授权保护的节点。只撤下本次实际变更涉及的目录，兼容撤销时删除覆盖。
      const keys = new Set([...Object.keys(meta.nodeStyles), ...Object.keys(next.nodeStyles)])
      for (const key of keys) {
        const before = meta.nodeStyles[key]
        const after = next.nodeStyles[key]
        const bound = after?.target ?? before?.target
        if (bound) {
          if (bound.catalogRevision || before?.note !== after?.note || before?.color !== after?.color) roots.add(bound.folderId)
          continue
        }
        if ((before?.note ?? '') === (after?.note ?? '') && (before?.color ?? null) === (after?.color ?? null)) continue
        const separator = key.indexOf('::')
        if (separator > 0) roots.add(key.slice(0, separator))
      }
      if (mode || next.orders?.some(o => o.root.catalogRevision)) {
        const previous = new Map(meta.orders?.map(o => [o.root.stableId, o]))
        const updated = new Map(next.orders?.map(o => [o.root.stableId, o]))
        for (const id of new Set([...previous.keys(), ...updated.keys()])) {
          if (JSON.stringify(previous.get(id)) !== JSON.stringify(updated.get(id))) {
            roots.add((updated.get(id) ?? previous.get(id)!).root.folderId)
          }
        }
      }
      for (const card of [...meta.freeCards, ...next.freeCards]) {
        if (card.reference && (code === 'STALE_REVISION' || mode || card.reference.catalogRevision)) roots.add(card.reference.folderId)
      }
      for (const link of next.links) {
        const from = endpointRoot(next, link.fromKey, link.fromTarget)
        const to = endpointRoot(next, link.toKey, link.toTarget)
        if (from) roots.add(from)
        if (to) roots.add(to)
      }
      for (const id of roots) invalidate(id, code)
    })
    if (!active.current || !saved) return false
    record(expected, mode)
    return true
  }

  const restore = async (mode: 'undo' | 'redo') => {
    const snapshot = current[mode].at(-1)
    if (!snapshot || restoring || !save) return
    setRestoring(true)
    const next = structuredClone(snapshot)
    // 同一修订也可能暂时离线。保留两次省略的根，避免把旧快照误当成主动清空或写回。
    const omitted = new Set([...(meta.omittedOrderFolders ?? []), ...(next.omittedOrderFolders ?? [])])
    if (omitted.size) {
      next.omittedOrderFolders = [...omitted]
      if (next.orders) next.orders = next.orders.filter(o => !omitted.has(o.root.folderId))
    }
    const byId = new Map(meta.links.map(link => [link.id, link]))
    const proofs = new Map<string, string>()
    try {
      for (const link of next.links) {
        for (const side of ['fromTarget', 'toTarget'] as const) {
          const endpoint = link[side]
          if (!endpoint || byId.get(link.id)?.[side]?.stableId === endpoint.stableId) continue
          const { spaceId, folderId, kind, stableId } = endpoint
          if (!proofs.has(stableId)) {
            try {
              const resolved = await hubTargetResolve(session, {
                spaceId, projectId, folderId, kind, expectedRevision: revision, selector: { by: 'record', stableId },
              })
              if (!active.current) return
              proofs.set(stableId, resolved.catalogRevision)
            } catch (err) {
              if (active.current) invalidate(folderId, String(errorCode(err)))
              throw err
            }
          }
          endpoint.catalogRevision = proofs.get(stableId)
        }
      }
      await commit(next, revision, mode)
    } catch {
      if (active.current) reportFailure()
    } finally {
      if (active.current) setRestoring(false)
    }
  }
  return { commit, recordPin: () => record(revision), restore, restoring, canUndo: current.undo.length > 0, canRedo: current.redo.length > 0 }
}
