// @vitest-environment jsdom
import { useState } from 'react'
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
// @ts-expect-error -- @types/node is not in desktop/tsconfig.json types
import fs from 'node:fs'
import {
  canEnableLocalAi,
  createCorruptedUpgradePackage,
  createDefaultContextMenuState,
  createDefaultDiagnosticState,
  createDefaultGlobalShortcutsState,
  createDefaultReservedCapabilitiesState,
  createDefaultThemePreferences,
  createDefaultVerifiedUpgradePackage,
  createIncompatibleDowngradePackage,
  DEFAULT_CURRENT_APP_VERSION,
  detectShortcutConflict,
  evaluateOfflineUpgrade,
  PLATFORM_RELEASE_DEFAULTS,
  redactDiagnosticPayload,
  SAMPLE_MALICIOUS_FWTHEME_JSON,
  SAMPLE_RAW_DIAGNOSTIC_PAYLOAD,
  SAMPLE_VALID_FWTHEME_JSON,
  setContextMenuEnabled,
  setContextMenuPermission,
  setGlobalShortcutsEnabled,
  validateMobileExchangePayload,
  validateThemePackage,
} from './bridge/platform'
import { PlatformSuitePage } from './PlatformSuitePage'
import type { PlatformLanguage } from './PlatformCopy'

type PlatformReleaseContractFixture = {
  contract: string
  scope: string[]
  globalShortcuts: {
    defaultEnabled: boolean
    actions: string[]
    conflictRecoverable: boolean
    releaseOnDisable: boolean
    logUnrelatedKeys: boolean
  }
  contextMenu: {
    defaultEnabled: boolean
    platforms: string[]
    actions: string[]
    reuseInstance: boolean
    zeroResidueOnDisableOrUninstall: boolean
    bypassDeniedPermission: boolean
  }
  themesAndDensity: {
    themes: string[]
    followSystem: boolean
    densities: string[]
    supportsHighContrast: boolean
    supportsReducedMotion: boolean
    themePackageExtension: string
    forbidScriptsAndExternalLinks: boolean
  }
  diagnostics: {
    autoUpload: boolean
    previewBeforeExport: boolean
    redactedByDefault: string[]
    sections: string[]
  }
  offlineUpgrade: {
    networkCheck: boolean
    manualLocalPackageOnly: boolean
    verifyChecksum: boolean
    warnIrreversibleMigration: boolean
    stopOnCorruptOrIncompatible: boolean
    rollbackOnFailure: boolean
  }
  reservedCapabilities: {
    localAi: {
      defaultEnabled: boolean
      onlineModelCallAllowed: boolean
      silentModelDownloadAllowed: boolean
      worksWithoutRuntime: boolean
    }
    geography: {
      saveCoordinatesAllowed: boolean
      onlineBasemapAllowed: boolean
      gpsHiddenByDefault: boolean
    }
    mobileCompanion: {
      desktopPathInExchangeAllowed: boolean
      mobileCodeMixedIntoDesktop: boolean
      worksWithoutCompanion: boolean
    }
  }
  redLines: {
    zeroActiveNetworking: boolean
    zeroTelemetry: boolean
    zeroLanDiscovery: boolean
    gitPermanentlyReadOnly: boolean
    defaultOrganizeDoesNotModifyOriginals: boolean
    c06PlanBSnapshotGuardRequired: boolean
  }
}

const contractFixture = JSON.parse(
  fs.readFileSync('../tests/platform-release-v1.json', 'utf8'),
) as PlatformReleaseContractFixture

afterEach(() => {
  cleanup()
})

