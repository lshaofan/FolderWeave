// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { InboxPage } from './InboxPage'
import type { FolderPage } from './bridge/folder'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
const empty = { version: 1, revision: '0', canEdit: true, watching: [], items: [] }
const root: FolderPage = { tabId: 'a', cursor: 'a1', breadcrumbs: ['合同'], storageHint: 'private',
  git: null, entries: [], page: 0, hasNext: false }
const other: FolderPage = { ...root, tabId: 'b', cursor: 'b1', breadcrumbs: ['交付'] }
const props = { session: 'space', pages: [root, other], active: root, language: 'zh' as const,
  onExpired: vi.fn(), onDirty: vi.fn(), onBusy: vi.fn(), onClose: vi.fn(), onPick: vi.fn(), readOnly: false }
const button = (name: string) => screen.getByRole('button', { name })
afterEach(() => { cleanup(); vi.resetAllMocks() })

it('waits for an explicit paste and confirms sanitized rich text before collecting it', async () => {
  request.mockImplementation(async name => name === 'inbox_current' ? empty : {
    ...empty, revision: '1', items: [{ id: '1', format: 'rich', label: '**评审**', state: 'pending' }],
  })
  render(<InboxPage {...props}/>)
  const target = await screen.findByRole('region', { name: '收集箱' })
  await screen.findByText('暂无待整理资料')
  expect(request.mock.calls.map(([name]) => name)).toEqual(['inbox_current'])
  fireEvent.paste(target, { clipboardData: { getData: (name: string) => name === 'text/html'
    ? '<strong>评审</strong><script>secret</script><img src="https://example.invalid/image.png">' : '' } })
  expect(screen.getByDisplayValue('**评审**')).toBeTruthy()
  expect(request).toHaveBeenCalledTimes(1)
  fireEvent.click(button('加入收集箱'))
  await waitFor(() => expect(request).toHaveBeenCalledWith('inbox_apply', { version: 1, session: 'space', revision: '0',
    edit: { op: 'capture', format: 'rich', content: '**评审**' } }))
  await screen.findByText('**评审**')
})

it('requires an explicit source path for a dropped file with duplicate names', async () => {
  request.mockImplementation(async name => {
    if (name === 'inbox_current') return empty
    if (name === 'inbox_sources') return { version: 1, entries: [
      { id: 'first', kind: 'file', path: ['原始', '合同.pdf'] }, { id: 'second', kind: 'file', path: ['报价', '合同.pdf'] },
    ] }
    return { ...empty, revision: '1', items: [{ id: '1', format: 'file', label: '合同.pdf', state: 'pending' }] }
  })
  render(<InboxPage {...props}/>)
  await screen.findByText('暂无待整理资料')
  fireEvent.drop(screen.getByRole('region', { name: '收集箱' }), {
    dataTransfer: { files: [new File(['contents'], '合同.pdf', { type: 'application/pdf' })] },
  })
  const choice = await screen.findByLabelText('确认来源路径')
  expect(request).toHaveBeenCalledWith('inbox_sources', { version: 1, session: 'space', tabId: 'a', name: '合同.pdf', kind: 'file' })
  expect((button('加入收集箱') as HTMLButtonElement).disabled).toBe(true)
  fireEvent.change(choice, { target: { value: 'second' } })
  fireEvent.click(button('加入收集箱'))
  await screen.findByRole('checkbox', { name: '合同.pdf' })
  expect(request).toHaveBeenCalledWith('inbox_apply', { version: 1, session: 'space', revision: '0',
    edit: { op: 'source', tabId: 'a', recordId: 'second' } })
})

