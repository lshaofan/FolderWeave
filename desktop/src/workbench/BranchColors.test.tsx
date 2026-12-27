// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send } from './canvasFixture'
import { defaultNodeMeta } from './projectContextMenus'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })
const paths: Record<string, string> = {
  '': 'dir-f1', '合同': 'branch', '合同归档': 'sibling', '合同/图纸': 'nested', '合同/图纸/核对.txt': 'document',
}
const identity = (path: string) => ({
  spaceId: 's', projectId: 'p', folderId: 'f1', kind: path.endsWith('.txt') ? 'file' as const : 'folder' as const,
  stableId: paths[path]!,
})
function tree() {
  const data = fixture()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const { folderId, relPath } = args as { folderId: string; relPath: string[] }
    const { query } = args as { query?: { folderId: string; expectedRevision: number; selector: { relPath: string[]; stableId?: string } } }
    if (cmd === 'hub_target_resolve' && query?.folderId === 'f1') {
      const record = Object.keys(paths).find(path => paths[path] === query.selector.stableId)
      const path = record === undefined ? query.selector.relPath : record ? record.split('/') : []
      return { ...identity(path.join('/')), relPath: path, revision: query.expectedRevision, catalogRevision: 'tree-ticket' }
    }
    if (cmd === 'hub_canvas_targets' && query?.folderId === 'f1') {
      return { spaceId: 's', projectId: 'p', folderId: 'f1', revision: query.expectedRevision, catalogRevision: 'tree-ticket',
        entries: Object.keys(paths).map(path => ({ ...identity(path), relPath: path ? path.split('/') : [] })), unresolved: [] }
    }
    if (cmd !== 'hub_project_folder_entries' || folderId !== 'f1') return original(cmd, args)
    const names = relPath.length === 0 ? ['合同', '合同归档'] : relPath.length === 1 ? ['图纸'] : ['核对.txt']
    return { folderId, relPath, totalCount: names.length, truncated: false, entries: names.map(name => ({
      name, kind: name.endsWith('txt') ? 'file' : 'folder', relPath: [...relPath, name], ext: '', childCount: null, sizeBytes: null,
    })) }
  })
  return data
}
const node = (key: string) => document.querySelector<HTMLElement>('[data-canvas-node-key="' + key + '"]')!
const root = 'folder:f1'
const parent = 'node:f1::合同'
const sibling = 'node:f1::合同归档'
const child = 'node:f1::合同/图纸'
const file = 'node:f1::合同/图纸/核对.txt'
const color = (key: string) => node(key).closest('[data-branch-color]')?.getAttribute('data-branch-color')
const target = (key: string) => node(key).querySelector<HTMLElement>('.hub-pcanvas-folder-toggle, .hub-pcanvas-node-pill')!
const click = (name: string) => fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name }))
async function expand() {
  await waitFor(() => expect(node(parent)).toBeTruthy())
  // 重开时视图记忆可能已恢复选中目录的祖先。
  if (!node(child)) await act(async () => { fireEvent.click(target(parent)) })
  await waitFor(() => expect(node(child)).toBeTruthy())
  if (!node(file)) await act(async () => { fireEvent.click(target(child)) })
  await waitFor(() => expect(node(file)).toBeTruthy())
}
function pick(key: string, label: string) {
  fireEvent.contextMenu(target(key))
  fireEvent.click(screen.getByRole('menuitem', { name: '颜色' }))
  fireEvent.click(screen.getByRole('menuitem', { name: label }))
}
async function verified(button = '确定') {
  await waitFor(() => expect((within(screen.getByRole('dialog')).getByRole('button', { name: button }) as HTMLButtonElement).disabled).toBe(false))
}
async function apply() {
  await verified('应用颜色')
  await act(async () => { click('应用颜色') })
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
}

it('自动颜色按根稳定分配，预览只覆盖精确分支，取消不落盘，重开保留和还原多级覆盖', async () => {
  const { mount, writes, meta } = tree()
  await mount()
  await expand()
  const automatic = color(root)
  expect(automatic).toBeTruthy()
  expect(automatic).not.toBe(color('folder:f2'))
  expect(color(file)).toBe(automatic)
  expect(writes).toHaveLength(0)
  pick(parent, '红')
  expect(screen.getByRole('dialog').textContent).toContain('2 项继承')
  expect(color(file)).toBe('red')
  expect(color(sibling)).toBe(automatic)
  click('取消')
  expect(color(file)).toBe(automatic)
  expect(writes).toHaveLength(0)
  pick(child, '紫')
  await apply()
  await waitFor(() => expect(color(child)).toBe('purple'))
  pick(parent, '红')
  expect(screen.getByRole('dialog').textContent).toContain('2 项保留')
  expect(color(file)).toBe('purple')
  await apply()
  pick(root, '蓝')
  await apply()
  expect(Object.keys(meta().nodeStyles).sort()).toEqual(['target:branch', 'target:dir-f1', 'target:nested'])
  cleanup()
  await mount()
  await expand()
  expect([root, parent, sibling, child, file].map(color)).toEqual(['blue', 'red', 'blue', 'purple', 'purple'])
  pick(child, '恢复继承')
  await apply()
  expect(color(file)).toBe('red')
  pick(root, '恢复自动配色')
  await apply()
  expect(color(root)).toBe(automatic)
  expect(color(sibling)).toBe(automatic)
  expect(color(file)).toBe('red')
}, 15000)

