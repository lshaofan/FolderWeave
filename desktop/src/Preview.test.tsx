// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../tests/preview-upgrade-v1.json'
import {
  clearPreviewCache,
  formatCopyTarget,
  listPreviewComponents,
  readPreviewCacheStatus,
  readPreviewPrefs,
  savePreviewPrefs,
  type PreviewCacheStatus,
  type PreviewComponentList,
  type PreviewPrefs,
} from './bridge/preview'
import { applyProjectUpgrade, readUpgradePlan, type UpgradePlan } from './bridge/upgrade'
import {
  PreviewSettingsPanel,
  PreviewShell,
  UpgradePanel,
  type PreviewFileItem,
} from './PreviewWorkspace'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const host = vi.mocked(invoke)

const sampleFile: PreviewFileItem = {
  recordId: 'rec-pdf-01',
  fileName: '施工总平面.pdf',
  relativePath: '图纸/施工总平面.pdf',
  extension: 'pdf',
  available: true,
}

const compareFile: PreviewFileItem = {
  recordId: 'rec-dwg-02',
  fileName: '结构平面.dwg',
  relativePath: '图纸/结构平面.dwg',
  extension: 'dwg',
  available: true,
}

function mockClipboard(writeText = vi.fn().mockResolvedValue(undefined)) {
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText },
  })
  return writeText
}

afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})

