import { useLayoutEffect, useRef, useState } from 'react'
import { shortcutLabel } from '../canvas/preferences'
import type { TransferAction, TransferHistory, TransferPreview } from '../bridge/hubTransfer'
import { historyAction, type Transfer } from './useCanvasTransfer'
import { validOriginal } from './originalTransfer'
import type { HubFileDisplayPrefs } from '../bridge/hub'

type Props = { flow: Transfer }

export function OriginalEditor({ flow }: Props) {
  const { zh, original, reading, applying, editOriginal } = flow
  const input = useRef<HTMLInputElement>(null)
  const ready = !!original?.catalogRevision
  useLayoutEffect(() => {
    if (ready && input.current && document.activeElement?.closest('.hub-transfer > header')) {
      input.current.focus({preventScroll:true})
      input.current.select()
    }
  }, [ready])
  if (!original) return null
  const {action,route,name,days,location,path} = original
  const restore = action === 'restore'
  const invalid = !validOriginal(original)
  const busy = reading || applying
  const locked = busy || !route || (!restore && !ready)
  const resume = restore && original.batch?.status === 'pending'
  const source = resume ? original.resumeTarget?.relPath.at(-1) : route?.relPath.at(-1)
  return <>
    {route && <div>{zh ? '原位置' : 'Original location'} · <bdi title={'#'+route.folderId}>{flow.roots.path(route)}</bdi></div>}
    <form className="hub-create-form hub-original-form" onSubmit={e => {
      e.preventDefault()
      if (!locked && !invalid) void flow.inspectOriginal()
    }} onKeyDown={e => {
      if (e.key === 'Enter' && (e.nativeEvent.isComposing || e.keyCode === 229)) e.preventDefault()
    }}>
      {action === 'trash' ? <label>{zh ? '保留天数' : 'Retention days'}
        <input ref={input} className="hub-input" type="number" min="1" max="3650" step="1" disabled={locked}
          value={days} onChange={e => editOriginal({days:e.target.value})} />
      </label> : <label>{restore ? (zh ? '恢复文件名' : 'Restore as') : (zh ? '新文件名' : 'New file name')}
        <input ref={input} className="hub-input" placeholder={source} readOnly={!route} disabled={!!route && locked}
          autoComplete="off" value={name} onChange={e => editOriginal({name:e.target.value})}/>
      </label>}
      {restore && <>
        <label>{zh ? '恢复到' : 'Restore to'}
          <select className="hub-select" disabled={locked} value={location}
            onChange={e => editOriginal({location:e.target.value as typeof location,path:''})}>
            <option value="default" disabled={original.parentUnavailable}>{original.parentUnavailable
              ? (zh ? '请重新选择目录' : 'Choose a different folder')
              : resume ? (zh ? '上次选择的目录' : 'Last requested folder') : (zh ? '原目录' : 'Original folder')}</option>
            <option value="root">{zh ? '授权根目录' : 'Linked root'}</option>
            <option value="other">{zh ? '同根其他目录' : 'Subfolder in this root'}</option>
          </select>
        </label>
        {location === 'other' && <label>{zh ? '相对目录' : 'Relative folder'}
          <input className="hub-input" readOnly={!route} disabled={busy} autoComplete="off"
            placeholder={zh ? '归档/合同' : 'Archive/Contracts'} value={path} onChange={e=>editOriginal({path:e.target.value})}/>
        </label>}
      </>}
      <button type="submit" className="hub-btn" disabled={locked || invalid}>{action === 'rename'
        ? (zh ? '预演改名' : 'Preview rename') : restore ? (zh ? '重新预演恢复' : 'Preview restore again')
          : (zh ? '预演回收' : 'Preview trash')}</button>
    </form>
    {route && action === 'trash' && <small>{zh ? '1–3650 天，到期仅提醒，不自动删除。' : '1–3650 days. Reminder only, no automatic deletion.'}</small>}
    {route && action === 'rename' && <small>{zh ? '请输入完整名称，包括扩展名。' : 'Enter the full name including its extension.'}</small>}
    {route && restore && <small>{resume
      ? (zh ? '文件名留空沿用上次请求的名称。请在预演中核对完整恢复位置。' : 'Leave the name blank to keep the last requested name. Check the full restore location in the preview.')
      : zh ? '留空沿用原名。同名时可改名另存，或选择同一授权目录内已有的文件夹。'
      : 'Leave the name blank to keep it. To avoid conflicts, choose a different name or an existing folder in the same root.'}</small>}
    {route && invalid && !(original.parentUnavailable && location === 'default') && (name || path || action === 'trash') && <p role="alert">{action === 'trash'
      ? (zh ? '请输入 1–3650 的整数。' : 'Enter a whole number between 1 and 3650.')
      : (zh ? '请检查文件名和相对目录，避免保留名、非法字符、原名或超过 255 字节的名称。' : 'Check the name and folder. Avoid reserved or unchanged names, invalid characters and names over 255 bytes.')}</p>}
    {!route && !flow.error && <p role="alert">{zh ? '目录或工作台已变化。可复制输入，重新选择后再预演。' : 'Folder or workspace changed. Copy your input and select again.'}</p>}
  </>
}

