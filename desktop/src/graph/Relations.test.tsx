// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import type { Drawing } from '../bridge/graph'
import { graphCopy } from './copy'
import { NodeDetails } from './Relations'

const drawing: Drawing = {
  version: 1, revision: 'r1', canSave: true,
  nodes: [
    { id: 'a', kind: 'topic', state: 'ready', label: '制图' },
    { id: 'b', kind: 'topic', state: 'ready', label: '复核' },
    { id: 'c', kind: 'topic', state: 'ready', label: '交付' },
  ],
  edges: [{ id: 'e1', from: 'a', to: 'b', kind: 'reference' }],
}
const button = (name: string | RegExp) => screen.getByRole('button', { name })
const change = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } })
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
const request = vi.mocked(invoke)
afterEach(() => { cleanup(); request.mockReset() })

it('从关系清单改接端点和线条并提交一次修订', () => {
  const onEdit = vi.fn()
  render(<NodeDetails {...{ drawing, onEdit }} node={drawing.nodes[0]!} busy={false} canEdit t={graphCopy.zh} onLocate={vi.fn()}/>)
  fireEvent.click(button(/编辑关系/))
  change('终点', 'c')
  change('线型', 'elbow')
  change('箭头', 'both')
  fireEvent.click(screen.getByLabelText('隐藏连线'))
  fireEvent.click(button('保存关系'))
  expect(onEdit.mock.calls.map(([edit]) => edit)).toEqual([{
    op: 'revise', id: 'e1', from: 'a', to: 'c', kind: 'reference', style: { line: 'elbow', direction: 'both', hidden: true },
  }])
})

it('保存节点局部样式，重开能读取覆盖，取消和重置只作用于此节点', () => {
  const onEdit = vi.fn()
  const props = { drawing, onEdit, node: drawing.nodes[0]!, busy: false, canEdit: true, t: graphCopy.zh, onLocate: vi.fn() }
  const view = render(<NodeDetails {...props}/>)
  fireEvent.click(screen.getByRole('tab', { name: '样式' }))
  change('节点宽度', '280')
  change('标签', '定稿')
  fireEvent.click(button('保存样式'))
  expect(onEdit.mock.calls.map(([edit]) => edit)).toEqual([{ op: 'decorate', id: 'a', style: { width: 280, tag: '定稿' } }])
  view.unmount()
  render(<NodeDetails {...props} node={{ ...props.node, style: { width: 280, tag: '定稿' } }}/>)
  fireEvent.click(screen.getByRole('tab', { name: '样式' }))
  expect(screen.getByLabelText<HTMLInputElement>('节点宽度').value).toBe('280')
  fireEvent.click(button('恢复默认样式'))
  expect(screen.getByLabelText<HTMLInputElement>('节点宽度').value).toBe('')
  fireEvent.click(button('取消'))
  expect(screen.getByLabelText<HTMLInputElement>('节点宽度').value).toBe('280')
  expect(onEdit).toHaveBeenCalledTimes(1)
})

it('失焦时隐藏关系草稿，恢复后保留输入，原关系变化时阻止覆写', () => {
  const onEdit = vi.fn()
  const props = { drawing, onEdit, node: drawing.nodes[0]!, busy: false, canEdit: true, t: graphCopy.zh, onLocate: vi.fn() }
  const view = render(<NodeDetails {...props}/>)
  fireEvent.click(button(/编辑关系/))
  change('关系文字', '等待复核')
  view.rerender(<NodeDetails {...props} obscured/>)
  expect(screen.queryByLabelText('关系文字')).toBeNull()
  expect(screen.queryByText('制图')).toBeNull()
  view.rerender(<NodeDetails {...props}/>)
  expect(screen.getByLabelText<HTMLInputElement>('关系文字').value).toBe('等待复核')
  view.rerender(<NodeDetails {...props} drawing={{ ...drawing, revision: 'r2', edges: [
    { id: 'e1', from: 'a', to: 'c', kind: 'reference' },
  ] }}/>)
  fireEvent.click(button('保存关系'))
  expect(onEdit).not.toHaveBeenCalled()
  expect(screen.getByRole('alert').textContent).toContain('已在别处修改')
})

