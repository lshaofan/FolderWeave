export const DELIVERY_CRYPTO_CONTRACT = 'folderweave.delivery-crypto.v1' as const

export const DELIVERY_CRYPTO_SCOPE = [
  'H02',
  'H03',
  'H04',
  'H05',
  'H06',
  'H07',
  'H08',
  'H09',
  'H10',
  'H11',
  'H12',
  'H13',
  'H14',
] as const

export const AUTO_LOCK_TRIGGERS = ['manual', 'idle', 'screen_lock'] as const
export type AutoLockTrigger = (typeof AUTO_LOCK_TRIGGERS)[number]

export const DERIVED_SURFACES_COVERED = [
  'attachments',
  'snapshots',
  'fulltext_index',
  'preview_cache',
  'temp_outputs',
  'task_handles',
] as const
export type DerivedSurface = (typeof DERIVED_SURFACES_COVERED)[number]

export const BACKUP_HASH_ALGORITHM = 'sha256' as const
export const DEFAULT_BACKUP_RETENTION = {
  daily: 7,
  weekly: 4,
} as const

export const EXCHANGE_PACKAGE_FORMATS = ['.fwproject', '.fwbackup'] as const
export type ExchangePackageFormat = (typeof EXCHANGE_PACKAGE_FORMATS)[number]
export type ExchangePackageKind = 'full' | 'incremental'

export const REPORT_FORMATS = [
  'csv',
  'markdown',
  'html',
  'excel_xml',
  'pdf_summary',
] as const
export type ReportFormat = (typeof REPORT_FORMATS)[number]

export const REPORT_PERIODS = ['weekly', 'monthly', 'custom'] as const
export type ReportPeriod = (typeof REPORT_PERIODS)[number]

export const DELIVERY_OUTPUT_MODES = ['zip', 'folder'] as const
export type DeliveryOutputMode = (typeof DELIVERY_OUTPUT_MODES)[number]

export const EXCLUSIVE_FORMAT_EXTENSIONS = [
  '.fwspace',
  '.fwproject',
  '.fwcanvas',
  '.fwtemplate',
  '.fwbackup',
  '.fwtheme',
  '.fwplugin',
] as const
export type ExclusiveFormatExtension = (typeof EXCLUSIVE_FORMAT_EXTENSIONS)[number]

export const VERIFIED_CROSS_MODULES = [
  'versions',
  'reviews',
  'library',
  'knowledge',
  'backup_health',
  'delivery',
  'timeline',
  'workbench',
] as const
export type VerifiedCrossModule = (typeof VERIFIED_CROSS_MODULES)[number]

export const CROSS_MODULE_NODE_KIND_COUNT = 19 as const

export const DELIVERY_CRYPTO_DEFAULTS = {
  contract: DELIVERY_CRYPTO_CONTRACT,
  scope: DELIVERY_CRYPTO_SCOPE,
  encryptionAndLock: {
    defaultEncryptionEnabled: false,
    defaultAppLockEnabled: false,
    autoLockTriggers: AUTO_LOCK_TRIGGERS,
    onlineRecoverySupported: false as const,
    modifiesOriginals: false as const,
    wrongKeyAction: 'reject_no_leak' as const,
    derivedSurfacesCovered: DERIVED_SURFACES_COVERED,
    staleResponseBlockedWhenLocked: true as const,
    reauthRequiredOnUnlock: true as const,
  },
  backup: {
    defaultAutoBackupEnabled: false,
    defaultRetention: DEFAULT_BACKUP_RETENTION,
    forbidInsideProjectDir: true as const,
    encryptedProjectMustStayEncrypted: true as const,
    hashAlgorithm: BACKUP_HASH_ALGORITHM,
  },
  offlineExchange: {
    packageFormats: EXCHANGE_PACKAGE_FORMATS,
    conflictResolution: 'keep_both_never_overwrite' as const,
    requireCommonBaselineForIncremental: true as const,
    requirePreImportRecoveryCopy: true as const,
    idempotentByPackageId: true as const,
    stopIfSourceChangesDuringPack: true as const,
    deliveryDiffCannotSubstituteIncremental: true as const,
  },
  deliveryAndReports: {
    autoSendSupported: false as const,
    privateSourceBlocked: true as const,
    revokedSourceBlocked: true as const,
    missingBytesNeverClaimReproducible: true as const,
    reportFormats: REPORT_FORMATS,
    reportPeriods: REPORT_PERIODS,
    outputModes: DELIVERY_OUTPUT_MODES,
  },
  freezeAndArchive: {
    freezeBlocksWeaveWrites: true as const,
    unfreezePreservesOsPermissions: true as const,
    archiveRestorableInEmptyEnv: true as const,
  },
  portable: {
    disconnectStopsWrites: true as const,
    copyCredentialsAllowed: false as const,
    macIndependentMigrationRequiresReauth: true as const,
  },
  exclusiveFormats: {
    extensions: EXCLUSIVE_FORMAT_EXTENSIONS,
    hijackGenericAssociations: false as const,
    unknownFutureVersionWriteBlocked: true as const,
    corruptedPackageRejected: true as const,
  },
  crossModule: {
    searchAndReportConsistent: true as const,
    spaceIsolationAndRedactionEnforced: true as const,
    nodeKindCount: CROSS_MODULE_NODE_KIND_COUNT,
    verifiedModules: VERIFIED_CROSS_MODULES,
  },
} as const

