import { useId, useLayoutEffect, useMemo, useState, type RefObject } from 'react'
import {
  hubCanvasTargets, type CanvasPort, type HubCanvasLink, type HubFolderEntriesReply,
  type HubProject, type HubState,
} from '../bridge/hub'
import { useRootBatches } from './useRootBatches'

export function useCanvasTargets(
  session: string, project: HubProject, state: HubState, listings: Record<string, HubFolderEntriesReply>,
  loading: Record<string, boolean>, invalidate: (folderId: string, code: string) => void,
) {
  const targets = useMemo(() => (project.canvasMeta?.links ?? [])
    .flatMap(link => [link.fromTarget, link.toTarget])
    .concat((project.canvasMeta?.freeCards ?? []).map(card => card.reference))
    .concat(Object.entries(project.canvasMeta?.nodeStyles ?? {})
      .map(([key, style]) => style.target && key === 'target:' + style.target.stableId ? style.target : undefined))
    .filter(target => !!target && target.projectId === project.id && target.spaceId === state.spaceId),
    [project.id, project.canvasMeta, state.spaceId])
  const wanted = useMemo(() => new Set(targets.map(t => t!.folderId)), [targets])
  const { batches, discardBatch } = useRootBatches(session, project, state, listings, loading, invalidate, wanted, hubCanvasTargets)
  const mapped = useMemo(() => {
    const names = new Map<string, string>([['project:' + project.id, project.name]])
    const keys = new Map<string, string>([['project:' + project.id, 'project:' + project.id]])
    for (const topic of project.canvasMeta?.topics ?? []) {
      names.set('topic:' + topic.id, topic.name)
      keys.set('topic:' + topic.id, 'topic:' + topic.id)
    }
    const allowed = new Map(project.folders.filter(f => f.status === 'available').map(folder => [folder.id, folder.name]))
    // 草稿只保存选择凭据，展示名称从当前仍有权读取的目录与卡片中提取。
    for (const [id, name] of allowed) names.set('entry:' + id + '::', name)
    for (const listing of Object.values(listings)) {
      const root = allowed.get(listing.folderId)
      if (!root) continue
      for (const entry of listing.entries) {
        names.set('entry:' + listing.folderId + '::' + entry.relPath.join('/'), root + ' / ' + entry.name)
      }
    }
    for (const card of project.canvasMeta?.freeCards ?? []) {
      if (card.kind === 'reference' || (card.refFolderId && !allowed.has(card.refFolderId))) continue
      const title = card.kind === 'knowledge'
        ? state.knowledgePages.find(page => page.id === card.refKnowledgeId && !page.trashedAt)?.title
        : card.kind === 'excerpt' ? '' : card.title
      names.set('card:' + card.id, title ?? '')
      keys.set('card:' + card.id, 'card:' + card.id)
      if (card.kind === 'topic') keys.set('topic:' + card.id, 'card:' + card.id)
    }
    const valid = new Map(targets.map(t => [t!.stableId, t!]))
    for (const [folderId, batch] of batches) {
      for (const entry of batch.entries) {
        const target = valid.get(entry.stableId)
        if (!target || target.folderId !== folderId || target.kind !== entry.kind) continue
        const key = 'target:' + entry.stableId
        names.set(key, [allowed.get(folderId), ...entry.relPath].join(' / '))
        keys.set(key, entry.relPath.length ? 'node:' + folderId + '::' + entry.relPath.join('/') : 'folder:' + folderId)
      }
    }
    for (const card of project.canvasMeta?.freeCards ?? []) {
      if (card.kind !== 'reference' || !card.reference) continue
      const target = card.reference
      const name = names.get('target:' + target.stableId)
      if (!name || valid.get(target.stableId)?.folderId !== target.folderId ||
          target.spaceId !== state.spaceId || target.projectId !== project.id) continue
      names.set('card:' + card.id, name)
      keys.set('card:' + card.id, 'card:' + card.id)
    }
    return { names, keys }
  }, [project, batches, targets, listings, state.spaceId, state.knowledgePages])
  return { ...mapped, batches, discardBatch }
}

