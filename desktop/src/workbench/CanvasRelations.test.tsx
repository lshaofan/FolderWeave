// @vitest-environment jsdom
import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { fixture, click, change, send } from './canvasFixture'
import { type HubTargetQuery } from '../bridge/hub'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset(); vi.unstubAllGlobals() })

async function linkFiles(label: string) {
  const [from, to] = screen.getAllByTitle('合同.txt')
  fireEvent.contextMenu(from!)
  fireEvent.click(screen.getByRole('menuitem', { name: /^连线到/ }))
  await act(async () => { fireEvent.click(to!) })
  await screen.findByLabelText('关系说明')
  change('关系说明', label)
  await act(async () => { click('保存关系') })
}

describe('画布关系与卡片', () => {
  it('同名文件之间的两条关系独立保存，改接到项目后撤销重新核实原端点', async () => {
    const { mount, meta, writes } = fixture()
    await mount()
    await linkFiles('依据')
    await linkFiles('替代')
    expect(meta().links.map(l => l.label)).toEqual(['依据', '替代'])
    expect(writes[0]!.links[0]).toMatchObject({
      fromKey: 'target:obj-f1', toKey: 'target:obj-f2',
      fromTarget: { spaceId: 's', projectId: 'p', folderId: 'f1', stableId: 'obj-f1', kind: 'file', catalogRevision: 'c1' },
      toTarget: { folderId: 'f2', catalogRevision: 'c1' },
    })
    expect(JSON.stringify(writes[0])).not.toContain('合同.txt')
    click('编辑关系 替代')
    change('方向', 'both')
    change('线型', 'elbow')
    change('颜色', '#124578')
    change('粗细', '5')
    change('起点位置', 'bottom')
    change('终点位置', 'right')
    fireEvent.click(screen.getByLabelText('虚线'))
    click('改接终点')
    fireEvent.click(screen.getByText('档案项目', { selector: '.hub-pcanvas-center-title' }))
    await act(async () => { click('保存关系') })
    expect(meta().links[1]).toMatchObject({ direction: 'both', shape: 'elbow', dashed: false, width: 5, color: '#124578',
      fromPort: 'bottom', toPort: 'right', toKey: 'project:p' })
    expect(meta().links[1]!.toTarget).toBeUndefined()
    await act(async () => { click('撤销画布操作') })
    expect(writes.at(-1)!.links[1]).toMatchObject({ toKey: 'target:obj-f2', toTarget: { catalogRevision: 'c4' } })
    expect(send.mock.calls.some(([cmd, args]) => cmd === 'hub_target_resolve' &&
      (args as { query: HubTargetQuery }).query.selector.by === 'record')).toBe(true)
    await act(async () => { click('重做画布操作') })
    expect(meta().links[1]!.toKey).toBe('project:p')
    click('编辑关系 依据')
    fireEvent.click(screen.getByLabelText('隐藏关系'))
    await act(async () => { click('保存关系') })
    expect(meta().links[0]!.hidden).toBe(true)
    cleanup()
    await mount()
    click('编辑关系 依据')
    fireEvent.click(screen.getByLabelText('隐藏关系'))
    await act(async () => { click('保存关系') })
    expect(meta().links[0]!.hidden).toBe(false)
    expect(meta().links[1]!.toPort).toBe('right')
  }, 15000)
})

it('短距纵向并行关系分开两条线的文字、箭头和点击区', async () => {
  const { mount, meta } = fixture()
  const measure = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const key = this.dataset.canvasNodeKey
    const top = key?.includes('f2') ? 75 : 0
    return { x: 0, y: top, left: 0, top, width: 124, height: 32, right: 124, bottom: top + 32, toJSON: () => ({}) }
  })
  try {
    const target = (folderId: string) => ({ spaceId: 's', projectId: 'p', kind: 'file' as const, folderId, stableId: 'obj-' + folderId })
    for (const label of ['依据', '替代']) meta().links.push({ id: label, label, fromKey: 'target:obj-f1', toKey: 'target:obj-f2',
      fromTarget: target('f1'), toTarget: target('f2'), shape: label === '依据' ? 'curve' : 'elbow' })
    await mount()
    await waitFor(() => expect(document.querySelectorAll('g[data-relation-id]')).toHaveLength(2))
    const centers = Array.from(document.querySelectorAll('g[data-relation-id] text'), text => Number(text.getAttribute('x')))
    expect(Math.abs(centers[1]! - centers[0]!)).toBeGreaterThanOrEqual(50)
    const tips = Array.from(document.querySelectorAll('g[data-relation-id] path[marker-end]'), path => Number(path.getAttribute('d')!.split(' ')[1]))
    expect(Math.abs(tips[1]! - tips[0]!)).toBeGreaterThan(20)
    fireEvent.click(document.querySelector('g[data-relation-id="替代"] text')!)
    expect((screen.getByLabelText('关系说明') as HTMLInputElement).value).toBe('替代')
  } finally {
    measure.mockRestore()
  }
})