export type EncryptionLockState = {
  encryptionEnabled: boolean
  appLockEnabled: boolean
  locked: boolean
  triggers: AutoLockTrigger[]
  onlineRecoverySupported: false
  modifiesOriginals: false
  wrongKeyAction: 'reject_no_leak'
  coveredDerivedSurfaces: DerivedSurface[]
  wrongKeyAttempts: number
  staleResponseBlocked: boolean
  reauthRequiredOnUnlock: true
}

export type BackupConfig = {
  autoBackupEnabled: boolean
  dailyKeep: number
  weeklyKeep: number
  projectRootPath: string
  targetPath: string
  targetPathOutsideProject: boolean
  encrypted: boolean
  encryptedProjectMustStayEncrypted: true
  hashAlgorithm: typeof BACKUP_HASH_ALGORITHM
}

export type BackupRecord = {
  id: string
  createdAt: string
  targetPath: string
  targetPathOutsideProject: boolean
  sha256: string
  verified: boolean
  encrypted: boolean
  sizeBytes: number
}

export type ExchangeConflict = {
  id: string
  path: string
  localSummary: string
  incomingSummary: string
  resolution: 'keep_both_never_overwrite'
}

export type ExchangePackagePlan = {
  kind: ExchangePackageKind
  format: ExchangePackageFormat
  packageId: string
  baselineId: string | null
  added: string[]
  modified: string[]
  deleted: string[]
  conflicts: ExchangeConflict[]
  conflictStrategy: 'keep_both_never_overwrite'
  recoveryCopyReady: boolean
  idempotentApplied: boolean
  sourceChangedDuringPack: boolean
  isDeliveryDiffOnly?: boolean
}

export type DeliveryPreflight = {
  recipient: string
  outputMode: DeliveryOutputMode
  missingFinals: string[]
  duplicates: string[]
  privateBlockedCount: number
  revokedBlockedCount: number
  missingBytesCount: number
  autoSend: false
}

export type DeliveryReport = {
  period: ReportPeriod
  customFrom: string
  customTo: string
  selectedFormat: ReportFormat
  formats: ReportFormat[]
  periods: ReportPeriod[]
  generatedCount: number
  reproducibleClaimAllowed: boolean
}

export type FreezeArchiveState = {
  frozen: boolean
  freezeBlocksWeaveWrites: true
  unfreezePreservesOsPermissions: true
  archiveRestorableInEmptyEnv: true
  openBlockers: string[]
  externalDeps: string[]
  lastArchiveVerifiedAt: string | null
}

export type PortableModeStatus = {
  enabled: boolean
  driveConnected: boolean
  driveLabel: string
  copyCredentialsAllowed: false
  requiresReauthOnMac: true
}

export type ExclusiveFormatEntry = {
  extension: ExclusiveFormatExtension
  version: number
  supportedMaxVersion: number
  compatible: boolean
  corrupted: boolean
  hijackGenericAssociations: false
}

export type CrossModuleSummaryItem = {
  id: string
  module: VerifiedCrossModule
  title: string
  spaceId: string
  redacted: boolean
  sourceRecordId: string
  nodeKind: string
  inSearchIndex: boolean
  inReportSummary: boolean
}

