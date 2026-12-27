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

// 同一 WebView 切换工作空间会重挂整个 Start。更新偏好与首次检查归应用窗口所有。
let nativeMode: UpdateSourceMode | null | undefined
let modeGeneration = 0
let savingMode = false
let modeWriteFailed = false
let syncFailure: 'read' | 'mode' | null = null
let intervalWriteFailed = false
let startupChecked = false

export function updatePreferenceError(): 'read' | 'mode' | 'interval' | null {
  if (modeWriteFailed) return 'mode'
  return syncFailure ?? (intervalWriteFailed ? 'interval' : null)
}

function cancelPendingUpdate() {
  if ('__TAURI_INTERNALS__' in window) {
    void invoke<void>('updater_clear_pending').catch(() => { /* 继续在前端阻止更新 */ })
  }
}

export function claimStartupCheck(): boolean {
  if (startupChecked) return false
  startupChecked = true
  return true
}

function settingsChanged() {
  window.dispatchEvent(new Event('folderweave-updater-settings-changed'))
}

export function subscribeUpdateSettings(changed: () => void): () => void {
  const onStorage = (event: StorageEvent) => {
    if (event.key === UPDATE_SOURCE_STORAGE_KEY || event.key === UPDATE_AUTO_CHECK_STORAGE_KEY || event.key === null) changed()
  }
  window.addEventListener('storage', onStorage)
  window.addEventListener('folderweave-updater-settings-changed', changed)
  return () => {
    window.removeEventListener('storage', onStorage)
    window.removeEventListener('folderweave-updater-settings-changed', changed)
  }
}

function localMode(): UpdateSourceMode | null {
  const raw = window.localStorage.getItem(UPDATE_SOURCE_STORAGE_KEY)
  if (raw === null) return null
  if (!VALID_MODES.has(raw as UpdateSourceMode)) throw new Error('Invalid update source')
  return raw as UpdateSourceMode
}

export function loadSavedUpdateSourceMode(): UpdateSourceMode {
  if (savingMode || modeWriteFailed) return 'offline'
  try {
    const local = localMode()
    if (local === 'offline') return 'offline'
    if ('__TAURI_INTERNALS__' in window) {
      if (nativeMode === undefined) return 'offline'
      return nativeMode ?? local ?? 'auto'
    }
    return local ?? 'auto'
  } catch {
    return 'offline'
  }
}

export async function syncUpdateSourceMode(): Promise<void> {
  if (!('__TAURI_INTERNALS__' in window) || savingMode) return
  const generation = ++modeGeneration
  let migrating = false
  nativeMode = undefined
  try {
    const mode = await invoke<UpdateSourceMode | null>('updater_source_mode_read')
    if (generation !== modeGeneration) return
    if (mode !== null && !VALID_MODES.has(mode)) throw new Error('Invalid update source')
    // 旧版只存于 WebView。启动时仅迁移禁网偏好，联网只能由用户明确选择。
    if (localMode() === 'offline' && mode !== 'offline') {
      migrating = true
      await invoke<void>('updater_source_mode_save', { mode: 'offline' })
      if (generation !== modeGeneration) return
      nativeMode = 'offline'
    } else {
      nativeMode = mode
    }
    syncFailure = null
  } catch {
    if (generation !== modeGeneration) return
    nativeMode = 'offline'
    syncFailure = migrating ? 'mode' : 'read'
    cancelPendingUpdate()
  } finally {
    if (generation === modeGeneration) settingsChanged()
  }
}

export async function saveUpdateSourceMode(mode: UpdateSourceMode): Promise<boolean> {
  if (savingMode) return false
  ++modeGeneration
  savingMode = true
  settingsChanged()
  try {
    // 选择禁网时即使本地存储写失败也告知宿主，防止旧窗口和重启后恢复联网。
    if (mode === 'offline' && '__TAURI_INTERNALS__' in window) {
      try {
        window.localStorage.setItem(UPDATE_SOURCE_STORAGE_KEY, mode)
      } finally {
        await invoke<void>('updater_source_mode_save', { mode })
      }
    } else {
      window.localStorage.setItem(UPDATE_SOURCE_STORAGE_KEY, mode)
      if ('__TAURI_INTERNALS__' in window) await invoke<void>('updater_source_mode_save', { mode })
    }
    nativeMode = mode
    syncFailure = null
    modeWriteFailed = false
    return true
  } catch {
    modeWriteFailed = true
    nativeMode = 'offline'
    cancelPendingUpdate()
    try { window.localStorage.setItem(UPDATE_SOURCE_STORAGE_KEY, 'offline') } catch { /* 当前窗口仍保持离线 */ }
    return false
  } finally {
    savingMode = false
    settingsChanged()
  }
}

export function loadSavedAutoCheckInterval(): UpdateAutoCheckInterval {
  if (intervalWriteFailed) return 'off'
  try {
    const raw = window.localStorage.getItem(UPDATE_AUTO_CHECK_STORAGE_KEY)
    if (raw === null) return '3h'
    return VALID_INTERVALS.has(raw as UpdateAutoCheckInterval) ? raw as UpdateAutoCheckInterval : 'off'
  } catch {
    return 'off'
  }
}

export function saveAutoCheckInterval(interval: UpdateAutoCheckInterval): boolean {
  try {
    window.localStorage.setItem(UPDATE_AUTO_CHECK_STORAGE_KEY, interval)
    intervalWriteFailed = false
  } catch {
    intervalWriteFailed = true
  }
  settingsChanged()
  return !intervalWriteFailed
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
  if (mode === 'offline' || loadSavedUpdateSourceMode() === 'offline') throw { code: 'OFFLINE' }
  return (await send('updater_check', { mode })) as UpdateCheckResult
}

export async function updaterInstall(mode: UpdateSourceMode, send: Transport = invoke): Promise<UpdateInstallResult> {
  if (mode === 'offline' || loadSavedUpdateSourceMode() === 'offline') throw { code: 'OFFLINE' }
  return (await send('updater_install', { mode })) as UpdateInstallResult
}

export async function updaterRelaunch(send: Transport = invoke): Promise<void> {
  await send('updater_relaunch')
}