it('可以用键盘进入英文预览并调宽，失联后清除原先显示的内容', () => {
  const onPinChange = vi.fn(), onClose = vi.fn()
  const node = { ...drawing.nodes[0]!, kind: 'text' as const, capture: { format: 'rich' as const, content: '**合成摘录** [页面](https://example.test/long-segment)' } }
  const props = { drawing, node, busy: false, canEdit: false, t: graphCopy.en, language: 'en' as const,
    onEdit: vi.fn(), onLocate: vi.fn(), onPinChange, onClose }
  const view = render(<NodeDetails {...props}/>)
  fireEvent.keyDown(screen.getByRole('tab', { name: 'Properties' }), { key: 'ArrowRight' })
  expect(screen.getByRole('tab', { name: 'Preview' }).getAttribute('aria-selected')).toBe('true')
  expect(screen.getByText('合成摘录').tagName).toBe('STRONG')
  expect(screen.queryByRole('link')).toBeNull()
  const handle = screen.getByRole('separator', { name: 'Resize panel' })
  fireEvent.keyDown(handle, { key: 'ArrowLeft' })
  expect(handle.getAttribute('aria-valuenow')).toBe('396')
  fireEvent.click(button('Pin panel'))
  expect(onPinChange).toHaveBeenCalledWith(true)
  view.rerender(<NodeDetails {...props} node={{ ...node, state: 'unavailable' }} pinned preview/>)
  expect(screen.queryByText('合成摘录')).toBeNull()
  expect(screen.queryByText('制图')).toBeNull()
  expect(button('Pin panel').getAttribute('aria-pressed')).toBe('true')
  fireEvent.click(button('Close panel'))
  expect(onClose).toHaveBeenCalledTimes(1)
})


it('只为当前预览读取授权原件，失焦期间旧结果不进入预览', async () => {
  const node = { ...drawing.nodes[0]!, kind: 'fileReference' as const, label: '合成图.png' }
  const scope = { session: 's', cursor: 'root', canvasId: 'canvas' }
  const props = { drawing, node, scope, busy: false, canEdit: false, t: graphCopy.zh, onEdit: vi.fn(), onLocate: vi.fn() }
  let endOld: (reply: { version: number; image: string }) => void = () => undefined
  request.mockImplementationOnce(() => new Promise(resolve => { endOld = resolve }))
    .mockResolvedValueOnce({ version: 1, image: 'data:image/png;base64,bmV3' })
  const view = render(<NodeDetails {...props}/>)
  expect(request).not.toHaveBeenCalled()
  fireEvent.click(screen.getByRole('tab', { name: '预览' }))
  await screen.findByText('正在读取预览…')
  expect(request).toHaveBeenCalledWith('graph_thumbnail', { version: 1, ...scope, nodeId: 'a', revision: 'r1' })
  view.rerender(<NodeDetails {...props} obscured/>)
  await act(async () => endOld({ version: 1, image: 'data:image/png;base64,b2xk' }))
  expect(screen.queryByRole('img')).toBeNull()
  view.rerender(<NodeDetails {...props} drawing={{ ...drawing, revision: 'r2' }}/>)
  expect((await screen.findByRole('img', { name: '合成图.png' })).getAttribute('src')).toBe('data:image/png;base64,bmV3')
  expect(request).toHaveBeenLastCalledWith('graph_thumbnail', { version: 1, ...scope, nodeId: 'a', revision: 'r2' })
})

