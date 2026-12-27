// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { change, click, fixture, send } from '../canvasFixture'
import type { HubLibraryItem, HubState } from '../../bridge/hub'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset(); vi.restoreAllMocks() })
const calls = (name: string) => send.mock.calls.filter(([cmd]) => cmd === name).map(([, args]) => args)
const shortcut = (key: string) => fireEvent.keyDown(window, { key, metaKey: true })
const standard = (id: string): HubLibraryItem => ({
  id, title: '同名规范', code: 'GB-' + id, typeId: 't', sourceOrg: '发布机构', region: '', date: '2026-01',
  projectIds: id === 'A' ? ['p', 'forbidden'] : [], notes: '', subcategory: '', tags: [], attachedFileName: null,
  storageMode: 'reference', createdAt: 1, updatedAt: 1, validity: id === 'C' ? 'effective' : 'superseded',
  supersededById: id === 'A' ? 'B' : id === 'B' ? 'C' : '', effectiveDate: '', expiryDate: '',
})
async function setup(readOnly = false) {
  const { mount } = fixture()
  const prior = send.getMockImplementation()!
  const state = await prior('hub_state_read', {}) as HubState
  state.libraryItems = ['A', 'B', 'C'].map(standard)
  state.knowledgePages = [{ id: 'page', title: '签字纪要', content: '说明', icon: '', cover: null, favorite: false, parentId: null,
    trashedAt: null, versions: [], createdAt: 1, updatedAt: 1,
    blocks: ['第一条', '第二条'].map((text, i) => ({ id: 'b'+i, type: 'paragraph', text })),
    references: ['b0','b1'].map(blockId => ({ blockId, kind: 'library', targetId: 'A', available: true })),
  }]
  const opts = { error: '', state, latest: 'C' as string | null, catalog: state.libraryItems }
  const reminder = { itemId: 'A', reason: 'superseded', daysUntilExpiry: null, impactCount: 3 }
  send.mockImplementation(async (cmd, args) => {
    const { query, input } = args as { query: { itemId: string }, input: HubLibraryItem }
    if (cmd === 'hub_library_sources') return { sources: [], managed: null }
    if (cmd === 'hub_standard_reminders') return { today: '2026-12-26', items: [reminder, reminder] }
    if (cmd === 'hub_standard_impact') return { itemId: query.itemId, chain: query.itemId === 'A' ? ['A','B','C'] : [query.itemId],
      latestId: opts.latest, targets: query.itemId === 'A' ? [
        { kind: 'project', projectId: 'p' }, { kind: 'project', projectId: 'forbidden' },
        { kind: 'knowledge', pageId: 'page', blockId: 'b0' }, { kind: 'knowledge', pageId: 'page', blockId: 'b1' },
      ] : [] }
    if (cmd === 'hub_standards_preview') {
      if (opts.error) throw { code: opts.error, message: '/private/source' }
      return { previewId: 'checked', sourceName: '规范样例', createdCount: 1, updatedCount: 2, linkedSupersessions: 2, items: opts.catalog }
    }
    if (['hub_standard_replace', 'hub_library_item_upsert', 'hub_standards_apply'].includes(cmd)) {
      if (opts.error) throw { code: opts.error }
      const updated = state.libraryItems.map(item => item.id === input.id ? { ...item, ...input } : item)
      return { ...state, revision: state.revision + 1, libraryItems: updated }
    }
    return prior(cmd, args)
  })
  await mount(readOnly ? 'readOnly' : 'organize')
  shortcut('5')
  return opts
}
async function track() {
  fireEvent.click((await screen.findAllByText('同名规范', { selector: 'strong' }))[0]!)
  click('效力追踪')
  return screen.findByRole('region', { name: '影响查询' })
}
it('按资料 ID 展示三版替代链，过滤无权项目，逐块选择后再次确认，只提交对应目标', async () => {
  await setup()
  const impacts = within(await track())
  const chain = within(screen.getByRole('region', { name: '替代链' }))
  expect(chain.getAllByRole('button').map(el => el.textContent)).toEqual([
    expect.stringContaining('GB-A'), expect.stringContaining('GB-B'), expect.stringContaining('GB-C')])
  expect(document.body.textContent).not.toContain('forbidden')
  expect(impacts.getAllByRole('checkbox')).toHaveLength(3)
  fireEvent.click(impacts.getByRole('checkbox', { name: /第二条/ }))
  click('替换引用')
  click('取消替换')
  expect(calls('hub_standard_replace')).toEqual([])
  click('替换引用')
  click('确认替换 1 项')
  await screen.findByText(/已替换 1 项/)
  expect(calls('hub_standard_replace')).toEqual([{ version: 1, session: 'session',
    guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
    input: { itemId: 'A', replacementId: 'C', targets: [{ kind: 'knowledge', pageId: 'page', blockId: 'b1' }] },
  }])
})
it('核验日期与替代关系显式保存，旧日期保真，冲突留稿', async () => {
  const opts = await setup()
  await track()
  expect((screen.getByLabelText('发布日期') as HTMLInputElement).value).toBe('2026-01')
  change('实施日期', '2026-01-01')
  change('失效日期', '2026-12-31')
  change('被替代为', 'C')
  expect(calls('hub_library_item_upsert')).toHaveLength(0)
  opts.error = 'REPLACEMENT_CYCLE'
  click('保存核验')
  await screen.findAllByText(/替代关系.*循环/)
  expect(screen.getByDisplayValue('2026-12-31')).toBeTruthy()
  expect(calls('hub_library_item_upsert')[0]).toMatchObject({ guard: { expectedRevision: 1 },
    input: { id: 'A', validity: 'superseded', effectiveDate: '2026-01-01', expiryDate: '2026-12-31', supersededById: 'C' } })
})
it('本地规范目录先预检，用户确认才提交凭据，预检拒环时不沿用旧结果', async () => {
  const opts = await setup()
  click('导入规范目录')
  const select = (text: string) => fireEvent.change(screen.getByLabelText('选择 JSON 文件'), {
    target: { files: [new File([text], '规范.json', { type: 'application/json' })] },
  })
  select('{"version":1}')
  await screen.findByText('规范样例')
  expect(calls('hub_standards_preview')[0]).toMatchObject({ query: { text: '{"version":1}', expectedRevision: 1, spaceId: 's' } })
  expect(calls('hub_standards_apply')).toHaveLength(0)
  opts.error = 'REPLACEMENT_CYCLE'
  select('{"version":1,"cycle":true}')
  await screen.findByText(/替代关系.*循环/)
  expect(screen.queryByText('规范样例')).toBeNull()
  expect(document.body.innerHTML).not.toContain('/private/source')
  opts.error = ''
  select('{"version":1}')
  await screen.findByText('规范样例')
  click('确认导入 3 条')
  await screen.findByText('规范目录已导入')
  expect(calls('hub_standards_apply')).toEqual([{ version: 1, session: 'session',
    input: { previewId: 'checked' }, guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) } }])
})
it('工作台资料提醒按稳定身份去重，点击打开对应资料', async () => {
  await setup()
  shortcut('1')
  const panel = within(await screen.findByRole('region', { name:'资料提醒' }))
  expect(panel.getAllByRole('button', { name: /GB-A/ })).toHaveLength(1)
  fireEvent.click(panel.getByRole('button', { name: /GB-A/ }))
  expect(await screen.findByDisplayValue('GB-A')).toBeTruthy()
})

