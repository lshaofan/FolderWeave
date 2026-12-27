// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState } from '../../bridge/hub'
import { fixture, click, send } from '../canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const panel = () => within(screen.getByRole('complementary', { name: '跨项目收集箱' }))
const open = async () => {
  click('跨项目收集箱')
  await panel().findByText('待整理')
}
const writes = () => send.mock.calls.filter(([cmd]) => cmd === 'hub_inbox_edit' || cmd === 'hub_inbox_watch')
const source = (id: string) => ({
  id, state: 'pending', format: 'file', label: '合同.txt', addedAt: 12, sourceProjectId: 'p', sourceFolderId: id,
  relPath: ['合同.txt'], catalogRevision: 'c1', unavailable: null, eligibleProjectIds: ['p'],
  suggestions: [{ projectId: 'p', reasons: ['sourceProject', 'projectCode'] }], placed: null,
})
async function setup(items: unknown[] = []) {
  const data = fixture()
  const state = await send('hub_state_read', {}) as HubState
  data.meta().freeCards.push({ kind: 'topic', title: '归档主题', content: '', color: '', id: 't', x: 50, y: 100, createdAt: 1 })
  const original = send.getMockImplementation()!
  const controls = { items, state, error: '' }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_state_read' || cmd === 'hub_project_touch') return controls.state
    if (cmd === 'hub_inbox_read') return { spaceId: 's', revision: controls.state.revision, items: controls.items, watching: [] }
    if (cmd === 'hub_inbox_edit' || cmd === 'hub_inbox_watch') {
      if (controls.error) throw { code: controls.error }
      controls.state = { ...controls.state, revision: controls.state.revision + 1 }
      return controls.state
    }
    return original(cmd, args)
  })
  return { ...data, controls }
}

it('右键同名合同通过稳定身份核对后单次写入，不再写项目内纯名称', async () => {
  const { mount } = await setup()
  const files = await mount()
  expect(writes()).toHaveLength(0)
  fireEvent.keyDown(files[1]!, { key: 'r' })
  fireEvent.click(screen.getByRole('menuitem', { name: '收集箱' }))
  const confirm = await panel().findByRole('button', { name: '确认收集' })
  expect(writes()).toHaveLength(0)
  expect(panel().getByText(/f2.*合同.txt/)).toBeTruthy()
  await act(async () => { fireEvent.click(confirm) })
  expect(writes()).toEqual([['hub_inbox_edit', { version: 1, session: 'session', guard: {
    expectedRevision: 1, spaceId: 's', operationId: expect.any(String),
  }, input: { op: 'source', selections: [
    { spaceId: 's', projectId: 'p', folderId: 'f2', kind: 'file', stableId: 'obj-f2', catalogRevision: 'c1' },
  ] } }]])
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_project_update')).toBe(false)
})

it('收集列表带来源及推荐原因，批量确认提交目录修订，取消不写', async () => {
  const { mount } = await setup([source('f1'), source('f2')])
  await mount()
  await open()
  expect(await panel().findAllByText(/项目编号/)).toHaveLength(2)
  const boxes = panel().getAllByRole('checkbox')
  expect(boxes).toHaveLength(2)
  boxes.forEach(b => fireEvent.click(b))
  fireEvent.change(panel().getByLabelText('目标主题'), { target: { value: 'card:t' } })
  click('核对归类')
  click('取消归类')
  expect(writes()).toHaveLength(0)
  click('核对归类')
  await act(async () => { click('确认引用') })
  expect(writes()[0]?.[1]).toMatchObject({ input: { op: 'reference', projectId: 'p', topicKey: 'card:t',
    items: [{ id: 'f1', catalogRevision: 'c1' }, { id: 'f2', catalogRevision: 'c1' }] } })
})

const inboxElement = () => screen.getByRole('complementary', { name: '跨项目收集箱' })
const choose = (name: string, value: string) => fireEvent.change(panel().getByLabelText(name), { target: { value } })

