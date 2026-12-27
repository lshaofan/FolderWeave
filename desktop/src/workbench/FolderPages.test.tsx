// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { fixture, send } from './canvasFixture'
import type { FolderQuery } from '../bridge/hubFolderPage'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })

const entry = (name: string, parent: string[] = [], folder = false) => ({
  name, relPath: [...parent, name], kind: folder ? 'folder' : 'file', ext: folder ? '' : 'txt',
  sizeBytes: folder ? null : 1, childCount: null, modifiedAt: null,
})
const docs = { key: 'document', label: '文档', count: 202 }
const dirs = { key: 'folder', label: '目录', count: 1 }
function listing(q: FolderQuery) {
  const offset = q.offset ?? 0
  const rows = [entry('合同.txt'), ...Array.from({ length: 201 }, (_, i) => entry('文件' + (i + 1) + '.txt'))]
  const items = q.groupKey === 'folder' ? [entry('子目录', [], true)]
    : q.groupKey ? rows : [entry('子目录', [], true), ...rows]
  return { folderId: q.folderId, relPath: q.relPath, scope: 'direct', snapshotId: q.snapshotId ?? 's-' + q.groupBy,
    complete: true, totalCount: 203, fileCount: 202, folderCount: 1, groupBy: q.groupBy, groupKey: q.groupKey ?? null,
    types: [docs], groups: q.groupBy === 'none' ? [] : [docs, dirs], matchedCount: items.length, offset,
    entries: q.summaryOnly ? [] : items.slice(offset, offset + 200), truncated: !!q.summaryOnly || items.length > offset + 200 }
}
function setup(read: (q: FolderQuery) => unknown = listing) {
  const { mount, controls } = fixture()
  const fallback = send.getMockImplementation()!
  const pages: FolderQuery[] = []
  send.mockImplementation(async (cmd, args) => {
    if (cmd !== 'hub_folder_page') return fallback(cmd, args)
    const { query } = args as { query: FolderQuery }
    if (query.folderId === 'f2') throw 'Command hub_folder_page not found'
    pages.push(query)
    return read(query)
  })
  return { mount, pages, controls }
}
const root = () => within(document.querySelector<HTMLElement>('.hub-pcanvas-folder-root')!)
const toggle = () => fireEvent.click(document.querySelector('.hub-pcanvas-folder-toggle')!)
const choose = (name: string, value: string) => fireEvent.change(root().getByLabelText(name), { target: { value } })

it('折叠复用本层可见统计，仅主动刷新时读摘要，子目录不递归扫描', async () => {
  const { mount, pages } = setup()
  await mount('readOnly')
  expect(await root().findByText('文档 202')).toBeTruthy()
  expect(screen.getByRole('button', { name: '读取子目录的统计' })).toBeTruthy()
  toggle()
  expect(root().getByText('本层 · 202 个文件 · 1 个目录')).toBeTruthy()
  expect(pages).toHaveLength(1)
  fireEvent.click(root().getByLabelText('刷新目录'))
  await waitFor(() => expect(pages.at(-1)?.summaryOnly).toBe(true))
  toggle()
  expect(await screen.findByText('子目录', { selector: '.hub-pcanvas-node-name' })).toBeTruthy()
  expect(pages.at(-1)).toMatchObject({ snapshotId: 's-none', relPath: [] })
  expect(pages).toHaveLength(3)
})

it('按类型筛选后在同一目录快照读第 201 项，清除分组恢复文件夹', async () => {
  const { mount, pages } = setup()
  await mount('readOnly')
  choose('目录分组', 'type')
  await root().findByLabelText('选择分组')
  choose('选择分组', 'document')
  await waitFor(() => expect(screen.queryByTitle('子目录')).toBeNull())
  fireEvent.click(root().getByLabelText('下一页'))
  expect(await screen.findByTitle('文件201.txt')).toBeTruthy()
  expect(pages.at(-1)).toMatchObject({ snapshotId: 's-type', offset: 200, groupBy: 'type', groupKey: 'document' })
  choose('目录分组', 'none')
  expect(await screen.findByText('子目录', { selector: '.hub-pcanvas-node-name' })).toBeTruthy()
  expect(pages.at(-1)?.snapshotId).toBeUndefined()
  expect(pages.at(-1)?.groupKey).toBeUndefined()
})

