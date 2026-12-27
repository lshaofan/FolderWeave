import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import {
  ArrowUpCircle,
  Columns2,
  Copy,
  ExternalLink,
  FileText,
  FolderOpen,
  HardDrive,
  Maximize2,
  PanelRight,
  PictureInPicture2,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  X,
} from 'lucide-react'
import { errorCode } from './bridge/errors'
import {
  clearPreviewCache,
  formatCopyTarget,
  listPreviewComponents,
  readPreviewCacheStatus,
  readPreviewPrefs,
  savePreviewPrefs,
  type CopyTargetKind,
  type FormatOpenBehavior,
  type PreviewCacheStatus,
  type PreviewComponentList,
  type PreviewMode,
  type PreviewPrefs,
} from './bridge/preview'
import {
  applyProjectUpgrade,
  readUpgradePlan,
  type UpgradeApplyResult,
  type UpgradePlan,
} from './bridge/upgrade'
import {
  formatPreviewBytes,
  previewCopy,
  type PreviewLanguage,
  type PreviewWords,
} from './PreviewCopy'
import './styles/preview.css'

const controlChars = /\p{Cc}/u
const previewModes: readonly PreviewMode[] = ['side', 'fullscreen', 'window', 'split']
const copyKinds: readonly CopyTargetKind[] = ['fileName', 'relativePath', 'fullPath']
const behaviorKinds: readonly FormatOpenBehavior['kind'][] = [
  'builtin',
  'systemDefault',
  'localApp',
  'askEachTime',
]

function inferFormat(file?: PreviewFileItem | null): string {
  if (!file) return ''
  if (file.extension) return file.extension.replace(/^\./, '').trim().toLowerCase()
  const dot = file.fileName.lastIndexOf('.')
  if (dot > 0 && dot < file.fileName.length - 1) {
    return file.fileName.slice(dot + 1).trim().toLowerCase()
  }
  return ''
}

function isValidLocalAppPath(path: string): boolean {
  const trimmed = path.trim()
  return trimmed.length > 0 && !controlChars.test(trimmed)
}

function resolveErrorText(error: unknown, fallback: string, t: PreviewWords): string {
  const code = errorCode(error)
  if (typeof code === 'string' && code in t.errors) {
    return t.errors[code] ?? fallback
  }
  return fallback
}

function modeIcon(mode: PreviewMode) {
  switch (mode) {
    case 'side':
      return <PanelRight aria-hidden="true" />
    case 'fullscreen':
      return <Maximize2 aria-hidden="true" />
    case 'window':
      return <PictureInPicture2 aria-hidden="true" />
    case 'split':
      return <Columns2 aria-hidden="true" />
  }
}

export type PreviewFileItem = {
  recordId: string
  fileName: string
  relativePath: string
  extension?: string
  available?: boolean
}

export type PreviewShellProps = {
  session: string
  cursor: string
  language: PreviewLanguage
  file?: PreviewFileItem | null
  compareFile?: PreviewFileItem | null
  availableFormats?: string[]
  initialPrefs?: PreviewPrefs
  initialMode?: PreviewMode
  readOnly?: boolean
  onModeChange?: (mode: PreviewMode) => void
  onClose?: () => void
  onOpenExternal?: (request: {
    file: PreviewFileItem
    behavior: FormatOpenBehavior
  }) => void | Promise<void>
  onLocateOriginal?: (file: PreviewFileItem) => void | Promise<void>
  onExpired?: () => void
  children?: ReactNode
  compareChildren?: ReactNode
}

type Feedback = {
  kind: 'status' | 'alert'
  tone?: 'success' | 'warning'
  text: string
}

