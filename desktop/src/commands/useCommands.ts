import { useCallback, useEffect, useRef, useState } from 'react'
import { targetId, type CommandResult, type CommandTarget, type LayoutCommands, type PaletteMode } from './model'
import { preferencesKey, readPreferences, recentLimit, type GroupPrefs, type LibraryGroup } from './preferences'
import { bindingIssue, defaultBindings, shortcutAction, type ShortcutAction } from './shortcuts'

type AppAction = 'search' | 'open' | 'create' | 'find' | 'settings' | 'inbox' | 'workspaceFile'

type Options = {
  scope?: string
  blocked: boolean
  actions: Partial<Record<AppAction, (query?: string) => CommandResult>>
  targets?: readonly CommandTarget[]
  loading?: boolean
  failed?: boolean
}
const emptyTabs = { open: [] as CommandTarget[], closed: [] as CommandTarget[] }

export function useCommands({ scope, blocked, actions, targets, loading, failed }: Options) {
  const key = preferencesKey(scope)
  const [saved, setSaved] = useState(() => ({ key, value: readPreferences(key) }))
  const preferences = saved.key === key ? saved.value : readPreferences(key)
  const current = useRef({ key, value: preferences })
  current.current = { key, value: preferences }
  const [storageError, setStorageError] = useState<{ key?: string } | null>(null)
  const [dialog, setDialog] = useState<{ scope?: string; mode: PaletteMode; seed:string } | null>(null)
  const mode = dialog && dialog.scope === scope ? dialog.mode : null
  const origin = useRef<HTMLElement | null>(null)
  const layouts = useRef(new Set<() => LayoutCommands>())
  const blurred = useRef(false)
  const [tabs, setTabs] = useState<{ scope?: string; mode: PaletteMode; generation: number;
    value: typeof emptyTabs; failed: boolean } | null>(null)
  const [layoutGeneration, refreshLayout] = useState(0)

  useEffect(() => {
    function storage(event: StorageEvent) {
      if (event.key === key || event.key === null) {
        const value = readPreferences(key)
        current.current = { key, value }
        setSaved({ key, value })
      }
    }
    if (key) window.addEventListener('storage', storage)
    return () => window.removeEventListener('storage', storage)
  }, [key])

  useEffect(() => {
    if (!mode || mode === 'settings') return
    const sources = [...layouts.current].map(source => source())
    let live = true
    setTabs(null)
    if (!blurred.current && !document.hidden && sources.length) {
      void Promise.allSettled(sources.map(source => source.load())).then(results => {
        if (!live) return
        const lists = results.flatMap(result => result.status === 'fulfilled' ? [result.value] : [])
        setTabs({ scope, mode, generation: layoutGeneration,
          value: { open: lists.flatMap(list => list.open), closed: lists.flatMap(list => list.closed) },
          failed: results.some(result => result.status === 'rejected') || lists.some(list => list.failed) })
      })
    } else if (!sources.length) setTabs({ scope, mode, generation: layoutGeneration, value: emptyTabs, failed: false })
    function changed() { refreshLayout(value => value + 1) }
    function blur() { blurred.current = true; changed() }
    function focus() { blurred.current = false; changed() }
    window.addEventListener('folderweave-change', changed)
    window.addEventListener('blur', blur)
    window.addEventListener('focus', focus)
    document.addEventListener('visibilitychange', changed)
    return () => {
      live = false
      window.removeEventListener('folderweave-change', changed)
      window.removeEventListener('blur', blur)
      window.removeEventListener('focus', focus)
      document.removeEventListener('visibilitychange', changed)
    }
  }, [mode, scope, layoutGeneration])

  const registerLayout = useCallback((source: () => LayoutCommands) => {
    layouts.current.add(source)
    refreshLayout(value => value + 1)
    return () => {
      layouts.current.delete(source)
      refreshLayout(value => value + 1)
    }
  }, [])

  function update(updatePreferences: (previous: typeof preferences) => typeof preferences) {
    if (current.current.key !== key) return
    const value = updatePreferences(current.current.value)
    current.current = { key, value }
    setSaved({ key, value })
    if (!key) return
    try {
      localStorage.setItem(key, JSON.stringify(value))
      setStorageError(null)
    } catch { setStorageError({ key }) }
  }

  function record(id?: string) {
    if (!targetId(id)) return
    update(previous => ({ ...previous, recent: [id, ...previous.recent.filter(item => item !== id)].slice(0, recentLimit) }))
  }

  function toggle(group: 'favorites' | 'pinned', id: string) {
    if (!targetId(id)) return
    update(previous => ({ ...previous,
      [group]: previous[group].includes(id) ? previous[group].filter(item => item !== id) : [id, ...previous[group]],
    }))
  }

  function setGroup(id: LibraryGroup, change: Partial<Omit<GroupPrefs, 'id'>>) {
    update(previous => ({ ...previous, groups: previous.groups.map(group => group.id === id ? { ...group, ...change } : group) }))
  }

  function moveGroup(id: LibraryGroup, by: number) {
    update(previous => {
      const groups = [...previous.groups]
      const index = groups.findIndex(group => group.id === id)
      const to = index + by
      if (to < 0 || to >= groups.length) return previous
      const [group] = groups.splice(index, 1)
      groups.splice(to, 0, group!)
      return { ...previous, groups }
    })
  }

  function changeBinding(action: ShortcutAction, chord: string) {
    const issue = bindingIssue(action, chord, current.current.value.bindings)
    if (!issue) update(previous => ({ ...previous, bindings: { ...previous.bindings, [action]: chord } }))
    return issue
  }

  function show(next: PaletteMode, seed='') {
    if (blocked || document.querySelector('.space-panel')) return
    if (!mode || mode === 'settings') blurred.current = false
    if (!mode) origin.current = document.activeElement instanceof HTMLElement ? document.activeElement : null
    setDialog({ scope, mode: next, seed })
  }

  function close(restoreFocus = true) {
    setDialog(null)
    setTabs(null)
    const target = origin.current
    if (restoreFocus && target) requestAnimationFrame(() => {
      if (document.activeElement === document.body) target.focus()
    })
    origin.current = null
  }

  function dispatch(action: ShortcutAction, query?: string) {
    const layout = [...layouts.current].map(source => source()).find(source => source.active)
    if (action === 'restore') return layout?.canRestore ? layout.restoreLatest() : false
    if (action === 'find') {
      if (actions.find) return actions.find()
      if (layout?.canFind) return layout.find()
      show('quick')
      return
    }
    if (action === 'commands' || action === 'settings' || action === 'quick' || action === 'switch') {
      show(action)
      return
    }
    const execute = actions[action]
    return execute ? execute(query) : false
  }

  useEffect(() => {
    function keyboard(event: KeyboardEvent) {
      if (blocked || mode || document.querySelector('.space-panel')) return
      const action = shortcutAction(event, preferences.bindings)
      if (!action) return
      // 画布的按键处理在冒泡到 window 之前执行。
      if ((action === 'open' || action === 'create' || action === 'search') && !actions[action]) return
      const result = dispatch(action)
      if (result !== false) event.preventDefault()
    }
    window.addEventListener('keydown', keyboard)
    return () => window.removeEventListener('keydown', keyboard)
  })

  const visibleTabs = tabs && tabs.scope === scope && tabs.mode === mode && tabs.generation === layoutGeneration ? tabs : null
  const activeLayout = [...layouts.current].map(source => source()).find(source => source.active)
  return { mode, seed:dialog?.seed, show, close, blocked, actions, dispatch, targets: targets ?? [], preferences, record, toggle,
    setGroup, moveGroup, clearHistory: () => update(previous => ({ ...previous, recent: [] })),
    storageError: !!storageError && storageError.key === key, changeBinding,
    resetBindings: () => update(previous => ({ ...previous, bindings: { ...defaultBindings } })),
    loading: loading || (mode !== null && mode !== 'settings' && !visibleTabs),
    failed: failed || visibleTabs?.failed, tabs: visibleTabs?.value ?? emptyTabs,
    canRestore: !!activeLayout?.canRestore, localFind: !!actions.find || !!activeLayout?.canFind,
    bindings: preferences.bindings, registerLayout }
}

export type Commands = ReturnType<typeof useCommands>
