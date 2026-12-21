import { invoke } from '@tauri-apps/api/core'

export const WORK_PROTOCOL_VERSION = 1 as const

export type CanvasExportFormat =
  | 'html'
  | 'svg'
  | 'png'
  | 'pdf'
  | 'markdown'
  | 'native'
  | (string & {})

export const CANVAS_EXPORT_FORMATS: readonly CanvasExportFormat[] = [
  'html',
  'svg',
  'png',
  'pdf',
  'markdown',
  'native',
] as const

export type CanvasDisplayMode = 'normal' | 'focus' | 'reading' | 'presentation' | (string & {})

export const CANVAS_DISPLAY_MODES: readonly CanvasDisplayMode[] = [
  'normal',
  'focus',
  'reading',
  'presentation',
] as const

export type CanvasExportRequest = {
  version?: number
  format?: CanvasExportFormat
  mode?: CanvasDisplayMode
  excludePrivate?: boolean
  excludeInternal?: boolean
  stripPaths?: boolean
  outputName?: string
}

export type CanvasExportResult = {
  version: 1
  format: CanvasExportFormat
  mode: CanvasDisplayMode
  excludedPrivateCount: number
  excludedInternalCount: number
  strippedPaths: boolean
  outputName: string
}

export type TemplateKind = 'project' | 'canvas' | 'directory' | (string & {})

export const TEMPLATE_KINDS: readonly TemplateKind[] = ['project', 'canvas', 'directory'] as const

export type TemplateExtractRequest = {
  version?: number
  kind?: TemplateKind
  name: string
  stripRealFiles?: boolean
  stripSensitiveFields?: boolean
}

export type TemplatePackage = {
  version: 1
  kind: TemplateKind
  name: string
  strippedRealFiles: boolean
  strippedSensitiveFields: boolean
  directories: string[]
}

export type WorkItemKind = 'todo' | 'task'

export type WorkPriority = 'low' | 'medium' | 'high' | 'urgent' | (string & {})

export const WORK_PRIORITIES: readonly WorkPriority[] = [
  'low',
  'medium',
  'high',
  'urgent',
] as const

export type WorkSubtask = {
  title: string
  done: boolean
}

export type WorkItem = {
  version: 1
  id: string
  title: string
  kind: WorkItemKind
  completed: boolean
  progress: number
  priority: WorkPriority
  dueDate: string | null
  dependencies: string[]
  subtasks: WorkSubtask[]
}

export type WorkItemList = {
  version: 1
  items: WorkItem[]
}

export type UpgradeTodoInput = {
  version?: number
  priority?: WorkPriority
  dueDate?: string | null
  progress?: number
}

export type ProgressMode =
  | 'manual'
  | 'taskCompletion'
  | 'weightedTasks'
  | 'subprojectAverage'
  | 'milestone'
  | (string & {})

export const PROGRESS_MODES: readonly ProgressMode[] = [
  'manual',
  'taskCompletion',
  'weightedTasks',
  'subprojectAverage',
  'milestone',
] as const

export type LifecycleStatus =
  | 'notStarted'
  | 'inProgress'
  | 'onHold'
  | 'completed'
  | 'archived'
  | (string & {})

export type ProgressSummary = {
  version: 1
  mode: ProgressMode
  percent: number
  lifecycleStatus: LifecycleStatus
  basis: string
}

export type CalendarSettings = {
  version: 1
  backgroundEnabled: boolean
  trayResident: boolean
  autoStart: boolean
  missedSummaryOnLaunch: boolean
}

export type CalendarSettingsInput = Omit<CalendarSettings, 'version'> & {
  version?: number
}

export type ReviewCommentStatus =
  | 'open'
  | 'inProgress'
  | 'resolved'
  | 'returned'
  | 'closed'
  | (string & {})

export const REVIEW_COMMENT_STATUSES: readonly ReviewCommentStatus[] = [
  'open',
  'inProgress',
  'resolved',
  'returned',
  'closed',
] as const

export type ReviewComment = {
  id: string
  status: ReviewCommentStatus
  originalText: string
  anchorRecordId: string
  linkedTaskIds: string[]
}

export type ReviewSession = {
  version: 1
  id: string
  title: string
  stage: string
  submittedSnapshotId: string
  comments: ReviewComment[]
}

export const DEFAULT_CANVAS_EXPORT_OPTIONS: Required<
  Pick<
    CanvasExportRequest,
    'format' | 'mode' | 'excludePrivate' | 'excludeInternal' | 'stripPaths'
  >
> = {
  format: 'html',
  mode: 'presentation',
  excludePrivate: true,
  excludeInternal: true,
  stripPaths: true,
}

export const DEFAULT_CALENDAR_SETTINGS: CalendarSettings = {
  version: 1,
  backgroundEnabled: false,
  trayResident: false,
  autoStart: false,
  missedSummaryOnLaunch: true,
}

const version = WORK_PROTOCOL_VERSION
const controlChars = /\p{Cc}/u
const pathSeparators = /[/\\]/

