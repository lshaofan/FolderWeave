// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send } from './canvasFixture'
import type { FolderQuery } from '../bridge/hubFolderPage'
import type { CanvasEndpoint } from '../bridge/hub'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })

const scope = { spaceId: 's', projectId: 'p', folderId: 'f1' }
const endpoint = (stableId: string, kind: 'file' | 'folder' = 'file'): CanvasEndpoint => ({
  ...scope, stableId, kind, catalogRevision: 'catalog',
})
function setup(n = 3) {
  const app = fixture()
  const fallback = send.getMockImplementation()!
  const reads: FolderQuery[] = []
  const options = { fail: '', tamper: false }
  send.mockImplementation(async (cmd, args) => {
    const { query: q } = args as { query: FolderQuery }
    if (cmd !== 'hub_folder_page' || q.folderId !== 'f1') return fallback(cmd, args)
    reads.push(q)
    if (q.includeOrder && options.fail) throw { code: options.fail }
    const saved = app.meta().orders?.[0]
    const ids = Array.from({ length: n }, (_, i) => String(i + 1))
    const sequence = saved?.mode === 'manual' ? saved.members.map(m => m.stableId) : saved?.mode === 'timeline' ? ids.reverse() : ids
    const members = sequence.map(id => endpoint(id))
    const ordered = !!(saved || q.includeOrder || q.snapshotId)
    const offset = q.offset ?? 0
    return { folderId: 'f1', relPath: [], scope: 'direct', snapshotId: 'snapshot', offset,
      complete: true, totalCount: n, fileCount: n, folderCount: 0, matchedCount: n, groupBy: 'none', groupKey: null,
      types: [{ key: 'document', label: '文档', count: n }], groups: [], truncated: offset + 200 < n,
      orderRootId: ordered ? 'root' : undefined, orderProof: q.includeOrder ? { root: endpoint('root', 'folder'), members } : undefined,
      entries: sequence.slice(offset, offset + 200).map((id, i) => {
        const name = '文档' + id + '.txt'
        return { name, relPath: [name], ext: 'txt', kind: 'file', sizeBytes: 10, childCount: null, modifiedAt: Number(id),
          ...ordered && { stableId: options.tamper && offset ? 'replacement' : id, rank: offset + i + 1,
            reasonBefore: saved?.reasons.find(r => r.to === id && r.from === sequence[offset + i - 1])?.reason } }
      }) }
  })
  return { ...app, reads, options }
}

function open() {
  fireEvent.contextMenu(document.querySelector('.hub-pcanvas-folder-toggle')!)
  fireEvent.click(screen.getByRole('menuitem', { name: /顺序与编号/ }))
}
const page = () => within(screen.getByRole('region', { name: '顺序与编号' }))
const save = () => fireEvent.click(page().getByText('保存顺序'))

it('手排拖柄支持键盘，方向说明及连续编号一次写入画布，撤销回到原布局', async () => {
  const { mount, reads, writes } = setup()
  await mount()
  open()
  await page().findByText('文档3.txt')
  fireEvent.click(page().getByText('手动排序'))
  fireEvent.keyDown(page().getByLabelText('调整文档3.txt的位置'), { key: 'ArrowUp' })
  fireEvent.click(page().getByLabelText('连续编号'))
  fireEvent.change(page().getByLabelText('文档1.txt → 文档3.txt 的变更原因'), { target: { value: '核对反馈' } })
  expect(writes).toHaveLength(0)
  save()
  await waitFor(() => expect(writes).toHaveLength(1))
  expect(reads.find(q => q.includeOrder)).toMatchObject({ ...scope, groupBy: 'none', offset: 0, showHidden: false, expectedRevision: 1 })
  expect(writes[0]!.orders).toEqual([{ root: endpoint('root', 'folder'), mode: 'manual', numbered: true,
    members: ['1','3','2'].map(id => endpoint(id)), reasons: [{ from: '1', to: '3', reason: '核对反馈' }] }])
  expect(await screen.findByTitle('核对反馈')).toBeTruthy()
  expect(document.querySelectorAll('.hub-pcanvas-seq-num')[1]?.textContent).toBe('02')
  fireEvent.keyDown(window, { ctrlKey: true, key: 'z' })
  await waitFor(() => expect(writes).toHaveLength(2))
  expect(writes[1]?.orders).toBeUndefined()
  expect(send.mock.calls.some(([cmd]) => /transfer|rename/.test(cmd))).toBe(false)
})

