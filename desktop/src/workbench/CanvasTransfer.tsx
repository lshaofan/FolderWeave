import { useLayoutEffect, useRef } from 'react'
import { BatchRename, BatchReview } from './BatchRename'
import { ResumeVersion } from './versions/ResumeVersion'
import { FileHistoryRows, OriginalEditor, OriginalImpact } from './CanvasOriginals'
import type { TransferAction, TransferRoute } from '../bridge/hubTransfer'
import { type Transfer } from './useCanvasTransfer'
import { CreateForm, createLabel } from './CanvasCreate'
import './canvasTransfer.css'

const actionNames = { batchRename:['批量改名','Batch rename'], rename: ['改名','Rename'], trash:['移入回收站','Move to trash'], create: ['新建', 'Create'], copy: ['复制', 'Copy'], move: ['移动', 'Move'], undo: ['撤销', 'Undo'],
  redo: ['重做', 'Redo'], resume: ['继续', 'Resume'] }
const messages: Record<string, string[]> = {
  INVALID_REGEX: ['正则表达式无效，请检查查找文本。','Invalid regular expression. Check the pattern.'],
  RULE_LIMIT: ['规则过长、过于复杂或替换结果超出限制。请缩短规则或减少匹配。','The rule or its result exceeds the limit. Shorten it or reduce the matches.'],
  ORDER_LIMIT: ['目录不完整或超过 2000 项，无法核实分支顺序。','Could not verify branch order. Use complete folders with up to 2,000 entries.'],
  APFS_ACK_REQUIRED: ['请重新预演并确认 APFS 并发风险。','Preview again and acknowledge the APFS risk.'],
  SNAPSHOT_INIT_REQUIRED: ['创建保护快照需要先确认本机私有建档。','Confirm local private storage for the snapshot.'],
  SNAPSHOT_REQUIRED: ['无法核实保护快照，已停止改名。请检查原目录和本机私有建档。', 'Cannot verify the protective snapshot. Rename stopped. Check the folder and private local project.'],
  SNAPSHOT_FAILED: ['未能创建保护快照，改名已停止。','Snapshot failed. Rename stopped.'],
  TARGET_CHANGED: ['原件已变化，请重新核实。','The original changed. Verify again.'],
  INVALID_INPUT: ['名称无效或目标不受支持，请检查名称与格式。', 'Invalid name or destination. Check the name and format.'],
  INVALID_NAME: ['此名称不可用，请更改名称。', 'Choose a different name.'],
  DUPLICATE: ['批内同名', 'Duplicate name in batch'],
  RESTORE_PARENT_UNAVAILABLE: ['恢复目录已移动或不可用。请选择授权根目录或同根其他目录。', 'The restore folder moved or is unavailable. Choose the linked root or another folder under it.'],
  VERSION_NAME_CONFLICT: ['该名称已有历史记录，无法沿用。', 'This name has a previous record and cannot be reused.'],
  CATALOG_LIMIT: ['目录内容超出扫描上限，请缩小关联范围后重试。', 'Catalog limit reached. Link a smaller folder and try again.'],
  TARGET_EXISTS: ['目标同名占用', 'Destination occupied'],
  NO_SPACE: ['磁盘空间不足', 'Insufficient disk space'],
  SOURCE_CHANGED: ['原件或恢复位置已变化', 'Source or restore location changed'],
  TRANSFER_PENDING: ['文件操作未完成，请刷新记录后核对并继续原批次。', 'Operation interrupted. Refresh history and review the pending batch.'],
  ACCESS_DENIED: ['无权访问，或目录受保护。请检查授权及 Git 目录限制。', 'Access denied. Check folder permissions and Git restrictions.'],
  UNBOUND: ['目录授权已失效。请在同一项目重新授权原目录，再从文件操作记录核对未完成批次。', 'Relink the original folder in the same project, then review pending file history.'],
  AMBIGUOUS: ['无法唯一核实目录或文件，请检查项目授权。', 'Cannot identify a unique folder or file. Check project access.'],
  READ_ONLY: ['仅完整管理模式可操作原件。', 'Full management is required.'],
  VOLUME_OFFLINE: ['卷已离线，请重新连接。', 'Volume offline. Reconnect it.'],
  INVALID_PREVIEW: ['无法核对预演内容，已停止操作。', 'Could not verify the file preview. Operation stopped.'],
  UNSUPPORTED_PLATFORM: ['此平台暂不支持操作原件。', 'File operations are unavailable on this platform.'],
}
const changed = new Set(['STALE_REVISION', 'RESCAN_REQUIRED', 'STALE_SESSION', 'OPERATION_CONFLICT', 'IDENTITY_CHANGED', 'SOURCE_CHANGED', 'NOT_FOUND'])