export type BackupDestinationValidation = {
  valid: boolean
  reason: 'ok' | 'empty' | 'inside_project'
  targetPathOutsideProject: boolean
}

export type UnlockAttemptResult = {
  state: EncryptionLockState
  accepted: boolean
  leakedData: false
}

export type ExchangePlanCheck = {
  allowed: boolean
  reasons: Array<
    | 'missing_baseline'
    | 'missing_recovery_copy'
    | 'source_changed'
    | 'delivery_diff_not_incremental'
    | 'already_applied'
  >
}

export type DeliveryCheckResult = {
  allowed: boolean
  blockers: Array<
    | 'missing_recipient'
    | 'private_source_blocked'
    | 'revoked_source_blocked'
    | 'missing_finals'
    | 'duplicates'
  >
  reproducibleClaimAllowed: boolean
}

export type WorkspaceWriteGate = {
  allowed: boolean
  reasons: Array<'locked' | 'frozen' | 'portable_disconnected'>
}

export type ExclusiveFormatEvaluation = {
  canRead: boolean
  canWrite: boolean
  status: 'compatible' | 'readonly_future_version' | 'rejected_corrupted'
}

export type CrossModuleFilterOptions = {
  activeSpaceId: string
  moduleFilter?: VerifiedCrossModule | 'all'
  query?: string
  locked?: boolean
}

export type CrossModuleParitySummary = {
  visibleItems: CrossModuleSummaryItem[]
  searchCount: number
  reportCount: number
  parityMatched: boolean
  hiddenOtherSpaceCount: number
  hiddenRedactedCount: number
}

function normalizePosixPath(raw: string): string {
  const unified = raw.trim().replaceAll('\\', '/')
  if (!unified) return ''
  const isAbs = unified.startsWith('/')
  const driveMatch = /^[A-Za-z]:/.exec(unified)
  const prefix = driveMatch ? driveMatch[0].toLowerCase() : isAbs ? '/' : ''
  const remainder = driveMatch ? unified.slice(2) : unified
  const segments = remainder.split('/')
  const stack: string[] = []
  for (const segment of segments) {
    if (!segment || segment === '.') continue
    if (segment === '..') {
      if (stack.length > 0) stack.pop()
      continue
    }
    stack.push(segment)
  }
  if (prefix === '/') {
    return '/' + stack.join('/')
  }
  if (prefix) {
    return `${prefix}/${stack.join('/')}`
  }
  return stack.join('/')
}

export function validateBackupDestination(
  projectRootPath: string,
  targetPath: string,
): BackupDestinationValidation {
  const normTarget = normalizePosixPath(targetPath)
  if (!normTarget) {
    return { valid: false, reason: 'empty', targetPathOutsideProject: false }
  }
  const normProject = normalizePosixPath(projectRootPath)
  if (!normProject) {
    return { valid: true, reason: 'ok', targetPathOutsideProject: true }
  }
  const projectCmp = normProject.toLowerCase()
  const targetCmp = normTarget.toLowerCase()
  const inside = targetCmp === projectCmp || targetCmp.startsWith(`${projectCmp}/`)
  if (inside) {
    return { valid: false, reason: 'inside_project', targetPathOutsideProject: false }
  }
  return { valid: true, reason: 'ok', targetPathOutsideProject: true }
}

export function lockWorkspace(state: EncryptionLockState): EncryptionLockState {
  return {
    ...state,
    locked: true,
    staleResponseBlocked: true,
    coveredDerivedSurfaces: [...DERIVED_SURFACES_COVERED],
  }
}

export function attemptUnlock(
  state: EncryptionLockState,
  submittedKey: string,
  expectedKey: string,
): UnlockAttemptResult {
  const trimmed = submittedKey.trim()
  if (!trimmed || trimmed !== expectedKey) {
    return {
      accepted: false,
      leakedData: false,
      state: {
        ...state,
        locked: true,
        staleResponseBlocked: true,
        wrongKeyAttempts: state.wrongKeyAttempts + 1,
      },
    }
  }
  return {
    accepted: true,
    leakedData: false,
    state: {
      ...state,
      locked: false,
      staleResponseBlocked: false,
    },
  }
}

