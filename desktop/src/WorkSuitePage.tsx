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
  ArrowUpRight,
  CalendarClock,
  CheckSquare,
  FileOutput,
  FolderTree,
  RefreshCw,
  Save,
  ShieldAlert,
  ShieldCheck,
  ClipboardCheck,
} from 'lucide-react'
import { errorCode } from './bridge/errors'
import {
  CANVAS_DISPLAY_MODES,
  CANVAS_EXPORT_FORMATS,
  DEFAULT_CALENDAR_SETTINGS,
  DEFAULT_CANVAS_EXPORT_OPTIONS,
  exportCanvasOffline,
  extractTemplatePackage,
  isValidOutputName,
  PROGRESS_MODES,
  readCalendarSettings,
  readProgressSummary,
  readReviewSession,
  readWorkItems,
  REVIEW_COMMENT_STATUSES,
  saveCalendarSettings,
  TEMPLATE_KINDS,
  transitionReviewComment,
  upgradeTodoToTask,
  type CalendarSettings,
  type CanvasDisplayMode,
  type CanvasExportFormat,
  type CanvasExportResult,
  type ProgressMode,
  type ProgressSummary,
  type ReviewCommentStatus,
  type ReviewSession,
  type TemplateKind,
  type TemplatePackage,
  type WorkItem,
} from './bridge/work'
import { workCopy, type WorkLanguage, type WorkWords } from './WorkCopy'
import './styles/work.css'

export type WorkTab = 'export' | 'tasks' | 'calendar' | 'review'

export type WorkSuitePageProps = {
  session: string
  cursor: string
  language?: WorkLanguage
  initialTab?: WorkTab
  readOnly?: boolean
  reviewId?: string
  initialCanvasExport?: CanvasExportResult
  initialTemplatePackage?: TemplatePackage
  initialWorkItems?: WorkItem[]
  initialProgressSummary?: ProgressSummary
  initialCalendarSettings?: CalendarSettings
  initialReviewSession?: ReviewSession
  onLanguageChange?: (language: WorkLanguage) => void
  onExpired?: () => void
}

const TABS: readonly WorkTab[] = ['export', 'tasks', 'calendar', 'review'] as const

function resolveErrorMessage(error: unknown, fallback: string, t: WorkWords): string {
  const code = errorCode(error)
  if (typeof code === 'string' && code in t.errors) {
    return t.errors[code] ?? fallback
  }
  return fallback
}

function tabIcon(tab: WorkTab) {
  switch (tab) {
    case 'export':
      return <FileOutput aria-hidden="true" />
    case 'tasks':
      return <CheckSquare aria-hidden="true" />
    case 'calendar':
      return <CalendarClock aria-hidden="true" />
    case 'review':
      return <ClipboardCheck aria-hidden="true" />
  }
}

function commentStatusTone(status: ReviewCommentStatus): 'danger' | 'warning' | 'success' | 'accent' {
  if (status === 'returned') return 'danger'
  if (status === 'resolved' || status === 'open') return 'warning'
  if (status === 'closed') return 'success'
  return 'accent'
}

