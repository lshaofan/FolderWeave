import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft } from 'lucide-react'
import { hubProjectFolderReveal, hubTargetResolve, type HubState } from '../../bridge/hub'
import { continuationName, hubTransferPreview, validOriginalName, type TransferPreview } from '../../bridge/hubTransfer'
import { errorCode } from '../../bridge/errors'
import { transferRoots } from '../transferRoots'
import type { VisibleFile } from './ProjectVersions'

export type ContinuationAccess = {
  state: HubState; apply: (id: string, revision: number) => Promise<void>; history: () => void
}
export type ContinuationContext = {
  projectId: string; revision: number; epoch: number; groupId: string; finalId: string | null
  members: VisibleFile[]; rootIds: string[]
}
type Props = {
  context: ContinuationContext; session: string; zh: boolean; busy: boolean; access?: ContinuationAccess
  history?: () => void; close: () => void; onExpired: () => void; onStale: () => void
}
const problem: Record<string, [string, string]> = {
  VERSION_NAME_CONFLICT: ['该名称已有历史记录，请使用其他新文件名。', 'This name has a previous record. Choose a different file name.'],
  CATALOG_LIMIT: ['目录内容超出扫描上限，请缩小关联范围后重试。', 'Catalog limit reached. Link a smaller folder and try again.'],
  TARGET_EXISTS: ['目标已有同名文件，请修改文件名或目标目录。', 'Name in use. Choose another name or folder.'],
  NO_SPACE: ['目标卷空间不足。', 'Insufficient space on the destination volume.'],
  INVALID_INPUT: ['请检查新文件名、格式和目录。', 'Check the new file name, format and folder.'],
  NOT_FOUND: ['未找到目标目录，请核对相对目录。', 'Destination not found. Check the relative folder.'],
  TRANSFER_PENDING: ['续写尚未完成。请从文件操作记录继续原批次，不要重新复制。', 'Registration pending. Resume this batch in file history instead of copying again.'],
  UNKNOWN: ['暂时无法核实执行结果，请先查看文件操作记录。', 'Result unknown. Check file history before trying again.'],
  STALE_REVISION: ['请先复制需要保留的输入，再刷新工作台。', 'Copy any details you want to keep, then refresh the workbench.'],
  CHANGED: ['文件、授权或版本组已变化。请返回版本组重新核实。', 'Files, access or versions changed. Return to Versions and verify again.'],
}
const clean = (value: string, limit: number) => [...value].length <= limit && !/[\p{Cc}]/u.test(value.replace(/[\n\r\t]/g, ''))

