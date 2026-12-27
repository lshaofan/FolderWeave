import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { ArrowLeft, Save } from 'lucide-react'
import { errorCode } from '../bridge/errors'
import type { HubState } from '../bridge/hub'
import {
  exportProjectTemplate, prepareProjectTemplate, previewProjectTemplate,
  type ProjectTemplatePlan, type TemplatePreview, type TemplateSlot, type TemplateSummary,
} from '../bridge/hubProjectTemplate'
import { versionLabels } from './versions/useVisibleVersions'
import './projectTemplate.css'

type PageProps = {
  session: string
  state: HubState
  zh: boolean
  busy: boolean
  readOnly: boolean
  blocked: boolean
  back: () => void
  expired: () => void
  stale: () => void
  generate: (previewId: string) => Promise<boolean>
}
type Translate = (zh: string, en: string) => string
type Mappings = ReadonlyMap<string, string>
type Phase = 'prepare' | 'preview' | 'export' | 'apply'
const packageBytes = 2 * 1024 * 1024

export const templateConflict = ['工作台已变化，请重新预览排期。', 'The workspace changed. Preview the schedule again.'] as const
const messages: Record<string, readonly [string, string]> = {
  STRUCTURE_ONLY: ['请核对所有保留文字。自动筛查可能漏掉敏感信息。', 'Check all retained text. Automated screening may miss sensitive information.'],
  UNASSIGNED_ROLES: ['部分角色未指派联系人。', 'Some roles have no contact assigned.'],
  UNBOUND_REFERENCES: ['部分资料位置未绑定本地资料。', 'Some reference slots have no local item selected.'],
  REFERENCE_REVIEW_REQUIRED: ['请核实所选资料的现行状态。', 'Verify that the selected references are current.'],
  SCHEDULE_CONFLICT: ['前置任务的截止日期晚于后继任务的开始日期。', 'A predecessor ends after its successor starts.'],
  PROJECT_NAME_EXISTS: ['已经有同名项目。', 'A project with this name already exists.'],
  PROJECT_CODE_EXISTS: ['项目编号已使用。', 'This project code is already in use.'],
  DUPLICATE_ASSIGNMENT: ['同一联系人重复匹配了同名角色，请调整角色映射。', 'Roles with the same name map to the same contact. Adjust the role mapping.'],
  IDENTITY_CHANGED: ['模板回执不完整或已变化，请重新预览。', 'The template response is incomplete or has changed. Preview it again.'],
  TEMPLATE_CONFLICT: templateConflict,
  INVALID_INPUT: ['模板结构或输入有误。请核对重复目录、文件名和日期。', 'Check the template and entries for duplicate folders, invalid names or dates.'],
  UNSUPPORTED_VERSION: ['模板包版本不兼容。', 'This template package version is unsupported.'],
  TEMPLATE_TOO_LARGE: ['模板包超过 2 MiB。', 'The template package exceeds 2 MiB.'],
  BAD_FILE: ['请选择有效的 UTF-8 .fwtemplate 文件。', 'Select a valid UTF-8 .fwtemplate file.'],
  TARGET_EXISTS: ['同名文件已存在，请选择其他保存位置。', 'A file with this name already exists. Choose another destination.'],
  TEMPLATE_EXPORT_INCOMPLETE: ['未能确认模板已完整写入，请检查目标位置。', 'The template write could not be confirmed. Check the destination.'],
  ACCESS_DENIED: ['所选位置无法写入，请另选位置。', 'Could not write to the selected location. Choose another destination.'],
  READ_ONLY: ['当前工作台为只读。', 'This workspace is read-only.'],
  STALE_REVISION: templateConflict,
  NOT_FOUND: ['模板的来源或映射对象已失效。', 'The source or a mapped item is no longer available.'],
  APPLY_FAILED: ['未能生成项目。请重新预览后重试。', 'Project creation could not complete. Preview again before retrying.'],
}
const translate = (zh: boolean): Translate => (cn, en) => zh ? cn : en

function readPackage(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    const invalid = () => reject({ code: 'BAD_FILE' })
    reader.onerror = reader.onabort = invalid
    reader.onload = () => {
      if (!(reader.result instanceof ArrayBuffer)) return invalid()
      try {
        resolve(new TextDecoder('utf-8', { fatal: true }).decode(reader.result))
      } catch {
        invalid()
      }
    }
    reader.readAsArrayBuffer(file)
  })
}

