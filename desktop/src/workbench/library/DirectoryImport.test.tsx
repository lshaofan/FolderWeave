// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { change, click, fixture, send } from '../canvasFixture'
import type { HubLibraryItem, HubState } from '../../bridge/hub'
import type { LibraryPreview } from '../../bridge/libraryImport'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset(); vi.restoreAllMocks() })
const calls = (name = 'hub_library_import_apply') => send.mock.calls.filter(([cmd]) => cmd === name).map(([, args]) => args)
const types = ['规范', '技术资料'].map((name, i) => ({ id: 't' + i, name, icon: 'book', subcategories: [] }))
const row = { rowId: 'a', relPath: ['甲', '合同.txt'], size: 123, title: '合同', code: '', typeId: 't0',
  duplicateOf: null, existingItemId: null, sameNameConflict: true }
const preview: LibraryPreview = { previewId: 'scan', sourceName: '设计资料', types, ignored: 3, items: [
  row, { ...row, rowId: 'b', relPath: ['乙', '同内容.txt'], duplicateOf: 'a', sameNameConflict: false },
  { ...row, rowId: 'c', relPath: ['丙', '合同.txt'] },
] }
const item: HubLibraryItem = { id: 'i', title: '校正标题', code: 'A-01', typeId: 't1', tags: [], region: '', date: '',
  storageMode: 'managed_copy', attachedFileName: '同内容.txt', projectIds: ['p'], sourceOrg: '', subcategory: '',
  notes: '', validity: 'unverified', createdAt: 1, updatedAt: 1 }
const origin = { rootName: '设计资料', relPath: ['乙','同内容.txt'], status: 'changed' }
const locations = { sources: [origin, { ...origin, relPath: row.relPath, status: 'missing' }],
  managed: { rootName: '私有资料', relPath: ['本批', '材料.txt'], status: 'current' } }
async function setup(readOnly = false) {
  const { mount } = fixture()
  const prior = send.getMockImplementation()!
  const state = await prior('hub_state_read', {}) as HubState
  const options = { state, error: '', dropError: '', scanError: '', cancel: false, preview, locations }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_library_pick') {
      const { query } = args as { query: { purpose: string, drop?: boolean } }
      if (options.cancel) return null
      if (query.drop && options.dropError) throw { code: options.dropError }
      return query.purpose === 'source' ? { pickId: 'source', name: '设计资料' } : { pickId: 'dest', name: '私有资料' }
    }
    if (cmd === 'hub_library_import_preview') {
      if (options.scanError) throw { code: options.scanError, message: '/private/secret' }
      return options.preview
    }
    if (cmd === 'hub_library_import_apply') {
      if (options.error) throw { code: options.error, message: '/private/secret' }
      return { state: { ...state, revision: 2, libraryItems: [item, { ...item, id: 'j', title: '合同' }], libraryTypes: types },
        items: [{ rowId: 'b', itemId: 'i', status: 'created' }, { rowId: 'c', itemId: 'j', status: 'created' },
          { rowId: 'a', itemId: 'i', status: 'linked' }] }
    }
    if (cmd === 'hub_library_sources') return options.locations
    return prior(cmd, args)
  })
  await mount(readOnly ? 'readOnly' : 'organize')
  fireEvent.keyDown(window, { key: '5', metaKey: true })
  await screen.findAllByRole('button', { name: '新增资料' })
  return options
}
async function start() {
  click('导入目录')
  click('选择来源目录')
  await screen.findByLabelText('名称 1')
}

