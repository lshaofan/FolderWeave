import { invoke } from '@tauri-apps/api/core'

export const overviewModes = ['mindMap', 'tree', 'thumbnails', 'list', 'timeline'] as const
export type OverviewMode = typeof overviewModes[number]
export type Canvas = { id: string; name: string }
export type OverviewState = {
  version: 1
  revision: string
  projectId: string | null
  canCreate: boolean
  defaultView: OverviewMode
  remembered: OverviewMode | null
  canvasId: string | null
  canvases: Canvas[]
}
export type OverviewAction =
  | { kind: 'select' | 'default'; view: OverviewMode }
  | { kind: 'reset' }
  | { kind: 'canvas'; id: string }

export function readOverview(session: string, cursor: string) {
  return invoke<OverviewState>('overview_current', { version:1, session, cursor })
}

export function updateOverview(session: string, cursor: string, revision: string, action: OverviewAction) {
  return invoke<OverviewState>('overview_update', { session, cursor, edit: { version: 1, revision, ...action } })
}

export function createCanvas(session: string, cursor: string, revision: string, name: string, generation: string | null) {
  return invoke<OverviewState>('overview_create', { version:1, session, cursor, revision, name, generation })
}

export function readThumbnail(session: string, cursor: string, recordId: string, revision: string) {
  return invoke<string | null>('overview_thumbnail', { version:1, session, cursor, recordId, revision })
}
