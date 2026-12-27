import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version, type HubWriteGuard } from './hub'

export const wordFields = [
  'name',
  'code',
  'department',
  'location',
  'startDate',
  'dueDate',
  'progress',
  'projectType',
  'notes',
] as const
export type WordField = (typeof wordFields)[number]
export type WordMappings = Record<string, WordField | ''>
export type WordPreview = {
  previewId: string
  fields: Array<{
    key: string
    field: WordField | null
    value: string | null
    count: number
    status: 'filled' | 'missing' | 'unknown' | 'sensitive'
    sensitive: boolean
  }>
  warnings: string[]
  suggestedName: string
}
type WordQuery = {
  spaceId: string
  expectedRevision: number
  projectId: string
  templateBase64: string
  mappings: WordMappings
  includeSensitive: boolean
}
export async function previewWord(session: string, query: WordQuery) {
  const reply = await invoke<WordPreview>('hub_word_template_preview', { version, session, query })
  if (
    typeof reply?.previewId !== 'string' ||
    !reply.previewId ||
    typeof reply.suggestedName !== 'string' ||
    /[\\/]/.test(reply.suggestedName) ||
    !Array.isArray(reply.warnings) ||
    reply.warnings.some((w) => typeof w !== 'string') ||
    !Array.isArray(reply.fields) ||
    reply.fields.length > 256 ||
    reply.fields.some(
      (f) =>
        !f?.key ||
        typeof f.key !== 'string' ||
        (f.field !== null && !wordFields.includes(f.field)) ||
        !['filled', 'missing', 'unknown', 'sensitive'].includes(f.status) ||
        typeof f.sensitive !== 'boolean' ||
        !Number.isSafeInteger(f.count) ||
        f.count < 1 ||
        (f.status === 'filled'
          ? typeof f.value !== 'string' || (f.sensitive && !query.includeSensitive)
          : f.value !== null),
    ) ||
    new Set(reply.fields.map((f) => f.key)).size !== reply.fields.length ||
    Object.entries(query.mappings).some(
      ([key, field]) => reply.fields.find((row) => row.key === key)?.field !== (field || null),
    )
  )
    throw { code: 'INVALID_PREVIEW' }
  return reply
}
export async function exportWord(session: string, previewId: string, guard: HubWriteGuard) {
  const reply = await invoke<{ saved: true; fileName: string }>('hub_word_template_export', {
    version,
    session,
    input: { previewId },
    guard,
  })
  if (
    reply?.saved !== true ||
    typeof reply.fileName !== 'string' ||
    !reply.fileName ||
    /[\\/]/.test(reply.fileName)
  )
    throw { code: 'TEMPLATE_EXPORT_INCOMPLETE' }
  return reply.fileName
}
