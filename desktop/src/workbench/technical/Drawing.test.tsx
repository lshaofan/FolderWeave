// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { HubFilePreviewReply, HubResolvedTarget } from '../../bridge/hub'
import { FilePreviewDrawer } from '../FilePreviewDrawer'
import { SourcePanel } from '../excerpt/SourcePanel'
const cad = {
  format: 'DXF',
  activeSpace: 'model',
  background: 'dark',
  layers: [
    { name: 'WALL', visible: true },
    { name: 'NOTE', visible: true },
  ],
  entities: [
    { type: 'line', space: 'model', layer: 'WALL', start: { x: 0, y: 0 }, end: { x: 300, y: 400 } },
    {
      type: 'text',
      space: 'model',
      layer: 'NOTE',
      height: 10,
      position: { x: 10, y: 70 },
      content: '模型审图甲',
      isMtext: false,
    },
    { type: 'line', space: 'layout', layer: 'WALL', start: { x: 0, y: 0 }, end: { x: 3, y: 4 } },
    {
      type: 'text',
      space: 'layout',
      layer: 'NOTE',
      height: 1,
      position: { x: 0, y: 1 },
      content: '纸空间',
      isMtext: true,
    },
  ],
}
const reply = {
  kind: 'cad',
  cad,
  name: '矩形.dxf',
  ext: 'dxf',
  folderId: 'root',
  relPath: ['矩形.dxf'],
  pages: [],
  rows: [],
  sheets: [],
  warnings: [],
  sourceVersion: 'a'.repeat(64),
} as unknown as HubFilePreviewReply
const drawer = (
  extra: Partial<HubFilePreviewReply> = {},
  language: 'en' | 'zh' = 'zh',
  mode: 'open' | 'minimized' = 'open',
) => (
  <FilePreviewDrawer
    mode={mode}
    targetKind="file"
    folderId="root"
    entry={{
      name: reply.name,
      relPath: reply.relPath,
      kind: 'file',
      ext: reply.ext,
      sizeBytes: 1,
      modifiedAt: 0,
      childCount: null,
    }}
    preview={{ ...reply, ...extra }}
    loading={false}
    error={null}
    language={language}
    onModeChange={vi.fn()}
    onOpenExternal={vi.fn()}
    folderSummary={null}
  />
)
const png = 'data:image/png;base64,AAAA'
const ctx = new Proxy<Record<string, unknown>>({}, { get: (obj, k: string) => (obj[k] ??= vi.fn()) })
beforeEach(() => {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(ctx as never)
  vi.spyOn(HTMLCanvasElement.prototype, 'toDataURL').mockReturnValue(png)
})
afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
  vi.clearAllMocks()
})
const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))
const field = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } })
const add = (x: number, y: number) => {
  field('X', String(x))
  field('Y', String(y))
  click('加点')
}
it('模型与布局按空间和可见图层绘制真实中文，切换时清测量且不沿用其他件的状态', () => {
  const view = render(drawer())
  expect(ctx.fillText).toHaveBeenCalledWith('模型审图甲', expect.any(Number), expect.any(Number))
  click('距离')
  add(0, 0)
  add(300, 400)
  expect(screen.getByText('500')).toBeTruthy()
  click('面积')
  add(0, 0)
  add(300, 0)
  add(300, 400)
  add(0, 400)
  expect(screen.getByText('120000')).toBeTruthy()
  expect(screen.getByText('120000').closest('.cad-stage')).toBeNull()
  click('布局')
  expect(screen.queryByText('120000')).toBeNull()
  expect(ctx.fillText).toHaveBeenCalledWith('纸空间', expect.any(Number), expect.any(Number))
  click('图层')
  vi.mocked(ctx.fillText as ReturnType<typeof vi.fn>).mockClear()
  fireEvent.click(screen.getByRole('checkbox', { name: 'NOTE' }))
  expect(ctx.fillText).not.toHaveBeenCalledWith('纸空间', expect.any(Number), expect.any(Number))
  view.rerender(drawer({ sourceVersion: 'b'.repeat(64) }))
  expect(document.querySelector('canvas')?.dataset.cadSpace).toBe('model')
})
it('布局中精确定位、批注、截图随保存，回跳同坐标，拒绝跨空间越界历史', () => {
  const pin = vi.fn()
  const base = { session: 's', zh: true, proof: {} as HubResolvedTarget, reply, close: vi.fn() }
  const view = render(<SourcePanel {...base} pin={pin} />)
  click('布局')
  field('X', '3')
  field('Y', '4')
  field('摘录说明', '复核墙线')
  click('钉到画布')
  expect(pin).toHaveBeenCalledWith({
    anchor: { type: 'cadCoordLayer', space: 'layout', x: 3, y: 4, zoom: 1, layer: 'WALL' },
    excerpt: '复核墙线',
    imageDataUrl: png,
  })
  const evidence = pin.mock.calls[0]![0]
  view.rerender(<SourcePanel key="a" {...base} evidence={evidence} />)
  expect(document.querySelector('canvas')?.dataset.cadSpace).toBe('layout')
  expect(screen.getByText(/复核墙线/)).toBeTruthy()
  view.rerender(
    <SourcePanel key="b" {...base} evidence={{ ...evidence, anchor: { ...evidence.anchor, x: 300 } }} />,
  )
  expect(document.querySelector('canvas')).toBeNull()
  expect(screen.getByRole('alert')).toBeTruthy()
})
it('PSD 明示静态合成与像素尺寸，透明区域有棋盘底，缺少组件与超限分别提示', () => {
  const view = render(drawer({ kind: 'image', ext: 'psd', dataUrl: png, summary: '500 × 200 · PSD 合成图' }))
  expect(screen.getByText(/500 × 200.*静态合成/)).toBeTruthy()
  expect(screen.getByRole('img').classList.contains('psd-composite')).toBe(true)
  view.rerender(
    drawer(
      {
        kind: 'unsupported',
        ext: 'dwg',
        summary: '请手动安装受支持的本地 LibreDWG 0.14 离线组件，或选择用本机应用打开。',
      },
      'en',
    ),
  )
  expect(screen.getByText(/LibreDWG.*offline/i)).toBeTruthy()
  view.rerender(
    drawer(
      { kind: 'unsupported', ext: 'dwg', summary: '文件超出 10 MiB 的离线预览上限，可选择用本机应用打开。' },
      'en',
    ),
  )
  expect(screen.getByText(/10 MiB/)).toBeTruthy()
  expect(screen.queryByText(/LibreDWG/)).toBeNull()
})
it('旧 CAD 锚点缺空间时按模型定位，未知层不展示其他图层的内容', () => {
  const base = { session: 's', zh: true, proof: {} as HubResolvedTarget, reply, close: vi.fn() }
  const anchor = { type: 'cadCoordLayer' as const, x: 300, y: 400, layer: 'WALL', zoom: 1.75 }
  const evidence = {
    anchor,
    excerpt: '外墙',
    capturedAt: 1,
    capturedVersion: 'a'.repeat(64),
    sha256: 'b'.repeat(64),
  }
  const view = render(<SourcePanel {...base} evidence={evidence} />)
  expect(document.querySelector('canvas')?.dataset.cadSpace).toBe('model')
  expect(screen.getByText('外墙')).toBeTruthy()
  view.rerender(
    <SourcePanel key="other" {...base} evidence={{ ...evidence, anchor: { ...anchor, layer: '不存在' } }} />,
  )
  expect(document.querySelector('canvas')).toBeNull()
})
it('仅生成用户已选视图的独立打印预览，不包含文件名或工作台，也不直接调用打印', () => {
  const print = vi.spyOn(window, 'print').mockImplementation(() => {})
  render(drawer())
  click('更多')
  click('打印 / PDF')
  const src = document.querySelector('iframe')?.getAttribute('srcdoc')
  expect(src).toContain(png)
  expect(src).not.toContain(reply.name)
  expect(print).not.toHaveBeenCalled()
})
it('模型中圆和起止角按逆时针绘制，越界或未知图元拒绝测量', () => {
  const detail = {
    ...cad,
    entities: [
      { type: 'circle', layer: 'WALL', space: 'model', center: { x: 0, y: 0 }, radius: 100 },
      {
        type: 'arc',
        layer: 'WALL',
        space: 'model',
        center: { x: 0, y: 0 },
        radius: 100,
        startAngleDeg: 90,
        endAngleDeg: 180,
      },
    ],
  }
  const view = render(drawer({ cad: detail as never }))
  expect(ctx.arc).toHaveBeenCalledWith(320, 180, expect.any(Number), -Math.PI / 2, -Math.PI, true)
  view.rerender(
    drawer({ sourceVersion: 'f'.repeat(64), cad: { ...detail, entities: [{ type: 'unknown' }] } as never }),
  )
  expect(document.querySelector('canvas')).toBeNull()
  expect(screen.queryByRole('button', { name: '距离' })).toBeNull()
})
it('摘录定位越界坐标不能将旧位置误钉，框选放大以所框中心为准', () => {
  const pin = vi.fn()
  const view = render(
    <SourcePanel session="s" proof={{} as HubResolvedTarget} reply={reply} zh close={vi.fn()} pin={pin} />,
  )
  field('X', '301')
  expect((screen.getByRole('button', { name: '钉到画布' }) as HTMLButtonElement).disabled).toBe(true)
  field('X', '150')
  click('框选放大')
  const canvas = view.baseElement.querySelector('canvas')!
  vi.spyOn(canvas, 'getBoundingClientRect').mockReturnValue({
    width: 600,
    height: 400,
    left: 0,
    top: 0,
  } as DOMRect)
  fireEvent(canvas, new MouseEvent('pointerdown', { bubbles: true, button: 0, clientX: 150, clientY: 100 }))
  fireEvent(canvas, new MouseEvent('pointermove', { bubbles: true, button: 0, clientX: 450, clientY: 300 }))
  fireEvent(canvas, new MouseEvent('pointerup', { bubbles: true, button: 0, clientX: 450, clientY: 300 }))
  click('钉到画布')
  expect(pin).toHaveBeenCalledWith(
    expect.objectContaining({ anchor: expect.objectContaining({ x: 150, y: 200, zoom: 2 }) }),
  )
})

