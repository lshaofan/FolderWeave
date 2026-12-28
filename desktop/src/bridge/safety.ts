import { invoke } from '@tauri-apps/api/core'

export type SnapshotTriggers = {
  onStableSave: boolean
  periodicMinutes: number
  onSetFinal: boolean
  onDelivery: boolean
  beforeHighRiskOp: boolean
}

export type SnapshotPolicy = {
  version: 1
  enabled: boolean
  projectLimitBytes: number
  fileLimitBytes: number
  maxPerFile: number
  retentionDays: number
  triggers: SnapshotTriggers
}

export type SnapshotPolicyInput = Omit<SnapshotPolicy, 'version'> & {
  version?: number
}

export type SnapshotRestoreResult = {
  version: 1
  snapshotId: string
  destName: string
  destPath?: string[]
  bytesWritten?: number
  sha256?: string
  originalUntouched?: boolean
}

export type HealthIssueKind =
  | 'missing'
  | 'volumeOffline'
  | 'replaced'
  | 'brokenReference'
  | 'missingFinal'
  | 'corruptedSnapshot'
  | 'duplicate'
  | 'indexAnomaly'

export const HEALTH_ISSUE_KINDS: readonly HealthIssueKind[] = [
  'missing',
  'volumeOffline',
  'replaced',
  'brokenReference',
  'missingFinal',
  'corruptedSnapshot',
  'duplicate',
  'indexAnomaly',
] as const

export type HealthIssueAction =
  | 'reconnect'
  | 'waitVolume'
  | 'review'
  | 'selectFinal'
  | 'verify'
  | 'reviewDuplicates'
  | 'rebuildIndex'
  | (string & {})

export type HealthIssue = {
  kind: HealthIssueKind
  targetId: string
  label: string
  action: HealthIssueAction
  reclaimableBytes?: number
  referenceCount?: number
  path?: string[]
}

export type HealthReport = {
  version: 1
  issues: HealthIssue[]
  reclaimableBytes?: number
}

export type OutputTarget = 'copy' | 'export' | 'delivery' | 'print' | 'convert' | 'report'

export type OutputGuardPolicy = {
  version?: number
  target?: OutputTarget
  excludePrivate?: boolean
  excludeInternal?: boolean
  stripAbsolutePath?: boolean
  stripGps?: boolean
  stripInternalNotes?: boolean
  destination?: string
  recordIds?: string[]
}

export type OutputCheckResult = {
  version: 1
  allowed: boolean
  blockedReasons: string[]
  excludedCount: number
  strippedMetadata: string[]
}

export type TrashItem = {
  id: string
  label: string
  originalPath: string[]
  deletedAtMs: number
  sizeBytes: number
  expiresAtMs?: number
  source?: 'system' | 'managed'
}

export type TrashSummary = {
  version: 1
  retentionDays: number
  canDelete: boolean
  items: TrashItem[]
}

export type HistorySummary = {
  version: 1
  editUndoCount: number
  fileOpLogCount: number
  businessTimelineCount: number
}

export const SAFETY_PROTOCOL_VERSION = 1 as const

export const DEFAULT_SNAPSHOT_POLICY: SnapshotPolicy = {
  version: 1,
  enabled: false,
  projectLimitBytes: 5 * 1024 * 1024 * 1024,
  fileLimitBytes: 200 * 1024 * 1024,
  maxPerFile: 20,
  retentionDays: 30,
  triggers: {
    onStableSave: false,
    periodicMinutes: 0,
    onSetFinal: false,
    onDelivery: false,
    beforeHighRiskOp: false,
  },
}

export const DEFAULT_OUTPUT_GUARD_POLICY: Required<
  Pick<
    OutputGuardPolicy,
    'target' | 'excludePrivate' | 'excludeInternal' | 'stripAbsolutePath' | 'stripGps' | 'stripInternalNotes'
  >
> = {
  target: 'export',
  excludePrivate: true,
  excludeInternal: true,
  stripAbsolutePath: true,
  stripGps: true,
  stripInternalNotes: true,
}

const version = SAFETY_PROTOCOL_VERSION
const controlChars = /\p{Cc}/u
const pathSeparators = /[/\\]/

