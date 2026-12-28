import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from 'react'
import {
  ArchiveRestore,
  History,
  RefreshCw,
  Save,
  ShieldAlert,
  ShieldCheck,
  Stethoscope,
  Trash2,
} from 'lucide-react'
import { errorCode } from './bridge/errors'
import {
  checkOutputGuard,
  DEFAULT_OUTPUT_GUARD_POLICY,
  DEFAULT_SNAPSHOT_POLICY,
  HEALTH_ISSUE_KINDS,
  isValidRestoreDestName,
  readHistorySummary,
  readSnapshotPolicy,
  readTrashSummary,
  restoreSnapshotAsNew,
  runHealthCheck,
  saveSnapshotPolicy,
  type HealthIssue,
  type HealthIssueKind,
  type HealthReport,
  type HistorySummary,
  type OutputCheckResult,
  type OutputGuardPolicy,
  type OutputTarget,
  type SnapshotPolicy,
  type TrashItem,
  type TrashSummary,
} from './bridge/safety'
import {
  formatSafetyBytes,
  safetyCopy,
  type SafetyLanguage,
  type SafetyWords,
} from './SafetyCopy'
import './styles/safety.css'

export type SafetyTab = 'snapshots' | 'health' | 'history' | 'output'

export type SnapshotRestoreOption = {
  id: string
  fileName: string
  path?: string[]
  capturedAtMs?: number
  protected?: boolean
}

export type SafetyCenterProps = {
  session: string
  cursor: string
  projectId?: string
  language: SafetyLanguage
  initialTab?: SafetyTab
  readOnly?: boolean
  snapshots?: SnapshotRestoreOption[]
  initialSnapshotPolicy?: SnapshotPolicy
  initialHealthReport?: HealthReport
  initialTrashSummary?: TrashSummary
  initialHistorySummary?: HistorySummary
  initialOutputCheck?: OutputCheckResult
  onLanguageChange?: (language: SafetyLanguage) => void
  onHealthAction?: (issue: HealthIssue) => void | Promise<void>
  onRestoreTrashItem?: (item: TrashItem) => void | Promise<void>
  onConfirmOutput?: (check: OutputCheckResult) => void | Promise<void>
  onExpired?: () => void
}

const TABS: readonly SafetyTab[] = ['snapshots', 'health', 'history', 'output'] as const
const OUTPUT_TARGETS: readonly OutputTarget[] = [
  'copy',
  'export',
  'delivery',
  'print',
  'convert',
  'report',
] as const

const BYTES_PER_MB = 1024 * 1024
const BYTES_PER_GB = 1024 * 1024 * 1024

function resolveErrorMessage(error: unknown, fallback: string, t: SafetyWords): string {
  const code = errorCode(error)
  if (typeof code === 'string' && code in t.errors) {
    return t.errors[code] ?? fallback
  }
  return fallback
}

function bytesToGbDraft(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return ''
  return String(Math.round(bytes / BYTES_PER_GB))
}

function bytesToMbDraft(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return ''
  return String(Math.round(bytes / BYTES_PER_MB))
}

function parsePositiveInt(raw: string): number | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  const value = Number(trimmed)
  if (!Number.isInteger(value) || value <= 0) return null
  return value
}

function parseNonNegativeInt(raw: string): number | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  const value = Number(trimmed)
  if (!Number.isInteger(value) || value < 0) return null
  return value
}

function tabIcon(tab: SafetyTab) {
  switch (tab) {
    case 'snapshots':
      return <ArchiveRestore aria-hidden="true" />
    case 'health':
      return <Stethoscope aria-hidden="true" />
    case 'history':
      return <History aria-hidden="true" />
    case 'output':
      return <ShieldCheck aria-hidden="true" />
  }
}

