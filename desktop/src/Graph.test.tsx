// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import cases from '../../tests/graph-v1.json'
import type { Drawing } from './bridge/graph'
import { Graph } from './Graph'
import type { FolderPage } from './bridge/folder'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const fixture = cases as Omit<typeof cases, 'empty' | 'saved'> & { empty: Drawing; saved: Drawing }
const page: FolderPage = {
  cursor: 'root', tabId: 'tab', layoutKey: 'project', storageHint: 'project', git: null,
  page: 0, hasNext: false, breadcrumbs: ['合成项目'], entries: [],
}
const source: FolderPage = { ...page, cursor: 'source', tabId: 'tab2', layoutKey: 'other', breadcrumbs: ['资料项目'] }
const located = { ...fixture.locate, page: { ...source, cursor: 'source-located', breadcrumbs: ['资料项目', '资料'] } }
const props = () => ({
  session: 'session', page, pages: [page, source], canvas: { id:'canvas', name:'资料组织' },
  language: 'zh' as const, onDirty: vi.fn(), onBusy: vi.fn(), onExpired: vi.fn(), onLocate: vi.fn(), onRefresh: vi.fn(),
})
const scope = { version: 1, session: 'session', cursor: 'root', canvasId: 'canvas' }
const lease = { state: 'local', editor: null, generation: null }
const button = (name: string) => screen.getByRole('button', { name })
const change = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } })
afterEach(() => { cleanup(); request.mockReset() })

it('在独立画布添加主题并重开读取保存后的画布', async () => {
  let current = fixture.empty
  request.mockImplementation(async command => {
    if (command === 'graph_current') return current
    if (command === 'sharing_status') return lease
    if (command === 'graph_apply') return current = fixture.saved
    throw Error(command)
  })
  const params = props()
  const view = render(<Graph {...params}/>)
  await screen.findByText('画布为空')
  fireEvent.click(button('添加节点'))
  change('名称', '交付资料')
  fireEvent.click(button('添加'))
  await screen.findByRole('button', { name:'交付资料' })
  expect(request).toHaveBeenCalledWith('graph_apply', {
    ...scope, revision: 'r1', generation: null, edit: { op:'add', kind:'topic', label:'交付资料' },
  })
  expect(params.onDirty.mock.calls).toEqual([[true], [false]])
  view.unmount()
  render(<Graph {...params}/>)
  await screen.findByRole('button', { name:'交付资料' })
})

it('从另一授权目录添加文件引用并按宿主回执定位', async () => {
  let current = fixture.empty
  request.mockImplementation(async command => {
    if (command === 'graph_current') return current
    if (command === 'graph_targets') return fixture.targets
    if (command === 'sharing_status') return lease
    if (command === 'graph_apply') return current = {
      ...fixture.saved, nodes: [{ id: 'n2', kind: 'fileReference', label: '草图.png', state: 'ready' }], edges: [],
    }
    if (command === 'graph_locate') return located
    throw Error(command)
  })
  const params = props()
  render(<Graph {...params}/>)
  await screen.findByText('画布为空')
  fireEvent.click(button('添加节点'))
  expect(screen.getByLabelText<HTMLSelectElement>('节点类型').options).toHaveLength(19)
  change('节点类型', 'fileReference')
  change('来源目录', 'tab2')
  await screen.findByRole('option', { name: '资料 / 草图.png' })
  change('引用目标', 't1')
  fireEvent.click(button('添加'))
  fireEvent.click(await screen.findByRole('button', { name: '草图.png' }))
  fireEvent.click(button('定位来源'))
  const [, initial] = request.mock.calls.find(([command]) => command === 'graph_current')!
  const { subscriptionId } = initial as { subscriptionId: string }
  expect(subscriptionId).toEqual(expect.any(String))
  expect(request).toHaveBeenCalledWith('graph_targets', { ...scope, tabId: 'tab2', subscriptionId })
  expect(request).toHaveBeenCalledWith('graph_apply', {
    ...scope, revision:'r1', generation: null, edit: fixture.add,
  })
  await waitFor(() => expect(params.onLocate).toHaveBeenCalledWith(
    { tabId:'tab2', path:['资料','草图.png'], canvasId:null, page:located.page }, 'fileReference',
  ))
})

