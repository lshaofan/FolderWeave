import type { CSSProperties, ReactNode } from 'react'
import type { Drawing, GraphEdge, GraphNode, NodeStyle } from '../bridge/graph'

export function resolveNodeStyles(drawing: Drawing | undefined): Map<string, NodeStyle> {
  const styles = new Map<string, NodeStyle>()
  if (!drawing) return styles

  const byId = new Map(drawing.nodes.filter(node => node.state === 'ready').map(node => [node.id, node]))
  const parents = new Map<string, string>()
  const children = new Map<string, string[]>()
  for (const edge of drawing.edges) {
    if (edge.kind !== 'hierarchy' || !byId.has(edge.from) || !byId.has(edge.to) || parents.has(edge.to)) continue
    parents.set(edge.to, edge.from)
    const siblings = children.get(edge.from)
    if (siblings) siblings.push(edge.to)
    else children.set(edge.from, [edge.to])
  }
  const queue: Array<{ id: string; inherited?: NodeStyle }> = [...byId.keys()].filter(id => !parents.has(id)).map(id => ({ id }))
  for (const { id, inherited } of queue) {
    const own = byId.get(id)?.style
    const resolved = own ? { ...inherited, ...own } : inherited
    if (resolved && Object.keys(resolved).length) styles.set(id, resolved)
    // 标签只属于当前节点。只有明确启用继承的分支，才向下传递自己的样式。
    const next = own?.inherit === false ? undefined : own?.inherit ? branchStyle(resolved) : inherited
    for (const child of children.get(id) ?? []) queue.push({ id: child, inherited: next })
  }
  // 历史数据中的环不进行继承，本节点的显式覆盖仍可用。
  for (const [id, node] of byId) {
    if (node.style && !styles.has(id) && Object.keys(node.style).length) styles.set(id, node.style)
  }
  return styles
}

function branchStyle(style: NodeStyle | undefined) {
  if (!style) return undefined
  const inherited = { ...style }
  delete inherited.inherit
  delete inherited.tag
  return inherited
}

export function nodeAppearance(style: NodeStyle | undefined): CSSProperties {
  return {
    '--fw-node-background': style?.background,
    '--fw-node-border': style?.border,
    '--fw-node-color': style?.color,
    '--fw-node-font-size': style?.fontSize === undefined ? undefined : `${style.fontSize}px`,
    '--fw-node-weight': style?.bold === undefined ? undefined : style.bold ? 700 : 400,
  } as CSSProperties
}

type NodeAppearanceProps = { node: GraphNode; style?: NodeStyle }

export function GraphNodeIcon({ node, style, fallback }: NodeAppearanceProps & { fallback: ReactNode }) {
  return node.state === 'ready' && style?.icon ? <span className="fw-graph-node-icon" aria-hidden="true">{style.icon}</span> : fallback
}

export function GraphNodeTag({ node, style }: NodeAppearanceProps) {
  return node.state === 'ready' && style?.tag ? <small className="fw-graph-node-tag" title={style.tag}>{style.tag}</small> : null
}

export function graphCaptureImage(node: GraphNode): string | undefined {
  const capture = node.state === 'ready' ? node.capture : undefined
  if (!capture || (capture.format !== 'png' && capture.format !== 'jpeg')) return undefined
  if (!capture.content || !/^[A-Za-z0-9+/]+={0,2}$/.test(capture.content)) return undefined
  return `data:image/${capture.format};base64,${capture.content}`
}

export function GraphNodeMedia({ node, style }: NodeAppearanceProps) {
  if (node.state !== 'ready') return null
  const image = style?.thumbnail ? graphCaptureImage(node) : undefined
  if (image) return <img className="fw-graph-node-media" src={image} alt="" draggable={false}/>
  if (style?.cover) return <span aria-hidden="true" className="fw-graph-node-media" style={{ backgroundColor: style.cover }}/>
  return null
}

export function canReadRelationLabel(from?: Pick<GraphNode, 'state'>, to?: Pick<GraphNode, 'state'>) {
  return !!from && !!to && from.state !== 'unavailable' && to.state !== 'unavailable'
}

export function relationAppearance(edge: GraphEdge) {
  return {
    direction: edge.style?.direction ?? (edge.kind === 'custom' ? 'forward' : 'none'),
    line: edge.style?.line ?? 'curve',
    color: edge.style?.color, width: edge.style?.width ?? 1.5,
    dash: edge.style?.dash ?? (edge.kind === 'custom' ? 'dashed' : 'solid'),
    start: edge.style?.start ?? 'auto', end: edge.style?.end ?? 'auto',
    hidden: edge.style?.hidden ?? false, label: edge.style?.label,
  } as const
}
