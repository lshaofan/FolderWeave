// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import fixture from '../../../tests/desktop-v1.json'
import defaults from '../../../tests/layout-v1.json'
import { App } from '../App'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); localStorage.clear(); vi.mocked(invoke).mockReset() })

it('shows only authorized closed file tabs and restores the selected page through the host', async () => {
  const file = { id: 'allowed', kind: 'file', name: 'Allowed.pdf', size: 15 }
  const removed = { ...file, id: 'removed', name: 'Removed.pdf' }
  const folder = { ...fixture.folder, tabId: 'folder-1', layoutKey: 'layout-1', entries: [file, removed] }
  let authorized = true
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    switch (command) {
      case 'workspace_current': return fixture.workspace
      case 'window_initial': return null
      case 'layout_current': return { revision: '0', layout: defaults }
      case 'folder_pick': return folder
      case 'layout_resolve': return authorized && (args as { name?: string })?.name === file.name ? file : null
      default: throw new Error(command)
    }
  })
  render(<App language="en" connect={async () => ({
    protocol: 1, version: '0.1.0-alpha.1', capabilities: ['workspace', 'folder', 'layout'],
  })} />)
  fireEvent.click(await screen.findByRole('button', { name: 'Open folder' }))
  fireEvent.doubleClick(await screen.findByRole('button', { name: file.name }))
  fireEvent.doubleClick(screen.getByRole('button', { name: removed.name }))
  fireEvent.click(screen.getByRole('button', { name: 'Close ' + file.name }))
  fireEvent.click(screen.getByRole('button', { name: 'Close ' + removed.name }))
  fireEvent.keyDown(window, { key: 'J', ctrlKey: true, shiftKey: true })
  const dialog = screen.getByRole('dialog')
  const restore = await within(dialog).findByRole('button', { name: file.name })
  expect(dialog.textContent).not.toContain(removed.name)
  authorized = false
  fireEvent.click(restore)
  expect((await within(dialog).findByRole('alert')).textContent).toContain('Could not complete')
  await waitFor(() => expect(within(dialog).queryByRole('button', { name: file.name })).toBeNull())
  expect(screen.queryByRole('tab', { name: file.name })).toBeNull()
  fireEvent.click(within(dialog).getByRole('button', { name: 'Close' }))
  authorized = true
  fireEvent.keyDown(window, { key: 'J', ctrlKey: true, shiftKey: true })
  const next = screen.getByRole('dialog')
  fireEvent.click(await within(next).findByRole('button', { name: file.name }))
  expect(await screen.findByRole('tab', { name: file.name, selected: true })).toBeDefined()
})
