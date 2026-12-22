import { invoke } from '@tauri-apps/api/core'

export const CLOSE_PROMPT_REMEMBERED_STORAGE_KEY = 'folderweave.closePromptRemembered'

type Transport = (command: string, args?: Record<string, unknown>) => Promise<unknown>

export function loadClosePromptRemembered(): boolean {
  try {
    return window.localStorage.getItem(CLOSE_PROMPT_REMEMBERED_STORAGE_KEY) === 'true'
  } catch {
    return false
  }
}

export function saveClosePromptRemembered(remembered: boolean): void {
  try {
    window.localStorage.setItem(
      CLOSE_PROMPT_REMEMBERED_STORAGE_KEY,
      remembered ? 'true' : 'false',
    )
    window.dispatchEvent(new Event('folderweave-close-pref-changed'))
  } catch {
    // 忽略受限存储环境错误
  }
}

export async function windowHideToTray(send: Transport = invoke): Promise<void> {
  await send('window_hide_to_tray')
}

export async function appQuitNow(send: Transport = invoke): Promise<void> {
  await send('app_quit_now')
}
