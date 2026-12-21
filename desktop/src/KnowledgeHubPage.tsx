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
  AlertTriangle,
  BookOpen,
  FileText,
  FolderLock,
  History,
  Link2,
  Lock,
  Package,
  Plus,
  RefreshCw,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  Unlock,
} from 'lucide-react'
import { errorCode } from './bridge/errors'
import {
  DEFAULT_EXTERNAL_MARKDOWN_STATUS,
  DEFAULT_KNOWLEDGE_EXPORT_OPTIONS,
  exportKnowledgeBundle,
  isValidLibraryTitle,
  KNOWLEDGE_EXPORT_FORMATS,
  LIBRARY_CATEGORIES,
  LIBRARY_SCOPES,
  LIBRARY_STORAGE_MODES,
  LIBRARY_VALIDITIES,
  listLibraryItems,
  readExternalMarkdownStatus,
  readKnowledgePage,
  registerLibraryItem,
  restoreKnowledgeVersion,
  toggleExternalMarkdownEdit,
  type ExternalMarkdownStatus,
  type KnowledgeExportFormat,
  type KnowledgeExportResult,
  type KnowledgePage,
  type LibraryCategory,
  type LibraryItem,
  type LibraryScope,
  type LibraryStorageMode,
  type LibraryValidity,
} from './bridge/knowledge'
import {
  knowledgeCopy,
  type KnowledgeLanguage,
  type KnowledgeWords,
} from './KnowledgeCopy'
import './styles/knowledge.css'

export type KnowledgeTab = 'library' | 'pages' | 'external'

export type KnowledgeHubPageProps = {
  session: string
  cursor: string
  language?: KnowledgeLanguage
  initialTab?: KnowledgeTab
  readOnly?: boolean
  pageId?: string
  initialLibraryItems?: LibraryItem[]
  initialKnowledgePage?: KnowledgePage
  initialExternalMarkdown?: ExternalMarkdownStatus
  initialKnowledgeExport?: KnowledgeExportResult
  onLanguageChange?: (language: KnowledgeLanguage) => void
  onExpired?: () => void
}

const TABS: readonly KnowledgeTab[] = ['library', 'pages', 'external'] as const

function resolveErrorMessage(error: unknown, fallback: string, t: KnowledgeWords): string {
  const code = errorCode(error)
  if (typeof code === 'string' && code in t.errors) {
    return t.errors[code] ?? fallback
  }
  return fallback
}

function tabIcon(tab: KnowledgeTab) {
  switch (tab) {
    case 'library':
      return <BookOpen aria-hidden="true" />
    case 'pages':
      return <FileText aria-hidden="true" />
    case 'external':
      return <FolderLock aria-hidden="true" />
  }
}

function validityTone(validity: LibraryValidity): 'success' | 'danger' | 'warning' {
  if (validity === 'active') return 'success'
  if (validity === 'repealed') return 'danger'
  return 'warning'
}

