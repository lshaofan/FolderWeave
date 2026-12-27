import { useLayoutEffect, useRef } from 'react'
import type { HandoffItemKind, HandoffKind, HandoffPreview } from '../../bridge/hubHandoff'
import type { HubState } from '../../bridge/hub'

export type Translate = (cn: string, en: string) => string
const itemLabels: Record<HandoffItemKind, [string, string]> = {
  task: ['任务', 'Task'], project: ['项目', 'Project'], knowledge: ['知识', 'Knowledge'], library: ['规范卡', 'Standard card'],
}
const kinds: Record<HandoffKind, [string, string]> = { full: ['完整包', 'Full package'], delta: ['增量包', 'Incremental package'], receipt: ['回执包', 'Receipt package'] }
const changes: Record<string, [string, string]> = {
  added: ['新增', 'Added'], changed: ['变更', 'Changed'], removed: ['从包中移出', 'Removed from package'],
  conflict: ['冲突', 'Conflict'], unchanged: ['相同', 'Unchanged'],
}
const warnings: Record<string, [string, string]> = {
  NOT_AUTHENTICATED: ['摘要用于校验内容完整性，无法认证来源。请另行核实交接对象。', 'The checksum verifies integrity. Verify the sender separately.'],
  CHECK_ATTACHMENTS: ['请核对附件名称和内容，再决定是否交接。', 'Check attachment names and contents before proceeding.'],
  LOCAL_ITEMS_RETAINED: ['增量包移出的条目会保留在接收方本地。', 'Recipients keep local items removed from an incremental package.'],
  NO_CHANGES: ['所选范围与基线相同，无可保存的变更。', 'There are no changes from the selected baseline.'],
  UNMAPPED_ROLES: ['部分角色未映射，将保持未指派。', 'Unmapped roles will remain unassigned.'],
}
const errors: Record<string, [string, string]> = {
  BAD_FILE: ['请选择有效的 UTF-8 .fwhandoff 文件。', 'Choose a valid UTF-8 .fwhandoff file.'],
  HANDOFF_LIMIT: ['文件或数量超出交接上限。单个包最多 24 MiB。', 'The file or selection exceeds the limits. A package may be up to 24 MiB.'],
  HANDOFF_RESTRICTED: ['所选内容包含限制外发、无法核实或不受支持的资料，请调整范围。', 'Some selected material is restricted, unverified or unsupported. Adjust the scope.'],
  HANDOFF_VERSION: ['交接包版本不兼容。', 'The package version is unsupported.'],
  HANDOFF_CHECKSUM: ['交接包摘要不符，请重新取得原文件。', 'The package checksum does not match. Obtain the original file again.'],
  HANDOFF_BASE_MISMATCH: ['增量或回执的基线不匹配，请核对交接记录。', 'The incremental package or receipt does not match the baseline. Check handoff history.'],
  HANDOFF_CONFLICT: ['存在冲突，请核对预览并确认保留双方。', 'Review the conflicts and confirm that both copies should be kept.'],
  HANDOFF_OUTPUT_UNRECORDED: ['文件可能已另存。请在交接记录中核对，并重选保存的原包补记发送记录。',
    'The file may have been saved. Check handoff history and select the original saved package to restore the send record.'],
  HANDOFF_RECOVERY_PACKAGE_MISMATCH: ['所选文件与待核记录不匹配，请重选该记录的原包。', 'This file does not match the selected record. Choose its original package.'],
  HANDOFF_STAGING_REMAINS: ['发现异常的本机交接暂存件。已暂停继续写入，请先核对本机私有目录。',
    'Unexpected handoff staging files remain. Check the local private directory before attempting another write.'],
  NOT_FINAL: ['所选附件不是定稿，请移除后重新预检。', 'A selected attachment is not a final version. Remove it and check again.'],
  VERSION_CONFLICT: ['所选附件的版本状态冲突，请核实后重新预检。', 'A selected attachment has conflicting versions. Verify it and check again.'],
  REPORT_EXPORT_INCOMPLETE: ['无法确认文件已完整另存，请核对保存位置。', 'The save could not be verified. Check the destination.'],
  CANCELLED: ['已取消另存。', 'Save cancelled.'],
  TARGET_EXISTS: ['同名文件已存在，请选用其他文件名。', 'A file with that name exists. Choose a different name.'],
  INVALID_INPUT: ['交接范围或文件格式有误，请核对后重试。', 'Check the handoff scope or file format and try again.'],
  STALE_REVISION: ['工作台已变化，请刷新后重新预检。', 'The workbench changed. Refresh and preview again.'],
  STALE_SESSION: ['工作台会话已过期。', 'The workbench session has expired.'],
  IDENTITY_CHANGED: ['无法核实交接结果，请重试。', 'The handoff result could not be verified. Try again.'],
  OPERATION_CONFLICT: ['这次操作与现有记录冲突，请刷新后核对交接记录。', 'This operation conflicts with an existing record. Refresh and check handoff history.'],
  NOT_FOUND: ['所选对象已失效，请重新选择。', 'The selected item is unavailable. Choose it again.'],
  ACCESS_DENIED: ['当前无法访问所选资料或保存位置。', 'The selected material or destination is unavailable.'],
  READ_ONLY: ['当前工作台为只读。', 'This workbench is read-only.'],
  REFRESH_NEEDED: ['操作已完成，暂时无法刷新工作台。', 'The operation completed, but the workbench could not refresh.'],
}
export function handoffError(code: string, t: Translate) {
  return Object.hasOwn(errors, code) ? t(...errors[code]!) : t('交接操作未能确认，请重试。', 'The handoff could not be confirmed. Try again.')
}
export const packageName = (id: string) => id.length > 8 ? id.slice(0, 8) : id
export const handoffKind = (kind: HandoffKind, t: Translate) => t(...kinds[kind])
export const handoffItemKind = (kind: HandoffItemKind, t: Translate) => t(...itemLabels[kind])
export function shortHandoffId(id: string, ids: string[]) {
  const suffix = id.slice(-8)
  return ids.some(other => other !== id && other.endsWith(suffix)) ? id : suffix
}