it.each([[root, 'target:dir-f1', 'f1'], [parent, 'target:branch', '合同'], [file, 'target:document', '核对.txt']])(
  '节点 %s 添加备注、重开编辑和明确清除后画布不命中旧词', async (key, id, name) => {
    const { mount, meta } = tree()
    await mount()
    await expand()
    fireEvent.contextMenu(target(key))
    fireEvent.click(screen.getByRole('menuitem', { name: /添加备注/ }))
    const save = async (value: string) => {
      await verified()
      fireEvent.change(screen.getByPlaceholderText(/输入关于/), { target: { value } })
      click('确定')
      await waitFor(() => expect(meta().nodeStyles[id]?.note).toBe(value))
    }
    await save('回执旧词')
    cleanup()
    await mount()
    await expand()
    const marker = () => within(node(key)).getByRole('button', { name: '编辑备注 · ' + name })
    expect(marker().getAttribute('title')).toBe('回执旧词')
    fireEvent.click(marker())
    await save('更新回执')
    fireEvent.keyDown(window, { metaKey: true, key: 'f' })
    const find = (value: string) => fireEvent.change(screen.getByLabelText('本画布搜索词'), { target: { value } })
    find('回执旧词')
    expect(screen.getByText('已加载内容无匹配项')).toBeTruthy()
    find('更新回执')
    expect(node(key).hasAttribute('data-find-current')).toBe(true)
    fireEvent.click(screen.getByLabelText('退出搜索'))
    fireEvent.click(marker())
    await verified('清除备注')
    click('清除备注')
    await waitFor(() => expect(meta().nodeStyles[id]).toBeUndefined())
    expect(within(node(key)).queryByTitle('更新回执')).toBeNull()
    fireEvent.keyDown(window, { metaKey: true, key: 'f' })
    find('更新回执')
    expect(screen.getByText('已加载内容无匹配项')).toBeTruthy()
  }, 12000,
)

it('配色预览撤权立即撤回，不显示旧文件名，不提交', async () => {
  const { mount, writes, meta } = tree()
  meta().nodeStyles['target:branch'] = { ...defaultNodeMeta(), target: identity('合同'), color: 'red' }
  await mount()
  await expand()
  pick(file, '蓝')
  expect(screen.getByRole('dialog').textContent).toContain('核对.txt')
  send.mockImplementationOnce(() => new Promise(() => {}))
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(document.body.textContent).not.toContain('核对.txt')
  expect(writes).toHaveLength(0)
})

it('多选预览一次写入，批量恢复继承不清除备注，遇 Esc 不保存预览', async () => {
  const { mount, meta, writes } = tree()
  meta().nodeStyles['target:branch'] = { ...defaultNodeMeta(), target: identity('合同'), note: '核实来源' }
  await mount()
  fireEvent.click(target(parent), { metaKey: true })
  fireEvent.click(target(sibling), { metaKey: true })
  const batch = (name: string) => {
    fireEvent.contextMenu(target(parent))
    fireEvent.click(screen.getByRole('menuitem', { name: '批量设置颜色' }))
    fireEvent.click(screen.getByRole('menuitem', { name }))
  }
  batch('琥珀')
  fireEvent.keyDown(document.activeElement!, { key: 'Escape' })
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(writes).toHaveLength(0)
  batch('红')
  await apply()
  expect(writes).toHaveLength(1)
  expect(color(parent)).toBe('red')
  expect(color(sibling)).toBe('red')
  batch('恢复继承')
  await apply()
  expect(writes).toHaveLength(2)
  expect(color(parent)).toBe(color(root))
  expect(color(sibling)).toBe(color(root))
  expect(meta().nodeStyles['target:branch']?.note).toBe('核实来源')
})

