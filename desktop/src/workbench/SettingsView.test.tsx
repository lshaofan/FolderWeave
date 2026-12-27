// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { createDefaultHubState } from '../bridge/hub'
import { createDefaultThemePreferences } from '../bridge/platform'
import { SettingsView, type SettingsViewProps } from './SettingsView'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(cleanup)

function settings(initialSection: SettingsViewProps['initialSection'], overrides: Partial<SettingsViewProps> = {}) {
  const savePrefs = vi.fn()
  const state = overrides.state ?? createDefaultHubState('s')
  const props: SettingsViewProps = {
    state, session: 'session', readOnly: false, initialSection,
    language: 'en', currentVersion: '0.1.0', themePrefs: createDefaultThemePreferences(),
    onThemeChange: vi.fn(), onSavePrefs: async update => { savePrefs(update(state.prefs)); return true },
    onCreateBackup: vi.fn(), onRestoreBackup: vi.fn(), onExportPackage: vi.fn(), onImportPackage: vi.fn(),
    onImportLegacyProject: vi.fn(), onOpenLegacySuite: vi.fn(), onOpenSpaceFile: vi.fn(),
    ...overrides,
  }
  render(<SettingsView {...props} />)
  return { ...props, savePrefs }
}

it('shows the active theme and density in English and resets only appearance', () => {
  const themePrefs = {
    ...createDefaultThemePreferences(), activeTheme: 'song_qing' as const, density: 'compact' as const,
    highContrast: true, followSystem: false, reducedMotion: true, installedThemeName: 'Installed theme',
  }
  const { savePrefs, onThemeChange } = settings('appearance', { themePrefs })
  expect(screen.getByRole('button', { name: 'Song Qing', pressed: true })).toBeTruthy()
  expect(screen.getByRole('button', { name: /Compact/, pressed: true })).toBeTruthy()
  expect(screen.queryByText(/行高/)).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Restore default appearance' }))
  const { installedThemeName: _localOnly, ...defaults } = createDefaultThemePreferences()
  expect(onThemeChange).toHaveBeenCalledWith(defaults)
  expect(savePrefs).not.toHaveBeenCalled()
})

it('restores module visibility and ignore rules without altering adjacent preferences or records', () => {
  const state = createDefaultHubState('s')
  state.prefs = {
    ...state.prefs, sidebarShowTodos: false, sidebarShowKnowledge: false, sidebarShowLibrary: false,
    showHolidayCountdown: false, sidebarCollapsed: true, autoBackupEnabled: true, closeBehavior: 'quit',
    fileDisplay: { ...state.prefs.fileDisplay, hideCadBackup: false, customRules: ['*.render'], dropPolicy: 'move' },
  }
  const { savePrefs } = settings('sidebar', { state })
  fireEvent.click(screen.getByRole('button', { name: 'Restore default module visibility' }))
  expect(savePrefs).toHaveBeenNthCalledWith(1, {
    ...state.prefs, sidebarShowTodos: true, sidebarShowKnowledge: true, sidebarShowLibrary: true,
  })
  const content = screen.getByRole('main')
  content.scrollTop = 180
  fireEvent.click(screen.getByRole('button', { name: 'File Display' }))
  expect(screen.getByRole('button', { name: 'File Display', current: 'page' })).toBeTruthy()
  expect(content.scrollTop).toBe(0)
  fireEvent.click(screen.getByRole('button', { name: 'Restore default ignore rules' }))
  expect(savePrefs).toHaveBeenNthCalledWith(2, {
    ...state.prefs, fileDisplay: { ...createDefaultHubState().prefs.fileDisplay, dropPolicy: 'move' },
  })
})

it('moves stages by their identity and edits the chosen default progress', () => {
  const { state, savePrefs } = settings('projectStages')
  const [first, second, ...remaining] = state.prefs.stages
  const row = within(screen.getByRole('group', { name: first!.name }))
  expect(row.getByRole('button', { name: 'Move up' })).toHaveProperty('disabled', true)
  fireEvent.click(row.getByRole('button', { name: 'Move down' }))
  expect(savePrefs).toHaveBeenNthCalledWith(1, { ...state.prefs, stages: [second, first, ...remaining] })
  fireEvent.change(within(screen.getByRole('group', { name: second!.name })).getByRole('spinbutton', { name: 'Default progress' }), {
    target: { value: '68' },
  })
  expect(savePrefs).toHaveBeenNthCalledWith(2, {
    ...state.prefs, stages: [first, { ...second, defaultProgress: 68 }, ...remaining],
  })
})

it.each(['HANDOFF_BASE_MISMATCH', 'HANDOFF_CHECKSUM', 'TRANSFER_RESTORE_CONFLICT'])(
  'shows the applicable local backup recovery instructions for %s', async code => {
    const state = createDefaultHubState('s')
    state.backups = [{ id: 'backup', filename: 'local.json', sizeBytes: 1, createdAt: 0 }]
    const onRestoreBackup = vi.fn().mockRejectedValue({ code })
    settings('dataBackup', { state, language: 'zh', onRestoreBackup })
    fireEvent.click(screen.getByRole('button', { name: '恢复…' }))
    fireEvent.click(screen.getByRole('button', { name: '确认恢复' }))
    expect(onRestoreBackup).toHaveBeenCalledWith('backup')
    const hint = code === 'TRANSFER_RESTORE_CONFLICT' ? /备份与文件操作记录冲突/ : /无法核实本机交接记录与备份.*改选本机可核实的备份/
    expect(await screen.findByText(hint)).toBeTruthy()
  },
)