function TemplatePage({ heading, t, back, locked, children }: {
  heading: string; t: Translate; back: () => void; locked?: boolean; children: ReactNode
}) {
  const title = useRef<HTMLHeadingElement>(null)
  useLayoutEffect(() => { title.current?.focus() }, [heading])
  return <section className="hub-page project-template">
    <header className="hub-topbar">
      <div className="hub-topbar-left">
        <button type="button" className="hub-btn hub-btn--ghost" disabled={locked} onClick={back}>
          <ArrowLeft size={16} />{t('返回', 'Back')}
        </button>
        <h1 className="hub-title" tabIndex={-1} ref={title}>{heading}</h1>
      </div>
    </header>
    {children}
  </section>
}

function PlanContents({ plan, canvas, additionalTexts, t }: {
  plan: ProjectTemplatePlan; canvas?: string[]; additionalTexts?: string[]; t: Translate
}) {
  const groups: [string, string[]][] = [
    [t('目录', 'Folders'), plan.directories],
    [t('项目阶段', 'Stages'), plan.stages],
    [t('画布节点', 'Canvas nodes'), canvas ?? []],
    [t('角色', 'Roles'), plan.roles],
    [t('资料', 'References'), plan.references],
    [t('审查', 'Reviews'), plan.reviews],
    [t('分类规则', 'Classification rules'), plan.rules],
    [t('字段', 'Fields'), plan.fields],
    [t('其他保留文字', 'Other retained text'), additionalTexts ?? []],
  ]
  const listed = groups.filter(([, items]) => items.length > 0)
  return listed.length ? <div className="template-groups">
    {listed.map(([name, items]) => <section key={name}>
      <h3>{name}</h3>
      <ul>{items.map((item, index) => <li key={index}>{item}</li>)}</ul>
    </section>)}
  </div> : <p>{t('没有待用结构。', 'No structure is pending.')}</p>
}

export function SavedTemplatePlan({ plan, zh, back }: { plan: ProjectTemplatePlan; zh: boolean; back: () => void }) {
  const t = translate(zh)
  return <TemplatePage heading={t('模板计划', 'Template plan')} t={t} back={back}>
    <div className="template-section">
      <h2>{t('待用结构', 'Reusable structure')}</h2>
      <p>{t('目录、审查与分类规则保留在计划中，需到相应功能手动处理。', 'Folders, reviews and classification rules are kept here for manual use.')}</p>
      <PlanContents plan={plan} t={t} />
    </div>
  </TemplatePage>
}

function PackageContents({ summary, t }: { summary: TemplateSummary; t: Translate }) {
  const owner = summary.ownerRole === null ? undefined : slotLabels(summary.roles).get(summary.ownerRole)
  return <>
    <dl className="template-package-properties">
      <div><dt>{t('项目类型', 'Project type')}</dt><dd>{summary.projectType}</dd></div>
      <div><dt>{t('模板负责人角色', 'Template owner role')}</dt>
        <dd>{owner ?? t('未设置', 'None set')}</dd></div>
    </dl>
    <PlanContents plan={{
      ...summary,
      roles: summary.roles.map(slot => slot.label),
      references: summary.references.map(slot => slot.label),
    }} canvas={summary.canvasTitles} additionalTexts={summary.additionalTexts} t={t} />
    {summary.tasks.length > 0 && <section className="template-task-list">
      <h3>{t('任务与子任务', 'Tasks and subtasks')}</h3>
      <ul>{summary.tasks.map(task => <li key={task.id}>
        {task.title}
        {task.subtasks.length > 0 && <ul aria-label={t('子任务', 'Subtasks')}>
          {task.subtasks.map((title, index) => <li key={index}>{title}</li>)}
        </ul>}
      </li>)}</ul>
    </section>}
  </>
}