it('目录导入按内容换主来源、校正、逐行托管并绑定项目，回执含未勾的重复来源，详情禁止换附件', async () => {
  await setup()
  await start()
  expect(calls('hub_library_import_preview')).toEqual([{ version: 1, session: 'session',
    query: { spaceId: 's', expectedRevision: 1, sourcePickId: 'source' } }])
  expect(screen.getAllByText('同名不同内容')).toHaveLength(2)
  expect((screen.getByLabelText('存储方式 1') as HTMLSelectElement).value).toBe('reference')
  expect((screen.getByLabelText('选用第 2 项') as HTMLInputElement).checked).toBe(false)
  fireEvent.click(screen.getByLabelText('选用第 2 项'))
  expect((screen.getByLabelText('选用第 1 项') as HTMLInputElement).checked).toBe(false)
  change('名称 2', '校正标题')
  change('编号 2', 'A-01')
  change('类别 2', 't1')
  change('存储方式 2', 'managed_copy')
  expect((screen.getByRole('button', { name: '确认导入 2 项' }) as HTMLButtonElement).disabled).toBe(true)
  click('选择托管目录')
  await screen.findByText('私有资料')
  fireEvent.click(screen.getByText(/关联项目/, { selector: 'summary' }))
  fireEvent.click(screen.getByLabelText('档案项目'))
  expect(calls()).toEqual([])
  click('确认导入 2 项')
  await screen.findByText('导入结果')
  expect(calls()).toEqual([{ version: 1, session: 'session', guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
    input: { previewId: 'scan', managedPickId: 'dest', projectIds: ['p'], items: [
      { rowId: 'b', title: '校正标题', code: 'A-01', typeId: 't1', storageMode: 'managed_copy' },
      { rowId: 'c', title: '合同', code: '', typeId: 't0', storageMode: 'reference' },
    ] } }])
  expect(screen.getByText('甲 / 合同.txt')).toBeTruthy()
  const row = screen.getByText('乙 / 同内容.txt').closest('li')!
  fireEvent.click(within(row).getByRole('button', { name: '查看资料' }))
  await screen.findByText('已变化')
  expect(calls('hub_library_sources').at(-1)).toMatchObject({ query: { itemId: 'i', expectedRevision: 2 } })
  expect(screen.getByText('失联')).toBeTruthy()
  expect(screen.getByText('未变化')).toBeTruthy()
  expect(screen.queryByRole('button', { name: '附上文件…' })).toBeNull()
  expect(screen.getByDisplayValue('校正标题')).toBeTruthy()
  click('移除记录')
  expect(screen.getByText(/不会删除来源文件或托管副本/)).toBeTruthy()
  click('取消移除')
  expect(calls('hub_library_item_delete')).toEqual([])
})

it('拖放面板不可用可改选目录，取消不预扫不写入，超限失效旧预览', async () => {
  const options = await setup()
  options.dropError = 'DROP_UNAVAILABLE'
  click('导入目录')
  click('拖入目录')
  expect(await screen.findByText(/无法打开拖放面板/)).toBeTruthy()
  expect(calls('hub_library_pick')[0]).toMatchObject({ query: { purpose: 'source', drop: true } })
  options.cancel = true
  await act(async () => { click('选择来源目录') })
  expect(calls('hub_library_import_preview')).toHaveLength(0)
  options.cancel = false
  click('选择来源目录')
  await screen.findByLabelText('名称 1')
  options.scanError = 'LIBRARY_LIMIT'
  click('重新选择来源目录')
  expect(await screen.findByText(/2,000.*64 MiB.*1 GiB/)).toBeTruthy()
  expect(screen.queryByRole('button', { name: /确认导入/ })).toBeNull()
  expect(document.body.textContent).not.toContain('/private')
  expect(calls()).toHaveLength(0)
})
it('筛选冲突不改变选择，含保留来源的容量超限，清空和逐项重选可继续', async () => {
  const options = await setup()
  options.preview = { ...preview, items: preview.items.map(row => ({ ...row, size: 64 * 1024 * 1024 })) }
  await start()
  expect(screen.getByText(/128 MiB/)).toBeTruthy()
  expect((screen.getByRole('button', { name: '确认导入 2 项' }) as HTMLButtonElement).disabled).toBe(true)
  change('筛选文件', 'sameName')
  expect(screen.queryByLabelText('名称 2')).toBeNull()
  fireEvent.click(screen.getByLabelText('选用第 3 项'))
  expect((screen.getByRole('button', { name: '确认导入 1 项' }) as HTMLButtonElement).disabled).toBe(false)
  change('筛选文件', 'duplicate')
  expect(screen.queryByLabelText('名称 3')).toBeNull()
  expect(screen.getByLabelText('名称 1')).toBeTruthy()
  expect(screen.getByLabelText('名称 2')).toBeTruthy()
  click('清空选择')
  expect((screen.getByRole('button', { name: '确认导入 0 项' }) as HTMLButtonElement).disabled).toBe(true)
  click('返回资料库')
  expect(calls()).toEqual([])
})
it.each(['SOURCE_CHANGED','LIBRARY_OUTPUT_UNRECORDED','LIBRARY_STAGING_REMAINS','MANAGED_COPY_CHANGED','STALE_REVISION'])(
  '失败 %s 保留输入，禁用旧预览、不自动重试、不回显异常路径', async error => {
    const options = await setup()
    options.error = error
    await start()
    change('名称 1', '校对中')
    change('存储方式 1', 'managed_copy')
    click('选择托管目录')
    await screen.findByText('私有资料')
    await act(async () => { click('确认导入 2 项') })
    expect(screen.queryByText('导入结果')).toBeNull()
    expect(screen.getByDisplayValue('校对中')).toBeTruthy()
    expect(screen.getByText('私有资料')).toBeTruthy()
    expect(document.body.textContent).not.toContain('/private')
    expect((screen.getByRole('button', { name: '确认导入 2 项' }) as HTMLButtonElement).disabled).toBe(true)
    expect(calls()).toHaveLength(1)
  },
)
it('不确定回执仅在明确重试后原参同键重发，未选择托管时不传目录', async () => {
  const options = await setup()
  options.error = 'STORAGE_ERROR'
  await start()
  click('确认导入 2 项')
  await screen.findByText('重试保存')
  expect(calls()).toHaveLength(1)
  expect(calls()[0]).not.toHaveProperty('input.managedPickId')
  options.error = ''
  click('重试保存')
  await screen.findByText('导入结果')
  expect(calls()).toHaveLength(2)
  expect(calls()[0]).toEqual(calls()[1])
})
it('只读禁导入', async () => {
  await setup(true)
  expect((screen.getByRole('button', { name: '导入目录' }) as HTMLButtonElement).disabled).toBe(true)
  expect(calls('hub_library_pick')).toHaveLength(0)
})
it('导入预扫未回时退出，迟到结果不得挤入另一次导入', async () => {
  await setup()
  const prior = send.getMockImplementation()!
  let resolve!: (value: unknown) => void
  send.mockImplementationOnce((cmd, args) => prior(cmd,args))
  send.mockImplementationOnce(() => new Promise(r => { resolve = r }))
  click('导入目录')
  click('选择来源目录')
  await screen.findByText('正在核对文件内容…')
  click('返回资料库')
  click('导入目录')
  await act(async () => resolve(preview))
  expect(screen.queryByLabelText('名称 1')).toBeNull()
  expect(calls()).toEqual([])
})

