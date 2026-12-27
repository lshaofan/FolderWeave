import { useLayoutEffect, useMemo, useRef, useState, type FormEvent } from 'react'
import { ArrowLeft } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import {
  activityKinds, exportActivityReport, previewActivityReport, readActivity, readActivityReview,
  type ActivityEvent, type ActivityInput, type ActivityKind, type ActivityReport, type ActivityReview,
  type ActivityView, type ReportFormat,
} from '../bridge/hubActivity'
import { hubTargetResolve, type HubProject, type HubResolvedTarget, type HubTodoTarget } from '../bridge/hub'
import { hubTransferHistory, type TransferHistory } from '../bridge/hubTransfer'
import { ActivityAttachments, activitySelection } from './ActivityAttachments'
import { useActivityToday } from './useActivityToday'
import './projectActivity.css'

type Props = {
  session: string; spaceId: string; revision: number; project: HubProject
  zh: boolean; busy: boolean; blocked: boolean; readOnly: boolean
  back: () => void; expired: () => void; stale: () => void
  add: (input: ActivityInput) => Promise<boolean>
  open: (event: ActivityEvent) => void
  locate: (target: HubResolvedTarget) => void
}
type Period = 'week' | 'month' | 'custom'
type Mode = 'timeline' | 'report' | 'add'
type Dates = { from: string; to: string }
type TargetDetail = { kind: 'review'; data: ActivityReview } | { kind: 'transfer'; data: TransferHistory }
type Translate = (cn: string, en: string) => string

const kindLabels: Record<ActivityKind, [string, string]> = {
  project: ['项目', 'Project'], stage: ['阶段', 'Stage'], version: ['版本', 'Version'], file: ['文件操作', 'File operation'],
  completion: ['待办完成', 'Completed task'], review: ['评审', 'Review'], delivery: ['交付', 'Delivery'], manual: ['补充记录', 'Manual entry'],
}
const actionLabels: Record<string, [string, string]> = {
  'project.created': ['创建项目', 'Project created'],
  'project.lifecycleChanged': ['项目状态变更', 'Project status changed'],
  'project.stageChanged': ['项目阶段变更', 'Project stage changed'],
  'versions.created': ['创建版本组', 'Version group created'],
  'versions.added': ['加入版本', 'Version added'],
  'versions.removed': ['移除版本', 'Version removed'],
  'versions.final.changed': ['变更定稿', 'Final version changed'],
  'versions.continued': ['续写版本', 'Version continued'],
  'file.create': ['创建文件或目录', 'File or folder created'],
  'file.copy': ['复制文件', 'File copied'], 'file.move': ['移动文件', 'File moved'],
  'file.trash': ['移入回收站', 'Moved to trash'], 'file.rename': ['文件改名', 'File renamed'],
  'file.batchRename': ['批量改名', 'Batch renamed'], 'file.restore': ['恢复原件', 'Original restored'],
  'file.undo': ['撤销文件操作', 'File operation undone'], 'file.redo': ['重做文件操作', 'File operation redone'],
  'todo.completed': ['完成待办', 'Task completed'], 'review.round': ['提交评审轮次', 'Review round submitted'],
  'delivery.created': ['生成交付', 'Delivery created'], 'manual.added': ['补充记录', 'Manual entry'],
}
const errors: Record<string, [string, string]> = {
  STALE_REVISION: ['工作台已变化，请重新加载。', 'The workbench changed. Reload before continuing.'],
  NOT_FOUND: ['对象已不可用。', 'The object is unavailable.'],
  REPORT_UNAVAILABLE: ['当前环境暂无法生成所选格式。', 'This report format is unavailable here.'],
  REPORT_TOO_LARGE: ['小结内容超出容量，请缩短周期。', 'The report is too large. Shorten the period.'],
  REPORT_EXPORT_INCOMPLETE: ['未能确认完整写入，请检查保存位置。', 'The write could not be confirmed. Check the destination.'],
  TARGET_EXISTS: ['同名文件已存在，请另选文件名。', 'A file with this name already exists. Choose a new name.'],
  CANCELLED: ['已取消另存。', 'Save cancelled.'],
  DATE_UNAVAILABLE: ['暂时无法核实本机日期。', 'The local date is unavailable.'],
  DATE_REFRESHED: ['本机日期已更新，请核对日期后再继续。', 'The local date changed. Review the dates before continuing.'],
  INVALID_INPUT: ['请核对日期、理由和附件后重试。', 'Check the dates, reason and attachments, then retry.'],
}
const label = (labels: Record<string, [string, string]>, key: string, t: Translate, fallback: string) =>
  Object.hasOwn(labels, key) ? t(...labels[key]!) : fallback

