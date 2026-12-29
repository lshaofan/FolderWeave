// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset(); localStorage.clear(); vi.restoreAllMocks() })

const path = ['客户', '归档', '合同.txt']
const node = (id: string, depth: number) => document.querySelector<HTMLButtonElement>(
  '[data-canvas-node-key="node:' + id + '::' + path.slice(0, depth).join('/') + '"] button')!
const root = () => screen.getByLabelText<HTMLSelectElement>('关联根目录')
async function nested(id: string) {
  const data = fixture()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const { folderId, relPath, query } = args as { folderId: string; relPath: string[]; query: { folderId: string } }
    if (cmd === 'hub_project_folder_entries') {
      const name = path[relPath.length]!
      const entries = [{ name, relPath: [...relPath, name], kind: relPath.length === 2 ? 'file' : 'folder', ext: '' }]
      if (!relPath.length) entries.push({ name: '合同.txt', relPath: ['合同.txt'], kind: 'file', ext: 'txt' })
      return { folderId, relPath, totalCount: entries.length, truncated: false, entries }
    }
    if (cmd === 'hub_target_resolve') return { ...await original(cmd, args) as object, relPath: path }
    if (cmd === 'hub_project_file_preview') return { folderId, relPath, name: '合同.txt', kind: 'text',
      text: folderId + ' 正文', fileKey: (folderId === 'f1' ? 'a' : 'b').repeat(64), warnings: [], pages: [],
      rows: [], archiveEntries: [], sizeBytes: 5, ext: 'txt' }
    if (cmd === 'hub_external_action') return { ...query, relPath: path, revision: 1 }
    return original(cmd, args)
  })
  await data.mount()
  for (const depth of [1, 2, 3]) {
    await waitFor(() => expect(node(id, depth)).toBeTruthy())
    await act(async () => { fireEvent.click(node(id, depth)) })
  }
  await screen.findByText(id + ' 正文')
  return data
}

it.each(['f2', 'f1'])('从 %s 的二级目录切换视图始终选中同一份合同', async id => {
  const { writes } = await nested(id)
  for (const name of ['缩略图', '详细列表', '详情表单', '导图画布', '详细列表']) {
    await act(async () => { fireEvent.click(screen.getByTitle(name)) })
    if (name === '导图画布') expect(node(id, 3).classList.contains('hub-pcanvas-node-pill--selected')).toBe(true)
    if (name === '缩略图' || name === '详细列表') {
      expect(document.querySelector<HTMLSelectElement>('.hub-thumbs-bar select')?.value).toBe(id)
      expect(document.querySelector('.hub-thumbs-bar')?.textContent).toContain('客户归档')
      expect(document.querySelector('.hub-thumb-tile--selected, .hub-dir-row--selected')?.textContent).toContain('合同.txt')
      expect(screen.getByText(id + ' 正文')).toBeTruthy()
    }
  }
  await act(async () => { fireEvent.click(screen.getByText('打开文件')) })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_external_action')?.[1]).toMatchObject({
    query: { spaceId: 's', projectId: 'p', folderId: id, stableId: 'obj-' + id },
  })
  expect(writes).toHaveLength(0)
})

it.each(['IDENTITY_CHANGED', 'AMBIGUOUS', 'ACCESS_DENIED'])('切视图按原记录核实，遇到 %s 清除旧正文及操作', async code => {
  const { controls } = await nested('f2')
  controls.resolveError = code
  await act(async () => { fireEvent.click(screen.getByTitle('详细列表')) })
  expect(screen.queryByText('f2 正文')).toBeNull()
  expect(screen.queryByText('打开文件')).toBeNull()
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve').at(-1)?.[1]).toMatchObject({
    query: { folderId: 'f2', selector: { by: 'record', stableId: 'obj-f2' } },
  })
})

it('手动切根后清除上个根的正文与操作，空格不恢复旧目标', async () => {
  await nested('f2')
  await act(async () => { fireEvent.click(screen.getByTitle('详细列表')) })
  fireEvent.change(root(), { target: { value: 'f1' } })
  fireEvent.keyDown(window, { key: ' ' })
  expect(screen.queryByText('f2 正文')).toBeNull()
  expect(screen.queryByText('打开文件')).toBeNull()
})

