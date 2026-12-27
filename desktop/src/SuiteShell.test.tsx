// @vitest-environment jsdom
import { useState } from 'react'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
// @ts-expect-error -- @types/node is not in desktop/tsconfig.json types
import fs from 'node:fs'
import {
  createDefaultThemePreferences,
  DENSITY_MODES,
  THEME_IDS,
  type ThemeChange,
  type ThemePreferencesState,
} from './bridge/platform'
import {
  applyThemeToDocument,
  loadHostThemePrefs,
  readStoredThemePrefs,
  saveHostThemePrefs,
  saveThemePrefsLocal,
  THEME_STORAGE_KEY,
} from './theme/applyTheme'
import { deliveryCopy } from './DeliveryCopy'
import { knowledgeCopy } from './KnowledgeCopy'
import { platformCopy } from './PlatformCopy'
import { previewCopy } from './PreviewCopy'
import { SUITE_CATALOG, SuiteWorkspace, type SuiteId } from './SuiteDrawer'

const invokeMock = vi.fn()

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}))

beforeEach(() => {
  invokeMock.mockReset()
  invokeMock.mockRejectedValue(new Error('non-tauri test environment'))
  localStorage.clear()
  const root = document.documentElement
  root.removeAttribute('data-theme')
  root.removeAttribute('data-density')
  root.removeAttribute('data-high-contrast')
  root.removeAttribute('data-reduced-motion')
  root.removeAttribute('data-follow-system')
})

afterEach(() => {
  cleanup()
})

describe('Theme runtime controller (applyTheme.ts)', () => {
  it('applies data-theme, data-density, data-high-contrast, data-reduced-motion, and data-follow-system across all 4 themes and 3 densities', () => {
    const root = document.documentElement

    for (const activeTheme of THEME_IDS) {
      for (const density of DENSITY_MODES) {
        const prefs: ThemePreferencesState = {
          activeTheme,
          density,
          followSystem: activeTheme === 'su_bai',
          highContrast: density === 'relaxed',
          reducedMotion: activeTheme === 'mo_ye',
          installedThemeName: null,
        }

        applyThemeToDocument(prefs)

        expect(root.getAttribute('data-theme')).toBe(activeTheme)
        expect(root.getAttribute('data-density')).toBe(density)
        expect(root.getAttribute('data-follow-system')).toBe(String(prefs.followSystem))
        expect(root.getAttribute('data-high-contrast')).toBe(String(prefs.highContrast))
        expect(root.getAttribute('data-reduced-motion')).toBe(String(prefs.reducedMotion))
      }
    }
  })

  it('round-trips theme preferences through localStorage and recovers from corrupted data', () => {
    const custom: ThemePreferencesState = {
      activeTheme: 'zhi_mo',
      followSystem: false,
      density: 'compact',
      highContrast: true,
      reducedMotion: true,
      installedThemeName: 'archival-paper',
    }

    saveThemePrefsLocal(custom)
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeTruthy()
    expect(readStoredThemePrefs()).toEqual(custom)

    // Corrupted JSON falls back cleanly to defaults
    localStorage.setItem(THEME_STORAGE_KEY, '{not-valid-json')
    expect(readStoredThemePrefs()).toEqual(createDefaultThemePreferences())

    // Invalid enum values fall back cleanly to valid defaults
    localStorage.setItem(
      THEME_STORAGE_KEY,
      JSON.stringify({ activeTheme: 'neon_invalid', density: 'huge', highContrast: 'yes' }),
    )
    expect(readStoredThemePrefs()).toEqual(createDefaultThemePreferences())
  })

  it('uses the system appearance base even after a different manual theme was saved', () => {
    const prefs = { ...createDefaultThemePreferences(), activeTheme: 'mo_ye' as const }
    applyThemeToDocument(prefs)
    expect(document.documentElement.getAttribute('data-theme')).toBe('su_bai')
    expect(document.documentElement.getAttribute('data-follow-system')).toBe('true')
    applyThemeToDocument({ ...prefs, followSystem: false })
    expect(document.documentElement.getAttribute('data-theme')).toBe('mo_ye')
  })

  it('keeps the local fallback when Tauri is absent and reads older host responses', async () => {
    const localPrefs: ThemePreferencesState = {
      activeTheme: 'song_qing',
      followSystem: false,
      density: 'relaxed',
      highContrast: false,
      reducedMotion: true,
      installedThemeName: null,
    }

    saveThemePrefsLocal(localPrefs)
    invokeMock.mockRejectedValueOnce('Command platform_appearance_patch not found')
    const saved = await saveHostThemePrefs('session-1', { density: 'relaxed' }, () => true)
    expect(saved).toBeUndefined()
    expect(readStoredThemePrefs()).toEqual(localPrefs)

    const fallbackLoaded = await loadHostThemePrefs('session-1')
    expect(fallbackLoaded).toBeUndefined()

    const hostPrefs: ThemePreferencesState = {
      activeTheme: 'mo_ye',
      followSystem: false,
      density: 'compact',
      highContrast: true,
      reducedMotion: false,
      installedThemeName: 'host-custom',
    }
    invokeMock.mockResolvedValueOnce({ version: 1, themePreferences: hostPrefs })

    const loadedFromHost = await loadHostThemePrefs('session-1')
    expect(loadedFromHost).toEqual({ prefs: hostPrefs, supportsSave: false })
    expect(readStoredThemePrefs()).toEqual(localPrefs)
    expect(invokeMock.mock.calls.some(([command]) => command === 'platform_prefs_save')).toBe(false)
  })
})

