export const layoutModes = ['tree', 'mindMap', 'horizontal', 'vertical', 'free', 'timeline'] as const
export type LayoutMode = typeof layoutModes[number]
export type Point = { x: number; y: number }
export type Box = Point & { w: number; h: number }
export type CanvasItem = {
  id: string
  label: string
  parent?: string
  w: number
  h: number
  date?: number
  synthetic?: { kind: 'group'; count: number; expanded: boolean } |
    { kind: 'page'; step: -1 | 1; count: number }
}

export function layoutCanvas(
  nodes: readonly CanvasItem[], mode: LayoutMode,
  locked: ReadonlyMap<string, Point>, manual: ReadonlyMap<string, Point>,
) {
  const positions = new Map<string, Box>()
  if (!nodes.length) return positions

  const space = 24
  const column = nodes.reduce((width, node) => Math.max(node.w + 56, width), 244)
  const row = nodes.reduce((height, node) => Math.max(node.h + space, height), 72)
  const tree = mode === 'tree' || mode === 'mindMap'
  const branched = nodes.some(node => node.parent !== undefined)
  const root = nodes[0]!.id
  const records = new Map<string, { node: CanvasItem; depth: number; side: number; rank: number; children: string[] }>()
  const counters = new Map<number, number>()
  let direct = 0

  for (const node of nodes) {
    const parent = node.parent === undefined ? undefined : records.get(node.parent)
    const depth = parent ? parent.depth + 1 : 0
    const side = mode === 'mindMap' && node.parent === root ? (direct++ % 2 === 0 ? 1 : -1) : parent?.side ?? 1
    const rank = counters.get(depth) ?? 0
    counters.set(depth, rank + 1)
    records.set(node.id, { node, depth, side, rank, children: [] })
    parent?.children.push(node.id)
  }

  const set = (node: CanvasItem, x: number, y: number) => {
    const override = !node.synthetic ? locked.get(node.id) ?? manual.get(node.id) : undefined
    positions.set(node.id, { x: override?.x ?? x, y: override?.y ?? y, w: node.w, h: node.h })
  }

  if (mode === 'timeline') {
    const sorted = [...nodes].sort((a, b) => (a.date ?? Infinity) - (b.date ?? Infinity))
    sorted.forEach((node, index) => set(node, 148, index * row))
  } else if (mode === 'free' || (tree && !branched)) {
    const columns = Math.min(4, Math.ceil(Math.sqrt(nodes.length)))
    nodes.forEach((node, index) => set(node, (index % columns) * column, Math.floor(index / columns) * row))
  } else if (tree) {
    // 每侧独立排叶子，父节点对齐直接子分支中心。逆序遍历不用递归。
    const rows = new Map<number, number>()
    const vertical = new Map<string, number>()
    for (let i = nodes.length - 1; i >= 0; i--) {
      const record = records.get(nodes[i]!.id)!
      const side = record.side
      const children = record.children
      let y: number
      if (children.length) {
        const childYs = children.map(child => vertical.get(child)!)
        y = (Math.min(...childYs) + Math.max(...childYs)) / 2
      } else {
        y = rows.get(side) ?? 0
        rows.set(side, y - row)
      }
      vertical.set(record.node.id, y)
    }
    const anchor = vertical.get(root) ?? 0
    for (const { node, depth, side } of records.values()) {
      set(node, side * depth * column, vertical.get(node.id)! - anchor)
    }
  } else {
    for (const { node, depth, rank } of records.values()) {
      if (mode === 'vertical') set(node, rank * column, depth * row)
      else set(node, depth * column, rank * row)
    }
  }

  return positions
}

export function boxBounds(boxes: Iterable<Box>): Box {
  let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity
  for (const { x, y, w, h } of boxes) {
    left = Math.min(left, x)
    top = Math.min(top, y)
    right = Math.max(right, x + w)
    bottom = Math.max(bottom, y + h)
  }
  return left === Infinity ? { x: 0, y: 0, w: 1, h: 1 } : { x: left, y: top, w: right - left, h: bottom - top }
}

export function intersects(a: Box, b: Box) {
  return a.x <= b.x + b.w && b.x <= a.x + a.w && a.y <= b.y + b.h && b.y <= a.y + a.h
}