describe('platform-release-v1 contract alignment', () => {
  it('matches tests/platform-release-v1.json read via fs.readFileSync 100%', () => {
    expect(PLATFORM_RELEASE_DEFAULTS).toEqual(contractFixture)
    expect(PLATFORM_RELEASE_DEFAULTS.globalShortcuts.actions).toHaveLength(5)
    expect(PLATFORM_RELEASE_DEFAULTS.contextMenu.platforms).toHaveLength(2)
    expect(PLATFORM_RELEASE_DEFAULTS.contextMenu.actions).toHaveLength(3)
    expect(PLATFORM_RELEASE_DEFAULTS.themesAndDensity.themes).toHaveLength(4)
    expect(PLATFORM_RELEASE_DEFAULTS.themesAndDensity.densities).toHaveLength(3)
    expect(PLATFORM_RELEASE_DEFAULTS.diagnostics.sections).toHaveLength(5)
    expect(PLATFORM_RELEASE_DEFAULTS.diagnostics.redactedByDefault).toHaveLength(5)
  })

  it('uses semantic CSS tokens only in platform.css with zero hardcoded hex, rgb, or hsl colors', () => {
    const cssText = fs.readFileSync('src/styles/platform.css', 'utf8') as string
    expect(cssText).not.toMatch(/#[0-9a-fA-F]{3,8}\b/)
    expect(cssText).not.toMatch(/\brgba?\s*\(/i)
    expect(cssText).not.toMatch(/\bhsla?\s*\(/i)
    expect(cssText).toContain('var(--surface)')
    expect(cssText).toContain('var(--accent)')
    expect(cssText).toContain('var(--danger)')
  })

  it('enforces default OFF states for globalShortcuts, contextMenu, localAi, autoUpload, and networkCheck', () => {
    const shortcuts = createDefaultGlobalShortcutsState()
    const contextMenu = createDefaultContextMenuState()
    const diagnostics = createDefaultDiagnosticState()
    const reserved = createDefaultReservedCapabilitiesState()
    const upgradeEval = evaluateOfflineUpgrade(
      createDefaultVerifiedUpgradePackage(),
      DEFAULT_CURRENT_APP_VERSION,
    )

    expect(shortcuts.enabled).toBe(false)
    expect(shortcuts.logUnrelatedKeys).toBe(false)
    expect(contextMenu.enabled).toBe(false)
    expect(contextMenu.bypassDeniedPermission).toBe(false)
    expect(diagnostics.autoUpload).toBe(false)
    expect(diagnostics.previewBeforeExport).toBe(true)
    expect(upgradeEval.networkCheck).toBe(false)
    expect(upgradeEval.manualLocalPackageOnly).toBe(true)
    expect(reserved.localAi.enabled).toBe(false)
    expect(reserved.localAi.onlineModelCallAllowed).toBe(false)
    expect(reserved.localAi.silentModelDownloadAllowed).toBe(false)
    expect(reserved.geography.gpsHiddenByDefault).toBe(true)

    render(<PlatformSuitePage language="zh" initialTab="shortcuts" />)
    const shortcutToggle = screen.getByLabelText(
      '检查快捷键冲突',
    ) as HTMLInputElement
    const menuToggle = screen.getByLabelText(
      '模拟系统右键菜单',
    ) as HTMLInputElement
    expect(shortcutToggle.checked).toBe(false)
    expect(menuToggle.checked).toBe(false)

    fireEvent.click(screen.getByRole('tab', { name: '诊断脱敏预览' }))
    expect(screen.getByText('禁止自动上传（autoUpload: false）')).toBeTruthy()

    fireEvent.click(screen.getByRole('tab', { name: '离线升级包' }))
    expect(screen.getByText('禁止联网检查更新（networkCheck: false）')).toBeTruthy()

    fireEvent.click(screen.getByRole('tab', { name: '预留能力边界' }))
    const aiToggle = screen.getByLabelText('启用本地 AI 能力插槽') as HTMLInputElement
    expect(aiToggle.checked).toBe(false)
  })
})

describe('I03 Themes, Density & .fwtheme Package Validator', () => {
  it('switches across all 4 themes, 3 densities, followSystem, highContrast, and reducedMotion', () => {
    const defaults = createDefaultThemePreferences()
    expect(defaults.followSystem).toBe(true)
    expect(defaults.activeTheme).toBe('su_bai')
    expect(defaults.density).toBe('comfortable')

    const { container } = render(<PlatformSuitePage language="zh" initialTab="themes" />)
    const root = container.querySelector('.platform-hub') as HTMLElement

    expect(root.getAttribute('data-theme')).toBe('su_bai')
    expect(root.getAttribute('data-density')).toBe('comfortable')
    expect((screen.getByLabelText('跟随系统浅色 / 深色模式（默认开启）') as HTMLInputElement).checked).toBe(
      true,
    )

    fireEvent.click(screen.getByRole('button', { name: '墨夜' }))
    expect(root.getAttribute('data-theme')).toBe('mo_ye')

    fireEvent.click(screen.getByRole('button', { name: '纸墨' }))
    expect(root.getAttribute('data-theme')).toBe('zhi_mo')

    fireEvent.click(screen.getByRole('button', { name: '松青' }))
    expect(root.getAttribute('data-theme')).toBe('song_qing')

    fireEvent.click(screen.getByRole('button', { name: '紧凑（32px 行高）' }))
    expect(root.getAttribute('data-density')).toBe('compact')

    fireEvent.click(screen.getByRole('button', { name: '宽松（44px 行高）' }))
    expect(root.getAttribute('data-density')).toBe('relaxed')

    fireEvent.click(screen.getByLabelText('高对比度轮廓与系统色增强'))
    expect(root.getAttribute('data-high-contrast')).toBe('true')

    fireEvent.click(screen.getByLabelText('减少动态效果（立即切换）'))
    expect(root.getAttribute('data-reduced-motion')).toBe('true')
  })

  it('validates clean .fwtheme token packages and strictly rejects script, javascript:, http(s)://, url(, @import, expression(', () => {
    const valid = validateThemePackage('clean.fwtheme', SAMPLE_VALID_FWTHEME_JSON)
    expect(valid.valid).toBe(true)
    expect(valid.violations).toEqual([])
    expect(valid.tokenCount).toBe(3)

    const badExt = validateThemePackage('clean.json', SAMPLE_VALID_FWTHEME_JSON)
    expect(badExt.valid).toBe(false)
    expect(badExt.violations).toContain('invalid_extension')

    const malicious = validateThemePackage('bad.fwtheme', SAMPLE_MALICIOUS_FWTHEME_JSON)
    expect(malicious.valid).toBe(false)
    expect(malicious.violations).toEqual(
      expect.arrayContaining([
        'forbidden_script',
        'forbidden_javascript_uri',
        'forbidden_external_url',
        'forbidden_css_url',
        'forbidden_css_import',
        'forbidden_css_expression',
      ]),
    )

    // P1-1 regression: blocks data: URI, HTML tags, protocol-relative URLs, and missing format
    const dataUriBypass = validateThemePackage(
      'bypass.fwtheme',
      JSON.stringify({
        name: 'bypass',
        tokens: {
          '--a': 'data:text/html,<svg onload=alert(1)>',
          '--b': '//evil.example/track.png',
        },
      }),
    )
    expect(dataUriBypass.valid).toBe(false)
    expect(dataUriBypass.violations).toEqual(
      expect.arrayContaining([
        'invalid_format',
        'unsupported_schema_version',
        'forbidden_data_uri',
        'forbidden_html_tag',
        'forbidden_protocol_relative_url',
      ]),
    )

    // Also catches unicode-escaped script tags inside JSON string values
    const escapedScript = validateThemePackage(
      'escaped.fwtheme',
      '{"name":"Escaped","tokens":{"--x":"\\u003cscript\\u003ealert(1)\\u003c/script\\u003e"}}',
    )
    expect(escapedScript.valid).toBe(false)
    expect(escapedScript.violations).toContain('forbidden_script')

    render(<PlatformSuitePage language="zh" initialTab="themes" />)
    const applyBtn = screen.getByRole('button', { name: '应用已校验主题包' }) as HTMLButtonElement
    expect(applyBtn.disabled).toBe(false)
    fireEvent.click(applyBtn)
    expect(screen.getByText(/已安全加载声明式主题包/)).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: '模拟脚本/外链注入' }))
    expect(applyBtn.disabled).toBe(true)
    expect(screen.getByRole('alert').textContent).toContain('<script>')
    expect(screen.getByRole('alert').textContent).toContain('javascript:')
    expect(screen.getByRole('alert').textContent).toContain('@import')
    expect(screen.getByRole('alert').textContent).toContain('expression(')
  })
})