it('初次布局在 640×360 可用区域内为画布底部工具保留空间，手动放大后不重新适屏', async () => {
  const { mount } = fixture()
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    if (this.matches('.hub-pcanvas-stage, .hub-pcanvas-viewport')) return new DOMRect(0, 0, 640, 360)
    if (this.matches('.hub-pcanvas-graph')) return new DOMRect(0, 0, 1000, 500)
    return new DOMRect()
  })
  await mount()
  const bar = screen.getByRole('toolbar', { name: '画布缩放' })
  expect(bar.textContent).toContain('56%')
  fireEvent.click(screen.getByTitle('放大'))
  expect(bar.textContent).toContain('66%')
})

it('窄窗侧览独占工作区，切宽再 Esc 与连续空格均回到同一文件', async () => {
  const media = Object.assign(new EventTarget(), { matches: true })
  vi.stubGlobal('matchMedia', () => media)
  try {
    await nested('f2')
    const file = node('f2', 3)
    const stage = file.closest('.hub-pcanvas-stage')!
    const viewport = file.closest<HTMLElement>('.hub-pcanvas-viewport')!
    const before = viewport.style.transform
    expect(stage.hasAttribute('inert')).toBe(true)
    expect(document.activeElement).toBe(screen.getByLabelText('文件与文件夹预览面板'))
    const wide = screen.getByTitle('宽屏展开预览')
    wide.focus()
    fireEvent.click(wide)
    fireEvent.keyDown(wide, { key: 'Escape' })
    expect(document.activeElement).toBe(file)
    expect(stage.hasAttribute('inert')).toBe(false)
    fireEvent.keyDown(file, { key: ' ' })
    expect(stage.hasAttribute('inert')).toBe(true)
    fireEvent.keyDown(document.activeElement!, { key: ' ' })
    expect(document.activeElement).toBe(file)
    expect(viewport.style.transform).toBe(before)
    fireEvent.keyDown(file, { key: ' ' })
    media.matches = false
    act(() => { media.dispatchEvent(new Event('change')) })
    expect(stage.hasAttribute('inert')).toBe(false)
    const close = screen.getByTitle('关闭预览')
    close.focus()
    fireEvent.click(close)
    expect(document.activeElement).toBe(file)
  } finally { vi.unstubAllGlobals() }
})

it('适屏缩小时仍可在缩放层外直接指派联系人', async () => {
  const { mount } = fixture()
  await mount()
  for (let i = 0; i < 4; i++) fireEvent.click(screen.getByTitle('缩小'))
  const assign = screen.getByRole('button', { name: '从通讯录指派' })
  expect(assign.closest('.hub-pcanvas-viewport')).toBeNull()
})

it('重开项目恢复手动缩放、平移、目录开关和根折叠，临时适屏不覆盖调整', async () => {
  const { mount } = fixture()
  await mount()
  const area = () => document.querySelector<HTMLElement>('.hub-pcanvas-stage')!
  const graph = () => document.querySelector<HTMLElement>('.hub-pcanvas-viewport')!
  const firstRoot = () => document.querySelector<HTMLButtonElement>('[data-canvas-node-key="folder:f1"] button[data-nav-path]')!
  fireEvent.click(screen.getByTitle('收起目录'))
  fireEvent.click(firstRoot())
  fireEvent.click(screen.getByTitle('放大'))
  fireEvent.click(screen.getByTitle('放大'))
  fireEvent.pointerDown(area(), { button: 0, clientX: 45, clientY: 50 })
  fireEvent.pointerMove(area(), { clientX: 87, clientY: 36 })
  fireEvent.pointerUp(area())
  expect(graph().style.transform).toBe('translate3d(42px, -14px, 0) scale(1.05)')
  area().getBoundingClientRect = () => new DOMRect(0, 0, 720, 520)
  graph().getBoundingClientRect = () => new DOMRect(0, 0, 756, 546)
  graph().querySelector('.hub-pcanvas-graph')!.getBoundingClientRect = () => new DOMRect(0, 0, 2000, 900)
  fireEvent.click(screen.getByTitle('适应全图 (Shift+1)'))
  expect(graph().style.transform).not.toContain('scale(1.05)')
  cleanup()
  await mount()
  expect(graph().style.transform).toBe('translate3d(42px, -14px, 0) scale(1.05)')
  expect(firstRoot().getAttribute('aria-expanded')).toBe('false')
  expect(screen.getByTitle('展开目录')).toBeTruthy()
})

