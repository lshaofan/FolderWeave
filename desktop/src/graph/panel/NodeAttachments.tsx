import { ArrowUpRight } from 'lucide-react'
import type { GraphEdge, GraphNode, NodeKind } from '../../bridge/graph'
import { nodeName, type GraphCopy } from '../copy'
import type { PanelCopy } from './copy'

const attachmentKinds = new Set<NodeKind>(['file', 'fileReference', 'image', 'video', 'audio'])

export function NodeAttachments({ node, byId, incident, t, p, disabled, onOpenNode }: {
  node: GraphNode; byId: ReadonlyMap<string, GraphNode>; incident: readonly GraphEdge[]
  t: GraphCopy; p: PanelCopy; disabled: boolean; onOpenNode?: (id: string) => void
}) {
  const attachments = new Map<string, GraphNode>()
  for (const edge of incident) {
    if (edge.kind !== 'hierarchy' || edge.from !== node.id || edge.to === node.id) continue
    const child = byId.get(edge.to)
    if (child?.state === 'ready' && (child.capture || attachmentKinds.has(child.kind))) attachments.set(child.id, child)
  }
  if (!attachments.size) return <p role="status">{p.noAttachments}</p>
  return <ul className="fw-graph-attachments">{[...attachments.values()].map(child => {
    const name = nodeName(child, t)
    return <li key={child.id}>
      {onOpenNode ? <button type="button" title={name} disabled={disabled} onClick={() => onOpenNode(child.id)}>
        <bdi>{name}</bdi><ArrowUpRight aria-hidden="true"/>
      </button> : <bdi>{name}</bdi>}
      <small>{t[child.kind]}</small>
    </li>
  })}</ul>
}
