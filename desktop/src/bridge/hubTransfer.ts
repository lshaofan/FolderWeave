import { invoke } from '@tauri-apps/api/core'
import { checkState, HUB_PROTOCOL_VERSION as version, type HubState, type HubWriteGuard } from './hub'

export type FileOperation = 'copy' | 'move'
export const createKinds = ['folder', 'docx', 'xlsx', 'md', 'csv', 'txt'] as const
export type CreateKind = typeof createKinds[number]
export type Creation = { kind: CreateKind; name: string }
export type OriginalOperation = 'rename' | 'trash'
type Operation = FileOperation | 'create' | OriginalOperation
export type TransferAction = Operation | 'batchRename' | 'undo' | 'redo' | 'resume'
export type TransferRoute = { projectId: string; folderId: string; relPath: string[] }
export type TransferPlace = TransferRoute & { catalogRevision: string; inboxId?: string }
export type TrashView = {
  original: TransferRoute; mode: 'managed'; retentionDays: number; trashedAtMs: number | null; size: number
}
export type TransferConsent = { apfsAcknowledged?: true; initializePrivateProject?: true }
export type ContinuationInput = { groupId: string; baseId: string; reason: string; feedbackSource: string }
export type TransferHistory = {
  batchRename?: boolean
  continuation?: boolean; continuationDestination?: TransferRoute | null
  batchId: string; action: Operation; trash?: TrashView; reverse: boolean; status: 'pending' | 'completed' | 'undone'
  count: number; createdAt: number
}
export type TransferPreview = {
  batchRename?: boolean
  continuation?: boolean
  requiresApfsAck?: boolean; requiresSnapshot?: boolean; initializePrivateProject?: boolean
  impact?: { references: number; links: number; todos: number; versionGroups: number }
  trash?: TrashView
  operation: Operation; reverse: boolean; previewId: string; batchId: string; action: TransferAction; canApply: boolean
  rebindings: { projectId: string; previousFolderId: string; folderId: string }[]
  items: { source: TransferRoute | null; createKind?: CreateKind; destination: TransferRoute; completed: boolean; name: string
    size: number; crossVolume: boolean; conflict: string | null }[]
}
type Query = { spaceId: string; expectedRevision: number } & (
  { action: 'create'; create: Creation; destination: TransferPlace } |
  { action: 'copy'; sources: [TransferPlace]; destination: TransferPlace; newName: string; continuation: ContinuationInput } |
  { action: FileOperation; sources: TransferPlace[]; destination: TransferPlace } |
  { action: 'batchRename'; sources: TransferPlace[]; newNames: string[]; ruleProofs?: string[] } |
  { action: 'rename'; sources: TransferPlace[]; newName: string } |
  { action: 'trash'; sources: TransferPlace[]; retentionDays: number } |
  { action: 'undo' | 'redo' | 'resume'; batchId: string; newName?: string; destination?: TransferPlace }
)

const text = (v: unknown) => typeof v === 'string' && !!v
const sizeOK = (n: number) => Number.isSafeInteger(n) && n > 0 && n <= 100
const validRoute = (r: TransferRoute, name: string) => r && text(r.projectId) && text(r.folderId) &&
  Array.isArray(r.relPath) && r.relPath.at(-1) === name && r.relPath.every(x =>
    text(x) && x !== '..' && x !== '.' && !x.includes('/') && !x.includes('\0'))
const equal = (a: TransferRoute, b: TransferRoute) => a.folderId === b.folderId && a.projectId === b.projectId &&
  JSON.stringify(a.relPath) === JSON.stringify(b.relPath)

export function createName({ name, kind }: Creation) {
  return kind === 'folder' || name.toLowerCase().endsWith('.' + kind) ? name : name + '.' + kind
}

export function validCreation(input: Creation) {
  const { name } = input
  return !!name && name === name.trim() && !name.startsWith('.') && !name.endsWith('.') &&
    !/[\p{Cc}/\\:*?"<>|]/u.test(name) && !/^(?:CON|PRN|AUX|NUL|(?:COM|LPT)[1-9])(?:\.|$)/i.test(name) &&
    new TextEncoder().encode(createName(input)).byteLength <= 255
}

export function validOriginalName(name: string) {
  const stem = name.split('.')[0]!.trimEnd()
  return validCreation({ name, kind: 'folder' }) &&
    !/^(?:CON|AUX|NUL|PRN|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³])$/i.test(stem)
}