export function SafetyCenter({
  session,
  cursor,
  projectId,
  language,
  initialTab = 'snapshots',
  readOnly = false,
  snapshots = [],
  initialSnapshotPolicy,
  initialHealthReport,
  initialTrashSummary,
  initialHistorySummary,
  initialOutputCheck,
  onLanguageChange,
  onHealthAction,
  onRestoreTrashItem,
  onConfirmOutput,
  onExpired,
}: SafetyCenterProps) {
  const t = safetyCopy[language]
  const numberFormat = useMemo(() => new Intl.NumberFormat(language), [language])
  const idPrefix = useId()
  const tabRefs = useRef<Partial<Record<SafetyTab, HTMLButtonElement | null>>>({})

  const [activeTab, setActiveTab] = useState<SafetyTab>(initialTab)

  // --- Snapshots & Quota (C09) ---
  const initialPolicy = initialSnapshotPolicy ?? DEFAULT_SNAPSHOT_POLICY
  const [policy, setPolicy] = useState<SnapshotPolicy>(initialPolicy)
  const [projectLimitGbDraft, setProjectLimitGbDraft] = useState(() =>
    bytesToGbDraft(initialPolicy.projectLimitBytes),
  )
  const [fileLimitMbDraft, setFileLimitMbDraft] = useState(() =>
    bytesToMbDraft(initialPolicy.fileLimitBytes),
  )
  const [maxPerFileDraft, setMaxPerFileDraft] = useState(() => String(initialPolicy.maxPerFile))
  const [retentionDaysDraft, setRetentionDaysDraft] = useState(() =>
    String(initialPolicy.retentionDays),
  )
  const [periodicMinutesDraft, setPeriodicMinutesDraft] = useState(() =>
    String(initialPolicy.triggers.periodicMinutes),
  )
  const [policyLoaded, setPolicyLoaded] = useState(Boolean(initialSnapshotPolicy))
  const [policyLoading, setPolicyLoading] = useState(false)
  const [policySaving, setPolicySaving] = useState(false)
  const [policyError, setPolicyError] = useState<string | null>(null)
  const [policyFeedback, setPolicyFeedback] = useState<string | null>(null)

  const syncPolicyDrafts = useCallback((next: SnapshotPolicy) => {
    setPolicy(next)
    setProjectLimitGbDraft(bytesToGbDraft(next.projectLimitBytes))
    setFileLimitMbDraft(bytesToMbDraft(next.fileLimitBytes))
    setMaxPerFileDraft(String(next.maxPerFile))
    setRetentionDaysDraft(String(next.retentionDays))
    setPeriodicMinutesDraft(String(next.triggers.periodicMinutes))
  }, [])

  const [snapshotId, setSnapshotId] = useState<string>(snapshots[0]?.id ?? '')
  const [destName, setDestName] = useState<string>('')
  const [restoring, setRestoring] = useState(false)
  const [restoreError, setRestoreError] = useState<string | null>(null)
  const [restoreFeedback, setRestoreFeedback] = useState<string | null>(null)

  // --- Duplicates & Health Check (C11) ---
  const [healthReport, setHealthReport] = useState<HealthReport | null>(
    initialHealthReport ?? null,
  )
  const [healthLoading, setHealthLoading] = useState(false)
  const [healthError, setHealthError] = useState<string | null>(null)
  const [healthFeedback, setHealthFeedback] = useState<string | null>(null)

  // --- Trash & Three-Part History (C08 / C13) ---
  const [trashSummary, setTrashSummary] = useState<TrashSummary | null>(
    initialTrashSummary ?? null,
  )
  const [historySummary, setHistorySummary] = useState<HistorySummary | null>(
    initialHistorySummary ?? null,
  )
  const [historyLoading, setHistoryLoading] = useState(false)
  const [historyError, setHistoryError] = useState<string | null>(null)
  const [trashFeedback, setTrashFeedback] = useState<string | null>(null)

  // --- Output Privacy Guard (C15) ---
  const [guardPolicy, setGuardPolicy] = useState<OutputGuardPolicy>(DEFAULT_OUTPUT_GUARD_POLICY)
  const [outputCheck, setOutputCheck] = useState<OutputCheckResult | null>(
    initialOutputCheck ?? null,
  )
  const [outputPolicyDirty, setOutputPolicyDirty] = useState(false)
  const [outputLoading, setOutputLoading] = useState(false)
  const [outputConfirming, setOutputConfirming] = useState(false)
  const [outputError, setOutputError] = useState<string | null>(null)
  const [outputFeedback, setOutputFeedback] = useState<string | null>(null)

  const scopeKey = JSON.stringify([session, cursor, projectId ?? null])
  const prevScopeRef = useRef(scopeKey)
  const policySeqRef = useRef(0)
  const saveSeqRef = useRef(0)
  const restoreSeqRef = useRef(0)
  const healthSeqRef = useRef(0)
  const healthActionSeqRef = useRef(0)
  const historySeqRef = useRef(0)
  const trashActionSeqRef = useRef(0)
  const outputSeqRef = useRef(0)
  const outputConfirmSeqRef = useRef(0)

  // 切换会话、目录游标或目标项目时递增全部代次并重置缓存、表单、策略与操作锁，丢弃过期响应。
  useEffect(() => {
    if (prevScopeRef.current === scopeKey) return
    prevScopeRef.current = scopeKey
    policySeqRef.current += 1
    saveSeqRef.current += 1
    restoreSeqRef.current += 1
    healthSeqRef.current += 1
    healthActionSeqRef.current += 1
    historySeqRef.current += 1
    trashActionSeqRef.current += 1
    outputSeqRef.current += 1
    outputConfirmSeqRef.current += 1
    syncPolicyDrafts(initialSnapshotPolicy ?? DEFAULT_SNAPSHOT_POLICY)
    setPolicyLoaded(Boolean(initialSnapshotPolicy))
    setPolicyLoading(false)
    setPolicySaving(false)
    setPolicyError(null)
    setPolicyFeedback(null)
    setSnapshotId(snapshots[0]?.id ?? '')
    setDestName('')
    setRestoring(false)
    setRestoreError(null)
    setRestoreFeedback(null)
    setHealthReport(initialHealthReport ?? null)
    setHealthLoading(false)
    setHealthError(null)
    setHealthFeedback(null)
    setTrashSummary(initialTrashSummary ?? null)
    setHistorySummary(initialHistorySummary ?? null)
    setHistoryLoading(false)
    setHistoryError(null)
    setTrashFeedback(null)
    setGuardPolicy(DEFAULT_OUTPUT_GUARD_POLICY)
    setOutputCheck(initialOutputCheck ?? null)
    setOutputPolicyDirty(false)
    setOutputLoading(false)
    setOutputConfirming(false)
    setOutputError(null)
    setOutputFeedback(null)
  }, [
    initialHealthReport,
    initialHistorySummary,
    initialOutputCheck,
    initialSnapshotPolicy,
    initialTrashSummary,
    scopeKey,
    snapshots,
    syncPolicyDrafts,
  ])

  const isSessionExpiredError = useCallback((error: unknown): boolean => {
    const code = errorCode(error)
    return code === 'STALE_SESSION' || code === 'SESSION_EXPIRED'
  }, [])

  const handleSessionError = useCallback(
    (error: unknown) => {
      if (isSessionExpiredError(error)) {
        onExpired?.()
      }
    },
    [isSessionExpiredError, onExpired],
  )

  const loadSnapshotPolicy = useCallback(async () => {
    const seq = ++policySeqRef.current
    setPolicyLoading(true)
    setPolicyError(null)
    try {
      const next = await readSnapshotPolicy(session)
      if (policySeqRef.current !== seq) return
      syncPolicyDrafts(next)
      setPolicyLoaded(true)
    } catch (error) {
      if (policySeqRef.current !== seq) return
      handleSessionError(error)
      setPolicyError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      if (policySeqRef.current === seq) {
        setPolicyLoading(false)
      }
    }
  }, [handleSessionError, session, syncPolicyDrafts, t])

  const loadHealthReport = useCallback(async () => {
    const seq = ++healthSeqRef.current
    setHealthLoading(true)
    setHealthError(null)
    try {
      const report = await runHealthCheck(session, cursor, projectId)
      if (healthSeqRef.current !== seq) return
      setHealthReport(report)
    } catch (error) {
      if (healthSeqRef.current !== seq) return
      setHealthReport(null)
      handleSessionError(error)
      setHealthError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      if (healthSeqRef.current === seq) {
        setHealthLoading(false)
      }
    }
  }, [cursor, handleSessionError, projectId, session, t])

  const loadTrashAndHistory = useCallback(async () => {
    const seq = ++historySeqRef.current
    setHistoryLoading(true)
    setHistoryError(null)
    try {
      const [trashResult, historyResult] = await Promise.allSettled([
        readTrashSummary(session),
        readHistorySummary(session, cursor, projectId),
      ])
      if (historySeqRef.current !== seq) return

      let hadError = false
      let firstError: unknown = null
      let expiredNotified = false

      if (trashResult.status === 'fulfilled') {
        setTrashSummary(trashResult.value)
      } else {
        setTrashSummary(null)
        hadError = true
        firstError = trashResult.reason
        if (isSessionExpiredError(trashResult.reason)) {
          expiredNotified = true
          onExpired?.()
        }
      }

      if (historyResult.status === 'fulfilled') {
        setHistorySummary(historyResult.value)
      } else {
        setHistorySummary(null)
        if (!hadError) {
          firstError = historyResult.reason
        }
        hadError = true
        if (!expiredNotified && isSessionExpiredError(historyResult.reason)) {
          onExpired?.()
        }
      }

      if (hadError) {
        setHistoryError(resolveErrorMessage(firstError, t.loadFailed, t))
      }
    } finally {
      if (historySeqRef.current === seq) {
        setHistoryLoading(false)
      }
    }
  }, [cursor, isSessionExpiredError, onExpired, projectId, session, t])

  const loadOutputGuard = useCallback(
    async (nextPolicy: OutputGuardPolicy = guardPolicy) => {
      const seq = ++outputSeqRef.current
      setOutputLoading(true)
      setOutputError(null)
      setOutputFeedback(null)
      setOutputPolicyDirty(false)
      try {
        const result = await checkOutputGuard(session, cursor, nextPolicy, projectId)
        if (outputSeqRef.current !== seq) return
        setOutputCheck(result)
      } catch (error) {
        if (outputSeqRef.current !== seq) return
        setOutputCheck(null)
        handleSessionError(error)
        setOutputError(resolveErrorMessage(error, t.loadFailed, t))
      } finally {
        if (outputSeqRef.current === seq) {
          setOutputLoading(false)
        }
      }
    },
    [cursor, guardPolicy, handleSessionError, projectId, session, t],
  )

  const updateGuardPolicy = useCallback(
    (updater: (prev: OutputGuardPolicy) => OutputGuardPolicy) => {
      outputSeqRef.current += 1
      setGuardPolicy(updater)
      setOutputCheck(null)
      setOutputError(null)
      setOutputFeedback(null)
      setOutputLoading(false)
      setOutputPolicyDirty(true)
    },
    [],
  )

  useEffect(() => {
    if (activeTab === 'snapshots' && !policyLoaded && !policyLoading && !policyError) {
      void loadSnapshotPolicy()
    }
  }, [activeTab, loadSnapshotPolicy, policyError, policyLoaded, policyLoading])

  useEffect(() => {
    if (activeTab === 'health' && !healthReport && !healthLoading && !healthError) {
      void loadHealthReport()
    }
  }, [activeTab, healthError, healthLoading, healthReport, loadHealthReport])

  useEffect(() => {
    if (
      activeTab === 'history' &&
      (!trashSummary || !historySummary) &&
      !historyLoading &&
      !historyError
    ) {
      void loadTrashAndHistory()
    }
  }, [
    activeTab,
    historyError,
    historyLoading,
    historySummary,
    loadTrashAndHistory,
    trashSummary,
  ])

  useEffect(() => {
    if (
      activeTab === 'output' &&
      !outputCheck &&
      !outputLoading &&
      !outputError &&
      !outputPolicyDirty
    ) {
      void loadOutputGuard()
    }
  }, [activeTab, loadOutputGuard, outputCheck, outputError, outputLoading, outputPolicyDirty])

  function handleTabKeyDown(event: KeyboardEvent<HTMLButtonElement>, current: SafetyTab) {
    const index = TABS.indexOf(current)
    let nextIndex = -1
    if (event.key === 'ArrowRight') nextIndex = (index + 1) % TABS.length
    else if (event.key === 'ArrowLeft') nextIndex = (index - 1 + TABS.length) % TABS.length
    else if (event.key === 'Home') nextIndex = 0
    else if (event.key === 'End') nextIndex = TABS.length - 1
    else return

    event.preventDefault()
    const nextTab = TABS[nextIndex]
    if (!nextTab) return
    setActiveTab(nextTab)
    tabRefs.current[nextTab]?.focus()
  }

  async function handleRestoreSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setRestoreError(null)
    setRestoreFeedback(null)

    const trimmedSnapshotId = snapshotId.trim()
    if (!trimmedSnapshotId) {
      setRestoreError(t.snapshots.restoreSnapshotIdError)
      return
    }

    const trimmedDestName = destName.trim()
    if (!trimmedDestName) {
      setRestoreError(t.snapshots.restoreEmptyError)
      return
    }
    if (!isValidRestoreDestName(trimmedDestName)) {
      setRestoreError(t.snapshots.restoreInvalidError)
      return
    }

    const selectedSnapshot = snapshots.find((item) => item.id === trimmedSnapshotId)
    if (selectedSnapshot && selectedSnapshot.fileName === trimmedDestName) {
      setRestoreError(t.snapshots.restoreSameNameError)
      return
    }

    const seq = ++restoreSeqRef.current
    setRestoring(true)
    try {
      const result = await restoreSnapshotAsNew(
        session,
        cursor,
        trimmedSnapshotId,
        trimmedDestName,
      )
      if (restoreSeqRef.current !== seq) return
      setRestoreFeedback(t.snapshots.restoreSuccess(result.destName))
      setDestName('')
    } catch (error) {
      if (restoreSeqRef.current !== seq) return
      handleSessionError(error)
      setRestoreError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      if (restoreSeqRef.current === seq) {
        setRestoring(false)
      }
    }
  }

  async function handleSavePolicy(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setPolicyError(null)
    setPolicyFeedback(null)

    const parsedProjectGb = parsePositiveInt(projectLimitGbDraft)
    const parsedFileMb = parsePositiveInt(fileLimitMbDraft)
    const parsedMaxPerFile = parsePositiveInt(maxPerFileDraft)
    const parsedRetentionDays = parsePositiveInt(retentionDaysDraft)
    const parsedPeriodicMinutes = parseNonNegativeInt(periodicMinutesDraft)

    if (
      parsedProjectGb === null ||
      parsedFileMb === null ||
      parsedMaxPerFile === null ||
      parsedRetentionDays === null ||
      parsedPeriodicMinutes === null
    ) {
      setPolicyError(t.snapshots.policyInvalidQuota)
      return
    }

    const nextPolicy: SnapshotPolicy = {
      ...policy,
      projectLimitBytes: parsedProjectGb * BYTES_PER_GB,
      fileLimitBytes: parsedFileMb * BYTES_PER_MB,
      maxPerFile: parsedMaxPerFile,
      retentionDays: parsedRetentionDays,
      triggers: {
        ...policy.triggers,
        periodicMinutes: parsedPeriodicMinutes,
      },
    }

    const seq = ++saveSeqRef.current
    setPolicySaving(true)
    try {
      const saved = await saveSnapshotPolicy(session, nextPolicy)
      if (saveSeqRef.current !== seq) return
      syncPolicyDrafts(saved)
      setPolicyFeedback(t.snapshots.policySaved)
    } catch (error) {
      if (saveSeqRef.current !== seq) return
      handleSessionError(error)
      setPolicyError(resolveErrorMessage(error, t.saveFailed, t))
    } finally {
      if (saveSeqRef.current === seq) {
        setPolicySaving(false)
      }
    }
  }

  const groupedIssues = useMemo(() => {
    const map: Record<HealthIssueKind, HealthIssue[]> = {
      missing: [],
      volumeOffline: [],
      replaced: [],
      brokenReference: [],
      missingFinal: [],
      corruptedSnapshot: [],
      duplicate: [],
      indexAnomaly: [],
    }
    for (const issue of healthReport?.issues ?? []) {
      map[issue.kind].push(issue)
    }
    return map
  }, [healthReport])

  const totalReclaimableBytes = useMemo(() => {
    if (!healthReport) return 0
    if (typeof healthReport.reclaimableBytes === 'number') {
      return healthReport.reclaimableBytes
    }
    return healthReport.issues.reduce((sum, issue) => sum + (issue.reclaimableBytes ?? 0), 0)
  }, [healthReport])

  async function handleHealthActionClick(issue: HealthIssue) {
    const seq = ++healthActionSeqRef.current
    const actionLabel = t.health.actions[issue.action] ?? issue.action
    try {
      await onHealthAction?.(issue)
      if (healthActionSeqRef.current !== seq) return
      setHealthFeedback(t.health.actionFeedback(actionLabel, issue.label))
    } catch (error) {
      if (healthActionSeqRef.current !== seq) return
      setHealthError(resolveErrorMessage(error, t.actionFailed, t))
    }
  }

  async function handleTrashRestore(item: TrashItem) {
    const seq = ++trashActionSeqRef.current
    try {
      await onRestoreTrashItem?.(item)
      if (trashActionSeqRef.current !== seq) return
      setTrashFeedback(t.history.trashRestoreQueued(item.label))
    } catch (error) {
      if (trashActionSeqRef.current !== seq) return
      setHistoryError(resolveErrorMessage(error, t.actionFailed, t))
    }
  }

  async function handleConfirmOutput() {
    if (
      !outputCheck ||
      !outputCheck.allowed ||
      !onConfirmOutput ||
      outputPolicyDirty ||
      outputConfirming ||
      readOnly
    ) {
      return
    }
    const seq = ++outputConfirmSeqRef.current
    const checkSeq = outputSeqRef.current
    setOutputConfirming(true)
    try {
      await onConfirmOutput(outputCheck)
      if (outputConfirmSeqRef.current !== seq || outputSeqRef.current !== checkSeq) return
      setOutputFeedback(t.output.confirmedFeedback)
    } catch (error) {
      if (outputConfirmSeqRef.current !== seq || outputSeqRef.current !== checkSeq) return
      setOutputError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      if (outputConfirmSeqRef.current === seq) {
        setOutputConfirming(false)
      }
    }
  }

  const canConfirmOutput =
    Boolean(outputCheck?.allowed) &&
    Boolean(onConfirmOutput) &&
    !outputPolicyDirty &&
    !outputLoading &&
    !outputConfirming &&
    !readOnly

  return (
    <section className="safety-center" aria-label={t.title}>
      <header className="safety-header">
        <h1>{t.title}</h1>
        <div className="safety-header-actions">
          {onLanguageChange && (
            <button
              type="button"
              className="safety-btn"
              onClick={() => onLanguageChange(language === 'zh' ? 'en' : 'zh')}
            >
              {t.languageToggle}
            </button>
          )}
        </div>
      </header>

      {readOnly && (
        <div className="safety-banner" data-tone="warning" role="status">
          <ShieldAlert aria-hidden="true" />
          <span>{t.readonlyBanner}</span>
        </div>
      )}

      <div className="safety-tablist" role="tablist" aria-label={t.tablistLabel}>
        {TABS.map((tab) => {
          const selected = activeTab === tab
          return (
            <button
              key={tab}
              ref={(node) => {
                tabRefs.current[tab] = node
              }}
              id={`${idPrefix}-tab-${tab}`}
              type="button"
              role="tab"
              className="safety-tab"
              aria-selected={selected}
              aria-controls={`${idPrefix}-panel-${tab}`}
              tabIndex={selected ? 0 : -1}
              onClick={() => setActiveTab(tab)}
              onKeyDown={(event) => handleTabKeyDown(event, tab)}
            >
              {tabIcon(tab)}
              <span>{t.tabs[tab]}</span>
            </button>
          )
        })}
      </div>

      {activeTab === 'snapshots' && (
        <div
          id={`${idPrefix}-panel-snapshots`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-snapshots`}
          className="safety-panel"
        >
          <article className="safety-card" aria-label={t.snapshots.restoreTitle}>
            <div className="safety-section-head">
              <h2>
                <ArchiveRestore aria-hidden="true" />
                {t.snapshots.restoreTitle}
              </h2>
              <span className="safety-badge" data-tone="success">
                {t.snapshots.noOverwriteNotice}
              </span>
            </div>

            <form className="safety-form" onSubmit={handleRestoreSubmit} noValidate>
              <div className="safety-field-grid">
                <div className="safety-field">
                  <label htmlFor={`${idPrefix}-snapshot-id`}>{t.snapshots.snapshotIdLabel}</label>
                  {snapshots.length > 0 ? (
                    <select
                      id={`${idPrefix}-snapshot-id`}
                      value={snapshotId}
                      disabled={restoring || readOnly}
                      onChange={(event) => setSnapshotId(event.target.value)}
                    >
                      {snapshots.map((item) => (
                        <option key={item.id} value={item.id}>
                          {item.fileName} ({item.id})
                        </option>
                      ))}
                    </select>
                  ) : (
                    <input
                      id={`${idPrefix}-snapshot-id`}
                      type="text"
                      value={snapshotId}
                      disabled={restoring || readOnly}
                      placeholder={t.snapshots.snapshotIdPlaceholder}
                      onChange={(event) => setSnapshotId(event.target.value)}
                    />
                  )}
                </div>

                <div className="safety-field">
                  <label htmlFor={`${idPrefix}-dest-name`}>{t.snapshots.destNameLabel}</label>
                  <input
                    id={`${idPrefix}-dest-name`}
                    type="text"
                    value={destName}
                    disabled={restoring || readOnly}
                    placeholder={t.snapshots.destNamePlaceholder}
                    onChange={(event) => setDestName(event.target.value)}
                  />
                </div>
              </div>

              {restoreError && (
                <div className="safety-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <span>{restoreError}</span>
                </div>
              )}

              {restoreFeedback && (
                <div className="safety-banner" data-tone="success" role="status">
                  <ShieldCheck aria-hidden="true" />
                  <span>{restoreFeedback}</span>
                </div>
              )}

              <div className="safety-actions-row">
                <button
                  type="submit"
                  className="safety-btn safety-btn-primary"
                  disabled={restoring || readOnly}
                >
                  <ArchiveRestore aria-hidden="true" />
                  {restoring ? t.snapshots.restoring : t.snapshots.restoreAction}
                </button>
              </div>
            </form>
          </article>

          <article className="safety-card" aria-label={t.snapshots.policyTitle}>
            <div className="safety-section-head">
              <h2>
                <Save aria-hidden="true" />
                {t.snapshots.policyTitle}
              </h2>
              <span
                className="safety-badge"
                data-tone={policy.enabled ? 'warning' : 'success'}
                data-auto-enabled={String(policy.enabled)}
              >
                {policy.enabled ? t.snapshots.autoOn : t.snapshots.autoOff}
              </span>
            </div>

            {policyLoading && (
              <p className="safety-muted" role="status">
                {t.snapshots.policyLoading}
              </p>
            )}

            <form className="safety-form" onSubmit={handleSavePolicy} noValidate>
              <label className="safety-checkbox">
                <input
                  type="checkbox"
                  checked={policy.enabled}
                  disabled={policySaving || readOnly}
                  onChange={(event) =>
                    setPolicy((prev) => ({ ...prev, enabled: event.target.checked }))
                  }
                />
                <span>{t.snapshots.autoEnabledLabel}</span>
              </label>
              <p className="safety-muted">{t.snapshots.autoDefaultHint}</p>

              <div className="safety-field-grid" aria-label={t.snapshots.quotaGroupTitle}>
                <div className="safety-field">
                  <label htmlFor={`${idPrefix}-project-limit`}>
                    {t.snapshots.projectLimitGbLabel}
                  </label>
                  <input
                    id={`${idPrefix}-project-limit`}
                    type="number"
                    min={1}
                    step={1}
                    value={projectLimitGbDraft}
                    disabled={policySaving || readOnly}
                    onChange={(event) => setProjectLimitGbDraft(event.target.value)}
                  />
                </div>

                <div className="safety-field">
                  <label htmlFor={`${idPrefix}-file-limit`}>{t.snapshots.fileLimitMbLabel}</label>
                  <input
                    id={`${idPrefix}-file-limit`}
                    type="number"
                    min={1}
                    step={1}
                    value={fileLimitMbDraft}
                    disabled={policySaving || readOnly}
                    onChange={(event) => setFileLimitMbDraft(event.target.value)}
                  />
                </div>

                <div className="safety-field">
                  <label htmlFor={`${idPrefix}-max-per-file`}>{t.snapshots.maxPerFileLabel}</label>
                  <input
                    id={`${idPrefix}-max-per-file`}
                    type="number"
                    min={1}
                    step={1}
                    value={maxPerFileDraft}
                    disabled={policySaving || readOnly}
                    onChange={(event) => setMaxPerFileDraft(event.target.value)}
                  />
                </div>

                <div className="safety-field">
                  <label htmlFor={`${idPrefix}-retention-days`}>
                    {t.snapshots.retentionDaysLabel}
                  </label>
                  <input
                    id={`${idPrefix}-retention-days`}
                    type="number"
                    min={1}
                    step={1}
                    value={retentionDaysDraft}
                    disabled={policySaving || readOnly}
                    onChange={(event) => setRetentionDaysDraft(event.target.value)}
                  />
                </div>
              </div>

              <div className="safety-checkbox-list" aria-label={t.snapshots.triggersGroupTitle}>
                <label className="safety-checkbox">
                  <input
                    type="checkbox"
                    checked={policy.triggers.onStableSave}
                    disabled={!policy.enabled || policySaving || readOnly}
                    onChange={(event) =>
                      setPolicy((prev) => ({
                        ...prev,
                        triggers: { ...prev.triggers, onStableSave: event.target.checked },
                      }))
                    }
                  />
                  <span>{t.snapshots.onStableSave}</span>
                </label>

                <label className="safety-checkbox">
                  <input
                    type="checkbox"
                    checked={policy.triggers.onSetFinal}
                    disabled={!policy.enabled || policySaving || readOnly}
                    onChange={(event) =>
                      setPolicy((prev) => ({
                        ...prev,
                        triggers: { ...prev.triggers, onSetFinal: event.target.checked },
                      }))
                    }
                  />
                  <span>{t.snapshots.onSetFinal}</span>
                </label>

                <label className="safety-checkbox">
                  <input
                    type="checkbox"
                    checked={policy.triggers.onDelivery}
                    disabled={!policy.enabled || policySaving || readOnly}
                    onChange={(event) =>
                      setPolicy((prev) => ({
                        ...prev,
                        triggers: { ...prev.triggers, onDelivery: event.target.checked },
                      }))
                    }
                  />
                  <span>{t.snapshots.onDelivery}</span>
                </label>

                <label className="safety-checkbox">
                  <input
                    type="checkbox"
                    checked={policy.triggers.beforeHighRiskOp}
                    disabled={!policy.enabled || policySaving || readOnly}
                    onChange={(event) =>
                      setPolicy((prev) => ({
                        ...prev,
                        triggers: { ...prev.triggers, beforeHighRiskOp: event.target.checked },
                      }))
                    }
                  />
                  <span>{t.snapshots.beforeHighRiskOp}</span>
                </label>
              </div>

              <div className="safety-field">
                <label htmlFor={`${idPrefix}-periodic-minutes`}>
                  {t.snapshots.periodicMinutesLabel}
                </label>
                <input
                  id={`${idPrefix}-periodic-minutes`}
                  type="number"
                  min={0}
                  step={5}
                  value={periodicMinutesDraft}
                  disabled={!policy.enabled || policySaving || readOnly}
                  onChange={(event) => setPeriodicMinutesDraft(event.target.value)}
                />
              </div>

              <div className="safety-banner" data-tone="success" role="note">
                <ShieldCheck aria-hidden="true" />
                <span>{t.snapshots.protectedNotice}</span>
              </div>

              {policyError && (
                <div className="safety-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <span>{policyError}</span>
                </div>
              )}

              {policyFeedback && (
                <div className="safety-banner" data-tone="success" role="status">
                  <ShieldCheck aria-hidden="true" />
                  <span>{policyFeedback}</span>
                </div>
              )}

              <div className="safety-actions-row">
                <button
                  type="submit"
                  className="safety-btn safety-btn-primary"
                  disabled={policySaving || readOnly}
                >
                  <Save aria-hidden="true" />
                  {policySaving ? t.snapshots.savingPolicy : t.snapshots.savePolicy}
                </button>
              </div>
            </form>
          </article>
        </div>
      )}

      {activeTab === 'health' && (
        <div
          id={`${idPrefix}-panel-health`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-health`}
          className="safety-panel"
        >
          <div className="safety-section-head">
            <h2>
              <Stethoscope aria-hidden="true" />
              {t.health.title}
            </h2>
            <button
              type="button"
              className="safety-btn"
              disabled={healthLoading}
              onClick={() => void loadHealthReport()}
            >
              <RefreshCw aria-hidden="true" />
              {healthLoading ? t.health.checking : t.health.runCheck}
            </button>
          </div>

          <div className="safety-banner" data-tone="warning" role="note">
            <ShieldAlert aria-hidden="true" />
            <span>{t.health.noAutoDeleteNotice}</span>
          </div>

          {healthError && (
            <div className="safety-banner" data-tone="danger" role="alert">
              <ShieldAlert aria-hidden="true" />
              <span>{healthError}</span>
            </div>
          )}

          {healthFeedback && (
            <div className="safety-banner" data-tone="success" role="status">
              <ShieldCheck aria-hidden="true" />
              <span>{healthFeedback}</span>
            </div>
          )}

          {healthLoading && !healthReport && (
            <p className="safety-muted" role="status">
              {t.health.checking}
            </p>
          )}

          {healthReport && (
            <>
              <div className="safety-summary-bar">
                <span className="safety-summary-strong">
                  {healthReport.issues.length > 0
                    ? t.health.issueCount(numberFormat.format(healthReport.issues.length))
                    : t.health.noIssues}
                </span>
                <span className="safety-badge">
                  {t.health.reclaimableLabel(formatSafetyBytes(totalReclaimableBytes, language))}
                </span>
              </div>

              <div className="safety-health-groups">
                {HEALTH_ISSUE_KINDS.map((kind) => {
                  const items = groupedIssues[kind]
                  const kindCopy = t.health.kinds[kind]
                  return (
                    <section
                      key={kind}
                      className="safety-health-group"
                      data-issue-kind={kind}
                      data-tone={kindCopy.tone}
                      aria-label={kindCopy.title}
                    >
                      <div className="safety-section-head">
                        <h3>{kindCopy.title}</h3>
                        <span
                          className="safety-badge"
                          data-tone={items.length > 0 ? kindCopy.tone : undefined}
                        >
                          {numberFormat.format(items.length)}
                        </span>
                      </div>
                      <p className="safety-muted">{kindCopy.hint}</p>

                      {items.length > 0 && (
                        <ul className="safety-issue-list">
                          {items.map((issue) => {
                            const actionLabel = t.health.actions[issue.action] ?? issue.action
                            return (
                              <li key={`${issue.kind}-${issue.targetId}`} className="safety-issue-item">
                                <div className="safety-issue-info">
                                  <span className="safety-issue-label">{issue.label}</span>
                                  <div className="safety-issue-meta">
                                    <span>{t.health.targetIdLabel(issue.targetId)}</span>
                                    {typeof issue.referenceCount === 'number' && (
                                      <span>
                                        {t.health.referencesLabel(
                                          numberFormat.format(issue.referenceCount),
                                        )}
                                      </span>
                                    )}
                                    {typeof issue.reclaimableBytes === 'number' &&
                                      issue.reclaimableBytes > 0 && (
                                        <span>
                                          {formatSafetyBytes(issue.reclaimableBytes, language)}
                                        </span>
                                      )}
                                  </div>
                                </div>
                                <button
                                  type="button"
                                  className="safety-btn"
                                  onClick={() => void handleHealthActionClick(issue)}
                                >
                                  {actionLabel}
                                </button>
                              </li>
                            )
                          })}
                        </ul>
                      )}
                    </section>
                  )
                })}
              </div>
            </>
          )}
        </div>
      )}

      {activeTab === 'history' && (
        <div
          id={`${idPrefix}-panel-history`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-history`}
          className="safety-panel"
        >
          <div className="safety-section-head">
            <h2>
              <History aria-hidden="true" />
              {t.tabs.history}
            </h2>
            <button
              type="button"
              className="safety-btn"
              disabled={historyLoading}
              onClick={() => void loadTrashAndHistory()}
            >
              <RefreshCw aria-hidden="true" />
              {t.history.refresh}
            </button>
          </div>

          {historyError && (
            <div className="safety-banner" data-tone="danger" role="alert">
              <ShieldAlert aria-hidden="true" />
              <span>{historyError}</span>
            </div>
          )}

          <article className="safety-card" aria-label={t.history.trashTitle}>
            <div className="safety-section-head">
              <h3>
                <Trash2 aria-hidden="true" />
                {t.history.trashTitle}
              </h3>
              {trashSummary && (
                <span className="safety-badge">
                  {t.history.trashRetention(numberFormat.format(trashSummary.retentionDays))}
                </span>
              )}
            </div>

            {historyLoading && !trashSummary && (
              <p className="safety-muted" role="status">
                {t.history.trashLoading}
              </p>
            )}

            {trashSummary && (
              <>
                <div
                  className="safety-banner"
                  data-tone={trashSummary.canDelete ? 'success' : 'warning'}
                  role="status"
                >
                  {trashSummary.canDelete ? (
                    <ShieldCheck aria-hidden="true" />
                  ) : (
                    <ShieldAlert aria-hidden="true" />
                  )}
                  <span>
                    {trashSummary.canDelete
                      ? t.history.trashDeleteAllowed
                      : t.history.trashDeleteDisabled}
                  </span>
                </div>

                <div className="safety-actions-row">
                  <button
                    type="button"
                    className="safety-btn"
                    disabled={!trashSummary.canDelete || readOnly}
                    aria-describedby={
                      !trashSummary.canDelete ? `${idPrefix}-trash-disabled-reason` : undefined
                    }
                  >
                    <Trash2 aria-hidden="true" />
                    {t.history.trashDeleteButton}
                  </button>
                  {!trashSummary.canDelete && (
                    <span id={`${idPrefix}-trash-disabled-reason`} className="safety-muted">
                      {t.history.trashDeleteDisabled}
                    </span>
                  )}
                </div>

                {trashFeedback && (
                  <div className="safety-banner" data-tone="success" role="status">
                    <ShieldCheck aria-hidden="true" />
                    <span>{trashFeedback}</span>
                  </div>
                )}

                {trashSummary.items.length === 0 ? (
                  <p className="safety-muted">{t.history.trashEmpty}</p>
                ) : (
                  <ul className="safety-trash-list">
                    {trashSummary.items.map((item) => (
                      <li key={item.id} className="safety-trash-item">
                        <div className="safety-issue-info">
                          <span className="safety-issue-label">{item.label}</span>
                          <div className="safety-issue-meta">
                            <span>{item.originalPath.join(' / ')}</span>
                            <span>{formatSafetyBytes(item.sizeBytes, language)}</span>
                            {item.source && (
                              <span>
                                {item.source === 'system'
                                  ? t.history.trashSourceSystem
                                  : t.history.trashSourceManaged}
                              </span>
                            )}
                          </div>
                        </div>
                        <button
                          type="button"
                          className="safety-btn"
                          disabled={readOnly}
                          onClick={() => void handleTrashRestore(item)}
                        >
                          <ArchiveRestore aria-hidden="true" />
                          {t.history.trashRestoreButton}
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
              </>
            )}
          </article>

          <article className="safety-card" aria-label={t.history.historiesTitle}>
            <div className="safety-section-head">
              <h3>
                <History aria-hidden="true" />
                {t.history.historiesTitle}
              </h3>
            </div>

            {historyLoading && !historySummary && (
              <p className="safety-muted" role="status">
                {t.history.historiesLoading}
              </p>
            )}

            {historySummary && (
              <div className="safety-history-columns">
                <section
                  className="safety-history-column"
                  data-history-lane="editUndo"
                  aria-label={t.history.editUndoTitle}
                >
                  <div className="safety-section-head">
                    <h3>{t.history.editUndoTitle}</h3>
                    <span className="safety-badge">{t.history.editUndoLifecycle}</span>
                  </div>
                  <div className="safety-history-count">
                    {t.history.entryCount(numberFormat.format(historySummary.editUndoCount))}
                  </div>
                  <p className="safety-muted">{t.history.editUndoScope}</p>
                </section>

                <section
                  className="safety-history-column"
                  data-history-lane="fileOpLog"
                  aria-label={t.history.fileOpTitle}
                >
                  <div className="safety-section-head">
                    <h3>{t.history.fileOpTitle}</h3>
                    <span className="safety-badge" data-tone="success">
                      {t.history.fileOpLifecycle}
                    </span>
                  </div>
                  <div className="safety-history-count">
                    {t.history.entryCount(numberFormat.format(historySummary.fileOpLogCount))}
                  </div>
                  <p className="safety-muted">{t.history.fileOpScope}</p>
                </section>

                <section
                  className="safety-history-column"
                  data-history-lane="businessTimeline"
                  aria-label={t.history.businessTitle}
                >
                  <div className="safety-section-head">
                    <h3>{t.history.businessTitle}</h3>
                    <span className="safety-badge">{t.history.businessLifecycle}</span>
                  </div>
                  <div className="safety-history-count">
                    {t.history.entryCount(
                      numberFormat.format(historySummary.businessTimelineCount),
                    )}
                  </div>
                  <p className="safety-muted">{t.history.businessScope}</p>
                </section>
              </div>
            )}
          </article>
        </div>
      )}

      {activeTab === 'output' && (
        <div
          id={`${idPrefix}-panel-output`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-output`}
          className="safety-panel"
        >
          <article className="safety-card" aria-label={t.output.title}>
            <div className="safety-section-head">
              <h2>
                <ShieldCheck aria-hidden="true" />
                {t.output.title}
              </h2>
              <button
                type="button"
                className="safety-btn"
                disabled={outputLoading}
                onClick={() => void loadOutputGuard(guardPolicy)}
              >
                <RefreshCw aria-hidden="true" />
                {outputLoading ? t.output.checking : t.output.runCheck}
              </button>
            </div>

            <div className="safety-field">
              <label htmlFor={`${idPrefix}-output-target`}>{t.output.targetLabel}</label>
              <select
                id={`${idPrefix}-output-target`}
                value={guardPolicy.target ?? 'export'}
                disabled={outputLoading}
                onChange={(event) => {
                  const nextTarget = event.target.value as OutputTarget
                  updateGuardPolicy((prev) => ({ ...prev, target: nextTarget }))
                }}
              >
                {OUTPUT_TARGETS.map((target) => (
                  <option key={target} value={target}>
                    {t.output.targets[target]}
                  </option>
                ))}
              </select>
            </div>

            <div className="safety-checkbox-list">
              <label className="safety-checkbox">
                <input
                  type="checkbox"
                  checked={Boolean(guardPolicy.excludePrivate)}
                  disabled={outputLoading}
                  onChange={(event) =>
                    updateGuardPolicy((prev) => ({
                      ...prev,
                      excludePrivate: event.target.checked,
                    }))
                  }
                />
                <span>{t.output.excludePrivateLabel}</span>
              </label>

              <label className="safety-checkbox">
                <input
                  type="checkbox"
                  checked={Boolean(guardPolicy.excludeInternal)}
                  disabled={outputLoading}
                  onChange={(event) =>
                    updateGuardPolicy((prev) => ({
                      ...prev,
                      excludeInternal: event.target.checked,
                    }))
                  }
                />
                <span>{t.output.excludeInternalLabel}</span>
              </label>

              <label className="safety-checkbox">
                <input
                  type="checkbox"
                  checked={Boolean(guardPolicy.stripAbsolutePath)}
                  disabled={outputLoading}
                  onChange={(event) =>
                    updateGuardPolicy((prev) => ({
                      ...prev,
                      stripAbsolutePath: event.target.checked,
                    }))
                  }
                />
                <span>{t.output.stripAbsolutePathLabel}</span>
              </label>

              <label className="safety-checkbox">
                <input
                  type="checkbox"
                  checked={Boolean(guardPolicy.stripGps)}
                  disabled={outputLoading}
                  onChange={(event) =>
                    updateGuardPolicy((prev) => ({
                      ...prev,
                      stripGps: event.target.checked,
                    }))
                  }
                />
                <span>{t.output.stripGpsLabel}</span>
              </label>

              <label className="safety-checkbox">
                <input
                  type="checkbox"
                  checked={Boolean(guardPolicy.stripInternalNotes)}
                  disabled={outputLoading}
                  onChange={(event) =>
                    updateGuardPolicy((prev) => ({
                      ...prev,
                      stripInternalNotes: event.target.checked,
                    }))
                  }
                />
                <span>{t.output.stripInternalNotesLabel}</span>
              </label>
            </div>

            {outputError && (
              <div className="safety-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{outputError}</span>
              </div>
            )}

            {outputLoading && !outputCheck && (
              <p className="safety-muted" role="status">
                {t.output.checking}
              </p>
            )}

            {outputCheck && (
              <>
                <div
                  className="safety-banner"
                  data-tone={outputCheck.allowed ? 'success' : 'danger'}
                  role={outputCheck.allowed ? 'status' : 'alert'}
                >
                  {outputCheck.allowed ? (
                    <ShieldCheck aria-hidden="true" />
                  ) : (
                    <ShieldAlert aria-hidden="true" />
                  )}
                  <span>
                    {outputCheck.allowed ? t.output.allowedBanner : t.output.blockedBanner}
                  </span>
                </div>

                {outputCheck.blockedReasons.length > 0 && (
                  <div className="safety-form" aria-label={t.output.blockedReasonsTitle}>
                    <span className="safety-summary-strong">{t.output.blockedReasonsTitle}</span>
                    <ul className="safety-reason-list">
                      {outputCheck.blockedReasons.map((reason) => (
                        <li key={reason} className="safety-reason-item">
                          {t.output.reasonLabels[reason] ?? reason}
                        </li>
                      ))}
                    </ul>
                  </div>
                )}

                <div className="safety-summary-bar">
                  <span className="safety-summary-strong">
                    {t.output.excludedCount(numberFormat.format(outputCheck.excludedCount))}
                  </span>
                </div>

                <div className="safety-form" aria-label={t.output.strippedTitle}>
                  <span className="safety-summary-strong">{t.output.strippedTitle}</span>
                  {outputCheck.strippedMetadata.length === 0 ? (
                    <p className="safety-muted">{t.output.strippedEmpty}</p>
                  ) : (
                    <ul className="safety-metadata-list">
                      {outputCheck.strippedMetadata.map((field) => (
                        <li key={field} className="safety-badge">
                          {t.output.metadataLabels[field] ?? field}
                        </li>
                      ))}
                    </ul>
                  )}
                </div>

                {outputFeedback && (
                  <div className="safety-banner" data-tone="success" role="status">
                    <ShieldCheck aria-hidden="true" />
                    <span>{outputFeedback}</span>
                  </div>
                )}

                <div className="safety-actions-row">
                  <button
                    type="button"
                    className="safety-btn safety-btn-primary"
                    disabled={!canConfirmOutput}
                    aria-describedby={
                      !outputCheck.allowed ? `${idPrefix}-output-blocked-reason` : undefined
                    }
                    onClick={() => void handleConfirmOutput()}
                  >
                    <ShieldCheck aria-hidden="true" />
                    {t.output.confirmOutput}
                  </button>
                  {!outputCheck.allowed && (
                    <span id={`${idPrefix}-output-blocked-reason`} className="safety-muted">
                      {t.output.blockedDisabledReason}
                    </span>
                  )}
                </div>
              </>
            )}
          </article>
        </div>
      )}
    </section>
  )
}
