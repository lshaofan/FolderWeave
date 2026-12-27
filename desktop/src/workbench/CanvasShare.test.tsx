// @vitest-environment jsdom
import { StrictMode } from 'react'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import type { ShareNode } from '../bridge/hubCanvasShare'
import type { HubProjectCanvasMeta } from '../bridge/hub'
import { CanvasShare } from './CanvasShare'
import { change, click, fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })

const preview = 'hub_canvas_share_preview'
const save = 'hub_canvas_share_export'
const calls = (name: string) => send.mock.calls.filter(([cmd]) => cmd === name).map(([, args]) => args)
function setup() {
  const data = fixture()
  data.meta().freeCards.push({
    id: 'c1', kind: 'text', title: '发行提纲', content: '公开文本', color: '', x: 12, y: 80, createdAt: 1,
  })
  data.meta().nodeStyles['f2::合同.txt'] = { hidden: true, pinned: false, note: '', color: null, versionStatus: null, sortMode: null }
  const original = send.getMockImplementation()!
  const control = {
    saveError: '', previewError: '', allOverflow: false, autoMask: false, title: '发行提纲', visibleBudget: Number.POSITIVE_INFINITY,
    approved: [] as ShareNode[], release: undefined as Promise<void> | undefined,
  }
  send.mockImplementation(async (cmd, args) => {
    if (cmd === preview) {
      await control.release
      if (control.previewError) throw { code: control.previewError, message: '/private/location' }
      const { query } = args as { query: { scope: string; keys: string[]; visibleKeys: string[]; maskKeys: string[]; excludeKeys: string[] } }
      if ((query.scope === 'all' && control.allOverflow) || query.visibleKeys.length > control.visibleBudget)
        throw { code: 'REPORT_TOO_LARGE' }
      const masked = control.autoMask || query.maskKeys.includes('card:c1')
      const card = {
        sourceKey: 'card:c1', id: 'n1', parentId: null, kind: 'text', title: masked && !control.autoMask ? '已隐去' : control.title,
        content: masked ? '' : '公开文本', masked,
      }
      const nodes = [card, ...control.approved].filter(node => !query.excludeKeys.includes(node.sourceKey) &&
        (query.scope === 'all' || query.keys.includes(node.sourceKey)))
      return {
        previewId: 'proof-' + calls(preview).length, suggestedName: '画布分享.html', canExport: nodes.length > 0,
        nodes, links: [], exclusions: [{ reason: 'private', count: 2 }], warnings: ['TEXT_ONLY', 'REVIEW_REQUIRED'],
      }
    }
    if (cmd === save) {
      if (control.saveError) throw { code: control.saveError, message: '/private/location' }
      return { saved: true, fileName: '画布分享.html' }
    }
    return original(cmd, args)
  })
  return { ...data, control }
}

it('画布离线分享只提交可见目录位置，范围与脱敏变更撤下旧票据', async () => {
  await setup().mount()
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  expect(await share.findByText('公开文本')).toBeTruthy()
  expect(calls(preview)[0]).toMatchObject({ query: {
    spaceId: 's', projectId: 'p', expectedRevision: 1, scope: 'all', keys: [],
    visibleKeys: expect.arrayContaining(['f1::', 'f1::合同.txt', 'f2::']),
  } })
  const first = calls(preview)[0] as { query: { visibleKeys: string[] } }
  expect(first.query.visibleKeys).not.toContain('f2::合同.txt')
  change('分享范围', 'branch')
  expect(share.queryByText('公开文本')).toBeNull()
  change('分支节点', 'card:c1')
  click('生成分享预览')
  expect(await share.findByText('公开文本')).toBeTruthy()
  expect(calls(preview)[1]).toMatchObject({ query: { scope: 'branch', keys: ['card:c1'] } })
  fireEvent.click(screen.getByRole('button', { name: '打码 发行提纲' }))
  await waitFor(() => expect(calls(preview)[2]).toMatchObject({ query: { maskKeys: ['card:c1'] } }))
  expect(await screen.findByText('已隐去')).toBeTruthy()
  click('另存离线 HTML')
  expect(await screen.findByText(/已另存.*画布分享.html/)).toBeTruthy()
  expect(calls(save)[0]).toMatchObject({
    input: { previewId: 'proof-3' }, guard: { spaceId: 's', expectedRevision: 1, operationId: expect.any(String) },
  })
})