describe('preview and upgrade bridge contracts (v1)', () => {
  it('matches tests/preview-upgrade-v1.json for all preview and upgrade commands', async () => {
    const clearedCache: PreviewCacheStatus = {
      ...(fixture.cacheStatus as PreviewCacheStatus),
      usedBytes: 0,
      entryCount: 0,
    }
    const upgradedPlan: UpgradePlan = {
      ...(fixture.upgradePlan as UpgradePlan),
      currentVersion: 1,
      needsUpgrade: false,
      canUpgrade: false,
      steps: [],
      requiredBytes: 0,
      autoBackupEnabled: false,
    }

    host.mockImplementation(async (command, args) => {
      if (command === 'preview_prefs_read') return fixture.previewPrefs
      if (command === 'preview_prefs_save') return fixture.previewPrefs
      if (command === 'preview_components_list') return fixture.componentList
      if (command === 'preview_cache_status') return fixture.cacheStatus
      if (command === 'preview_cache_clear') return clearedCache
      if (command === 'preview_copy_target') {
        const { kind } = args as { kind: 'fileName' | 'relativePath' | 'fullPath' }
        if (kind === 'fullPath') return { version: 1, kind, value: '', copied: true }
        const values = {
          fileName: '施工总平面.pdf',
          relativePath: '图纸/施工总平面.pdf',
        }
        return { version: 1, kind, value: values[kind] }
      }
      if (command === 'upgrade_plan') return fixture.upgradePlan
      if (command === 'upgrade_apply') return upgradedPlan
      throw new Error(`unexpected command ${String(command)}`)
    })

    const prefs = await readPreviewPrefs('sess-1')
    expect(prefs).toEqual(fixture.previewPrefs)
    expect(host).toHaveBeenCalledWith('preview_prefs_read', { version: 1, session: 'sess-1' })

    const saved = await savePreviewPrefs('sess-1', {
      defaultMode: 'side',
      formatBehaviors: fixture.previewPrefs.formatBehaviors as PreviewPrefs['formatBehaviors'],
    })
    expect(saved).toEqual(fixture.previewPrefs)
    expect(host).toHaveBeenCalledWith('preview_prefs_save', {
      session: 'sess-1',
      prefs: fixture.previewPrefs,
    })

    const components = await listPreviewComponents('sess-1')
    expect(components).toEqual(fixture.componentList)
    expect(host).toHaveBeenCalledWith('preview_components_list', { version: 1, session: 'sess-1' })

    const cacheStatus = await readPreviewCacheStatus('sess-1')
    expect(cacheStatus).toEqual(fixture.cacheStatus)
    expect(host).toHaveBeenCalledWith('preview_cache_status', { version: 1, session: 'sess-1' })

    const cleared = await clearPreviewCache('sess-1')
    expect(cleared).toEqual(clearedCache)
    expect(host).toHaveBeenCalledWith('preview_cache_clear', { version: 1, session: 'sess-1' })

    const copyName = await formatCopyTarget('sess-1', 'cur-1', 'rec-pdf-01', 'fileName')
    expect(copyName).toEqual({ version: 1, kind: 'fileName', value: '施工总平面.pdf' })
    expect(host).toHaveBeenCalledWith('preview_copy_target', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      recordId: 'rec-pdf-01',
      kind: 'fileName',
    })

    const copyRel = await formatCopyTarget('sess-1', 'cur-1', 'rec-pdf-01', 'relativePath')
    expect(copyRel.value).toBe('图纸/施工总平面.pdf')

    const copyFull = await formatCopyTarget('sess-1', 'cur-1', 'rec-pdf-01', 'fullPath')
    expect(copyFull).toEqual({ version: 1, kind: 'fullPath', value: '', copied: true })

    const plan = await readUpgradePlan('sess-1', 'cur-1')
    expect(plan).toEqual(fixture.upgradePlan)
    expect(host).toHaveBeenCalledWith('upgrade_plan', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
    })

    const applied = await applyProjectUpgrade('sess-1', 'cur-1', 0)
    expect(applied).toEqual(upgradedPlan)
    expect(host).toHaveBeenCalledWith('upgrade_apply', {
      version: 1,
      session: 'sess-1',
      cursor: 'cur-1',
      expectedVersion: 0,
    })
  })

  it('rejects version 2 responses with UNSUPPORTED_VERSION across all preview and upgrade bridges', async () => {
    host.mockResolvedValueOnce({ ...fixture.previewPrefs, version: 2 })
    await expect(readPreviewPrefs('sess-1')).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })

    host.mockResolvedValueOnce({ ...fixture.previewPrefs, version: 2 })
    await expect(
      savePreviewPrefs('sess-1', { defaultMode: 'side', formatBehaviors: {} }),
    ).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })

    host.mockResolvedValueOnce({ ...fixture.componentList, version: 2 })
    await expect(listPreviewComponents('sess-1')).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })

    host.mockResolvedValueOnce({ ...fixture.cacheStatus, version: 2 })
    await expect(readPreviewCacheStatus('sess-1')).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })

    host.mockResolvedValueOnce({ ...fixture.cacheStatus, version: 2 })
    await expect(clearPreviewCache('sess-1')).rejects.toEqual({ code: 'UNSUPPORTED_VERSION' })

    host.mockResolvedValueOnce({ version: 2, kind: 'fileName', value: 'x.pdf' })
    await expect(formatCopyTarget('sess-1', 'cur-1', 'rec-1', 'fileName')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })

    host.mockResolvedValueOnce({ ...fixture.upgradePlan, version: 2 })
    await expect(readUpgradePlan('sess-1', 'cur-1')).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })

    host.mockResolvedValueOnce({ ...fixture.upgradePlan, version: 2 })
    await expect(applyProjectUpgrade('sess-1', 'cur-1', 0)).rejects.toEqual({
      code: 'UNSUPPORTED_VERSION',
    })
  })
})

