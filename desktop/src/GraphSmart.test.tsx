// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import type { Drawing } from './bridge/graph'
import { Graph } from './Graph'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const page = { cursor: 'root', tabId: 'tab', layoutKey: 'layout', storageHint: 'project' as const, git: null,
  page: 0, hasNext: false, breadcrumbs: ['Synthetic project'], entries: [] }
const other = { ...page, cursor: 'other', tabId: 'other-tab', layoutKey: 'other-layout' }
const props = () => ({
  session: 'session', page, pages: [page, other], canvas: { id: 'canvas', name: 'Synthetic canvas' },
  language: 'en' as const, onDirty: vi.fn(), onBusy: vi.fn(), onExpired: vi.fn(), onLocate: vi.fn(), onRefresh: vi.fn(),
})
const drawing: Drawing = {
  version: 1, revision: 'rev-2', canSave: true,
  nodes: [
    { id: 'a', kind: 'topic', label: 'Fixture topic', state: 'ready' },
    { id: 'b', kind: 'topic', label: 'Related topic', state: 'ready' },
  ],
  edges: [{ id: 'relation', kind: 'reference', from: 'a', to: 'b', style: { label: 'Fixture relation' } }],
}
const hit = { tabId: page.tabId, canvasId: 'canvas', revision: 'rev-1', kind: 'edge' as const,
  label: 'Fixture relation', detail: 'Synthetic project', edgeId: 'relation' }

afterEach(() => { cleanup(); request.mockReset(); localStorage.clear() })

it('refuses a stale result then selects the verified relationship and focuses its origin', async () => {
  request.mockImplementation(async command => {
    if (command === 'graph_current') return drawing
    throw Error(command)
  })
  const args = props()
  const view = render(<Graph {...args} focus={hit} />)
  const origin = await screen.findByRole('button', { name: 'Fixture topic' })
  expect(origin.getAttribute('aria-pressed')).toBe('false')
  expect(screen.getByRole('alert').textContent).toContain('Search result')
  view.rerender(<Graph {...args} focus={{ ...hit, revision: drawing.revision }} />)
  await waitFor(() => expect(origin.getAttribute('aria-pressed')).toBe('true'))
  expect(document.activeElement).toBe(origin)
  expect(screen.getByRole('listitem', { current: true }).textContent).toContain('Fixture relation')
  expect(view.container.querySelector('path[data-relation-selected=true]')).toBeTruthy()
})

it('adds the current saved query as a dynamic reference using the keyboard-accessible list', async () => {
  const smartId = '848ea41c-1615-4642-835b-3a5c0a201289'
  let current = drawing
  const openSmart = vi.fn()
  request.mockImplementation(async command => {
    if (command === 'graph_current') return current
    if (command === 'smart_current') return { version: 1, revision: 'smart-1', canEdit: true,
      folders: [{ id: smartId, name: 'Active contracts', query: 'tag:active' }] }
    if (command === 'sharing_status') return { state: 'local', editor: null, generation: null }
    if (command === 'graph_apply') return current = { ...drawing, revision: 'rev-3',
      nodes: [...drawing.nodes, { id: 'smart', kind: 'group', label: 'Active contracts', smartId, state: 'ready' }],
      edges: [...drawing.edges, { id: 'smart-parent', kind: 'hierarchy', from: 'a', to: 'smart' }] }
    throw Error(command)
  })
  render(<Graph {...props()} onOpenSmart={openSmart} />)
  fireEvent.click(await screen.findByRole('button', { name: 'Fixture topic' }))
  fireEvent.click(screen.getByRole('button', { name: 'Smart folders' }))
  fireEvent.click(await screen.findByRole('button', { name: 'Add Active contracts to canvas' }))
  fireEvent.click(await screen.findByRole('button', { name: 'Active contracts' }))
  fireEvent.click(screen.getByRole('button', { name: 'Open smart folder' }))
  expect(openSmart).toHaveBeenCalledExactlyOnceWith(smartId)
  expect(request).toHaveBeenCalledWith('graph_apply', {
    version: 1, session: 'session', cursor: 'root', canvasId: 'canvas', revision: drawing.revision,
    generation: null, edit: { op: 'smart', id: smartId, parent: 'a' },
  })
  fireEvent.keyDown(screen.getByRole('button', { name: 'Active contracts' }), { key: 'F2' })
  expect(screen.queryByRole('textbox', { name: 'Name' })).toBeNull()
})

