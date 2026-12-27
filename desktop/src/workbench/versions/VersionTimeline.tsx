import { useState } from 'react'
import { ChevronDown, ChevronRight } from 'lucide-react'
import type { ProjectGroup } from '../../bridge/hubVersions'
import type { VersionAction } from '../../bridge/versions'
import type { VersionControls, VisibleFile } from './ProjectVersions'
import { FileInfo } from './VersionPicker'
import { processEndpointLabel, type ProcessEndpoint } from './VersionProcessReport'

type Props = VersionControls & { group: ProjectGroup; open: boolean; index: number; toggle: () => void; add?: () => void
  deliveredFinalId?: string; historicalVersionId?: string; startContinuation?: (members: VisibleFile[]) => void
  process?: { ends: ProcessEndpoint[]; open: () => void } }
type Pending = Extract<VersionAction, { op: 'setFinal' | 'remove' }>

function unavailableLabel(group: ProjectGroup, id: string, zh: boolean, final = false) {
  switch (group.memberStatus[id]) {
    case 'missing':
      return final ? (zh ? '定稿失联，暂不可交付' : 'Final missing. Delivery blocked.') : (zh ? '文件失联' : 'File missing')
    case 'review':
      return final ? (zh ? '定稿身份有歧义，暂不可交付' : 'Final identity ambiguous. Delivery blocked.') : (zh ? '身份有歧义' : 'Ambiguous identity')
    default:
      return final ? (zh ? '定稿暂不可核实，暂不可交付' : 'Final unverified. Delivery blocked.') : (zh ? '文件暂不可核实' : 'File unverified')
  }
}