it('suggests one category for selected documents and keeps them selected after a failed batch', async () => {
  const pending = { ...empty, items: ['报价.pdf', '合同.docx'].map((label, i) => ({ id: String(i), format: 'file', label, state: 'pending' })) }
  let fail = true
  request.mockImplementation(async name => {
    if (name === 'inbox_current') return pending
    if (fail) { fail = false; throw { code: 'IO' } }
    return { ...pending, revision: '1', items: pending.items.map(item => ({ ...item, state: 'classified', category: '文档' })) }
  })
  render(<InboxPage {...props}/>)
  fireEvent.click(await screen.findByRole('checkbox', { name: '报价.pdf' }))
  fireEvent.click(screen.getByRole('checkbox', { name: '合同.docx' }))
  fireEvent.click(button('批量归类'))
  expect(screen.getByDisplayValue('文档')).toBeTruthy()
  fireEvent.click(button('确认归类'))
  await screen.findByRole('alert')
  expect(screen.getByDisplayValue('文档')).toBeTruthy()
  fireEvent.click(button('确认归类'))
  await screen.findByText('暂无待整理资料')
  expect(request).toHaveBeenLastCalledWith('inbox_apply', { version: 1, session: 'space', revision: '0',
    edit: { op: 'classify', ids: ['0', '1'], category: '文档' } })
  fireEvent.click(button('已归类 2'))
  expect(await screen.findByTitle('报价.pdf')).toBeTruthy()
})

it('shows acquisition as off by default and enables it only for the selected authorized root', async () => {
  let view: { version: number; revision: string; canEdit: boolean; watching: string[]; items: unknown[] } = empty
  request.mockImplementation(async (name, args) => {
    if (name === 'inbox_current') return view
    const { edit } = args as {edit: {tabId:string; enabled:boolean}}
    return view = { ...view, revision: edit.enabled ? '1' : '2', watching: edit.enabled ? [edit.tabId] : [] }
  })
  render(<InboxPage {...props}/>)
  await screen.findByText('暂无待整理资料')
  fireEvent.click(button('自动收集'))
  expect(await screen.findByText('自动收集已关闭')).toBeTruthy()
  expect(request.mock.calls.map(([name]) => name)).toEqual(['inbox_current'])
  expect((button('授权自动收集') as HTMLButtonElement).disabled).toBe(true)
  fireEvent.change(screen.getByLabelText('自动收集目录'), { target: { value: 'b' } })
  fireEvent.click(button('授权自动收集'))
  await waitFor(() => expect(request).toHaveBeenCalledWith('inbox_apply', { version: 1, session: 'space', revision: '0',
    edit: { op: 'watch', tabId: 'b', enabled: true } }))
  fireEvent.click(await screen.findByRole('button', { name: '停止自动收集' }))
  await screen.findByText('自动收集已关闭')
  expect(request).toHaveBeenLastCalledWith('inbox_apply', { version: 1, session: 'space', revision: '1',
    edit: { op: 'watch', tabId: 'b', enabled: false } })
  view = { ...view, revision: '3', items: [{ id: '2', format: 'file', label: '已入箱.txt', state: 'pending' }] }
  act(() => window.dispatchEvent(new Event('folderweave-inbox')))
  fireEvent.click(button('完成'))
  await screen.findByTitle('已入箱.txt')
})

it('references a batch in a topic of another authorized project and retains it on a target conflict', async () => {
  const pending = { ...empty, items: [{ id: '1', format: 'file', label: '合同.pdf', state: 'pending' }] }
  let graphRevision = 'g1'
  request.mockImplementation(async name => {
    if (name === 'inbox_current') return pending
    if (name === 'overview_current') return { version: 1, projectId: 'project-b', canvases: [{ id: 'canvas-b', name: '交付画布' }] }
    if (name === 'graph_current') return { version: 1, revision: graphRevision, canSave: true, edges: [], nodes: [
      { id: 'topic-b', kind: 'topic', label: '交付内容', state: 'ready' },
    ] }
    if (name === 'sharing_status') return { state: 'local', editor: null, generation: null }
    if (graphRevision === 'g1') { graphRevision = 'g2'; throw { code: 'STALE_REVISION' } }
    return { ...pending, revision: '1', items: [{ ...pending.items[0], state: 'classified' }] }
  })
  render(<InboxPage {...props}/>)
  fireEvent.click(await screen.findByRole('checkbox', { name: '合同.pdf' }))
  fireEvent.click(button('引用到画布'))
  fireEvent.change(screen.getByLabelText('目标项目'), { target: { value: 'b' } })
  fireEvent.change(await screen.findByLabelText('目标画布'), { target: { value: 'canvas-b' } })
  fireEvent.change(await screen.findByLabelText('目标主题'), { target: { value: 'topic-b' } })
  fireEvent.click(button('确认引用'))
  await screen.findByText('资料已更新，请核对后再提交。')
  await waitFor(() => expect((button('确认引用') as HTMLButtonElement).disabled).toBe(false))
  expect((screen.getByLabelText('目标主题') as HTMLSelectElement).value).toBe('topic-b')
  fireEvent.click(button('确认引用'))
  await screen.findByText('暂无待整理资料')
  expect(request).toHaveBeenLastCalledWith('inbox_apply', { version: 1, session: 'space', revision: '0',
    edit: { op: 'reference', ids: ['1'], cursor: 'b1', canvasId: 'canvas-b', graphRevision: 'g2', parent: 'topic-b' } })
})

