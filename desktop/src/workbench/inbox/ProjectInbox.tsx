import { useLayoutEffect, useRef, useState, type DragEvent, type ClipboardEvent, type ReactNode } from 'react'
import { ChevronRight, RefreshCw, X } from 'lucide-react'
import type { InboxItem } from '../../bridge/hubInbox'
import { batchLimit, labelOf, problem, reasons, watchLimit } from './model'
import type { Inbox } from './useInbox'
import './inbox.css'

const states = { pending: ['待整理', 'Pending'], classified: ['已归类', 'Filed'], ignored: ['已忽略', 'Ignored'] } as const
const formats = {
  file: ['文件', 'File'], folder: ['目录', 'Folder'], png: ['PNG', 'PNG'], jpeg: ['JPEG', 'JPEG'],
  code: ['代码', 'Code'], text: ['文本', 'Text'], link: ['网址', 'Link'], rich: ['富文本', 'Rich text'],
}

function InboxLine({ box, row }: { box: Inbox; row: InboxItem }) {
  const { zh, roots, tab, draft, update, disabled, readOnly, state } = box
  const label = labelOf(row, roots, zh)
  const checked = draft.ids.includes(row.id)
  const source = !row.sourceFolderId && row.sourceProjectId && state.projects.find(p => p.id === row.sourceProjectId)
  const place = row.placed
  const destination = place && state.projects.find(p => p.id === place.projectId)
  return <li className="hub-inbox-line" data-selected={checked} draggable={!disabled && tab === 'pending' && !row.unavailable}
    onDragStart={event => box.begin(event, row)} onDragEnd={box.end}>
    <label>
      {tab !== 'classified' && !readOnly && <input type="checkbox" checked={checked} aria-label={label}
        disabled={disabled || draft.confirm || (!checked && draft.ids.length >= batchLimit)} onChange={() => update({
          ...draft, ids: checked ? draft.ids.filter(id => id !== row.id) : [...draft.ids, row.id],
        })} />}
      <span>{label}</span>
    </label>
    <small>{formats[row.format][zh ? 0 : 1]} · {new Date(row.addedAt).toLocaleString(zh ? 'zh-CN' : 'en')}
      {source && ' · ' + source.name}</small>
    {tab === 'pending' && !row.unavailable && row.suggestions.map(s => {
      const project = state.projects.find(p => p.id === s.projectId)
      if (!project) return null
      const eligible = row.eligibleProjectIds.includes(s.projectId)
      return <button key={s.projectId} type="button" className="hub-inbox-suggestion"
        disabled={!eligible || disabled || draft.confirm || (!checked && draft.ids.length >= batchLimit)}
        onClick={() => update({ projectId: s.projectId, topicKey: '', confirm: false,
          ids: checked ? draft.ids : [...draft.ids, row.id] })}>
        {project.name} · {s.reasons.map(r => reasons[r][zh ? 0 : 1]).join(' / ')}
        {!eligible && (zh ? ' · 待授权' : ' · Needs access')}
      </button>
    })}
    {tab === 'classified' && !place && row.format === 'file' &&
      <small>{zh ? '已通过文件操作归类' : 'Filed by file operation'}</small>}
    {place && destination && <button type="button" className="hub-btn hub-btn--sm" disabled={!!row.unavailable}
      onClick={() => { box.close(); box.jump(place) }}>
      {zh ? '定位到画布' : 'Locate on canvas'} · {destination.name}<ChevronRight size={14} />
    </button>}
  </li>
}