it('跨页仅首页主动取证，同快照后续页核实第 201 件，Home/End 可跨页', async () => {
  const { mount, reads, writes } = setup(201)
  await mount()
  open()
  await page().findByText('文档1.txt')
  const queries = reads.slice(reads.findIndex(q => q.includeOrder))
  expect(queries).toHaveLength(2)
  expect(queries[1]).toMatchObject({ offset: 200, snapshotId: 'snapshot', showHidden: false })
  expect(queries[1]).not.toHaveProperty('includeOrder')
  fireEvent.click(page().getByText('手动排序'))
  fireEvent.keyDown(page().getByLabelText('调整文档1.txt的位置'), { key: 'End' })
  expect(page().getByText('201–201 / 201')).toBeTruthy()
  expect(page().getByText(/上一项.*文档201.txt/)).toBeTruthy()
  fireEvent.change(page().getByLabelText('文档201.txt → 文档1.txt 的变更原因'), { target: { value: '重排' } })
  save()
  await waitFor(() => expect(writes[0]?.orders?.[0]?.members.at(-1)?.stableId).toBe('1'))
  expect(writes[0]?.orders?.[0]?.members).toHaveLength(201)
})

it('后页同名替换不接受旧证明，不可写', async () => {
  const { mount, options, writes } = setup(201)
  options.tamper = true
  await mount()
  open()
  await waitFor(() => expect(screen.queryByRole('region', { name: '顺序与编号' })).toBeNull())
  expect(screen.queryByTitle('文档1.txt')).toBeNull()
  expect(writes).toHaveLength(0)
})

it('切换时间线再返回手排，恢复上次手序并追加新成员，原有不相邻原因不移交', async () => {
  const { mount, meta, writes } = setup()
  meta().orders = [{ root: endpoint('root', 'folder'), mode: 'timeline', numbered: true,
    members: ['2','1'].map(id => endpoint(id)), reasons: [{ from: '2', to: '1', reason: '复审' }] }]
  meta().omittedOrderFolders = ['f2']
  await mount()
  open()
  await page().findByText('文档3.txt')
  const names = () => page().getAllByRole('listitem').map(item => item.querySelector('bdi')?.textContent)
  expect(names()).toEqual(['文档3.txt', '文档2.txt', '文档1.txt'])
  fireEvent.click(page().getByText('按名称'))
  expect(page().queryByDisplayValue('复审')).toBeNull()
  fireEvent.click(page().getByText('手动排序'))
  expect(names()).toEqual(['文档2.txt', '文档1.txt', '文档3.txt'])
  expect(page().getByDisplayValue('复审')).toBeTruthy()
  save()
  await waitFor(() => expect(writes[0]?.orders?.[0]?.members.map(m => m.stableId)).toEqual(['2', '1', '3']))
  expect(writes[0]?.omittedOrderFolders).toEqual(['f2'])
})

it('过期拒写撤下关联路径及原有说明，仅保留新增的纯手写原因供复制', async () => {
  const { mount, meta, controls } = setup()
  meta().orders = [{ root: endpoint('root', 'folder'), mode: 'name', numbered: true,
    members: ['1','2','3'].map(id => endpoint(id)), reasons: [{ from: '1', to: '2', reason: '原有私密说明' }] }]
  await mount()
  open()
  await page().findByText('文档3.txt')
  fireEvent.change(page().getByLabelText('文档2.txt → 文档3.txt 的变更原因'), { target: { value: '待复核' } })
  controls.fail = 'STALE_REVISION'
  save()
  await waitFor(() => expect(screen.queryByDisplayValue('原有私密说明')).toBeNull())
  expect(screen.queryByTitle('原有私密说明')).toBeNull()
  expect(screen.queryByTitle('文档1.txt')).toBeNull()
  expect(screen.getByDisplayValue('待复核')).toBeTruthy()
  expect(screen.queryByText('保存顺序')).toBeNull()
  fireEvent.click(page().getByText('取消'))
  expect(screen.queryByDisplayValue('待复核')).toBeNull()
})