it.each(['备注', '颜色'])('保存%s被拒绝时撤下目录内容、预览和标记，保留用户填写的草稿', async kind => {
  const { mount, controls, meta } = tree()
  meta().nodeStyles['target:document'] = { ...defaultNodeMeta(), target: identity('合同/图纸/核对.txt'), note: '原件备注' }
  await mount()
  await expand()
  await within(node(file)).findByTitle('原件备注')
  controls.fail = 'STALE_REVISION'
  if (kind === '颜色') {
    pick(file, '红')
    await verified('应用颜色')
    click('应用颜色')
  } else {
    fireEvent.click(within(node(file)).getByRole('button', { name: '编辑备注 · 核对.txt' }))
    await verified()
    fireEvent.change(screen.getByPlaceholderText(/输入关于/), { target: { value: '我的新输入' } })
    click('确定')
  }
  await screen.findByRole('button', { name: '刷新工作台' })
  expect(node(file)).toBeNull()
  expect(document.body.innerHTML).not.toContain('核对.txt')
  expect(document.body.innerHTML).not.toContain('原件备注')
  if (kind === '备注') expect(screen.getByDisplayValue('我的新输入')).toBeTruthy()
  else expect(screen.queryByRole('dialog')).toBeNull()
})

it('只读打开仍显示来源标记和继承颜色，禁用改色与备注修改', async () => {
  const { mount, meta, writes } = tree()
  meta().nodeStyles['f1::'] = { ...defaultNodeMeta(), color: 'pink', note: '来源标记' }
  await mount('readOnly')
  await expand()
  expect(color(file)).toBe('pink')
  expect(screen.getByTitle('来源标记')).toBeTruthy()
  fireEvent.contextMenu(target(root))
  for (const name of [/编辑备注/, '颜色']) {
    expect((screen.getByRole('menuitem', { name }) as HTMLButtonElement).disabled).toBe(true)
  }
  expect(writes).toHaveLength(0)
})

it('E 键按当前焦点打开备注，输入法合成时不打开，Esc 取消不写', async () => {
  const { mount, writes } = tree()
  await mount()
  await expand()
  const focus = target(file)
  focus.focus()
  fireEvent.keyDown(focus, { key: 'e', isComposing: true })
  expect(screen.queryByRole('dialog')).toBeNull()
  fireEvent.keyDown(focus, { key: 'e' })
  expect(screen.getByRole('dialog').textContent).toContain('核对.txt')
  fireEvent.keyDown(screen.getByPlaceholderText(/输入关于/), { key: 'Escape' })
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(writes).toHaveLength(0)
})

it('配色回执未确认时复用原请求重试，保存成功才关闭预览', async () => {
  const { mount, meta, controls } = tree()
  await mount()
  await expand()
  pick(child, '蓝')
  controls.fail = 'STORAGE_ERROR'
  await verified('应用颜色')
  click('应用颜色')
  const retry = await screen.findByRole('button', { name: '重试保存' })
  expect(screen.getByRole('dialog', { name: '配色预览' })).toBeTruthy()
  controls.fail = ''
  fireEvent.click(retry)
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  const writes = send.mock.calls.filter(([cmd]) => cmd === 'hub_project_canvas_meta_save')
  expect(writes).toHaveLength(2)
  expect(writes[1]).toEqual(writes[0])
  expect(meta().nodeStyles['target:nested']?.color).toBe('blue')
})

it.each(['备注', '颜色'])('%s 打开时禁止后台导航、命令面板和普通快捷键，取消后恢复', async kind => {
  const { mount, writes } = tree()
  await mount()
  if (kind === '备注') {
    fireEvent.keyDown(target(root), { key: 'e' })
    await verified()
    fireEvent.change(screen.getByLabelText('节点备注'), { target: { value: '未保存的来源' } })
  } else pick(root, '红')
  const dialog = screen.getByRole('dialog')
  const input = document.activeElement!
  for (const key of ['t', 'c', '1', '2', '3', '4', '5', '6', ',', 'k']) {
    const mod = key !== 't' && key !== 'c'
    for (const options of [{ metaKey: mod }, { ctrlKey: mod }]) {
      fireEvent.keyDown(input, { key, ...options })
      expect(screen.getAllByRole('dialog')).toEqual([dialog])
    }
  }
  fireEvent.keyDown(window, { key: 't' })
  fireEvent.keyDown(input, { key: 'Escape', isComposing: true })
  expect(screen.getByRole('dialog')).toBe(dialog)
  if (kind === '备注') expect(screen.getByDisplayValue('未保存的来源')).toBe(input)
  fireEvent.keyDown(input, { key: 'Escape' })
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(writes).toHaveLength(0)
  fireEvent.keyDown(window, { key: 't' })
  expect(await screen.findByPlaceholderText('添加待办，按 Enter 保存…')).toBeTruthy()
})

