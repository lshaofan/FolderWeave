import { invoke } from '@tauri-apps/api/core'

export const PRO_PREVIEW_PROTOCOL_VERSION = 1 as const

export type DocumentFormat =
  | 'pdf'
  | 'ofd'
  | 'word'
  | 'wps'
  | 'spreadsheet'
  | 'presentation'
  | 'markdown'
  | 'code'
  | (string & {})

export type DocumentViewMode = 'single' | 'double' | 'continuous'

export type DocumentBookmark = {
  title: string
  page: number
}

export type DocumentPage = {
  page: number
  text: string
  width: number
  height: number
}

export type DocumentPreview = {
  version: 1
  format: DocumentFormat
  pageCount: number
  viewMode: DocumentViewMode
  encrypted: boolean
  sealVerified: boolean
  warnings: string[]
  bookmarks: DocumentBookmark[]
  pages: DocumentPage[]
}

export type DocumentPreviewRequest = {
  version?: number
  viewMode?: DocumentViewMode
  format?: DocumentFormat
  page?: number
  password?: string
}

export type CadFormat = 'dxf' | 'dwg' | (string & {})

export type CadSpace = 'model' | 'layout'

export type CadLayer = {
  name: string
  visible: boolean
  entityCount: number
}

export type CadInspect = {
  version: 1
  format: CadFormat
  space: CadSpace
  layers: CadLayer[]
  entityCount: number
  distance: number
  area: number
  unit?: string
}

export type CadInspectRequest = {
  version?: number
  space?: CadSpace
  hiddenLayers?: string[]
  points?: Array<{ x: number; y: number }>
}

export type AlbumGroup = {
  label: string
  count: number
  gpsSummary?: string
}

export type AlbumSummary = {
  version: 1
  showGps: boolean
  totalImages: number
  groups: AlbumGroup[]
}

export type AlbumSummaryRequest = {
  version?: number
  showGps?: boolean
}

export type AnnotationKind = 'highlight' | 'note' | 'excerpt' | 'callout' | 'stamp' | (string & {})

export type PdfPageRectAnchor = {
  type: 'pdfPageRect'
  page: number
  x: number
  y: number
  width: number
  height: number
}

export type OfdPageRectAnchor = {
  type: 'ofdPageRect'
  page: number
  x: number
  y: number
  width: number
  height: number
}

export type SheetCellAnchor = {
  type: 'sheetCell'
  sheet: string
  cell: string
}

export type SlideRegionAnchor = {
  type: 'slideRegion'
  slide: number
  x: number
  y: number
  width: number
  height: number
}

export type CadPointAnchor = {
  type: 'cadPoint'
  space: CadSpace
  layer: string
  x: number
  y: number
}

export type ImageRectAnchor = {
  type: 'imageRect'
  x: number
  y: number
  width: number
  height: number
}

export type MediaRangeAnchor = {
  type: 'mediaRange'
  startMs: number
  endMs: number
}

export type CodeLineAnchor = {
  type: 'codeLine'
  line: number
  endLine?: number
}

export type HeadingAnchor = {
  type: 'heading'
  heading: string
}

export type AnnotationAnchor =
  | PdfPageRectAnchor
  | OfdPageRectAnchor
  | SheetCellAnchor
  | SlideRegionAnchor
  | CadPointAnchor
  | ImageRectAnchor
  | MediaRangeAnchor
  | CodeLineAnchor
  | HeadingAnchor

export type ProAnnotation = {
  version: 1
  id: string
  recordId: string
  kind: AnnotationKind
  text: string
  sourceSha256: string
  needsReview: boolean
  anchor: AnnotationAnchor
  excerpt?: string
}

export type AnnotationList = {
  version: 1
  items: ProAnnotation[]
}

export type SaveAnnotationInput = {
  version?: number
  recordId: string
  kind: AnnotationKind
  text: string
  sourceSha256?: string
  anchor: AnnotationAnchor
  excerpt?: string
}

export type OcrIndexStatus = {
  version: 1
  ocrEnabled: boolean
  officeFullTextEnabled: boolean
  archiveIndexEnabled: boolean
  snapshotIndexEnabled: boolean
  indexedDocuments: number
  paused: boolean
}

