import { useEffect, useId, useMemo, useRef, useState, type FormEvent, type KeyboardEvent } from 'react'
import {
  Activity,
  CheckCircle2,
  Cpu,
  Download,
  Keyboard,
  MapPin,
  PackageCheck,
  Palette,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  Smartphone,
  Terminal,
} from 'lucide-react'
import {
  canEnableLocalAi,
  CONTEXT_MENU_ACTIONS,
  createCorruptedUpgradePackage,
  createDefaultContextMenuState,
  createDefaultDiagnosticState,
  createDefaultGlobalShortcutsState,
  createDefaultReservedCapabilitiesState,
  createDefaultThemePreferences,
  createDefaultVerifiedUpgradePackage,
  createIncompatibleDowngradePackage,
  DEFAULT_CURRENT_APP_VERSION,
  DENSITY_MODES,
  detectShortcutConflict,
  DIAGNOSTIC_REDACTED_CATEGORIES,
  evaluateOfflineUpgrade,
  redactDiagnosticPayload,
  resetShortcutBinding,
  SAMPLE_MALICIOUS_FWTHEME_JSON,
  SAMPLE_MALICIOUS_FWTHEME_NAME,
  SAMPLE_RAW_DIAGNOSTIC_PAYLOAD,
  SAMPLE_VALID_FWTHEME_JSON,
  SAMPLE_VALID_FWTHEME_NAME,
  setContextMenuEnabled,
  setContextMenuPermission,
  setGlobalShortcutsEnabled,
  THEME_IDS,
  updateShortcutBinding,
  validateMobileExchangePayload,
  validateThemePackage,
  type ContextMenuPermissionState,
  type ContextMenuState,
  type DiagnosticState,
  type GlobalShortcutsState,
  type OfflineUpgradePackage,
  type ReservedCapabilitiesState,
  type ThemePreferencesState,
} from './bridge/platform'
import { platformCopy, type PlatformLanguage } from './PlatformCopy'
import './styles/platform.css'

export type PlatformTab = 'themes' | 'shortcuts' | 'diagnostics' | 'upgrade' | 'reserved'

export type PlatformSuitePageProps = {
  language?: PlatformLanguage
  initialTab?: PlatformTab
  currentVersion?: string
  initialThemePreferences?: ThemePreferencesState
  initialGlobalShortcuts?: GlobalShortcutsState
  initialContextMenu?: ContextMenuState
  initialDiagnostics?: DiagnosticState
  initialUpgradePackage?: OfflineUpgradePackage
  initialReservedCapabilities?: ReservedCapabilitiesState
  onLanguageChange?: (language: PlatformLanguage) => void
  onThemeChange?: (next: ThemePreferencesState) => void
}

const TABS: readonly PlatformTab[] = [
  'themes',
  'shortcuts',
  'diagnostics',
  'upgrade',
  'reserved',
] as const

function tabIcon(tab: PlatformTab) {
  switch (tab) {
    case 'themes':
      return <Palette aria-hidden="true" />
    case 'shortcuts':
      return <Keyboard aria-hidden="true" />
    case 'diagnostics':
      return <Activity aria-hidden="true" />
    case 'upgrade':
      return <PackageCheck aria-hidden="true" />
    case 'reserved':
      return <Cpu aria-hidden="true" />
  }
}