it('目录示例可读，预演仅新建条目显示将写入的附注和标签', async () => {
  const opts = await setup()
  opts.catalog = [
    { ...standard('A'), notes: '旧备注勿展示', tags: ['已有标签'] },
    { ...standard('C'), id: 'new', code: 'NEW', notes: '新附注内容', tags: ['新标签'] },
  ]
  click('导入规范目录')
  fireEvent.click(screen.getByText('JSON 示例'))
  const sample = JSON.parse(document.querySelector('pre')!.textContent!)
  expect(sample.version).toBe(1)
  expect(sample.entries[0].supersededByCode).toBe(sample.entries[1].standardCode)
  fireEvent.change(screen.getByLabelText('选择 JSON 文件'), { target: { files: [new File(['{}'], '目录.json')] } })
  await screen.findByText('规范样例')
  expect(screen.getByText(/新附注内容/)).toBeTruthy()
  expect(screen.getByText(/新标签/)).toBeTruthy()
  expect(document.body.textContent).not.toMatch(/旧备注勿展示|已有标签/)
})
it('文件超限和非 UTF8 均在预检前拦截，取消未写入', async () => {
  await setup()
  click('导入规范目录')
  const field = screen.getByLabelText('选择 JSON 文件')
  for (const data of [new Uint8Array(1048577), new Uint8Array([255,255])]) {
    fireEvent.change(field, { target: { files: [new File([data], '目录.json')] } })
    expect((await screen.findByRole('alert')).textContent).toMatch(data.length === 2 ? /UTF-8/ : /1 MiB/)
  }
  click('返回资料库')
  expect(calls('hub_standards_preview')).toEqual([])
  expect(calls('hub_standards_apply')).toEqual([])
})
it('资料列表与详情不显示未授权项目 ID，解除替代必须显式保存状态，不能静默替换引用', async () => {
  await setup()
  fireEvent.click((await screen.findAllByText('同名规范', { selector: 'strong' }))[0]!)
  expect(document.body.textContent).not.toContain('forbidden')
  click('效力追踪')
  await screen.findByRole('region', { name: '替代链' })
  change('被替代为','')
  change('效力状态','upcoming')
  change('发布日期', '2026-03-02')
  change('实施日期','2027-04-05')
  expect(calls('hub_library_item_upsert')).toHaveLength(0)
  click('保存核验')
  await screen.findByText('核验已保存')
  expect(calls('hub_library_item_upsert')[0]).toMatchObject({ input: { validity: 'upcoming', supersededById: '',
    date: '2026-03-02', effectiveDate: '2027-04-05' } })
  expect(calls('hub_standard_replace')).toHaveLength(0)
})
it('没有现行末端时不可替换，项目和知识页可查看', async () => {
  const opts = await setup()
  opts.latest = null
  const impacts = within(await track())
  expect(impacts.getAllByRole('checkbox').every(input => (input as HTMLInputElement).disabled)).toBe(true)
  expect(impacts.getAllByRole('button', { name: '打开知识页' })).toHaveLength(2)
  fireEvent.click(impacts.getByRole('button', { name: '打开项目' }))
  expect(await screen.findAllByTitle('合同.txt')).toBeTruthy()
  expect(calls('hub_standard_replace')).toEqual([])
})
it('只读状态保留替代链与影响查询，禁写和导入', async () => {
  await setup(true)
  expect((screen.getByRole('button', { name: '导入规范目录' }) as HTMLButtonElement).disabled).toBe(true)
  const impacts = within(await track())
  expect(screen.queryByText('保存核验')).toBeNull()
  expect(impacts.queryByText('替换引用')).toBeNull()
  expect(screen.getByLabelText('被替代为').matches(':disabled')).toBe(true)
})
it('工作台修订变化时核验草稿不被替换，新修订不能代替原稿保存', async () => {
  const { state } = await setup()
  await track()
  change('编号', '我的未保存编号')
  const prior = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => cmd === 'hub_state_read' ? { ...state, revision: 5 } : prior(cmd,args))
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect(screen.getByDisplayValue('我的未保存编号')).toBeTruthy()
  expect((screen.getByRole('button', { name: '保存核验' }) as HTMLButtonElement).disabled).toBe(true)
  expect(calls('hub_library_item_upsert')).toHaveLength(0)
})