export function canRunExchangePlan(plan: ExchangePackagePlan): ExchangePlanCheck {
  const reasons: ExchangePlanCheck['reasons'] = []
  if (plan.kind === 'incremental' && !plan.baselineId?.trim()) {
    reasons.push('missing_baseline')
  }
  if (plan.isDeliveryDiffOnly && plan.kind === 'incremental') {
    reasons.push('delivery_diff_not_incremental')
  }
  if (!plan.recoveryCopyReady) {
    reasons.push('missing_recovery_copy')
  }
  if (plan.sourceChangedDuringPack) {
    reasons.push('source_changed')
  }
  if (plan.idempotentApplied) {
    reasons.push('already_applied')
  }
  return { allowed: reasons.length === 0, reasons }
}

export function canRunDelivery(preflight: DeliveryPreflight): DeliveryCheckResult {
  const blockers: DeliveryCheckResult['blockers'] = []
  if (!preflight.recipient.trim()) {
    blockers.push('missing_recipient')
  }
  if (preflight.privateBlockedCount > 0) {
    blockers.push('private_source_blocked')
  }
  if (preflight.revokedBlockedCount > 0) {
    blockers.push('revoked_source_blocked')
  }
  if (preflight.missingFinals.length > 0) {
    blockers.push('missing_finals')
  }
  if (preflight.duplicates.length > 0) {
    blockers.push('duplicates')
  }
  return {
    allowed: blockers.length === 0,
    blockers,
    reproducibleClaimAllowed: preflight.missingBytesCount === 0,
  }
}

export function canWriteInWorkspace(
  freeze: FreezeArchiveState,
  portable: PortableModeStatus,
  lock: EncryptionLockState,
): WorkspaceWriteGate {
  const reasons: WorkspaceWriteGate['reasons'] = []
  if (lock.locked) {
    reasons.push('locked')
  }
  if (freeze.frozen) {
    reasons.push('frozen')
  }
  if (portable.enabled && !portable.driveConnected) {
    reasons.push('portable_disconnected')
  }
  return { allowed: reasons.length === 0, reasons }
}

export function evaluateExclusiveFormat(entry: ExclusiveFormatEntry): ExclusiveFormatEvaluation {
  if (entry.corrupted) {
    return { canRead: false, canWrite: false, status: 'rejected_corrupted' }
  }
  if (entry.version > entry.supportedMaxVersion || !entry.compatible) {
    return { canRead: true, canWrite: false, status: 'readonly_future_version' }
  }
  return { canRead: true, canWrite: true, status: 'compatible' }
}

export function filterVisibleCrossModuleItems(
  items: CrossModuleSummaryItem[],
  options: CrossModuleFilterOptions,
): CrossModuleSummaryItem[] {
  if (options.locked) {
    return []
  }
  const normalizedQuery = options.query?.trim().toLowerCase() ?? ''
  return items.filter((item) => {
    if (item.spaceId !== options.activeSpaceId) return false
    if (item.redacted) return false
    if (options.moduleFilter && options.moduleFilter !== 'all' && item.module !== options.moduleFilter) {
      return false
    }
    if (!normalizedQuery) return true
    return (
      item.title.toLowerCase().includes(normalizedQuery) ||
      item.sourceRecordId.toLowerCase().includes(normalizedQuery) ||
      item.nodeKind.toLowerCase().includes(normalizedQuery) ||
      item.module.toLowerCase().includes(normalizedQuery)
    )
  })
}

export function summarizeCrossModuleParity(
  items: CrossModuleSummaryItem[],
  options: CrossModuleFilterOptions,
): CrossModuleParitySummary {
  const visibleItems = filterVisibleCrossModuleItems(items, options)
  const hiddenOtherSpaceCount = items.filter((item) => item.spaceId !== options.activeSpaceId).length
  const hiddenRedactedCount = items.filter(
    (item) => item.spaceId === options.activeSpaceId && item.redacted,
  ).length
  const searchCount = visibleItems.filter((item) => item.inSearchIndex).length
  const reportCount = visibleItems.filter((item) => item.inReportSummary).length
  return {
    visibleItems,
    searchCount,
    reportCount,
    parityMatched: searchCount === reportCount,
    hiddenOtherSpaceCount,
    hiddenRedactedCount,
  }
}

