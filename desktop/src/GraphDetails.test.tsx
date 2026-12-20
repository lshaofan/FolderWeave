// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import type { Panel, Scope } from './bridge/catalog'
import type { FolderPage } from './bridge/folder'
import type { Drawing, GraphNode } from './bridge/graph'
import { Graph } from './Graph'
import { graphCopy } from './graph/copy'
import { NodeDetails } from './graph/Relations'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
afterEach(() => { cleanup(); request.mockReset() })

const topic: GraphNode = { id: 'topic', kind: 'topic', label: '校对', state: 'ready' }
const files: GraphNode[] = [
  { id: 'file', kind: 'file', label: '报价.txt', state: 'ready' },
  { id: 'ref', kind: 'fileReference', label: '需求.txt', state: 'ready' },
  { id: 'image', kind: 'image', label: '样图.jpg', state: 'ready' },
  { id: 'audio', kind: 'audio', label: '录音.wav', state: 'ready' },
  { id: 'video', kind: 'video', label: '样片.mp4', state: 'ready' },
  { id: 'capture', kind: 'text', label: '采集内容', state: 'ready', capture: { format: 'text', content: '样例' } },
]

it('从只读详情用键盘查看直接附件，忽略失联、间接和非层级引用', () => {
  const nodes: GraphNode[] = [topic, ...files,
    { id: 'folder', kind: 'folder', label: '下级目录', state: 'ready' },
    { id: 'nested', kind: 'file', label: '下级文件', state: 'ready' },
    { id: 'linked', kind: 'file', label: '旁支文件', state: 'ready' },
    { id: 'missing', kind: 'file', label: '失联文件', state: 'unavailable' },
    { id: 'placeholder', kind: 'excerpt', label: '占位截取', state: 'placeholder' },
    { id: 'note', kind: 'note', label: '普通便笺', state: 'ready' },
    { id: 'parent', kind: 'file', label: '上级文件', state: 'ready' },
  ]
  const children = [...files.map(file => file.id), 'folder', 'missing', 'placeholder', 'note']
  const drawing: Drawing = { version: 1, revision: 'r1', canSave: false, nodes, edges: [
    ...children.map(id => ({ id, kind: 'hierarchy' as const, from: 'topic', to: id })),
    { id: 'nested', kind: 'hierarchy', from: 'folder', to: 'nested' },
    { id: 'reference', kind: 'reference', from: 'topic', to: 'linked' },
    { id: 'parent', kind: 'hierarchy', from: 'parent', to: 'topic' },
  ] }
  const onOpenNode = vi.fn()
  const props = { drawing, node: topic, t: graphCopy.zh, busy: false, canEdit: false, onOpenNode, onEdit: vi.fn(), onLocate: vi.fn() }
  const view = render(<NodeDetails {...props}/>)

  const tab = screen.getByRole('tab', { name: '附件' })
  const style = screen.getByRole('tab', { name: '样式' })
  fireEvent.click(style)
  fireEvent.keyDown(style, { key: 'ArrowRight' })
  expect(document.activeElement).toBe(tab)
  const panel = within(screen.getByRole('tabpanel', { name: '附件' }))
  expect(panel.getAllByRole('button').map(item => item.textContent)).toEqual(files.map(file => file.label))
  fireEvent.click(panel.getByRole('button', { name: '采集内容' }))
  expect(onOpenNode).toHaveBeenCalledWith('capture')
  expect(props.onEdit).not.toHaveBeenCalled()

  view.rerender(<NodeDetails {...props} drawing={{ ...drawing, nodes: [{ ...topic, state: 'unavailable' }] }}
    node={{ ...topic, state: 'unavailable' }}/>)
  expect(screen.queryByRole('tab', { name: '附件' })).toBeNull()
  expect(screen.queryByText('采集内容')).toBeNull()
})

