// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState } from '../bridge/hub'
import { buried, fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const dialog = () => within(screen.getByRole('dialog', { name: '命令面板' }))
const input = () => dialog().getByLabelText('搜索当前空间')
const type = (value: string) => fireEvent.change(input(), { target: { value } })
const hit = (id: string) => ({ hitId: 'h' + id, kind: 'knowledge', id, title: '同名页面',
  projectId: null, folderId: null, relPath: null, catalogRevision: null, source: 'body', excerpt: '正文' + id, ranges: [[0, 2]] })
const results = (jobId: string) => ({ spaceId: 's', jobId, generation: 'g', revision: 1, total: 2, partial: false,
  paused: false, truncated: false, hits: [hit('甲'), hit('乙')] })
async function start(mode: 'organize' | 'readOnly' = 'readOnly') {
  const { mount } = fixture()
  const state = await send('hub_state_read', {}) as HubState
  for (const id of ['甲', '乙']) state.knowledgePages.push({ id, title: '同名页面', parentId: null, favorite: false, createdAt: 1,
    updatedAt: 1, icon: '', cover: null, versions: [], content: id + '的全部内容', trashedAt: null })
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const { query, hitId } = args as { query: { jobId: string }; hitId: string }
    if (cmd === 'hub_search') return results(query.jobId)
    if (cmd === 'hub_search_resolve') return hit(hitId.slice(1))
    if (cmd === 'hub_search_cancel') return true
    return original(cmd, args)
  })
  await mount(mode)
  fireEvent.keyDown(window, { ctrlKey: true, key: 'k' })
}
it('同名知识页按命中票据打开准确 ID，返回保留查询并重读，不能只切到知识库首页', async () => {
  await start()
  type('正文')
  const rows = await dialog().findAllByText('同名页面')
  const buttons = rows.map(row => row.closest('button')).filter(Boolean)
  expect(buttons.length).toBe(2)
  fireEvent.click(buttons[1]!)
  expect(await screen.findByDisplayValue('乙的全部内容')).toBeTruthy()
  expect(send).toHaveBeenCalledWith('hub_search_resolve', expect.objectContaining({ generation: 'g', hitId: 'h乙' }))
  fireEvent.click(screen.getByLabelText('返回检索结果'))
  expect((input() as HTMLInputElement).value).toBe('正文')
  fireEvent.click((await dialog().findAllByText('同名页面'))[0]!)
  expect(await screen.findByDisplayValue('甲的全部内容')).toBeTruthy()
})
it('只渲染宿主返回的结果，图形条件与手写排除词互转，完成后改词不先取消，关窗取消', async () => {
  await start()
  type('project:甲方 正文 !草稿')
  await dialog().findAllByText('同名页面')
  fireEvent.click(dialog().getByLabelText('筛选条件'))
  expect((dialog().getByLabelText('项目') as HTMLInputElement).value).toBe('甲方')
  fireEvent.change(dialog().getByLabelText('扩展名'), { target: { value: 'pdf' } })
  expect((input() as HTMLInputElement).value).toBe('project:甲方 正文 !草稿 ext:pdf')
  await dialog().findAllByText('同名页面')
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_search_cancel')).toHaveLength(0)
  fireEvent.keyDown(input(), { key: 'Escape' })
  await waitFor(() => expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_search_cancel')).toHaveLength(1))
})
it('检索失效通知立即撤下旧结果和预览，不接受迟到解析', async () => {
  await start()
  let release!: () => void
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => cmd === 'hub_search_resolve'
    ? new Promise(resolve => { release = () => resolve(hit('甲')) }) : original(cmd, args))
  type('正文')
  fireEvent.click((await dialog().findAllByText('同名页面'))[0]!)
  act(() => { window.dispatchEvent(new Event('folderweave-hub-search-changed')) })
  expect(dialog().queryByText('同名页面')).toBeNull()
  await act(async () => release())
  expect(screen.queryByDisplayValue('甲的全部内容')).toBeNull()
  expect(dialog().queryByText('同名页面')).toBeNull()
})

