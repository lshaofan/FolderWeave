// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createDefaultHubState } from '../bridge/hub'
import { CLOSE_PROMPT_REMEMBERED_STORAGE_KEY } from '../bridge/windowControl'

const invokeMock = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
}))

import { HubShell } from './HubShell'

function renderShell() {
  const hubState = createDefaultHubState('ws-1')
  invokeMock.mockImplementation(async (cmd: string) => {
    if (cmd === 'hub_state_read') return hubState
    if (cmd === 'hub_prefs_save') return hubState
    return undefined
  })
  return render(
    <HubShell
      host={{
        version: '0.1.0',
        protocol: 1,
        capabilities: ['rename'],
      }}
      workspace={{
        session: 'sess-1',
        activeId: 'ws-1',
        mode: 'organize',
        spaces: [{ id: 'ws-1', name: '默认工作空间' }],
      }}
      language="zh"
      restoreFocus={false}
      themePrefs={{
        activeTheme: 'su_bai',
        followSystem: false,
        density: 'comfortable',
        highContrast: false,
        reducedMotion: false,
        installedThemeName: null,
      }}
      onThemeChange={vi.fn()}
      onWorkspaceChange={vi.fn()}
      onToggleLanguage={vi.fn()}
      onExpired={vi.fn()}
      onOpenFolderPage={vi.fn()}
      onOpenLegacySuite={vi.fn()}
      onOpenSpaceFile={vi.fn()}
    />,
  )
}

describe('系统托盘首次关闭询问与外置软件更新入口', () => {
  beforeEach(() => {
    invokeMock.mockReset()
    window.localStorage.removeItem(CLOSE_PROMPT_REMEMBERED_STORAGE_KEY)
  })

  afterEach(() => {
    cleanup()
  })

  it('首次点击关闭弹窗询问并默认最小化到托盘，记住后再次关闭不再弹窗直接隐藏', async () => {
    renderShell()
    await waitFor(() => {
      expect(screen.getByText('v0.1.0')).toBeTruthy()
    })

    // 首次关闭：弹出确认框
    fireEvent(window, new Event('folderweave-window-close-requested'))
    await waitFor(() => {
      expect(screen.getByRole('dialog')).toBeTruthy()
    })
    expect(screen.getByText('最小化到系统托盘（推荐）')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: '确定' }))
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith('window_hide_to_tray', undefined)
    })
    expect(window.localStorage.getItem(CLOSE_PROMPT_REMEMBERED_STORAGE_KEY)).toBe('true')
    expect(screen.queryByRole('dialog')).toBeNull()

    // 第二次关闭：不再弹窗，直接隐藏到系统托盘
    invokeMock.mockClear()
    fireEvent(window, new Event('folderweave-window-close-requested'))
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith('window_hide_to_tray', undefined)
    })
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('侧边栏底部版本入口与托盘检查更新事件均可直达独立软件更新页', async () => {
    renderShell()
    await waitFor(() => {
      expect(screen.getByText('v0.1.0')).toBeTruthy()
    })

    // 点击侧边栏底部版本入口
    fireEvent.click(screen.getByRole('button', { name: /v0\.1\.0/ }))
    await waitFor(() => {
      expect(screen.getByLabelText('自动检查频率')).toBeTruthy()
    })

    // 切回工作台后再由托盘事件唤起更新页
    fireEvent.click(screen.getByRole('button', { name: '工作台' }))
    fireEvent(window, new Event('folderweave-open-updater'))
    await waitFor(() => {
      expect(screen.getByLabelText('自动检查频率')).toBeTruthy()
    })
  })
})
