import { invoke } from '@tauri-apps/api/core'

export const KNOWLEDGE_PROTOCOL_VERSION = 1 as const

export type LibraryScope = 'space' | 'project' | (string & {})

export const LIBRARY_SCOPES: readonly LibraryScope[] = ['space', 'project'] as const

export type LibraryCategory =
  | 'standard'
  | 'regulation'
  | 'contractTemplate'
  | 'product'
  | 'technology'
  | 'designAsset'
  | 'paper'
  | 'finance'
  | 'workTemplate'
  | 'case'
  | (string & {})

export const LIBRARY_CATEGORIES: readonly LibraryCategory[] = [
  'standard',
  'regulation',
  'contractTemplate',
  'product',
  'technology',
  'designAsset',
  'paper',
  'finance',
  'workTemplate',
  'case',
] as const

export type LibraryStorageMode = 'referenced' | 'managed' | (string & {})

export const LIBRARY_STORAGE_MODES: readonly LibraryStorageMode[] = [
  'referenced',
  'managed',
] as const

export type LibraryValidity =
  | 'active'
  | 'repealed'
  | 'superseded'
  | 'upcoming'
  | 'unverified'
  | (string & {})

export const LIBRARY_VALIDITIES: readonly LibraryValidity[] = [
  'active',
  'repealed',
  'superseded',
  'upcoming',
  'unverified',
] as const

export type LibraryItem = {
  version: 1
  id: string
  scope: LibraryScope
  title: string
  category: LibraryCategory
  storageMode: LibraryStorageMode
  standardCode: string | null
  validity: LibraryValidity
  supersededById: string | null
  referencedProjectCount: number
}

export type LibraryItemList = {
  version: 1
  items: LibraryItem[]
}

export type RegisterLibraryItemInput = {
  version?: number
  scope?: LibraryScope
  title: string
  category?: LibraryCategory
  storageMode?: LibraryStorageMode
  standardCode?: string | null
  validity?: LibraryValidity
  supersededById?: string | null
}

export type KnowledgeBlockType =
  | 'heading'
  | 'paragraph'
  | 'quote'
  | 'list'
  | 'checklist'
  | 'table'
  | 'code'
  | 'callout'
  | 'toggle'
  | 'divider'
  | 'media'
  | 'attachment'
  | 'formula'
  | (string & {})

export type KnowledgeBlock = {
  id: string
  type: KnowledgeBlockType
  level?: number
  text: string
}

export type KnowledgePage = {
  version: 1
  id: string
  scope: LibraryScope
  title: string
  blocks: KnowledgeBlock[]
  outgoingLinks: string[]
  backlinkCount: number
  historyCount: number
  autoSaveCurrent: boolean
  autoBackupEnabled: boolean
}

export type RestoreKnowledgeVersionOptions = {
  version?: number
  versionId?: string
  backupCurrent?: boolean
}

export type ExternalMarkdownStatus = {
  version: 1
  readOnlyByDefault: boolean
  editEnabled: boolean
  protectedConfigDirs: string[]
  conflictDetected: boolean
}

export type ToggleExternalMarkdownEditOptions = {
  version?: number
  acknowledgeConflictCheck?: boolean
}

export type KnowledgeExportFormat =
  | 'markdownBundle'
  | 'html'
  | 'pdf'
  | 'docx'
  | (string & {})

export const KNOWLEDGE_EXPORT_FORMATS: readonly KnowledgeExportFormat[] = [
  'markdownBundle',
  'html',
  'pdf',
  'docx',
] as const

export type KnowledgeExportRequest = {
  version?: number
  format?: KnowledgeExportFormat
  includeAttachments?: boolean
  rewriteRelativeLinks?: boolean
  excludePrivate?: boolean
}

export type KnowledgeExportResult = {
  version: 1
  format: KnowledgeExportFormat
  pageCount: number
  attachmentCount: number
  relativeLinksRewritten: boolean
  lossyConversions: string[]
}

export const DEFAULT_EXTERNAL_MARKDOWN_STATUS: ExternalMarkdownStatus = {
  version: 1,
  readOnlyByDefault: true,
  editEnabled: false,
  protectedConfigDirs: ['.git', '.obsidian'],
  conflictDetected: false,
}

export const DEFAULT_KNOWLEDGE_EXPORT_OPTIONS: Required<
  Pick<
    KnowledgeExportRequest,
    'format' | 'includeAttachments' | 'rewriteRelativeLinks' | 'excludePrivate'
  >
> = {
  format: 'markdownBundle',
  includeAttachments: true,
  rewriteRelativeLinks: true,
  excludePrivate: true,
}

