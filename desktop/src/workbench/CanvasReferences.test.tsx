// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, click, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })

function setup() {
  const data = fixture()
  for (const name of ['交付', '审计']) {
    data.meta().topics.push({ id: name, name, color: '#624289', itemKeys: [] })
    data.meta().freeCards.push({ id: name, kind: 'topic', title: name, color: '#624289', content: '', x: 80, y: 60, createdAt: 100 })
  }
  return data
}

async function drop(source: Element, topic: string) {
  const dest = document.querySelector('[data-canvas-node-key="card:' + topic + '"]')!
  const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  fireEvent.dragStart(source, { dataTransfer })
  fireEvent.dragOver(dest, { dataTransfer })
  expect(dataTransfer.dropEffect).toBe('link')
  expect(dest.textContent).toContain('添加引用')
  await act(async () => {
    fireEvent.drop(dest, { dataTransfer })
    fireEvent.dragEnd(source)
  })
}

it('整理模式拖同一原件到两个主题，改名跟随，移除与撤销只操作引用快照', async () => {
  const { mount, meta, writes, controls } = setup()
  const [source] = await mount()
  await drop(source!, '交付')
  await drop(source!, '审计')
  const cards = meta().freeCards.slice(2)
  expect(cards.map(c => c.topicKey)).toEqual(['card:交付', 'card:审计'])
  expect(new Set(cards.map(c => c.id)).size).toBe(2)
  expect(writes[0]?.freeCards[2]).toMatchObject({ kind: 'reference', title: '', content: '',
    reference: { spaceId: 's', projectId: 'p', folderId: 'f1', stableId: 'obj-f1', kind: 'file', catalogRevision: 'c1' } })
  expect(writes[1]?.freeCards[3]?.reference).toEqual({ ...cards[0]!.reference, catalogRevision: 'c2' })
  expect(JSON.stringify(writes)).not.toContain('合同.txt')
  controls.fileName = '已签字.txt'
  await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
  await waitFor(() => expect(screen.getAllByText('f1 / 已签字.txt')).toHaveLength(2))
  await act(async () => { fireEvent.click(screen.getAllByLabelText('移除引用')[0]!) })
  expect(meta().freeCards.slice(2)).toEqual([cards[1]])
  await act(async () => { click('撤销画布操作') })
  expect(writes.at(-1)?.freeCards.slice(2)).toEqual(cards)
  expect(send.mock.calls.some(([name]) => /move_item|trash_item|copy_item/.test(name))).toBe(false)
})

it('根目录引用按需逐级展开，撤权后停止展开并丢弃晚到的名称', async () => {
  const { mount, controls, meta } = setup()
  await mount()
  await drop(document.querySelector('.hub-pcanvas-folder-toggle')!, '交付')
  expect(meta().freeCards[2]?.reference?.stableId).toBe('dir-f1')
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_reference_entries')).toBe(false)
  const original = send.getMockImplementation()!
  let release!: (value: unknown) => void
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_reference_entries') return original(cmd, args)
    const { query } = args as { query: { relPath: string[]; cardId: string } }
    const result = { folderId: 'f1', cardId: query.cardId, revision: 2, catalogRevision: 'c2', relPath: query.relPath,
      totalCount: 1, truncated: false, hasUnverified: false, entries: [{ kind: 'folder', name: '内部档案', relPath: ['内部档案'] }] }
    if (!query.relPath.length) return result
    return new Promise(resolve => { release = () => resolve({ ...result, entries: [
      { kind: 'file', name: '保密合同', relPath: ['内部档案', '保密合同'] },
    ] }) })
  })
  await act(async () => { click('展开引用目录') })
  click('内部档案')
  expect(send.mock.calls.at(-1)).toEqual(['hub_reference_entries', {
    session: 'session', version: 1, query: { spaceId: 's', projectId: 'p', cardId: meta().freeCards[2]!.id,
      expectedRevision: 2, relPath: ['内部档案'], showHidden: false },
  }])
  controls.deny = 'f1'
  await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
  await act(async () => { release(null) })
  expect(document.body.innerHTML).not.toMatch(/内部档案|保密合同/)
  expect(screen.queryByText('展开引用目录')).toBeNull()
  expect(screen.getByText('原件暂不可用')).toBeTruthy()
  expect(meta().freeCards[2]?.reference?.stableId).toBe('dir-f1')
})

