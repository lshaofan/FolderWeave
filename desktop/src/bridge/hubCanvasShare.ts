import { invoke } from '@tauri-apps/api/core'
import { HUB_PROTOCOL_VERSION as version, type HubWriteGuard } from './hub'

export type CanvasShareScope = 'all' | 'branch' | 'selection'
export type CanvasShareQuery = Omit<HubWriteGuard, 'operationId'> & {
  projectId: string
  scope: CanvasShareScope
  keys: string[]
  visibleKeys: string[]
  excludeKeys: string[]
  maskKeys: string[]
}
export type ShareNode = {
  sourceKey: string
  id: string
  parentId: string | null
  kind: string
  title: string
  content: string
  masked: boolean
}
export type SharePreview = {
  previewId: string
  suggestedName: string
  canExport: boolean
  nodes: ShareNode[]
  links: { fromId: string; toId: string; label: string }[]
  exclusions: { reason: string; count: number }[]
  warnings: string[]
}

// 同一 WebView 的预览和另存共用宿主票据，跨页面卸载也要等旧请求完成。
let shareRequest: Promise<void> = Promise.resolve()
export function runCanvasShareRequest<T>(work: () => Promise<T>): Promise<T> {
  const request = shareRequest.then(work)
  shareRequest = request.then(() => undefined, () => undefined)
  return request
}

export async function previewCanvasShare(session: string, query: CanvasShareQuery) {
  const reply = await invoke<SharePreview>('hub_canvas_share_preview', { version, session, query })
  if (!reply?.previewId || !Array.isArray(reply.nodes) || !Array.isArray(reply.links) ||
    !Array.isArray(reply.exclusions) || !Array.isArray(reply.warnings) ||
    typeof reply.suggestedName !== 'string' || reply.canExport !== (reply.nodes.length > 0))
    throw { code: 'IDENTITY_CHANGED' }
  const ids = new Set(reply.nodes.map(node => node.id))
  if (ids.size !== reply.nodes.length || new Set(reply.nodes.map(node => node.sourceKey)).size !== ids.size ||
    reply.nodes.some(node => !node.id || typeof node.sourceKey !== 'string' || typeof node.title !== 'string' ||
      typeof node.content !== 'string' || typeof node.masked !== 'boolean' || (node.masked && node.content !== '') ||
      (node.parentId !== null && !ids.has(node.parentId))) ||
    reply.links.some(link => !ids.has(link.fromId) || !ids.has(link.toId) || typeof link.label !== 'string'))
    throw { code: 'IDENTITY_CHANGED' }
  return reply
}

export async function exportCanvasShare(session: string, previewId: string, guard: HubWriteGuard) {
  const reply = await invoke<{ saved: boolean; fileName: string }>('hub_canvas_share_export',
    { version, session, input: { previewId }, guard })
  if (reply?.saved !== true || typeof reply.fileName !== 'string' || !/^[^/\\]+\.html?$/i.test(reply.fileName))
    throw { code: 'IDENTITY_CHANGED' }
  return reply.fileName
}