it('文件的离线分享可见性绑定稳定身份，可从同一菜单恢复公开', async () => {
  const { mount, writes } = setup()
  await mount()
  const file = screen.getByTitle('合同.txt')
  async function visibility(name: string) {
    fireEvent.contextMenu(file)
    fireEvent.click(await screen.findByRole('menuitem', { name: /外发可见性/ }))
    await act(async () => fireEvent.click(screen.getByRole('menuitem', { name })))
  }
  await visibility('私密')
  await waitFor(() => expect(writes[0]?.nodeStyles['target:obj-f1']).toMatchObject({
    target: { stableId: 'obj-f1', folderId: 'f1', projectId: 'p', spaceId: 's', catalogRevision: 'c1' }, visibility: 'private',
  }))
  await waitFor(() => expect(calls('hub_canvas_targets')).toContainEqual(expect.objectContaining({
    query: expect.objectContaining({ folderId: 'f1', expectedRevision: 2 }),
  })))
  await visibility('公开')
  await waitFor(() => expect(writes[1]?.nodeStyles['target:obj-f1']?.visibility).toBe('public'))
  expect(calls('hub_target_resolve').at(-1)).toMatchObject({ query: { selector: { by: 'record', stableId: 'obj-f1' } } })
})

it('卡片分享可见性由卡片菜单保存，使用画布卡片键', async () => {
  const { mount } = setup()
  await mount()
  const card = screen.getByText('发行提纲').closest('article')!
  fireEvent.contextMenu(card)
  fireEvent.click(await screen.findByRole('menuitem', { name: /外发可见性/ }))
  fireEvent.click(screen.getByRole('menuitem', { name: '内部' }))
  await waitFor(() => {
    const saved = calls('hub_project_canvas_meta_save').at(-1) as { canvasMeta: HubProjectCanvasMeta } | undefined
    expect(saved?.canvasMeta.nodeStyles['card:c1']?.visibility).toBe('internal')
  })
})

it('选区脱敏预览可取消另存、以原操作号重试，过期不保留旧预览', async () => {
  const { mount, control } = setup()
  await mount()
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  await share.findByText('公开文本')
  change('分享范围', 'selection')
  fireEvent.click(share.getByRole('checkbox', { name: '发行提纲' }))
  click('生成分享预览')
  expect(await share.findByText('公开文本')).toBeTruthy()
  expect(calls(preview)[1]).toMatchObject({ query: { scope: 'selection', keys: ['card:c1'] } })
  control.saveError = 'CANCELLED'
  click('另存离线 HTML')
  expect(await share.findByText('已取消另存。')).toBeTruthy()
  expect(share.queryByText('/private/location')).toBeNull()
  control.saveError = 'TARGET_EXISTS'
  click('另存离线 HTML')
  expect(await share.findByText('同名文件已存在，请改用其他文件名。')).toBeTruthy()
  expect(calls(save)[0]).toEqual(calls(save)[1])
  control.previewError = 'STALE_REVISION'
  click('生成分享预览')
  expect(await share.findByText('画布已变化，请返回画布重新打开分享。')).toBeTruthy()
  expect(share.queryByText('公开文本')).toBeNull()
  expect(share.queryByRole('button', { name: '另存离线 HTML' })).toBeNull()
})

it('返回画布后忽略迟到的离线分享预览', async () => {
  const { mount, control } = setup()
  await mount()
  let release: () => void = () => {}
  control.release = new Promise(resolve => { release = resolve })
  click('离线分享')
  await waitFor(() => expect(calls(preview)).toHaveLength(1))
  click('返回画布')
  await act(async () => release())
  expect(screen.queryByRole('region', { name: '离线分享' })).toBeNull()
  expect(screen.getByRole('button', { name: '离线分享' })).toBeTruthy()
  expect(calls(save)).toHaveLength(0)
})