it.each(['子文件', '上级目录'])('显示隐藏的%s时，配色预览按实际分页统计继承与独立颜色', async mode => {
  const { mount, meta } = tree()
  const hidden = mode === '子文件' ? '合同/图纸/核对.txt' : '合同'
  meta().nodeStyles['f1::' + hidden] = { ...defaultNodeMeta(), hidden: true }
  if (mode === '上级目录') meta().nodeStyles['target:nested'] = { ...defaultNodeMeta(), target: identity('合同/图纸'), color: 'purple' }
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const q = (args as { query?: { folderId: string; relPath: string[]; showHidden: boolean } }).query
    if (cmd !== 'hub_folder_page' || q?.folderId !== 'f1') return original(cmd, args)
    const page = await original('hub_project_folder_entries', q) as { entries: { kind: string; relPath: string[] }[] }
    const entries = page.entries.filter(e => q.showHidden || e.relPath.join('/') !== hidden)
    const fileCount = entries.filter(e => e.kind === 'file').length
    return { ...page, entries, scope: 'direct', complete: true, snapshotId: q.showHidden ? 'all' : 'filtered',
      truncated: false, fileCount, folderCount: entries.length - fileCount, groupBy: 'none', groupKey: null, groups: [], offset: 0,
      matchedCount: entries.length, totalCount: entries.length, types: fileCount ? [{ key: 'text', label: '文本', count: fileCount }] : [] }
  })
  await mount()
  if (mode === '上级目录') {
    expect(node(parent)).toBeNull()
    pick(root, '红')
    expect(screen.getByRole('dialog').textContent).toContain('1 项继承，0 项保留')
    click('取消')
  }
  fireEvent.click(screen.getByTitle('显示已隐藏的文件'))
  await expand()
  pick(root, '红')
  expect(color(file)).toBe(mode === '子文件' ? 'red' : 'purple')
  expect(screen.getByRole('dialog').textContent).toContain(mode === '子文件' ? '4 项继承，0 项保留' : '2 项继承，2 项保留')
})

it.each(['备注', '配色'])('%s 编辑器双向循环焦点，背景不能接收回车，取消回到菜单来源', async kind => {
  const { mount, writes } = tree()
  await mount()
  const trigger = target(parent)
  if (kind === '备注') {
    fireEvent.contextMenu(trigger)
    fireEvent.click(screen.getByRole('menuitem', { name: /添加备注/ }))
    await verified()
    fireEvent.change(screen.getByLabelText('节点备注'), { target: { value: '保留行内输入' } })
  } else {
    pick(parent, '红')
    await verified('应用颜色')
  }
  const dialog = screen.getByRole('dialog')
  const controls = Array.from(dialog.querySelectorAll<HTMLElement>('button, textarea'))
  const first = controls[0]!
  const last = controls.at(-1)!
  last.focus()
  fireEvent.keyDown(last, { key: 'Tab' })
  expect(document.activeElement).toBe(first)
  fireEvent.keyDown(first, { key: 'Tab', shiftKey: true })
  expect(document.activeElement).toBe(last)
  fireEvent.keyDown(last, { key: 'Tab', isComposing: true })
  expect(document.activeElement).toBe(last)
  const background = screen.getByTitle('显示已隐藏的文件')
  background.focus()
  expect(dialog.contains(document.activeElement)).toBe(true)
  expect(fireEvent.keyDown(background, { key: 'Enter' })).toBe(false)
  expect(screen.getByRole('dialog')).toBe(dialog)
  click('取消')
  expect(document.activeElement).toBe(trigger)
  expect(writes).toHaveLength(0)
})

it.each(['备注', '配色'])('%s 未确认回执仍能用 Tab 到达重试并保持原操作号', async kind => {
  const { mount, controls } = tree()
  await mount()
  const trigger = target(parent)
  trigger.focus()
  controls.fail = 'STORAGE_ERROR'
  if (kind === '备注') {
    fireEvent.keyDown(trigger, { key: 'e' })
    await verified()
    fireEvent.change(screen.getByLabelText('节点备注'), { target: { value: '重试保留' } })
    click('确定')
  } else {
    pick(parent, '红')
    await verified('应用颜色')
    click('应用颜色')
  }
  const retry = await screen.findByRole('button', { name: '重试保存' })
  const dialog = screen.getByRole('dialog')
  for (let i = 0; i < 5 && document.activeElement !== retry; i++) fireEvent.keyDown(document.activeElement!, { key: 'Tab' })
  expect(document.activeElement).toBe(retry)
  fireEvent.keyDown(retry, { key: 't' })
  expect(screen.getByRole('dialog')).toBe(dialog)
  controls.fail = ''
  fireEvent.click(retry)
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  const writes = send.mock.calls.filter(([cmd]) => cmd === 'hub_project_canvas_meta_save')
  expect(writes).toHaveLength(2)
  expect(writes[1]).toEqual(writes[0])
  expect(document.activeElement).toBe(trigger)
})

