import { useLayoutEffect, useRef, useState, type ClipboardEvent, type DragEvent } from 'react'
import { readCaptureImage } from '../CanvasCards'
import { captureTransfer, validContent } from '../../graph/transfer'
import type { InboxCaptureFormat } from '../../bridge/hubInbox'
import type { ReferenceSource } from '../projectContextMenus'
import type { Inbox } from './useInbox'
import type { useReferenceActions } from '../useReferenceActions'
import { problem } from './model'

type TextFormat = 'text' | 'code' | 'link' | 'rich'
type Pending = { format: InboxCaptureFormat; content: string; image?: string }
const empty: Pending = { format: 'text', content: '' }
function ManualSource({ box }: { box: Inbox }) {
  const [id, choose] = useState('')
  const [kind, setKind] = useState<'file' | 'folder'>('file')
  const [path, change] = useState('')
  const { zh, roots, disabled } = box
  const options = roots.filter(r => r.available)
  const root = options.find(r => r.folderId === id)
  const parts = path.split('/')
  const valid = !!path && !/^[a-z]:/i.test(path) && !path.includes('\\') &&
    parts.every(p => !!p && p !== '.' && p !== '..' && !p.includes('\0'))
  return <form data-search-dirty={!!path} className="hub-inbox-block" onSubmit={e => {
    e.preventDefault()
    if (valid && root) void box.verify([{ folderId: id, projectId: root.projectId, kind, relPath: parts }])
  }}>
    <select className="hub-select" aria-label={zh ? '来源目录' : 'Source folder'} value={root ? id : ''}
      onChange={e => { choose(e.target.value); change('') }}>
      <option value="">{zh ? '选择已授权目录' : 'Choose an authorized folder'}</option>
      {options.map(r => <option key={r.folderId} value={r.folderId}>{r.name}</option>)}
    </select>
    <select className="hub-select" aria-label={zh ? '来源类型' : 'Source type'} value={kind}
      onChange={e => setKind(e.target.value === 'folder' ? 'folder' : 'file')}>
      <option value="file">{zh ? '文件' : 'File'}</option><option value="folder">{zh ? '子目录' : 'Subfolder'}</option>
    </select>
    <input className="hub-input" aria-label={zh ? '相对路径' : 'Relative path'} value={path}
      placeholder={zh ? '相对路径，如 设计/方案.pdf' : 'Relative path, e.g. design/plan.pdf'} onChange={e => change(e.target.value)} />
    <button type="submit" className="hub-btn hub-btn--sm" disabled={!valid || !root || disabled}>
      {zh ? '核对原件' : 'Verify original'}</button>
  </form>
}

