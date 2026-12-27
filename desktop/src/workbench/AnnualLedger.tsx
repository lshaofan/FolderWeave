import { useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ArrowLeft, Download, Plus } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import type { HubState } from '../bridge/hub'
import { exportAnnualLedger, ledgerKinds, previewAnnualLedger, runLedgerRequest,
  type LedgerKind, type LedgerPreview } from '../bridge/hubAnnualLedger'
import { versionLabels } from './versions/useVisibleVersions'
import { AnnualReviewRegistration } from './AnnualReviewRegistration'
import './annualLedger.css'

type Props = { session: string; state: HubState; zh: boolean; busy: boolean; blocked: boolean; readOnly: boolean
  verificationKey: string; refreshFailed: boolean; back: () => void; refresh: () => void; expired: () => void; stale: () => void }
type Translate = (cn: string, en: string) => string
const projectPageSize = 24
const rowPageSize = 35
const maxProjects = 1000
const sheetLabels: Record<LedgerKind, [string, string]> = {
  projects: ['项目', 'Projects'], reviews: ['审查', 'Reviews'], contacts: ['联系人', 'Contacts'],
}
const warnings: Record<string, [string, string]> = {
  PRIVATE_FIELDS_EXCLUDED: ['联系方式、内部批注等私密字段已排除。', 'Private fields such as contact details and internal notes are excluded.'],
  CHECK_FREE_TEXT: ['自动筛查可能漏掉自由文本中的私人信息。另存前请核对每张表。', 'Automated screening may miss private information in free text. Check each sheet before saving.'],
  CONTACTS_ANONYMIZED: ['联系人用人员序号替代姓名，同一人跨项目沿用序号。', 'Contact names are replaced by identifiers that stay the same across projects.'],
  CREATION_DATE_USED: ['未填项目日期时，使用创建日期判断是否纳入。', 'The creation date is used when project dates are missing.'],
  PROJECT_DATE_INVALID: ['日期无效的项目已排除。', 'Projects with invalid dates are excluded.'],
  PROJECTS_EXCLUDED: ['部分所选项目不在本年度范围内。', 'Some selected projects fall outside the selected year.'],
  REVIEW_EXTENDS_SCOPE: ['已勾选审查表。所选项目即使排期不在本年，只要有本年计划审查，也会纳入台账。',
    'With Reviews selected, a selected project is included if it has a review scheduled this year, even when its project dates fall outside the year.'],
  REVIEW_DATE_MISSING: ['没有有效计划日期的审查已排除。', 'Reviews without a valid scheduled date are excluded.'],
  REDACTED: ['部分单元格已隐去。', 'Some cells have been redacted.'],
}
const errors: Record<string, [string, string]> = {
  REPORT_TOO_LARGE: ['台账范围过大，请减少项目或工作表后重试。', 'The ledger is too large. Select fewer projects or sheets and try again.'],
  INVALID_INPUT: ['请核对年度、项目和工作表。', 'Check the year, projects and sheets.'],
  STALE_REVISION: ['工作台或审查记录已变化，请刷新后重新预览。', 'The workbench or review records changed. Refresh and preview again.'],
  STALE_SESSION: ['会话已过期，请重新打开工作台。', 'Your session has expired. Reopen the workbench.'],
  NOT_FOUND: ['范围内的项目或资料已不存在，请重新选择。', 'A project or record in scope is no longer available. Choose the scope again.'],
  IDENTITY_CHANGED: ['无法核实预览内容，请重新生成。', 'The preview could not be verified. Generate it again.'],
  OPERATION_CONFLICT: ['预览状态已变化，请重新生成。', 'The preview changed. Generate it again.'],
  REPORT_UNAVAILABLE: ['当前无法生成台账。', 'The ledger is currently unavailable.'],
  REPORT_EXPORT_INCOMPLETE: ['未能确认完整写入，请检查保存位置。', 'The write could not be confirmed. Check the destination.'],
  CANCELLED: ['已取消另存。', 'Save cancelled.'],
  TARGET_EXISTS: ['同名文件已存在，请换一个文件名。', 'A file with this name exists. Choose a different file name.'],
  READ_ONLY: ['当前工作台为只读。', 'This workbench is read-only.'],
}
const genericError: [string, string] = ['操作失败，请重试。', 'The operation failed. Try again.']

