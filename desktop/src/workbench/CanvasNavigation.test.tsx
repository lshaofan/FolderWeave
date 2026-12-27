// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset(); localStorage.clear() })
const folder = (key: string) => document.querySelector<HTMLButtonElement>('[data-canvas-node-key="' + key + '"] :is(.hub-pcanvas-folder-toggle,.hub-pcanvas-node-pill)')!
const stage = () => document.querySelector<HTMLElement>('.hub-pcanvas-stage')!
const viewport = () => stage().querySelector<HTMLElement>('.hub-pcanvas-viewport')!
const primary = 'folder:f1'
const first = 'node:f1::合同'
const second = 'node:f1::合同/图纸'
const sibling = 'node:f1::合同归档'
const leaf = 'node:f1::合同/图纸/第三层文件夹'
const button = (name: string) => screen.getByRole('button', { name })
const crumbs = () => screen.getByRole('navigation', { name: '聚焦路径' })
function tree() {
  const data = fixture()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    const { folderId, relPath } = args as { folderId: string; relPath: string[] }
    if (cmd !== 'hub_project_folder_entries' || folderId !== 'f1') return original(cmd, args)
    const names = [['合同', '合同归档'], ['图纸'], ['第三层文件夹'], ['回执.txt']][relPath.length] ?? []
    return { folderId, relPath, totalCount: names.length, truncated: false, entries: names.map(name => ({
      name, kind: name.endsWith('txt') ? 'file' : 'folder', relPath: [...relPath, name], ext: '', childCount: null, sizeBytes: null,
    })) }
  })
  return data
}

it('双击首击展开后位置变化，第二击落在空白也进入目录，真正空白仍可新建便笺', async () => {
  const { mount, writes } = tree()
  await mount()
  const mouse = { clientX: 233, clientY: 51 }
  fireEvent.pointerDown(folder(first), mouse)
  fireEvent.click(folder(first), { ...mouse, detail: 1 })
  await waitFor(() => expect(folder(second)).toBeTruthy())
  fireEvent.pointerDown(stage(), mouse)
  fireEvent.click(stage(), { ...mouse, detail: 2 })
  fireEvent.doubleClick(stage(), { ...mouse, detail: 2 })
  expect(writes).toHaveLength(0)
  expect(crumbs().textContent).toContain('合同')
  expect(folder(sibling)).toBeNull()
  fireEvent.keyDown(folder(first), { key: 'Escape' })
  expect(folder(sibling)).toBeTruthy()
  await act(async () => {
    fireEvent.click(stage(), { ...mouse, detail: 1 })
    fireEvent.click(stage(), { ...mouse, detail: 2 })
    fireEvent.doubleClick(stage(), { ...mouse, detail: 2 })
  })
  expect(writes[0]?.freeCards[0]?.kind).toBe('note')
})

it('嵌套三层按原视口逐层返回，面包屑保留上层多选和缩放', async () => {
  const { mount, writes } = tree()
  await mount()
  fireEvent.click(folder(sibling), { metaKey: true })
  fireEvent.click(folder(first), { metaKey: true })
  const origin = viewport().style.transform
  for (const key of [first, second, leaf]) {
    await act(async () => { fireEvent.doubleClick(folder(key)) })
    fireEvent.click(button('放大'))
  }
  expect(crumbs().textContent).toContain('第三层文件夹')
  fireEvent.keyDown(folder(leaf), { key: 'Escape' })
  expect(crumbs().textContent).not.toContain('第三层文件夹')
  expect(crumbs().textContent).toContain('图纸')
  fireEvent.click(within(crumbs()).getByRole('button', { name: '档案项目' }))
  expect(viewport().style.transform).toBe(origin)
  expect(folder(first).classList.contains('hub-multi-selected')).toBe(true)
  expect(folder(sibling).classList.contains('hub-multi-selected')).toBe(true)
  expect(writes).toHaveLength(0)
})

it('箭头沿实际父子和同级节点移动，输入法、表单和本画布搜索优先', async () => {
  const { mount } = tree()
  await mount()
  const key = (key: string) => fireEvent.keyDown(document.activeElement!, { key })
  folder(primary).focus()
  key('ArrowRight')
  expect(document.activeElement).toBe(folder(first))
  key('ArrowDown')
  expect(document.activeElement).toBe(folder(sibling))
  key('ArrowUp')
  expect(document.activeElement).toBe(folder(first))
  fireEvent.keyDown(folder(first), { key: 'ArrowLeft', isComposing: true })
  expect(document.activeElement).toBe(folder(first))
  key('ArrowLeft')
  expect(document.activeElement).toBe(folder(primary))
  await act(async () => { fireEvent.keyDown(folder(primary), { shiftKey: true, key: '@', code: 'Digit2' }) })
  expect(crumbs()).toBeTruthy()
  fireEvent.keyDown(window, { metaKey: true, key: 'f' })
  const input = screen.getByLabelText('本画布搜索词')
  fireEvent.change(input, { target: { value: '合同.txt' } })
  expect(folder('node:f2::合同.txt')?.closest('[data-find-current]')).toBeTruthy()
  fireEvent.keyDown(input, { key: 'Escape' })
  expect(crumbs()).toBeTruthy()
  fireEvent.keyDown(window, { key: 'Escape' })
  expect(screen.queryByRole('navigation', { name: '聚焦路径' })).toBeNull()
})