it('在画布中绘制、创建和移除关系并移除节点', async () => {
  let current = fixture.saved
  request.mockImplementation(async (command, args) => {
    if (command === 'graph_current') return current
    if (command === 'sharing_status') return lease
    if (command === 'graph_apply') {
      const { edit } = args as { edit: { op: string } }
      if (edit.op === 'connect') current = {
        ...current, revision:'r3', edges: [...current.edges, { id:'e2', kind:'custom', from:'n1', to:'n3' }],
      }
      if (edit.op === 'disconnect') current = { ...current, revision:'r4', edges: current.edges.filter(edge => edge.id !== 'e1') }
      if (edit.op === 'remove') current = { ...current, revision:'r5', nodes: current.nodes.slice(1), edges: [] }
      return current
    }
    throw Error(command)
  })
  const view = render(<Graph {...props()}/>)
  fireEvent.click(await screen.findByRole('button', { name: '交付资料' }))
  expect(view.container.querySelector('path[data-kind=reference]')).toBeTruthy()
  fireEvent.click(button('添加关系'))
  change('关系类型', 'custom')
  change('终点', 'n3')
  fireEvent.click(button('添加'))
  await waitFor(() => expect(view.container.querySelector('path[data-kind=custom]')).toBeTruthy())
  expect(request).toHaveBeenCalledWith('graph_apply', {
    ...scope, revision:'r2', generation: null, edit: { op:'connect', kind:'custom', from:'n1', to:'n3' },
  })
  fireEvent.click(button('移除关系 · 逻辑引用 · 交付资料 → 文件引用'))
  await waitFor(() => expect(view.container.querySelector('path[data-kind=reference]')).toBeNull())
  expect(request).toHaveBeenCalledWith('graph_apply', {
    ...scope, revision:'r3', generation: null, edit: fixture.disconnect,
  })
  fireEvent.click(button('移除节点'))
  await waitFor(() => expect(screen.queryByRole('button', { name:'交付资料' })).toBeNull())
  expect(request).toHaveBeenCalledWith('graph_apply', {
    ...scope, revision:'r4', generation: null, edit: fixture.remove,
  })
})

it('保留旧修订失败的输入，要求读取新修订再保存', async () => {
  let current = fixture.empty
  request.mockImplementation(async command => {
    if (command === 'graph_current') return current
    if (command === 'sharing_status') return lease
    if (command === 'graph_apply') {
      if (current === fixture.empty) {
        current = { ...fixture.empty, revision: 'r9' }
        throw { code:'STORAGE_CHANGED' }
      }
      return current = { ...fixture.saved, revision: 'r10' }
    }
    throw Error(command)
  })
  const params = props()
  render(<Graph {...params}/>)
  await screen.findByText('画布为空')
  fireEvent.click(button('添加节点'))
  change('名称', '交付资料')
  fireEvent.click(button('添加'))
  expect((await screen.findByRole('alert')).textContent).toContain('画布已变更')
  expect(screen.getByLabelText<HTMLInputElement>('名称').value).toBe('交付资料')
  expect(button('添加').matches(':disabled')).toBe(true)
  fireEvent.click(button('重新读取'))
  await waitFor(() => expect(button('添加').matches(':disabled')).toBe(false))
  fireEvent.click(button('添加'))
  await screen.findByRole('button', { name:'交付资料' })
  expect(request).toHaveBeenLastCalledWith('graph_current', { ...scope, subscriptionId: expect.any(String) })
  expect(request).toHaveBeenCalledWith('graph_apply', {
    ...scope, revision: 'r9', generation: null, edit: { op:'add', kind:'topic', label:'交付资料' },
  })
})

it('来源通知立即收起旧内容并丢弃迟到的定位回执', async () => {
  let endLocate: ((result: typeof fixture.locate) => void) | undefined
  let current: Drawing = {
    ...fixture.saved, nodes: [{ id: 'n2', kind: 'fileReference', label: '来源资料.png', state: 'ready' }], edges: [],
  }
  request.mockImplementation(async command => {
    if (command === 'graph_current') return current
    if (command === 'graph_locate') return new Promise(resolve => { endLocate = resolve })
    return null
  })
  const params = props()
  const view = render(<Graph {...params}/>)
  fireEvent.click(await screen.findByRole('button', { name: '来源资料.png' }))
  fireEvent.click(button('定位来源'))
  expect(endLocate).toBeDefined()
  const [, args] = request.mock.calls.find(([command]) => command === 'graph_current')!
  const { subscriptionId } = args as { subscriptionId: string }
  current = { ...fixture.saved, canSave: false }
  fireEvent(window, new CustomEvent('folderweave-graph', { detail: { subscriptionId } }))
  expect(screen.queryAllByText('来源资料.png')).toEqual([])
  await act(async () => endLocate?.(fixture.locate))
  expect(params.onLocate).not.toHaveBeenCalled()
  await screen.findByText('画布为只读')
  expect(button('添加节点').matches(':disabled')).toBe(true)
  await screen.findByRole('button', { name: '文件引用' })
  view.unmount()
  expect(request).toHaveBeenCalledWith('graph_cancel', {
    version: 1, session: 'session', cursor: 'root', subscriptionId,
  })
})