function validTrash(value: TrashView) {
  const path = value?.original?.relPath
  return value?.mode === 'managed' && Array.isArray(path) && path.length > 0 && validRoute(value.original, path.at(-1)!) &&
    Number.isSafeInteger(value.size) && value.size >= 0 && Number.isInteger(value.retentionDays) &&
    value.retentionDays >= 1 && value.retentionDays <= 3650 &&
    (value.trashedAtMs === null || (Number.isSafeInteger(value.trashedAtMs) && value.trashedAtMs >= 0))
}

function validProtection(result: TransferPreview, query: Query, batch?: TransferHistory) {
  const { operation, impact, trash, reverse, items } = result
  if (operation !== 'rename' && operation !== 'trash') {
    return !result.requiresSnapshot && !result.initializePrivateProject && !result.requiresApfsAck && !trash
  }
  const rename = operation === 'rename'
  if ((!result.batchRename && items.length !== 1) || !impact || ![impact.references, impact.links, impact.todos, impact.versionGroups]
    .every(n => Number.isSafeInteger(n) && n >= 0) || result.requiresApfsAck !== rename ||
    result.requiresSnapshot !== (rename && !reverse) || typeof result.initializePrivateProject !== 'boolean' ||
    (result.initializePrivateProject && !result.requiresSnapshot)) return false
  if (rename) return !trash
  const item = items[0]!
  if (!trash || !validTrash(trash) || trash.size !== item.size ||
      item.destination.folderId !== trash.original.folderId || item.destination.projectId !== trash.original.projectId) return false
  if (query.action === 'trash') return trash.retentionDays === query.retentionDays && equal(trash.original, query.sources[0]!)
  if (!reverse && !equal(trash.original, item.destination)) return false
  if (batch?.trash && (batch.trash.size !== trash.size || batch.trash.retentionDays !== trash.retentionDays)) return false
  if (!reverse) return true
  if (!batch?.trash || !equal(batch.trash.original, trash.original) ||
      batch.trash.trashedAtMs !== trash.trashedAtMs) return false
  if (query.action === 'resume' && batch.status === 'pending' && batch.reverse) {
    // 未传的参数沿用上次恢复请求，可能与回收前的文件名、目录不同。已发布时只能原样继续。
    return !item.completed || (!query.newName && !query.destination)
  }
  if (query.action !== 'undo' || batch.status !== 'completed') return false
  const original = batch.trash.original
  const parent = query.destination?.relPath ?? original.relPath.slice(0, -1)
  const name = query.newName ?? original.relPath.at(-1)!
  return equal(item.destination, { ...original, relPath: [...parent, name] })
}

export function continuationName(original: string, next: string) {
  const ext = (name: string) => name.lastIndexOf('.') > 0
    ? name.slice(name.lastIndexOf('.')).replace(/[A-Z]/g, c => c.toLowerCase()) : ''
  return validOriginalName(next) && ext(original) === ext(next)
}

function validItem(item: TransferPreview['items'][number], index: number, query: Query, operation: TransferPreview['operation'], continuation: boolean) {
  if (!item || !text(item.name) || !validRoute(item.destination, item.name) ||
      !Number.isSafeInteger(item.size) || item.size < 0 || item.size > 64 * 1024 * 1024 ||
      typeof item.crossVolume !== 'boolean' || typeof item.completed !== 'boolean' ||
      !(item.conflict === null || text(item.conflict))) return false
  if ('destination' in query && query.destination && !equal(item.destination, {
    ...query.destination, relPath: [...query.destination.relPath, item.name],
  })) return false
  if (continuation) {
    const src = item.source
    const original = src?.relPath?.at?.(-1)
    if (operation !== 'copy' || !src || item.createKind || !original || !validRoute(src, original) ||
        src.projectId !== item.destination.projectId || !continuationName(original, item.name)) return false
    if (query.action === 'resume') return true
    return 'continuation' in query && item.name === query.newName && equal(src, query.sources[0]) && !item.completed
  }
  if (operation === 'rename' || operation === 'trash') {
    const src = item.source
    const name = src?.relPath?.at?.(-1)
    if (!src || !name || !validRoute(src, name) || !validOriginalName(name) || !validOriginalName(item.name) ||
        item.createKind || item.crossVolume || ('sources' in query && !equal(src, query.sources[index]!)) ||
        (query.action === 'batchRename' && (item.completed || item.name !== query.newNames[index])) ||
        ('newName' in query && query.newName !== undefined && item.name !== query.newName)) return false
    return (operation === 'trash' ? name === item.name : name !== item.name) &&
      equal(item.destination, { ...src, relPath: [...src.relPath.slice(0, -1), item.name] })
  }
  if (operation === 'create') {
    if (item.source !== null || item.crossVolume || !item.createKind || !createKinds.includes(item.createKind)) return false
    const final = { kind: item.createKind, name: item.name }
    return validCreation(final) && createName(final) === item.name &&
      (query.action !== 'create' || (item.createKind === query.create.kind && item.name === createName(query.create)))
  }
  return !!item.source && !item.createKind && validRoute(item.source, item.name) &&
    (!('sources' in query) || equal(item.source, query.sources[index]!))
}