it('歧义不自动改接，用户核对另一根的候选后才提交五字段旧身份和新目录修订', async () => {
  const { mount, controls, meta, writes } = setup()
  const [source] = await mount()
  controls.ambiguous = true
  await drop(source!, '交付')
  expect(await screen.findByText('原件有多个候选')).toBeTruthy()
  const prior = meta().freeCards[2]!.reference
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_reference_candidates') return original(cmd, args)
    const { query } = args as { query: { folderId: string; cardId: string } }
    return { ...query, kind: 'file', revision: 2, catalogRevision: 'c2', truncated: false,
      items: [{ stableId: query.folderId === 'f1' ? 'another' : 'obj-f2', relPath: ['核对', '交付.txt'], size: 99, modifiedMs: 1000, review: true }] }
  })
  await act(async () => { click('改接引用') })
  await act(async () => { fireEvent.change(screen.getByLabelText('候选目录'), { target: { value: 'f2' } }) })
  fireEvent.click(await screen.findByText('核对 / 交付.txt'))
  expect(screen.getByText(/99 B/)).toBeTruthy()
  expect(writes).toHaveLength(1)
  expect(screen.getByPlaceholderText('按名称或相对路径查找')).toBeTruthy()
  fireEvent.change(screen.getByLabelText('候选名称'), { target: { value: '核对/交付' } })
  expect((screen.getByRole('button', { name: '确认改接' }) as HTMLButtonElement).disabled).toBe(true)
  expect(screen.queryByText('核对 / 交付.txt')).toBeNull()
  await act(async () => { click('查找') })
  expect(send.mock.calls.at(-1)?.[1]).toMatchObject({ query: { folderId: 'f2', name: '核对/交付' } })
  expect((screen.getByRole('button', { name: '确认改接' }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.click(await screen.findByText('核对 / 交付.txt'))
  controls.ambiguous = false
  await act(async () => { click('确认改接') })
  expect(writes[1]!.freeCards[2]).toMatchObject({ reconnectFrom: prior, reference: {
    spaceId: 's', projectId: 'p', folderId: 'f2', stableId: 'obj-f2', kind: 'file', catalogRevision: 'c2',
  } })
  expect(JSON.stringify(writes)).not.toContain('交付.txt')
  expect(await screen.findByText('f2 / 合同.txt')).toBeTruthy()
  await act(async () => { click('撤销画布操作') })
  expect(writes.at(-1)!.freeCards[2]!.reference).toEqual(prior)
  expect(writes.at(-1)!.freeCards[2]!.reconnectFrom).toBeUndefined()
})

it('文件和整目录的键盘与右键入口均写稳定引用，旧拉出卡片保持原状', async () => {
  const { mount, meta } = setup()
  const old = { id: 'old', kind: 'pulled' as const, title: '旧档', content: '', color: '', createdAt: 1,
    x: 99, y: 150, refFolderId: 'f1', refRelPath: ['旧档'] }
  meta().freeCards.push(old)
  const [file] = await mount()
  fireEvent.keyDown(file!, { key: 'r' })
  expect(document.activeElement?.getAttribute('role')).toBe('menuitem')
  await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: '交付' })) })
  fireEvent.contextMenu(document.querySelectorAll('.hub-pcanvas-folder-toggle')[1]!)
  fireEvent.click(screen.getByRole('menuitem', { name: /添加引用到主题/ }))
  await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: '审计' })) })
  expect(meta().freeCards[2]).toEqual(old)
  expect(meta().freeCards[3]).toMatchObject({ topicKey: 'topic:交付', reference: { stableId: 'obj-f1' } })
  expect(meta().freeCards[4]).toMatchObject({ topicKey: 'topic:审计', reference: { stableId: 'dir-f2' } })
})

