import { useMemo } from 'react'
import type { Box, Point } from './layout'
import type { CanvasCopy } from './copy'

export function Minimap({ t, bounds, view, positions, center }: {
  t: CanvasCopy; bounds: Box; view: Box; positions: ReadonlyMap<string, Box>; center: (point: Point) => void
}) {
  const width = 144, height = 96
  const scale = Math.min((width - 8) / bounds.w, (height - 8) / bounds.h)
  const dx = (width - bounds.w * scale) / 2 - bounds.x * scale
  const dy = (height - bounds.h * scale) / 2 - bounds.y * scale
  const path = useMemo(() => {
    const stride = Math.max(1, Math.ceil(positions.size / 1800))
    let index = 0
    let points = ''
    for (const box of positions.values()) {
      if (index++ % stride > 0) continue
      const x = Math.round(box.x * scale + dx), y = Math.round(box.y * scale + dy)
      const w = Math.max(1, Math.round(box.w * scale)), h = Math.max(1, Math.round(box.h * scale))
      points += `M${x},${y}h${w}v${h}h-${w}z`
    }
    return points
  }, [positions, scale, dx, dy])
  return <button className="fw-canvas-minimap" type="button" aria-label={t.moveTo} title={t.minimap}
    onClick={event => {
      if (!event.detail) { center({ x: bounds.x + bounds.w / 2, y: bounds.y + bounds.h / 2 }); return }
      const rect = event.currentTarget.getBoundingClientRect()
      center({ x: ((event.clientX - rect.left) / rect.width * width - dx) / scale,
        y: ((event.clientY - rect.top) / rect.height * height - dy) / scale })
    }}
    onKeyDown={event => {
      const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[event.key]
      if (!step) return
      event.preventDefault()
      center({ x: view.x + view.w / 2 + step[0]! * view.w * .25, y: view.y + view.h / 2 + step[1]! * view.h * .25 })
    }}>
    <svg viewBox={`0 0 ${width} ${height}`} aria-hidden="true">
      <path d={path}/>
      <rect x={view.x * scale + dx} y={view.y * scale + dy} width={view.w * scale} height={view.h * scale}/>
    </svg>
  </button>
}