it('原件改名后备注和颜色跟随身份，同名替换件保留路径置顶但不继承旧注释', async () => {
  const { mount, controls, meta, writes } = fixture()
  const endpoint = { spaceId: 's', projectId: 'p', folderId: 'f1', kind: 'file' as const, stableId: 'obj-f1' }
  meta().nodeStyles['target:obj-f1'] = Object.assign(defaultNodeMeta(), { target: endpoint, note: '核实旧词', color: 'purple' })
  const legacy = { ...defaultNodeMeta(), pinned: true, note: '路径旧词', color: 'red' }
  meta().nodeStyles['f1::合同.txt'] = legacy
  controls.fileName = '已归档.txt'
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const { folderId } = args as { folderId: string }
    if (cmd === 'hub_project_folder_entries' && folderId === 'f1') return { folderId, relPath: [], totalCount: 2, truncated: false,
      entries: ['合同.txt', controls.fileName].map(name => ({ name, relPath: [name], kind: 'file', ext: 'txt', sizeBytes: 10, childCount: null })) }
    if (cmd === 'hub_target_resolve') return { ...endpoint, revision: 1, relPath: [controls.fileName], catalogRevision: 'open-ticket' }
    return original(cmd, args)
  })
  await mount()
  const old = 'node:f1::已归档.txt'
  const replacement = 'node:f1::合同.txt'
  expect(within(node(replacement)).queryByTitle('路径旧词')).toBeNull()
  expect(color(replacement)).toBe(color(root))
  expect(await within(node(old)).findByTitle('核实旧词')).toBeTruthy()
  expect(color(old)).toBe('purple')
  fireEvent.keyDown(window, { metaKey: true, key: 'f' })
  const find = (value: string) => fireEvent.change(screen.getByLabelText('本画布搜索词'), { target: { value } })
  find('路径旧词')
  expect(screen.getByText('已加载内容无匹配项')).toBeTruthy()
  find('核实旧词')
  expect(node(old).hasAttribute('data-find-current')).toBe(true)
  fireEvent.click(screen.getByLabelText('退出搜索'))
  fireEvent.click(within(node(old)).getByTitle('核实旧词'))
  await verified('清除备注')
  click('清除备注')
  await waitFor(() => expect(writes).toHaveLength(1))
  expect(writes[0]!.nodeStyles).toEqual({ 'f1::合同.txt': legacy, 'target:obj-f1': {
    ...defaultNodeMeta(), target: { ...endpoint, catalogRevision: 'open-ticket' }, color: 'purple',
  } })
  fireEvent.keyDown(window, { metaKey: true, key: 'f' })
  find('核实旧词')
  expect(screen.getByText('已加载内容无匹配项')).toBeTruthy()
})

it('重新打开未展开的分支，画布搜索只按已核实备注补读命中路径，退出撤下临时节点', async () => {
  const { mount, meta } = tree()
  meta().nodeStyles['target:document'] = { ...defaultNodeMeta(), target: identity('合同/图纸/核对.txt'), note: '待核实日期' }
  await mount()
  expect(node(file)).toBeNull()
  fireEvent.keyDown(window, { metaKey: true, key: 'f' })
  fireEvent.change(screen.getByLabelText('本画布搜索词'), { target: { value: '待核实日期' } })
  await waitFor(() => expect(node(file)?.hasAttribute('data-find-current')).toBe(true))
  expect(within(node(file)).getByTitle('待核实日期')).toBeTruthy()
  fireEvent.click(screen.getByLabelText('退出搜索'))
  expect(node(file)).toBeNull()
  const reads = send.mock.calls.filter(([cmd]) => cmd === 'hub_project_folder_entries').map(([, body]) => body)
  expect(reads).toContainEqual(expect.objectContaining({ folderId: 'f1', relPath: ['合同'], includeName: '图纸' }))
  expect(reads).not.toContainEqual(expect.objectContaining({ folderId: 'f1', relPath: ['合同归档'] }))
})

it('旧根备注清除带完整根核验和空样式，撤销重做不补票据或写入投影', async () => {
  const { mount, meta, writes } = tree()
  const legacy = { ...defaultNodeMeta(), pinned: true, note: '旧根标记' }
  meta().nodeStyles['f1::'] = legacy
  meta().nodeStyles['legacy-root:archive'] = { ...defaultNodeMeta(), note: '隔离标记' }
  const original = structuredClone(meta())
  await mount()
  expect(screen.queryByTitle('隔离标记')).toBeNull()
  fireEvent.click(screen.getByTitle('旧根标记'))
  expect(send).toHaveBeenCalledWith('hub_target_resolve', expect.objectContaining({ query: expect.objectContaining({
    expectedRevision: 1, kind: 'folder', folderId: 'f1', selector: { by: 'entry', relPath: [] },
  }) }))
  await verified('清除备注')
  await act(async () => { click('清除备注') })
  expect(writes[0]!.nodeStyles).toEqual({ ...original.nodeStyles, 'target:dir-f1': {
    ...defaultNodeMeta(), target: { ...identity(''), catalogRevision: 'tree-ticket' },
  } })
  expect(meta().nodeStyles['f1::']).toEqual({ ...legacy, note: '' })
  const cleared = structuredClone(meta())
  expect(screen.queryByTitle('旧根标记')).toBeNull()
  await act(async () => { fireEvent.click(screen.getByRole('button', { name: '撤销画布操作' })) })
  expect(writes[1]).toEqual(original)
  expect(screen.getByTitle('旧根标记')).toBeTruthy()
  await act(async () => { fireEvent.click(screen.getByRole('button', { name: '重做画布操作' })) })
  expect(writes[2]).toEqual(cleared)
  expect(screen.queryByTitle('旧根标记')).toBeNull()
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve')).toHaveLength(1)
})