it('只读模式不允许拖放、改接、移除或快捷键新增引用', async () => {
  const { mount, meta, writes } = setup()
  meta().freeCards.push({ id: 'read', kind: 'reference', title: '', content: '', color: '', createdAt: 2, x: 32, y: 50,
    topicKey: 'topic:交付', reference: { spaceId: 's', projectId: 'p', folderId: 'f1', kind: 'file', stableId: 'obj-f1' } })
  const [file] = await mount('readOnly')
  expect(await screen.findByText('f1 / 合同.txt')).toBeTruthy()
  expect(file!.draggable).toBe(false)
  fireEvent.keyDown(file!, { key: 'r' })
  expect(screen.queryByRole('menu')).toBeNull()
  expect(screen.queryByText('改接引用')).toBeNull()
  expect(screen.queryByLabelText('移除引用')).toBeNull()
  expect(writes).toHaveLength(0)
})

it('切换候选根丢弃迟到回执，刷新撤权后清空候选、选中和操作', async () => {
  const { mount, controls, writes } = setup()
  const [source] = await mount()
  await drop(source!, '交付')
  const original = send.getMockImplementation()!
  let release!: () => void
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_reference_candidates') return original(cmd, args)
    const { query } = args as { query: { folderId: string; cardId: string } }
    const one = query.folderId === 'f1'
    const result = { ...query, kind: 'file', revision: 2, catalogRevision: 'c2', truncated: false,
      items: [{ stableId: 'new-' + query.folderId, relPath: [one ? '晚到合同' : '待选合同'], size: 99, modifiedMs: 1, review: false }] }
    if (one) return new Promise(resolve => { release = () => resolve(result) })
    return result
  })
  click('改接引用')
  await act(async () => { fireEvent.change(screen.getByLabelText('候选目录'), { target: { value: 'f2' } }) })
  fireEvent.click(screen.getByText('待选合同'))
  await act(async () => release())
  expect(screen.queryByText('晚到合同')).toBeNull()
  controls.deny = 'f2'
  await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[1]!) })
  expect(document.body.innerHTML).not.toMatch(/待选合同|晚到合同|确认改接/)
  expect(writes).toHaveLength(1)
})

it('拖起后刷新原件目录，原拖放票据不能在刷新后创建引用', async () => {
  const { mount, writes } = setup()
  const [source] = await mount()
  const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  await act(async () => { fireEvent.dragStart(source!, { dataTransfer }) })
  await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
  await act(async () => { fireEvent.drop(document.querySelector('.hub-free-card--topic')!, { dataTransfer }) })
  expect(writes).toHaveLength(0)
})

it('旧归类只标待核实，不给同路径替代件高亮；可单独移除，重开不丢新引用', async () => {
  const { mount, meta, controls } = setup()
  meta().topics[0]!.itemKeys = ['f1::合同.txt', 'f1::旧档密件.txt']
  const [file] = await mount()
  fireEvent.click(screen.getAllByText('高亮主题成员')[0]!)
  expect(file!.classList.contains('hub-pcanvas-node-pill--selected')).toBe(false)
  expect(screen.getByText('主题高亮：交付（0 项）')).toBeTruthy()
  expect(screen.getByText('旧归类待核实（2）')).toBeTruthy()
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_target_resolve')).toBe(false)
  await drop(file!, '交付')
  expect(screen.getByText('主题高亮：交付（1 项）')).toBeTruthy()
  expect(meta().topics[0]!.itemKeys).toHaveLength(2)
  controls.deny = 'f1'
  await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
  expect(document.body.innerHTML).not.toContain('旧档密件')
  await act(async () => { click('移除旧归类 2') })
  expect(meta().topics[0]!.itemKeys).toEqual(['f1::合同.txt'])
  cleanup()
  controls.deny = ''
  await mount()
  fireEvent.click(screen.getAllByText('高亮主题成员')[0]!)
  expect(screen.getByText('旧归类待核实（1）')).toBeTruthy()
  expect(await screen.findByText('f1 / 合同.txt')).toBeTruthy()
})