function metadata(scope: Scope, name: string): Panel {
  return { projects: [], data: {
    version: 1, scope, canSave: false, revision: 'meta', projectId: 'project',
    canUndoBatch: false, canUndoMerge: false, fields: [], templates: [],
    tags: [name, '无关记录'].map((label, index) => ({ id: String(index), name: label, icon: '', color: '', parentId: null,
      count: 1, affectedProjects: 1, affectedRecords: 1 })),
    assignments: [{ recordId: 'record', tagIds: ['0'], values: {} }, { recordId: 'other', tagIds: ['1'], values: {} }],
  } }
}

it.each(['metadata','rules','sharing','project'])('按当前授权展示标签，%s 变更立即撤下旧值并丢弃迟到结果', async kind => {
  const node: GraphNode = { ...files[0]!, source: { tabId: 'source', recordId: 'record' }, style: { tag: '待复核' } }
  const drawing: Drawing = { version: 1, revision: 'r1', canSave: false, nodes: [node], edges: [] }
  const props = { drawing, node, t: graphCopy.zh, busy: false, canEdit: false, onEdit: vi.fn(), onLocate: vi.fn(),
    scope: { session: 'session', cursor: 'owner-cursor', canvasId: 'canvas' }, sourceCursor: 'source-cursor' }
  request.mockImplementation(async (_, args) => {
    const { scope } = args as { scope: Scope }
    return metadata(scope, scope === 'project' ? '现场' : '合同')
  })
  const view = render(<NodeDetails {...props}/>)
  expect(request).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('tab', { name: '标签' }))
  expect(await screen.findByText('合同')).toBeTruthy()
  expect(screen.getByText('待复核')).toBeTruthy()
  expect(screen.getByText('现场')).toBeTruthy()
  expect(screen.queryByText('无关记录')).toBeNull()
  expect(request.mock.calls).toEqual(['project', 'space'].map(scope =>
    ['metadata_current', { session: 'session', cursor: 'source-cursor', scope }]))

  const delayed: (() => void)[] = []
  request.mockImplementation((_, args) => new Promise(resolve => {
    const { scope } = args as { scope: Scope }
    delayed.push(() => resolve(metadata(scope, '迟到标签')))
  }))
  fireEvent(window, new CustomEvent('folderweave-change', { detail: { kind } }))
  expect(screen.queryByText('合同')).toBeNull()
  expect(delayed).toHaveLength(2)
  view.rerender(<NodeDetails {...props} obscured/>)
  await act(async () => delayed.forEach(resolve => resolve()))
  expect(screen.queryByText('待复核')).toBeNull()
  expect(screen.queryByText('迟到标签')).toBeNull()

  const next: GraphNode = { ...node, state: 'unavailable' }
  view.rerender(<NodeDetails {...props} drawing={{ ...drawing, revision: 'r2', nodes: [next] }} node={next}/>)
  expect(screen.queryByRole('tab', { name: '标签' })).toBeNull()
  expect(request).toHaveBeenCalledTimes(4)
})