it('双侧只调整目录，已锁卡片坐标和各布局缩放在来回切换时不变', async () => {
  const { mount, meta, writes } = tree()
  meta().freeCards.push({ id: 'manual', kind: 'text', x: -127, y: 388, title: '排版', content: '内容', createdAt: 1, color: '' })
  await mount()
  const card = () => stage().querySelector<HTMLElement>('[data-canvas-node-key="card:manual"]')!
  fireEvent.click(button('锁定位置'))
  const start = viewport().style.transform
  fireEvent.click(button('切换双侧展开'))
  expect(folder('folder:f2').closest('[data-branch-side="left"]')).toBeTruthy()
  expect(folder(primary).closest('[data-branch-side="right"]')).toBeTruthy()
  expect(card().style.left).toBe('-127px')
  expect(card().style.top).toBe('388px')
  fireEvent.pointerDown(card().querySelector('header')!, { clientX: 90, clientY: 90 })
  fireEvent.pointerMove(window, { clientX: 150, clientY: 100 })
  fireEvent.pointerUp(window)
  expect(writes).toHaveLength(0)
  fireEvent.click(button('放大'))
  const both = viewport().style.transform
  fireEvent.click(button('切换单侧展开'))
  expect(viewport().style.transform).toBe(start)
  expect(folder('folder:f2').closest('[data-branch-side="right"]')).toBeTruthy()
  fireEvent.click(button('切换双侧展开'))
  expect(viewport().style.transform).toBe(both)
  cleanup()
  await mount()
  expect(button('切换单侧展开')).toBeTruthy()
  expect(button('解锁位置')).toBeTruthy()
  expect(card().style.left).toBe('-127px')
  expect(JSON.stringify(localStorage)).not.toContain('合同')
  expect(writes).toHaveLength(0)
})

it('只读可查看键位和临时切布局，表单、输入法和撤权不触发旧聚焦或写入', async () => {
  const { mount, writes } = tree()
  await mount('readOnly')
  fireEvent.click(button('查看键位'))
  expect(screen.getByText('Shift+1')).toBeTruthy()
  fireEvent.keyDown(button('查看键位'), { key: 'Escape' })
  expect(screen.queryByText('Shift+1')).toBeNull()
  fireEvent.click(button('切换双侧展开'))
  expect(localStorage.length).toBe(0)
  fireEvent.keyDown(folder(first), { key: 'Enter', isComposing: true })
  expect(screen.queryByRole('navigation', { name: '聚焦路径' })).toBeNull()
  await act(async () => { fireEvent.doubleClick(folder(first)) })
  expect(crumbs().textContent).toContain('合同')
  send.mockImplementationOnce(() => new Promise(() => {}))
  await act(async () => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  expect(screen.queryByRole('navigation', { name: '聚焦路径' })).toBeNull()
  expect(document.body.innerHTML).not.toContain('合同归档')
  fireEvent.keyDown(window, { key: 'Escape' })
  expect(folder(first)).toBeNull()
  expect(writes).toHaveLength(0)
})

it('适应全图包含负坐标卡片和图形边缘，输入区域的组合键不改变视口', async () => {
  const { mount, meta } = tree()
  meta().freeCards.push({ id: 'sticky', kind: 'note', x: -800, y: 0, title: '便笺', content: '保留输入', createdAt: 1, color: '' })
  await mount()
  stage().getBoundingClientRect = () => new DOMRect(0, 0, 800, 600)
  viewport().getBoundingClientRect = () => new DOMRect(60, 45, 680, 510)
  stage().querySelector<HTMLElement>('.hub-pcanvas-graph')!.getBoundingClientRect = () => new DOMRect(60, 45, 1020, 510)
  stage().querySelector<HTMLElement>('.hub-free-card')!.getBoundingClientRect = () => new DOMRect(-620, 45, 100, 80)
  const original = viewport().style.transform
  const field = screen.getByDisplayValue('保留输入')
  fireEvent.keyDown(field, { shiftKey: true, key: '!', code: 'Digit1' })
  expect(viewport().style.transform).toBe(original)
  fireEvent.click(button('适应全图'))
  const match = viewport().style.transform.match(/scale\((.*)\)/)
  expect(Number(match?.[1])).toBeCloseTo(768 / 2000)
  expect(viewport().style.transform).toContain('translate3d(77px, -25px, 0)')
})

it('多选时查看键位不被操作条遮挡，Esc 先关键位再清空选区', async () => {
  const { mount } = tree()
  await mount()
  fireEvent.click(folder(first), { metaKey: true })
  fireEvent.click(folder(sibling), { metaKey: true })
  const toggle = button('查看键位')
  toggle.focus()
  fireEvent.click(toggle)
  expect(screen.getByText('小地图')).toBeTruthy()
  expect(screen.queryByRole('toolbar', { name: '多选批量操作' })).toBeNull()
  fireEvent.keyDown(toggle, { key: 'Escape' })
  expect(screen.queryByText('小地图')).toBeNull()
  expect(screen.getByText('已选 2 项')).toBeTruthy()
  fireEvent.keyDown(toggle, { key: 'Escape' })
  expect(screen.queryByText('已选 2 项')).toBeNull()
})

it('Tab 跳到另一个同名文件后，空格只预览当前聚焦的原件', async () => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_project_file_preview') return new Promise(() => {})
    return original(cmd, args)
  })
  await mount()
  const a = folder('node:f1::合同.txt')
  const b = folder('node:f2::合同.txt')
  fireEvent.click(a)
  fireEvent.keyDown(a, { key: ' ' })
  b.focus()
  fireEvent.keyDown(b, { key: ' ' })
  await waitFor(() => expect(send.mock.calls.filter(([name]) => name === 'hub_project_file_preview').at(-1)?.[1])
    .toMatchObject({ folderId: 'f2', relPath: ['合同.txt'], proof: { stableId: 'obj-f2' } }))
})
