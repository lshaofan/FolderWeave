import { useRef, type PointerEvent, type RefObject } from 'react'
import type { Rect } from '../../bridge/hubExcerpt'
import { whole } from './anchors'

export function crop(el: HTMLImageElement, rect: Rect) {
  const w = el.naturalWidth,
    h = el.naturalHeight
  if (!w || !h) throw Error()
  const canvas = document.createElement('canvas')
  const scale = Math.min(1, 1024 / Math.max(w * rect.width, h * rect.height))
  canvas.width = Math.max(1, Math.round(w * rect.width * scale))
  canvas.height = Math.max(1, Math.round(h * rect.height * scale))
  const ctx = canvas.getContext('2d')
  if (!ctx) throw Error()
  ctx.drawImage(el, w * rect.x, h * rect.y, w * rect.width, h * rect.height, 0, 0, canvas.width, canvas.height)
  return canvas.toDataURL('image/png')
}
const clamp = (v: number) => Math.max(0, Math.min(1, v))
export function ImageBox({
  src,
  image,
  rect,
  set,
  ready,
  zh,
}: {
  src: string
  image: RefObject<HTMLImageElement | null>
  rect: Rect
  set?: ((rect: Rect) => void) | undefined
  ready: (ok: boolean) => void
  zh: boolean
}) {
  const start = useRef<{ x: number; y: number; id: number } | undefined>(undefined)
  const point = (e: PointerEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect()
    return { x: clamp((e.clientX - r.left) / r.width), y: clamp((e.clientY - r.top) / r.height) }
  }
  const move = (e: PointerEvent<HTMLDivElement>) => {
    const origin = start.current
    if (!origin || origin.id !== e.pointerId || !set) return
    const { x, y } = point(e)
    if (x !== origin.x && y !== origin.y)
      set({
        x: Math.min(origin.x, x),
        y: Math.min(origin.y, y),
        width: Math.abs(x - origin.x),
        height: Math.abs(y - origin.y),
      })
  }
  return (
    <>
      {set && (
        <div className="excerpt-line">
          {(['x', 'y', 'width', 'height'] as const).map((k, i) => (
            <label key={k}>
              {(zh ? ['左', '上', '宽', '高'] : ['Left', 'Top', 'Width', 'Height'])[i]} %
              <input
                type="number"
                className="hub-input"
                step="0.1"
                min={0}
                max={100}
                value={Math.round(rect[k] * 1000) / 10}
                onChange={(e) => set({ ...rect, [k]: +e.target.value / 100 })}
              />
            </label>
          ))}
          <button className="hub-btn" onClick={() => set(whole)}>
            {zh ? '重选整图' : 'Full image'}
          </button>
        </div>
      )}
      <div
        className="excerpt-image"
        onPointerDown={(e) => {
          if (!set || e.button !== 0) return
          e.preventDefault()
          e.currentTarget.setPointerCapture?.(e.pointerId)
          start.current = { ...point(e), id: e.pointerId }
        }}
        onPointerMove={move}
        onPointerUp={(e) => {
          move(e)
          start.current = undefined
        }}
        onPointerCancel={() => {
          start.current = undefined
        }}
      >
        <img
          src={src}
          draggable={false}
          alt={zh ? '原图' : 'Source'}
          ref={image}
          onLoad={() => ready(true)}
          onError={() => ready(false)}
        />
        <div
          data-highlight=""
          style={{
            left: rect.x * 100 + '%',
            top: rect.y * 100 + '%',
            width: rect.width * 100 + '%',
            height: rect.height * 100 + '%',
          }}
        />
      </div>
    </>
  )
}