function dateRange(today: string, period: Exclude<Period, 'custom'>): Dates {
  const start = new Date(today + 'T00:00:00Z')
  const end = new Date(start)
  if (period === 'week') {
    start.setUTCDate(start.getUTCDate() - (start.getUTCDay() + 6) % 7)
    end.setTime(start.getTime())
    end.setUTCDate(end.getUTCDate() + 6)
  } else {
    start.setUTCDate(1)
    end.setUTCMonth(end.getUTCMonth() + 1, 0)
  }
  return { from: start.toISOString().slice(0, 10), to: end.toISOString().slice(0, 10) }
}

function TypeField({ kind, change, t }: { kind: ActivityKind | ''; change: (kind: ActivityKind | '') => void; t: Translate }) {
  return <label>{t('类型', 'Type')}<select className="hub-select" value={kind}
    onChange={e => change(e.target.value as ActivityKind | '')}>
    <option value="">{t('全部类型', 'All types')}</option>
    {activityKinds.map(item => <option key={item} value={item}>{t(...kindLabels[item])}</option>)}
  </select></label>
}

function DateFields({ dates, change, t }: { dates: Dates; change: (dates: Dates) => void; t: Translate }) {
  return <>
    <label>{t('起始日期', 'Start date')}<input className="hub-input" type="date" value={dates.from}
      onChange={e => change({ ...dates, from: e.target.value })} /></label>
    <label>{t('结束日期', 'End date')}<input className="hub-input" type="date" value={dates.to}
      onChange={e => change({ ...dates, to: e.target.value })} /></label>
  </>
}

