import { useSearchSelection, type SearchSelection } from '../SearchNavigation'
import { useEffect, useState } from 'react'
import { ArrowLeft, Plus, RefreshCw } from 'lucide-react'
import { useVisibleVersions } from './useVisibleVersions'
import { useVersionScan } from './useVersionScan'
import type { HubProject, HubState, HubWriteGuard } from '../../bridge/hub'
import { editProjectVersions, type ProjectVersionFile } from '../../bridge/hubVersions'
import type { VersionAction } from '../../bridge/versions'
import { VersionPicker, Suggestions, type Draft } from './VersionPicker'
import { VersionTimeline } from './VersionTimeline'
import { VersionContinuation, type ContinuationContext, type ContinuationAccess } from './VersionContinuation'
import { VersionProcessReport, type ProcessContext } from './VersionProcessReport'
import './versions.css'

type Props = {
  selection?: SearchSelection & { deliveredFinalId?: string; historicalVersionId?: string }
  continuation?: ContinuationAccess
  session: string; spaceId: string; revision: number; project: HubProject; zh: boolean
  busy: boolean; blocked: boolean; readOnly: boolean; epoch: number
  onBack: () => void; onExpired: () => void; onStale: () => void
  save: (revision: number, send: (guard: HubWriteGuard) => Promise<HubState>, reject: (code: string) => void) => Promise<boolean>
}
export type VisibleFile = ProjectVersionFile & { label: string; directory: string }
export type VersionControls = {
  files: Map<string, VisibleFile>; zh: boolean; busy: boolean; readOnly: boolean
  submit: (action: VersionAction) => Promise<void>
}

export function ProjectVersions(props: Props) {
  const { zh, onBack, project, revision, epoch, blocked } = props
  const [name, setName] = useState<string>()
  const [draft, setDraft] = useState<ContinuationContext>()
  const [process, setProcess] = useState<ProcessContext>()
  const [tick, setTick] = useState(0)
  const [expanded, expand] = useState<string>()
  useSearchSelection(props.selection)
  useEffect(() => { if (props.selection) expand(props.selection.id) }, [props.selection])
  if (process) {
    const stale = blocked || process.session !== props.session || process.spaceId !== props.spaceId || process.projectId !== project.id ||
      process.revision !== revision || process.epoch !== epoch
    return <VersionProcessReport key={stale ? 'stale' : 'active'} context={process} zh={zh}
      blocked={stale} busy={props.busy} readOnly={props.readOnly} close={() => setProcess(undefined)}
      onExpired={props.onExpired} onStale={props.onStale} />
  }
  if (draft) return <VersionContinuation context={draft} session={props.session} zh={zh} busy={props.busy}
    access={!blocked && !props.readOnly && epoch === draft.epoch && revision === draft.revision ? props.continuation : undefined}
    history={props.continuation?.history} close={() => setDraft(undefined)} onExpired={props.onExpired} onStale={props.onStale} />
  // 手填名称独立保留，目录变化时一并销毁旧候选、预填名称和文件选择。
  return <div className="hub-page project-versions">
    <header className="hub-topbar">
      <div className="hub-topbar-title-row">
        <button type="button" className="hub-btn hub-btn--ghost" disabled={props.busy} onClick={onBack}>
          <ArrowLeft size={16} />{zh ? '返回项目' : 'Back to project'}</button>
        <h1 className="hub-title">{zh ? '版本组' : 'Versions'}</h1>
        <span className="hub-subtitle">{project.name}</span>
      </div>
    </header>
    {blocked ? name && <input readOnly className="hub-input" aria-label={zh ? '版本组名称' : 'Group name'} value={name} />
      : <VersionList key={JSON.stringify([revision, epoch, tick])} {...props} startContinuation={setDraft} name={name} setName={setName}
          startProcess={setProcess} refresh={() => setTick(n => n + 1)} expanded={expanded} expand={expand} />}
  </div>
}