it.each(['同名换件', '撤权'])('编辑开始时核验仍在途，%s后不写入旧备注，不接受核验前输入', async reason => {
  const { mount, meta, writes } = tree()
  const prior = identity('合同/图纸/核对.txt')
  meta().nodeStyles['target:document'] = { ...defaultNodeMeta(), target: prior, note: '已归档的说明' }
  await mount()
  await expand()
  const marker = await within(node(file)).findByTitle('已归档的说明')
  let finish!: (value: unknown) => void
  send.mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
  fireEvent.click(marker)
  expect(send.mock.calls.at(-1)?.[0]).toBe('hub_target_resolve')
  fireEvent.change(screen.getByLabelText('节点备注'), { target: { value: '未落盘备注' } })
  click('确定')
  expect(writes).toHaveLength(0)
  if (reason === '撤权') {
    send.mockImplementationOnce(() => new Promise(() => {}))
    await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  }
  await act(async () => {
    finish({ ...prior, stableId: reason === '撤权' ? prior.stableId : 'replacement',
      relPath: ['合同', '图纸', '核对.txt'], revision: 1, catalogRevision: 'tree-ticket' })
  })
  expect(writes).toHaveLength(0)
  expect(screen.queryByDisplayValue('未落盘备注')).toBeNull()
  expect((screen.getByLabelText('未保存的草稿') as HTMLTextAreaElement).value).toBe('')
  expect(document.body.innerHTML).not.toContain('已归档的说明')
  expect(document.body.innerHTML).not.toContain('核对.txt')
  expect((screen.getByRole('button', { name: '确定' }) as HTMLButtonElement).disabled).toBe(true)
})

it('备注按 Unicode 字符计数，超限禁提交且保留输入，合法边界不截断', async () => {
  const { mount, writes } = tree()
  await mount()
  fireEvent.keyDown(target(parent), { key: 'e' })
  await verified()
  const input = screen.getByLabelText('节点备注')
  const limit = '🌱'.repeat(4096)
  fireEvent.change(input, { target: { value: limit + '叶' } })
  click('确定')
  expect(screen.getByDisplayValue(limit + '叶')).toBeTruthy()
  expect(writes).toHaveLength(0)
  expect(screen.getByText(/最多 4096/)).toBeTruthy()
  fireEvent.change(input, { target: { value: limit } })
  await act(async () => { click('确定') })
  expect(writes[0]?.nodeStyles['target:branch']?.note).toBe(limit)
})

it('同根多选逐一核验，同批目录修订变化不应用半份颜色', async () => {
  const { mount, writes } = tree()
  await mount()
  const original = send.getMockImplementation()!
  let release!: () => void
  let reads = 0
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_target_resolve') return original(cmd, args)
    const index = ++reads
    if (index === 1) await new Promise<void>(resolve => { release = resolve })
    const result = await original(cmd, args) as object
    return { ...result, catalogRevision: 'catalog-' + index }
  })
  fireEvent.click(target(parent), { metaKey: true })
  fireEvent.click(target(sibling), { metaKey: true })
  fireEvent.contextMenu(target(parent))
  fireEvent.click(screen.getByRole('menuitem', { name: '批量设置颜色' }))
  fireEvent.click(screen.getByRole('menuitem', { name: '红' }))
  click('应用颜色')
  expect(reads).toBe(1)
  expect(writes).toHaveLength(0)
  await act(async () => { release() })
  expect(reads).toBe(2)
  expect(writes).toHaveLength(0)
  expect(screen.queryByRole('dialog')).toBeNull()
  expect(node(parent)).toBeNull()
})

