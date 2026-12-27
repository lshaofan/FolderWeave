import { useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft, Save } from 'lucide-react'
import { errorCode } from '../../bridge/errors'
import { exportProcessReport, previewProcessReport, runProcessReportRequest,
  type ProcessPreview, type ProcessReportFormat } from '../../bridge/hubProcessReport'
import { useActivityToday } from '../useActivityToday'
import '../projectActivity.css'

export type ProcessEndpoint = { id: string; atMs: number; code: string }
export type ProcessContext = {
  session: string; spaceId: string; projectId: string; revision: number; epoch: number
  groupId: string; ends: ProcessEndpoint[]
}
export function processEndpointLabel(end: ProcessEndpoint, zh: boolean) {
  const time = new Date(end.atMs).toLocaleString(zh ? 'zh-CN' : 'en')
  return `${zh ? '续写' : 'Continuation'} ${time} · #${end.code}`
}
type Props = { context: ProcessContext; zh: boolean; blocked: boolean; busy: boolean; readOnly: boolean
  close: () => void; onExpired: () => void; onStale: () => void }

const options = [
  ['includeReasons', '步骤间原因', 'Reasons between versions'],
  ['includeRecipients', '交付对象', 'Delivery recipients'],
  ['includeChanges', '后改标记', 'Changes after the recorded step'],
  ['includePaths', '显示相对路径', 'Relative file paths'],
] as const
const defaults = { includeReasons: false, includeRecipients: false, includeChanges: false, includePaths: false }
const formats = [['docx', 'Word'], ['pdf', 'PDF']] as const
const failed: [string, string] = ['操作失败，请重试。', 'The operation failed. Try again.']
const messages: Record<string, [string, string]> = {
  PROCESS_EMPTY: ['截止日前没有这条分支的过程记录，请调整日期。', 'There are no records for this branch through the cutoff date. Choose another date.'],
  PROCESS_UNAVAILABLE: ['分支证据暂不可核实，请返回版本组检查。', 'This branch could not be verified. Check its version group.'],
  DATE_UNAVAILABLE: ['无法取得日期，请手动填写截止日期。', 'The date is unavailable. Enter a cutoff date.'],
  INVALID_INPUT: ['请核对分支终点和截止日期。', 'Check the branch endpoint and cutoff date.'],
  STALE_SESSION: ['会话已过期，请重新打开工作台。', 'The session has expired. Reopen the workbench.'],
  STALE_REVISION: ['分支或资料已变化，请返回版本组重新核实。', 'The branch or its files changed. Return to Versions and check again.'],
  OPERATION_CONFLICT: ['预览状态已变化，请重新预览。', 'The preview changed. Generate a new preview.'],
  IDENTITY_CHANGED: ['无法核实这次预览，请重新生成。', 'This preview could not be verified. Generate it again.'],
  REPORT_TOO_LARGE: ['分支记录过大，请选择较早的分支终点或截止日期。', 'The report is too large. Choose an earlier branch endpoint or cutoff date.'],
  REPORT_UNAVAILABLE: ['暂时无法生成过程记录。', 'The process report is unavailable.'],
  ACCESS_DENIED: ['目录访问已失效，请返回项目检查授权。', 'Folder access was revoked. Check access in the project.'],
  READ_ONLY: ['当前工作台为只读。', 'This workbench is read-only.'],
  CANCELLED: ['已取消另存。', 'Save cancelled.'],
  TARGET_EXISTS: ['同名文件已存在，请改用其他文件名。', 'A file with this name exists. Choose a different file name.'],
  REPORT_EXPORT_INCOMPLETE: ['未能确认完整写入，请检查保存位置。', 'The write could not be confirmed. Check the destination.'],
}
const unavailableSource = new Set(['ACCESS_DENIED', 'ROOTS_REVOKED', 'VOLUME_OFFLINE', 'AMBIGUOUS', 'UNBOUND', 'NOT_FOUND'])
const expiredPreview = new Set(['PROCESS_UNAVAILABLE', 'STALE_SESSION', 'STALE_REVISION', 'OPERATION_CONFLICT', 'IDENTITY_CHANGED'])

