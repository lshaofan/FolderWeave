import { validImage } from '../../bridge/hubExcerpt'
import { startCad, num } from '../technical/geometry'
import type { Anchor, Capture, Rect } from '../../bridge/hubExcerpt'
import type { HubFilePreviewReply } from '../../bridge/hub'
export const whole: Rect = { x: 0, y: 0, width: 1, height: 1 }
export const sourceLines = (text: string) => text.replace(/\r\n/g, '\n').replace(/\n$/, '').split('\n')
// undefined 表示未划选，null 表示划选无法对应原文，不能改用默认首行。
export function lineSelection(el: HTMLElement | null, text: string): Capture | null | undefined {
  const selection = window.getSelection()
  if (!el || !selection?.rangeCount || selection.isCollapsed) return
  const range = selection.getRangeAt(0)
  if (!el.contains(range.commonAncestorContainer)) {
    return el.contains(range.startContainer) || el.contains(range.endContainer) ? null : undefined
  }
  const value = range.toString().replace(/\r\n/g, '\n').replace(/\n$/, '')
  const content = text.replace(/\r\n/g, '\n')
  if (!value || /[\uD800-\uDFFF]/u.test(value)) return null
  const prefix = range.cloneRange()
  prefix.selectNodeContents(el)
  prefix.setEnd(range.startContainer, range.startOffset)
  let offset = prefix.toString().replace(/\r\n/g, '\n').length
  if (el.textContent?.replace(/\r\n/g, '\n') !== content) {
    offset = content.indexOf(value)
    if (offset < 0 || content.lastIndexOf(value) !== offset) return null
  }
  if (!content.startsWith(value, offset)) return null
  const startLine = content.slice(0, offset).split('\n').length
  return {
    anchor: { type: 'codeLineRange', startLine, endLine: startLine + value.split('\n').length - 1 },
    excerpt: value,
    textOffset: offset - content.slice(0, offset).lastIndexOf('\n') - 1,
  }
}
export function column(n: number): string {
  return (n > 26 ? column(Math.floor((n - 1) / 26)) : '') + String.fromCharCode(65 + ((n - 1) % 26))
}
export function coords(s: string) {
  const match = /^([A-Z]{1,3})([1-9]\d{0,5})$/.exec(s)
  if (!match) return
  return { r: Number(match[2]) - 1, c: [...match[1]!].reduce((n, ch) => n * 26 + ch.charCodeAt(0) - 64, 0) - 1 }
}
export function initial(p: HubFilePreviewReply): Anchor | undefined {
  // 页码与表名是摘录坐标的一部分，不能按首个重名项推断。
  if (p.kind === 'document') {
    const pages = p.pages
    if (!Array.isArray(pages) || !pages.length || pages.some(v =>
      !Number.isSafeInteger(v?.page) || v.page < 1 || typeof v.text !== 'string') ||
      new Set(pages.map(v => v.page)).size !== pages.length) return
  }
  if (p.kind === 'table') {
    const sheets = p.sheets ?? []
    if (!Array.isArray(sheets) || sheets.some(v => typeof v?.name !== 'string' || !v.name) ||
      new Set(sheets.map(v => v.name)).size !== sheets.length) return
  }
  switch (p.kind) {
    case 'text':
    case 'markdown':
      return { type: 'codeLineRange', startLine: 1, endLine: 1 }
    case 'document':
    case 'pdf':
      return ['pptx','ppt','pptm','pps','ppsx','pot','dps','dpt'].includes(p.ext?.toLowerCase())
        ? { type: 'slideIndex', slide: p.pages[0]?.page ?? 1 }
        : { type: 'pdfPageRect', page: p.pages[0]?.page ?? 1, ...whole }
    case 'table':
      return {
        type: 'sheetCellRange',
        sheet: p.sheets?.[p.defaultSheetIndex ?? 0]?.name ?? p.sheets?.[0]?.name ?? 'Sheet1',
        startCell: 'A1',
        endCell: 'A1',
      }
    case 'cad':
      return startCad(p.cad)
    case 'image':
      if (p.ext?.toLowerCase()==='psd'&&(!p.dataUrl?.startsWith('data:image/png;base64,')||!validImage(p.dataUrl))) return
      return { type: 'imageRect', ...whole }
    case 'audio':
    case 'video':
      return { type: 'mediaTimeRange', startMs: 0, endMs: 1000 }
  }
}
export function position(a: Anchor, zh: boolean) {
  switch (a.type) {
    case 'codeLineRange':
      return (zh ? '行 ' : 'Lines ') + a.startLine + '–' + a.endLine
    case 'markdownHeading':
      return a.heading
    case 'pdfPageRect':
      return (zh ? '页 ' : 'Page ') + a.page
    case 'slideIndex':
      return (zh ? '幻灯片 ' : 'Slide ') + a.slide
    case 'sheetCellRange':
      return a.sheet + ' · ' + a.startCell + ':' + a.endCell
    case 'cadCoordLayer':
      return [a.space==='layout'?(zh?'布局':'Layout'):(zh?'模型':'Model'),a.layer,num(a.x)+', '+num(a.y),num(a.zoom)+'×'].join(' · ')
    case 'imageRect':
      return zh ? '图像区域' : 'Image region'
    case 'mediaTimeRange':
      return a.startMs / 1000 + '–' + a.endMs / 1000 + ' s'
  }
}