export function PreviewShell({
  session,
  cursor,
  language,
  file,
  compareFile,
  availableFormats,
  initialPrefs,
  initialMode,
  readOnly = false,
  onModeChange,
  onClose,
  onOpenExternal,
  onLocateOriginal,
  onExpired,
  children,
  compareChildren,
}: PreviewShellProps) {
  const t = previewCopy[language]
  const headingId = useId()
  const formatSelectId = useId()
  const behaviorSelectId = useId()
  const defaultModeSelectId = useId()
  const localAppInputId = useId()
  const askMethodId = useId()
  const askAppPathId = useId()

  const activeFileFormat = inferFormat(file)
  const [prefs, setPrefs] = useState<PreviewPrefs | undefined>(initialPrefs)
  const [loadingPrefs, setLoadingPrefs] = useState(!initialPrefs)
  const [mode, setMode] = useState<PreviewMode>(initialMode ?? initialPrefs?.defaultMode ?? 'side')
  const [draftDefaultMode, setDraftDefaultMode] = useState<PreviewMode>(initialPrefs?.defaultMode ?? 'side')
  const [draftBehaviors, setDraftBehaviors] = useState<Record<string, FormatOpenBehavior>>(
    initialPrefs?.formatBehaviors ?? {},
  )
  const [selectedFormat, setSelectedFormat] = useState<string>(
    activeFileFormat || Object.keys(initialPrefs?.formatBehaviors ?? {})[0] || 'pdf',
  )
  const [savingPrefs, setSavingPrefs] = useState(false)
  const [prefsFeedback, setPrefsFeedback] = useState<Feedback>()
  const [pathError, setPathError] = useState(false)

  const [copyBusy, setCopyBusy] = useState(false)
  const [copiedValue, setCopiedValue] = useState<string>()
  const [copyFeedback, setCopyFeedback] = useState<Feedback>()
  const copyEpoch = useRef(0)
  useLayoutEffect(() => {
    ++copyEpoch.current
    setCopiedValue(undefined)
    setCopyFeedback(undefined)
    setCopyBusy(false)
  }, [session, cursor, file?.recordId])

  const [openConfirmOpen, setOpenConfirmOpen] = useState(false)
  const [askKind, setAskKind] = useState<'systemDefault' | 'localApp'>('systemDefault')
  const [askAppPath, setAskAppPath] = useState('')
  const [askPathError, setAskPathError] = useState(false)
  const [externalBusy, setExternalBusy] = useState(false)
  const [externalFeedback, setExternalFeedback] = useState<Feedback>()

  const live = useRef(true)
  const tRef = useRef(t)
  tRef.current = t
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
    }
  }, [])

  useEffect(() => {
    if (initialPrefs) {
      setPrefs(initialPrefs)
      setDraftDefaultMode(initialPrefs.defaultMode)
      setDraftBehaviors(initialPrefs.formatBehaviors)
      setLoadingPrefs(false)
      if (!initialMode) setMode(initialPrefs.defaultMode)
      return
    }
    let cancelled = false
    setLoadingPrefs(true)
    setPrefsFeedback(undefined)
    readPreviewPrefs(session)
      .then(loaded => {
        if (cancelled) return
        setPrefs(loaded)
        setDraftDefaultMode(loaded.defaultMode)
        setDraftBehaviors(loaded.formatBehaviors)
        if (!initialMode) setMode(loaded.defaultMode)
      })
      .catch(error => {
        if (cancelled) return
        if (errorCode(error) === 'STALE_SESSION') {
          onExpired?.()
          return
        }
        const words = tRef.current
        setPrefsFeedback({ kind: 'alert', text: resolveErrorText(error, words.prefsLoadFailed, words) })
      })
      .finally(() => {
        if (!cancelled) setLoadingPrefs(false)
      })
    return () => {
      cancelled = true
    }
  }, [session, initialPrefs, initialMode, onExpired])

  const formatOptions = useMemo(() => {
    const set = new Set<string>()
    if (activeFileFormat) set.add(activeFileFormat)
    for (const key of Object.keys(draftBehaviors)) {
      const normalized = key.trim().toLowerCase()
      if (normalized) set.add(normalized)
    }
    for (const ext of availableFormats ?? []) {
      const normalized = ext.replace(/^\./, '').trim().toLowerCase()
      if (normalized) set.add(normalized)
    }
    if (set.size === 0) set.add('pdf')
    return Array.from(set)
  }, [activeFileFormat, draftBehaviors, availableFormats])

  useEffect(() => {
    if (activeFileFormat) {
      setSelectedFormat(activeFileFormat)
    } else if (!formatOptions.includes(selectedFormat) && formatOptions[0]) {
      setSelectedFormat(formatOptions[0])
    }
  }, [activeFileFormat, formatOptions, selectedFormat])

  const currentFormatBehavior: FormatOpenBehavior =
    draftBehaviors[selectedFormat] ?? { kind: 'builtin' }

  const activeFileBehavior: FormatOpenBehavior =
    (activeFileFormat ? draftBehaviors[activeFileFormat] : undefined) ?? { kind: 'builtin' }

  const fileAvailable = !!file && file.available !== false

  const switchMode = useCallback(
    (nextMode: PreviewMode) => {
      setMode(nextMode)
      onModeChange?.(nextMode)
    },
    [onModeChange],
  )

  function handleKeyDown(event: KeyboardEvent<HTMLElement>) {
    if (event.key !== 'Escape' || event.nativeEvent.isComposing) return
    event.stopPropagation()
    if (openConfirmOpen) {
      setOpenConfirmOpen(false)
      setAskPathError(false)
      setExternalFeedback({ kind: 'status', text: t.openCancelled })
      return
    }
    if (mode !== 'side') {
      switchMode('side')
      return
    }
    onClose?.()
  }

  function handleBehaviorKindChange(nextKind: FormatOpenBehavior['kind']) {
    setPathError(false)
    setPrefsFeedback(undefined)
    setDraftBehaviors(prev => {
      const existing = prev[selectedFormat]
      const next: FormatOpenBehavior =
        nextKind === 'localApp'
          ? { kind: 'localApp', appPath: existing?.kind === 'localApp' ? existing.appPath : '' }
          : { kind: nextKind }
      return { ...prev, [selectedFormat]: next }
    })
  }

  function handleLocalAppPathChange(appPath: string) {
    setPathError(false)
    setPrefsFeedback(undefined)
    setDraftBehaviors(prev => ({
      ...prev,
      [selectedFormat]: { kind: 'localApp', appPath },
    }))
  }

  async function handleSavePrefs() {
    if (readOnly || savingPrefs) return
    const selected = draftBehaviors[selectedFormat]
    if (selected?.kind === 'localApp' && !isValidLocalAppPath(selected.appPath)) {
      setPathError(true)
      setPrefsFeedback({ kind: 'alert', text: t.localAppPathInvalid })
      return
    }
    const sanitized: Record<string, FormatOpenBehavior> = {}
    for (const [ext, behavior] of Object.entries(draftBehaviors)) {
      if (behavior.kind === 'localApp') {
        if (!isValidLocalAppPath(behavior.appPath)) {
          setPathError(true)
          setPrefsFeedback({ kind: 'alert', text: t.localAppPathInvalid })
          return
        }
        sanitized[ext] = { kind: 'localApp', appPath: behavior.appPath.trim() }
      } else {
        sanitized[ext] = behavior
      }
    }

    setSavingPrefs(true)
    setPrefsFeedback(undefined)
    try {
      const saved = await savePreviewPrefs(session, {
        defaultMode: draftDefaultMode,
        formatBehaviors: sanitized,
      })
      if (!live.current) return
      setPrefs(saved)
      setDraftDefaultMode(saved.defaultMode)
      setDraftBehaviors(saved.formatBehaviors)
      setPrefsFeedback({ kind: 'status', tone: 'success', text: t.prefsSaved })
    } catch (error) {
      if (!live.current) return
      if (errorCode(error) === 'STALE_SESSION') {
        onExpired?.()
        return
      }
      setPrefsFeedback({ kind: 'alert', text: resolveErrorText(error, t.prefsSaveFailed, t) })
    } finally {
      if (live.current) setSavingPrefs(false)
    }
  }

  async function handleCopy(kind: CopyTargetKind) {
    if (!file || copyBusy) return
    const epoch = copyEpoch.current
    const current = () => live.current && epoch === copyEpoch.current
    setCopiedValue(undefined)
    setCopyBusy(true)
    setCopyFeedback(undefined)
    try {
      const result = await formatCopyTarget(session, cursor, file.recordId, kind)
      if (!current()) return
      const label = t.copyTargetLabels[kind]
      if (result.copied) {
        setCopyFeedback({ kind: 'status', tone: 'success', text: t.copiedTarget(label) })
        return
      }
      setCopiedValue(result.value)
      try {
        if (navigator.clipboard?.writeText) {
          await navigator.clipboard.writeText(result.value)
          if (current()) {
            setCopyFeedback({ kind: 'status', tone: 'success', text: t.copiedTarget(label) })
          }
        } else if (current()) {
          setCopyFeedback({ kind: 'status', text: t.copyManual })
        }
      } catch {
        if (current()) {
          setCopyFeedback({ kind: 'status', text: t.copyManual })
        }
      }
    } catch (error) {
      if (!current()) return
      if (errorCode(error) === 'STALE_SESSION') {
        onExpired?.()
        return
      }
      setCopyFeedback({ kind: 'alert', text: resolveErrorText(error, t.copyFailed, t) })
    } finally {
      if (current()) setCopyBusy(false)
    }
  }

  function handleStartExternalOpen() {
    if (!fileAvailable || externalBusy) return
    setExternalFeedback(undefined)
    setAskPathError(false)
    if (activeFileBehavior.kind === 'localApp') {
      setAskKind('localApp')
      setAskAppPath(activeFileBehavior.appPath)
    } else {
      setAskKind('systemDefault')
      setAskAppPath('')
    }
    setOpenConfirmOpen(true)
  }

  function handleCancelExternalOpen() {
    setOpenConfirmOpen(false)
    setAskPathError(false)
    setExternalFeedback({ kind: 'status', text: t.openCancelled })
  }

  async function handleConfirmExternalOpen() {
    if (!file || !fileAvailable || externalBusy) return
    const chosen: FormatOpenBehavior =
      activeFileBehavior.kind === 'localApp' && !needsAskSelection
        ? activeFileBehavior
        : activeFileBehavior.kind === 'systemDefault' && !needsAskSelection
          ? activeFileBehavior
          : askKind === 'localApp'
            ? { kind: 'localApp', appPath: askAppPath.trim() }
            : { kind: 'systemDefault' }

    if (chosen.kind === 'localApp' && !isValidLocalAppPath(chosen.appPath)) {
      setAskPathError(true)
      setExternalFeedback({ kind: 'alert', text: t.localAppPathInvalid })
      return
    }

    setExternalBusy(true)
    setExternalFeedback(undefined)
    try {
      await onOpenExternal?.({ file, behavior: chosen })
      if (!live.current) return
      setOpenConfirmOpen(false)
      setExternalFeedback({ kind: 'status', tone: 'success', text: t.openLaunched(file.fileName) })
    } catch (error) {
      if (!live.current) return
      if (errorCode(error) === 'STALE_SESSION') {
        onExpired?.()
        return
      }
      setExternalFeedback({ kind: 'alert', text: resolveErrorText(error, t.openFailed, t) })
    } finally {
      if (live.current) setExternalBusy(false)
    }
  }

  async function handleLocateOriginal() {
    if (!file || !fileAvailable || externalBusy) return
    setExternalBusy(true)
    setExternalFeedback(undefined)
    try {
      await onLocateOriginal?.(file)
      if (!live.current) return
      setExternalFeedback({ kind: 'status', tone: 'success', text: t.locateDone(file.fileName) })
    } catch (error) {
      if (!live.current) return
      if (errorCode(error) === 'STALE_SESSION') {
        onExpired?.()
        return
      }
      setExternalFeedback({ kind: 'alert', text: resolveErrorText(error, t.locateFailed, t) })
    } finally {
      if (live.current) setExternalBusy(false)
    }
  }

  const needsAskSelection =
    activeFileBehavior.kind === 'askEachTime' || activeFileBehavior.kind === 'builtin'
  const confirmMethodLabel = needsAskSelection
    ? t.behaviors[askKind]
    : activeFileBehavior.kind === 'localApp'
      ? `${t.behaviors.localApp} (${activeFileBehavior.appPath})`
      : t.behaviors[activeFileBehavior.kind]

  return (
    <section
      className="preview-shell"
      data-mode={mode}
      aria-labelledby={headingId}
      onKeyDown={handleKeyDown}
    >
      <header className="preview-head">
        <div className="preview-title-group">
          <h2 id={headingId}>{t.shellTitle}</h2>
          {file && (
            <span className="preview-file-name">
              <bdi>{file.fileName}</bdi>
            </span>
          )}
        </div>

        <div className="preview-toolbar" role="toolbar" aria-label={t.modeToolbarLabel}>
          {previewModes.map(item => (
            <button
              key={item}
              type="button"
              aria-pressed={mode === item}
              onClick={() => switchMode(item)}
            >
              {modeIcon(item)}
              <span>{t.modes[item]}</span>
            </button>
          ))}
          {mode !== 'side' && (
            <button type="button" onClick={() => switchMode('side')}>
              {t.exitMode}
            </button>
          )}
          {onClose && (
            <button type="button" aria-label={t.closePreview} onClick={onClose}>
              <X aria-hidden="true" />
            </button>
          )}
        </div>
      </header>

      <div className="preview-stage">
        <div className="preview-pane" data-pane="primary">
          <div className="preview-pane-head">
            <span>{t.primaryPane}</span>
            {file && (
              <strong>
                <bdi>{file.fileName}</bdi>
              </strong>
            )}
          </div>
          <div className="preview-pane-body">
            {!file ? (
              <p className="preview-muted">{t.noFileSelected}</p>
            ) : children ? (
              children
            ) : (
              <div>
                <p>
                  <FileText aria-hidden="true" /> {t.previewPlaceholder(file.fileName)}
                </p>
                <p className="preview-muted">
                  <bdi>{file.relativePath}</bdi>
                </p>
              </div>
            )}
          </div>
        </div>

        {mode === 'split' && (
          <div className="preview-pane" data-pane="compare">
            <div className="preview-pane-head">
              <span>{t.comparePane}</span>
              {compareFile && (
                <strong>
                  <bdi>{compareFile.fileName}</bdi>
                </strong>
              )}
            </div>
            <div className="preview-pane-body">
              {!compareFile ? (
                <p className="preview-muted">{t.emptyComparePane}</p>
              ) : compareChildren ? (
                compareChildren
              ) : (
                <div>
                  <p>
                    <FileText aria-hidden="true" /> {t.previewPlaceholder(compareFile.fileName)}
                  </p>
                  <p className="preview-muted">
                    <bdi>{compareFile.relativePath}</bdi>
                  </p>
                </div>
              )}
            </div>
          </div>
        )}
      </div>

      <div className="preview-section">
        <div className="preview-actions" role="group" aria-label={t.copyGroupLabel}>
          {copyKinds.map(kind => (
            <button
              key={kind}
              type="button"
              disabled={!file || copyBusy}
              onClick={() => void handleCopy(kind)}
            >
              <Copy aria-hidden="true" />
              <span>{t.copyTargets[kind]}</span>
            </button>
          ))}
          <button
            type="button"
            disabled={!fileAvailable || externalBusy}
            onClick={handleStartExternalOpen}
          >
            <ExternalLink aria-hidden="true" />
            <span>{t.openExternal}</span>
          </button>
          <button
            type="button"
            disabled={!fileAvailable || externalBusy}
            onClick={() => void handleLocateOriginal()}
          >
            <FolderOpen aria-hidden="true" />
            <span>{t.locateOriginal}</span>
          </button>
        </div>

        {file && !fileAvailable && (
          <p className="preview-alert" data-tone="warning" role="alert">
            {t.missingOriginal}
          </p>
        )}

        {copyFeedback && (
          <p
            className={copyFeedback.kind === 'alert' ? 'preview-alert' : 'preview-status'}
            data-tone={copyFeedback.tone}
            role={copyFeedback.kind === 'alert' ? 'alert' : 'status'}
          >
            {copyFeedback.text}
          </p>
        )}
        {copiedValue && (
          <code className="preview-copy-value" dir="auto">
            {copiedValue}
          </code>
        )}

        {openConfirmOpen && file && (
          <div className="preview-confirm" role="region" aria-label={t.openConfirmTitle}>
            <h3>{t.openConfirmTitle}</h3>
            <p>{t.openConfirmBody(file.fileName, confirmMethodLabel)}</p>
            {needsAskSelection && (
              <div className="preview-form-grid">
                <label className="preview-field" htmlFor={askMethodId}>
                  <span>{t.askBehaviorLabel}</span>
                  <select
                    id={askMethodId}
                    value={askKind}
                    disabled={externalBusy}
                    onChange={event => {
                      setAskKind(event.target.value as 'systemDefault' | 'localApp')
                      setAskPathError(false)
                    }}
                  >
                    <option value="systemDefault">{t.behaviors.systemDefault}</option>
                    <option value="localApp">{t.behaviors.localApp}</option>
                  </select>
                </label>
                {askKind === 'localApp' && (
                  <label className="preview-field" htmlFor={askAppPathId}>
                    <span>{t.localAppPathLabel}</span>
                    <input
                      id={askAppPathId}
                      type="text"
                      value={askAppPath}
                      placeholder={t.localAppPathPlaceholder}
                      aria-invalid={askPathError}
                      disabled={externalBusy}
                      onChange={event => {
                        setAskAppPath(event.target.value)
                        setAskPathError(false)
                      }}
                    />
                  </label>
                )}
              </div>
            )}
            <div className="preview-actions">
              <button
                type="button"
                className="preview-primary"
                disabled={externalBusy}
                onClick={() => void handleConfirmExternalOpen()}
              >
                {t.confirmOpen}
              </button>
              <button type="button" disabled={externalBusy} onClick={handleCancelExternalOpen}>
                {t.cancelOpen}
              </button>
            </div>
          </div>
        )}

        {externalFeedback && (
          <p
            className={externalFeedback.kind === 'alert' ? 'preview-alert' : 'preview-status'}
            data-tone={externalFeedback.tone}
            role={externalFeedback.kind === 'alert' ? 'alert' : 'status'}
          >
            {externalFeedback.text}
          </p>
        )}
      </div>

      <div className="preview-section">
        <div className="preview-section-head">
          <h3>{t.openBehaviorTitle}</h3>
        </div>
        <p className="preview-hint">{t.folderweaveOnlyHint}</p>

        {loadingPrefs && !prefs && (
          <p className="preview-status" role="status">
            {t.loadingPrefs}
          </p>
        )}

        {readOnly && (
          <p className="preview-status" role="status">
            {t.readonlyNotice}
          </p>
        )}

        <div className="preview-form-grid">
          <label className="preview-field" htmlFor={defaultModeSelectId}>
            <span>{t.defaultModeLabel}</span>
            <select
              id={defaultModeSelectId}
              value={draftDefaultMode}
              disabled={readOnly || savingPrefs}
              onChange={event => {
                setDraftDefaultMode(event.target.value as PreviewMode)
                setPrefsFeedback(undefined)
              }}
            >
              {previewModes.map(item => (
                <option key={item} value={item}>
                  {t.modes[item]}
                </option>
              ))}
            </select>
          </label>

          <label className="preview-field" htmlFor={formatSelectId}>
            <span>{t.formatLabel}</span>
            <select
              id={formatSelectId}
              value={selectedFormat}
              disabled={savingPrefs}
              onChange={event => {
                setSelectedFormat(event.target.value)
                setPathError(false)
                setPrefsFeedback(undefined)
              }}
            >
              {formatOptions.map(ext => (
                <option key={ext} value={ext}>
                  .{ext}
                </option>
              ))}
            </select>
          </label>

          <label className="preview-field" htmlFor={behaviorSelectId}>
            <span>{t.behaviorLabel}</span>
            <select
              id={behaviorSelectId}
              value={currentFormatBehavior.kind}
              disabled={readOnly || savingPrefs}
              onChange={event =>
                handleBehaviorKindChange(event.target.value as FormatOpenBehavior['kind'])
              }
            >
              {behaviorKinds.map(kind => (
                <option key={kind} value={kind}>
                  {t.behaviors[kind]}
                </option>
              ))}
            </select>
          </label>
        </div>

        {currentFormatBehavior.kind === 'localApp' && (
          <label className="preview-field" htmlFor={localAppInputId}>
            <span>{t.localAppPathLabel}</span>
            <input
              id={localAppInputId}
              type="text"
              value={currentFormatBehavior.appPath}
              placeholder={t.localAppPathPlaceholder}
              aria-invalid={pathError}
              disabled={readOnly || savingPrefs}
              onChange={event => handleLocalAppPathChange(event.target.value)}
            />
          </label>
        )}

        <div className="preview-actions">
          <button
            type="button"
            className="preview-primary"
            disabled={readOnly || savingPrefs || loadingPrefs}
            onClick={() => void handleSavePrefs()}
          >
            {savingPrefs ? t.savingPrefs : t.savePrefs}
          </button>
        </div>

        {prefsFeedback && (
          <p
            className={prefsFeedback.kind === 'alert' ? 'preview-alert' : 'preview-status'}
            data-tone={prefsFeedback.tone}
            role={prefsFeedback.kind === 'alert' ? 'alert' : 'status'}
          >
            {prefsFeedback.text}
          </p>
        )}
      </div>
    </section>
  )
}