const farLayer = (hidden: boolean) =>
  ({
    ...cad,
    layers: [
      { name: 'WALL', visible: true },
      { name: 'NOTE', visible: !hidden },
    ],
    entities: [
      { type: 'line', space: 'model', layer: 'WALL', start: { x: 0, y: 0 }, end: { x: 100, y: 100 } },
      { type: 'line', space: 'model', layer: 'NOTE', start: { x: 1e8, y: 0 }, end: { x: 1e8, y: 10 } },
    ],
  }) as NonNullable<HubFilePreviewReply['cad']>
const calls = (name: string) => (ctx[name] as ReturnType<typeof vi.fn>).mock.calls
it('默认隐藏远参考层时主图按可见范围适应，像素反算命中真实端点', () => {
  render(drawer({ cad: farLayer(true) }))
  const [x, y] = calls('moveTo')[0]!
  expect(320 - x).toBeGreaterThan(145)
  expect(y - 180).toBeGreaterThan(145)
  const canvas = document.querySelector('canvas')!
  vi.spyOn(canvas, 'getBoundingClientRect').mockReturnValue({
    width: 640,
    height: 360,
    left: 0,
    top: 0,
  } as DOMRect)
  for (const name of ['pointerdown', 'pointerup'])
    fireEvent(canvas, new MouseEvent(name, { button: 0, bubbles: true, clientX: x, clientY: y }))
  expect(screen.getByText('WALL · 0, 0')).toBeTruthy()
})
it('隐藏图层后折叠重开，画面和打印保持同一可见层', () => {
  const view = render(drawer())
  click('图层')
  fireEvent.click(screen.getByRole('checkbox', { name: 'NOTE' }))
  click('收起')
  view.rerender(drawer({}, 'zh', 'minimized'))
  vi.clearAllMocks()
  view.rerender(drawer())
  click('更多')
  click('打印 / PDF')
  expect(ctx.fillText).not.toHaveBeenCalledWith('模型审图甲', expect.any(Number), expect.any(Number))
  expect(ctx.lineTo).toHaveBeenCalled()
})
it('默认全部隐藏时新摘录不自动打开图层，主动显示一个才允许钉选', () => {
  const pin = vi.fn()
  const hidden = { ...cad, layers: cad.layers.map((l) => ({ ...l, visible: false })) }
  render(
    <SourcePanel
      reply={{ ...reply, cad: hidden as never }}
      proof={{} as HubResolvedTarget}
      session="s"
      zh
      close={vi.fn()}
      pin={pin}
    />,
  )
  const button = screen.getByRole('button', { name: '钉到画布' }) as HTMLButtonElement
  expect(button.disabled).toBe(true)
  expect(ctx.lineTo).not.toHaveBeenCalled()
  click('图层')
  fireEvent.click(screen.getByRole('checkbox', { name: 'NOTE' }))
  click('收起')
  expect(button.disabled).toBe(false)
  click('钉到画布')
  expect(pin.mock.calls[0]![0].anchor).toMatchObject({ layer: 'NOTE', hiddenLayers: ['WALL'] })
})
it('实际中文测宽与多行高度参与适应，含最后一行文字和首末字符', () => {
  const long = '审图'.repeat(20),
    content = [long, ...Array(30).fill('复核')].join('\n')
  const label = {
    ...cad,
    entities: [
      {
        type: 'text',
        space: 'model',
        layer: 'NOTE',
        position: { x: 0, y: 0 },
        height: 10,
        content,
        isMtext: true,
      },
    ],
  }
  render(drawer({ cad: label as never }))
  const [, x, y] = calls('fillText')[0]!
  const last = calls('fillText').at(-1)![2]
  expect(x).toBeGreaterThan(0)
  expect(y).toBeGreaterThan(0)
  expect(last).toBeLessThan(360)
  expect(x + 40 * Number.parseFloat(ctx.font as string)).toBeLessThan(640)
})
it('隐藏远参考层后存档并回跳，保持可见层和取景范围，旧锚点仍可打开其默认隐藏的目标层', () => {
  const pin = vi.fn()
  const base = {
    session: 's',
    zh: true,
    proof: {} as HubResolvedTarget,
    reply: { ...reply, cad: farLayer(false) },
    close: vi.fn(),
  }
  const view = render(<SourcePanel {...base} pin={pin} />)
  click('图层')
  fireEvent.click(screen.getByRole('checkbox', { name: 'NOTE' }))
  click('收起')
  click('适应')
  click('钉到画布')
  const evidence = pin.mock.calls[0]![0]
  expect(evidence.anchor).toMatchObject({ x: 50, y: 50, hiddenLayers: ['NOTE'] })
  vi.clearAllMocks()
  view.rerender(<SourcePanel key="a" {...base} evidence={evidence} />)
  expect(calls('moveTo').some(([x]) => x > 640)).toBe(false)
  expect(calls('moveTo')[0]![0]).toBeLessThan(180)
  view.rerender(
    <SourcePanel
      key="b"
      {...base}
      reply={{ ...reply, cad: farLayer(true) }}
      evidence={{ ...evidence, anchor: { type: 'cadCoordLayer', layer: 'NOTE', x: 1e8, y: 0, zoom: 1 } }}
    />,
  )
  expect(calls('lineTo').some(([x]) => x === 320)).toBe(true)
})

it.each(['dwg', 'dxf'])('%s 多布局或不支持的图元提示无法完整预览与测量，不误报损坏', (ext) => {
  const summary = '图纸包含多个布局或暂不支持的图元，无法完整预览和测量，请用本机应用打开。'
  const part = { kind: 'unsupported' as const, ext, summary }
  const view = render(drawer(part, 'en'))
  expect(screen.getByText(/multiple layouts or unsupported entities.*preview.*measure.*local app/i)).toBeTruthy()
  expect(screen.queryByText(/Damaged drawing|LibreDWG/)).toBeNull()
  expect(screen.queryByRole('button', { name: 'Distance' })).toBeNull()
  expect(screen.getByRole('button', { name: 'Open file' })).toBeTruthy()
  view.rerender(drawer(part))
  expect(screen.getByText(summary)).toBeTruthy()
})