it('向上跨页后手柄仍滚入视口，普通翻页回顶', async () => {
  const { mount } = setup(101)
  await mount()
  open()
  await page().findByText('文档1.txt')
  fireEvent.click(page().getByText('手动排序'))
  const list = page().getByRole('list')
  const saved = HTMLElement.prototype.scrollIntoView
  HTMLElement.prototype.scrollIntoView = function() { if (this.dataset.grip === '99') list.scrollTop = 7800 }
  try {
    const grip = () => page().getByLabelText('调整文档100.txt的位置')
    fireEvent.keyDown(grip(), { key: 'ArrowDown' })
    fireEvent.keyDown(grip(), { key: 'ArrowUp' })
    expect(document.activeElement).toBe(grip())
    expect(list.scrollTop).toBe(7800)
    fireEvent.click(page().getByText('下一页'))
    expect(list.scrollTop).toBe(0)
  } finally { HTMLElement.prototype.scrollIntoView = saved }
})

it('子目录保存和撤销仅重读受影响分支，保留父级展开和相邻目录', async () => {
  const { mount, writes } = setup()
  const next = send.getMockImplementation()!
  let roots = 0
  send.mockImplementation(async (cmd, args) => {
    const { query: q } = args as { query: FolderQuery }
    if (cmd !== 'hub_folder_page' || q.folderId !== 'f1') return next(cmd, args)
    if (!q.relPath.length) {
      ++roots
      return { folderId: 'f1', relPath: [], scope: 'direct', snapshotId: 'parent', offset: 0,
        complete: true, totalCount: 1, fileCount: 0, folderCount: 1, matchedCount: 1, groupBy: 'none', groupKey: null,
        types: [], groups: [], truncated: false,
        entries: [{ name: '子目录', relPath: ['子目录'], kind: 'folder', ext: '', childCount: null, modifiedAt: 1, sizeBytes: null }] }
    }
    const sub = await next(cmd, args) as { entries: {name:string}[] }
    return { ...sub, relPath: q.relPath, entries: sub.entries.map(e => ({ ...e, relPath: [...q.relPath, e.name] })) }
  })
  await mount()
  const child = await screen.findByText('子目录', { selector: '.hub-pcanvas-node-name' })
  fireEvent.click(child)
  await screen.findByTitle('文档1.txt')
  fireEvent.contextMenu(child)
  fireEvent.click(screen.getByRole('menuitem', { name: /顺序与编号/ }))
  await page().findByText('文档1.txt')
  fireEvent.click(page().getByLabelText('连续编号'))
  save()
  await waitFor(() => expect(writes).toHaveLength(1))
  expect(roots).toBe(1)
  await waitFor(() => expect(document.querySelectorAll('.hub-pcanvas-seq-num')).toHaveLength(3))
  fireEvent.keyDown(window, { ctrlKey: true, key: 'z' })
  await waitFor(() => expect(writes).toHaveLength(2))
  await waitFor(() => expect(document.querySelectorAll('.hub-pcanvas-seq-num')).toHaveLength(0))
  expect(await screen.findByTitle('文档1.txt')).toBeTruthy()
  expect(roots).toBe(1)
})

