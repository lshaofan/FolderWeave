// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { Overview } from './Overview'
import type { FolderPage } from './bridge/folder'
import type { OverviewAction, OverviewState } from './bridge/overview'
import { controlTask, startScan, type ScanTask } from './bridge/tasks'

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn()}))
const request = vi.mocked(invoke)
afterEach(() => { cleanup(); request.mockReset(); vi.unstubAllGlobals() })
const page: FolderPage = {
  cursor:'root', tabId:'tab', layoutKey:'layout', storageHint:'project', git:null,
  page:0, hasNext:false, breadcrumbs:['合成目录'], entries:[],
}
const props = {
  page, session:'session', language:'zh' as const,
  onDirty:vi.fn(), onBusy:vi.fn(), onExpired:vi.fn(), onBrowse:vi.fn(),
}
const empty: OverviewState = {
  version:1, revision:'1', projectId:null, canCreate:false, defaultView:'mindMap', remembered:null, canvasId:null, canvases:[],
}
const records = [
  {id:'folder',path:['方案'],kind:'folder',state:'present',size:null},
  {id:'file',path:['方案','报价清单.pdf'],kind:'file',state:'present',size:192},
]

it('opens a connected diagram, keeps the selected identity across views and follows a rename',async()=>{
  let next = {revision:'1',records}
  request.mockImplementation(async (command,args) => {
    if(command==='catalog_read') return next
    if(command==='overview_current') return empty
    if(command==='overview_update') {
      const { edit } = args as { edit: OverviewAction }
      if (edit.kind === 'select') return { ...empty, remembered: edit.view }
    }
    return null
  })
  const view = render(<Overview {...props}/>)
  const map = await screen.findByRole('region',{name:'目录导图'})
  expect(map.querySelector('svg path[data-edge]')).not.toBeNull()
  const folder = screen.getByRole('button',{name:'方案'})
  fireEvent.click(folder)
  fireEvent.click(screen.getByRole('button',{name:'文件树'}))
  expect((await screen.findByRole('button',{name:'方案'})).getAttribute('aria-pressed')).toBe('true')
  fireEvent.click(screen.getByRole('button',{name:'详细列表'}))
  const listRegion = await screen.findByRole('region', { name:'详细列表' })
  const listFolder = await within(listRegion).findByRole('button', { name:'方案' })
  expect(listFolder.getAttribute('aria-pressed')).toBe('true')
  fireEvent.doubleClick(listFolder)
  await within(listRegion).findByRole('button', { name:'报价清单.pdf' })
  fireEvent.click(within(listRegion).getByRole('button', { name:'返回上层' }))
  next = {revision:'2',records:[{...records[0]!,path:['归档']},{...records[1]!,path:['归档','报价清单.pdf']}]}
  act(()=>{window.dispatchEvent(new Event('folderweave-catalog'))})
  await within(listRegion).findByRole('button',{name:'归档'})
  expect(within(listRegion).getByRole('button',{name:'归档'}).getAttribute('aria-pressed')).toBe('true')
  view.unmount()
  await waitFor(()=>expect(request).toHaveBeenCalledWith('catalog_cancel',{session:'session',cursor:'root'}))
})