describe('I01 Global Shortcuts & I02 System Context Menu', () => {
  it('detects duplicate and OS-reserved shortcut conflicts, recovers defaults, and releases all bindings on disable', () => {
    const state = createDefaultGlobalShortcutsState()
    expect(
      detectShortcutConflict(state.bindings, 'quick_search', 'Alt+Shift+W')?.kind,
    ).toBe('duplicate_binding')
    expect(
      detectShortcutConflict(state.bindings, 'quick_search', 'Cmd+Tab')?.kind,
    ).toBe('os_reserved')

    const enabled = setGlobalShortcutsEnabled(state, true)
    expect(enabled.bindings.every((b) => b.registered)).toBe(true)

    const disabled = setGlobalShortcutsEnabled(enabled, false)
    expect(disabled.enabled).toBe(false)
    expect(disabled.bindings.every((b) => !b.registered)).toBe(true)

    render(<PlatformSuitePage language="zh" initialTab="shortcuts" />)
    const masterToggle = screen.getByLabelText('检查快捷键冲突')
    fireEvent.click(masterToggle)

    const searchRow = document.querySelector('[data-shortcut-action="quick_search"]') as HTMLElement
    expect(searchRow.getAttribute('data-preview-valid')).toBe('true')

    // Introduce duplicate conflict with summon_window (Alt+Shift+W)
    const searchInput = within(searchRow).getByLabelText('全局快速检索 组合键')
    fireEvent.change(searchInput, { target: { value: 'Alt+Shift+W' } })
    expect(within(searchRow).getByRole('alert').textContent).toContain('冲突')
    expect(searchRow.getAttribute('data-preview-valid')).toBe('false')

    // Recover fallback binding
    fireEvent.click(within(searchRow).getByRole('button', { name: '恢复默认键位' }))
    expect(within(searchRow).queryByRole('alert')).toBeNull()
    expect(searchRow.getAttribute('data-preview-valid')).toBe('true')

    // Disable master switch releases all bindings
    fireEvent.click(masterToggle)
    for (const action of contractFixture.globalShortcuts.actions) {
      const row = document.querySelector(`[data-shortcut-action="${action}"]`)
      expect(row?.getAttribute('data-preview-valid')).toBe('false')
    }
  })

  it('never bypasses denied OS context menu permission and leaves zero residue when disabled', () => {
    let menu = createDefaultContextMenuState()
    menu = setContextMenuEnabled(menu, true)
    const winPlatform = menu.platforms.find((p) => p.platform === 'windows_explorer')!
    const macPlatform = menu.platforms.find((p) => p.platform === 'macos_finder')!
    expect(winPlatform.enabled).toBe(true)
    expect(winPlatform.registeredActions).toEqual(['open', 'preview', 'collect_to_inbox'])
    expect(macPlatform.enabled).toBe(false)

    // Denying permission on Windows clears registration immediately without bypass
    menu = setContextMenuPermission(menu, 'windows_explorer', 'denied')
    const deniedWin = menu.platforms.find((p) => p.platform === 'windows_explorer')!
    expect(deniedWin.enabled).toBe(false)
    expect(deniedWin.registeredActions).toEqual([])
    expect(deniedWin.residuePresent).toBe(false)

    // Disabling leaves zero residue on all platforms
    menu = setContextMenuEnabled(menu, false)
    expect(menu.platforms.every((p) => !p.enabled && p.registeredActions.length === 0 && !p.residuePresent)).toBe(
      true,
    )

    render(<PlatformSuitePage language="zh" initialTab="shortcuts" />)
    fireEvent.click(screen.getByLabelText('模拟系统右键菜单'))

    const macCard = document.querySelector('[data-context-platform="macos_finder"]') as HTMLElement
    const macSelect = within(macCard).getByLabelText('模拟授权状态')
    fireEvent.change(macSelect, { target: { value: 'denied' } })
    expect(within(macCard).getByRole('alert').textContent).toContain('模拟拒绝授权')
    expect(macCard.getAttribute('data-simulated-residue')).toBe('false')
  })
})

