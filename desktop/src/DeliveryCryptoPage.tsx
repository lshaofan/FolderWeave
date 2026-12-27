import { useEffect, useId, useMemo, useRef, useState, type FormEvent, type KeyboardEvent } from 'react'
import {
  Archive,
  CheckCircle2,
  FileArchive,
  FileCheck2,
  FolderSync,
  HardDrive,
  KeyRound,
  Layers,
  Lock,
  Package,
  Search,
  Send,
  ShieldAlert,
  ShieldCheck,
  Snowflake,
  Unlock,
} from 'lucide-react'
import {
  attemptUnlock,
  AUTO_LOCK_TRIGGERS,
  canRunDelivery,
  canRunExchangePlan,
  canWriteInWorkspace,
  createDefaultBackupConfig,
  createDefaultBackupRecords,
  createDefaultCrossModuleItems,
  createDefaultDeliveryPreflight,
  createDefaultDeliveryReport,
  createDefaultEncryptionLockState,
  createDefaultExchangePlan,
  createDefaultExclusiveFormats,
  createDefaultFreezeArchiveState,
  createDefaultPortableModeStatus,
  CROSS_MODULE_NODE_KIND_COUNT,
  DELIVERY_OUTPUT_MODES,
  DERIVED_SURFACES_COVERED,
  evaluateExclusiveFormat,
  lockWorkspace,
  REPORT_FORMATS,
  REPORT_PERIODS,
  summarizeCrossModuleParity,
  validateBackupDestination,
  VERIFIED_CROSS_MODULES,
  type AutoLockTrigger,
  type BackupConfig,
  type BackupRecord,
  type CrossModuleSummaryItem,
  type DeliveryOutputMode,
  type DeliveryPreflight,
  type DeliveryReport,
  type EncryptionLockState,
  type ExchangePackagePlan,
  type ExclusiveFormatEntry,
  type FreezeArchiveState,
  type PortableModeStatus,
  type ReportFormat,
  type ReportPeriod,
  type VerifiedCrossModule,
} from './bridge/delivery'
import { deliveryCopy, type DeliveryLanguage } from './DeliveryCopy'
import './styles/delivery.css'

export type DeliveryTab = 'crypto' | 'backup' | 'exchange' | 'freeze' | 'formats'

export type DeliveryCryptoPageProps = {
  language?: DeliveryLanguage
  initialTab?: DeliveryTab
  unlockPassphrase?: string
  initialEncryptionLock?: EncryptionLockState
  initialBackupConfig?: BackupConfig
  initialBackupRecords?: BackupRecord[]
  initialExchangePlan?: ExchangePackagePlan
  initialDeliveryPreflight?: DeliveryPreflight
  initialDeliveryReport?: DeliveryReport
  initialFreezeArchive?: FreezeArchiveState
  initialPortableMode?: PortableModeStatus
  initialExclusiveFormats?: ExclusiveFormatEntry[]
  initialCrossModuleItems?: CrossModuleSummaryItem[]
  initialSpaceId?: string
  onLanguageChange?: (language: DeliveryLanguage) => void
}

const TABS: readonly DeliveryTab[] = ['crypto', 'backup', 'exchange', 'freeze', 'formats'] as const

function tabIcon(tab: DeliveryTab) {
  switch (tab) {
    case 'crypto':
      return <Lock aria-hidden="true" />
    case 'backup':
      return <FileArchive aria-hidden="true" />
    case 'exchange':
      return <Package aria-hidden="true" />
    case 'freeze':
      return <Snowflake aria-hidden="true" />
    case 'formats':
      return <Layers aria-hidden="true" />
  }
}

