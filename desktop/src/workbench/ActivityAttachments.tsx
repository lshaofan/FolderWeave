import { useLayoutEffect, useRef, useState } from 'react'
import type { ActivityScope, ActivitySelection } from '../bridge/hubActivity'
import { hubProjectFolderEntries, hubTargetResolve, type HubDirEntry, type HubProject, type HubResolvedTarget } from '../bridge/hub'
import { versionLabels } from './versions/useVisibleVersions'
import { folderPageSize, hubFolderPage, type FolderListing } from '../bridge/hubFolderPage'

type Path = { folderId: string; relPath: string[]; offset?: number; snapshotId?: string }
type Props = {
  session: string; scope: ActivityScope; project: HubProject; selected: HubResolvedTarget[]
  change: (next: HubResolvedTarget[]) => void; zh: boolean; locked: boolean
  reading: boolean; setReading: (reading: boolean) => void
}

export function activitySelection(target: HubResolvedTarget): ActivitySelection {
  const { spaceId, projectId, folderId, kind, stableId, catalogRevision } = target
  return { spaceId, projectId, folderId, kind, stableId, catalogRevision }
}

export function ActivityAttachments({ session, scope, project, selected, change, zh, locked, reading, setReading }: Props) {
  const t = (cn: string, en: string) => zh ? cn : en
  const roots = project.folders.filter(folder => folder.status === 'available')
  const [path, setPath] = useState<Path>()
  const [view, setView] = useState<FolderListing>()
  const labels = versionLabels(roots)
  const [error, setError] = useState('')
  const serial = useRef(0)

  useLayoutEffect(() => () => { serial.current++; setReading(false) }, [setReading])

  async function browse(next: Path) {
    const ticket = ++serial.current
    setPath(next)
    setView(undefined)
    setError('')
    setReading(true)
    try {
      const result = await hubFolderPage(session, { ...scope, ...next, groupBy: 'none', showHidden: false },
        () => hubProjectFolderEntries(session, project.id, next.folderId, next.relPath))
      if (ticket !== serial.current) return
      if (result.folderId !== next.folderId || JSON.stringify(result.relPath) !== JSON.stringify(next.relPath) ||
        result.entries.some(row => JSON.stringify(row.relPath) !== JSON.stringify([...next.relPath, row.name])))
        throw Error()
      setView(result)
    } catch {
      if (ticket === serial.current) setError(t('目录暂不可用，请重新选择。', 'This folder is unavailable. Select it again.'))
    } finally {
      if (ticket === serial.current) setReading(false)
    }
  }

  async function attach(row: HubDirEntry) {
    if (!path || reading || locked) return
    if (row.kind === 'folder') {
      await browse({ folderId: path.folderId, relPath: row.relPath })
      return
    }
    if (selected.length >= 16) return
    const ticket = ++serial.current
    setError('')
    setReading(true)
    try {
      const target = await hubTargetResolve(session, { ...scope, folderId: path.folderId, kind: 'file',
        selector: row.stableId ? { by: 'record', stableId: row.stableId } : { by: 'entry', relPath: row.relPath } })
      if (ticket !== serial.current) return
      if (JSON.stringify(target.relPath) !== JSON.stringify(row.relPath)) throw Error()
      const objectId = target.currentStableId ?? target.stableId
      if (selected.some(item => item.folderId === target.folderId && (item.currentStableId ?? item.stableId) === objectId)) {
        setError(t('该附件已添加。', 'This attachment is already selected.'))
      } else change([...selected, target])
    } catch {
      if (ticket === serial.current) setError(t('文件已变化或不可用，请重新选择。', 'The file changed or became unavailable. Select it again.'))
    } finally {
      if (ticket === serial.current) setReading(false)
    }
  }

  function page(delta: number) {
    if (path && view?.page) void browse({ ...path, snapshotId: view.page.snapshotId, offset: view.page.offset + delta })
  }

  return <fieldset className="activity-attachments" disabled={locked || reading}>
    <legend>{t('附件引用', 'Attachment references')} · {selected.length}/16</legend>
    {selected.map(item => <div className="activity-actions" key={item.folderId + ':' + item.stableId}>
      <span>{item.relPath.join(' / ')}</span>
      <button type="button" className="hub-btn" onClick={() => change(selected.filter(file => file !== item))}>
        {t('移除', 'Remove')}
      </button>
    </div>)}
    {!!roots.length && <label>{t('附件目录', 'Attachment folder')}
      <select className="hub-select" value={path?.folderId ?? ''} onChange={e => {
        const folderId = e.target.value
        if (folderId) void browse({ folderId, relPath: [] })
        else { setPath(undefined); setView(undefined); setError('') }
      }}>
        <option value="">{t('选择目录', 'Select folder')}</option>
        {roots.map(folder => <option key={folder.id} value={folder.id}>{labels.get(folder.id)}</option>)}
      </select>
    </label>}
    {!roots.length && <p>{t('暂无可用的授权目录。', 'No authorized folders are available.')}</p>}
    {path && path.relPath.length > 0 && <div className="activity-actions">
      <button type="button" className="hub-btn" onClick={() => void browse({ folderId: path.folderId, relPath: path.relPath.slice(0, -1) })}>
        {t('上一级', 'Up')}
      </button>
      <span>{path.relPath.join(' / ')}</span>
    </div>}
    {reading && <p role="status">{t('正在核实文件…', 'Verifying files…')}</p>}
    {error && <p role="alert">{error}</p>}
    {view && <>
      <div className="activity-actions">
        {view.entries.map(row => <button key={row.name} type="button" className="hub-btn"
          disabled={row.kind === 'file' && selected.length >= 16}
          onClick={() => void attach(row)}>{row.kind === 'folder' && t('目录 · ', 'Folder · ')}{row.name}</button>)}
        {!view.entries.length && <p>{t('目录为空。', 'This folder is empty.')}</p>}
      </div>
      <div className="activity-actions">
        {view.page && view.page.offset > 0 && <button type="button" className="hub-btn" onClick={() => page(-folderPageSize)}>
          {t('上一页', 'Previous')}
        </button>}
        {view.truncated && (view.page ? <button type="button" className="hub-btn" onClick={() => page(folderPageSize)}>
          {t('下一页', 'Next')}
        </button> : <p>{t('这里只显示目录的首批内容。', 'Only the first page of this folder is shown.')}</p>)}
      </div>
    </>}
  </fieldset>
}
