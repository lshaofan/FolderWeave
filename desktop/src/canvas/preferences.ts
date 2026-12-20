import { layoutModes, type LayoutMode, type Point } from './layout'
import { groupModes, type GroupMode } from './projection'

export type Language = 'zh' | 'en'
export const shortcutOptions = {
  fit: ['Shift+1', 'Shift+3'],
  focus: ['Shift+2', 'Shift+4'],
  rename: ['F2', 'F4'],
  preview: ['Space', 'Shift+P'],
  search: ['Mod+F', 'Shift+/'],
} as const
export type Shortcut = keyof typeof shortcutOptions
export type Shortcuts = Record<Shortcut, string>

export type Preferences = {
  mode: LayoutMode
  grouping: GroupMode
  minimap: boolean
  locked: ReadonlyMap<string, Point>
  positions: Partial<Record<LayoutMode, ReadonlyMap<string, Point>>>
  shortcuts: Shortcuts
}
const prefix = 'folderweave:canvas-layout:v1:'
const defaultShortcuts = {
  fit: 'Shift+1', focus: 'Shift+2', rename: 'F2', preview: 'Space', search: 'Mod+F',
}

function points(value: unknown) {
  const result = new Map<string, Point>()
  if (!Array.isArray(value)) return result
  for (const entry of value) {
    if (!Array.isArray(entry)) continue
    const [id, x, y] = entry as unknown[]
    if (typeof id !== 'string' || id.length > 512 || id.startsWith(':') && id !== ':root' ||
        typeof x !== 'number' || !Number.isFinite(x) || Math.abs(x) > 1e8 ||
        typeof y !== 'number' || !Number.isFinite(y) || Math.abs(y) > 1e8) continue
    result.set(id, { x, y })
  }
  return result
}

export function readPreferences(key: string | undefined, mode: LayoutMode): Preferences {
  const fallback: Preferences = {
    mode, grouping: 'none', minimap: true, locked: new Map(), positions: {}, shortcuts: { ...defaultShortcuts },
  }
  if (!key) return fallback
  try {
    const data = JSON.parse(localStorage.getItem(prefix + key) ?? 'null')
    if (!data || typeof data !== 'object') return fallback
    for (const layout of layoutModes) {
      if (data.positions?.[layout]) fallback.positions[layout] = points(data.positions[layout])
    }
    for (const name of Object.keys(shortcutOptions) as Shortcut[]) {
      const value = data.shortcuts?.[name]
      if ((shortcutOptions[name] as readonly string[]).includes(value)) fallback.shortcuts[name] = value
    }
    return {
      ...fallback,
      mode: layoutModes.includes(data.mode) ? data.mode : mode,
      grouping: groupModes.includes(data.grouping) ? data.grouping : 'none',
      minimap: data.minimap !== false,
      locked: points(data.locked),
    }
  } catch {
    return fallback
  }
}

export function savePreferences(key: string | undefined, preferences: Preferences) {
  if (!key) return true
  const serialize = (positions: ReadonlyMap<string, Point>) =>
    [...positions].map(([id, { x, y }]) => [id, Math.round(x * 10) / 10, Math.round(y * 10) / 10])
  const positions = Object.fromEntries(layoutModes.flatMap(mode => {
    const points = preferences.positions[mode]
    return points?.size ? [[mode, serialize(points)]] : []
  }))
  try {
    localStorage.setItem(prefix + key, JSON.stringify({
      mode: preferences.mode, grouping: preferences.grouping, minimap: preferences.minimap,
      locked: serialize(preferences.locked), positions, shortcuts: preferences.shortcuts,
    }))
    return true
  } catch {
    return false
  }
}

export function shortcutLabel(key: string) {
  const apple = typeof navigator !== 'undefined' && /Mac/i.test(navigator.platform)
  return key.replace('Mod+', apple ? '⌘' : 'Ctrl+')
}
