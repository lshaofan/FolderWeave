// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { UPDATE_AUTO_CHECK_STORAGE_KEY, UPDATE_SOURCE_STORAGE_KEY } from '../bridge/updater'
import { createDefaultHubState } from '../bridge/hub'
import { CLOSE_PROMPT_REMEMBERED_STORAGE_KEY } from '../bridge/windowControl'

const invokeMock = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
}))

import { HubShell } from './HubShell'

function renderShell(hostMode: string | null = null, rejectedCommand?: string) {
  const hubState = createDefaultHubState('ws-1')
  invokeMock.mockImplementation(async (cmd: string) => {
    if (cmd === rejectedCommand) throw new Error('无法访问 /private/config')
    if (cmd === 'updater_source_mode_read') return hostMode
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
    vi.useRealTimers()
    vi.unstubAllGlobals()
    window.localStorage.removeItem(UPDATE_SOURCE_STORAGE_KEY)
    window.localStorage.removeItem(UPDATE_AUTO_CHECK_STORAGE_KEY)
    vi.restoreAllMocks()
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

  it.each(['startup', 'other-window'])('纯离线不触发启动或周期更新检查 %s', async source => {
    vi.useFakeTimers()
    vi.stubGlobal('__TAURI_INTERNALS__', {})
    if (source === 'startup') localStorage.setItem(UPDATE_SOURCE_STORAGE_KEY, 'offline')
    await act(async () => { renderShell() })
    if (source === 'other-window') {
      localStorage.setItem(UPDATE_SOURCE_STORAGE_KEY, 'offline')
      fireEvent(window, new StorageEvent('storage', { key: UPDATE_SOURCE_STORAGE_KEY, newValue: 'offline' }))
    }
    await act(() => vi.advanceTimersByTimeAsync(4 * 60 * 60 * 1000))
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain('updater_check')
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain('updater_install')
    if (source === 'startup') {
      expect(invokeMock).toHaveBeenCalledWith('updater_source_mode_save', { mode: 'offline' })
    }
  })

  it('用户主动切入纯离线由宿主持久化并清缓存，不检查和安装', async () => {
    vi.stubGlobal('__TAURI_INTERNALS__', {})
    renderShell()
    await screen.findByLabelText('快速添加待办')
    fireEvent(window, new Event('folderweave-open-updater'))
    fireEvent.change(await screen.findByLabelText('更新源'), { target: { value: 'offline' } })
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith('updater_source_mode_save', { mode: 'offline' }))
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain('updater_check')
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain('updater_install')
  })

  it('纯离线宿主优先于旧窗口自动偏好，启动不覆盖宿主设置', async () => {
    vi.useFakeTimers()
    vi.stubGlobal('__TAURI_INTERNALS__', {})
    localStorage.setItem(UPDATE_SOURCE_STORAGE_KEY, 'auto')
    await act(async () => { renderShell('offline') })
    await act(() => vi.advanceTimersByTimeAsync(4 * 60 * 60 * 1000))
    expect(invokeMock).toHaveBeenCalledWith('updater_source_mode_read', undefined)
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain('updater_source_mode_save')
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain('updater_check')
  })

  it('无偏好时保留自动模式，工作台随空间重挂不重复启动检查', async () => {
    vi.useFakeTimers()
    vi.stubGlobal('__TAURI_INTERNALS__', {})
    localStorage.setItem(UPDATE_AUTO_CHECK_STORAGE_KEY, 'startup')
    await act(async () => { renderShell() })
    await act(() => vi.advanceTimersByTimeAsync(5100))
    expect(invokeMock).toHaveBeenCalledWith('updater_check', { mode: 'auto' })
    cleanup()
    await act(async () => { renderShell() })
    await act(() => vi.advanceTimersByTimeAsync(5100))
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === 'updater_check')).toHaveLength(1)
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain('updater_source_mode_save')
  })

  it.each(['updater_source_mode_read', 'updater_source_mode_save'])('宿主偏好 %s 失败时提示并保持离线', async command => {
    vi.stubGlobal('__TAURI_INTERNALS__', {})
    if (command === 'updater_source_mode_save') localStorage.setItem(UPDATE_SOURCE_STORAGE_KEY, 'offline')
    renderShell(null, command)
    await screen.findByLabelText('快速添加待办')
    fireEvent(window, new Event('folderweave-open-updater'))
    const warning = await screen.findByRole('alert')
    expect(warning.textContent).toContain(command.endsWith('save') ? '保存' : '读取')
    expect(warning.textContent).not.toContain('private')
    expect((screen.getByLabelText('更新源') as HTMLSelectElement).value).toBe('offline')
    expect(invokeMock.mock.calls.map(([cmd]) => cmd)).not.toContain('updater_check')
  })
})
