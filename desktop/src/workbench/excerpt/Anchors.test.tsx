// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import type { HubFilePreviewReply, HubResolvedTarget } from '../../bridge/hub'
import { CaptureButton } from './CanvasExcerpt'
import { SourcePanel } from './SourcePanel'
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => {
  cleanup()
  vi.resetAllMocks()
})
const proof = {
  kind: 'file',
  folderId: 'f',
  relPath: ['a'],
  spaceId: 's',
  revision: 1,
  catalogRevision: 'c',
  projectId: 'p',
  stableId: 'id',
} as HubResolvedTarget
const draw = (part: Partial<HubFilePreviewReply>) => {
  const pin = vi.fn()
  const reply = { sourceVersion: 'b'.repeat(64), name: 'a', pages: [], rows: [], ...part } as HubFilePreviewReply
  const view = render(<SourcePanel session="s" proof={proof} reply={reply} zh close={vi.fn()} pin={pin} />)
  const replay = () =>
    view.rerender(
      <SourcePanel
        key="show"
        session="s"
        proof={proof}
        reply={reply}
        zh
        close={vi.fn()}
        evidence={pin.mock.calls[0]![0]}
      />,
    )
  return { pin, replay }
}
const change = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } })
const submit = () => fireEvent.click(screen.getByRole('button', { name: '钉到画布' }))
it.each(['docx', 'doc', 'wps', 'ofd', 'pptx', 'ppt', 'dps'])('按实际 %s 页码定位，不把第二页当第一页', (ext) => {
  const { pin, replay } = draw({
    kind: 'document',
    ext,
    pages: [
      { page: 1, text: '首页' },
      { page: 2, text: '实际第二页' },
    ],
  })
  change(['docx', 'doc', 'wps', 'ofd'].includes(ext) ? '页码' : '幻灯片', '2')
  submit()
  expect(pin).toHaveBeenCalledWith(
    expect.objectContaining({
      anchor:
        ['docx', 'doc', 'wps', 'ofd'].includes(ext)
          ? { type: 'pdfPageRect', page: 2, x: 0, y: 0, width: 1, height: 1 }
          : { type: 'slideIndex', slide: 2 },
      excerpt: '实际第二页',
    }),
  )
  replay()
  expect(document.querySelector('mark')?.textContent).toBe('实际第二页')
})
it('表格切换工作表、选区并定位，不能跨表沿用旧内容', () => {
  const { pin, replay } = draw({
    kind: 'table',
    sheets: ['前', '后'].map((name) => ({
      name,
      rows: [
        ['1', '2'],
        ['3', name],
      ],
      totalRows: 2,
      truncated: false,
    })),
  })
  change('工作表', '后')
  change('起始单元格', 'B2')
  change('结束单元格', 'B2')
  submit()
  expect(pin).toHaveBeenCalledWith({
    anchor: { type: 'sheetCellRange', sheet: '后', startCell: 'B2', endCell: 'B2' },
    excerpt: '后',
  })
  replay()
  expect(document.querySelector('td[data-highlight]')?.textContent).toBe('后')
})
it('视频区间秒转毫秒，错误区间不提交，回跳限制播放终点', () => {
  const { pin, replay } = draw({ kind: 'video', streamUrl: 'asset://localhost/movie' })
  mediaReady(document.querySelector('video')!, 3)
  change('开始秒', '1.25')
  submit()
  expect(pin).not.toHaveBeenCalled()
  change('结束秒', '2.5')
  submit()
  expect(pin).toHaveBeenCalledWith({ anchor: { type: 'mediaTimeRange', startMs: 1250, endMs: 2500 }, excerpt: '' })
  replay()
  const el = document.querySelector('video')!
  mediaReady(el, 3)
  expect(el.currentTime).toBe(1.25)
})
it('按新凭据和版本读取指定 PDF 页，旧页未回时不允许保存', async () => {
  const invokeMock = vi.mocked(invoke)
  invokeMock.mockImplementation(async (_, args) => ({
    page: (args as { query: { page: number } }).query.page,
    pageCount: 2,
    imageDataUrl: 'data:image/png;base64,AAAA',
  }))
  const { pin, replay } = draw({ kind: 'pdf' })
  change('页码', '2')
  submit()
  expect(pin).not.toHaveBeenCalled()
  await waitFor(() => expect(document.querySelector('.excerpt-image img')).toBeTruthy())
  submit()
  expect(pin).not.toHaveBeenCalled()
  loadImage(document.querySelector<HTMLImageElement>('.excerpt-image img')!)
  submit()
  expect(pin.mock.calls[0]?.[0]).toMatchObject({
    imageDataUrl: 'data:image/png;base64,BBBB',
    anchor: { page: 2, type: 'pdfPageRect' },
  })
  expect(invokeMock).toHaveBeenLastCalledWith(
    'hub_excerpt_pdf_page',
    expect.objectContaining({
      query: {
        spaceId: 's',
        expectedRevision: 1,
        projectId: 'p',
        folderId: 'f',
        stableId: 'id',
        catalogRevision: 'c',
        sourceVersion: 'b'.repeat(64),
        page: 2,
      },
    }),
  )
  replay()
  await waitFor(() => expect(document.querySelector('.excerpt-image [data-highlight]')).toBeTruthy())
})
it('Markdown 标题按段落序号定位第二个同名标题', () => {
  const { pin, replay } = draw({ kind: 'markdown', text: '# 同名\n\n正文\n\n# 同名' })
  change('按标题定位', '2')
  submit()
  expect(pin.mock.calls[0]?.[0].anchor).toEqual({ type: 'markdownHeading', heading: '同名', paragraphIndex: 2 })
  replay()
  expect(document.querySelector('mark')?.textContent).toBe('# 同名')
})
it('图像指针反向框选归一化原始比例并保存裁剪图', () => {
  const { pin, replay } = draw({ kind: 'image', dataUrl: 'data:image/png;base64,AAAA' })
  const image = document.querySelector<HTMLImageElement>('.excerpt-image img')!
  Object.defineProperties(image, { naturalWidth: { value: 400 }, naturalHeight: { value: 200 } })
  fireEvent.load(image)
  const surface = image.parentElement!
  vi.spyOn(surface, 'getBoundingClientRect').mockReturnValue({
    left: 20,
    top: 20,
    width: 200,
    height: 100,
  } as DOMRect)
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
    drawImage: vi.fn(),
  } as unknown as CanvasRenderingContext2D)
  vi.spyOn(HTMLCanvasElement.prototype, 'toDataURL').mockReturnValue('data:image/png;base64,AAAA')
  fireEvent.pointerDown(surface, { clientX: 170, clientY: 95, button: 0, pointerId: 1 })
  fireEvent.pointerMove(surface, { clientX: 70, clientY: 45, pointerId: 1 })
  fireEvent.pointerUp(surface, { clientX: 70, clientY: 45, pointerId: 1 })
  submit()
  expect(pin.mock.calls[0]?.[0]).toMatchObject({
    imageDataUrl: 'data:image/png;base64,AAAA',
    anchor: { type: 'imageRect', x: 0.25, y: 0.25, width: 0.5, height: 0.5 },
  })
  replay()
  expect(document.querySelector<HTMLElement>('.excerpt-image [data-highlight]')?.style.left).toBe('25%')
})