it('重开后按稳定记录找回二级目录的选中项，不保存文件名、路径或正文', async () => {
  const { mount } = await nested('f2')
  await act(async () => { fireEvent.click(screen.getByTitle('详细列表')) })
  cleanup()
  send.mockClear()
  await mount()
  await waitFor(() => expect(document.querySelector('.hub-dir-row--selected')?.textContent).toContain('合同.txt'))
  expect(root().value).toBe('f2')
  expect(document.querySelector('.hub-thumbs-bar')?.textContent).toContain('客户归档')
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_target_resolve')?.[1]).toMatchObject({
    query: { folderId: 'f2', selector: { by: 'record', stableId: 'obj-f2' } },
  })
  expect(JSON.stringify(localStorage)).not.toMatch(/合同|客户|归档|正文/)
  expect(screen.queryByText('f2 正文')).toBeNull()
  await act(async () => { fireEvent.keyDown(window, { key: ' ' }) })
  expect(await screen.findByText('f2 正文')).toBeTruthy()
})

it.each(['AMBIGUOUS', 'IDENTITY_CHANGED', 'ACCESS_DENIED'])('重开项目遇到 %s 不选同名文件，失效记录不再尝试', async code => {
  const { mount, controls } = await nested('f2')
  cleanup()
  controls.resolveError = code
  await mount()
  await waitFor(() => expect(JSON.stringify(localStorage)).not.toContain('obj-f2'))
  expect(document.querySelector('.hub-pcanvas-node-pill--selected')).toBeNull()
  cleanup()
  controls.resolveError = ''
  send.mockClear()
  await mount()
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_target_resolve')).toBe(false)
})

it('先点击另一个根后，迟到的重开定位结果不能覆盖当前选择', async () => {
  const { mount } = await nested('f2')
  cleanup()
  const original = send.getMockImplementation()!
  let resume!: () => void
  const gate = new Promise<void>(resolve => { resume = resolve })
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_target_resolve' && (args as { query: {folderId: string} }).query.folderId === 'f2') await gate
    return original(cmd, args)
  })
  await mount()
  await act(async () => { fireEvent.click(node('f1', 1)) })
  await act(async () => { resume() })
  expect(node('f1', 1).classList.contains('hub-pcanvas-node-pill--selected')).toBe(true)
  expect(node('f2', 3)).toBeNull()
})

it('目录授权变化后移除本项目记忆中的文件身份', async () => {
  await nested('f2')
  expect(JSON.stringify(localStorage)).toContain('obj-f2')
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect(JSON.stringify(localStorage)).not.toContain('obj-f2')
})

it.each(['移除', '换件'])('列表刷新确认文件%s后，清空旧侧览和操作', async mode => {
  await nested('f2')
  await act(async () => { fireEvent.click(screen.getByTitle('详细列表')) })
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_project_folder_entries') return original(cmd, args)
    const listing = await original(cmd, args) as { entries: object[] }
    const entries = mode === '移除' ? [] : [{ ...listing.entries[0], stableId: 'new' }]
    return { ...listing, entries, totalCount: entries.length }
  })
  await act(async () => { fireEvent.click(screen.getByTitle('刷新当前目录')) })
  expect(screen.queryByText('f2 正文')).toBeNull()
  expect(screen.queryByText('打开文件')).toBeNull()
  if (mode === '移除') expect(document.activeElement).toBe(screen.getByRole('button', { name: '归档' }))
})