export function OriginalImpact({ plan, zh }: { plan:TransferPreview;zh:boolean }) {
  const i = plan.impact
  if (!i) return null
  return <>
    <p>{zh ? `影响 · 引用 ${i.references} · 关系 ${i.links} · 待办 ${i.todos} · 版本组 ${i.versionGroups}`
      : `Impact · References ${i.references} · Links ${i.links} · Tasks ${i.todos} · Version groups ${i.versionGroups}`}</p>
    {plan.requiresSnapshot && plan.batchRename && <p>{zh
      ? '执行前将创建保护快照。逐件生成期间如有中断，原件不移动，已生成的快照保留。'
      : 'A protective snapshot is made for each file first. If interrupted during this step, originals stay in place and completed snapshots are kept.'}</p>}
    {plan.requiresSnapshot && !plan.batchRename && <p>{zh ? '执行前将创建保护快照。快照失败时停止改名。'
      : 'A protective snapshot is required before renaming. If it fails, the file stays unchanged.'}</p>}
    {plan.trash && !plan.reverse && <p>{zh ? `同卷托管回收站 · 保留 ${plan.trash.retentionDays} 天。回收期间关联记录暂不可用，恢复不会覆盖其他文件。`
      : `Managed trash on the same volume · ${plan.trash.retentionDays} days. Links are unavailable until restored. No files are overwritten.`}</p>}
  </>
}

