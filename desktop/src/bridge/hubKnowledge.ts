import { invoke } from '@tauri-apps/api/core'
import { buildKnowledgePayload, type HubKnowledgeInput } from './hub'

export type KnowledgeScope = { spaceId: string; pageId: string }
type DraftId = { draftId: string; seq: number }
export type KnowledgeDraft = DraftId & { baseRevision: number; input: HubKnowledgeInput; updatedAt: number }
export type KnowledgeAsset = { name: string; mime: string; dataBase64: string }

export function readKnowledgeDrafts(session: string, query: KnowledgeScope) {
  return invoke<{ drafts: KnowledgeDraft[] }>('hub_knowledge_draft_read', { version: 1, session, query })
}
export function saveKnowledgeDraft(session: string, query: KnowledgeScope & Omit<KnowledgeDraft, 'updatedAt'>) {
  return invoke<DraftId>('hub_knowledge_draft_save', {
    version: 1,
    session,
    query: { ...query, input: buildKnowledgePayload(query.input) },
  })
}
export function clearKnowledgeDraft(session: string, query: KnowledgeScope & DraftId) {
  return invoke<boolean>('hub_knowledge_draft_clear', { version: 1, session, query })
}
export function readKnowledgeAttachment(
  session: string,
  query: KnowledgeScope & {
    expectedRevision: number
    blockId: string
    expectedAttachmentPath: string
    versionId?: string
  },
) {
  return invoke<KnowledgeAsset>('hub_knowledge_attachment', { version: 1, session, query })
}

export function registerKnowledgeEditor(active: boolean) {
  return invoke<void>('hub_knowledge_editor', { version: 1, active })
}
export function acknowledgeKnowledgeFlush(token: string, ok: boolean) {
  return invoke<void>('hub_knowledge_flushed', { version: 1, token, ok })
}

export type MarkdownDirectory = { token: string; files: string[] }
export type ExternalNote = { relativePath: string; content: string; baselineSha256: string }
export type ReadingFormat = 'bundle' | 'html' | 'docx' | 'pdf'

export function chooseMarkdownDirectory(session: string) {
  return invoke<MarkdownDirectory | null>('hub_markdown_directory', { version: 1, session })
}

export function accessMarkdownDocument(session: string, query: {
  token: string; index: number; edit: boolean; save?: string; baseline?: string
}) {
  return invoke<ExternalNote>('hub_markdown_document', { version: 1, session, query })
}

export function saveReadingCopy(session: string, query: {
  spaceId: string; expectedRevision: number; format: ReadingFormat; pageIds: string[]; includeAttachments: boolean
}) {
  return invoke<{ fileName: string } | null>('hub_knowledge_reading_copy', { version: 1, session, query })
}
