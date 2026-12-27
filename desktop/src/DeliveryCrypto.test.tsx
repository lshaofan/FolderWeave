// @vitest-environment jsdom
import { useState } from 'react'
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
// @ts-expect-error -- @types/node is not in desktop/tsconfig.json types
import fs from 'node:fs'
import {
  attemptUnlock,
  canRunDelivery,
  canRunExchangePlan,
  canWriteInWorkspace,
  createDefaultBackupConfig,
  createDefaultCrossModuleItems,
  createDefaultDeliveryPreflight,
  createDefaultEncryptionLockState,
  createDefaultExchangePlan,
  createDefaultExclusiveFormats,
  createDefaultFreezeArchiveState,
  createDefaultPortableModeStatus,
  DELIVERY_CRYPTO_DEFAULTS,
  evaluateExclusiveFormat,
  filterVisibleCrossModuleItems,
  lockWorkspace,
  summarizeCrossModuleParity,
  validateBackupDestination,
} from './bridge/delivery'
import { DeliveryCryptoPage } from './DeliveryCryptoPage'
import type { DeliveryLanguage } from './DeliveryCopy'

type DeliveryCryptoContractFixture = {
  contract: string
  scope: string[]
  encryptionAndLock: {
    defaultEncryptionEnabled: boolean
    defaultAppLockEnabled: boolean
    autoLockTriggers: string[]
    onlineRecoverySupported: boolean
    modifiesOriginals: boolean
    wrongKeyAction: string
    derivedSurfacesCovered: string[]
    staleResponseBlockedWhenLocked: boolean
    reauthRequiredOnUnlock: boolean
  }
  backup: {
    defaultAutoBackupEnabled: boolean
    defaultRetention: { daily: number; weekly: number }
    forbidInsideProjectDir: boolean
    encryptedProjectMustStayEncrypted: boolean
    hashAlgorithm: string
  }
  offlineExchange: {
    packageFormats: string[]
    conflictResolution: string
    requireCommonBaselineForIncremental: boolean
    requirePreImportRecoveryCopy: boolean
    idempotentByPackageId: boolean
    stopIfSourceChangesDuringPack: boolean
    deliveryDiffCannotSubstituteIncremental: boolean
  }
  deliveryAndReports: {
    autoSendSupported: boolean
    privateSourceBlocked: boolean
    revokedSourceBlocked: boolean
    missingBytesNeverClaimReproducible: boolean
    reportFormats: string[]
    reportPeriods: string[]
    outputModes: string[]
  }
  freezeAndArchive: {
    freezeBlocksWeaveWrites: boolean
    unfreezePreservesOsPermissions: boolean
    archiveRestorableInEmptyEnv: boolean
  }
  portable: {
    disconnectStopsWrites: boolean
    copyCredentialsAllowed: boolean
    macIndependentMigrationRequiresReauth: boolean
  }
  exclusiveFormats: {
    extensions: string[]
    hijackGenericAssociations: boolean
    unknownFutureVersionWriteBlocked: boolean
    corruptedPackageRejected: boolean
  }
  crossModule: {
    searchAndReportConsistent: boolean
    spaceIsolationAndRedactionEnforced: boolean
    nodeKindCount: number
    verifiedModules: string[]
  }
}

const contractFixture = JSON.parse(
  fs.readFileSync('../tests/delivery-crypto-v1.json', 'utf8'),
) as DeliveryCryptoContractFixture

afterEach(() => {
  cleanup()
})