it('部分读取无结果时提示统计未完成，不能报告空文件夹或回退到旧命令', async () => {
  const { mount } = setup(q => ({ ...listing(q), entries: [], complete: false, types: [], matchedCount: 0,
    fileCount: 0, folderCount: 0, totalCount: 0, truncated: false }))
  await mount('readOnly')
  expect(await root().findByText('本层统计未完成')).toBeTruthy()
  expect(root().queryByText('0')).toBeNull()
  expect(screen.queryByText('空文件夹')).toBeNull()
  expect(send.mock.calls.some(([cmd, args]) => cmd === 'hub_project_folder_entries' && (args as {folderId: string}).folderId === 'f1')).toBe(false)
})

it('目录发生变化使旧快照过期时，只重新读取一次首页', async () => {
  const { mount, pages } = setup(q => {
    if (q.snapshotId) throw { code: 'STALE_REVISION' }
    return listing(q)
  })
  await mount('readOnly')
  fireEvent.click(root().getByLabelText('下一页'))
  expect(await screen.findByText('目录快照已更新，已返回首页')).toBeTruthy()
  expect(pages.map(q => q.snapshotId)).toEqual([undefined, 's-none', undefined])
  expect(root().getByText('1–200 / 203')).toBeTruthy()
})

it('分页拒绝访问后撤下统计、文件、在途子目录摘要，禁止改读旧接口', async () => {
  let reply!: () => void
  const { mount, pages } = setup(q => {
    if (q.relPath.length) return new Promise(resolve => { reply = () => resolve(listing(q)) })
    if (q.offset) throw { code: 'ACCESS_DENIED' }
    return listing(q)
  })
  await mount('readOnly')
  fireEvent.click(screen.getByLabelText('读取子目录的统计'))
  fireEvent.click(root().getByLabelText('下一页'))
  expect(await root().findByText('访问权限已失效')).toBeTruthy()
  await act(async () => reply())
  expect(pages).toHaveLength(3)
  expect(screen.queryByText('文档 202')).toBeNull()
  expect(screen.queryByTitle('子目录')).toBeNull()
  expect(send.mock.calls.some(([cmd, args]) => cmd === 'hub_project_folder_entries' && (args as {folderId: string}).folderId === 'f1')).toBe(false)
})

it('子目录摘要未完成时展开，迟到的摘要不能把已展开的目录报成空', async () => {
  let reply!: () => void
  const { mount, pages } = setup(q => {
    if (!q.relPath.length) return listing(q)
    const row = { ...listing(q), snapshotId: q.summaryOnly ? 'child-old' : 'child-live', complete: true,
      totalCount: 1, fileCount: 1, folderCount: 0, types: [{ ...docs, count: 1 }], matchedCount: 1,
      entries: q.summaryOnly ? [] : [entry('子文档.txt', q.relPath)], truncated: !!q.summaryOnly }
    if (q.summaryOnly) return new Promise(resolve => { reply = () => resolve(row) })
    return row
  })
  await mount('readOnly')
  fireEvent.click(screen.getByLabelText('读取子目录的统计'))
  fireEvent.click(screen.getByText('子目录', { selector: '.hub-pcanvas-node-name' }))
  await act(async () => reply())
  expect(await screen.findByTitle('子文档.txt')).toBeTruthy()
  expect(pages).toHaveLength(3)
})

it('本页列表含第 29 至 200 项，下一页与返回画布保持同一页', async () => {
  const { mount } = setup()
  await mount('readOnly')
  fireEvent.click(root().getByText('本页列表'))
  expect(await screen.findByText('文件198.txt')).toBeTruthy()
  fireEvent.click(screen.getByLabelText('下一页'))
  expect(await screen.findByText('文件201.txt')).toBeTruthy()
  fireEvent.click(screen.getByTitle('导图画布'))
  expect(await screen.findByTitle('文件201.txt')).toBeTruthy()
  expect(root().getByText('201–203 / 203')).toBeTruthy()
  expect(root().queryByText('本页列表')).toBeNull()
})

it('子目录列表切换隐藏项规则时按新规则重读该层，迟到的父层刷新不抹掉子层', async () => {
  const { mount } = setup(q => !q.relPath.length ? listing(q) : {
    ...listing(q), snapshotId: 'child', totalCount: 1, fileCount: 1, folderCount: 0, types: [{ ...docs, count: 1 }],
    matchedCount: 1, entries: [entry(q.showHidden ? '已显示.txt' : '子文档.txt', q.relPath)], truncated: false,
  })
  await mount('readOnly')
  fireEvent.click(root().getByText('本页列表'))
  fireEvent.click(screen.getByText('进入'))
  expect(await screen.findByText('子文档.txt')).toBeTruthy()
  fireEvent.click(screen.getByTitle('显示已隐藏的文件'))
  expect(await screen.findByText('已显示.txt')).toBeTruthy()
})