export function useInboxCapture(box: Inbox, dragging: ReferenceSource[], finish: () => void,
  pendingSources: ReturnType<typeof useReferenceActions>['pendingSources']) {
  const { zh, disabled, manual, setManual, captureOpen, setCaptureOpen, setMessage } = box
  const [draft, setDraft] = useState<Pending>(empty)
  const [reading, setReading] = useState(false)
  const ticket = useRef(0)
  const edit = (next: Pending) => { ticket.current++; setDraft(next); setReading(false) }
  useLayoutEffect(() => () => { ticket.current++ }, [])
  const caret = useRef<{ field: HTMLTextAreaElement; offset: number } | null>(null)
  useLayoutEffect(() => {
    const next = caret.current
    if (next?.field.isConnected) next.field.setSelectionRange(next.offset, next.offset)
    caret.current = null
  }, [draft])
  async function transfer(data: DataTransfer, paste: boolean, field?: HTMLTextAreaElement) {
    box.show()
    setMessage('')
    const files = Array.from(data.files ?? [])
    const file = files[0] ?? Array.from(data.items ?? []).find(item => item.kind === 'file')?.getAsFile()
    if (files.length > 1 || (file && (!paste || !['image/png', 'image/jpeg'].includes(file.type))) ||
        (!file && (data.types?.includes('Files') || data.types?.includes('application/x-folderweave-items') ||
          data.types?.includes('application/x-folderweave-reference')))) {
      setManual(true)
      setMessage(problem('EXTERNAL', zh))
      return
    }
    setCaptureOpen(true)
    if (file) {
      const request = ++ticket.current
      setReading(true)
      try {
        const image = await readCaptureImage(file)
        if (request === ticket.current) edit({ content: image.content, format: image.format, image: image.imageDataUrl })
      } catch {
        if (request === ticket.current) setMessage(problem('IMAGE', zh))
      } finally { if (request === ticket.current) setReading(false) }
      return
    }
    // 与独立画布共用惰性模板解析。仅简化后的文字写入草稿，不插入外部 DOM。
    const [payload] = captureTransfer(data, paste)
    if (payload?.type !== 'text') {
      if (payload?.type === 'invalid' && payload.reason === 'size') {
        setMessage(zh ? '粘贴内容过长，请缩短后重试' : 'Content too large. Paste a smaller selection.')
      } else if (/^file:/i.test((data.getData('text/uri-list') || data.getData('text/plain') || '').trim())) {
        setManual(true)
        setMessage(problem('EXTERNAL', zh))
      } else setMessage(zh ? '没有可收集的文字或图片' : 'No supported text or image found')
      return
    }
    if (field && draft.content && !draft.image) {
      const { selectionStart: start, selectionEnd: end } = field
      const content = draft.content.slice(0, start) + payload.content + draft.content.slice(end)
      const format = start === 0 && end === draft.content.length ? payload.format :
        draft.format === 'text' && payload.format === 'rich' ? 'rich' : draft.format
      caret.current = { field, offset: start + payload.content.length }
      edit({ content, format })
    } else edit({ content: payload.content, format: payload.format })
  }
  const drop = (e: DragEvent) => {
    e.preventDefault()
    e.stopPropagation()
    if (disabled) return
    if (dragging.length) {
      void box.verify(dragging, pendingSources())
      finish()
    } else if (!e.dataTransfer.types?.includes('application/x-folderweave-inbox')) void transfer(e.dataTransfer, false)
  }
  const paste = (e: ClipboardEvent) => {
    if (disabled || !e.clipboardData) return
    if (e.target instanceof HTMLInputElement) return
    e.preventDefault()
    e.stopPropagation()
    void transfer(e.clipboardData, true, e.target instanceof HTMLTextAreaElement ? e.target : undefined)
  }
  const invalid = !draft.image && !!draft.content.trim() && !validContent(draft.format, draft.content)
  const submit = async () => {
    if (disabled || invalid || reading || !draft.content.trim()) return
    const request = ticket.current
    if (await box.edit({ op: 'capture', format: draft.format, content: draft.content }) && request === ticket.current) {
      edit(empty)
      setCaptureOpen(false)
    }
  }
  const form = <>
    <div data-search-dirty={!!draft.content || reading} className="hub-inbox-actions">
      <button type="button" className="hub-btn hub-btn--sm" aria-expanded={captureOpen}
        onClick={() => setCaptureOpen(!captureOpen)}>{zh ? '输入或粘贴' : 'Type or paste'}</button>
      <button type="button" className="hub-btn hub-btn--sm" aria-expanded={manual}
        onClick={() => setManual(!manual)}>{zh ? '选择来源' : 'Choose source'}</button>
    </div>
    {captureOpen && <div className="hub-inbox-block">
      {reading && <span role="status">{zh ? '读取图片…' : 'Reading image…'}</span>}
      {draft.image ? <img src={draft.image} alt={zh ? '待收集图片' : 'Image to collect'} /> : <>
        <select className="hub-select" value={draft.format} aria-label={zh ? '收集类型' : 'Capture type'}
          onChange={e => edit({ ...draft, format: e.target.value as TextFormat })}>
          <option value="text">{zh ? '文本' : 'Text'}</option><option value="link">{zh ? '网址' : 'Link'}</option>
          <option value="code">{zh ? '代码' : 'Code'}</option><option value="rich">{zh ? '富文本（简化标记）' : 'Rich text (simple markup)'}</option>
        </select>
        <textarea className="hub-input" rows={3} aria-label={zh ? '收集内容' : 'Inbox content'} value={draft.content}
          placeholder={zh ? '输入文字，或粘贴网址、图片' : 'Type or paste a link or image'} onChange={e => edit({ ...draft, content: e.target.value })} />
      </>}
      {invalid && <span role="alert">{draft.format === 'link' ? (zh ? '请使用 4 KiB 内的 HTTP 或 HTTPS 网址' : 'Use HTTP or HTTPS up to 4 KiB')
        : (zh ? '请检查文本格式，最长 64 KiB' : 'Check the text format and 64 KiB limit')}</span>}
      <div className="hub-inbox-actions">
        <button className="hub-btn hub-btn--sm hub-btn--primary" type="button" disabled={disabled || reading || invalid || !draft.content.trim()}
          onClick={() => void submit()}>{zh ? '保存到收集箱' : 'Save to inbox'}</button>
        <button className="hub-btn hub-btn--sm" type="button" onClick={() => { edit(empty); setCaptureOpen(false) }}>
          {zh ? '放弃输入' : 'Discard input'}</button>
      </div>
    </div>}
    {manual && <ManualSource key={JSON.stringify(box.roots.filter(r => r.available).map(r => [r.projectId, r.folderId]))} box={box} />}
  </>
  return { form, paste, drop }
}