export function createDefaultEncryptionLockState(): EncryptionLockState {
  return {
    encryptionEnabled: false,
    appLockEnabled: false,
    locked: false,
    triggers: [...AUTO_LOCK_TRIGGERS],
    onlineRecoverySupported: false,
    modifiesOriginals: false,
    wrongKeyAction: 'reject_no_leak',
    coveredDerivedSurfaces: [...DERIVED_SURFACES_COVERED],
    wrongKeyAttempts: 0,
    staleResponseBlocked: false,
    reauthRequiredOnUnlock: true,
  }
}

export function createDefaultBackupConfig(): BackupConfig {
  return {
    autoBackupEnabled: false,
    dailyKeep: DEFAULT_BACKUP_RETENTION.daily,
    weeklyKeep: DEFAULT_BACKUP_RETENTION.weekly,
    projectRootPath: '/Volumes/Work/RiversideProject',
    targetPath: '/Volumes/BackupDisk/FolderWeaveBackups',
    targetPathOutsideProject: true,
    encrypted: false,
    encryptedProjectMustStayEncrypted: true,
    hashAlgorithm: BACKUP_HASH_ALGORITHM,
  }
}

export function createDefaultBackupRecords(): BackupRecord[] {
  return [
    {
      id: 'bak-20261220-01',
      createdAt: '2026-12-20 09:30',
      targetPath: '/Volumes/BackupDisk/FolderWeaveBackups/riverside-20261220.fwbackup',
      targetPathOutsideProject: true,
      sha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
      verified: true,
      encrypted: false,
      sizeBytes: 1843200,
    },
  ]
}

export function createDefaultExchangePlan(): ExchangePackagePlan {
  return {
    kind: 'incremental',
    format: '.fwproject',
    packageId: 'pkg-inc-20261220-004',
    baselineId: 'base-20261215-001',
    added: ['图纸/屋面排水大样_v2.dwg'],
    modified: ['审查/消防审查回复表.xlsx'],
    deleted: ['草稿/废弃方案A.pdf'],
    conflicts: [
      {
        id: 'conf-001',
        path: '图纸/总平面图.dwg',
        localSummary: '本地修订 v3（2026-12-19）',
        incomingSummary: '增量包修订 v3-B（2026-12-20）',
        resolution: 'keep_both_never_overwrite',
      },
    ],
    conflictStrategy: 'keep_both_never_overwrite',
    recoveryCopyReady: true,
    idempotentApplied: false,
    sourceChangedDuringPack: false,
  }
}

export function createDefaultDeliveryPreflight(): DeliveryPreflight {
  return {
    recipient: '滨河改造业主方审查组',
    outputMode: 'zip',
    missingFinals: [],
    duplicates: [],
    privateBlockedCount: 0,
    revokedBlockedCount: 0,
    missingBytesCount: 0,
    autoSend: false,
  }
}

export function createDefaultDeliveryReport(): DeliveryReport {
  return {
    period: 'weekly',
    customFrom: '2026-12-01',
    customTo: '2026-12-20',
    selectedFormat: 'markdown',
    formats: [...REPORT_FORMATS],
    periods: [...REPORT_PERIODS],
    generatedCount: 0,
    reproducibleClaimAllowed: true,
  }
}

export function createDefaultFreezeArchiveState(): FreezeArchiveState {
  return {
    frozen: false,
    freezeBlocksWeaveWrites: true,
    unfreezePreservesOsPermissions: true,
    archiveRestorableInEmptyEnv: true,
    openBlockers: [],
    externalDeps: ['GB 50352-2019（已打包校验清单）'],
    lastArchiveVerifiedAt: '2026-12-20 10:15',
  }
}

export function createDefaultPortableModeStatus(): PortableModeStatus {
  return {
    enabled: false,
    driveConnected: true,
    driveLabel: 'FW-PORTABLE-01',
    copyCredentialsAllowed: false,
    requiresReauthOnMac: true,
  }
}

