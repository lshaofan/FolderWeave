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

function storageKey(spaceId?: string) {
  return spaceId === undefined ? THEME_STORAGE_KEY : `${THEME_STORAGE_KEY}.${spaceId}`
}

export function readCachedThemePrefs(spaceId?: string): ThemePreferencesState | undefined {
  try {
    if (typeof localStorage === 'undefined') return undefined
    const raw = localStorage.getItem(storageKey(spaceId))
    return raw ? normalizeThemePrefs(JSON.parse(raw)) : undefined
  } catch {
    return undefined
  }
}

export function readStoredThemePrefs(spaceId?: string): ThemePreferencesState {
  return readCachedThemePrefs(spaceId) ?? createDefaultThemePreferences()
}

export function saveThemePrefsLocal(prefs: ThemePreferencesState, spaceId?: string): void {
  const normalized = normalizeThemePrefs(prefs)
  try {
    if (typeof localStorage === 'undefined') return
    localStorage.setItem(storageKey(spaceId), JSON.stringify(normalized))
  } catch {
    // Ignore storage quota or restricted-context failures gracefully.
  }
}

export function applyThemeToDocument(prefs: ThemePreferencesState): void {
  if (typeof document === 'undefined' || !document.documentElement) return
  const normalized = normalizeThemePrefs(prefs)
  const root = document.documentElement
  root.setAttribute('data-theme', normalized.followSystem ? 'su_bai' : normalized.activeTheme)
  root.setAttribute('data-density', normalized.density)
  root.setAttribute('data-high-contrast', normalized.highContrast ? 'true' : 'false')
  root.setAttribute('data-reduced-motion', normalized.reducedMotion ? 'true' : 'false')
  root.setAttribute('data-follow-system', normalized.followSystem ? 'true' : 'false')
}

type Appearance = Omit<ThemePreferencesState, 'installedThemeName'>
export type AppearancePatch = Partial<Appearance>
type WirePlatformPrefs = Appearance & {
  version: 1
  globalShortcutsEnabled: boolean
  contextMenuEnabled: boolean
  localAiEnabled: boolean
}

function appearanceFields(prefs: ThemePreferencesState): Appearance {
  const { activeTheme, followSystem, density, highContrast, reducedMotion } = prefs
  return { activeTheme, followSystem, density, highContrast, reducedMotion }
}

function themeRecord(value: unknown): Record<string, unknown> | undefined {
  if (!value || typeof value !== 'object') return undefined
  const record = value as Record<string, unknown>
  const candidate = record.themePreferences ?? record.theme ?? record.prefs ?? record
  if (!candidate || typeof candidate !== 'object' || !('activeTheme' in candidate) || !isThemeId(candidate.activeTheme)) return undefined
  return candidate as Record<string, unknown>
}

function wirePrefs(record: Record<string, unknown> | undefined): WirePlatformPrefs | undefined {
  if (record?.version !== 1 || !isDensityMode(record.density) || typeof record.followSystem !== 'boolean' ||
      typeof record.highContrast !== 'boolean' || typeof record.reducedMotion !== 'boolean' ||
      typeof record.globalShortcutsEnabled !== 'boolean' || typeof record.contextMenuEnabled !== 'boolean' ||
      typeof record.localAiEnabled !== 'boolean') return undefined
  return { version: 1, ...appearanceFields(normalizeThemePrefs(record)), globalShortcutsEnabled: record.globalShortcutsEnabled,
    contextMenuEnabled: record.contextMenuEnabled, localAiEnabled: record.localAiEnabled }
}

export async function loadHostThemePrefs(session: string) {
  try {
    const record = themeRecord(await invoke<unknown>('platform_prefs_read', { version: 1, session }))
    return record ? { prefs: normalizeThemePrefs(record), supportsSave: !!wirePrefs(record) } : undefined
  } catch {
    return undefined
  }
}

export async function saveHostThemePrefs(
  session: string,
  patch: AppearancePatch,
  current: () => boolean,
): Promise<ThemePreferencesState | undefined> {
  if (!current()) return undefined
  try {
    const saved = wirePrefs(themeRecord(await invoke<unknown>('platform_appearance_patch', { version: 1, session, patch })))
    if (!saved) throw { code: 'INVALID_PREFS_REPLY' }
    return normalizeThemePrefs(saved)
  } catch (cause) {
    if (cause === 'Command platform_appearance_patch not found') return undefined
    throw cause
  }
}
