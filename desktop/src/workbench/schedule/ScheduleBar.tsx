import { useRef, useState } from 'react'
import { dayShift, rangeLabel, type Dates } from './model'
type Props = {
  dates: Dates
  title: string
  zh: boolean
  days: number
  disabled: boolean
  left: number
  width: number
  color?: string
  onEdit: (dates: Dates) => void
}

export function ScheduleBar({ dates, title, zh, days, disabled, left, width, color, onEdit }: Props) {
  const drag = useRef<{ x: number; id: number; width: number; original: Dates; edit: Props['onEdit'] } | undefined>(
    undefined,
  )
  const [shift, setShift] = useState(0)
  const moved = useRef(false)
  const reset = () => {
    drag.current = undefined
    setShift(0)
  }

  return (
    <button
      type="button"
      className="hub-timeline-bar schedule-bar"
      disabled={disabled}
      style={{
        left: left + '%',
        width: width + '%',
        backgroundColor: color ?? 'var(--accent)',
        transform: shift ? 'translateX(' + (shift / days) * (drag.current?.width ?? 0) + 'px)' : undefined,
      }}
      aria-label={(zh ? '调整日期 · ' : 'Adjust dates · ') + title}
      title={
        title +
        ' · ' +
        rangeLabel(dates) +
        (disabled ? '' : zh ? ' · 拖动或按左右键改期' : ' · Drag or use arrow keys to reschedule')
      }
      onPointerDown={(e) => {
        if (disabled || e.button !== 0 || drag.current) return
        moved.current = false
        const width = e.currentTarget.parentElement?.getBoundingClientRect().width
        if (!width) return
        e.currentTarget.setPointerCapture?.(e.pointerId)
        drag.current = { x: e.clientX, id: e.pointerId, width, original: dates, edit: onEdit }
      }}
      onPointerMove={(e) => {
        const d = drag.current
        if (!d || d.id !== e.pointerId) return
        const delta = e.clientX - d.x
        if (Math.abs(delta) >= 3) moved.current = true
        if (moved.current) setShift(Math.round((delta * days) / d.width))
      }}
      onPointerUp={(e) => {
        const d = drag.current
        if (!d || d.id !== e.pointerId) return
        const offset = Math.round(((e.clientX - d.x) * days) / d.width)
        reset()
        if (moved.current && !disabled && offset) {
          const result = dayShift(d.original, offset)
          if (result) d.edit(result)
        }
      }}
      onLostPointerCapture={reset}
      onPointerCancel={() => {
        moved.current = true
        reset()
      }}
      onClick={(e) => {
        e.stopPropagation()
        if (!moved.current || e.detail === 0) onEdit(dates)
        moved.current = false
      }}
      onDoubleClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (e.nativeEvent.isComposing) return
        if (e.key === 'Escape') {
          moved.current = true
          reset()
          return
        }
        if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return
        e.preventDefault()
        const value = dayShift(dates, e.key === 'ArrowRight' ? 1 : -1)
        if (value) onEdit(value)
      }}
    ></button>
  )
}