async function detail() {
  const options = await setup()
  await start()
  click('确认导入 2 项')
  fireEvent.click((await screen.findAllByRole('button', { name: '查看资料' }))[0]!)
  await screen.findByText('已变化')
  return options
}
it('登记资料的旧详情保存和移除分别使用正确修订与独立意图，失败不会关闭详情', async () => {
  const { state } = await detail()
  const prior = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_library_item_upsert') return { ...state, revision: 3, libraryItems: [{ ...item, title: '更新名称', updatedAt: 2 }] }
    if (cmd === 'hub_library_item_delete') throw { code: 'STALE_REVISION' }
    return prior(cmd, args)
  })
  change('资料名称', '更新名称')
  await act(async () => { click('保存修改') })
  const write = calls('hub_library_item_upsert')[0]
  expect(write).toMatchObject({ guard: { expectedRevision: 2, spaceId: 's' }, input: { id: 'i', storageMode: 'managed_copy', title: '更新名称' } })
  click('移除记录')
  click('确认移除')
  await screen.findByText('刷新工作台')
  const remove = calls('hub_library_item_delete')[0]
  expect(remove).toMatchObject({ guard: { expectedRevision: 3, spaceId: 's' }, itemId: 'i' })
  expect((remove as { guard: { operationId: string } }).guard.operationId).not.toEqual((write as { guard: { operationId: string } }).guard.operationId)
  expect(screen.getByDisplayValue('更新名称')).toBeTruthy()
})
it('旧资料草稿编辑中同步了另一窗口的修订，保留输入，禁止覆盖', async () => {
  const { state } = await detail()
  change('资料名称', '我的未保存更改')
  const prior = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_state_read') return { ...state, revision: 3, libraryItems: [{ ...item, title: '其他窗口', updatedAt: 7 }] }
    return prior(cmd, args)
  })
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await screen.findByText('其他窗口')
  expect(screen.getByDisplayValue('我的未保存更改')).toBeTruthy()
  click('保存修改')
  expect(await screen.findByText('刷新工作台')).toBeTruthy()
  expect(calls('hub_library_item_upsert')).toHaveLength(0)
})
it('原有已托管记录不允许被降级，沿用原登记，重新关联来源时不另选托管目录', async () => {
  const options = await setup()
  options.state.libraryItems = [item]
  options.preview = { ...preview, items: [{ ...row, existingItemId: 'i' }] }
  await start()
  const name = screen.getByLabelText('名称 1') as HTMLInputElement
  expect(name.disabled).toBe(true)
  expect(name.value).toBe(item.title)
  expect(screen.queryByText('沿用托管副本')).toBeNull()
  expect(screen.getByText(/本次仅关联来源.*未核验已有托管副本.*详情/)).toBeTruthy()
  expect((screen.getByLabelText('存储方式 1') as HTMLSelectElement).disabled).toBe(true)
  expect(screen.queryByText('选择托管目录')).toBeNull()
  click('确认导入 1 项')
  await screen.findByText('导入结果')
  expect(calls()[0]).toMatchObject({ input: { items: [{ rowId: 'a', storageMode: 'reference' }] } })
  expect(calls()[0]).not.toHaveProperty('input.managedPickId')
  expect(calls('hub_library_sources')).toHaveLength(0)
})
it('核对来源的迟到响应不可解锁另一个导入记录的挂附件入口', async () => {
  await detail()
  const prior = send.getMockImplementation()!
  let resolve!: (value: unknown) => void
  send.mockImplementationOnce(() => new Promise(r => { resolve = r }))
  click('核对来源')
  click('关闭详情')
  fireEvent.click(screen.getByText('合同', { selector: 'strong' }))
  await screen.findByText('已变化')
  await act(async () => resolve({ sources: [], managed: null }))
  expect(screen.queryByText('附上文件…')).toBeNull()
  expect(screen.getByText('已变化')).toBeTruthy()
  send.mockImplementation(prior)
})
it('已过期的导入在另一次打开面板失败后也不能重新提交', async () => {
  const options = await setup()
  options.error = 'SOURCE_CHANGED'
  await start()
  await act(async () => { click('确认导入 2 项') })
  options.dropError = 'DROP_UNAVAILABLE'
  await act(async () => { click('拖入目录') })
  expect((screen.getByRole('button', { name: '确认导入 2 项' }) as HTMLButtonElement).disabled).toBe(true)
  expect(calls()).toHaveLength(1)
})