it('监听默认关，仅在明确选择后提交。入箱通知更新并保留草稿，忽略和恢复分开保存', async () => {
  const { mount, controls } = await setup()
  await mount()
  await open()
  expect(writes()).toHaveLength(0)
  click('输入或粘贴')
  choose('收集内容', '未发出的手工草稿')
  choose('监听目录', 'f1')
  await act(async () => { click('启用监听') })
  expect(writes()[0]).toMatchObject(['hub_inbox_watch', { projectId: 'p', folderId: 'f1', enabled: true,
    guard: { expectedRevision: 1, operationId: expect.any(String) } }])
  controls.items = [source('f1')]
  controls.state = { ...controls.state, revision: 3 }
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-inbox-changed')) })
  expect((panel().getByLabelText('收集内容') as HTMLTextAreaElement).value).toBe('未发出的手工草稿')
  fireEvent.click(await panel().findByRole('checkbox'))
  controls.items = [{ ...source('f1'), state: 'ignored' }]
  await act(async () => { click('忽略') })
  expect(writes()[1]?.[1]).toMatchObject({ input: { op: 'ignore', ids: ['f1'] }, guard: { expectedRevision: 3 } })
  click('已忽略')
  fireEvent.click(await panel().findByRole('checkbox'))
  await act(async () => { click('恢复') })
  expect(writes()[2]?.[1]).toMatchObject({ input: { op: 'restore', ids: ['f1'] }, guard: { expectedRevision: 4 } })
})

it('外部文件和伪造拖拽数据不猜身份，需手动选择授权目录并核对相对路径', async () => {
  const { mount } = await setup()
  await mount()
  await open()
  fireEvent.drop(inboxElement(), { dataTransfer: { files: [new File(['x'], '合同.txt')],
    types: ['Files'], getData: () => '[{"name":"合同.txt","folderId":"f1"}]' } })
  expect(writes()).toHaveLength(0)
  expect(send.mock.calls.some(([name]) => name === 'hub_target_resolve')).toBe(false)
  choose('来源目录', 'f1')
  for (const invalid of ['/合同.txt', '../合同.txt', 'C:\\合同.txt', '']) {
    choose('相对路径', invalid)
    expect((panel().getByRole('button', { name: '核对原件' }) as HTMLButtonElement).disabled).toBe(true)
  }
  choose('相对路径', '合同.txt')
  await act(async () => { click('核对原件') })
  expect(panel().getByText(/f1.*合同.txt/)).toBeTruthy()
  click('取消收集')
  expect(writes()).toHaveLength(0)
})

it('粘贴网址和图片只保存在草稿，确认后仅提交纯内容，不写画布或读剪贴板历史', async () => {
  const { mount } = await setup()
  await mount()
  await open()
  fireEvent.paste(inboxElement(), { clipboardData: { files: [], getData: () => 'https://example.test/draft' } })
  expect(writes()).toHaveLength(0)
  await act(async () => { click('保存到收集箱') })
  expect(writes()[0]?.[1]).toMatchObject({ input: { op: 'capture', format: 'link', content: 'https://example.test/draft' } })
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a/X8AAAAASUVORK5CYII='
  const file = new File([Uint8Array.from(atob(png), c => c.charCodeAt(0))], '图.png', { type: 'image/png' })
  vi.stubGlobal('Image', class { naturalWidth = 1; naturalHeight = 1; decode = async () => {} })
  try {
    fireEvent.paste(inboxElement(), { clipboardData: { files: [file], getData: () => '' } })
    await panel().findByRole('img', { name: '待收集图片' })
    expect(writes()).toHaveLength(1)
    await act(async () => { click('保存到收集箱') })
    expect(writes()[1]?.[1]).toMatchObject({ input: { op: 'capture', format: 'png', content: png } })
    expect(send.mock.calls.some(([cmd]) => cmd === 'hub_project_canvas_meta_save')).toBe(false)
  } finally { vi.unstubAllGlobals() }
})

it('收集箱拖入主题先确认，原件不可用、无权限或完全只读不能归类', async () => {
  const { mount } = await setup([source('f1'), { ...source('f2'), unavailable: 'NOT_FOUND', relPath: null,
    label: '', catalogRevision: null, suggestions: [], eligibleProjectIds: [] }])
  await mount()
  await open()
  const dataTransfer = { setData: vi.fn(), dropEffect: '', effectAllowed: '' }
  const line = (await panel().findByText(/f1.*合同.txt/)).closest('li')!
  const card = document.querySelector('[data-canvas-node-key="card:t"]')!
  fireEvent.dragStart(line, { dataTransfer })
  fireEvent.dragOver(card, { dataTransfer })
  fireEvent.drop(card, { dataTransfer })
  fireEvent.dragEnd(line)
  expect(writes()).toHaveLength(0)
  expect(panel().getByRole('button', { name: '确认引用' })).toBeTruthy()
  click('取消归类')
  fireEvent.click(panel().getByRole('checkbox', { name: '来源失联' }))
  expect((panel().getByRole('button', { name: '核对归类' }) as HTMLButtonElement).disabled).toBe(true)
  expect(inboxElement().innerHTML).not.toContain('f2 / 合同.txt')
})

