import type { CadDrawing, CadEntity, CadPoint } from '../../bridge/hub'
import type { CadAnchor } from '../../bridge/hubExcerpt'
import { transform, type Bounds, type Measurement } from './geometry'

// 与离线渲染器的三套图纸底色一致，不随工作台主题重映射。
export const palettes = {
  dark: ['#14181f', '#e8eef7', '#77ddff'],
  light: ['#ffffff', '#1c2430', '#0055a5'],
  blueprint: ['#0f2d52', '#f0f6ff', '#ffe98c'],
} as const
export type Display = { background: CadDrawing['background']; hidden: Set<string> }
export function displayFor(doc: CadDrawing, replay?: CadAnchor): Display {
  const hidden = new Set(
    replay?.hiddenLayers ?? doc.layers.filter((layer) => !layer.visible).map((layer) => layer.name),
  )
  // 旧摘录未存显隐信息，回跳时仅补开其定位层。新摘录沿用画面，不能擅自打开图层。
  if (replay && !replay.hiddenLayers) hidden.delete(replay.layer)
  return { hidden, background: Object.hasOwn(palettes, doc.background) ? doc.background : 'dark' }
}
export function captureAnchor(doc: CadDrawing, anchor: CadAnchor, display: Display): CadAnchor {
  if (doc.layers.every((layer) => display.hidden.has(layer.name) === !layer.visible)) return anchor
  return { ...anchor, hiddenLayers: Array.from(display.hidden) }
}
export function paint(
  canvas: HTMLCanvasElement,
  b: Bounds,
  a: CadAnchor,
  shown: CadEntity[],
  background: Display['background'],
  points: CadPoint[],
  mode?: Measurement,
  mark = false,
) {
  const w = canvas.clientWidth || 640,
    h = canvas.clientHeight || 360
  const dpr = Math.min(window.devicePixelRatio || 1, 2, 1920 / Math.max(w, h))
  canvas.width = Math.round(w * dpr)
  canvas.height = Math.round(h * dpr)
  const ctx = canvas.getContext('2d')
  if (!ctx) return
  const [paper, ink, accent] = palettes[background]
  const { px, py, scale } = transform(b, w, h, a)
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
  ctx.fillStyle = paper
  ctx.fillRect(0, 0, w, h)
  ctx.strokeStyle = ink
  ctx.fillStyle = ink
  ctx.lineWidth = 1.4
  for (const e of shown) {
    ctx.beginPath()
    if (e.type === 'text') {
      const height = e.height * scale
      ctx.font = Math.min(2048, height) + 'px sans-serif'
      e.content
        .split(/\r?\n/)
        .forEach((line, i) => ctx.fillText(line, px(e.position.x), py(e.position.y) + i * height * 1.2))
      continue
    }
    if (e.type === 'line') {
      ctx.moveTo(px(e.start.x), py(e.start.y))
      ctx.lineTo(px(e.end.x), py(e.end.y))
    } else {
      const start = e.type === 'circle' ? 0 : (-e.startAngleDeg * Math.PI) / 180
      const end = e.type === 'circle' ? -2 * Math.PI : (-e.endAngleDeg * Math.PI) / 180
      ctx.arc(px(e.center.x), py(e.center.y), e.radius * scale, start, end, true)
    }
    ctx.stroke()
  }
  ctx.strokeStyle = accent
  ctx.fillStyle = accent
  ctx.lineWidth = 2
  if (points.length) {
    ctx.beginPath()
    for (const p of points) ctx.lineTo(px(p.x), py(p.y))
    if (mode === 'area' && points.length >= 3) {
      ctx.closePath()
      ctx.globalAlpha = 0.22
      ctx.fill()
      ctx.globalAlpha = 1
    }
    ctx.stroke()
    for (const p of points) {
      ctx.beginPath()
      ctx.arc(px(p.x), py(p.y), 4, 0, 2 * Math.PI)
      ctx.fill()
    }
  }
  if (mark && shown.length) {
    ctx.beginPath()
    ctx.arc(w / 2, h / 2, 8, 0, 2 * Math.PI)
    ctx.moveTo(w / 2 - 12, h / 2)
    ctx.lineTo(w / 2 + 12, h / 2)
    ctx.moveTo(w / 2, h / 2 - 12)
    ctx.lineTo(w / 2, h / 2 + 12)
    ctx.stroke()
  }
}
