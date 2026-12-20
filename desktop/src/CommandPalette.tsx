import { ArrowDown, ArrowUp, ChevronDown, ChevronRight, Pin, Settings2, Star, X } from 'lucide-react'
import { useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { copy } from './commands/copy'
import { targetId, type CommandTarget, type PaletteMode } from './commands/model'
import { readChord, shortcutActions, shortcutLabel, type ShortcutAction } from './commands/shortcuts'
import type { Commands } from './commands/useCommands'
import './styles/commands.css'

type Language = keyof typeof copy
type Row = CommandTarget & { shortcut?: ShortcutAction; mode?: PaletteMode }
type Section = { key: string; label: string; rows: Row[]; collapsed?: boolean; toggle?: () => void }

export function CommandPalette({ commands, language }: { commands: Commands; language: Language }) {
  if (!commands.mode) return null
  return createPortal(<Modal commands={commands}>
    <Palette key={commands.mode} commands={commands} language={language} mode={commands.mode} />
  </Modal>, document.body)
}

function Modal({ commands, children }: { commands: Commands; children: ReactNode }) {
  const overlay = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const other = [...document.body.children].filter(
      (element): element is HTMLElement => element instanceof HTMLElement && element !== overlay.current && !element.inert,
    )
    for (const element of other) element.inert = true
    return () => { for (const element of other) element.inert = false }
  }, [])
  return <div className="command-overlay" ref={overlay} onPointerDown={event => {
    if (event.target === event.currentTarget) commands.close()
  }}>{children}</div>
}