const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a/X8AAAAASUVORK5CYII='
const imageFile = () => new File([Uint8Array.from(atob(png), c => c.charCodeAt(0))], 'screen.png', { type: 'image/png' })

const paste = (text = '', file?: File) => fireEvent.paste(document.querySelector('.hub-pcanvas-stage')!, {
  clipboardData: { files: file ? [file] : [], getData: (type: string) => type === 'text/plain' ? text : '' },
})

it('用户粘贴文本和链接才创建卡片，网址不加载，主题可拉出并移动', async () => {
  const { mount, writes, meta } = fixture()
  meta().topics.push({ id: 'topic1', name: '评审', color: '#123456', itemKeys: [] })
  await mount()
  expect(writes).toHaveLength(0)
  const url = 'https://offline.invalid/合同.png'
  await act(async () => { paste(url) })
  expect(meta().freeCards[0]).toMatchObject({ kind: 'url', content: url })
  expect(screen.getByText(url)).toBeTruthy()
  expect(document.querySelector('[src^="http"],[href^="http"]')).toBeNull()
  await act(async () => { paste('核对格式\n请勿外发') })
  expect(meta().freeCards[1]).toMatchObject({ kind: 'text', content: '核对格式\n请勿外发' })
  await act(async () => { click('拉出主题 评审') })
  const card = meta().freeCards[2]!
  expect(card).toMatchObject({ kind: 'topic', title: '评审' })
  const header = document.querySelector('.hub-free-card--topic header')!
  const pointer = (target: EventTarget, event: string, x: number, y: number) =>
    target.dispatchEvent(new MouseEvent(event, { bubbles: true, clientX: x, clientY: y }))
  act(() => { pointer(header, 'pointerdown', 20, 25) })
  act(() => { pointer(window, 'pointermove', 105, 195) })
  await act(async () => { pointer(window, 'pointerup', 105, 195) })
  expect(meta().freeCards[2]).toMatchObject({ x: card.x + 100, y: card.y + 200 })
  expect(send.mock.calls.some(([cmd]) => cmd === 'hub_project_item_move')).toBe(false)
  cleanup()
  await mount()
  expect(screen.getByText(url)).toBeTruthy()
  expect((document.querySelector('.hub-free-card--topic') as HTMLElement).style.left).toBe((card.x + 100) + 'px')
})

it('图片存入私有附件后仅按卡片读取，失败不留下空卡，重做复用附件', async () => {
  const { mount, writes, meta, controls } = fixture()
  await mount()
  const image = imageFile()
  vi.stubGlobal('Image', class { naturalWidth = 1; naturalHeight = 1; decode = async () => {} })
  controls.fail = 'INVALID_INPUT'
  paste('', image)
  await waitFor(() => expect(writes).toHaveLength(1))
  expect(document.querySelector('.hub-free-card--image')).toBeNull()
  expect(meta().freeCards).toHaveLength(0)
  controls.fail = ''
  paste('', image)
  await waitFor(() => expect(meta().freeCards).toHaveLength(1))
  const card = meta().freeCards[0]!
  expect(writes[1]!.freeCards[0]).toMatchObject({ kind: 'image', content: '', imageDataUrl: 'data:image/png;base64,' + png })
  expect(card.attachmentId).toBe('private')
  expect((await screen.findByRole('img', { name: '粘贴的图片' })).getAttribute('src')).toBe('data:image/png;base64,AAAA')
  await act(async () => { click('撤销画布操作') })
  expect(meta().freeCards).toHaveLength(0)
  await act(async () => { click('重做画布操作') })
  expect(writes[3]!.freeCards[0]).toMatchObject({ id: card.id, attachmentId: 'private' })
  expect(writes[3]!.freeCards[0]!.imageDataUrl).toBeUndefined()
})