it('已有别名按记录核对原 ID，改色和清除备注不新建当前目录的另一条身份', async () => {
  const { mount, meta, writes } = tree()
  const prior = { ...identity('合同'), stableId: 'old-space-alias' }
  meta().nodeStyles['target:old-space-alias'] = { ...defaultNodeMeta(), target: prior, note: '旧空间签收' }
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const { query } = args as { query?: { expectedRevision: number; selector?: { by: string } } }
    if (cmd === 'hub_target_resolve' && query?.selector?.by === 'record') return {
      ...prior, relPath: ['合同'], catalogRevision: 'verified-alias', revision: query.expectedRevision,
    }
    if (cmd === 'hub_canvas_targets') return { ...await original(cmd, args) as object,
      entries: [{ ...prior, relPath: ['合同'] }] }
    return original(cmd, args)
  })
  await mount()
  await screen.findByTitle('旧空间签收')
  pick(parent, '红')
  await verified('应用颜色')
  await act(async () => { click('应用颜色') })
  expect(writes[0]?.nodeStyles).toEqual({ 'target:old-space-alias': {
    ...defaultNodeMeta(), target: { ...prior, catalogRevision: 'verified-alias' }, note: '旧空间签收', color: 'red',
  } })
  fireEvent.click(await screen.findByTitle('旧空间签收'))
  await verified('清除备注')
  await act(async () => { click('清除备注') })
  expect(writes[1]?.nodeStyles['target:old-space-alias']).toMatchObject({ note: '', color: 'red' })
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve').map(([, body]) => body)).toEqual([1, 2].map(expectedRevision =>
    expect.objectContaining({ query: expect.objectContaining({ expectedRevision, selector: { by: 'record', stableId: prior.stableId } }) })))
})

it('旧记录核验同名但祖先不同时拒绝提交，不按当前文件名另建备注', async () => {
  const { mount, meta, writes } = tree()
  const prior = identity('合同/图纸/核对.txt')
  meta().nodeStyles['target:document'] = { ...defaultNodeMeta(), target: prior, note: '旧位置的说明' }
  await mount()
  await expand()
  const marker = await screen.findByTitle('旧位置的说明')
  send.mockImplementationOnce(async () => ({ ...prior, relPath: ['合同归档', '图纸', '核对.txt'], revision: 1, catalogRevision: 'moved' }))
  fireEvent.click(marker)
  fireEvent.change(screen.getByLabelText('节点备注'), { target: { value: '保留草稿' } })
  await act(async () => { click('确定') })
  expect(writes).toHaveLength(0)
  expect(screen.queryByDisplayValue('保留草稿')).toBeNull()
  expect((screen.getByLabelText('未保存的草稿') as HTMLTextAreaElement).value).toBe('')
  expect(node(file)).toBeNull()
})