it('其他窗口解除授权立即清空引用和候选，重复通知后迟到读取不得复活', async () => {
  const { mount, meta } = setup()
  await mount()
  await drop(document.querySelector('.hub-pcanvas-folder-toggle')!, '交付')
  const original = send.getMockImplementation()!
  let release!: () => void
  let reads = 0
  send.mockImplementation(async (cmd, args) => {
    const cardId = meta().freeCards[2]!.id
    if (cmd === 'hub_reference_entries') return { cardId, revision: 2, catalogRevision: 'c2', folderId: 'f1', relPath: [],
      totalCount: 1, truncated: false, hasUnverified: false, entries: [{ kind: 'file', name: '独有内容.txt', relPath: ['独有内容.txt'] }] }
    if (cmd === 'hub_reference_candidates') return { cardId, spaceId: 's', projectId: 'p', revision: 2, catalogRevision: 'c2',
      folderId: 'f1', kind: 'folder', offset: 0, truncated: false, items: [{ stableId: 'other', relPath: ['旧候选'], size: null, modifiedMs: null, review: true }] }
    if (cmd === 'hub_state_read') {
      const state = structuredClone(await original(cmd, args)) as import('../bridge/hub').HubState
      if (++reads === 1) return new Promise(resolve => { release = () => resolve(state) })
      if (reads === 2) throw { code: 'ACCESS_DENIED' }
      state.projects[0]!.folders = state.projects[0]!.folders.slice(1)
      state.revision++
      return state
    }
    return original(cmd, args)
  })
  await act(async () => { click('展开引用目录') })
  await act(async () => { click('改接引用') })
  expect(screen.getByText('独有内容.txt')).toBeTruthy()
  expect(screen.getByText('旧候选')).toBeTruthy()
  const signal = () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) }
  act(signal)
  expect(document.body.innerHTML).not.toMatch(/独有内容|旧候选|展开引用目录|收起引用目录/)
  await act(async () => { signal() })
  expect(await screen.findByText('重新加载')).toBeTruthy()
  await act(async () => { release() })
  expect(document.body.innerHTML).not.toMatch(/独有内容|旧候选|展开引用目录/)
  await act(async () => { click('重新加载') })
  expect(await screen.findByText('原件暂不可用')).toBeTruthy()
  expect(screen.getAllByTitle('合同.txt')).toHaveLength(1)
  expect(screen.queryByText('展开引用目录')).toBeNull()
})

it('目录有未核实的子项时提示核对，不报空目录', async () => {
  const { mount, meta } = setup()
  await mount()
  await drop(document.querySelector('.hub-pcanvas-folder-toggle')!, '交付')
  send.mockResolvedValueOnce({ cardId: meta().freeCards[2]!.id, revision: 2, catalogRevision: 'c2', folderId: 'f1',
    relPath: [], totalCount: 0, truncated: false, hasUnverified: true, entries: [] })
  await act(async () => { click('展开引用目录') })
  expect(screen.queryByText('空目录')).toBeNull()
  expect(screen.getByText('有子项需核对')).toBeTruthy()
})