describe('delivery-crypto-v1 contract alignment', () => {
  it('matches tests/delivery-crypto-v1.json read via fs.readFileSync 100%', () => {
    expect(DELIVERY_CRYPTO_DEFAULTS).toEqual(contractFixture)
    expect(DELIVERY_CRYPTO_DEFAULTS.scope).toHaveLength(13)
    expect(DELIVERY_CRYPTO_DEFAULTS.encryptionAndLock.derivedSurfacesCovered).toHaveLength(6)
    expect(DELIVERY_CRYPTO_DEFAULTS.exclusiveFormats.extensions).toHaveLength(7)
    expect(DELIVERY_CRYPTO_DEFAULTS.crossModule.verifiedModules).toHaveLength(8)
    expect(DELIVERY_CRYPTO_DEFAULTS.crossModule.nodeKindCount).toBe(19)
  })

  it('uses semantic CSS variables only with zero hardcoded hex, rgb, or hsl colors', () => {
    const cssText = fs.readFileSync('src/styles/delivery.css', 'utf8') as string
    expect(cssText).not.toMatch(/#[0-9a-fA-F]{3,8}\b/)
    expect(cssText).not.toMatch(/\brgba?\s*\(/i)
    expect(cssText).not.toMatch(/\bhsla?\s*\(/i)
    expect(cssText).toContain('var(--surface)')
    expect(cssText).toContain('var(--accent)')
  })

  it('enforces default OFF states for encryption, app lock, auto-backup, and auto-send', () => {
    const lockState = createDefaultEncryptionLockState()
    const backup = createDefaultBackupConfig()
    const preflight = createDefaultDeliveryPreflight()

    expect(lockState.encryptionEnabled).toBe(false)
    expect(lockState.appLockEnabled).toBe(false)
    expect(lockState.onlineRecoverySupported).toBe(false)
    expect(lockState.modifiesOriginals).toBe(false)
    expect(backup.autoBackupEnabled).toBe(false)
    expect(backup.dailyKeep).toBe(7)
    expect(backup.weeklyKeep).toBe(4)
    expect(preflight.autoSend).toBe(false)

    render(<DeliveryCryptoPage language="zh" />)
    const encryptCheckbox = screen.getByLabelText(
      '启用项目本地加密（默认关闭）',
    ) as HTMLInputElement
    const lockCheckbox = screen.getByLabelText('启用应用锁（默认关闭）') as HTMLInputElement
    expect(encryptCheckbox.checked).toBe(false)
    expect(lockCheckbox.checked).toBe(false)

    fireEvent.click(screen.getByRole('tab', { name: '备份与恢复' }))
    const autoBackupCheckbox = screen.getByLabelText(
      '启用定时自动备份（默认关闭）',
    ) as HTMLInputElement
    expect(autoBackupCheckbox.checked).toBe(false)

    fireEvent.click(screen.getByRole('tab', { name: '离线交换与交付' }))
    expect(screen.getByText('禁止自动外发（仅本地生成）')).toBeTruthy()
  })
})

describe('Encryption & App Lock (H02 / H03)', () => {
  it('locks all 6 derived surfaces, blocks stale responses, and rejects wrong keys without leak', () => {
    render(<DeliveryCryptoPage language="zh" unlockPassphrase="secret-pass" />)

    expect(screen.getByText(/不支持在线找回密钥/)).toBeTruthy()
    expect(screen.getByText(/绝不修改或重加密用户原件/)).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: '立即锁定工作区' }))

    expect(screen.getByText('过期异步响应已阻断')).toBeTruthy()
    for (const surface of contractFixture.encryptionAndLock.derivedSurfacesCovered) {
      const node = document.querySelector(`[data-surface="${surface}"]`)
      expect(node).not.toBeNull()
      expect(node?.getAttribute('data-locked')).toBe('true')
    }

    // Wrong key rejects with zero leak and stays locked
    const passInput = screen.getByLabelText('解锁口令')
    fireEvent.change(passInput, { target: { value: 'wrong-key' } })
    fireEvent.click(screen.getByRole('button', { name: '验证口令并解锁' }))
    expect(screen.getByRole('alert').textContent).toContain('已拦截 1 次')
    expect(screen.getByText('过期异步响应已阻断')).toBeTruthy()

    // Pure helper guarantees no leak
    const locked = lockWorkspace(createDefaultEncryptionLockState())
    const failed = attemptUnlock(locked, 'wrong', 'secret-pass')
    expect(failed.accepted).toBe(false)
    expect(failed.leakedData).toBe(false)
    expect(failed.state.locked).toBe(true)
    expect(failed.state.staleResponseBlocked).toBe(true)

    // Correct key re-authenticates and unlocks
    fireEvent.change(passInput, { target: { value: 'secret-pass' } })
    fireEvent.click(screen.getByRole('button', { name: '验证口令并解锁' }))
    expect(screen.getByText('口令校验通过，已重新认证并解锁工作区。')).toBeTruthy()
    expect(screen.queryByText('过期异步响应已阻断')).toBeNull()
  })
})

