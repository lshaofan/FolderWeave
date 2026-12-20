// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { CommandPalette } from '../CommandPalette'
import { useCommands } from './useCommands'

afterEach(() => { cleanup(); localStorage.clear() })

it('finds a command from the application shortcut and executes the selection with Enter', () => {
  const open = vi.fn()
  function Screen() {
    const commands = useCommands({ scope: 'alpha', blocked: false, actions: { open } })
    return <CommandPalette commands={commands} language="en" />
  }
  render(<Screen />)
  fireEvent.keyDown(window, { key: 'P', metaKey: true, shiftKey: true })
  const query = screen.getByRole('searchbox', { name: 'Find commands and pages' })
  fireEvent.change(query, { target: { value: 'open folder' } })
  fireEvent.keyDown(query, { key: 'Enter' })
  expect(open).toHaveBeenCalledTimes(1)
  expect(screen.queryByRole('dialog')).toBeNull()
})

it('projects persisted favorites and recent IDs only through the current workspace targets', () => {
  const run = vi.fn()
  function Screen({ scope, allowed }: { scope: string; allowed: boolean }) {
    const commands = useCommands({ scope, blocked: false, actions: {}, targets: allowed ? [
      { id: 'root:fixture-1', label: 'Private summary', detail: 'Synthetic path', run },
    ] : [] })
    return <><button onClick={() => commands.show('quick')}>Open palette</button>
      <CommandPalette commands={commands} language="en" /></>
  }
  const ui = render(<Screen scope="alpha" allowed />)
  fireEvent.click(screen.getByText('Open palette'))
  fireEvent.click(screen.getByRole('button', { name: 'Favorite Private summary' }))
  fireEvent.click(screen.getByRole('button', { name: 'Pin Private summary' }))
  fireEvent.click(screen.getByRole('button', { name: 'Private summary' }))
  expect(run).toHaveBeenCalledTimes(1)
  expect(JSON.stringify(localStorage)).toContain('root:fixture-1')
  expect(JSON.stringify(localStorage)).not.toMatch(/Private summary|Synthetic path/)
  fireEvent.click(screen.getByText('Open palette'))
  expect(screen.getByRole('button', { name: 'Unfavorite Private summary' })).toBeDefined()
  ui.rerender(<Screen scope="alpha" allowed={false} />)
  expect(screen.queryByText('Private summary')).toBeNull()
  ui.rerender(<Screen scope="beta" allowed />)
  fireEvent.click(screen.getByText('Open palette'))
  expect(screen.getByRole('button', { name: 'Favorite Private summary' })).toBeDefined()
})

it('rejects platform and application conflicts, restores persisted rebindings and resets the defaults', () => {
  const search = vi.fn()
  function Screen() {
    const commands = useCommands({ scope: 'alpha', blocked: false, actions: { search } })
    return <><button onClick={() => commands.show('settings')}>Settings</button>
      <CommandPalette commands={commands} language="en" /></>
  }
  let ui = render(<Screen />)
  fireEvent.click(screen.getByText('Settings'))
  const quick = screen.getByRole('button', { name: 'Change shortcut · Quick open' })
  const palette = screen.getByRole('button', { name: 'Change shortcut · Command palette' })
  fireEvent.click(palette)
  fireEvent.keyDown(palette, { key: 'Tab', metaKey: true })
  // Tab remains available for focus navigation while capture is active.
  fireEvent.keyDown(palette, { key: '5', metaKey: true, shiftKey: true })
  expect(screen.getByRole('alert').textContent).toBe('This shortcut is reserved or unavailable')
  fireEvent.keyDown(palette, { key: 'p', metaKey: true })
  expect(screen.getByRole('alert').textContent).toBe('This shortcut is already assigned')
  fireEvent.keyDown(palette, { key: 'k', metaKey: true, isComposing: true })
  expect(search).not.toHaveBeenCalled()
  fireEvent.click(quick)
  fireEvent.keyDown(quick, { key: 'j', metaKey: true })
  fireEvent.click(palette)
  fireEvent.keyDown(palette, { key: 'p', metaKey: true })
  ui.unmount()
  ui = render(<Screen />)
  fireEvent.keyDown(window, { key: 'p', metaKey: true })
  expect(screen.getByRole('dialog', { name: 'Command palette' })).toBeDefined()
  fireEvent.keyDown(screen.getByRole('searchbox'), { key: 'Escape' })
  fireEvent.click(screen.getByText('Settings'))
  fireEvent.click(screen.getByText('Restore default shortcuts'))
  fireEvent.click(screen.getByRole('button', { name: 'Close' }))
  fireEvent.keyDown(window, { key: 'p', metaKey: true })
  expect(screen.getByRole('dialog', { name: 'Quick open' })).toBeDefined()
})