it('十万项可直达末页，不为中间页发出额外读取', async () => {
  const { mount, pages } = setup(q => ({
    ...listing(q), totalCount: 100000, fileCount: 99999, folderCount: 1, types: [{ ...docs, count: 99999 }],
    matchedCount: 100000, truncated: !q.offset,
    entries: q.offset ? Array.from({ length: 200 }, (_, i) => entry('第' + (99801 + i) + '项.txt')) : listing(q).entries,
  }))
  await mount('readOnly')
  fireEvent.click(root().getByLabelText('跳转到页'))
  choose('页码', '500')
  fireEvent.keyDown(root().getByLabelText('页码'), { key: 'Enter' })
  expect(await root().findByText('99801–100000 / 100000')).toBeTruthy()
  expect(pages.map(q => q.offset ?? 0)).toEqual([0, 99800])
  fireEvent.click(root().getByText('本页列表'))
  expect(await screen.findByText('第100000项.txt')).toBeTruthy()
})

const expandAll = () => {
  fireEvent.contextMenu(document.querySelector('.hub-pcanvas-folder-toggle')!)
  fireEvent.click(screen.getByRole('menuitem', { name: /全部展开/ }))
}

function children(q: FolderQuery) {
  const rows = [entry('后代', q.relPath, true), entry('子文件.txt', q.relPath)]
  return { ...listing(q), snapshotId: 'child', totalCount: 2, matchedCount: 2, types: [{ ...docs, count: 1 }],
    fileCount: 1, folderCount: 1, truncated: !!q.summaryOnly, entries: q.summaryOnly ? [] : rows }
}

it.each(['未读', '子目录只有摘要', '父目录折叠后只剩摘要'])('全部展开只读取当前层的直接子目录，支持%s', async mode => {
  const { mount, pages } = setup(q => q.relPath.length ? children(q) : listing(q))
  await mount('readOnly')
  if (mode === '子目录只有摘要') {
    fireEvent.click(screen.getByLabelText('读取子目录的统计'))
    await screen.findByText('本层 · 1 个文件 · 1 个目录')
  } else if (mode === '父目录折叠后只剩摘要') {
    toggle()
    fireEvent.click(root().getByLabelText('刷新目录'))
    await waitFor(() => expect(root().queryByText('正在读取…')).toBeNull())
  }
  expandAll()
  expect(await screen.findByTitle('子文件.txt')).toBeTruthy()
  expect(pages.filter(q => q.relPath.length && !q.summaryOnly).map(q => q.relPath)).toEqual([['子目录']])
  if (mode === '子目录只有摘要') expect(pages.at(-1)?.snapshotId).toBe('child')
  toggle()
  expect(screen.queryByTitle('子文件.txt')).toBeNull()
  expandAll()
  expect(await screen.findByTitle('子文件.txt')).toBeTruthy()
  expect(pages.filter(q => q.relPath.length && !q.summaryOnly)).toHaveLength(1)
})

it('折叠父目录立即停止尚未发出的展开请求，晚到响应不能打开已折叠目录', async () => {
  const waiting: Array<() => void> = []
  const { mount, pages } = setup(q => {
    if (q.relPath.length) return new Promise(resolve => waiting.push(() => resolve(children(q))))
    const rows = ['一', '二', '三', '四'].map(n => entry(n, [], true))
    return { ...listing(q), entries: rows, types: [], totalCount: 4, matchedCount: 4, fileCount: 0, folderCount: 4, truncated: false }
  })
  await mount('readOnly')
  expandAll()
  await waitFor(() => expect(waiting.length).toBeGreaterThan(0))
  expect(waiting.length).toBeLessThanOrEqual(2)
  toggle()
  await act(async () => { waiting.forEach(resolve => resolve()) })
  expect(screen.queryByTitle('子文件.txt')).toBeNull()
  expect(pages.filter(q => q.relPath.length).length).toBeLessThanOrEqual(2)
})