function Palette({ commands, language, mode }: { commands: Commands; language: Language; mode: PaletteMode }) {
  const t = copy[language]
  const title = useId()
  const results = useId()
  const panel = useRef<HTMLElement>(null)
  const closeButton = useRef<HTMLButtonElement>(null)
  const input = useRef<HTMLInputElement>(null)
  const live = useRef(true)
  const composing = useRef(false)
  const [query, setQuery] = useState(commands.seed??'')
  const [active, setActive] = useState('')
  const [running, setRunning] = useState(false)
  const [executionFailed, setExecutionFailed] = useState(false)
  const [capturing, setCapturing] = useState<ShortcutAction | null>(null)
  const [bindingError, setBindingError] = useState<'conflict' | 'reserved' | null>(null)

  useEffect(() => {
    live.current = true
    if (mode === 'settings') closeButton.current?.focus()
    else input.current?.focus()
    return () => { live.current = false }
  }, [mode])

  function matches(row: Row) {
    const text = [row.label, row.detail, ...(row.keywords ?? [])].filter(Boolean).join(' ').toLocaleLowerCase()
    return query.trim().toLocaleLowerCase().split(/\s+/).every(term => text.includes(term))
  }

  const app = commands.actions
  const actionRows: Row[] = [
    ...(app.search ? [{ label: t.searchFiles, shortcut: 'search' as const, run: () => app.search?.() }] : []),
    ...(app.open ? [{ label: t.open, shortcut: 'open' as const, run: app.open }] : []),
    ...(app.create ? [{ label: t.create, shortcut: 'create' as const, run: app.create }] : []),
    ...(app.inbox ? [{ label: t.inbox, run: app.inbox }] : []),
    ...(app.workspaceFile ? [{ label: t.workspaceFile, run: app.workspaceFile }] : []),
    { label: t.settings, shortcut: 'settings', mode: 'settings', run: () => undefined },
    { label: t.quick, shortcut: 'quick', mode: 'quick', run: () => undefined },
    { label: t.switch, shortcut: 'switch', mode: 'switch', run: () => undefined },
    { label: t.find, shortcut: 'find', mode: commands.localFind ? undefined : 'quick', run: () => commands.dispatch('find') },
    ...(commands.canRestore ? [{ label: t.restore, shortcut: 'restore' as const, run: () => commands.dispatch('restore') }] : []),
  ]

  const sections: Section[] = []
  const visible = new Map(commands.targets.filter(target => targetId(target.id)).map(target => [target.id!, target]))
  const rendered = new Set<string>()
  if (mode !== 'switch') {
    for (const group of commands.preferences.groups) {
      if (group.hidden) continue
      const rows = commands.preferences[group.id].flatMap(id => {
        const target = visible.get(id)
        if (!target || !matches(target) || rendered.has(id)) return []
        rendered.add(id)
        return [target]
      })
      if (group.sort === 'name') rows.sort((a, b) => a.label.localeCompare(b.label, language))
      if (rows.length) sections.push({ key: group.id, label: t[group.id], rows, collapsed: !query.trim() && group.collapsed,
        toggle: () => commands.setGroup(group.id, { collapsed: !group.collapsed }) })
    }
    if (mode === 'commands') sections.push({ key: 'commands', label: t.available, rows: actionRows.filter(matches) })
    const remaining = [...visible.values(), ...commands.targets.filter(row => !targetId(row.id))]
      .filter(row => (!row.id || !rendered.has(row.id)) && matches(row))
    sections.push({ key: 'targets', label: t.targets, rows: remaining })
  }
  sections.push({ key: 'openTabs', label: t.openTabs, rows: commands.tabs.open.filter(matches) },
    { key: 'closedTabs', label: t.closedTabs, rows: commands.tabs.closed.filter(matches) })
  if (mode === 'quick' && app.search && query.trim()) {
    sections.push({ key: 'file-search', label: t.searchFiles, rows: [
      { label: t.searchQuery, shortcut: 'search', run: () => app.search?.(query.trim()) },
    ] })
  }

  const rowId = (section: Section, row: Row, index: number) => `${results}-${section.key}-${row.id ?? index}`
  const rows = sections.flatMap(section => section.collapsed ? [] :
    section.rows.map((row, index) => ({ row, id: rowId(section, row, index) })))
  const selected = rows.find(entry => entry.id === active) ?? rows[0]

  async function execute(row: Row) {
    if (running || commands.blocked) return
    setExecutionFailed(false)
    if (row.mode) { commands.show(row.mode); return }
    if (row.shortcut === 'find') {
      commands.close(false)
      commands.dispatch('find')
      return
    }
    try {
      const result = row.run()
      if (result instanceof Promise) {
        setRunning(true)
        if (await result === false) {
          if (live.current) setExecutionFailed(true)
          return
        }
      } else if (result === false) {
        setExecutionFailed(true)
        return
      }
      if (!live.current) return
      commands.record(row.id)
      commands.close()
    } catch {
      if (live.current) setExecutionFailed(true)
    } finally {
      if (live.current) setRunning(false)
    }
  }

  function keys(event: KeyboardEvent<HTMLElement>) {
    if (composing.current || event.nativeEvent.isComposing || event.keyCode === 229) return
    if (event.altKey || event.ctrlKey || event.metaKey) return
    if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      if (capturing) { setCapturing(null); setBindingError(null) }
      else commands.close()
      return
    }
    if (event.key === 'Tab' && panel.current) {
      const focusable = [...panel.current.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), select:not(:disabled)')]
      if (event.shiftKey ? event.target === focusable[0] : event.target === focusable.at(-1)) {
        event.preventDefault()
        const target = event.shiftKey ? focusable.at(-1) : focusable[0]
        target?.focus()
      }
      return
    }
    if (event.target !== input.current || !selected) return
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault()
      const index = (rows.indexOf(selected) + (event.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length
      const id = rows[index]!.id
      setActive(id)
      document.getElementById(id)?.scrollIntoView?.({ block: 'nearest' })
    } else if (event.key === 'Enter') {
      event.preventDefault()
      void execute(selected.row)
    }
  }

  function capture(action: ShortcutAction, event: KeyboardEvent<HTMLButtonElement>) {
    if (capturing !== action || event.nativeEvent.isComposing || event.keyCode === 229 || event.repeat ||
      ['Escape', 'Tab', 'Shift', 'Control', 'Meta', 'Alt', 'AltGraph'].includes(event.key)) return
    event.preventDefault()
    event.stopPropagation()
    const chord = readChord(event.nativeEvent)
    const issue = chord ? commands.changeBinding(action, chord) : 'reserved'
    setBindingError(issue)
    if (!issue) setCapturing(null)
  }

  return <section ref={panel} className="command-palette" role="dialog" aria-modal="true" aria-labelledby={title} onKeyDown={keys}>
      <div className="command-header">
        <h2 id={title}>{t[mode]}</h2>
        <div className="command-actions">
          {mode !== 'settings' && <button type="button" aria-label={t.settings} title={t.settings}
            onClick={() => commands.show('settings')}><Settings2 /></button>}
          <button ref={closeButton} type="button" aria-label={t.close} title={t.close} onClick={() => commands.close()}><X /></button>
        </div>
      </div>
      {mode !== 'settings' && <input ref={input} type="search" className="command-query" aria-label={t.search}
        aria-controls={results} aria-activedescendant={selected?.id} value={query}
        onCompositionStart={() => { composing.current = true }} onCompositionEnd={() => { composing.current = false }}
        onChange={event => { setQuery(event.target.value); setActive(''); setExecutionFailed(false) }} />}
      <div id={results} className="command-content">
        {commands.storageError && <p role="alert">{t.storageError}</p>}
        {mode === 'settings' ? <>
          <div className="command-settings">
            {shortcutActions.map(action => <div className="command-setting" key={action}>
              <span>{action === 'search' ? t.searchFiles : t[action]}</span>
              <button type="button" aria-pressed={capturing === action}
                aria-label={t.change + ' · ' + (action === 'search' ? t.searchFiles : t[action])}
                onKeyDown={event => capture(action, event)} onClick={() => {
                  setCapturing(capturing === action ? null : action)
                  setBindingError(null)
                }}><kbd>{shortcutLabel(commands.bindings[action])}</kbd></button>
            </div>)}
            {capturing && <p role="status">{t.capture}</p>}
            {bindingError && <p role="alert">{t[bindingError]}</p>}
            <button type="button" onClick={() => { commands.resetBindings(); setCapturing(null); setBindingError(null) }}>{t.reset}</button>
          </div>
          <section className="command-settings" aria-label={t.display}>
            <h3>{t.display}</h3>
            {commands.preferences.groups.map((group, index) => <fieldset key={group.id}>
              <legend>{t[group.id]}</legend>
              <label><input type="checkbox" checked={group.hidden}
                onChange={event => commands.setGroup(group.id, { hidden: event.target.checked })} />{t.hidden}</label>
              <label><input type="checkbox" checked={group.collapsed}
                onChange={event => commands.setGroup(group.id, { collapsed: event.target.checked })} />{t.collapsed}</label>
              <label>{t.sort}<select value={group.sort} onChange={event => commands.setGroup(group.id, {
                sort: event.target.value === 'name' ? 'name' : 'usage',
              })}><option value="usage">{t.usage}</option><option value="name">{t.name}</option></select></label>
              <div className="command-actions">
                <button type="button" disabled={index === 0} aria-label={t.earlier + ' ' + t[group.id]}
                  onClick={() => commands.moveGroup(group.id, -1)}><ArrowUp /></button>
                <button type="button" disabled={index === commands.preferences.groups.length - 1}
                  aria-label={t.later + ' ' + t[group.id]} onClick={() => commands.moveGroup(group.id, 1)}><ArrowDown /></button>
              </div>
            </fieldset>)}
            <button type="button" disabled={!commands.preferences.recent.length} onClick={commands.clearHistory}>{t.clear}</button>
          </section>
        </> : <>
          {commands.loading && <p role="status">{t.loading}</p>}
          {commands.failed && <p role="alert">{t.failed}</p>}
          {executionFailed && <p role="alert">{t.executionFailed}</p>}
          {sections.filter(section => section.rows.length > 0).map(section =>
            <section className="command-group" key={section.key} aria-label={section.label}>
              <h3>{section.toggle && !query.trim() ? <button type="button" aria-expanded={!section.collapsed}
                onClick={section.toggle}>{section.collapsed ? <ChevronRight /> : <ChevronDown />}{section.label}</button>
                : section.label}</h3>
              {!section.collapsed && section.rows.map((row, index) => {
                const id = rowId(section, row, index)
                const target = targetId(row.id) ? row.id : undefined
                const favorite = !!target && commands.preferences.favorites.includes(target)
                const pinned = !!target && commands.preferences.pinned.includes(target)
                return <div key={id} className="command-row" data-selected={selected?.id === id}>
                  <button id={id} type="button" className="command-execute" disabled={running || commands.blocked}
                    aria-label={row.label} aria-describedby={row.detail ? id + '-detail' : undefined}
                    title={row.label} onClick={() => void execute(row)}>
                    <span><bdi>{row.label}</bdi>{row.detail && <small id={id + '-detail'}><bdi>{row.detail}</bdi></small>}</span>
                    {row.shortcut && <kbd>{shortcutLabel(commands.bindings[row.shortcut])}</kbd>}
                  </button>
                  {target && <div className="command-actions">
                    <button type="button" aria-pressed={favorite} aria-label={(favorite ? t.unfavorite : t.favorite) + ' ' + row.label}
                      title={favorite ? t.unfavorite : t.favorite} onClick={() => commands.toggle('favorites', target)}><Star /></button>
                    <button type="button" aria-pressed={pinned} aria-label={(pinned ? t.unpin : t.pin) + ' ' + row.label}
                      title={pinned ? t.unpin : t.pin} onClick={() => commands.toggle('pinned', target)}><Pin /></button>
                  </div>}
                </div>
              })}
            </section>)}
          {!sections.some(section => section.rows.length) && !commands.loading && <p role="status">{t.empty}</p>}
        </>}
      </div>
  </section>
}