export function validContinuationRename(batch: TransferHistory, name: string) {
  const original = batch.continuationDestination?.relPath.at(-1)
  return !!original && batch.continuation === true && batch.status === 'pending' && batch.action === 'copy' &&
    !batch.reverse && batch.count === 1 && name !== original && continuationName(original, name)
}

function matchesContinuationTarget(batch: TransferHistory, newName: string | undefined, item: TransferPreview['items'][number]) {
  const intended = batch.continuationDestination
  if (!intended) return newName === undefined
  if (newName === undefined) return equal(item.destination, intended)
  return !item.completed && equal(item.destination, { ...intended, relPath: [...intended.relPath.slice(0,-1), newName] })
}

const sameBranch = (a: TransferRoute, b: TransferRoute) => a.projectId === b.projectId && a.folderId === b.folderId &&
  JSON.stringify(a.relPath.slice(0, -1)) === JSON.stringify(b.relPath.slice(0, -1))

function validRenameBatch(result: TransferPreview) {
  const first = result.items[0]?.source
  return !!first && result.items.every(row => row.source && sameBranch(row.source, first) &&
    (result.action === 'resume' || !row.completed)) &&
    new Set(result.items.map(row => row.source!.relPath.at(-1))).size === result.items.length &&
    new Set(result.items.map(row => row.name)).size === result.items.length
}

export type RenameEvidence = { stableId:string; stem:string; capturedOn:string|null; ruleProof:string }
type RulesQuery = { spaceId:string; expectedRevision:number; sources:TransferPlace[]
  captureDate:boolean; pattern?:string; replacement?:string }
const validProof = (value: string) => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value)
const validDate = (value: string) => typeof value === 'string' && /^[0-9]{4}-[0-9]{2}-[0-9]{2}$/.test(value) &&
  !value.startsWith('0000') && Number.isFinite(Date.parse(value)) && new Date(value).toISOString().slice(0,10) === value

export async function hubBatchRenameRules(session:string, query:RulesQuery, expectedIds:string[]) {
  const reply = await invoke<{items:RenameEvidence[]}>('hub_batch_rename_rules', { version, session, query })
  if (!Array.isArray(reply?.items) || reply.items.length !== query.sources.length ||
      expectedIds.length !== reply.items.length || !reply.items.every((item, index) => {
        const name = query.sources[index]!.relPath.at(-1)!
        const dot = name.lastIndexOf('.')
        const stem = dot > 0 ? name.slice(0,dot) : name
        return item && item.stableId === expectedIds[index] && validProof(item.ruleProof) &&
          typeof item.stem === 'string' && !/[\p{Cc}/\\:]/u.test(item.stem) && new TextEncoder().encode(item.stem).length <= 255 &&
          (query.pattern !== undefined || item.stem === stem) &&
          (item.capturedOn === null || (query.captureDate && /\.(jpg|jpeg|jpe)$/i.test(name) && validDate(item.capturedOn)))
      }) || new Set(reply.items.map(item=>item.ruleProof)).size !== reply.items.length) throw { code:'INVALID_PREVIEW' }
  return new Map(reply.items.map(item=>[item.stableId,item]))
}

