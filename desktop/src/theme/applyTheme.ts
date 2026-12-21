import { invoke } from '@tauri-apps/api/core'
import {
  createDefaultThemePreferences,
  DENSITY_MODES,
  THEME_IDS,
  type DensityMode,
  type ThemeId,
  type ThemePreferencesState,
} from '../bridge/platform'

export const THEME_STORAGE_KEY = 'folderweave.theme.v1'

const THEME_SET: ReadonlySet<string> = new Set(THEME_IDS)
const DENSITY_SET: ReadonlySet<string> = new Set(DENSITY_MODES)

function isThemeId(value: unknown): value is ThemeId {
  return typeof value === 'string' && THEME_SET.has(value)
}

function isDensityMode(value: unknown): value is DensityMode {
  return typeof value === 'string' && DENSITY_SET.has(value)
}

export function normalizeThemePrefs(raw: unknown): ThemePreferencesState {
  const defaults = createDefaultThemePreferences()
  if (!raw || typeof raw !== 'object') {
    return defaults
  }
  const record = raw as Record<string, unknown>
  return {
    activeTheme: isThemeId(record.activeTheme) ? record.activeTheme : defaults.activeTheme,
    followSystem:
      typeof record.followSystem === 'boolean' ? record.followSystem : defaults.followSystem,
    density: isDensityMode(record.density) ? record.density : defaults.density,
    highContrast:
      typeof record.highContrast === 'boolean' ? record.highContrast : defaults.highContrast,
    reducedMotion:
      typeof record.reducedMotion === 'boolean' ? record.reducedMotion : defaults.reducedMotion,
    installedThemeName:
      typeof record.installedThemeName === 'string' && record.installedThemeName.trim().length > 0
        ? record.installedThemeName.trim()
        : null,
  }
}

export function readStoredThemePrefs(): ThemePreferencesState {
  try {
    if (typeof localStorage === 'undefined') {
      return createDefaultThemePreferences()
    }
    const raw = localStorage.getItem(THEME_STORAGE_KEY)
    if (!raw) {
      return createDefaultThemePreferences()
    }
    return normalizeThemePrefs(JSON.parse(raw))
  } catch {
    return createDefaultThemePreferences()
  }
}

export function saveThemePrefsLocal(prefs: ThemePreferencesState): void {
  const normalized = normalizeThemePrefs(prefs)
  try {
    if (typeof localStorage === 'undefined') return
    localStorage.setItem(THEME_STORAGE_KEY, JSON.stringify(normalized))
  } catch {
    // Ignore storage quota or restricted-context failures gracefully.
  }
}

export function applyThemeToDocument(prefs: ThemePreferencesState): void {
  if (typeof document === 'undefined' || !document.documentElement) return
  const normalized = normalizeThemePrefs(prefs)
  const root = document.documentElement
  root.setAttribute('data-theme', normalized.activeTheme)
  root.setAttribute('data-density', normalized.density)
  root.setAttribute('data-high-contrast', normalized.highContrast ? 'true' : 'false')
  root.setAttribute('data-reduced-motion', normalized.reducedMotion ? 'true' : 'false')
  root.setAttribute('data-follow-system', normalized.followSystem ? 'true' : 'false')
}

export async function loadHostThemePrefs(session?: string): Promise<ThemePreferencesState> {
  const local = readStoredThemePrefs()
  try {
    const reply = await invoke<unknown>('platform_prefs_read', {
      version: 1,
      ...(session ? { session } : {}),
    })
    if (reply && typeof reply === 'object') {
      const record = reply as Record<string, unknown>
      const candidate =
        record.themePreferences ?? record.theme ?? record.prefs ?? record
      if (candidate && typeof candidate === 'object' && 'activeTheme' in candidate) {
        const normalized = normalizeThemePrefs(candidate)
        saveThemePrefsLocal(normalized)
        return normalized
      }
    }
  } catch {
    // Non-Tauri browser, Vitest, or host without platform_prefs_read: fall back to localStorage.
  }
  return local
}

export async function saveHostThemePrefs(
  session: string | undefined,
  prefs: ThemePreferencesState,
): Promise<ThemePreferencesState> {
  const normalized = normalizeThemePrefs(prefs)
  saveThemePrefsLocal(normalized)
  try {
    await invoke<unknown>('platform_prefs_save', {
      version: 1,
      ...(session ? { session } : {}),
      themePreferences: normalized,
      prefs: normalized,
    })
  } catch {
    // Non-Tauri browser, Vitest, or host without platform_prefs_save: localStorage already updated.
  }
  return normalized
}