it('新分页保留宿主置顶和自然数字顺序，画布与列表跨过第 200 项不重排', async () => {
  const names = ['zz-pinned.txt', ...Array.from({ length: 201 }, (_, i) => 'file' + (i + 1) + '.txt')]
  const { mount } = setup(q => {
    const offset = q.offset ?? 0
    return { ...listing(q), entries: names.slice(offset, offset + 200).map(n => entry(n)), matchedCount: 202,
      totalCount: 202, fileCount: 202, folderCount: 0, truncated: !offset }
  })
  await mount('readOnly')
  const first = () => Array.from(document.querySelectorAll('.hub-pcanvas-folder-branch:first-child .hub-pcanvas-node-name')).map(n => n.textContent)
  expect(first().slice(0, 4)).toEqual(['zz-pinned.txt', 'file1.txt', 'file2.txt', 'file3.txt'])
  fireEvent.click(root().getByText('本页列表'))
  const rows = () => Array.from(document.querySelectorAll('.hub-dir-table tbody tr')).map(n => n.querySelector('td')!.textContent)
  expect(rows()).toEqual(names.slice(0, 200))
  fireEvent.click(screen.getByLabelText('下一页'))
  await screen.findByText('file201.txt')
  expect(rows()).toEqual(['file200.txt', 'file201.txt'])
})

it('旧宿主目录仍按客户端自然数字排序', async () => {
  const { mount } = fixture()
  const fallback = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_project_folder_entries' && (args as { folderId: string }).folderId === 'f1') {
      return { folderId: 'f1', relPath: [], totalCount: 3, truncated: false,
        entries: ['file201.txt', 'file10.txt', 'file2.txt'].map(n => entry(n)) }
    }
    return fallback(cmd, args)
  })
  await mount('readOnly')
  await screen.findByTitle('file201.txt')
  const names = Array.from(document.querySelectorAll('[data-canvas-node-key^="node:f1::"] .hub-pcanvas-node-name'))
  expect(names.map(n => n.textContent)).toEqual(['file2.txt', 'file10.txt', 'file201.txt'])
})

it.each(['首次打开', '主动刷新'])('全部展开复用%s在途的父页，返回后只读这一页的直接子目录', async mode => {
  let finish!: () => void
  let wait = mode === '首次打开'
  const { mount, pages } = setup(q => {
    if (q.relPath.length) return children(q)
    if (!wait) return listing(q)
    return new Promise(resolve => { finish = () => resolve(listing(q)) })
  })
  await mount('readOnly')
  if (!wait) {
    wait = true
    fireEvent.click(root().getByLabelText('刷新目录'))
  }
  expect(finish).toBeTypeOf('function')
  expandAll()
  expect(pages.filter(q => !q.relPath.length)).toHaveLength(mode === '首次打开' ? 1 : 2)
  expect(pages.some(q => q.relPath.length)).toBe(false)
  await act(async () => finish())
  expect(await screen.findByTitle('子文件.txt')).toBeTruthy()
  expect(pages.filter(q => q.relPath.length).map(q => q.relPath)).toEqual([['子目录']])
})

it.each(['撤权', '折叠', '新页替换'])('全部展开等待父页期间%s，旧父页不得再触发子目录读取', async mode => {
  let finish: (() => void) | undefined
  let first = true
  const { mount, pages } = setup(q => {
    if (q.relPath.length) return children(q)
    if (mode === '新页替换' && first) { first = false; return listing(q) }
    if (finish) return { ...listing(q), entries: [entry('新项.txt')], fileCount: 1, folderCount: 0, totalCount: 1,
      matchedCount: 1, types: [{ ...docs, count: 1 }], truncated: false }
    return new Promise(resolve => { finish = () => resolve(listing(q)) })
  })
  await mount('readOnly')
  if (mode === '新页替换') fireEvent.click(root().getByLabelText('刷新目录'))
  expandAll()
  if (mode === '折叠') toggle()
  if (mode === '撤权') act(() => { window.dispatchEvent(new Event('folderweave-hub-roots-changed')) })
  if (mode === '新页替换') fireEvent.click(root().getByLabelText('刷新目录'))
  expect(finish).toBeTypeOf('function')
  await act(async () => finish!())
  expect(pages.some(q => q.relPath.length)).toBe(false)
  expect(screen.queryByTitle('子文件.txt')).toBeNull()
  expect(screen.queryByText('子目录', { selector: '.hub-pcanvas-node-name' })).toBeNull()
})

it('刷新中的全部展开按新父页读取同名子目录，不能沿用已废弃的旧子页', async () => {
  let finish!: () => void
  let fresh = false
  const { mount, pages } = setup(q => {
    if (q.relPath.length) return fresh
      ? { ...children(q), entries: [entry('后代', q.relPath, true), entry('新文档.txt', q.relPath)] } : children(q)
    if (!fresh) return listing(q)
    return new Promise(resolve => { finish = () => resolve({ ...listing(q), snapshotId: 'changed' }) })
  })
  await mount('readOnly')
  expandAll()
  await screen.findByTitle('子文件.txt')
  fresh = true
  fireEvent.click(root().getByLabelText('刷新目录'))
  expandAll()
  await act(async () => finish())
  expect(await screen.findByTitle('新文档.txt')).toBeTruthy()
  expect(screen.queryByTitle('子文件.txt')).toBeNull()
  expect(pages.filter(q => q.relPath.length)).toHaveLength(2)
})