type PagerProps = { page: number; size: number; count: number; set: (page: number) => void; t: Translate }
function Pager({ page, size, count, set, t }: PagerProps) {
  if (count <= size) return null
  return <div className="annual-ledger-actions">
    <button type="button" className="hub-btn hub-btn--sm" disabled={!page} onClick={() => set(page - 1)}>{t('上一页', 'Previous page')}</button>
    <span aria-live="polite">{page * size + 1}–{Math.min(count, (page + 1) * size)} / {count}</span>
    <button type="button" className="hub-btn hub-btn--sm" disabled={(page + 1) * size >= count}
      onClick={() => set(page + 1)}>{t('下一页', 'Next page')}</button>
  </div>
}

function LedgerTables({ report, t }: { report: LedgerPreview; t: Translate }) {
  const [active, setActive] = useState<LedgerKind>(report.sheets[0]!.kind)
  const [rowPage, setRowPage] = useState(0)
  const sheet = report.sheets.find(item => item.kind === active)!
  return <>
    <div className="annual-ledger-actions" role="group" aria-label={t('预览工作表', 'Preview worksheets')}>
      {report.sheets.map(item => <button type="button" className="hub-btn" key={item.kind} aria-pressed={active === item.kind}
        onClick={() => { setActive(item.kind); setRowPage(0) }}>{t(...sheetLabels[item.kind])}</button>)}
      <p role="status">{t(`${sheet.count} 行 · ${sheet.columns.length} 列`,
        `${sheet.count} ${sheet.count === 1 ? 'row' : 'rows'} · ${sheet.columns.length} columns`)}</p>
    </div>
    <div className="annual-ledger-table" tabIndex={0} role="region" aria-label={t(...sheetLabels[sheet.kind])}>
      <table aria-label={sheet.name}>
        <thead><tr>{sheet.columns.map((column, index) => <th scope="col" key={index}>{column}</th>)}</tr></thead>
        <tbody>{sheet.rows.slice(rowPage * rowPageSize, (rowPage + 1) * rowPageSize).map((row, index) =>
          <tr key={index}>{row.map((cell, column) => <td key={column}>{cell}</td>)}</tr>)}</tbody>
      </table>
    </div>
    {!sheet.count && <p>{t('此工作表没有记录。', 'This worksheet has no records.')}</p>}
    <Pager page={rowPage} size={rowPageSize} count={sheet.count} set={setRowPage} t={t} />
  </>
}