it.each([false, true])('文件按目录和稳定 ID 定位，同名替换时不得定位，替换=%s', async replaced => {
  await start()
  const file = { ...hit('obj-f2'), projectId: 'p', kind: 'file', folderId: 'f2', title: '合同.txt',
    relPath: ['合同.txt'], catalogRevision: 'c1' }
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_search') return { ...results((args as {query:{jobId:string}}).query.jobId), total: 1, hits: [file] }
    if (cmd === 'hub_search_resolve') return file
    if (cmd === 'hub_target_resolve' && replaced) throw { code: 'IDENTITY_CHANGED' }
    return original(cmd, args)
  })
  type('合同')
  await dialog().findByText('定位到画布')
  fireEvent.click(dialog().getByText('定位到画布'))
  if (replaced) {
    expect((await screen.findAllByText('目录身份已变化')).length).toBeGreaterThan(0)
    expect(screen.getAllByTitle('合同.txt')).toHaveLength(1)
  } else {
    await waitFor(() => expect(document.activeElement?.closest('[data-canvas-node-key]')?.getAttribute('data-canvas-node-key'))
      .toBe('node:f2::合同.txt'))
    expect(send).toHaveBeenCalledWith('hub_target_resolve', expect.objectContaining({ query: expect.objectContaining({
      folderId: 'f2', selector: { by: 'record', stableId: 'obj-f2' },
    }) }))
  }
})

it('快速切词延后到达的旧回包不得覆盖新命中，命令仍可通过键盘运行', async () => {
  await start()
  let release!: () => void
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const q = (args as { query?: { jobId: string; expression: string } }).query
    if (cmd === 'hub_search' && q?.expression === '滞后') return new Promise(resolve => {
      release = () => resolve({ ...results(q.jobId), hits: [], total: 0 })
    })
    return original(cmd, args)
  })
  type('滞后')
  await waitFor(() => expect(release).toBeTypeOf('function'))
  type('正文')
  await dialog().findAllByText('同名页面')
  await act(async () => release())
  expect(dialog().getAllByText('同名页面').length).toBeGreaterThan(0)
  fireEvent.change(dialog().getByLabelText('检索范围'), { target: { value: 'commands' } })
  type('设置')
  fireEvent.keyDown(input(), { key: 'Enter', isComposing: true })
  expect(dialog().getByText('设置')).toBeTruthy()
  fireEvent.keyDown(input(), { key: 'Enter' })
  expect(screen.queryByRole('dialog', { name: '命令面板' })).toBeNull()
})

it('标题、摘要完全相同的知识页按授权 ID 给出各自的正文提示', async () => {
  await start()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_search') return original(cmd, args)
    const reply = results((args as { query: { jobId: string } }).query.jobId)
    return { ...reply, hits: reply.hits.map(row => ({ ...row, source: 'name', excerpt: row.title })) }
  })
  type('同名页面')
  expect(await dialog().findByRole('button', { name: /甲的全部内容/ })).toBeTruthy()
  expect(dialog().getByRole('button', { name: /乙的全部内容/ })).toBeTruthy()
})

it('文件引用按原项目、根和目录修订写入收集箱，不发送路径，不移动原件', async () => {
  await start('organize')
  const file = { ...hit('obj-f1'), projectId: 'p', kind: 'file', folderId: 'f1', title: '合同.txt',
    relPath: ['合同.txt'], catalogRevision: 'c1' }
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_search') return { ...results((args as {query:{jobId:string}}).query.jobId), total: 1, hits: [file] }
    if (cmd === 'hub_search_resolve') return file
    return original(cmd, args)
  })
  type('合同')
  fireEvent.click(await dialog().findByText('引用到收集箱'))
  await screen.findByText('已引用到收集箱')
  expect(send).toHaveBeenCalledWith('hub_inbox_edit', expect.objectContaining({
    input: { op: 'source', selections: [{ spaceId: 's', projectId: 'p', folderId: 'f1', stableId: 'obj-f1',
      kind: 'file', catalogRevision: 'c1' }] },
    guard: expect.objectContaining({ spaceId: 's', expectedRevision: 1 }),
  }))
  expect(send.mock.calls.some(([cmd]) => cmd.includes('move'))).toBe(false)
})
it('解析回执指向另一同名对象时拒绝打开，并清空结果', async () => {
  await start()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => cmd === 'hub_search_resolve' ? hit('乙') : original(cmd, args))
  type('正文')
  fireEvent.click((await dialog().findAllByText('同名页面'))[0]!)
  await dialog().findByText('结果已失效或暂不可用')
  expect(dialog().queryByText('同名页面')).toBeNull()
  expect(screen.queryByDisplayValue('乙的全部内容')).toBeNull()
})
it('主动取消读取，撤权关闭并销毁查询，迟到结果不能在重开时出现', async () => {
  await start()
  let release!: () => void
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => cmd === 'hub_search' ? new Promise(resolve => {
    release = () => resolve(results((args as {query:{jobId:string}}).query.jobId))
  }) : original(cmd, args))
  type('不应残留的查询')
  await waitFor(() => expect(release).toBeTypeOf('function'))
  fireEvent.click(dialog().getByText('取消检索'))
  expect(dialog().getByText('检索已取消')).toBeTruthy()
  expect(send).toHaveBeenCalledWith('hub_search_cancel', expect.objectContaining({ jobId: expect.any(String) }))
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')); release() })
  expect(screen.queryByRole('dialog', { name: '命令面板' })).toBeNull()
  fireEvent.keyDown(window, { metaKey: true, key: 'k' })
  expect((input() as HTMLInputElement).value).toBe('')
  expect(dialog().queryByText('同名页面')).toBeNull()
})