it('opens from a workspace backlink and suppresses the revoked row when its subscription changes', async () => {
  const backlink = { ...hit, tabId: other.tabId, canvasId: 'other-canvas', kind: 'node' as const, edgeId: undefined,
    nodeId: 'remote-node', label: 'Authorized external reference', detail: 'Other project / other canvas' }
  const onJump = vi.fn()
  let authorized = true
  request.mockImplementation(async command => {
    if (command === 'graph_current') return drawing
    if (command === 'graph_search') return { version: 1, hits: authorized ? [backlink] : [], truncated: false }
    if (command === 'graph_search_cancel') return null
    throw Error(command)
  })
  render(<Graph {...props()} onJump={onJump} />)
  fireEvent.click(await screen.findByRole('button', { name: 'Related topic' }))
  fireEvent.click(screen.getByRole('tab', { name: 'Backlinks' }))
  const panel = screen.getByRole('tabpanel')
  fireEvent.click(await within(panel).findByRole('button', { name: 'Authorized external reference' }))
  expect(onJump).toHaveBeenCalledExactlyOnceWith(backlink)
  const query = request.mock.calls.find(([command]) => command === 'graph_search')?.[1]
  expect(query).toMatchObject({ session: 'session', query: '', backlinks: {
    tabId: page.tabId, canvasId: 'canvas', nodeId: 'b', revision: drawing.revision }, subscriptionId: expect.any(String) })
  authorized = false
  fireEvent(window, new CustomEvent('folderweave-graph-search', {
    detail: { subscriptionId: (query as { subscriptionId: string }).subscriptionId },
  }))
  expect(within(panel).queryByText(backlink.label)).toBeNull()
  await within(panel).findByText('No backlinks in the current workspace.')
})

it('uses a live pick from this workspace for a drop and attaches it to the drop target', async () => {
  const id = '848ea41c-1615-4642-835b-3a5c0a201289'
  let present = true
  request.mockImplementation(async command => {
    if (command === 'graph_current') return drawing
    if (command === 'smart_current') return { version: 1, revision: 'smart', canEdit: true,
      folders: present ? [{ id, name: 'Current filter', query: 'tag:active' }] : [] }
    if (command === 'sharing_status') return { state: 'local', editor: null, generation: null }
    if (command === 'graph_apply') return { ...drawing, revision: 'rev-3' }
    throw Error(command)
  })
  render(<Graph {...props()} onOpenSmart={vi.fn()} />)
  const target = await screen.findByRole('button', { name: 'Related topic' })
  fireEvent.click(screen.getByRole('button', { name: 'Smart folders' }))
  const transferType = 'application/x-folderweave-smart-folder'
  const makeTransfer = () => {
    const data = new Map([[transferType, id]])
    return { types: [transferType], setData: (type: string, text: string) => data.set(type, text),
      getData: (type: string) => data.get(type), dropEffect: 'none', effectAllowed: 'none' }
  }
  const first = await screen.findByRole('button', { name: 'Add Current filter to canvas' })
  const foreign = makeTransfer()
  fireEvent.drop(target, { dataTransfer: foreign })
  expect(foreign.dropEffect).toBe('none')
  expect(request.mock.calls.some(([command]) => command === 'graph_apply')).toBe(false)
  const stale = makeTransfer()
  fireEvent.dragStart(first, { dataTransfer: stale })
  present = false
  fireEvent(window, new Event('folderweave-smart'))
  await screen.findByText('No smart folders in this workspace.')
  fireEvent.drop(target, { dataTransfer: stale })
  expect(stale.dropEffect).toBe('none')
  expect(request.mock.calls.some(([command]) => command === 'graph_apply')).toBe(false)
  present = true
  fireEvent(window, new Event('folderweave-smart'))
  const current = await screen.findByRole('button', { name: 'Add Current filter to canvas' })
  const drag = makeTransfer()
  fireEvent.dragStart(current, { dataTransfer: drag })
  fireEvent.dragOver(target, { dataTransfer: drag })
  expect(drag.dropEffect).toBe('copy')
  fireEvent.drop(target, { dataTransfer: drag })
  await waitFor(() => expect(request).toHaveBeenCalledWith('graph_apply', expect.objectContaining({
    revision: drawing.revision, edit: { op: 'smart', id, parent: 'b' },
  })))
})