it('拖柄仅手排，撤权后不展示旧原因，不让迟到读取重新打开顺序页', async () => {
  const { mount, writes } = setup()
  await mount()
  open()
  await page().findByText('文档3.txt')
  fireEvent.click(page().getByText('手动排序'))
  const grip = page().getByLabelText('调整文档3.txt的位置')
  const dataTransfer = { setData: vi.fn() }
  fireEvent.dragStart(grip, { dataTransfer })
  fireEvent.dragOver(page().getAllByRole('listitem')[0]!, { dataTransfer })
  fireEvent.drop(page().getAllByRole('listitem')[0]!, { dataTransfer })
  expect(page().getAllByRole('listitem')[0]?.textContent).toContain('文档3.txt')
  expect(dataTransfer.setData).toHaveBeenCalledWith('application/x-folderweave-order', '3')
  fireEvent.click(page().getByText('取消'))
  const base = send.getMockImplementation()!
  let resolve!: () => void
  send.mockImplementation(async (cmd, args) => {
    const { query } = args as { query?: FolderQuery }
    if (cmd === 'hub_folder_page' && query?.includeOrder) await new Promise<void>(next => { resolve = next })
    return base(cmd, args)
  })
  open()
  await act(async () => window.dispatchEvent(new Event('folderweave-hub-roots-changed')))
  await act(async () => resolve())
  expect(screen.queryByRole('region', { name: '顺序与编号' })).toBeNull()
  expect(writes).toHaveLength(0)
})

it('超限和歧义不能降级写，重试后禁止纯空格、控制字符、超长或非相邻的新说明', async () => {
  const { options, mount, writes } = setup()
  await mount()
  options.fail = 'ORDER_LIMIT'
  open()
  expect((await page().findByRole('alert')).textContent).toContain('2000')
  options.fail = 'AMBIGUOUS'
  fireEvent.click(page().getByText('重试'))
  expect((await page().findByRole('alert')).textContent).toContain('身份不明确')
  options.fail = ''
  fireEvent.click(page().getByText('重试'))
  const field = await page().findByLabelText('文档1.txt → 文档2.txt 的变更原因')
  for (const value of [' ', '甲\t乙', '道'.repeat(513)]) {
    fireEvent.change(field, { target: { value } })
    expect(page().getByText('保存顺序').hasAttribute('disabled')).toBe(true)
  }
  fireEvent.change(field, { target: { value: '变更' } })
  fireEvent.click(page().getByText('按时间线排'))
  expect(page().getByText('保存顺序').hasAttribute('disabled')).toBe(true)
  expect(page().queryByDisplayValue('变更')).toBeNull()
  fireEvent.click(page().getByText('按名称'))
  expect(page().getByDisplayValue('变更')).toBeTruthy()
  fireEvent.keyDown(window, { key: 'Escape' })
  expect(writes).toHaveLength(0)
})

it.each(['文件','目录'])('预览后保存手排，工作台修订推进但同件同目录的%s入口仍能批量改名', async entry => {
  const { mount, writes, reads } = setup()
  const base = send.getMockImplementation()!
  const name = '文档1.txt'
  const relPath = [name]
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_target_resolve') return {...endpoint('1'), relPath, revision:1}
    if (cmd === 'hub_project_file_preview') return {folderId:'f1', relPath, kind:'text', name, text:'原件内容',
      warnings:[],pages:[],rows:[],archiveEntries:[],sizeBytes:10,ext:'txt'}
    return base(cmd,args)
  })
  await mount('manage')
  fireEvent.click(screen.getByTitle(name))
  await screen.findByText('原件内容')
  open()
  fireEvent.click(await page().findByText('手动排序'))
  fireEvent.keyDown(page().getByLabelText('调整文档3.txt的位置'), { key: 'ArrowUp' })
  save()
  await waitFor(() => expect(writes).toHaveLength(1))
  await waitFor(() => expect(screen.queryByRole('region',{name:'顺序与编号'})).toBeNull())
  const item = entry === '文件' ? document.querySelector('[data-nav-path][title="文档1.txt"]') ?? screen.getAllByTitle(name)[0]! :
    document.querySelector('.hub-pcanvas-folder-toggle')!
  fireEvent.contextMenu(item)
  fireEvent.click(screen.getByRole('menuitem',{name:/批量编号与改名/}))
  const editor = within(screen.getByRole('region',{name:'批量编号与改名'}))
  const box = await editor.findByLabelText(name) as HTMLInputElement
  expect(reads.filter(q=>q.includeOrder).at(-1)?.expectedRevision).toBe(2)
  expect(box.disabled).toBe(false)
  if (entry === '目录') fireEvent.click(box)
  expect(editor.getByLabelText('新名称 · '+name)).toBeTruthy()
})