export function DeliveryCryptoPage({
  language = 'zh',
  initialTab = 'crypto',
  unlockPassphrase = 'weave-key',
  initialEncryptionLock,
  initialBackupConfig,
  initialBackupRecords,
  initialExchangePlan,
  initialDeliveryPreflight,
  initialDeliveryReport,
  initialFreezeArchive,
  initialPortableMode,
  initialExclusiveFormats,
  initialCrossModuleItems,
  initialSpaceId = 'space-alpha',
  onLanguageChange,
}: DeliveryCryptoPageProps) {
  const [internalLanguage, setInternalLanguage] = useState<DeliveryLanguage>(language)
  useEffect(() => {
    setInternalLanguage(language)
  }, [language])

  const effectiveLanguage: DeliveryLanguage = onLanguageChange ? language : internalLanguage
  const t = deliveryCopy[effectiveLanguage]
  const numberFormat = useMemo(
    () => new Intl.NumberFormat(effectiveLanguage),
    [effectiveLanguage],
  )
  const idPrefix = useId()
  const tabRefs = useRef<Partial<Record<DeliveryTab, HTMLButtonElement | null>>>({})
  const [activeTab, setActiveTab] = useState<DeliveryTab>(initialTab)

  // Panel 1: Encryption & Lock (H02 / H03)
  const [encryptionLock, setEncryptionLock] = useState<EncryptionLockState>(
    () => initialEncryptionLock ?? createDefaultEncryptionLockState(),
  )
  const [passphraseInput, setPassphraseInput] = useState('')
  const [cryptoFeedback, setCryptoFeedback] = useState<string | null>(null)
  const [cryptoError, setCryptoError] = useState<string | null>(null)

  // Panel 2: Backup & Restore (H04)
  const [backupConfig, setBackupConfig] = useState<BackupConfig>(
    () => initialBackupConfig ?? createDefaultBackupConfig(),
  )
  const [backupRecords, setBackupRecords] = useState<BackupRecord[]>(
    () => initialBackupRecords ?? createDefaultBackupRecords(),
  )
  const [backupFeedback, setBackupFeedback] = useState<string | null>(null)

  // Panel 3: Offline Exchange, Delivery Center & Reports (H05-H08, H14)
  const [exchangePlan, setExchangePlan] = useState<ExchangePackagePlan>(
    () => initialExchangePlan ?? createDefaultExchangePlan(),
  )
  const [exchangeFeedback, setExchangeFeedback] = useState<string | null>(null)
  const [exchangeError, setExchangeError] = useState<string | null>(null)

  const [deliveryPreflight, setDeliveryPreflight] = useState<DeliveryPreflight>(
    () => initialDeliveryPreflight ?? createDefaultDeliveryPreflight(),
  )
  const [deliveryFeedback, setDeliveryFeedback] = useState<string | null>(null)

  const [deliveryReport, setDeliveryReport] = useState<DeliveryReport>(
    () => initialDeliveryReport ?? createDefaultDeliveryReport(),
  )
  const [reportFeedback, setReportFeedback] = useState<string | null>(null)

  // Panel 4: Freeze, Archive & Portable (H09 / H10)
  const [freezeArchive, setFreezeArchive] = useState<FreezeArchiveState>(
    () => initialFreezeArchive ?? createDefaultFreezeArchiveState(),
  )
  const [archiveFeedback, setArchiveFeedback] = useState<string | null>(null)
  const [portableMode, setPortableMode] = useState<PortableModeStatus>(
    () => initialPortableMode ?? createDefaultPortableModeStatus(),
  )

  // Panel 5: 7 Exclusive Formats & Cross-Module Summary (H11 / H12 / H13)
  const [exclusiveFormats, setExclusiveFormats] = useState<ExclusiveFormatEntry[]>(
    () => initialExclusiveFormats ?? createDefaultExclusiveFormats(),
  )
  const [crossModuleItems] = useState<CrossModuleSummaryItem[]>(
    () => initialCrossModuleItems ?? createDefaultCrossModuleItems(),
  )
  const [activeSpaceId, setActiveSpaceId] = useState<string>(initialSpaceId)
  const [moduleFilter, setModuleFilter] = useState<VerifiedCrossModule | 'all'>('all')
  const [crossModuleQuery, setCrossModuleQuery] = useState('')

  const backupValidation = useMemo(
    () => validateBackupDestination(backupConfig.projectRootPath, backupConfig.targetPath),
    [backupConfig.projectRootPath, backupConfig.targetPath],
  )
  const writeGate = useMemo(
    () => canWriteInWorkspace(freezeArchive, portableMode, encryptionLock),
    [encryptionLock, freezeArchive, portableMode],
  )
  const exchangeCheck = useMemo(() => canRunExchangePlan(exchangePlan), [exchangePlan])
  const deliveryCheck = useMemo(() => canRunDelivery(deliveryPreflight), [deliveryPreflight])
  const crossModuleSummary = useMemo(
    () =>
      summarizeCrossModuleParity(crossModuleItems, {
        activeSpaceId,
        moduleFilter,
        query: crossModuleQuery,
        locked: encryptionLock.locked,
      }),
    [activeSpaceId, crossModuleItems, crossModuleQuery, encryptionLock.locked, moduleFilter],
  )
  const availableSpaces = useMemo(
    () => Array.from(new Set(crossModuleItems.map((item) => item.spaceId))),
    [crossModuleItems],
  )

  function handleLanguageToggle() {
    const next: DeliveryLanguage = effectiveLanguage === 'zh' ? 'en' : 'zh'
    if (onLanguageChange) {
      onLanguageChange(next)
    } else {
      setInternalLanguage(next)
    }
  }

  function handleTabKeyDown(event: KeyboardEvent<HTMLButtonElement>, current: DeliveryTab) {
    const index = TABS.indexOf(current)
    if (index < 0) return

    let nextIndex: number | null = null
    if (event.key === 'ArrowRight') {
      nextIndex = (index + 1) % TABS.length
    } else if (event.key === 'ArrowLeft') {
      nextIndex = (index - 1 + TABS.length) % TABS.length
    } else if (event.key === 'Home') {
      nextIndex = 0
    } else if (event.key === 'End') {
      nextIndex = TABS.length - 1
    }

    if (nextIndex === null) return
    event.preventDefault()
    const nextTab = TABS[nextIndex]
    if (!nextTab) return
    setActiveTab(nextTab)
    tabRefs.current[nextTab]?.focus()
  }

  function handleToggleTrigger(trigger: AutoLockTrigger) {
    setEncryptionLock((current) => {
      const exists = current.triggers.includes(trigger)
      const nextTriggers = exists
        ? current.triggers.filter((item) => item !== trigger)
        : [...current.triggers, trigger]
      return { ...current, triggers: nextTriggers }
    })
  }

  function handleLockWorkspace() {
    setEncryptionLock((current) => lockWorkspace(current))
    setCryptoError(null)
    setCryptoFeedback(t.cryptoSection.lockSuccess)
    setPassphraseInput('')
  }

  function handleUnlockSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setCryptoFeedback(null)
    const outcome = attemptUnlock(encryptionLock, passphraseInput, unlockPassphrase)
    setEncryptionLock(outcome.state)
    if (outcome.accepted) {
      setCryptoError(null)
      setCryptoFeedback(t.cryptoSection.unlockSuccess)
      setPassphraseInput('')
    } else {
      setCryptoError(
        t.cryptoSection.wrongKeyAlert(numberFormat.format(outcome.state.wrongKeyAttempts)),
      )
    }
  }

  function handleCreateBackup(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setBackupFeedback(null)
    if (!backupValidation.valid || !writeGate.allowed) return
    const nextIndex = backupRecords.length + 1
    const nextId = `bak-20261220-${String(nextIndex).padStart(2, '0')}`
    const mustEncrypt = encryptionLock.encryptionEnabled || backupConfig.encrypted
    const created: BackupRecord = {
      id: nextId,
      createdAt: '2026-12-20 18:55',
      targetPath: `${backupConfig.targetPath.replace(/\/+$/, '')}/${nextId}.fwbackup`,
      targetPathOutsideProject: true,
      sha256: '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08',
      verified: true,
      encrypted: mustEncrypt,
      sizeBytes: 2048000,
    }
    setBackupRecords((current) => [created, ...current])
    setBackupFeedback(t.backupSection.backupCreatedFeedback(nextId))
  }

  function handleImportExchange() {
    setExchangeFeedback(null)
    setExchangeError(null)
    if (!exchangeCheck.allowed || !writeGate.allowed) {
      setExchangeError(t.exchangeSection.importBlockedAlert)
      return
    }
    setExchangePlan((current) => ({ ...current, idempotentApplied: true }))
    setExchangeFeedback(t.exchangeSection.importSuccess(exchangePlan.packageId))
  }

  function handleRunDelivery(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setDeliveryFeedback(null)
    if (!deliveryCheck.allowed || !writeGate.allowed) return
    const modeLabel = t.exchangeSection.outputModes[deliveryPreflight.outputMode]
    setDeliveryFeedback(
      t.exchangeSection.deliverySuccess(deliveryPreflight.recipient.trim(), modeLabel),
    )
  }

  function handleGenerateReport(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const periodLabel = t.exchangeSection.periods[deliveryReport.period]
    const formatLabel = t.exchangeSection.formats[deliveryReport.selectedFormat]
    setDeliveryReport((current) => ({
      ...current,
      generatedCount: current.generatedCount + 1,
      reproducibleClaimAllowed: deliveryCheck.reproducibleClaimAllowed,
    }))
    setReportFeedback(t.exchangeSection.reportSuccess(formatLabel, periodLabel))
  }

  function handleToggleFormatCorrupted(extension: ExclusiveFormatEntry['extension']) {
    setExclusiveFormats((current) =>
      current.map((entry) =>
        entry.extension === extension ? { ...entry, corrupted: !entry.corrupted } : entry,
      ),
    )
  }

  return (
    <section className="delivery-hub" aria-label={t.title}>
      <header className="delivery-header">
        <h1>{t.title}</h1>
        <small>{effectiveLanguage === 'zh' ? '演示模式 · 实际打包请从项目画布发起' : 'Demo · Package files from the project canvas'}</small>
        <div className="delivery-header-actions">
          <button type="button" className="delivery-btn" onClick={handleLanguageToggle}>
            {t.languageToggle}
          </button>
        </div>
      </header>

      {encryptionLock.locked && (
        <div className="delivery-banner" data-tone="warning" role="status">
          <Lock aria-hidden="true" />
          <span>{t.lockedBanner}</span>
        </div>
      )}

      {freezeArchive.frozen && (
        <div className="delivery-banner" data-tone="warning" role="status">
          <Snowflake aria-hidden="true" />
          <span>{t.frozenBanner}</span>
        </div>
      )}

      {portableMode.enabled && !portableMode.driveConnected && (
        <div className="delivery-banner" data-tone="danger" role="alert">
          <HardDrive aria-hidden="true" />
          <span>{t.portableDisconnectedBanner}</span>
        </div>
      )}

      <div className="delivery-tablist" role="tablist" aria-label={t.tablistLabel}>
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
              className="delivery-tab"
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

      {activeTab === 'crypto' && (
        <div
          id={`${idPrefix}-panel-crypto`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-crypto`}
          className="delivery-panel"
        >
          <article className="delivery-card" aria-label={t.cryptoSection.title}>
            <div className="delivery-section-head">
              <h2>
                <KeyRound aria-hidden="true" />
                {t.cryptoSection.title}
              </h2>
              <div className="delivery-badge-row">
                <span
                  className="delivery-badge"
                  data-tone={encryptionLock.encryptionEnabled ? 'accent' : undefined}
                >
                  {encryptionLock.encryptionEnabled
                    ? t.cryptoSection.enabledBadge
                    : t.cryptoSection.defaultOffBadge}
                </span>
                <span
                  className="delivery-badge"
                  data-tone={encryptionLock.locked ? 'warning' : 'success'}
                >
                  {encryptionLock.locked
                    ? t.cryptoSection.lockedStateBadge
                    : t.cryptoSection.unlockedStateBadge}
                </span>
                {encryptionLock.staleResponseBlocked && (
                  <span className="delivery-badge" data-tone="warning">
                    {t.cryptoSection.staleBlockedBadge}
                  </span>
                )}
                <span className="delivery-badge">{t.cryptoSection.reauthRequiredBadge}</span>
              </div>
            </div>

            <div className="delivery-banner" data-tone="warning" role="note">
              <ShieldAlert aria-hidden="true" />
              <span>{t.cryptoSection.noOnlineRecoveryNotice}</span>
            </div>

            <div className="delivery-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.cryptoSection.noOriginalModificationNotice}</span>
            </div>

            <div className="delivery-checkbox-list delivery-checkbox-list-two">
              <label className="delivery-checkbox">
                <input
                  type="checkbox"
                  checked={encryptionLock.encryptionEnabled}
                  onChange={(event) => {
                    const enabled = event.target.checked
                    setEncryptionLock((current) => ({ ...current, encryptionEnabled: enabled }))
                    if (enabled) {
                      setBackupConfig((current) => ({ ...current, encrypted: true }))
                    }
                  }}
                />
                <span>{t.cryptoSection.encryptionLabel}</span>
              </label>

              <label className="delivery-checkbox">
                <input
                  type="checkbox"
                  checked={encryptionLock.appLockEnabled}
                  onChange={(event) =>
                    setEncryptionLock((current) => ({
                      ...current,
                      appLockEnabled: event.target.checked,
                    }))
                  }
                />
                <span>{t.cryptoSection.appLockLabel}</span>
              </label>
            </div>

            <div className="delivery-section-head">
              <h3>{t.cryptoSection.triggersTitle}</h3>
            </div>
            <div className="delivery-checkbox-list">
              {AUTO_LOCK_TRIGGERS.map((trigger) => (
                <label key={trigger} className="delivery-checkbox">
                  <input
                    type="checkbox"
                    checked={encryptionLock.triggers.includes(trigger)}
                    onChange={() => handleToggleTrigger(trigger)}
                  />
                  <span>{t.cryptoSection.triggers[trigger]}</span>
                </label>
              ))}
            </div>
          </article>

          <article className="delivery-card" aria-label={t.cryptoSection.lockStatusTitle}>
            <div className="delivery-section-head">
              <h2>
                {encryptionLock.locked ? <Lock aria-hidden="true" /> : <Unlock aria-hidden="true" />}
                {t.cryptoSection.lockStatusTitle}
              </h2>
              <button
                type="button"
                className="delivery-btn delivery-btn-danger"
                disabled={encryptionLock.locked}
                onClick={handleLockWorkspace}
              >
                <Lock aria-hidden="true" />
                <span>{t.cryptoSection.lockNowAction}</span>
              </button>
            </div>

            {cryptoError && (
              <div className="delivery-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{cryptoError}</span>
              </div>
            )}

            {cryptoFeedback && (
              <div className="delivery-banner" data-tone="success" role="status">
                <CheckCircle2 aria-hidden="true" />
                <span>{cryptoFeedback}</span>
              </div>
            )}

            {encryptionLock.locked && (
              <form className="delivery-form" onSubmit={handleUnlockSubmit} noValidate>
                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-unlock-passphrase`}>
                    {t.cryptoSection.passphraseLabel}
                  </label>
                  <input
                    id={`${idPrefix}-unlock-passphrase`}
                    type="password"
                    value={passphraseInput}
                    placeholder={t.cryptoSection.passphrasePlaceholder}
                    onChange={(event) => setPassphraseInput(event.target.value)}
                  />
                </div>
                <div className="delivery-actions-row">
                  <button type="submit" className="delivery-btn delivery-btn-primary">
                    <Unlock aria-hidden="true" />
                    <span>{t.cryptoSection.unlockAction}</span>
                  </button>
                </div>
              </form>
            )}

            <div className="delivery-section-head">
              <h3>{t.cryptoSection.derivedSurfacesTitle}</h3>
            </div>
            <ul className="delivery-surface-grid">
              {DERIVED_SURFACES_COVERED.map((surface) => {
                const isSurfaceLocked =
                  encryptionLock.locked && encryptionLock.coveredDerivedSurfaces.includes(surface)
                return (
                  <li
                    key={surface}
                    className="delivery-surface-item"
                    data-surface={surface}
                    data-locked={isSurfaceLocked ? 'true' : 'false'}
                  >
                    <span>{t.cryptoSection.derivedSurfaces[surface]}</span>
                    <span
                      className="delivery-badge"
                      data-tone={isSurfaceLocked ? 'warning' : 'success'}
                    >
                      {isSurfaceLocked
                        ? t.cryptoSection.derivedSurfaceLocked
                        : t.cryptoSection.derivedSurfaceActive}
                    </span>
                  </li>
                )
              })}
            </ul>
          </article>
        </div>
      )}

      {activeTab === 'backup' && (
        <div
          id={`${idPrefix}-panel-backup`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-backup`}
          className="delivery-panel"
        >
          <article className="delivery-card" aria-label={t.backupSection.title}>
            <div className="delivery-section-head">
              <h2>
                <FileArchive aria-hidden="true" />
                {t.backupSection.title}
              </h2>
              <div className="delivery-badge-row">
                <span
                  className="delivery-badge"
                  data-tone={backupConfig.autoBackupEnabled ? 'accent' : undefined}
                >
                  {backupConfig.autoBackupEnabled
                    ? t.backupSection.autoBackupOnBadge
                    : t.backupSection.autoBackupDefaultOffBadge}
                </span>
                <span
                  className="delivery-badge"
                  data-tone={
                    encryptionLock.encryptionEnabled || backupConfig.encrypted
                      ? 'accent'
                      : 'success'
                  }
                >
                  {encryptionLock.encryptionEnabled || backupConfig.encrypted
                    ? t.backupSection.encryptedBackupBadge
                    : t.backupSection.plainBackupBadge}
                </span>
              </div>
            </div>

            <div className="delivery-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.backupSection.encryptedPolicyNotice}</span>
            </div>

            <form className="delivery-form" onSubmit={handleCreateBackup} noValidate>
              <label className="delivery-checkbox">
                <input
                  type="checkbox"
                  checked={backupConfig.autoBackupEnabled}
                  onChange={(event) =>
                    setBackupConfig((current) => ({
                      ...current,
                      autoBackupEnabled: event.target.checked,
                    }))
                  }
                />
                <span>{t.backupSection.autoBackupLabel}</span>
              </label>

              <div className="delivery-field-grid">
                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-daily-keep`}>{t.backupSection.dailyKeepLabel}</label>
                  <input
                    id={`${idPrefix}-daily-keep`}
                    type="number"
                    min={1}
                    max={90}
                    value={backupConfig.dailyKeep}
                    onChange={(event) =>
                      setBackupConfig((current) => ({
                        ...current,
                        dailyKeep: Math.max(1, Number(event.target.value) || 1),
                      }))
                    }
                  />
                </div>

                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-weekly-keep`}>
                    {t.backupSection.weeklyKeepLabel}
                  </label>
                  <input
                    id={`${idPrefix}-weekly-keep`}
                    type="number"
                    min={1}
                    max={52}
                    value={backupConfig.weeklyKeep}
                    onChange={(event) =>
                      setBackupConfig((current) => ({
                        ...current,
                        weeklyKeep: Math.max(1, Number(event.target.value) || 1),
                      }))
                    }
                  />
                </div>

                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-project-root`}>
                    {t.backupSection.projectRootLabel}
                  </label>
                  <input
                    id={`${idPrefix}-project-root`}
                    type="text"
                    value={backupConfig.projectRootPath}
                    readOnly
                  />
                </div>
              </div>

              <div className="delivery-field">
                <label htmlFor={`${idPrefix}-backup-target`}>{t.backupSection.targetPathLabel}</label>
                <input
                  id={`${idPrefix}-backup-target`}
                  type="text"
                  value={backupConfig.targetPath}
                  placeholder={t.backupSection.targetPathPlaceholder}
                  onChange={(event) => {
                    const nextTarget = event.target.value
                    const check = validateBackupDestination(backupConfig.projectRootPath, nextTarget)
                    setBackupConfig((current) => ({
                      ...current,
                      targetPath: nextTarget,
                      targetPathOutsideProject: check.targetPathOutsideProject,
                    }))
                  }}
                />
              </div>

              {backupValidation.reason === 'inside_project' && (
                <div className="delivery-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <span>{t.backupSection.pathInsideProjectAlert}</span>
                </div>
              )}

              {backupValidation.reason === 'empty' && (
                <div className="delivery-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <span>{t.backupSection.pathEmptyAlert}</span>
                </div>
              )}

              {backupValidation.valid && (
                <div className="delivery-badge-row">
                  <span className="delivery-badge" data-tone="success">
                    {t.backupSection.pathValidBadge}
                  </span>
                </div>
              )}

              {backupFeedback && (
                <div className="delivery-banner" data-tone="success" role="status">
                  <CheckCircle2 aria-hidden="true" />
                  <span>{backupFeedback}</span>
                </div>
              )}

              <div className="delivery-actions-row">
                <button
                  type="submit"
                  className="delivery-btn delivery-btn-primary"
                  disabled={!backupValidation.valid || !writeGate.allowed}
                >
                  <FileCheck2 aria-hidden="true" />
                  <span>{t.backupSection.runBackupAction}</span>
                </button>
              </div>
            </form>
          </article>

          <article className="delivery-card" aria-label={t.backupSection.recordsTitle}>
            <div className="delivery-section-head">
              <h2>
                <ShieldCheck aria-hidden="true" />
                {t.backupSection.recordsTitle}
              </h2>
            </div>

            <ul className="delivery-list">
              {backupRecords.map((record) => (
                <li
                  key={record.id}
                  className="delivery-item-card"
                  data-tone={record.verified ? 'success' : 'warning'}
                >
                  <div className="delivery-item-head">
                    <div className="delivery-item-title-row">
                      <span className="delivery-item-title">{record.id}</span>
                      <span
                        className="delivery-badge"
                        data-tone={record.verified ? 'success' : 'warning'}
                      >
                        {record.verified
                          ? t.backupSection.verifiedBadge
                          : t.backupSection.unverifiedBadge}
                      </span>
                      {record.targetPathOutsideProject && (
                        <span className="delivery-badge">
                          {t.backupSection.outsideProjectBadge}
                        </span>
                      )}
                      {record.encrypted && (
                        <span className="delivery-badge" data-tone="accent">
                          {t.backupSection.encryptedBackupBadge}
                        </span>
                      )}
                    </div>
                    <span className="delivery-muted">{record.createdAt}</span>
                  </div>
                  <div className="delivery-meta-row">
                    <span>{record.targetPath}</span>
                  </div>
                  <div className="delivery-meta-row">
                    <span>{t.backupSection.hashLabel}:</span>
                    <code className="delivery-code">{record.sha256}</code>
                  </div>
                </li>
              ))}
            </ul>
          </article>
        </div>
      )}

      {activeTab === 'exchange' && (
        <div
          id={`${idPrefix}-panel-exchange`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-exchange`}
          className="delivery-panel"
        >
          <article className="delivery-card" aria-label={t.exchangeSection.exchangeTitle}>
            <div className="delivery-section-head">
              <h2>
                <FolderSync aria-hidden="true" />
                {t.exchangeSection.exchangeTitle}
              </h2>
              <div className="delivery-badge-row">
                <span className="delivery-badge" data-tone="warning">
                  {t.exchangeSection.conflictStrategyBadge}
                </span>
                {exchangePlan.idempotentApplied && (
                  <span className="delivery-badge" data-tone="success">
                    {t.exchangeSection.importIdempotentBadge}
                  </span>
                )}
              </div>
            </div>

            <div className="delivery-field-grid">
              <div className="delivery-field">
                <label htmlFor={`${idPrefix}-exchange-kind`}>
                  {t.exchangeSection.packageKindLabel}
                </label>
                <select
                  id={`${idPrefix}-exchange-kind`}
                  value={exchangePlan.kind}
                  onChange={(event) =>
                    setExchangePlan((current) => ({
                      ...current,
                      kind: event.target.value as ExchangePackagePlan['kind'],
                      idempotentApplied: false,
                    }))
                  }
                >
                  <option value="full">{t.exchangeSection.kindFull}</option>
                  <option value="incremental">{t.exchangeSection.kindIncremental}</option>
                </select>
              </div>

              <div className="delivery-field">
                <label htmlFor={`${idPrefix}-package-id`}>{t.exchangeSection.packageIdLabel}</label>
                <input
                  id={`${idPrefix}-package-id`}
                  type="text"
                  value={exchangePlan.packageId}
                  onChange={(event) =>
                    setExchangePlan((current) => ({
                      ...current,
                      packageId: event.target.value,
                      idempotentApplied: false,
                    }))
                  }
                />
              </div>

              <div className="delivery-field">
                <label htmlFor={`${idPrefix}-baseline-id`}>
                  {t.exchangeSection.baselineIdLabel}
                </label>
                <input
                  id={`${idPrefix}-baseline-id`}
                  type="text"
                  value={exchangePlan.baselineId ?? ''}
                  disabled={exchangePlan.kind === 'full'}
                  onChange={(event) =>
                    setExchangePlan((current) => ({
                      ...current,
                      baselineId: event.target.value || null,
                    }))
                  }
                />
              </div>
            </div>

            <div className="delivery-checkbox-list">
              <label className="delivery-checkbox">
                <input
                  type="checkbox"
                  checked={exchangePlan.recoveryCopyReady}
                  onChange={(event) =>
                    setExchangePlan((current) => ({
                      ...current,
                      recoveryCopyReady: event.target.checked,
                    }))
                  }
                />
                <span>{t.exchangeSection.recoveryCopyLabel}</span>
              </label>

              <label className="delivery-checkbox">
                <input
                  type="checkbox"
                  checked={exchangePlan.sourceChangedDuringPack}
                  onChange={(event) =>
                    setExchangePlan((current) => ({
                      ...current,
                      sourceChangedDuringPack: event.target.checked,
                    }))
                  }
                />
                <span>{t.exchangeSection.sourceChangedLabel}</span>
              </label>

              <label className="delivery-checkbox">
                <input
                  type="checkbox"
                  checked={Boolean(exchangePlan.isDeliveryDiffOnly)}
                  onChange={(event) =>
                    setExchangePlan((current) => ({
                      ...current,
                      isDeliveryDiffOnly: event.target.checked,
                    }))
                  }
                />
                <span>{t.exchangeSection.deliveryDiffLabel}</span>
              </label>
            </div>

            <div className="delivery-badge-row">
              <span className="delivery-badge" data-tone="success">
                {t.exchangeSection.diffAdded(numberFormat.format(exchangePlan.added.length))}
              </span>
              <span className="delivery-badge" data-tone="accent">
                {t.exchangeSection.diffModified(numberFormat.format(exchangePlan.modified.length))}
              </span>
              <span className="delivery-badge" data-tone="danger">
                {t.exchangeSection.diffDeleted(numberFormat.format(exchangePlan.deleted.length))}
              </span>
            </div>

            {(exchangeCheck.reasons.includes('missing_baseline') ||
              exchangeCheck.reasons.includes('delivery_diff_not_incremental')) && (
              <div className="delivery-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{t.exchangeSection.baselineRequiredAlert}</span>
              </div>
            )}

            <div className="delivery-section-head">
              <h3>
                {t.exchangeSection.conflictsTitle(
                  numberFormat.format(exchangePlan.conflicts.length),
                )}
              </h3>
            </div>
            <ul className="delivery-list">
              {exchangePlan.conflicts.map((conflict) => (
                <li key={conflict.id} className="delivery-item-card" data-tone="warning">
                  <div className="delivery-item-head">
                    <span className="delivery-item-title">{conflict.path}</span>
                    <span className="delivery-badge" data-tone="warning">
                      {t.exchangeSection.conflictStrategyBadge}
                    </span>
                  </div>
                  <div className="delivery-meta-row">
                    <span>
                      {t.exchangeSection.conflictLocalLabel}: {conflict.localSummary}
                    </span>
                    <span>
                      {t.exchangeSection.conflictIncomingLabel}: {conflict.incomingSummary}
                    </span>
                  </div>
                </li>
              ))}
            </ul>

            {exchangeError && (
              <div className="delivery-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{exchangeError}</span>
              </div>
            )}

            {exchangeFeedback && (
              <div className="delivery-banner" data-tone="success" role="status">
                <CheckCircle2 aria-hidden="true" />
                <span>{exchangeFeedback}</span>
              </div>
            )}

            <div className="delivery-actions-row">
              <button
                type="button"
                className="delivery-btn delivery-btn-primary"
                disabled={!exchangeCheck.allowed || !writeGate.allowed}
                onClick={handleImportExchange}
              >
                <FolderSync aria-hidden="true" />
                <span>{t.exchangeSection.importAction}</span>
              </button>
            </div>
          </article>

          <article className="delivery-card" aria-label={t.exchangeSection.deliveryTitle}>
            <div className="delivery-section-head">
              <h2>
                <Send aria-hidden="true" />
                {t.exchangeSection.deliveryTitle}
              </h2>
              <span className="delivery-badge" data-tone="accent">
                {t.exchangeSection.autoSendDisabledBadge}
              </span>
            </div>

            <form className="delivery-form" onSubmit={handleRunDelivery} noValidate>
              <div className="delivery-field-grid delivery-field-grid-two">
                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-delivery-recipient`}>
                    {t.exchangeSection.recipientLabel}
                  </label>
                  <input
                    id={`${idPrefix}-delivery-recipient`}
                    type="text"
                    value={deliveryPreflight.recipient}
                    placeholder={t.exchangeSection.recipientPlaceholder}
                    onChange={(event) =>
                      setDeliveryPreflight((current) => ({
                        ...current,
                        recipient: event.target.value,
                      }))
                    }
                  />
                </div>

                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-delivery-mode`}>
                    {t.exchangeSection.outputModeLabel}
                  </label>
                  <select
                    id={`${idPrefix}-delivery-mode`}
                    value={deliveryPreflight.outputMode}
                    onChange={(event) =>
                      setDeliveryPreflight((current) => ({
                        ...current,
                        outputMode: event.target.value as DeliveryOutputMode,
                      }))
                    }
                  >
                    {DELIVERY_OUTPUT_MODES.map((mode) => (
                      <option key={mode} value={mode}>
                        {t.exchangeSection.outputModes[mode]}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              <div className="delivery-field-grid">
                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-private-blocked`}>
                    {t.exchangeSection.privateBlockedLabel}
                  </label>
                  <input
                    id={`${idPrefix}-private-blocked`}
                    type="number"
                    min={0}
                    value={deliveryPreflight.privateBlockedCount}
                    onChange={(event) =>
                      setDeliveryPreflight((current) => ({
                        ...current,
                        privateBlockedCount: Math.max(0, Number(event.target.value) || 0),
                      }))
                    }
                  />
                </div>

                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-revoked-blocked`}>
                    {t.exchangeSection.revokedBlockedLabel}
                  </label>
                  <input
                    id={`${idPrefix}-revoked-blocked`}
                    type="number"
                    min={0}
                    value={deliveryPreflight.revokedBlockedCount}
                    onChange={(event) =>
                      setDeliveryPreflight((current) => ({
                        ...current,
                        revokedBlockedCount: Math.max(0, Number(event.target.value) || 0),
                      }))
                    }
                  />
                </div>

                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-missing-bytes`}>
                    {t.exchangeSection.missingBytesLabel}
                  </label>
                  <input
                    id={`${idPrefix}-missing-bytes`}
                    type="number"
                    min={0}
                    value={deliveryPreflight.missingBytesCount}
                    onChange={(event) =>
                      setDeliveryPreflight((current) => ({
                        ...current,
                        missingBytesCount: Math.max(0, Number(event.target.value) || 0),
                      }))
                    }
                  />
                </div>
              </div>

              <div className="delivery-badge-row">
                <span className="delivery-badge">
                  {t.exchangeSection.missingFinalsCount(
                    numberFormat.format(deliveryPreflight.missingFinals.length),
                  )}
                </span>
                <span className="delivery-badge">
                  {t.exchangeSection.duplicatesCount(
                    numberFormat.format(deliveryPreflight.duplicates.length),
                  )}
                </span>
                {deliveryCheck.allowed && (
                  <span className="delivery-badge" data-tone="success">
                    {t.exchangeSection.preflightPassBadge}
                  </span>
                )}
              </div>

              {!deliveryCheck.allowed && (
                <div className="delivery-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <span>{t.exchangeSection.preflightBlockedAlert}</span>
                </div>
              )}

              {!deliveryCheck.reproducibleClaimAllowed && (
                <div className="delivery-banner" data-tone="warning" role="note">
                  <ShieldAlert aria-hidden="true" />
                  <span>{t.exchangeSection.missingBytesWarning}</span>
                </div>
              )}

              {deliveryFeedback && (
                <div className="delivery-banner" data-tone="success" role="status">
                  <CheckCircle2 aria-hidden="true" />
                  <span>{deliveryFeedback}</span>
                </div>
              )}

              <div className="delivery-actions-row">
                <button
                  type="submit"
                  className="delivery-btn delivery-btn-primary"
                  disabled={!deliveryCheck.allowed || !writeGate.allowed}
                >
                  <Package aria-hidden="true" />
                  <span>{t.exchangeSection.runDeliveryAction}</span>
                </button>
              </div>
            </form>
          </article>

          <article className="delivery-card" aria-label={t.exchangeSection.reportTitle}>
            <div className="delivery-section-head">
              <h2>
                <FileCheck2 aria-hidden="true" />
                {t.exchangeSection.reportTitle}
              </h2>
            </div>

            <form className="delivery-form" onSubmit={handleGenerateReport} noValidate>
              <div className="delivery-field-grid delivery-field-grid-two">
                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-report-period`}>
                    {t.exchangeSection.periodLabel}
                  </label>
                  <select
                    id={`${idPrefix}-report-period`}
                    value={deliveryReport.period}
                    onChange={(event) =>
                      setDeliveryReport((current) => ({
                        ...current,
                        period: event.target.value as ReportPeriod,
                      }))
                    }
                  >
                    {REPORT_PERIODS.map((period) => (
                      <option key={period} value={period}>
                        {t.exchangeSection.periods[period]}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="delivery-field">
                  <label htmlFor={`${idPrefix}-report-format`}>
                    {t.exchangeSection.formatLabel}
                  </label>
                  <select
                    id={`${idPrefix}-report-format`}
                    value={deliveryReport.selectedFormat}
                    onChange={(event) =>
                      setDeliveryReport((current) => ({
                        ...current,
                        selectedFormat: event.target.value as ReportFormat,
                      }))
                    }
                  >
                    {REPORT_FORMATS.map((format) => (
                      <option key={format} value={format}>
                        {t.exchangeSection.formats[format]}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              {deliveryReport.period === 'custom' && (
                <div className="delivery-field-grid delivery-field-grid-two">
                  <div className="delivery-field">
                    <label htmlFor={`${idPrefix}-custom-from`}>
                      {t.exchangeSection.customFromLabel}
                    </label>
                    <input
                      id={`${idPrefix}-custom-from`}
                      type="date"
                      value={deliveryReport.customFrom}
                      onChange={(event) =>
                        setDeliveryReport((current) => ({
                          ...current,
                          customFrom: event.target.value,
                        }))
                      }
                    />
                  </div>
                  <div className="delivery-field">
                    <label htmlFor={`${idPrefix}-custom-to`}>
                      {t.exchangeSection.customToLabel}
                    </label>
                    <input
                      id={`${idPrefix}-custom-to`}
                      type="date"
                      value={deliveryReport.customTo}
                      onChange={(event) =>
                        setDeliveryReport((current) => ({
                          ...current,
                          customTo: event.target.value,
                        }))
                      }
                    />
                  </div>
                </div>
              )}

              {reportFeedback && (
                <div className="delivery-banner" data-tone="success" role="status">
                  <CheckCircle2 aria-hidden="true" />
                  <span>{reportFeedback}</span>
                </div>
              )}

              <div className="delivery-actions-row">
                <button
                  type="submit"
                  className="delivery-btn"
                  disabled={encryptionLock.locked}
                >
                  <FileCheck2 aria-hidden="true" />
                  <span>{t.exchangeSection.generateReportAction}</span>
                </button>
              </div>
            </form>
          </article>
        </div>
      )}

      {activeTab === 'freeze' && (
        <div
          id={`${idPrefix}-panel-freeze`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-freeze`}
          className="delivery-panel"
        >
          <article className="delivery-card" aria-label={t.freezeSection.freezeTitle}>
            <div className="delivery-section-head">
              <h2>
                <Snowflake aria-hidden="true" />
                {t.freezeSection.freezeTitle}
              </h2>
              <div className="delivery-badge-row">
                <span
                  className="delivery-badge"
                  data-tone={freezeArchive.frozen ? 'warning' : 'success'}
                >
                  {freezeArchive.frozen
                    ? t.freezeSection.frozenBadge
                    : t.freezeSection.writableBadge}
                </span>
                <span className="delivery-badge">{t.freezeSection.osPermissionsPreservedBadge}</span>
                <span className="delivery-badge" data-tone="success">
                  {t.freezeSection.archiveRestorableBadge}
                </span>
              </div>
            </div>

            <div className="delivery-banner" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.freezeSection.freezePolicyNotice}</span>
            </div>

            <div className="delivery-meta-row">
              <span>
                {t.freezeSection.openBlockersTitle(
                  numberFormat.format(freezeArchive.openBlockers.length),
                )}
                :{' '}
                {freezeArchive.openBlockers.length === 0
                  ? t.freezeSection.openBlockersEmpty
                  : freezeArchive.openBlockers.join(' / ')}
              </span>
              <span>
                {t.freezeSection.externalDepsTitle(
                  numberFormat.format(freezeArchive.externalDeps.length),
                )}
                : {freezeArchive.externalDeps.join(' / ')}
              </span>
            </div>

            {archiveFeedback && (
              <div className="delivery-banner" data-tone="success" role="status">
                <CheckCircle2 aria-hidden="true" />
                <span>{archiveFeedback}</span>
              </div>
            )}

            <div className="delivery-actions-row">
              <button
                type="button"
                className={
                  freezeArchive.frozen
                    ? 'delivery-btn delivery-btn-primary'
                    : 'delivery-btn delivery-btn-danger'
                }
                disabled={encryptionLock.locked}
                onClick={() =>
                  setFreezeArchive((current) => ({ ...current, frozen: !current.frozen }))
                }
              >
                <Snowflake aria-hidden="true" />
                <span>
                  {freezeArchive.frozen
                    ? t.freezeSection.unfreezeAction
                    : t.freezeSection.freezeAction}
                </span>
              </button>

              <button
                type="button"
                className="delivery-btn"
                disabled={encryptionLock.locked}
                onClick={() => setArchiveFeedback(t.freezeSection.archiveCheckSuccess)}
              >
                <Archive aria-hidden="true" />
                <span>{t.freezeSection.runArchiveCheckAction}</span>
              </button>
            </div>
          </article>

          <article className="delivery-card" aria-label={t.freezeSection.portableTitle}>
            <div className="delivery-section-head">
              <h2>
                <HardDrive aria-hidden="true" />
                {t.freezeSection.portableTitle}
              </h2>
              <span
                className="delivery-badge"
                data-tone={
                  portableMode.enabled && !portableMode.driveConnected ? 'danger' : 'success'
                }
              >
                {portableMode.driveConnected
                  ? t.freezeSection.portableConnectedBadge
                  : t.freezeSection.portableDisconnectedBadge}
              </span>
            </div>

            <div className="delivery-checkbox-list delivery-checkbox-list-two">
              <label className="delivery-checkbox">
                <input
                  type="checkbox"
                  checked={portableMode.enabled}
                  onChange={(event) =>
                    setPortableMode((current) => ({ ...current, enabled: event.target.checked }))
                  }
                />
                <span>{t.freezeSection.portableEnabledLabel}</span>
              </label>

              <label className="delivery-checkbox">
                <input
                  type="checkbox"
                  checked={portableMode.driveConnected}
                  onChange={(event) =>
                    setPortableMode((current) => ({
                      ...current,
                      driveConnected: event.target.checked,
                    }))
                  }
                />
                <span>{t.freezeSection.driveConnectedLabel}</span>
              </label>
            </div>

            <p className="delivery-muted">
              {t.freezeSection.driveLabelText(portableMode.driveLabel)}
            </p>

            {portableMode.enabled && !portableMode.driveConnected && (
              <div className="delivery-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{t.freezeSection.portableStoppedAlert}</span>
              </div>
            )}

            <div className="delivery-banner" data-tone="warning" role="note">
              <ShieldAlert aria-hidden="true" />
              <span>{t.freezeSection.noCredentialCopyNotice}</span>
            </div>

            <div className="delivery-banner" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.freezeSection.macReauthNotice}</span>
            </div>
          </article>
        </div>
      )}

      {activeTab === 'formats' && (
        <div
          id={`${idPrefix}-panel-formats`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-formats`}
          className="delivery-panel"
        >
          <article className="delivery-card" aria-label={t.formatsSection.formatsTitle}>
            <div className="delivery-section-head">
              <h2>
                <Layers aria-hidden="true" />
                {t.formatsSection.formatsTitle}
              </h2>
            </div>

            <div className="delivery-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.formatsSection.noGenericHijackNotice}</span>
            </div>

            <ul className="delivery-list">
              {exclusiveFormats.map((entry) => {
                const evaluation = evaluateExclusiveFormat(entry)
                const tone =
                  evaluation.status === 'rejected_corrupted'
                    ? 'danger'
                    : evaluation.status === 'readonly_future_version'
                      ? 'warning'
                      : 'success'
                const badgeText =
                  evaluation.status === 'rejected_corrupted'
                    ? t.formatsSection.corruptedRejectedBadge
                    : evaluation.status === 'readonly_future_version'
                      ? t.formatsSection.unknownFutureReadOnlyBadge
                      : t.formatsSection.compatibleBadge

                return (
                  <li
                    key={entry.extension}
                    className="delivery-item-card"
                    data-extension={entry.extension}
                    data-tone={tone}
                  >
                    <div className="delivery-item-head">
                      <div className="delivery-item-title-row">
                        <code className="delivery-item-title">{entry.extension}</code>
                        <span className="delivery-badge" data-tone={tone}>
                          {badgeText}
                        </span>
                      </div>
                      <button
                        type="button"
                        className="delivery-btn"
                        onClick={() => handleToggleFormatCorrupted(entry.extension)}
                      >
                        {entry.corrupted
                          ? t.formatsSection.restoreFormatAction
                          : t.formatsSection.toggleCorruptedAction}
                      </button>
                    </div>
                    <div className="delivery-meta-row">
                      <span>{t.formatsSection.formatDescriptions[entry.extension]}</span>
                      <span>
                        {t.formatsSection.versionLabel(
                          numberFormat.format(entry.version),
                          numberFormat.format(entry.supportedMaxVersion),
                        )}
                      </span>
                    </div>
                  </li>
                )
              })}
            </ul>
          </article>

          <article className="delivery-card" aria-label={t.formatsSection.crossModuleTitle}>
            <div className="delivery-section-head">
              <h2>
                <Search aria-hidden="true" />
                {t.formatsSection.crossModuleTitle}
              </h2>
              <div className="delivery-badge-row">
                <span className="delivery-badge" data-tone="accent">
                  {t.formatsSection.nodeKindCountBadge(
                    numberFormat.format(CROSS_MODULE_NODE_KIND_COUNT),
                  )}
                </span>
                <span
                  className="delivery-badge"
                  data-tone={crossModuleSummary.parityMatched ? 'success' : 'danger'}
                >
                  {crossModuleSummary.parityMatched
                    ? t.formatsSection.parityMatchedBadge(
                        numberFormat.format(crossModuleSummary.searchCount),
                      )
                    : t.formatsSection.parityMismatchBadge}
                </span>
              </div>
            </div>

            <div className="delivery-field-grid">
              <div className="delivery-field">
                <label htmlFor={`${idPrefix}-space-filter`}>
                  {t.formatsSection.spaceFilterLabel}
                </label>
                <select
                  id={`${idPrefix}-space-filter`}
                  value={activeSpaceId}
                  onChange={(event) => setActiveSpaceId(event.target.value)}
                >
                  {availableSpaces.map((space) => (
                    <option key={space} value={space}>
                      {space}
                    </option>
                  ))}
                </select>
              </div>

              <div className="delivery-field">
                <label htmlFor={`${idPrefix}-module-filter`}>
                  {t.formatsSection.moduleFilterLabel}
                </label>
                <select
                  id={`${idPrefix}-module-filter`}
                  value={moduleFilter}
                  onChange={(event) =>
                    setModuleFilter(event.target.value as VerifiedCrossModule | 'all')
                  }
                >
                  <option value="all">{t.formatsSection.moduleAll}</option>
                  {VERIFIED_CROSS_MODULES.map((mod) => (
                    <option key={mod} value={mod}>
                      {t.formatsSection.modules[mod]}
                    </option>
                  ))}
                </select>
              </div>

              <div className="delivery-field">
                <label htmlFor={`${idPrefix}-cross-query`}>{t.formatsSection.searchLabel}</label>
                <input
                  id={`${idPrefix}-cross-query`}
                  type="text"
                  value={crossModuleQuery}
                  placeholder={t.formatsSection.searchPlaceholder}
                  onChange={(event) => setCrossModuleQuery(event.target.value)}
                />
              </div>
            </div>

            <div className="delivery-banner" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>
                {t.formatsSection.hiddenIsolationNotice(
                  numberFormat.format(crossModuleSummary.hiddenOtherSpaceCount),
                  numberFormat.format(crossModuleSummary.hiddenRedactedCount),
                )}
              </span>
            </div>

            {encryptionLock.locked ? (
              <div className="delivery-banner" data-tone="warning" role="status">
                <Lock aria-hidden="true" />
                <span>{t.formatsSection.lockedCrossModuleNotice}</span>
              </div>
            ) : crossModuleSummary.visibleItems.length === 0 ? (
              <p className="delivery-muted">{t.formatsSection.emptyResults}</p>
            ) : (
              <ul className="delivery-list">
                {crossModuleSummary.visibleItems.map((item) => (
                  <li
                    key={item.id}
                    className="delivery-item-card"
                    data-module={item.module}
                    data-space={item.spaceId}
                  >
                    <div className="delivery-item-head">
                      <div className="delivery-item-title-row">
                        <span className="delivery-item-title">{item.title}</span>
                        <span className="delivery-badge" data-tone="accent">
                          {t.formatsSection.modules[item.module]}
                        </span>
                        <span className="delivery-badge">{item.nodeKind}</span>
                      </div>
                      <span className="delivery-muted">{item.spaceId}</span>
                    </div>
                    <div className="delivery-meta-row">
                      <span>{t.formatsSection.sourceRecordLabel(item.sourceRecordId)}</span>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </article>
        </div>
      )}
    </section>
  )
}
