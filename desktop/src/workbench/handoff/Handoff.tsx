import { useId, useLayoutEffect, useRef, useState } from 'react'
import { ArrowLeft, Save } from 'lucide-react'
import { errorCode } from '../../bridge/errors'
import type { HubState, HubWriteGuard } from '../../bridge/hub'
import { previewHandoff, previewHandoffImport, previewHandoffReceipt, readHandoffHistory, runHandoffRequest, writeHandoff,
  type HandoffEntry, type HandoffPreview, type HandoffWrite } from '../../bridge/hubHandoff'
import { HandoffSend } from './HandoffSend'
import { HandoffReceive } from './HandoffReceive'
import { HandoffHistory, type HandoffReconciliation } from './HandoffHistory'
import { HandoffContents, handoffError, type Translate } from './HandoffParts'
import './handoff.css'

type Tab = 'send' | 'receive' | 'history'
type Props = { session: string; state: HubState; zh: boolean; busy: boolean; readOnly: boolean; blocked: boolean; verificationKey: string
  back: () => void; expired: () => void; stale: () => void; refresh: () => Promise<boolean>; locateTask: (id: string) => void
  retryVerification?: () => void }
type Attempt = { action: HandoffWrite; guard: HubWriteGuard }
const tabs: [Tab, string, string][] = [['send', '出包', 'Send'], ['receive', '接收', 'Receive'], ['history', '交接记录', 'History']]
const discardOn = new Set(['STALE_REVISION', 'STALE_SESSION', 'HANDOFF_BASE_MISMATCH', 'NOT_FOUND', 'OPERATION_CONFLICT'])
const knownFailure = new Set([...discardOn, 'CANCELLED', 'TARGET_EXISTS', 'ACCESS_DENIED', 'READ_ONLY', 'INVALID_INPUT',
  'HANDOFF_LIMIT', 'HANDOFF_RESTRICTED', 'HANDOFF_VERSION', 'HANDOFF_CHECKSUM', 'HANDOFF_CONFLICT', 'HANDOFF_STAGING_REMAINS',
  'NOT_FINAL', 'VERSION_CONFLICT', 'HANDOFF_OUTPUT_UNRECORDED'])

