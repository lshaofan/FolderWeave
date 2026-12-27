import { CadDisplay, Drawing } from '../technical/Drawing'
import { validCad } from '../technical/geometry'
import { captureAnchor, displayFor } from '../technical/paint'
import { useContext, useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import type { HubFilePreviewReply, HubResolvedTarget } from '../../bridge/hub'
import { readPdfPage, readExcerptImage, validImage, type Anchor, type Capture } from '../../bridge/hubExcerpt'
import { position, sourceLines, whole, initial, lineSelection } from './anchors'
import { ImageBox, crop } from './ImageBox'
import { Media } from './Media'
import { PageSurface } from '../office/Document'
import { Sheet, region } from './Sheet'
import './excerpt.css'

type Props = {
  session: string
  proof: HubResolvedTarget
  reply: HubFilePreviewReply
  zh: boolean
  close: () => void
  pin?: (value: Capture) => void
  evidence?: Capture
  selection?: Capture | null | undefined
  busy?: boolean
  error?: string
}
export function SourcePanel({
  session,
  proof,
  reply: p,
  zh,
  close,
  pin,
  evidence,
  selection,
  busy,
  error,
}: Props) {
  const [anchor, update] = useState<Anchor>(() => evidence?.anchor ?? selection?.anchor ?? initial(p)!)
  const [selected, select] = useState(evidence ?? selection)
  const [description, describe] = useState(evidence?.excerpt ?? '')
  const [raster, setRaster] = useState<string>()
  const [pdf, showPdf] = useState<Awaited<ReturnType<typeof readPdfPage>>>()
  const [imageError, failImage] = useState(false)
  const [loaded, ready] = useState<boolean>()
  const [duration, setDuration] = useState<number | null>()
  const [failed, fail] = useState(false)
  const inherited = useContext(CadDisplay)
  const [cadDisplay, setDisplay] = useState(() => {
    if (p.kind !== 'cad' || !p.cad || !Array.isArray(p.cad.layers)) return
    if (evidence?.anchor.type === 'cadCoordLayer') return displayFor(p.cad, evidence.anchor)
    return inherited ?? displayFor(p.cad)
  })
  const [invalidCad, setInvalidCad] = useState(false)
  const canvas = useRef<HTMLCanvasElement>(null)
  const image = useRef<HTMLImageElement>(null)
  const dialog = useRef<HTMLDialogElement>(null)
  const body = useRef<HTMLPreElement>(null)
  const a = anchor
  const pdfPage = p.kind === 'pdf' && a?.type === 'pdfPageRect' ? a.page : undefined
  const t = (cn: string, en: string) => (zh ? cn : en)
  const set = (anchor: Anchor) => {
    if (!pin || busy) return
    update(anchor)
    select(undefined)
    fail(false)
  }
  useLayoutEffect(() => {
    const el = dialog.current
    if (!el) return
    if (typeof el.showModal === 'function') el.showModal()
    else el.open = true
    return () => {
      if (el.open) el.close?.()
    }
  }, [])
  useLayoutEffect(() => {
    let active = true
    showPdf(undefined)
    failImage(false)
    setRaster(undefined)
    ready(undefined)
    if (p.kind === 'image' && !p.dataUrl && p.streamUrl) {
      void readExcerptImage(session, proof, p.sourceVersion!)
        .then((value) => {
          if (active) setRaster(value)
        })
        .catch(() => {
          if (active) failImage(true)
        })
    } else if (pdfPage && Number.isSafeInteger(pdfPage) && pdfPage > 0) {
      void readPdfPage(session, proof, p.sourceVersion!, pdfPage)
        .then((value) => {
          if (active) showPdf(value)
        })
        .catch(() => {
          if (active) failImage(true)
        })
    } else if (p.kind === 'pdf' || (p.kind === 'image' && !p.dataUrl)) failImage(true)
    return () => {
      active = false
    }
  }, [session, pdfPage, p.sourceVersion, p.kind, p.dataUrl, p.streamUrl, proof])
  // 只定位传入的首个选区。用户在确认面板里改选或拖动时保留当前滚动位置。
  const startsWithCells = selection?.anchor.type === 'sheetCellRange'
  useLayoutEffect(() => {
    if (evidence || startsWithCells)
      dialog.current
        ?.querySelector('mark,[data-highlight]')
        ?.scrollIntoView?.({ block: 'center', inline: 'center' })
  }, [evidence, startsWithCells, pdf, raster])
  const field = (label: string, value: number, change: (n: number) => void, max?: number) => (
    <label>
      {label}
      <input
        type="number"
        min={1}
        max={max}
        className="hub-input"
        value={value || ''}
        onChange={(e) => change(+e.target.value)}
      />
    </label>
  )
  const kind = initial(p)?.type
  const compatible = kind === a?.type || (p.kind === 'markdown' && a?.type === 'markdownHeading')
  if (!a || !compatible)
    return createPortal(
      <dialog open className="excerpt-panel" role="dialog" aria-modal="true">
        <p role="alert">{t('当前格式无法定位', 'Cannot locate this format')}</p>
        <button className="hub-btn" onClick={close}>
          {t('关闭', 'Close')}
        </button>
      </dialog>,
      document.body,
    )
  let view: React.ReactNode = null
  let excerpt: string | undefined
  let regionImage = false
  if (a.type === 'codeLineRange' || a.type === 'markdownHeading') {
    const text = p.text ?? ''
    const lines = sourceLines(text)
    const paragraphs = text.split('\n\n')
    const headings =
      p.kind === 'markdown'
        ? paragraphs.flatMap((s, i) =>
            /^#{1,6}\s+[^\n]+$/.test(s.trim()) ? [{ name: s.trim().replace(/^#+/, '').trim(), i }] : [],
          )
        : []
    let lineOnly = false
    let before = '',
      after = '',
      highlight = ''
    if (
      a.type === 'codeLineRange' &&
      Number.isInteger(a.startLine) &&
      Number.isInteger(a.endLine) &&
      a.startLine > 0 &&
      a.endLine >= a.startLine &&
      a.endLine <= lines.length
    ) {
      before = lines
        .slice(0, a.startLine - 1)
        .map((s) => s + '\n')
        .join('')
      highlight = lines.slice(a.startLine - 1, a.endLine).join('\n')
      after = lines
        .slice(a.endLine)
        .map((s) => '\n' + s)
        .join('')
      if (text.endsWith('\n')) after += '\n'
      excerpt = selected === null || !text ? undefined : (selected?.excerpt ?? highlight)
      if (selected?.excerpt) {
        const value = selected.excerpt
        const offset = selected.textOffset ?? highlight.indexOf(value)
        if (!Number.isSafeInteger(offset) || offset < 0 || !highlight.startsWith(value, offset))
          excerpt = undefined
        else if (selected.textOffset !== undefined || offset === highlight.lastIndexOf(value)) {
          before += highlight.slice(0, offset)
          after = highlight.slice(offset + value.length) + after
          highlight = value
        } else lineOnly = true
      }
    } else if (
      a.type === 'markdownHeading' &&
      headings.some((h) => h.i === a.paragraphIndex && h.name === a.heading)
    ) {
      before = paragraphs
        .slice(0, a.paragraphIndex)
        .map((s) => s + '\n\n')
        .join('')
      excerpt = highlight = paragraphs[a.paragraphIndex]!
      after = paragraphs
        .slice(a.paragraphIndex + 1)
        .map((s) => '\n\n' + s)
        .join('')
    }
    const choose = () => {
      if (!pin) return
      const pick = lineSelection(body.current, text)
      if (pick !== undefined && !busy) {
        if (pick) set(pick.anchor)
        select(pick)
      }
    }
    view = (
      <>
        {pin && (
          <div className="excerpt-line">
            {a.type === 'codeLineRange' && (
              <>
                {field(
                  t('开始行', 'Start line'),
                  a.startLine,
                  (startLine) => set({ ...a, startLine }),
                  lines.length,
                )}
                {field(t('结束行', 'End line'), a.endLine, (endLine) => set({ ...a, endLine }), lines.length)}
              </>
            )}
            {!!headings.length && (
              <label>
                {t('按标题定位', 'Heading')}
                <select
                  className="hub-select"
                  value={a.type === 'markdownHeading' ? String(a.paragraphIndex) : ''}
                  onChange={(e) => {
                    const h = headings.find((h) => String(h.i) === e.target.value)
                    set(h ? { type: 'markdownHeading', heading: h.name, paragraphIndex: h.i } : initial(p)!)
                  }}
                >
                  <option value="">{t('按行', 'Lines')}</option>
                  {headings.map((h) => (
                    <option key={h.i} value={h.i}>
                      {h.i + 1} · {h.name}
                    </option>
                  ))}
                </select>
              </label>
            )}
          </div>
        )}
        {lineOnly && (
          <p role="status">
            {t(
              '旧摘录有多处匹配，仅定位到行。',
              'Multiple matches in this earlier excerpt. Only the lines are highlighted.',
            )}
          </p>
        )}
        <pre className="hub-preview-text-pre" ref={body} onMouseUp={choose} onKeyUp={choose}>
          {excerpt === undefined ? (
            text
          ) : (
            <>
              {before}
              <mark>{highlight}</mark>
              {after}
            </>
          )}
        </pre>
      </>
    )
  } else if (a.type === 'cadCoordLayer') {
    if (p.cad && cadDisplay && validCad(p.cad, a)) {
      if (!invalidCad && !cadDisplay.hidden.has(a.layer) && validCad(p.cad, captureAnchor(p.cad, a, cadDisplay)))
        excerpt = description
      view = (
        <>
          {pin ? (
            <label className="excerpt-description">
              {t('摘录说明', 'Excerpt note')}
              <input
                className="hub-input"
                disabled={busy}
                placeholder={t('可选', 'Optional')}
                value={description}
                onChange={(e) => describe(e.target.value)}
              />
            </label>
          ) : (
            description && <p className="excerpt-description">{description}</p>
          )}
          <Drawing
            doc={p.cad}
            a={a}
            panel={canvas}
            set={pin && !busy ? set : undefined}
            display={cadDisplay}
            onDisplay={setDisplay}
            onInvalid={setInvalidCad}
            zh={zh}
          />
        </>
      )
    }
  } else if (a.type === 'sheetCellRange') {
    excerpt = region(p, a).text
    view = <Sheet {...{ p, a, zh }} unfrozen set={pin ? set : undefined} />
  } else if (a.type === 'mediaTimeRange') {
    const valid =
      duration != null &&
      Number.isSafeInteger(a.startMs) &&
      Number.isSafeInteger(a.endMs) &&
      a.startMs >= 0 &&
      a.endMs > a.startMs &&
      a.endMs <= duration &&
      a.endMs <= 604800000
    if (valid) excerpt = description
    view = (
      <>
        {pin ? (
          <label className="excerpt-description">
            {t('摘录说明', 'Excerpt note')}
            <input
              className="hub-input"
              disabled={busy}
              placeholder={t('可选', 'Optional')}
              value={description}
              onChange={(e) => describe(e.target.value)}
            />
          </label>
        ) : (
          description && <p className="excerpt-description">{description}</p>
        )}
        {duration === undefined ? (
          <p role="status">{t('正在核实媒体时长…', 'Checking duration…')}</p>
        ) : duration === null ? (
          <p role="alert">
            {t('无法解码或读取真实时长，请检查来源。', 'Cannot decode or read the duration. Check the source.')}
          </p>
        ) : (
          <p role={valid ? 'status' : 'alert'}>
            {t('媒体时长', 'Duration')} {duration / 1000} s
            {!valid && t('，所选区间无效。', ' · Invalid time range.')}
          </p>
        )}
        <Media {...{ p, a, zh, valid }} set={pin ? set : undefined} reportDuration={setDuration} />
      </>
    )
  } else if (a.type === 'slideIndex' || (a.type === 'pdfPageRect' && p.kind === 'document')) {
    const number = a.type === 'slideIndex' ? a.slide : a.page
    const page = p.pages.find((v) => v.page === number)
    if (page) excerpt = Array.from(page.text).slice(0, 4096).join('')
    view = (
      <>
        {pin &&
          field(a.type === 'slideIndex' ? t('幻灯片', 'Slide') : t('页码', 'Page'), number, (v) =>
            set(a.type === 'slideIndex' ? { ...a, slide: v } : { ...a, page: v }),
          )}
        {page ? (
          <PageSurface page={page} zh={zh} highlight />
        ) : (
          a.type === 'pdfPageRect' && <p role="alert">{t('此页不可用', 'Page unavailable')}</p>
        )}
      </>
    )
  } else {
    const src =
      a.type === 'pdfPageRect' ? (pdf?.page === a.page ? pdf.imageDataUrl : undefined) : p.dataUrl || raster
    const { x, y, width, height } = a
    regionImage = true
    if (
      src &&
      x >= 0 &&
      y >= 0 &&
      width > 0 &&
      height > 0 &&
      x + width <= 1 + Number.EPSILON &&
      y + height <= 1 + Number.EPSILON &&
      loaded !== false &&
      (loaded || !pin)
    )
      excerpt = ''
    view = (
      <>
        {a.type === 'pdfPageRect' && pin && (
          <div className="excerpt-line">
            {field(t('页码', 'Page'), a.page, (v) => set({ ...a, ...whole, page: v }), pdf?.pageCount)}
            {pdf && <span>/ {pdf.pageCount}</span>}
          </div>
        )}
        {src ? (
          <ImageBox {...{ src, image, zh, ready }} rect={a} set={pin ? (r) => set({ ...a, ...r }) : undefined} />
        ) : (
          <p role={imageError ? 'alert' : 'status'}>
            {imageError
              ? t('无法读取图像，请核对来源版本和所选范围。', 'Cannot load image. Check source version and range.')
              : t('正在载入…', 'Loading…')}
          </p>
        )}
      </>
    )
  }
  const tooLong = excerpt !== undefined && Array.from(excerpt).length > 4096
  const submit = () => {
    if (excerpt === undefined || !pin || busy || tooLong) return
    try {
      const imageDataUrl =
        a.type === 'cadCoordLayer'
          ? canvas.current?.toDataURL('image/png')
          : regionImage && image.current && (a.type === 'imageRect' || a.type === 'pdfPageRect')
            ? crop(image.current, a)
            : undefined
      if ((regionImage || a.type === 'cadCoordLayer') && !validImage(imageDataUrl)) throw Error()
      pin({
        anchor: a.type === 'cadCoordLayer' && p.cad && cadDisplay ? captureAnchor(p.cad, a, cadDisplay) : a,
        excerpt,
        ...(imageDataUrl ? { imageDataUrl } : {}),
        ...(a.type === 'codeLineRange' && selected?.textOffset !== undefined
          ? { textOffset: selected.textOffset }
          : {}),
      })
    } catch {
      fail(true)
    }
  }
  return createPortal(
    <dialog
      ref={dialog}
      role="dialog"
      aria-modal="true"
      aria-label={pin ? t('摘录到画布', 'Pin excerpt') : t('来源定位', 'Source location')}
      className="excerpt-panel"
      onCancel={(e) => {
        e.preventDefault()
        if (!busy) close()
      }}
      onKeyDown={(e) => {
        e.stopPropagation()
        if (e.key === 'Escape' && !busy && !e.nativeEvent.isComposing) {
          e.preventDefault()
          close()
        }
      }}
      onClick={(e) => e.stopPropagation()}
      onPointerDown={(e) => e.stopPropagation()}
    >
      <header className="excerpt-line">
        <strong title={p.name}>{p.name}</strong>
        <button className="hub-btn" disabled={busy} onClick={close}>
          {pin ? t('取消', 'Cancel') : t('关闭', 'Close')}
        </button>
        {pin && (
          <button
            className="hub-btn hub-btn--primary"
            disabled={busy || tooLong || excerpt === undefined}
            onClick={submit}
          >
            {t('钉到画布', 'Pin to canvas')}
          </button>
        )}
      </header>
      <div className="excerpt-line">
        <span>{position(a, zh)}</span>
        <small>
          {t('来源版本', 'Source version')} · {p.sourceVersion?.slice(0, 10)}
        </small>
      </div>
      {(error || failed || tooLong || loaded === false) && (
        <p role="alert">
          {error ||
            (tooLong
              ? t('请将摘录缩短至 4096 字以内。', 'Select up to 4096 characters.')
              : t('图像读取失败，请重新选择。', 'Cannot read image. Select again.'))}
        </p>
      )}
      {excerpt === undefined &&
        a.type !== 'imageRect' &&
        a.type !== 'pdfPageRect' &&
        a.type !== 'mediaTimeRange' &&
        (a.type !== 'cadCoordLayer' || !view) && (
          <p role="alert">
            {selected === null
              ? t('未能核实所选文字，请重新选择。', 'Cannot verify selection. Select the text again.')
              : t('此范围无效或超出预览范围。', 'Invalid range or outside this preview.')}
          </p>
        )}
      <div className={p.ext?.toLowerCase() === 'psd' ? 'excerpt-body psd-composite' : 'excerpt-body'}>{view}</div>
    </dialog>,
    document.body,
  )
}