it('空间授权失效时清空画布、草稿和旧目标', async () => {
  request.mockImplementation(async command => {
    if (command === 'graph_current') return fixture.saved
    if (command === 'graph_targets') throw { code:'STALE_SESSION' }
    return null
  })
  const params = props()
  render(<Graph {...params}/>)
  await screen.findByRole('button', { name:'交付资料' })
  fireEvent.click(button('添加节点'))
  change('节点类型', 'fileReference')
  await screen.findByText('当前工作空间授权已失效。')
  expect(params.onExpired).toHaveBeenCalledOnce()
  expect(params.onDirty.mock.calls).toEqual([[true], [false]])
  expect(screen.queryByRole('form', { name:'添加节点' })).toBeNull()
  expect(screen.queryByRole('button', { name:'交付资料' })).toBeNull()
})

it('切换画布时释放草稿和订阅，迟到的目标列表不会进入新图', async () => {
  let finish: ((result: typeof fixture.targets) => void) | undefined
  request.mockImplementation(async command => {
    if (command === 'graph_current') return fixture.empty
    if (command === 'graph_targets') return new Promise(resolve => { finish = resolve })
    return null
  })
  const params = props()
  const view = render(<Graph {...params}/>)
  await screen.findByText('画布为空')
  fireEvent.click(button('添加节点'))
  change('节点类型', 'fileReference')
  await waitFor(() => expect(finish).toBeDefined())
  view.rerender(<Graph {...params} canvas={{ id:'second', name:'第二张图' }}/>)
  await screen.findByRole('region', { name:'第二张图' })
  await act(async () => finish?.(fixture.targets))
  expect(screen.queryByRole('option', { name:'资料 / 草图.png' })).toBeNull()
  expect(params.onDirty.mock.calls).toEqual([[true], [false]])
  expect(request).toHaveBeenCalledWith('graph_current', { ...scope, canvasId:'second', subscriptionId: expect.any(String) })
  expect(request).toHaveBeenCalledWith('graph_cancel', { version:1, session:'session', cursor:'root', subscriptionId: expect.any(String) })
})

it('待接入占位节点可以保存在图内并通过键盘回到节点', async () => {
  let current = fixture.empty
  request.mockImplementation(async command => {
    if (command === 'graph_current') return current
    if (command === 'sharing_status') return lease
    if (command === 'graph_apply') return current = fixture.saved
    return null
  })
  render(<Graph {...props()}/>)
  await screen.findByText('画布为空')
  fireEvent.click(button('添加节点'))
  change('节点类型', 'todo')
  await screen.findByText('主体尚未接入')
  fireEvent.click(button('添加'))
  const node = await screen.findByRole('button', { name:'待办' })
  fireEvent.click(node)
  fireEvent.click(button('在画布中定位'))
  expect(document.activeElement).toEqual(node)
  expect(request).toHaveBeenCalledWith('graph_apply', {
    ...scope, revision:'r1', generation: null, edit: { op:'add', kind:'todo' },
  })
  expect(request.mock.calls.some(([command]) => command === 'graph_locate')).toBe(false)
})

it('来源规则变更时废弃同一画布修订下先前的目标令牌', async () => {
  let denied = false
  request.mockImplementation(async (command, args) => {
    if (command === 'graph_current') return fixture.empty
    if (command === 'graph_targets') return (args as {tabId:string}).tabId === 'tab2' && !denied
      ? fixture.targets : { version:1, targets:[] }
    return null
  })
  render(<Graph {...props()}/>)
  await screen.findByText('画布为空')
  fireEvent.click(button('添加节点'))
  change('节点类型', 'fileReference')
  change('来源目录', 'tab2')
  await screen.findByRole('option', { name:'资料 / 草图.png' })
  change('引用目标', 't1')
  expect(button('添加').matches(':disabled')).toBe(false)
  denied = true
  fireEvent(window, new CustomEvent('folderweave-change', { detail: { kind:'rules', layoutKey:source.layoutKey } }))
  await screen.findByText('这个目录没有该类型的目标。')
  expect(screen.queryByRole('option', { name:'资料 / 草图.png' })).toBeNull()
  expect(button('添加').matches(':disabled')).toBe(true)
  expect(request.mock.calls.some(([command]) => command === 'graph_apply')).toBe(false)
})