it('cancels a draft, keeps it on failure and remembers the created canvas after reopening', async () => {
  let current: OverviewState = { ...empty, projectId:'project', canCreate:true, defaultView:'tree', remembered:'list' }
  let reject = true
  request.mockImplementation(async (command, args) => {
    if (command === 'catalog_read') return { revision:'1', records:[] }
    if (command === 'overview_current') return current
    if (command === 'sharing_status') return { state:'local', editor:null, generation:null }
    if (command === 'overview_create') {
      if (reject) throw { code:'READ_ONLY' }
      current = { ...current, revision:'2', canvases:[{ id:'separate', name:(args as {name:string}).name }] }
      return current
    }
    if (command === 'overview_update') {
      const { edit } = args as { edit: OverviewAction }
      if (edit.kind === 'canvas') current = { ...current, canvasId:edit.id }
      if (edit.kind === 'reset') current = { ...current, canvasId:null, remembered:null }
      return current
    }
    return null
  })
  const params = { ...props, language:'en' as const, onDirty:vi.fn(), onBusy:vi.fn() }
  const first = render(<Overview {...params}/>)
  const newCanvas = await screen.findByRole('button', { name:'New canvas' })
  await waitFor(() => expect(newCanvas.matches(':disabled')).toBe(false))
  fireEvent.click(newCanvas)
  fireEvent.change(screen.getByRole('textbox', { name:'Canvas name' }), { target:{ value:'Discarded' } })
  fireEvent.click(screen.getByRole('button', { name:'Cancel' }))
  expect(params.onDirty.mock.calls).toEqual([[true],[false]])
  expect(request.mock.calls.some(([command]) => command === 'overview_create')).toBe(false)
  fireEvent.click(newCanvas)
  fireEvent.change(screen.getByRole('textbox', { name:'Canvas name' }), { target:{ value:'Separate' } })
  fireEvent.click(screen.getByRole('button', { name:'Create' }))
  await screen.findByRole('alert')
  expect((screen.getByRole('textbox', { name:'Canvas name' }) as HTMLInputElement).value).toBe('Separate')
  reject = false
  fireEvent.click(screen.getByRole('button', { name:'Create' }))
  await screen.findByRole('region', { name:'Separate' })
  expect(request).toHaveBeenCalledWith('overview_create', { version:1, session:'session', cursor:'root', name:'Separate', revision:'1', generation:null })
  expect(request).toHaveBeenCalledWith('overview_update', { session:'session', cursor:'root', edit:{ version:1, revision:'2', kind:'canvas', id:'separate' } })
  first.unmount()
  render(<Overview {...params}/>)
  await screen.findByRole('region', { name:'Separate' })
  fireEvent.click(screen.getByRole('button', { name:'View preferences' }))
  expect((screen.getByLabelText('Default view on startup') as HTMLSelectElement).value).toBe('tree')
  expect(screen.getByText('Detailed list', { selector:'strong' })).toBeDefined()
  fireEvent.click(screen.getByRole('button', { name:'Reset project view' }))
  await waitFor(() => expect(screen.getByRole('button', { name:'File tree' }).getAttribute('aria-pressed')).toBe('true'))
  expect(screen.queryByRole('region', { name:'Separate' })).toBeNull()
})

it('drops stale catalog results when another page changes the ignore rules', async () => {
  let finish: ((data: unknown) => void) | undefined
  let run = 0
  request.mockImplementation(async command => {
    if (command === 'overview_current') return empty
    if (command !== 'catalog_read') return null
    run++
    if (run === 1) return { revision:'1', records }
    if (run === 2) return new Promise(resolve => { finish = resolve })
    return { revision:'3', records:[] }
  })
  render(<Overview {...props}/>)
  await screen.findByRole('button', { name:'方案' })
  act(() => { window.dispatchEvent(new Event('folderweave-catalog')) })
  act(() => { window.dispatchEvent(new CustomEvent('folderweave-change', { detail:{ kind:'rules', layoutKey:'' } })) })
  expect(screen.queryByRole('button', { name:'方案' })).toBeNull()
  await act(async () => finish?.({ revision:'2', records }))
  await screen.findByText('目录为空')
  expect(screen.queryByRole('button', { name:'方案' })).toBeNull()
})

it('keeps the previous directory when a scan is canceled and waits for an explicit restart', async () => {
  let reads = 0
  request.mockImplementation(async command => {
    if (command === 'overview_current') return empty
    if (command !== 'catalog_read') return null
    if (++reads === 2) throw { code: 'TASK_CANCELLED' }
    return { revision: String(reads), records }
  })
  render(<Overview {...props}/>)
  await screen.findByRole('button', { name: '方案' })
  act(() => window.dispatchEvent(new Event('folderweave-catalog')))
  await screen.findByText('扫描已取消')
  expect(screen.getByRole('button', { name: '方案' })).toBeTruthy()
  act(() => {
    window.dispatchEvent(new Event('folderweave-catalog'))
    window.dispatchEvent(new Event('focus'))
  })
  expect(reads).toBe(2)
  fireEvent.click(screen.getByRole('button', { name: '重新扫描' }))
  await waitFor(() => expect(screen.queryByText('扫描已取消')).toBeNull())
  expect(await screen.findByRole('button', { name: '方案' })).toBeTruthy()
  expect(reads).toBe(3)
})