export type OcrIndexSettingsInput = {
  version?: number
  ocrEnabled: boolean
  officeFullTextEnabled: boolean
  archiveIndexEnabled: boolean
  snapshotIndexEnabled: boolean
  paused: boolean
}

export type DiffKind = 'text' | 'table' | 'visual' | 'metadata' | (string & {})

export type DiffReport = {
  version: 1
  kind: DiffKind
  same: boolean
  addedLines: number
  removedLines: number
  changedLines: number
}

export type ConversionResult = {
  version: 1
  sourceFormat: string
  targetFormat: string
  outputName: string
  bytesWritten: number
  warnings: string[]
}

export type OfflineConversionRequest = {
  version?: number
  recordId: string
  sourceFormat: string
  targetFormat: string
  outputName: string
  includeAnnotations?: boolean
}

export const DEFAULT_ALBUM_SHOW_GPS = false as const

export const DEFAULT_OCR_INDEX_STATUS: OcrIndexStatus = {
  version: 1,
  ocrEnabled: false,
  officeFullTextEnabled: false,
  archiveIndexEnabled: false,
  snapshotIndexEnabled: false,
  indexedDocuments: 0,
  paused: false,
}

const version = PRO_PREVIEW_PROTOCOL_VERSION
const controlChars = /\p{Cc}/u
const pathSeparators = /[/\\]/

