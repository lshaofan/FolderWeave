import { useLayoutEffect, useRef, useState } from 'react'
import { referenceRowKey } from './canvasFindModel'
import { FileTypeIcon } from './FileTypeIcon'
import { errorCode } from '../bridge/errors'
import {
  hubReferenceCandidates, hubReferenceEntries, REFERENCE_PAGE_SIZE, type CanvasEndpoint, type HubCanvasTargets,
  type HubCanvasFreeCard, type HubReferenceCandidates, type HubReferenceEntries, type HubResolvedTarget, type HubDirEntry,
} from '../bridge/hub'

type Scope = {
  session: string
  revision: number
  card: HubCanvasFreeCard
  zh: boolean
  invalidate: (folderId: string, code: string) => void
}

type Props = Scope & {
  open?: (proof: HubResolvedTarget) => void
  menu?: (e: React.MouseEvent<HTMLElement>, proof: HubResolvedTarget) => void
  openChild?: (id: string, row: HubDirEntry, revision: string) => void
  publishRows?: (cardId: string, rows?: HubReferenceEntries) => void
  batch?: HubCanvasTargets
  name?: string
  online: boolean
  showHidden: boolean
  canReconnect: boolean
  disabled: boolean
  refresh: (id: string) => void
  reconnect: () => void
}

export function CanvasReference(props: Props) {
  const { card, name, online, batch, zh, canReconnect, disabled, reconnect } = props
  const target = card.reference
  if (!target) return null
  const entry = batch?.entries.find(e => e.stableId === target.stableId && e.kind === target.kind)
  const ambiguous = batch?.unresolved.some(e => e.stableId === target.stableId && e.code === 'AMBIGUOUS')
  const status = !online ? (zh ? '原件暂不可用' : 'Source unavailable')
    : !batch ? (zh ? '正在核实原件…' : 'Checking source…')
      : ambiguous ? (zh ? '原件有多个候选' : 'Multiple possible sources')
        : (zh ? '未找到原件' : 'Source not found')
  const proof = entry && batch && online && name
    ? { ...target, relPath: entry.relPath, revision: batch.revision, catalogRevision: batch.catalogRevision } : null
  const activate = () => { if (proof && !disabled) props.open?.(proof) }
  return <div className="hub-reference">
    {online && name && entry
      ? <div className="hub-reference-name" title={name} tabIndex={0} role="button"
          aria-disabled={disabled} aria-label={(zh ? '打开原件 ' : 'Open original ') + name}
          data-reference-open
          onDoubleClick={activate}
          onKeyDown={event => {
            if (event.key === 'Enter' && !event.nativeEvent.isComposing && !event.repeat) {
              event.preventDefault()
              activate()
            }
          }}
          onContextMenu={event => { if (proof && !disabled) props.menu?.(event, proof) }}>
          <FileTypeIcon name={entry.relPath.at(-1) ?? name} kind={entry.kind} size={15} />
          <span>{name}</span>
        </div>
      : <span role="status">{status}</span>}
    {online && name && entry?.kind === 'folder' && batch && (
      <Directory key={JSON.stringify([card.id, target.stableId, batch.revision, batch.catalogRevision, props.showHidden])}
        {...props} root={entry.relPath} catalogRevision={batch.catalogRevision} />
    )}
    {canReconnect && <button type="button" className="hub-free-card-action" disabled={disabled} onClick={reconnect}>
      {zh ? '改接引用' : 'Reconnect'}
    </button>}
  </div>
}