it('关系另一端失联时，清除编辑中来源敏感的关系文字', () => {
  const styled = { ...drawing, edges: drawing.edges.map(edge => ({ ...edge, style: { label: '旧来源说明' } })) }
  const props = { drawing: styled, node: drawing.nodes[0]!, busy: false, canEdit: true, t: graphCopy.zh,
    onEdit: vi.fn(), onLocate: vi.fn() }
  const view = render(<NodeDetails {...props}/>)
  fireEvent.click(button(/编辑关系/))
  expect(screen.getByLabelText<HTMLInputElement>('关系文字').value).toBe('旧来源说明')
  const nodes = styled.nodes.map(node => node.id === 'b' ? { ...node, state: 'unavailable' as const, label: null } : node)
  view.rerender(<NodeDetails {...props} drawing={{ ...drawing, revision: 'r3', nodes }}/>)
  expect(screen.queryByLabelText('关系文字')).toBeNull()
  expect(screen.queryByText('旧来源说明')).toBeNull()
  expect(screen.queryByRole('button', { name: /编辑关系/ })).toBeNull()
  expect(props.onEdit).not.toHaveBeenCalled()
})

it('预览和普通页签同步父层状态，Esc 还焦点并保留侧栏', () => {
  const props = { drawing, node: drawing.nodes[0]!, busy: false, canEdit: true, t: graphCopy.zh, onEdit: vi.fn(),
    onLocate: vi.fn(), onPreviewChange: vi.fn(), onClose: vi.fn(), onFocusNode: vi.fn() }
  const view = render(<NodeDetails {...props} preview={false}/>)
  const tab = (name: string) => screen.getByRole('tab', { name })
  fireEvent.keyDown(tab('属性'), { key: 'ArrowRight' })
  expect(props.onPreviewChange).toHaveBeenLastCalledWith(true)
  view.rerender(<NodeDetails {...props} preview/>)
  fireEvent.click(tab('样式'))
  expect(props.onPreviewChange).toHaveBeenLastCalledWith(false)
  view.rerender(<NodeDetails {...props} preview={false}/>)
  expect(tab('样式').getAttribute('aria-selected')).toBe('true')
  view.rerender(<NodeDetails {...props} preview/>)
  expect(tab('预览').getAttribute('aria-selected')).toBe('true')
  view.rerender(<NodeDetails {...props} preview={false}/>)
  expect(tab('属性').getAttribute('aria-selected')).toBe('true')
  fireEvent.click(tab('预览'))
  fireEvent.keyDown(tab('预览'), { key: 'Escape' })
  expect(props.onPreviewChange).toHaveBeenLastCalledWith(false)
  expect(props.onFocusNode).toHaveBeenCalledTimes(1)
  expect(props.onClose).not.toHaveBeenCalled()
  expect(tab('属性').getAttribute('aria-selected')).toBe('true')
})

it('附件图像解码失败时显示错误并移除损坏的图像', () => {
  const node = { ...drawing.nodes[0]!, kind: 'image' as const, capture: { format: 'png' as const, content: 'YmFk' } }
  render(<NodeDetails {...{ drawing, node }} busy={false} preview canEdit t={graphCopy.zh} onLocate={vi.fn()} onEdit={vi.fn()}/>)
  fireEvent.error(screen.getByRole('img', { name: '制图' }))
  expect(screen.queryByRole('img')).toBeNull()
  expect(screen.getByRole('alert').textContent).toContain('无法读取预览')
})


it('拒绝未知版本的原件预览回执', async () => {
  const node = { ...drawing.nodes[0]!, kind: 'fileReference' as const, label: '合成图.png' }
  const scope = { session: 's', cursor: 'root', canvasId: 'canvas' }
  request.mockResolvedValueOnce({ version: 99, image: 'data:image/png;base64,YWJj' })
  render(<NodeDetails {...{ drawing, node, scope }} busy={false} preview canEdit={false} t={graphCopy.zh}
    onEdit={vi.fn()} onLocate={vi.fn()}/>)
  expect((await screen.findByRole('alert')).textContent).toContain('无法读取预览')
  expect(screen.queryByRole('img')).toBeNull()
})
