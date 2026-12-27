import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ArrowDown, ArrowUp, Check, GripVertical, MessageSquareText } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import type { BranchOrder, HubProjectCanvasMeta as Meta } from '../bridge/hub'
import { readBranch, type BranchQuery } from '../bridge/hubFolderPage'
import { autoOrder, restoreManual } from './branchOrderModel'
import './branchOrder.css'

type Data = Awaited<ReturnType<typeof readBranch>>
type Reason = BranchOrder['reasons'][number]
type Props = {
  session: string; folderName: string; scope: BranchQuery; expired: boolean; zh: boolean; meta: Meta; busy: boolean
  close: () => void; revoke: (folder: string, code: string) => void
  save: (meta: Meta, revision: number, rootId: string) => Promise<boolean>
}
const messages: Record<string, string[]> = {
  ORDER_LIMIT: ['目录读取不完整或超过 2000 项，无法调整顺序。', 'Only complete folders with up to 2,000 items can be ordered.'],
  AMBIGUOUS: ['目录中有身份不明确的项目，请核对原件。', 'Some entries have ambiguous identities. Check the originals.'],
  CATALOG_LIMIT: ['目录超过扫描上限。', 'Folder exceeds the scan limit.'],
  TASK_LIMIT: ['目录读取繁忙，请稍后再试。', 'Folder busy. Try again shortly.'],
  STALE_REVISION: ['工作台已变化，请刷新工作台。', 'Workspace changed. Refresh the workspace.'],
}
export function ReasonMark({ text, zh }: { text?: string; zh: boolean }) {
  return text ? <span className="hub-order-reason" title={text} aria-label={(zh ? '变更原因 ' : 'Change reason ') + text}>
    <MessageSquareText size={14} />
  </span> : null
}

export function BranchOrderPage(props: Props) {
  const { session, scope, zh, close, busy } = props
  const [data, setData] = useState<Data>()
  const [error, setError] = useState('')
  const [attempt, retry] = useState(0)
  const [saving, setSaving] = useState(false)
  const [detached, detach] = useState(false)
  const userText = useRef<string[]>([])
  const expired = props.expired || detached
  useLayoutEffect(() => {
    if (!expired) return
    setData(undefined)
    if (!userText.current.length) close()
    else detach(true)
  }, [expired])
  const cancel = useRef<HTMLButtonElement>(null)
  useLayoutEffect(() => { cancel.current?.focus({ preventScroll: true }) }, [])
  useLayoutEffect(() => {
    if (expired) return
    let active = true
    setError('')
    void readBranch(session, scope, () => active).then(result => {
      if (active) setData(result)
    }, err => {
      if (!active) return
      const code = String(errorCode(err))
      setError(code)
      if (['ACCESS_DENIED', 'IDENTITY_CHANGED', 'VOLUME_OFFLINE', 'NOT_FOUND', 'UNBOUND', 'ROOTS_REVOKED', 'STALE_SESSION', 'STALE_REVISION'].includes(code)) {
        props.revoke(scope.folderId, code)
      }
    })
    return () => { active = false }
  }, [scope, session, attempt, expired])
  useEffect(() => {
    const esc = (e: KeyboardEvent) => {
      if (!e.isComposing && e.keyCode !== 229 && e.key === 'Escape' && !saving) { e.preventDefault(); close() }
    }
    window.addEventListener('keydown', esc)
    return () => window.removeEventListener('keydown', esc)
  }, [close, saving])
  const path = [props.folderName, ...scope.relPath].join(' / ')
  const title = zh ? '顺序与编号' : 'Order and numbering'
  return <section className="hub-transfer hub-order" aria-label={title} data-search-dirty={!!data || detached}>
    <header>
      <div className="hub-transfer-actions">
        <button ref={cancel} className="hub-btn" type="button" onClick={close} disabled={saving}>{zh ? '取消' : 'Cancel'}</button>
        <strong>{title}</strong>
        {data && !expired && <bdi className="hub-order-path" title={path}>{path}</bdi>}
      </div>
      <small>{zh ? '只更新画布，不改文件名' : 'Canvas only. File names stay unchanged.'}</small>
    </header>
    {expired ? <div className="hub-transfer-body">
      <p role="alert">{zh ? '目录已变化，请复制未保存的原因，再刷新工作台。' : 'Folder changed. Copy your unsaved reasons before refreshing.'}</p>
      {userText.current.map((value, i) => <input key={i} className="hub-input" readOnly value={value}
        aria-label={(zh ? '未保存的原因 ' : 'Unsaved reason ') + (i + 1)} />)}
    </div> : data ? <OrderEditor {...props} data={data} saving={saving} setSaving={setSaving} userText={userText} /> :
      <div className="hub-transfer-body">{error ? <>
        <p role="alert">{messages[error]?.[zh ? 0 : 1] ?? (zh ? '无法核实本层目录。' : 'Cannot verify this folder.')}</p>
        <button className="hub-btn" type="button" disabled={busy} onClick={() => retry(n => n + 1)}>{zh ? '重试' : 'Retry'}</button>
      </> : <span role="status">{zh ? '正在核实目录…' : 'Checking folder…'}</span>}</div>}
  </section>
}