describe('Backup & Verified Restore (H04)', () => {
  it('rejects backup destination inside project directory and verifies SHA-256 backups outside', () => {
    expect(
      validateBackupDestination('/Volumes/Work/RiversideProject', '/Volumes/Work/RiversideProject'),
    ).toEqual({ valid: false, reason: 'inside_project', targetPathOutsideProject: false })
    expect(
      validateBackupDestination(
        '/Volumes/Work/RiversideProject',
        '/Volumes/Work/RiversideProject/nested/backups',
      ),
    ).toEqual({ valid: false, reason: 'inside_project', targetPathOutsideProject: false })
    expect(
      validateBackupDestination(
        'C:\\Work\\ProjectA',
        'C:\\Work\\ProjectA\\sub\\..\\backups',
      ),
    ).toEqual({ valid: false, reason: 'inside_project', targetPathOutsideProject: false })
    expect(validateBackupDestination('/Volumes/Work/RiversideProject', '   ')).toEqual({
      valid: false,
      reason: 'empty',
      targetPathOutsideProject: false,
    })

    render(<DeliveryCryptoPage language="zh" initialTab="backup" />)

    const dailyInput = screen.getByLabelText('每日保留份数') as HTMLInputElement
    const weeklyInput = screen.getByLabelText('每周保留份数') as HTMLInputElement
    expect(dailyInput.value).toBe('7')
    expect(weeklyInput.value).toBe('4')

    const targetInput = screen.getByLabelText('备份目标路径（须位于项目目录外）')
    const runBtn = screen.getByRole('button', { name: '立即生成校验备份' }) as HTMLButtonElement

    fireEvent.change(targetInput, {
      target: { value: '/Volumes/Work/RiversideProject/local-backups' },
    })
    expect(screen.getByRole('alert').textContent).toContain('禁止将备份写入项目目录内部')
    expect(runBtn.disabled).toBe(true)

    fireEvent.change(targetInput, {
      target: { value: '/Volumes/ExternalUSB/WeaveBackups' },
    })
    expect(runBtn.disabled).toBe(false)
    fireEvent.click(runBtn)
    expect(screen.getByText(/SHA-256 一致/)).toBeTruthy()
  })
})