export async function hubTransferPreview(session: string, query: Query, batch?: TransferHistory) {
  if (batch?.continuation && (query.action !== 'resume' || batch.status !== 'pending' ||
      query.batchId !== batch.batchId || query.destination ||
      (query.newName !== undefined && !validContinuationRename(batch, query.newName)))) throw { code: 'INVALID_PREVIEW' }
  const batchRename = query.action === 'batchRename' || batch?.batchRename === true
  if (query.action === 'batchRename' && (!sizeOK(query.sources.length) ||
      query.newNames.length !== query.sources.length ||
      (query.ruleProofs && (query.ruleProofs.length !== query.sources.length || !query.ruleProofs.every(validProof))) ||
      query.sources.some((src, i) => !sameBranch(src, query.sources[0]!) || src.inboxId ||
        !src.catalogRevision || src.catalogRevision !== query.sources[0]!.catalogRevision ||
        !validOriginalName(query.newNames[i]!) || src.relPath.at(-1) === query.newNames[i]))) throw { code:'INVALID_INPUT' }
  const continuation = 'continuation' in query || batch?.continuation === true
  const result = await invoke<TransferPreview>('hub_transfer_preview', { version, session, query })
  const reverse = query.action === 'undo' || (query.action === 'resume' && !!batch?.reverse)
  if (!result || !text(result.previewId) || !text(result.batchId) || result.action !== query.action ||
      (result.batchRename ?? false) !== batchRename ||
      result.operation !== (batchRename ? 'rename' : batch?.action ?? query.action) || result.reverse !== reverse ||
      !Array.isArray(result.items) || !sizeOK(result.items.length) ||
      (result.continuation ?? false) !== continuation || (continuation && (reverse || result.items.length !== 1)) ||
      (result.operation === 'create' && result.items.length !== 1) ||
      ('batchId' in query ? result.batchId !== query.batchId || batch?.count !== result.items.length
        : 'sources' in query && query.sources.length !== result.items.length) ||
      !result.items.every((row, i) => validItem(row, i, query, result.operation, continuation)) ||
      (batchRename && !validRenameBatch(result)) ||
      (batch?.continuation && query.action === 'resume' && !matchesContinuationTarget(batch, query.newName, result.items[0]!)) ||
      !validProtection(result, query, batch) ||
      result.canApply !== result.items.every(i => !i.conflict)) throw { code: 'INVALID_PREVIEW' }
  const links = result.rebindings
  const routes = result.items.flatMap(i => i.source ? [i.source, i.destination] : [i.destination])
  const restoringTrash = query.action === 'undo' && batch?.action === 'trash' && batch.status === 'completed'
  if (!Array.isArray(links) || (links.length && query.action !== 'resume' && !restoringTrash) || links.length > routes.length ||
      !links.every(link => link && text(link.projectId) && text(link.previousFolderId) && text(link.folderId) &&
        !routes.some(r => r.folderId === link.previousFolderId) &&
        routes.some(r => r.projectId === link.projectId && r.folderId === link.folderId)) ||
      new Set(links.map(r => r.previousFolderId)).size !== links.length ||
      new Set(links.map(r => r.folderId)).size !== links.length) throw { code: 'INVALID_PREVIEW' }
  return result
}

export async function hubTransferHistory(session: string, spaceId: string) {
  const result = await invoke<TransferHistory[]>('hub_transfer_history', { version, session, spaceId })
  if (!Array.isArray(result) || !result.every(row => row && text(row.batchId) && sizeOK(row.count) &&
    ['copy', 'move', 'create', 'rename', 'trash'].includes(row.action) &&
    (row.batchRename === undefined || typeof row.batchRename === 'boolean') &&
    (!row.batchRename || row.action === 'rename') &&
    (row.continuation === undefined || typeof row.continuation === 'boolean') &&
    (!row.continuation || (row.action === 'copy' && !row.reverse && row.count === 1 && row.status !== 'undone')) &&
    (row.continuationDestination == null || (row.continuation && row.status === 'pending' &&
      Array.isArray(row.continuationDestination.relPath) && row.continuationDestination.relPath.length > 0 &&
      validRoute(row.continuationDestination, row.continuationDestination.relPath.at(-1)!) &&
      validOriginalName(row.continuationDestination.relPath.at(-1)!))) &&
    (!row.trash || (row.action === 'trash' && validTrash(row.trash))) &&
    (['copy','move'].includes(row.action) || row.batchRename || row.count === 1) && ['pending', 'completed', 'undone'].includes(row.status) &&
    typeof row.reverse === 'boolean' && Number.isSafeInteger(row.createdAt)) ||
    new Set(result.map(row => row.batchId)).size !== result.length) throw { code: 'INVALID_PREVIEW' }
  return result
}

export function hubTransferApply(session: string, previewId: string, guard: HubWriteGuard, consent: TransferConsent = {}) {
  return checkState(invoke<HubState>('hub_transfer_apply', { version, session, guard, previewId, confirmed: true, ...consent }), guard.spaceId)
}
