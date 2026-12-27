import { createContext, useState } from 'react'
import type { HubFilePreviewReply } from '../../bridge/hub'
import type { Anchor } from '../../bridge/hubExcerpt'
import { Sheet } from '../excerpt/Sheet'
import { Chart } from './Chart'

export const OfficeLocation = createContext<Anchor | undefined>(undefined)

export function documentTotal(p: HubFilePreviewReply) {
  const count = p.pageCount
  if (count && Number.isSafeInteger(count) && count > p.pages.length) return count
  return p.truncated ? undefined : p.pages.length
}

export function previewWarnings(p: HubFilePreviewReply, zh: boolean) {
  const messages: string[] = []
  if (p.kind === 'document' || (p.kind === 'table' && p.sheets?.length)) {
    messages.push(zh ? '静态预览可能存在版式差异，宏和外部刷新已停用。'
      : 'Static preview. Layout may differ. Macros and external refresh are disabled.')
    if (p.ext === 'ofd') messages.push(zh ? '字距和基线为近似位置。印章显示不代表电子签名验证。' : 'Spacing and baselines are approximate. Visible seals do not verify signatures.')
  }
  if (p.kind === 'document' && p.pages.length && (p.truncated || (p.pageCount ?? 0) > p.pages.length)) {
    const total = documentTotal(p)
    messages.unshift(zh
      ? (total ? '共 ' + total + ' 页，' : '') + '仅显示前 ' + p.pages.length + ' 页。'
      : 'Showing only the first ' + p.pages.length + (total ? ' of ' + total : '') + ' pages.')
  }
  for (const message of p.warnings ?? []) {
    if (p.kind === 'document' && p.truncated && p.pages.length && /^共 \d+ 页，仅显示前 \d+ 页。$/.test(message)) continue
    const sheets = /^仅显示前 (\d+) 张可见工作表。$/.exec(message)
    const cells = /^工作表仅显示前 (\d+) 行、(\d+) 列范围内的内容。$/.exec(message)
    if (sheets) { messages.push(zh ? message : 'Showing only the first ' + sheets[1] + ' visible sheets.'); continue }
    if (cells) { messages.push(zh ? message : 'Preview limited to the first ' + cells[1] + ' rows and ' + cells[2] + ' columns.'); continue }
    if (message.startsWith('部分页面仅提取文字')) {
      // 全部降级时当前页已有提示，混排文档还需提前说明其他页的局限。
      if (p.pages.some(page => page.elements?.length)) messages.push(zh ? message : 'Some pages are text only. Their original layout is unavailable.')
      continue
    }
    if (messages.length && /^(离线静态解析视图|印章显示不代表)/.test(message)) continue
    if (!zh && message.startsWith('部分工作表布局')) messages.push('Some sheet layouts or charts were omitted. Formulas and external data were not evaluated.')
    else if (!zh && message.startsWith('按文档显式分页')) messages.push('Uses explicit page breaks. Line spacing and wrapping may differ.')
    else if (!zh && message.startsWith('部分图片未显示')) messages.push('Some images are unavailable. External resources were not loaded.')
    else messages.push(message)
  }
  return [...new Set(messages)].join(' ')
}

export function officeFailure(summary: string | null, zh: boolean) {
  if (summary?.includes('缺少受限解析组件')) return zh
    ? '缺少内置预览组件。请退出织档，用本地完整安装包重新安装后再试。'
    : 'The built-in preview component is missing. Quit FolderWeave and reinstall from the full local installer.'
  if (!zh && summary) {
    if (summary.startsWith('当前系统无法启动隔离预览')) return 'Isolated preview could not start. On supported systems, repair FolderWeave using the full local installer.'
    if (summary.startsWith('文档损坏')) return 'The document is damaged, incomplete, or does not match its extension.'
    if (summary.startsWith('PDF 文件头')) return 'PDF header or end marker missing. The file may be damaged or incomplete.'
    if (summary.startsWith('文档结构暂不支持')) return 'The document is encrypted or its structure is unsupported.'
    if (summary.startsWith('隔离预览进程异常结束')) return 'The isolated preview process stopped unexpectedly.'
    if (summary.includes('20 MiB')) return 'The file exceeds the 20 MiB offline preview limit.'
    if (summary.includes('任务繁忙')) return 'Preview is busy. Try again later.'
    if (summary.includes('超时')) return 'Preview stopped after reaching a time or resource limit.'
    if (summary.includes('无法安全预览')) return 'The file may be encrypted, damaged, or unsupported.'
  }
  return summary ?? (zh ? '暂不支持该格式的内置预览。' : 'Built-in preview is not available for this format.')
}