it('只读显示来源摘要，禁用粘贴、监听和归类', async () => {
  const { mount } = await setup([source('f1')])
  await mount('readOnly')
  await open()
  expect(await panel().findByText(/f1.*合同.txt/)).toBeTruthy()
  expect(panel().queryByRole('checkbox')).toBeNull()
  expect(panel().queryByText('启用监听')).toBeNull()
  fireEvent.paste(inboxElement(), { clipboardData: { files: [], getData: () => '不能导入' } })
  expect(inboxElement().innerHTML).not.toContain('不能导入')
  expect(writes()).toHaveLength(0)
})

it('切换授权立即移除列表和待确认来源，迟到回包不复活旧名', async () => {
  const { mount, controls } = await setup([source('f2')])
  const files = await mount()
  await open()
  await panel().findByText(/f2.*合同.txt/)
  const original = send.getMockImplementation()!
  let release!: () => void
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_target_resolve') return new Promise(resolve => { release = () => resolve(original(cmd, args)) })
    return original(cmd, args)
  })
  fireEvent.keyDown(files[1]!, { key: 'r' })
  fireEvent.click(screen.getByRole('menuitem', { name: '收集箱' }))
  controls.items = []
  controls.state = { ...controls.state, revision: 2 }
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await act(async () => { release() })
  expect(inboxElement().innerHTML).not.toContain('合同.txt')
  expect(panel().queryByText('确认收集')).toBeNull()
  expect(writes()).toHaveLength(0)
})

it('监听开关提交并重读后仍展开，能直接按新修订停止', async () => {
  const { mount } = await setup()
  const original = send.getMockImplementation()!
  let watching: { projectId: string; folderId: string }[] = []
  send.mockImplementation(async (cmd, args) => {
    const result = await original(cmd, args)
    if (cmd === 'hub_inbox_watch') watching = (args as { enabled: boolean }).enabled ? [{ projectId: 'p', folderId: 'f1' }] : []
    return cmd === 'hub_inbox_read' ? { ...(result as object), watching } : result
  })
  await mount()
  await open()
  fireEvent.click(await panel().findByText(/目录监听/))
  choose('监听目录', 'f1')
  await act(async () => { click('启用监听') })
  expect(panel().getByText(/目录监听/).closest('details')!.open).toBe(true)
  await act(async () => { click('停止监听') })
  expect(writes()[1]?.[1]).toMatchObject({ projectId: 'p', folderId: 'f1', enabled: false, guard: { expectedRevision: 2 } })
})

it('键盘 R 忽略聚焦到画布外节点排队的滚动回执，真正再次滚动仍关闭', async () => {
  const { mount } = await setup()
  const [file] = await mount()
  const stage = file!.closest<HTMLElement>('.hub-pcanvas-stage')!
  stage.scrollLeft = 520
  file!.focus()
  fireEvent.keyDown(file!, { key: 'r' })
  fireEvent.scroll(stage)
  expect(screen.queryByRole('menuitem', { name: '收集箱' })).toBeTruthy()
  stage.scrollLeft += 15
  fireEvent.scroll(stage)
  expect(screen.queryByRole('menu')).toBeNull()
})

it('拖动过程中换件时使用最初选中的身份，不能重新按同名原件收集', async () => {
  const { mount } = await setup()
  const [file] = await mount()
  const transfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '', files: [] }
  await act(async () => { fireEvent.dragStart(file!, { dataTransfer: transfer }) })
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const result = await original(cmd, args)
    return cmd === 'hub_target_resolve' ? { ...(result as object), stableId: 'replacement' } : result
  })
  await act(async () => { fireEvent.drop(document.querySelector('.hub-pcanvas-inbox-drop')!, { dataTransfer: transfer }) })
  await act(async () => { click('确认收集') })
  expect(writes()[0]?.[1]).toMatchObject({ input: { op: 'source', selections: [{ stableId: 'obj-f1' }] } })
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve')).toHaveLength(1)
})