it('can open the add menu from the keyboard and returns focus when dismissed', async () => {
  request.mockResolvedValue(empty)
  render(<InboxPage {...props}/>)
  const add = await screen.findByText('添加资料')
  add.focus()
  fireEvent.keyDown(add, { key: 'ArrowDown' })
  const first = button('文本')
  expect(document.activeElement).toBe(first)
  fireEvent.keyDown(first, { key: 'Escape' })
  expect(document.activeElement).toBe(add)
  expect(request.mock.calls.map(([name]) => name)).toEqual(['inbox_current'])
})

it('ignores and restores selected items and blocks writes in a read-only space', async () => {
  const pending = { ...empty, items: [{ id: '1', format: 'file', label: '', state: 'pending' }] }
  let view = pending
  request.mockImplementation(async (name, args) => {
    if (name === 'inbox_current') return view
    const { op } = (args as { edit: { op: string } }).edit
    return view = { ...pending, revision: op === 'ignore' ? '1' : '2', items: [
      { ...pending.items[0]!, state: op === 'ignore' ? 'ignored' : 'pending' },
    ] }
  })
  const app = render(<InboxPage {...props}/>)
  fireEvent.click(await screen.findByRole('checkbox', { name: '来源不可用' }))
  expect((button('引用到画布') as HTMLButtonElement).disabled).toBe(true)
  fireEvent.click(button('忽略所选'))
  await screen.findByText('暂无待整理资料')
  expect(request).toHaveBeenLastCalledWith('inbox_apply', { version: 1, session: 'space', revision: '0',
    edit: { op: 'ignore', ids: ['1'] } })
  fireEvent.click(button('已忽略 1'))
  fireEvent.click(screen.getByRole('checkbox', { name: '来源不可用' }))
  fireEvent.click(button('移回待整理'))
  await screen.findByText('暂无已忽略资料')
  expect(request).toHaveBeenLastCalledWith('inbox_apply', { version: 1, session: 'space', revision: '1',
    edit: { op: 'restore', ids: ['1'] } })
  app.rerender(<InboxPage {...props} readOnly/>)
  fireEvent.click(button('待整理 1'))
  expect(screen.queryByRole('checkbox')).toBeNull()
  const calls = request.mock.calls.length
  fireEvent.paste(screen.getByRole('region', { name: '收集箱' }), { clipboardData: { getData: () => '禁止写入' } })
  expect(request).toHaveBeenCalledTimes(calls)
})

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => { resolve = done })
  return { promise, resolve }
}

function authorityChange(kind: 'rules' | 'project' | 'metadata' | 'sharing') {
  window.dispatchEvent(new CustomEvent('folderweave-change', { detail: { kind, layoutKey: '', tabId: 'other-window' } }))
}

