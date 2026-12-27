import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version, type HubWriteGuard } from './hub'

export type ProcessReportFormat = 'docx' | 'pdf'
type ProcessQuery = Omit<HubWriteGuard, 'operationId'> & {
  projectId: string; groupId: string; endId: string; cutoff: string
  includeReasons: boolean; includeRecipients: boolean; includeChanges: boolean; includePaths: boolean
}
export type ProcessPreview = {
  previewId: string; count: number; deliveryCount: number; lines: string[]; suggestedName: string
}

// 同一窗口只保留一张过程预览票据，返回版本组后也要等上一请求结束。
let reportRequest = Promise.resolve()
export function runProcessReportRequest<T>(work: () => Promise<T>) {
  const next = reportRequest.then(work)
  reportRequest = next.then(() => undefined, () => undefined)
  return next
}

export async function previewProcessReport(session: string, query: ProcessQuery) {
  const result = await invoke<ProcessPreview>('hub_process_report_preview', { version, session, query })
  if (!result || typeof result.previewId !== 'string' || !result.previewId || typeof result.suggestedName !== 'string' ||
    !Number.isSafeInteger(result.count) || result.count < 1 || !Number.isSafeInteger(result.deliveryCount) || result.deliveryCount < 0 ||
    !Array.isArray(result.lines) || result.lines.some(line => typeof line !== 'string')) throw { code: 'IDENTITY_CHANGED' }
  return result
}

export async function exportProcessReport(session: string, previewId: string, format: ProcessReportFormat, guard: HubWriteGuard) {
  const reply = await invoke<{ saved: boolean; fileName: string }>('hub_process_report_export', {
    version, session, input: { previewId, format }, guard,
  })
  if (reply?.saved !== true || typeof reply.fileName !== 'string' || /[/\\\u0000-\u001f]/.test(reply.fileName) ||
    !reply.fileName.toLowerCase().endsWith('.' + format)) throw { code: 'REPORT_EXPORT_INCOMPLETE' }
  return reply.fileName
}