it('organizes navigation sections and clears history while retaining favorites', () => {
  const visit = vi.fn()
  function Screen() {
    const commands = useCommands({ scope: 'alpha', blocked: false, actions: {}, targets: [
      { id: 'one', label: 'Estimate', run: visit },
      { id: 'two', label: 'Contract', run: visit },
    ] })
    return <><button onClick={() => commands.show('quick')}>Open palette</button>
      <CommandPalette commands={commands} language="en" /></>
  }
  render(<Screen />)
  const open = () => fireEvent.click(screen.getByText('Open palette'))
  open()
  fireEvent.click(screen.getByRole('button', { name: 'Favorite Estimate' }))
  fireEvent.click(screen.getByRole('button', { name: 'Estimate' }))
  open()
  fireEvent.click(screen.getByRole('button', { name: 'Contract' }))
  open()
  expect(screen.getByRole('region', { name: 'Recent' })).toBeDefined()
  fireEvent.click(screen.getByRole('button', { name: 'Favorites' }))
  expect(screen.queryByRole('button', { name: 'Estimate' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Keyboard shortcuts' }))
  const recent = screen.getByRole('group', { name: 'Recent' })
  fireEvent.click(within(recent).getByRole('checkbox', { name: 'Hide' }))
  fireEvent.click(within(recent).getByRole('button', { name: 'Move up Recent' }))
  expect(screen.getAllByRole('group').map(group => group.querySelector('legend')?.textContent)).toEqual(
    ['Pinned', 'Recent', 'Favorites'],
  )
  fireEvent.click(screen.getByRole('button', { name: 'Clear recent history' }))
  expect((screen.getByRole('button', { name: 'Clear recent history' }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.click(screen.getByRole('button', { name: 'Close' }))
  open()
  expect(screen.queryByRole('region', { name: 'Recent' })).toBeNull()
  fireEvent.click(screen.getByRole('button', { name: 'Favorites' }))
  expect(screen.getByRole('button', { name: 'Unfavorite Estimate' })).toBeDefined()
  expect(visit).toHaveBeenCalledTimes(2)
})

it('preserves explicit favorites and pins after a large workspace library is reopened', () => {
  const ids = Array.from({ length: 256 }, (_, index) => 'fixture:' + 'x'.repeat(112) + index)
  const oldest = ids[0]!
  function Screen() {
    const commands = useCommands({ scope: 'alpha', blocked: false, actions: {}, targets: [
      { id: oldest, label: 'First saved item', run: () => {} },
    ] })
    return <>
      <button onClick={() => {
        for (const id of ids) {
          commands.toggle('favorites', id)
          commands.toggle('pinned', id)
        }
      }}>Save library</button>
      <button onClick={() => commands.show('quick')}>Open palette</button>
      <CommandPalette commands={commands} language="en" />
    </>
  }
  const ui = render(<Screen />)
  fireEvent.click(screen.getByText('Save library'))
  ui.unmount()
  render(<Screen />)
  fireEvent.click(screen.getByText('Open palette'))
  expect(screen.getByRole('button', { name: 'Unfavorite First saved item' })).toBeDefined()
  expect(screen.getByRole('button', { name: 'Unpin First saved item' })).toBeDefined()
})
