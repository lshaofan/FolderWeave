// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import type { Panel, Scope } from '../bridge/catalog'
import type { FolderPage } from '../bridge/folder'
import { DirectoryInspector } from './DirectoryInspector'
import type { DirectoryEntry } from './directory'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)

const page: FolderPage = {
  cursor: 'cursor', tabId: 'tab', breadcrumbs: ['合成目录'], entries: [],
  git: null, storageHint: 'project', page: 0, hasNext: false,
}
const entry: DirectoryEntry = {
  id: 'file', name: '设计说明.pdf', path: ['图纸', '设计说明.pdf'], parent: 'folder',
  kind: 'file', size: 1024, state: 'present', modifiedMs: Date.UTC(2025, 9, 1, 12, 30),
}
const props = {
  session: 'session', page, entry, revision: 'r1', language: 'zh' as const, metadata: false,
  links: false, locked: false, pinned: false, onPin: vi.fn(), onClose: vi.fn(),
  onLocate: vi.fn(), onTree: vi.fn(), onCollect: vi.fn(), onJump: vi.fn(), onExpired: vi.fn(),
}

afterEach(() => { cleanup(); vi.clearAllMocks(); request.mockReset() })

it('以当前选中记录展示路径、状态和大小，并提供对应的导航操作', () => {
  render(<DirectoryInspector {...props}/>)
  const panel = within(screen.getByRole('complementary', { name: '条目详情' }))
  expect(panel.getByText('设计说明.pdf')).toBeTruthy()
  expect(panel.getByText('图纸')).toBeTruthy()
  expect(panel.getByText('可用')).toBeTruthy()
  expect(panel.getByText('1 KB')).toBeTruthy()
  fireEvent.click(panel.getByRole('button', { name: '在文件浏览器中定位' }))
  fireEvent.click(panel.getByRole('button', { name: '在文件树中定位' }))
  fireEvent.click(panel.getByRole('button', { name: '加入收集箱' }))
  expect(props.onLocate).toHaveBeenCalledOnce()
  expect(props.onTree).toHaveBeenCalledOnce()
  expect(props.onCollect).toHaveBeenCalledOnce()
})


function metadataPanel(scope: Scope, name: string): Panel {
  return { data: {
    version: 1, scope, revision: 'm1', projectId: 'project', canSave: true,
    canUndoMerge: false, canUndoBatch: false, fields: [], templates: [],
    tags: [{ id: 'tag', name, icon: '', parentId: null, color: '', count: 1, affectedProjects: 1, affectedRecords: 1 }],
    assignments: [{ recordId: entry.id, tagIds: ['tag'], values: {} }],
  }, projects: [] }
}

it('按需显示项目与空间标签，更新时撤下旧数据并支持失败重试', async () => {
  let project = '设计评审'
  let failed = false
  request.mockImplementation(async (command, args) => {
    expect(command).toBe('metadata_current')
    const scope = (args as { scope: Scope }).scope
    if (scope === 'project' && failed) throw { code: 'IO' }
    return metadataPanel(scope, scope === 'project' ? project : '采购')
  })
  const view = render(<DirectoryInspector {...props} metadata/>)
  expect(request).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('tab', { name: '标签' }))
  expect(await screen.findByText('设计评审')).toBeTruthy()
  expect(screen.getByText('采购')).toBeTruthy()
  expect(screen.getByText('项目')).toBeTruthy()
  expect(screen.getByText('空间')).toBeTruthy()

  failed = true
  act(() => window.dispatchEvent(new CustomEvent('folderweave-change', { detail: { kind: 'metadata' } })))
  expect(screen.queryByText('设计评审')).toBeNull()
  expect((await screen.findByRole('alert')).textContent).toContain('读取失败')
  project = '设计定稿'
  failed = false
  fireEvent.click(screen.getByRole('button', { name: '重试' }))
  expect(await screen.findByText('设计定稿')).toBeTruthy()

  view.rerender(<DirectoryInspector {...props} locked metadata/>)
  expect(screen.queryByText('设计定稿')).toBeNull()
  expect(screen.queryByText('设计说明.pdf')).toBeNull()
  await waitFor(() => expect(screen.getByRole('status').textContent).toBe('当前无法读取此条目的详情。'))
})

