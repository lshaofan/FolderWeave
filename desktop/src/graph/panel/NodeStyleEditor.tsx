import type { NodeStyle } from '../../bridge/graph'
import type { GraphCopy } from '../copy'
import { dismissOnEscape } from '../NodeEditor'
import type { PanelCopy } from './copy'

const colors = ['background', 'border', 'color', 'cover'] as const
const definitions = { fontSize: { min: 10, max: 32 }, width: { min: 144, max: 400 } } as const
const invalidText = /[\p{Cc}\p{Cs}]/u

export function NodeStyleEditor({ t, p, style, pending, busy, disabled, conflict, onChange, onCancel, onSubmit }: {
  t: GraphCopy; p: PanelCopy; style: NodeStyle; pending: boolean; busy: boolean; disabled: boolean; conflict: boolean
  onChange: (style: NodeStyle) => void; onCancel: () => void; onSubmit: (style: NodeStyle) => void
}) {
  const iconLength = [...(style.icon ?? '')].length
  const iconGlyphs = style.icon ? [...new Intl.Segmenter(undefined, { granularity: 'grapheme' }).segment(style.icon)].length : 0
  const valid = colors.every(key => !style[key] || /^#[0-9a-f]{6}$/i.test(style[key]!))
    && validNumber(style, 'fontSize') && validNumber(style, 'width')
    && (!style.tag || !!style.tag.trim() && [...style.tag].length <= 40 && !invalidText.test(style.tag))
    && (!style.icon || iconLength <= 12 && iconGlyphs === 1 && !!style.icon.trim() && !invalidText.test(style.icon))

  function update<K extends keyof NodeStyle>(key: K, value: NodeStyle[K]) {
    const next = { ...style }
    if (value === undefined) delete next[key]
    else next[key] = value
    onChange(next)
  }
  function color(key: typeof colors[number], label: string) {
    return <label>{label}<input value={style[key] ?? ''} type="text" placeholder="#RRGGBB" autoComplete="off" maxLength={7}
      onChange={event => update(key, event.currentTarget.value || undefined)}/></label>
  }
  function number(key: keyof typeof definitions, label: string) {
    return <label>{label}<input type="number" {...definitions[key]} step={1} value={style[key] ?? ''}
      onChange={event => update(key, event.currentTarget.value === '' ? undefined : event.currentTarget.valueAsNumber)}/></label>
  }
  function choice(key: 'bold' | 'thumbnail' | 'inherit', label: string, yes: string, no: string) {
    return <label>{label}<select value={style[key] === undefined ? '' : String(style[key])}
      onChange={event => update(key, event.currentTarget.value === '' ? undefined : event.currentTarget.value === 'true')}>
      <option value="">{p.default}</option>
      <option value="true">{yes}</option><option value="false">{no}</option>
    </select></label>
  }

  return <form className="fw-graph-detail-form" aria-label={p.style} onKeyDown={event => {
    if (pending) dismissOnEscape(event, busy, onCancel)
  }} onSubmit={event => {
    event.preventDefault()
    if (pending && valid && !disabled && !busy && !conflict) onSubmit(style)
  }}>
    <fieldset disabled={disabled || busy}>
      {color('background', p.background)}
      {color('border', p.border)}
      {color('color', p.textColor)}
      <label>{p.icon}<input autoComplete="off" value={style.icon ?? ''}
        onChange={event => update('icon', event.currentTarget.value || undefined)}/></label>
      {number('fontSize', p.fontSize)}
      {choice('bold', p.bold, p.bold, p.normal)}
      {number('width', p.nodeWidth)}
      <label>{p.tag}<input value={style.tag ?? ''}
        onChange={event => update('tag', event.currentTarget.value || undefined)}/></label>
      {color('cover', p.cover)}
      {choice('thumbnail', p.thumbnail, p.show, p.hide)}
      {choice('inherit', p.inherit, p.yes, p.no)}
    </fieldset>
    {conflict && <p role="alert">{p.conflict}</p>}
    {!valid && <p role="alert">{p.invalid}</p>}
    <div className="fw-graph-actions">
      <button type="button" disabled={disabled || busy || conflict || !Object.keys(style).length} onClick={() => onChange({})}>{p.resetStyle}</button>
      <button type="button" disabled={!pending || busy} onClick={onCancel}>{t.cancel}</button>
      <button className="fw-graph-primary" type="submit" disabled={disabled || busy || conflict || !pending || !valid}>{p.saveStyle}</button>
    </div>
  </form>
}

function validNumber(style: NodeStyle, key: keyof typeof definitions) {
  const value = style[key]
  const { min, max } = definitions[key]
  return value === undefined || Number.isInteger(value) && value >= min && value <= max
}