describe('Offline Exchange, Delivery Center & Reports (H05-H08, H14)', () => {
  it('renders keep-both conflicts, enforces incremental baseline, and blocks delivery on private/revoked items', () => {
    const basePlan = createDefaultExchangePlan()
    expect(canRunExchangePlan({ ...basePlan, baselineId: null }).reasons).toContain(
      'missing_baseline',
    )
    expect(canRunExchangePlan({ ...basePlan, isDeliveryDiffOnly: true }).reasons).toContain(
      'delivery_diff_not_incremental',
    )

    const blockedPreflight = {
      ...createDefaultDeliveryPreflight(),
      privateBlockedCount: 2,
      revokedBlockedCount: 1,
      missingBytesCount: 1,
    }
    const deliveryCheck = canRunDelivery(blockedPreflight)
    expect(deliveryCheck.allowed).toBe(false)
    expect(deliveryCheck.blockers).toContain('private_source_blocked')
    expect(deliveryCheck.blockers).toContain('revoked_source_blocked')
    expect(deliveryCheck.reproducibleClaimAllowed).toBe(false)

    render(<DeliveryCryptoPage language="zh" initialTab="exchange" />)

    // Keep-both conflict strategy is rendered
    expect(screen.getByText('图纸/总平面图.dwg')).toBeTruthy()
    expect(screen.getAllByText('保留双方 · 永不静默覆盖').length).toBeGreaterThanOrEqual(2)

    // Clearing baseline blocks incremental import
    const baselineInput = screen.getByLabelText('共同基线 ID')
    const importBtn = screen.getByRole('button', { name: '执行离线包导入' }) as HTMLButtonElement
    fireEvent.change(baselineInput, { target: { value: '' } })
    expect(importBtn.disabled).toBe(true)
    expect(screen.getByRole('alert').textContent).toContain('增量包必须指定共同基线 ID')

    // Restore baseline and perform idempotent import
    fireEvent.change(baselineInput, { target: { value: 'base-20261215-001' } })
    expect(importBtn.disabled).toBe(false)
    fireEvent.click(importBtn)
    expect(screen.getByText(/重复导入将自动幂等跳过/)).toBeTruthy()
    expect(importBtn.disabled).toBe(true)

    // Private/revoked sources block delivery generation
    const privateInput = screen.getByLabelText('待拦截私密来源数量')
    const deliveryBtn = screen.getByRole('button', { name: '演练交付预检' }) as HTMLButtonElement
    fireEvent.change(privateInput, { target: { value: '1' } })
    expect(deliveryBtn.disabled).toBe(true)
    expect(screen.getByRole('alert').textContent).toContain('交付预检未通过')

    fireEvent.change(privateInput, { target: { value: '0' } })
    fireEvent.change(screen.getByLabelText('已撤权来源数量'), { target: { value: '1' } })
    expect(deliveryBtn.disabled).toBe(true)

    fireEvent.change(screen.getByLabelText('已撤权来源数量'), { target: { value: '0' } })
    fireEvent.change(screen.getByLabelText('缺失字节原件数量'), { target: { value: '1' } })
    expect(screen.getByText(/不会宣称“可完整复现”/)).toBeTruthy()
    expect(deliveryBtn.disabled).toBe(false)
    fireEvent.click(deliveryBtn)
    expect(screen.getByText(/未生成交付包.*未执行任何自动外发/)).toBeTruthy()
  })

  it('supports all 3 report periods including custom range and all 5 report formats', () => {
    render(<DeliveryCryptoPage language="zh" initialTab="exchange" />)

    const periodSelect = screen.getByLabelText('统计周期') as HTMLSelectElement
    const formatSelect = screen.getByLabelText('报表格式') as HTMLSelectElement

    const periodValues = Array.from(periodSelect.options).map((o) => o.value)
    const formatValues = Array.from(formatSelect.options).map((o) => o.value)
    expect(periodValues).toEqual(contractFixture.deliveryAndReports.reportPeriods)
    expect(formatValues).toEqual(contractFixture.deliveryAndReports.reportFormats)

    fireEvent.change(periodSelect, { target: { value: 'custom' } })
    expect(screen.getByLabelText('起始日期')).toBeTruthy()
    expect(screen.getByLabelText('结束日期')).toBeTruthy()

    fireEvent.change(formatSelect, { target: { value: 'pdf_summary' } })
    fireEvent.click(screen.getByRole('button', { name: '生成离线报表' }))
    expect(
      screen.getByText('已本地生成 自定义周期（Custom） 汇总报表（格式：PDF 交付摘要）。'),
    ).toBeTruthy()
  })
})

