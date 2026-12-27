import { createContext, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react'
import type { CadDrawing, CadPoint, CadSpace } from '../../bridge/hub'
import type { CadAnchor } from '../../bridge/hubExcerpt'
import { bounds, fit, measure, num, snap, transform, type Measurement } from './geometry'
import { paint, type Display } from './paint'
import { PrintDrawing } from './PrintDrawing'
import './technical.css'

export const CadDisplay = createContext<Display | undefined>(undefined)
type Props = {
  doc: CadDrawing
  a: CadAnchor
  zh: boolean
  set?: (a: CadAnchor) => void
  panel?: RefObject<HTMLCanvasElement | null>
  display: Display
  onDisplay: (display: Display) => void
  onInvalid?: (invalid: boolean) => void
}

export function Drawing({ doc, a, zh, set, panel, display, onDisplay, onInvalid }: Props) {
  const t = (cn: string, en: string) => (zh ? cn : en)
  const local = useRef<HTMLCanvasElement>(null)
  const ref = panel ?? local
  const space = a.space ?? 'model'
  const { hidden, background } = display
  const [popup, show] = useState<'layers' | 'more'>()
  const [printing, print] = useState('')
  const [mode, tool] = useState<Measurement>()
  const [points, plot] = useState<CadPoint[]>([])
  const [coords, edit] = useState({ x: '', y: '' })
  const [edits, typing] = useState<Partial<Record<'x' | 'y', string>>>({})
  const [frame, framing] = useState(false)
  const [selection, rect] = useState<{ left: number; top: number; width: number; height: number }>()
  const drag = useRef<{ id: number; x: number; y: number; origin: CadAnchor; scale: number } | null>(null)
  const all = useMemo(() => doc.entities.filter((e) => e.space === space), [doc, space])
  const layers = useMemo(() => [...new Set(all.map((e) => e.layer))], [all])
  const shown = useMemo(() => all.filter((e) => !hidden.has(e.layer)), [all, hidden])
  const allowed = useMemo(() => bounds(all, 'anchor'), [all])
  const box = useMemo(() => (shown.length ? bounds(shown) : allowed), [shown, allowed])
  const result = mode && measure(mode, points)
  const limit = (x: number, min: number, max: number) => Math.max(min, Math.min(max, x))
  const outside = (key: 'x' | 'y', value: string | undefined) => {
    if (value === undefined) return false
    const n = Number(value)
    return (
      value === '' ||
      !Number.isFinite(n) ||
      (key === 'x' ? n < allowed.left || n > allowed.right : n < allowed.bottom || n > allowed.top)
    )
  }
  const invalid = outside('x', edits.x) || outside('y', edits.y)
  useLayoutEffect(() => onInvalid?.(invalid || !shown.length || frame), [invalid, onInvalid, shown.length, frame])
  function update(next: CadAnchor) {
    typing({})
    if (next.space === space)
      set?.({
        ...next,
        x: limit(next.x, allowed.left, allowed.right),
        y: limit(next.y, allowed.bottom, allowed.top),
      })
    else set?.(next)
  }
  function reset(next?: Measurement) {
    framing(false)
    rect(undefined)
    tool(next)
    plot([])
    edit({ x: '', y: '' })
    show(undefined)
  }
  function switchSpace(next: CadSpace) {
    const view = fit(doc, next, hidden)
    if (view) {
      reset()
      update(view)
    }
  }
  function add(point: CadPoint) {
    plot((previous) => (mode === 'distance' && previous.length === 2 ? [point] : [...previous, point]))
    edit({ x: '', y: '' })
  }
  function alter(next: Display) {
    onDisplay(next)
  }
  function toggle(layer: string) {
    const next = new Set(hidden)
    if (next.has(layer)) next.delete(layer)
    else next.add(layer)
    const fitted = fit(doc, space, next)
    if (fitted) {
      const prior = fit(doc, space, hidden)
      const selected = next.has(a.layer) ? fitted.layer : a.layer
      const atFit = prior && a.x === prior.x && a.y === prior.y && a.zoom === 1
      if (atFit || !shown.length) update({ ...fitted, layer: selected })
      else if (selected !== a.layer) update({ ...a, layer: selected })
    }
    alter({ ...display, hidden: next })
    plot([])
  }
  function zoom(amount: number) {
    update({ ...a, zoom: limit(a.zoom * amount, 0.125, 256) })
  }
  useLayoutEffect(() => {
    const canvas = ref.current
    if (!canvas) return
    const redraw = () => paint(canvas, box, a, shown, background, points, mode, !!panel)
    redraw()
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(redraw)
    observer.observe(canvas)
    return () => observer.disconnect()
  }, [a, background, box, points, mode, panel, ref, shown])
  useLayoutEffect(() => {
    const canvas = ref.current
    if (!canvas || !set) return
    const wheel = (e: WheelEvent) => {
      if (!e.deltaY) return
      e.stopPropagation()
      e.preventDefault()
      const r = canvas.getBoundingClientRect()
      const point = transform(box, r.width, r.height, a).point(e.clientX - r.left, e.clientY - r.top)
      const next = limit(a.zoom * (e.deltaY < 0 ? 1.25 : 0.8), 0.125, 256)
      const k = a.zoom / next
      update({ ...a, x: point.x + (a.x - point.x) * k, y: point.y + (a.y - point.y) * k, zoom: next })
    }
    canvas.addEventListener('wheel', wheel, { passive: false })
    return () => canvas.removeEventListener('wheel', wheel)
  })
  const coord = (key: 'x' | 'y') => (
    <label>
      {key.toUpperCase()}
      <input
        type="number"
        className="hub-input"
        step="any"
        value={mode ? coords[key] : (edits[key] ?? a[key])}
        aria-invalid={!mode && outside(key, edits[key])}
        onBlur={() => {
          if (!outside(key, edits[key])) typing((old) => ({ ...old, [key]: undefined }))
        }}
        onChange={(e) => {
          if (mode) edit({ ...coords, [key]: e.target.value })
          else {
            typing({ ...edits, [key]: e.target.value })
            if (!outside(key, e.target.value)) set?.({ ...a, [key]: e.target.valueAsNumber })
          }
        }}
      />
    </label>
  )
  const button = (label: string, action: () => void, active?: boolean, disabled = false) => (
    <button
      className="hub-btn hub-btn--sm"
      type="button"
      disabled={disabled}
      aria-pressed={active}
      onClick={action}
    >
      {label}
    </button>
  )
  const spaceLabel = (key: CadSpace) => (key === 'model' ? t('模型', 'Model') : t('布局', 'Layout'))
  return (
    <div
      className="cad-view"
      onKeyDown={(e) => {
        if (e.key === 'Escape' && (popup || mode || frame)) {
          e.preventDefault()
          e.stopPropagation()
          if (popup) show(undefined)
          else reset()
        }
      }}
    >
      {set && (
        <div className="cad-tools">
          {(['model', 'layout'] as const).map((key) => (
            <span key={key}>
              {button(
                spaceLabel(key),
                () => switchSpace(key),
                space === key,
                !doc.entities.some((e) => e.space === key),
              )}
            </span>
          ))}
          {button(t('图层', 'Layers'), () => show(popup === 'layers' ? undefined : 'layers'), popup === 'layers')}
          {panel &&
            button(
              t('框选放大', 'Zoom to box'),
              () => {
                framing(!frame)
                show(undefined)
              },
              frame,
              !shown.length,
            )}
          {!panel && (
            <>
              {button(
                t('距离', 'Distance'),
                () => reset(mode === 'distance' ? undefined : 'distance'),
                mode === 'distance',
                !shown.length,
              )}
              {button(
                t('面积', 'Area'),
                () => reset(mode === 'area' ? undefined : 'area'),
                mode === 'area',
                !shown.length,
              )}
            </>
          )}
          {button(t('更多', 'More'), () => show(popup === 'more' ? undefined : 'more'), popup === 'more')}
        </div>
      )}
      {popup === 'layers' && (
        <div className="cad-popup">
          {layers.map((name) => (
            <label key={name}>
              <input type="checkbox" checked={!hidden.has(name)} onChange={() => toggle(name)} />
              {name}
            </label>
          ))}
          {button(t('收起', 'Done'), () => show(undefined))}
        </div>
      )}
      {popup === 'more' && (
        <div className="cad-popup">
          <label>
            {t('背景', 'Background')}
            <select
              className="hub-select"
              value={background}
              onChange={(e) => alter({ ...display, background: e.target.value as Display['background'] })}
            >
              <option value="dark">{t('深色', 'Dark')}</option>
              <option value="light">{t('浅色', 'Light')}</option>
              <option value="blueprint">{t('蓝图', 'Blueprint')}</option>
            </select>
          </label>
          {button(
            t('打印 / PDF', 'Print / PDF'),
            () => {
              show(undefined)
              print(ref.current!.toDataURL('image/png'))
            },
            undefined,
            !shown.length,
          )}
          {button(t('收起', 'Done'), () => show(undefined))}
        </div>
      )}
      {(mode || (panel && set)) && (
        <div className="cad-tools">
          {!mode && (
            <label>
              {t('定位图层', 'Target layer')}
              <select
                title={a.layer}
                value={a.layer}
                className="hub-select"
                onChange={(e) => update({ ...a, layer: e.target.value })}
              >
                {layers
                  .filter((l) => !hidden.has(l))
                  .map((l) => (
                    <option key={l}>{l}</option>
                  ))}
              </select>
            </label>
          )}
          {coord('x')}
          {coord('y')}
          {mode && (
            <>
              {button(
                t('加点', 'Add point'),
                () => add({ x: Number(coords.x), y: Number(coords.y) }),
                undefined,
                !coords.x || !coords.y || !shown.length,
              )}
              {button(t('清除', 'Clear'), () => reset(mode))}
              {button(t('完成', 'Done'), () => reset())}
            </>
          )}
        </div>
      )}
      <div className="cad-stage">
        <canvas
          data-cad-space={space}
          aria-label={spaceLabel(space) + t('图纸', ' drawing')}
          ref={ref}
          tabIndex={set ? 0 : -1}
          style={{ cursor: !set ? 'default' : mode || frame ? 'crosshair' : 'grab' }}
          onKeyDown={(e) => {
            if (!set) return
            const scale = transform(box, e.currentTarget.clientWidth, e.currentTarget.clientHeight, a).scale
            const k = 24 / scale
            const move: Record<string, CadPoint> = {
              ArrowLeft: { x: -k, y: 0 },
              ArrowRight: { x: k, y: 0 },
              ArrowUp: { x: 0, y: k },
              ArrowDown: { x: 0, y: -k },
            }
            const delta = move[e.key]
            if (!delta) return
            e.preventDefault()
            e.stopPropagation()
            update({ ...a, x: a.x + delta.x, y: a.y + delta.y })
          }}
          onPointerDown={(e) => {
            if (!set || e.button !== 0 || !shown.length) return
            e.stopPropagation()
            if (popup) {
              show(undefined)
              return
            }
            e.currentTarget.setPointerCapture?.(e.pointerId)
            const r = e.currentTarget.getBoundingClientRect()
            drag.current = {
              id: e.pointerId,
              x: e.clientX,
              y: e.clientY,
              origin: a,
              scale: transform(box, r.width, r.height, a).scale,
            }
          }}
          onPointerMove={(e) => {
            const d = drag.current
            if (!d || d.id !== e.pointerId || Math.hypot(e.clientX - d.x, e.clientY - d.y) < 3) return
            if (frame) {
              const r = e.currentTarget.getBoundingClientRect()
              rect({
                left: Math.min(d.x, e.clientX) - r.left,
                top: Math.min(d.y, e.clientY) - r.top,
                width: Math.abs(d.x - e.clientX),
                height: Math.abs(d.y - e.clientY),
              })
              return
            }
            update({
              ...d.origin,
              x: d.origin.x - (e.clientX - d.x) / d.scale,
              y: d.origin.y + (e.clientY - d.y) / d.scale,
            })
          }}
          onPointerCancel={() => {
            drag.current = null
            rect(undefined)
          }}
          onPointerUp={(e) => {
            const d = drag.current
            drag.current = null
            if (!d || d.id !== e.pointerId) return
            const r = e.currentTarget.getBoundingClientRect()
            if (frame) {
              rect(undefined)
              const width = Math.abs(e.clientX - d.x),
                height = Math.abs(e.clientY - d.y)
              if (width < 4 || height < 4) return
              const center = transform(box, r.width, r.height, a).point(
                (d.x + e.clientX) / 2 - r.left,
                (d.y + e.clientY) / 2 - r.top,
              )
              update({
                ...a,
                ...center,
                zoom: limit(a.zoom * Math.min(r.width / width, r.height / height), 0.125, 256),
              })
              framing(false)
              return
            }
            if (Math.hypot(e.clientX - d.x, e.clientY - d.y) >= 3) return
            const p = transform(box, r.width, r.height, a).point(e.clientX - r.left, e.clientY - r.top)
            const point = snap(p, shown, 9 / d.scale)
            if (mode) add(point)
            else update({ ...a, ...point })
          }}
        />
        {selection && <div className="cad-selection" style={selection} />}
      </div>
      {frame && <span className="cad-status">{t('拖动框选需要放大的区域', 'Drag a box to zoom in')}</span>}
      {invalid && (
        <span className="cad-status" role="alert">
          {t('请填写图纸范围内的坐标', 'Enter coordinates within the drawing')}
        </span>
      )}
      {!shown.length && <span className="cad-status">{t('图层已隐藏', 'All layers hidden')}</span>}
      {mode && shown.length > 0 && (
        <span className="cad-status" role="status">
          {mode === 'distance' ? t('距离', 'Distance') : t('面积', 'Area')} ·{' '}
          {result === undefined ? (
            t('点选端点或输入坐标', 'Pick points or enter coordinates')
          ) : (
            <>
              <strong>{num(result)}</strong>{' '}
              {mode === 'distance' ? t('图纸单位', 'drawing units') : t('平方图纸单位', 'square units')}
            </>
          )}
        </span>
      )}
      {set && (
        <div className="cad-tools cad-footer">
          <span title={a.layer}>
            {a.layer} · {num(a.x)}, {num(a.y)}
          </span>
          <button className="hub-btn hub-btn--sm" aria-label={t('缩小图纸', 'Zoom out')} onClick={() => zoom(0.8)}>
            −
          </button>
          {num(a.zoom * 100)}%
          <button className="hub-btn hub-btn--sm" aria-label={t('放大图纸', 'Zoom in')} onClick={() => zoom(1.25)}>
            +
          </button>
          {button(t('适应', 'Fit'), () => switchSpace(space))}
        </div>
      )}
      {printing && <PrintDrawing image={printing} zh={zh} close={() => print('')} />}
    </div>
  )
}