it('从键盘切换附件和反向引用，只跳转当前目录修订的结果', async () => {
  const hit = { tabId: 'destination', canvasId: 'canvas', nodeId: 'node', revision: 'g2',
    kind: 'node', label: 'Related file', detail: 'Review canvas' }
  let finish: (value: unknown) => void = () => {}
  request.mockImplementation(async (command, args) => {
    if (command === 'graph_search_cancel') return
    expect(command).toBe('directory_links')
    const { kind, revision } = args as { kind: string; revision: string }
    if (revision === 'r2') return { version: 1, hits: [], truncated: false }
    if (kind === 'attachments') return new Promise(resolve => { finish = resolve })
    return { version: 1, hits: [hit], truncated: true }
  })
  const fixture = { ...props, language: 'en' as const, links: true }
  const view = render(<DirectoryInspector {...fixture}/>)
  const properties = screen.getByRole('tab', { name: 'Properties' })
  properties.focus()
  fireEvent.keyDown(properties, { key: 'ArrowRight' })
  expect(document.activeElement).toBe(screen.getByRole('tab', { name: 'Attachments' }))
  expect(screen.getByRole('status').textContent).toBe('Loading…')
  await waitFor(() => expect(request).toHaveBeenCalledWith('directory_links',
    expect.objectContaining({ session: 'session', tabId: 'tab', recordId: 'file', revision: 'r1', kind: 'attachments' })))

  fireEvent.keyDown(document.activeElement!, { key: 'End' })
  const result = await screen.findByRole('button', { name: /Related file/ })
  expect(screen.getByText('Showing partial results')).toBeTruthy()
  fireEvent.click(result)
  expect(props.onJump).toHaveBeenCalledOnce()
  expect(props.onJump).toHaveBeenCalledWith(hit)
  await act(async () => { finish({ version: 1, hits: [{ ...hit, label: 'Late attachment' }], truncated: false }) })
  expect(screen.queryByText('Late attachment')).toBeNull()

  view.rerender(<DirectoryInspector {...fixture} revision="r2"/>)
  expect(screen.queryByText('Related file')).toBeNull()
  expect(await screen.findByText('No backlinks')).toBeTruthy()
  fireEvent.keyDown(screen.getByRole('tab', { name: 'Backlinks' }), { key: 'Escape' })
  expect(props.onClose).toHaveBeenCalledOnce()
})

it('预览只读当前记录的本地缩略图，过期回执和外部地址不会显示', async () => {
  const photo = { ...entry, id: 'photo', name: '照片.png', path: ['照片.png'] }
  let finish: (url: string) => void = () => {}
  let response = 'https://example.invalid/image.png'
  request.mockImplementation(async (command, args) => {
    expect(command).toBe('overview_thumbnail')
    return (args as { revision: string }).revision === 'r1'
      ? new Promise(resolve => { finish = resolve })
      : response
  })
  const view = render(<DirectoryInspector {...props} entry={photo}/>)
  expect(request).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('tab', { name: '预览' }))
  expect(screen.getByRole('status').textContent).toBe('正在读取…')
  expect(request).toHaveBeenCalledWith('overview_thumbnail',
    { version: 1, session: 'session', cursor: 'cursor', recordId: 'photo', revision: 'r1' })
  view.rerender(<DirectoryInspector {...props} entry={photo} revision="r2"/>)
  await act(async () => { finish('data:image/png;base64,AA==') })
  expect(screen.queryByRole('img')).toBeNull()
  expect(await screen.findByText('缩略图不可用')).toBeTruthy()

  response = 'data:image/png;base64,AA=='
  view.rerender(<DirectoryInspector {...props} entry={photo} revision="r3"/>)
  const image = await screen.findByRole('img', { name: '照片.png' })
  expect(image.getAttribute('src')).toBe(response)
  fireEvent.error(image)
  expect((await screen.findByRole('alert')).textContent).toContain('读取失败')
  fireEvent.click(screen.getByRole('button', { name: '重试' }))
  expect(await screen.findByRole('img', { name: '照片.png' })).toBeTruthy()

  view.rerender(<DirectoryInspector {...props} entry={photo} revision="r3" locked/>)
  expect(screen.queryByRole('img')).toBeNull()
})