it('分享选择器遮住受限节点、同号主题别名和受限目录后代，普通同号卡保持独立', async () => {
  const data = setup()
  const meta = data.meta()
  meta.topics.push(
    { id: 'same-topic', name: '内部主题标题哨兵', color: '', itemKeys: [] },
    { id: 'distinct', name: '私密主题哨兵', color: '', itemKeys: [] },
    { id: 'public-topic', name: '公开合并主题', color: '', itemKeys: [] },
  )
  const card = { content: '', color: '', x: 40, y: 200, createdAt: 1 }
  meta.freeCards.push(
    { ...card, id: 'same-topic', kind: 'topic', title: '拉出主题标题哨兵' },
    { ...card, id: 'distinct', kind: 'text', title: '独立的同号普通卡', content: '可公开' },
    { ...card, id: 'public-topic', kind: 'topic', title: '公开合并主题' },
    { ...card, id: 'own-private', kind: 'text', title: '独立私密卡哨兵', content: '私密正文' },
    { ...card, id: 'reference', kind: 'reference', title: '目录引用标题哨兵',
      reference: { kind: 'file', spaceId: 's', projectId: 'p', folderId: 'f1', stableId: 'obj-f1' } },
  )
  const flags = { hidden: false, pinned: false, note: '', color: null, versionStatus: null, sortMode: null } as const
  meta.nodeStyles['topic:same-topic'] = { ...flags, visibility: 'internal' }
  meta.nodeStyles['topic:distinct'] = { ...flags, visibility: 'private' }
  meta.nodeStyles['card:own-private'] = { ...flags, visibility: 'private' }
  meta.nodeStyles['f1::'] = { ...flags, visibility: 'private' }
  data.control.approved = [
    { sourceKey: 'card:distinct', id: 'n2', parentId: null, kind: 'text', title: '独立的同号普通卡', content: '', masked: false },
    { sourceKey: 'topic:public-topic', id: 'n3', parentId: null, kind: 'topic', title: '公开合并主题', content: '', masked: false },
  ]
  await data.mount()
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  await share.findByText('公开文本')
  change('分享范围', 'branch')
  for (const name of ['内部主题标题哨兵', '拉出主题标题哨兵', '私密主题哨兵',
    '独立私密卡哨兵', '目录引用标题哨兵', '合同.txt']) {
    expect(share.queryByRole('option', { name })).toBeNull()
  }
  expect(share.getByRole('option', { name: '独立的同号普通卡' })).toBeTruthy()
  expect(share.getAllByRole('option', { name: '公开合并主题' })).toHaveLength(1)
  change('分支节点', 'topic:public-topic')
  click('生成分享预览')
  await waitFor(() => expect(calls(preview)[1]).toMatchObject({ query: { scope: 'branch', keys: ['topic:public-topic'] } }))
})

it('稳定目标仍未核实的目录不在分享选择器露出原名', async () => {
  const data = setup()
  data.controls.ambiguous = true
  data.meta().nodeStyles['target:dir-f1'] = {
    target: { kind: 'folder', spaceId: 's', projectId: 'p', folderId: 'f1', stableId: 'dir-f1' },
    visibility: 'private', hidden: false, pinned: false, note: '', color: null, versionStatus: null, sortMode: null,
  }
  data.control.approved = [{ sourceKey: 'f2::', id: 'n2', parentId: null, kind: 'folder', title: 'f2', content: '', masked: false }]
  await data.mount()
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  await share.findByText('公开文本')
  change('分享范围', 'selection')
  expect(share.queryByRole('checkbox', { name: '合同.txt' })).toBeNull()
  expect(share.getByRole('checkbox', { name: 'f2' })).toBeTruthy()
})

it('自动打码后的原名不会经排除、恢复和范围选项重新露出', async () => {
  const { mount, control } = setup()
  control.autoMask = true
  await mount()
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  expect(await share.findByText('已隐去')).toBeTruthy()
  expect(share.queryByText('发行提纲')).toBeNull()
  fireEvent.click(share.getByRole('button', { name: '排除 已隐去' }))
  expect(await share.findByText('这个范围没有可分享的节点。')).toBeTruthy()
  expect(share.queryByText('发行提纲')).toBeNull()
  change('分享范围', 'branch')
  expect(share.queryByRole('option', { name: '发行提纲' })).toBeNull()
  change('分支节点', 'card:c1')
  fireEvent.click(share.getByRole('button', { name: '撤销手动排除' }))
  expect(share.queryByRole('option', { name: '发行提纲' })).toBeNull()
  expect(await share.findByText('已隐去')).toBeTruthy()
  expect(share.queryByText('发行提纲')).toBeNull()
})