type Box = { x: number; y: number; w: number; h: number }
type Point = { x: number; y: number }
function anchor(box: Box, other: Box, port: CanvasPort = 'auto', lane: number) {
  const dx = other.x - box.x
  const dy = other.y - box.y
  const side = port !== 'auto' ? port : Math.abs(dx) > Math.abs(dy)
    ? (dx > 0 ? 'right' : 'left') : (dy > 0 ? 'bottom' : 'top')
  const horizontal = side === 'right' || side === 'left'
  const sign = side === 'right' || side === 'bottom' ? 1 : -1
  const span = Math.max(0, (horizontal ? box.h : box.w) / 2 - 5)
  const off = Math.max(-span, Math.min(span, lane))
  return { x: box.x + (horizontal ? sign * box.w / 2 : off), y: box.y + (horizontal ? off : sign * box.h / 2), horizontal, sign }
}
const xy = (p: Point) => p.x + ' ' + p.y
function geometry(a: Box, b: Box, link: HubCanvasLink, index: number, count: number, spacing: number) {
  const vertical = Math.abs(a.x - b.x) < Math.abs(a.y - b.y)
  const lane = index - (count - 1) / 2
  const offset = lane * (vertical ? spacing : 32)
  const span = vertical ? Math.min(a.w, b.w) : Math.min(a.h, b.h)
  const track = lane * Math.min(vertical ? spacing : 32, Math.max(0, span - 10) / Math.max(1, count - 1))
  const start = anchor(a, b, link.fromPort, track)
  const end = anchor(b, a, link.toPort, track)
  const x = (start.x + end.x) / 2
  const y = (start.y + end.y) / 2
  const dist = Math.min(160, Math.hypot(start.x - end.x, start.y - end.y) * 0.38)
  const bend = offset - track
  const control = (p: typeof start) => ({ x: p.x + (p.horizontal ? dist * p.sign : bend), y: p.y + (p.horizontal ? bend : dist * p.sign) })
  const p = control(start)
  const q = control(end)
  let d = 'M ' + xy(start)
  if (link.shape === 'straight') d += ' L ' + xy(end)
  else if (link.shape === 'elbow') {
    if (start.horizontal !== end.horizontal) d += start.horizontal ? ' H ' + end.x + ' V ' + end.y : ' V ' + end.y + ' H ' + end.x
    else if (vertical && !start.horizontal && bend) d += ' V ' + p.y + ' H ' + (x + bend) + ' V ' + q.y + ' H ' + end.x + ' V ' + end.y
    else if (!vertical && start.horizontal && bend) d += ' H ' + p.x + ' V ' + (y + bend) + ' H ' + q.x + ' V ' + end.y + ' H ' + end.x
    else d += start.horizontal ? ' H ' + x + ' V ' + end.y + ' H ' + end.x : ' V ' + y + ' H ' + end.x + ' V ' + end.y
  } else {
    d += ' C ' + xy(p) + ', ' + xy(q) + ', ' + xy(end)
  }
  // 并行线的标签按垂直于节点连线的方向分布。端点受节点尺寸约束，文字独立留出点击区。
  const label = vertical ? { x: (a.x + b.x) / 2 + offset, y } : { x, y: (a.y + b.y) / 2 + offset }
  return { d, label }
}

export function CanvasWires({ links, keys, viewport, edit, selected, zh }: {
  links: HubCanvasLink[]; keys: Map<string, string>; viewport: RefObject<HTMLDivElement | null>
  edit: (link: HubCanvasLink) => void; selected?: string; zh: boolean
}) {
  const [boxes, setBoxes] = useState<Record<string, Box>>({})
  const id = useId().replace(/[^A-Za-z0-9_-]/g, '')
  useLayoutEffect(() => {
    const root = viewport.current
    if (!root || !links.length) return
    const nodes = Array.from(root.querySelectorAll<HTMLElement>('[data-canvas-node-key]'))
    const measure = () => {
      const rect = root.getBoundingClientRect()
      const scale = root.offsetWidth ? rect.width / root.offsetWidth || 1 : 1
      const next: Record<string, Box> = {}
      for (const node of nodes) {
        const box = node.getBoundingClientRect()
        next[node.dataset.canvasNodeKey!] = { x: (box.left - rect.left + box.width / 2) / scale,
          y: (box.top - rect.top + box.height / 2) / scale, w: box.width / scale, h: box.height / scale }
      }
      setBoxes(old => JSON.stringify(old) === JSON.stringify(next) ? old : next)
    }
    measure()
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(measure)
    observer.observe(root)
    for (const node of nodes) observer.observe(node)
    return () => observer.disconnect()
  })
  const groups = new Map<string, HubCanvasLink[]>()
  for (const link of links) {
    if (link.hidden) continue
    const key = JSON.stringify([link.fromKey, link.toKey].sort())
    const group = groups.get(key) ?? []
    group.push(link)
    groups.set(key, group)
  }
  return (
    <svg className="hub-relation-wires" aria-label={zh ? '关系线' : 'Relation lines'}>
      {[...groups.values()].flatMap((group, groupIndex) => group.map((link, i) => {
        const a = boxes[keys.get(link.fromKey) ?? '']
        const b = boxes[keys.get(link.toKey) ?? '']
        if (!a || !b) return null
        const spacing = Math.max(62, ...group.map(item => Math.min(item.label.length, 8) * 14 + 28))
        const { d, label } = geometry(a, b, link, i, group.length, spacing)
        const max = group.length > 1 ? 8 : 24
        const text = link.label.length > max ? link.label.slice(0, max - 1) + '…' : link.label
        const width = text.length * 14 + 10
        const marker = id + '-' + groupIndex + '-' + i
        const arrow = 'url(#' + marker + ')'
        const color = /^#[0-9a-f]{6}$/i.test(link.color ?? '') ? link.color : 'var(--accent)'
        return <g key={link.id} data-relation-id={link.id} onClick={() => edit(link)}
          onPointerDown={e => e.stopPropagation()} onDoubleClick={e => e.stopPropagation()}>
          <title>{link.label}</title>
          <defs><marker id={marker} orient="auto-start-reverse" viewBox="0 0 10 10" markerUnits="userSpaceOnUse"
            refX="9" refY="5" markerWidth="13" markerHeight="13"><path d="M0 0 L10 5 L0 10Z" fill={color} /></marker></defs>
          <path d={d} fill="none" stroke="transparent" strokeWidth={14} pointerEvents="stroke" />
          <path d={d} stroke={color} strokeWidth={(link.width ?? 2) + (link.id === selected ? 1 : 0)} fill="none"
            strokeDasharray={link.dashed === false ? undefined : '7 5'} markerStart={link.direction === 'both' ? arrow : undefined}
            markerEnd={link.direction === 'none' ? undefined : arrow} />
          {text && <>
            <rect x={label.x - width / 2} y={label.y - 11} width={width} height={22} rx={5}
              fill="var(--surface)" stroke={color} strokeOpacity={0.5} pointerEvents="all" />
            <text x={label.x} y={label.y} fill="var(--text)" textAnchor="middle" dominantBaseline="central">{text}</text>
          </>}
        </g>
      }))}
    </svg>
  )
}