it('大候选列表按路径筛选并分页，仍可选中首屏之外的目标', async () => {
  const targets = Array.from({ length: 120 }, (_, index) => ({
    id: `t${index}`, kind:'file', path:['资料', `草图-${index}.png`],
  }))
  request.mockImplementation(async command => {
    if (command === 'graph_current') return fixture.empty
    if (command === 'graph_targets') return { version:1, targets }
    return null
  })
  render(<Graph {...props()}/>)
  await screen.findByText('画布为空')
  fireEvent.click(button('添加节点'))
  change('节点类型', 'fileReference')
  await screen.findByRole('option', { name:'资料 / 草图-0.png' })
  expect(screen.getByLabelText<HTMLSelectElement>('引用目标').options).toHaveLength(101)
  expect(screen.queryByRole('option', { name:'资料 / 草图-119.png' })).toBeNull()
  fireEvent.click(button('下一页'))
  await screen.findByRole('option', { name:'资料 / 草图-119.png' })
  change('筛选目标', '草图-30')
  expect(screen.getByLabelText<HTMLSelectElement>('引用目标').options).toHaveLength(2)
  await screen.findByRole('option', { name:'资料 / 草图-30.png' })
  change('引用目标', 't30')
  expect(button('添加').matches(':disabled')).toBe(false)
})

it('外部来源定位完成前暂时禁止打开或提交画布编辑', async () => {
  let routed: (() => void) | undefined
  request.mockImplementation(async command => {
    if (command === 'graph_current') return {
      ...fixture.saved, nodes: [{ id:'n2', kind:'fileReference', label:'草图.png', state:'ready' }], edges: [],
    }
    if (command === 'graph_locate') return located
    return null
  })
  const onLocate = vi.fn(() => new Promise<void>(resolve => { routed = resolve }))
  render(<Graph {...props()} onLocate={onLocate}/>)
  fireEvent.click(await screen.findByRole('button', { name:'草图.png' }))
  fireEvent.click(button('定位来源'))
  await waitFor(() => expect(onLocate).toHaveBeenCalledOnce())
  expect(button('添加节点').matches(':disabled')).toBe(true)
  await act(async () => routed?.())
  expect(button('添加节点').matches(':disabled')).toBe(false)
})

it('写入成功但重读失败时关闭表单并只提供重新读取', async () => {
  let committed = false
  let ready = false
  request.mockImplementation(async command => {
    if (command === 'graph_current') {
      if (!committed) return fixture.empty
      if (ready) return fixture.saved
      throw { code:'STORAGE_ERROR' }
    }
    if (command === 'sharing_status') return lease
    if (command === 'graph_apply') {
      committed = true
      return null
    }
    return null
  })
  const params = props()
  render(<Graph {...params}/>)
  await screen.findByText('画布为空')
  fireEvent.click(button('添加节点'))
  change('名称', '交付资料')
  fireEvent.click(button('添加'))
  const issue = await screen.findByRole('alert')
  expect(issue.textContent).toContain('画布已保存，但刷新失败。')
  expect(screen.queryByRole('form', { name:'添加节点' })).toBeNull()
  expect(params.onDirty.mock.calls).toEqual([[true], [false]])

  ready = true
  fireEvent.click(button('重新读取'))
  await screen.findByRole('button', { name:'交付资料' })
  expect(request.mock.calls.filter(([command]) => command === 'graph_apply')).toHaveLength(1)
})

it('失焦遮蔽画布和来源目录，重新聚焦后保留节点草稿并重读', async () => {
  let restored = false
  let endTargets: ((result: typeof fixture.targets) => void) | undefined
  request.mockImplementation(async command => {
    if (command === 'graph_current') return restored ? { ...fixture.empty, revision:'r3' } : fixture.saved
    if (command === 'graph_targets') {
      if (restored) return { version:1, targets:[] }
      return new Promise(resolve => { endTargets = resolve })
    }
    return null
  })
  const params = props()
  render(<Graph {...params}/>)
  await screen.findByRole('button', { name:'交付资料' })
  fireEvent.click(button('添加节点'))
  change('节点类型', 'fileReference')
  change('来源目录', 'tab2')
  await waitFor(() => expect(endTargets).toBeDefined())
  fireEvent(window, new Event('blur'))
  expect(screen.queryByRole('button', { name:'交付资料' })).toBeNull()
  expect(screen.queryByRole('option', { name:'资料项目' })).toBeNull()
  await act(async () => endTargets?.(fixture.targets))
  expect(screen.queryByRole('option', { name:'资料 / 草图.png' })).toBeNull()
  expect(params.onDirty.mock.calls).toEqual([[true]])

  restored = true
  fireEvent(window, new Event('focus'))
  await screen.findByText('这个目录没有该类型的目标。')
  expect(screen.getByLabelText<HTMLSelectElement>('节点类型').value).toBe('fileReference')
  expect(screen.getByLabelText<HTMLSelectElement>('来源目录').value).toBe('tab2')
  expect(screen.queryByRole('button', { name:'交付资料' })).toBeNull()
  expect(params.onDirty.mock.calls).toEqual([[true]])
})

