import { useRef } from 'react'
import type { Anchor } from '../../bridge/hubExcerpt'
import type { HubFilePreviewReply } from '../../bridge/hub'
import { coords, column } from './anchors'
type Cells = Extract<Anchor, { type: 'sheetCellRange' }>
export function region(p: HubFilePreviewReply, a: Cells) {
  const rows = p.sheets?.length
    ? p.sheets.find((s) => s.name === a.sheet)?.rows
    : a.sheet === 'Sheet1'
      ? p.rows
      : undefined
  const first = coords(a.startCell),
    last = coords(a.endCell)
  const valid =
    rows &&
    first &&
    last &&
    first.r <= last.r &&
    first.c <= last.c &&
    rows.length > last.r &&
    rows.some((r) => r.length > last.c)
  const text = valid
    ? rows
        .slice(first.r, last.r + 1)
        .map((r) => r.slice(first.c, last.c + 1).join('\t'))
        .join('\n')
    : undefined
  return { rows, first, last, text }
}
export function Sheet({
  p,
  a,
  zh,
  set,
  compact,
  unfrozen,
}: {
  compact?: boolean
  unfrozen?: boolean
  p: HubFilePreviewReply
  a: Cells
  zh: boolean
  set?: ((a: Cells) => void) | undefined
}) {
  const sheet = p.sheets?.find(s => s.name === a.sheet)
  const frozen = (n = 0) => !unfrozen && Number.isSafeInteger(n) && n > 0 ? n : 0
  const frozenRows = frozen(sheet?.frozenRows)
  const frozenCols = frozen(sheet?.frozenColumns)
  const top = (r: number) => r < frozenRows ? (r + 1) * 30 : undefined
  const left = (c: number) => c < frozenCols ? 46 + c * 116 : undefined
  const { rows, first, last, text } = region(p, a)
  const drag = useRef<{ r: number; c: number } | undefined>(undefined)
  const range = (r: number, c: number, start = drag.current) => {
    if (!set || !start) return
    set({
      ...a,
      startCell: column(Math.min(c, start.c) + 1) + (Math.min(r, start.r) + 1),
      endCell: column(Math.max(c, start.c) + 1) + (Math.max(r, start.r) + 1),
    })
  }
  const count = rows?.reduce((v, row) => Math.max(v, row.length), 0) ?? 0
  const names = Array.from({ length: count }, (_, i) => column(i + 1))
  return (
    <>
      {set && !compact && (
        <div className="excerpt-line">
          {!!p.sheets?.length && (
            <label>
              {zh ? '工作表' : 'Sheet'}
              <select
                className="hub-select"
                value={a.sheet}
                onChange={(e) => set({ ...a, sheet: e.target.value, startCell: 'A1', endCell: 'A1' })}
              >
                {p.sheets.map((s) => (
                  <option key={s.name}>{s.name}</option>
                ))}
              </select>
            </label>
          )}
          {[
            ['startCell', zh ? '起始单元格' : 'Start cell'],
            ['endCell', zh ? '结束单元格' : 'End cell'],
          ].map(([k, label]) => (
            <label key={k}>
              {label}
              <input
                className="hub-input"
                value={k === 'startCell' ? a.startCell : a.endCell}
                onChange={(e) => set({ ...a, [k!]: e.target.value.toUpperCase() })}
              />
            </label>
          ))}
        </div>
      )}
      <div className="excerpt-grid office-grid" key={a.sheet}>
        <table
          onPointerLeave={() => {
            drag.current = undefined
          }}
          onPointerUp={() => {
            drag.current = undefined
          }}
        >
          <thead>
            <tr>
              <th />
              {names.map((n, c) => (
                <th key={n} style={{ left: left(c), zIndex: c < frozenCols ? 5 : 4 }}>{n}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows?.map((row, r) => (
              <tr key={r}>
                <th style={{ top: top(r), zIndex: r < frozenRows ? 5 : 4 }}>{r + 1}</th>
                {names.map((n, c) => (
                  <td
                    key={n}
                    title={n + (r + 1)}
                    aria-label={n + (r + 1) + (row[c] ? ' · ' + row[c] : '')}
                    style={r < frozenRows || c < frozenCols ? {
                      position: 'sticky', top: top(r), left: left(c), zIndex: r < frozenRows && c < frozenCols ? 3 : 2,
                    } : undefined}
                    data-highlight={
                      text !== undefined &&
                      first &&
                      last &&
                      r >= first.r &&
                      r <= last.r &&
                      c >= first.c &&
                      c <= last.c
                        ? ''
                        : undefined
                    }
                    onPointerDown={(e) => {
                      if (!set || e.button !== 0) return
                      e.preventDefault()
                      drag.current = e.shiftKey && first ? first : { r, c }
                      range(r, c)
                    }}
                    onPointerEnter={(e) => {
                      if (e.buttons === 1) range(r, c)
                    }}
                    onClick={(e) => {
                      if (e.detail === 0) range(r, c, { r, c })
                    }}
                  >
                    <span title={row[c]}>{row[c]}</span>
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </>
  )
}
