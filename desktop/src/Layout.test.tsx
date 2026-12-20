// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import defaults from '../../tests/layout-v1.json'
import fixture from '../../tests/desktop-v1.json'
import { App } from './App'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const connect = async () => ({
  protocol: 1 as const, version: '0.1.0-alpha.1', capabilities: ['workspace', 'folder', 'layout'],
})
const first = {
  ...fixture.folder,
  tabId: 'folder-1', layoutKey: 'layout-1', showIgnored: false,
  entries: [...fixture.folder.entries, { id: 'doc', name: '总平面.pdf', kind: 'file', size: 1024, gitStatus: null }],
}
const second = { ...first, tabId: 'folder-2', layoutKey: 'layout-2', cursor: 'other', breadcrumbs: ['合成资料'], entries: [] }

afterEach(() => { cleanup(); request.mockReset(); localStorage.clear() })

function host(answers: Record<string, unknown> = {}) {
  let picks = 0
  request.mockImplementation(async command => {
    const answer = answers[command]
    if (typeof answer === 'function') return answer()
    if (command in answers) return answer
    switch (command) {
      case 'workspace_current': return fixture.workspace
      case 'window_initial': return null
      case 'layout_current': return { revision: '0', layout: null }
      case 'folder_pick': return picks++ ? second : first
      case 'project_current': return { project: null, storage: 'private', canSave: true }
      default: throw new Error(command)
    }
  })
}

it('keeps two authorized folders and switches between their live listings', async () => {
  host()
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  expect(await screen.findByText('合同')).toBeDefined()
  fireEvent.click(screen.getByRole('button', { name: '打开文件夹' }))
  expect(await screen.findByText('此文件夹为空')).toBeDefined()
  fireEvent.click(screen.getByRole('button', { name: '文档' }))
  expect(screen.getByRole('button', { name: /合同/ })).toBeDefined()
})

it('reuses a temporary file page, pins it, then restores a closed page', async () => {
  host({
    layout_current: { revision: '0', layout: defaults },
    layout_resolve: { kind: 'file', name: '总平面.pdf', size: 1024 },
  })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  const row = await screen.findByRole('button', { name: /总平面\.pdf/ })
  await waitFor(() => expect(row.getAttribute('aria-disabled')).toBe('false'))
  fireEvent.click(row)
  expect(await screen.findByRole('tab', { name: '总平面.pdf', selected: true })).toBeDefined()
  expect(screen.getByRole('heading', { name: '总平面.pdf' })).toBeDefined()
  fireEvent.click(screen.getByLabelText('标签页操作'))
  fireEvent.click(screen.getByRole('button', { name: '固定当前页' }))
  fireEvent.click(screen.getByRole('button', { name: '关闭 总平面.pdf' }))
  expect(screen.queryByRole('tab', { name: '总平面.pdf' })).toBeNull()
  fireEvent.keyDown(window, { key: 'T', ctrlKey: true, shiftKey: true })
  expect(await screen.findByRole('tab', { name: '总平面.pdf', selected: true })).toBeDefined()
})

it('restores reachable file pages when a separate remembered directory was removed', async () => {
  const file = { kind: 'file', name: '总平面.pdf', size: 1024, location: [] }
  localStorage.setItem('folderweave.tabs.v1.layout-1', JSON.stringify({
    tabs: [{ file, pinned: true }], closed: [], directory: ['已移动'],
    selected: JSON.stringify([[], file.name]),
  }))
  host({ layout_current: { revision: '0', layout: defaults }, layout_resolve: file,
    layout_restore: () => Promise.reject({ code: 'STALE_PAGE' }) })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  expect(await screen.findByRole('tab', { name: '总平面.pdf', selected: true })).toBeDefined()
  expect(screen.getByRole('button', { name: /合同/ })).toBeDefined()
})

it('remembers fixed tabs when reopening the same authorized folder and isolates a different folder', async () => {
  const file = { kind: 'file', name: '总平面.pdf', size: 1024, location: [] }
  host({ layout_current: { revision: '0', layout: defaults }, layout_resolve: file })
  const firstWindow = render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  fireEvent.doubleClick(await screen.findByRole('button', { name: '总平面.pdf' }))
  await screen.findByRole('tab', { name: '总平面.pdf' })
  firstWindow.unmount()

  host({ layout_current: { revision: '0', layout: defaults }, layout_resolve: file })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  expect(screen.queryByRole('tab', { name: '总平面.pdf' })).toBeNull()
  expect(await screen.findByRole('tab', { name: '总平面.pdf', selected: true })).toBeDefined()
  expect(request).toHaveBeenCalledWith('layout_resolve', { session: 's1', cursor: 'p', location: [], name: file.name })
  fireEvent.click(screen.getByRole('button', { name: '打开文件夹' }))
  await screen.findByRole('button', { name: '合成资料', pressed: true })
  expect(screen.queryByRole('tab', { name: '总平面.pdf' })).toBeNull()
})