it('核验草稿离开输入后由侧栏或快捷键导航均需确认放弃', async () => {
  await setup()
  await track()
  const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false)
  change('编号', '草稿编号')
  fireEvent.blur(screen.getByLabelText('编号'))
  shortcut('1')
  expect(confirm).toHaveBeenCalledTimes(1)
  expect(screen.getByDisplayValue('草稿编号')).toBeTruthy()
  const sidebar = within(screen.getByRole('navigation',{ name: '功能页面' }))
  fireEvent.click(sidebar.getByRole('button', { name: /工作台/ }))
  expect(confirm).toHaveBeenCalledTimes(2)
  expect(screen.getByDisplayValue('草稿编号')).toBeTruthy()
  confirm.mockReturnValue(true)
  shortcut('1')
  await screen.findByRole('region', { name: '资料提醒' })
  expect(screen.queryByDisplayValue('草稿编号')).toBeNull()
  expect(calls('hub_library_item_upsert')).toHaveLength(0)
})
it('别窗移除资料仍保留核验草稿，但不再显示旧引用或允许写入', async () => {
  const { state } = await setup()
  await track()
  change('编号', '移除前输入')
  const prior = send.getMockImplementation()!
  send.mockImplementation(async (cmd,args) => cmd === 'hub_state_read' ? {
    ...state, revision: 5, libraryItems: state.libraryItems.slice(1),
  } : prior(cmd,args))
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect(screen.getByDisplayValue('移除前输入')).toBeTruthy()
  expect(screen.getByText(/资料已移除/)).toBeTruthy()
  expect(screen.getByRole('button', { name: '保存核验' }).matches(':disabled')).toBe(true)
  expect(screen.queryByText(/第二条/)).toBeNull()
  expect(calls('hub_library_item_upsert')).toHaveLength(0)
})
it('跨日恢复前台重查影响，已失效的替代末端取消确认', async () => {
  const opts = await setup()
  const impacts = within(await track())
  fireEvent.click(impacts.getByRole('checkbox', { name: /第二条/ }))
  click('替换引用')
  expect(screen.getByText('确认替换 1 项')).toBeTruthy()
  opts.latest = null
  vi.useFakeTimers({ toFake: ['Date'] })
  try {
    vi.setSystemTime(Date.now() + 86400000)
    await act(async () => { window.dispatchEvent(new Event('focus')) })
    expect(calls('hub_standard_impact')).toHaveLength(2)
    expect(screen.queryByText('确认替换 1 项')).toBeNull()
    expect(screen.getByText(/暂无已核实/)).toBeTruthy()
    expect(screen.getByLabelText('编号').matches(':disabled')).toBe(false)
    expect(calls('hub_standard_replace')).toHaveLength(0)
  } finally { vi.useRealTimers() }
})
it('目录更新预检列出旧记录日期字段与将解除的具体替代关系', async () => {
  const opts = await setup()
  Object.assign(opts.state.libraryItems[0]!, { date: '2020-01-01', effectiveDate: '2021-01-02', expiryDate: '2023-06-01' })
  opts.catalog = [{ ...standard('A'), validity: 'effective', supersededById: '' }]
  click('导入规范目录')
  fireEvent.change(screen.getByLabelText('选择 JSON 文件'), { target: { files: [new File(['{}'], '目录.json')] } })
  await screen.findByText('规范样例')
  expect(screen.getByText(/原记录/).textContent).toMatch(/发布日期 2020-01-01.*实施日期 2021-01-02.*失效日期 2023-06-01/)
  expect(screen.getByText(/原替代关系将解除/).textContent).toMatch(/GB-A.*→.*GB-B/)
  expect(calls('hub_standards_apply')).toHaveLength(0)
})
it('核验页持续可见跨本机午夜自动复查，草稿保留且同日聚焦不重复请求', async () => {
  await setup()
  fireEvent.click((await screen.findAllByText('同名规范', { selector: 'strong' }))[0]!)
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  try {
    vi.setSystemTime(new Date(2027, 3, 5, 23, 59, 58))
    await act(async () => { click('效力追踪') })
    change('编号', '跨日核验草稿')
    await act(async () => { await vi.advanceTimersByTimeAsync(1999) })
    expect(calls('hub_standard_impact')).toHaveLength(1)
    await act(async () => { await vi.advanceTimersByTimeAsync(1) })
    expect(calls('hub_standard_impact')).toHaveLength(2)
    await act(async () => { window.dispatchEvent(new Event('focus')) })
    expect(calls('hub_standard_impact')).toHaveLength(2)
    expect(screen.getByDisplayValue('跨日核验草稿')).toBeTruthy()
  } finally { vi.useRealTimers() }
})