const version = KNOWLEDGE_PROTOCOL_VERSION
const controlChars = /\p{Cc}/u

function assertVersion<T extends { version?: unknown }>(reply: T | null | undefined): T {
  if (reply?.version !== version) throw { code: 'UNSUPPORTED_VERSION' }
  return reply
}

function assertOptionalVersion(inputVersion: unknown): void {
  if (inputVersion !== undefined && inputVersion !== version) {
    throw { code: 'UNSUPPORTED_VERSION' }
  }
}

export function isValidLibraryTitle(title: string): boolean {
  const trimmed = title.trim()
  return trimmed.length > 0 && trimmed.length <= 200 && !controlChars.test(trimmed)
}

export async function listLibraryItems(
  session: string,
  cursor: string,
  scope?: LibraryScope,
): Promise<LibraryItemList> {
  const reply = await invoke<LibraryItemList>('knowledge_library_list', {
    version,
    session,
    cursor,
    ...(scope ? { scope } : {}),
  })
  const checked = assertVersion(reply)
  if (!Array.isArray(checked.items)) throw { code: 'UNSUPPORTED_VERSION' }
  for (const item of checked.items) {
    assertVersion(item)
  }
  return checked
}

export async function registerLibraryItem(
  session: string,
  cursor: string,
  input: RegisterLibraryItemInput,
): Promise<LibraryItem> {
  assertOptionalVersion(input.version)
  if (!isValidLibraryTitle(input.title)) {
    throw { code: 'INVALID_LIBRARY_TITLE' }
  }
  const trimmedCode = input.standardCode?.trim()
  const trimmedSuperseded = input.supersededById?.trim()
  const reply = await invoke<LibraryItem>('knowledge_library_register', {
    version,
    session,
    cursor,
    item: {
      version,
      scope: input.scope ?? 'space',
      title: input.title.trim(),
      category: input.category ?? 'standard',
      storageMode: input.storageMode ?? 'referenced',
      standardCode: trimmedCode ? trimmedCode : null,
      validity: input.validity ?? 'unverified',
      supersededById: trimmedSuperseded ? trimmedSuperseded : null,
    },
  })
  return assertVersion(reply)
}

export async function readKnowledgePage(
  session: string,
  cursor: string,
  pageId?: string,
): Promise<KnowledgePage> {
  const trimmedPageId = pageId?.trim()
  const reply = await invoke<KnowledgePage>('knowledge_page_read', {
    version,
    session,
    cursor,
    ...(trimmedPageId ? { pageId: trimmedPageId } : {}),
  })
  return assertVersion(reply)
}

export async function restoreKnowledgeVersion(
  session: string,
  cursor: string,
  pageId: string,
  options: RestoreKnowledgeVersionOptions = {},
): Promise<KnowledgePage> {
  assertOptionalVersion(options.version)
  const trimmedPageId = pageId.trim()
  if (!trimmedPageId) {
    throw { code: 'INVALID_PAGE_ID' }
  }
  const trimmedVersionId = options.versionId?.trim()
  const reply = await invoke<KnowledgePage>('knowledge_version_restore', {
    version,
    session,
    cursor,
    pageId: trimmedPageId,
    backupCurrent: options.backupCurrent ?? true,
    ...(trimmedVersionId ? { versionId: trimmedVersionId } : {}),
  })
  return assertVersion(reply)
}

export async function readExternalMarkdownStatus(
  session: string,
  cursor: string,
): Promise<ExternalMarkdownStatus> {
  const reply = await invoke<ExternalMarkdownStatus>('knowledge_external_markdown_status', {
    version,
    session,
    cursor,
  })
  return assertVersion(reply)
}

export async function toggleExternalMarkdownEdit(
  session: string,
  cursor: string,
  enabled: boolean,
  options: ToggleExternalMarkdownEditOptions = {},
): Promise<ExternalMarkdownStatus> {
  assertOptionalVersion(options.version)
  const reply = await invoke<ExternalMarkdownStatus>('knowledge_external_markdown_toggle_edit', {
    version,
    session,
    cursor,
    enabled: Boolean(enabled),
    acknowledgeConflictCheck: options.acknowledgeConflictCheck ?? true,
  })
  return assertVersion(reply)
}

export async function exportKnowledgeBundle(
  session: string,
  cursor: string,
  request: KnowledgeExportRequest = {},
): Promise<KnowledgeExportResult> {
  assertOptionalVersion(request.version)
  const reply = await invoke<KnowledgeExportResult>('knowledge_bundle_export', {
    version,
    session,
    cursor,
    options: {
      ...DEFAULT_KNOWLEDGE_EXPORT_OPTIONS,
      ...request,
      version,
    },
  })
  return assertVersion(reply)
}
