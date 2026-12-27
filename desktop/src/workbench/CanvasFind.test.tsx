// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { HubState } from '../bridge/hub'
import { buried, fixture, click, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const input = () => screen.getByRole('searchbox', { name: '本画布搜索词' })
const find = (query: string) => fireEvent.change(input(), { target: { value: query } })
const current = () => document.querySelector('[data-find-current]')
const active = async (key: string) => waitFor(() => {
  expect(current()?.getAttribute('data-canvas-node-key')).toBe(key)
})
const page = () => document.querySelector<HTMLElement>('.hub-pcanvas-viewport')!

it('同名文件逐条定位，临时展开折叠目录，退出还原平移缩放与折叠，不发写请求', async () => {
  const { mount } = fixture()
  await mount('readOnly')
  fireEvent.click(document.querySelector('.hub-pcanvas-folder-toggle')!)
  expect(screen.getAllByTitle('合同.txt')).toHaveLength(1)
  click('放大')
  const original = page().style.transform
  const before = send.mock.calls.length
  fireEvent.keyDown(window, { key: 'f', ctrlKey: true })
  expect(document.activeElement).toBe(input())
  find('合同')
  await active('node:f1::合同.txt')
  expect(screen.getByText('1 / 2')).toBeTruthy()
  fireEvent.keyDown(input(), { key: 'Enter', isComposing: true })
  expect(screen.getByText('1 / 2')).toBeTruthy()
  fireEvent.keyDown(input(), { key: 'Enter' })
  await active('node:f2::合同.txt')
  fireEvent.keyDown(input(), { key: 'Enter', shiftKey: true })
  await active('node:f1::合同.txt')
  click('放大')
  fireEvent.keyDown(input(), { key: 'Escape' })
  expect(screen.queryByRole('searchbox', { name: '本画布搜索词' })).toBeNull()
  expect(current()).toBeNull()
  expect(page().style.transform).toBe(original)
  expect(screen.getAllByTitle('合同.txt')).toHaveLength(1)
  expect(send.mock.calls.slice(before)).toHaveLength(0)
})

it('按画布模型命中主题、便笺、节点备注、关系和已指派联系人，隐藏数据与其他项目不进入结果', async () => {
  const { mount, meta } = fixture()
  const state = await send('hub_state_read', {}) as HubState
  state.contacts.push({ id: 'c1', name: '李明', org: '联合设计', tags: [] }, { id: 'c2', name: '不相关', tags: [] })
  state.contactAssignments.push({ id: 'a', contactId: 'c1', kind: 'project', projectId: 'p', role: '负责人' })
  state.projects[0]!.notes = '设计说明'
  meta().topics.push({ id: 't', name: '资产交付', color: '#345678', itemKeys: [] })
  meta().freeCards.push(
    { id: 't', title: '资产交付', kind: 'topic', content: '', x: 50, y: 80, color: '#345678', createdAt: 1 },
    { id: 'n', title: '便笺', kind: 'note', content: '备忘正文', x: 80, y: 50, color: '#345678', createdAt: 1 },
  )
  meta().links.push({ id: 'l', fromKey: 'card:t', toKey: 'card:n', label: '审批依据' },
    { id: 'h', fromKey: 'card:t', toKey: 'card:n', label: '内部关系', hidden: true })
  const style = { hidden: false, note: '需复核备注', color: null, sortMode: null, pinned: false, versionStatus: null }
  meta().nodeStyles['f2::'] = style
  meta().nodeStyles['f1::合同.txt'] = { ...style, hidden: true, note: '内部备注' }
  await mount()
  click('搜索本画布')
  for (const [query, key] of [['交付', 'card:t'], ['备忘正文', 'card:n'], ['复核', 'folder:f2'],
    ['联合设计', 'contact:c1'], ['设计说明', 'project-notes']] as const) {
    find(query)
    await active(key)
    expect(screen.getByText('1 / 1')).toBeTruthy()
  }
  find('审批依据')
  await waitFor(() => expect(current()?.getAttribute('data-relation-id')).toBe('l'))
  for (const query of ['内部关系', '内部备注', '不相关']) {
    find(query)
    expect(screen.getByText('已加载内容无匹配项')).toBeTruthy()
    expect(current()).toBeNull()
  }
  click('清空搜索')
  expect((input() as HTMLInputElement).value).toBe('')
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_contact_read')).toBe(false)
})

it('命中未绘制的关系端点只按该稳定身份补层级，再核对批次，退出撤下临时路径', async () => {
  const { mount } = buried()
  await mount()
  fireEvent.keyDown(window, { key: 'f', metaKey: true })
  find('同号')
  await waitFor(() => expect(current()?.getAttribute('data-relation-id')).toBe('link-depth'))
  const reads = send.mock.calls.filter(([cmd, args]) => cmd === 'hub_project_folder_entries' && (args as { includeName?: string }).includeName)
  expect(reads.map(([, args]) => args)).toMatchObject([
    { folderId: 'f1', relPath: [], includeName: '分支', showHidden: false },
    { folderId: 'f1', relPath: ['分支'], includeName: '归档.txt', showHidden: false },
  ])
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_canvas_targets')).toHaveLength(2)
  find('归档')
  await active('node:f1::分支/归档.txt')
  click('退出搜索')
  expect(screen.queryByTitle('归档.txt')).toBeNull()
})

it('根变化时立即撤下搜索内容，迟到的定向目录不可重新显示', async () => {
  const { mount } = buried()
  await mount()
  const original = send.getMockImplementation()!
  let finish: (() => void) | undefined
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_project_folder_entries' && (args as { includeName?: string }).includeName) {
      return new Promise(resolve => { finish = () => resolve(original(cmd, args)) })
    }
    return original(cmd, args)
  })
  click('搜索本画布')
  find('归档')
  await waitFor(() => expect(finish).toBeDefined())
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  await act(async () => finish?.())
  expect(document.body.innerHTML).not.toContain('归档.txt')
  expect(current()).toBeNull()
  expect(screen.queryByRole('searchbox', { name: '本画布搜索词' })).toBeNull()
})

