import { readBranch, type BranchQuery, type OrderRow } from '../bridge/hubFolderPage'
import { hubBatchRenameRules, type RenameEvidence, validOriginalName, type TransferPlace, type TransferRoute } from '../bridge/hubTransfer'
import type { Binding } from './originalTransfer'

export type RenameRule = {
  start: string; pad: string; prefix: string; suffix: string; sequence: 'first' | 'last' | 'off'
  regex: boolean; template: string; find: string; replacement: string; casing: 'keep' | 'upper' | 'lower'; trim: boolean
}
export type BatchFile = OrderRow & { disabled: boolean }
export type RenameForm = {
  type: 'batchRename'; route: TransferRoute; files: BatchFile[]; catalogRevision: string
  evidence?: Map<string, RenameEvidence>; checking?: boolean; reselect?: boolean
  selected: Set<string>; custom: Map<string, string>; rule: RenameRule; project: string; page: number
}

export async function loadRenameForm(session: string, scope: BranchQuery, project: string,
  selection: string[], binding: (row: OrderRow) => { listedId?: string; preview: Binding }, active: () => boolean): Promise<RenameForm> {
  const { rows, proof } = await readBranch(session, scope, active)
  const { projectId, folderId, relPath } = scope
  const catalogRevision = proof.root.catalogRevision!
  const selected = new Set<string>()
  const files: BatchFile[] = []
  let reselect = false
  for (const row of rows) {
    if (row.kind !== 'file') continue
    // 已展示的缓存凭据优先。同名件换位后，即使目录重新取证成功，也不得继承旧选区。
    const { listedId, preview } = binding(row)
    const prior = await preview
    if (!active()) throw { code:'CANCELLED' }
    const matches = (id: string) => !!id && (id === row.stableId || id === row.currentStableId)
    // readBranch 已按当前工作台修订重新取证。旧预览只核对身份、路径和目录修订，不传作本次写入凭据。
    const changed = (listedId && !matches(listedId)) || prior === null ||
      (prior && (prior.spaceId !== scope.spaceId || prior.projectId !== projectId || prior.revision > scope.expectedRevision ||
        prior.folderId !== folderId || prior.kind !== 'file' || !matches(prior.stableId) ||
        prior.catalogRevision !== catalogRevision || JSON.stringify(prior.relPath) !== JSON.stringify(row.relPath)))
    const disabled = !!changed || !validOriginalName(row.name) || row.sizeBytes === null || row.sizeBytes > 64 * 1024 * 1024
    if (selection.includes(row.name)) {
      if (disabled) throw { code: changed ? 'SOURCE_CHANGED' : 'INVALID_INPUT' }
      if (!listedId && !prior) reselect = true
      selected.add(row.stableId)
    }
    files.push({ ...row, disabled })
  }
  if (selected.size !== selection.length || selected.size > 100) throw { code:'SOURCE_CHANGED' }
  // 任一旧选项只有名称时整批重新选择，避免静默缩减原选区。
  if (reselect) selected.clear()
  return { type:'batchRename', reselect, route:{ projectId, folderId, relPath }, files, selected, catalogRevision, project,
    custom:new Map(), page:0, rule:{ start:'1', pad:'2', prefix:'', suffix:'', sequence:'first',
      regex:false, template:'', find:'', replacement:'', casing:'keep', trim:false } }
}

export function ruleState(rule: RenameRule) {
  const captureDate = [rule.prefix, rule.template, rule.suffix].some(value => /\{(拍摄日|capturedOn)\}/.test(value))
  const tooLong = rule.regex && [rule.find,rule.replacement].some(value => new TextEncoder().encode(value).length > 256)
  return { captureDate, tooLong, required:rule.regex || captureDate, missingPattern:rule.regex && !rule.find }
}

