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
  Bookmark,
  Compass,
  FileDiff,
  FileOutput,
  FileText,
  Image as ImageIcon,
  Layers,
  MessageSquarePlus,
  Pause,
  Play,
  RefreshCw,
  ScanText,
  ShieldCheck,
} from 'lucide-react'
import { errorCode } from './bridge/errors'
import {
  compareFilesPro,
  convertOfflineCopy,
  DEFAULT_ALBUM_SHOW_GPS,
  DEFAULT_OCR_INDEX_STATUS,
  inspectCadDocument,
  isValidOutputName,
  listAnnotations,
  readAlbumSummary,
  readDocumentPreview,
  readOcrIndexStatus,
  saveAnnotation,
  updateOcrIndexSettings,
  type AlbumSummary,
  type AnnotationAnchor,
  type AnnotationKind,
  type CadInspect,
  type CadSpace,
  type ConversionResult,
  type DiffKind,
  type DiffReport,
  type DocumentFormat,
  type DocumentPreview,
  type DocumentViewMode,
  type OcrIndexStatus,
  type ProAnnotation,
} from './bridge/proPreview'
import {
  formatBytes,
  formatNumber,
  getAnnotationKindLabel,
  getDiffKindLabel,
  proPreviewCopy,
  type ProPreviewLanguage,
  type ProPreviewWords,
} from './ProPreviewCopy'
import './styles/pro-preview.css'

export type ProPreviewTab = 'reader' | 'annotations' | 'ocr' | 'compare'

export type ProPreviewStudioProps = {
  session: string
  cursor: string
  language?: ProPreviewLanguage
  initialTab?: ProPreviewTab
  readOnly?: boolean
  recordId?: string
  sourceFileName?: string
  cadRecordId?: string
  compareLeftRecordId?: string
  compareRightRecordId?: string
  initialDocumentPreview?: DocumentPreview
  initialCadInspect?: CadInspect
  initialAlbumSummary?: AlbumSummary
  initialAnnotations?: ProAnnotation[]
  initialOcrStatus?: OcrIndexStatus
  initialDiffReport?: DiffReport
  initialConversionResult?: ConversionResult
  onLanguageChange?: (language: ProPreviewLanguage) => void
  onJumpToAnchor?: (annotation: ProAnnotation) => void | Promise<void>
  onExpired?: () => void
}

const TABS: readonly ProPreviewTab[] = ['reader', 'annotations', 'ocr', 'compare'] as const
const VIEW_MODES: readonly DocumentViewMode[] = ['single', 'double', 'continuous'] as const
const CAD_SPACES: readonly CadSpace[] = ['model', 'layout'] as const
const DOC_FORMATS: readonly DocumentFormat[] = ['pdf', 'ofd', 'word', 'markdown', 'code'] as const
const ANNOTATION_KINDS: readonly AnnotationKind[] = ['highlight', 'note', 'excerpt', 'callout', 'stamp'] as const
const ANCHOR_TYPES = [
  'pdfPageRect',
  'ofdPageRect',
  'sheetCell',
  'cadPoint',
  'codeLine',
  'mediaRange',
] as const
type AnchorTypeOption = (typeof ANCHOR_TYPES)[number]

const DIFF_KINDS: readonly DiffKind[] = ['text', 'table', 'visual', 'metadata'] as const
const SOURCE_FORMATS = ['markdown', 'pdf', 'ofd', 'dxf', 'dwg', 'docx', 'xlsx', 'png', 'jpg'] as const
const TARGET_FORMATS = ['html', 'pdf', 'png', 'jpg'] as const

type OcrSwitchKey =
  | 'ocrEnabled'
  | 'officeFullTextEnabled'
  | 'archiveIndexEnabled'
  | 'snapshotIndexEnabled'

const OCR_SWITCH_KEYS: readonly OcrSwitchKey[] = [
  'ocrEnabled',
  'officeFullTextEnabled',
  'archiveIndexEnabled',
  'snapshotIndexEnabled',
] as const

function resolveErrorMessage(error: unknown, fallback: string, t: ProPreviewWords): string {
  const code = errorCode(error)
  if (typeof code === 'string' && code in t.errors) {
    return t.errors[code] ?? fallback
  }
  return fallback
}

function tabIcon(tab: ProPreviewTab) {
  switch (tab) {
    case 'reader':
      return <FileText aria-hidden="true" />
    case 'annotations':
      return <MessageSquarePlus aria-hidden="true" />
    case 'ocr':
      return <ScanText aria-hidden="true" />
    case 'compare':
      return <FileDiff aria-hidden="true" />
  }
}

function formatAnchor(anchor: AnnotationAnchor, t: ProPreviewWords): string {
  switch (anchor.type) {
    case 'pdfPageRect':
      return `${t.annotations.anchorTypes.pdfPageRect} · P${anchor.page} (${anchor.x}, ${anchor.y}, ${anchor.width}×${anchor.height})`
    case 'ofdPageRect':
      return `${t.annotations.anchorTypes.ofdPageRect} · P${anchor.page} (${anchor.x}, ${anchor.y}, ${anchor.width}×${anchor.height})`
    case 'sheetCell':
      return `${t.annotations.anchorTypes.sheetCell} · ${anchor.sheet}!${anchor.cell}`
    case 'slideRegion':
      return `${t.annotations.anchorTypes.slideRegion} · #${anchor.slide} (${anchor.x}, ${anchor.y})`
    case 'cadPoint':
      return `${t.annotations.anchorTypes.cadPoint} · ${anchor.space}/${anchor.layer} (${anchor.x}, ${anchor.y})`
    case 'imageRect':
      return `${t.annotations.anchorTypes.imageRect} · (${anchor.x}, ${anchor.y}, ${anchor.width}×${anchor.height})`
    case 'mediaRange':
      return `${t.annotations.anchorTypes.mediaRange} · ${anchor.startMs}ms–${anchor.endMs}ms`
    case 'codeLine':
      return `${t.annotations.anchorTypes.codeLine} · L${anchor.line}${anchor.endLine ? `–L${anchor.endLine}` : ''}`
    case 'heading':
      return `${t.annotations.anchorTypes.heading} · ${anchor.heading}`
  }
}

function buildAnchor(
  anchorType: AnchorTypeOption,
  numericValue: number,
  labelValue: string,
): AnnotationAnchor {
  const safeNum = Number.isFinite(numericValue) && numericValue > 0 ? Math.floor(numericValue) : 1
  const label = labelValue.trim() || 'Default'
  switch (anchorType) {
    case 'pdfPageRect':
      return { type: 'pdfPageRect', page: safeNum, x: 10, y: 20, width: 100, height: 30 }
    case 'ofdPageRect':
      return { type: 'ofdPageRect', page: safeNum, x: 10, y: 20, width: 100, height: 30 }
    case 'sheetCell':
      return { type: 'sheetCell', sheet: label, cell: `A${safeNum}` }
    case 'cadPoint':
      return { type: 'cadPoint', space: 'model', layer: label, x: safeNum, y: 0 }
    case 'codeLine':
      return { type: 'codeLine', line: safeNum }
    case 'mediaRange':
      return { type: 'mediaRange', startMs: safeNum * 1000, endMs: (safeNum + 5) * 1000 }
  }
}