export function WorkSuitePage({
  session,
  cursor,
  language = 'zh',
  initialTab = 'export',
  readOnly = false,
  reviewId,
  initialCanvasExport,
  initialTemplatePackage,
  initialWorkItems,
  initialProgressSummary,
  initialCalendarSettings,
  initialReviewSession,
  onLanguageChange,
  onExpired,
}: WorkSuitePageProps) {
  const [internalLanguage, setInternalLanguage] = useState<WorkLanguage>(language)
  useEffect(() => {
    setInternalLanguage(language)
  }, [language])

  const effectiveLanguage: WorkLanguage = onLanguageChange ? language : internalLanguage
  const t = workCopy[effectiveLanguage]
  const numberFormat = useMemo(
    () => new Intl.NumberFormat(effectiveLanguage),
    [effectiveLanguage],
  )
  const idPrefix = useId()
  const tabRefs = useRef<Partial<Record<WorkTab, HTMLButtonElement | null>>>({})

  const [activeTab, setActiveTab] = useState<WorkTab>(initialTab)

  // --- Section 1: Presentation & Templates (E01-E07) ---
  const [exportFormat, setExportFormat] = useState<CanvasExportFormat>(
    initialCanvasExport?.format ?? DEFAULT_CANVAS_EXPORT_OPTIONS.format,
  )
  const [displayMode, setDisplayMode] = useState<CanvasDisplayMode>(
    initialCanvasExport?.mode ?? DEFAULT_CANVAS_EXPORT_OPTIONS.mode,
  )
  const [outputName, setOutputName] = useState<string>(
    initialCanvasExport?.outputName ?? '评审画布.html',
  )
  const [excludePrivate, setExcludePrivate] = useState<boolean>(
    DEFAULT_CANVAS_EXPORT_OPTIONS.excludePrivate,
  )
  const [excludeInternal, setExcludeInternal] = useState<boolean>(
    DEFAULT_CANVAS_EXPORT_OPTIONS.excludeInternal,
  )
  const [stripPaths, setStripPaths] = useState<boolean>(
    initialCanvasExport?.strippedPaths ?? DEFAULT_CANVAS_EXPORT_OPTIONS.stripPaths,
  )
  const [canvasExport, setCanvasExport] = useState<CanvasExportResult | null>(
    initialCanvasExport ?? null,
  )
  const [exporting, setExporting] = useState(false)
  const [exportError, setExportError] = useState<string | null>(null)
  const [exportFeedback, setExportFeedback] = useState<string | null>(null)

  const [templateKind, setTemplateKind] = useState<TemplateKind>(
    initialTemplatePackage?.kind ?? 'project',
  )
  const [templateName, setTemplateName] = useState<string>(
    initialTemplatePackage?.name ?? '建筑方案标准模板',
  )
  const [stripRealFiles, setStripRealFiles] = useState<boolean>(
    initialTemplatePackage?.strippedRealFiles ?? true,
  )
  const [stripSensitiveFields, setStripSensitiveFields] = useState<boolean>(
    initialTemplatePackage?.strippedSensitiveFields ?? true,
  )
  const [templatePkg, setTemplatePkg] = useState<TemplatePackage | null>(
    initialTemplatePackage ?? null,
  )
  const [extracting, setExtracting] = useState(false)
  const [templateError, setTemplateError] = useState<string | null>(null)
  const [templateFeedback, setTemplateFeedback] = useState<string | null>(null)

  // --- Section 2: Todos, Schedule & Progress (F01/F02) ---
  const [workItems, setWorkItems] = useState<WorkItem[]>(initialWorkItems ?? [])
  const [workItemsLoaded, setWorkItemsLoaded] = useState(Boolean(initialWorkItems))
  const [workItemsLoading, setWorkItemsLoading] = useState(false)
  const [workItemsError, setWorkItemsError] = useState<string | null>(null)
  const [upgradingItemId, setUpgradingItemId] = useState<string | null>(null)
  const [upgradeFeedback, setUpgradeFeedback] = useState<string | null>(null)

  const [progressSummary, setProgressSummary] = useState<ProgressSummary | null>(
    initialProgressSummary ?? null,
  )
  const [progressMode, setProgressMode] = useState<ProgressMode>(
    initialProgressSummary?.mode ?? 'manual',
  )
  const [progressLoaded, setProgressLoaded] = useState(Boolean(initialProgressSummary))
  const [progressLoading, setProgressLoading] = useState(false)
  const [progressError, setProgressError] = useState<string | null>(null)

  // --- Section 3: Calendar & Background Policy (F03/F04) ---
  const [calendarSettings, setCalendarSettings] = useState<CalendarSettings>(
    initialCalendarSettings ?? DEFAULT_CALENDAR_SETTINGS,
  )
  const [calendarLoaded, setCalendarLoaded] = useState(Boolean(initialCalendarSettings))
  const [calendarLoading, setCalendarLoading] = useState(false)
  const [calendarSaving, setCalendarSaving] = useState(false)
  const [calendarError, setCalendarError] = useState<string | null>(null)
  const [calendarFeedback, setCalendarFeedback] = useState<string | null>(null)

  // --- Section 4: Review & Remediation (F06/F07) ---
  const [reviewSession, setReviewSession] = useState<ReviewSession | null>(
    initialReviewSession ?? null,
  )
  const [reviewLoaded, setReviewLoaded] = useState(Boolean(initialReviewSession))
  const [reviewLoading, setReviewLoading] = useState(false)
  const [reviewError, setReviewError] = useState<string | null>(null)
  const [reviewFeedback, setReviewFeedback] = useState<string | null>(null)
  const [commentStatusDrafts, setCommentStatusDrafts] = useState<
    Record<string, ReviewCommentStatus>
  >({})
  const [transitioningCommentId, setTransitioningCommentId] = useState<string | null>(null)

  const handleSessionError = useCallback(
    (error: unknown) => {
      if (errorCode(error) === 'SESSION_EXPIRED') {
        onExpired?.()
      }
    },
    [onExpired],
  )

  const loadWorkItems = useCallback(async () => {
    setWorkItemsLoading(true)
    setWorkItemsError(null)
    try {
      const list = await readWorkItems(session, cursor)
      setWorkItems(list.items)
      setWorkItemsLoaded(true)
    } catch (error) {
      handleSessionError(error)
      setWorkItemsError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      setWorkItemsLoading(false)
    }
  }, [cursor, handleSessionError, session, t])

  const loadProgress = useCallback(
    async (requestedMode?: ProgressMode) => {
      setProgressLoading(true)
      setProgressError(null)
      try {
        const next = await readProgressSummary(session, cursor, requestedMode)
        setProgressSummary(next)
        setProgressMode(next.mode)
        setProgressLoaded(true)
      } catch (error) {
        handleSessionError(error)
        setProgressError(resolveErrorMessage(error, t.loadFailed, t))
      } finally {
        setProgressLoading(false)
      }
    },
    [cursor, handleSessionError, session, t],
  )

  const loadCalendar = useCallback(async () => {
    setCalendarLoading(true)
    setCalendarError(null)
    try {
      const next = await readCalendarSettings(session)
      setCalendarSettings(next)
      setCalendarLoaded(true)
    } catch (error) {
      handleSessionError(error)
      setCalendarError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      setCalendarLoading(false)
    }
  }, [handleSessionError, session, t])

  const loadReview = useCallback(async () => {
    setReviewLoading(true)
    setReviewError(null)
    try {
      const next = await readReviewSession(session, cursor, reviewId)
      setReviewSession(next)
      setCommentStatusDrafts(
        Object.fromEntries(next.comments.map((comment) => [comment.id, comment.status])),
      )
      setReviewLoaded(true)
    } catch (error) {
      handleSessionError(error)
      setReviewError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      setReviewLoading(false)
    }
  }, [cursor, handleSessionError, reviewId, session, t])

  useEffect(() => {
    if (activeTab === 'tasks') {
      if (!workItemsLoaded && !workItemsLoading) {
        void loadWorkItems()
      }
      if (!progressLoaded && !progressLoading) {
        void loadProgress()
      }
    } else if (activeTab === 'calendar' && !calendarLoaded && !calendarLoading) {
      void loadCalendar()
    } else if (activeTab === 'review' && !reviewLoaded && !reviewLoading) {
      void loadReview()
    }
  }, [
    activeTab,
    calendarLoaded,
    calendarLoading,
    loadCalendar,
    loadProgress,
    loadReview,
    loadWorkItems,
    progressLoaded,
    progressLoading,
    reviewLoaded,
    reviewLoading,
    workItemsLoaded,
    workItemsLoading,
  ])

  function handleLanguageToggle() {
    const next: WorkLanguage = effectiveLanguage === 'zh' ? 'en' : 'zh'
    if (onLanguageChange) {
      onLanguageChange(next)
    } else {
      setInternalLanguage(next)
    }
  }

  function handleTabKeyDown(event: KeyboardEvent<HTMLButtonElement>, current: WorkTab) {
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

  async function handleExportSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setExportError(null)
    setExportFeedback(null)

    if (!isValidOutputName(outputName)) {
      setExportError(t.exportSection.invalidOutputNameError)
      return
    }

    setExporting(true)
    try {
      const result = await exportCanvasOffline(session, cursor, {
        format: exportFormat,
        mode: displayMode,
        excludePrivate,
        excludeInternal,
        stripPaths,
        outputName: outputName.trim(),
      })
      setCanvasExport(result)
      setExportFeedback(t.exportSection.exportSuccess(result.outputName))
    } catch (error) {
      handleSessionError(error)
      setExportError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      setExporting(false)
    }
  }

  async function handleExtractTemplate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setTemplateError(null)
    setTemplateFeedback(null)

    const trimmedName = templateName.trim()
    if (!trimmedName) {
      setTemplateError(t.exportSection.invalidTemplateNameError)
      return
    }

    setExtracting(true)
    try {
      const pkg = await extractTemplatePackage(session, cursor, {
        kind: templateKind,
        name: trimmedName,
        stripRealFiles,
        stripSensitiveFields,
      })
      setTemplatePkg(pkg)
      setTemplateFeedback(t.exportSection.templateSuccess(pkg.name))
    } catch (error) {
      handleSessionError(error)
      setTemplateError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      setExtracting(false)
    }
  }

  async function handleUpgradeTodo(item: WorkItem) {
    setWorkItemsError(null)
    setUpgradeFeedback(null)
    setUpgradingItemId(item.id)
    try {
      const upgraded = await upgradeTodoToTask(session, cursor, item.id)
      setWorkItems((current) =>
        current.map((entry) => (entry.id === item.id ? upgraded : entry)),
      )
      setUpgradeFeedback(t.tasksSection.upgradeSuccess(upgraded.title))
    } catch (error) {
      handleSessionError(error)
      setWorkItemsError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      setUpgradingItemId(null)
    }
  }

  async function handleProgressModeChange(nextMode: ProgressMode) {
    setProgressMode(nextMode)
    await loadProgress(nextMode)
  }

  async function handleSaveCalendar(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setCalendarError(null)
    setCalendarFeedback(null)
    setCalendarSaving(true)
    try {
      const saved = await saveCalendarSettings(session, calendarSettings)
      setCalendarSettings(saved)
      setCalendarFeedback(t.calendarSection.savedFeedback)
    } catch (error) {
      handleSessionError(error)
      setCalendarError(resolveErrorMessage(error, t.saveFailed, t))
    } finally {
      setCalendarSaving(false)
    }
  }

  async function handleTransitionComment(commentId: string) {
    if (!reviewSession) return
    const nextStatus =
      commentStatusDrafts[commentId] ??
      reviewSession.comments.find((entry) => entry.id === commentId)?.status ??
      'open'
    setReviewError(null)
    setReviewFeedback(null)
    setTransitioningCommentId(commentId)
    try {
      const updated = await transitionReviewComment(
        session,
        cursor,
        reviewSession.id,
        commentId,
        nextStatus,
      )
      setReviewSession(updated)
      setCommentStatusDrafts(
        Object.fromEntries(updated.comments.map((comment) => [comment.id, comment.status])),
      )
      const label = t.reviewSection.statuses[nextStatus] ?? nextStatus
      setReviewFeedback(t.reviewSection.transitionSuccess(label))
    } catch (error) {
      handleSessionError(error)
      setReviewError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      setTransitioningCommentId(null)
    }
  }

  const allBackgroundOff =
    !calendarSettings.backgroundEnabled &&
    !calendarSettings.trayResident &&
    !calendarSettings.autoStart

  return (
    <section className="work-suite" aria-label={t.title}>
      <header className="work-header">
        <h1>{t.title}</h1>
        <div className="work-header-actions">
          <button type="button" className="work-btn" onClick={handleLanguageToggle}>
            {t.languageToggle}
          </button>
        </div>
      </header>

      {readOnly && (
        <div className="work-banner" data-tone="warning" role="status">
          <ShieldAlert aria-hidden="true" />
          <span>{t.readonlyBanner}</span>
        </div>
      )}

      <div className="work-tablist" role="tablist" aria-label={t.tablistLabel}>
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
              className="work-tab"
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

      {activeTab === 'export' && (
        <div
          id={`${idPrefix}-panel-export`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-export`}
          className="work-panel"
        >
          <article className="work-card" aria-label={t.exportSection.canvasTitle}>
            <div className="work-section-head">
              <h2>
                <FileOutput aria-hidden="true" />
                {t.exportSection.canvasTitle}
              </h2>
            </div>

            <div className="work-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.exportSection.canvasPrivacyNotice}</span>
            </div>

            <form className="work-form" onSubmit={handleExportSubmit} noValidate>
              <div className="work-field-grid">
                <div className="work-field">
                  <label htmlFor={`${idPrefix}-export-format`}>{t.exportSection.formatLabel}</label>
                  <select
                    id={`${idPrefix}-export-format`}
                    value={exportFormat}
                    disabled={exporting || readOnly}
                    onChange={(event) => setExportFormat(event.target.value)}
                  >
                    {CANVAS_EXPORT_FORMATS.map((format) => (
                      <option key={format} value={format}>
                        {t.exportSection.formats[format] ?? format}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="work-field">
                  <label htmlFor={`${idPrefix}-display-mode`}>{t.exportSection.modeLabel}</label>
                  <select
                    id={`${idPrefix}-display-mode`}
                    value={displayMode}
                    disabled={exporting || readOnly}
                    onChange={(event) => setDisplayMode(event.target.value)}
                  >
                    {CANVAS_DISPLAY_MODES.map((mode) => (
                      <option key={mode} value={mode}>
                        {t.exportSection.modes[mode] ?? mode}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="work-field">
                  <label htmlFor={`${idPrefix}-output-name`}>
                    {t.exportSection.outputNameLabel}
                  </label>
                  <input
                    id={`${idPrefix}-output-name`}
                    type="text"
                    value={outputName}
                    placeholder={t.exportSection.outputNamePlaceholder}
                    disabled={exporting || readOnly}
                    onChange={(event) => setOutputName(event.target.value)}
                  />
                </div>
              </div>

              <div className="work-checkbox-list">
                <label className="work-checkbox">
                  <input
                    type="checkbox"
                    checked={excludePrivate}
                    disabled={exporting || readOnly}
                    onChange={(event) => setExcludePrivate(event.target.checked)}
                  />
                  <span>{t.exportSection.excludePrivateLabel}</span>
                </label>

                <label className="work-checkbox">
                  <input
                    type="checkbox"
                    checked={excludeInternal}
                    disabled={exporting || readOnly}
                    onChange={(event) => setExcludeInternal(event.target.checked)}
                  />
                  <span>{t.exportSection.excludeInternalLabel}</span>
                </label>

                <label className="work-checkbox">
                  <input
                    type="checkbox"
                    checked={stripPaths}
                    disabled={exporting || readOnly}
                    onChange={(event) => setStripPaths(event.target.checked)}
                  />
                  <span>{t.exportSection.stripPathsLabel}</span>
                </label>
              </div>

              {exportError && (
                <div className="work-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <span>{exportError}</span>
                </div>
              )}

              {exportFeedback && (
                <div className="work-banner" data-tone="success" role="status">
                  <ShieldCheck aria-hidden="true" />
                  <span>{exportFeedback}</span>
                </div>
              )}

              <div className="work-actions-row">
                <button
                  type="submit"
                  className="work-btn work-btn-primary"
                  disabled={exporting || readOnly}
                >
                  <FileOutput aria-hidden="true" />
                  <span>
                    {exporting ? t.exportSection.exporting : t.exportSection.exportAction}
                  </span>
                </button>
              </div>
            </form>

            {canvasExport && (
              <div className="work-result-box" aria-label={t.exportSection.exportResultTitle}>
                <div className="work-section-head">
                  <h3>{t.exportSection.exportResultTitle}</h3>
                  <span className="work-muted">
                    {t.exportSection.outputNameSummary(canvasExport.outputName)}
                  </span>
                </div>
                <div className="work-badge-row">
                  <span className="work-badge" data-tone="warning">
                    {t.exportSection.excludedPrivateBadge(
                      numberFormat.format(canvasExport.excludedPrivateCount),
                    )}
                  </span>
                  <span className="work-badge" data-tone="warning">
                    {t.exportSection.excludedInternalBadge(
                      numberFormat.format(canvasExport.excludedInternalCount),
                    )}
                  </span>
                  <span
                    className="work-badge"
                    data-tone={canvasExport.strippedPaths ? 'success' : 'danger'}
                  >
                    {canvasExport.strippedPaths
                      ? t.exportSection.pathsStrippedOn
                      : t.exportSection.pathsStrippedOff}
                  </span>
                  <span className="work-badge">
                    {t.exportSection.modes[canvasExport.mode] ?? canvasExport.mode}
                  </span>
                  <span className="work-badge">
                    {t.exportSection.formats[canvasExport.format] ?? canvasExport.format}
                  </span>
                </div>
              </div>
            )}
          </article>

          <article className="work-card" aria-label={t.exportSection.templateTitle}>
            <div className="work-section-head">
              <h2>
                <FolderTree aria-hidden="true" />
                {t.exportSection.templateTitle}
              </h2>
            </div>

            <div className="work-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.exportSection.templateSanitizeNotice}</span>
            </div>

            <form className="work-form" onSubmit={handleExtractTemplate} noValidate>
              <div className="work-field-grid work-field-grid-two">
                <div className="work-field">
                  <label htmlFor={`${idPrefix}-template-kind`}>
                    {t.exportSection.templateKindLabel}
                  </label>
                  <select
                    id={`${idPrefix}-template-kind`}
                    value={templateKind}
                    disabled={extracting || readOnly}
                    onChange={(event) => setTemplateKind(event.target.value)}
                  >
                    {TEMPLATE_KINDS.map((kind) => (
                      <option key={kind} value={kind}>
                        {t.exportSection.templateKinds[kind] ?? kind}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="work-field">
                  <label htmlFor={`${idPrefix}-template-name`}>
                    {t.exportSection.templateNameLabel}
                  </label>
                  <input
                    id={`${idPrefix}-template-name`}
                    type="text"
                    value={templateName}
                    placeholder={t.exportSection.templateNamePlaceholder}
                    disabled={extracting || readOnly}
                    onChange={(event) => setTemplateName(event.target.value)}
                  />
                </div>
              </div>

              <div className="work-checkbox-list">
                <label className="work-checkbox">
                  <input
                    type="checkbox"
                    checked={stripRealFiles}
                    disabled={extracting || readOnly}
                    onChange={(event) => setStripRealFiles(event.target.checked)}
                  />
                  <span>{t.exportSection.stripRealFilesLabel}</span>
                </label>

                <label className="work-checkbox">
                  <input
                    type="checkbox"
                    checked={stripSensitiveFields}
                    disabled={extracting || readOnly}
                    onChange={(event) => setStripSensitiveFields(event.target.checked)}
                  />
                  <span>{t.exportSection.stripSensitiveFieldsLabel}</span>
                </label>
              </div>

              {templateError && (
                <div className="work-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <span>{templateError}</span>
                </div>
              )}

              {templateFeedback && (
                <div className="work-banner" data-tone="success" role="status">
                  <ShieldCheck aria-hidden="true" />
                  <span>{templateFeedback}</span>
                </div>
              )}

              <div className="work-actions-row">
                <button
                  type="submit"
                  className="work-btn"
                  disabled={extracting || readOnly}
                >
                  <FolderTree aria-hidden="true" />
                  <span>
                    {extracting ? t.exportSection.extracting : t.exportSection.extractAction}
                  </span>
                </button>
              </div>
            </form>

            {templatePkg && (
              <div className="work-result-box" aria-label={t.exportSection.templateResultTitle}>
                <div className="work-section-head">
                  <h3>{templatePkg.name}</h3>
                  <span className="work-badge">
                    {t.exportSection.templateKinds[templatePkg.kind] ?? templatePkg.kind}
                  </span>
                </div>

                <div className="work-badge-row">
                  <span
                    className="work-badge"
                    data-tone={templatePkg.strippedRealFiles ? 'success' : 'danger'}
                  >
                    {templatePkg.strippedRealFiles
                      ? t.exportSection.realFilesStrippedOn
                      : t.exportSection.realFilesStrippedOff}
                  </span>
                  <span
                    className="work-badge"
                    data-tone={templatePkg.strippedSensitiveFields ? 'success' : 'danger'}
                  >
                    {templatePkg.strippedSensitiveFields
                      ? t.exportSection.sensitiveStrippedOn
                      : t.exportSection.sensitiveStrippedOff}
                  </span>
                </div>

                <p className="work-muted">
                  {t.exportSection.directoriesTitle(
                    numberFormat.format(templatePkg.directories.length),
                  )}
                </p>

                {templatePkg.directories.length === 0 ? (
                  <p className="work-muted">{t.exportSection.directoriesEmpty}</p>
                ) : (
                  <ul className="work-dir-list">
                    {templatePkg.directories.map((dir) => (
                      <li key={dir} className="work-dir-chip">
                        {dir}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </article>
        </div>
      )}

      {activeTab === 'tasks' && (
        <div
          id={`${idPrefix}-panel-tasks`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-tasks`}
          className="work-panel"
        >
          <article className="work-card" aria-label={t.tasksSection.progressTitle}>
            <div className="work-section-head">
              <h2>
                <CheckSquare aria-hidden="true" />
                {t.tasksSection.progressTitle}
              </h2>
              <button
                type="button"
                className="work-btn"
                disabled={progressLoading}
                onClick={() => void loadProgress(progressMode)}
              >
                <RefreshCw aria-hidden="true" />
                <span>{t.tasksSection.refreshProgress}</span>
              </button>
            </div>

            <div className="work-banner" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.tasksSection.progressDefaultNotice}</span>
            </div>

            <div className="work-field-grid work-field-grid-two">
              <div className="work-field">
                <label htmlFor={`${idPrefix}-progress-mode`}>{t.tasksSection.modeLabel}</label>
                <select
                  id={`${idPrefix}-progress-mode`}
                  value={progressMode}
                  disabled={progressLoading}
                  onChange={(event) => void handleProgressModeChange(event.target.value)}
                >
                  {PROGRESS_MODES.map((mode) => (
                    <option key={mode} value={mode}>
                      {t.tasksSection.progressModes[mode] ?? mode}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            {progressLoading && (
              <p className="work-muted" role="status">
                {t.tasksSection.progressLoading}
              </p>
            )}

            {progressError && (
              <div className="work-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{progressError}</span>
              </div>
            )}

            {progressSummary && (
              <>
                <div className="work-progress-grid">
                  <div className="work-metric">
                    <span className="work-metric-label">{t.tasksSection.modeLabel}</span>
                    <span className="work-metric-value">
                      {t.tasksSection.progressModes[progressSummary.mode] ?? progressSummary.mode}
                    </span>
                  </div>
                  <div className="work-metric">
                    <span className="work-metric-label">{t.tasksSection.basisLabel}</span>
                    <span className="work-metric-value">{progressSummary.basis}</span>
                  </div>
                  <div className="work-metric">
                    <span className="work-metric-label">{t.tasksSection.lifecycleLabel}</span>
                    <span className="work-metric-value">
                      {t.tasksSection.lifecycleStatuses[progressSummary.lifecycleStatus] ??
                        progressSummary.lifecycleStatus}
                    </span>
                  </div>
                </div>

                <div className="work-actions-row">
                  <span className="work-badge" data-tone="accent">
                    {t.tasksSection.percentLabel(numberFormat.format(progressSummary.percent))}
                  </span>
                </div>

                <div
                  className="work-progress-track"
                  role="progressbar"
                  aria-valuenow={progressSummary.percent}
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-label={t.tasksSection.progressTitle}
                >
                  <div
                    className="work-progress-fill"
                    style={{ width: `${Math.max(0, Math.min(100, progressSummary.percent))}%` }}
                  />
                </div>
              </>
            )}
          </article>

          <article className="work-card" aria-label={t.tasksSection.workItemsTitle}>
            <div className="work-section-head">
              <h2>
                <ArrowUpRight aria-hidden="true" />
                {t.tasksSection.workItemsTitle}
              </h2>
              <button
                type="button"
                className="work-btn"
                disabled={workItemsLoading}
                onClick={() => void loadWorkItems()}
              >
                <RefreshCw aria-hidden="true" />
                <span>{t.tasksSection.refreshWorkItems}</span>
              </button>
            </div>

            {workItemsLoading && (
              <p className="work-muted" role="status">
                {t.tasksSection.workItemsLoading}
              </p>
            )}

            {workItemsError && (
              <div className="work-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{workItemsError}</span>
              </div>
            )}

            {upgradeFeedback && (
              <div className="work-banner" data-tone="success" role="status">
                <ShieldCheck aria-hidden="true" />
                <span>{upgradeFeedback}</span>
              </div>
            )}

            {!workItemsLoading && workItems.length === 0 ? (
              <p className="work-muted">{t.tasksSection.workItemsEmpty}</p>
            ) : (
              <ul className="work-item-list">
                {workItems.map((item) => {
                  const doneSubtasks = item.subtasks.filter((sub) => sub.done).length
                  const isUpgrading = upgradingItemId === item.id
                  const priorityText =
                    t.tasksSection.priorities[item.priority] ?? item.priority
                  return (
                    <li key={item.id} className="work-item-card">
                      <div className="work-item-head">
                        <div className="work-item-title-row">
                          <span className="work-item-title">{item.title}</span>
                          <span
                            className="work-badge"
                            data-tone={item.kind === 'task' ? 'accent' : undefined}
                          >
                            {item.kind === 'task'
                              ? t.tasksSection.kindTask
                              : t.tasksSection.kindTodo}
                          </span>
                          <span className="work-badge">
                            {t.tasksSection.progressBadge(numberFormat.format(item.progress))}
                          </span>
                        </div>

                        {item.kind === 'todo' && (
                          <button
                            type="button"
                            className="work-btn work-btn-primary"
                            disabled={readOnly || isUpgrading}
                            onClick={() => void handleUpgradeTodo(item)}
                          >
                            <ArrowUpRight aria-hidden="true" />
                            <span>
                              {isUpgrading
                                ? t.tasksSection.upgradingAction
                                : t.tasksSection.upgradeAction}
                            </span>
                          </button>
                        )}
                      </div>

                      <div className="work-meta-row">
                        <span>{t.tasksSection.priorityLabel(priorityText)}</span>
                        <span>
                          {item.dueDate
                            ? t.tasksSection.dueDateLabel(item.dueDate)
                            : t.tasksSection.noDueDate}
                        </span>
                        <span>
                          {t.tasksSection.dependenciesLabel(
                            numberFormat.format(item.dependencies.length),
                          )}
                        </span>
                      </div>

                      {item.kind === 'task' && (
                        <div
                          className="work-progress-track"
                          role="progressbar"
                          aria-valuenow={item.progress}
                          aria-valuemin={0}
                          aria-valuemax={100}
                          aria-label={item.title}
                        >
                          <div
                            className="work-progress-fill"
                            style={{ width: `${Math.max(0, Math.min(100, item.progress))}%` }}
                          />
                        </div>
                      )}

                      {item.subtasks.length > 0 && (
                        <div>
                          <p className="work-muted">
                            {t.tasksSection.subtasksTitle(
                              numberFormat.format(doneSubtasks),
                              numberFormat.format(item.subtasks.length),
                            )}
                          </p>
                          <ul className="work-subtask-list">
                            {item.subtasks.map((subtask) => (
                              <li key={subtask.title} className="work-subtask-item">
                                <span>{subtask.title}</span>
                                <span
                                  className="work-badge"
                                  data-tone={subtask.done ? 'success' : undefined}
                                >
                                  {subtask.done
                                    ? t.tasksSection.subtaskDone
                                    : t.tasksSection.subtaskPending}
                                </span>
                              </li>
                            ))}
                          </ul>
                        </div>
                      )}
                    </li>
                  )
                })}
              </ul>
            )}
          </article>
        </div>
      )}

      {activeTab === 'calendar' && (
        <div
          id={`${idPrefix}-panel-calendar`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-calendar`}
          className="work-panel"
        >
          <article className="work-card" aria-label={t.calendarSection.title}>
            <div className="work-section-head">
              <h2>
                <CalendarClock aria-hidden="true" />
                {t.calendarSection.title}
              </h2>
              <span
                className="work-badge"
                data-tone={allBackgroundOff ? 'success' : 'warning'}
              >
                {allBackgroundOff
                  ? t.calendarSection.allBackgroundOffBadge
                  : t.calendarSection.backgroundActiveBadge}
              </span>
            </div>

            <div className="work-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.calendarSection.defaultOffNotice}</span>
            </div>

            <div className="work-banner" role="note">
              <CalendarClock aria-hidden="true" />
              <span>{t.calendarSection.exitBehaviorNotice}</span>
            </div>

            {calendarLoading && (
              <p className="work-muted" role="status">
                {t.calendarSection.loading}
              </p>
            )}

            {calendarError && (
              <div className="work-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{calendarError}</span>
              </div>
            )}

            {calendarFeedback && (
              <div className="work-banner" data-tone="success" role="status">
                <ShieldCheck aria-hidden="true" />
                <span>{calendarFeedback}</span>
              </div>
            )}

            <form className="work-form" onSubmit={handleSaveCalendar} noValidate>
              <div className="work-policy-list">
                <div className="work-policy-card">
                  <div className="work-policy-head">
                    <label className="work-checkbox">
                      <input
                        type="checkbox"
                        checked={calendarSettings.backgroundEnabled}
                        disabled={calendarSaving || readOnly}
                        onChange={(event) =>
                          setCalendarSettings((prev) => ({
                            ...prev,
                            backgroundEnabled: event.target.checked,
                          }))
                        }
                      />
                      <span>{t.calendarSection.backgroundEnabledLabel}</span>
                    </label>
                    <span
                      className="work-badge"
                      data-tone={calendarSettings.backgroundEnabled ? 'warning' : 'success'}
                    >
                      {calendarSettings.backgroundEnabled
                        ? t.calendarSection.statusOn
                        : t.calendarSection.statusOff}
                    </span>
                  </div>
                  <p className="work-muted">{t.calendarSection.backgroundEnabledHint}</p>
                </div>

                <div className="work-policy-card">
                  <div className="work-policy-head">
                    <label className="work-checkbox">
                      <input
                        type="checkbox"
                        checked={calendarSettings.trayResident}
                        disabled={calendarSaving || readOnly}
                        onChange={(event) =>
                          setCalendarSettings((prev) => ({
                            ...prev,
                            trayResident: event.target.checked,
                          }))
                        }
                      />
                      <span>{t.calendarSection.trayResidentLabel}</span>
                    </label>
                    <span
                      className="work-badge"
                      data-tone={calendarSettings.trayResident ? 'warning' : 'success'}
                    >
                      {calendarSettings.trayResident
                        ? t.calendarSection.statusOn
                        : t.calendarSection.statusOff}
                    </span>
                  </div>
                  <p className="work-muted">{t.calendarSection.trayResidentHint}</p>
                </div>

                <div className="work-policy-card">
                  <div className="work-policy-head">
                    <label className="work-checkbox">
                      <input
                        type="checkbox"
                        checked={calendarSettings.autoStart}
                        disabled={calendarSaving || readOnly}
                        onChange={(event) =>
                          setCalendarSettings((prev) => ({
                            ...prev,
                            autoStart: event.target.checked,
                          }))
                        }
                      />
                      <span>{t.calendarSection.autoStartLabel}</span>
                    </label>
                    <span
                      className="work-badge"
                      data-tone={calendarSettings.autoStart ? 'warning' : 'success'}
                    >
                      {calendarSettings.autoStart
                        ? t.calendarSection.statusOn
                        : t.calendarSection.statusOff}
                    </span>
                  </div>
                  <p className="work-muted">{t.calendarSection.autoStartHint}</p>
                </div>

                <div className="work-policy-card">
                  <div className="work-policy-head">
                    <label className="work-checkbox">
                      <input
                        type="checkbox"
                        checked={calendarSettings.missedSummaryOnLaunch}
                        disabled={calendarSaving || readOnly}
                        onChange={(event) =>
                          setCalendarSettings((prev) => ({
                            ...prev,
                            missedSummaryOnLaunch: event.target.checked,
                          }))
                        }
                      />
                      <span>{t.calendarSection.missedSummaryLabel}</span>
                    </label>
                    <span
                      className="work-badge"
                      data-tone={calendarSettings.missedSummaryOnLaunch ? 'accent' : undefined}
                    >
                      {calendarSettings.missedSummaryOnLaunch
                        ? t.calendarSection.statusOn
                        : t.calendarSection.statusOff}
                    </span>
                  </div>
                  <p className="work-muted">{t.calendarSection.missedSummaryHint}</p>
                </div>
              </div>

              <div className="work-actions-row">
                <button
                  type="submit"
                  className="work-btn work-btn-primary"
                  disabled={calendarSaving || readOnly}
                >
                  <Save aria-hidden="true" />
                  <span>
                    {calendarSaving
                      ? t.calendarSection.savingAction
                      : t.calendarSection.saveAction}
                  </span>
                </button>
              </div>
            </form>
          </article>
        </div>
      )}

      {activeTab === 'review' && (
        <div
          id={`${idPrefix}-panel-review`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-review`}
          className="work-panel"
        >
          <article className="work-card" aria-label={t.reviewSection.title}>
            <div className="work-section-head">
              <h2>
                <ClipboardCheck aria-hidden="true" />
                {reviewSession ? reviewSession.title : t.reviewSection.title}
              </h2>
              <button
                type="button"
                className="work-btn"
                disabled={reviewLoading}
                onClick={() => void loadReview()}
              >
                <RefreshCw aria-hidden="true" />
                <span>{t.reviewSection.refresh}</span>
              </button>
            </div>

            <div className="work-banner" data-tone="warning" role="note">
              <ShieldAlert aria-hidden="true" />
              <span>{t.reviewSection.reviewerClosureNotice}</span>
            </div>

            {reviewLoading && (
              <p className="work-muted" role="status">
                {t.reviewSection.loading}
              </p>
            )}

            {reviewError && (
              <div className="work-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{reviewError}</span>
              </div>
            )}

            {reviewFeedback && (
              <div className="work-banner" data-tone="success" role="status">
                <ShieldCheck aria-hidden="true" />
                <span>{reviewFeedback}</span>
              </div>
            )}

            {!reviewLoading && !reviewSession ? (
              <p className="work-muted">{t.reviewSection.emptySession}</p>
            ) : (
              reviewSession && (
                <>
                  <div className="work-result-box">
                    <div className="work-badge-row">
                      <span className="work-badge" data-tone="accent">
                        {t.reviewSection.stageLabel(reviewSession.stage)}
                      </span>
                      <span className="work-badge">
                        {t.reviewSection.submittedSnapshotLabel(reviewSession.submittedSnapshotId)}
                      </span>
                    </div>
                    <p className="work-muted">{t.reviewSection.snapshotPinnedNotice}</p>
                  </div>

                  <p className="work-muted">
                    {t.reviewSection.commentsTitle(
                      numberFormat.format(reviewSession.comments.length),
                    )}
                  </p>

                  {reviewSession.comments.length === 0 ? (
                    <p className="work-muted">{t.reviewSection.commentsEmpty}</p>
                  ) : (
                    <ul className="work-comment-list">
                      {reviewSession.comments.map((comment) => {
                        const draftStatus = commentStatusDrafts[comment.id] ?? comment.status
                        const isTransitioning = transitioningCommentId === comment.id
                        return (
                          <li
                            key={comment.id}
                            className="work-comment-card"
                            data-status={comment.status}
                          >
                            <div className="work-item-head">
                              <p className="work-comment-text">{comment.originalText}</p>
                              <span
                                className="work-badge"
                                data-tone={commentStatusTone(comment.status)}
                              >
                                {t.reviewSection.statuses[comment.status] ?? comment.status}
                              </span>
                            </div>

                            <div className="work-meta-row">
                              <span>
                                {t.reviewSection.anchorRecordLabel(comment.anchorRecordId)}
                              </span>
                              <span>
                                {t.reviewSection.linkedTasksLabel(
                                  numberFormat.format(comment.linkedTaskIds.length),
                                )}
                              </span>
                            </div>

                            <div className="work-transition-row">
                              <div className="work-field">
                                <label htmlFor={`${idPrefix}-comment-status-${comment.id}`}>
                                  {t.reviewSection.transitionLabel}
                                </label>
                                <select
                                  id={`${idPrefix}-comment-status-${comment.id}`}
                                  value={draftStatus}
                                  disabled={readOnly || isTransitioning}
                                  onChange={(event) =>
                                    setCommentStatusDrafts((prev) => ({
                                      ...prev,
                                      [comment.id]: event.target.value,
                                    }))
                                  }
                                >
                                  {REVIEW_COMMENT_STATUSES.map((status) => (
                                    <option key={status} value={status}>
                                      {t.reviewSection.statuses[status] ?? status}
                                    </option>
                                  ))}
                                </select>
                              </div>

                              <button
                                type="button"
                                className="work-btn"
                                disabled={readOnly || isTransitioning}
                                onClick={() => void handleTransitionComment(comment.id)}
                              >
                                {isTransitioning
                                  ? t.reviewSection.transitioning
                                  : t.reviewSection.transitionApply}
                              </button>
                            </div>
                          </li>
                        )
                      })}
                    </ul>
                  )}
                </>
              )
            )}
          </article>
        </div>
      )}
    </section>
  )
}