it('只读、输入框和非画布页面不读取粘贴内容，不订阅剪贴板', async () => {
  const { mount, writes } = fixture()
  await mount('readOnly')
  const getData = vi.fn(() => '私密内容')
  const offer = (target: Element) => fireEvent.paste(target, { clipboardData: { files: [], getData } })
  offer(document.querySelector('.hub-pcanvas-stage')!)
  cleanup()
  await mount()
  offer(screen.getByPlaceholderText('+ 添加待办，回车保存'))
  click('详情表单')
  offer(document.body)
  expect(getData).not.toHaveBeenCalled()
  expect(writes).toHaveLength(0)
})

it.each(['错误格式', '超像素', '解码失败'])('粘贴图片%s不提交，不留空卡', async reason => {
  const { mount, writes } = fixture()
  const decode = vi.fn(async () => { throw new Error('invalid') })
  vi.stubGlobal('Image', class { decode = decode })
  await mount()
  const bytes = Uint8Array.from(atob(png), c => c.charCodeAt(0))
  if (reason === '超像素') bytes[16] = 1
  if (reason === '错误格式') bytes[0] = 0
  paste('', new File([bytes], '图.png', { type: 'image/png' }))
  await screen.findByText(/图片读取失败/)
  expect(decode).toHaveBeenCalledTimes(reason === '解码失败' ? 1 : 0)
  expect(writes).toHaveLength(0)
  expect(document.querySelector('.hub-free-card--image')).toBeNull()
})