function VersionList({ session, spaceId, revision, project, zh, readOnly, busy, save, onExpired, onStale,
  name, setName, refresh, expanded, expand, continuation, epoch, startContinuation, startProcess, selection }: Props & {
  startContinuation: (context: ContinuationContext) => void
  startProcess: (context: ProcessContext) => void
  name?: string; setName: (value?: string) => void; refresh: () => void; expanded?: string; expand: (id?: string) => void
}) {
  const { view, progress, failure, abandon } = useVersionScan({ session, spaceId, projectId: project.id, revision, onExpired, onStale })
  // 保存时可能先收到新修订，随后才收到成功回执。跨修订只沿用父级的手填草稿。
  const [localDraft, setDraft] = useState<Draft>()
  const draft = localDraft ?? (name !== undefined ? {} : undefined)
  const styles = project.canvasMeta?.nodeStyles
  const files = useVisibleVersions(project,view)
  const grouped = new Set(view?.groups.flatMap(g => g.members))
  const choices = [...files.values()].filter(f => !grouped.has(f.stableId))
  const suggestions = view?.suggestions.filter(p => p.members.every(id => files.has(id) && !grouped.has(id))) ?? []
  const submit = async (action: VersionAction) => {
    if (!view || failure || busy || readOnly) return
    const ids = action.op === 'create' || action.op === 'add' ? action.members
      : action.op === 'setFinal' && action.recordId ? [action.recordId] : []
    const selections = ids.flatMap(id => {
      const file = files.get(id)
      if (!file) return []
      const { stableId, catalogRevision, folderId } = file
      return [{ stableId, catalogRevision, folderId }]
    })
    if (ids.length !== selections.length) return
    if (await save(view.revision, guard => editProjectVersions(session, project.id, action, selections, guard), code => {
      if (!['INVALID_INPUT', 'READ_ONLY'].includes(code)) abandon(code)
    })) {
      setName()
      setDraft(undefined)
      if (action.op === 'create') expand()
    }
  }
  const controls = { files, zh, busy, readOnly, submit }
  const reportEntry = (group: NonNullable<typeof view>['groups'][number]) => {
    if (group.source !== 'hub' || group.conflict) return undefined
    const receipts = group.continuations?.filter(receipt => files.has(receipt.baseId) && files.has(receipt.recordId))
    if (!receipts?.length) return undefined
    // 本地时间线按文件修改时间排序。外发终点用续写登记时间和宿主稳定 ID。
    receipts.sort((a, b) => a.atMs - b.atMs || a.recordId.localeCompare(b.recordId))
    const prefixes = receipts.map(receipt => receipt.recordId.slice(0, 8).toUpperCase())
    const ends = receipts.map(({ recordId, atMs }, index) => {
      const prefix = prefixes[index]!
      const code = prefixes.indexOf(prefix) === prefixes.lastIndexOf(prefix) ? prefix : recordId.toUpperCase()
      return { id: recordId, atMs, code }
    })
    return { ends, open: () => startProcess({ session, spaceId, projectId: project.id, revision, epoch, groupId: group.id, ends }) }
  }
  const reload = <button className="hub-btn" type="button" disabled={busy} onClick={refresh}>
    <RefreshCw size={14} />{zh ? '刷新版本' : 'Refresh versions'}</button>
  const savedName = name && <input readOnly className="hub-input" aria-label={zh ? '版本组名称' : 'Group name'} value={name} />
  if (failure) return <>{savedName}<div role={failure === 'CANCELLED' ? 'status' : 'alert'} className="hub-topbar">
    {scanMessage(failure, zh)}{reload}</div></>
  if (!view) return <>{savedName}<div className="hub-topbar">
    <p role="status">{progress ? (zh ? '已扫描 ' + progress.scanned + ' 项' : progress.scanned + ' entries scanned')
      : (zh ? '正在核实项目文件…' : 'Checking project files…')}
      {progress?.state === 'completed' && (zh ? '，正在读取版本…' : '. Loading versions…')}</p>
    <div className="hub-topbar-actions">
      <button type="button" className="hub-btn" onClick={() => abandon('CANCELLED')}>{zh ? '取消扫描' : 'Cancel scan'}</button>
      {reload}
    </div>
  </div></>
  const unavailable = new Map(view.unavailable.map(f => [f.folderId, f.code]))
  for (const folder of project.folders) {
    if (folder.status !== 'available' && !unavailable.has(folder.id)) unavailable.set(folder.id, 'UNVERIFIED')
  }
  const counts = new Map<string, number>()
  for (const code of unavailable.values()) {
    const text = unavailableMessage(code, zh)
    counts.set(text, (counts.get(text) ?? 0) + 1)
  }
  return <>
    {[...counts].map(([text, count]) => <p key={text} className="versions-warning">{text} ({count})</p>)}
    {!draft && <div className="hub-topbar">
      <span className="hub-subtitle">{zh ? choices.length + ' 个未组版文件' : choices.length + ' ungrouped files'}</span>
      <div className="hub-topbar-actions">{reload}
        {!readOnly && <button type="button" className="hub-btn hub-btn--primary" disabled={busy || choices.length < 2}
          onClick={() => setDraft({})}><Plus size={14} />{zh ? '手动组版' : 'Group manually'}</button>}
      </div>
    </div>}
    {draft ? <VersionPicker {...controls} choices={choices} draft={draft} name={name ?? ''} setName={setName}
      cancel={() => { setName(); setDraft(undefined) }} /> : <>
      <Suggestions {...controls} suggestions={suggestions} start={suggestion => setDraft({ suggestion })} />
      <section className="version-list">
        <h2>{zh ? '已组版' : 'Version groups'} <span className="hub-badge">{view.groups.length}</span></h2>
        {!view.groups.length && <p>{!project.folders.length ? (zh ? '请先在项目中关联目录。' : 'Link a project folder first.')
          : choices.length < 2 ? (zh ? '至少需要两个可用文件才能组版。' : 'At least two available files are required.')
          : (zh ? '暂无版本组' : 'No version groups yet')}</p>}
        {selection?.deliveredFinalId && !view.groups.some(group=>group.id===selection.id &&
          group.members.includes(selection.deliveredFinalId!) && files.has(selection.deliveredFinalId!) && !group.conflict) &&
          <p role="status" className="versions-warning">{zh?'暂时无法核实交付时定稿。':'The delivered final is no longer verifiable.'}</p>}
        {selection?.historicalVersionId && !view.groups.some(group => group.id === selection.id &&
          group.members.includes(selection.historicalVersionId!) && files.has(selection.historicalVersionId!) && !group.conflict) &&
          <p role="status" className="versions-warning">{zh ? '事件中的版本暂不可核实。' : 'The version in this event is unavailable.'}</p>}
        {view.groups.map((group, i) => <VersionTimeline key={group.id} {...controls} group={group} index={i}
          historicalVersionId={selection?.id === group.id && !group.conflict ? selection.historicalVersionId : undefined}
          deliveredFinalId={selection?.id===group.id && !group.conflict ? selection.deliveredFinalId : undefined}
          open={expanded === group.id} toggle={() => expand(expanded === group.id ? undefined : group.id)}
          process={expanded === group.id ? reportEntry(group) : undefined}
          startContinuation={continuation && !readOnly ? members => startContinuation({
            epoch, revision, projectId: project.id, groupId: group.id, members, finalId: group.finalAvailable ? group.finalId : null,
            rootIds: project.folders.filter(f => !unavailable.has(f.id) && !styles?.[f.id + '::']?.hidden).map(f => f.id),
          }) : undefined}
          add={choices.length ? () => setDraft({ group }) : undefined} />)}
      </section>
    </>}
  </>
}