async function delayTitleSave(failure?: string) {
  const { state } = await detail()
  const prior = send.getMockImplementation()!
  let finish!: (reply: HubState) => void
  const saved = { ...item, title: '本次改名', updatedAt: 2 }
  const other = { ...item, id: 'j', title: '合同' }
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_library_item_upsert') return prior(cmd, args)
    const { input } = args as { input: HubLibraryItem }
    if (calls(cmd).length === 1) return new Promise((resolve, reject) => {
      finish = reply => failure ? reject({ code: failure }) : resolve(reply)
    })
    return { ...state, revision: 4, libraryItems: [saved, other].map(row => row.id === input.id ? { ...row, ...input } : row) }
  })
  change('资料名称', saved.title)
  fireEvent.blur(screen.getByLabelText('资料名称'))
  expect(calls('hub_library_item_upsert')).toHaveLength(1)
  return (revision = 3) => act(async () => finish({ ...state, revision, libraryItems: [saved, other] }))
}
it.each(['i', 'j'])('改名失焦后立刻编辑资料 %s 的编号，延迟回执不覆盖新输入或抢焦点，后续保存用新修订', async id => {
  const finish = await delayTitleSave()
  if (id === 'j') fireEvent.click(screen.getByText('合同', { selector: 'strong' }))
  const code = screen.getByLabelText('型号 / 标准编号') as HTMLInputElement
  code.focus()
  change('型号 / 标准编号', '保留-02')
  await finish()
  expect(code.value).toBe('保留-02')
  expect(document.activeElement).toBe(code)
  expect((screen.getByRole('button', { name: '保存修改' }) as HTMLButtonElement).disabled).toBe(false)
  await act(async () => { fireEvent.blur(code) })
  expect(calls('hub_library_item_upsert')[1]).toMatchObject({
    guard: { expectedRevision: 3 }, input: { id, title: id === 'j' ? '合同' : '本次改名', code: '保留-02' },
  })
})
it('改名失焦后立即选择效力，待前次成功后仅保存最新选择', async () => {
  const finish = await delayTitleSave()
  fireEvent.change(screen.getByLabelText(/^效力状态/), { target: { value: 'effective' } })
  fireEvent.change(screen.getByLabelText(/^效力状态/), { target: { value: 'obsolete' } })
  expect(calls('hub_library_item_upsert')).toHaveLength(1)
  await finish()
  expect(calls('hub_library_item_upsert')).toHaveLength(2)
  expect(calls('hub_library_item_upsert')[1]).toMatchObject({
    guard: { expectedRevision: 3 }, input: { id: 'i', title: '本次改名', validity: 'obsolete' },
  })
  expect((screen.getByLabelText(/^效力状态/) as HTMLSelectElement).value).toBe('obsolete')
})
it('重放回执带来其他窗口的修订时不能直接覆盖更新，后录入的效力保留', async () => {
  const finish = await delayTitleSave()
  fireEvent.change(screen.getByLabelText(/^效力状态/), { target: { value: 'obsolete' } })
  await finish(6)
  expect(calls('hub_library_item_upsert')).toHaveLength(1)
  expect((screen.getByLabelText(/^效力状态/) as HTMLSelectElement).value).toBe('obsolete')
  expect(await screen.findByText('刷新工作台')).toBeTruthy()
})