function SlotChoices({ slots, options, values, change, t }: {
  slots: TemplateSlot[]
  options: Map<string, string>
  values: Mappings
  change: (id: string, value: string) => void
  t: Translate
}) {
  const labels = slotLabels(slots)
  return slots.map(slot => <label key={slot.id}>
    <span>{labels.get(slot.id)}</span>
    <select className="hub-select" value={values.get(slot.id) ?? ''} onChange={event => change(slot.id, event.target.value)}>
      <option value="">{t('暂不绑定', 'Leave unmapped')}</option>
      {[...options].map(([id, label]) => <option key={id} value={id}>{label}</option>)}
    </select>
  </label>)
}

function slotLabels(slots: TemplateSlot[]) {
  return versionLabels(slots.map(({ id, label }) => ({ id, name: label })))
}

function BindingPreview({ summary, roles, references, t }: {
  summary: TemplateSummary
  roles: Mappings
  references: Mappings
  t: Translate
}) {
  const sections: [string, TemplateSlot[], Mappings][] = [
    [t('角色', 'Roles'), summary.roles.filter(role => role.id !== summary.ownerRole), roles],
    [t('资料', 'References'), summary.references, references],
  ]
  const ownerName = summary.ownerRole === null ? undefined : roles.get(summary.ownerRole)
  return <section aria-label={t('绑定预览', 'Mapping preview')} className="template-groups template-bindings">
    <dl className="template-owner">
      <dt>{t('实际项目负责人', 'Project owner')}</dt>
      <dd>{ownerName ?? t('未指派', 'Unassigned')}</dd>
    </dl>
    {sections.filter(([, slots]) => slots.length).map(([group, slots, mappings]) => {
      const labels = slotLabels(slots)
      return <div key={group}>
        <h3>{group}</h3>
        <dl>{slots.map(({ id }) => <div key={id}>
          <dt>{labels.get(id)}</dt>
          <dd>{mappings.get(id) ?? t('暂不绑定', 'Leave unmapped')}</dd>
        </div>)}</dl>
      </div>
    })}
  </section>
}

function visibleMappings(mappings: Mappings, choices: Mappings): Mappings {
  return new Map([...mappings].flatMap(([id, value]) => {
    const label = choices.get(value)
    return label ? [[id, label]] : []
  }))
}

function focusResult(element: HTMLElement | null) {
  element?.scrollIntoView?.({ block: 'start', inline: 'nearest' })
  element?.focus({ preventScroll: true })
}

function ScheduleTable({ result, contacts, t }: { result: TemplatePreview; contacts: Mappings; t: Translate }) {
  const titles = versionLabels(result.tasks.map(row => ({ id: row.id, name: row.title })))
  if (!result.tasks.length) return <p>{t('模板没有预设任务。', 'The template has no tasks.')}</p>
  return <div className="template-table-wrap" tabIndex={0} role="region" aria-label={t('排期任务', 'Scheduled tasks')}>
    <table>
      <thead><tr>
        <th scope="col">{t('任务', 'Task')}</th>
        <th scope="col">{t('开始日期', 'Start date')}</th>
        <th scope="col">{t('截止日期', 'Due date')}</th>
        <th scope="col">{t('前置任务', 'Predecessors')}</th>
        <th scope="col">{t('指派给', 'Assigned to')}</th>
      </tr></thead>
      <tbody>{result.tasks.map(row => <tr key={row.id}>
        <th scope="row">{titles.get(row.id)}{row.milestone && <small>{t('里程碑', 'Milestone')}</small>}</th>
        <td>{row.startDate ?? '—'}</td>
        <td>{row.dueDate ?? '—'}</td>
        <td>{row.dependencies.map(id => titles.get(id) ?? t('未知任务', 'Unknown task')).join(t('、', ', ')) || '—'}</td>
        <td>{row.roleId ? contacts.get(row.roleId) ?? t('未指派', 'Unassigned') : '—'}</td>
      </tr>)}</tbody>
    </table>
  </div>
}

