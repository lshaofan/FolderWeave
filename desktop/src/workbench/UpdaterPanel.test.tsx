// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  UPDATE_AUTO_CHECK_STORAGE_KEY,
  UPDATE_SOURCE_STORAGE_KEY,
} from '../bridge/updater'
import { UpdaterPanel } from './UpdaterPanel'

describe('UpdaterPanel', () => {
  beforeEach(() => {
    window.localStorage.removeItem(UPDATE_SOURCE_STORAGE_KEY)
    window.localStorage.removeItem(UPDATE_AUTO_CHECK_STORAGE_KEY)
  })

  afterEach(() => {
    cleanup()
  })

  it('挂载时不主动联网检查，手动点击后按 CNB 优先完成发现、安装与重启', async () => {
    const checkUpdate = vi.fn().mockResolvedValue({
      status: 'update_available',
      currentVersion: '0.1.0-alpha.1',
      latestVersion: '0.1.0-alpha.2',
      notes: '修复拖拽安装 DMG 与双源更新',
      pubDate: '2026-12-23T00:00:00Z',
      resolvedSource: 'cnb',
      fallbackUsed: false,
      attemptedSources: ['cnb'],
    })
    const installUpdate = vi.fn().mockResolvedValue({
      installedVersion: '0.1.0-alpha.2',
      restartRequired: true,
    })
    const relaunchApp = vi.fn().mockResolvedValue(undefined)

    render(
      <UpdaterPanel
        language="zh"
        currentVersion="0.1.0-alpha.1"
        checkUpdate={checkUpdate}
        installUpdate={installUpdate}
        relaunchApp={relaunchApp}
      />,
    )

    expect(checkUpdate).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: '检查更新' }))
    await waitFor(() => {
      expect(screen.getByText('发现新版本 v0.1.0-alpha.2')).toBeTruthy()
    })
    expect(checkUpdate).toHaveBeenCalledWith('auto')
    expect(screen.getByText('CNB 国内高速源')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: '下载并安装' }))
    await waitFor(() => {
      expect(screen.getByRole('button', { name: '立即重启应用' })).toBeTruthy()
    })
    expect(installUpdate).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: '立即重启应用' }))
    await waitFor(() => {
      expect(relaunchApp).toHaveBeenCalledTimes(1)
    })
  })

  it('CNB 失败回退 GitHub 时显示自动回退标记，切换离线模式禁止检查并持久化', async () => {
    const checkUpdate = vi.fn().mockResolvedValue({
      status: 'up_to_date',
      currentVersion: '0.1.0-alpha.2',
      latestVersion: null,
      notes: null,
      pubDate: null,
      resolvedSource: 'github',
      fallbackUsed: true,
      attemptedSources: ['cnb', 'github'],
    })

    render(
      <UpdaterPanel
        language="zh"
        currentVersion="0.1.0-alpha.2"
        checkUpdate={checkUpdate}
      />,
    )

    fireEvent.click(screen.getByRole('button', { name: '检查更新' }))
    await waitFor(() => {
      expect(screen.getByText(/已是最新版本 v0\.1\.0-alpha\.2.*GitHub 国际源.*已自动回退/)).toBeTruthy()
    })

    const select = screen.getByLabelText('更新源')
    fireEvent.change(select, { target: { value: 'offline' } })
    expect(window.localStorage.getItem(UPDATE_SOURCE_STORAGE_KEY)).toBe('offline')
    expect((screen.getByRole('button', { name: '检查更新' }) as HTMLButtonElement).disabled).toBe(true)
    expect(screen.getByText(/纯离线模式/)).toBeTruthy()
  })

  it('双源均不可达时清晰展示错误信息与手动下载地址', async () => {
    const checkUpdate = vi.fn().mockRejectedValue('检查更新失败：CNB 超时；GitHub 超时')

    render(
      <UpdaterPanel
        language="zh"
        currentVersion="0.1.0-alpha.1"
        checkUpdate={checkUpdate}
      />,
    )

    fireEvent.click(screen.getByRole('button', { name: '检查更新' }))
    await waitFor(() => {
      expect(screen.getByRole('alert')).toBeTruthy()
    })
    expect(screen.getByText(/检查更新失败/)).toBeTruthy()
    expect(screen.getByText(/cnb\.cool\/code-bird\/FolderWeave/)).toBeTruthy()
  })

  it('支持切换每 1 小时 / 每 3 小时 / 启动时 / 仅手动自动检查频率，并直接展示后台已发现的新版本', () => {
    render(
      <UpdaterPanel
        language="zh"
        currentVersion="0.1.0"
        detectedUpdate={{
          status: 'update_available',
          currentVersion: '0.1.0',
          latestVersion: '0.1.1',
          notes: '支持系统托盘与自动检查提醒',
          pubDate: '2026-12-23T03:00:00Z',
          resolvedSource: 'cnb',
          fallbackUsed: false,
          attemptedSources: ['cnb'],
        }}
      />,
    )

    expect(screen.getByText('发现新版本 v0.1.1')).toBeTruthy()
    const intervalSelect = screen.getByLabelText('自动检查频率') as HTMLSelectElement
    expect(intervalSelect.value).toBe('3h')

    fireEvent.change(intervalSelect, { target: { value: '1h' } })
    expect(window.localStorage.getItem(UPDATE_AUTO_CHECK_STORAGE_KEY)).toBe('1h')

    fireEvent.change(intervalSelect, { target: { value: 'off' } })
    expect(window.localStorage.getItem(UPDATE_AUTO_CHECK_STORAGE_KEY)).toBe('off')
  })
})
