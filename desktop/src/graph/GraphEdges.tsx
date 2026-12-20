import { useId, type CSSProperties } from 'react'
import type { EdgeStyle, GraphEdge, GraphNode } from '../bridge/graph'
import { canReadRelationLabel, relationAppearance } from './Appearance'

type Bounds = { x: number; y: number; w: number; h: number }
type Point = { x: number; y: number }
type Port = { point: Point; vector: Point }
type Anchor = Exclude<NonNullable<EdgeStyle['start']>, 'auto'>

const vectors: Record<Anchor, Point> = {
  top: { x: 0, y: -1 }, right: { x: 1, y: 0 }, bottom: { x: 0, y: 1 }, left: { x: -1, y: 0 },
}
const dashArray = { solid: 'none', dashed: '6 4', dotted: '1 4' }

function port(bounds: Bounds, toward: Bounds, side: Anchor | 'auto'): Port {
  const x = bounds.x + bounds.w / 2
  const y = bounds.y + bounds.h / 2
  const dx = toward.x + toward.w / 2 - x
  const dy = toward.y + toward.h / 2 - y
  const vector = vectors[side === 'auto' ? (Math.abs(dx) > Math.abs(dy) ? (dx >= 0 ? 'right' : 'left') : (dy >= 0 ? 'bottom' : 'top')) : side]
  const point = { x: x + vector.x * bounds.w / 2, y: y + vector.y * bounds.h / 2 }
  return { point, vector }
}

function outward(anchor: Port, distance: number) {
  return { x: anchor.point.x + anchor.vector.x * distance, y: anchor.point.y + anchor.vector.y * distance }
}

function midpoint(a: Point, b: Point) {
  return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }
}

const xy = ({ x, y }: Point) => `${x} ${y}`

function geometry(start: Port, end: Port, line: NonNullable<EdgeStyle['line']>): { d: string; label: Point } {
  const a = start.point
  const b = end.point
  const center = midpoint(a, b)
  if (line === 'straight') return { d: `M ${xy(a)} L ${xy(b)}`, label: center }
  if (line === 'curve') {
    const radius = Math.max(24, Math.hypot(b.x - a.x, b.y - a.y) * 0.45)
    const c1 = outward(start, radius)
    const c2 = outward(end, radius)
    const control = midpoint(c1, c2)
    return { d: `M ${xy(a)} C ${xy(c1)}, ${xy(c2)}, ${xy(b)}`, label: {
      x: center.x * 0.25 + control.x * 0.75, y: center.y * 0.25 + control.y * 0.75,
    } }
  }
  const a1 = outward(start, 18)
  const b1 = outward(end, 18)
  const bend = midpoint(a1, b1)
  const folds = start.vector.x === 0 && end.vector.x === 0 ? [{ x: a1.x, y: bend.y }, { x: b1.x, y: bend.y }]
    : start.vector.y === 0 && end.vector.y === 0 ? [{ x: bend.x, y: a1.y }, { x: bend.x, y: b1.y }]
      : [start.vector.x ? { x: b1.x, y: a1.y } : { x: a1.x, y: b1.y }]
  return { d: `M ${xy(a)} ${[a1, ...folds, b1, b].map(point => `L ${xy(point)}`).join(' ')}`,
    label: folds.length === 1 ? folds[0] ?? bend : bend }
}

export function GraphEdges({ edges, positions, selected, nodes, focusedEdge }: {
  edges: readonly GraphEdge[]; positions: ReadonlyMap<string, Bounds>; selected: ReadonlySet<string>
  nodes: ReadonlyMap<string, Pick<GraphNode, 'state'>>
  focusedEdge?: string
}) {
  const marker = useId()
  return <svg className="fw-graph-edges fw-graph-relations-plane" aria-hidden="true">
    <defs>
      <marker id={`${marker}-arrow`} viewBox="0 0 10 10" markerWidth="9" markerHeight="9"
        markerUnits="userSpaceOnUse" refX="9" refY="5" orient="auto-start-reverse">
        <polyline points="1,1 9,5 1,9"/>
      </marker>
      <marker id={`${marker}-reference`} viewBox="0 0 12 8" markerWidth="12" markerHeight="8"
        markerUnits="userSpaceOnUse" refX="10" refY="4" orient="auto-start-reverse">
        <circle cx="4" cy="4" r="2.5"/>
      </marker>
    </defs>
    {edges.map(edge => {
      const style = relationAppearance(edge)
      const from = positions.get(edge.from)
      const to = positions.get(edge.to)
      if (!from || !to || style.hidden) return null
      const start = port(from, to, style.start)
      const end = port(to, from, style.end)
      const shape = geometry(start, end, style.line)
      const arrow = `url(#${marker}-arrow)`
      const active = selected.has(edge.from) || selected.has(edge.to)
      const label = canReadRelationLabel(nodes.get(edge.from), nodes.get(edge.to)) ? style.label : undefined
      return <g key={edge.id}>
        <path className="fw-graph-edge" d={shape.d} data-kind={edge.kind} data-active={active} strokeLinecap="round"
          data-relation-selected={focusedEdge === edge.id}
          style={{ '--fw-edge-color': style.color, strokeWidth: style.width + (focusedEdge === edge.id ? 2 : 0),
            strokeDasharray: dashArray[style.dash] } as CSSProperties}
          markerStart={style.direction === 'both' ? arrow : edge.kind === 'reference' ? `url(#${marker}-reference)` : undefined}
          markerEnd={style.direction === 'none' ? undefined : arrow}/>
        {edge.kind === 'reference' && style.direction === 'both' && <circle cx={outward(start, 12).x} cy={outward(start, 12).y} r="2.5"/>}
        {label && <text className="fw-graph-edge-label" textAnchor="middle"
          x={shape.label.x} y={shape.label.y - 4}>{label}</text>}
      </g>
    })}
  </svg>
}