export function KnowledgeHubPage({
  session,
  cursor,
  language = 'zh',
  initialTab = 'library',
  readOnly = false,
  pageId,
  initialLibraryItems,
  initialKnowledgePage,
  initialExternalMarkdown,
  initialKnowledgeExport,
  onLanguageChange,
  onExpired,
}: KnowledgeHubPageProps) {
  const [internalLanguage, setInternalLanguage] = useState<KnowledgeLanguage>(language)
  useEffect(() => {
    setInternalLanguage(language)
  }, [language])

  const effectiveLanguage: KnowledgeLanguage = onLanguageChange ? language : internalLanguage
  const t = knowledgeCopy[effectiveLanguage]
  const numberFormat = useMemo(
    () => new Intl.NumberFormat(effectiveLanguage),
    [effectiveLanguage],
  )
  const idPrefix = useId()
  const tabRefs = useRef<Partial<Record<KnowledgeTab, HTMLButtonElement | null>>>({})

  const [activeTab, setActiveTab] = useState<KnowledgeTab>(initialTab)

  // --- Section 1: Library & Standard Validity (G01/G02) ---
  const [libraryItems, setLibraryItems] = useState<LibraryItem[]>(initialLibraryItems ?? [])
  const [libraryLoaded, setLibraryLoaded] = useState(Boolean(initialLibraryItems))
  const [libraryLoading, setLibraryLoading] = useState(false)
  const [libraryError, setLibraryError] = useState<string | null>(null)
  const [libraryFeedback, setLibraryFeedback] = useState<string | null>(null)
  const [validityFilter, setValidityFilter] = useState<string>('all')
  const [pendingRemoveId, setPendingRemoveId] = useState<string | null>(null)

  const [newScope, setNewScope] = useState<LibraryScope>('space')
  const [newTitle, setNewTitle] = useState('')
  const [newCategory, setNewCategory] = useState<LibraryCategory>('standard')
  const [newStorageMode, setNewStorageMode] = useState<LibraryStorageMode>('referenced')
  const [newStandardCode, setNewStandardCode] = useState('')
  const [newValidity, setNewValidity] = useState<LibraryValidity>('unverified')
  const [registering, setRegistering] = useState(false)
  const [registerError, setRegisterError] = useState<string | null>(null)

  // --- Section 2: Block Knowledge Page, Links & History (G03-G06) ---
  const [knowledgePage, setKnowledgePage] = useState<KnowledgePage | null>(
    initialKnowledgePage ?? null,
  )
  const [pageLoaded, setPageLoaded] = useState(Boolean(initialKnowledgePage))
  const [pageLoading, setPageLoading] = useState(false)
  const [pageError, setPageError] = useState<string | null>(null)
  const [pageFeedback, setPageFeedback] = useState<string | null>(null)
  const [targetVersionId, setTargetVersionId] = useState('')
  const [restoring, setRestoring] = useState(false)

  // --- Section 3: External Markdown & Full Bundle Export (G07-G09) ---
  const [externalMarkdown, setExternalMarkdown] = useState<ExternalMarkdownStatus>(
    initialExternalMarkdown ?? DEFAULT_EXTERNAL_MARKDOWN_STATUS,
  )
  const [externalLoaded, setExternalLoaded] = useState(Boolean(initialExternalMarkdown))
  const [externalLoading, setExternalLoading] = useState(false)
  const [externalError, setExternalError] = useState<string | null>(null)
  const [externalFeedback, setExternalFeedback] = useState<string | null>(null)
  const [togglingEdit, setTogglingEdit] = useState(false)

  const [exportFormat, setExportFormat] = useState<KnowledgeExportFormat>(
    initialKnowledgeExport?.format ?? DEFAULT_KNOWLEDGE_EXPORT_OPTIONS.format,
  )
  const [includeAttachments, setIncludeAttachments] = useState<boolean>(
    DEFAULT_KNOWLEDGE_EXPORT_OPTIONS.includeAttachments,
  )
  const [rewriteRelativeLinks, setRewriteRelativeLinks] = useState<boolean>(
    initialKnowledgeExport?.relativeLinksRewritten ??
      DEFAULT_KNOWLEDGE_EXPORT_OPTIONS.rewriteRelativeLinks,
  )
  const [excludePrivate, setExcludePrivate] = useState<boolean>(
    DEFAULT_KNOWLEDGE_EXPORT_OPTIONS.excludePrivate,
  )
  const [exportResult, setExportResult] = useState<KnowledgeExportResult | null>(
    initialKnowledgeExport ?? null,
  )
  const [exporting, setExporting] = useState(false)
  const [exportError, setExportError] = useState<string | null>(null)
  const [exportFeedback, setExportFeedback] = useState<string | null>(null)

  const handleSessionError = useCallback(
    (error: unknown) => {
      if (errorCode(error) === 'SESSION_EXPIRED') {
        onExpired?.()
      }
    },
    [onExpired],
  )

  const loadLibrary = useCallback(async () => {
    setLibraryLoading(true)
    setLibraryError(null)
    try {
      const list = await listLibraryItems(session, cursor)
      setLibraryItems(list.items)
      setLibraryLoaded(true)
    } catch (error) {
      handleSessionError(error)
      setLibraryError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      setLibraryLoading(false)
    }
  }, [cursor, handleSessionError, session, t])

  const loadPage = useCallback(async () => {
    setPageLoading(true)
    setPageError(null)
    try {
      const next = await readKnowledgePage(session, cursor, pageId)
      setKnowledgePage(next)
      setPageLoaded(true)
    } catch (error) {
      handleSessionError(error)
      setPageError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      setPageLoading(false)
    }
  }, [cursor, handleSessionError, pageId, session, t])

  const loadExternal = useCallback(async () => {
    setExternalLoading(true)
    setExternalError(null)
    try {
      const next = await readExternalMarkdownStatus(session, cursor)
      setExternalMarkdown(next)
      setExternalLoaded(true)
    } catch (error) {
      handleSessionError(error)
      setExternalError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      setExternalLoading(false)
    }
  }, [cursor, handleSessionError, session, t])

  useEffect(() => {
    if (activeTab === 'library' && !libraryLoaded && !libraryLoading) {
      void loadLibrary()
    } else if (activeTab === 'pages' && !pageLoaded && !pageLoading) {
      void loadPage()
    } else if (activeTab === 'external' && !externalLoaded && !externalLoading) {
      void loadExternal()
    }
  }, [
    activeTab,
    externalLoaded,
    externalLoading,
    libraryLoaded,
    libraryLoading,
    loadExternal,
    loadLibrary,
    loadPage,
    pageLoaded,
    pageLoading,
  ])

  function handleLanguageToggle() {
    const next: KnowledgeLanguage = effectiveLanguage === 'zh' ? 'en' : 'zh'
    if (onLanguageChange) {
      onLanguageChange(next)
    } else {
      setInternalLanguage(next)
    }
  }

  function handleTabKeyDown(event: KeyboardEvent<HTMLButtonElement>, current: KnowledgeTab) {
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

  async function handleRegisterLibraryItem(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setRegisterError(null)
    setLibraryFeedback(null)

    if (!isValidLibraryTitle(newTitle)) {
      setRegisterError(t.librarySection.invalidTitleError)
      return
    }

    setRegistering(true)
    try {
      const created = await registerLibraryItem(session, cursor, {
        scope: newScope,
        title: newTitle.trim(),
        category: newCategory,
        storageMode: newStorageMode,
        standardCode: newStandardCode.trim() || null,
        validity: newValidity,
      })
      setLibraryItems((current) => [...current, created])
      setNewTitle('')
      setNewStandardCode('')
      setLibraryFeedback(t.librarySection.registerSuccess(created.title))
    } catch (error) {
      handleSessionError(error)
      setRegisterError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      setRegistering(false)
    }
  }

  function handleConfirmRemoveRecord(item: LibraryItem) {
    setLibraryItems((current) => current.filter((entry) => entry.id !== item.id))
    setPendingRemoveId(null)
    setLibraryFeedback(t.librarySection.removeSuccess(item.title))
  }

  async function handleRestoreVersion(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!knowledgePage) return
    setPageError(null)
    setPageFeedback(null)
    setRestoring(true)
    try {
      const restored = await restoreKnowledgeVersion(session, cursor, knowledgePage.id, {
        backupCurrent: true,
        ...(targetVersionId.trim() ? { versionId: targetVersionId.trim() } : {}),
      })
      setKnowledgePage(restored)
      setTargetVersionId('')
      setPageFeedback(
        t.pagesSection.restoreSuccess(
          restored.title,
          numberFormat.format(restored.historyCount),
        ),
      )
    } catch (error) {
      handleSessionError(error)
      setPageError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      setRestoring(false)
    }
  }

  async function handleToggleExternalEdit() {
    setExternalError(null)
    setExternalFeedback(null)
    setTogglingEdit(true)
    const nextEnabled = !externalMarkdown.editEnabled
    try {
      const updated = await toggleExternalMarkdownEdit(session, cursor, nextEnabled, {
        acknowledgeConflictCheck: true,
      })
      setExternalMarkdown(updated)
      setExternalFeedback(
        updated.editEnabled
          ? t.externalSection.editEnabledFeedback
          : t.externalSection.editDisabledFeedback,
      )
    } catch (error) {
      handleSessionError(error)
      setExternalError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      setTogglingEdit(false)
    }
  }

  async function handleExportBundle(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setExportError(null)
    setExportFeedback(null)
    setExporting(true)
    try {
      const result = await exportKnowledgeBundle(session, cursor, {
        format: exportFormat,
        includeAttachments,
        rewriteRelativeLinks,
        excludePrivate,
      })
      setExportResult(result)
      setExportFeedback(
        t.externalSection.exportSuccess(
          numberFormat.format(result.pageCount),
          numberFormat.format(result.attachmentCount),
        ),
      )
    } catch (error) {
      handleSessionError(error)
      setExportError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      setExporting(false)
    }
  }

  const visibleLibraryItems = useMemo(() => {
    if (validityFilter === 'all') return libraryItems
    return libraryItems.filter((item) => item.validity === validityFilter)
  }, [libraryItems, validityFilter])

  return (
    <section className="knowledge-hub" aria-label={t.title}>
      <header className="knowledge-header">
        <h1>{t.title}</h1>
        <div className="knowledge-header-actions">
          <button type="button" className="knowledge-btn" onClick={handleLanguageToggle}>
            {t.languageToggle}
          </button>
        </div>
      </header>

      {readOnly && (
        <div className="knowledge-banner" data-tone="warning" role="status">
          <ShieldAlert aria-hidden="true" />
          <span>{t.readonlyBanner}</span>
        </div>
      )}

      <div className="knowledge-tablist" role="tablist" aria-label={t.tablistLabel}>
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
              className="knowledge-tab"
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

      {activeTab === 'library' && (
        <div
          id={`${idPrefix}-panel-library`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-library`}
          className="knowledge-panel"
        >
          <article className="knowledge-card" aria-label={t.librarySection.listTitle}>
            <div className="knowledge-section-head">
              <h2>
                <BookOpen aria-hidden="true" />
                {t.librarySection.listTitle}
              </h2>
              <div className="knowledge-toolbar">
                <div className="knowledge-field">
                  <label htmlFor={`${idPrefix}-validity-filter`}>
                    {t.librarySection.filterValidityLabel}
                  </label>
                  <select
                    id={`${idPrefix}-validity-filter`}
                    value={validityFilter}
                    onChange={(event) => setValidityFilter(event.target.value)}
                  >
                    <option value="all">{t.librarySection.filterAll}</option>
                    {LIBRARY_VALIDITIES.map((validity) => (
                      <option key={validity} value={validity}>
                        {t.librarySection.validities[validity] ?? validity}
                      </option>
                    ))}
                  </select>
                </div>
                <button
                  type="button"
                  className="knowledge-btn"
                  disabled={libraryLoading}
                  onClick={() => void loadLibrary()}
                >
                  <RefreshCw aria-hidden="true" />
                  <span>{t.librarySection.refresh}</span>
                </button>
              </div>
            </div>

            <div className="knowledge-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.librarySection.storageSafetyNotice}</span>
            </div>

            <div className="knowledge-banner" data-tone="warning" role="note">
              <ShieldAlert aria-hidden="true" />
              <span>{t.librarySection.removeSafetyNotice}</span>
            </div>

            {libraryError && (
              <div className="knowledge-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{libraryError}</span>
              </div>
            )}

            {libraryFeedback && (
              <div className="knowledge-banner" data-tone="success" role="status">
                <ShieldCheck aria-hidden="true" />
                <span>{libraryFeedback}</span>
              </div>
            )}

            {libraryLoading && <p className="knowledge-muted">{t.librarySection.loading}</p>}

            {!libraryLoading && visibleLibraryItems.length === 0 && (
              <p className="knowledge-muted">{t.librarySection.empty}</p>
            )}

            {visibleLibraryItems.length > 0 && (
              <ul className="knowledge-list">
                {visibleLibraryItems.map((item) => {
                  const isManaged = item.storageMode === 'managed'
                  const confirmingRemove = pendingRemoveId === item.id
                  return (
                    <li
                      key={item.id}
                      className="knowledge-item-card"
                      data-validity={item.validity}
                      data-storage-mode={item.storageMode}
                    >
                      <div className="knowledge-item-head">
                        <div className="knowledge-item-title-row">
                          <span className="knowledge-item-title">{item.title}</span>
                          <span
                            className="knowledge-badge"
                            data-tone={validityTone(item.validity)}
                          >
                            {t.librarySection.validities[item.validity] ?? item.validity}
                          </span>
                          <span
                            className="knowledge-badge"
                            data-tone={isManaged ? 'accent' : undefined}
                          >
                            {t.librarySection.storageModes[item.storageMode] ?? item.storageMode}
                          </span>
                          <span className="knowledge-badge">
                            {t.librarySection.scopes[item.scope] ?? item.scope}
                          </span>
                          <span className="knowledge-badge">
                            {t.librarySection.categories[item.category] ?? item.category}
                          </span>
                        </div>
                        <button
                          type="button"
                          className="knowledge-btn knowledge-btn-danger"
                          disabled={readOnly}
                          onClick={() =>
                            setPendingRemoveId(confirmingRemove ? null : item.id)
                          }
                        >
                          <Trash2 aria-hidden="true" />
                          <span>{t.librarySection.removeAction}</span>
                        </button>
                      </div>

                      <div className="knowledge-meta-row">
                        <span>
                          {item.standardCode
                            ? t.librarySection.standardCodeDisplay(item.standardCode)
                            : t.librarySection.noStandardCode}
                        </span>
                        <span>
                          {t.librarySection.affectedProjectsLabel(
                            numberFormat.format(item.referencedProjectCount),
                          )}
                        </span>
                        {item.supersededById && (
                          <span>{t.librarySection.supersededByLabel(item.supersededById)}</span>
                        )}
                      </div>

                      {confirmingRemove && (
                        <div className="knowledge-inline-confirm" role="region">
                          <span>
                            {t.librarySection.removeConfirmText(item.title, isManaged)}
                          </span>
                          <div className="knowledge-actions-row">
                            <button
                              type="button"
                              className="knowledge-btn knowledge-btn-danger"
                              disabled={readOnly}
                              onClick={() => handleConfirmRemoveRecord(item)}
                            >
                              {t.librarySection.removeConfirmAction}
                            </button>
                            <button
                              type="button"
                              className="knowledge-btn"
                              onClick={() => setPendingRemoveId(null)}
                            >
                              {t.librarySection.removeCancelAction}
                            </button>
                          </div>
                        </div>
                      )}
                    </li>
                  )
                })}
              </ul>
            )}
          </article>

          <article className="knowledge-card" aria-label={t.librarySection.registerTitle}>
            <div className="knowledge-section-head">
              <h2>
                <Plus aria-hidden="true" />
                {t.librarySection.registerTitle}
              </h2>
            </div>

            <div className="knowledge-banner" role="note">
              <ShieldAlert aria-hidden="true" />
              <span>{t.librarySection.validityRuleNotice}</span>
            </div>

            <form className="knowledge-form" onSubmit={handleRegisterLibraryItem} noValidate>
              <div className="knowledge-field-grid">
                <div className="knowledge-field">
                  <label htmlFor={`${idPrefix}-lib-title`}>{t.librarySection.titleLabel}</label>
                  <input
                    id={`${idPrefix}-lib-title`}
                    type="text"
                    value={newTitle}
                    placeholder={t.librarySection.titlePlaceholder}
                    disabled={registering || readOnly}
                    onChange={(event) => setNewTitle(event.target.value)}
                  />
                </div>

                <div className="knowledge-field">
                  <label htmlFor={`${idPrefix}-lib-scope`}>{t.librarySection.scopeLabel}</label>
                  <select
                    id={`${idPrefix}-lib-scope`}
                    value={newScope}
                    disabled={registering || readOnly}
                    onChange={(event) => setNewScope(event.target.value)}
                  >
                    {LIBRARY_SCOPES.map((scope) => (
                      <option key={scope} value={scope}>
                        {t.librarySection.scopes[scope] ?? scope}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="knowledge-field">
                  <label htmlFor={`${idPrefix}-lib-category`}>
                    {t.librarySection.categoryLabel}
                  </label>
                  <select
                    id={`${idPrefix}-lib-category`}
                    value={newCategory}
                    disabled={registering || readOnly}
                    onChange={(event) => setNewCategory(event.target.value)}
                  >
                    {LIBRARY_CATEGORIES.map((category) => (
                      <option key={category} value={category}>
                        {t.librarySection.categories[category] ?? category}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="knowledge-field">
                  <label htmlFor={`${idPrefix}-lib-storage`}>
                    {t.librarySection.storageModeLabel}
                  </label>
                  <select
                    id={`${idPrefix}-lib-storage`}
                    value={newStorageMode}
                    disabled={registering || readOnly}
                    onChange={(event) => setNewStorageMode(event.target.value)}
                  >
                    {LIBRARY_STORAGE_MODES.map((mode) => (
                      <option key={mode} value={mode}>
                        {t.librarySection.storageModes[mode] ?? mode}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="knowledge-field">
                  <label htmlFor={`${idPrefix}-lib-code`}>
                    {t.librarySection.standardCodeLabel}
                  </label>
                  <input
                    id={`${idPrefix}-lib-code`}
                    type="text"
                    value={newStandardCode}
                    placeholder={t.librarySection.standardCodePlaceholder}
                    disabled={registering || readOnly}
                    onChange={(event) => setNewStandardCode(event.target.value)}
                  />
                </div>

                <div className="knowledge-field">
                  <label htmlFor={`${idPrefix}-lib-validity`}>
                    {t.librarySection.validityLabel}
                  </label>
                  <select
                    id={`${idPrefix}-lib-validity`}
                    value={newValidity}
                    disabled={registering || readOnly}
                    onChange={(event) => setNewValidity(event.target.value)}
                  >
                    {LIBRARY_VALIDITIES.map((validity) => (
                      <option key={validity} value={validity}>
                        {t.librarySection.validities[validity] ?? validity}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              {registerError && (
                <div className="knowledge-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <span>{registerError}</span>
                </div>
              )}

              <div className="knowledge-actions-row">
                <button
                  type="submit"
                  className="knowledge-btn knowledge-btn-primary"
                  disabled={registering || readOnly}
                >
                  <Plus aria-hidden="true" />
                  <span>
                    {registering ? t.librarySection.registering : t.librarySection.registerAction}
                  </span>
                </button>
              </div>
            </form>
          </article>
        </div>
      )}

      {activeTab === 'pages' && (
        <div
          id={`${idPrefix}-panel-pages`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-pages`}
          className="knowledge-panel"
        >
          <article className="knowledge-card" aria-label={t.pagesSection.title}>
            <div className="knowledge-section-head">
              <h2>
                <FileText aria-hidden="true" />
                {t.pagesSection.title}
              </h2>
              <button
                type="button"
                className="knowledge-btn"
                disabled={pageLoading}
                onClick={() => void loadPage()}
              >
                <RefreshCw aria-hidden="true" />
                <span>{t.pagesSection.refresh}</span>
              </button>
            </div>

            <div className="knowledge-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.pagesSection.savePolicyNotice}</span>
            </div>

            {pageError && (
              <div className="knowledge-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{pageError}</span>
              </div>
            )}

            {pageFeedback && (
              <div className="knowledge-banner" data-tone="success" role="status">
                <ShieldCheck aria-hidden="true" />
                <span>{pageFeedback}</span>
              </div>
            )}

            {pageLoading && <p className="knowledge-muted">{t.pagesSection.loading}</p>}

            {!pageLoading && !knowledgePage && (
              <p className="knowledge-muted">{t.pagesSection.empty}</p>
            )}

            {knowledgePage && (
              <>
                <div className="knowledge-badge-row">
                  <span className="knowledge-badge">
                    {t.pagesSection.scopes[knowledgePage.scope] ?? knowledgePage.scope}
                  </span>
                  <span
                    className="knowledge-badge"
                    data-tone={knowledgePage.autoSaveCurrent ? 'success' : 'warning'}
                  >
                    {knowledgePage.autoSaveCurrent
                      ? t.pagesSection.autoSaveOnBadge
                      : t.pagesSection.autoSaveOffBadge}
                  </span>
                  <span
                    className="knowledge-badge"
                    data-tone={knowledgePage.autoBackupEnabled ? 'warning' : 'success'}
                  >
                    {knowledgePage.autoBackupEnabled
                      ? t.pagesSection.autoBackupOnBadge
                      : t.pagesSection.autoBackupOffBadge}
                  </span>
                  <span className="knowledge-badge" data-tone="accent">
                    {t.pagesSection.backlinksLabel(
                      numberFormat.format(knowledgePage.backlinkCount),
                    )}
                  </span>
                  <span className="knowledge-badge">
                    {t.pagesSection.historyCountLabel(
                      numberFormat.format(knowledgePage.historyCount),
                    )}
                  </span>
                </div>

                <div className="knowledge-page-shell">
                  <div className="knowledge-page-doc">
                    <h3 className="knowledge-page-title">{knowledgePage.title}</h3>
                    <div className="knowledge-section-head">
                      <h3>
                        {t.pagesSection.blocksTitle(
                          numberFormat.format(knowledgePage.blocks.length),
                        )}
                      </h3>
                    </div>

                    {knowledgePage.blocks.length === 0 ? (
                      <p className="knowledge-muted">{t.pagesSection.blocksEmpty}</p>
                    ) : (
                      <ul className="knowledge-list">
                        {knowledgePage.blocks.map((block) => (
                          <li
                            key={block.id}
                            className="knowledge-block-item"
                            data-block-type={block.type}
                          >
                            <span className="knowledge-block-meta">
                              {t.pagesSection.blockTypes[block.type] ?? block.type}
                              {block.type === 'heading' && block.level ? ` · H${block.level}` : ''}
                            </span>
                            {block.type === 'heading' ? (
                              <p className="knowledge-block-heading">{block.text}</p>
                            ) : (
                              <p className="knowledge-block-text">{block.text}</p>
                            )}
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>

                  <aside className="knowledge-side-box" aria-label={t.pagesSection.linksTitle}>
                    <div className="knowledge-section-head">
                      <h3>
                        <Link2 aria-hidden="true" />
                        {t.pagesSection.linksTitle}
                      </h3>
                    </div>
                    <p className="knowledge-muted">
                      {t.pagesSection.outgoingLinksTitle(
                        numberFormat.format(knowledgePage.outgoingLinks.length),
                      )}
                    </p>
                    {knowledgePage.outgoingLinks.length === 0 ? (
                      <p className="knowledge-muted">{t.pagesSection.outgoingLinksEmpty}</p>
                    ) : (
                      <ul className="knowledge-chip-list">
                        {knowledgePage.outgoingLinks.map((target) => (
                          <li key={target} className="knowledge-chip knowledge-chip-link">
                            [[{target}]]
                          </li>
                        ))}
                      </ul>
                    )}
                    <div className="knowledge-meta-row">
                      <span>
                        {t.pagesSection.backlinksLabel(
                          numberFormat.format(knowledgePage.backlinkCount),
                        )}
                      </span>
                      <span>
                        {t.pagesSection.historyCountLabel(
                          numberFormat.format(knowledgePage.historyCount),
                        )}
                      </span>
                    </div>
                  </aside>
                </div>
              </>
            )}
          </article>

          <article className="knowledge-card" aria-label={t.pagesSection.restoreTitle}>
            <div className="knowledge-section-head">
              <h2>
                <History aria-hidden="true" />
                {t.pagesSection.restoreTitle}
              </h2>
            </div>

            <div className="knowledge-banner" data-tone="warning" role="note">
              <RotateCcw aria-hidden="true" />
              <span>{t.pagesSection.restoreBackupNotice}</span>
            </div>

            <form className="knowledge-form" onSubmit={handleRestoreVersion} noValidate>
              <div className="knowledge-field-grid knowledge-field-grid-two">
                <div className="knowledge-field">
                  <label htmlFor={`${idPrefix}-restore-version`}>
                    {t.pagesSection.versionIdLabel}
                  </label>
                  <input
                    id={`${idPrefix}-restore-version`}
                    type="text"
                    value={targetVersionId}
                    placeholder={t.pagesSection.versionIdPlaceholder}
                    disabled={restoring || readOnly || !knowledgePage}
                    onChange={(event) => setTargetVersionId(event.target.value)}
                  />
                </div>
              </div>

              <div className="knowledge-actions-row">
                <button
                  type="submit"
                  className="knowledge-btn knowledge-btn-primary"
                  disabled={restoring || readOnly || !knowledgePage}
                >
                  <RotateCcw aria-hidden="true" />
                  <span>
                    {restoring ? t.pagesSection.restoringAction : t.pagesSection.restoreAction}
                  </span>
                </button>
              </div>
            </form>
          </article>
        </div>
      )}

      {activeTab === 'external' && (
        <div
          id={`${idPrefix}-panel-external`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-external`}
          className="knowledge-panel"
        >
          <article className="knowledge-card" aria-label={t.externalSection.markdownTitle}>
            <div className="knowledge-section-head">
              <h2>
                <FolderLock aria-hidden="true" />
                {t.externalSection.markdownTitle}
              </h2>
              <button
                type="button"
                className="knowledge-btn"
                disabled={externalLoading}
                onClick={() => void loadExternal()}
              >
                <RefreshCw aria-hidden="true" />
                <span>{t.externalSection.refresh}</span>
              </button>
            </div>

            <div className="knowledge-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.externalSection.readOnlyPolicyNotice}</span>
            </div>

            {externalMarkdown.conflictDetected && (
              <div className="knowledge-banner" data-tone="danger" role="alert">
                <AlertTriangle aria-hidden="true" />
                <span>{t.externalSection.conflictAlert}</span>
              </div>
            )}

            {externalError && (
              <div className="knowledge-banner" data-tone="danger" role="alert">
                <ShieldAlert aria-hidden="true" />
                <span>{externalError}</span>
              </div>
            )}

            {externalFeedback && (
              <div className="knowledge-banner" data-tone="success" role="status">
                <ShieldCheck aria-hidden="true" />
                <span>{externalFeedback}</span>
              </div>
            )}

            {externalLoading && <p className="knowledge-muted">{t.externalSection.loading}</p>}

            <div className="knowledge-badge-row">
              {externalMarkdown.readOnlyByDefault && (
                <span className="knowledge-badge" data-tone="success">
                  {t.externalSection.defaultReadOnlyBadge}
                </span>
              )}
              <span
                className="knowledge-badge"
                data-tone={externalMarkdown.editEnabled ? 'warning' : 'accent'}
              >
                {externalMarkdown.editEnabled
                  ? t.externalSection.editEnabledBadge
                  : t.externalSection.editDisabledBadge}
              </span>
              {!externalMarkdown.conflictDetected && (
                <span className="knowledge-badge" data-tone="success">
                  {t.externalSection.noConflictBadge}
                </span>
              )}
            </div>

            <div className="knowledge-result-box">
              <div className="knowledge-section-head">
                <h3>{t.externalSection.protectedDirsTitle}</h3>
              </div>
              {externalMarkdown.protectedConfigDirs.length === 0 ? (
                <p className="knowledge-muted">{t.externalSection.protectedDirsEmpty}</p>
              ) : (
                <ul className="knowledge-chip-list">
                  {externalMarkdown.protectedConfigDirs.map((dir) => (
                    <li key={dir} className="knowledge-chip">
                      {dir}
                    </li>
                  ))}
                </ul>
              )}
            </div>

            <div className="knowledge-actions-row">
              <button
                type="button"
                className={
                  externalMarkdown.editEnabled
                    ? 'knowledge-btn'
                    : 'knowledge-btn knowledge-btn-primary'
                }
                disabled={togglingEdit || readOnly}
                onClick={() => void handleToggleExternalEdit()}
              >
                {externalMarkdown.editEnabled ? (
                  <Lock aria-hidden="true" />
                ) : (
                  <Unlock aria-hidden="true" />
                )}
                <span>
                  {togglingEdit
                    ? t.externalSection.togglingEdit
                    : externalMarkdown.editEnabled
                      ? t.externalSection.disableEditAction
                      : t.externalSection.enableEditAction}
                </span>
              </button>
            </div>
          </article>

          <article className="knowledge-card" aria-label={t.externalSection.exportTitle}>
            <div className="knowledge-section-head">
              <h2>
                <Package aria-hidden="true" />
                {t.externalSection.exportTitle}
              </h2>
            </div>

            <div className="knowledge-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.externalSection.exportPolicyNotice}</span>
            </div>

            <form className="knowledge-form" onSubmit={handleExportBundle} noValidate>
              <div className="knowledge-field-grid knowledge-field-grid-two">
                <div className="knowledge-field">
                  <label htmlFor={`${idPrefix}-export-format`}>
                    {t.externalSection.formatLabel}
                  </label>
                  <select
                    id={`${idPrefix}-export-format`}
                    value={exportFormat}
                    disabled={exporting || readOnly}
                    onChange={(event) => setExportFormat(event.target.value)}
                  >
                    {KNOWLEDGE_EXPORT_FORMATS.map((format) => (
                      <option key={format} value={format}>
                        {t.externalSection.formats[format] ?? format}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              <div className="knowledge-checkbox-list">
                <label className="knowledge-checkbox">
                  <input
                    type="checkbox"
                    checked={includeAttachments}
                    disabled={exporting || readOnly}
                    onChange={(event) => setIncludeAttachments(event.target.checked)}
                  />
                  <span>{t.externalSection.includeAttachmentsLabel}</span>
                </label>

                <label className="knowledge-checkbox">
                  <input
                    type="checkbox"
                    checked={rewriteRelativeLinks}
                    disabled={exporting || readOnly}
                    onChange={(event) => setRewriteRelativeLinks(event.target.checked)}
                  />
                  <span>{t.externalSection.rewriteLinksLabel}</span>
                </label>

                <label className="knowledge-checkbox">
                  <input
                    type="checkbox"
                    checked={excludePrivate}
                    disabled={exporting || readOnly}
                    onChange={(event) => setExcludePrivate(event.target.checked)}
                  />
                  <span>{t.externalSection.excludePrivateLabel}</span>
                </label>
              </div>

              {exportError && (
                <div className="knowledge-banner" data-tone="danger" role="alert">
                  <ShieldAlert aria-hidden="true" />
                  <span>{exportError}</span>
                </div>
              )}

              {exportFeedback && (
                <div className="knowledge-banner" data-tone="success" role="status">
                  <ShieldCheck aria-hidden="true" />
                  <span>{exportFeedback}</span>
                </div>
              )}

              <div className="knowledge-actions-row">
                <button
                  type="submit"
                  className="knowledge-btn knowledge-btn-primary"
                  disabled={exporting || readOnly}
                >
                  <Package aria-hidden="true" />
                  <span>
                    {exporting
                      ? t.externalSection.exportingAction
                      : t.externalSection.exportAction}
                  </span>
                </button>
              </div>
            </form>

            {exportResult && (
              <div
                className="knowledge-result-box"
                aria-label={t.externalSection.exportResultTitle}
              >
                <div className="knowledge-section-head">
                  <h3>{t.externalSection.exportResultTitle}</h3>
                  <span className="knowledge-badge">
                    {t.externalSection.formats[exportResult.format] ?? exportResult.format}
                  </span>
                </div>

                <div className="knowledge-metric-grid">
                  <div className="knowledge-metric">
                    <span className="knowledge-metric-label">
                      {t.externalSection.pageCountMetric}
                    </span>
                    <span className="knowledge-metric-value">
                      {numberFormat.format(exportResult.pageCount)}
                    </span>
                  </div>
                  <div className="knowledge-metric">
                    <span className="knowledge-metric-label">
                      {t.externalSection.attachmentCountMetric}
                    </span>
                    <span className="knowledge-metric-value">
                      {numberFormat.format(exportResult.attachmentCount)}
                    </span>
                  </div>
                  <div className="knowledge-metric">
                    <span className="knowledge-metric-label">
                      {t.externalSection.relativeLinksLabel}
                    </span>
                    <span className="knowledge-metric-value">
                      {exportResult.relativeLinksRewritten
                        ? t.externalSection.relativeLinksRewrittenYes
                        : t.externalSection.relativeLinksRewrittenNo}
                    </span>
                  </div>
                </div>

                <div className="knowledge-section-head">
                  <h3>
                    {t.externalSection.lossyTitle(
                      numberFormat.format(exportResult.lossyConversions.length),
                    )}
                  </h3>
                </div>

                {exportResult.lossyConversions.length === 0 ? (
                  <p className="knowledge-muted">{t.externalSection.lossyEmpty}</p>
                ) : (
                  <ul className="knowledge-list">
                    {exportResult.lossyConversions.map((entry) => (
                      <li key={entry} className="knowledge-lossy-item">
                        <AlertTriangle aria-hidden="true" />
                        <span>{entry}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </article>
        </div>
      )}
    </section>
  )
}