describe('SuiteWorkspace modal-free navigation shell', () => {
  function renderSuiteHost(options?: {
    initialSuite?: SuiteId
    language?: 'zh' | 'en'
    cursor?: string
    onClose?: () => void
    onThemeChange?: ThemeChange
  }) {
    const onClose = options?.onClose ?? vi.fn()
    const onThemeChangeSpy = options?.onThemeChange ?? vi.fn()

    function Host() {
      const [activeSuite, setActiveSuite] = useState<SuiteId>(options?.initialSuite ?? 'delivery')
      const [themePrefs, setThemePrefs] = useState<ThemePreferencesState>(
        createDefaultThemePreferences,
      )

      return (
        <SuiteWorkspace
          activeSuite={activeSuite}
          onSelectSuite={setActiveSuite}
          onClose={onClose}
          session="test-session"
          cursor={options?.cursor ?? 'folder-cursor-1'}
          language={options?.language ?? 'zh'}
          currentVersion="1.4.0"
          themePrefs={themePrefs}
          onThemeChange={patch => {
            setThemePrefs(current => ({ ...current, ...patch }))
            onThemeChangeSpy(patch)
          }}
        />
      )
    }

    const utils = render(<Host />)
    return { ...utils, onClose, onThemeChangeSpy }
  }

  it('exposes all 7 suite entries in SUITE_CATALOG with bilingual metadata and keywords', () => {
    expect(SUITE_CATALOG.map((item) => item.id)).toEqual([
      'preview',
      'safety',
      'proPreview',
      'work',
      'knowledge',
      'delivery',
      'platform',
    ])
    for (const entry of SUITE_CATALOG) {
      expect(entry.zhLabel.length).toBeGreaterThan(0)
      expect(entry.enLabel.length).toBeGreaterThan(0)
      expect(entry.zhDesc.length).toBeGreaterThan(0)
      expect(entry.enDesc.length).toBeGreaterThan(0)
      expect(entry.keywords.length).toBeGreaterThan(0)
    }
  })

  it('renders all 7 suite navigation buttons in both zh and en with zero dialog/modal elements', async () => {
    const zhView = renderSuiteHost({ language: 'zh', initialSuite: 'delivery' })
    expect(zhView.container.querySelector('dialog')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()

    for (const entry of SUITE_CATALOG) {
      expect(screen.getByRole('tab', { name: entry.zhLabel })).toBeTruthy()
    }
    expect(await screen.findByText(deliveryCopy.zh.title)).toBeTruthy()
    zhView.unmount()

    const enView = renderSuiteHost({ language: 'en', initialSuite: 'delivery' })
    expect(enView.container.querySelector('dialog')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()

    for (const entry of SUITE_CATALOG) {
      expect(screen.getByRole('tab', { name: entry.enLabel })).toBeTruthy()
    }
    expect(await screen.findByText(deliveryCopy.en.title)).toBeTruthy()
  })

  it('switches cleanly between suites (delivery, platform, knowledge, preview) without modal dialogs', async () => {
    const { container } = renderSuiteHost({ language: 'zh', initialSuite: 'delivery' })

    expect(await screen.findByText(deliveryCopy.zh.title)).toBeTruthy()

    // Switch to platform suite
    fireEvent.click(screen.getByRole('tab', { name: '外观与平台' }))
    expect(await screen.findByText(platformCopy.zh.title)).toBeTruthy()
    expect(screen.getByTestId('suite-theme-toolbar')).toBeTruthy()

    // Switch to knowledge suite
    fireEvent.click(screen.getByRole('tab', { name: '知识与资料' }))
    expect(await screen.findByRole('heading', { name: knowledgeCopy.zh.title })).toBeTruthy()

    // Switch to preview suite and verify inline guidance banner
    fireEvent.click(screen.getByRole('tab', { name: '预览与组件' }))
    expect(screen.getByTestId('preview-guidance-banner')).toBeTruthy()
    await waitFor(() => {
      expect(screen.getByRole('heading', { name: previewCopy.zh.shellTitle })).toBeTruthy()
    })

    expect(container.querySelector('dialog')).toBeNull()
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('calls onClose on Back button and Escape key, but ignores Escape while editing inputs', async () => {
    const onClose = vi.fn()
    renderSuiteHost({ language: 'zh', initialSuite: 'platform', onClose })

    expect(await screen.findByText(platformCopy.zh.title)).toBeTruthy()

    // Back button closes workspace
    fireEvent.click(screen.getByTestId('suite-back-btn'))
    expect(onClose).toHaveBeenCalledTimes(1)

    // Escape on non-editable element closes workspace
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(onClose).toHaveBeenCalledTimes(2)

    // Escape inside a text input must NOT trigger onClose
    const textInput = screen.getByLabelText(platformCopy.zh.themesSection.packageNameLabel)
    textInput.focus()
    fireEvent.keyDown(textInput, { key: 'Escape' })
    expect(onClose).toHaveBeenCalledTimes(2)
  })

  it('supports keyboard Arrow/Home/End navigation across suite tabs and shows folder vs workspace scope badge', async () => {
    const folderView = renderSuiteHost({
      language: 'zh',
      initialSuite: 'preview',
      cursor: 'cursor-abc',
    })
    expect(screen.getByTestId('suite-scope-badge').getAttribute('data-scope')).toBe('folder')
    expect(screen.getByTestId('suite-scope-badge').textContent).toContain('已绑定当前目录')

    const previewTab = screen.getByRole('tab', { name: '预览与组件' })
    const safetyTab = screen.getByRole('tab', { name: '安全与恢复' })
    const platformTab = screen.getByRole('tab', { name: '外观与平台' })

    previewTab.focus()
    fireEvent.keyDown(previewTab, { key: 'ArrowRight' })
    expect(safetyTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(safetyTab)

    fireEvent.keyDown(safetyTab, { key: 'End' })
    expect(platformTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(platformTab)

    fireEvent.keyDown(platformTab, { key: 'Home' })
    expect(previewTab.getAttribute('aria-selected')).toBe('true')
    expect(document.activeElement).toBe(previewTab)

    folderView.unmount()

    renderSuiteHost({ language: 'en', initialSuite: 'delivery', cursor: '' })
    expect(screen.getByTestId('suite-scope-badge').getAttribute('data-scope')).toBe('workspace')
    expect(screen.getByTestId('suite-scope-badge').textContent).toContain('Workspace-level view')
  })

  it('updates global theme preferences via ThemeToolbar on the platform suite', async () => {
    const onThemeChange = vi.fn()
    renderSuiteHost({ language: 'zh', initialSuite: 'platform', onThemeChange })

    expect(await screen.findByText('平台偏好、诊断与发布就绪中心')).toBeTruthy()
    const toolbar = screen.getByTestId('suite-theme-toolbar')

    const zhiMoBtn = toolbar.querySelector('[data-quick-theme="zhi_mo"]') as HTMLButtonElement
    fireEvent.click(zhiMoBtn)
    expect(onThemeChange).toHaveBeenLastCalledWith(
      { activeTheme: 'zhi_mo', followSystem: false },
    )

    const compactBtn = toolbar.querySelector('[data-quick-density="compact"]') as HTMLButtonElement
    fireEvent.click(compactBtn)
    expect(onThemeChange).toHaveBeenLastCalledWith({ density: 'compact' })
    expect(zhiMoBtn.getAttribute('aria-pressed')).toBe('true')

    const highContrastBox = screen.getByLabelText('高对比度')
    fireEvent.click(highContrastBox)
    expect(onThemeChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ highContrast: true }),
    )
  })
})

describe('CSS token hygiene & theme stylesheet definitions', () => {
  it('uses semantic CSS tokens only in suite-shell.css with zero hardcoded hex, rgb, or hsl colors', () => {
    const cssText = fs.readFileSync('src/styles/suite-shell.css', 'utf8') as string
    expect(cssText).not.toMatch(/#[0-9a-fA-F]{3,8}\b/)
    expect(cssText).not.toMatch(/\brgba?\s*\(/i)
    expect(cssText).not.toMatch(/\bhsla?\s*\(/i)
    expect(cssText).toContain('var(--surface)')
    expect(cssText).toContain('var(--shell)')
    expect(cssText).toContain('var(--accent)')
    expect(cssText).toContain('var(--line)')
  })

  it('defines all 4 official themes, follow-system dark mode, 3 density row heights, high-contrast, and reduced-motion in themes.css', () => {
    const cssText = fs.readFileSync('src/styles/themes.css', 'utf8') as string
    for (const themeId of THEME_IDS) {
      expect(cssText).toContain(`:root[data-theme='${themeId}']`)
    }
    expect(cssText).toContain(":root[data-follow-system='true']")
    expect(cssText).toContain('@media (prefers-color-scheme: dark)')
    expect(cssText).toContain(":root[data-density='compact']")
    expect(cssText).toContain('--row-height: 32px;')
    expect(cssText).toContain(":root[data-density='comfortable']")
    expect(cssText).toContain('--row-height: 38px;')
    expect(cssText).toContain(":root[data-density='relaxed']")
    expect(cssText).toContain('--row-height: 44px;')
    expect(cssText).toContain(":root[data-high-contrast='true']")
    expect(cssText).toContain(":root[data-reduced-motion='true']")
  })

  it('uses the selected density in workbench project rows, tasks and settings', () => {
    const cssText = fs.readFileSync('src/styles/hub.css', 'utf8') as string
    expect(cssText).toMatch(/\.hub-list-table td\s*\{[^}]*padding:\s*var\(--density-pad-y\)/)
    expect(cssText).toMatch(/\.hub-todo-row\s*\{[^}]*min-height:\s*var\(--row-height\)/)
    expect(cssText).toMatch(/\.hub-settings-nav-item\s*\{[^}]*min-height:\s*var\(--row-height\)/)
  })
})