it('切图前发出的定位迟到成功时，只对齐来源旧游标', async () => {
  let finish: ((result: typeof located) => void) | undefined
  request.mockImplementation(async command => {
    if (command === 'graph_current') return {
      ...fixture.saved, nodes: [{ id:'n2', kind:'fileReference', label:'草图.png', state:'ready' }], edges: [],
    }
    if (command === 'graph_locate') return new Promise(resolve => { finish = resolve })
    return null
  })
  const params = props()
  const advanced = vi.fn()
  const view = render(<Graph {...params} onLocationAdvanced={advanced}/>)
  fireEvent.click(await screen.findByRole('button', { name:'草图.png' }))
  fireEvent.click(button('定位来源'))
  expect(finish).toBeDefined()
  view.rerender(<Graph {...params} onLocationAdvanced={advanced} canvas={{ id:'second', name:'第二张图' }}/>)
  await act(async () => finish?.(located))
  expect(params.onLocate).not.toHaveBeenCalled()
  expect(advanced).toHaveBeenCalledWith({
    tabId:'tab2', path:['资料','草图.png'], canvasId:null, page:located.page,
  }, 'source')
})

it('文档初始不可见时保持遮蔽，重新可见后读取画布', async () => {
  let hidden = true
  const visibility = vi.spyOn(document, 'hidden', 'get').mockImplementation(() => hidden)
  try {
    request.mockImplementation(async command => command === 'graph_current' ? fixture.saved : null)
    render(<Graph {...props()}/>)
    await screen.findByText('返回窗口后重新读取画布。')
    expect(request.mock.calls.some(([command]) => command === 'graph_current')).toBe(false)
    hidden = false
    fireEvent(document, new Event('visibilitychange'))
    await screen.findByRole('button', { name:'交付资料' })
  } finally {
    visibility.mockRestore()
  }
})

it('引用候选优先显示文件名，可核对完整长路径及同名项目或画布的序号', async () => {
  const folder = '已归档的原始设计文件与补充材料'.repeat(5)
  const targetPath = `${folder} / 图纸 / 定稿.png`
  request.mockImplementation(async command => {
    if (command === 'graph_current') return fixture.empty
    if (command === 'graph_targets') return {
      version:1, targets:[
        { id:'file', kind:'file', path:[folder, '图纸', '定稿.png'] },
        { id:'canvas-1', kind:'canvas', path:['交付'] },
        { id:'canvas-2', kind:'canvas', path:['交付'] },
        { id:'project-1', kind:'project', path:['归档'] },
        { id:'project-2', kind:'project', path:['归档'] },
      ],
    }
    return null
  })
  render(<Graph {...props()}/>)
  await screen.findByText('画布为空')
  fireEvent.click(button('添加节点'))
  change('节点类型', 'fileReference')
  const target = await screen.findByRole('option', { name:targetPath })
  expect(target.textContent?.startsWith('定稿.png')).toBe(true)
  expect(target.title).toBe(targetPath)
  change('引用目标', 'file')
  expect(screen.getByLabelText('引用目标').title).toBe(targetPath)
  expect(screen.getByText(targetPath)).toBeTruthy()

  change('节点类型', 'canvasReference')
  expect((await screen.findByRole('option', { name:'交付 (1/2)' })).textContent).toBe('(1/2) 交付')
  expect((await screen.findByRole('option', { name:'交付 (2/2)' })).textContent).toBe('(2/2) 交付')
  change('节点类型', 'project')
  expect((await screen.findByRole('option', { name:'归档 (1/2)' })).textContent).toBe('(1/2) 归档')
  expect((await screen.findByRole('option', { name:'归档 (2/2)' })).textContent).toBe('(2/2) 归档')
})