function Assignment({ box }: { box: Inbox }) {
  const { zh, disabled, draft, update, state, topics, canPlace, selected, eligible, edit, tab, roots } = box
  const project = state.projects.find(p => p.id === draft.projectId)
  const valid = eligible(draft.projectId)
  if (!selected.length || tab === 'classified') return null
  if (draft.confirm && canPlace) return <div className="hub-inbox-block">
    <strong>{zh ? '核对归类' : 'Review filing'} · {selected.length}</strong>
    <span>{project?.name} / {topics.find(t => t.key === draft.topicKey)?.name}</span>
    <ol>{selected.map(item => <li key={item.id}>{labelOf(item, roots, zh)}</li>)}</ol>
    <div className="hub-inbox-actions">
      <button type="button" className="hub-btn hub-btn--sm hub-btn--primary" disabled={disabled} onClick={box.place}>
        {zh ? '确认引用' : 'Confirm reference'}</button>
      <button type="button" className="hub-btn hub-btn--sm" disabled={disabled} onClick={() => update({ ...draft, confirm: false })}>
        {zh ? '取消归类' : 'Cancel filing'}</button>
    </div>
  </div>
  return <div className="hub-inbox-block">
    <div className="hub-inbox-actions">
      <strong>{zh ? '已选' : 'Selected'} {selected.length} / {batchLimit}</strong>
      <button type="button" className="hub-btn hub-btn--sm" disabled={disabled}
        onClick={() => void edit({ op: tab === 'pending' ? 'ignore' : 'restore', ids: selected.map(i => i.id) })}>
        {tab === 'pending' ? (zh ? '忽略' : 'Ignore') : (zh ? '恢复' : 'Restore')}
      </button>
      <button type="button" className="hub-btn hub-btn--sm" onClick={() => update({ ...draft, ids: [] })}>
        {zh ? '取消选择' : 'Clear selection'}</button>
    </div>
    {tab === 'pending' && box.transfer && <button type="button" className="hub-btn hub-btn--sm"
      disabled={disabled || selected.length !== draft.ids.length || selected.some(i => i.format !== 'file' || !!i.unavailable)}
      onClick={() => box.transfer?.(selected)}>{zh ? '复制或移动原件' : 'Copy or move files'}</button>}
    {tab === 'pending' && <>
      <label>{zh ? '目标项目' : 'Project'}
        <select className="hub-select" value={draft.projectId} disabled={disabled}
          onChange={e => update({ ...draft, projectId: e.target.value, topicKey: '' })}>
          {state.projects.map(p => <option key={p.id} value={p.id} disabled={!eligible(p.id)}>
            {p.name}{!eligible(p.id) && (zh ? ' · 未授权' : ' · Needs access')}</option>)}
        </select>
      </label>
      {!valid ? <small>{zh ? '请选已授权相同来源目录的项目' : 'Choose a project with the same source access'}</small>
        : !topics.length ? <small>{zh ? '请先在目标画布创建主题' : 'Create a topic on the destination canvas first'}</small>
        : <label>{zh ? '目标主题' : 'Topic'}
          <select className="hub-select" value={draft.topicKey} disabled={disabled}
            onChange={e => update({ ...draft, topicKey: e.target.value })}>
            <option value="">{zh ? '选择主题或拖到主题上' : 'Choose or drop on a topic'}</option>
            {topics.map(t => <option key={t.key} value={t.key}>{t.name}</option>)}
          </select>
        </label>}
      <button className="hub-btn hub-btn--sm hub-btn--primary" type="button" disabled={disabled || !canPlace}
        onClick={() => update({ ...draft, confirm: true })}>{zh ? '核对归类' : 'Review filing'}</button>
    </>}
  </div>
}

function Watch({ box }: { box: Inbox }) {
  const { view, watching, roots, zh, disabled, watch } = box
  const [chosen, choose] = useState('')
  const options = roots.filter(r => r.available && !watching.some(w => w.folderId === r.folderId))
  const root = options.find(r => r.folderId === chosen)
  return <details className="hub-inbox-watch">
    <summary>{zh ? '目录监听' : 'Folder watches'} · {view || watching.length ? watching.length : '…'} / {watchLimit}</summary>
    {(view || watching.length > 0) && <div className="hub-inbox-block">
      <small>{zh ? '仅收集启用后新增的资料，关闭授权窗口或切换空间即停止。' :
        'Only new arrivals. Stops when the authorizing window closes or changes workspace.'}</small>
      {watching.map(w => <div className="hub-inbox-actions" key={w.folderId}>
        <span>{roots.find(r => r.available && r.folderId === w.folderId && r.projectId === w.projectId)?.name ??
          (zh ? '目录不可用' : 'Unavailable folder')}</span>
        <button type="button" className="hub-btn hub-btn--sm" disabled={disabled} onClick={() => void watch(w, false)}>
          {zh ? '停止监听' : 'Stop watching'}
        </button>
      </div>)}
      {!box.readOnly && view && <>
        <select className="hub-select" aria-label={zh ? '监听目录' : 'Watch folder'} value={root ? chosen : ''}
          onChange={e => choose(e.target.value)} disabled={disabled || !view || watching.length >= watchLimit}>
          <option value="">{zh ? '选择已授权目录' : 'Choose an authorized folder'}</option>
          {options.map(r => <option key={r.folderId} value={r.folderId}>{r.name}</option>)}
        </select>
        <button type="button" className="hub-btn hub-btn--sm" disabled={disabled || !view || !root || watching.length >= watchLimit}
          onClick={() => root && void watch(root, true)}>{zh ? '启用监听' : 'Start watching'}</button>
      </>}
    </div>}
  </details>
}