export function VersionTimeline(props: Props) {
  const { group, zh, open, toggle, files, index } = props
  const { finalId, finalAvailable, deliveryId, conflict } = group
  const missing = group.members.some(id => !files.has(id))
  const name = missing ? (zh ? '版本组 ' : 'Group ') + (index + 1) : group.name
  const final = finalId && finalAvailable && group.members.includes(finalId) ? files.get(finalId) : undefined
  const deliverable = !!final && deliveryId === finalId && !conflict
  const status = !finalId ? (zh ? '未指定定稿' : 'No final')
    : !final ? unavailableLabel(group, finalId, zh, true)
    : (zh ? '定稿 · ' : 'Final · ') + final.label
  return <article data-search-object={group.id} tabIndex={-1} className="version-group">
    <button className="version-disclosure" type="button" aria-expanded={open}
      aria-label={(open ? (zh ? '收起 ' : 'Collapse ') : (zh ? '展开 ' : 'Expand ')) + name} onClick={toggle}>
      {open ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
      <span className="version-text">
        <strong>{name} · {group.members.length} {zh ? '版' : 'versions'}</strong>
        <span className={deliverable ? 'version-final' : finalId && !final ? 'versions-warning' : ''}>{status}</span>
      </span>
      {group.source === 'project' && <span className="hub-subtitle">{zh ? '目录版本组 · 只读' : 'Folder group · Read only'}</span>}
      {final && !deliverable && !conflict && <span className="versions-warning">{zh ? '暂不可交付' : 'Delivery blocked'}</span>}
      {conflict && <span className="versions-warning">{zh ? '组版冲突，暂不可交付' : 'Conflicting groups. Delivery blocked.'}</span>}
    </button>
    {open && <Timeline {...props} deliverable={deliverable} />}
  </article>
}

function Timeline({ group, zh, files, busy, submit, readOnly, add, deliverable, startContinuation, deliveredFinalId, historicalVersionId, process }: Props & { deliverable: boolean }) {
  const [pending, setPending] = useState<Pending>()
  const writable = !readOnly && group.source === 'hub'
  const candidates = group.timeline.flatMap(id => {
    const file = files.get(id)
    return file && (id !== group.finalId || group.finalAvailable) && file.size !== null && file.size >= 0 &&
      file.size <= 64 * 1024 * 1024 && !file.relPath.some(s => s.toLowerCase() === '.git') ? [file] : []
  })
  const selected = pending?.op === 'setFinal' ? pending.recordId : group.finalId
  const label = (id: string | null) => id ? files.get(id)?.label ?? unavailableLabel(group, id, zh) : (zh ? '无' : 'None')
  const confirm = pending?.op === 'remove' ? (zh ? '确认移出' : 'Confirm removal')
    : pending?.recordId === null ? (zh ? '确认取消定稿' : 'Confirm clearing final')
    : group.finalId ? (zh ? '确认换稿' : 'Confirm replacement') : (zh ? '确认定稿' : 'Confirm final')
  return <div className="version-timeline">
    <ol aria-label={zh ? '版本时间线' : 'Version timeline'}>
      {group.timeline.map((id, index) => {
        const file = files.get(id)
        const name = file?.label ?? unavailableLabel(group, id, zh) + ' ' + (index + 1)
        const current = id === group.finalId
        const receipt = file && group.continuations?.find(r => r.recordId === id && files.has(r.baseId))
        const endpoint = process?.ends.find(end => end.id === id)
        return <li key={id} className="version-row">
          {writable && !group.conflict && <input type="radio" name={'final-' + group.id} checked={selected === id}
            aria-label={(zh ? '设为定稿 ' : 'Set as final ') + name} disabled={busy || !file}
            onChange={() => setPending(current ? undefined : { op: 'setFinal', groupId: group.id, recordId: id })} />}
          {file ? <FileInfo file={file} zh={zh} /> : <span className="version-file">{name}</span>}
          {file && historicalVersionId === id && <strong className="version-final">{zh ? '事件中的版本' : 'Version in event'}</strong>}
          {file && deliveredFinalId===id && <strong className="version-final">{zh?'交付时定稿':'Final at delivery'}</strong>}
          {current && <span className={deliverable ? 'version-final' : 'versions-warning'}>{zh ? '当前定稿' : 'Current final'}</span>}
          {writable && !current && group.members.length > 1 &&
            <button className="hub-btn hub-btn--sm" type="button" disabled={busy} aria-label={(zh ? '移出版本组 ' : 'Remove from group ') + name}
              onClick={() => setPending({ op: 'remove', groupId: group.id, recordId: id })}>{zh ? '移出组' : 'Remove'}</button>}
          {receipt && <div className="version-receipt">
            <span>{zh ? '续写自 ' : 'Based on '}{label(receipt.baseId)}</span>
            <span>{zh ? '修改理由 · ' : 'Reason · '}{receipt.reason}</span>
            {receipt.feedbackSource && <span>{zh ? '意见来源 · ' : 'Feedback source · '}{receipt.feedbackSource}</span>}
            <time className="version-date">{endpoint ? processEndpointLabel(endpoint, zh)
              : new Date(receipt.atMs).toLocaleString(zh ? 'zh-CN' : 'en')}</time>
          </div>}
        </li>
      })}
    </ol>
    {pending ? <div className="version-row">
      <span className="version-text">{pending.op === 'remove' ? (zh ? '仅移出版本组，保留原文件' : 'Keep the original file')
        : (zh ? '变更定稿' : 'Change final')}
        <strong>{pending.op === 'setFinal' && label(group.finalId) + ' → '}{label(pending.recordId)}</strong>
      </span>
      <div className="hub-topbar-actions">
        <button className="hub-btn" type="button" disabled={busy} onClick={() => setPending(undefined)}>{zh ? '取消' : 'Cancel'}</button>
        <button className="hub-btn hub-btn--primary" type="button" disabled={busy} onClick={() => void submit(pending)}>{confirm}</button>
      </div>
    </div> : (writable || process) && <div className="hub-topbar-actions">
      {process && <button type="button" className="hub-btn hub-btn--sm" disabled={busy}
        onClick={process.open}>{zh ? '分支过程记录' : 'Branch process report'}</button>}
      {writable && !group.conflict && startContinuation && group.members.length < 256 && candidates.length > 0 &&
        <button type="button" className="hub-btn hub-btn--primary hub-btn--sm" disabled={busy}
          onClick={() => startContinuation(candidates)}>{zh ? '续写新版本' : 'Create next version'}</button>}
      {writable && !group.conflict && add && group.members.length < 256 &&
        <button type="button" className="hub-btn hub-btn--sm" disabled={busy} onClick={add}>{zh ? '追加成员' : 'Add members'}</button>}
      {writable && group.finalId && <button type="button" className="hub-btn hub-btn--sm" disabled={busy}
        onClick={() => setPending({ op: 'setFinal', groupId: group.id, recordId: null })}>{zh ? '取消定稿' : 'Clear final'}</button>}
    </div>}
    {!!group.history.length && <details>
      <summary>{(zh ? '定稿记录 · ' : 'Final history · ') + group.history.length}</summary>
      {group.history.map((change, i) => <div key={i} className="version-row">
        <span className="version-text">{label(change.from)} → {label(change.to)}</span>
        <time className="version-date">{new Date(change.atMs).toLocaleString(zh ? 'zh-CN' : 'en')}</time>
      </div>)}
    </details>}
  </div>
}