it.each(['正常', '同名替换', '迟到正文'])('普通目录刷新不返回 ID，只允许原记录通过复核后重新显示（%s）', async result => {
  await nested('f2')
  await act(async () => { fireEvent.click(screen.getByTitle('详细列表')) })
  const original = send.getMockImplementation()!
  let release!: () => void
  const gate = new Promise<void>(resolve => { release = resolve })
  let refresh = false
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_project_file_preview') {
      if (!refresh) { await gate; return { ...await original(cmd, args) as object, text: '迟到的旧合同' } }
      return { ...await original(cmd, args) as object, text: '已复核的合同' }
    }
    if (cmd === 'hub_target_resolve' && refresh && result !== '正常') throw { code: 'IDENTITY_CHANGED' }
    return original(cmd, args)
  })
  if (result === '迟到正文') await act(async () => { fireEvent.click(screen.getByTitle('缩略图')) })
  send.mockClear()
  refresh = true
  await act(async () => { fireEvent.click(screen.getByTitle('刷新当前目录')) })
  await act(async () => { release() })
  expect(screen.queryByText('f2 正文')).toBeNull()
  expect(screen.queryByText('迟到的旧合同')).toBeNull()
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_target_resolve')?.[1]).toMatchObject({
    query: { folderId: 'f2', selector: { by: 'record', stableId: 'obj-f2' } },
  })
  if (result === '正常') expect(screen.getByText('已复核的合同')).toBeTruthy()
  else expect(screen.queryByText('打开文件')).toBeNull()
})

it('普通子目录缺少 ID 时按条目核实，重开按稳定记录恢复且不保存目录名', async () => {
  const { mount } = await nested('f2')
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const query = (args as {query?: {kind: string}}).query
    const reply = await original(cmd, args)
    return cmd === 'hub_target_resolve' && query?.kind === 'folder'
      ? { ...reply as object, stableId: 'folder-2', relPath: path.slice(0, 2) } : reply
  })
  fireEvent.keyDown(window, { key: 'Escape' })
  send.mockClear()
  await act(async () => { fireEvent.click(node('f2', 2)) })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_target_resolve')?.[1]).toMatchObject({
    query: { folderId: 'f2', kind: 'folder', selector: { by: 'entry', relPath: path.slice(0, 2) } },
  })
  expect(JSON.stringify(localStorage)).not.toMatch(/客户|归档|合同/)
  cleanup()
  send.mockClear()
  await mount()
  await waitFor(() => expect(node('f2', 2)?.classList.contains('hub-pcanvas-node-pill--selected')).toBe(true))
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_target_resolve')?.[1]).toMatchObject({
    query: { folderId: 'f2', kind: 'folder', selector: { by: 'record', stableId: 'folder-2' } },
  })
})

it.each([' ', 'Enter', '右键指派'])('从联系人指派定位后同名换件，按 %s 不得按路径改取替代件', async key => {
  const { mount } = fixture()
  const state = await send('hub_state_read', {}) as import('../bridge/hub').HubState
  const contact = { id: 'c', name: '李明', org: '甲方', tags: [] }
  state.contacts = [contact]
  state.contactAssignments = [{ id: 'a', contactId: 'c', kind: 'file', role: '编写', projectId: 'p',
    target: { spaceId: 's', projectId: 'p', folderId: 'f2', kind: 'file', stableId: 'obj-f2' } }]
  const original = send.getMockImplementation()!
  let changed = false
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_contact_read') return { ...contact, workspaceId: 's', reviews: [], customFields: {} }
    if (cmd === 'hub_target_resolve' && changed) {
      const { query } = args as { query: { selector: { by: string } } }
      if (query.selector.by === 'record') throw { code: 'IDENTITY_CHANGED' }
      return { ...await original(cmd, args) as object, stableId: 'replacement', catalogRevision: 'c2' }
    }
    return original(cmd, args)
  })
  await mount()
  fireEvent.click(screen.getByRole('button', { name: '通讯录' }))
  fireEvent.click(await screen.findByRole('button', { name: '李明 · 甲方' }))
  fireEvent.click(await screen.findByRole('button', { name: 'f2 / 合同.txt' }))
  await waitFor(() => expect(document.activeElement?.closest('[data-canvas-node-key]')?.getAttribute('data-canvas-node-key'))
    .toBe('node:f2::合同.txt'))
  changed = true
  send.mockClear()
  if (key === '右键指派') {
    fireEvent.contextMenu(document.activeElement!)
    await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: '指派联系人' })) })
    expect(screen.queryByLabelText('选择联系人')).toBeNull()
  } else await act(async () => { fireEvent.keyDown(document.activeElement!, { key }) })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_target_resolve')?.[1]).toMatchObject({
    query: { folderId: 'f2', selector: { by: 'record', stableId: 'obj-f2' } },
  })
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_external_action' || cmd === 'hub_project_file_preview')).toBe(false)
})