it('同名候选超过一百项，翻页沿用筛选和目录修订、清空旧勾选，拒绝过期页', async () => {
  const { mount, writes } = setup()
  const [source] = await mount()
  await drop(source!, '交付')
  const original = send.getMockImplementation()!
  let mismatch = false
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_reference_candidates') return original(cmd, args)
    const { query } = args as { query: { offset?: number; name?: string } }
    const offset = query.offset ?? 0
    return { ...query, offset, kind: 'file', revision: 2, catalogRevision: mismatch ? 'changed' : 'c2', truncated: !offset,
      items: Array.from({ length: offset ? 1 : 100 }, (_, i) => ({ stableId: 'copy-' + (offset + i),
        relPath: ['合同', String(offset + i + 1), '交付.txt'], size: 100, modifiedMs: 100, review: true })) }
  })
  await act(async () => { click('改接引用') })
  fireEvent.change(screen.getByLabelText('候选名称'), { target: { value: '合同' } })
  await act(async () => { click('查找') })
  fireEvent.click(screen.getByText('合同 / 1 / 交付.txt'))
  await act(async () => { click('下一页') })
  expect(send.mock.calls.at(-1)?.[1]).toMatchObject({ query: { offset: 100, name: '合同', expectedCatalogRevision: 'c2' } })
  expect(screen.queryByText('合同 / 1 / 交付.txt')).toBeNull()
  expect(screen.getByText('合同 / 101 / 交付.txt')).toBeTruthy()
  expect((screen.getByRole('button', { name: '确认改接' }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.click(screen.getByText('合同 / 101 / 交付.txt'))
  await act(async () => { click('上一页') })
  expect(screen.getByText('合同 / 1 / 交付.txt')).toBeTruthy()
  expect((screen.getByRole('button', { name: '确认改接' }) as HTMLButtonElement).disabled).toBe(true)
  mismatch = true
  await act(async () => { click('下一页') })
  expect(screen.queryByText('合同 / 101 / 交付.txt')).toBeNull()
  expect(screen.getByRole('button', { name: '刷新工作台' })).toBeTruthy()
  expect(writes).toHaveLength(1)
}, 14000)

it('根授权变化时节点备注保留手填内容，不带旧文件名且不能再写原件', async () => {
  const { mount, writes } = setup()
  const [file] = await mount()
  send.mockImplementationOnce(() => new Promise(() => {}))
  fireEvent.click(file!)
  fireEvent.keyDown(window, { key: 'e' })
  const text = await screen.findByPlaceholderText(/输入关于该文件/)
  await waitFor(() => expect((text as HTMLTextAreaElement).readOnly).toBe(false))
  fireEvent.change(text, { target: { value: '旧备注手填内容' } })
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect((screen.getByLabelText('未保存的草稿') as HTMLTextAreaElement).value).toBe('旧备注手填内容')
  expect(screen.getByRole('dialog').innerHTML).not.toContain('合同.txt')
  expect((screen.getByRole('button', { name: '确定' }) as HTMLButtonElement).disabled).toBe(true)
  click('取消')
  expect(writes).toHaveLength(0)
})

it('模板名仅提示默认值，未输入时沿用默认，撤权后的手填草稿不掺入目录名', async () => {
  const { mount } = setup()
  await mount()
  const open = () => {
    fireEvent.contextMenu(document.querySelector('.hub-pcanvas-folder-toggle')!)
    fireEvent.click(screen.getByRole('menuitem', { name: '存为文件夹模板…' }))
    return screen.getByRole('dialog').querySelector('input')!
  }
  const input = open()
  expect(input.value).toBe('')
  expect(input.placeholder).toBe('f1模板')
  await act(async () => { fireEvent.keyDown(input, { key: 'Enter' }) })
  expect(send.mock.calls.at(-1)).toEqual(['hub_project_folder_save_template', expect.objectContaining({ templateName: 'f1模板' })])
  open()
  await act(async () => { click('确定') })
  expect(send.mock.calls.filter(([name]) => name === 'hub_project_folder_save_template')).toHaveLength(2)
  fireEvent.change(open(), { target: { value: '归档' } })
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect((screen.getByLabelText('未保存的草稿') as HTMLTextAreaElement).value).toBe('归档')
  expect(screen.getByRole('dialog').innerHTML).not.toContain('f1')
})

it('撤权时完整保留手填备注中重复出现的原文', async () => {
  const { mount, meta } = setup()
  meta().nodeStyles['f1::'] = { note: '核对', pinned: false, hidden: false, color: null, versionStatus: null, sortMode: null }
  await mount()
  fireEvent.contextMenu(document.querySelector('.hub-pcanvas-folder-toggle')!)
  fireEvent.click(screen.getByRole('menuitem', { name: /备注/ }))
  await waitFor(() => expect((screen.getByDisplayValue('核对') as HTMLTextAreaElement).readOnly).toBe(false))
  fireEvent.change(screen.getByDisplayValue('核对'), { target: { value: '请核对后再次核对' } })
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect((screen.getByLabelText('未保存的草稿') as HTMLTextAreaElement).value).toBe('请核对后再次核对')
})

it.each(['file','folder'])('未创建主题时，%s 拖到空白按落点建立独立引用，撤销保留原件', async kind => {
  const { mount, writes, meta } = fixture()
  const [file] = await mount()
  const source = kind === 'folder' ? document.querySelector('.hub-pcanvas-folder-toggle')! : file!
  const stage = document.querySelector('.hub-pcanvas-stage')!
  const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  fireEvent.dragStart(source, { dataTransfer })
  fireEvent.dragOver(stage, { dataTransfer })
  expect(dataTransfer.dropEffect).toBe('link')
  expect(document.querySelector('.hub-file-drag')?.textContent).toContain('引用到画布')
  const event = new MouseEvent('drop', { bubbles:true, cancelable:true, clientX:170, clientY:85 })
  Object.defineProperty(event, 'dataTransfer', {value:dataTransfer})
  await act(async () => { fireEvent(stage,event); fireEvent.dragEnd(source) })
  expect(meta().topics).toHaveLength(0)
  expect(writes[0]?.freeCards[0]).toMatchObject({ kind:'reference', x:200,y:100, title:'',content:'',
    reference:{kind,folderId:'f1',catalogRevision:'c1'} })
  expect(writes[0]?.freeCards[0]).not.toHaveProperty('topicKey')
  await act(async () => { click('撤销画布操作') })
  expect(meta().freeCards).toHaveLength(0)
  expect(send.mock.calls.some(([cmd]) => cmd.startsWith('hub_transfer_'))).toBe(false)
})

it('授权拖放不接管按钮，空白松手后撤权丢弃迟到凭据', async () => {
  const { mount, writes } = fixture()
  const [file] = await mount()
  const original = send.getMockImplementation()!
  let release!: () => void
  const pending = new Promise<void>(resolve => { release = resolve })
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_target_resolve') await pending
    return original(cmd,args)
  })
  const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  fireEvent.dragStart(file!, { dataTransfer })
  expect(fireEvent.dragOver(screen.getByLabelText('放大'), {dataTransfer})).toBe(true)
  const stage = document.querySelector('.hub-pcanvas-stage')!
  expect(fireEvent.dragOver(stage,{dataTransfer})).toBe(false)
  fireEvent.drop(stage,{dataTransfer})
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await act(async () => release())
  expect(writes).toHaveLength(0)
})

