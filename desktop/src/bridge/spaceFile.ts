import { invoke } from '@tauri-apps/api/core'
import type { FolderPage } from './folder'
import type { Layout } from './layout'

export type SpaceView = {
  id: string
  roots: { id: string; label: string; linkedTo: string | null; page: FolderPage | null; layout: Layout | null }[]
}

export type SaveRoot = { cursor: string; linkedTo: number | null }

export function openSpaceFile(session: string) {
  return invoke<SpaceView | null>('space_file_open', { session })
}

export function saveSpaceFile(session: string, roots: SaveRoot[]) {
  return invoke<SpaceView | null>('space_file_save', { session, roots })
}

export function reconnectSpaceRoot(session: string, documentId: string, rootId: string) {
  return invoke<SpaceView | null>('space_file_reconnect', { session, documentId, rootId })
}

export function pendingSpaceFile(session: string) {
  return invoke<SpaceView | null>('space_file_pending', { session })
}

export function listenForSpaceFile(queued: () => void) {
  window.addEventListener('folderweave-open', queued)
  return () => window.removeEventListener('folderweave-open', queued)
}