function assertVersion<T extends { version?: unknown }>(reply: T | null | undefined): T {
  if (reply?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return reply
}

function assertOptionalVersion(inputVersion: unknown): void {
  if (inputVersion !== undefined && inputVersion !== version) {
    throw { code: 'UNSUPPORTED_VERSION' }
  }
}

export function isValidOutputName(name: string): boolean {
  const trimmed = name.trim()
  if (!trimmed || trimmed.length > 255) return false
  if (trimmed === '.' || trimmed === '..') return false
  if (controlChars.test(trimmed) || pathSeparators.test(trimmed)) return false
  return true
}

export async function exportCanvasOffline(
  session: string,
  cursor: string,
  request: CanvasExportRequest = {},
): Promise<CanvasExportResult> {
  assertOptionalVersion(request.version)
  if (request.outputName !== undefined && !isValidOutputName(request.outputName)) {
    throw { code: 'INVALID_OUTPUT_NAME' }
  }
  const options = {
    ...DEFAULT_CANVAS_EXPORT_OPTIONS,
    ...request,
    version,
    ...(request.outputName !== undefined ? { outputName: request.outputName.trim() } : {}),
  }
  const reply = await invoke<CanvasExportResult>('work_canvas_export_offline', {
    version,
    session,
    cursor,
    options,
  })
  return assertVersion(reply)
}

export async function extractTemplatePackage(
  session: string,
  cursor: string,
  request: TemplateExtractRequest,
): Promise<TemplatePackage> {
  assertOptionalVersion(request.version)
  const trimmedName = request.name.trim()
  if (!trimmedName || trimmedName.length > 120 || controlChars.test(trimmedName)) {
    throw { code: 'INVALID_TEMPLATE_NAME' }
  }
  const reply = await invoke<TemplatePackage>('work_template_extract', {
    version,
    session,
    cursor,
    request: {
      version,
      kind: request.kind ?? 'project',
      name: trimmedName,
      stripRealFiles: request.stripRealFiles ?? true,
      stripSensitiveFields: request.stripSensitiveFields ?? true,
    },
  })
  return assertVersion(reply)
}

export async function readWorkItems(session: string, cursor: string): Promise<WorkItemList> {
  const reply = await invoke<WorkItemList>('work_items_list', {
    version,
    session,
    cursor,
  })
  const checked = assertVersion(reply)
  if (!Array.isArray(checked.items)) throw { code: 'UNSUPPORTED_VERSION' }
  for (const item of checked.items) {
    assertVersion(item)
  }
  return checked
}

export async function upgradeTodoToTask(
  session: string,
  cursor: string,
  itemId: string,
  options?: UpgradeTodoInput,
): Promise<WorkItem> {
  const trimmedId = itemId.trim()
  if (!trimmedId) throw { code: 'INVALID_WORK_ITEM_ID' }
  assertOptionalVersion(options?.version)
  const reply = await invoke<WorkItem>('work_todo_upgrade', {
    version,
    session,
    cursor,
    itemId: trimmedId,
    ...(options
      ? {
          options: {
            ...options,
            version,
          },
        }
      : {}),
  })
  return assertVersion(reply)
}

export async function readProgressSummary(
  session: string,
  cursor: string,
  mode?: ProgressMode,
): Promise<ProgressSummary> {
  const reply = await invoke<ProgressSummary>('work_progress_summary', {
    version,
    session,
    cursor,
    ...(mode ? { mode } : {}),
  })
  return assertVersion(reply)
}

export async function readCalendarSettings(session: string): Promise<CalendarSettings> {
  const reply = await invoke<CalendarSettings>('work_calendar_settings_read', {
    version,
    session,
  })
  return assertVersion(reply)
}

export async function saveCalendarSettings(
  session: string,
  settings: CalendarSettingsInput,
): Promise<CalendarSettings> {
  assertOptionalVersion(settings.version)
  const payload: CalendarSettings = {
    version,
    backgroundEnabled: Boolean(settings.backgroundEnabled),
    trayResident: Boolean(settings.trayResident),
    autoStart: Boolean(settings.autoStart),
    missedSummaryOnLaunch: Boolean(settings.missedSummaryOnLaunch),
  }
  const reply = await invoke<CalendarSettings>('work_calendar_settings_save', {
    session,
    settings: payload,
  })
  return assertVersion(reply)
}

export async function readReviewSession(
  session: string,
  cursor: string,
  reviewId?: string,
): Promise<ReviewSession> {
  const trimmedReviewId = reviewId?.trim()
  const reply = await invoke<ReviewSession>('work_review_session_read', {
    version,
    session,
    cursor,
    ...(trimmedReviewId ? { reviewId: trimmedReviewId } : {}),
  })
  return assertVersion(reply)
}

export async function transitionReviewComment(
  session: string,
  cursor: string,
  reviewId: string,
  commentId: string,
  status: ReviewCommentStatus,
  note?: string,
): Promise<ReviewSession> {
  const trimmedReviewId = reviewId.trim()
  if (!trimmedReviewId) throw { code: 'INVALID_REVIEW_ID' }
  const trimmedCommentId = commentId.trim()
  if (!trimmedCommentId) throw { code: 'INVALID_COMMENT_ID' }
  const trimmedStatus = status.trim()
  if (!trimmedStatus) throw { code: 'INVALID_COMMENT_STATUS' }
  const trimmedNote = note?.trim()
  const reply = await invoke<ReviewSession>('work_review_comment_transition', {
    version,
    session,
    cursor,
    reviewId: trimmedReviewId,
    commentId: trimmedCommentId,
    status: trimmedStatus,
    ...(trimmedNote ? { note: trimmedNote } : {}),
  })
  return assertVersion(reply)
}
