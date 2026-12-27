import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { Plus } from 'lucide-react'
import { createKinds, createName, validCreation, type CreateKind } from '../bridge/hubTransfer'
import type { Transfer } from './useCanvasTransfer'

export function createLabel(kind: CreateKind, zh: boolean) {
  switch (kind) {
    case 'folder': return zh ? '文件夹' : 'Folder'
    case 'docx': return zh ? '文档 (DOCX)' : 'Document (DOCX)'
    case 'xlsx': return zh ? '工作簿 (XLSX)' : 'Workbook (XLSX)'
    case 'md': return zh ? 'Markdown 文档' : 'Markdown (.md)'
    case 'csv': return zh ? '表格 (CSV)' : 'Table (CSV)'
    case 'txt': return zh ? '文本文档 (TXT)' : 'Text file (TXT)'
  }
}

type Point = { x: number; y: number }

// 使用独立的指针手柄，不触发文件节点自身的拖放、平移或引用。
export function CreateHandle({ name, zh, disabled, open, sibling = false }: {
  name: string; zh: boolean; disabled: boolean; open: () => void; sibling?: boolean
}) {
  const start = useRef<(Point & { pointer: number }) | null>(null)
  const pulled = useRef(false)
  const [end, setEnd] = useState<Point>()
  const origin = start.current
  const cancel = () => { start.current = null; setEnd(undefined) }
  const moving = !!end
  useEffect(() => {
    if (!moving) return
    const escape = (e: KeyboardEvent) => {
      if (e.key === 'Escape') { e.stopPropagation(); e.preventDefault(); cancel() }
    }
    window.addEventListener('blur', cancel)
    window.addEventListener('keydown', escape, true)
    return () => {
      window.removeEventListener('blur', cancel)
      window.removeEventListener('keydown', escape, true)
    }
  }, [moving])
  return <>
    <button type="button" className="hub-icon-btn hub-create-handle" disabled={disabled} draggable={false}
      aria-label={(sibling ? (zh ? '新建到所在目录 · ' : 'Create beside ') : (zh ? '新建到 ' : 'Create in ')) + name}
      title={sibling ? (zh ? '点击或拉出，在同级新建' : 'Click or pull to create a sibling') :
        (zh ? '点击或拉出，在此目录新建' : 'Click or pull to create here')}
      onPointerDown={e => {
        e.stopPropagation()
        if (e.button !== 0 || disabled) return
        e.currentTarget.setPointerCapture?.(e.pointerId)
        pulled.current = false
        start.current = { x: e.clientX, y: e.clientY, pointer: e.pointerId }
      }}
      onPointerMove={e => {
        const from = start.current
        if (!from || from.pointer !== e.pointerId || !(e.buttons & 1)) return
        if (Math.hypot(e.clientX - from.x, e.clientY - from.y) < 6) return
        e.stopPropagation()
        pulled.current = true
        setEnd({ x: e.clientX, y: e.clientY })
      }}
      onPointerUp={e => {
        e.stopPropagation()
        if (start.current?.pointer !== e.pointerId || !start.current) return
        cancel()
        if (pulled.current && !disabled) open()
      }}
      onPointerCancel={cancel} onLostPointerCapture={cancel}
      onClick={e => {
        e.stopPropagation()
        if (!disabled && (!pulled.current || e.detail === 0)) open()
        pulled.current = false
      }}>
      <Plus size={15} />
    </button>
    {origin && end && createPortal(<>
      <svg className="hub-create-guide" aria-hidden="true">
        <line x1={origin.x} y1={origin.y} x2={end.x} y2={end.y} />
        <circle cx={end.x} cy={end.y} r={4} />
      </svg>
      <span className="hub-file-drag" role="status" style={{
        left: Math.max(8, Math.min(end.x + 12, window.innerWidth - 256)),
        top: Math.max(8, Math.min(end.y + 12, window.innerHeight - 52)),
      }}>{zh ? '松开选择新建类型' : 'Release to choose a file type'}</span>
    </>, document.body)}
  </>
}

export function CreateForm({ flow }: { flow: Transfer }) {
  const { creation, zh, applying, reading, editCreation } = flow
  if (!creation) return null
  const { draft, destination, catalogRevision } = creation
  const valid = validCreation(draft)
  const busy = applying || (reading && !!catalogRevision)
  const blocked = busy || !destination
  return <>
    {destination && <div>{zh ? '目标目录' : 'Destination'} · <bdi title={'#' + destination.folderId}>
      {flow.roots.path(destination)}</bdi></div>}
    <form className="hub-create-form" onSubmit={e => { e.preventDefault(); void flow.previewCreation() }}>
      <label>{zh ? '创建类型' : 'Type'}
        <select disabled={blocked} className="hub-select" value={draft.kind}
          onChange={e => editCreation({ ...draft, kind: e.target.value as CreateKind })}>
          {createKinds.map(kind => <option key={kind} value={kind}>{createLabel(kind, zh)}</option>)}
        </select>
      </label>
      <label>{zh ? '名称' : 'Name'}
        <input className="hub-input" value={draft.name} readOnly={blocked} autoComplete="off"
          aria-invalid={!!draft.name && !valid} onChange={e => editCreation({ ...draft, name: e.target.value })}
          onKeyDown={e => { if (e.key === 'Enter' && (e.nativeEvent.isComposing || e.keyCode === 229)) e.preventDefault() }} />
      </label>
      <button className="hub-btn" type="submit" disabled={blocked || !catalogRevision || !valid}>
        {zh ? '预演新建' : 'Preview creation'}</button>
    </form>
    {!!draft.name && !valid && <p role="alert">{zh
      ? '名称无效。请避开保留名、首尾空格、开头或结尾的点、路径分隔符及特殊字符，含扩展名最多 255 字节。'
      : 'Use a valid name without reserved characters, surrounding spaces or leading or trailing dots. Limit including extension: 255 bytes.'}</p>}
    {valid && !flow.plan && destination && <small>{zh ? '最终名称' : 'Final name'} · <bdi>{createName(draft)}</bdi></small>}
    {!destination && !flow.error && <p role="alert">{zh ? '目标已失效。请复制名称，重新选择目录后再预演。'
      : 'Destination expired. Copy the name, select a folder again and preview.'}</p>}
  </>
}