it('超过每层 28 项的节点也可定位，搜索不读取其他目录，输入法和编辑框不触发快捷键', async () => {
  const { mount, meta } = fixture()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_project_folder_entries' && (args as { folderId: string }).folderId === 'f1') {
      const entries = Array.from({ length: 38 }, (_, i) => ({
        kind: 'file', name: 'file-' + i + '.txt', relPath: ['file-' + i + '.txt'], ext: 'txt',
      }))
      return { folderId: 'f1', relPath: [], totalCount: entries.length, truncated: false, entries }
    }
    return original(cmd, args)
  })
  meta().topics.push({ id: 'legacy', name: '未拉出主题', color: '#333333', itemKeys: [] })
  await mount()
  expect(screen.queryByTitle('file-37.txt')).toBeNull()
  fireEvent.keyDown(window, { ctrlKey: true, key: 'f', isComposing: true })
  fireEvent.keyDown(document.querySelector('textarea')!, { metaKey: true, key: 'f' })
  expect(screen.queryByRole('searchbox', { name: '本画布搜索词' })).toBeNull()
  const calls = send.mock.calls.length
  click('搜索本画布')
  find('FILE-37')
  await active('node:f1::file-37.txt')
  find('未拉出')
  await active('topic:legacy')
  expect(screen.queryByTitle('file-37.txt')).toBeNull()
  expect(send.mock.calls).toHaveLength(calls)
  click('详细列表')
  expect(current()).toBeNull()
  click('导图画布')
  expect(screen.queryByRole('searchbox', { name: '本画布搜索词' })).toBeNull()
})

it('两张同源卡按 ID 分开命中，隐藏扩展名和未核实身份不出现在搜索中', async () => {
  const { mount, meta, controls } = fixture()
  controls.fileName = '合同确认单.pdf'
  for (const id of ['a', 'b']) meta().freeCards.push({ id, kind: 'reference', topicKey: 'topic:t',
    title: '', content: '', x: 110, y: 180, color: '#d9e0a0', createdAt: 1,
    reference: { spaceId: 's', projectId: 'p', folderId: 'f1', stableId: 'obj-f1', kind: 'file' } })
  meta().hiddenExts.push('bak')
  await mount()
  click('搜索本画布')
  find('确认单')
  await active('card:a')
  click('下一个')
  await active('card:b')
  controls.fileName = '合同确认单.bak'
  await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
  expect(screen.getByText('已加载内容无匹配项')).toBeTruthy()
  expect(current()).toBeNull()
  controls.fileName = '合同确认单.pdf'
  controls.ambiguous = true
  await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
  expect(screen.getByText('已加载内容无匹配项')).toBeTruthy()
  expect(current()).toBeNull()
})