it('父根可见但宿主拒绝子根标题时，分享只显示宿主核准名称', async () => {
  const { mount, control } = setup()
  control.title = '核验后可用标题'
  await mount()
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  expect(await share.findByText('核验后可用标题')).toBeTruthy()
  change('分享范围', 'selection')
  expect(share.getByRole('checkbox', { name: '核验后可用标题' })).toBeTruthy()
  expect(share.queryByRole('checkbox', { name: '合同.txt' })).toBeNull()
  expect(share.queryByRole('checkbox', { name: '发行提纲' })).toBeNull()
})

it('首轮核验失败只提供重试，成功前没有可选标题', async () => {
  const { mount, control } = setup()
  control.previewError = 'REPORT_UNAVAILABLE'
  await mount()
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  expect(await share.findByText(/当前环境暂无法另存/)).toBeTruthy()
  expect(share.getByRole('combobox', { name: '分享范围' }).matches(':disabled')).toBe(true)
  expect(share.queryByText('发行提纲')).toBeNull()
  control.previewError = ''
  click('生成分享预览')
  expect(await share.findByText('公开文本')).toBeTruthy()
  expect(share.getByRole('combobox', { name: '分享范围' }).matches(':disabled')).toBe(false)
})

it('回到画布再打开也会串行核验，旧请求不能更新新分享页', async () => {
  const { mount, control } = setup()
  await mount()
  let release: () => void = () => {}
  control.release = new Promise(resolve => { release = resolve })
  click('离线分享')
  await waitFor(() => expect(calls(preview)).toHaveLength(1))
  click('返回画布')
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  await act(async () => {})
  expect(calls(preview)).toHaveLength(1)
  expect(share.getByRole('combobox', { name: '分享范围' }).matches(':disabled')).toBe(true)
  await act(async () => release())
  expect(await share.findByText('公开文本')).toBeTruthy()
  expect(calls(preview)).toHaveLength(2)
})

it('预检未获准的原选区仍保留节点身份，界面只显示占位名', async () => {
  await setup().mount()
  fireEvent.click(screen.getByTitle('合同.txt'), { ctrlKey: true })
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  await share.findByText('公开文本')
  change('分享范围', 'selection')
  expect(share.queryByRole('checkbox', { name: '合同.txt' })).toBeNull()
  expect(share.getAllByRole<HTMLInputElement>('checkbox').filter(item => item.checked)).toHaveLength(1)
  click('生成分享预览')
  expect(await share.findByText('这个范围没有可分享的节点。')).toBeTruthy()
  expect(calls(preview)[1]).toMatchObject({ query: { scope: 'selection', keys: ['f1::合同.txt'] } })
})

it('严格模式重挂载时只发送最终页面的首轮全图请求', async () => {
  setup()
  render(<StrictMode><CanvasShare session="session" zh blocked={false} busy={false} readOnly={false}
    capture={{ projectId: 'p', spaceId: 's', expectedRevision: 1, epoch: 1, visibleKeys: [],
      folderIds: [], choices: ['card:c1'], aliases: new Map(), selected: [] }}
    back={vi.fn()} expired={vi.fn()} stale={vi.fn()} /></StrictMode>)
  expect(await screen.findByText('公开文本')).toBeTruthy()
  expect(calls(preview)).toHaveLength(1)
})

it('全图超限后可用原选区缩小范围再核验，期间不显示本机标题', async () => {
  const { mount, control } = setup()
  control.allOverflow = true
  control.approved = [{ sourceKey: 'f1::合同.txt', id: 'n2', parentId: null, kind: 'file',
    title: '获准的选区标题', content: '', masked: false }]
  await mount()
  fireEvent.click(screen.getByTitle('合同.txt'), { ctrlKey: true })
  click('离线分享')
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  expect(await share.findByText(/范围过大/)).toBeTruthy()
  expect(share.getByRole('combobox', { name: '分享范围' }).matches(':disabled')).toBe(false)
  change('分享范围', 'selection')
  expect(share.queryByRole('checkbox', { name: '合同.txt' })).toBeNull()
  expect(share.getAllByRole<HTMLInputElement>('checkbox').filter(item => item.checked)).toHaveLength(1)
  click('生成分享预览')
  expect(await share.findByRole('heading', { name: '获准的选区标题' })).toBeTruthy()
  expect(calls(preview)[1]).toMatchObject({ query: { scope: 'selection', keys: ['f1::合同.txt'] } })
  expect(share.getByRole('checkbox', { name: '获准的选区标题' })).toBeTruthy()
})


