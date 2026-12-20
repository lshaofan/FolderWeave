import { useRef, useState } from 'react'

const minimum = 280
const maximum = 720
const defaultWidth = 380
const clamp = (width: number) => Math.max(minimum, Math.min(maximum, Math.round(width)))

export function usePanelWidth(storageKey: string | undefined) {
  const key = storageKey ? `folderweave:graph-panel-width:${storageKey}` : undefined
  const [width, setWidth] = useState(() => {
    if (!key) return defaultWidth
    try {
      const remembered = Number(localStorage.getItem(key))
      return remembered > 0 ? clamp(remembered) : defaultWidth
    } catch {
      return defaultWidth
    }
  })
  const [moving, setMoving] = useState<number>()
  function save(next: number) {
    const chosen = clamp(next)
    setWidth(chosen)
    if (key) {
      try { localStorage.setItem(key, String(chosen)) } catch { /* 当前窗口仍保留宽度 */ }
    }
  }
  return { width: moving ?? width, save, setMoving }
}

export function PanelResize({ label, width, save, setMoving }: ReturnType<typeof usePanelWidth> & { label: string }) {
  const drag = useRef<{ x: number; width: number }>(null)
  function actualWidth(handle: HTMLElement) {
    return handle.nextElementSibling?.getBoundingClientRect().width || width
  }
  return <div className="fw-graph-detail-resize" role="separator" tabIndex={0} aria-label={label}
    aria-orientation="vertical" aria-valuenow={width} aria-valuemin={minimum} aria-valuemax={maximum}
    onDoubleClick={() => save(defaultWidth)} onKeyDown={event => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
      event.preventDefault()
      save(actualWidth(event.currentTarget) + (event.key === 'ArrowLeft' ? 16 : -16))
    }} onPointerDown={event => {
      if (event.button !== 0) return
      drag.current = { x: event.clientX, width: actualWidth(event.currentTarget) }
      event.currentTarget.setPointerCapture(event.pointerId)
    }} onPointerMove={event => {
      if (drag.current) setMoving(clamp(drag.current.width + drag.current.x - event.clientX))
    }} onPointerUp={event => {
      if (drag.current && drag.current.x !== event.clientX) save(drag.current.width + drag.current.x - event.clientX)
      drag.current = null
      setMoving(undefined)
    }} onLostPointerCapture={() => { drag.current = null; setMoving(undefined) }}/>
}