it('hides an old file label immediately and ignores a superseded inbox read after cross-window revocation', async () => {
  const first = { ...empty, items: [{ id: 'secret', format: 'file', label: '旧授权资料.pdf', state: 'pending' }] }
  const beforeChange = deferred<typeof first>()
  const afterChange = deferred<typeof first>()
  request.mockResolvedValueOnce(first).mockReturnValueOnce(beforeChange.promise).mockReturnValueOnce(afterChange.promise)
  render(<InboxPage {...props}/>)
  await screen.findByTitle('旧授权资料.pdf')
  act(() => window.dispatchEvent(new Event('folderweave-inbox')))
  await waitFor(() => expect(request).toHaveBeenCalledTimes(2))
  act(() => authorityChange('rules'))
  expect(screen.queryByTitle('旧授权资料.pdf')).toBeNull()
  await act(async () => beforeChange.resolve(first))
  expect(screen.queryByTitle('旧授权资料.pdf')).toBeNull()
  await act(async () => afterChange.resolve({ ...first, items: [{ ...first.items[0]!, label: '' }] }))
  await screen.findByTitle('来源不可用')
  expect(request.mock.calls.map(([name]) => name)).toEqual(['inbox_current', 'inbox_current', 'inbox_current'])
})

it('clears source paths when authority changes or focus returns and preserves a typed source name', async () => {
  const candidates = (id: string, folder: string) => ({ version: 1, entries: [{ id, kind: 'file', path: [folder, '同名.pdf'] }] })
  const beforeFocus = deferred<ReturnType<typeof candidates>>()
  const afterFocus = deferred<ReturnType<typeof candidates>>()
  let sources = 0
  request.mockImplementation(async name => {
    if (name === 'inbox_current') return empty
    sources++
    if (sources === 1) return candidates('old-id', '旧目录')
    if (sources === 2) return beforeFocus.promise
    return afterFocus.promise
  })
  render(<InboxPage {...props}/>)
  fireEvent.click(await screen.findByText('添加资料'))
  fireEvent.click(button('文件引用'))
  fireEvent.change(screen.getByLabelText('原件名称'), { target: { value: '同名.pdf' } })
  fireEvent.click(button('重新读取'))
  await screen.findByRole('option', { name: '旧目录 / 同名.pdf' })
  act(() => authorityChange('rules'))
  expect(screen.queryByRole('option', { name: '旧目录 / 同名.pdf' })).toBeNull()
  expect(screen.getByDisplayValue('同名.pdf')).toBeTruthy()
  await waitFor(() => expect(sources).toBe(2))
  act(() => window.dispatchEvent(new Event('focus')))
  await act(async () => beforeFocus.resolve(candidates('stale-id', '失效路径')))
  expect(screen.queryByRole('option', { name: '失效路径 / 同名.pdf' })).toBeNull()
  await act(async () => afterFocus.resolve(candidates('new-id', '仍有授权')))
  await screen.findByRole('option', { name: '仍有授权 / 同名.pdf' })
  expect((button('加入收集箱') as HTMLButtonElement).disabled).toBe(true)
  expect(request.mock.calls.some(([name]) => name === 'inbox_apply')).toBe(false)
})