it('新资料抵达保留手工相对路径和输入格式，撤权后清空来源票据', async () => {
  const { mount, controls } = await setup()
  await mount()
  await open()
  click('选择来源')
  choose('来源目录', 'f1')
  choose('来源类型', 'folder')
  choose('相对路径', '设计/外发')
  controls.state = { ...controls.state, revision: 2 }
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-inbox-changed')) })
  expect((panel().getByLabelText('来源类型') as HTMLSelectElement).value).toBe('folder')
  expect((panel().getByLabelText('相对路径') as HTMLInputElement).value).toBe('设计/外发')
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect((panel().getByLabelText('来源目录') as HTMLSelectElement).value).toBe('')
  expect((panel().getByLabelText('相对路径') as HTMLInputElement).value).toBe('')
})

it('跨项目仅允许已授权的目的地，按已提交卡片定位并聚焦，不额外写最近访问', async () => {
  const { mount, controls } = await setup([{ ...source('f1'), eligibleProjectIds: ['target'] }])
  const destination = structuredClone(controls.state.projects[0]!)
  destination.id = 'target'
  destination.name = '授权项目'
  destination.folders = []
  controls.state.projects.push(destination)
  await mount()
  await open()
  fireEvent.click(await panel().findByRole('checkbox'))
  expect((panel().getByRole('button', { name: '核对归类' }) as HTMLButtonElement).disabled).toBe(true)
  choose('目标项目', 'target')
  choose('目标主题', 'card:t')
  click('核对归类')
  controls.items = [{ ...source('f1'), state: 'classified', placed: { cardId: 'new-card', topicKey: 'card:t', projectId: 'target' } }]
  destination.canvasMeta!.freeCards.push({ id: 'new-card', kind: 'text', content: '准确回跳', color: '', title: '', x: 0, y: 0, createdAt: 1 })
  await act(async () => { click('确认引用') })
  expect(writes()[0]?.[1]).toMatchObject({ input: { op: 'reference', projectId: 'target', topicKey: 'card:t' } })
  fireEvent.click(await panel().findByRole('button', { name: /定位到画布/ }))
  await waitFor(() => expect(document.activeElement?.getAttribute('data-canvas-node-key')).toBe('card:new-card'))
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_project_touch')).toHaveLength(1)
})

it.each(['', '原始纯文本'])('HTML 与纯文本“%s”同时输入时优先保留安全标记，资源与脚本不进入草稿或写入', async plain => {
  const { mount } = await setup()
  await mount()
  await open()
  click('输入或粘贴')
  const html = '<ul><li><strong>资料乙</strong><em>强调</em><del>过期</del>' +
    '<a href="https://example.test/doc">文件</a></li></ul>' +
    '<script>evil()</script><img src="https://offline.invalid/f.png"><iframe src="https://offline.invalid/"></iframe>'
  const data: Record<string, string> = { 'text/plain': plain, 'text/html': html }
  const field = panel().getByLabelText('收集内容') as HTMLTextAreaElement
  fireEvent.paste(field, { clipboardData: { files: [], getData: (type: string) => data[type] ?? '' } })
  const content = '- **资料乙**_强调_~~过期~~[文件](https://example.test/doc)'
  expect(field.value).toBe(content)
  expect(inboxElement().querySelector('img, iframe, script, a')).toBeNull()
  expect(writes()).toHaveLength(0)
  await act(async () => { click('保存到收集箱') })
  expect(writes()[0]?.[1]).toMatchObject({ input: { op: 'capture', format: 'rich', content } })
})

it('HTML 代码保留缩进和换行，二次粘贴只替换选择范围', async () => {
  const { mount } = await setup()
  await mount()
  await open()
  click('输入或粘贴')
  const field = panel().getByLabelText('收集内容') as HTMLTextAreaElement
  const paste = (html: string) => fireEvent.paste(field, { clipboardData: {
    files: [], getData: (type: string) => type === 'text/html' ? html : '',
  } })
  paste('<pre><code>fn example() {\n  first();\n}</code></pre>')
  expect(field.value).toBe('fn example() {\n  first();\n}')
  const index = field.value.indexOf('first')
  field.setSelectionRange(index, index + 5)
  paste('<code>second</code>')
  expect(field.value).toBe('fn example() {\n  second();\n}')
  await act(async () => { click('保存到收集箱') })
  expect(writes()[0]?.[1]).toMatchObject({ input: { op: 'capture', format: 'code', content: 'fn example() {\n  second();\n}' } })
})