it('carries only the selected file metadata into an independent registered window', async () => {
  const file = { kind: 'file', name: '总平面.pdf', size: 1024, location: [] }
  host({ layout_current: { revision: '0', layout: defaults }, window_detach: undefined })
  request.mockClear()
  const main = render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  fireEvent.click(await screen.findByRole('button', { name: file.name }))
  await screen.findByRole('tab', { name: file.name, selected: true })
  fireEvent.click(screen.getByLabelText('标签页操作'))
  fireEvent.click(screen.getByRole('button', { name: '在新窗口打开' }))
  expect(request).toHaveBeenCalledWith('window_detach', { session: 's1', cursor: 'p', tab: file })
  main.unmount()
  request.mockClear()

  host({ window_initial: { page: { ...first, cursor: 'copied', tabId: 'copy' }, tab: file },
    layout_current: { revision: '0', layout: defaults } })
  render(<App language="en" connect={connect} />)
  expect(await screen.findByRole('heading', { name: file.name })).toBeDefined()
  expect(screen.getByRole('tabpanel', { name: 'File information' })).toBeDefined()
  expect(request).toHaveBeenCalledWith('layout_current', { session: 's1', cursor: 'copied' })
  expect(request).not.toHaveBeenCalledWith('folder_pick', expect.anything())
})

it('uses the host layout revision for both splits and recovers after a stale write', async () => {
  let revision = 9007199254740993n
  let layout = { ...defaults }
  let stale = false
  host({
    layout_current: async () => ({ revision: String(revision), layout }),
    layout_save: () => {
      if (stale) throw { code: 'STALE_REVISION' }
      layout = { ...defaults, split: 'vertical' }
      return { revision: String(++revision) }
    },
  })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  await screen.findByRole('button', { name: '总平面.pdf' })
  fireEvent.click(screen.getByLabelText('标签页操作'))
  const vertical = screen.getByRole('button', { name: '上下分屏' }) as HTMLButtonElement
  await waitFor(() => expect(vertical.disabled).toBe(false))
  fireEvent.click(vertical)
  await screen.findByRole('button', { name: '上下分屏', pressed: true })
  expect(request).toHaveBeenCalledWith('layout_save', { session: 's1', cursor: 'p', expectedRevision: '9007199254740993',
    layout: { ...defaults, split: 'vertical' } })
  stale = true
  fireEvent.click(screen.getByRole('button', { name: '左右分屏' }))
  expect((await screen.findByRole('alert')).textContent).toContain('另一窗口已更新布局')
  expect(screen.getByRole('button', { name: '上下分屏', pressed: true })).toBeDefined()
  layout = { ...defaults, split: 'horizontal' }
  revision = 9007199254741000n
  fireEvent.click(screen.getByRole('button', { name: '重新读取布局' }))
  expect(await screen.findByRole('button', { name: '左右分屏', pressed: true })).toBeDefined()
})