it.each(['工作台', '档案项目', '快速添加待办', '新建便签', '新建项目'])('核验草稿通过命令面板前往%s只确认一次，取消后仍保留草稿', async target => {
  await setup()
  await track()
  send.mockClear()
  const nativeConfirm = vi.spyOn(window, 'confirm').mockReturnValue(false)
  change('编号', '面板跳转草稿')
  const launch = () => {
    shortcut('k')
    const palette = within(screen.getByRole('dialog', { name: '命令面板' }))
    fireEvent.click(palette.getByText(target))
    return within(palette.getByRole('alertdialog', { name: '未保存的输入' }))
  }
  fireEvent.click(launch().getByText('取消离开'))
  expect(screen.getByDisplayValue('面板跳转草稿')).toBeTruthy()
  expect(calls('hub_project_touch')).toHaveLength(0)
  expect(calls('hub_note_upsert')).toHaveLength(0)
  const leave = launch().getByText('继续离开')
  await act(async () => { fireEvent.click(leave) })
  if (target === '新建项目') {
    fireEvent.change(screen.getByPlaceholderText('项目名称'), { target: { value: '核验项目' } })
    const create = screen.getByRole('button', { name: /创建项目/ })
    await act(async () => { fireEvent.click(create) })
    expect(calls('hub_project_create')).toHaveLength(1)
  }
  expect(nativeConfirm).not.toHaveBeenCalled()
  expect(screen.queryByDisplayValue('面板跳转草稿')).toBeNull()
  expect(calls('hub_library_item_upsert')).toHaveLength(0)
  if (target === '工作台') expect(await screen.findByRole('region', { name: '资料提醒' })).toBeTruthy()
  if (target === '档案项目') expect(calls('hub_project_touch')).toHaveLength(1)
  if (target === '新建便签') expect(calls('hub_note_upsert')).toHaveLength(1)
})
it('面板确认后取消新建项目，下一次快捷键离开仍需确认', async () => {
  await setup()
  await track()
  const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false)
  change('编号', '取消新建仍保留')
  shortcut('k')
  const palette = within(screen.getByRole('dialog', { name: '命令面板' }))
  fireEvent.click(palette.getByText('新建项目'))
  fireEvent.click(palette.getByText('继续离开'))
  fireEvent.click(within(screen.getByRole('region', { name: /新建项目/ })).getByRole('button', { name: '取消' }))
  expect(confirm).not.toHaveBeenCalled()
  shortcut('1')
  expect(confirm).toHaveBeenCalledTimes(1)
  expect(screen.getByDisplayValue('取消新建仍保留')).toBeTruthy()
})
