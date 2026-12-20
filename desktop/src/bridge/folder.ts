import { invoke } from '@tauri-apps/api/core'

export type GitStatus = 'clean' | 'added' | 'modified' | 'untracked' | 'ignored' | 'unknown'
export type Repository = {
  kind: 'repository' | 'worktree' | 'unavailable'
  branch: string | null
  canAuthorize: boolean
  showIgnored: boolean
}

export type FolderPage = {
  identity?: 'pending' | 'readOnly'
  locatedName?: string
  tabId?: string
  layoutKey?: string
  showIgnored?: boolean
  git: Repository | null
  storageHint: 'private' | 'project'
  cursor: string
  breadcrumbs: string[]
  entries: {
    id: string
    name: string
    kind: 'folder' | 'file' | 'link' | 'other'
    gitStatus: GitStatus | null
    size: number | null
  }[]
  page: number
  hasNext: boolean
}
export type Action = 'previous' | 'next' | 'enter' | 'up' | 'refresh' | 'showIgnored' | 'hideIgnored'

export function pickFolder(session: string) {
  return invoke<FolderPage | null>('folder_pick', { session })
}
export function pickPrimaryRepository(session: string, worktreeCursor: string) {
  return invoke<FolderPage | null>('folder_pick', { session, worktreeCursor })
}
export function navigateFolder(session: string, cursor: string, action: Action, entry?: string) {
  return invoke<FolderPage>('folder_navigate', { session, cursor, action, entry })
}
export function closeFolder(session: string, cursor?: string) {
  return invoke<void>('folder_close', cursor ? { session, cursor } : { session })
}