const pair = (from: string, to: string) => JSON.stringify([from, to])
const pageSize = 100
const captions = { name: ['按名称', 'Name'], timeline: ['按时间线排', 'Newest first'], manual: ['手动排序', 'Manual'] } as const

function OrderEditor({ scope, meta, data, zh, save, busy, close, saving, setSaving, userText }: Props & {
  userText: { current: string[] }
  data: Data; saving: boolean; setSaving: (value: boolean) => void
}) {
  const { proof, rows } = data
  const old = meta.orders?.find(o => o.root.stableId === proof.root.stableId)
  const legacy = meta.nodeStyles[scope.folderId + '::' + scope.relPath.join('/')]?.sortMode
  const [mode, setMode] = useState<BranchOrder['mode']>(old?.mode ?? (legacy === 'timeline' ? 'timeline' : 'name'))
  const [manual, setManual] = useState(() => restoreManual(rows, old))
  const [numbered, setNumbered] = useState(old?.numbered ?? legacy === 'sequence')
  const [edits, setEdits] = useState(new Map<string, Reason>())
  const [offset, setOffset] = useState(0)
  const [failed, setFailed] = useState(false)
  const [approved, approve] = useState(false)
  const drag = useRef('')
  const [drop, setDrop] = useState<{ index: number; after: boolean }>()
  const list = useRef<HTMLOListElement>(null)
  const focus = useRef<number | null>(null)
  const endpoints = useMemo(() => new Map(proof.members.map(m => [m.stableId, m])), [proof])
  const missing = old?.members.filter(m => !endpoints.has(m.stableId)).length ?? 0
  const prior = useMemo(() => new Map(old?.reasons.filter(r => endpoints.has(r.from) && endpoints.has(r.to))
    .map(r => [pair(r.from, r.to), r])), [old, endpoints])
  const displayed = useMemo(() => mode === 'manual' ? manual : autoOrder(rows, meta, scope.folderId, mode === 'timeline'),
    [mode, manual, rows, meta, scope.folderId])
  const neighbors = useMemo(() => new Set(displayed.slice(1).map((row, i) => pair(displayed[i]!.stableId, row.stableId))), [displayed])
  function updateReasons(next: Map<string, Reason>) {
    // 撤权后仅保留从空栏手填的内容，不复制曾由目录提供的原说明。
    userText.current = [...next].filter(([k, r]) => !prior.has(k) && r.reason).map(([, r]) => r.reason)
    setEdits(next)
  }
  const reasons = new Map(prior)
  let invalid = false
  let detached = false
  for (const [key, edit] of edits) {
    if (!edit.reason) reasons.delete(key)
    else {
      if (!neighbors.has(key)) detached = true
      if (!edit.reason.trim() || Array.from(edit.reason).length > 512 || /[\p{Cc}]/u.test(edit.reason)) invalid = true
      reasons.set(key, edit)
    }
  }
  const disabled = busy || saving
  const blocked = disabled || invalid || detached || reasons.size > 2000 || (!!missing && !approved)
  async function commit() {
    if (blocked) return
    setSaving(true)
    const order: BranchOrder = { root: proof.root, mode, members: manual.map(row => endpoints.get(row.stableId)!),
      numbered, reasons: [...reasons.values()] }
    const orders = [...(meta.orders ?? []).filter(o => o !== old), order]
    if (await save({ ...meta, orders }, scope.expectedRevision, proof.root.stableId)) close()
    else { setSaving(false); setFailed(true) }
  }
  function move(from: number, to: number) {
    if (mode !== 'manual' || disabled || from < 0 || to < 0 || to >= manual.length || to === from) return
    const next = [...manual]
    next.splice(to, 0, ...next.splice(from, 1))
    focus.current = to
    setManual(next)
    setOffset(Math.floor(to / pageSize) * pageSize)
  }
  useLayoutEffect(() => { if (list.current) list.current.scrollTop = 0 }, [offset, mode])
  useLayoutEffect(() => {
    if (focus.current === null) return
    const grip = list.current?.querySelector<HTMLButtonElement>('[data-grip="' + focus.current + '"]')
    grip?.focus({ preventScroll: true })
    grip?.scrollIntoView?.({ block: 'nearest' })
    focus.current = null
  }, [manual])
  return <>
    <div className="hub-order-tools">
      <div className="hub-transfer-actions">
        {(Object.keys(captions) as Array<keyof typeof captions>).map(value => <button type="button" key={value}
          className="hub-btn" disabled={disabled} aria-pressed={value === mode}
          onClick={() => { setMode(value); setOffset(0) }}>{value === mode && <Check size={14} aria-hidden="true"/>}{captions[value][zh ? 0 : 1]}</button>)}
        <label><input type="checkbox" checked={numbered} disabled={disabled} onChange={e => setNumbered(e.target.checked)}/>
          {zh ? '连续编号' : 'Number items'}</label>
      </div>
      <button className="hub-btn hub-btn--primary" type="button" disabled={blocked} onClick={() => void commit()}>
        {saving ? (zh ? '保存中…' : 'Saving…') : (zh ? '保存顺序' : 'Save order')}</button>
    </div>
    <div className="hub-order-status">
      {mode === 'manual' ? (zh ? '拖动手柄或按 ↑ ↓ 调整，Home / End 移到首尾。' : 'Drag the grip or use ↑ ↓. Home / End moves to the first or last position.')
        : (zh ? '置顶项在前。变更原因记录在相邻两项之间。' : 'Pinned items first. Reasons connect consecutive items.')}
      {missing > 0 && <label><input type="checkbox" checked={approved} disabled={disabled} onChange={e => approve(e.target.checked)} />
        {zh ? '确认移除 ' + missing + ' 个不再可见项目的顺序与说明' : 'Remove ordering and reasons for ' + missing + ' unavailable items'}</label>}
      {detached && <div role="alert">{zh ? '编辑过的相邻项已分开。请恢复相邻或' : 'Edited items are no longer adjacent. Restore the order or '}
        <button className="hub-btn hub-btn--sm" type="button" onClick={() => updateReasons(new Map([...edits].filter(([key]) => neighbors.has(key))))}>
          {zh ? '放弃分开项的修改' : 'Discard separated edits'}</button></div>}
      {invalid && <div role="alert">{zh ? '原因限 512 字以内，不能只有空格或包含控制字符。' : 'Use 1–512 characters without control codes or blank-only text.'}</div>}
      {reasons.size > 2000 && <div role="alert">{zh ? '最多保留 2000 条原因。' : 'Up to 2,000 reasons.'}</div>}
      {failed && <div role="alert">{zh ? '未保存，请核对后重试。' : 'Not saved. Check the folder and try again.'}</div>}
    </div>
    {rows.length === 0 && <p className="hub-order-status">{zh ? '本层没有可见项目' : 'No visible entries in this folder'}</p>}
    <ol ref={list} className="hub-order-list" start={offset + 1}>
      {displayed.slice(offset, offset + pageSize).map((row, i) => {
        const index = offset + i
        const prev = displayed[index - 1]
        const key = prev && pair(prev.stableId, row.stableId)
        const arrows = mode === 'manual' && <>
          <button className="hub-icon-btn" type="button" disabled={disabled || !index}
            aria-label={(zh ? '上移' : 'Move up ') + row.name} onClick={() => move(index, index - 1)}><ArrowUp size={15} /></button>
          <button className="hub-icon-btn" type="button" disabled={disabled || index === rows.length - 1}
            aria-label={(zh ? '下移' : 'Move down ') + row.name} onClick={() => move(index, index + 1)}><ArrowDown size={15} /></button>
        </>
        return <li key={row.stableId} data-drop={drop?.index === index ? drop.after ? 'after' : 'before' : undefined}
          onDragOver={e => {
            if (!drag.current) return
            e.preventDefault()
            const box = e.currentTarget.getBoundingClientRect()
            setDrop({ index, after: e.clientY > box.top + box.height / 2 })
          }}
          onDrop={e => {
            if (!drag.current) return
            e.preventDefault()
            const from = manual.findIndex(m => m.stableId === drag.current)
            const after = drop?.index === index && drop.after
            drag.current = ''
            setDrop(undefined)
            if (from !== index) move(from, index + Number(after) - Number(from < index))
          }}>
          {prev && i === 0 && <small>{(zh ? '上一项 · ' : 'Previous item · ') + prev.name}</small>}
          {prev && key && <input type="text" className="hub-input" disabled={disabled}
            aria-label={prev.name + ' → ' + row.name + (zh ? ' 的变更原因' : ' change reason')}
            placeholder={zh ? '变更原因（可选）' : 'Change reason (optional)'}
            value={(edits.get(key) ?? prior.get(key))?.reason ?? ''} onChange={e => {
              const next = new Map(edits)
              if (e.target.value === (prior.get(key)?.reason ?? '')) next.delete(key)
              else next.set(key, { from: prev.stableId, to: row.stableId, reason: e.target.value })
              updateReasons(next)
            }}/>}
          <div className="hub-order-row">
            {mode === 'manual' && <button type="button" className="hub-icon-btn" data-grip={index}
              aria-label={zh ? '调整' + row.name + '的位置' : 'Reorder ' + row.name} draggable={!disabled} disabled={disabled}
              onDragStart={e => {
                drag.current = row.stableId
                e.dataTransfer.effectAllowed = 'move'
                e.dataTransfer.setData('application/x-folderweave-order', row.stableId)
              }}
              onDragEnd={() => { drag.current = ''; setDrop(undefined) }}
              onKeyDown={e => {
                if (e.nativeEvent.isComposing || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return
                const target = new Map([['ArrowUp', index - 1], ['ArrowDown', index + 1], ['Home', 0], ['End', rows.length - 1]]).get(e.key)
                if (target !== undefined) { e.preventDefault(); move(index, target) }
              }}><GripVertical size={16}/></button>}
            {numbered && <span className="hub-pcanvas-seq-num">{String(index + 1).padStart(2, '0')}</span>}
            <bdi title={row.name}>{row.name}</bdi>
            {row.modifiedAt != null && <time>{new Date(row.modifiedAt * 1000).toLocaleString(zh ? 'zh-CN' : 'en')}</time>}
            {arrows}
          </div>
        </li>
      })}
    </ol>
    {rows.length > pageSize && <footer className="hub-transfer-actions">
      <button className="hub-btn" type="button" disabled={!offset} onClick={() => setOffset(offset - pageSize)}>{zh ? '上一页' : 'Previous'}</button>
      <span>{offset + 1}–{Math.min(rows.length, offset + pageSize)} / {rows.length}</span>
      <button className="hub-btn" type="button" disabled={offset + pageSize >= rows.length} onClick={() => setOffset(offset + pageSize)}>{zh ? '下一页' : 'Next'}</button>
    </footer>}
  </>
}