it('keeps a topic draft when switching folders and guards directory close until cancellation', async () => {
  host({ layout_current: { revision: '0', layout: defaults }, window_dirty: undefined })
  render(<App language="zh" connect={async () => ({ ...await connect(), capabilities: ['workspace', 'folder', 'layout', 'project'] })} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  fireEvent.click(await screen.findByRole('button', { name: '新建主题' }))
  fireEvent.change(screen.getByRole('textbox', { name: '主题名称' }), { target: { value: '合成草稿' } })
  await waitFor(() => expect(request).toHaveBeenCalledWith('window_dirty', { session: 's1', dirty: true }))
  fireEvent.click(screen.getByRole('button', { name: '打开文件夹' }))
  await screen.findByRole('button', { name: '合成资料', pressed: true })
  fireEvent.click(screen.getByRole('button', { name: '文档' }))
  expect((screen.getByRole('textbox', { name: '主题名称' }) as HTMLInputElement).value).toBe('合成草稿')
  fireEvent.click(screen.getByRole('button', { name: '关闭文件夹' }))
  expect((await screen.findByRole('alert')).textContent).toContain('保存或取消')
  expect(request).not.toHaveBeenCalledWith('folder_close', expect.anything())
  fireEvent.click(screen.getByRole('button', { name: '取消' }))
  await waitFor(() => expect(request).toHaveBeenCalledWith('window_dirty', { session: 's1', dirty: false }))
})

it('switches from search and orders fixed files with a keyboard shortcut', async () => {
  host({ folder_pick: { ...first, entries: [
    ...first.entries, { id: 'table', name: '清单.xlsx', kind: 'file', size: 12, gitStatus: null },
  ] }, layout_current: { revision: '0', layout: defaults } })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  fireEvent.doubleClick(await screen.findByRole('button', { name: '总平面.pdf' }))
  fireEvent.doubleClick(await screen.findByRole('button', { name: '清单.xlsx' }))
  const sheet = screen.getByRole('tab', { name: '清单.xlsx', selected: true })
  fireEvent.keyDown(sheet, { key: 'ArrowLeft', altKey: true })
  expect(screen.getAllByRole('tab').map(tab => tab.textContent)).toEqual(['目录', '清单.xlsx', '总平面.pdf'])
  fireEvent.click(screen.getByRole('button', { name: '搜索标签页' }))
  const query = screen.getByRole('searchbox', { name: '搜索标签页' })
  fireEvent.change(query, { target: { value: 'PDF' } })
  fireEvent.keyDown(query, { key: 'Enter' })
  expect(screen.getByRole('tab', { name: '总平面.pdf', selected: true })).toBeDefined()
})

it('only reads when retrying a failed layout refresh after another window saves', async () => {
  let reads = 0
  host({
    layout_current: () => {
      reads++
      if (reads === 2) throw { code: 'STORAGE_ERROR' }
      return {
        revision: reads === 1 ? '6' : '7',
        layout: { ...defaults, split: reads === 1 ? 'horizontal' : 'vertical' },
      }
    },
    layout_save: { revision: '8' },
  })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  await waitFor(() => expect((screen.getByRole('button', { name: '折叠项目栏' }) as HTMLButtonElement).disabled).toBe(false))

  fireEvent(window, new CustomEvent('folderweave-change', { detail: { kind: 'layout', layoutKey: first.layoutKey, tabId: 'other-window' } }))
  expect((await screen.findByRole('alert')).textContent).toContain('无法读取布局')
  fireEvent.click(screen.getByRole('button', { name: '重新读取布局' }))

  await waitFor(() => expect(reads).toBe(3))
  expect(request.mock.calls.map(([command]) => command)).not.toContain('layout_save')
  fireEvent.click(screen.getByLabelText('标签页操作'))
  expect(await screen.findByRole('button', { name: '上下分屏', pressed: true })).toBeDefined()
  expect(screen.queryByRole('alert')).toBeNull()
})


it.each([0, '01', '1\n', '1e2', '18446744073709551616'])('rejects noncanonical layout revision %s before offering writes', async revision => {
  host({ layout_current: { revision, layout: defaults } })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  expect((await screen.findByRole('alert')).textContent).toContain('无法读取布局')
  const collapse = screen.getByRole('button', { name: '折叠项目栏' }) as HTMLButtonElement
  expect(collapse.disabled).toBe(true)
  fireEvent.click(collapse)
  expect(request.mock.calls.map(([command]) => command)).not.toContain('layout_save')
})

it('keeps a layout when the returned revision is one less above the safe integer range', async () => {
  let current = { revision: '9007199254740993', layout: { ...defaults, split: 'vertical' } }
  host({ layout_current: () => current })
  render(<App language="zh" connect={connect} />)
  fireEvent.click(await screen.findByRole('button', { name: '打开文件夹' }))
  await screen.findByRole('button', { name: '总平面.pdf' })
  fireEvent.click(screen.getByLabelText('标签页操作'))
  await screen.findByRole('button', { name: '上下分屏', pressed: true })

  current = { revision: '9007199254740992', layout: defaults }
  fireEvent(window, new CustomEvent('folderweave-change', { detail: { kind: 'layout', layoutKey: first.layoutKey, tabId: 'other-window' } }))
  expect((await screen.findByRole('alert')).textContent).toContain('无法读取布局')
  expect(screen.getByRole('button', { name: '上下分屏', pressed: true })).toBeDefined()
})