function unavailableMessage(code: string, zh: boolean) {
  switch (code) {
    case 'VOLUME_OFFLINE':
      return zh ? '目录离线，请连接存储设备后刷新。' : 'Folder offline. Reconnect the drive and refresh.'
    case 'ACCESS_DENIED':
    case 'ROOTS_REVOKED':
      return zh ? '目录授权失效，请返回项目重新授权。' : 'Access revoked. Grant access again in the project.'
    case 'IDENTITY_CHANGED':
    case 'UNBOUND':
    case 'AMBIGUOUS':
    case 'NOT_FOUND':
      return zh ? '目录身份暂不可核实，请返回项目核对关联。' : 'Folder identity unverified. Check the project link.'
    case 'READ_FAILED':
      return zh ? '读取目录失败，请刷新重试。' : 'Folder read failed. Refresh to retry.'
    default:
      return zh ? '目录暂不可核实，请检查后刷新。' : 'Folder unverified. Check access and refresh.'
  }
}

function scanMessage(code: string, zh: boolean) {
  switch (code) {
    case 'CATALOG_LIMIT':
      return zh ? '目录内容超出扫描上限，请缩小关联范围后刷新。' : 'Catalog limit reached. Link fewer files and refresh.'
    case 'TASK_LIMIT':
      return zh ? '扫描任务已达上限，请关闭其他扫描后刷新。' : 'Scan limit reached. Close other scans and refresh.'
    case 'CANCELLED':
      return zh ? '扫描已取消。' : 'Scan cancelled.'
    default:
      return zh ? '无法核实版本，请检查目录授权后刷新。' : 'Unable to verify versions. Check access and refresh.'
  }
}