it.each([[631, -118], [365, 0], [176, 107]])('画布落点 %i 保持原坐标，仅在被裁或被目录遮挡时平移', async (left, shift) => {
  const { mount, meta } = fixture()
  const [file] = await mount()
  const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (this.matches('.hub-pcanvas-stage')) return new DOMRect(56, 63, 655, 450)
    if (this.matches('.hub-free-card--reference')) return new DOMRect(left, 116, 190, 105)
    if (this.matches('.hub-pcanvas-outline')) return new DOMRect(70, 78, 205, 360)
    return new DOMRect(0, 0, 0, 0)
  })
  try {
    const stage = document.querySelector('.hub-pcanvas-stage')!
    const view = document.querySelector<HTMLElement>('.hub-pcanvas-viewport')!
    const dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
    fireEvent.dragStart(file!, { dataTransfer })
    const event = new MouseEvent('drop', { bubbles:true, cancelable:true, clientX:170, clientY:85 })
    Object.defineProperty(event, 'dataTransfer', {value:dataTransfer})
    await act(async () => { fireEvent(stage,event); fireEvent.dragEnd(file!) })
    await act(async () => new Promise<void>(done => requestAnimationFrame(() => done())))
    expect(view.style.transform).toContain('translate3d(' + shift + 'px, 0px, 0)')
    expect(meta().freeCards[0]).toMatchObject({x:200, y:100})
  } finally {
    bounds.mockRestore()
  }
})

const canvasAction = () => screen.getByRole('menuitem', { name: '引用到画布' })