export function createDefaultExclusiveFormats(): ExclusiveFormatEntry[] {
  return [
    {
      extension: '.fwspace',
      version: 1,
      supportedMaxVersion: 1,
      compatible: true,
      corrupted: false,
      hijackGenericAssociations: false,
    },
    {
      extension: '.fwproject',
      version: 1,
      supportedMaxVersion: 1,
      compatible: true,
      corrupted: false,
      hijackGenericAssociations: false,
    },
    {
      extension: '.fwcanvas',
      version: 1,
      supportedMaxVersion: 1,
      compatible: true,
      corrupted: false,
      hijackGenericAssociations: false,
    },
    {
      extension: '.fwtemplate',
      version: 1,
      supportedMaxVersion: 1,
      compatible: true,
      corrupted: false,
      hijackGenericAssociations: false,
    },
    {
      extension: '.fwbackup',
      version: 1,
      supportedMaxVersion: 1,
      compatible: true,
      corrupted: false,
      hijackGenericAssociations: false,
    },
    {
      extension: '.fwtheme',
      version: 1,
      supportedMaxVersion: 1,
      compatible: true,
      corrupted: false,
      hijackGenericAssociations: false,
    },
    {
      extension: '.fwplugin',
      version: 2,
      supportedMaxVersion: 1,
      compatible: false,
      corrupted: false,
      hijackGenericAssociations: false,
    },
  ]
}

export function createDefaultCrossModuleItems(): CrossModuleSummaryItem[] {
  return [
    {
      id: 'cm-ver-1',
      module: 'versions',
      title: '总平面图定稿 v3',
      spaceId: 'space-alpha',
      redacted: false,
      sourceRecordId: 'rec-ver-003',
      nodeKind: 'version_final',
      inSearchIndex: true,
      inReportSummary: true,
    },
    {
      id: 'cm-rev-1',
      module: 'reviews',
      title: '消防疏散审查结论已闭环',
      spaceId: 'space-alpha',
      redacted: false,
      sourceRecordId: 'rec-rev-011',
      nodeKind: 'review_decision',
      inSearchIndex: true,
      inReportSummary: true,
    },
    {
      id: 'cm-lib-1',
      module: 'library',
      title: 'GB 50352-2019 民用建筑设计统一标准',
      spaceId: 'space-alpha',
      redacted: false,
      sourceRecordId: 'rec-lib-001',
      nodeKind: 'library_standard',
      inSearchIndex: true,
      inReportSummary: true,
    },
    {
      id: 'cm-kn-1',
      module: 'knowledge',
      title: '施工图复核要点知识页',
      spaceId: 'space-alpha',
      redacted: false,
      sourceRecordId: 'rec-kn-008',
      nodeKind: 'knowledge_page',
      inSearchIndex: true,
      inReportSummary: true,
    },
    {
      id: 'cm-bak-1',
      module: 'backup_health',
      title: '外置盘 SHA-256 备份核验通过',
      spaceId: 'space-alpha',
      redacted: false,
      sourceRecordId: 'rec-bak-001',
      nodeKind: 'backup_snapshot',
      inSearchIndex: true,
      inReportSummary: true,
    },
    {
      id: 'cm-del-1',
      module: 'delivery',
      title: '一期施工图正式交付清单',
      spaceId: 'space-alpha',
      redacted: false,
      sourceRecordId: 'rec-del-004',
      nodeKind: 'delivery_package',
      inSearchIndex: true,
      inReportSummary: true,
    },
    {
      id: 'cm-tim-1',
      module: 'timeline',
      title: '2026-12-20 定稿签发里程碑',
      spaceId: 'space-alpha',
      redacted: false,
      sourceRecordId: 'rec-tim-019',
      nodeKind: 'timeline_event',
      inSearchIndex: true,
      inReportSummary: true,
    },
    {
      id: 'cm-wb-1',
      module: 'workbench',
      title: '今日待交付核对清单',
      spaceId: 'space-alpha',
      redacted: false,
      sourceRecordId: 'rec-wb-002',
      nodeKind: 'workbench_card',
      inSearchIndex: true,
      inReportSummary: true,
    },
    {
      id: 'cm-redacted-1',
      module: 'reviews',
      title: '内部报价敏感底稿（已脱敏）',
      spaceId: 'space-alpha',
      redacted: true,
      sourceRecordId: 'rec-priv-009',
      nodeKind: 'private_note',
      inSearchIndex: false,
      inReportSummary: false,
    },
    {
      id: 'cm-other-space-1',
      module: 'delivery',
      title: '另一空间：西区改造归档清单',
      spaceId: 'space-beta',
      redacted: false,
      sourceRecordId: 'rec-beta-001',
      nodeKind: 'delivery_package',
      inSearchIndex: true,
      inReportSummary: true,
    },
  ]
}