it('编辑未保存知识页时允许返回检索，取消离开保留草稿，明确离开只打开另一个 ID', async () => {
  await start('organize')
  type('正文')
  fireEvent.click((await dialog().findAllByText('同名页面'))[0]!)
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_upsert') throw { code: 'STORAGE_ERROR' }
    return original(cmd, args)
  })
  const editor = await screen.findByDisplayValue('甲的全部内容')
  fireEvent.change(editor, { target: { value: '正在写甲，不能刷入乙' } })
  fireEvent.click(screen.getByLabelText('返回检索结果'))
  fireEvent.blur(editor, { relatedTarget: input() })
  fireEvent.click((await dialog().findAllByText('同名页面'))[1]!)
  fireEvent.click(await dialog().findByText('取消离开'))
  expect(screen.getByDisplayValue('正在写甲，不能刷入乙')).toBeTruthy()
  fireEvent.keyDown(window, { metaKey: true, key: 'k' })
  fireEvent.click((await dialog().findAllByText('同名页面'))[1]!)
  fireEvent.click(dialog().getByText('继续离开'))
  expect(await screen.findByDisplayValue('乙的全部内容')).toBeTruthy()
  const writes = send.mock.calls.filter(([cmd]) => cmd === 'hub_knowledge_upsert')
  expect(writes).toHaveLength(1)
  expect(writes[0]?.[1]).toMatchObject({ input: { id: '甲', content: '正在写甲，不能刷入乙' } })
})

it('待办快速输入尚未提交，命令跳转可返回继续编辑', async () => {
  await start('organize')
  fireEvent.change(dialog().getByLabelText('检索范围'), { target: { value: 'commands' } })
  type('快速添加待办')
  fireEvent.click(dialog().getByText('快速添加待办'))
  fireEvent.change(await screen.findByPlaceholderText('添加待办，按 Enter 保存…'), { target: { value: '未完成的快速输入' } })
  fireEvent.keyDown(window, { ctrlKey: true, key: 'k' })
  type('设置')
  fireEvent.click(dialog().getByText('设置'))
  fireEvent.click(dialog().getByText('取消离开'))
  expect(screen.getByDisplayValue('未完成的快速输入')).toBeTruthy()
})

it('跨窗暂停立即清除命中、预览和计数；恢复通知本身不展示旧结果，用户主动重查', async () => {
  await start()
  type('正文')
  await dialog().findByText('匹配 2 项')
  expect(dialog().getByLabelText('结果预览').textContent).toContain('甲的全部内容')
  const invalidate = () => act(() => { window.dispatchEvent(new Event('folderweave-search')) })
  invalidate()
  expect(dialog().queryByLabelText('结果预览')).toBeNull()
  expect(dialog().queryByText('匹配 2 项')).toBeNull()
  expect(dialog().queryByText('同名页面')).toBeNull()
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_search_cancel')).toHaveLength(1)
  invalidate()
  expect(dialog().queryByText('同名页面')).toBeNull()
  fireEvent.click(dialog().getByText('重新检索'))
  await dialog().findByText('匹配 2 项')
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_search')).toHaveLength(2)
})