describe('I04 Redacted Diagnostics Preview & Local Export', () => {
  it('redacts absolute paths, filenames, credentials, emails/phones, and file body into [REDACTED]', () => {
    const result = redactDiagnosticPayload(SAMPLE_RAW_DIAGNOSTIC_PAYLOAD)
    expect(result.redactedText).toContain('[REDACTED]')
    expect(result.redactedText).not.toContain('/Users/linwei')
    expect(result.redactedText).not.toContain('C:\\Users\\linwei')
    expect(result.redactedText).not.toContain('总平面图_v3.dwg')
    expect(result.redactedText).not.toContain('消防审查回复表.pdf')
    expect(result.redactedText).not.toContain('linwei.architect@example.com')
    expect(result.redactedText).not.toContain('13800138000')
    expect(result.redactedText).not.toContain('fwk_secret_9a8b7c6d5e99')
    expect(result.redactedText).not.toContain('甲方内部核定单价')
    // Non-sensitive technical health signals remain intact
    expect(result.redactedText).toContain('engine=pdfium status=ready')
    expect(result.hasRemainingSensitivePatterns).toBe(false)
    expect(result.redactionCounts.absolute_paths).toBeGreaterThanOrEqual(2)
    expect(result.redactionCounts.file_names).toBeGreaterThanOrEqual(1)
    expect(result.redactionCounts.credentials).toBeGreaterThanOrEqual(1)
    expect(result.redactionCounts.personal_info).toBeGreaterThanOrEqual(2)
    expect(result.redactionCounts.file_body).toBeGreaterThanOrEqual(1)

    render(<PlatformSuitePage language="zh" initialTab="diagnostics" />)
    for (const section of contractFixture.diagnostics.sections) {
      expect(document.querySelector(`[data-diagnostic-section="${section}"]`)).not.toBeNull()
    }
    const preview = screen.getByTestId('redacted-diagnostic-preview')
    expect(preview.textContent).toContain('[REDACTED]')
    expect(preview.textContent).not.toContain('linwei.architect@example.com')
    expect(preview.textContent).not.toContain('fwk_secret_9a8b7c6d5e99')

    fireEvent.click(screen.getByRole('button', { name: '确认脱敏预览并导出本地诊断包' }))
    expect(screen.getByText(/未执行联网上传/)).toBeTruthy()
  })
})