it.each([
  ['折叠同名前缀的兄弟目录', false, '合同', false, true],
  ['刷新同名前缀的兄弟目录', false, '合同', true, true],
  ['折叠祖先的同名前缀目录', true, '合同', false, true],
  ['折叠当前目录', false, '合同归档', false, false],
  ['折叠真正的祖先目录', true, '合同归档', false, false],
  ['刷新真正的祖先目录', true, '合同归档', true, false],
] as const)('%s，全部展开按完整路径段决定是否继续', async (_, nested, clicked, refresh, continues) => {
  const path = nested ? ['合同归档', '资料'] : ['合同归档']
  const dirsOnly = (q: FolderQuery, names: string[]) => ({
    ...listing(q), entries: names.map(name => entry(name, q.relPath, true)), types: [],
    totalCount: names.length, matchedCount: names.length, fileCount: 0, folderCount: names.length, truncated: false,
  })
  let finish!: () => void
  const { mount, pages } = setup(q => {
    if (!q.relPath.length) return dirsOnly(q, ['合同', '合同归档'])
    if (q.relPath[0] === '合同') return dirsOnly(q, [])
    if (q.relPath.length === path.length) return new Promise(resolve => { finish = () => resolve(dirsOnly(q, ['下级'])) })
    if (q.relPath.length < path.length) return dirsOnly(q, ['资料'])
    return children(q)
  })
  await mount('readOnly')
  const folder = (name: string) => screen.findByText(name, { selector: '.hub-pcanvas-node-name' })
  fireEvent.click(await folder('合同'))
  await screen.findByLabelText('刷新合同')
  if (nested) fireEvent.click(await folder('合同归档'))
  fireEvent.contextMenu(await folder(path.at(-1)!))
  fireEvent.click(screen.getByRole('menuitem', { name: /全部展开/ }))
  expect(finish).toBeTypeOf('function')
  fireEvent.click(refresh ? screen.getByLabelText('刷新' + clicked) : await folder(clicked))
  await act(async () => finish())
  const requests = pages.filter(q => q.relPath.includes('下级'))
  expect(requests.map(q => q.relPath)).toEqual(continues ? [[...path, '下级']] : [])
  expect(!!screen.queryByTitle('子文件.txt')).toBe(continues)
})

it.each(['翻页', '分组', '刷新'])('%s后退出局部聚焦，不恢复旧页多选或批量删除入口', async change => {
  const { mount } = setup()
  await mount('manage')
  const first = await screen.findByTitle('文件1.txt')
  fireEvent.click(first, { metaKey: true })
  fireEvent.click(screen.getByTitle('文件2.txt'), { metaKey: true })
  expect(screen.getByText('已选 2 项')).toBeTruthy()
  fireEvent.doubleClick(document.querySelector('.hub-pcanvas-folder-toggle')!)
  expect(screen.queryByText('已选 2 项')).toBeNull()
  await act(async () => {
    if (change === '分组') choose('目录分组', 'type')
    else fireEvent.click(root().getByLabelText(change === '翻页' ? '下一页' : '刷新目录'))
  })
  fireEvent.keyDown(window, { key: 'Escape' })
  expect(screen.queryByRole('navigation', { name: '聚焦路径' })).toBeNull()
  expect(screen.queryByText('已选 2 项')).toBeNull()
  fireEvent.keyDown(window, { key: 'Backspace', metaKey: true })
  expect(screen.queryByRole('dialog')).toBeNull()
})

it('子目录边缘和统计区使用本目录菜单，双击不创建画布便签', async () => {
  const { mount } = setup()
  await mount()
  const title = await screen.findByText('子目录', { selector: '.hub-pcanvas-node-name' })
  const card = title.closest<HTMLElement>('.hub-page-child')!
  fireEvent.click(card.querySelector('.hub-page-unread')!)
  await waitFor(() => expect(card.querySelector('.hub-page-summary')).toBeTruthy())
  for (const part of [card, card.querySelector('.hub-page-summary')!]) {
    fireEvent.contextMenu(part)
    expect(screen.getByRole('menuitem', { name: /添加备注/ })).toBeTruthy()
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(document.activeElement).toBe(title.closest('button'))
    await act(async () => { fireEvent.doubleClick(part) })
    expect(screen.queryByText('画布便笺')).toBeNull()
  }
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_project_canvas_meta_save')).toBe(false)
})