function selectText(node: Node, from: number, to: number) {
  const range = document.createRange()
  range.setStart(node, from)
  range.setEnd(node, to)
  const selection = window.getSelection()!
  selection.removeAllRanges()
  selection.addRange(range)
  fireEvent.mouseUp(document.querySelector('.excerpt-panel pre')!)
}
it('含 emoji 的重复行尾第二个词以 UTF16 偏移回跳，保留最后一个换行', () => {
  const { pin, replay } = draw({ kind: 'text', text: '📝甲方、甲方\r\n📝甲方、甲方\r\n' })
  const pre = document.querySelector('pre')!
  const line = pre.lastChild!
  selectText(line, 6, 8)
  submit()
  expect(pin.mock.calls[0]?.[0]).toEqual({
    anchor: { type: 'codeLineRange', startLine: 2, endLine: 2 },
    excerpt: '甲方',
    textOffset: 5,
  })
  replay()
  const mark = document.querySelector('mark')!
  expect(mark.textContent).toBe('甲方')
  expect(mark.previousSibling?.textContent).toBe('📝甲方、甲方\n📝甲方、')
  expect(mark.nextSibling?.textContent).toBe('\n')
})
it('无法映射选区不得默默按默认首行提交，可手选范围修正', () => {
  const { pin } = draw({ kind: 'text', text: '开头\n📝甲方、甲方\n' })
  selectText(document.querySelector('pre')!.lastChild!, 1, 2)
  submit()
  expect(pin).not.toHaveBeenCalled()
  expect(screen.getByRole('alert').textContent).toMatch(/重新选择/)
  change('结束行', '2')
  submit()
  expect(pin.mock.calls[0]?.[0].excerpt).toBe('开头\n📝甲方、甲方')
})
it('无偏移的旧摘录仍可定位唯一文字，错误偏移不猜测位置', () => {
  const reply = { kind: 'text', text: '标题和详情', name: 'a' } as HubFilePreviewReply
  const base = { anchor: { type: 'codeLineRange' as const, startLine: 1, endLine: 1 }, excerpt: '详情' }
  const renderSource = (offset?: number) => (
    <SourcePanel
      key={String(offset)}
      session="s"
      proof={proof}
      reply={reply}
      zh
      close={vi.fn()}
      evidence={offset === undefined ? base : { ...base, textOffset: offset }}
    />
  )
  const view = render(renderSource())
  expect(document.querySelector('mark')?.textContent).toBe('详情')
  view.rerender(renderSource(1))
  expect(document.querySelector('mark')).toBeNull()
  expect(screen.getByRole('alert')).toBeTruthy()
})
it.each(['video', 'audio'] as const)('%s 可以附上历史说明，改动范围后保留', (kind) => {
  const { pin, replay } = draw({ kind, streamUrl: 'fwpreview://localhost/clip' })
  mediaReady(document.querySelector(kind)!, 3)
  change('摘录说明', '保留原会议说明')
  change('结束秒', '2')
  submit()
  expect(pin.mock.calls[0]?.[0]).toMatchObject({
    excerpt: '保留原会议说明',
    anchor: { type: 'mediaTimeRange', startMs: 0, endMs: 2000 },
  })
  replay()
  expect(screen.getByText('保留原会议说明')).toBeTruthy()
})
function loadImage(image: HTMLImageElement) {
  Object.defineProperties(image, { naturalWidth: { value: 400 }, naturalHeight: { value: 200 } })
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({
    drawImage: vi.fn(),
  } as unknown as CanvasRenderingContext2D)
  vi.spyOn(HTMLCanvasElement.prototype, 'toDataURL').mockReturnValue('data:image/png;base64,BBBB')
  fireEvent.load(image)
}
it('大图仅从稳定版本的受控读取加载，完整截图后可保存，不把预览流交给裁剪', async () => {
  vi.mocked(invoke).mockResolvedValue({ imageDataUrl: 'data:image/png;base64,AAAA' })
  const { pin } = draw({ kind: 'image', streamUrl: 'fwpreview://localhost/large' })
  expect(document.querySelector('.excerpt-image img')).toBeNull()
  submit()
  expect(pin).not.toHaveBeenCalled()
  const img = (await screen.findByAltText('原图')) as HTMLImageElement
  expect(img.getAttribute('src')).toBe('data:image/png;base64,AAAA')
  expect(invoke).toHaveBeenCalledWith('hub_excerpt_image', {
    session: 's',
    version: 1,
    query: {
      spaceId: 's',
      expectedRevision: 1,
      projectId: 'p',
      folderId: 'f',
      stableId: 'id',
      catalogRevision: 'c',
      sourceVersion: 'b'.repeat(64),
    },
  })
  loadImage(img)
  submit()
  expect(pin.mock.calls[0]?.[0]).toMatchObject({ imageDataUrl: 'data:image/png;base64,BBBB' })
})
it('大图读取被拒不再使用流地址，禁止落盘', async () => {
  vi.mocked(invoke).mockRejectedValue({ code: 'ACCESS_DENIED' })
  const { pin } = draw({ kind: 'image', streamUrl: 'fwpreview://localhost/large' })
  await screen.findByRole('alert')
  expect(document.querySelector('.excerpt-image img')).toBeNull()
  submit()
  expect(pin).not.toHaveBeenCalled()
})
it('同一行有多个旧摘录匹配时标明仅定位到行，不冒充确切选区', () => {
  const reply = { kind: 'text', text: '甲方、甲方', name: 'a' } as HubFilePreviewReply
  render(
    <SourcePanel
      session="s"
      proof={proof}
      reply={reply}
      zh
      close={vi.fn()}
      evidence={{ anchor: { type: 'codeLineRange', startLine: 1, endLine: 1 }, excerpt: '甲方' }}
    />,
  )
  expect(document.querySelector('mark')?.textContent).toBe('甲方、甲方')
  expect(screen.getByText(/仅定位到行/)).toBeTruthy()
})