describe('I05 Offline Local Upgrade Importer', () => {
  it('blocks corrupted checksum, incompatible downgrade, and network URLs while allowing verified local upgrade after backup & migration ack', () => {
    const verified = createDefaultVerifiedUpgradePackage()
    expect(evaluateOfflineUpgrade(verified, '0.9.0').allowed).toBe(true)
    expect(evaluateOfflineUpgrade(verified, '0.9.0').requiresMigrationConfirmation).toBe(true)

    const corruptedEval = evaluateOfflineUpgrade(createCorruptedUpgradePackage(), '0.9.0')
    expect(corruptedEval.allowed).toBe(false)
    expect(corruptedEval.blockers).toContain('checksum_mismatch')

    const downgradeEval = evaluateOfflineUpgrade(createIncompatibleDowngradePackage(), '0.9.0')
    expect(downgradeEval.allowed).toBe(false)
    expect(downgradeEval.blockers).toContain('downgrade_or_same_version')

    const networkEval = evaluateOfflineUpgrade(
      { ...verified, sourceKind: 'network_url' },
      '0.9.0',
    )
    expect(networkEval.allowed).toBe(false)
    expect(networkEval.blockers).toContain('network_source_forbidden')

    const noBackupEval = evaluateOfflineUpgrade(
      { ...verified, backupPlanReady: false },
      '0.9.0',
    )
    expect(noBackupEval.allowed).toBe(false)
    expect(noBackupEval.blockers).toContain('backup_plan_required')

    render(<PlatformSuitePage language="zh" initialTab="upgrade" currentVersion="0.9.0" />)
    const confirmBtn = screen.getByRole('button', {
      name: '确认执行离线本地升级',
    }) as HTMLButtonElement

    // Irreversible migration warning requires explicit confirmation before enabling button
    expect(screen.getByText(/不可逆结构迁移提醒/)).toBeTruthy()
    expect(confirmBtn.disabled).toBe(true)

    fireEvent.click(
      screen.getByLabelText('我已阅读不可逆迁移说明并确认升级前备份路径可用'),
    )
    expect(confirmBtn.disabled).toBe(false)
    fireEvent.click(confirmBtn)
    expect(screen.getByText(/已就绪离线升级至 v0\.9\.1/)).toBeTruthy()

    // Corrupted checksum preset blocks upgrade immediately
    fireEvent.click(screen.getByRole('button', { name: '模拟损坏校验和包' }))
    expect(confirmBtn.disabled).toBe(true)
    expect(screen.getByRole('alert').textContent).toContain('SHA-256 校验和不匹配')

    // Incompatible downgrade preset blocks upgrade immediately
    fireEvent.click(screen.getByRole('button', { name: '模拟不兼容降级包' }))
    expect(confirmBtn.disabled).toBe(true)
    expect(screen.getByRole('alert').textContent).toContain('禁止降级')
  })
})