type Cells = Extract<Anchor, { type: 'sheetCellRange' }>
export function Workbook({ p, a, zh, set }: {
  p: HubFilePreviewReply; a: Cells; zh: boolean; set: (a: Cells) => void
}) {
  const [charts, showCharts] = useState(false)
  const [unfrozen, setUnfrozen] = useState(false)
  const sheets = p.sheets ?? []
  const sheet = sheets.find(s => s.name === a.sheet)
  const rows = sheet?.rows ?? p.rows
  const count = sheet?.charts?.length ?? 0
  // 顶层截断也可能只表示别的工作表超限，当前表单独判断。
  const truncated = sheet?.truncated ?? p.truncated
  const noCells = !rows.some(row => row.length)
  return <div className="hub-preview-table-shell">
    {!!sheets.length && <div className="hub-preview-sheet-tabs" role="tablist" aria-label={zh ? '工作表切换' : 'Worksheet tabs'}>
      {sheets.map((s, i) => <button key={i} type="button" role="tab" aria-selected={s === sheet}
        className={'hub-preview-sheet-tab' + (s === sheet ? ' is-active' : '')}
        onClick={() => { showCharts(false); setUnfrozen(false); set({ ...a, sheet: s.name, startCell: 'A1', endCell: 'A1' }) }}>
        <span>{s.name}</span><span className="hub-preview-sheet-count hub-num">{s.totalRows}</span>
      </button>)}
    </div>}
    <div className="office-bar">
      {!noCells && <span className="hub-num">{a.startCell}{a.startCell !== a.endCell && '–' + a.endCell}</span>}
      {!charts && !!(sheet?.frozenRows || sheet?.frozenColumns) && <button type="button" className="hub-btn hub-btn--sm"
        aria-pressed={!unfrozen} title={unfrozen ? zh ? '恢复冻结' : 'Freeze panes' : zh ? '暂时取消冻结' : 'Unfreeze panes'}
        onClick={() => setUnfrozen(!unfrozen)}>{unfrozen ? zh ? '恢复冻结' : 'Freeze panes' : zh
        ? `冻结 ${sheet.frozenRows ?? 0} 行 ${sheet.frozenColumns ?? 0} 列`
        : `Frozen · ${sheet.frozenRows ?? 0} rows · ${sheet.frozenColumns ?? 0} cols`}</button>}
      {!!count && <button type="button" className="hub-btn hub-btn--sm" aria-pressed={charts}
        onClick={() => showCharts(!charts)}>{charts ? zh ? '查看数据' : 'Show data' : (zh ? '图表 ' : 'Charts ') + count}</button>}
    </div>
    {charts && !!count ? <div className="office-scroll" tabIndex={0}>
      {sheet?.charts?.map((chart, i) => <Chart key={i} chart={chart} zh={zh} />)}
    </div> : <>
      {!noCells && <Sheet key={a.sheet} {...{p, a, set, zh, unfrozen}} compact />}
      {noCells && <p className="office-status">{truncated
        ? zh ? '预览范围内没有可显示的单元格，请用本机应用查看完整工作表。' : 'No cells in the preview range. Open locally to see the full sheet.'
        : zh ? '当前工作表为空。' : 'This worksheet is empty.'}</p>}
      {!noCells && !truncated && rows.length === 1 && sheet?.frozenRows === undefined && <p className="office-status">
        {zh ? '当前工作表仅有表头，暂无数据行。' : 'This worksheet only contains a header row with no data rows.'}
      </p>}
      {!noCells && truncated && <p className="office-status">
        {zh ? '仅显示部分行列，请用本机应用查看完整内容。' : 'Partial preview. Open locally for the full sheet.'}
      </p>}
    </>}
  </div>
}