function mediaReady(el: HTMLMediaElement, seconds: number) {
  Object.defineProperties(el, {
    duration: { value: seconds, configurable: true },
    readyState: { value: 2, configurable: true },
  })
  fireEvent.loadedData(el)
}
it.each(['audio', 'video'] as const)('%s 未完成解码、时长无效或发生错误不得保存', (kind) => {
  const { pin } = draw({ kind, streamUrl: 'fwpreview://localhost/clip' })
  const el = document.querySelector(kind)!
  submit()
  expect(pin).not.toHaveBeenCalled()
  Object.defineProperty(el, 'duration', { value: 2, configurable: true })
  fireEvent.loadedMetadata(el)
  submit()
  expect(pin).not.toHaveBeenCalled()
  mediaReady(el, Infinity)
  submit()
  expect(pin).not.toHaveBeenCalled()
  mediaReady(el, 1)
  change('开始秒', '1.1')
  change('结束秒', '2.9')
  submit()
  expect(pin).not.toHaveBeenCalled()
  change('开始秒', '0.2')
  change('结束秒', '1')
  expect(screen.getByRole<HTMLButtonElement>('button', { name: '钉到画布' }).disabled).toBe(false)
  fireEvent.error(el)
  expect(screen.getByRole('alert').textContent).toContain('无法解码')
  submit()
  expect(pin).not.toHaveBeenCalled()
})
it('历史视频越界不定位，不允许播放错误的区间', () => {
  const reply = { kind: 'video', streamUrl: 'fwpreview://localhost/clip' } as HubFilePreviewReply
  render(
    <SourcePanel
      session="s"
      proof={proof}
      reply={reply}
      zh
      close={vi.fn()}
      evidence={{ anchor: { type: 'mediaTimeRange', startMs: 1100, endMs: 2900 }, excerpt: '原说明' }}
    />,
  )
  const el = document.querySelector('video')!
  expect(el.hasAttribute('data-highlight')).toBe(false)
  mediaReady(el, 1)
  expect(el.currentTime).toBe(0)
  expect(el.hasAttribute('data-highlight')).toBe(false)
  expect(screen.getByRole('alert').textContent).toContain('时长')
  expect(screen.getByText('原说明')).toBeTruthy()
})