describe('PreviewShell (D02)', () => {
  it('switches among side, fullscreen, window, and split modes and supports Esc exit', async () => {
    host.mockResolvedValueOnce(fixture.previewPrefs)
    const onModeChange = vi.fn()
    const onClose = vi.fn()

    const { container } = render(
      <PreviewShell
        session="sess-1"
        cursor="cur-1"
        language="zh"
        file={sampleFile}
        compareFile={compareFile}
        onModeChange={onModeChange}
        onClose={onClose}
      />,
    )

    const shell = container.querySelector('.preview-shell') as HTMLElement
    expect(shell.dataset.mode).toBe('side')

    fireEvent.click(screen.getByRole('button', { name: '全屏' }))
    expect(shell.dataset.mode).toBe('fullscreen')
    expect(screen.getByRole('button', { name: '全屏' }).getAttribute('aria-pressed')).toBe('true')
    expect(onModeChange).toHaveBeenLastCalledWith('fullscreen')

    fireEvent.click(screen.getByRole('button', { name: '独窗' }))
    expect(shell.dataset.mode).toBe('window')
    expect(onModeChange).toHaveBeenLastCalledWith('window')

    fireEvent.click(screen.getByRole('button', { name: '双栏并排' }))
    expect(shell.dataset.mode).toBe('split')
    expect(screen.getByText('对照栏')).toBeTruthy()
    expect(screen.getAllByText('结构平面.dwg').length).toBeGreaterThan(0)

    // Esc exits split back to side
    fireEvent.keyDown(shell, { key: 'Escape' })
    expect(shell.dataset.mode).toBe('side')
    expect(onClose).not.toHaveBeenCalled()

    // Esc in side triggers onClose
    fireEvent.keyDown(shell, { key: 'Escape' })
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('saves per-format open preferences and shows FolderWeave-only scope notice', async () => {
    const updatedPrefs: PreviewPrefs = {
      version: 1,
      defaultMode: 'split',
      formatBehaviors: {
        pdf: { kind: 'localApp', appPath: '/Applications/Preview.app' },
        dwg: { kind: 'askEachTime' },
        docx: { kind: 'systemDefault' },
      },
    }
    host.mockImplementation(async command => {
      if (command === 'preview_prefs_read') return fixture.previewPrefs
      if (command === 'preview_prefs_save') return updatedPrefs
      throw new Error(`unexpected command ${String(command)}`)
    })

    render(
      <PreviewShell session="sess-1" cursor="cur-1" language="zh" file={sampleFile} />,
    )

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('preview_prefs_read', { version: 1, session: 'sess-1' })
    })

    expect(screen.getByText('偏好仅影响织档内部打开方式，不修改系统默认关联。')).toBeTruthy()

    fireEvent.change(screen.getByLabelText('默认预览模式'), { target: { value: 'split' } })
    fireEvent.change(screen.getByLabelText('打开方式'), { target: { value: 'localApp' } })

    // Invalid empty path must fail client-side validation without calling IPC
    fireEvent.click(screen.getByRole('button', { name: '保存偏好' }))
    expect(screen.getByRole('alert').textContent).toContain('本地应用路径')
    expect(host).not.toHaveBeenCalledWith('preview_prefs_save', expect.anything())

    fireEvent.change(screen.getByLabelText('本地应用路径'), {
      target: { value: '  /Applications/Preview.app  ' },
    })
    fireEvent.click(screen.getByRole('button', { name: '保存偏好' }))

    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('preview_prefs_save', {
        session: 'sess-1',
        prefs: updatedPrefs,
      })
    })
    expect(screen.getByRole('status').textContent).toContain('已保存格式打开方式偏好')
  })

  it('formats and copies fileName, relativePath, and fullPath safely via IPC', async () => {
    const writeText = mockClipboard()
    host.mockImplementation(async (command, args) => {
      if (command === 'preview_prefs_read') return fixture.previewPrefs
      if (command === 'preview_copy_target') {
        const { kind } = args as { kind: 'fileName' | 'relativePath' | 'fullPath' }
        if (kind === 'fileName') return { version: 1, kind, value: '施工总平面.pdf' }
        if (kind === 'relativePath') return { version: 1, kind, value: '图纸/施工总平面.pdf' }
        return { version: 1, kind, value: '', copied: true }
      }
      throw new Error(`unexpected command ${String(command)}`)
    })

    render(
      <PreviewShell session="sess-1" cursor="cur-1" language="zh" file={sampleFile} />,
    )

    fireEvent.click(screen.getByRole('button', { name: '复制文件名' }))
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith('施工总平面.pdf')
    })
    expect(screen.getByRole('status').textContent).toContain('已复制文件名')

    fireEvent.click(screen.getByRole('button', { name: '复制相对路径' }))
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith('图纸/施工总平面.pdf')
    })
    expect(screen.getByRole('status').textContent).toContain('已复制相对路径')

    fireEvent.click(screen.getByRole('button', { name: '复制完整路径' }))
    await waitFor(() => expect(screen.getByRole('status').textContent).toContain('已复制完整路径'))
    expect(writeText).toHaveBeenCalledTimes(2)
    expect(document.querySelector('.preview-copy-value')).toBeNull()
  })

  it('rejects legacy absolute paths without displaying or copying them', async () => {
    const writeText = mockClipboard()
    host.mockImplementation(async cmd => cmd === 'preview_copy_target'
      ? {version:1, kind:'fullPath', value:'/private/secret.pdf'} : fixture.previewPrefs)
    render(<PreviewShell session="sess-1" cursor="cur-1" language="zh" file={sampleFile} />)
    fireEvent.click(screen.getByRole('button', { name: '复制完整路径' }))
    await screen.findByRole('alert')
    expect(writeText).not.toHaveBeenCalled()
    expect(document.body.textContent).not.toContain('/private/')
  })

  it('cancelling external open never launches an external program, while confirming executes it', async () => {
    const onOpenExternal = vi.fn()
    const onLocateOriginal = vi.fn()

    render(
      <PreviewShell
        session="sess-1"
        cursor="cur-1"
        language="zh"
        file={compareFile}
        initialPrefs={fixture.previewPrefs as PreviewPrefs}
        onOpenExternal={onOpenExternal}
        onLocateOriginal={onLocateOriginal}
      />,
    )

    fireEvent.click(screen.getByRole('button', { name: '外部打开' }))
    const confirmRegion = screen.getByRole('region', { name: '确认外部打开' })
    expect(within(confirmRegion).getByText(/不执行任意命令/)).toBeTruthy()

    // Cancel must not launch
    fireEvent.click(within(confirmRegion).getByRole('button', { name: '取消' }))
    expect(onOpenExternal).not.toHaveBeenCalled()
    expect(screen.getByRole('status').textContent).toContain('未启动外部程序')

    // Esc while confirm is open cancels without launching
    fireEvent.click(screen.getByRole('button', { name: '外部打开' }))
    fireEvent.keyDown(screen.getByRole('region', { name: '确认外部打开' }), { key: 'Escape' })
    expect(onOpenExternal).not.toHaveBeenCalled()
    expect(screen.getByRole('status').textContent).toContain('未启动外部程序')

    // Confirm launches with chosen behavior
    fireEvent.click(screen.getByRole('button', { name: '外部打开' }))
    fireEvent.click(screen.getByRole('button', { name: '确认打开' }))
    await waitFor(() => {
      expect(onOpenExternal).toHaveBeenCalledWith({
        file: compareFile,
        behavior: { kind: 'systemDefault' },
      })
    })

    fireEvent.click(screen.getByRole('button', { name: '系统定位原件' }))
    await waitFor(() => {
      expect(onLocateOriginal).toHaveBeenCalledWith(compareFile)
    })
  })

  it('enforces read-only state, surfaces IPC errors, and switches cleanly between Chinese and English', async () => {
    host.mockRejectedValueOnce({ code: 'READ_ONLY' })

    const { rerender } = render(
      <PreviewShell
        session="sess-1"
        cursor="cur-1"
        language="zh"
        file={{ ...sampleFile, available: false }}
        readOnly
      />,
    )

    await waitFor(() => {
      expect(screen.getAllByRole('alert').some(el => el.textContent?.includes('只读模式'))).toBe(
        true,
      )
    })
    expect((screen.getByRole('button', { name: '保存偏好' }) as HTMLButtonElement).disabled).toBe(
      true,
    )
    expect((screen.getByRole('button', { name: '外部打开' }) as HTMLButtonElement).disabled).toBe(
      true,
    )
    expect(screen.getByText('原件失联，无法外部打开或定位。')).toBeTruthy()

    rerender(
      <PreviewShell
        session="sess-1"
        cursor="cur-1"
        language="en"
        file={{ ...sampleFile, available: false }}
        initialPrefs={fixture.previewPrefs as PreviewPrefs}
        readOnly
      />,
    )

    expect(screen.getByRole('heading', { name: 'Preview workspace' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Split' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Copy relative path' })).toBeTruthy()
    expect(
      screen.getByText(
        'Preferences apply to FolderWeave only and never change OS file associations.',
      ),
    ).toBeTruthy()
  })
})