export function ProjectActivity({ session, spaceId, revision, project, zh, busy, blocked, readOnly, back, expired, stale, add, open, locate }: Props) {
  const t: Translate = (cn, en) => zh ? cn : en
  const scope = useMemo(() => ({ spaceId, projectId: project.id, expectedRevision: revision }), [spaceId, project.id, revision])
  const [mode, setMode] = useState<Mode>('timeline')
  const [kind, setKind] = useState<ActivityKind | ''>('')
  const [dates, setDates] = useState<Dates>({ from: '', to: '' })
  const [period, setPeriod] = useState<Period>('week')
  const [custom, setCustom] = useState<Dates>({ from: '', to: '' })
  const [format, setFormat] = useState<ReportFormat>('markdown')
  const [feed, setFeed] = useState<{ key: string; data: ActivityView }>()
  const [loadError, setLoadError] = useState<{ key: string; code: string }>()
  const [reload, setReload] = useState(0)
  const [report, setReport] = useState<{ key: string; data: ActivityReport }>()
  const [feedback, setFeedback] = useState<{ error?: string; saved?: string }>()
  const [detail, setDetail] = useState<{ eventId: string; revision: number; value: TargetDetail }>()
  const [working, setWorking] = useState(false)
  const [attachmentBusy, setAttachmentBusy] = useState(false)
  const [pendingRelated, setPendingRelated] = useState<string>()
  const [draft, setDraft] = useState<{ related?: ActivityEvent; title: string; reason: string; date?: string; attachments: HubResolvedTarget[] }>()
  const serial = useRef(0)
  const writeId = useRef<{ key: string; id: string } | undefined>(undefined)
  const activeScope = useRef(scope)
  const header = useRef<HTMLHeadingElement>(null)
  const reportHeading = useRef<HTMLHeadingElement>(null)
  const feedbackNode = useRef<HTMLParagraphElement>(null)
  const relatedList = useRef<HTMLOListElement>(null)
  const available = !blocked
  const clock = useActivityToday(session, scope, available)
  const today = clock.today
  const manualDate = draft?.date ?? today
  const locked = busy || blocked || working
  const validDates = !dates.from || !dates.to || dates.from <= dates.to
  const feedKey = JSON.stringify([revision, kind, dates.from, dates.to, reload])
  const events = available && feed?.key === feedKey ? feed.data.events : undefined
  const reportDates = period === 'custom' ? custom : today ? dateRange(today, period) : { from: '', to: '' }
  const reportKey = JSON.stringify([revision, today, kind, format, reportDates.from, reportDates.to])
  const reviewed = available && report?.key === reportKey ? report.data : undefined
  const canPreview = !!today && !clock.checking && !!reportDates.from && !!reportDates.to && reportDates.from <= reportDates.to

  useLayoutEffect(() => { activeScope.current = scope }, [scope])
  useLayoutEffect(() => {
    header.current?.focus()
    return () => { serial.current++ }
  }, [])
  useLayoutEffect(() => {
    let current = true
    if (available && validDates) void readActivity(session, {
      ...scope, ...(dates.from && { from: dates.from }), ...(dates.to && { to: dates.to }), kinds: kind ? [kind] : [],
    }).then(data => {
      if (current) { setFeed({ key: feedKey, data }); setLoadError(undefined) }
    }).catch(error => {
      if (!current) return
      const code = String(errorCode(error) ?? 'UNKNOWN')
      setLoadError({ key: feedKey, code })
      if (code === 'STALE_SESSION') expired()
      if (code === 'STALE_REVISION') stale()
    })
    return () => { current = false }
  }, [session, scope, available, validDates, dates.from, dates.to, kind, feedKey])
  useLayoutEffect(() => {
    if (clock.error === 'STALE_SESSION') expired()
    if (clock.error === 'STALE_REVISION') stale()
  }, [clock.error, expired, stale])
  useLayoutEffect(() => {
    const target = feedback ? feedbackNode.current : reviewed ? reportHeading.current : null
    target?.scrollIntoView?.({ block: 'start' })
    target?.focus({ preventScroll: true })
  }, [reviewed, feedback])

  useLayoutEffect(() => {
    if (!pendingRelated || !events || mode !== 'timeline') return
    if (!focusRelated(pendingRelated)) setFeedback({ error: 'NOT_FOUND' })
    setPendingRelated(undefined)
  }, [events, mode, pendingRelated])

  function switchMode(next: Mode) {
    if (next === mode) return
    setPendingRelated(undefined)
    setFeedback(undefined)
    setReport(undefined)
    setDetail(undefined)
    setMode(next)
  }
  function startDraft(related?: ActivityEvent) {
    setDraft({ related, title: '', reason: '', attachments: [] })
    switchMode('add')
  }
  function clearReport() {
    setReport(undefined)
    setFeedback(undefined)
  }
  async function run(work: (current: () => boolean) => Promise<void>, writingEvent = false) {
    if (locked) return
    const ticket = ++serial.current
    const mounted = () => serial.current === ticket
    const current = () => mounted() && (writingEvent || activeScope.current === scope)
    setFeedback(undefined)
    setWorking(true)
    try { await work(current) } catch (reason) {
      if (current()) {
        const code = String(errorCode(reason) ?? 'UNKNOWN')
        setFeedback({ error: code })
        if (code === 'STALE_SESSION') expired()
        if (code === 'STALE_REVISION') stale()
      }
    } finally {
      if (mounted()) setWorking(false)
    }
  }
  async function verifyDay(current: () => boolean) {
    const date = await clock.verify()
    if (!current() || !date) return false
    if (date !== today) {
      setFeedback({ error: 'DATE_REFRESHED' })
      return false
    }
    return true
  }
  async function object(event: ActivityEvent) {
    if (!event.available || locked) return
    if (event.objectKind !== 'review' && event.objectKind !== 'transfer') { open(event); return }
    await run(async current => {
      setDetail(undefined)
      const value: TargetDetail = event.objectKind === 'review'
        ? { kind: 'review', data: await readActivityReview(session, { ...scope, eventId: event.id }) }
        : await hubTransferHistory(session, spaceId).then(rows => {
          const data = rows.find(row => row.batchId === event.objectId)
          if (!data) throw { code: 'NOT_FOUND' }
          return { kind: 'transfer', data }
        })
      if (current()) setDetail({ eventId: event.id, revision, value })
    })
  }
  function attachment(file: HubTodoTarget) {
    void run(async current => {
      if (file.spaceId !== spaceId || file.projectId !== project.id || file.kind !== 'file') throw { code: 'NOT_FOUND' }
      const target = await hubTargetResolve(session, { ...scope, folderId: file.folderId, kind: 'file',
        selector: { by: 'record', stableId: file.stableId } })
      if (current()) locate(target)
    })
  }
  function focusRelated(id: string) {
    const row = Array.from(relatedList.current?.children ?? []).find(child => child.getAttribute('data-activity-id') === id)
    if (!(row instanceof HTMLElement)) return false
    row.scrollIntoView?.({ block: 'center' })
    row.focus({ preventScroll: true })
    return true
  }
  function jumpRelated(id: string) {
    if (focusRelated(id)) return
    setPendingRelated(id)
    setKind('')
    setDates({ from: '', to: '' })
  }
  function saveManual(e: FormEvent) {
    e.preventDefault()
    if (!draft || readOnly || attachmentBusy || clock.checking || !today ||
        !draft.title.trim() || !manualDate || manualDate > today) return
    void run(async current => {
      if (!await verifyDay(current)) return
      const ok = await add({ projectId: project.id, title: draft.title.trim(), reason: draft.reason.trim(), date: manualDate,
        relatedEventId: draft.related?.id, attachments: draft.attachments.map(activitySelection) })
      if (!current()) return
      if (ok) { setDraft(undefined); switchMode('timeline') }
      else setFeedback({ error: 'SAVE_FAILED' })
    }, true)
  }

  return <section className="hub-page project-activity">
    <header className="hub-topbar">
      <div className="activity-actions">
        <button className="hub-btn hub-btn--ghost" type="button" disabled={working} onClick={back}>
          <ArrowLeft size={16} />{t('返回项目', 'Back to project')}
        </button>
        <h1 className="hub-title" tabIndex={-1} ref={header}>{t('项目动态', 'Project activity')}</h1>
        <span className="hub-subtitle">{project.name}</span>
      </div>
    </header>
    <nav className="activity-actions" aria-label={t('项目动态页面', 'Project activity pages')}>
      <button className="hub-btn" type="button" aria-pressed={mode === 'timeline'} disabled={working}
        onClick={() => switchMode('timeline')}>{t('时间线', 'Timeline')}</button>
      <button className="hub-btn" type="button" aria-pressed={mode === 'report'} disabled={working}
        onClick={() => switchMode('report')}>{t('周期总结', 'Period summary')}</button>
      {!readOnly && <button className="hub-btn" type="button" aria-pressed={mode === 'add'} disabled={locked || clock.checking || !today}
        onClick={() => draft ? switchMode('add') : startDraft()}>{t('补充事件', 'Add event')}</button>}
    </nav>

    {clock.error && <div className="activity-actions" role="alert">
      <p>{label(errors, clock.error, t, t('暂时无法核实本机日期。', 'The local date is unavailable.'))}</p>
      <button className="hub-btn" type="button" disabled={locked || clock.checking} onClick={() => void clock.verify()}>
        {t('重新核实日期', 'Check date again')}
      </button>
    </div>}
    {mode === 'timeline' && <>
      <fieldset className="activity-fields activity-panel" disabled={locked}>
        <DateFields dates={dates} change={setDates} t={t} />
        <TypeField kind={kind} change={setKind} t={t} />
      </fieldset>
      {!validDates && <p className="activity-alert" role="alert">{t('结束日期须在起始日期当天或之后。', 'End date must be on or after the start date.')}</p>}
      {available && validDates && (loadError?.key === feedKey ? <div className="activity-actions" role="alert">
        <p>{label(errors, loadError.code, t, t('无法读取项目动态。', 'Project activity could not be loaded.'))}</p>
        <button className="hub-btn" type="button" onClick={() => setReload(n => n + 1)}>{t('重试', 'Retry')}</button>
      </div> : events === undefined ? <p role="status">{t('正在读取动态…', 'Loading activity…')}</p>
        : !events.length ? <p>{t('这个范围内没有项目动态。', 'No project activity in this range.')}</p>
        : <ol className="activity-timeline" ref={relatedList}>{events.map(event => <li key={event.id}
          data-activity-id={event.id} tabIndex={-1}>
          <div className="activity-actions">
            <time dateTime={event.date}>{event.date}</time>
            <span>{label(actionLabels, event.action, t, label(kindLabels, event.kind, t, t('项目动态', 'Project activity')))}</span>
          </div>
          <h2>{event.title}</h2>
          {event.reason && <p>{event.reason}</p>}
          {event.relatedEventId && <button type="button" className="hub-btn hub-btn--ghost"
            disabled={locked}
            onClick={() => jumpRelated(event.relatedEventId!)}>{t('查看关联记录', 'Show related entry')}</button>}
          <div className="activity-actions">
            {event.objectKind !== 'manual' && <button className="hub-btn" type="button" disabled={locked || !event.available}
              onClick={() => void object(event)}>{t('查看对象', 'View object')}</button>}
            {!event.available && <span>{t('对象暂不可用', 'Object unavailable')}</span>}
            {event.attachments.map((file, index) => <button key={file.folderId + ':' + file.stableId}
              className="hub-btn" type="button" disabled={locked} onClick={() => attachment(file)}>
              {t('定位附件', 'Locate attachment')} {index + 1}
            </button>)}
            {!readOnly && <button className="hub-btn" type="button" disabled={locked}
              onClick={() => startDraft(event)}>{t('补充说明', 'Add context')}</button>}
          </div>
          {detail?.eventId === event.id && detail.revision === revision && <ActivityObject value={detail.value} t={t} />}
        </li>)}</ol>)}
    </>}

    {mode === 'report' && <>
      <fieldset className="activity-panel activity-fields" disabled={locked}>
        <label>{t('统计周期', 'Reporting period')}<select className="hub-select" value={period} onChange={e => {
          setPeriod(e.target.value as Period)
          if (e.target.value === 'custom' && !custom.from && today) setCustom(dateRange(today, 'week'))
          clearReport()
        }}>
          <option value="week">{t('本周', 'This week')}</option>
          <option value="month">{t('本月', 'This month')}</option>
          <option value="custom">{t('自选', 'Custom')}</option>
        </select></label>
        <TypeField kind={kind} change={value => { setKind(value); clearReport() }} t={t} />
        {period === 'custom' && <DateFields dates={custom} change={value => { setCustom(value); clearReport() }} t={t} />}
        <label>{t('输出格式', 'Output format')}<select className="hub-select" value={format}
          onChange={e => { setFormat(e.target.value as ReportFormat); clearReport() }}>
          <option value="markdown">Markdown</option><option value="pdf">PDF</option><option value="docx">DOCX</option>
        </select></label>
      </fieldset>
      <div className="activity-actions">
        {reportDates.from && reportDates.to && <span>{reportDates.from} → {reportDates.to}</span>}
        <button className="hub-btn hub-btn--primary" type="button" disabled={locked || !canPreview}
          onClick={() => void run(async current => {
            setReport(undefined)
            if (!await verifyDay(current)) return
            const data = await previewActivityReport(session, { ...scope, ...reportDates, format, kinds: kind ? [kind] : [] })
            if (current()) setReport({ key: reportKey, data })
          })}>{t('预览总结', 'Preview summary')}</button>
      </div>
      {reviewed && <section className="activity-panel">
        <h2 tabIndex={-1} ref={reportHeading}>{t('总结预览', 'Summary preview')}</h2>
        <p>{t('事件数', 'Events')} · {reviewed.count}</p>
        <p>{t('自动筛查可能漏掉私人文字。请核对预览，按需缩短日期或选择类型后重新预览。',
          'Automated screening can miss private text. Review the preview and narrow the dates or choose a type before previewing again.')}</p>
        <div className="activity-report-lines">{reviewed.lines.map((line, index) => <p key={index}>{line}</p>)}</div>
        <div className="activity-actions">
          <button className="hub-btn hub-btn--primary" type="button" disabled={locked || readOnly || clock.checking}
            onClick={() => void run(async current => {
              if (!await verifyDay(current)) return
              const key = reportKey + ':' + reviewed.previewId
              if (writeId.current?.key !== key) writeId.current = { key, id: crypto.randomUUID() }
              const file = await exportActivityReport(session, reviewed.previewId, {
                spaceId, expectedRevision: revision, operationId: writeId.current.id,
              })
              if (current()) { writeId.current = undefined; setReport(undefined); setFeedback({ saved: file }) }
            })}>{t('另存总结', 'Save summary')}</button>
          {readOnly && <span>{t('当前工作台为只读。', 'This workbench is read-only.')}</span>}
        </div>
      </section>}
    </>}

    {mode === 'add' && draft && !readOnly && <form className="activity-panel" onSubmit={saveManual}>
      <h2>{t('补充事件', 'Add event')}</h2>
      {draft.related && <p>{t('关联记录', 'Related entry')} · {draft.related.title}</p>}
      <fieldset className="activity-fields activity-manual-fields" disabled={locked}>
        <label>{t('事件标题', 'Event title')}<input className="hub-input" value={draft.title} maxLength={256}
          onChange={e => setDraft({ ...draft, title: e.target.value })} /></label>
        <label>{t('事件日期', 'Event date')}<input className="hub-input" type="date" value={manualDate} max={today}
          onChange={e => setDraft({ ...draft, date: e.target.value })} /></label>
        <label className="activity-full">{t('理由', 'Reason')}<textarea className="hub-textarea" value={draft.reason} maxLength={4096}
          onChange={e => setDraft({ ...draft, reason: e.target.value })} /></label>
      </fieldset>
      <ActivityAttachments key={revision} session={session} scope={scope} project={project} selected={draft.attachments}
        zh={zh} locked={locked} reading={attachmentBusy} setReading={setAttachmentBusy}
        change={attachments => setDraft(previous => previous && { ...previous, attachments })} />
      {draft.attachments.some(file => file.revision !== revision) && <p role="alert">
        {t('工作台已变化，请移除并重新选择旧附件。', 'The workbench changed. Remove and reselect the earlier attachments.')}
      </p>}
      <div className="activity-actions">
        <button className="hub-btn" type="button" disabled={working} onClick={() => {
          setDraft(undefined)
          switchMode('timeline')
        }}>{t('取消', 'Cancel')}</button>
        <button className="hub-btn hub-btn--primary" type="submit" disabled={locked || attachmentBusy || clock.checking || !today || !manualDate || manualDate > today ||
          !draft.title.trim() || draft.attachments.some(file => file.revision !== revision)}>
          {t('保存事件', 'Save event')}
        </button>
      </div>
    </form>}
    {working && <p role="status">{t('正在处理…', 'Working…')}</p>}
    {feedback?.error && <p ref={feedbackNode} tabIndex={-1} className="activity-alert" role={feedback.error === 'CANCELLED' ? 'status' : 'alert'}>
      {label(errors, feedback.error, t, t('操作未能完成，请核对后重试。', 'The operation could not complete. Check the details and try again.'))}
    </p>}
    {feedback?.saved && <p ref={feedbackNode} tabIndex={-1} role="status">{t('已另存', 'Saved')} · {feedback.saved}</p>}
  </section>
}

function ActivityObject({ value, t }: { value: TargetDetail; t: Translate }) {
  if (value.kind === 'review') return <dl className="activity-object" aria-label={t('原评审', 'Original review')}>
    <div><dt>{t('评审', 'Review')}</dt><dd>{value.data.title}</dd></div>
    <div><dt>{t('轮次', 'Round')}</dt><dd>{value.data.round}</dd></div>
    <div><dt>{t('送审版本', 'Submitted version')}</dt><dd>{value.data.submittedSnapshotId}</dd></div>
  </dl>
  const status: Record<TransferHistory['status'], [string, string]> = {
    completed: ['已完成', 'Completed'], pending: ['处理中', 'Pending'], undone: ['已撤销', 'Undone'],
  }
  return <dl className="activity-object" aria-label={t('原文件操作', 'Original file operation')}>
    <div><dt>{t('批次状态', 'Batch status')}</dt><dd>{t(...status[value.data.status])}</dd></div>
    <div><dt>{t('涉及对象数', 'Items')}</dt><dd>{value.data.count}</dd></div>
  </dl>
}