it.each(['hub_search', 'hub_search_resolve'])('暂停后拒绝迟到的 %s 回执', async delayed => {
  await start()
  let finish!: () => void
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => cmd === delayed ? new Promise(resolve => {
    finish = () => resolve(original(cmd, args))
  }) : original(cmd, args))
  type('正文')
  if (delayed === 'hub_search_resolve') fireEvent.click((await dialog().findAllByText('同名页面'))[0]!)
  await waitFor(() => expect(finish).toBeTypeOf('function'))
  await act(async () => { window.dispatchEvent(new Event('folderweave-search')); finish() })
  expect(dialog().queryByText('同名页面')).toBeNull()
  expect(dialog().queryByLabelText('结果预览')).toBeNull()
  expect(screen.queryByDisplayValue('甲的全部内容')).toBeNull()
})

it('暂停期间清掉检索返回记号，保留用户在知识页的未保存输入', async () => {
  await start('organize')
  type('正文')
  fireEvent.click((await dialog().findAllByText('同名页面'))[0]!)
  const editor = await screen.findByDisplayValue('甲的全部内容')
  fireEvent.change(editor, { target: { value: '正在填写' } })
  act(() => { window.dispatchEvent(new Event('folderweave-search')) })
  expect(screen.queryByLabelText('返回检索结果')).toBeNull()
  expect(screen.getByDisplayValue('正在填写')).toBeTruthy()
})

async function locateFromPalette<T extends { title: string }>(row: T) {
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_search') return { ...results((args as { query: { jobId: string } }).query.jobId), total: 1, hits: [row] }
    if (cmd === 'hub_search_resolve') return row
    return original(cmd, args)
  })
  fireEvent.keyDown(window, { metaKey: true, key: 'k' })
  type(row.title)
  fireEvent.click(await dialog().findByText('定位到画布'))
  await screen.findByLabelText('返回检索结果')
}

it('统一检索按关系 ID 补读折叠且超出首屏的文件端点，跨窗暂停撤下临时路径', async () => {
  const { mount } = buried()
  await mount('readOnly')
  await locateFromPalette({ ...hit('link-depth'), projectId: 'p', kind: 'link', title: '同号审校' })
  await waitFor(() => expect(document.querySelector('[data-find-current]')?.getAttribute('data-relation-id')).toBe('link-depth'))
  expect(screen.getAllByTitle('归档.txt').length).toBeGreaterThan(0)
  act(() => { window.dispatchEvent(new Event('folderweave-search')) })
  expect(document.querySelector('[data-find-current]')).toBeNull()
  expect(screen.queryByTitle('归档.txt')).toBeNull()
})

it.each([true, false])('引用卡只能定位已核实的原件，身份有歧义=%s', async ambiguous => {
  const { mount, meta, controls } = fixture()
  controls.ambiguous = ambiguous
  meta().freeCards.push({ id: 'read', kind: 'reference', title: '', content: '', color: '', createdAt: 2, x: 32, y: 50,
    topicKey: 'topic:交付', reference: { spaceId: 's', projectId: 'p', folderId: 'f1', kind: 'file', stableId: 'obj-f1' } })
  await mount('readOnly')
  await locateFromPalette({ ...hit('read'), projectId: 'p', kind: 'card', title: '合同.txt' })
  if (ambiguous) {
    expect(document.querySelector('[data-find-current]')).toBeNull()
    expect(document.querySelector('[data-inbox-focused]')).toBeNull()
  } else {
    await waitFor(() => expect(document.querySelector('[data-find-current]')?.getAttribute('data-canvas-node-key')).toBe('card:read'))
    act(() => { window.dispatchEvent(new Event('folderweave-search')) })
    expect(document.querySelector('[data-find-current]')).toBeNull()
    expect(document.querySelector('[data-inbox-focused]')).toBeNull()
  }
})

it('关联目录备注按根身份定位，暂停后清除检索焦点', async () => {
  const { mount } = fixture()
  await mount('readOnly')
  await locateFromPalette({ ...hit('dir-f2'), projectId: 'p', folderId: 'f2', relPath: [], kind: 'folder',
    source: 'note', title: '根备注', catalogRevision: 'c1' })
  const root = document.querySelector('[data-canvas-node-key="folder:f2"]')!
  await waitFor(() => expect(root.classList.contains('hub-pcanvas-card--focused')).toBe(true))
  expect(send).toHaveBeenCalledWith('hub_target_resolve', expect.objectContaining({ query: expect.objectContaining({
    folderId: 'f2', selector: { by: 'record', stableId: 'dir-f2' },
  }) }))
  act(() => { window.dispatchEvent(new Event('folderweave-search')) })
  expect(root.classList.contains('hub-pcanvas-card--focused')).toBe(false)
})