export function Handoff({ session, state, zh, busy, readOnly, blocked, verificationKey, back, expired, stale, refresh,
  locateTask, retryVerification }: Props) {
  const t: Translate = (cn, en) => zh ? cn : en
  const [tab, setTab] = useState<Tab>('send')
  const [reconciliation, setReconciliation] = useState<HandoffReconciliation>()
  const [reviewed, setReviewed] = useState<{ tab: Tab; data: HandoffPreview }>()
  const [keepBoth, setKeepBoth] = useState(false)
  const [entries, setEntries] = useState<HandoffEntry[]>([])
  const [historyFailed, setHistoryFailed] = useState(false)
  const [historyReload, reloadHistory] = useState(0)
  const [phase, setPhase] = useState<'read' | 'preview' | 'write' | 'refresh'>()
  const [feedback, setFeedback] = useState<{ error?: string; file?: string; imported?: boolean; recovered?: true; abandoned?: true }>()
  const [retry, setRetry] = useState<Attempt>()
  const [needsRefresh, setNeedsRefresh] = useState(false)
  const [stagingIssue, setStagingIssue] = useState(false)
  const [sendDirty, setSendDirty] = useState(false)
  const [receiveDirty, setReceiveDirty] = useState(false)
  const attempt = useRef<Attempt | undefined>(undefined)
  const mounted = useRef(false)
  const generation = useRef(0)
  const pending = useRef(false)
  const title = useRef<HTMLHeadingElement>(null)
  const status = useRef<HTMLParagraphElement>(null)
  const titleId = useId()
  const scope = { spaceId: state.spaceId, expectedRevision: state.revision }
  const locked = blocked || busy || !!phase || !!retry || needsRefresh

  useLayoutEffect(() => {
    mounted.current = true
    title.current?.focus()
    return () => { mounted.current = false }
  }, [])
  useLayoutEffect(() => {
    setReviewed(undefined)
    setKeepBoth(false)
    return () => { generation.current++ }
  }, [verificationKey, blocked])
  useLayoutEffect(() => {
    if (blocked) return
    let active = true
    setEntries([])
    setHistoryFailed(false)
    void readHandoffHistory(session, { spaceId: state.spaceId, expectedRevision: state.revision }).then(result => {
      if (active) setEntries(result)
    }).catch(() => { if (active) setHistoryFailed(true) })
    return () => { active = false }
  }, [session, state.spaceId, state.revision, blocked, verificationKey, historyReload])
  useLayoutEffect(() => {
    if (!feedback) return
    status.current?.scrollIntoView?.({ block: 'nearest' })
    status.current?.focus({ preventScroll: true })
  }, [feedback])

  function changed() {
    setReviewed(undefined)
    setFeedback(undefined)
    setKeepBoth(false)
    attempt.current = undefined
  }

  function error(code: string) {
    if (discardOn.has(code)) changed()
    if (code === 'STALE_SESSION') expired()
    if (code === 'STALE_REVISION') stale()
    setFeedback({ error: code })
  }

  async function work(kind: 'read' | 'preview', task: (current: () => boolean) => Promise<void>) {
    if (locked || pending.current) return
    pending.current = true
    setPhase(kind)
    setFeedback(undefined)
    const tick = generation.current
    const current = () => mounted.current && tick === generation.current
    try {
      await runHandoffRequest(async () => { if (current()) await task(current) })
    } catch (cause) {
      if (current()) error(String(errorCode(cause) ?? 'UNKNOWN'))
    } finally {
      if (mounted.current) { pending.current = false; setPhase(undefined) }
    }
  }

  function preflight(place: Tab, request: () => Promise<HandoffPreview>, receive?: (result: HandoffPreview) => void) {
    if (locked || pending.current) return
    changed()
    void work('preview', async current => {
      const data = await request()
      if (!current()) return
      receive?.(data)
      setReviewed({ tab: place, data })
    })
  }

  async function reload() {
    if (pending.current) return
    pending.current = true
    setPhase('refresh')
    try {
      if (await refresh() && mounted.current) {
        setNeedsRefresh(false)
        setFeedback(undefined)
        reloadHistory(n => n + 1)
      }
    } finally {
      if (mounted.current) { pending.current = false; setPhase(undefined) }
    }
  }

  async function write(action: HandoffWrite, original?: Attempt) {
    if (blocked || busy || phase || readOnly || pending.current || needsRefresh || stagingIssue || (retry && !original)) return
    const previous = attempt.current
    const entry = original ?? (previous && previous.guard.expectedRevision === scope.expectedRevision &&
      JSON.stringify(previous.action) === JSON.stringify(action) ? previous : { action, guard: { ...scope, operationId: crypto.randomUUID() } })
    attempt.current = entry
    pending.current = true
    setPhase('write')
    setFeedback(undefined)
    const tick = generation.current
    try {
      const result = await runHandoffRequest(async () => {
        if (mounted.current && tick === generation.current) return writeHandoff(session, entry.action, entry.guard)
      })
      if (!mounted.current || !result) return
      changed()
      setRetry(undefined)
      const verified = await refresh()
      if (!mounted.current) return
      setNeedsRefresh(!verified)
      if (verified) reloadHistory(n => n + 1)
      const completion = !verified ? { error: 'REFRESH_NEEDED' } : {}
      if (result.kind === 'abandon') setFeedback({ ...completion, abandoned: true })
      else if (result.kind === 'save') setFeedback({ ...completion, file: result.fileName })
      else if (entry.action.kind === 'apply' && entry.action.recoverExport) {
        setReconciliation(undefined)
        setReceiveDirty(false)
        setTab('history')
        setFeedback({ ...completion, recovered: true })
      } else setFeedback({ ...completion, imported: result.alreadyImported })
    } catch (cause) {
      if (!mounted.current) return
      const code = String(errorCode(cause) ?? 'UNKNOWN')
      if (code === 'HANDOFF_STAGING_REMAINS') setStagingIssue(true)
      setRetry(knownFailure.has(code) ? undefined : entry)
      if (code === 'HANDOFF_OUTPUT_UNRECORDED') {
        changed()
        const verified = await refresh()
        if (!mounted.current) return
        setNeedsRefresh(!verified)
        if (verified) { reloadHistory(n => n + 1); setTab('history') }
      }
      error(code)
    } finally {
      if (mounted.current) { pending.current = false; setPhase(undefined) }
    }
  }

  const current = !blocked && reviewed?.tab === tab ? reviewed.data : undefined
  const conflicts = !!current?.items.some(item => item.change === 'conflict')
  const resultText = feedback?.abandoned ? t('已放弃待核记录。', 'Pending record abandoned.')
    : feedback?.recovered ? t('已补记发送记录。', 'Send record restored.')
      : feedback?.file ? t('已另存 ', 'Saved ') + feedback.file
    : feedback?.imported !== undefined ? (feedback.imported ? t('此包已接收。', 'This package has already been received.')
      : t('已接收交接包。', 'Package received.')) : ''
  return <section className="hub-page handoff" aria-labelledby={titleId} data-search-dirty={sendDirty || receiveDirty || !!phase || !!retry}>
    <header className="hub-topbar"><div className="hub-topbar-title-row">
      <button type="button" className="hub-btn hub-btn--ghost" disabled={phase === 'write'} onClick={back}>
        <ArrowLeft size={16} />{t('返回待办', 'Back to todos')}</button>
      <h1 id={titleId} ref={title} className="hub-title" tabIndex={-1}>{t('离线交接', 'Offline handoff')}</h1>
    </div></header>
    <div className="handoff-actions" role="group" aria-label={t('交接流程', 'Handoff workflow')}>
      {tabs.map(([key, cn, en]) => <button type="button" className="hub-btn" key={key} aria-pressed={tab === key} disabled={!!phase || !!retry}
        onClick={() => {
          if (tab === key) return
          changed()
          if (reconciliation) { setReconciliation(undefined); setReceiveDirty(false) }
          setTab(key)
        }}>{t(cn, en)}</button>)}
    </div>
    <p>{t('交接包由你另存并自行转交。', 'Save packages locally and share them yourself.')}</p>
    {readOnly && <p role="status">{handoffError('READ_ONLY', t)}</p>}
    {blocked && <p role="status">{t('正在核对工作台，交接选项暂不可用。', 'Checking the workspace. Handoff actions are temporarily unavailable.')}</p>}
    {retryVerification && <div className="handoff-actions"><button type="button" className="hub-btn" disabled={!!phase}
      onClick={retryVerification}>{t('刷新工作台', 'Refresh workbench')}</button></div>}
    {phase && <p role="status">{phase === 'write' ? t('正在确认交接结果…', 'Confirming the handoff…') : t('正在核对…', 'Checking…')}</p>}
    {feedback && <p role={feedback.error && feedback.error !== 'CANCELLED' ? 'alert' : 'status'} ref={status} tabIndex={-1}>
      {resultText}{resultText && feedback.error ? ' ' : ''}{feedback.error && handoffError(feedback.error, t)}
    </p>}
    {stagingIssue && feedback?.error !== 'HANDOFF_STAGING_REMAINS' && <p role="alert">{handoffError('HANDOFF_STAGING_REMAINS', t)}</p>}
    {retry && <div className="handoff-actions"><button type="button" className="hub-btn" disabled={blocked || busy || !!phase || readOnly}
      onClick={() => void write(retry.action, retry)}>{t('重试原操作', 'Retry original operation')}</button></div>}
    {needsRefresh && <div className="handoff-actions"><button type="button" className="hub-btn" disabled={blocked || !!phase}
      onClick={() => void reload()}>{t('刷新交接记录', 'Refresh handoff history')}</button></div>}
    <div hidden={blocked || tab !== 'send'}>
      <HandoffSend state={state} session={session} t={t} entries={entries} busy={locked} blocked={blocked} changed={changed}
        dirty={setSendDirty} review={selection => preflight('send', () => previewHandoff(session, { ...scope, ...selection }))} />
    </div>
    <div hidden={blocked || tab !== 'receive'}>
      <HandoffReceive key={reconciliation?.packageId ?? 'receive'} reconciliation={reconciliation} state={state} t={t} locked={locked} changed={changed} dirty={setReceiveDirty}
        read={load => { void work('read', load) }}
        preflight={(query, receive) => preflight('receive', async () => {
          const data = await previewHandoffImport(session, { ...scope, ...query })
          if (reconciliation && (data.packageId !== reconciliation.packageId || data.recoverExport !== (reconciliation.kind === 'pending'))) {
            throw { code: 'HANDOFF_RECOVERY_PACKAGE_MISMATCH' }
          }
          return data
        }, receive)} />
    </div>
    {!blocked && tab === 'history' && <>
      {historyFailed && <div className="handoff-actions"><p role="alert">{t('无法读取交接记录。', 'Handoff history could not be read.')}</p>
        <button type="button" className="hub-btn" disabled={locked} onClick={() => reloadHistory(n => n + 1)}>{t('重新读取', 'Reload')}</button></div>}
      <HandoffHistory state={state} t={t} entries={entries} readOnly={readOnly || stagingIssue} locked={locked} locateTask={locateTask}
        receipt={packageId => preflight('history', () => previewHandoffReceipt(session, { ...scope, packageId }))} save={action => void write(action)}
        reconcile={target => {
          changed()
          setReconciliation(target)
          setReceiveDirty(false)
          setTab('receive')
        }} />
    </>}
    {current && <section className="handoff-panel" aria-label={t('交接预览', 'Handoff preview')}>
      <HandoffContents data={current} t={t} state={state} receiving={tab === 'receive'} />
      {current.canApply && !current.alreadyImported && !readOnly && !stagingIssue && <div className="handoff-actions">
        {current.recoverExport ? <button type="button" className="hub-btn hub-btn--primary" disabled={locked} onClick={() => void write({
          kind: 'apply', previewId: current.previewId, packageId: current.packageId, keepBoth: false, recoverExport: true,
        })}>{t('确认补记发送记录', 'Confirm restoring send record')}</button> : tab === 'receive' ? <>
          {conflicts && <label className="handoff-check"><input type="checkbox" checked={keepBoth} disabled={locked}
            onChange={event => { setKeepBoth(event.target.checked); attempt.current = undefined }} />
            {t('保留本地记录及接收副本', 'Keep the local records and the incoming copies')}</label>}
          <button type="button" className="hub-btn hub-btn--primary" disabled={locked || (conflicts && !keepBoth)} onClick={() => void write({
            kind: 'apply', previewId: current.previewId, packageId: current.packageId, keepBoth,
          })}>{t('确认接收', 'Confirm reception')}</button>
        </> : <button type="button" className="hub-btn hub-btn--primary" disabled={locked} onClick={() => void write({
          kind: 'export', previewId: current.previewId, packageId: current.packageId,
        })}><Save size={14} />{current.kind === 'receipt' ? t('另存回执包', 'Save receipt package') : t('另存交接包', 'Save handoff package')}</button>}
      </div>}
    </section>}
  </section>
}