export function PlatformSuitePage({
  language = 'zh',
  initialTab = 'themes',
  currentVersion = DEFAULT_CURRENT_APP_VERSION,
  initialThemePreferences,
  initialGlobalShortcuts,
  initialContextMenu,
  initialDiagnostics,
  initialUpgradePackage,
  initialReservedCapabilities,
  onLanguageChange,
  onThemeChange,
}: PlatformSuitePageProps) {
  const [internalLanguage, setInternalLanguage] = useState<PlatformLanguage>(language)
  useEffect(() => {
    setInternalLanguage(language)
  }, [language])

  const effectiveLanguage: PlatformLanguage = onLanguageChange ? language : internalLanguage
  const t = platformCopy[effectiveLanguage]
  const numberFormat = useMemo(
    () => new Intl.NumberFormat(effectiveLanguage),
    [effectiveLanguage],
  )
  const idPrefix = useId()
  const tabRefs = useRef<Partial<Record<PlatformTab, HTMLButtonElement | null>>>({})
  const [activeTab, setActiveTab] = useState<PlatformTab>(initialTab)

  // Panel 1: Themes & .fwtheme (I03)
  const [themePrefs, setThemePrefs] = useState<ThemePreferencesState>(
    () => initialThemePreferences ?? createDefaultThemePreferences(),
  )
  const themeMountedRef = useRef(false)
  const onThemeChangeRef = useRef(onThemeChange)
  onThemeChangeRef.current = onThemeChange
  useEffect(() => {
    if (!initialThemePreferences) return
    setThemePrefs((current) =>
      current.activeTheme === initialThemePreferences.activeTheme &&
      current.followSystem === initialThemePreferences.followSystem &&
      current.density === initialThemePreferences.density &&
      current.highContrast === initialThemePreferences.highContrast &&
      current.reducedMotion === initialThemePreferences.reducedMotion &&
      current.installedThemeName === initialThemePreferences.installedThemeName
        ? current
        : initialThemePreferences,
    )
  }, [initialThemePreferences])
  useEffect(() => {
    if (!themeMountedRef.current) {
      themeMountedRef.current = true
      return
    }
    onThemeChangeRef.current?.(themePrefs)
  }, [themePrefs])
  const [themeFileName, setThemeFileName] = useState<string>(SAMPLE_VALID_FWTHEME_NAME)
  const [themePackageText, setThemePackageText] = useState<string>(SAMPLE_VALID_FWTHEME_JSON)
  const [themeAppliedFeedback, setThemeAppliedFeedback] = useState<string | null>(null)

  const themeValidation = useMemo(
    () => validateThemePackage(themeFileName, themePackageText),
    [themeFileName, themePackageText],
  )

  // Panel 2: Global Shortcuts & Context Menu (I01 / I02)
  const [shortcuts, setShortcuts] = useState<GlobalShortcutsState>(
    () => initialGlobalShortcuts ?? createDefaultGlobalShortcutsState(),
  )
  const [contextMenu, setContextMenu] = useState<ContextMenuState>(
    () => initialContextMenu ?? createDefaultContextMenuState(),
  )

  // Panel 3: Redacted Diagnostics (I04)
  const [diagnostics] = useState<DiagnosticState>(
    () => initialDiagnostics ?? createDefaultDiagnosticState(),
  )
  const [rawDiagnosticInput, setRawDiagnosticInput] = useState<string>(
    SAMPLE_RAW_DIAGNOSTIC_PAYLOAD,
  )
  const [diagnosticExportFeedback, setDiagnosticExportFeedback] = useState<string | null>(null)

  const redactionResult = useMemo(
    () => redactDiagnosticPayload(rawDiagnosticInput),
    [rawDiagnosticInput],
  )

  // Panel 4: Offline Upgrade (I05)
  const [upgradePkg, setUpgradePkg] = useState<OfflineUpgradePackage>(
    () => initialUpgradePackage ?? createDefaultVerifiedUpgradePackage(),
  )
  const [migrationAcknowledged, setMigrationAcknowledged] = useState<boolean>(false)
  const [upgradeFeedback, setUpgradeFeedback] = useState<string | null>(null)

  const upgradeEvaluation = useMemo(
    () => evaluateOfflineUpgrade(upgradePkg, currentVersion),
    [currentVersion, upgradePkg],
  )

  // Panel 5: Reserved Interfaces (J03)
  const [reserved, setReserved] = useState<ReservedCapabilitiesState>(
    () => initialReservedCapabilities ?? createDefaultReservedCapabilitiesState(),
  )
  const [revealGps, setRevealGps] = useState<boolean>(false)
  const [localAiBlockedNotice, setLocalAiBlockedNotice] = useState<boolean>(false)

  const mobileExchangeCheck = useMemo(
    () => validateMobileExchangePayload(reserved.mobileCompanion.sampleExchangeRecord),
    [reserved.mobileCompanion.sampleExchangeRecord],
  )

  function handleLanguageToggle() {
    const next: PlatformLanguage = effectiveLanguage === 'zh' ? 'en' : 'zh'
    if (onLanguageChange) {
      onLanguageChange(next)
    } else {
      setInternalLanguage(next)
    }
  }

  function handleTabKeyDown(event: KeyboardEvent<HTMLButtonElement>, current: PlatformTab) {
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

  function handleApplyThemePackage(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setThemeAppliedFeedback(null)
    if (!themeValidation.valid || !themeValidation.name) return
    setThemePrefs((current) => ({
      ...current,
      installedThemeName: themeValidation.name,
    }))
    setThemeAppliedFeedback(t.themesSection.appliedFeedback(themeValidation.name))
  }

  function handleExportDiagnostics() {
    setDiagnosticExportFeedback(
      t.diagnosticsSection.exportSuccess(numberFormat.format(redactionResult.totalRedactions)),
    )
  }

  function handleConfirmUpgrade(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setUpgradeFeedback(null)
    if (!upgradeEvaluation.allowed) return
    if (upgradeEvaluation.requiresMigrationConfirmation && !migrationAcknowledged) return
    setUpgradeFeedback(
      t.upgradeSection.upgradeScheduledFeedback(
        upgradePkg.targetVersion,
        upgradePkg.backupTargetPath,
      ),
    )
  }

  function handleToggleLocalAi(nextEnabled: boolean) {
    if (!nextEnabled) {
      setLocalAiBlockedNotice(false)
      setReserved((current) => ({
        ...current,
        localAi: { ...current.localAi, enabled: false },
      }))
      return
    }
    const gate = canEnableLocalAi(reserved.localAi)
    if (!gate.allowed) {
      setLocalAiBlockedNotice(true)
      return
    }
    setLocalAiBlockedNotice(false)
    setReserved((current) => ({
      ...current,
      localAi: { ...current.localAi, enabled: true },
    }))
  }

  const canConfirmUpgrade =
    upgradeEvaluation.allowed &&
    (!upgradeEvaluation.requiresMigrationConfirmation || migrationAcknowledged)

  return (
    <section
      className="platform-hub"
      aria-label={t.title}
      data-theme={themePrefs.activeTheme}
      data-density={themePrefs.density}
      data-high-contrast={themePrefs.highContrast ? 'true' : 'false'}
      data-reduced-motion={themePrefs.reducedMotion ? 'true' : 'false'}
    >
      <header className="platform-header">
        <h1>{t.title}</h1>
        <div className="platform-header-actions">
          <span className="platform-badge" data-tone="success">
            {t.offlineRedLineBadge}
          </span>
          <button type="button" className="platform-btn" onClick={handleLanguageToggle}>
            {t.languageToggle}
          </button>
        </div>
      </header>

      <div className="platform-tablist" role="tablist" aria-label={t.tablistLabel}>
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
              className="platform-tab"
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

      {activeTab === 'themes' && (
        <div
          id={`${idPrefix}-panel-themes`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-themes`}
          className="platform-panel"
        >
          <article className="platform-card" aria-label={t.themesSection.title}>
            <div className="platform-section-head">
              <h2>
                <Palette aria-hidden="true" />
                {t.themesSection.title}
              </h2>
              <div className="platform-badge-row">
                <span className="platform-badge" data-tone="accent">
                  {t.themesSection.themes[themePrefs.activeTheme]}
                </span>
                <span className="platform-badge">
                  {t.themesSection.densities[themePrefs.density]}
                </span>
              </div>
            </div>

            <div className="platform-field">
              <label>{t.themesSection.themeGroupLabel}</label>
              <div
                className="platform-option-grid"
                role="group"
                aria-label={t.themesSection.themeGroupLabel}
              >
                {THEME_IDS.map((themeId) => (
                  <button
                    key={themeId}
                    type="button"
                    className="platform-option-btn"
                    data-theme-choice={themeId}
                    aria-pressed={themePrefs.activeTheme === themeId}
                    onClick={() =>
                      setThemePrefs((current) => ({ ...current, activeTheme: themeId }))
                    }
                  >
                    {t.themesSection.themes[themeId]}
                  </button>
                ))}
              </div>
            </div>

            <div className="platform-field">
              <label>{t.themesSection.densityGroupLabel}</label>
              <div
                className="platform-option-grid platform-option-grid-three"
                role="group"
                aria-label={t.themesSection.densityGroupLabel}
              >
                {DENSITY_MODES.map((density) => (
                  <button
                    key={density}
                    type="button"
                    className="platform-option-btn"
                    data-density-choice={density}
                    aria-pressed={themePrefs.density === density}
                    onClick={() => setThemePrefs((current) => ({ ...current, density }))}
                  >
                    {t.themesSection.densities[density]}
                  </button>
                ))}
              </div>
            </div>

            <div className="platform-checkbox-list">
              <label className="platform-checkbox">
                <input
                  type="checkbox"
                  checked={themePrefs.followSystem}
                  onChange={(event) =>
                    setThemePrefs((current) => ({
                      ...current,
                      followSystem: event.target.checked,
                    }))
                  }
                />
                <span>{t.themesSection.followSystemLabel}</span>
              </label>

              <label className="platform-checkbox">
                <input
                  type="checkbox"
                  checked={themePrefs.highContrast}
                  onChange={(event) =>
                    setThemePrefs((current) => ({
                      ...current,
                      highContrast: event.target.checked,
                    }))
                  }
                />
                <span>{t.themesSection.highContrastLabel}</span>
              </label>

              <label className="platform-checkbox">
                <input
                  type="checkbox"
                  checked={themePrefs.reducedMotion}
                  onChange={(event) =>
                    setThemePrefs((current) => ({
                      ...current,
                      reducedMotion: event.target.checked,
                    }))
                  }
                />
                <span>{t.themesSection.reducedMotionLabel}</span>
              </label>
            </div>
          </article>

          <article className="platform-card" aria-label={t.themesSection.validatorTitle}>
            <div className="platform-section-head">
              <h2>
                <ShieldCheck aria-hidden="true" />
                {t.themesSection.validatorTitle}
              </h2>
              <span className="platform-badge" data-tone="success">
                {t.themesSection.forbidScriptsBadge}
              </span>
            </div>

            <div className="platform-actions-row">
              <button
                type="button"
                className="platform-btn"
                onClick={() => {
                  setThemeFileName(SAMPLE_VALID_FWTHEME_NAME)
                  setThemePackageText(SAMPLE_VALID_FWTHEME_JSON)
                  setThemeAppliedFeedback(null)
                }}
              >
                {t.themesSection.loadValidPreset}
              </button>
              <button
                type="button"
                className="platform-btn"
                onClick={() => {
                  setThemeFileName(SAMPLE_MALICIOUS_FWTHEME_NAME)
                  setThemePackageText(SAMPLE_MALICIOUS_FWTHEME_JSON)
                  setThemeAppliedFeedback(null)
                }}
              >
                {t.themesSection.loadMaliciousPreset}
              </button>
            </div>

            <form className="platform-form" onSubmit={handleApplyThemePackage} noValidate>
              <div className="platform-field">
                <label htmlFor={`${idPrefix}-theme-filename`}>
                  {t.themesSection.packageNameLabel}
                </label>
                <input
                  id={`${idPrefix}-theme-filename`}
                  type="text"
                  value={themeFileName}
                  onChange={(event) => {
                    setThemeFileName(event.target.value)
                    setThemeAppliedFeedback(null)
                  }}
                />
              </div>

              <div className="platform-field">
                <label htmlFor={`${idPrefix}-theme-json`}>{t.themesSection.packageJsonLabel}</label>
                <textarea
                  id={`${idPrefix}-theme-json`}
                  rows={7}
                  value={themePackageText}
                  onChange={(event) => {
                    setThemePackageText(event.target.value)
                    setThemeAppliedFeedback(null)
                  }}
                />
              </div>

              {themeValidation.valid ? (
                <div className="platform-banner" data-tone="success" role="status">
                  <CheckCircle2 aria-hidden="true" />
                  <span>
                    {t.themesSection.validResultNotice(
                      themeValidation.name ?? themeFileName,
                      numberFormat.format(themeValidation.tokenCount),
                    )}
                  </span>
                </div>
              ) : (
                <div className="platform-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <div>
                    <div>
                      {t.themesSection.rejectedResultAlert(
                        themeValidation.matchedPatterns.length > 0
                          ? themeValidation.matchedPatterns.join(', ')
                          : themeValidation.violations
                              .map((v) => t.themesSection.violations[v])
                              .join('; '),
                      )}
                    </div>
                    <ul className="platform-violation-list">
                      {themeValidation.violations.map((violation) => (
                        <li key={violation}>{t.themesSection.violations[violation]}</li>
                      ))}
                    </ul>
                  </div>
                </div>
              )}

              {themeAppliedFeedback && (
                <div className="platform-banner" data-tone="success" role="status">
                  <CheckCircle2 aria-hidden="true" />
                  <span>{themeAppliedFeedback}</span>
                </div>
              )}

              <div className="platform-actions-row">
                <button
                  type="submit"
                  className="platform-btn platform-btn-primary"
                  disabled={!themeValidation.valid}
                >
                  <ShieldCheck aria-hidden="true" />
                  <span>{t.themesSection.applyThemeAction}</span>
                </button>
              </div>
            </form>
          </article>
        </div>
      )}

      {activeTab === 'shortcuts' && (
        <div
          id={`${idPrefix}-panel-shortcuts`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-shortcuts`}
          className="platform-panel"
        >
          <article className="platform-card" aria-label={t.shortcutsSection.shortcutsTitle}>
            <div className="platform-section-head">
              <h2>
                <Keyboard aria-hidden="true" />
                {t.shortcutsSection.shortcutsTitle}
              </h2>
              <div className="platform-badge-row">
                <span
                  className="platform-badge"
                  data-tone={shortcuts.enabled ? 'accent' : undefined}
                >
                  {shortcuts.enabled
                    ? t.shortcutsSection.enabledBadge
                    : t.shortcutsSection.defaultOffBadge}
                </span>
                <span className="platform-badge" data-tone="success">
                  {t.shortcutsSection.noKeyloggingBadge}
                </span>
                <span className="platform-badge">{t.shortcutsSection.releaseOnDisableBadge}</span>
              </div>
            </div>

            <label className="platform-checkbox">
              <input
                type="checkbox"
                checked={shortcuts.enabled}
                onChange={(event) =>
                  setShortcuts((current) =>
                    setGlobalShortcutsEnabled(current, event.target.checked),
                  )
                }
              />
              <span>{t.shortcutsSection.masterToggleLabel}</span>
            </label>

            <ul className="platform-list">
              {shortcuts.bindings.map((binding) => {
                const actionLabel = t.shortcutsSection.actions[binding.action]
                const conflict = detectShortcutConflict(
                  shortcuts.bindings,
                  binding.action,
                  binding.combo,
                  shortcuts.osReservedCombos,
                )
                const tone = conflict
                  ? 'danger'
                  : binding.registered
                    ? 'success'
                    : undefined

                return (
                  <li
                    key={binding.action}
                    className="platform-item-card"
                    data-shortcut-action={binding.action}
                    data-registered={binding.registered ? 'true' : 'false'}
                    data-tone={tone}
                  >
                    <div className="platform-item-head">
                      <span className="platform-item-title">{actionLabel}</span>
                      <div className="platform-badge-row">
                        {conflict ? (
                          <span className="platform-badge" data-tone="danger">
                            {t.shortcutsSection.conflictBadge}
                          </span>
                        ) : (
                          <span
                            className="platform-badge"
                            data-tone={binding.registered ? 'success' : undefined}
                          >
                            {binding.registered
                              ? t.shortcutsSection.registeredBadge
                              : t.shortcutsSection.releasedBadge}
                          </span>
                        )}
                      </div>
                    </div>

                    <div className="platform-field-grid">
                      <div className="platform-field">
                        <label htmlFor={`${idPrefix}-shortcut-${binding.action}`}>
                          {t.shortcutsSection.comboInputLabel(actionLabel)}
                        </label>
                        <input
                          id={`${idPrefix}-shortcut-${binding.action}`}
                          type="text"
                          value={binding.combo}
                          onChange={(event) =>
                            setShortcuts((current) =>
                              updateShortcutBinding(current, binding.action, event.target.value),
                            )
                          }
                        />
                      </div>

                      <div className="platform-actions-row">
                        <button
                          type="button"
                          className="platform-btn"
                          disabled={binding.combo === binding.fallbackCombo}
                          onClick={() =>
                            setShortcuts((current) =>
                              resetShortcutBinding(current, binding.action),
                            )
                          }
                        >
                          <RotateCcw aria-hidden="true" />
                          <span>{t.shortcutsSection.recoverFallbackAction}</span>
                        </button>
                      </div>
                    </div>

                    {conflict && (
                      <div className="platform-banner" data-tone="danger" role="alert">
                        <ShieldAlert aria-hidden="true" />
                        <span>
                          {conflict.kind === 'os_reserved'
                            ? t.shortcutsSection.osReservedConflictAlert(conflict.combo)
                            : t.shortcutsSection.duplicateConflictAlert(
                                conflict.combo,
                                conflict.conflictingAction
                                  ? t.shortcutsSection.actions[conflict.conflictingAction]
                                  : '',
                              )}
                        </span>
                      </div>
                    )}
                  </li>
                )
              })}
            </ul>
          </article>

          <article className="platform-card" aria-label={t.shortcutsSection.contextMenuTitle}>
            <div className="platform-section-head">
              <h2>
                <Terminal aria-hidden="true" />
                {t.shortcutsSection.contextMenuTitle}
              </h2>
              <div className="platform-badge-row">
                <span
                  className="platform-badge"
                  data-tone={contextMenu.enabled ? 'accent' : undefined}
                >
                  {contextMenu.enabled
                    ? t.shortcutsSection.enabledBadge
                    : t.shortcutsSection.defaultOffBadge}
                </span>
                <span className="platform-badge">{t.shortcutsSection.reuseInstanceBadge}</span>
                <span className="platform-badge" data-tone="success">
                  {t.shortcutsSection.zeroResidueBadge}
                </span>
                <span className="platform-badge" data-tone="warning">
                  {t.shortcutsSection.noBypassDeniedBadge}
                </span>
              </div>
            </div>

            <label className="platform-checkbox">
              <input
                type="checkbox"
                checked={contextMenu.enabled}
                onChange={(event) =>
                  setContextMenu((current) =>
                    setContextMenuEnabled(current, event.target.checked),
                  )
                }
              />
              <span>{t.shortcutsSection.contextMenuToggleLabel}</span>
            </label>

            <div className="platform-meta-row">
              <span>{t.shortcutsSection.contextActionsTitle}:</span>
              {CONTEXT_MENU_ACTIONS.map((action) => (
                <span key={action} className="platform-badge">
                  {t.shortcutsSection.contextActions[action]}
                </span>
              ))}
            </div>

            <ul className="platform-grid-sections">
              {contextMenu.platforms.map((platformStatus) => {
                const isDenied = platformStatus.permission === 'denied'
                const tone = isDenied
                  ? 'danger'
                  : platformStatus.enabled
                    ? 'success'
                    : undefined

                return (
                  <li
                    key={platformStatus.platform}
                    className="platform-item-card"
                    data-context-platform={platformStatus.platform}
                    data-residue={platformStatus.residuePresent ? 'true' : 'false'}
                    data-tone={tone}
                  >
                    <div className="platform-item-head">
                      <span className="platform-item-title">
                        {t.shortcutsSection.platforms[platformStatus.platform]}
                      </span>
                      <span
                        className="platform-badge"
                        data-tone={platformStatus.enabled ? 'success' : undefined}
                      >
                        {platformStatus.enabled
                          ? t.shortcutsSection.platformRegisteredBadge(
                              numberFormat.format(platformStatus.registeredActions.length),
                            )
                          : t.shortcutsSection.platformInactiveZeroResidueBadge}
                      </span>
                    </div>

                    <div className="platform-field">
                      <label htmlFor={`${idPrefix}-perm-${platformStatus.platform}`}>
                        {t.shortcutsSection.permissionLabel}
                      </label>
                      <select
                        id={`${idPrefix}-perm-${platformStatus.platform}`}
                        value={platformStatus.permission}
                        onChange={(event) =>
                          setContextMenu((current) =>
                            setContextMenuPermission(
                              current,
                              platformStatus.platform,
                              event.target.value as ContextMenuPermissionState,
                            ),
                          )
                        }
                      >
                        <option value="not_requested">
                          {t.shortcutsSection.permissions.not_requested}
                        </option>
                        <option value="granted">{t.shortcutsSection.permissions.granted}</option>
                        <option value="denied">{t.shortcutsSection.permissions.denied}</option>
                      </select>
                    </div>

                    {isDenied && (
                      <div className="platform-banner" data-tone="danger" role="alert">
                        <ShieldAlert aria-hidden="true" />
                        <span>{t.shortcutsSection.permissionDeniedAlert}</span>
                      </div>
                    )}
                  </li>
                )
              })}
            </ul>
          </article>
        </div>
      )}

      {activeTab === 'diagnostics' && (
        <div
          id={`${idPrefix}-panel-diagnostics`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-diagnostics`}
          className="platform-panel"
        >
          <article className="platform-card" aria-label={t.diagnosticsSection.title}>
            <div className="platform-section-head">
              <h2>
                <Activity aria-hidden="true" />
                {t.diagnosticsSection.title}
              </h2>
              <div className="platform-badge-row">
                <span className="platform-badge" data-tone="success">
                  {t.diagnosticsSection.zeroAutoUploadBadge}
                </span>
                <span className="platform-badge" data-tone="accent">
                  {t.diagnosticsSection.previewBeforeExportBadge}
                </span>
              </div>
            </div>

            <div className="platform-meta-row">
              <span>{t.diagnosticsSection.redactedByDefaultTitle}:</span>
              {DIAGNOSTIC_REDACTED_CATEGORIES.map((category) => (
                <span key={category} className="platform-badge">
                  {t.diagnosticsSection.redactedCategories[category]} (
                  {numberFormat.format(redactionResult.redactionCounts[category])})
                </span>
              ))}
            </div>

            <div className="platform-section-head">
              <h3>{t.diagnosticsSection.sectionsTitle}</h3>
            </div>
            <ul className="platform-grid-sections">
              {diagnostics.sections.map((item) => (
                <li
                  key={item.section}
                  className="platform-item-card"
                  data-diagnostic-section={item.section}
                  data-tone={item.status === 'healthy' ? 'success' : 'warning'}
                >
                  <div className="platform-item-head">
                    <span className="platform-item-title">
                      {t.diagnosticsSection.sections[item.section]}
                    </span>
                    <span
                      className="platform-badge"
                      data-tone={item.status === 'healthy' ? 'success' : 'warning'}
                    >
                      {item.status === 'healthy'
                        ? t.diagnosticsSection.healthyBadge
                        : t.diagnosticsSection.degradedBadge}
                    </span>
                  </div>
                  <div className="platform-meta-row">
                    <span>{effectiveLanguage === 'zh' ? item.summaryZh : item.summaryEn}</span>
                  </div>
                </li>
              ))}
            </ul>
          </article>

          <article
            className="platform-card"
            aria-label={t.diagnosticsSection.redactionPreviewTitle}
          >
            <div className="platform-section-head">
              <h2>
                <ShieldCheck aria-hidden="true" />
                {t.diagnosticsSection.redactionPreviewTitle}
              </h2>
              <span className="platform-badge" data-tone="accent">
                {t.diagnosticsSection.redactedCountBadge(
                  numberFormat.format(redactionResult.totalRedactions),
                )}
              </span>
            </div>

            <div className="platform-field-grid">
              <div className="platform-field">
                <label htmlFor={`${idPrefix}-diag-raw`}>{t.diagnosticsSection.rawInputLabel}</label>
                <textarea
                  id={`${idPrefix}-diag-raw`}
                  rows={8}
                  value={rawDiagnosticInput}
                  onChange={(event) => {
                    setRawDiagnosticInput(event.target.value)
                    setDiagnosticExportFeedback(null)
                  }}
                />
              </div>

              <div className="platform-field">
                <label>{t.diagnosticsSection.scrubbedOutputLabel}</label>
                <pre className="platform-pre" data-testid="redacted-diagnostic-preview">
                  {redactionResult.redactedText}
                </pre>
              </div>
            </div>

            {diagnosticExportFeedback && (
              <div className="platform-banner" data-tone="success" role="status">
                <CheckCircle2 aria-hidden="true" />
                <span>{diagnosticExportFeedback}</span>
              </div>
            )}

            <div className="platform-actions-row">
              <button
                type="button"
                className="platform-btn platform-btn-primary"
                onClick={handleExportDiagnostics}
              >
                <Download aria-hidden="true" />
                <span>{t.diagnosticsSection.exportAction}</span>
              </button>
            </div>
          </article>
        </div>
      )}

      {activeTab === 'upgrade' && (
        <div
          id={`${idPrefix}-panel-upgrade`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-upgrade`}
          className="platform-panel"
        >
          <article className="platform-card" aria-label={t.upgradeSection.title}>
            <div className="platform-section-head">
              <h2>
                <PackageCheck aria-hidden="true" />
                {t.upgradeSection.title}
              </h2>
              <div className="platform-badge-row">
                <span className="platform-badge" data-tone="success">
                  {t.upgradeSection.zeroNetworkCheckBadge}
                </span>
                <span className="platform-badge">{t.upgradeSection.localManualOnlyBadge}</span>
                <span className="platform-badge">{t.upgradeSection.rollbackReadyBadge}</span>
                <span className="platform-badge" data-tone="accent">
                  {t.upgradeSection.currentVersionBadge(currentVersion)}
                </span>
              </div>
            </div>

            <div className="platform-actions-row">
              <button
                type="button"
                className="platform-btn"
                onClick={() => {
                  setUpgradePkg(createDefaultVerifiedUpgradePackage())
                  setMigrationAcknowledged(false)
                  setUpgradeFeedback(null)
                }}
              >
                {t.upgradeSection.loadVerifiedPreset}
              </button>
              <button
                type="button"
                className="platform-btn"
                onClick={() => {
                  setUpgradePkg(createCorruptedUpgradePackage())
                  setMigrationAcknowledged(false)
                  setUpgradeFeedback(null)
                }}
              >
                {t.upgradeSection.loadCorruptedPreset}
              </button>
              <button
                type="button"
                className="platform-btn"
                onClick={() => {
                  setUpgradePkg(createIncompatibleDowngradePackage())
                  setMigrationAcknowledged(false)
                  setUpgradeFeedback(null)
                }}
              >
                {t.upgradeSection.loadDowngradePreset}
              </button>
            </div>

            <form className="platform-form" onSubmit={handleConfirmUpgrade} noValidate>
              <div className="platform-field-grid">
                <div className="platform-field">
                  <label htmlFor={`${idPrefix}-upg-name`}>{t.upgradeSection.packageNameLabel}</label>
                  <input
                    id={`${idPrefix}-upg-name`}
                    type="text"
                    value={upgradePkg.packageName}
                    onChange={(event) => {
                      setUpgradePkg((current) => ({
                        ...current,
                        packageName: event.target.value,
                      }))
                      setUpgradeFeedback(null)
                    }}
                  />
                </div>

                <div className="platform-field">
                  <label htmlFor={`${idPrefix}-upg-target`}>
                    {t.upgradeSection.targetVersionLabel}
                  </label>
                  <input
                    id={`${idPrefix}-upg-target`}
                    type="text"
                    value={upgradePkg.targetVersion}
                    onChange={(event) => {
                      setUpgradePkg((current) => ({
                        ...current,
                        targetVersion: event.target.value,
                      }))
                      setUpgradeFeedback(null)
                    }}
                  />
                </div>
              </div>

              <div className="platform-field-grid">
                <div className="platform-field">
                  <label htmlFor={`${idPrefix}-upg-declared`}>
                    {t.upgradeSection.declaredShaLabel}
                  </label>
                  <input
                    id={`${idPrefix}-upg-declared`}
                    type="text"
                    value={upgradePkg.declaredSha256}
                    onChange={(event) => {
                      setUpgradePkg((current) => ({
                        ...current,
                        declaredSha256: event.target.value,
                      }))
                      setUpgradeFeedback(null)
                    }}
                  />
                </div>

                <div className="platform-field">
                  <label htmlFor={`${idPrefix}-upg-computed`}>
                    {t.upgradeSection.computedShaLabel}
                  </label>
                  <input
                    id={`${idPrefix}-upg-computed`}
                    type="text"
                    value={upgradePkg.computedSha256}
                    onChange={(event) => {
                      setUpgradePkg((current) => ({
                        ...current,
                        computedSha256: event.target.value,
                      }))
                      setUpgradeFeedback(null)
                    }}
                  />
                </div>
              </div>

              <div className="platform-field">
                <label htmlFor={`${idPrefix}-upg-backup`}>
                  {t.upgradeSection.backupTargetLabel}
                </label>
                <input
                  id={`${idPrefix}-upg-backup`}
                  type="text"
                  value={upgradePkg.backupTargetPath}
                  onChange={(event) => {
                    setUpgradePkg((current) => ({
                      ...current,
                      backupTargetPath: event.target.value,
                    }))
                    setUpgradeFeedback(null)
                  }}
                />
              </div>

              <label className="platform-checkbox">
                <input
                  type="checkbox"
                  checked={upgradePkg.backupPlanReady}
                  onChange={(event) => {
                    setUpgradePkg((current) => ({
                      ...current,
                      backupPlanReady: event.target.checked,
                    }))
                    setUpgradeFeedback(null)
                  }}
                />
                <span>{t.upgradeSection.backupReadyLabel}</span>
              </label>

              {upgradePkg.hasIrreversibleMigration && (
                <div className="platform-banner" data-tone="warning" role="note">
                  <ShieldAlert aria-hidden="true" />
                  <div>
                    <strong>{t.upgradeSection.migrationWarningTitle}: </strong>
                    <span>
                      {effectiveLanguage === 'zh'
                        ? upgradePkg.migrationSummaryZh
                        : upgradePkg.migrationSummaryEn}
                    </span>
                  </div>
                </div>
              )}

              {upgradePkg.hasIrreversibleMigration && (
                <label className="platform-checkbox">
                  <input
                    type="checkbox"
                    checked={migrationAcknowledged}
                    onChange={(event) => setMigrationAcknowledged(event.target.checked)}
                  />
                  <span>{t.upgradeSection.migrationAcknowledgeLabel}</span>
                </label>
              )}

              {upgradeEvaluation.allowed ? (
                <div className="platform-banner" data-tone="success" role="status">
                  <CheckCircle2 aria-hidden="true" />
                  <span>{t.upgradeSection.evaluationPassedBadge}</span>
                </div>
              ) : (
                <div className="platform-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <div>
                    <div>{t.upgradeSection.evaluationBlockedAlert}</div>
                    <ul className="platform-violation-list">
                      {upgradeEvaluation.blockers.map((blocker) => (
                        <li key={blocker}>{t.upgradeSection.blockers[blocker]}</li>
                      ))}
                    </ul>
                  </div>
                </div>
              )}

              {upgradeFeedback && (
                <div className="platform-banner" data-tone="success" role="status">
                  <CheckCircle2 aria-hidden="true" />
                  <span>{upgradeFeedback}</span>
                </div>
              )}

              <div className="platform-actions-row">
                <button
                  type="submit"
                  className="platform-btn platform-btn-primary"
                  disabled={!canConfirmUpgrade}
                >
                  <PackageCheck aria-hidden="true" />
                  <span>{t.upgradeSection.confirmUpgradeAction}</span>
                </button>
              </div>
            </form>
          </article>
        </div>
      )}

      {activeTab === 'reserved' && (
        <div
          id={`${idPrefix}-panel-reserved`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-reserved`}
          className="platform-panel"
        >
          <article className="platform-card" aria-label={t.reservedSection.localAiTitle}>
            <div className="platform-section-head">
              <h2>
                <Cpu aria-hidden="true" />
                {t.reservedSection.localAiTitle}
              </h2>
              <div className="platform-badge-row">
                <span className="platform-badge">{t.reservedSection.localAiDefaultOffBadge}</span>
                <span className="platform-badge" data-tone="danger">
                  {t.reservedSection.localAiNoOnlineBadge}
                </span>
                <span className="platform-badge" data-tone="warning">
                  {t.reservedSection.localAiNoSilentDownloadBadge}
                </span>
                <span className="platform-badge" data-tone="success">
                  {t.reservedSection.localAiWorksWithoutRuntimeBadge}
                </span>
              </div>
            </div>

            <div className="platform-checkbox-list">
              <label className="platform-checkbox">
                <input
                  type="checkbox"
                  checked={reserved.localAi.enabled}
                  onChange={(event) => handleToggleLocalAi(event.target.checked)}
                />
                <span>{t.reservedSection.localAiEnableLabel}</span>
              </label>

              <label className="platform-checkbox">
                <input
                  type="checkbox"
                  checked={reserved.localAi.runtimeInstalled}
                  onChange={(event) => {
                    const installed = event.target.checked
                    setLocalAiBlockedNotice(false)
                    setReserved((current) => ({
                      ...current,
                      localAi: {
                        ...current.localAi,
                        runtimeInstalled: installed,
                        enabled: installed ? current.localAi.enabled : false,
                      },
                    }))
                  }}
                />
                <span>{t.reservedSection.localAiRuntimeLabel}</span>
              </label>
            </div>

            {localAiBlockedNotice && (
              <div className="platform-banner" data-tone="warning" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{t.reservedSection.localAiRuntimeMissingAlert}</span>
              </div>
            )}
          </article>

          <article className="platform-card" aria-label={t.reservedSection.geographyTitle}>
            <div className="platform-section-head">
              <h2>
                <MapPin aria-hidden="true" />
                {t.reservedSection.geographyTitle}
              </h2>
              <div className="platform-badge-row">
                <span className="platform-badge" data-tone="success">
                  {t.reservedSection.geoLocalCoordsAllowedBadge}
                </span>
                <span className="platform-badge" data-tone="danger">
                  {t.reservedSection.geoNoOnlineBasemapBadge}
                </span>
                <span className="platform-badge">{t.reservedSection.geoHiddenByDefaultBadge}</span>
              </div>
            </div>

            <div className="platform-item-card" data-gps-visible={revealGps ? 'true' : 'false'}>
              <div className="platform-item-head">
                <span className="platform-item-title">
                  {t.reservedSection.geoLocationLabel}: {reserved.geography.sampleLocationLabel}
                </span>
                <span className="platform-badge">
                  {revealGps
                    ? `${reserved.geography.sampleCoordinates.lat}, ${reserved.geography.sampleCoordinates.lng}`
                    : t.reservedSection.geoHiddenValue}
                </span>
              </div>
              <label className="platform-checkbox">
                <input
                  type="checkbox"
                  checked={revealGps}
                  onChange={(event) => setRevealGps(event.target.checked)}
                />
                <span>{t.reservedSection.geoRevealToggleLabel}</span>
              </label>
            </div>
          </article>

          <article className="platform-card" aria-label={t.reservedSection.mobileTitle}>
            <div className="platform-section-head">
              <h2>
                <Smartphone aria-hidden="true" />
                {t.reservedSection.mobileTitle}
              </h2>
              <div className="platform-badge-row">
                <span className="platform-badge" data-tone="danger">
                  {t.reservedSection.mobileNoDesktopPathBadge}
                </span>
                <span className="platform-badge">
                  {t.reservedSection.mobileCodeIsolatedBadge}
                </span>
                <span className="platform-badge" data-tone="success">
                  {t.reservedSection.mobileWorksWithoutCompanionBadge}
                </span>
              </div>
            </div>

            <div className="platform-field">
              <label htmlFor={`${idPrefix}-mobile-ref`}>
                {t.reservedSection.mobileExchangeRefLabel}
              </label>
              <input
                id={`${idPrefix}-mobile-ref`}
                type="text"
                value={reserved.mobileCompanion.sampleExchangeRecord.relativeAssetRef}
                onChange={(event) =>
                  setReserved((current) => ({
                    ...current,
                    mobileCompanion: {
                      ...current.mobileCompanion,
                      sampleExchangeRecord: {
                        ...current.mobileCompanion.sampleExchangeRecord,
                        relativeAssetRef: event.target.value,
                      },
                    },
                  }))
                }
              />
            </div>

            {mobileExchangeCheck.valid ? (
              <div className="platform-banner" data-tone="success" role="status">
                <CheckCircle2 aria-hidden="true" />
                <span>{t.reservedSection.mobileExchangeValidBadge}</span>
              </div>
            ) : (
              <div className="platform-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>
                  {mobileExchangeCheck.reason === 'desktop_path_forbidden'
                    ? t.reservedSection.mobileDesktopPathAlert
                    : t.reservedSection.mobileEmptyRefAlert}
                </span>
              </div>
            )}
          </article>
        </div>
      )}
    </section>
  )
}