it('keeps a settled overview from starting a new scan after cancel in the task center', async () => {
  const active: ScanTask = { version: 1, id: 'scan', revision: '1', status: 'running', priority: 'normal',
    scanned: 1, remaining: 2, filesPerSecond: 10, error: null }
  let reads = 0
  request.mockImplementation(async command => {
    if (command === 'overview_current') return empty
    if (command === 'tasks_control') return { ...active, status: 'cancelled', revision: '2' }
    if (command === 'tasks_start') return { ...active, id: 'new-scan', revision: '3' }
    if (command === 'catalog_read') return { revision: String(++reads), records }
    return null
  })
  render(<Overview {...props}/>)
  await screen.findByRole('button', { name: '方案' })
  await act(async () => { await controlTask('session', 'root', active, 'cancel') })
  expect(await screen.findByText('扫描已取消')).toBeTruthy()
  act(() => window.dispatchEvent(new Event('focus')))
  expect(reads).toBe(1)
  await act(async () => { await startScan('session', 'root') })
  expect(screen.queryByText('扫描已取消')).toBeNull()
  expect(reads).toBe(2)
})

it('ignores an older cancellation receipt arriving after the new scan starts', async () => {
  const active: ScanTask = { version: 1, id: 'scan-a', revision: '8', status: 'running', priority: 'normal',
    scanned: 1, remaining: 2, filesPerSecond: 10, error: null }
  let resolveCancel!: (task: ScanTask) => void
  const cancelReply = new Promise(resolve => { resolveCancel = resolve })
  let latest = { revision: '1', records }
  request.mockImplementation(async command => {
    if (command === 'overview_current') return empty
    if (command === 'tasks_control') return cancelReply
    if (command === 'tasks_start') return { ...active, id: 'scan-b', revision: '10' }
    if (command === 'catalog_read') return latest
    return null
  })
  render(<Overview {...props}/>)
  await screen.findByRole('button', { name: '方案' })
  const cancellation = controlTask('session', 'root', active, 'cancel')
  await act(async () => { await startScan('session', 'root') })
  await act(async () => {
    resolveCancel({ ...active, status: 'cancelled', revision: '9' })
    await cancellation
  })
  expect(screen.queryByText('扫描已取消')).toBeNull()
  latest = { revision: '2', records: [{ ...records[0]!, path: ['新扫描结果'] }] }
  act(() => window.dispatchEvent(new Event('folderweave-catalog')))
  expect(await screen.findByRole('button', { name: '新扫描结果' })).toBeTruthy()
})

it('ignores a canceled catalog read from before the new scan receipt', async () => {
  let rejectOldRead!: (reason: unknown) => void
  const oldRead = new Promise((_, reject) => { rejectOldRead = reject })
  let reads = 0
  request.mockImplementation(async command => {
    if (command === 'overview_current') return empty
    if (command === 'tasks_start') return { version: 1, id: 'scan-b', revision: '10', status: 'running' }
    if (command !== 'catalog_read') return null
    if (++reads === 1) return { revision: '1', records }
    if (reads === 2) return oldRead
    return { revision: '2', records: [{ ...records[0]!, path: ['新扫描结果'] }] }
  })
  render(<Overview {...props}/>)
  await screen.findByRole('button', { name: '方案' })
  act(() => window.dispatchEvent(new Event('folderweave-catalog')))
  expect(reads).toBe(2)
  await act(async () => { await startScan('session', 'root') })
  await act(async () => { rejectOldRead({ code: 'TASK_CANCELLED' }) })
  expect(screen.queryByText('扫描已取消')).toBeNull()
  expect(await screen.findByRole('button', { name: '新扫描结果' })).toBeTruthy()
})

