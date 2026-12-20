import type { EdgeStyle } from '../../bridge/graph'
import type { PanelCopy } from './copy'

const anchors = ['auto', 'top', 'right', 'bottom', 'left'] as const
const directions = ['none', 'forward', 'both'] as const
const lines = ['straight', 'curve', 'elbow'] as const
const patterns = ['solid', 'dashed', 'dotted'] as const

export function RelationStyleFields({ style, p, onChange }: {
  style: EdgeStyle; p: PanelCopy; onChange: (style: EdgeStyle) => void
}) {
  function update<K extends keyof EdgeStyle>(key: K, value: EdgeStyle[K]) {
    const next = { ...style }
    if (value === undefined) delete next[key]
    else next[key] = value
    onChange(next)
  }

  function select<T extends typeof anchors[number] | typeof directions[number] | typeof lines[number] | typeof patterns[number]>(
    label: string, values: readonly T[], value: T | undefined, set: (next?: T) => void,
  ) {
    return <label>{label}<select value={value ?? ''} onChange={event => set(values.find(item => item === event.currentTarget.value))}>
      <option value="">{p.default}</option>
      {values.map(item => <option key={item} value={item}>{p[item]}</option>)}
    </select></label>
  }

  return <>
    {select(p.direction, directions, style.direction, value => update('direction', value))}
    {select(p.line, lines, style.line, value => update('line', value))}
    {select(p.dash, patterns, style.dash, value => update('dash', value))}
    <label>{p.lineColor}<input value={style.color ?? ''} placeholder="#RRGGBB" autoComplete="off" maxLength={7}
      onChange={event => update('color', event.currentTarget.value || undefined)}/></label>
    <label>{p.lineWidth}<input type="number" min={1} max={8} step={1} value={style.width ?? ''}
      onChange={event => update('width', event.currentTarget.value === '' ? undefined : event.currentTarget.valueAsNumber)}/></label>
    <label>{p.lineLabel}<input value={style.label ?? ''} maxLength={80}
      onChange={event => update('label', event.currentTarget.value || undefined)}/></label>
    {select(p.start, anchors, style.start, value => update('start', value))}
    {select(p.end, anchors, style.end, value => update('end', value))}
    <label className="fw-graph-check"><input type="checkbox" checked={style.hidden ?? false}
      onChange={event => update('hidden', event.currentTarget.checked || undefined)}/>{p.hidden}</label>
  </>
}