export function ProjectInbox({ box, capture, drop, paste }: {
  box: Inbox; capture: ReactNode; drop: (e: DragEvent) => void; paste: (e: ClipboardEvent) => void
}) {
  const { zh, open, disabled, readOnly, review, resolving, tab, message, error, waiting, items, view } = box
  const visible = items.filter(item => item.state === tab)
  const body = useRef<HTMLDivElement>(null)
  const heading = useRef<HTMLHeadingElement>(null)
  useLayoutEffect(() => { if (open) heading.current?.focus({ preventScroll: true }) }, [open])
  useLayoutEffect(() => { if (body.current) body.current.scrollTop = 0 },
    [tab, review, box.offset, box.draft.confirm, box.draft.ids.length > 0, message, box.manual])
  if (!open) return null
  const name = zh ? '跨项目收集箱' : 'Workspace inbox'
  return <aside className="hub-inbox-panel" aria-label={name} onPaste={paste}
    onDragOver={e => { e.preventDefault(); e.dataTransfer.dropEffect = 'link' }} onDrop={drop}
    onKeyDown={e => {
      if (e.key === 'Escape' && !e.nativeEvent.isComposing) {
        e.stopPropagation()
        if (box.draft.confirm) box.update({ ...box.draft, confirm: false })
        else box.close()
      }
    }}>
    <header>
      <h2 tabIndex={-1} ref={heading}>{name}</h2>
      <button className="hub-icon-btn" type="button" disabled={box.busy} title={zh ? '刷新收集箱' : 'Refresh inbox'}
        onClick={() => void box.refreshView()}><RefreshCw size={14} /></button>
      <button className="hub-icon-btn" type="button" title={zh ? '关闭收集箱' : 'Close inbox'}
        onClick={box.close}><X size={16} /></button>
    </header>
    <div className="hub-inbox-scroll" ref={body}>
      {message && <div role="status">{message}</div>}
      {error && <div role="alert">{problem(error, zh)}</div>}
      {waiting && <div role="status">{zh ? '正在核对来源…' : 'Checking sources…'}</div>}
      {readOnly && <small>{zh ? '完全只读' : 'Read-only'}</small>}
      {resolving && <div role="status">{zh ? '正在核对原件…' : 'Verifying originals…'}</div>}
      {review.length > 0 && <div className="hub-inbox-block">
        <strong>{zh ? '核对来源' : 'Review sources'} · {review.length}</strong>
        <ol>{review.map((r, i) => <li key={i}>{r.name}</li>)}</ol>
        <div className="hub-inbox-actions">
          <button type="button" className="hub-btn hub-btn--sm hub-btn--primary" disabled={disabled || !view}
            onClick={() => void box.edit({ op: 'source', selections: review.map(r => r.source) })}>
            {zh ? '确认收集' : 'Confirm collection'}</button>
          <button type="button" className="hub-btn hub-btn--sm" onClick={box.clearReview}>{zh ? '取消收集' : 'Cancel collection'}</button>
        </div>
      </div>}
      {!readOnly && capture}
      <Watch box={box} />
      <div className="hub-inbox-actions">
        {(Object.keys(states) as InboxItem['state'][]).map(s => <button key={s} type="button" aria-pressed={tab === s}
          className="hub-btn hub-btn--sm" onClick={() => box.switchTab(s)}>{states[s][zh ? 0 : 1]}</button>)}
      </div>
      {(box.offset > 0 || (view && view.total > view.items.length)) && <div className="hub-inbox-actions">
        <button type="button" className="hub-btn hub-btn--sm" disabled={!box.offset || box.busy || resolving}
          onClick={() => box.changePage(-1)}>{zh ? '上一页' : 'Previous'}</button>
        {view && <small>{box.offset + 1}–{box.offset + view.items.length} / {view.total}</small>}
        <button type="button" className="hub-btn hub-btn--sm"
          disabled={box.busy || resolving || !view || box.offset + view.items.length >= view.total}
          onClick={() => box.changePage(1)}>{zh ? '下一页' : 'Next'}</button>
      </div>}
      {!readOnly && <Assignment box={box} />}
      {view && (!visible.length ? <small>{zh ? '暂无条目' : 'No items'}</small>
        : <ul>{visible.map(row => <InboxLine key={row.id} row={row} box={box} />)}</ul>)}
    </div>
  </aside>
}