export function AnnualLedger({ session, state, zh, busy, blocked, readOnly, verificationKey, refreshFailed, back, refresh, expired, stale }: Props) {
  const t: Translate = (cn, en) => zh ? cn : en
  const [year, setYear] = useState(() => String(new Date().getFullYear()))
  const [selected, setSelected] = useState(new Set<string>())
  const [included, setIncluded] = useState<LedgerKind[]>(['projects'])
  const [search, setSearch] = useState('')
  const [requestedProjectPage, setProjectPage] = useState(0)
  const [report, setReport] = useState<LedgerPreview>()
  const [registering, setRegistering] = useState(false)
  const [working, setWorking] = useState<'preview' | 'save'>()
  const [feedback, setFeedback] = useState<{ error?: string; file?: string; registered?: true }>()
  const pending = useRef(false)
  const generation = useRef(0)
  const operationId = useRef<string | undefined>(undefined)
  const heading = useRef<HTMLHeadingElement>(null)
  const previewHeading = useRef<HTMLHeadingElement>(null)
  const status = useRef<HTMLParagraphElement>(null)
  const titleId = useId()
  const projectLabel = zh ? '项目' : 'Project'
  const projectLabels = useMemo(() => versionLabels(state.projects.map(project => {
    const name = state.prefs.fieldLabels.name?.visibility === 'hidden' ? projectLabel : project.name || projectLabel
    const code = state.prefs.fieldLabels.code?.visibility === 'hidden' ? '' : project.code
    return { id: project.id, name: code ? `${name} · ${code}` : name }
  })), [state.projects, state.prefs.fieldLabels, projectLabel])
  const projectIdentities = useMemo(() => new Map(state.projects.map(project => [project.id, project.createdAt])), [state.projects])
  const verifiedProjects = useRef(projectIdentities)
  const needle = search.trim().toLocaleLowerCase()
  const matches = [...projectLabels].filter(([, label]) => label.toLocaleLowerCase().includes(needle))
  const lastProjectPage = Math.max(0, Math.ceil(matches.length / projectPageSize) - 1)
  const projectPage = Math.min(requestedProjectPage, lastProjectPage)
  const allSelected = matches.every(([id]) => selected.has(id))
  const bulkTooLarge = selected.size + matches.filter(([id]) => !selected.has(id)).length > maxProjects
  const validYear = /^\d{4}$/.test(year) && Number(year) >= 1900
  const locked = blocked || busy || !!working

  useLayoutEffect(() => {
    if (!registering) heading.current?.focus()
  }, [registering])
  useLayoutEffect(() => {
    setProjectPage(previous => Math.min(previous, lastProjectPage))
  }, [lastProjectPage])
  useLayoutEffect(() => {
    operationId.current = undefined
    pending.current = false
    setWorking(undefined)
    setReport(undefined)
    setFeedback(undefined)
    return () => { generation.current++ }
  }, [verificationKey, blocked])
  useLayoutEffect(() => {
    if (blocked) return
    const previous = verifiedProjects.current
    verifiedProjects.current = projectIdentities
    setSelected(selection => {
      const verified = [...selection].filter(id => projectIdentities.has(id) && projectIdentities.get(id) === previous.get(id))
      return verified.length === selection.size ? selection : new Set(verified)
    })
  }, [blocked, projectIdentities])
  useLayoutEffect(() => {
    if (registering) return
    const target = feedback ? status.current : report ? previewHeading.current : null
    target?.scrollIntoView?.({ block: feedback ? 'nearest' : 'start' })
    target?.focus({ preventScroll: true })
  }, [feedback, report, registering])

  function invalidate() {
    operationId.current = undefined
    setReport(undefined)
    setFeedback(undefined)
  }

  function toggleProject(id: string) {
    const next = new Set(selected)
    if (!next.delete(id)) next.add(id)
    setSelected(next)
    invalidate()
  }

  async function run(phase: 'preview' | 'save', work: (current: () => boolean) => Promise<void>) {
    if (locked || pending.current) return
    pending.current = true
    setWorking(phase)
    setFeedback(undefined)
    const captured = generation.current
    const current = () => captured === generation.current
    try {
      await runLedgerRequest(async () => { if (current()) await work(current) })
    } catch (error) {
      if (!current()) return
      const code = String(errorCode(error) ?? 'UNKNOWN')
      if (['STALE_REVISION', 'STALE_SESSION', 'OPERATION_CONFLICT', 'IDENTITY_CHANGED', 'NOT_FOUND'].includes(code)) invalidate()
      if (code === 'STALE_REVISION') stale()
      if (code === 'STALE_SESSION') expired()
      setFeedback({ error: code })
    } finally {
      if (current()) {
        pending.current = false
        setWorking(undefined)
      }
    }
  }

  function review() {
    if (locked || pending.current || !validYear || !selected.size || !included.length) return
    invalidate()
    void run('preview', async current => {
      const result = await previewAnnualLedger(session, {
        spaceId: state.spaceId, expectedRevision: state.revision, year: Number(year),
        projectIds: [...projectLabels.keys()].filter(id => selected.has(id)), sheets: ledgerKinds.filter(kind => included.includes(kind)),
      })
      if (current()) setReport(result)
    })
  }

  function save() {
    if (!report || readOnly || locked || pending.current) return
    void run('save', async current => {
      const file = await exportAnnualLedger(session, report.previewId, {
        spaceId: state.spaceId, expectedRevision: state.revision, operationId: operationId.current ??= crypto.randomUUID(),
      })
      if (current()) { invalidate(); setFeedback({ file }) }
    })
  }

  const errorText = feedback?.error ? t(...(Object.hasOwn(errors, feedback.error) ? errors[feedback.error]! : genericError)) : ''
  if (registering) return <AnnualReviewRegistration session={session} spaceId={state.spaceId} revision={state.revision}
    projects={projectLabels} initialProject={selected.size === 1 ? [...selected][0]! : projectLabels.size === 1 ? [...projectLabels.keys()][0]! : ''}
    projectIdentities={projectIdentities} verificationKey={verificationKey} blocked={blocked} refreshFailed={refreshFailed} refresh={refresh}
    zh={zh} busy={busy} readOnly={readOnly} cancel={() => setRegistering(false)} expired={expired}
    registered={({ projectId, scheduledDate }) => {
      invalidate()
      setRegistering(false)
      setYear(scheduledDate.slice(0, 4))
      setSelected(new Set([projectId]))
      setIncluded(['reviews'])
      setSearch('')
      setProjectPage(0)
      setFeedback({ registered: true })
    }} />

  return <section className="hub-page annual-ledger" aria-labelledby={titleId}>
    <header className="hub-topbar">
      <div className="hub-topbar-title-row">
        <button type="button" className="hub-btn hub-btn--ghost" disabled={working === 'save'} onClick={back}>
          <ArrowLeft size={16} />{t('返回项目列表', 'Back to projects')}
        </button>
        <h1 id={titleId} className="hub-title" ref={heading} tabIndex={-1}>{t('年度 Excel 台账', 'Annual Excel ledger')}</h1>
      </div>
      {!blocked && !readOnly && <button type="button" className="hub-btn" disabled={locked || !projectLabels.size}
        onClick={() => { if (!pending.current) setRegistering(true) }}>
        <Plus size={14} />{t('登记审查', 'Register review')}
      </button>}
    </header>
    {blocked ? <div className="annual-ledger-actions">
      <p role="alert">{t(...errors.STALE_REVISION!)}</p>
      {refreshFailed && <button type="button" className="hub-btn" onClick={refresh}>{t('刷新工作台', 'Refresh workbench')}</button>}
    </div> : <>
      <form className="annual-ledger-panel" onSubmit={event => { event.preventDefault(); review() }}>
        <fieldset className="annual-ledger-fields" disabled={locked}>
          <label className="annual-ledger-year">{t('年度', 'Year')}
            <input className="hub-input" type="number" min={1900} max={9999} value={year}
              onChange={event => { setYear(event.target.value); invalidate() }} />
          </label>
          <fieldset className="annual-ledger-fields">
            <legend>{t('工作表', 'Worksheets')}</legend>
            <div className="annual-ledger-actions">
              {ledgerKinds.map(kind => <label className="annual-ledger-check" key={kind}>
                <input type="checkbox" checked={included.includes(kind)} onChange={event => {
                  setIncluded(event.target.checked ? [...included, kind] : included.filter(item => item !== kind)); invalidate()
                }} />{t(...sheetLabels[kind])}
              </label>)}
            </div>
          </fieldset>
          <fieldset className="annual-ledger-fields">
            <legend>{t('项目范围', 'Project scope')}</legend>
            <label>{t('查找项目', 'Find projects')}<input type="search" className="hub-input" value={search}
              onChange={event => { setSearch(event.target.value); setProjectPage(0) }} /></label>
            <div className="annual-ledger-actions">
              <button type="button" className="hub-btn hub-btn--sm" disabled={allSelected || bulkTooLarge}
                onClick={() => { setSelected(new Set([...selected, ...matches.map(([id]) => id)])); invalidate() }}>
                {needle ? t('选择匹配项目', 'Select matching projects') : t('全选项目', 'Select all projects')}
              </button>
              <button type="button" className="hub-btn hub-btn--sm" disabled={!selected.size}
                onClick={() => { setSelected(new Set()); invalidate() }}>{t('清空选择', 'Clear selection')}</button>
              <p role="status">{t(`已选 ${selected.size} / ${projectLabels.size} 个项目`,
                `${selected.size} of ${projectLabels.size} projects selected`)}</p>
            </div>
            {bulkTooLarge && <p>{t('最多选择 1000 个项目。可缩小搜索范围后批量选择。', 'Select up to 1,000 projects. Narrow your search to select them together.')}</p>}
            {matches.length ? <div className="annual-ledger-projects">{matches
              .slice(projectPage * projectPageSize, (projectPage + 1) * projectPageSize)
              .map(([id, label]) => <label className="annual-ledger-check" key={id}>
                <input type="checkbox" checked={selected.has(id)} disabled={selected.size >= maxProjects && !selected.has(id)}
                  onChange={() => toggleProject(id)} /><span>{label}</span>
              </label>)}</div> : <p>{projectLabels.size ? t('没有匹配的项目。', 'No matching projects.')
                : readOnly ? t('当前空间没有项目。', 'This workspace has no projects.')
                  : t('新建项目后可登记审查。', 'Create a project to register a review.')}</p>}
            <Pager page={projectPage} size={projectPageSize} count={matches.length} set={setProjectPage} t={t} />
          </fieldset>
          <div className="annual-ledger-actions">
            <button type="submit" className="hub-btn hub-btn--primary" disabled={!validYear || !selected.size || !included.length}>
              {working === 'preview' ? t('正在生成预览…', 'Generating preview…') : t('生成预览', 'Generate preview')}
            </button>
          </div>
        </fieldset>
      </form>
      {feedback && <p className={errorText && feedback.error !== 'CANCELLED' ? 'annual-ledger-error' : ''} tabIndex={-1} ref={status}
        role={errorText && feedback.error !== 'CANCELLED' ? 'alert' : 'status'}>{errorText || (feedback.registered
          ? t('已登记审查。', 'Review registered.') : t('已另存 ', 'Saved ') + feedback.file)}</p>}
      {report && <section className="annual-ledger-panel" aria-label={t('台账预览', 'Ledger preview')}>
        <div className="annual-ledger-actions">
          <h2 ref={previewHeading} tabIndex={-1}>{t('台账预览', 'Ledger preview')}</h2>
          <p>{t(`${report.projectCount} 个项目`, `${report.projectCount} ${report.projectCount === 1 ? 'project' : 'projects'}`)}</p>
        </div>
        <ul className="annual-ledger-warnings" aria-label={t('隐私与范围', 'Privacy and scope')}>
          {[...new Set(['CHECK_FREE_TEXT', ...report.warnings])].filter(code => Object.hasOwn(warnings, code))
            .map(code => <li key={code}>{t(...warnings[code]!)}</li>)}
        </ul>
        <LedgerTables key={report.previewId} report={report} t={t} />
        <div className="annual-ledger-actions">
          {readOnly ? <p>{t(...errors.READ_ONLY!)}</p> : <button type="button" className="hub-btn hub-btn--primary" disabled={locked} onClick={save}>
            <Download size={14} />{working === 'save' ? t('正在另存…', 'Saving…') : t('另存 XLSX', 'Save XLSX')}
          </button>}
        </div>
      </section>}
    </>}
  </section>
}