describe('Freeze, Archive & Portable Mode (H09 / H10)', () => {
  it('blocks weave writes when frozen or portable drive disconnects without touching OS permissions', () => {
    const freeze = createDefaultFreezeArchiveState()
    const portable = createDefaultPortableModeStatus()
    const lock = createDefaultEncryptionLockState()

    expect(canWriteInWorkspace({ ...freeze, frozen: true }, portable, lock)).toEqual({
      allowed: false,
      reasons: ['frozen'],
    })
    expect(
      canWriteInWorkspace(freeze, { ...portable, enabled: true, driveConnected: false }, lock),
    ).toEqual({
      allowed: false,
      reasons: ['portable_disconnected'],
    })

    render(<DeliveryCryptoPage language="zh" initialTab="freeze" />)

    // Freeze toggle & OS permissions invariant
    expect(screen.getByText('解冻保持系统原权限')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: '冻结项目' }))
    expect(screen.getByText('已冻结（禁止织档写入）')).toBeTruthy()
    expect(screen.getByText(/项目已冻结：织档内写入操作已阻止/)).toBeTruthy()

    // Full archive check
    fireEvent.click(screen.getByRole('button', { name: '执行完整归档自检' }))
    expect(screen.getByText(/空环境中可独立恢复/)).toBeTruthy()

    // Portable enable + disconnect stops writes and alerts
    fireEvent.click(screen.getByLabelText('启用便携目录模式'))
    fireEvent.click(screen.getByLabelText('外置便携介质已连接'))
    expect(screen.getAllByRole('alert').some((el) => el.textContent?.includes('便携介质'))).toBe(
      true,
    )
    expect(screen.getByText(/严禁复制本地凭据/)).toBeTruthy()
    expect(screen.getByText(/macOS 上独立迁移便携目录后/)).toBeTruthy()

    // Switching to Backup tab confirms write button is blocked by freeze + portable disconnect
    fireEvent.click(screen.getByRole('tab', { name: '备份与恢复' }))
    expect(
      (screen.getByRole('button', { name: '立即生成校验备份' }) as HTMLButtonElement).disabled,
    ).toBe(true)
  })
})

describe('Exclusive .fw* Formats & Cross-Module Parity (H11 / H12 / H13)', () => {
  it('lists all 7 .fw* formats with unknown-version read-only badge and corrupted package rejection', () => {
    const defaults = createDefaultExclusiveFormats()
    expect(defaults.map((item) => item.extension)).toEqual(
      contractFixture.exclusiveFormats.extensions,
    )
    expect(defaults.every((item) => item.hijackGenericAssociations === false)).toBe(true)

    const futureFormat = defaults.find((item) => item.extension === '.fwplugin')!
    expect(evaluateExclusiveFormat(futureFormat)).toEqual({
      canRead: true,
      canWrite: false,
      status: 'readonly_future_version',
    })
    expect(evaluateExclusiveFormat({ ...futureFormat, corrupted: true })).toEqual({
      canRead: false,
      canWrite: false,
      status: 'rejected_corrupted',
    })

    render(<DeliveryCryptoPage language="zh" initialTab="formats" />)

    for (const ext of contractFixture.exclusiveFormats.extensions) {
      expect(screen.getByText(ext)).toBeTruthy()
    }
    expect(screen.getByText('未知高版本 · 仅只读降级')).toBeTruthy()
    expect(screen.getByText(/绝不劫持 PDF\/DWG\/DOCX 等通用文件关联/)).toBeTruthy()

    const projectRow = document.querySelector('[data-extension=".fwproject"]') as HTMLElement
    fireEvent.click(within(projectRow).getByRole('button', { name: '模拟损坏包拦截' }))
    expect(within(projectRow).getByText('损坏包 · 已拒绝打开')).toBeTruthy()
  })

  it('enforces cross-module space isolation, redaction, 8 verified modules, and search/report parity', () => {
    const items = createDefaultCrossModuleItems()
    const visibleAlpha = filterVisibleCrossModuleItems(items, { activeSpaceId: 'space-alpha' })
    expect(visibleAlpha).toHaveLength(8)
    expect(visibleAlpha.map((i) => i.module).sort()).toEqual(
      [...contractFixture.crossModule.verifiedModules].sort(),
    )
    expect(visibleAlpha.some((i) => i.redacted)).toBe(false)
    expect(visibleAlpha.some((i) => i.spaceId !== 'space-alpha')).toBe(false)

    // Locked workspace hides all cross-module entries
    expect(filterVisibleCrossModuleItems(items, { activeSpaceId: 'space-alpha', locked: true })).toEqual([])

    const parity = summarizeCrossModuleParity(items, { activeSpaceId: 'space-alpha' })
    expect(parity.parityMatched).toBe(true)
    expect(parity.hiddenOtherSpaceCount).toBe(1)
    expect(parity.hiddenRedactedCount).toBe(1)

    render(<DeliveryCryptoPage language="zh" initialTab="formats" />)
    expect(screen.getByText('已覆盖 19 类节点')).toBeTruthy()
    expect(screen.getByText('检索与报表口径一致（8 条）')).toBeTruthy()
    expect(screen.queryByText('内部报价敏感底稿（已脱敏）')).toBeNull()
    expect(screen.queryByText('另一空间：西区改造归档清单')).toBeNull()

    // Switch space to space-beta and verify isolation
    fireEvent.change(screen.getByLabelText('当前隔离空间'), { target: { value: 'space-beta' } })
    expect(screen.getByText('另一空间：西区改造归档清单')).toBeTruthy()
    expect(screen.queryByText('总平面图定稿 v3')).toBeNull()
  })
})