describe('J03 Reserved Interfaces (Local AI, Geography, Mobile Companion)', () => {
  it('enforces reserved capability red lines: no runtime needed, GPS hidden & no online basemap, no desktop paths in mobile exchange', () => {
    const defaults = createDefaultReservedCapabilitiesState()
    expect(canEnableLocalAi(defaults.localAi)).toEqual({
      allowed: false,
      reason: 'runtime_missing',
    })
    expect(
      validateMobileExchangePayload(defaults.mobileCompanion.sampleExchangeRecord),
    ).toEqual({ valid: true, reason: 'ok' })
    expect(
      validateMobileExchangePayload({
        ...defaults.mobileCompanion.sampleExchangeRecord,
        relativeAssetRef: '/Users/linwei/Desktop/plan.dwg',
      }),
    ).toEqual({ valid: false, reason: 'desktop_path_forbidden' })
    expect(
      validateMobileExchangePayload({
        ...defaults.mobileCompanion.sampleExchangeRecord,
        relativeAssetRef: 'C:\\Work\\Riverside\\plan.dwg',
      }),
    ).toEqual({ valid: false, reason: 'desktop_path_forbidden' })

    render(<PlatformSuitePage language="zh" initialTab="reserved" />)

    // Local AI refuses silent download / online call when runtime is missing
    expect(screen.getByText('禁止在线模型调用')).toBeTruthy()
    expect(screen.getByText('禁止静默下载模型')).toBeTruthy()
    expect(screen.getByText('无本地运行时仍正常工作')).toBeTruthy()
    fireEvent.click(screen.getByLabelText('启用本地 AI 能力插槽'))
    expect(screen.getByRole('alert').textContent).toContain('绝不静默下载或回退到在线模型')

    // Geography hides GPS by default & forbids online basemap
    expect(screen.getByText('禁止加载在线地图底图')).toBeTruthy()
    expect(screen.getByText(/已默认隐藏/)).toBeTruthy()
    expect(screen.queryByText('31.2304, 121.4737')).toBeNull()
    fireEvent.click(screen.getByLabelText('临时显示本条记录 GPS 坐标'))
    expect(screen.getByText('31.2304, 121.4737')).toBeTruthy()

    // Mobile companion blocks desktop absolute paths in exchange payload
    expect(screen.getByText('无移动端伴侣仍正常工作')).toBeTruthy()
    expect(screen.getByText('移动端代码不混入桌面端')).toBeTruthy()
    const mobileRefInput = screen.getByLabelText('交换包相对资源标识（relativeAssetRef）')
    fireEvent.change(mobileRefInput, { target: { value: '/Users/linwei/secret/plan.dwg' } })
    expect(screen.getAllByRole('alert').some((el) => el.textContent?.includes('桌面绝对路径'))).toBe(
      true,
    )
  })
})