it.each(['mp4', 'M4V', 'mov', 'm4a', 'wav'])('允许核实 %s，宿主拒绝时显示区间错误且保留说明', async (ext) => {
  const zh = ext !== 'm4a'
  const kind = ['m4a', 'wav'].includes(ext) ? 'audio' : 'video'
  const reply = {
    kind,
    ext,
    sourceVersion: 'b'.repeat(64),
    name: 'clip.' + ext,
    streamUrl: 'fwpreview://localhost/clip',
  } as HubFilePreviewReply
  const save = vi.fn(async (_rev, _send, reject) => {
    reject('INVALID_INPUT')
    return false
  })
  render(
    <CaptureButton
      session="s"
      proof={proof}
      reply={reply}
      save={save}
      zh={zh}
      busy={false}
      point={() => ({ x: 0, y: 0 })}
      done={vi.fn()}
      reject={vi.fn()}
    />,
  )
  fireEvent.click(screen.getByRole('button', { name: zh ? '摘录到画布' : 'Pin excerpt' }))
  mediaReady(document.querySelector(kind)!, 4)
  change(zh ? '摘录说明' : 'Excerpt note', '会议原声')
  fireEvent.click(screen.getByRole('button', { name: zh ? '钉到画布' : 'Pin to canvas' }))
  expect(save).toHaveBeenCalledTimes(1)
  expect((await screen.findByRole('alert')).textContent).toMatch(
    zh ? /无法核验媒体时长或所选时段/ : /verify the media duration or selected range/,
  )
  expect(screen.getByDisplayValue('会议原声')).toBeTruthy()
})

it.each(['确认','回跳'])('%s大范围冻结工作表时解除遮挡并首次定位 I20，改选不会抢滚动', phase => {
  const rows = Array.from({length:30},(_,r)=>Array.from({length:12},(_,c)=>r===19 && c===8?'核对目标':'其他值'))
  const reply = { kind:'table', ext:'et', rows, name:'核定明细.et', sourceVersion:'a'.repeat(64),
    sheets:[{name:'核定明细',rows,totalRows:30,truncated:false,frozenRows:12,frozenColumns:8}],
  } as HubFilePreviewReply
  const capture = { anchor:{type:'sheetCellRange',sheet:'核定明细',startCell:'I20',endCell:'I20'} as const, excerpt:'核对目标' }
  const pin = vi.fn()
  const visited: string[] = []
  const proto = HTMLTableCellElement.prototype
  const original = Object.getOwnPropertyDescriptor(proto, 'scrollIntoView')
  Object.defineProperty(proto,'scrollIntoView',{configurable:true,value(this:HTMLTableCellElement) { visited.push(this.title) }})
  try {
    render(<SourcePanel session="s" proof={proof} reply={reply} zh close={vi.fn()}
      {...(phase==='确认' ? {selection:capture, pin} : {evidence:capture})} />)
    expect(visited).toEqual(['I20'])
    expect(screen.getByTitle('I20').hasAttribute('data-highlight')).toBe(true)
    expect(screen.getByTitle('H12').style.position).not.toBe('sticky')
    if (phase === '确认') {
      fireEvent.click(screen.getByTitle('J21'))
      expect(screen.getByTitle('J21').hasAttribute('data-highlight')).toBe(true)
      expect(visited).toEqual(['I20'])
      submit()
      expect(pin).toHaveBeenCalledWith(expect.objectContaining({anchor:{...capture.anchor,startCell:'J21',endCell:'J21'}}))
    }
  } finally {
    if (original) Object.defineProperty(proto,'scrollIntoView',original)
    else Reflect.deleteProperty(proto,'scrollIntoView')
  }
})