it.each([0.85, 1.5])('缩放至 %s 时，第 71 个引用条目在内层列表完整可见', async scale => {
  const { mount, meta } = fixture()
  meta().freeCards.push({ id: 'dir', kind: 'reference', topicKey: 'topic:t', title: '', content: '',
    x: 100, y: 100, color: '#333333', createdAt: 1,
    reference: { spaceId: 's', projectId: 'p', folderId: 'f1', stableId: 'dir-f1', kind: 'folder' } })
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_reference_entries') return original(cmd, args)
    const entries = Array.from({ length: 80 }, (_, i) => {
      const name = '档案-' + (i + 1) + '.txt'
      return { name, relPath: [name], kind: 'file' }
    })
    return { folderId: 'f1', cardId: 'dir', revision: 1, catalogRevision: 'c1', relPath: [],
      totalCount: 80, truncated: false, hasUnverified: false, entries }
  })
  await mount()
  await act(async () => { fireEvent.click(await screen.findByRole('button', { name: '展开引用目录' })) })
  const list = document.querySelector<HTMLElement>('.hub-reference-entries')!
  const row = screen.getByText('档案-71.txt').parentElement!
  Object.defineProperties(list, { clientHeight: { value: 159 }, clientTop: { value: 1 }, offsetHeight: { value: 160 } })
  list.getBoundingClientRect = () => new DOMRect(0, 140, 200 * scale, 160 * scale)
  row.getBoundingClientRect = () => new DOMRect(0, 140 + (1 + 70 * 28 - list.scrollTop) * scale, 200 * scale, 28 * scale)
  click('搜索本画布')
  find('档案-71')
  await waitFor(() => expect(list.scrollTop).toBeGreaterThan(0))
  expect(current()).toBe(row)
  expect(row.getBoundingClientRect().top).toBeGreaterThanOrEqual(list.getBoundingClientRect().top + scale)
  expect(row.getBoundingClientRect().bottom).toBeLessThanOrEqual(list.getBoundingClientRect().bottom)
})

it('隐藏规则按宿主 Unicode 空白修剪且仅折叠 ASCII，搜索仍匹配 Unicode 大小写', async () => {
  const { mount } = fixture()
  const state = await send('hub_state_read', {}) as HubState
  state.prefs.fileDisplay.customRules = ['\u0085内部.docx\u0085', 'ä.docx', '\uFEFF可见.docx', '  *.TMP  ']
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_project_folder_entries' || (args as { folderId: string }).folderId !== 'f1') return original(cmd, args)
    const entries = ['内部.docx', 'ä.docx', 'Ä.docx', '可见.docx', '屏蔽.tmp'].map(name =>
      ({ name, kind: 'file', relPath: [name], ext: name.split('.').pop() }))
    return { folderId: 'f1', relPath: [], totalCount: entries.length, truncated: false, entries }
  })
  await mount()
  click('搜索本画布')
  for (const term of ['内部', '屏蔽']) {
    find(term)
    expect(screen.getByText('已加载内容无匹配项')).toBeTruthy()
    expect(current()).toBeNull()
  }
  find('ä.docx')
  await active('node:f1::Ä.docx')
  expect(screen.getByText('1 / 1')).toBeTruthy()
  find('可见')
  await active('node:f1::可见.docx')
})

it('搜索栏保留长文件名的后缀和完整可访问名称，清空后撤下', async () => {
  const { mount } = fixture()
  const name = '公开-' + '文件'.repeat(96) + '-V03.docx'
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_project_folder_entries' || (args as { folderId: string }).folderId !== 'f1') return original(cmd, args)
    return { folderId: 'f1', relPath: [], totalCount: 1, truncated: false,
      entries: [{ name, relPath: [name], kind: 'file', ext: 'docx' }] }
  })
  await mount()
  click('搜索本画布')
  find('公开')
  await active('node:f1::' + name)
  const bar = screen.getByRole('search', { name: '搜索本画布' })
  expect(bar.querySelector('.hub-find-label')?.getAttribute('aria-label')).toBe(name)
  expect(bar.querySelector('.hub-find-label')?.getAttribute('title')).toBe(name)
  expect(bar.querySelector('.hub-find-label')?.lastElementChild?.textContent).toBe('.docx')
  click('清空搜索')
  expect(bar.innerHTML).not.toContain('公开')
})
