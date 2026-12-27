import { useLayoutEffect, useRef, useState } from 'react'
import { hubCanvasTargets, hubProjectFolderEntries, type HubFolderEntriesReply } from '../bridge/hub'
import { errorCode } from '../bridge/errors'
import type { FindHit, FindSource } from './canvasFindModel'

type Listings = Record<string, HubFolderEntriesReply>
type Supplement = { hit: FindHit; rows?: Listings; failed?: boolean }
const none: Listings = {}

// 只沿已核实的端点补读当前命中所需条目。临时结果既不改变普通目录页，也不进入下一次搜索。
export function useFindPaths(session: string, source: FindSource, hit: FindHit | undefined,
  invalidate: (id: string, code: string) => void) {
  const { listings, batches, project, state } = source
  const [result, setResult] = useState<Supplement>()
  const needsCheck = !!hit?.verify?.length || !!hit?.paths?.some(p => p.target)
  const onFailure = useRef(invalidate)
  useLayoutEffect(() => { onFailure.current = invalidate })
  useLayoutEffect(() => {
    setResult(undefined)
    if (!hit || !needsCheck) return
    let cancelled = false
    const current = hit
    async function read() {
      const rows: Listings = {}
      // 全局命中可能晚于画布上一次批查。即使端点已绘制，也重新核对原件，引用卡本身不展开源目录。
      const check = new Set(current.verify?.map(path => path.folderId))
      for (const { folderId, relPath, target } of current.paths ?? []) {
        if (!target) continue
        try {
          for (let i = 0; i < relPath.length; i++) {
            const parent = relPath.slice(0, i)
            const key = folderId + '::' + parent.join('/')
            const name = relPath[i]!
            const kind = i === relPath.length - 1 ? target.kind : 'folder'
            const old = rows[key] ?? listings[key]
            const expected = JSON.stringify([...parent, name])
            const matches = (entry: HubFolderEntriesReply['entries'][number]) =>
              entry.kind === kind && entry.name === name && JSON.stringify(entry.relPath) === expected
            if (old?.entries.some(matches)) continue
            const reply = await hubProjectFolderEntries(session, project.id, folderId, parent, false, name)
            if (cancelled) return
            const entry = reply.entries.find(matches)
            if (reply.folderId !== folderId || JSON.stringify(reply.relPath) !== JSON.stringify(parent) || !entry ||
              old?.entries.some(other => other.name === name)) throw { code: 'IDENTITY_CHANGED' }
            rows[key] = { ...(old ?? reply), entries: [...(old?.entries ?? []), entry] }
            check.add(folderId)
          }
        } catch (err) {
          if (!cancelled) {
            setResult({ hit: current, failed: true })
            onFailure.current(folderId, String(errorCode(err)))
          }
          return
        }
      }
      for (const folderId of check) {
        try {
          const fresh = await hubCanvasTargets(session, { spaceId: state.spaceId, projectId: project.id,
            folderId, expectedRevision: state.revision })
          if (cancelled) return
          if (fresh.catalogRevision !== batches.get(folderId)?.catalogRevision || (current.verify ?? current.paths)?.some(p =>
            p.folderId === folderId && p.target && !fresh.entries.some(e =>
              e.stableId === p.target!.stableId && e.kind === p.target!.kind &&
              JSON.stringify(e.relPath) === JSON.stringify(p.relPath)))) throw { code: 'IDENTITY_CHANGED' }
        } catch (err) {
          if (!cancelled) {
            setResult({ hit: current, failed: true })
            onFailure.current(folderId, String(errorCode(err)))
          }
          return
        }
      }
      if (!cancelled) setResult({ hit: current, rows })
    }
    void read()
    return () => { cancelled = true }
  }, [hit, needsCheck, listings, batches, session, project.id, state.spaceId, state.revision])
  const valid = result?.hit === hit
  return { extra: valid ? result?.rows ?? none : none,
    pending: needsCheck && (!valid || !!result?.failed) }
}