function assertVersion<T extends { version?: unknown }>(reply: T | null | undefined): T {
  if (reply?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return reply
}

export function isValidRestoreDestName(destName: string): boolean {
  const trimmed = destName.trim()
  if (!trimmed || trimmed.length > 255) return false
  if (trimmed === '.' || trimmed === '..') return false
  if (controlChars.test(trimmed) || pathSeparators.test(trimmed)) return false
  return true
}

export async function readSnapshotPolicy(session: string): Promise<SnapshotPolicy> {
  const reply = await invoke<SnapshotPolicy>('safety_snapshot_policy_read', { version, session })
  return assertVersion(reply)
}

export async function saveSnapshotPolicy(
  session: string,
  policy: SnapshotPolicyInput,
): Promise<SnapshotPolicy> {
  if (policy.version !== undefined && policy.version !== version) {
    throw { code: 'UNSUPPORTED_VERSION' }
  }
  const payload: SnapshotPolicy = {
    version,
    enabled: Boolean(policy.enabled),
    projectLimitBytes: policy.projectLimitBytes,
    fileLimitBytes: policy.fileLimitBytes,
    maxPerFile: policy.maxPerFile,
    retentionDays: policy.retentionDays,
    triggers: {
      onStableSave: Boolean(policy.triggers.onStableSave),
      periodicMinutes: policy.triggers.periodicMinutes,
      onSetFinal: Boolean(policy.triggers.onSetFinal),
      onDelivery: Boolean(policy.triggers.onDelivery),
      beforeHighRiskOp: Boolean(policy.triggers.beforeHighRiskOp),
    },
  }
  const reply = await invoke<SnapshotPolicy>('safety_snapshot_policy_save', {
    session,
    policy: payload,
  })
  return assertVersion(reply)
}

export async function restoreSnapshotAsNew(
  session: string,
  cursor: string,
  snapshotId: string,
  destName: string,
): Promise<SnapshotRestoreResult> {
  const trimmedSnapshotId = snapshotId.trim()
  if (!trimmedSnapshotId) throw { code: 'INVALID_SNAPSHOT_ID' }
  if (!isValidRestoreDestName(destName)) throw { code: 'INVALID_DEST_NAME' }
  const reply = await invoke<SnapshotRestoreResult>('safety_snapshot_restore_as_new', {
    version,
    session,
    cursor,
    snapshotId: trimmedSnapshotId,
    destName: destName.trim(),
  })
  return assertVersion(reply)
}

function resolveOptionalProjectId(projectId: string | undefined): string | undefined {
  if (projectId === undefined) return undefined
  const trimmed = projectId.trim()
  if (!trimmed || trimmed !== projectId) {
    throw { code: 'INVALID_PROJECT' }
  }
  return trimmed
}

export async function runHealthCheck(
  session: string,
  cursor: string,
  projectId?: string,
): Promise<HealthReport> {
  const validProjectId = resolveOptionalProjectId(projectId)
  const payload =
    validProjectId !== undefined
      ? { version, session, cursor, projectId: validProjectId }
      : { version, session, cursor }
  const reply = await invoke<HealthReport>('safety_health_check', payload)
  return assertVersion(reply)
}

export async function checkOutputGuard(
  session: string,
  cursor: string,
  policy: OutputGuardPolicy = DEFAULT_OUTPUT_GUARD_POLICY,
  projectId?: string,
): Promise<OutputCheckResult> {
  if (policy.version !== undefined && policy.version !== version) {
    throw { code: 'UNSUPPORTED_VERSION' }
  }
  const validProjectId = resolveOptionalProjectId(projectId)
  const normalizedPolicy = {
    ...DEFAULT_OUTPUT_GUARD_POLICY,
    ...policy,
    version,
  }
  const payload =
    validProjectId !== undefined
      ? { version, session, cursor, policy: normalizedPolicy, projectId: validProjectId }
      : { version, session, cursor, policy: normalizedPolicy }
  const reply = await invoke<OutputCheckResult>('safety_output_guard_check', payload)
  return assertVersion(reply)
}

export async function readTrashSummary(session: string): Promise<TrashSummary> {
  const reply = await invoke<TrashSummary>('safety_trash_summary', { version, session })
  return assertVersion(reply)
}

export async function readHistorySummary(
  session: string,
  cursor: string,
  projectId?: string,
): Promise<HistorySummary> {
  const validProjectId = resolveOptionalProjectId(projectId)
  const payload =
    validProjectId !== undefined
      ? { version, session, cursor, projectId: validProjectId }
      : { version, session, cursor }
  const reply = await invoke<HistorySummary>('safety_history_summary', payload)
  return assertVersion(reply)
}