it.each(['首次打开', '展开子目录', '空批次'])('%s时同根标记尚未核实，E、菜单和多选不写不撤权', async mode => {
  const { mount, meta, writes } = tree()
  meta().nodeStyles['target:branch'] = { ...defaultNodeMeta(), target: identity('合同'), note: '核实再写' }
  const original = send.getMockImplementation()!
  let hold = mode !== '展开子目录'
  let release!: () => void
  send.mockImplementation(async (cmd, args) => {
    const result = await original(cmd, args)
    if (cmd === 'hub_canvas_targets' && hold) {
      if (mode === '空批次') return { ...result as object, entries: [], unresolved: [] }
      await new Promise<void>(resolve => { release = resolve })
    }
    return result
  })
  await mount()
  if (!hold) {
    await screen.findByTitle('核实再写')
    hold = true
    fireEvent.click(target(parent))
    await waitFor(() => expect(node(child)).toBeTruthy())
  }
  // 手动展开目录会读取一次定位记录，后续标记操作不能额外发起核验。
  const resolves = () => send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve')
  const beforeEdit = resolves().length
  fireEvent.keyDown(target(parent), { key: 'e' })
  expect(screen.queryByRole('dialog')).toBeNull()
  fireEvent.contextMenu(target(parent))
  for (const name of [/备注/, '颜色']) expect((screen.getByRole('menuitem', { name }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.keyDown(document.activeElement!, { key: 'Escape' })
  fireEvent.click(target(parent), { metaKey: true })
  fireEvent.click(target(sibling), { metaKey: true })
  fireEvent.contextMenu(target(parent))
  expect((screen.getByRole('menuitem', { name: '批量设置颜色' }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.keyDown(document.activeElement!, { key: 'Escape' })
  expect(writes).toHaveLength(0)
  expect(node(parent)).toBeTruthy()
  expect(resolves()).toHaveLength(beforeEdit)
  if (mode !== '空批次') {
    await act(async () => { release() })
    await screen.findByTitle('核实再写')
    fireEvent.keyDown(target(parent), { key: 'e' })
    expect(screen.getByDisplayValue('核实再写')).toBeTruthy()
  }
})

it.each(['E', '右键'])('首次%s打开备注核验完前不可输入或排队提交，取消后回包不串入下一件', async entry => {
  const { mount, writes } = tree()
  await mount()
  let release!: () => void
  send.mockImplementationOnce(() => new Promise(resolve => {
    release = () => resolve({ ...identity('合同'), stableId: 'replacement', relPath: ['合同'], revision: 1, catalogRevision: 'later' })
  }))
  if (entry === 'E') fireEvent.keyDown(target(parent), { key: 'e' })
  else {
    fireEvent.contextMenu(target(parent))
    fireEvent.click(screen.getByRole('menuitem', { name: /添加备注/ }))
  }
  const input = screen.getByLabelText('节点备注') as HTMLTextAreaElement
  expect(input.readOnly).toBe(true)
  expect((screen.getByRole('button', { name: '确定' }) as HTMLButtonElement).disabled).toBe(true)
  fireEvent.change(input, { target: { value: '第一件的输入' } })
  expect(input.value).toBe('')
  click('确定')
  if (entry === 'E') fireEvent.keyDown(input, { key: 'Escape' })
  else click('取消')
  expect(screen.queryByRole('dialog')).toBeNull()
  await act(async () => { fireEvent.keyDown(target(sibling), { key: 'e' }) })
  const next = screen.getByLabelText('节点备注') as HTMLTextAreaElement
  expect(next.readOnly).toBe(false)
  fireEvent.change(next, { target: { value: '第二件的输入' } })
  await act(async () => { release() })
  expect(writes).toHaveLength(0)
  expect(next.value).toBe('第二件的输入')
  await act(async () => { click('确定') })
  expect(writes).toHaveLength(1)
  expect(Object.keys(writes[0]!.nodeStyles)).toEqual(['target:sibling'])
  expect(writes[0]!.nodeStyles['target:sibling']?.note).toBe('第二件的输入')
})

it('首次多选等最后一件核验完才能应用，不自动补发核验前的点击', async () => {
  const { mount, writes } = tree()
  await mount()
  const original = send.getMockImplementation()!
  let finish!: () => void
  let count = 0
  send.mockImplementation(async (cmd, args) => {
    const answer = await original(cmd, args)
    if (cmd === 'hub_target_resolve' && ++count === 2) {
      return new Promise(resolve => { finish = () => resolve({ ...answer as object, stableId: 'replacement' }) })
    }
    return answer
  })
  fireEvent.click(target(parent), { metaKey: true })
  fireEvent.click(target(sibling), { metaKey: true })
  fireEvent.contextMenu(target(parent))
  fireEvent.click(screen.getByRole('menuitem', { name: '批量设置颜色' }))
  await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: '红' })) })
  expect(count).toBe(2)
  const apply = screen.getByRole('button', { name: '应用颜色' }) as HTMLButtonElement
  expect(apply.disabled).toBe(true)
  fireEvent.click(apply)
  await act(async () => { finish() })
  expect(writes).toHaveLength(0)
  expect(apply.disabled).toBe(false)
  click('取消')
  expect(writes).toHaveLength(0)
})

it('已有备注复核中不能清除，焦点停在取消时完成核验不会跳回输入框', async () => {
  const { mount, writes, meta } = tree()
  meta().nodeStyles['target:branch'] = { ...defaultNodeMeta(), note: '原备注', target: identity('合同') }
  await mount()
  const marker = await screen.findByTitle('原备注')
  let finish!: () => void
  send.mockImplementationOnce(() => new Promise(resolve => {
    finish = () => resolve({ ...identity('合同'), relPath: ['合同'], revision: 1, catalogRevision: 'verified' })
  }))
  fireEvent.click(marker)
  const clear = screen.getByRole('button', { name: '清除备注' }) as HTMLButtonElement
  const cancel = screen.getByRole('button', { name: '取消' }) as HTMLButtonElement
  expect(clear.disabled).toBe(true)
  expect(cancel.disabled).toBe(false)
  fireEvent.click(clear)
  cancel.focus()
  await act(async () => { finish() })
  expect(writes).toHaveLength(0)
  expect(clear.disabled).toBe(false)
  expect(document.activeElement).toBe(cancel)
})

it('首次取证完成后原件被替换，拒写并保留草稿和编辑时锁定的原 ID', async () => {
  const { mount, writes, controls } = tree()
  await mount()
  await act(async () => { fireEvent.keyDown(target(parent), { key: 'e' }) })
  const input = screen.getByLabelText('节点备注') as HTMLTextAreaElement
  expect(input.readOnly).toBe(false)
  expect(document.activeElement).toBe(input)
  fireEvent.change(input, { target: { value: '仍属于原件' } })
  controls.fail = 'IDENTITY_CHANGED'
  await act(async () => { click('确定') })
  expect(screen.getByDisplayValue('仍属于原件')).toBeTruthy()
  expect((screen.getByRole('button', { name: '确定' }) as HTMLButtonElement).disabled).toBe(true)
  expect(send.mock.calls.filter(([cmd]) => cmd === 'hub_target_resolve')).toHaveLength(1)
  expect(writes[0]?.nodeStyles['target:branch']?.target).toEqual({ ...identity('合同'), catalogRevision: 'tree-ticket' })
  expect(node(parent)).toBeNull()
})
