import { targetId } from './model'
import { allowedBinding, defaultBindings, shortcutActions, type Bindings } from './shortcuts'

export const libraryGroups = ['pinned', 'favorites', 'recent'] as const
export const recentLimit = 64
export type LibraryGroup = typeof libraryGroups[number]
export type GroupPrefs = { id: LibraryGroup; collapsed: boolean; hidden: boolean; sort: 'usage' | 'name' }
type Preferences = {
  recent: string[]
  favorites: string[]
  pinned: string[]
  groups: GroupPrefs[]
  bindings: Bindings
}

export function defaultPreferences(): Preferences {
  return {
    recent: [], favorites: [], pinned: [], bindings: { ...defaultBindings },
    groups: libraryGroups.map(id => ({ id, collapsed: false, hidden: false, sort: 'usage' })),
  }
}

export function preferencesKey(scope?: string) {
  return targetId(scope) ? 'folderweave.commands.v1.' + scope : undefined
}

function ids(value: unknown) {
  if (!Array.isArray(value)) return []
  return [...new Set(value.filter(targetId))]
}

export function readPreferences(key?: string): Preferences {
  const state = defaultPreferences()
  if (!key) return state
  try {
    const encoded = localStorage.getItem(key)
    if (!encoded) return state
    const data = JSON.parse(encoded)
    if (!data || typeof data !== 'object') return state
    const groups: GroupPrefs[] = []
    if (Array.isArray(data.groups)) {
      for (const value of data.groups.slice(0, 3)) {
        const id = value?.id
        if (libraryGroups.includes(id) && !groups.some(group => group.id === id)) {
          groups.push({ id, collapsed: value.collapsed === true, hidden: value.hidden === true,
            sort: value.sort === 'name' ? 'name' : 'usage' })
        }
      }
    }
    state.groups = [...groups, ...state.groups.filter(group => !groups.some(saved => saved.id === group.id))]
    const bindings = { ...state.bindings }
    for (const action of shortcutActions) {
      const chord: unknown = data.bindings?.[action]
      if (allowedBinding(action, chord)) bindings[action] = chord
    }
    if (new Set(Object.values(bindings)).size === shortcutActions.length) state.bindings = bindings
    return { ...state, recent: ids(data.recent).slice(0, recentLimit), pinned: ids(data.pinned), favorites: ids(data.favorites) }
  } catch { return state }
}