it('已有引用批次在检索后换件，不能把旧引用定位到同名新件', async () => {
  const { mount, meta, controls } = fixture()
  meta().freeCards.push({ id: 'read', kind: 'reference', title: '', content: '', color: '', createdAt: 2, x: 32, y: 50,
    topicKey: 'topic:交付', reference: { spaceId: 's', projectId: 'p', folderId: 'f1', kind: 'file', stableId: 'obj-f1' } })
  await mount('readOnly')
  await screen.findByText('f1 / 合同.txt')
  controls.ambiguous = true
  await locateFromPalette({ ...hit('read'), projectId: 'p', kind: 'card', title: '合同.txt' })
  await waitFor(() => expect(screen.queryByText('f1 / 合同.txt')).toBeNull())
  expect(document.querySelector('[data-find-current]')).toBeNull()
})

it.each([1, 2])('跨窗暂停回收备注定位补读的临时分支，保留其他根，连续定位 %i 次', async times => {
  const { mount } = buried()
  await mount('readOnly')
  const original = send.getMockImplementation()!
  const relPath = ['分支', '归档.txt']
  send.mockImplementation(async (cmd, args) => cmd === 'hub_target_resolve'
    ? { ...await original(cmd, args) as object, relPath } : original(cmd, args))
  for (let i = 0; i < times; i++) {
    await locateFromPalette({ ...hit('obj-f1'), kind: 'file', folderId: 'f1', relPath, catalogRevision: 'c1',
      projectId: 'p', source: 'note', title: '归档.txt' })
    await waitFor(() => expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve')).toHaveLength(i + 1))
    await screen.findByTitle('归档.txt')
  }
  act(() => { window.dispatchEvent(new Event('folderweave-search')) })
  expect(screen.queryByTitle('归档.txt')).toBeNull()
  expect(screen.queryByTitle('分支')).toBeNull()
  expect(screen.getByTitle('合同.txt')).toBeTruthy()
})

async function editedKnowledge() {
  await start('organize')
  type('正文')
  fireEvent.click((await dialog().findAllByText('同名页面'))[0]!)
  const editor = await screen.findByDisplayValue('甲的全部内容')
  fireEvent.change(editor, { target: { value: '窗口甲的草稿' } })
  const state = await send('hub_state_read', {}) as HubState
  const updated = { ...state, revision: 2, knowledgePages: state.knowledgePages.map(page => page.id !== '甲' ? page :
    { ...page, content: '窗口乙的新正文', updatedAt: 2 }) }
  const original = send.getMockImplementation()!
  const read = vi.fn(async () => updated)
  const controls = { stale: false }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_knowledge_upsert') throw { code: 'STORAGE_ERROR' }
    if (cmd === 'hub_state_read') return read()
    if (cmd === 'hub_search') {
      const { query } = args as { query: { expectedRevision: number; jobId: string } }
      if (query.expectedRevision === 1 && controls.stale) throw { code: 'STALE_REVISION' }
      return { ...results(query.jobId), revision: query.expectedRevision }
    }
    return original(cmd, args)
  })
  return { editor, controls, read, updated }
}

it.each(['STALE_REVISION', 'CHANGED'])('%s 重新检索先保护知识页草稿，取消不读，确认才刷新同页并以新修订检索', async cause => {
  const { editor, controls, read } = await editedKnowledge()
  controls.stale = cause === 'STALE_REVISION'
  async function request() {
    fireEvent.keyDown(window, { metaKey: true, key: 'k' })
    if (cause === 'CHANGED') {
      await dialog().findByText('匹配 2 项')
      act(() => { window.dispatchEvent(new Event('folderweave-search')) })
    }
    fireEvent.click(await dialog().findByText('重新检索'))
  }
  await request()
  expect(read).not.toHaveBeenCalled()
  fireEvent.click(dialog().getByText('取消刷新'))
  expect(screen.getByDisplayValue('窗口甲的草稿')).toBe(editor)
  await request()
  expect(read).not.toHaveBeenCalled()
  fireEvent.click(dialog().getByText('继续刷新'))
  expect(await screen.findByDisplayValue('窗口乙的新正文')).toBeTruthy()
  await dialog().findByText('匹配 2 项')
  expect(read).toHaveBeenCalledTimes(1)
  expect(send).toHaveBeenCalledWith('hub_search', expect.objectContaining({
    query: expect.objectContaining({ expectedRevision: 2, expression: '正文' }),
  }))
})

