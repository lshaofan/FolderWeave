import { invoke } from '@tauri-apps/api/core'
import type { FolderPage } from './folder'

export type FileInfo = { kind: 'file'; name: string; size: number | null }
export type FileLocation = { name: string; location: string[] }
export type FilePage = FileInfo & FileLocation

export type Layout = {
  directoryWidth: number
  detailWidth: number
  collapsed: boolean
  bottom: 'fixed' | 'auto'
  split: 'off' | 'horizontal' | 'vertical'
}

export type WindowInitial = { page: FolderPage; tab: FilePage | null }

export function initialWindow(session: string) {
  return invoke<WindowInitial | null>('window_initial', { session })
}

export function detachWindow(session: string, cursor: string, tab: FilePage | null) {
  return invoke<void>('window_detach', { session, cursor, tab })
}

type LayoutRevision = { revision: string }
type LayoutView = LayoutRevision & { layout: Layout | null }
const maxRevision = 18446744073709551615n

function isRevision(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= 20 &&
    !/[^0-9]/.test(value) && (value.length === 1 || value[0] !== '0') && BigInt(value) <= maxRevision
}

function checkRevision(value: unknown) {
  if (!value || typeof value !== 'object' || !('revision' in value) || !isRevision(value.revision)) {
    throw new Error('INVALID_LAYOUT_REVISION')
  }
}

export async function getLayout(session: string, cursor: string) {
  const reply = await invoke<LayoutView>('layout_current', { session, cursor })
  checkRevision(reply)
  return reply
}

export async function saveLayout(session: string, cursor: string, expectedRevision: string, layout: Layout) {
  if (!isRevision(expectedRevision)) throw new Error('INVALID_LAYOUT_REVISION')
  const reply = await invoke<LayoutRevision>('layout_save', { session, cursor, expectedRevision, layout })
  checkRevision(reply)
  return reply
}

export function restoreFolder(session: string, cursor: string, location: string[], name?: string) {
  return invoke<FolderPage>('layout_restore', { session, cursor, location, ...(name ? {name} : {}) })
}

export function resolveFile(session: string, cursor: string, file: FileLocation) {
  return invoke<FileInfo | null>('layout_resolve', { session, cursor, location: file.location, name: file.name })
}

export function setWindowDirty(session: string, dirty: boolean) {
  return invoke<void>('window_dirty', { session, dirty })
}