describe('Bilingual switching, keyboard navigation & zero modals', () => {
  it('switches cleanly between zh and en across all 5 tabs with arrow-key navigation and zero dialog elements', () => {
    function BilingualHost() {
      const [lang, setLang] = useState<DeliveryLanguage>('zh')
      return <DeliveryCryptoPage language={lang} onLanguageChange={setLang} />
    }

    const { container } = render(<BilingualHost />)

    expect(container.querySelector('dialog')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(screen.getByText('交付、加密与离线归档中心')).toBeTruthy()

    // Keyboard tab navigation across all 5 tabs
    const cryptoTab = screen.getByRole('tab', { name: '加密与锁定' })
    const backupTab = screen.getByRole('tab', { name: '备份与恢复' })
    const formatsTab = screen.getByRole('tab', { name: '专属格式与跨模块汇总' })

    cryptoTab.focus()
    fireEvent.keyDown(cryptoTab, { key: 'ArrowRight' })
    expect(backupTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(backupTab)

    fireEvent.keyDown(backupTab, { key: 'End' })
    expect(formatsTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(formatsTab)

    fireEvent.keyDown(formatsTab, { key: 'Home' })
    expect(cryptoTab.getAttribute('aria-selected')).toBe('true')

    // Switch to English
    fireEvent.click(screen.getByRole('button', { name: 'EN' }))
    expect(screen.getByText('Delivery, Encryption & Offline Archive Hub')).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Encryption & Lock' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Backup & Restore' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Exchange & Delivery' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Freeze, Archive & Portable' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: 'Formats & Cross-Module' })).toBeTruthy()

    // Visit every tab in English and ensure zero modal/dialog elements exist
    for (const tabName of [
      'Backup & Restore',
      'Exchange & Delivery',
      'Freeze, Archive & Portable',
      'Formats & Cross-Module',
    ]) {
      fireEvent.click(screen.getByRole('tab', { name: tabName }))
      expect(container.querySelector('dialog')).toBeNull()
      expect(screen.queryByRole('dialog')).toBeNull()
    }

    // Switch back to Chinese
    fireEvent.click(screen.getByRole('button', { name: '中文' }))
    expect(screen.getByText('交付、加密与离线归档中心')).toBeTruthy()
  })
})
