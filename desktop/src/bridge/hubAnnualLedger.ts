import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version, type HubWriteGuard } from './hub'

export const ledgerKinds = ['projects', 'reviews', 'contacts'] as const
export type LedgerKind = typeof ledgerKinds[number]
export type LedgerQuery = Omit<HubWriteGuard, 'operationId'> & { year: number; projectIds: string[]; sheets: LedgerKind[] }
export type LedgerSheet = { kind: LedgerKind; name: string; columns: string[]; count: number; rows: string[][] }
export type LedgerPreview = { previewId: string; year: number; projectCount: number; sheets: LedgerSheet[]
  warnings: string[]; suggestedName: string }
export type AnnualReviewInput = { projectId: string; title: string; stage: string; scheduledDate: string
  submittedSnapshotId: string; initialComment?: string }

// 当前窗口的预览票据只有一张，跨页面仍串行执行。
let currentRequest = Promise.resolve()
export function runLedgerRequest<T>(work: () => Promise<T>) {
  const next = currentRequest.then(work)
  currentRequest = next.then(() => undefined, () => undefined)
  return next
}

const texts = (value: unknown): value is string[] => Array.isArray(value) && value.every(item => typeof item === 'string')
const xlsxName = (value: unknown): value is string => typeof value === 'string' && /^[^/\\\u0000-\u001f]+\.xlsx$/i.test(value)

export async function previewAnnualLedger(session: string, query: LedgerQuery) {
  const result = await invoke<LedgerPreview>('hub_annual_ledger_preview', { version, session, query })
  if (!result || typeof result.previewId !== 'string' || !result.previewId || result.year !== query.year ||
    !Number.isSafeInteger(result.projectCount) || result.projectCount < 0 || result.projectCount > query.projectIds.length ||
    !texts(result.warnings) || !xlsxName(result.suggestedName) || !Array.isArray(result.sheets) ||
    result.sheets.length !== query.sheets.length || result.sheets.some((sheet, index) =>
      !sheet || sheet.kind !== query.sheets[index] || typeof sheet.name !== 'string' || !sheet.name ||
      !texts(sheet.columns) || !sheet.columns.length || !Array.isArray(sheet.rows) || sheet.rows.length > 5000 ||
      sheet.count !== sheet.rows.length || (sheet.kind === 'projects' && sheet.count !== result.projectCount) ||
      (!result.projectCount && sheet.count !== 0) || sheet.rows.some(row => !texts(row) || row.length !== sheet.columns.length))) {
    throw { code: 'IDENTITY_CHANGED' }
  }
  return result
}

export async function exportAnnualLedger(session: string, previewId: string, guard: HubWriteGuard) {
  const result = await invoke<{ saved: boolean; fileName: string }>('hub_annual_ledger_export', {
    version, session, input: { previewId }, guard,
  })
  if (result?.saved !== true || !xlsxName(result.fileName)) throw { code: 'REPORT_EXPORT_INCOMPLETE' }
  return result.fileName
}

export async function registerAnnualReview(session: string, input: AnnualReviewInput, guard: HubWriteGuard) {
  const result = await invoke<{ reviewId: string; commentId: string | null }>('hub_annual_review_register', { version, session, input, guard })
  if (!result || typeof result.reviewId !== 'string' || !result.reviewId ||
    (input.initialComment ? typeof result.commentId !== 'string' || !result.commentId : result.commentId !== null)) {
    throw { code: 'IDENTITY_CHANGED' }
  }
  return result
}