it('hides the destination canvas and topic until project authority is verified again', async () => {
  const pending = { ...empty, items: [{ id: '1', format: 'file', label: '合同.pdf', state: 'pending' }] }
  const overview = (label: string) => ({ version: 1, projectId: 'project-b', canvases: [{ id: 'canvas-b', name: label }] })
  const drawing = (label: string) => ({ version: 1, revision: label, canSave: true, edges: [], nodes: [
    { id: 'topic-b', kind: 'topic', label, state: 'ready' },
  ] })
  const refreshedOverview = deferred<ReturnType<typeof overview>>()
  const refreshedDrawing = deferred<ReturnType<typeof drawing>>()
  let changed = false
  request.mockImplementation(async name => {
    if (name === 'inbox_current') return pending
    if (name === 'overview_current') return changed ? refreshedOverview.promise : overview('旧画布')
    if (name === 'graph_current') return changed ? refreshedDrawing.promise : drawing('旧主题')
    if (name === 'sharing_status') return { state: 'local', editor: null, generation: null }
  })
  render(<InboxPage {...props}/>)
  fireEvent.click(await screen.findByRole('checkbox', { name: '合同.pdf' }))
  fireEvent.click(button('引用到画布'))
  fireEvent.change(screen.getByLabelText('目标项目'), { target: { value: 'b' } })
  fireEvent.change(await screen.findByLabelText('目标画布'), { target: { value: 'canvas-b' } })
  fireEvent.change(await screen.findByLabelText('目标主题'), { target: { value: 'topic-b' } })
  changed = true
  act(() => authorityChange('project'))
  expect(screen.queryByRole('option', { name: '旧画布' })).toBeNull()
  expect(screen.queryByRole('option', { name: /旧主题/ })).toBeNull()
  expect(screen.queryByRole('button', { name: '确认引用' })).toBeNull()
  await act(async () => refreshedOverview.resolve(overview('仍有授权画布')))
  expect((await screen.findByLabelText('目标画布') as HTMLSelectElement).value).toBe('canvas-b')
  expect(screen.queryByRole('option', { name: /旧主题/ })).toBeNull()
  await act(async () => refreshedDrawing.resolve(drawing('仍有授权主题')))
  expect((await screen.findByLabelText('目标主题') as HTMLSelectElement).value).toBe('topic-b')
  expect(request.mock.calls.some(([name]) => name === 'inbox_apply')).toBe(false)
})

it('keeps manual drafts across blur and rejects authority responses while hidden', async () => {
  const pending = { ...empty, items: [{ id: '1', format: 'file', label: '窗口资料.pdf', state: 'pending' }] }
  const recheck = deferred<typeof pending>()
  request.mockResolvedValueOnce(pending).mockReturnValueOnce(recheck.promise).mockResolvedValue(empty)
  let visibility: DocumentVisibilityState = 'visible'
  const status = vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility)
  try {
    render(<InboxPage {...props}/>)
    await screen.findByTitle('窗口资料.pdf')
    fireEvent.paste(screen.getByRole('region', { name: '收集箱' }), { clipboardData: { getData: (format: string) => format === 'text/plain' ? '手动草稿' : '' } })
    act(() => window.dispatchEvent(new Event('folderweave-inbox')))
    await waitFor(() => expect(request).toHaveBeenCalledTimes(2))
    act(() => window.dispatchEvent(new Event('blur')))
    expect(screen.getByDisplayValue('手动草稿')).toBeTruthy()
    expect((button('加入收集箱') as HTMLButtonElement).disabled).toBe(true)
    visibility = 'hidden'
    act(() => document.dispatchEvent(new Event('visibilitychange')))
    await act(async () => recheck.resolve(pending))
    act(() => authorityChange('rules'))
    act(() => window.dispatchEvent(new Event('focus')))
    expect(request).toHaveBeenCalledTimes(2)
    visibility = 'visible'
    act(() => document.dispatchEvent(new Event('visibilitychange')))
    await waitFor(() => expect((button('加入收集箱') as HTMLButtonElement).disabled).toBe(false))
    expect(screen.getByDisplayValue('手动草稿')).toBeTruthy()
    fireEvent.click(button('取消'))
    await screen.findByText('暂无待整理资料')
    expect(screen.queryByTitle('窗口资料.pdf')).toBeNull()
    expect(request.mock.calls.map(([name]) => name)).toEqual(['inbox_current', 'inbox_current', 'inbox_current'])
  } finally { status.mockRestore() }
})

