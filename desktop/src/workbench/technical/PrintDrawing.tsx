import { useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'

// 打印内容只取已经绘制出的像素和本次批注。不要对工作台窗口调用 print。
export function PrintDrawing({ image, zh, close }: { image: string; zh: boolean; close: () => void }) {
  const ref = useRef<HTMLDialogElement>(null)
  const page = useRef<HTMLIFrameElement>(null)
  const [note, write] = useState('')
  const [failed, fail] = useState(false)
  const [ready, setReady] = useState(false)
  const t = (cn: string, en: string) => (zh ? cn : en)
  useLayoutEffect(() => {
    const el = ref.current
    el?.showModal?.()
    return () => el?.close?.()
  }, [])
  useLayoutEffect(() => {
    const paragraph = page.current?.contentDocument?.querySelector('p')
    if (ready && paragraph) paragraph.textContent = note
  }, [ready, note])
  function print() {
    const frame = page.current?.contentWindow
    try {
      if (!frame || typeof frame.print !== 'function') throw Error()
      frame.document.querySelector('p')!.textContent = note
      frame.print()
    } catch {
      fail(true)
    }
  }
  return createPortal(
    <dialog
      className="excerpt-panel cad-print"
      ref={ref}
      aria-label={t('打印预览', 'Print preview')}
      onCancel={close}
    >
      <div className="excerpt-line">
        <button className="hub-btn" onClick={close}>
          {t('取消', 'Cancel')}
        </button>
        <button className="hub-btn hub-btn--primary" disabled={!ready} onClick={print}>
          {t('系统打印 / 存为 PDF', 'Print / Save as PDF')}
        </button>
      </div>
      <iframe
        title={t('打印图纸', 'Drawing to print')}
        ref={page}
        sandbox="allow-same-origin allow-modals"
        onLoad={() => {
          const document = page.current?.contentDocument
          const drawing = document?.querySelector('img')
          const paragraph = document?.querySelector('p')
          if (!drawing || !paragraph || !drawing.naturalWidth) {
            fail(true)
            return
          }
          Object.assign(drawing.style, { width: '100%', maxHeight: '80vh', objectFit: 'contain' })
          Object.assign(paragraph.style, { whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' })
          setReady(true)
        }}
        srcDoc={'<!doctype html><meta charset="utf-8"><img src="' + image + '"><p></p>'}
      />
      <label>
        {t('打印批注', 'Print notes')}
        <textarea className="hub-input" value={note} maxLength={4096} onChange={(e) => write(e.target.value)} />
      </label>
      {failed && (
        <p role="alert">
          {t(
            '当前系统无法打开打印面板，请使用本机应用打印。',
            'Printing is unavailable here. Print from a local app.',
          )}
        </p>
      )}
    </dialog>,
    document.body,
  )
}