export function inspectRules(session:string, scope:{spaceId:string; expectedRevision:number}, form:RenameForm) {
  const { captureDate, required, tooLong, missingPattern } = ruleState(form.rule)
  const files = form.files.filter(file => form.selected.has(file.stableId))
  if (!required || tooLong || missingPattern || !files.length || files.length > 100 ||
      files.length !== form.selected.size || files.some(file => file.disabled)) throw {code:'INVALID_INPUT'}
  return hubBatchRenameRules(session, { ...scope, captureDate,
    sources: files.map(file => ({...form.route,relPath:file.relPath,catalogRevision:form.catalogRevision})),
    ...(form.rule.regex && {pattern:form.rule.find,replacement:form.rule.replacement}),
  }, files.map(file=>file.stableId))
}

function formatName(file: BatchFile, rule: RenameRule, index: number, project: string, evidence?:RenameEvidence) {
  let stem = file.name
  const dot = stem.lastIndexOf('.')
  const ext = dot > 0 ? stem.slice(dot) : ''
  if (ext) stem = stem.slice(0, dot)
  if (rule.regex) stem = evidence!.stem
  else if (rule.find) stem = stem.replaceAll(rule.find, () => rule.replacement)
  if (rule.trim) stem = stem.trim().replace(/\s+/g, ' ')
  if (rule.casing === 'lower') stem = stem.toLowerCase()
  if (rule.casing === 'upper') stem = stem.toUpperCase()
  const number = rule.sequence === 'off' ? '' : String(Number(rule.start) + index).padStart(Number(rule.pad), '0')
  const date = file.modifiedAt == null ? null : new Date(file.modifiedAt * 1000)
  const values: Record<string, string | null> = {
    project, number, name: stem, size: String(file.sizeBytes),
    capturedOn: evidence?.capturedOn ?? null, 拍摄日: evidence?.capturedOn ?? null,
    date: date && Number.isFinite(date.getTime()) ? date.toISOString().slice(0, 10) : null,
  }
  // 只替换白名单变量。用户输入不编译为正则，原件名称、项目名也不会被递归展开。
  const template = rule.template || (rule.sequence === 'first' ? '{number} {name}' :
    rule.sequence === 'last' ? '{name} {number}' : '{name}')
  let missing = false
  const value = (rule.prefix + template + rule.suffix).replace(/\{(project|date|name|number|size|capturedOn|拍摄日)\}/g, (_, key) => {
    if (values[key] == null) missing = true
    return values[key] ?? ''
  })
  return missing ? '' : value + ext
}

export function renameDraft(form: RenameForm) {
  const { files, selected, custom, rule, route, catalogRevision } = form
  const { required, captureDate } = ruleState(rule)
  const ruleProofs = required ? [] as string[] : undefined
  const missingDates = new Set<string>()
  const sources: TransferPlace[] = []
  const newNames: string[] = []
  const proposed = new Map<string, string>()
  const conflicts = new Set<string>()
  const taken = new Map<string, string>()
  const invalid = rule.sequence !== 'off' && (!/^\d{1,9}$/.test(rule.start) || !/^(?:[1-9]|10)$/.test(rule.pad))
  for (const file of files) {
    const id = file.stableId
    if (!selected.has(id) || invalid) continue
    const evidence = form.evidence?.get(id)
    if (required && !evidence) continue
    if (captureDate && !custom.has(id) && !evidence?.capturedOn) {
      missingDates.add(id)
      proposed.set(id, '')
      continue
    }
    const name = custom.get(id) ?? formatName(file, rule, proposed.size, form.project, evidence)
    proposed.set(id, name)
    if (!validOriginalName(name) || file.disabled) conflicts.add(id)
    const key = name.normalize('NFC').toLowerCase()
    const duplicate = taken.get(key)
    if (duplicate) { conflicts.add(id); conflicts.add(duplicate) }
    taken.set(key, id)
    if (name === file.name) continue
    sources.push({ ...route, relPath: file.relPath, catalogRevision })
    newNames.push(name)
    if (evidence) ruleProofs?.push(evidence.ruleProof)
  }
  const ready = !invalid && !missingDates.size && !conflicts.size && selected.size <= 100 && selected.size === proposed.size && !!sources.length
  return { invalid, sources, newNames, proposed, conflicts, ready, ruleProofs, missingDates }
}