export function FileHistoryRows({ flow, name }: Props & { name:(action:TransferAction)=>string | undefined }) {
  const {zh,rows,reading,applying} = flow
  const [trashOnly,setTrashOnly] = useState(false)
  const list = trashOnly ? rows.filter(row => row.action === 'trash' && row.status === 'completed') : rows
  const busy = reading || applying
  const label = (row:TransferHistory) => row.action==='trash' && row.status==='completed'
    ? (zh?'预演恢复':'Preview restore') : (zh ? '预演' + name(historyAction(row)) : 'Preview ' + name(historyAction(row))?.toLowerCase())
  return <>
    <div className="hub-transfer-actions">
      <button type="button" className="hub-btn" aria-pressed={!trashOnly} onClick={()=>setTrashOnly(false)}>{zh?'全部操作':'All operations'}</button>
      <button type="button" className="hub-btn" aria-pressed={trashOnly} onClick={()=>setTrashOnly(true)}>{zh?'回收站':'Trash'}</button>
      <button type="button" className="hub-btn" disabled={busy} onClick={()=>void flow.history()}>{zh?'刷新记录':'Refresh history'}</button>
    </div>
    <small>{zh ? '工作空间内的真实文件操作。画布撤销优先，引用只撤销关系。' : 'Workspace files. Canvas undo takes priority and removes references only.'}
      {' · '}{shortcutLabel('Mod+Z')} / {shortcutLabel('Mod+Shift+Z')}</small>
    {!busy && !list.length && <p>{trashOnly ? (zh?'回收站为空':'Trash is empty') : (zh?'尚无文件操作':'No file operations yet')}</p>}
    {list.map(row=>{
      const trash = row.trash && flow.routeAllowed(row.trash.original) ? row.trash : undefined
      const destination = row.continuationDestination
      const blocked = (row.action==='trash' && !trash && (row.status !== 'pending' || row.reverse)) ||
        (!!destination && !flow.routeAllowed(destination))
      const time = trash?.trashedAtMs ?? row.createdAt
      const due = !!trash && Date.now() >= time + trash.retentionDays * 86400000
      return <div key={row.batchId} className="hub-file-history-row">
        {destination && !blocked && <bdi title={'#'+destination.folderId}>{flow.roots.path(destination)}</bdi>}
        {trash && <bdi title={'#'+trash.original.folderId}>{flow.roots.path(trash.original)}</bdi>}
        {blocked && <small>{zh?'原位置不可核实，请检查授权和过滤规则。':'Cannot verify the original location. Check access and filters.'}</small>}
        <div className="hub-transfer-actions">
          <span>{new Date(time).toLocaleString(zh ? 'zh-CN' : 'en')} · {row.continuation ? (zh ? '续写新版本' : 'New version') : name(row.batchRename ? 'batchRename' : row.action)} × {row.count}</span>
          <span>{row.status === 'pending' ? (row.reverse ? (zh ? '撤销未完成' : 'Undo interrupted') : (zh ? '待继续' : 'Pending'))
            : row.status === 'undone' ? (zh ? '已撤销' : 'Undone') : (zh ? '已完成' : 'Completed')}</span>
          {trash && <span>{trash.size.toLocaleString()} B · {trash.retentionDays}{zh?' 天':' days'}
            {due && row.status==='completed' && (zh?' · 已到提醒期，不自动删除':' · Reminder due. No automatic deletion.')}</span>}
          {row.continuation && row.status === 'completed'
            ? <small>{zh ? '已登记到版本组，不支持撤销' : 'Registered in Versions. Undo unavailable.'}</small>
            : <button type="button" className="hub-btn" disabled={busy || blocked} onClick={()=>void flow.review(row)}>{label(row)}</button>}
        </div>
      </div>
    })}
  </>
}

export function VisibleFilters({prefs,zh,restore}:{prefs:HubFileDisplayPrefs;zh:boolean;restore:()=>void}) {
  const on = (value:boolean) => value ? (zh?'已启用':'On') : (zh?'已停用':'Off')
  return <div className="hub-visible-filters">
    <details><summary>{zh?'正在临时显示隐藏文件 · 查看过滤规则':'Showing hidden files temporarily · View filters'}</summary>
      <div>{zh?'CAD 备份':'CAD backups'} · .bak .sv$ .ac$ .err .dmp plot.log · {on(prefs.hideCadBackup)}</div>
      <div>Office {zh?'临时文件':'temporary files'} · ~$ .tmp .wbk .asd .xlk .~ · {on(prefs.hideOfficeTemp)}</div>
      <div>{zh?'CAD 插件':'CAD plug-ins'} · .fas .vlx .lsp .mnl .arx .dvb .cuix · {on(prefs.hideCadPlugins)}</div>
      <div>{zh?'日志与缓存':'Logs and cache'} · .log temp tmp cache 缓存 临时文件 · {on(prefs.hideLogsCache)}</div>
      {!!prefs.customRules.length && <div>{zh?'自定义规则':'Custom filters'} · {prefs.customRules.join(' · ')}</div>}
    </details>
    <button type="button" className="hub-btn hub-btn--sm" onClick={restore}>{zh?'恢复过滤':'Restore filters'}</button>
  </div>
}
