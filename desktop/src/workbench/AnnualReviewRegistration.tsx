import { useId, useLayoutEffect, useRef, useState } from 'react'
import { ArrowLeft } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import { registerAnnualReview, runLedgerRequest, type AnnualReviewInput } from '../bridge/hubAnnualLedger'

type Props = { session: string; spaceId: string; revision: number; projects: ReadonlyMap<string, string>; initialProject: string
  projectIdentities: ReadonlyMap<string, number>; verificationKey: string; blocked: boolean; refreshFailed: boolean
  zh: boolean; busy: boolean; readOnly: boolean; cancel: () => void; refresh: () => void; expired: () => void
  registered: (scope: Pick<AnnualReviewInput, 'projectId' | 'scheduledDate'>) => void }
type RegistrationTicket = { operationId: string; revision: number; input: AnnualReviewInput }

const textFields = [
  ['title', '审查标题', 'Review title', 256],
  ['stage', '审查阶段', 'Review stage', 128],
  ['submittedSnapshotId', '送审版号（手填）', 'Submitted version (manual)', 256],
] as const
const errors: Record<string, [string, string]> = {
  INVALID_INPUT: ['请核对日期和填写内容后重试。', 'Check the date and the entered details, then try again.'],
  NOT_FOUND: ['所选项目已无法核实，请返回台账刷新后再登记。', 'The selected project is unavailable. Return to the ledger and refresh before registering.'],
  STALE_REVISION: ['这次登记未保存。请核对项目和填写内容后重新保存。', 'This review was not saved. Check the project and your entries before saving again.'],
  VERIFICATION_CHANGED: ['工作台在保存期间变化。核对项目后可重试原登记。', 'The workbench changed during the save. Verify the project and retry the original registration.'],
  STALE_SESSION: ['会话已过期，请重新打开工作台。', 'Your session has expired. Reopen the workbench.'],
  OPERATION_CONFLICT: ['登记记录存在冲突，请返回台账核对。', 'The registration conflicts with an existing record. Check the ledger.'],
  READ_ONLY: ['当前工作台为只读。', 'This workbench is read-only.'],
  STORAGE_ERROR: ['未能确认登记，请重试以核实保存结果。', 'The registration could not be confirmed. Retry to verify whether it was saved.'],
}
const defaultError: [string, string] = ['未能确认登记，请重试。', 'The registration could not be confirmed. Try again.']

function validDay(value: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value) || value < '1970-01-01') return false
  const day = new Date(value + 'T00:00:00Z')
  return Number.isFinite(day.getTime()) && day.toISOString().slice(0, 10) === value
}