it('超过 2000 个目录位置时，保留单项选区只提交目标和看得见的祖先', async () => {
  const { control } = setup()
  control.visibleBudget = 2000
  const selected = 'f1::设计/交接.txt'
  const directories = ['f1::', 'f1::设计', selected, 'f1::历史', 'f2::',
    ...Array.from({ length: 2020 }, (_, index) => 'f1::历史/副本-' + index + '.txt')]
  control.approved = [{
    sourceKey: selected, id: 'n2', parentId: null, kind: 'file',
    title: '获准的交接标题', content: '', masked: false,
  }]
  render(<CanvasShare session="session" zh blocked={false} busy={false} readOnly={false}
    capture={{ projectId: 'p', spaceId: 's', expectedRevision: 1, epoch: 1, visibleKeys: directories,
      folderIds: ['f1', 'f2'], choices: directories, aliases: new Map(), selected: [selected] }}
    back={vi.fn()} expired={vi.fn()} stale={vi.fn()} />)
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  expect(await share.findByText(/范围过大/)).toBeTruthy()
  expect(calls(preview)[0]).toMatchObject({ query: { scope: 'all', visibleKeys: directories } })
  change('分享范围', 'selection')
  expect(share.queryByText('交接.txt')).toBeNull()
  click('生成分享预览')
  await waitFor(() => expect(calls(preview)[1]).toMatchObject({
    query: { scope: 'selection', keys: [selected], visibleKeys: ['f1::', 'f1::设计', selected] },
  }))
  expect(await share.findByRole('heading', { name: '获准的交接标题' })).toBeTruthy()
})

it('分支按路径组件收集已展开后代，切换主题后仍保留已排除目录', async () => {
  const { control } = setup()
  const selected = 'f1::设计'
  const directories = ['f1::', selected, 'f1::设计/交接.txt', 'f1::设计/展开/已见.txt',
    'f1::设计稿/草案.txt', 'f2::设计/另一份.txt']
  control.approved = [
    { sourceKey: selected, id: 'n2', parentId: null, kind: 'folder', title: '获准目录', content: '', masked: false },
    { sourceKey: 'topic:linked', id: 'n3', parentId: null, kind: 'topic', title: '引用主题', content: '', masked: false },
  ]
  render(<CanvasShare session="session" zh blocked={false} busy={false} readOnly={false}
    capture={{ projectId: 'p', spaceId: 's', expectedRevision: 1, epoch: 1, visibleKeys: directories,
      folderIds: ['f1', 'f2'], choices: [...directories, 'topic:linked'], aliases: new Map([['card:linked', 'topic:linked']]),
      selected: [], focused: selected }} back={vi.fn()} expired={vi.fn()} stale={vi.fn()} />)
  const share = within(screen.getByRole('region', { name: '离线分享' }))
  await share.findByText('公开文本')
  change('分享范围', 'branch')
  click('生成分享预览')
  expect(await share.findByRole('heading', { name: '获准目录' })).toBeTruthy()
  expect(calls(preview)[1]).toMatchObject({
    query: { scope: 'branch', keys: [selected], visibleKeys: directories.slice(0, 4) },
  })
  fireEvent.click(share.getByRole('button', { name: '排除 获准目录' }))
  expect(await share.findByText('这个范围没有可分享的节点。')).toBeTruthy()
  change('分支节点', 'topic:linked')
  click('生成分享预览')
  expect(await share.findByRole('heading', { name: '引用主题' })).toBeTruthy()
  expect(calls(preview)[3]).toMatchObject({
    query: { scope: 'branch', keys: ['topic:linked'], visibleKeys: [], excludeKeys: [selected] },
  })
})