it.each(['文件', '根目录'])('无主题时用 R 键把%s引用到画布视口并可单步撤销', async type => {
  const { mount, writes, meta } = fixture()
  const [file] = await mount()
  const stage = document.querySelector<HTMLElement>('.hub-pcanvas-stage')!
  const viewport = document.querySelector<HTMLElement>('.hub-pcanvas-viewport')!
  stage.getBoundingClientRect = () => new DOMRect(50, 70, 850, 510)
  viewport.getBoundingClientRect = () => new DOMRect(135, 155, 722, 434)
  const isFile = type === '文件'
  const trigger = isFile ? file! : document.querySelector('.hub-pcanvas-folder-toggle')!
  fireEvent.keyDown(trigger, { key: 'r', isComposing: true })
  expect(screen.queryByRole('menu')).toBeNull()
  fireEvent.keyDown(trigger, { key: 'r' })
  expect(document.activeElement).toBe(canvasAction())
  await act(async () => { fireEvent.click(document.activeElement!) })
  expect(meta().topics).toEqual([])
  expect(writes[0]?.freeCards).toHaveLength(1)
  expect(writes[0]?.freeCards[0]).toMatchObject({
    kind:'reference', title:'', content:'', x:288, y:135,
    reference:{ spaceId:'s', projectId:'p', folderId:'f1', kind:isFile ? 'file' : 'folder',
      stableId:isFile ? 'obj-f1' : 'dir-f1', catalogRevision:'c1' },
  })
  expect(writes[0]?.freeCards[0]).not.toHaveProperty('topicKey')
  await act(async () => { click('撤销画布操作') })
  expect(meta().freeCards).toEqual([])
  expect(send.mock.calls.some(([cmd]) => cmd.startsWith('hub_transfer_') || cmd === 'hub_project_item_move')).toBe(false)
})

it.each(['R', '右键'])('%s 多选同名文件，按各自身份一次创建两张不重叠的无主题引用', async method => {
  const { mount, writes, meta } = fixture()
  const [a,b] = await mount()
  fireEvent.click(a!, { metaKey:true })
  fireEvent.click(b!, { metaKey:true })
  if (method === 'R') fireEvent.keyDown(b!, { key:'r' })
  else fireEvent.contextMenu(a!)
  await act(async () => { fireEvent.click(canvasAction()) })
  const cards = meta().freeCards
  expect(writes).toHaveLength(1)
  expect(cards.map(c => c.reference?.stableId)).toEqual(['obj-f1','obj-f2'])
  expect(cards.every(c => c.kind === 'reference' && !('topicKey' in c))).toBe(true)
  expect(cards[0]?.y).not.toBe(cards[1]?.y)
  await act(async () => { click('撤销画布操作') })
  expect(meta().freeCards).toHaveLength(0)
})

it.each(['文件','目录'])('右键%s可直接引用到画布，核验中撤权不接收迟到结果', async kind => {
  const { mount, writes } = fixture()
  const [file] = await mount()
  const original = send.getMockImplementation()!
  let release!: () => void
  const hold = new Promise<void>(resolve => { release = resolve })
  send.mockImplementation(async (cmd,args) => {
    if (cmd === 'hub_target_resolve') await hold
    return original(cmd,args)
  })
  fireEvent.contextMenu(kind === '文件' ? file! : document.querySelector('.hub-pcanvas-folder-toggle')!)
  fireEvent.click(canvasAction())
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_target_resolve')).toBe(true)
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await act(async () => release())
  expect(writes).toEqual([])
})

it('局部聚焦下用 R 建独立引用后返回画布，焦点移到新卡且不遗留旧目录预览', async () => {
  const { mount, meta } = fixture()
  await mount()
  const root = document.querySelector('.hub-pcanvas-folder-toggle')!
  fireEvent.doubleClick(root)
  expect(screen.getByRole('navigation', { name: '聚焦路径' })).toBeTruthy()
  fireEvent.keyDown(root, { key:'r' })
  await act(async () => { fireEvent.click(canvasAction()) })
  expect(screen.queryByRole('navigation', { name: '聚焦路径' })).toBeNull()
  await waitFor(() => expect((document.activeElement as HTMLElement).dataset.canvasNodeKey).toBe('card:' + meta().freeCards[0]?.id))
  fireEvent.keyDown(document.activeElement!, { key:'t' })
  expect(screen.queryByLabelText('关联待办标题')).toBeNull()
})

it('多选 R 仍可选原有主题，所有成员一次提交而不落独立引用', async () => {
  const { mount, writes } = setup()
  const [a,b] = await mount()
  fireEvent.click(a!, { metaKey:true })
  fireEvent.click(b!, { metaKey:true })
  fireEvent.keyDown(a!, { key:'r' })
  await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name:'交付' })) })
  expect(writes).toHaveLength(1)
  expect(writes[0]?.freeCards.slice(2).map(c => [c.topicKey,c.reference?.stableId])).toEqual([
    ['topic:交付','obj-f1'],['topic:交付','obj-f2'],
  ])
})