export function VersionContinuation({ context, session, zh, busy, access, history, close, onExpired, onStale }: Props) {
  const { members, finalId, groupId, rootIds, projectId, revision } = context
  const first = members.find(f => f.stableId === finalId) ?? members[members.length - 1]!
  const [base, setBase] = useState(first)
  const [folderId, setFolderId] = useState(first.folderId)
  const [path, setPath] = useState('')
  const [name, setName] = useState('')
  const [reason, setReason] = useState('')
  const [feedback, setFeedback] = useState('')
  const [plan, setPlan] = useState<TransferPreview>()
  const [located, setLocated] = useState<string[]>([])
  const [agreed, setAgreed] = useState(false)
  const [error, setError] = useState('')
  const [working, setWorking] = useState<'read' | 'write'>()
  const live = useRef(false)
  const token = useRef(0)
  const writing = useRef(false)
  const pending = error === 'TRANSFER_PENDING' || error === 'UNKNOWN'
  const roots = useMemo(() => transferRoots(access?.state ?? {projects:[]}), [access?.state.projects])
  const route = (id: string) => ({ projectId, folderId:id, relPath:[] as string[] })
  const detached = !access || !roots.path(route(base.folderId)) || !roots.path(route(folderId)) || error === 'CHANGED' || error === 'STALE_REVISION' || pending
  const locked = !!working || busy
  const segments = path ? path.split('/') : []
  const filename = base.relPath.at(-1)!
  const validName = continuationName(filename, name)
  const validPath = segments.every(validOriginalName)
  const validText = clean(reason, 512) && clean(feedback, 256)
  const valid = validName && validPath && validText && !!reason.trim()
  const item = !detached && plan?.items[0]
  const ambiguous = !detached ? [...new Set([base.folderId,folderId])].filter(id => roots.ambiguous(route(id))) : []
  const checked = ambiguous.every(id => located.includes(id))
  const reset = () => {
    ++token.current
    setPlan(undefined)
    setAgreed(false)
    setLocated([])
    setError('')
  }
  useLayoutEffect(() => {
    live.current = true
    return () => { live.current = false; ++token.current }
  }, [])
  useLayoutEffect(() => {
    if (!access) {
      ++token.current
      setPlan(undefined)
      setAgreed(false)
      if (!writing.current) setWorking(undefined)
      setError(previous => ['TRANSFER_PENDING','UNKNOWN','STALE_REVISION'].includes(previous) ? previous : 'CHANGED')
    }
  }, [!!access])
  const fail = (err: unknown, write = false) => {
    const code = String(errorCode(err))
    reset()
    if (code === 'STALE_SESSION') onExpired()
    if (code === 'STALE_REVISION') {
      setError(code)
      onStale()
      return
    }
    if (code === 'TRANSFER_PENDING' || code === 'CATALOG_LIMIT' || code === 'VERSION_NAME_CONFLICT') setError(code)
    else if (write && !['STALE_SESSION','STALE_REVISION','ACCESS_DENIED','RESCAN_REQUIRED','VERSION_CONFLICT','IDENTITY_CHANGED','SOURCE_CHANGED'].includes(code)) setError('UNKNOWN')
    else setError(['INVALID_INPUT','NO_SPACE','TARGET_EXISTS'].includes(code) ? code : 'CHANGED')
  }
  async function preview() {
    if (!valid || !access || detached || locked || writing.current) return
    reset()
    const ticket = token.current
    setWorking('read')
    let resolving = true
    try {
      const scope = { spaceId:access.state.spaceId, expectedRevision:revision }
      const parent = await hubTargetResolve(session,{...scope,projectId,folderId,kind:'folder',selector:{by:'entry',relPath:segments}})
      if (ticket !== token.current) return
      resolving = false
      const next = await hubTransferPreview(session,{...scope,action:'copy',
        sources:[{projectId,folderId:base.folderId,relPath:base.relPath,catalogRevision:base.catalogRevision}],
        destination:{projectId,folderId,relPath:segments,catalogRevision:parent.catalogRevision},newName:name,
        continuation:{groupId,baseId:base.stableId,reason,feedbackSource:feedback}})
      if (ticket !== token.current) return
      const row = next.items[0]!
      if (row.size !== base.size || row.conflict === 'SOURCE_CHANGED') throw {code:'SOURCE_CHANGED'}
      setPlan(next)
      setError(row.conflict ?? '')
    } catch (err) {
      if (ticket === token.current) {
        if (resolving && segments.length && errorCode(err) === 'NOT_FOUND') setError('NOT_FOUND')
        else fail(err)
      }
    } finally {
      if (live.current) setWorking(undefined)
    }
  }
  async function locate(id: string) {
    if (detached || locked || !ambiguous.includes(id)) return
    const ticket = token.current
    setWorking('read')
    try {
      await hubProjectFolderReveal(session, projectId, id, [], 'reveal')
      if (ticket === token.current) setLocated(old => [...old,id])
    } catch (err) {
      if (ticket === token.current) fail(err)
    } finally {
      if (live.current) setWorking(undefined)
    }
  }
  async function confirm() {
    if (!access || detached || locked || !valid || !plan?.canApply || !agreed || !checked || writing.current) return
    writing.current = true
    setWorking('write')
    try {
      await access.apply(plan.previewId,revision)
      // 执行可能先触发撤下目录通知，完成后仅重新读取版本组，不用旧路径拼接新成员。
      if (live.current) close()
    } catch (err) {
      if (live.current) fail(err,true)
    } finally {
      writing.current = false
      if (live.current) setWorking(undefined)
    }
  }
  return <div className="hub-page project-versions" data-search-dirty={!!(reason || feedback || path || name)}>
    <header className="hub-topbar"><div className="hub-topbar-title-row">
      {error !== 'STALE_REVISION' && <button type="button" className="hub-btn hub-btn--ghost" disabled={working === 'write'} onClick={close}>
        <ArrowLeft size={16}/>{zh?'返回版本组':'Back to versions'}</button>}
      <h1 className="hub-title">{zh?'续写新版本':'Create next version'}</h1>
    </div></header>
    <section className="version-list version-next">
      {!detached && <label className="version-input">{zh?'基准版本':'Base version'}
        <select className="hub-select" value={base.stableId} disabled={locked} onChange={e=>{
          reset()
          const file = members.find(f=>f.stableId===e.target.value)!
          setBase(file)
        }}>{members.map(f=><option key={f.stableId} value={f.stableId}>
          {f.label}{f.stableId===finalId?(zh?' · 当前定稿':' · Current final'):''}
        </option>)}</select>
      </label>}
      <div className="version-row">
        <label className="version-input">{zh?'新文件名':'New file name'}
          <input autoFocus className="hub-input" value={name} disabled={locked} readOnly={detached}
            placeholder={!detached ? filename : ''} onChange={e=>{reset();setName(e.target.value)}}/>
        </label>
        {!detached && <label className="version-input">{zh?'目标目录':'Destination'}
          <select className="hub-select" disabled={locked} value={folderId} onChange={e=>{reset();setFolderId(e.target.value);setPath('')}}>
            {rootIds.map(id=><option key={id} value={id}>{roots.path(route(id))}</option>)}
          </select>
        </label>}
        <label className="version-input">{zh?'相对目录':'Relative folder'}
          <input className="hub-input" value={path} disabled={locked} readOnly={detached}
            placeholder={zh?'留空为根目录':'Blank for root'} onChange={e=>{reset();setPath(e.target.value)}}/>
        </label>
      </div>
      <label className="version-input">{zh?'修改理由':'Reason for changes'}
        <textarea className="hub-input" value={reason} rows={2} disabled={locked} readOnly={detached}
          placeholder={zh?'必填，最多 512 字':'Required, up to 512 characters'} onChange={e=>{reset();setReason(e.target.value)}}/>
      </label>
      <label className="version-input">{zh?'意见来源':'Feedback source'}
        <input className="hub-input" value={feedback} disabled={locked} readOnly={detached}
          placeholder={zh?'选填，最多 256 字':'Optional, up to 256 characters'} onChange={e=>{reset();setFeedback(e.target.value)}}/>
      </label>
      {!detached && <div className="hub-topbar-actions">
        <button className="hub-btn" type="button" disabled={locked || !valid} onClick={()=>void preview()}>{zh?'预演续写':'Preview new version'}</button>
        <p>{zh?'保留扩展名，原件与当前定稿不变。':'Keep the extension. The original and current final stay unchanged.'}</p>
      </div>}
      {!detached && name && !validName && <p role="alert">{zh?'请使用合法文件名并保留扩展名。':'Use a valid name with the same extension.'}</p>}
      {!detached && !validPath && <p role="alert">{zh?'使用已有的相对目录，以 / 分隔。':'Use an existing relative folder separated by /.'}</p>}
      {!detached && !validText && <p role="alert">{zh?'修改理由最多 512 字，意见来源最多 256 字，不含控制字符。':'Limit reason to 512 and source to 256 characters. Remove control characters.'}</p>}
      {working && <p role="status">{working==='write'?(zh?'正在另存并登记，请勿关闭。':'Saving and registering…'):(zh?'正在核实文件和目录…':'Checking file and folder…')}</p>}
      {!working && error && <p role="alert">{(problem[error] ?? problem.CHANGED)![zh?0:1]}</p>}
      {pending && <button type="button" className="hub-btn" disabled={!history || busy} onClick={history}>{zh?'打开文件操作记录':'Open file history'}</button>}
      {item && plan && <div className="version-review">
        <strong>{zh?'核对续写':'Review new version'}</strong>
        <bdi>{zh?'基准':'Base'} · {roots.path(item.source!)}</bdi>
        <bdi>{zh?'另存到':'Save as'} · {roots.path(item.destination)}</bdi>
        <p>{item.size.toLocaleString()} B · {item.crossVolume?(zh?'跨卷':'Across volumes'):(zh?'同卷':'Same volume')}</p>
        {ambiguous.map(id=><button type="button" className="hub-btn" key={id} disabled={locked}
          onClick={()=>void locate(id)}>{located.includes(id)?'✓ ':''}{zh?'定位目录 #':'Reveal folder #'}{roots.shortId(id)}</button>)}
        <p>{zh?'副本核实后加入版本组。完成后不可撤销，定稿需另行确认。不会启用自动快照或备份。'
          :'The verified copy joins the group. This cannot be undone. Set the final separately. Automatic snapshots and backups stay off.'}</p>
        <p>{zh ? 'APFS 无法完全阻止并发替换。' : 'APFS cannot prevent every concurrent replacement.'}</p>
        <label className="version-check"><input type="checkbox" checked={agreed} disabled={!plan.canApply || !checked || locked}
          onChange={e=>setAgreed(e.target.checked)}/>{zh?'已核对基准和目标，确认其他程序未在修改文件。':'I verified both paths and no other app is editing the file.'}</label>
        <button type="button" className="hub-btn hub-btn--primary" disabled={!plan.canApply || !agreed || !checked || locked}
          onClick={()=>void confirm()}>{zh?'确认续写 1 项':'Confirm new version · 1 item'}</button>
      </div>}
    </section>
  </div>
}