export function ProPreviewStudio({
  session,
  cursor,
  language,
  initialTab = 'reader',
  readOnly = false,
  recordId = 'doc-001',
  sourceFileName,
  cadRecordId = 'cad-001',
  compareLeftRecordId = 'doc-001',
  compareRightRecordId = 'doc-002',
  initialDocumentPreview,
  initialCadInspect,
  initialAlbumSummary,
  initialAnnotations,
  initialOcrStatus,
  initialDiffReport,
  initialConversionResult,
  onLanguageChange,
  onJumpToAnchor,
  onExpired,
}: ProPreviewStudioProps) {
  const [internalLanguage, setInternalLanguage] = useState<ProPreviewLanguage>(language ?? 'zh')
  const activeLanguage: ProPreviewLanguage =
    onLanguageChange && language ? language : internalLanguage

  useEffect(() => {
    if (language) setInternalLanguage(language)
  }, [language])

  const t = proPreviewCopy[activeLanguage]
  const numberFormat = useMemo(() => new Intl.NumberFormat(activeLanguage), [activeLanguage])
  const idPrefix = useId()
  const tabRefs = useRef<Partial<Record<ProPreviewTab, HTMLButtonElement | null>>>({})

  const [activeTab, setActiveTab] = useState<ProPreviewTab>(initialTab)

  // --- Reader: Document (D04/D05/D06/D13), CAD (D09/D10), Album (D11) ---
  const [docPreview, setDocPreview] = useState<DocumentPreview | null>(
    initialDocumentPreview ?? null,
  )
  const [docFormat, setDocFormat] = useState<DocumentFormat>(
    initialDocumentPreview?.format ?? 'pdf',
  )
  const [activePage, setActivePage] = useState<number>(
    initialDocumentPreview?.pages[0]?.page ?? 1,
  )
  const [docLoading, setDocLoading] = useState(false)
  const [docError, setDocError] = useState<string | null>(null)

  const [cadInspect, setCadInspect] = useState<CadInspect | null>(initialCadInspect ?? null)
  const [cadLoading, setCadLoading] = useState(false)
  const [cadError, setCadError] = useState<string | null>(null)

  const [albumSummary, setAlbumSummary] = useState<AlbumSummary | null>(
    initialAlbumSummary ?? null,
  )
  const [albumLoading, setAlbumLoading] = useState(false)
  const [albumError, setAlbumError] = useState<string | null>(null)

  // --- Annotations & Cross-format Jump-back (D15/D16) ---
  const [annotations, setAnnotations] = useState<ProAnnotation[]>(initialAnnotations ?? [])
  const [annotationsLoaded, setAnnotationsLoaded] = useState(Boolean(initialAnnotations))
  const [annotationsLoading, setAnnotationsLoading] = useState(false)
  const [annotationsError, setAnnotationsError] = useState<string | null>(null)
  const [jumpFeedback, setJumpFeedback] = useState<string | null>(null)
  const [newAnnotationKind, setNewAnnotationKind] = useState<AnnotationKind>('highlight')
  const [newAnchorType, setNewAnchorType] = useState<AnchorTypeOption>('pdfPageRect')
  const [newAnchorNumber, setNewAnchorNumber] = useState<string>('1')
  const [newAnchorLabel, setNewAnchorLabel] = useState<string>('墙体')
  const [newAnnotationText, setNewAnnotationText] = useState<string>('')
  const [newAnnotationExcerpt, setNewAnnotationExcerpt] = useState<string>('')
  const [annotationSaving, setAnnotationSaving] = useState(false)
  const [annotationFormError, setAnnotationFormError] = useState<string | null>(null)
  const [annotationSavedFeedback, setAnnotationSavedFeedback] = useState<string | null>(null)

  // --- Offline OCR & Authorized Indexing (D17/D18) ---
  const [ocrStatus, setOcrStatus] = useState<OcrIndexStatus>(
    initialOcrStatus ?? DEFAULT_OCR_INDEX_STATUS,
  )
  const [ocrLoaded, setOcrLoaded] = useState(Boolean(initialOcrStatus))
  const [ocrLoading, setOcrLoading] = useState(false)
  const [ocrSaving, setOcrSaving] = useState(false)
  const [ocrError, setOcrError] = useState<string | null>(null)
  const [ocrFeedback, setOcrFeedback] = useState<string | null>(null)

  // --- Diff & Offline Conversion (D19-D23) ---
  const [leftId, setLeftId] = useState<string>(compareLeftRecordId)
  const [rightId, setRightId] = useState<string>(compareRightRecordId)
  const [diffKind, setDiffKind] = useState<DiffKind>(initialDiffReport?.kind ?? 'text')
  const [diffReport, setDiffReport] = useState<DiffReport | null>(initialDiffReport ?? null)
  const [diffLoading, setDiffLoading] = useState(false)
  const [diffError, setDiffError] = useState<string | null>(null)

  const [sourceFormat, setSourceFormat] = useState<string>(
    initialConversionResult?.sourceFormat ?? 'markdown',
  )
  const [targetFormat, setTargetFormat] = useState<string>(
    initialConversionResult?.targetFormat ?? 'html',
  )
  const [outputName, setOutputName] = useState<string>(
    initialConversionResult?.outputName ?? '',
  )
  const [includeAnnotations, setIncludeAnnotations] = useState<boolean>(false)
  const [conversionResult, setConversionResult] = useState<ConversionResult | null>(
    initialConversionResult ?? null,
  )
  const [converting, setConverting] = useState(false)
  const [convertError, setConvertError] = useState<string | null>(null)
  const [convertFeedback, setConvertFeedback] = useState<string | null>(null)

  const handleSessionError = useCallback(
    (error: unknown) => {
      if (errorCode(error) === 'SESSION_EXPIRED') {
        onExpired?.()
      }
    },
    [onExpired],
  )

  const loadDocument = useCallback(
    async (viewMode?: DocumentViewMode, nextFormat?: DocumentFormat) => {
      setDocLoading(true)
      setDocError(null)
      try {
        const formatToUse = nextFormat ?? docFormat
        const reply = await readDocumentPreview(session, cursor, recordId, {
          viewMode,
          format: formatToUse,
        })
        setDocPreview(reply)
        setDocFormat(reply.format)
        if (reply.pages[0]) {
          setActivePage(reply.pages[0].page)
        }
      } catch (error) {
        handleSessionError(error)
        setDocError(resolveErrorMessage(error, t.loadFailed, t))
      } finally {
        setDocLoading(false)
      }
    },
    [cursor, docFormat, handleSessionError, recordId, session, t],
  )

  const loadCad = useCallback(
    async (space?: CadSpace, hiddenLayers?: string[]) => {
      setCadLoading(true)
      setCadError(null)
      try {
        const reply = await inspectCadDocument(session, cursor, cadRecordId, {
          space,
          hiddenLayers,
        })
        setCadInspect(reply)
      } catch (error) {
        handleSessionError(error)
        setCadError(resolveErrorMessage(error, t.loadFailed, t))
      } finally {
        setCadLoading(false)
      }
    },
    [cadRecordId, cursor, handleSessionError, session, t],
  )

  const loadAlbum = useCallback(
    async (showGps: boolean = DEFAULT_ALBUM_SHOW_GPS) => {
      setAlbumLoading(true)
      setAlbumError(null)
      try {
        const reply = await readAlbumSummary(session, cursor, { showGps })
        setAlbumSummary(reply)
      } catch (error) {
        handleSessionError(error)
        setAlbumError(resolveErrorMessage(error, t.loadFailed, t))
      } finally {
        setAlbumLoading(false)
      }
    },
    [cursor, handleSessionError, session, t],
  )

  const loadAnnotations = useCallback(async () => {
    setAnnotationsLoading(true)
    setAnnotationsError(null)
    try {
      const reply = await listAnnotations(session, cursor, recordId)
      setAnnotations(reply.items)
      setAnnotationsLoaded(true)
    } catch (error) {
      handleSessionError(error)
      setAnnotationsError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      setAnnotationsLoading(false)
    }
  }, [cursor, handleSessionError, recordId, session, t])

  const loadOcrStatus = useCallback(async () => {
    setOcrLoading(true)
    setOcrError(null)
    try {
      const reply = await readOcrIndexStatus(session, cursor)
      setOcrStatus(reply)
      setOcrLoaded(true)
    } catch (error) {
      handleSessionError(error)
      setOcrError(resolveErrorMessage(error, t.loadFailed, t))
    } finally {
      setOcrLoading(false)
    }
  }, [cursor, handleSessionError, session, t])

  // Lazy load per active tab when initial data was not provided
  useEffect(() => {
    if (activeTab === 'reader') {
      if (!docPreview && !docLoading && !docError) {
        void loadDocument()
      }
      if (!cadInspect && !cadLoading && !cadError) {
        void loadCad()
      }
      if (!albumSummary && !albumLoading && !albumError) {
        void loadAlbum(DEFAULT_ALBUM_SHOW_GPS)
      }
    } else if (activeTab === 'annotations') {
      if (!annotationsLoaded && !annotationsLoading && !annotationsError) {
        void loadAnnotations()
      }
    } else if (activeTab === 'ocr') {
      if (!ocrLoaded && !ocrLoading && !ocrError) {
        void loadOcrStatus()
      }
    }
  }, [
    activeTab,
    albumError,
    albumLoading,
    albumSummary,
    annotationsError,
    annotationsLoaded,
    annotationsLoading,
    cadError,
    cadInspect,
    cadLoading,
    docError,
    docLoading,
    docPreview,
    loadAlbum,
    loadAnnotations,
    loadCad,
    loadDocument,
    loadOcrStatus,
    ocrError,
    ocrLoaded,
    ocrLoading,
  ])

  const handleToggleLanguage = () => {
    const next: ProPreviewLanguage = activeLanguage === 'zh' ? 'en' : 'zh'
    setInternalLanguage(next)
    onLanguageChange?.(next)
  }

  const handleTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>, current: ProPreviewTab) => {
    const index = TABS.indexOf(current)
    let nextIndex = -1
    if (event.key === 'ArrowRight') nextIndex = (index + 1) % TABS.length
    else if (event.key === 'ArrowLeft') nextIndex = (index - 1 + TABS.length) % TABS.length
    else if (event.key === 'Home') nextIndex = 0
    else if (event.key === 'End') nextIndex = TABS.length - 1
    if (nextIndex >= 0) {
      event.preventDefault()
      const nextTab = TABS[nextIndex]
      if (nextTab) {
        setActiveTab(nextTab)
        tabRefs.current[nextTab]?.focus()
      }
    }
  }

  const handleViewModeChange = async (mode: DocumentViewMode) => {
    await loadDocument(mode, docPreview?.format ?? docFormat)
  }

  const handleFormatChange = async (format: DocumentFormat) => {
    setDocFormat(format)
    await loadDocument(docPreview?.viewMode ?? 'single', format)
  }

  const handleCadSpaceChange = async (space: CadSpace) => {
    const hidden = (cadInspect?.layers ?? []).filter(l => !l.visible).map(l => l.name)
    await loadCad(space, hidden)
  }

  const handleToggleCadLayer = async (layerName: string) => {
    if (!cadInspect) return
    const nextLayers = cadInspect.layers.map(layer =>
      layer.name === layerName ? { ...layer, visible: !layer.visible } : layer,
    )
    const hidden = nextLayers.filter(layer => !layer.visible).map(layer => layer.name)
    // Optimistically reflect toggle while requesting host recalculation
    setCadInspect({ ...cadInspect, layers: nextLayers })
    await loadCad(cadInspect.space, hidden)
  }

  const handleToggleAlbumGps = async (nextShowGps: boolean) => {
    await loadAlbum(nextShowGps)
  }

  const handleJumpToAnnotation = async (annotation: ProAnnotation) => {
    const anchorSummary = formatAnchor(annotation.anchor, t)
    setJumpFeedback(
      annotation.needsReview
        ? t.annotations.jumpNeedsReviewFeedback(anchorSummary)
        : t.annotations.jumpFeedback(anchorSummary),
    )
    if (onJumpToAnchor) {
      await onJumpToAnchor(annotation)
    }
  }

  const handleSaveAnnotation = async (event: FormEvent) => {
    event.preventDefault()
    if (readOnly) return
    setAnnotationFormError(null)
    setAnnotationSavedFeedback(null)

    const trimmedText = newAnnotationText.trim()
    if (!trimmedText) {
      setAnnotationFormError(t.annotations.textRequiredError)
      return
    }

    const parsedNum = Number(newAnchorNumber)
    const anchor = buildAnchor(newAnchorType, parsedNum, newAnchorLabel)

    setAnnotationSaving(true)
    try {
      const saved = await saveAnnotation(session, cursor, {
        recordId,
        kind: newAnnotationKind,
        text: trimmedText,
        anchor,
        excerpt: newAnnotationExcerpt.trim() || undefined,
      })
      setAnnotations(prev => [...prev, saved])
      setNewAnnotationText('')
      setNewAnnotationExcerpt('')
      setAnnotationSavedFeedback(t.annotations.savedFeedback)
    } catch (error) {
      handleSessionError(error)
      setAnnotationFormError(resolveErrorMessage(error, t.saveFailed, t))
    } finally {
      setAnnotationSaving(false)
    }
  }

  const commitOcrSettings = async (next: OcrIndexStatus) => {
    if (readOnly) return
    setOcrSaving(true)
    setOcrError(null)
    setOcrFeedback(null)
    try {
      const updated = await updateOcrIndexSettings(session, cursor, {
        ocrEnabled: next.ocrEnabled,
        officeFullTextEnabled: next.officeFullTextEnabled,
        archiveIndexEnabled: next.archiveIndexEnabled,
        snapshotIndexEnabled: next.snapshotIndexEnabled,
        paused: next.paused,
      })
      setOcrStatus(updated)
      setOcrFeedback(t.ocr.savedFeedback)
    } catch (error) {
      handleSessionError(error)
      setOcrError(resolveErrorMessage(error, t.saveFailed, t))
    } finally {
      setOcrSaving(false)
    }
  }

  const handleToggleOcrSwitch = async (key: OcrSwitchKey, checked: boolean) => {
    await commitOcrSettings({
      ...ocrStatus,
      [key]: checked,
    })
  }

  const handleToggleOcrPause = async () => {
    await commitOcrSettings({
      ...ocrStatus,
      paused: !ocrStatus.paused,
    })
  }

  const handleRunDiff = async (event: FormEvent) => {
    event.preventDefault()
    setDiffError(null)
    if (!leftId.trim() || !rightId.trim()) {
      setDiffError(t.compare.diffTargetError)
      return
    }
    setDiffLoading(true)
    try {
      const report = await compareFilesPro(session, cursor, leftId, rightId, diffKind)
      setDiffReport(report)
    } catch (error) {
      handleSessionError(error)
      setDiffError(resolveErrorMessage(error, t.actionFailed, t))
    } finally {
      setDiffLoading(false)
    }
  }

  const handleConvertOffline = async (event: FormEvent) => {
    event.preventDefault()
    if (readOnly) return
    setConvertError(null)
    setConvertFeedback(null)

    const trimmedOutput = outputName.trim()
    if (!trimmedOutput) {
      setConvertError(t.compare.outputEmptyError)
      return
    }
    if (!isValidOutputName(trimmedOutput)) {
      setConvertError(t.compare.outputInvalidError)
      return
    }
    if (sourceFileName && trimmedOutput.toLowerCase() === sourceFileName.trim().toLowerCase()) {
      setConvertError(t.compare.outputSameNameError)
      return
    }

    setConverting(true)
    try {
      const result = await convertOfflineCopy(session, cursor, {
        recordId,
        sourceFormat,
        targetFormat,
        outputName: trimmedOutput,
        includeAnnotations,
      })
      setConversionResult(result)
      setConvertFeedback(
        t.compare.convertSuccess(result.outputName, formatBytes(result.bytesWritten, activeLanguage)),
      )
    } catch (error) {
      handleSessionError(error)
      setConvertError(resolveErrorMessage(error, t.saveFailed, t))
    } finally {
      setConverting(false)
    }
  }

  const docWarnings = useMemo(() => {
    if (!docPreview) return []
    const list: string[] = []
    const needsSealWarning = docPreview.format === 'ofd' || !docPreview.sealVerified
    if (needsSealWarning) {
      list.push(t.reader.sealWarningDefault)
    }
    for (const warning of docPreview.warnings) {
      const trimmed = warning.trim()
      if (trimmed && !list.includes(trimmed)) {
        list.push(trimmed)
      }
    }
    return list
  }, [docPreview, t.reader.sealWarningDefault])

  const visibleCadEntities = useMemo(() => {
    if (!cadInspect) return 0
    return cadInspect.layers
      .filter(layer => layer.visible)
      .reduce((acc, layer) => acc + layer.entityCount, 0)
  }, [cadInspect])

  const anyOcrEnabled =
    ocrStatus.ocrEnabled ||
    ocrStatus.officeFullTextEnabled ||
    ocrStatus.archiveIndexEnabled ||
    ocrStatus.snapshotIndexEnabled

  const ocrStateLabel = !anyOcrEnabled
    ? t.ocr.statusDisabled
    : ocrStatus.paused
      ? t.ocr.statusPaused
      : t.ocr.statusRunning

  const ocrStateTone = !anyOcrEnabled ? undefined : ocrStatus.paused ? 'warning' : 'success'

  return (
    <section className="pro-studio" aria-label={t.title} data-testid="pro-preview-studio">
      <header className="pro-header">
        <h1>{t.title}</h1>
        <small>{activeLanguage === 'zh' ? '内置样件 · 查看原件请从项目画布打开' : 'Samples · Open files from the project canvas'}</small>
        <div className="pro-header-actions">
          <button
            type="button"
            className="pro-btn"
            onClick={handleToggleLanguage}
            data-testid="pro-language-toggle"
          >
            {t.languageToggle}
          </button>
        </div>
      </header>

      {readOnly && (
        <div className="pro-banner" data-tone="warning" role="status">
          <AlertTriangle aria-hidden="true" />
          <span>{t.readonlyBanner}</span>
        </div>
      )}

      <div className="pro-tablist" role="tablist" aria-label={t.tablistLabel}>
        {TABS.map(tab => {
          const selected = activeTab === tab
          return (
            <button
              key={tab}
              ref={el => {
                tabRefs.current[tab] = el
              }}
              id={`${idPrefix}-tab-${tab}`}
              type="button"
              role="tab"
              className="pro-tab"
              aria-selected={selected}
              aria-controls={`${idPrefix}-panel-${tab}`}
              tabIndex={selected ? 0 : -1}
              onClick={() => setActiveTab(tab)}
              onKeyDown={event => handleTabKeyDown(event, tab)}
            >
              {tabIcon(tab)}
              <span>{t.tabs[tab]}</span>
            </button>
          )
        })}
      </div>

      {/* TAB 1: Document, CAD & Album Reader (D04-D13) */}
      {activeTab === 'reader' && (
        <div
          id={`${idPrefix}-panel-reader`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-reader`}
          className="pro-panel"
        >
          {/* PDF / OFD Document Reader */}
          <article className="pro-card" aria-label={t.reader.docTitle}>
            <div className="pro-section-head">
              <h2>
                <FileText aria-hidden="true" />
                <span>{t.reader.docTitle}</span>
              </h2>
              <div className="pro-toolbar">
                <label htmlFor={`${idPrefix}-doc-format`} className="pro-muted">
                  {t.reader.formatLabel}
                </label>
                <select
                  id={`${idPrefix}-doc-format`}
                  aria-label={t.reader.formatLabel}
                  value={docFormat}
                  onChange={event => void handleFormatChange(event.target.value as DocumentFormat)}
                  className="pro-btn"
                >
                  {DOC_FORMATS.map(fmt => (
                    <option key={fmt} value={fmt}>
                      {fmt.toUpperCase()}
                    </option>
                  ))}
                </select>
                <div
                  className="pro-segment-group"
                  role="group"
                  aria-label={t.reader.viewModeGroupLabel}
                >
                  {VIEW_MODES.map(mode => {
                    const active = (docPreview?.viewMode ?? 'single') === mode
                    return (
                      <button
                        key={mode}
                        type="button"
                        className="pro-segment"
                        aria-pressed={active}
                        onClick={() => void handleViewModeChange(mode)}
                      >
                        {t.reader.viewModes[mode]}
                      </button>
                    )
                  })}
                </div>
                <button
                  type="button"
                  className="pro-btn"
                  disabled={docLoading}
                  onClick={() => void loadDocument(docPreview?.viewMode, docFormat)}
                >
                  <RefreshCw aria-hidden="true" />
                  <span>{t.reader.refreshDocument}</span>
                </button>
              </div>
            </div>

            {docError && (
              <div className="pro-banner" data-tone="danger" role="alert">
                <AlertTriangle aria-hidden="true" />
                <span>{docError}</span>
              </div>
            )}

            {docPreview && (
              <>
                <div className="pro-summary-bar">
                  <span className="pro-badge" data-tone="accent">
                    {docPreview.format.toUpperCase()}
                  </span>
                  <span className="pro-badge">
                    {t.reader.pageCount(numberFormat.format(docPreview.pageCount))}
                  </span>
                  <span className="pro-badge">{t.reader.viewModes[docPreview.viewMode]}</span>
                  {docPreview.encrypted && (
                    <span className="pro-badge" data-tone="warning">
                      {t.reader.encryptedBadge}
                    </span>
                  )}
                </div>

                {docPreview.encrypted && (
                  <div className="pro-banner" data-tone="warning" role="status">
                    <AlertTriangle aria-hidden="true" />
                    <span>{t.reader.encryptedNotice}</span>
                  </div>
                )}

                {docWarnings.length > 0 && (
                  <div
                    className="pro-banner"
                    data-tone="warning"
                    role="note"
                    data-testid="doc-seal-warning"
                  >
                    <AlertTriangle aria-hidden="true" />
                    <div>
                      {docWarnings.map(warning => (
                        <div key={warning}>{warning}</div>
                      ))}
                    </div>
                  </div>
                )}

                <div className="pro-split-grid">
                  <div className="pro-subpanel">
                    <h3 className="pro-subpanel-title">
                      <Bookmark aria-hidden="true" /> {t.reader.bookmarksTitle}
                    </h3>
                    {docPreview.bookmarks.length === 0 ? (
                      <p className="pro-muted">{t.reader.bookmarksEmpty}</p>
                    ) : (
                      <ul className="pro-list">
                        {docPreview.bookmarks.map(bookmark => (
                          <li
                            key={`${bookmark.title}-${bookmark.page}`}
                            className="pro-list-item"
                            data-active={activePage === bookmark.page}
                          >
                            <button
                              type="button"
                              className="pro-btn"
                              onClick={() => setActivePage(bookmark.page)}
                            >
                              <span>{bookmark.title}</span>
                              <span className="pro-muted">
                                {t.reader.bookmarkPage(numberFormat.format(bookmark.page))}
                              </span>
                            </button>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>

                  <div className="pro-subpanel">
                    <h3 className="pro-subpanel-title">{t.reader.pagesTitle}</h3>
                    <div
                      className="pro-page-canvas"
                      data-mode={docPreview.viewMode}
                      data-testid="doc-page-canvas"
                    >
                      {docPreview.pages.map(page => (
                        <div
                          key={page.page}
                          className="pro-page-sheet"
                          data-active-page={activePage === page.page}
                        >
                          <div className="pro-page-meta">
                            <strong>{t.reader.pageLabel(numberFormat.format(page.page))}</strong>
                            <span>
                              {t.reader.pageDimensions(
                                numberFormat.format(page.width),
                                numberFormat.format(page.height),
                              )}
                            </span>
                          </div>
                          {page.text.trim() ? (
                            <p className="pro-page-text">{page.text}</p>
                          ) : (
                            <p className="pro-muted">{t.reader.scannedEmptyPage}</p>
                          )}
                        </div>
                      ))}
                    </div>
                  </div>
                </div>
              </>
            )}
          </article>

          {/* 2D CAD Inspection & Measurement (D09/D10) */}
          <article className="pro-card" aria-label={t.reader.cadTitle}>
            <div className="pro-section-head">
              <h2>
                <Layers aria-hidden="true" />
                <span>{t.reader.cadTitle}</span>
              </h2>
              <div className="pro-toolbar">
                <div
                  className="pro-segment-group"
                  role="group"
                  aria-label={t.reader.cadSpaceGroupLabel}
                >
                  {CAD_SPACES.map(space => {
                    const active = (cadInspect?.space ?? 'model') === space
                    return (
                      <button
                        key={space}
                        type="button"
                        className="pro-segment"
                        aria-pressed={active}
                        disabled={cadLoading}
                        onClick={() => void handleCadSpaceChange(space)}
                      >
                        {t.reader.cadSpaces[space]}
                      </button>
                    )
                  })}
                </div>
              </div>
            </div>

            {cadError && (
              <div className="pro-banner" data-tone="danger" role="alert">
                <AlertTriangle aria-hidden="true" />
                <span>{cadError}</span>
              </div>
            )}

            {cadInspect && (
              <>
                <div className="pro-summary-bar">
                  <span className="pro-badge" data-tone="accent">
                    {cadInspect.format.toUpperCase()}
                  </span>
                  <span className="pro-badge">{t.reader.cadSpaces[cadInspect.space]}</span>
                  <span className="pro-badge" data-testid="cad-entity-count">
                    {t.reader.cadEntityCount(
                      numberFormat.format(visibleCadEntities),
                      numberFormat.format(cadInspect.entityCount),
                    )}
                  </span>
                </div>

                <div className="pro-two-col">
                  <div className="pro-subpanel">
                    <h3 className="pro-subpanel-title">{t.reader.cadLayersTitle}</h3>
                    {cadInspect.layers.length === 0 ? (
                      <p className="pro-muted">{t.reader.cadLayersEmpty}</p>
                    ) : (
                      <ul className="pro-list">
                        {cadInspect.layers.map(layer => (
                          <li key={layer.name} className="pro-list-item">
                            <label className="pro-checkbox">
                              <input
                                type="checkbox"
                                checked={layer.visible}
                                onChange={() => void handleToggleCadLayer(layer.name)}
                              />
                              <span>{layer.name}</span>
                            </label>
                            <span className="pro-badge">
                              {t.reader.cadLayerEntities(numberFormat.format(layer.entityCount))}
                            </span>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>

                  <div className="pro-subpanel">
                    <h3 className="pro-subpanel-title">
                      <Compass aria-hidden="true" /> {t.reader.cadMeasureTitle}
                    </h3>
                    <div className="pro-two-col">
                      <div className="pro-metric-card">
                        <span className="pro-metric-label">{t.reader.cadDistanceLabel}</span>
                        <span className="pro-metric-value" data-testid="cad-distance-value">
                          {formatNumber(cadInspect.distance, activeLanguage, 2)}
                          {cadInspect.unit ? ` ${cadInspect.unit}` : ''}
                        </span>
                      </div>
                      <div className="pro-metric-card">
                        <span className="pro-metric-label">{t.reader.cadAreaLabel}</span>
                        <span className="pro-metric-value" data-testid="cad-area-value">
                          {formatNumber(cadInspect.area, activeLanguage, 2)}
                          {cadInspect.unit ? ` ${cadInspect.unit}²` : ''}
                        </span>
                      </div>
                    </div>
                    <p className="pro-muted">{t.reader.cadScaleNotice}</p>
                  </div>
                </div>
              </>
            )}
          </article>

          {/* Photo Album & GPS Privacy Toggle (D11) */}
          <article className="pro-card" aria-label={t.reader.albumTitle}>
            <div className="pro-section-head">
              <h2>
                <ImageIcon aria-hidden="true" />
                <span>{t.reader.albumTitle}</span>
              </h2>
              {albumSummary && (
                <span className="pro-badge">
                  {t.reader.albumTotal(numberFormat.format(albumSummary.totalImages))}
                </span>
              )}
            </div>

            {albumError && (
              <div className="pro-banner" data-tone="danger" role="alert">
                <AlertTriangle aria-hidden="true" />
                <span>{albumError}</span>
              </div>
            )}

            <div className="pro-toggle-row">
              <label className="pro-checkbox">
                <input
                  type="checkbox"
                  checked={albumSummary?.showGps ?? DEFAULT_ALBUM_SHOW_GPS}
                  disabled={albumLoading}
                  onChange={event => void handleToggleAlbumGps(event.target.checked)}
                />
                <span>{t.reader.albumShowGpsLabel}</span>
              </label>
            </div>

            <div
              className="pro-banner"
              data-tone={albumSummary?.showGps ? 'warning' : 'success'}
              role="status"
              data-testid="album-gps-notice"
            >
              <ShieldCheck aria-hidden="true" />
              <span>
                {albumSummary?.showGps
                  ? t.reader.albumGpsVisibleNotice
                  : t.reader.albumGpsHiddenNotice}
              </span>
            </div>

            {albumSummary && (
              <>
                {albumSummary.groups.length === 0 ? (
                  <p className="pro-muted">{t.reader.albumGroupsEmpty}</p>
                ) : (
                  <div className="pro-album-grid">
                    {albumSummary.groups.map(group => (
                      <div key={group.label} className="pro-album-card">
                        <span className="pro-album-label">{group.label}</span>
                        <span className="pro-muted">
                          {t.reader.albumGroupCount(numberFormat.format(group.count))}
                        </span>
                        {albumSummary.showGps && group.gpsSummary && (
                          <span className="pro-badge" data-tone="warning">
                            {group.gpsSummary}
                          </span>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </>
            )}
          </article>
        </div>
      )}

      {/* TAB 2: Non-intrusive Annotations & Cross-format Jump-back (D15/D16) */}
      {activeTab === 'annotations' && (
        <div
          id={`${idPrefix}-panel-annotations`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-annotations`}
          className="pro-panel"
        >
          <article className="pro-card" aria-label={t.annotations.title}>
            <div className="pro-section-head">
              <h2>
                <MessageSquarePlus aria-hidden="true" />
                <span>{t.annotations.listTitle}</span>
              </h2>
              <button
                type="button"
                className="pro-btn"
                disabled={annotationsLoading}
                onClick={() => void loadAnnotations()}
              >
                <RefreshCw aria-hidden="true" />
                <span>{t.ocr.refreshAction}</span>
              </button>
            </div>

            <div className="pro-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.annotations.nonIntrusiveNotice}</span>
            </div>

            {annotationsError && (
              <div className="pro-banner" data-tone="danger" role="alert">
                <AlertTriangle aria-hidden="true" />
                <span>{annotationsError}</span>
              </div>
            )}

            {jumpFeedback && (
              <div className="pro-banner" role="status" data-testid="annotation-jump-feedback">
                <span>{jumpFeedback}</span>
              </div>
            )}

            {annotations.length === 0 ? (
              <p className="pro-muted">{t.annotations.empty}</p>
            ) : (
              <ul className="pro-list">
                {annotations.map(item => (
                  <li
                    key={item.id}
                    className="pro-list-item"
                    data-tone={item.needsReview ? 'warning' : undefined}
                    data-testid={`annotation-item-${item.id}`}
                  >
                    <div className="pro-annotation-body">
                      <div className="pro-annotation-head">
                        <span className="pro-badge" data-tone="accent">
                          {getAnnotationKindLabel(item.kind, t)}
                        </span>
                        <span className="pro-badge">{formatAnchor(item.anchor, t)}</span>
                        <span className="pro-badge">
                          {t.annotations.sourceFingerprint(item.sourceSha256)}
                        </span>
                        {item.needsReview && (
                          <span className="pro-badge" data-tone="warning">
                            {t.annotations.needsReviewBadge}
                          </span>
                        )}
                      </div>
                      <p className="pro-annotation-text">{item.text}</p>
                      {item.needsReview && (
                        <>
                          <p className="pro-muted">{t.annotations.needsReviewNotice}</p>
                          <blockquote className="pro-excerpt">
                            <strong>{t.annotations.preservedExcerptLabel}：</strong>
                            {item.excerpt ?? item.text}
                          </blockquote>
                        </>
                      )}
                      {!item.needsReview && item.excerpt && (
                        <blockquote className="pro-excerpt">
                          <strong>{t.annotations.preservedExcerptLabel}：</strong>
                          {item.excerpt}
                        </blockquote>
                      )}
                    </div>

                    <button
                      type="button"
                      className="pro-btn"
                      onClick={() => void handleJumpToAnnotation(item)}
                    >
                      {t.annotations.jumpAction}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </article>

          {/* Inline Add Annotation Form (No modal) */}
          <article className="pro-card" aria-label={t.annotations.formTitle}>
            <div className="pro-section-head">
              <h2>{t.annotations.formTitle}</h2>
            </div>

            <form className="pro-form" onSubmit={handleSaveAnnotation}>
              <div className="pro-field-grid">
                <div className="pro-field">
                  <label htmlFor={`${idPrefix}-ann-kind`}>{t.annotations.kindLabel}</label>
                  <select
                    id={`${idPrefix}-ann-kind`}
                    value={newAnnotationKind}
                    disabled={readOnly || annotationSaving}
                    onChange={event => setNewAnnotationKind(event.target.value as AnnotationKind)}
                  >
                    {ANNOTATION_KINDS.map(kind => (
                      <option key={kind} value={kind}>
                        {getAnnotationKindLabel(kind, t)}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="pro-field">
                  <label htmlFor={`${idPrefix}-ann-anchor`}>{t.annotations.anchorTypeLabel}</label>
                  <select
                    id={`${idPrefix}-ann-anchor`}
                    value={newAnchorType}
                    disabled={readOnly || annotationSaving}
                    onChange={event => setNewAnchorType(event.target.value as AnchorTypeOption)}
                  >
                    {ANCHOR_TYPES.map(anchorType => (
                      <option key={anchorType} value={anchorType}>
                        {t.annotations.anchorTypes[anchorType]}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="pro-field">
                  <label htmlFor={`${idPrefix}-ann-page`}>{t.annotations.pageOrLineLabel}</label>
                  <input
                    id={`${idPrefix}-ann-page`}
                    type="number"
                    min={1}
                    value={newAnchorNumber}
                    disabled={readOnly || annotationSaving}
                    onChange={event => setNewAnchorNumber(event.target.value)}
                  />
                </div>

                <div className="pro-field">
                  <label htmlFor={`${idPrefix}-ann-layer`}>{t.annotations.layerOrSheetLabel}</label>
                  <input
                    id={`${idPrefix}-ann-layer`}
                    type="text"
                    value={newAnchorLabel}
                    disabled={readOnly || annotationSaving}
                    onChange={event => setNewAnchorLabel(event.target.value)}
                  />
                </div>
              </div>

              <div className="pro-field">
                <label htmlFor={`${idPrefix}-ann-text`}>{t.annotations.textLabel}</label>
                <input
                  id={`${idPrefix}-ann-text`}
                  type="text"
                  value={newAnnotationText}
                  placeholder={t.annotations.textPlaceholder}
                  disabled={readOnly || annotationSaving}
                  onChange={event => setNewAnnotationText(event.target.value)}
                />
              </div>

              <div className="pro-field">
                <label htmlFor={`${idPrefix}-ann-excerpt`}>{t.annotations.excerptLabel}</label>
                <textarea
                  id={`${idPrefix}-ann-excerpt`}
                  value={newAnnotationExcerpt}
                  placeholder={t.annotations.excerptPlaceholder}
                  disabled={readOnly || annotationSaving}
                  onChange={event => setNewAnnotationExcerpt(event.target.value)}
                />
              </div>

              {annotationFormError && (
                <div className="pro-banner" data-tone="danger" role="alert">
                  <AlertTriangle aria-hidden="true" />
                  <span>{annotationFormError}</span>
                </div>
              )}

              {annotationSavedFeedback && (
                <div className="pro-banner" data-tone="success" role="status">
                  <ShieldCheck aria-hidden="true" />
                  <span>{annotationSavedFeedback}</span>
                </div>
              )}

              <div className="pro-actions-row">
                <button
                  type="submit"
                  className="pro-btn pro-btn-primary"
                  disabled={readOnly || annotationSaving}
                >
                  {annotationSaving ? t.annotations.submitting : t.annotations.submitAction}
                </button>
              </div>
            </form>
          </article>
        </div>
      )}

      {/* TAB 3: Offline OCR & Authorized Indexing (D17/D18) */}
      {activeTab === 'ocr' && (
        <div
          id={`${idPrefix}-panel-ocr`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-ocr`}
          className="pro-panel"
        >
          <article className="pro-card" aria-label={t.ocr.title}>
            <div className="pro-section-head">
              <h2>
                <ScanText aria-hidden="true" />
                <span>{t.ocr.title}</span>
              </h2>
              <div className="pro-actions-row">
                <button
                  type="button"
                  className="pro-btn"
                  disabled={readOnly || ocrSaving || ocrLoading}
                  onClick={() => void handleToggleOcrPause()}
                >
                  {ocrStatus.paused ? <Play aria-hidden="true" /> : <Pause aria-hidden="true" />}
                  <span>{ocrStatus.paused ? t.ocr.resumeAction : t.ocr.pauseAction}</span>
                </button>
                <button
                  type="button"
                  className="pro-btn"
                  disabled={ocrLoading}
                  onClick={() => void loadOcrStatus()}
                >
                  <RefreshCw aria-hidden="true" />
                  <span>{t.ocr.refreshAction}</span>
                </button>
              </div>
            </div>

            <div className="pro-banner" data-tone="warning" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.ocr.authNotice}</span>
            </div>

            <div className="pro-summary-bar">
              <span className="pro-badge" data-tone={ocrStateTone} data-testid="ocr-state-badge">
                {ocrStateLabel}
              </span>
              <span className="pro-badge">
                {t.ocr.indexedCount(numberFormat.format(ocrStatus.indexedDocuments))}
              </span>
              <span className="pro-muted">{t.ocr.defaultOffHint}</span>
            </div>

            {ocrError && (
              <div className="pro-banner" data-tone="danger" role="alert">
                <AlertTriangle aria-hidden="true" />
                <span>{ocrError}</span>
              </div>
            )}

            {ocrFeedback && (
              <div className="pro-banner" data-tone="success" role="status">
                <ShieldCheck aria-hidden="true" />
                <span>{ocrFeedback}</span>
              </div>
            )}

            <div className="pro-form">
              {OCR_SWITCH_KEYS.map(key => (
                <div key={key} className="pro-toggle-row">
                  <label className="pro-checkbox">
                    <input
                      type="checkbox"
                      checked={ocrStatus[key]}
                      disabled={readOnly || ocrSaving || ocrLoading}
                      onChange={event => void handleToggleOcrSwitch(key, event.target.checked)}
                    />
                    <span className="pro-toggle-text">
                      <strong>{t.ocr.switches[key].label}</strong>
                      <span className="pro-muted">{t.ocr.switches[key].hint}</span>
                    </span>
                  </label>
                </div>
              ))}
            </div>
          </article>
        </div>
      )}

      {/* TAB 4: File Comparison & Offline Conversion (D19-D23) */}
      {activeTab === 'compare' && (
        <div
          id={`${idPrefix}-panel-compare`}
          role="tabpanel"
          aria-labelledby={`${idPrefix}-tab-compare`}
          className="pro-panel"
        >
          {/* File Diff */}
          <article className="pro-card" aria-label={t.compare.diffTitle}>
            <div className="pro-section-head">
              <h2>
                <FileDiff aria-hidden="true" />
                <span>{t.compare.diffTitle}</span>
              </h2>
            </div>

            <form className="pro-form" onSubmit={handleRunDiff}>
              <div className="pro-three-col">
                <div className="pro-field">
                  <label htmlFor={`${idPrefix}-diff-left`}>{t.compare.leftRecordLabel}</label>
                  <input
                    id={`${idPrefix}-diff-left`}
                    type="text"
                    value={leftId}
                    disabled={diffLoading}
                    onChange={event => setLeftId(event.target.value)}
                  />
                </div>
                <div className="pro-field">
                  <label htmlFor={`${idPrefix}-diff-right`}>{t.compare.rightRecordLabel}</label>
                  <input
                    id={`${idPrefix}-diff-right`}
                    type="text"
                    value={rightId}
                    disabled={diffLoading}
                    onChange={event => setRightId(event.target.value)}
                  />
                </div>
                <div className="pro-field">
                  <label htmlFor={`${idPrefix}-diff-kind`}>{t.compare.kindLabel}</label>
                  <select
                    id={`${idPrefix}-diff-kind`}
                    value={diffKind}
                    disabled={diffLoading}
                    onChange={event => setDiffKind(event.target.value as DiffKind)}
                  >
                    {DIFF_KINDS.map(kind => (
                      <option key={kind} value={kind}>
                        {getDiffKindLabel(kind, t)}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              {diffError && (
                <div className="pro-banner" data-tone="danger" role="alert">
                  <AlertTriangle aria-hidden="true" />
                  <span>{diffError}</span>
                </div>
              )}

              <div className="pro-actions-row">
                <button type="submit" className="pro-btn pro-btn-primary" disabled={diffLoading}>
                  {diffLoading ? t.compare.runningDiff : t.compare.runDiffAction}
                </button>
              </div>
            </form>

            {diffReport && (
              <>
                <div className="pro-summary-bar">
                  <span className="pro-badge" data-tone="accent">
                    {getDiffKindLabel(diffReport.kind, t)}
                  </span>
                  <span
                    className="pro-badge"
                    data-tone={diffReport.same ? 'success' : 'warning'}
                    data-testid="diff-same-badge"
                  >
                    {diffReport.same ? t.compare.sameBadge : t.compare.differentBadge}
                  </span>
                </div>

                <div className="pro-three-col">
                  <div className="pro-metric-card">
                    <span className="pro-metric-label">{t.compare.addedLinesLabel}</span>
                    <span
                      className="pro-metric-value"
                      data-tone="success"
                      data-testid="diff-added-lines"
                    >
                      +{numberFormat.format(diffReport.addedLines)}
                    </span>
                  </div>
                  <div className="pro-metric-card">
                    <span className="pro-metric-label">{t.compare.removedLinesLabel}</span>
                    <span
                      className="pro-metric-value"
                      data-tone="danger"
                      data-testid="diff-removed-lines"
                    >
                      -{numberFormat.format(diffReport.removedLines)}
                    </span>
                  </div>
                  <div className="pro-metric-card">
                    <span className="pro-metric-label">{t.compare.changedLinesLabel}</span>
                    <span
                      className="pro-metric-value"
                      data-tone="warning"
                      data-testid="diff-changed-lines"
                    >
                      {numberFormat.format(diffReport.changedLines)}
                    </span>
                  </div>
                </div>
                <p className="pro-muted">{t.compare.fallbackNote}</p>
              </>
            )}
          </article>

          {/* Offline Conversion (Save as New File, Original Untouched) */}
          <article className="pro-card" aria-label={t.compare.convertTitle}>
            <div className="pro-section-head">
              <h2>
                <FileOutput aria-hidden="true" />
                <span>{t.compare.convertTitle}</span>
              </h2>
            </div>

            <div className="pro-banner" data-tone="success" role="note">
              <ShieldCheck aria-hidden="true" />
              <span>{t.compare.noOverwriteNotice}</span>
            </div>

            <div className="pro-banner" data-tone="warning" role="note">
              <AlertTriangle aria-hidden="true" />
              <span>{t.compare.fidelityWarning}</span>
            </div>

            <form className="pro-form" onSubmit={handleConvertOffline}>
              <div className="pro-field-grid">
                <div className="pro-field">
                  <label htmlFor={`${idPrefix}-conv-source`}>{t.compare.sourceFormatLabel}</label>
                  <select
                    id={`${idPrefix}-conv-source`}
                    value={sourceFormat}
                    disabled={readOnly || converting}
                    onChange={event => setSourceFormat(event.target.value)}
                  >
                    {SOURCE_FORMATS.map(fmt => (
                      <option key={fmt} value={fmt}>
                        {fmt.toUpperCase()}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="pro-field">
                  <label htmlFor={`${idPrefix}-conv-target`}>{t.compare.targetFormatLabel}</label>
                  <select
                    id={`${idPrefix}-conv-target`}
                    value={targetFormat}
                    disabled={readOnly || converting}
                    onChange={event => setTargetFormat(event.target.value)}
                  >
                    {TARGET_FORMATS.map(fmt => (
                      <option key={fmt} value={fmt}>
                        {fmt.toUpperCase()}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              <div className="pro-field">
                <label htmlFor={`${idPrefix}-conv-output`}>{t.compare.outputNameLabel}</label>
                <input
                  id={`${idPrefix}-conv-output`}
                  type="text"
                  value={outputName}
                  placeholder={t.compare.outputNamePlaceholder}
                  disabled={readOnly || converting}
                  onChange={event => setOutputName(event.target.value)}
                />
              </div>

              <label className="pro-checkbox">
                <input
                  type="checkbox"
                  checked={includeAnnotations}
                  disabled={readOnly || converting}
                  onChange={event => setIncludeAnnotations(event.target.checked)}
                />
                <span>{t.compare.includeAnnotationsLabel}</span>
              </label>

              {convertError && (
                <div className="pro-banner" data-tone="danger" role="alert">
                  <AlertTriangle aria-hidden="true" />
                  <span>{convertError}</span>
                </div>
              )}

              {convertFeedback && (
                <div className="pro-banner" data-tone="success" role="status">
                  <ShieldCheck aria-hidden="true" />
                  <span>{convertFeedback}</span>
                </div>
              )}

              <div className="pro-actions-row">
                <button
                  type="submit"
                  className="pro-btn pro-btn-primary"
                  disabled={readOnly || converting}
                >
                  {converting ? t.compare.converting : t.compare.convertAction}
                </button>
              </div>
            </form>

            {conversionResult && (
              <div className="pro-subpanel" data-testid="conversion-result">
                <div className="pro-summary-bar">
                  <span className="pro-badge" data-tone="accent">
                    {conversionResult.sourceFormat.toUpperCase()} →{' '}
                    {conversionResult.targetFormat.toUpperCase()}
                  </span>
                  <span className="pro-badge">{conversionResult.outputName}</span>
                  <span className="pro-badge">
                    {formatBytes(conversionResult.bytesWritten, activeLanguage)}
                  </span>
                </div>
                {conversionResult.warnings.map(warning => (
                  <p key={warning} className="pro-muted">
                    {warning}
                  </p>
                ))}
              </div>
            )}
          </article>
        </div>
      )}
    </section>
  )
}