function Directory({ openChild, publishRows, session, revision, card, zh, invalidate, showHidden, refresh, root, catalogRevision }:
  Props & { root: string[]; catalogRevision: string }) {
  const target = card.reference!
  const [path, setPath] = useState<string[] | null>(null)
  const [rows, setRows] = useState<HubReferenceEntries>()
  const [error, setError] = useState(false)
  const ticket = useRef(0)
  useLayoutEffect(() => () => { ticket.current++ }, [])
  useLayoutEffect(() => {
    if (!rows || !publishRows) return
    publishRows(card.id, rows)
    return () => publishRows(card.id)
  }, [card.id, publishRows, rows])
  async function open(next: string[] | null) {
    const request = ++ticket.current
    setRows(undefined)
    setError(false)
    setPath(next)
    if (!next) return
    const { spaceId, projectId, folderId } = target
    try {
      const result = await hubReferenceEntries(session, { spaceId, projectId, cardId: card.id,
        expectedRevision: revision, relPath: next, showHidden })
      if (request !== ticket.current) return
      if (result.folderId !== folderId) throw { code: 'IDENTITY_CHANGED' }
      if (result.catalogRevision !== catalogRevision || JSON.stringify(result.relPath) !== JSON.stringify([...root, ...next])) {
        refresh(folderId)
        return
      }
      setRows(result)
    } catch (err) {
      if (request !== ticket.current) return
      const code = String(errorCode(err))
      if (code === 'NOT_FOUND' || code === 'AMBIGUOUS') refresh(folderId)
      else if (code === 'INVALID_INPUT') setError(true)
      else invalidate(folderId, code)
    }
  }
  return <>
    <button type="button" className="hub-free-card-action" aria-expanded={!!path}
      onClick={() => void open(path ? null : [])}>
      {path ? (zh ? '收起引用目录' : 'Collapse folder') : (zh ? '展开引用目录' : 'Expand folder')}
    </button>
    {path && <div className="hub-reference-entries">
      {path.length > 0 && <button type="button" onClick={() => void open(path.slice(0, -1))}>
        {zh ? '返回上级' : 'Up'} · {path.join(' / ')}
      </button>}
      {error ? <span role="alert">{zh ? '无法展开此目录' : 'Cannot expand folder'}</span>
        : !rows ? <span role="status">{zh ? '读取中…' : 'Loading…'}</span>
          : !rows.entries.length && !rows.hasUnverified ? <span>{zh ? '空目录' : 'Empty folder'}</span> : rows.entries.map(row => {
            const label = <><FileTypeIcon name={row.name} kind={row.kind} size={13} /><span>{row.name}</span></>
            return row.kind === 'folder'
              ? <button type="button" key={row.name} data-canvas-node-key={referenceRowKey(card.id, row.relPath)} onClick={() => void open([...path, row.name])}>{label}</button>
              : <button type="button" key={row.name} data-canvas-node-key={referenceRowKey(card.id, row.relPath)}
                  data-reference-open onDoubleClick={() => openChild?.(target.folderId, row, rows.catalogRevision)}
                  onClick={e => { if (e.detail === 0) openChild?.(target.folderId, row, rows.catalogRevision) }}>{label}</button>
          })}
      {rows?.hasUnverified && <span role="status">{zh ? '有子项需核对' : 'Some entries need review'}</span>}
      {rows?.truncated && <span>{zh ? '仅显示部分内容' : 'Partial list'}</span>}
    </div>}
  </>
}

type CandidateProps = Scope & {
  roots: { id: string; name: string }[]
  disabled: boolean
  cancel: () => void
  confirm: (endpoint: CanvasEndpoint) => Promise<boolean>
  formatBytes: (bytes: number | null) => string
}

