import type { HubSheetChart } from '../../bridge/hub'

const palette = ['var(--accent)', 'var(--success)', 'var(--warning)', 'var(--danger)']
const hue = (i: number) => palette[i] ?? `hsl(${Math.round((i * 137.5) % 360)} 65% 53%)`
const value = (v: number | null | undefined) => typeof v === 'number' && Number.isFinite(v) ? v : null
export function Chart({ chart, zh }: { chart: HubSheetChart; zh: boolean }) {
  if (!chart || !['bar', 'line', 'pie'].includes(chart.kind) || !Array.isArray(chart.categories) ||
    typeof chart.title !== 'string' || !chart.categories.every(label => typeof label === 'string') ||
    !Array.isArray(chart.series) || !chart.series.length || !chart.series.every(s =>
      typeof s?.name === 'string' && Array.isArray(s.values) && s.values.every(v => v === null || value(v) !== null))) {
    return <p>{zh ? '此图表暂不可用。' : 'Chart unavailable.'}</p>
  }
  const { series, categories, kind } = chart
  const n = series.reduce((max, s) => Math.max(max, s.values.length), categories.length)
  const title = chart.title || (zh ? '未命名图表' : 'Untitled chart')
  if (!n || n * series.length > 10000) return <p>{title} · {zh ? '无数据或已超出预览限制。' : 'Empty or too large to preview.'}</p>
  const labels = Array.from({length: n}, (_, i) => categories[i] || String(i + 1))
  const numbers = series.flatMap(s => s.values.map(v => value(v) ?? 0))
  const max = Math.max(0, ...numbers)
  const min = Math.min(0, ...numbers)
  const span = max - min || 1
  const y = (v: number) => 142 - (v - min) / span * 126
  const w = 288 / n
  const x = (i: number) => 44 + w * (i + 0.5)
  const pie = kind === 'pie'
  const total = series[0]!.values.reduce<number>((sum, v) => sum + Math.max(0, value(v) ?? 0), 0)
  const invalid = !Number.isFinite(span) || (pie && (!total || !Number.isFinite(total) || min < 0 || series.length !== 1))
  let offset = 0
  return <figure className="office-chart">
    <figcaption><span>{title}</span> · {kind === 'bar' ? zh ? '柱状图' : 'Bar' : pie ? zh ? '饼图' : 'Pie' : zh ? '折线图' : 'Line'}</figcaption>
    {invalid ? <p>{zh ? '仅显示图表数据。' : 'Chart data only.'}</p> :
    <svg role="img" aria-label={title} viewBox="0 0 344 172">
      {pie ? series[0]!.values.map((v, i) => {
        const size = (value(v) ?? 0) / total * 100
        const start = offset
        offset += size
        return size > 0 && <circle key={i} cx={172} cy={86} r={38} fill="none" stroke={hue(i)}
          strokeWidth={76} pathLength={100} strokeDasharray={size + ' 100'} strokeDashoffset={-start}
          transform="rotate(-90 172 86)"><title>{labels[i]} · {v}</title></circle>
      }) : <>
        <path d={`M44 16V142M44 ${y(0)}H332`} stroke="currentColor" opacity=".45" fill="none" />
        {[min,max].map((v,i) => <text key={i} x="41" y={y(v)+3} textAnchor="end">{v.toLocaleString(undefined,{maximumSignificantDigits:3})}</text>)}
        {labels.map((s,i) => i % Math.ceil(n/5) === 0 && <text key={i} x={x(i)} y={162} textAnchor="middle">{Array.from(s).slice(0,5).join('')}</text>)}
        {series.map((s, j) => <g key={j} fill={hue(j)}>
          {s.values.map((v,i) => {
            if (v === null || value(v) === null) return null
            const prev = value(s.values[i-1])
            const tip = <title>{s.name} · {labels[i]} · {v}</title>
            if (kind === 'bar') return <rect key={i} x={x(i) + w * .8 * (j/series.length - .5)}
              width={w * .8 / series.length} y={Math.min(y(0),y(v))} height={Math.abs(y(v) - y(0))}>{tip}</rect>
            return <g key={i}>
              {prev !== null && <line x1={x(i-1)} x2={x(i)} y1={y(prev)} y2={y(v)} stroke={hue(j)} strokeWidth="2" />}
              <circle cx={x(i)} cy={y(v)} r="3">{tip}</circle>
            </g>
          })}
        </g>)}
      </>}
    </svg>}
    <div className="office-legend">
      {(pie ? labels : series.map(s=>s.name)).map((label,i) =>
        <span key={i}><i style={{backgroundColor:hue(i)}} />{label || i+1}{pie && ' · ' + (value(series[0]!.values[i]) ?? '—')}</span>)}
    </div>
    <details><summary onKeyDown={event => {
      if (event.key === ' ') event.stopPropagation()
    }}>{zh ? '图表数据' : 'Chart data'}</summary>
      <table><thead><tr><th />{series.map((s,i) => <th key={i}>{s.name}</th>)}</tr></thead>
      <tbody>{labels.map((s,i) => <tr key={i}><th>{s}</th>
        {series.map((item,j) => <td key={j}>{value(item.values[i]) ?? '—'}</td>)}</tr>)}</tbody></table>
    </details>
  </figure>
}