it('已确认刷新但关闭检索后继续输入，晚到的工作台状态不能覆盖新草稿', async () => {
  const { editor, controls, read, updated } = await editedKnowledge()
  let release!: () => void
  read.mockImplementation(() => new Promise(resolve => { release = () => resolve(updated) }))
  controls.stale = true
  fireEvent.keyDown(window, { metaKey: true, key: 'k' })
  fireEvent.click(await dialog().findByText('重新检索'))
  fireEvent.click(dialog().getByText('继续刷新'))
  await waitFor(() => expect(read).toHaveBeenCalledTimes(1))
  fireEvent.keyDown(window, { key: 'Escape' })
  fireEvent.change(editor, { target: { value: '关闭后继续填写' } })
  await act(async () => release())
  expect(screen.getByDisplayValue('关闭后继续填写')).toBe(editor)
  expect(screen.queryByDisplayValue('窗口乙的新正文')).toBeNull()
})

it('只刷新检索结果不替换工作台状态，保留原草稿且不要求离开', async () => {
  const { editor, read } = await editedKnowledge()
  fireEvent.keyDown(window, { metaKey: true, key: 'k' })
  fireEvent.click(await dialog().findByText('刷新结果'))
  await dialog().findByText('匹配 2 项')
  expect(dialog().queryByRole('alertdialog')).toBeNull()
  expect(screen.getByDisplayValue('窗口甲的草稿')).toBe(editor)
  expect(read).not.toHaveBeenCalled()
})

it('失焦保存失败且刷新也失败后，重试仍要保护原草稿，不自动用旧修订继续检索', async () => {
  const { editor, controls, read } = await editedKnowledge()
  controls.stale = true
  read.mockRejectedValueOnce({ code: 'STORAGE_ERROR' })
  fireEvent.keyDown(window, { metaKey: true, key: 'k' })
  fireEvent.blur(editor, { relatedTarget: input() })
  fireEvent.click(await dialog().findByText('重新检索'))
  fireEvent.click(dialog().getByText('继续刷新'))
  fireEvent.click(await dialog().findByText('重新检索'))
  fireEvent.click(dialog().getByText('取消刷新'))
  expect(screen.getByDisplayValue('窗口甲的草稿')).toBe(editor)
  expect(read).toHaveBeenCalledTimes(1)
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_search')).toHaveLength(2)
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_knowledge_upsert')).toHaveLength(1)
})

it('部分检索零命中只陈述已查范围并提供下一步', async () => {
  await start()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => cmd === 'hub_search'
    ? { ...results((args as {query:{jobId:string}}).query.jobId), hits: [], total: 0, partial: true }
    : original(cmd, args))
  type('不在已查范围的合同')
  expect(await dialog().findByText(/已查范围内未找到/)).toBeTruthy()
  expect(dialog().queryByText('没有匹配的结果')).toBeNull()
})

it('Alt+Enter 只预览所选根下经核实的正文，切换同名项不保留上一个正文', async () => {
  await start()
  const files = ['f1','f2'].map(folderId => ({ ...hit('obj-'+folderId), projectId: 'p', kind: 'file', folderId,
    title: '合同.txt', relPath: ['合同.txt'], catalogRevision: 'c1' }))
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const input = args as {query:{jobId:string};folderId:string;hitId:string;relPath:string[]}
    if (cmd === 'hub_search') return { ...results(input.query.jobId), hits: files }
    if (cmd === 'hub_search_resolve') return files.find(f => f.hitId === input.hitId)
    if (cmd === 'hub_project_file_preview') return {folderId:input.folderId,relPath:input.relPath,text:'内容-'+input.folderId}
    return original(cmd, args)
  })
  type('合同')
  await dialog().findByText('定位到画布')
  fireEvent.keyDown(input(), {key:'Enter',altKey:true})
  await dialog().findByText('内容-f1')
  fireEvent.keyDown(input(), {key:'ArrowDown'})
  expect(dialog().queryByText('内容-f1')).toBeNull()
  fireEvent.keyDown(input(), {key:'Enter',altKey:true})
  await dialog().findByText('内容-f2')
  fireEvent.keyDown(input(), {key:'Escape'})
  expect(dialog().queryByText('内容-f2')).toBeNull()
})