describe('失权时只保留用户关系草稿', () => {
  const privateName = '保密报价表.png'
  const expectBlocked = (label: string) => {
    expect(document.body.textContent).not.toContain(privateName)
    expect(document.querySelector('[title*="' + privateName + '"]')).toBeNull()
    expect((screen.getByLabelText('关系说明') as HTMLInputElement).value).toBe(label)
    expect((screen.getByLabelText('线型') as HTMLSelectElement).value).toBe('elbow')
    expect((screen.getByRole('button', { name: '保存关系' }) as HTMLButtonElement).disabled).toBe(true)
  }
  it.each(['pulled', 'image', 'video'] as const)('从 %s 卡片连线后撤权，去掉文本和 title，重新点选可继续保存', async kind => {
    const { mount, writes, meta, controls } = fixture()
    meta().freeCards.push({ id: 'private', kind, title: privateName, color: '', content: privateName,
      refFolderId: 'f1', refRelPath: [privateName], x: 20, y: 30, createdAt: 1 })
    const files = await mount()
    click('从卡片连线')
    fireEvent.click(screen.getByText('档案项目', { selector: '.hub-pcanvas-center-title' }))
    change('关系说明', '手填依据')
    change('线型', 'elbow')
    controls.deny = 'f1'
    await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
    expectBlocked('手填依据')
    expect(writes).toHaveLength(0)
    await act(async () => { fireEvent.click(files[1]!) })
    await act(async () => { click('保存关系') })
    expect(writes[0]?.links[0]).toMatchObject({ label: '手填依据', shape: 'elbow', fromKey: 'target:obj-f2', toKey: 'project:p' })
  })

  it.each(['', '改写的说明'])('旧路径关系撤权仅保留显式输入“%s”，丢弃历史文件名', async edited => {
    const { mount, meta, controls } = fixture()
    const label = privateName + ' ↔ 资料'
    meta().links.push({ id: 'old', fromKey: 'f1::' + privateName, toKey: 'f2::资料', label })
    await mount()
    click('编辑关系 ' + label)
    if (edited) change('关系说明', edited)
    change('线型', 'elbow')
    controls.deny = 'f1'
    await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
    expectBlocked(edited)
    click('关闭')
    expect(screen.queryByLabelText('关系说明')).toBeNull()
  })

  it.each([
    ['未输入说明', '', ''],
    ['追加文字', '批', '批'],
    ['原有自定义说明', null, '复核 ↔ 替代'],
  ] as const)('旧关系改接保存后撤权和重开，%s不带回文件名', async (_, appended, expected) => {
    const { mount, meta, controls, writes } = fixture()
    const label = appended === null ? expected : privateName + ' ↔ 资料'
    const old = { id: 'old', fromKey: 'f1::原件/' + privateName, toKey: 'f2::资料', label }
    meta().links.push(old)
    await mount()
    click('编辑关系 ' + label)
    if (appended) change('关系说明', label + appended)
    click('改接起点')
    fireEvent.click(screen.getByText('档案项目', { selector: '.hub-pcanvas-center-title' }))
    await act(async () => { click('保存关系') })
    expect(writes[0]!.links[0]).toMatchObject({ fromKey: 'project:p', toKey: 'f2::资料', label: expected })
    await act(async () => { click('撤销画布操作') })
    expect(meta().links[0]).toEqual(old)
    await act(async () => { click('重做画布操作') })
    controls.deny = 'f1'
    await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
    const verify = () => {
      expect(document.body.textContent).not.toContain(privateName)
      expect(document.querySelector('[title*="' + privateName + '"]')).toBeNull()
      click('编辑关系 ' + (expected || '关系 1'))
      expect((screen.getByLabelText('关系说明') as HTMLInputElement).value).toBe(expected)
    }
    verify()
    cleanup()
    await mount()
    verify()
  })

  it.each([
    ['保密报价表.png ↔ 资料', '保密报价表.png ↔ 资料补', '补'],
    ['保密报价表.png ↔ 资料', '补保密报价表.png ↔ 资料', '补'],
    ['用户自定义', null, '用户自定义'],
  ])('未保存撤权仅清理自动名称，输入 %s → %s', async (label, edited, expected) => {
    const { mount, meta, controls } = fixture()
    meta().links.push({ id: 'old', fromKey: 'f1::' + privateName, toKey: 'f2::资料', label })
    await mount()
    click('编辑关系 ' + label)
    if (edited) change('关系说明', edited)
    change('线型', 'elbow')
    controls.deny = 'f1'
    await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
    expectBlocked(expected)
  })

  it.each(['ACCESS_DENIED', 'STALE_REVISION'])('新关系保存返回 %s 时保留输入和样式，撤销端点选择', async code => {
    const { mount, controls, writes } = fixture()
    await mount()
    controls.fail = code
    const [from, to] = screen.getAllByTitle('合同.txt')
    fireEvent.contextMenu(from!)
    fireEvent.click(screen.getByRole('menuitem', { name: /^连线到/ }))
    await act(async () => { fireEvent.click(to!) })
    change('关系说明', '手填关系不可丢')
    change('线型', 'elbow')
    await act(async () => { click('保存关系') })
    expectBlocked('手填关系不可丢')
    expect(document.querySelector('[title*="合同.txt"]')).toBeNull()
    expect(writes).toHaveLength(1)
  })
})

it('撤权后旧端点的延迟失败不再影响重新授权的目录和新草稿', async () => {
  const { mount, controls, writes } = fixture()
  const files = await mount()
  let deny!: () => void
  send.mockImplementationOnce(() => new Promise((_, reject) => { deny = () => reject({ code: 'ACCESS_DENIED' }) }))
  fireEvent.contextMenu(files[0]!)
  fireEvent.click(screen.getByRole('menuitem', { name: /^连线到/ }))
  fireEvent.click(screen.getByText('档案项目', { selector: '.hub-pcanvas-center-title' }))
  change('关系说明', '已输入的说明')
  controls.deny = 'f1'
  await act(async () => { fireEvent.click(screen.getAllByLabelText('刷新目录')[0]!) })
  controls.deny = ''
  await act(async () => { click('重试') })
  await act(async () => deny())
  expect(screen.getAllByTitle('合同.txt')).toHaveLength(2)
  expect((screen.getByLabelText('关系说明') as HTMLInputElement).value).toBe('已输入的说明')
  expect((screen.getByRole('button', { name: '保存关系' }) as HTMLButtonElement).disabled).toBe(true)
  expect(writes).toHaveLength(0)
})