export function VersionProcessReport({ context, zh, blocked, busy, readOnly, close, onExpired, onStale }: Props) {
  const t = (cn: string, en: string) => zh ? cn : en
  const { session, spaceId, projectId, revision, groupId, ends } = context
  const scope = useMemo(() => ({ spaceId, projectId, expectedRevision: revision }), [spaceId, projectId, revision])
  const [endId, setEnd] = useState(ends.at(-1)?.id ?? '')
  const [customDate, setDate] = useState<string>()
  const [included, setIncluded] = useState(defaults)
  const [report, setReport] = useState<{ cutoff: string; data: ProcessPreview }>()
  const [waiting, setWaiting] = useState<'preview' | ProcessReportFormat>()
  const [saved, setSaved] = useState<Partial<Record<ProcessReportFormat, string>>>({})
  const [feedback, setFeedback] = useState<{ error?: string; file?: string }>()
  const pending = useRef(false)
  const generation = useRef(0)
  const operationIds = useRef<Partial<Record<ProcessReportFormat, string>>>({})
  const heading = useRef<HTMLHeadingElement>(null)
  const previewHeading = useRef<HTMLHeadingElement>(null)
  const status = useRef<HTMLParagraphElement>(null)
  const titleId = useId()
  const clock = useActivityToday(session, scope, !blocked && customDate === undefined)
  const cutoff = customDate ?? clock.today
  const reviewed = !blocked && report?.cutoff === cutoff ? report.data : undefined
  const locked = blocked || busy || !!waiting

  useLayoutEffect(() => {
    heading.current?.focus()
    return () => { generation.current++ }
  }, [])
  useLayoutEffect(() => {
    const target = feedback ? status.current : reviewed ? previewHeading.current : null
    target?.scrollIntoView?.({ block: feedback ? 'nearest' : 'start' })
    target?.focus({ preventScroll: true })
  }, [feedback, reviewed])

  function invalidate() {
    setReport(undefined)
    setSaved({})
    setFeedback(undefined)
    operationIds.current = {}
  }

  async function run(phase: 'preview' | ProcessReportFormat, task: (current: () => boolean) => Promise<void>) {
    if (locked || pending.current) return
    pending.current = true
    setWaiting(phase)
    setFeedback(undefined)
    const captured = generation.current
    const current = () => captured === generation.current
    try {
      await runProcessReportRequest(async () => { if (current()) await task(current) })
    } catch (error) {
      if (!current()) return
      const code = String(errorCode(error) ?? 'UNKNOWN')
      if (expiredPreview.has(code) || unavailableSource.has(code)) invalidate()
      if (code === 'STALE_SESSION') onExpired()
      if (code === 'STALE_REVISION') onStale()
      setFeedback({ error: unavailableSource.has(code) && !Object.hasOwn(messages, code) ? 'PROCESS_UNAVAILABLE' : code })
    } finally {
      if (current()) {
        pending.current = false
        setWaiting(undefined)
      }
    }
  }

  function preview() {
    if (!endId || !cutoff || locked || pending.current) return
    // 用户生成预览后，截止日期固定为这次确认的日期。
    if (customDate === undefined) setDate(cutoff)
    invalidate()
    void run('preview', async current => {
      const data = await previewProcessReport(session, { ...scope, groupId, endId, cutoff, ...included })
      if (current()) setReport({ cutoff, data })
    })
  }

  function save(format: ProcessReportFormat) {
    if (!reviewed || readOnly || saved[format] || locked || pending.current) return
    void run(format, async current => {
      const operationId = operationIds.current[format] ??= crypto.randomUUID()
      const file = await exportProcessReport(session, reviewed.previewId, format, { spaceId, expectedRevision: revision, operationId })
      if (current()) {
        setSaved(previous => ({ ...previous, [format]: file }))
        setFeedback({ file })
      }
    })
  }

  const feedbackText = feedback?.error
    ? t(...(Object.hasOwn(messages, feedback.error) ? messages[feedback.error]! : failed))
    : feedback?.file ? t('已另存 ', 'Saved ') + feedback.file : ''

  return <section className="hub-page project-versions version-process" aria-labelledby={titleId}>
    <header className="hub-topbar"><div className="hub-topbar-title-row">
      <button type="button" className="hub-btn hub-btn--ghost" disabled={waiting === 'docx' || waiting === 'pdf'} onClick={close}>
        <ArrowLeft size={16} />{t('返回版本组', 'Back to versions')}
      </button>
      <h1 id={titleId} className="hub-title" ref={heading} tabIndex={-1}>{t('分支过程记录', 'Branch process report')}</h1>
    </div></header>
    {blocked ? <p role="alert">{t(...messages.STALE_REVISION!)}</p> : <>
      <form className="version-list" onSubmit={event => { event.preventDefault(); preview() }}>
        <fieldset className="activity-fields version-process-scope" disabled={locked}>
          <label>{t('分支终点', 'Branch endpoint')}
            <select className="hub-select" value={endId} onChange={event => { setEnd(event.target.value); invalidate() }}>
              {ends.map(end => <option key={end.id} value={end.id}>{processEndpointLabel(end, zh)}</option>)}
            </select>
          </label>
          <label>{t('截止日期', 'Cutoff date')}
            <input type="date" className="hub-input" value={cutoff} onChange={event => { setDate(event.target.value); invalidate() }} />
          </label>
        </fieldset>
        <fieldset disabled={locked} className="version-process-options">
          <legend>{t('包含内容', 'Include in the report')}</legend>
          {options.map(([key, cn, en]) => <label key={key}>
            <input type="checkbox" checked={included[key]} onChange={event => {
              setIncluded({ ...included, [key]: event.target.checked }); invalidate()
            }} />{t(cn, en)}
          </label>)}
        </fieldset>
        {clock.error && <p role="status">{t(...messages.DATE_UNAVAILABLE!)}</p>}
        <div className="activity-actions">
          <button type="submit" className="hub-btn hub-btn--primary" disabled={locked || !endId || !cutoff}>
            {waiting === 'preview' ? t('正在核实分支…', 'Checking branch…') : t('生成预览', 'Generate preview')}
          </button>
        </div>
      </form>
      {feedbackText && <p ref={status} tabIndex={-1} role={feedback?.error && feedback.error !== 'CANCELLED' ? 'alert' : 'status'}>{feedbackText}</p>}
      {reviewed && <section className="version-list" aria-label={t('过程记录预览', 'Process report preview')}>
        <h2 ref={previewHeading} tabIndex={-1}>{t('过程记录预览', 'Process report preview')}</h2>
        <p>{zh ? `${reviewed.count} 个版本 · ${reviewed.deliveryCount} 次交付`
          : `${reviewed.count} ${reviewed.count === 1 ? 'version' : 'versions'} · ${reviewed.deliveryCount} ${reviewed.deliveryCount === 1 ? 'delivery' : 'deliveries'}`}</p>
        <p>{t('自动筛查可能漏掉私人文字。请核对预览，必要时缩小范围或取消包含敏感内容。',
          'Automated screening can miss private text. Review the preview and narrow the scope or clear sensitive options as needed.')}</p>
        <div className="activity-report-lines version-process-lines">{reviewed.lines.map((line, index) => <div key={index}>{line || '\u00a0'}</div>)}</div>
        <div className="activity-actions">
          {readOnly ? <span>{t(...messages.READ_ONLY!)}</span> : formats.map(([format, name]) => <button type="button" key={format}
            className="hub-btn" disabled={locked || !!saved[format]} onClick={() => save(format)}>
            <Save size={14} />{saved[format] ? t(`已另存 ${name}`, `${name} saved`)
              : waiting === format ? t(`正在另存 ${name}…`, `Saving ${name}…`) : t(`另存 ${name}`, `Save ${name}`)}
          </button>)}
        </div>
      </section>}
    </>}
  </section>
}
