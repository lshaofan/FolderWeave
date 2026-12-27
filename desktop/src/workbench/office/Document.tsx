import { useState, type CSSProperties } from 'react'
import { ChevronLeft, ChevronRight } from 'lucide-react'
import type { HubFilePreviewReply, HubPageElement, HubPreviewDocPage } from '../../bridge/hub'
import type { Anchor } from '../../bridge/hubExcerpt'
import { documentTotal } from './Office'
import './office.css'

type PageAnchor = Extract<Anchor, { type: 'pdfPageRect' | 'slideIndex' }>
const color = (s?: string) => typeof s === 'string' && /^#[a-f0-9]{6}$/i.test(s) ? s : undefined
const dimension = (n?: number): n is number => !!n && Number.isFinite(n) && n > 0 && n <= 100000
function safeElement(el: HubPageElement) {
  if (!el || ![el.x, el.y, el.width, el.height].every(v => Number.isInteger(v) && v >= 0 && v <= 10000)) return false
  if (el.kind === 'line') return !!(el.width || el.height)
  if (!el.width || !el.height) return false
  switch (el.kind) {
    case 'rect': return true
    case 'text': return typeof el.text === 'string'
    case 'table': return Array.isArray(el.rows) && el.rows.every(r => Array.isArray(r) && r.every(v => typeof v === 'string'))
    case 'image': {
      const src = el.imageDataUrl
      return typeof src === 'string' && src.length < 32 * 1024 * 1024 &&
        /^(?:data:image\/png;base64,iVBORw0KGgo|data:image\/jpeg;base64,\/9j\/)[a-zA-Z0-9+/]*={0,2}$/.test(src)
    }
    default: return false
  }
}

function element(el: HubPageElement, index: number, width: number, zh: boolean) {
  const style: CSSProperties = {
    left: el.x / 100 + '%', top: el.y / 100 + '%', width: el.width / 100 + '%', height: el.height / 100 + '%',
    color: color(el.color), backgroundColor: color(el.fill),
    fontSize: (dimension(el.fontSize) ? el.fontSize : 14) * 100 / width + 'cqw',
    fontWeight: el.bold === true ? 700 : 400,
    textAlign: el.align === 'center' || el.align === 'right' ? el.align : 'left',
  }
  if (el.kind === 'image') return <img key={index} style={style} alt={zh ? '内嵌图片' : 'Embedded image'}
    src={el.imageDataUrl} draggable={false} />
  if (el.kind === 'line') return <svg key={index} style={{ ...style, minHeight: 1, minWidth: 1 }} aria-hidden="true">
    <line x2="100%" y2="100%" stroke={color(el.color) ?? 'currentColor'} />
  </svg>
  return <div key={index} style={style}>
    {el.kind === 'text' && el.text}
    {el.kind === 'table' && <table><tbody>{el.rows?.map((r, i) =>
      <tr key={i}>{r.map((v, c) => <td key={c}>{v}</td>)}</tr>)}</tbody></table>}
  </div>
}

export function PageSurface({ page, zh, highlight, actualSize }: {
  page: HubPreviewDocPage; zh: boolean; highlight?: boolean; actualSize?: boolean
}) {
  const { width, height } = page
  const elements = Array.isArray(page.elements) ? page.elements.filter(safeElement) : []
  if (!dimension(width) || !dimension(height) || !elements.length) return <>
    <p className="office-status">{zh ? '仅文字 · 未还原原始版式' : 'Text only · Original layout unavailable'}</p>
    <pre className="hub-preview-doc-page-text">{highlight ? <mark>{page.text}</mark> : page.text}</pre>
  </>
  return <>
    {elements.length !== page.elements?.length && <p className="office-status">
      {zh ? '部分元素无法安全展示。' : 'Some elements cannot be shown safely.'}
    </p>}
    <div className="office-paper" data-highlight={highlight ? '' : undefined}
      style={{ width: actualSize ? width : '100%', aspectRatio: width + ' / ' + height }}>
      {elements.map((el, i) => element(el, i, width, zh))}
    </div>
  </>
}

export function OfficeDocument({ p, a, zh, set }: {
  p: HubFilePreviewReply; a: PageAnchor; zh: boolean; set: (a: PageAnchor) => void
}) {
  const [actual, setActual] = useState(false)
  const [jump, setJump] = useState<string>()
  const slide = a.type === 'slideIndex'
  const number = slide ? a.slide : a.page
  const index = p.pages.findIndex(item => item.page === number)
  const page = p.pages[index]
  const total = documentTotal(p)
  const go = (n: number) => {
    setJump(undefined)
    if (p.pages.some(item => item.page === n)) set(slide ? { ...a, slide: n } : { ...a, page: n })
  }
  const invalid = jump !== undefined && !p.pages.some(item => item.page === Number(jump))
  return <>
    <div className="office-bar">
      <button type="button" className="hub-icon-btn" disabled={index <= 0}
        aria-label={slide ? zh ? '上一张' : 'Previous slide' : zh ? '上一页' : 'Previous page'}
        onClick={() => go(p.pages[index - 1]!.page)}><ChevronLeft size={16} /></button>
      <input className="hub-input" aria-label={slide ? zh ? '幻灯片' : 'Slide' : zh ? '页码' : 'Page'}
        type="number" min={1} max={p.pages.at(-1)?.page} value={jump ?? number} aria-invalid={invalid}
        onChange={e => setJump(e.target.value)} onBlur={() => jump !== undefined && go(Number(jump))}
        onKeyDown={e => {
          if (e.nativeEvent.isComposing) return
          if (e.key === 'Enter') { e.preventDefault(); e.stopPropagation(); go(Number(jump)) }
          if (e.key === 'Escape') { e.stopPropagation(); setJump(undefined) }
        }} />
      {total !== undefined && <span className="hub-num">/ {total}</span>}
      <button type="button" className="hub-icon-btn" disabled={index < 0 || index >= p.pages.length - 1}
        aria-label={slide ? zh ? '下一张' : 'Next slide' : zh ? '下一页' : 'Next page'}
        onClick={() => go(p.pages[index + 1]!.page)}><ChevronRight size={16} /></button>
      {!!page?.elements?.length && <button className="hub-btn hub-btn--sm" onClick={() => setActual(!actual)}>
        {actual ? zh ? '适宽' : 'Fit width' : '100%'}
      </button>}
      {invalid && <span role="alert">{zh ? '页码不可用' : 'Page unavailable'}</span>}
    </div>
    <div key={number} className="office-scroll" tabIndex={0}>
      {page ? <PageSurface {...{page, zh}} actualSize={actual} /> :
        <p role="alert">{zh ? '此页不可用' : 'Page unavailable'}</p>}
    </div>
  </>
}