export function AnnualReviewRegistration({ session, spaceId, revision, projects, initialProject, projectIdentities, verificationKey,
  blocked, refreshFailed, zh, busy, readOnly, cancel, refresh, expired, registered }: Props) {
  const t = (cn: string, en: string) => zh ? cn : en
  const [draft, setDraft] = useState({ projectId: initialProject, title: '', stage: '', scheduledDate: '', submittedSnapshotId: '', initialComment: '' })
  const [projectIdentity, setProjectIdentity] = useState(() => projectIdentities.get(initialProject))
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string>()
  const [ticket, setTicket] = useState<RegistrationTicket>()
  const [rejectedRevision, setRejectedRevision] = useState<number>()
  const heading = useRef<HTMLHeadingElement>(null)
  const message = useRef<HTMLParagraphElement>(null)
  const originalProject = useRef(initialProject)
  const mounted = useRef(false)
  const pending = useRef(false)
  const generation = useRef(0)
  const titleId = useId()
  const locked = blocked || busy || saving || readOnly
  const fieldsReadOnly = locked || !!ticket
  const projectVerified = projectIdentity !== undefined && projectIdentities.get(draft.projectId) === projectIdentity
  const needsRevision = rejectedRevision !== undefined && revision <= rejectedRevision
  const dirty = !!(ticket || saving || draft.projectId !== originalProject.current || draft.title || draft.stage ||
    draft.scheduledDate || draft.submittedSnapshotId || draft.initialComment)
  const invalidText = (value: string, max: number) => [...value.trim()].length > max || /\p{Cc}/u.test(value.trim())
  const invalidComment = [...draft.initialComment.trim()].length > 4096 || draft.initialComment.includes('\0')
  const complete = projectVerified && validDay(draft.scheduledDate) && !invalidComment &&
    textFields.every(([key, , , max]) => !!draft[key].trim() && !invalidText(draft[key], max))

  useLayoutEffect(() => {
    mounted.current = true
    heading.current?.focus()
    return () => { mounted.current = false }
  }, [])
  useLayoutEffect(() => {
    return () => { generation.current++ }
  }, [verificationKey, blocked, readOnly])
  useLayoutEffect(() => {
    if (!error) return
    message.current?.scrollIntoView?.({ block: 'nearest' })
    message.current?.focus({ preventScroll: true })
  }, [error])

  function edit(key: keyof typeof draft, value: string) {
    if (fieldsReadOnly || pending.current) return
    if (key === 'projectId') setProjectIdentity(projectIdentities.get(value))
    setDraft(previous => ({ ...previous, [key]: value }))
    setError(undefined)
  }

  async function save() {
    if (!complete || locked || pending.current || needsRevision) return
    pending.current = true
    setSaving(true)
    setError(undefined)
    const captured = generation.current
    const current = () => mounted.current && captured === generation.current
    const comment = draft.initialComment.trim()
    const input: AnnualReviewInput = { projectId: draft.projectId, title: draft.title.trim(), stage: draft.stage.trim(),
      scheduledDate: draft.scheduledDate, submittedSnapshotId: draft.submittedSnapshotId.trim(), ...(comment ? { initialComment: comment } : {}) }
    // 宿主把初次修订写入回执摘要。旧请求未决时，任何刷新都沿用完整请求。
    const request = ticket ?? { operationId: crypto.randomUUID(), revision, input }
    setTicket(request)
    try {
      await runLedgerRequest(async () => {
        if (!current()) return
        await registerAnnualReview(session, request.input, { spaceId, expectedRevision: request.revision, operationId: request.operationId })
        if (current()) registered(request.input)
      })
    } catch (reason) {
      if (current()) {
        const code = String(errorCode(reason) ?? 'UNKNOWN')
        // 先查原回执才会返回过期修订；这个结果确认旧请求没有写入。
        if (code === 'STALE_REVISION') setRejectedRevision(request.revision)
        if (code === 'STALE_REVISION' || code === 'INVALID_INPUT') setTicket(undefined)
        setError(code)
        if (code === 'STALE_SESSION') expired()
      }
    } finally {
      if (mounted.current) {
        pending.current = false
        setSaving(false)
        if (!current()) setError('VERIFICATION_CHANGED')
      }
    }
  }

  return <section className="hub-page annual-ledger" aria-labelledby={titleId} data-search-dirty={dirty}>
    <header className="hub-topbar"><div className="hub-topbar-title-row">
      <button type="button" className="hub-btn hub-btn--ghost" disabled={saving} onClick={() => { if (!pending.current) cancel() }}>
        <ArrowLeft size={16} />{t('取消登记', 'Cancel registration')}
      </button>
      <h1 id={titleId} className="hub-title" ref={heading} tabIndex={-1}>{t('登记审查', 'Register review')}</h1>
    </div></header>
    <form className="annual-ledger-panel annual-review" onSubmit={event => { event.preventDefault(); void save() }}>
      <fieldset className="annual-ledger-fields annual-review-grid">
        <label>{t('项目', 'Project')}
          <select required disabled={fieldsReadOnly} className="hub-select" value={!blocked && projectVerified ? draft.projectId : ''}
            onChange={event => edit('projectId', event.target.value)}>
            <option value="">{t('选择项目', 'Select a project')}</option>
            {!blocked && [...projects].map(([id, name]) => <option key={id} value={id}>{name}</option>)}
          </select>
        </label>
        <label>{t('计划日期', 'Scheduled date')}
          <input type="date" required readOnly={fieldsReadOnly} className="hub-input" min="1970-01-01" max="9999-12-31" value={draft.scheduledDate}
            onChange={event => edit('scheduledDate', event.target.value)} />
        </label>
        {textFields.map(([key, cn, en, max]) => <div className={key === 'title' ? 'annual-review-wide' : ''} key={key}>
          <label>{t(cn, en)}<input required readOnly={fieldsReadOnly} className="hub-input" value={draft[key]} maxLength={max * 2}
            aria-invalid={invalidText(draft[key], max) || undefined} onChange={event => edit(key, event.target.value)} /></label>
          {invalidText(draft[key], max) && <p className="annual-ledger-error">{t(`请使用不超过 ${max} 个字符的单行文字。`,
            `Use a single line of up to ${max} characters.`)}</p>}
        </div>)}
        <div className="annual-review-wide"><label>{t('首条意见（可选）', 'First comment (optional)')}
          <textarea className="hub-textarea" readOnly={fieldsReadOnly} rows={4} value={draft.initialComment} maxLength={8192} aria-invalid={invalidComment || undefined}
            onChange={event => edit('initialComment', event.target.value)} /></label>
          {invalidComment && <p className="annual-ledger-error">{t('请使用不超过 4096 个字符的意见。', 'Use up to 4,096 characters for the comment.')}</p>}
        </div>
      </fieldset>
      {error && <p className="annual-ledger-error" role="alert" ref={message} tabIndex={-1}>
        {t(...(Object.hasOwn(errors, error) ? errors[error]! : defaultError))}</p>}
      {blocked && <p role="status">{refreshFailed ? t('工作台读取失败，填写内容已保留。', 'The workbench could not be refreshed. Your entries are still here.')
        : t('正在核对工作台，填写内容已保留。', 'Verifying the workbench. Your entries are still here.')}</p>}
      {!blocked && !!draft.projectId && !projectVerified && <p role="alert">{ticket
        ? t('无法核实原登记的项目，暂不能重试。', 'The project for the original registration could not be verified. Retry is unavailable.')
        : t('项目已变化，请重新选择。', 'The project changed. Select it again.')}</p>}
      {readOnly && <p role="status">{t(...errors.READ_ONLY!)}</p>}
      <div className="annual-ledger-actions">
        {(needsRevision || refreshFailed) && <button type="button" className="hub-btn" disabled={saving} onClick={refresh}>
          {t('刷新工作台', 'Refresh workbench')}
        </button>}
        <button type="submit" className="hub-btn hub-btn--primary" disabled={!complete || locked || needsRevision}>
          {saving ? t('正在保存…', 'Saving…') : t('保存审查', 'Save review')}
        </button>
      </div>
    </form>
  </section>
}