export function ProjectTemplate({ session, state, zh, busy, readOnly, blocked, back, expired, stale, generate }: PageProps) {
  const t = translate(zh)
  const [mode, setMode] = useState<'use' | 'extract'>('use')
  const [projectId, setProjectId] = useState(state.projects.length === 1 ? state.projects[0]!.id : '')
  const [templateName, setTemplateName] = useState('')
  const [fileName, setFileName] = useState('')
  const [summary, setSummary] = useState<TemplateSummary>()
  const [name, setName] = useState('')
  const [code, setCode] = useState('')
  const [startDate, setStartDate] = useState('')
  const [roleMappings, setRoleMappings] = useState<Mappings>(() => new Map())
  const [referenceMappings, setReferenceMappings] = useState<Mappings>(() => new Map())
  const [result, setResult] = useState<TemplatePreview>()
  const [phase, setPhase] = useState<Phase>()
  const [failure, setFailure] = useState('')
  const [saved, setSaved] = useState('')
  const [cancelled, setCancelled] = useState(false)
  const request = useRef<symbol | null>(null)
  const exportOperation = useRef<string | undefined>(undefined)
  const reviewTitle = useRef<HTMLHeadingElement>(null)
  const feedback = useRef<HTMLParagraphElement>(null)
  const scope = { spaceId: state.spaceId, expectedRevision: state.revision }
  const locked = busy || blocked || !!phase
  const extraction = mode === 'extract'

  const projects = useMemo(() => versionLabels(state.projects), [state.projects])
  const contacts = useMemo(() => versionLabels(state.contacts.map(({ id, name, org }) =>
    ({ id, name: org?.trim() ? `${name} · ${org.trim()}` : name }))), [state.contacts])
  const references = useMemo(() => versionLabels(state.libraryItems.map(item => ({ id: item.id, name: item.title }))), [state.libraryItems])
  const ownerRoleId = summary?.ownerRole
  const ownerRole = summary?.roles.find(role => role.id === ownerRoleId)
  const otherRoles = summary?.roles.filter(role => role.id !== ownerRoleId) ?? []
  const roleNames = visibleMappings(roleMappings, contacts)
  const referenceNames = visibleMappings(referenceMappings, references)
  const display = (key: string, fallback: string) => Object.hasOwn(messages, key) ? t(...messages[key]!) : fallback

  useLayoutEffect(() => () => { request.current = null }, [])
  useLayoutEffect(() => {
    if (failure || saved || cancelled) focusResult(feedback.current)
    else if (result) focusResult(reviewTitle.current)
  }, [result, failure, saved, cancelled])

  function clearReview() {
    setResult(undefined)
    setFailure('')
  }
  function mapRole(id: string, value: string) {
    setRoleMappings(previous => updateMapping(previous, id, value))
    clearReview()
  }
  function clearTemplate() {
    setSummary(undefined)
    setFileName('')
    setSaved('')
    setCancelled(false)
    exportOperation.current = undefined
    setRoleMappings(new Map())
    setReferenceMappings(new Map())
    clearReview()
  }
  function switchMode(next: typeof mode) {
    if (mode === next) return
    clearTemplate()
    setMode(next)
  }
  async function run(next: Phase, work: (isCurrent: () => boolean) => Promise<void>) {
    if (locked || request.current) return
    const ticket = Symbol()
    const isCurrent = () => request.current === ticket
    request.current = ticket
    setFailure('')
    setSaved('')
    setCancelled(false)
    setPhase(next)
    try {
      await work(isCurrent)
    } catch (cause) {
      if (!isCurrent()) return
      const error = String(errorCode(cause) ?? 'UNKNOWN')
      if (error === 'CANCELLED' && next === 'export') setCancelled(true)
      else if (error !== 'CANCELLED') setFailure(error)
      if (error === 'STALE_SESSION') expired()
      if (error === 'STALE_REVISION' || error === 'OPERATION_CONFLICT') stale()
    } finally {
      if (isCurrent()) {
        request.current = null
        setPhase(undefined)
      }
    }
  }

  function choose(file: File) {
    if (locked) return
    clearTemplate()
    if (!file.size || !/^[^/\\]+\.fwtemplate$/i.test(file.name)) {
      setFailure('BAD_FILE')
      return
    }
    if (file.size > packageBytes) {
      setFailure('TEMPLATE_TOO_LARGE')
      return
    }
    setFileName(file.name)
    void run('prepare', async current => {
      const text = await readPackage(file)
      if (!current()) return
      const loaded = await prepareProjectTemplate(session, scope, { kind: 'package', text })
      if (current()) setSummary(loaded)
    })
  }

  return <TemplatePage heading={t('项目模板', 'Project templates')} t={t} back={back}
    locked={phase === 'apply' || phase === 'export'}>
    <div className="template-actions" role="group" aria-label={t('模板操作', 'Template actions')}>
      <button type="button" className="hub-btn" disabled={locked} aria-pressed={!extraction} onClick={() => switchMode('use')}>
        {t('使用模板', 'Use a template')}
      </button>
      <button type="button" className="hub-btn" disabled={locked} aria-pressed={extraction} onClick={() => switchMode('extract')}>
        {t('提取模板', 'Extract a template')}
      </button>
    </div>

    <div className="template-section">
      {extraction ? <>
        <div className="template-fields">
          <label>
            <span>{t('来源项目', 'Source project')}</span>
            <select className="hub-select" value={projectId} disabled={locked} onChange={event => { setProjectId(event.target.value); clearTemplate() }}>
              <option value="">{projects.size ? t('请选择项目', 'Choose a project') : t('暂无可提取的项目', 'No source projects')}</option>
              {[...projects].map(([id, label]) => <option key={id} value={id}>{label}</option>)}
            </select>
          </label>
          <label>
            <span>{t('模板名称', 'Template name')}</span>
            <input className="hub-input" value={templateName} maxLength={512} disabled={locked}
              onChange={event => { setTemplateName(event.target.value); clearTemplate() }} />
          </label>
        </div>
        <div className="template-actions">
          <button type="button" className="hub-btn hub-btn--primary" disabled={locked || !projects.has(projectId) || !templateName.trim()}
            onClick={() => {
              clearTemplate()
              void run('prepare', async current => {
                const loaded = await prepareProjectTemplate(session, scope,
                  { kind: 'project', projectId, name: templateName.trim() })
                if (current()) setSummary(loaded)
              })
            }}>{t('预览提取内容', 'Preview extraction')}</button>
        </div>
      </> : <div className="template-actions">
        <label className="hub-btn template-file">
          {t('选择本地模板包', 'Choose a local template')}
          <input type="file" accept=".fwtemplate" disabled={locked}
            onChange={event => {
              const file = event.currentTarget.files?.[0]
              event.currentTarget.value = ''
              if (file) choose(file)
            }} />
        </label>
        <span>{fileName || '.fwtemplate'}</span>
      </div>}
      {phase === 'prepare' && <p role="status">{t('正在检查模板…', 'Checking template…')}</p>}
    </div>

    {summary && <>
      <div className="template-section">
        <h2>{summary.name}</h2>
        {summary.warnings.map(warning => <p key={warning}>{display(warning, t('模板有待核对的内容。', 'Review the template contents.'))}</p>)}
        <PackageContents summary={summary} t={t} />
        {extraction && <div className="template-actions">
          <button type="button" className="hub-btn" disabled={locked} onClick={() => { setSaved(''); setCancelled(false); setFailure(''); setMode('use') }}>
            {t('使用此模板', 'Use this template')}
          </button>
          <button type="button" className="hub-btn hub-btn--primary" disabled={locked || readOnly}
            onClick={() => void run('export', async current => {
              exportOperation.current ??= crypto.randomUUID()
              const file = await exportProjectTemplate(session, summary.templateId, { ...scope, operationId: exportOperation.current })
              if (current()) {
                exportOperation.current = undefined
                setSaved(file)
              }
            })}><Save size={15} />{t('另存模板包', 'Save template package')}</button>
          {readOnly && <p>{t('当前工作台为只读。', 'This workspace is read-only.')}</p>}
        </div>}
      </div>

      {!extraction && summary && <div className="template-section">
        <h2>{t('新项目', 'New project')}</h2>
        <fieldset className="template-fields" disabled={locked}>
          <label><span>{t('项目名称', 'Project name')}</span>
            <input className="hub-input" value={name} maxLength={256}
              onChange={event => { setName(event.target.value); clearReview() }} />
          </label>
          <label><span>{t('项目编号', 'Project code')}</span>
            <input className="hub-input" value={code} maxLength={128}
              onChange={event => { setCode(event.target.value); clearReview() }} />
          </label>
          <label><span>{t('开始日期', 'Start date')}</span>
            <input className="hub-input" type="date" value={startDate}
              onChange={event => { setStartDate(event.target.value); clearReview() }} />
          </label>
        </fieldset>
        {ownerRole && <fieldset className="template-fields" disabled={locked}>
          <legend>{t('项目负责人指派', 'Project owner assignment')}</legend>
          <SlotChoices slots={[{ id: ownerRole.id, label: t('负责人联系人', 'Project owner contact') }]}
            options={contacts} values={roleMappings} t={t} change={mapRole} />
        </fieldset>}
        {otherRoles.length > 0 && <fieldset className="template-fields" disabled={locked}>
          <legend>{t('其他角色映射', 'Other role mapping')}</legend>
          <SlotChoices slots={otherRoles} options={contacts} values={roleMappings} t={t} change={mapRole} />
        </fieldset>}
        {summary.references.length > 0 && <fieldset className="template-fields" disabled={locked}>
          <legend>{t('资料映射', 'Reference mapping')}</legend>
          <SlotChoices slots={summary.references} options={references} values={referenceMappings} t={t}
            change={(id, value) => {
              setReferenceMappings(previous => updateMapping(previous, id, value))
              clearReview()
            }} />
        </fieldset>}
        <div className="template-actions">
          <button type="button" className="hub-btn hub-btn--primary" disabled={locked || !name.trim() || !startDate}
            onClick={() => {
              clearReview()
              void run('preview', async current => {
                const reviewed = await previewProjectTemplate(session, {
                  ...scope, templateId: summary.templateId, name: name.trim(), code: code.trim(),
                  startDate, roleMappings: Object.fromEntries(roleMappings), referenceMappings: Object.fromEntries(referenceMappings),
                })
                if (current()) setResult(reviewed)
              })
            }}>{t('预览排期与冲突', 'Review schedule and conflicts')}</button>
          {phase === 'preview' && <p role="status">{t('正在预览…', 'Preparing preview…')}</p>}
        </div>
      </div>}
    </>}

    {!extraction && summary && <div className="template-section">
      {result && <>
        <h2 ref={reviewTitle} tabIndex={-1}>{t('排期预览', 'Schedule preview')}</h2>
        <p>{result.startDate}{result.dueDate && ` → ${result.dueDate}`}</p>
        {result.conflicts.map(conflict => <p className="template-error" role="alert" key={conflict}>
          {display(conflict, t('预检发现冲突，请核对后重新预览。', 'Resolve the conflict and preview the schedule again.'))}
        </p>)}
        {result.warnings.map(warning => <p key={warning}>{display(warning, t('预检有待核对的内容。', 'Review the preview warnings.'))}</p>)}
        <ScheduleTable result={result} contacts={roleNames} t={t} />
        <BindingPreview summary={summary} roles={roleNames} references={referenceNames} t={t} />
        <p>{t('生成时写入项目、画布和待办。目录、审查与规则留在模板计划中。', 'Creates the project, canvas and tasks. Folders, reviews and rules remain in the template plan.')}</p>
      </>}
      <div className="template-actions">
        <button type="button" className="hub-btn hub-btn--primary" disabled={locked || readOnly || !result || !!result.conflicts.length}
          onClick={() => {
            if (!result || result.conflicts.length || readOnly) return
            void run('apply', async current => {
              if (!await generate(result.previewId) && current()) {
                setResult(undefined)
                setFailure('APPLY_FAILED')
              }
            })
          }}>{t('生成项目', 'Create project')}</button>
        {phase === 'apply' && <p role="status">{t('正在生成项目…', 'Creating project…')}</p>}
        {readOnly && <p>{t('当前工作台为只读。', 'This workspace is read-only.')}</p>}
      </div>
    </div>}
    {phase === 'export' && <p role="status">{t('正在另存模板包…', 'Saving template package…')}</p>}
    {failure && <p className="template-error" role="alert" tabIndex={-1} ref={feedback}>
      {display(failure, t('操作失败，请重试。', 'The operation failed. Try again.'))}
    </p>}
    {saved && <p role="status" tabIndex={-1} ref={feedback}>{t('已另存', 'Saved')} · {saved}</p>}
    {cancelled && <p role="status" tabIndex={-1} ref={feedback}>{t('已取消另存。', 'Saving cancelled.')}</p>}
  </TemplatePage>
}

function updateMapping(values: Mappings, id: string, value: string) {
  const next = new Map(values)
  if (value) next.set(id, value)
  else next.delete(id)
  return next
}