describe('PreviewSettingsPanel (D01 + D03)', () => {
  it('renders offline component architecture, license, protocol, actions and clears preview cache without deleting attachments', async () => {
    const cleared: PreviewCacheStatus = {
      ...(fixture.cacheStatus as PreviewCacheStatus),
      usedBytes: 0,
      entryCount: 0,
    }
    host.mockImplementation(async command => {
      if (command === 'preview_components_list') return fixture.componentList
      if (command === 'preview_cache_status') return fixture.cacheStatus
      if (command === 'preview_cache_clear') return cleared
      throw new Error(`unexpected command ${String(command)}`)
    })

    const onCacheCleared = vi.fn()
    render(
      <PreviewSettingsPanel session="sess-1" language="zh" onCacheCleared={onCacheCleared} />,
    )

    await waitFor(() => {
      expect(screen.getByText('织档 PDF 离线组件')).toBeTruthy()
    })

    // D01 component details
    expect(screen.getByText('fw-pdf-engine')).toBeTruthy()
    expect(screen.getByText('GPL-3.0-or-later')).toBeTruthy()
    expect(screen.getAllByText(/macos-arm64/).length).toBeGreaterThan(0)
    expect(screen.getByText('校验通过')).toBeTruthy()
    expect(screen.getByText('PDF')).toBeTruthy()
    expect(screen.getByText(/renderPage/)).toBeTruthy()
    expect(screen.getByText(/extractText/)).toBeTruthy()
    expect(screen.getByText(/独立隔离进程/)).toBeTruthy()

    // D03 cache status & clear safety notice
    expect(screen.getByText('4 KB / 2 GB')).toBeTruthy()
    expect(screen.getByText(/不会删除原件、附件或快照/)).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: '清除预览缓存' }))
    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('preview_cache_clear', { version: 1, session: 'sess-1' })
    })
    expect(onCacheCleared).toHaveBeenCalledWith(cleared)
    expect(screen.getByText('0 B / 2 GB')).toBeTruthy()
    expect(screen.getByRole('status').textContent).toContain('原件与附件未受影响')
  })

  it('marks unverified offline components as blocked and displays English copy', () => {
    const blockedList: PreviewComponentList = {
      version: 1,
      platform: 'macos-arm64',
      protocolVersion: 1,
      components: [
        {
          ...(fixture.componentList.components[0]!),
          verified: false,
        },
      ],
    }

    render(
      <PreviewSettingsPanel
        session="sess-1"
        language="en"
        initialComponents={blockedList}
        initialCache={fixture.cacheStatus as PreviewCacheStatus}
      />,
    )

    expect(screen.getByText('Unverified (blocked)')).toBeTruthy()
    expect(screen.getByText('4 KB / 2 GB')).toBeTruthy()
  })
})