it.each([['正文', false], ['缩略图', false], ['正文', true], ['缩略图', true], ['在途正文', true]] as const)(
  '切到另一项后刷新目录，不能再复用同名旧件的%s（刷新父目录 %s）', async (mode, parent) => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  const first = mode === '缩略图' ? '封面.png' : '旧合同.txt'
  let release!: () => void
  const blocked = new Promise<void>(resolve => { release = resolve })
  let changed = false
  send.mockImplementation(async (cmd, args) => {
    const { folderId, relPath, query } = args as {
      folderId: string; relPath: string[]; query: {selector: {relPath?: string[]; stableId?: string}}
    }
    if (cmd === 'hub_folder_page' && parent) {
      const page = (args as {query: {folderId: string; relPath: string[]}}).query
      if (page.folderId === 'f1' && !page.relPath.length) return {
        ...page, scope: 'direct', snapshotId: changed ? 'new' : 'old', complete: true, totalCount: 2,
        fileCount: 1, folderCount: 1, groupKey: null, types: [{ key: 'text', label: '文本', count: 1 }],
        groups: [], matchedCount: 2, offset: 0, truncated: false, entries: [
          { name: '子目录', relPath: ['子目录'], kind: 'folder', ext: '' },
          { name: '合同.txt', relPath: ['合同.txt'], kind: 'file', ext: 'txt' },
        ],
      }
    }
    if (cmd === 'hub_project_folder_entries' && folderId === 'f1') {
      const names = parent ? [first] : [first, '合同.txt']
      return { folderId, relPath, totalCount: names.length, truncated: false,
        entries: names.map(name => ({ name, relPath: [...relPath, name], kind: 'file', ext: name.split('.')[1], sizeBytes: 10 })) }
    }
    if (cmd === 'hub_target_resolve' &&
      (query.selector.relPath?.at(-1) === first || query.selector.stableId === 'first')) {
      if (changed && query.selector.stableId) throw { code: 'IDENTITY_CHANGED' }
      return { ...await original(cmd, args) as object, stableId: changed ? 'replacement' : 'first', relPath: parent ? ['子目录', first] : [first] }
    }
    if (cmd === 'hub_project_file_preview') {
      const name = relPath.at(-1)
      const image = name === first && mode === '缩略图'
      const beforeRefresh = !changed
      if (mode === '在途正文' && name === first && beforeRefresh) await blocked
      return { folderId, relPath, name, kind: image ? 'image' : 'text', ext: image ? 'png' : 'txt',
        text: name === first ? beforeRefresh ? '旧件正文' : '替换件' : '第二份合同',
        streamUrl: image ? changed ? 'preview://new' : 'preview://old' : undefined,
        sizeBytes: 10, warnings: [], pages: [], rows: [], archiveEntries: [] }
    }
    return original(cmd, args)
  })
  await mount()
  await act(async () => { fireEvent.click(screen.getByTitle('缩略图')) })
  const tile = (name: string) => document.querySelector<HTMLButtonElement>(`.hub-thumb-tile[title="${name}"]`)!
  const enter = () => act(async () => { fireEvent.doubleClick(tile('子目录')) })
  if (parent) await enter()
  if (mode !== '缩略图') {
    await act(async () => { fireEvent.click(tile(first)) })
    if (mode === '正文') expect(screen.getByText('旧件正文')).toBeTruthy()
    else expect(send.mock.calls.some(([cmd]) => cmd === 'hub_project_file_preview')).toBe(true)
  } else expect(tile(first).querySelector('img')?.getAttribute('src')).toBe('preview://old')
  if (parent) await act(async () => { fireEvent.click(screen.getByTitle('返回上一级 (Backspace)')) })
  await act(async () => { fireEvent.click(tile('合同.txt')) })
  expect(screen.getByText('第二份合同')).toBeTruthy()
  send.mockClear()
  changed = true
  await act(async () => { fireEvent.click(screen.getByTitle('刷新当前目录')) })
  await act(async () => { release() })
  if (parent) await enter()
  if (mode === '缩略图') {
    expect(tile(first).querySelector('img')?.getAttribute('src')).toBe('preview://new')
    return
  }
  await act(async () => { fireEvent.click(tile(first)) })
  expect(screen.queryByText('旧件正文')).toBeNull()
  expect(screen.queryByText('替换件')).toBeNull()
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve').at(-1)?.[1]).toMatchObject({
    query: { folderId: 'f1', selector: { by: 'record', stableId: 'first' } },
  })
})

