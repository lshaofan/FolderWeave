import { useState } from 'react'
import type { HandoffEntry, HandoffWrite } from '../../bridge/hubHandoff'
import type { HubState } from '../../bridge/hub'
import { handoffItemKind, handoffKind, packageName, type Translate } from './HandoffParts'

export type HandoffReconciliation = { kind: 'pending' | 'rolledBack'; packageId: string }
type Props = { entries: HandoffEntry[]; state: HubState; readOnly: boolean; locked: boolean; t: Translate
  receipt: (id: string) => void; save: (action: HandoffWrite) => void; locateTask: (id: string) => void
  reconcile: (target: HandoffReconciliation) => void }

export function HandoffHistory({ entries, state, readOnly, locked, t, receipt, save, locateTask, reconcile }: Props) {
  const [abandon, setAbandon] = useState<string>()
  return <section className="handoff-panel" aria-label={t('交接记录', 'Handoff history')}>
    <h2>{t('交接记录', 'Handoff history')}</h2>
    {!entries.length && <p>{t('暂无交接记录。', 'No handoff records yet.')}</p>}
    <ul className="handoff-items">{entries.map(entry => <li key={entry.packageId}>
      <strong>{entry.pending ? t('待核发送', 'Send pending verification') : entry.rolledBack ? t('接收已回退', 'Reception rolled back')
        : entry.direction === 'sent' ? t('已另存', 'Saved') : t('已接收', 'Received')} · {handoffKind(entry.kind, t)} · {packageName(entry.packageId)}</strong>
      <time className="hub-subtitle">{new Date(entry.createdAt).toLocaleString()}</time>
      {entry.basePackageId && <p>{t('基线', 'Baseline')} · {packageName(entry.basePackageId)}</p>}
      {entry.receiptFor && <p>{t('对应交接包', 'Receipt for')} · {packageName(entry.receiptFor)}</p>}
      {entry.pending && <>
        <p>{t('若已另存原包，可重选文件核对后补记发送记录。', 'If you saved the original package, select it to verify and restore the send record.')}</p>
        <div className="handoff-actions">
          <button type="button" className="hub-btn" disabled={locked} onClick={() => reconcile({ kind: 'pending', packageId: entry.packageId })}>
            {t('核对原交接包', 'Verify original package')}
          </button>
          {!readOnly && abandon !== entry.packageId && <button type="button" className="hub-btn" disabled={locked}
            onClick={() => setAbandon(entry.packageId)}>{t('放弃待核记录', 'Abandon pending record')}</button>}
        </div>
        {!readOnly && abandon === entry.packageId && <>
          <p>{t('放弃后，此记录无法用于补记。另存的文件会留在原位置。', 'Abandoning removes the record from recovery. Saved files stay where you saved them.')}</p>
          <div className="handoff-actions">
            <button type="button" className="hub-btn" disabled={locked} onClick={() => setAbandon(undefined)}>{t('取消放弃', 'Cancel abandonment')}</button>
            <button type="button" className="hub-btn" disabled={locked} onClick={() => {
              save({ kind: 'abandon', packageId: entry.packageId })
              setAbandon(undefined)
            }}>{t('确认放弃待核记录', 'Confirm abandonment')}</button>
          </div>
        </>}
      </>}
      {entry.rolledBack && <>
        <p>{t('这次接收已被恢复操作撤回。请重选原包，重新核对后接收。', 'A restore rolled back this reception. Select the original package and verify it before receiving it again.')}</p>
        <div className="handoff-actions"><button type="button" className="hub-btn" disabled={locked}
          onClick={() => reconcile({ kind: 'rolledBack', packageId: entry.packageId })}>{t('重选原包接收', 'Receive original package again')}</button></div>
      </>}
      {!readOnly && !entry.pending && !entry.rolledBack && entry.direction === 'received' && entry.kind !== 'receipt' && <div className="handoff-actions">
        <button type="button" className="hub-btn" disabled={locked} onClick={() => receipt(entry.packageId)}>
          {t('生成回执预览', 'Preview receipt')}
        </button>
      </div>}
      {!entry.pending && !entry.rolledBack && !!entry.items.length && <ul className="handoff-items">{entry.items.map(item => {
        const todoId = item.kind === 'task' && item.localId && state.todos.some(todo => todo.id === item.localId) ? item.localId : null
        return <li key={item.key}>
          <span>{item.title || t('本地条目已失效', 'Local item unavailable')} · {handoffItemKind(item.kind, t)}</span>
          {todoId && <div className="handoff-actions"><button type="button" className="hub-btn hub-btn--sm" disabled={locked}
            onClick={() => locateTask(todoId)}>{t('定位任务', 'Locate task')}</button></div>}
          {!!item.attachments.length && <ul className="handoff-items">{item.attachments.map(file => <li key={file.id}>
            <span>{file.name} · {file.size.toLocaleString()} B</span>
            {!readOnly && todoId && entry.direction === 'received' && <div className="handoff-actions">
              <button type="button" className="hub-btn hub-btn--sm" disabled={locked}
                onClick={() => save({ kind: 'attachment', packageId: entry.packageId, todoId, attachmentId: file.id })}>
                {t('另存附件 ', 'Save attachment ')}{file.name}
              </button>
            </div>}
          </li>)}</ul>}
        </li>
      })}</ul>}
    </li>)}</ul>
  </section>
}
