import { invoke } from '@tauri-apps/api/core'

export type UpdateSourceMode = 'auto' | 'cnb' | 'github' | 'offline'

export type UpdaterSourceInfo = {
  id: 'cnb' | 'github'
  label: string
  manifestUrl: string
}

export type UpdaterConfigView = {
  currentVersion: string
  autoCheckOnStartup: boolean
  signatureVerified: boolean
  sources: UpdaterSourceInfo[]
}

export type UpdateCheckResult = {
  status: 'up_to_date' | 'update_available' | 'offline_blocked'
  currentVersion: string
  latestVersion: string | null
  notes: string | null
  pubDate: string | null
  resolvedSource: 'cnb' | 'github' | null
  fallbackUsed: boolean
  attemptedSources: Array<'cnb' | 'github'>
}

export type UpdateInstallResult = {
  installedVersion: string
  restartRequired: boolean
}

export type UpdateProgressDetail = {
  stage: 'downloading' | 'installing'
  downloaded?: number
  total?: number | null
}

export const UPDATE_SOURCE_STORAGE_KEY = 'folderweave.updateSourceMode'

export const CNB_RELEASES_URL = 'https://cnb.cool/code-bird/FolderWeave/-/releases'
export const GITHUB_RELEASES_URL = 'https://github.com/lshaofan/FolderWeave/releases'

const VALID_MODES = new Set<UpdateSourceMode>(['auto', 'cnb', 'github', 'offline'])

export function loadSavedUpdateSourceMode(): UpdateSourceMode {
  try {
    const raw = window.localStorage.getItem(UPDATE_SOURCE_STORAGE_KEY)
    if (raw && VALID_MODES.has(raw as UpdateSourceMode)) {
      return raw as UpdateSourceMode
    }
  } catch {
    // 无 localStorage 环境回退默认自动双源
  }
  return 'auto'
}

export function saveUpdateSourceMode(mode: UpdateSourceMode): void {
  try {
    window.localStorage.setItem(UPDATE_SOURCE_STORAGE_KEY, mode)
  } catch {
    // 忽略受限存储环境错误
  }
}

type Transport = (command: string, args?: Record<string, unknown>) => Promise<unknown>

export async function updaterGetConfig(send: Transport = invoke): Promise<UpdaterConfigView> {
  return (await send('updater_config')) as UpdaterConfigView
}

export async function updaterCheck(
  mode: UpdateSourceMode,
  send: Transport = invoke,
): Promise<UpdateCheckResult> {
  return (await send('updater_check', { mode })) as UpdateCheckResult
}

export async function updaterInstall(send: Transport = invoke): Promise<UpdateInstallResult> {
  return (await send('updater_install')) as UpdateInstallResult
}

export async function updaterRelaunch(send: Transport = invoke): Promise<void> {
  await send('updater_relaunch')
}
