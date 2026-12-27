import type { CadDrawing, CadEntity, CadPoint, CadSpace } from '../../bridge/hub'
import type { CadAnchor } from '../../bridge/hubExcerpt'

export type Bounds = { left: number; right: number; bottom: number; top: number }
export type Measurement = 'distance' | 'area'
export const num = (value: number) => String(Number(value.toFixed(6)))
const finite = (p: CadPoint) => p && Number.isFinite(p.x) && Number.isFinite(p.y)
function supported(e: CadEntity) {
  if (!e || !e.layer || !['model', 'layout'].includes(e.space)) return false
  switch (e.type) {
    case 'line':
      return finite(e.start) && finite(e.end)
    case 'text':
      return finite(e.position) && Number.isFinite(e.height) && e.height > 0 && typeof e.content === 'string'
    case 'arc':
    case 'circle':
      return (
        finite(e.center) &&
        Number.isFinite(e.radius) &&
        e.radius > 0 &&
        (e.type === 'circle' || (Number.isFinite(e.startAngleDeg) && Number.isFinite(e.endAngleDeg)))
      )
    default:
      return false
  }
}
// 每个图元只量一次。使用与绘制相同的字体，按字号折算成图纸单位。
const textWidths = new WeakMap<CadEntity, number>()
let textMetrics: CanvasRenderingContext2D | null | undefined
function labelWidth(entity: Extract<CadEntity, { type: 'text' }>, lines: string[]) {
  const cached = textWidths.get(entity)
  if (cached !== undefined) return cached
  if (textMetrics === undefined && typeof document !== 'undefined') {
    textMetrics = document.createElement('canvas').getContext('2d')
    if (textMetrics) textMetrics.font = '100px sans-serif'
  }
  let width = 0
  for (const line of lines) {
    const units = Array.from(line).length
    const measured = textMetrics?.measureText?.(line)?.width
    width = Math.max(width, Math.min(2 * units, measured ? measured / 100 : units))
  }
  textWidths.set(entity, width)
  return width
}
// 取景仅用可见图元实际范围。宿主校验另用本空间的全部图元及文字宽度上限。
export function bounds(entities: CadEntity[], purpose: 'view' | 'anchor' = 'view'): Bounds {
  let left = Infinity,
    right = -Infinity,
    bottom = Infinity,
    top = -Infinity
  function add(x: number, y: number) {
    left = Math.min(left, x)
    right = Math.max(right, x)
    bottom = Math.min(bottom, y)
    top = Math.max(top, y)
  }
  for (const e of entities) {
    if (e.type === 'line') {
      add(e.start.x, e.start.y)
      add(e.end.x, e.end.y)
    } else if (e.type === 'text') {
      const { x, y } = e.position
      const lines = purpose === 'anchor' ? e.content.split('\n') : e.content.split(/\r?\n/)
      const h = purpose === 'anchor' ? Math.max(1, e.height) : e.height
      const width =
        purpose === 'anchor'
          ? 2 * lines.reduce((max, line) => Math.max(max, Array.from(line).length), 1)
          : labelWidth(e, lines)
      add(x, y - h * (0.4 + 1.2 * (lines.length - 1)))
      add(x + h * width, y + 1.3 * h)
    } else {
      const { x, y } = e.center
      add(x - e.radius, y - e.radius)
      add(x + e.radius, y + e.radius)
    }
  }
  return { left, right, bottom, top }
}
export function fit(doc: CadDrawing, space: CadSpace, hidden?: Set<string>): CadAnchor | undefined {
  const all = doc.entities.filter((e) => e.space === space)
  const shown = all.filter((e) => !hidden?.has(e.layer))
  const first = shown[0] ?? all[0]
  if (!first) return
  const b = bounds(shown.length ? shown : all)
  return {
    type: 'cadCoordLayer',
    space,
    layer: first.layer,
    zoom: 1,
    x: (b.left + b.right) / 2,
    y: (b.bottom + b.top) / 2,
  }
}
export function startCad(doc?: CadDrawing | null) {
  if (!doc || !Array.isArray(doc.layers) || !Array.isArray(doc.entities) || !doc.entities.length) return
  const names = new Set(doc.layers.map((l) => l?.name))
  if (names.size !== doc.layers.length || !doc.entities.every((e) => supported(e) && names.has(e.layer))) return
  const hidden = new Set(doc.layers.filter((l) => !l.visible).map((l) => l.name))
  return fit(doc, doc.activeSpace, hidden) ?? fit(doc, doc.entities[0]!.space, hidden)
}
export function validCad(doc: CadDrawing, a: CadAnchor) {
  if (a.hiddenLayers !== undefined) {
    const names = new Set(doc.layers.map((l) => l.name))
    if (
      !Array.isArray(a.hiddenLayers) ||
      a.hiddenLayers.length > 1024 ||
      new Set(a.hiddenLayers).size !== a.hiddenLayers.length ||
      a.hiddenLayers.some(
        (l) => typeof l !== 'string' || !names.has(l) || l === a.layer || Array.from(l).length > 128,
      )
    )
      return false
  }
  const entries = doc.entities.filter((e) => e.space === (a.space ?? 'model'))
  const b = bounds(entries, 'anchor')
  return (
    entries.some((e) => e.layer === a.layer) &&
    Number.isFinite(a.zoom) &&
    a.zoom > 0 &&
    finite(a) &&
    a.x >= b.left &&
    a.x <= b.right &&
    a.y >= b.bottom &&
    a.y <= b.top
  )
}
export function measure(mode: Measurement, points: CadPoint[]) {
  const origin = points[0]
  if (!origin || points.length < (mode === 'distance' ? 2 : 3)) return
  if (mode === 'distance') return Math.hypot(points[1]!.x - origin.x, points[1]!.y - origin.y)
  // 先平移至首点，避免大地坐标下的乘积消减。
  let value = 0
  for (let i = 2; i < points.length; i++) {
    const a = points[i - 1]!,
      b = points[i]!
    value += (a.x - origin.x) * (b.y - origin.y) - (a.y - origin.y) * (b.x - origin.x)
  }
  return Math.abs(value) / 2
}
export function transform(b: Bounds, w: number, h: number, a: CadAnchor) {
  const extent = Math.max(b.right - b.left, b.top - b.bottom) || 1
  const scale = Math.min(w / (b.right - b.left + extent * 0.18), h / (b.top - b.bottom + extent * 0.18)) * a.zoom
  return {
    scale,
    px: (x: number) => w / 2 + (x - a.x) * scale,
    py: (y: number) => h / 2 - (y - a.y) * scale,
    point: (x: number, y: number) => ({ x: a.x + (x - w / 2) / scale, y: a.y - (y - h / 2) / scale }),
  }
}
export function snap(point: CadPoint, entities: CadEntity[], range: number) {
  let best = point,
    min = range
  for (const e of entities) {
    const candidates = e.type === 'line' ? [e.start, e.end] : e.type === 'text' ? [e.position] : [e.center]
    for (const candidate of candidates) {
      const d = Math.hypot(candidate.x - point.x, candidate.y - point.y)
      if (d < min) {
        best = candidate
        min = d
      }
    }
  }
  return best
}