it('groups actual modification dates and locates the selected source folder', async () => {
  request.mockImplementation(async command => {
    if (command === 'overview_current') return { ...empty, remembered:'timeline' }
    if (command === 'catalog_read') return {
      revision:'1', records:[
        { ...records[0] },
        { ...records[1], modifiedMs:Date.UTC(2026, 0, 10, 12) },
      ],
    }
    return null
  })
  const onBrowse = vi.fn()
  render(<Overview {...props} onBrowse={onBrowse}/>)
  const file = await screen.findByRole('button', { name:'报价清单.pdf' })
  expect(file.closest('li')?.querySelector('time')?.getAttribute('datetime')).toBe('2026-01-10T12:00:00.000Z')
  fireEvent.click(file)
  fireEvent.click(screen.getByRole('button', { name:'在文件浏览器中定位' }))
  expect(onBrowse).toHaveBeenCalledWith(['方案'])
})

it('requests only intersecting images, caps concurrent previews and drops superseded replies', async () => {
  const callbacks: (() => void)[] = []
  class Observer {
    readonly callback: IntersectionObserverCallback
    constructor(callback: IntersectionObserverCallback) { this.callback = callback }
    observe(target: Element) {
      callbacks.push(() => this.callback([{ isIntersecting:true, target } as IntersectionObserverEntry], this as unknown as IntersectionObserver))
    }
    disconnect() {}
  }
  vi.stubGlobal('IntersectionObserver', Observer)
  const finish: ((url: string | null) => void)[] = []
  let next = {
    revision:'1',
    records:Array.from({ length:5 }, (_, i) => ({
      id:String(i), path:[`图纸 ${i}.png`], kind:'file', state:'present', size:16,
    })),
  }
  request.mockImplementation(async command => {
    if (command === 'overview_current') return { ...empty, remembered:'thumbnails' }
    if (command === 'catalog_read') return next
    if (command === 'overview_thumbnail') return new Promise(resolve => finish.push(resolve))
    return null
  })
  const { container } = render(<Overview {...props}/>)
  await screen.findByRole('region', { name:'缩略图' })
  expect(finish).toHaveLength(0)
  act(() => { callbacks.slice(0, 4).forEach(visible => visible()) })
  expect(finish).toHaveLength(3)
  expect(request.mock.calls.filter(([command]) => command === 'overview_thumbnail').map(([, args]) => args))
    .toEqual(['0','1','2'].map(recordId => ({ version:1, session:'session', cursor:'root', recordId, revision:'1' })))
  next = { revision:'2', records:[] }
  act(() => { window.dispatchEvent(new Event('folderweave-catalog')) })
  await screen.findByText('目录为空')
  await act(async () => { finish.forEach(resolve => resolve('data:image/png;base64,AAAA')) })
  expect(finish).toHaveLength(3)
  expect(container.querySelector('.ov-thumbnail img')).toBeNull()
})

it('expands and traverses a branch by keyboard and keeps the child selected when switching to the tree', async () => {
  request.mockImplementation(async (command, args) => {
    if (command === 'overview_current') return empty
    if (command === 'catalog_read') return { revision:'1', records }
    if (command === 'overview_update') {
      const { edit } = args as { edit:OverviewAction }
      if (edit.kind === 'select') return { ...empty, remembered:edit.view }
    }
    return null
  })
  render(<Overview {...props}/>)
  const folder = await screen.findByRole('button', { name:'方案' })
  fireEvent.keyDown(folder, { key:'ArrowRight' })
  const file = await screen.findByRole('button', { name:'报价清单.pdf' })
  fireEvent.keyDown(folder, { key:'ArrowRight' })
  expect(document.activeElement).toBe(file)
  expect(file.getAttribute('aria-pressed')).toBe('true')
  fireEvent.click(screen.getByRole('button', { name:'文件树' }))
  const tree = await screen.findByRole('region', { name:'文件树' })
  expect(tree.querySelector('button[aria-pressed=true]')?.getAttribute('aria-label')).toBe('报价清单.pdf')
})