export type PreviewSettingsPanelProps = {
  session: string
  language: PreviewLanguage
  initialComponents?: PreviewComponentList
  initialCache?: PreviewCacheStatus
  readOnly?: boolean
  onCacheCleared?: (status: PreviewCacheStatus) => void
  onExpired?: () => void
}

export function PreviewSettingsPanel({
  session,
  language,
  initialComponents,
  initialCache,
  readOnly = false,
  onCacheCleared,
  onExpired,
}: PreviewSettingsPanelProps) {
  const t = previewCopy[language]
  const headingId = useId()
  const numberFormat = useMemo(() => new Intl.NumberFormat(language), [language])

  const [components, setComponents] = useState<PreviewComponentList | undefined>(initialComponents)
  const [loadingComponents, setLoadingComponents] = useState(!initialComponents)
  const [componentsError, setComponentsError] = useState<string>()

  const [cache, setCache] = useState<PreviewCacheStatus | undefined>(initialCache)
  const [loadingCache, setLoadingCache] = useState(!initialCache)
  const [cacheError, setCacheError] = useState<string>()
  const [clearingCache, setClearingCache] = useState(false)
  const [cacheFeedback, setCacheFeedback] = useState<Feedback>()

  const live = useRef(true)
  const tRef = useRef(t)
  tRef.current = t
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
    }
  }, [])

  const loadAll = useCallback(
    async (force = false) => {
      const needComponents = force || !initialComponents
      const needCache = force || !initialCache

      if (needComponents) {
        setLoadingComponents(true)
        setComponentsError(undefined)
      }
      if (needCache) {
        setLoadingCache(true)
        setCacheError(undefined)
      }

      const [componentsResult, cacheResult] = await Promise.allSettled([
        needComponents ? listPreviewComponents(session) : Promise.resolve(initialComponents!),
        needCache ? readPreviewCacheStatus(session) : Promise.resolve(initialCache!),
      ])

      if (!live.current) return
      const words = tRef.current

      if (componentsResult.status === 'fulfilled') {
        setComponents(componentsResult.value)
      } else {
        if (errorCode(componentsResult.reason) === 'STALE_SESSION') {
          onExpired?.()
        } else {
          setComponentsError(
            resolveErrorText(componentsResult.reason, words.componentsFailed, words),
          )
        }
      }
      setLoadingComponents(false)

      if (cacheResult.status === 'fulfilled') {
        setCache(cacheResult.value)
      } else {
        if (errorCode(cacheResult.reason) === 'STALE_SESSION') {
          onExpired?.()
        } else {
          setCacheError(resolveErrorText(cacheResult.reason, words.cacheFailed, words))
        }
      }
      setLoadingCache(false)
    },
    [session, initialComponents, initialCache, onExpired],
  )

  useEffect(() => {
    if (initialComponents) {
      setComponents(initialComponents)
      setLoadingComponents(false)
    }
    if (initialCache) {
      setCache(initialCache)
      setLoadingCache(false)
    }
    if (!initialComponents || !initialCache) {
      void loadAll(false)
    }
  }, [initialComponents, initialCache, loadAll])

  async function handleClearCache() {
    if (readOnly || clearingCache) return
    setClearingCache(true)
    setCacheFeedback(undefined)
    try {
      const next = await clearPreviewCache(session)
      if (!live.current) return
      setCache(next)
      setCacheFeedback({ kind: 'status', tone: 'success', text: t.cacheCleared })
      onCacheCleared?.(next)
    } catch (error) {
      if (!live.current) return
      if (errorCode(error) === 'STALE_SESSION') {
        onExpired?.()
        return
      }
      setCacheFeedback({ kind: 'alert', text: resolveErrorText(error, t.cacheClearFailed, t) })
    } finally {
      if (live.current) setClearingCache(false)
    }
  }

  const usageRatio =
    cache && cache.budgetBytes > 0
      ? Math.min(100, Math.round((cache.usedBytes / cache.budgetBytes) * 100))
      : 0
  const meterTone = usageRatio >= 95 ? 'danger' : usageRatio >= 80 ? 'warning' : undefined

  return (
    <section className="preview-settings" aria-labelledby={headingId}>
      <header className="preview-head">
        <h2 id={headingId}>{t.settingsTitle}</h2>
        <button
          type="button"
          disabled={loadingComponents || loadingCache || clearingCache}
          onClick={() => void loadAll(true)}
        >
          <RefreshCw aria-hidden="true" />
          <span>{t.refresh}</span>
        </button>
      </header>

      <div className="preview-section" aria-label={t.componentsTitle}>
        <div className="preview-section-head">
          <h3>{t.componentsTitle}</h3>
          {components && (
            <div className="preview-chip-list">
              <span className="preview-badge">
                {t.hostPlatform}: {components.platform}
              </span>
              <span className="preview-badge">
                {t.protocolVersion}: v{components.protocolVersion}
              </span>
            </div>
          )}
        </div>
        <p className="preview-hint">{t.componentsIsolationHint}</p>

        {loadingComponents && !components && (
          <p className="preview-status" role="status">
            {t.componentsLoading}
          </p>
        )}
        {componentsError && (
          <p className="preview-alert" role="alert">
            {componentsError}
          </p>
        )}

        {components && components.components.length === 0 && (
          <p className="preview-muted">{t.componentsEmpty}</p>
        )}

        {components && components.components.length > 0 && (
          <ul className="preview-component-list">
            {components.components.map(component => (
              <li key={component.id} className="preview-component-card">
                <div className="preview-component-head">
                  <div className="preview-component-title">
                    <strong>{component.name}</strong>
                    <span className="preview-component-id">{component.id}</span>
                  </div>
                  <span
                    className="preview-badge"
                    data-tone={component.verified ? 'success' : 'danger'}
                  >
                    {component.verified ? (
                      <ShieldCheck aria-hidden="true" />
                    ) : (
                      <ShieldAlert aria-hidden="true" />
                    )}
                    <span>{component.verified ? t.verifiedBadge : t.unverifiedBadge}</span>
                  </span>
                </div>

                <dl className="preview-meta-list">
                  <div className="preview-meta-item">
                    <dt>{t.componentVersion}</dt>
                    <dd>{component.componentVersion}</dd>
                  </div>
                  <div className="preview-meta-item">
                    <dt>{t.hostPlatform}</dt>
                    <dd>{component.platform}</dd>
                  </div>
                  <div className="preview-meta-item">
                    <dt>{t.protocolVersion}</dt>
                    <dd>v{component.protocolVersion}</dd>
                  </div>
                  <div className="preview-meta-item">
                    <dt>{t.licenseLabel}</dt>
                    <dd>{component.license}</dd>
                  </div>
                </dl>

                <div className="preview-chip-list">
                  <span className="preview-muted">{t.formatsLabel}:</span>
                  {component.formats.map(ext => (
                    <span key={ext} className="preview-chip">
                      {ext.toUpperCase()}
                    </span>
                  ))}
                </div>

                <div className="preview-chip-list">
                  <span className="preview-muted">{t.actionsLabel}:</span>
                  {component.actions.map(action => {
                    const label = t.actionNames[action]
                    return (
                      <span key={action} className="preview-chip">
                        {label ? `${label} (${action})` : action}
                      </span>
                    )
                  })}
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="preview-section" aria-label={t.cacheTitle}>
        <div className="preview-section-head">
          <h3>{t.cacheTitle}</h3>
        </div>

        {loadingCache && !cache && (
          <p className="preview-status" role="status">
            {t.cacheLoading}
          </p>
        )}
        {cacheError && (
          <p className="preview-alert" role="alert">
            {cacheError}
          </p>
        )}

        {cache && (
          <>
            <dl className="preview-meta-list">
              <div className="preview-meta-item">
                <dt>{t.cacheUsageLabel}</dt>
                <dd className="preview-nums">
                  {formatPreviewBytes(cache.usedBytes, language)} /{' '}
                  {formatPreviewBytes(cache.budgetBytes, language)}
                </dd>
              </div>
              <div className="preview-meta-item">
                <dt>{t.cacheEntriesLabel}</dt>
                <dd className="preview-nums">{numberFormat.format(cache.entryCount)}</dd>
              </div>
              <div className="preview-meta-item">
                <dt>{t.cacheActiveTasksLabel}</dt>
                <dd className="preview-nums">{numberFormat.format(cache.activeTasks)}</dd>
              </div>
              <div className="preview-meta-item">
                <dt>{t.cacheMaxPrefetchLabel}</dt>
                <dd className="preview-nums">{numberFormat.format(cache.maxPrefetch)}</dd>
              </div>
            </dl>

            <div
              className="preview-meter"
              role="progressbar"
              aria-label={t.cacheUsageLabel}
              aria-valuemin={0}
              aria-valuemax={cache.budgetBytes}
              aria-valuenow={cache.usedBytes}
            >
              <div
                className="preview-meter-fill"
                data-tone={meterTone}
                style={{ width: `${usageRatio}%` }}
              />
            </div>

            <p className="preview-hint">
              {t.cacheBudgetNote(formatPreviewBytes(cache.budgetBytes, language))}
            </p>
            <p className="preview-hint">{t.cacheClearHint}</p>

            {readOnly && (
              <p className="preview-status" role="status">
                {t.readonlyNotice}
              </p>
            )}

            <div className="preview-actions">
              <button
                type="button"
                className="preview-danger"
                disabled={readOnly || clearingCache}
                onClick={() => void handleClearCache()}
              >
                <Trash2 aria-hidden="true" />
                <span>{clearingCache ? t.clearingCache : t.clearCache}</span>
              </button>
            </div>
          </>
        )}

        {cacheFeedback && (
          <p
            className={cacheFeedback.kind === 'alert' ? 'preview-alert' : 'preview-status'}
            data-tone={cacheFeedback.tone}
            role={cacheFeedback.kind === 'alert' ? 'alert' : 'status'}
          >
            {cacheFeedback.text}
          </p>
        )}
      </div>
    </section>
  )
}

export type UpgradePanelProps = {
  session: string
  cursor: string
  language: PreviewLanguage
  initialPlan?: UpgradePlan
  readOnly?: boolean
  onUpgraded?: (result: UpgradeApplyResult) => void | Promise<void>
  onExpired?: () => void
}

export function UpgradePanel({
  session,
  cursor,
  language,
  initialPlan,
  readOnly = false,
  onUpgraded,
  onExpired,
}: UpgradePanelProps) {
  const t = previewCopy[language]
  const headingId = useId()

  const [plan, setPlan] = useState<UpgradePlan | undefined>(initialPlan)
  const [loading, setLoading] = useState(!initialPlan)
  const [applying, setApplying] = useState(false)
  const [feedback, setFeedback] = useState<Feedback>()

  const live = useRef(true)
  const tRef = useRef(t)
  tRef.current = t
  useEffect(() => {
    live.current = true
    return () => {
      live.current = false
    }
  }, [])

  const loadPlan = useCallback(async () => {
    setLoading(true)
    setFeedback(undefined)
    try {
      const next = await readUpgradePlan(session, cursor)
      if (!live.current) return
      setPlan(next)
    } catch (error) {
      if (!live.current) return
      if (errorCode(error) === 'STALE_SESSION') {
        onExpired?.()
        return
      }
      const words = tRef.current
      setFeedback({ kind: 'alert', text: resolveErrorText(error, words.upgradeFailed, words) })
    } finally {
      if (live.current) setLoading(false)
    }
  }, [session, cursor, onExpired])

  useEffect(() => {
    if (initialPlan) {
      setPlan(initialPlan)
      setLoading(false)
      return
    }
    void loadPlan()
  }, [initialPlan, loadPlan])

  const blockedByNewer = !!plan && (plan.newerUnsupported || plan.currentVersion > plan.targetVersion)
  const insufficientSpace = !!plan && plan.availableBytes < plan.requiredBytes
  const canConfirm =
    !!plan &&
    !loading &&
    !applying &&
    !readOnly &&
    plan.needsUpgrade &&
    plan.canUpgrade &&
    !blockedByNewer &&
    !insufficientSpace

  async function handleConfirmUpgrade() {
    if (!plan || !canConfirm) return
    const previousVersion = plan.currentVersion
    setApplying(true)
    setFeedback(undefined)
    try {
      const result = await applyProjectUpgrade(session, cursor, plan.currentVersion)
      if (!live.current) return
      setPlan(result)
      const fromVersion = result.fromVersion ?? previousVersion
      const toVersion = result.currentVersion
      setFeedback({
        kind: 'status',
        tone: 'success',
        text: result.autoBackupEnabled
          ? t.upgradeSucceededOn(fromVersion, toVersion)
          : t.upgradeSucceededOff(fromVersion, toVersion),
      })
      await onUpgraded?.(result)
    } catch (error) {
      if (!live.current) return
      if (errorCode(error) === 'STALE_SESSION') {
        onExpired?.()
        return
      }
      setFeedback({ kind: 'alert', text: resolveErrorText(error, t.upgradeApplyFailed, t) })
    } finally {
      if (live.current) setApplying(false)
    }
  }

  const statusTone = blockedByNewer
    ? 'danger'
    : plan?.needsUpgrade
      ? 'warning'
      : 'success'
  const statusLabel = blockedByNewer
    ? t.statusNewerUnsupported
    : plan?.needsUpgrade
      ? t.statusNeedsUpgrade
      : t.statusUpToDate

  return (
    <section className="upgrade-panel" aria-labelledby={headingId}>
      <header className="preview-head">
        <h2 id={headingId}>{t.upgradeTitle}</h2>
        <button type="button" disabled={loading || applying} onClick={() => void loadPlan()}>
          <RefreshCw aria-hidden="true" />
          <span>{t.refresh}</span>
        </button>
      </header>

      {loading && !plan && (
        <p className="preview-status" role="status">
          {t.upgradeLoading}
        </p>
      )}

      {plan && (
        <>
          <dl className="preview-meta-list">
            <div className="preview-meta-item">
              <dt>{t.currentVersionLabel}</dt>
              <dd className="preview-nums">v{plan.currentVersion}</dd>
            </div>
            <div className="preview-meta-item">
              <dt>{t.targetVersionLabel}</dt>
              <dd className="preview-nums">v{plan.targetVersion}</dd>
            </div>
            <div className="preview-meta-item">
              <dt>{t.upgradeStatusLabel}</dt>
              <dd>
                <span className="preview-badge" data-tone={statusTone}>
                  {statusLabel}
                </span>
              </dd>
            </div>
            <div className="preview-meta-item">
              <dt>{t.autoBackupLabel}</dt>
              <dd>
                <span className="preview-badge">
                  {plan.autoBackupEnabled ? t.autoBackupOn : t.autoBackupOff}
                </span>
              </dd>
            </div>
          </dl>

          {blockedByNewer && (
            <p className="preview-alert" role="alert">
              <ShieldAlert aria-hidden="true" /> {t.newerUnsupportedAlert}
            </p>
          )}

          <div className="preview-section">
            <div className="preview-section-head">
              <h3>{t.stepsTitle}</h3>
            </div>
            {plan.steps.length === 0 ? (
              <p className="preview-muted">{t.stepsEmpty}</p>
            ) : (
              <ol className="upgrade-steps">
                {plan.steps.map((step, index) => (
                  <li key={`${index}-${step}`}>{step}</li>
                ))}
              </ol>
            )}
          </div>

          <div className="preview-section">
            <div className="preview-section-head">
              <h3>
                <HardDrive aria-hidden="true" /> {t.spaceTitle}
              </h3>
            </div>
            <dl className="preview-meta-list">
              <div className="preview-meta-item">
                <dt>{t.requiredSpaceLabel}</dt>
                <dd className="preview-nums">{formatPreviewBytes(plan.requiredBytes, language)}</dd>
              </div>
              <div className="preview-meta-item">
                <dt>{t.availableSpaceLabel}</dt>
                <dd className="preview-nums">
                  {formatPreviewBytes(plan.availableBytes, language)}
                </dd>
              </div>
            </dl>
            <p className="preview-hint">{t.rollbackHint}</p>
            {insufficientSpace && (
              <p className="preview-alert" role="alert">
                {t.insufficientSpaceAlert}
              </p>
            )}
          </div>

          {readOnly && (
            <p className="preview-status" role="status">
              {t.readonlyNotice}
            </p>
          )}

          <div className="preview-actions">
            <button
              type="button"
              className="preview-primary"
              disabled={!canConfirm}
              onClick={() => void handleConfirmUpgrade()}
            >
              <ArrowUpCircle aria-hidden="true" />
              <span>{applying ? t.upgrading : t.confirmUpgrade}</span>
            </button>
          </div>
        </>
      )}

      {feedback && (
        <p
          className={feedback.kind === 'alert' ? 'preview-alert' : 'preview-status'}
          data-tone={feedback.tone}
          role={feedback.kind === 'alert' ? 'alert' : 'status'}
        >
          {feedback.text}
        </p>
      )}
    </section>
  )
}