describe('Bilingual zh/en switching, keyboard navigation & zero modal/dialog elements', () => {
  it('switches cleanly between zh and en across all 5 tabs with Arrow/Home/End keys and zero dialog elements', () => {
    function BilingualHost() {
      const [lang, setLang] = useState<PlatformLanguage>('zh')
      return <PlatformSuitePage language={lang} onLanguageChange={setLang} />
    }

    const { container } = render(<BilingualHost />)

    expect(container.querySelector('dialog')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(screen.getByText('平台偏好、诊断与发布就绪中心')).toBeTruthy()

    const themesTab = screen.getByRole('tab', { name: '外观与主题包' })
    const shortcutsTab = screen.getByRole('tab', { name: '全局快捷键与系统菜单' })
    const reservedTab = screen.getByRole('tab', { name: '预留能力边界' })

    themesTab.focus()
    fireEvent.keyDown(themesTab, { key: 'ArrowRight' })
    expect(shortcutsTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(shortcutsTab)

    fireEvent.keyDown(shortcutsTab, { key: 'End' })
    expect(reservedTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(reservedTab)

    fireEvent.keyDown(reservedTab, { key: 'ArrowLeft' })
    expect(screen.getByRole('tab', { name: '离线升级包' }).getAttribute('aria-selected')).toBe('true')

    fireEvent.keyDown(screen.getByRole('tab', { name: '离线升级包' }), { key: 'Home' })
    expect(themesTab.getAttribute('aria-selected')).toBe('true')

    // Switch to English
    fireEvent.click(screen.getByRole('button', { name: 'EN' }))
    expect(screen.getByText('Platform Preferences, Diagnostics & Release Readiness')).toBeTruthy()
    for (const enTab of [
      'Themes & .fwtheme',
      'Shortcuts & Context Menu',
      'Redacted Diagnostics',
      'Offline Upgrade',
      'Reserved Interfaces',
    ]) {
      const tabBtn = screen.getByRole('tab', { name: enTab })
      fireEvent.click(tabBtn)
      expect(container.querySelector('dialog')).toBeNull()
      expect(screen.queryByRole('dialog')).toBeNull()
    }

    // Switch back to Chinese
    fireEvent.click(screen.getByRole('button', { name: '中文' }))
    expect(screen.getByText('平台偏好、诊断与发布就绪中心')).toBeTruthy()
  })
})

it.each(['zh', 'en'] as const)('系统集成预览不误报真实注册结果 %s', (language) => {
  render(<PlatformSuitePage language={language} initialTab="shortcuts" />)
  const zh = language === 'zh'
  const check = screen.getByLabelText(zh ? '检查快捷键冲突' : 'Check shortcut conflicts')
  const input = screen.getByLabelText(zh ? '全局快速检索 组合键' : 'Quick search shortcut')
  fireEvent.change(input, { target: { value: 'Alt+Shift+W' } })
  expect(screen.queryAllByRole('alert')).toHaveLength(0)
  fireEvent.click(check)
  expect(screen.getAllByRole('alert').length).toBeGreaterThan(0)
  expect(screen.getAllByText(zh ? '未发现预设冲突' : 'No preset conflict').length).toBeGreaterThan(0)
  fireEvent.click(check)
  expect(screen.queryAllByRole('alert')).toHaveLength(0)
  expect(screen.getByText(zh ? '仅预览，不修改系统菜单或权限' : 'Preview only. System menus and permissions stay unchanged.')).toBeTruthy()
  expect(screen.getByText(zh ? '仅本地检查，不注册系统快捷键' : 'Local check only. No system shortcuts are registered.')).toBeTruthy()
  fireEvent.click(screen.getByLabelText(zh ? '模拟系统右键菜单' : 'Simulate the system context menu'))
  const permission = screen.getAllByLabelText(zh ? '模拟授权状态' : 'Simulated permission')[0]!
  fireEvent.change(permission, { target: {value: 'granted'} })
  expect(screen.getByText(zh ? '预览 3 项动作' : 'Preview of 3 actions')).toBeTruthy()
  expect(screen.queryByText(/已注册|^Registered$|actions registered/)).toBeNull()
})