it('refreshes the host cursor before retrying an invalidated project overview',async()=>{
  const onRefresh=vi.fn()
  request.mockImplementation(async name=>{
    if(name==='overview_current'||name==='catalog_read')throw {code:'STALE_REVISION'}
    return null
  })
  render(<Overview {...props} onRefresh={onRefresh}/>)
  fireEvent.click(await screen.findByText('重新读取视图偏好'))
  fireEvent.click(await screen.findByText('重试'))
  expect(onRefresh).toHaveBeenCalledTimes(2)
})

it('uses current project and workspace assignments for the tag grouping',async()=>{
  request.mockImplementation(async(command,args)=>{
    if(command==='catalog_read')return {revision:'1',records}
    if(command==='overview_current')return empty
    if(command==='metadata_current'){
      const scope=(args as {scope:string}).scope
      return {data:{version:1,scope,tags:[{id:'tag',name:scope==='project'?'评审':'报销'}],
        assignments:[{recordId:scope==='project'?'folder':'file',tagIds:['tag']}]}}
    }
    return null
  })
  render(<Overview {...props} metadata/>)
  await waitFor(()=>expect(request).toHaveBeenCalledWith('metadata_current',{session:'session',cursor:'root',scope:'project'}))
  expect(request).toHaveBeenCalledWith('metadata_current',{session:'session',cursor:'root',scope:'space'})
})

it('shows only direct folder children without duplicating nested same-name folders and drills into subfolders in thumbnails and list', async () => {
  const nestedRecords = [
    { id: 'c1', path: ['客户A'], kind: 'folder', state: 'present', size: null },
    { id: 'c1-doc', path: ['客户A', '01-交付文档'], kind: 'folder', state: 'present', size: null },
    { id: 'c1-pdf', path: ['客户A', '01-交付文档', '方案A.pdf'], kind: 'file', state: 'present', size: 120 },
    { id: 'c2', path: ['客户B'], kind: 'folder', state: 'present', size: null },
    { id: 'c2-doc', path: ['客户B', '01-交付文档'], kind: 'folder', state: 'present', size: null },
    { id: 'dot', path: ['.claude'], kind: 'folder', state: 'present', size: null },
  ]
  request.mockImplementation(async (command, args) => {
    if (command === 'overview_current') return { ...empty, remembered: 'thumbnails' }
    if (command === 'catalog_read') return { revision: '1', records: nestedRecords }
    if (command === 'overview_update') {
      const { edit } = args as { edit: OverviewAction }
      if (edit.kind === 'select') return { ...empty, remembered: edit.view }
    }
    return null
  })
  render(<Overview {...props} />)
  await screen.findByRole('region', { name: '缩略图' })
  // Root shows only 客户A & 客户B — nested 01-交付文档 must NOT repeat at root, and .claude is hidden by default
  expect(screen.getByRole('button', { name: '客户A' })).toBeTruthy()
  expect(screen.getByRole('button', { name: '客户B' })).toBeTruthy()
  expect(screen.queryByRole('button', { name: '01-交付文档' })).toBeNull()
  expect(screen.queryByRole('button', { name: '.claude' })).toBeNull()
  // Double-click 客户A enters it and shows exactly ONE 01-交付文档
  fireEvent.doubleClick(screen.getByRole('button', { name: '客户A' }))
  expect(await screen.findAllByRole('button', { name: '01-交付文档' })).toHaveLength(1)
  // Switch to 详细列表 keeps current folder and allows entering 01-交付文档 to see 方案A.pdf
  fireEvent.click(screen.getByRole('button', { name: '详细列表' }))
  const listRegion = await screen.findByRole('region', { name: '详细列表' })
  const subBtn = await within(listRegion).findByRole('button', { name: '01-交付文档' })
  fireEvent.doubleClick(subBtn)
  expect(await within(listRegion).findByRole('button', { name: '方案A.pdf' })).toBeTruthy()
  // Clicking 返回上层 climbs back to 客户A
  fireEvent.click(within(listRegion).getByRole('button', { name: '返回上层' }))
  expect(await within(listRegion).findByRole('button', { name: '01-交付文档' })).toBeTruthy()
})
