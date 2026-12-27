import { useLayoutEffect, useState, type RefObject } from 'react'
import { errorCode } from '../bridge/errors'
import {
  hubTargetResolve, type CanvasEndpoint, type HubCanvasTargets, type HubFolderEntriesReply,
  type HubProjectCanvasMeta as Meta,
} from '../bridge/hub'
import { defaultNodeMeta, type CanvasModalState } from './projectContextMenus'

// 只给渲染和画布检索使用。旧路径上的隐藏、置顶和排序仍然有效，非根备注不能推断身份。
export function displayAnnotations(meta: Meta, batches: Map<string, HubCanvasTargets>,
  listings: Record<string, HubFolderEntriesReply>, roots: Set<string>) {
  const unverified = new Map<string, string>()
  const pendingRoots = new Set<string>()
  const nodeStyles: Meta['nodeStyles'] = {}
  for (const [key, style] of Object.entries(meta.nodeStyles)) {
    if (key.startsWith('target:')) {
      if (style.target && key === 'target:' + style.target.stableId) unverified.set(style.target.stableId, style.target.folderId)
      continue
    }
    if (key.startsWith('legacy-root:')) continue
    const split = key.indexOf('::')
    if (split < 0) {
      if (key.startsWith('project:') || key.startsWith('topic:') || key.startsWith('card:')) nodeStyles[key] = style
      continue
    }
    const root = key.slice(0, split)
    nodeStyles[key] = key === root + '::' && roots.has(root) && listings[key]
      ? style : { ...style, note: '', color: null }
  }
  for (const [folderId, batch] of batches) {
    // 明确失联的旧记录不投影，也不妨碍同根其他节点。缺项或空批次仍需等候刷新。
    const unresolved = new Set(batch.unresolved.map(item => item.stableId))
    for (const item of batch.unresolved) {
      const target = meta.nodeStyles['target:' + item.stableId]?.target
      if (target?.folderId === folderId && target.kind === item.kind) unverified.delete(item.stableId)
    }
    const paths = new Set<string>()
    const ids = new Set<string>()
    const ambiguous = new Set<string>()
    for (const entry of batch.entries) {
      if (!meta.nodeStyles['target:' + entry.stableId]?.target) continue
      const path = entry.relPath.join('/')
      if (paths.has(path)) ambiguous.add(path)
      if (ids.has(entry.stableId)) unresolved.add(entry.stableId)
      paths.add(path)
      ids.add(entry.stableId)
    }
    for (const { stableId, kind, relPath } of batch.entries) {
      const style = meta.nodeStyles['target:' + stableId]
      const target = style?.target
      const path = relPath.join('/')
      if (!style || !target || target.spaceId !== batch.spaceId || target.projectId !== batch.projectId ||
          target.folderId !== folderId || target.kind !== kind || target.stableId !== stableId ||
          unresolved.has(stableId) || ambiguous.has(path)) continue
      unverified.delete(stableId)
      const key = folderId + '::' + path
      const legacy = nodeStyles[key] ?? defaultNodeMeta()
      const visibility = [legacy.visibility, style.visibility].includes('private') ? 'private'
        : [legacy.visibility, style.visibility].includes('internal') ? 'internal' : style.visibility ?? legacy.visibility
      nodeStyles[key] = { ...legacy, target, note: style.note, color: style.color, visibility }
    }
  }
  for (const id of unverified.values()) pendingRoots.add(id)
  return { displayMeta: { ...meta, nodeStyles }, pendingRoots }
}

type Annotation = { target: CanvasEndpoint; note: string; color: string | null }
type Ticket = { modal: CanvasModalState; proofs: Annotation[]; valid: () => boolean }

// 打开编辑器时锁定修订及原件，同一根依次读取。提交时不重新按名字寻找可能已被替换的节点。
export function useNodeAnnotations(
  modal: CanvasModalState, session: string, spaceId: string, projectId: string, revision: number,
  access: RefObject<Map<string, symbol>>, raw: Meta, display: Meta,
  invalidate: (folderId: string, code: string) => void,
  commit: (meta: Meta, revision: number) => Promise<boolean>,
) {
  const [verified, setVerified] = useState<Ticket>()
  useLayoutEffect(() => {
    setVerified(undefined)
    if (modal?.kind !== 'editNote' && modal?.kind !== 'color') return
    const items = modal.kind === 'color' ? modal.items : [modal.source]
    const tokens = new Map(items.map(item => [item.folderId, access.current.get(item.folderId)]))
    let active = true
    const valid = () => active && [...tokens].every(([id, token]) => token && access.current.get(id) === token)
    const resolve = async () => {
      const proofs: Annotation[] = []
      const catalogs = new Map<string, string>()
      for (const { folderId, relPath, kind } of items) {
        const prior = display.nodeStyles[folderId + '::' + relPath.join('/')]
        try {
          if (!valid()) return
          const scope = { spaceId, projectId, folderId, kind }
          // 跨空间恢复后，同一原件可能另有当前目录 ID。已有记录必须核对保存的别名及完整路径。
          const { stableId, catalogRevision, relPath: confirmed } = await hubTargetResolve(session, {
            ...scope, expectedRevision: revision, selector: prior?.target
              ? { by: 'record', stableId: prior.target.stableId } : { by: 'entry', relPath },
          })
          if (!valid()) return
          if ((prior?.target && (prior.target.kind !== kind || JSON.stringify(confirmed) !== JSON.stringify(relPath))) ||
              (!prior?.target && raw.nodeStyles['target:' + stableId]) ||
              (catalogs.has(folderId) && catalogs.get(folderId) !== catalogRevision)) throw { code: 'IDENTITY_CHANGED' }
          catalogs.set(folderId, catalogRevision)
          proofs.push({ target: { ...scope, stableId, catalogRevision }, note: prior?.note ?? '', color: prior?.color ?? null })
        } catch (err) {
          if (valid()) invalidate(folderId, String(errorCode(err)))
          return
        }
      }
      return proofs
    }
    // 不缓存核验期间的提交意图。全部节点就绪后，必须由用户再次主动操作。
    void resolve().then(proofs => {
      if (proofs?.length === items.length && proofs.length && valid()) setVerified({ modal, proofs, valid })
    })
    return () => { active = false }
    // 仅在新编辑时取快照。局部刷新和保存重试都不能更换身份或修订。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [modal, session, spaceId, projectId])

  const ready = !!modal && verified?.modal === modal
  const save = async (expectedRevision: number, note?: string) => {
    if (!ready || !verified.valid()) return false
    const nodeStyles = { ...raw.nodeStyles }
    for (const proof of verified.proofs) {
      nodeStyles['target:' + proof.target.stableId] = {
        ...defaultNodeMeta(), ...nodeStyles['target:' + proof.target.stableId], ...proof, ...(modal.kind === 'color' ? { color: modal.color } : { note: note ?? '' }),
      }
    }
    return commit({ ...raw, nodeStyles }, expectedRevision)
  }
  return { ready, save }
}