export function handoffProjectLabel(state: HubState, id: string, t: Translate) {
  const project = state.projects.find(item => item.id === id)
  if (!project) return t('本机项目不可用', 'Local project unavailable')
  const suffix = shortHandoffId(id, state.projects.map(item => item.id))
  if (state.prefs.fieldLabels.name?.visibility === 'hidden') return `${t('项目', 'Project')} #${suffix}`
  return state.projects.some(item => item.id !== id && item.name === project.name) ? `${project.name} #${suffix}` : project.name
}

export function HandoffContents({ data, t, state, receiving }: { data: HandoffPreview; t: Translate; state: HubState; receiving: boolean }) {
  const heading = useRef<HTMLHeadingElement>(null)
  useLayoutEffect(() => {
    heading.current?.scrollIntoView?.({ block: 'start' })
    heading.current?.focus({ preventScroll: true })
  }, [data.previewId])
  const titleCounts = new Map<string, number>()
  for (const item of data.items) titleCounts.set(item.title, (titleCounts.get(item.title) ?? 0) + 1)
  const itemKeys = data.items.map(item => item.key)
  const taskIds = data.items.flatMap(item => item.localTaskId ? [item.localTaskId] : [])
  const sourceProjects = new Map(data.items.filter(item => item.kind === 'project').map(item => [item.key, item]))
  return <>
    <h2 ref={heading} tabIndex={-1}>{data.recoverExport ? t('补记发送预览', 'Restore send record') : t('交接预览', 'Handoff preview')}</h2>
    <p>{handoffKind(data.kind, t)} · {packageName(data.packageId)} · {t(`${data.items.length} 项`, `${data.items.length} ${data.items.length === 1 ? 'item' : 'items'}`)}</p>
    {data.recoverExport && <p>{t('确认后只补记本机发送记录。已另存的包可用于增量基线或接收回执。',
      'Confirmation restores the local send record only. The original saved package can then be used for incremental handoffs or receipts.')}</p>}
    {data.basePackageId && <p>{t('基线', 'Baseline')} · {packageName(data.basePackageId)}</p>}
    {data.receiptFor && <p>{t('对应交接包', 'Receipt for')} · {packageName(data.receiptFor)}</p>}
    <ul className="handoff-warnings">{[...new Set(['NOT_AUTHENTICATED', ...data.warnings])]
      .filter(code => Object.hasOwn(warnings, code)).map(code => <li key={code}>{t(...warnings[code]!)}</li>)}</ul>
    {data.alreadyImported && <p role="status">{t('此包已接收。', 'This package has already been received.')}</p>}
    {receiving && data.kind === 'delta' && data.items.some(item => item.kind === 'task' && item.change !== 'removed') && <p>
      {t('增量默认沿用基线中已核实的本机映射。变更项目或负责人时，请核对冲突并保留双方。',
        'Incremental handoffs keep verified local baseline mappings by default. Check conflicts and keep both copies when changing a project or assignee.')}
    </p>}
    {!!data.items.length && <ul className="handoff-items">{data.items.map(item => {
      const assignee = item.localAssigneeId ? state.contacts.find(contact => contact.id === item.localAssigneeId) : undefined
      const ambiguous = !item.title || (titleCounts.get(item.title) ?? 0) > 1
      const withheld = item.change === 'removed' && !item.title
      const shortKey = shortHandoffId(item.key, itemKeys)
      const sourceProject = item.sourceProjectKey ? sourceProjects.get(item.sourceProjectKey) : undefined
      return <li key={item.key}>
        <strong>{item.title || handoffItemKind(item.kind, t)}</strong>
        <span className="hub-subtitle">{handoffItemKind(item.kind, t)} · {Object.hasOwn(changes, item.change) ? t(...changes[item.change]!) : t('记录', 'Entry')}</span>
        {ambiguous && <p>{t('交接条目', 'Handoff entry')} · #{shortKey}</p>}
        {!withheld && item.localTaskId && <p>{receiving && item.change === 'conflict' ? t('保留本机任务', 'Local task to keep')
          : t('本机任务', 'Local task')} · #{shortHandoffId(item.localTaskId, taskIds)}</p>}
        {!withheld && item.localProjectId && <p>{t('本机项目', 'Local project')} · {handoffProjectLabel(state, item.localProjectId, t)}</p>}
        {sourceProject && <p>{t('包内项目', 'Project in package')} · {sourceProject.title || t('项目', 'Project')}
          {' · #'}{shortHandoffId(sourceProject.key, itemKeys)}</p>}
        {receiving && item.kind === 'task' && item.change !== 'removed' && <p>{t('本机负责人', 'Local assignee')} · {assignee
          ? [assignee.name, assignee.org].filter(Boolean).join(' · ') : t('未指派', 'Unassigned')}</p>}
        {!withheld && item.localTitle && item.localTitle !== item.title && <p>{t('本地条目', 'Local item')} · {item.localTitle}</p>}
        {item.role && <p>{t('角色', 'Role')} · {item.role}</p>}
        {item.dueDate && <p>{t('期限', 'Due date')} · {item.dueDate}</p>}
        {item.detail && <p className="handoff-text">{item.detail}</p>}
        {!!item.attachments.length && <ul>{item.attachments.map(file => <li key={file.id}>{file.name} · {file.size.toLocaleString()} B</li>)}</ul>}
      </li>
    })}</ul>}
  </>
}