it('预览后右键指派复核原记录，原件已移走时不能把同名条目送进指派页', async () => {
  await nested('f2')
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const reply = await original(cmd, args)
    if (cmd !== 'hub_target_resolve') return reply
    const { query } = args as {query: {selector: {by: string}}}
    return query.selector.by === 'record' ? { ...reply as object, relPath: ['迁移后.txt'] } :
      { ...reply as object, stableId: 'replacement' }
  })
  send.mockClear()
  fireEvent.contextMenu(node('f2', 3))
  await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: '指派联系人' })) })
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_target_resolve')?.[1]).toMatchObject({
    query: { folderId: 'f2', selector: { by: 'record', stableId: 'obj-f2' } },
  })
  expect(screen.queryByLabelText('选择联系人')).toBeNull()
  expect(screen.queryByText('f2 正文')).toBeNull()
})

it.each(['根目录', '进入二级', '返回上级', '面包屑'])('重开恢复列表浏览位置（%s），不误选父目录', async action => {
  const { mount } = await nested('f2')
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const reply = await original(cmd, args)
    if (cmd !== 'hub_target_resolve') return reply
    const { query } = args as {query: {kind: string; selector: {relPath?: string[]; stableId?: string}}}
    if (query.kind !== 'folder') return reply
    const depth = query.selector.relPath?.length ?? Number(query.selector.stableId?.at(-1))
    return { ...reply as object, relPath: path.slice(0, depth), stableId: 'dir-' + depth }
  })
  await act(async () => { fireEvent.click(screen.getByTitle('详细列表')) })
  await act(async () => { fireEvent.change(root(), { target: { value: 'f1' } }) })
  await act(async () => { fireEvent.change(root(), { target: { value: 'f2' } }) })
  if (action !== '根目录') {
    for (let depth = 0; depth < 2; depth++) {
      await act(async () => { fireEvent.click(screen.getByText('进入')) })
    }
    if (action === '返回上级') await act(async () => { fireEvent.keyDown(window, { key: 'Backspace' }) })
    if (action === '面包屑') await act(async () => { fireEvent.click(screen.getByRole('button', { name: '客户' })) })
  }
  const depth = action === '根目录' ? 0 : action === '进入二级' ? 2 : 1
  const crumbs = () => Array.from(document.querySelectorAll('.hub-thumbs-crumb'), el => el.textContent)
  expect(crumbs()).toEqual(path.slice(0, depth))
  expect(JSON.stringify(localStorage)).not.toMatch(/客户|归档|合同/)
  cleanup()
  send.mockClear()
  await mount()
  await waitFor(() => expect(root().value).toBe('f2'))
  await waitFor(() => expect(crumbs()).toEqual(path.slice(0, depth)))
  expect(document.querySelector('.hub-dir-row--selected')).toBeNull()
  expect(send.mock.calls.find(([cmd]) => cmd === 'hub_target_resolve')?.[1]).toMatchObject({
    query: { folderId: 'f2', kind: 'folder', selector: { by: 'record', stableId: 'dir-' + depth } },
  })
})