function assertVersion<T extends { version?: unknown }>(reply: T | null | undefined): T {
  if (reply?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return reply
}

function assertOptionalVersion(inputVersion: number | undefined): void {
  if (inputVersion !== undefined && inputVersion !== version) {
    throw { code: 'UNSUPPORTED_VERSION' }
  }
}

export function isValidOutputName(outputName: string): boolean {
  const trimmed = outputName.trim()
  if (!trimmed || trimmed.length > 255) return false
  if (trimmed === '.' || trimmed === '..') return false
  if (controlChars.test(trimmed) || pathSeparators.test(trimmed)) return false
  return true
}

export async function readDocumentPreview(
  session: string,
  cursor: string,
  recordId: string,
  options: DocumentPreviewRequest = {},
): Promise<DocumentPreview> {
  assertOptionalVersion(options.version)
  const trimmedRecordId = recordId.trim()
  if (!trimmedRecordId) throw { code: 'INVALID_RECORD_ID' }
  const reply = await invoke<DocumentPreview>('pro_preview_document_read', {
    version,
    session,
    cursor,
    recordId: trimmedRecordId,
    ...(options.viewMode ? { viewMode: options.viewMode } : {}),
    ...(options.format ? { format: options.format } : {}),
    ...(options.page !== undefined ? { page: options.page } : {}),
    ...(options.password !== undefined ? { password: options.password } : {}),
  })
  return assertVersion(reply)
}

export async function inspectCadDocument(
  session: string,
  cursor: string,
  recordId: string,
  options: CadInspectRequest = {},
): Promise<CadInspect> {
  assertOptionalVersion(options.version)
  const trimmedRecordId = recordId.trim()
  if (!trimmedRecordId) throw { code: 'INVALID_RECORD_ID' }
  const reply = await invoke<CadInspect>('pro_preview_cad_inspect', {
    version,
    session,
    cursor,
    recordId: trimmedRecordId,
    ...(options.space ? { space: options.space } : {}),
    ...(options.hiddenLayers ? { hiddenLayers: options.hiddenLayers } : {}),
    ...(options.points ? { points: options.points } : {}),
  })
  return assertVersion(reply)
}

export async function readAlbumSummary(
  session: string,
  cursor: string,
  options: AlbumSummaryRequest = {},
): Promise<AlbumSummary> {
  assertOptionalVersion(options.version)
  const showGps = Boolean(options.showGps ?? DEFAULT_ALBUM_SHOW_GPS)
  const reply = await invoke<AlbumSummary>('pro_preview_album_summary', {
    version,
    session,
    cursor,
    showGps,
  })
  return assertVersion(reply)
}

export async function listAnnotations(
  session: string,
  cursor: string,
  recordId?: string,
): Promise<AnnotationList> {
  const trimmedRecordId = recordId?.trim()
  const reply = await invoke<AnnotationList>('pro_preview_annotations_list', {
    version,
    session,
    cursor,
    ...(trimmedRecordId ? { recordId: trimmedRecordId } : {}),
  })
  const checked = assertVersion(reply)
  if (!Array.isArray(checked.items)) throw { code: 'UNSUPPORTED_VERSION' }
  for (const item of checked.items) {
    assertVersion(item)
  }
  return checked
}

export async function saveAnnotation(
  session: string,
  cursor: string,
  input: SaveAnnotationInput,
): Promise<ProAnnotation> {
  assertOptionalVersion(input.version)
  const trimmedRecordId = input.recordId.trim()
  if (!trimmedRecordId) throw { code: 'INVALID_RECORD_ID' }
  const trimmedText = input.text.trim()
  if (!trimmedText || controlChars.test(trimmedText)) {
    throw { code: 'INVALID_ANNOTATION_TEXT' }
  }
  const trimmedExcerpt = input.excerpt?.trim()
  const reply = await invoke<ProAnnotation>('pro_preview_annotation_save', {
    session,
    cursor,
    annotation: {
      version,
      recordId: trimmedRecordId,
      kind: input.kind,
      text: trimmedText,
      ...(input.sourceSha256 ? { sourceSha256: input.sourceSha256 } : {}),
      anchor: input.anchor,
      ...(trimmedExcerpt ? { excerpt: trimmedExcerpt } : {}),
    },
  })
  return assertVersion(reply)
}

export async function readOcrIndexStatus(
  session: string,
  cursor: string,
): Promise<OcrIndexStatus> {
  const reply = await invoke<OcrIndexStatus>('pro_preview_ocr_status', {
    version,
    session,
    cursor,
  })
  return assertVersion(reply)
}

export async function updateOcrIndexSettings(
  session: string,
  cursor: string,
  settings: OcrIndexSettingsInput,
): Promise<OcrIndexStatus> {
  assertOptionalVersion(settings.version)
  const payload = {
    version,
    ocrEnabled: Boolean(settings.ocrEnabled),
    officeFullTextEnabled: Boolean(settings.officeFullTextEnabled),
    archiveIndexEnabled: Boolean(settings.archiveIndexEnabled),
    snapshotIndexEnabled: Boolean(settings.snapshotIndexEnabled),
    paused: Boolean(settings.paused),
  }
  const reply = await invoke<OcrIndexStatus>('pro_preview_ocr_settings_update', {
    session,
    cursor,
    settings: payload,
  })
  return assertVersion(reply)
}

export async function compareFilesPro(
  session: string,
  cursor: string,
  leftRecordId: string,
  rightRecordId: string,
  kind?: DiffKind,
): Promise<DiffReport> {
  const left = leftRecordId.trim()
  const right = rightRecordId.trim()
  if (!left || !right) throw { code: 'INVALID_COMPARE_TARGET' }
  const reply = await invoke<DiffReport>('pro_preview_compare', {
    version,
    session,
    cursor,
    leftRecordId: left,
    rightRecordId: right,
    ...(kind ? { kind } : {}),
  })
  return assertVersion(reply)
}

export async function convertOfflineCopy(
  session: string,
  cursor: string,
  request: OfflineConversionRequest,
): Promise<ConversionResult> {
  assertOptionalVersion(request.version)
  const trimmedRecordId = request.recordId.trim()
  if (!trimmedRecordId) throw { code: 'INVALID_RECORD_ID' }
  if (!isValidOutputName(request.outputName)) throw { code: 'INVALID_OUTPUT_NAME' }
  const reply = await invoke<ConversionResult>('pro_preview_convert_offline', {
    session,
    cursor,
    request: {
      version,
      recordId: trimmedRecordId,
      sourceFormat: request.sourceFormat.trim(),
      targetFormat: request.targetFormat.trim(),
      outputName: request.outputName.trim(),
      includeAnnotations: Boolean(request.includeAnnotations),
    },
  })
  return assertVersion(reply)
}