export function CanvasTransfer({ flow }: { flow: Transfer }) {
  const { zh, state, page, plan, reading, applying, error, request, pointer } = flow
  const cancel = useRef<HTMLButtonElement>(null)
  const index = zh ? 0 : 1
  const name = (action: TransferAction) => actionNames[action][index]
  const path = (route: TransferRoute) => flow.roots.path(route) ?? (zh ? '目录不可用' : 'Folder unavailable')
  const display = (route: TransferRoute) => <bdi title={'#' + route.folderId}>{path(route)}</bdi>
  useLayoutEffect(() => {
    if (!page) return
    const old = document.activeElement
    const input = page.type === 'create' ? cancel.current?.closest('section')?.querySelector<HTMLInputElement>('.hub-create-form input') : null
    ;(input ?? cancel.current)?.focus({ preventScroll: true })
    return () => {
      if (old instanceof HTMLElement && old.isConnected) old.focus({ preventScroll: true })
    }
  }, [!!page])
  if (!page) return pointer ? <span role="status" className="hub-file-drag"
    style={{ left: pointer.x, top: pointer.y }}>{pointer.label}</span> : null
  const problem = changed.has(error)
    ? (zh ? '文件或工作台已变化。请刷新后重新选择并重新预演。' : 'Files or workspace changed. Refresh, select again and preview again.')
    : messages[error]?.[index] ?? (zh ? '未能核实结果。请先刷新文件操作记录，核对后再操作。' : 'Result not verified. Refresh file history before trying again.')
  const undoCopy = plan?.reverse && plan.operation === 'copy'
  const restoring = plan?.operation === 'trash' && plan.reverse
  const singleFile = page.type === 'resumeVersion' || plan?.continuation || !!flow.original || (plan?.operation === 'rename' && !plan.batchRename) || plan?.operation === 'trash'
  const action = plan?.continuation ? (zh ? '完成续写' : 'Finish new version') : restoring
    ? (plan.action === 'resume' ? (zh?'继续恢复':'Resume restore') : (zh?'恢复':'Restore')) : plan && [
    ...(plan.action === 'resume' ? ['resume'] as const : []),
    ...(plan.reverse ? ['undo'] as const : plan.action === 'redo' ? ['redo'] as const : []),
    plan.batchRename ? 'batchRename' as const : plan.operation,
  ].map(key => name(key)).join(zh ? '' : ' ')
  const conflicts = plan?.items.filter(i => i.conflict).length
  const waiting = applying || reading
  const title = page.type === 'batchRename' || page.type === 'batchLoading' ? (zh ? '批量编号与改名' : 'Batch numbering and rename')
    : page.type === 'resumeVersion' ? (zh ? '继续创建新版本' : 'Resume new version') : flow.original ? (flow.original.action === 'restore' ? (zh?'恢复文件':'Restore file') : name(flow.original.action))
    : page.type === 'create' ? (zh ? '新建文件或文件夹' : 'Create a file or folder') : page.type === 'history' ? (zh ? '文件操作记录' : 'File history') : (zh ? '操作原件' : 'File operations')
  return <section className="hub-transfer" aria-label={title}>
    <header>
      <strong>{title}</strong>
      <button ref={cancel} type="button" className="hub-btn" disabled={applying} onClick={flow.close}>
        {zh ? '取消文件操作' : 'Cancel file operation'}</button>
    </header>
    <div className="hub-transfer-body">
      <CreateForm flow={flow} />
      {flow.renameForm && !plan && <BatchRename flow={flow} form={flow.renameForm} />}
      {page.type === 'resumeVersion' && <ResumeVersion flow={flow} draft={page} />}
      {flow.original && <OriginalEditor flow={flow} />}
      {request && <>
        <strong>{zh ? '选择复制或移动' : 'Choose copy or move'} · {request.sources.length}</strong>
        <div className="hub-transfer-actions">
          {(['copy', 'move'] as const).map(op => <button key={op} type="button"
            className={'hub-btn' + ((plan?.action ?? request.hint) === op ? ' hub-btn--primary' : '')}
            disabled={waiting || !request.destination} onClick={() => void flow.preview(op)}>
            {zh ? '预演' + name(op) : 'Preview ' + name(op)?.toLowerCase()}</button>)}
        </div>
        {request.destination ? <div>{zh ? '目标目录' : 'Destination'} · {display(request.destination)}</div> :
          <label>{zh ? '目标目录' : 'Destination'}
            <select className="hub-select" value="" onChange={e => {
              const [projectId, folderId] = JSON.parse(e.target.value)
              flow.start({ ...request, destination: { projectId, folderId, relPath: [] } })
            }}>
              <option value="" disabled>{zh ? '请选择授权目录' : 'Select a linked folder'}</option>
              {state.projects.flatMap(p => p.folders.filter(f => f.status === 'available').map(f =>
                <option key={f.id} title={'#' + f.id} value={JSON.stringify([p.id, f.id])}>{path({ projectId: p.id, folderId: f.id, relPath: [] })}</option>))}
            </select>
          </label>}
        {!plan && <ol>{request.sources.map((r, i) => <li key={i}>{display(r)}</li>)}</ol>}
      </>}
      {page.type === 'history' && !plan && <FileHistoryRows flow={flow} name={name} />}
      {!!flow.destinations.length && <div className="hub-transfer-actions">
        {flow.destinations.map(r => <button key={r.folderId} type="button" className="hub-btn hub-btn--sm"
          title={'#' + r.folderId}
          aria-label={(zh ? '定位目录 #' : 'Reveal folder #') + flow.roots.shortId(r.folderId)}
          disabled={waiting} onClick={() => void flow.locate(r)}>
          {flow.located.includes(r.folderId) && '✓ '}{zh ? '定位目录 #' : 'Reveal folder #'}{flow.roots.shortId(r.folderId)}
        </button>)}
      </div>}
      {plan && flow.needsCheck && <p role="status">{zh ? '目录显示路径相同，请逐个定位核对后再确认。'
        : 'Some folder paths look identical. Reveal and check each matching folder before confirming.'}</p>}
      {error && <p role="alert">{problem}</p>}
      {(page.type === 'error' || (page.type === 'resumeVersion' && !page.batch) || (flow.original && !flow.original.route) || (page.type === 'create' && !page.destination)) && <div className="hub-transfer-actions">
        <button type="button" className="hub-btn" onClick={() => { flow.close(); window.dispatchEvent(new Event('folderweave-hub-roots-changed')) }}>
          {zh ? '刷新工作台' : 'Refresh workspace'}</button>
        <button type="button" className="hub-btn" onClick={() => void flow.history()}>{zh ? '文件操作记录' : 'File history'}</button>
      </div>}
      {waiting && <p role="status">{applying ? (zh ? '正在执行，请勿关闭工作台' : 'Working. Keep this window open.')
        : (zh ? '正在核实授权和文件…' : 'Verifying folders and files…')}</p>}
      {plan && <>
        <strong>{plan.batchRename ? action : plan.continuation ? (zh ? '完成续写' : 'Finish new version') : restoring ? (plan.action === 'resume' ? (zh ? '继续恢复文件' : 'Resume file restore') : (zh ? '恢复文件' : 'Restore file'))
          : <>{name(plan.action)}{plan.action === 'resume' && plan.reverse && ' · ' + name('undo')}
            {plan.action !== plan.operation && ' · ' + name(plan.operation)}</>} · {plan.items.length}
          {' · '}{zh ? '冲突' : 'Conflicts'} {conflicts}</strong>
        {plan.batchRename ? <BatchReview key={plan.previewId} flow={flow} /> : <ol>{plan.items.map((item, i) => <li key={i}>
          {plan.operation === 'trash' && plan.trash ? <>
            <div>{zh ? '原位置' : 'Original location'} · {display(plan.trash.original)}</div>
            {plan.reverse && <div>{zh ? '恢复位置' : 'Restore to'} · {display(item.destination)}</div>}
          </> : item.source ? <>
            <div>{zh ? '来源' : 'Source'} · {display(plan.reverse ? item.destination : item.source)}</div>
            <div>{undoCopy ? (zh ? '收回副本，保留原件' : 'Withdraw copy, keep original') : (zh ? '去向' : 'Destination')}
              {' · '}{display(plan.reverse ? item.source : item.destination)}</div>
          </> : <div>
            {plan.reverse ? (zh ? '收回到恢复位置' : 'Withdraw to recovery') : (zh ? '新建到' : 'Create in')}
            {' · '}{createLabel(item.createKind!, zh)} · {display(item.destination)}
          </div>}
          <small>{item.size.toLocaleString()} B · {item.crossVolume ? (zh ? '跨卷' : 'Across volumes') : (zh ? '同卷' : 'Same volume')}
            {item.completed && (plan.continuation ? (zh ? ' · 副本已写入，待登记' : ' · Copy written, registration pending') : (zh ? ' · 已完成' : ' · Done'))}</small>
          {item.conflict && <strong role="alert"> · {messages[item.conflict]?.[index] ?? (zh ? '冲突' : 'Conflict')}</strong>}
        </li>)}</ol>}
        {plan.items.some(i => i.crossVolume) && plan.operation === 'move' && !plan.reverse &&
          <p>{zh ? '先复制并校验内容，成功后才移除来源。' : 'The source is removed only after the copy is verified.'}</p>}
        <OriginalImpact plan={plan} zh={zh} />
        {plan.operation === 'create' ? <p>{zh
          ? '确认后无法中途取消。可从文件操作记录撤销、重做或继续。撤销会将新建项收回到原卷的恢复位置，已改动、目录非空或同名占用时将停止。'
          : 'After confirmation, use file history to undo, redo or resume. Undo keeps the item in recovery on the same volume. Changes, nonempty folders or name conflicts stop recovery.'}</p> :
        plan.continuation ? <p>{zh
          ? '继续原批次，核实副本后登记新成员。原定稿不变，完成后不支持撤销。'
          : 'Resume this batch and register the verified copy. The final stays unchanged. This cannot be undone.'}</p> :
        singleFile || plan.batchRename ? <p>{zh
          ? '以上仅统计已核实的工作台记录。外部路径引用可能失效。确认后无法中途取消，可从文件操作记录撤销、重做或继续。'
          : 'Only verified workspace records are counted. External links may break. Once confirmed, use file history to undo, redo or resume.'}</p> :
        <p>{zh ? '引用影响无法完全确认，路径变化可能使引用失联。确认后无法中途取消。可从文件操作记录撤销、重做或继续中断批次，恢复位置被占用时停止。'
          : 'A path change may break links. Once confirmed, this operation cannot be cancelled. Undo, redo or resume from file history. Recovery stops if the restore path is occupied.'}</p>}
      </>}
      {(flow.creation || plan?.operation === 'create') ? <small>{zh
        ? '仅限 Apple 芯片 Mac 可靠本地卷。禁止向 Git 目录写入，不覆盖同名项。'
        : 'Reliable local volumes on Apple silicon Macs only. No Git folders or overwrites.'}</small> :
      singleFile ? <small>{zh ? '仅限 Apple 芯片 Mac 可靠本地卷，单个普通文件至多 64 MiB。禁用 Git 目录，不覆盖同名文件。'
        : 'Reliable local volumes on Apple silicon Macs only. One regular file up to 64 MiB. No Git folders or overwrites.'}</small> :
      <small>{zh ? '仅限 Apple 芯片 Mac 可靠本地卷，每批 1–100 个普通文件，每件至多 64 MiB。禁用 Git 目录，不覆盖同名文件。'
        : 'Reliable local volumes on Apple silicon Macs only. 1–100 regular files, up to 64 MiB each. No Git folders or overwrites.'}</small>}
      {plan && <div className="hub-transfer-confirm">
        {plan.rebindings.length > 0 && <>
          <div>{zh ? '已核实重新授权的原目录' : 'Verified the reauthorized original folders'}</div>
          {plan.rebindings.map(r => <bdi key={r.previousFolderId} title={'#' + r.folderId}>{path({ ...r, relPath: [] })}</bdi>)}
          <label><input type="checkbox" checked={flow.rebound} disabled={!plan.canApply || waiting}
            onChange={e => flow.setRebound(e.target.checked)} />
            {zh ? '同意使用重新授权的目录恢复该批次及关联收件。'
              : 'Use the reauthorized folders to recover this batch and its inbox items.'}</label>
        </>}
        {plan.initializePrivateProject && <label><input type="checkbox" checked={flow.initialize} disabled={!plan.canApply || waiting}
          onChange={e=>flow.setInitialize(e.target.checked)}/>
          {zh ? '同意首次在本机私有存储中为此目录建档，用于保存保护快照。' : 'Create a private local project for this folder to store the protective snapshot.'}</label>}
        {flow.requireAck && <label><input type="checkbox" checked={flow.ack} disabled={!plan.canApply || waiting}
          onChange={e => flow.setAck(e.target.checked)} />
          {zh ? '我已了解 APFS 无法完全阻止并发替换，确认其他程序未在修改这些文件。'
            : 'I understand APFS cannot prevent every concurrent replacement. No other app is modifying these files.'}</label>}
        <div className="hub-transfer-actions">
          {(page.type === 'history' || page.type === 'resumeVersion' || flow.original?.action === 'restore') && <button type="button" className="hub-btn" disabled={waiting}
            onClick={() => void flow.history()}>{zh ? '返回记录' : 'Back to history'}</button>}
          <button className="hub-btn hub-btn--primary" type="button" disabled={flow.needsCheck || !plan.canApply || !flow.consentReady || (plan.rebindings.length > 0 && !flow.rebound) || waiting}
            onClick={() => void flow.confirm()}>{zh ? '确认' + action + ' ' + plan.items.length + ' 项'
              : 'Confirm ' + action?.toLowerCase() + ' · ' + plan.items.length + (plan.items.length === 1 ? ' item' : ' items')}</button>
        </div>
      </div>}
    </div>
  </section>
}