it('从画布传递稳定的文件树身份和收集箱目标，撤权与只读时限制入口', async () => {
  const page: FolderPage = { cursor: 'owner-cursor', tabId: 'owner', layoutKey: 'owner-key', storageHint: 'project', git: null,
    page: 0, hasNext: false, breadcrumbs: ['合成项目'], entries: [] }
  const source = { ...page, tabId: 'source', cursor: 'source-cursor', layoutKey: 'source-key' }
  const node: GraphNode = { ...files[0]!, kind: 'fileReference', source: { tabId: 'source', recordId: 'record' } }
  let drawing: Drawing = { version: 1, revision: 'r1', canSave: true, nodes: [topic, node],
    edges: [{ id: 'attachment', kind: 'hierarchy', from: 'topic', to: node.id }] }
  request.mockImplementation(async command => command === 'graph_current' ? drawing : null)
  const props = { page, pages: [page, source], session: 'session', canvas: { id: 'canvas', name: '设计' }, language: 'en' as const,
    onBusy: vi.fn(), onExpired: vi.fn(), onRefresh: vi.fn(), onDirty: vi.fn(), onLocate: vi.fn(), onTree: vi.fn(), onInbox: vi.fn() }
  const view = render(<Graph {...props}/>)
  const inbox = () => screen.getByRole<HTMLButtonElement>('button', { name: 'Open inbox' })
  const tree = () => screen.getByRole('button', { name: 'Show in file tree' })
  fireEvent.click(await screen.findByRole('button', { name: '校对' }))
  fireEvent.click(inbox())
  expect(props.onInbox).toHaveBeenLastCalledWith({ tabId: 'owner', canvasId: 'canvas', parent: 'topic' })

  fireEvent.click(screen.getByRole('tab', { name: 'Attachments' }))
  fireEvent.click(within(screen.getByRole('tabpanel')).getByRole('button', { name: '报价.txt' }))
  fireEvent.click(tree())
  expect(props.onTree).toHaveBeenLastCalledWith({ tabId: 'source', recordId: 'record' })
  fireEvent.click(inbox())
  expect(props.onInbox).toHaveBeenLastCalledWith({ tabId: 'owner', canvasId: 'canvas' })

  fireEvent(window, new Event('blur'))
  expect(screen.queryByRole('button', { name: 'Show in file tree' })).toBeNull()
  expect(inbox().disabled).toBe(true)
  drawing = { ...drawing, canSave: false, revision: 'r2' }
  fireEvent(window, new Event('focus'))
  await screen.findByText('Canvas is read-only')
  expect(inbox().disabled).toBe(true)
  expect(tree()).toBeTruthy()

  drawing = { ...drawing, revision: 'r3', nodes: [topic, { ...node, state: 'unavailable', label: null }] }
  view.rerender(<Graph {...props} pages={[page]}/>)
  await screen.findByText('Source unavailable', { selector: '.fw-graph-detail-title small' })
  expect(screen.queryByRole('button', { name: 'Show in file tree' })).toBeNull()
})

it.each([true, false])('收集箱返回等待绘图读取，只恢复一次可用按钮的焦点（可写 %s）', async canSave => {
  const page: FolderPage = { cursor: 'owner-cursor', tabId: 'owner', storageHint: 'project', git: null,
    page: 0, hasNext: false, breadcrumbs: ['合成项目'], entries: [] }
  let loaded: (drawing: Drawing) => void = () => undefined
  const pendingDrawing = new Promise<Drawing>(resolve => { loaded = resolve })
  request.mockImplementation(async command => command === 'graph_current' ? pendingDrawing : null)
  const restoreInboxFocus = vi.fn()
  const props = { page, pages: [page], session: 'session', canvas: { id: 'canvas', name: '设计' }, language: 'zh' as const,
    onBusy: vi.fn(), onExpired: vi.fn(), onRefresh: vi.fn(), onDirty: vi.fn(), onLocate: vi.fn(), onInbox: vi.fn() }
  const view = render(<><button type="button">返回占位</button><Graph {...props} {...{ restoreInboxFocus }}/></>)
  const other = screen.getByRole('button', { name: '返回占位' })
  const inbox = screen.getByRole<HTMLButtonElement>('button', { name: '打开收集箱' })
  act(() => other.focus())
  expect(inbox.disabled).toBe(true)
  expect(restoreInboxFocus).not.toHaveBeenCalled()

  await act(async () => loaded({ version: 1, revision: 'r1', canSave, nodes: [topic], edges: [] }))
  expect(document.activeElement).toBe(canSave ? inbox : other)
  expect(restoreInboxFocus).toHaveBeenCalledTimes(1)

  const replacement = vi.fn()
  act(() => other.focus())
  view.rerender(<><button type="button">返回占位</button><Graph {...props} restoreInboxFocus={replacement}/></>)
  expect(document.activeElement).toBe(other)
  expect(replacement).not.toHaveBeenCalled()
})