it.each(['切换资料', '关闭详情'])('在途改名时%s再打开同一份，后续编号不得带回旧标题', async path => {
  const finish = await delayTitleSave()
  if (path === '关闭详情') click('关闭详情')
  else fireEvent.click(screen.getByText('合同', { selector: 'strong' }))
  fireEvent.click(screen.getByText('校正标题', { selector: 'strong' }))
  change('型号 / 标准编号', 'B-02')
  fireEvent.blur(screen.getByLabelText('型号 / 标准编号'))
  expect(calls('hub_library_item_upsert')).toHaveLength(1)
  await finish()
  expect(calls('hub_library_item_upsert')[1]).toMatchObject({
    guard: { expectedRevision: 3 }, input: { id: 'i', title: '本次改名', code: 'B-02' },
  })
  expect(screen.getByDisplayValue('本次改名')).toBeTruthy()
  expect(screen.getByDisplayValue('B-02')).toBeTruthy()
})
it('关闭后重开同一份并输入新编号，改名失败时保留两项编辑，不自动续存', async () => {
  const finish = await delayTitleSave('INVALID_INPUT')
  click('关闭详情')
  fireEvent.click(screen.getByText('校正标题', { selector: 'strong' }))
  change('型号 / 标准编号', 'B-03')
  fireEvent.blur(screen.getByLabelText('型号 / 标准编号'))
  await finish()
  expect(calls('hub_library_item_upsert')).toHaveLength(1)
  expect(screen.getByDisplayValue('本次改名')).toBeTruthy()
  expect(screen.getByDisplayValue('B-03')).toBeTruthy()
  await act(async () => { click('保存修改') })
  expect(calls('hub_library_item_upsert')[1]).toMatchObject({
    guard: { expectedRevision: 2 }, input: { id: 'i', title: '本次改名', code: 'B-03' },
  })
})
it('切到另一份后首份改名失败，回到原资料可恢复失败稿，另一份不串名', async () => {
  const finish = await delayTitleSave('INVALID_INPUT')
  fireEvent.click(screen.getByText('合同', { selector: 'strong' }))
  await finish()
  expect(screen.getByDisplayValue('合同')).toBeTruthy()
  fireEvent.click(screen.getByText('校正标题', { selector: 'strong' }))
  expect(screen.getByDisplayValue('本次改名')).toBeTruthy()
  expect((screen.getByRole('button', { name: '保存修改' }) as HTMLButtonElement).disabled).toBe(false)
  expect(calls('hub_library_item_upsert')).toHaveLength(1)
})

it('旧失败稿不会借另一份资料的在途回执换修订续存，保留输入并提示刷新', async () => {
  const failFirst = await delayTitleSave('INVALID_INPUT')
  fireEvent.click(screen.getByText('合同', { selector: 'strong' }))
  await failFirst()
  const prior = send.getMockImplementation()!
  const state = await prior('hub_state_read', {}) as HubState
  const updated = { ...item, title: '他窗改名', updatedAt: 3 }
  const other = { ...item, id: 'j', title: '合同' }
  let finishOther!: (value: HubState) => void
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_state_read') return { ...state, revision: 3, libraryItems: [updated, other] }
    if (cmd === 'hub_library_item_upsert' && calls(cmd).length === 2) {
      return new Promise(resolve => { finishOther = resolve })
    }
    return prior(cmd, args)
  })
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  change('资料名称', '合同修订')
  fireEvent.blur(screen.getByLabelText('资料名称'))
  expect(calls('hub_library_item_upsert')[1]).toMatchObject({ guard: { expectedRevision: 3 }, input: { id: 'j' } })
  fireEvent.click(screen.getByText('他窗改名', { selector: 'strong' }))
  expect(screen.getByDisplayValue('本次改名')).toBeTruthy()
  change('型号 / 标准编号', '未提交-04')
  fireEvent.blur(screen.getByLabelText('型号 / 标准编号'))
  await act(async () => finishOther({ ...state, revision: 4, libraryItems: [updated, { ...other, title: '合同修订' }] }))
  expect(calls('hub_library_item_upsert')).toHaveLength(2)
  expect(screen.getByText('刷新工作台')).toBeTruthy()
  expect(screen.getByDisplayValue('本次改名')).toBeTruthy()
  expect(screen.getByDisplayValue('未提交-04')).toBeTruthy()
  expect(screen.getByText('他窗改名', { selector: 'strong' })).toBeTruthy()
})