it('超过两千条旧档仍可按修订翻页并停止已有监听，收集草稿不中断', async () => {
  const { mount } = await setup()
  const original = send.getMockImplementation()!
  const first = Array.from({ length: 2000 }, (_, i) => ({ ...source('old-' + i), state: 'ignored', format: 'text',
    sourceFolderId: null, relPath: null, catalogRevision: null, label: '旧记录' + i }))
  send.mockImplementation(async (cmd, args) => {
    const result = await original(cmd, args)
    if (cmd !== 'hub_inbox_read') return result
    const query = (args as { query: { offset?: number } }).query
    return { ...(result as object), total: 2001, items: query.offset === 2000 ? [source('f1')] : first,
      watching: [{ projectId: 'p', folderId: 'f1' }] }
  })
  await mount()
  await open()
  click('输入或粘贴')
  choose('收集内容', '草稿')
  fireEvent.click(await panel().findByText(/目录监听/))
  await act(async () => { click('下一页') })
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_inbox_read').at(-1)?.[1])
    .toMatchObject({ query: { spaceId: 's', expectedRevision: 1, offset: 2000 } })
  expect(panel().getByText(/f1.*合同.txt/)).toBeTruthy()
  expect((panel().getByLabelText('收集内容') as HTMLTextAreaElement).value).toBe('草稿')
  await act(async () => { click('停止监听') })
  expect(writes()[0]?.[1]).toMatchObject({ projectId: 'p', folderId: 'f1', enabled: false })
})

it('读取次页失败仍可停止同一修订下已知的监听，不保留上一页内容', async () => {
  const { mount } = await setup()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_inbox_read') return original(cmd, args)
    const query = (args as { query: { offset?: number; expectedRevision: number } }).query
    if (query.offset) throw { code: 'INBOX_LIMIT' }
    return { spaceId: 's', revision: query.expectedRevision, total: 2001, items: [source('f1')],
      watching: [{ projectId: 'p', folderId: 'f1' }] }
  })
  await mount()
  await open()
  fireEvent.click(await panel().findByText(/目录监听/))
  await act(async () => { click('下一页') })
  expect(panel().queryByText(/合同.txt/)).toBeNull()
  expect(panel().getByRole('alert')).toBeTruthy()
  await act(async () => { click('停止监听') })
  expect(writes()[0]?.[1]).toMatchObject({ projectId: 'p', folderId: 'f1', enabled: false, guard: { expectedRevision: 1 } })
})

it('完整管理跨项目收件指定授权根预演，落盘归类没有画布目标时安全显示', async () => {
  const { mount, controls } = await setup([source('f1'), { ...source('f2'), state: 'classified' }])
  const project = controls.state.projects[0]!
  controls.state.projects.push({ ...project, id: 'other', name: '归档项目',
    folders: [{ ...project.folders[0]!, id: 'archive', name: '存档', displayPath: '/存档' }] })
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const { query } = args as {query: {projectId: string}}
    if (cmd === 'hub_target_resolve' && query.projectId === 'other') return {
      spaceId: 's', projectId: 'other', folderId: 'archive', kind: 'folder', stableId: 'root',
      relPath: [], revision: 1, catalogRevision: 'dest',
    }
    if (cmd === 'hub_transfer_preview') throw { code: 'RESCAN_REQUIRED' }
    return original(cmd, args)
  })
  await mount('manage')
  await open()
  click('已归类')
  expect(await panel().findByText('已通过文件操作归类')).toBeTruthy()
  expect(panel().queryByText(/定位到画布/)).toBeNull()
  click('待整理')
  fireEvent.click(await panel().findByRole('checkbox'))
  click('复制或移动原件')
  fireEvent.change(screen.getByLabelText('目标目录'), { target: { value: JSON.stringify(['other','archive']) } })
  click('预演复制')
  expect(await screen.findByText(/重新预演/)).toBeTruthy()
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_transfer_preview')?.[1]).toMatchObject({query:{
    action:'copy', sources:[{ projectId:'p',folderId:'f1',relPath:['合同.txt'],inboxId:'f1',catalogRevision:'c1' }],
    destination:{projectId:'other',folderId:'archive',relPath:[],catalogRevision:'dest'},
  }})
  expect(writes()).toHaveLength(0)
})
