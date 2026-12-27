import { validContinuationRename, type TransferHistory, type TransferPreview } from '../../bridge/hubTransfer'
import type { Transfer } from '../useCanvasTransfer'

export type ResumeVersionDraft = {
  type: 'resumeVersion'
  name: string
  batch?: TransferHistory
  // 首次冲突预演可得到来源和授权。改名只能改变目标文件名。
  prior?: TransferPreview
}

export function sameContinuation(prior: TransferPreview, next: TransferPreview) {
  const a = prior.items[0]!
  const b = next.items[0]!
  return a.size === b.size && a.crossVolume === b.crossVolume &&
    a.source?.projectId === b.source?.projectId && a.source?.folderId === b.source?.folderId &&
    JSON.stringify(a.source?.relPath) === JSON.stringify(b.source?.relPath) &&
    prior.rebindings.length === next.rebindings.length && prior.rebindings.every(old =>
      next.rebindings.some(r => old.projectId === r.projectId && old.folderId === r.folderId && old.previousFolderId === r.previousFolderId))
}

export function ResumeVersion({ flow, draft }: { flow: Transfer; draft: ResumeVersionDraft }) {
  const { zh, reading, applying } = flow
  const { batch, name } = draft
  const destination = batch?.continuationDestination
  const valid = batch && validContinuationRename(batch, name)
  return <>
    {destination && <div>{zh ? '原定目标' : 'Planned destination'} · <bdi>{flow.roots.path(destination)}</bdi></div>}
    <form className="hub-create-form hub-original-form" data-search-dirty={!!name} onSubmit={e => {
      e.preventDefault()
      if (valid) void flow.renameVersion()
    }} onKeyDown={e => {
      if (e.key === 'Enter' && (e.nativeEvent.isComposing || e.keyCode === 229)) e.preventDefault()
    }}>
      <label>{zh ? '新文件名' : 'New file name'}
        <input className="hub-input" autoComplete="off" value={name} placeholder={destination?.relPath.at(-1)}
          readOnly={!destination} disabled={reading || applying} onChange={e => flow.editVersionName(e.target.value)} />
      </label>
      <button className="hub-btn" type="submit" disabled={!valid || reading || applying}>
        {zh ? '重新预演续写' : 'Preview new version again'}
      </button>
    </form>
    {destination ? <small>{zh ? '请更换文件名并保留扩展名，目标目录不变。' : 'Choose a different name with the same extension. The folder stays unchanged.'}</small>
      : !flow.error && <p role="alert">{zh ? '原批次或授权已变化，请刷新文件操作记录。' : 'Batch or access changed. Refresh file history.'}</p>}
  </>
}