describe('UpgradePanel (H01)', () => {
  it('displays pending upgrade plan, migration steps, space check, and confirms upgrade keeping auto-backup off', async () => {
    const upgraded: UpgradePlan = {
      ...(fixture.upgradePlan as UpgradePlan),
      currentVersion: 1,
      targetVersion: 1,
      needsUpgrade: false,
      canUpgrade: false,
      steps: [],
      requiredBytes: 0,
      autoBackupEnabled: false,
    }
    host.mockImplementation(async command => {
      if (command === 'upgrade_plan') return fixture.upgradePlan
      if (command === 'upgrade_apply') return upgraded
      throw new Error(`unexpected command ${String(command)}`)
    })

    const onUpgraded = vi.fn()
    render(
      <UpgradePanel session="sess-1" cursor="cur-1" language="zh" onUpgraded={onUpgraded} />,
    )

    await waitFor(() => {
      expect(screen.getByText('v0 -> v1: 补齐项目格式清单与校验结构')).toBeTruthy()
    })

    expect(screen.getByText('128 KB')).toBeTruthy()
    expect(screen.getByText('10 MB')).toBeTruthy()
    expect(screen.getByText('保持关闭（默认关闭）')).toBeTruthy()
    expect(screen.getByRole('heading', { name: /临时恢复副本空间检查/ })).toBeTruthy()
    expect(screen.getByText(/可回滚并保持原版本数据完整可读/)).toBeTruthy()

    const confirmButton = screen.getByRole('button', { name: '确认升级格式' }) as HTMLButtonElement
    expect(confirmButton.disabled).toBe(false)

    fireEvent.click(confirmButton)
    await waitFor(() => {
      expect(host).toHaveBeenCalledWith('upgrade_apply', {
        version: 1,
        session: 'sess-1',
        cursor: 'cur-1',
        expectedVersion: 0,
      })
    })
    expect(onUpgraded).toHaveBeenCalledWith(upgraded)
    expect(screen.getByRole('status').textContent).toContain('从 v0 升级至 v1')
    expect(screen.getByRole('status').textContent).toContain('周期自动备份保持关闭')
    expect(screen.getByText('已是最新版本')).toBeTruthy()
    expect(confirmButton.disabled).toBe(true)
  })

  it('blocks writes and disables upgrade for unknown newer format versions', () => {
    const newerPlan: UpgradePlan = {
      ...(fixture.upgradePlan as UpgradePlan),
      currentVersion: 3,
      targetVersion: 1,
      needsUpgrade: false,
      canUpgrade: false,
      newerUnsupported: true,
      steps: [],
    }

    render(
      <UpgradePanel
        session="sess-1"
        cursor="cur-1"
        language="zh"
        initialPlan={newerPlan}
      />,
    )

    expect(screen.getByText('未知高版本（已拒绝写入）')).toBeTruthy()
    expect(screen.getByRole('alert').textContent).toContain('已拒绝写入')
    expect((screen.getByRole('button', { name: '确认升级格式' }) as HTMLButtonElement).disabled).toBe(
      true,
    )
  })

  it('disables upgrade and alerts when available space is less than required temporary recovery copy space', () => {
    const lowSpacePlan: UpgradePlan = {
      ...(fixture.upgradePlan as UpgradePlan),
      requiredBytes: 10485760,
      availableBytes: 131072,
    }

    render(
      <UpgradePanel
        session="sess-1"
        cursor="cur-1"
        language="zh"
        initialPlan={lowSpacePlan}
      />,
    )

    expect(screen.getByRole('alert').textContent).toContain('可用磁盘空间不足以建立临时恢复副本')
    expect((screen.getByRole('button', { name: '确认升级格式' }) as HTMLButtonElement).disabled).toBe(
      true,
    )
  })

  it('surfaces upgrade failure without showing success and preserves original version', async () => {
    host.mockRejectedValueOnce({ code: 'INSUFFICIENT_SPACE' })

    render(
      <UpgradePanel
        session="sess-1"
        cursor="cur-1"
        language="en"
        initialPlan={fixture.upgradePlan as UpgradePlan}
      />,
    )

    fireEvent.click(screen.getByRole('button', { name: 'Confirm format upgrade' }))
    await waitFor(() => {
      expect(screen.getByRole('alert').textContent).toContain('Not enough disk space')
    })
    expect(screen.getByText('v0')).toBeTruthy()
  })
})