it('clears displayed automatic collection as soon as rules revoke it and discards an old watch response', async () => {
  const watching = { ...empty, watching: ['a'] }
  const toggled = deferred<typeof watching>()
  const verified = deferred<typeof watching>()
  request.mockResolvedValueOnce(watching).mockReturnValueOnce(toggled.promise).mockReturnValueOnce(verified.promise)
  render(<InboxPage {...props}/>)
  fireEvent.click(await screen.findByRole('button', { name: /^自动收集\s*1$/ }))
  expect(screen.getByText('正在收集')).toBeTruthy()
  fireEvent.change(screen.getByLabelText('自动收集目录'), { target: { value: 'b' } })
  fireEvent.click(button('授权自动收集'))
  act(() => authorityChange('rules'))
  expect(screen.queryByText('正在收集')).toBeNull()
  await act(async () => toggled.resolve({ ...watching, watching: ['a', 'b'] }))
  expect(screen.queryByText('正在收集')).toBeNull()
  await act(async () => verified.resolve({ ...watching, watching: [] }))
  await screen.findByText('自动收集已关闭')
  expect(request.mock.calls.map(([name]) => name)).toEqual(['inbox_current', 'inbox_apply', 'inbox_current'])
})

it('accepts a successful local reference once when its own project notification arrives during the write', async () => {
  const pending = { ...empty, items: [{ id: '1', format: 'file', label: '合同.pdf', state: 'pending' }] }
  const released = deferred<typeof pending>()
  const verified = deferred<typeof pending>()
  let reads = 0
  request.mockImplementation(async name => {
    if (name === 'inbox_current') return ++reads === 1 ? pending : verified.promise
    if (name === 'overview_current') return { version: 1, canvases: [{ id: 'canvas-b', name: '交付' }] }
    if (name === 'graph_current') return { version: 1, revision: 'g1', canSave: true, edges: [], nodes: [] }
    if (name === 'sharing_status') return { state: 'local', editor: null, generation: null }
    return released.promise
  })
  render(<InboxPage {...props}/>)
  fireEvent.click(await screen.findByRole('checkbox', { name: '合同.pdf' }))
  fireEvent.click(button('引用到画布'))
  fireEvent.change(screen.getByLabelText('目标项目'), { target: { value: 'b' } })
  fireEvent.change(await screen.findByLabelText('目标画布'), { target: { value: 'canvas-b' } })
  fireEvent.click(await screen.findByRole('button', { name: '确认引用' }))
  act(() => window.dispatchEvent(new CustomEvent('folderweave-change', { detail: { kind: 'project', tabId: 'b' } })))
  await act(async () => released.resolve({ ...pending, revision: '1', items: [{ ...pending.items[0]!, state: 'classified' }] }))
  expect(screen.queryByRole('heading', { name: /引用到画布/ })).toBeNull()
  expect(screen.queryByTitle('合同.pdf')).toBeNull()
  await act(async () => verified.resolve({ ...pending, revision: '1', items: [{ ...pending.items[0]!, label: '', state: 'classified' }] }))
  await screen.findByText('暂无待整理资料')
  expect(request.mock.calls.filter(([name]) => name === 'inbox_apply')).toHaveLength(1)
})

it('从画布打开时按标识预选当前主题，主题失效须明确改选后才能提交',async()=>{
  request.mockImplementation(async name=>{
    if(name==='inbox_current')return {...empty,items:[{id:'1',format:'file',label:'合同.pdf',state:'pending'}]}
    if(name==='overview_current')return {version:1,canvases:[{id:'canvas-b',name:'交付图'}]}
    if(name==='graph_current')return {version:1,revision:'g2',canSave:true,nodes:[],edges:[]}
    if(name==='sharing_status')return {state:'local',editor:null,generation:null}
  })
  render(<InboxPage {...props} destination={{tabId:'b',canvasId:'canvas-b',parent:'removed'}}/>)
  fireEvent.click(await screen.findByRole('checkbox',{name:'合同.pdf'}))
  fireEvent.click(button('引用到画布'))
  expect((screen.getByLabelText('目标项目') as HTMLSelectElement).value).toBe('b')
  expect((await screen.findByLabelText('目标画布') as HTMLSelectElement).value).toBe('canvas-b')
  await screen.findByLabelText('目标主题')
  expect((button('确认引用') as HTMLButtonElement).disabled).toBe(true)
  expect(request.mock.calls.some(([name])=>name==='inbox_apply')).toBe(false)
  fireEvent.click(button('画布根层'))
  expect((button('确认引用') as HTMLButtonElement).disabled).toBe(false)
})