it('顶部项目档案带位于缩放视口外可收起展开，空白画布拖放创建引用，低缩放隐藏网格且缩略卡保留按钮语义与元信息', async () => {
  const { mount, writes } = fixture()
  await mount()
  const ledger = document.querySelector<HTMLElement>('.hub-pcanvas-ledger')!
  expect(ledger).toBeTruthy()
  expect(ledger.closest('.hub-pcanvas-viewport')).toBeNull()
  expect(document.querySelector('.hub-pcanvas-left')).toBeNull()
  expect(screen.getByPlaceholderText('+ 添加待办，回车保存')).toBeTruthy()

  // 顶部档案带与目录浮窗双入口同步收起/展开
  const collapseBtn = within(ledger).getByTitle('收起档案带')
  expect(collapseBtn.getAttribute('aria-expanded')).toBe('true')
  fireEvent.click(collapseBtn)
  expect(screen.queryByPlaceholderText('+ 添加待办，回车保存')).toBeNull()
  const expandBtn = within(ledger).getByTitle('展开档案带')
  expect(expandBtn.getAttribute('aria-expanded')).toBe('false')
  fireEvent.click(expandBtn)
  expect(screen.getByPlaceholderText('+ 添加待办，回车保存')).toBeTruthy()

  // 收起档案带后按 Shift+T 仍应展开待办区
  fireEvent.click(within(ledger).getByTitle('收起档案带'))
  expect(screen.queryByPlaceholderText('+ 添加待办，回车保存')).toBeNull()
  fireEvent.keyDown(window, { key: 'T', shiftKey: true })
  expect(screen.getByPlaceholderText('+ 添加待办，回车保存')).toBeTruthy()
  expect(within(ledger).getByTitle('收起档案带').getAttribute('aria-expanded')).toBe('true')
  fireEvent.keyDown(window, { key: 'T', shiftKey: true })

  // 空白画布区域（.hub-pcanvas-canvas-area）拖放文件应成功创建画布引用卡片
  const canvasArea = document.querySelector<HTMLElement>('.hub-pcanvas-canvas-area')!
  const filePill = document.querySelector<HTMLElement>('[data-canvas-node-key="node:f1::合同.txt"] .hub-pcanvas-node-pill')!
  const dt = { dropEffect: '', effectAllowed: '', setData: vi.fn(), getData: () => '', types: [] as string[] }
  fireEvent.dragStart(filePill, { dataTransfer: dt })
  fireEvent.dragOver(canvasArea, { dataTransfer: dt })
  expect(dt.dropEffect).toBe('link')
  await act(async () => { fireEvent.drop(canvasArea, { dataTransfer: dt, clientX: 320, clientY: 220 }) })
  expect(writes.some(m => m.freeCards.some(c => c.kind === 'reference'))).toBe(true)

  // 低缩放自动隐藏细经纬网格
  const stage = document.querySelector<HTMLElement>('.hub-pcanvas-stage')!
  expect(stage.getAttribute('data-low-zoom')).toBeNull()
  for (let i = 0; i < 6; i++) fireEvent.click(screen.getByTitle('缩小'))
  expect(stage.getAttribute('data-low-zoom')).toBe('true')

  // 缩略图保留按钮语义、aria-pressed 与扩展名/元信息
  await act(async () => { fireEvent.click(screen.getByTitle('缩略图')) })
  const grid = screen.getByRole('list')
  const buttons = within(grid).getAllByRole('button')
  expect(buttons.length).toBeGreaterThan(0)
  expect(buttons[0]!.getAttribute('aria-pressed')).toBe('false')
  expect(buttons[0]!.querySelector('.hub-thumb-ext')?.textContent).toBe('TXT')
  expect(buttons[0]!.querySelector('.hub-thumb-footer')?.textContent).toContain('TXT')
})
