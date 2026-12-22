import { invoke } from '@tauri-apps/api/core'

export type UpdateSourceMode = 'auto' | 'cnb' | 'github' | 'offline'
export type UpdateAutoCheckInterval = 'off' | 'startup' | '1h' | '3h'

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
export const UPDATE_AUTO_CHECK_STORAGE_KEY = 'folderweave.updateAutoCheckInterval'

export const CNB_RELEASES_URL = 'https://cnb.cool/code-bird/FolderWeave/-/releases'
export const GITHUB_RELEASES_URL = 'https://github.com/lshaofan/FolderWeave/releases'

const VALID_MODES = new Set<UpdateSourceMode>(['auto', 'cnb', 'github', 'offline'])
const VALID_INTERVALS = new Set<UpdateAutoCheckInterval>(['off', 'startup', '1h', '3h'])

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
    window.dispatchEvent(new Event('folderweave-updater-settings-changed'))
  } catch {
    // 忽略受限存储环境错误
  }
}

export function loadSavedAutoCheckInterval(): UpdateAutoCheckInterval {
  try {
    const raw = window.localStorage.getItem(UPDATE_AUTO_CHECK_STORAGE_KEY)
    if (raw && VALID_INTERVALS.has(raw as UpdateAutoCheckInterval)) {
      return raw as UpdateAutoCheckInterval
    }
  } catch {
    // 无 localStorage 环境回退默认每 3 小时检查
  }
  return '3h'
}

export function saveAutoCheckInterval(interval: UpdateAutoCheckInterval): void {
  try {
    window.localStorage.setItem(UPDATE_AUTO_CHECK_STORAGE_KEY, interval)
    window.dispatchEvent(new Event('folderweave-updater-settings-changed'))
  } catch {
    // 忽略受限存储环境错误
  }
}

export function autoCheckIntervalMs(interval: UpdateAutoCheckInterval): number | null {
  if (interval === '1h') return 60 * 60 * 1000
  if (interval === '3h') return 3 * 60 * 60 * 1000
  return null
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