export function CandidatePicker({ session, revision, card, zh, roots, invalidate, disabled, cancel, confirm, formatBytes }: CandidateProps) {
  const target = card.reference!
  const [folderId, setFolderId] = useState(() => roots.find(f => f.id === target.folderId)?.id ?? roots[0]?.id ?? '')
  const [name, setName] = useState('')
  const [filter, setFilter] = useState<{ name: string; offset: number; expectedCatalogRevision?: string }>({ name: '', offset: 0 })
  const [reply, setReply] = useState<HubReferenceCandidates>()
  const [chosen, setChosen] = useState('')
  const [error, setError] = useState(false)
  const root = roots.find(f => f.id === folderId)
  const available = !!root
  const onError = useRef(invalidate)
  useLayoutEffect(() => { onError.current = invalidate })
  useLayoutEffect(() => {
    let live = true
    setReply(undefined)
    setChosen('')
    setError(false)
    if (!available) return
    const { spaceId, projectId } = target
    void hubReferenceCandidates(session, { spaceId, projectId, cardId: card.id, folderId,
      expectedRevision: revision, offset: filter.offset, ...(filter.name && { name: filter.name }),
      ...(filter.expectedCatalogRevision && { expectedCatalogRevision: filter.expectedCatalogRevision }) }).then(result => {
      if (!live) return
      if (result.kind !== target.kind || result.items.some(item => item.stableId === target.stableId && folderId === target.folderId)) throw { code: 'IDENTITY_CHANGED' }
      setReply(result)
    }).catch(err => {
      if (!live) return
      const code = String(errorCode(err))
      if (code === 'INVALID_INPUT') setError(true)
      else onError.current(folderId, code)
    })
    return () => { live = false }
  }, [session, revision, card.id, target, folderId, available, filter])

  const dirty = name.trim() !== filter.name
  const turnPage = (step: -1 | 1) => {
    if (!reply || dirty || disabled) return
    setChosen('')
    setFilter({ name: filter.name, offset: reply.offset + REFERENCE_PAGE_SIZE * step, expectedCatalogRevision: reply.catalogRevision })
  }
  const selected = !dirty && root && reply?.folderId === root.id && reply.items.find(row => row.stableId === chosen)
  const apply = async () => {
    if (!selected || !reply || disabled) return
    const { spaceId, projectId, kind } = target
    if (await confirm({ spaceId, projectId, kind, folderId, stableId: selected.stableId,
      catalogRevision: reply.catalogRevision })) cancel()
  }
  return <form className="hub-linked-bar hub-reference-picker" aria-label={zh ? '改接引用' : 'Reconnect reference'}
    onSubmit={e => { e.preventDefault(); setFilter({ name: name.trim(), offset: 0 }) }}>
    <select className="hub-select" aria-label={zh ? '候选目录' : 'Source folder'} value={folderId}
      disabled={disabled} onChange={e => { setFolderId(e.target.value); setFilter({ name: name.trim(), offset: 0 }) }}>
      {!root && <option value="">{zh ? '请选择目录' : 'Select a folder'}</option>}
      {roots.map(f => <option key={f.id} value={f.id}>{f.name}</option>)}
    </select>
    <input className="hub-input" aria-label={zh ? '候选名称' : 'Candidate name'} placeholder={zh ? '按名称或相对路径查找' : 'Name or relative path'}
      maxLength={255} value={name} disabled={disabled} onChange={e => { setChosen(''); setName(e.target.value) }} />
    <button type="submit" className="hub-btn hub-btn--sm" disabled={disabled || !root}>{zh ? '查找' : 'Find'}</button>
    <button type="button" className="hub-btn hub-btn--sm hub-btn--primary" onClick={() => void apply()}
      disabled={disabled || !selected}>{zh ? '确认改接' : 'Confirm'}</button>
    <button type="button" className="hub-btn hub-btn--sm" onClick={cancel}>{zh ? '取消' : 'Cancel'}</button>
    {!dirty && root && reply && (reply.truncated || reply.offset > 0) && <div className="hub-reference-pages">
      <button type="button" className="hub-btn hub-btn--sm" disabled={disabled || !reply.offset}
        onClick={() => turnPage(-1)}>{zh ? '上一页' : 'Previous'}</button>
      <span>{reply.offset + 1}–{reply.offset + reply.items.length}</span>
      <button type="button" className="hub-btn hub-btn--sm" disabled={disabled || !reply.truncated}
        onClick={() => turnPage(1)}>{zh ? '下一页' : 'Next'}</button>
    </div>}
    <div className="hub-reference-results" key={filter.offset}>
      {!root ? <span role="status">{zh ? '目录暂不可用' : 'Folder unavailable'}</span>
        : dirty ? <span role="status">{zh ? '按回车查找' : 'Press Enter to search'}</span>
        : error ? <span role="alert">{zh ? '请输入名称或相对路径' : 'Enter a name or relative path'}</span>
          : !reply ? <span role="status">{zh ? '正在查找…' : 'Searching…'}</span>
            : !reply.items.length ? <span>{zh ? '没有匹配项' : 'No matches'}</span>
              : reply.items.map(item => <label key={item.stableId}>
                <input type="radio" name="candidate" checked={chosen === item.stableId} disabled={disabled}
                  onChange={() => setChosen(item.stableId)} />
                <span>{item.relPath.join(' / ') || root.name}</span>
                <small>{[item.review && (zh ? '需核对' : 'Review'), formatBytes(item.size),
                  item.modifiedMs != null && new Date(item.modifiedMs).toLocaleString(zh ? 'zh-CN' : 'en')].filter(Boolean).join(' · ')}</small>
              </label>)}
      {!dirty && root && reply?.truncated && <span>{zh ? '仅列出部分候选，可输入相对路径（如 归档/合同）' : 'Partial list. Enter a relative path such as Archive/Contract.'}</span>}
    </div>
  </form>
}

// 旧归类只有原路径，没有原件身份。按原序号删除单项，从不据此定位或绑定现在的条目。
export function LegacyTopicItems({ keys, roots, zh, readOnly, disabled, remove }: {
  keys: string[]
  roots: { id: string; name: string }[]
  zh: boolean
  readOnly: boolean
  disabled: boolean
  remove: (index: number) => void
}) {
  const available = new Map(roots.map(root => [root.id, root.name]))
  return <div className="hub-linked-bar hub-legacy-members">
    <strong>{zh ? '旧归类待核实（' + keys.length + '）' : 'Unverified legacy items (' + keys.length + ')'}</strong>
    {keys.map((key, i) => {
      const separator = key.indexOf('::')
      const root = separator > 0 && available.get(key.slice(0, separator))
      const path = key.slice(separator + 2)
      const valid = !path || path.split('/').every(part => part && part !== '..' && part !== '.')
      return <div key={i}>
        <span>{root && valid ? (zh ? '原路径 · ' : 'Former path · ') + [root, path].filter(Boolean).join(' / ') : (zh ? '原路径不可用' : 'Path unavailable')}</span>
        {!readOnly && <button type="button" className="hub-btn hub-btn--sm" disabled={disabled}
          aria-label={(zh ? '移除旧归类 ' : 'Remove legacy item ') + (i + 1)} onClick={() => remove(i)}>
          {zh ? '移除旧归类' : 'Remove'}
        </button>}
      </div>
    })}
  </div>
}
