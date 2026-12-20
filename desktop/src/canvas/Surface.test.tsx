// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { useState } from 'react'
import { CanvasSurface } from './Surface'
import type { CanvasItem } from './layout'
import { basicSearch, type CanvasSource } from './projection'

const children = Array.from({ length: 108 }, (_, index): CanvasItem =>
  ({ id: 'n' + index, label: 'File ' + index, parent: 'root', w: 200, h: 44 }))
const root = { id: 'root', label: 'Root', w: 200, h: 44 }
const data = new Map([root, ...children].map(item => [item.id, item]))
const source: CanvasSource = {
  get: id => data.get(id),
  children: id => id === 'root' ? children.map(item => item.id) : [],
  search: query => basicSearch(data.values(), query),
}

function Fixture({ storageKey, reveal, onDismissPreview }: {
  storageKey: string; reveal?: { id: string; relatedId?: string }; onDismissPreview?: () => boolean
}) {
  const [selected, select] = useState('root')
  return <CanvasSurface {...{ storageKey, source, selected, select, reveal, onDismissPreview }} language="en" label="Fixture"
    root="root" defaultMode="tree" renderItem={(item, box, button) =>
      <button {...button} style={{ position: 'absolute', left: box.x, top: box.y, width: box.w, height: box.h }}>{item.label}</button>}/>
}

afterEach(() => { cleanup(); localStorage.clear(); vi.restoreAllMocks(); vi.unstubAllGlobals() })

it('reaches a hidden batch, locks its node across layouts, undoes the lock and isolates saved preferences', () => {
  const view = render(<Fixture storageKey="one"/>)
  const canvas = screen.getByRole('region', { name: 'Fixture' })
  const button = (name: string) => within(canvas).getByRole('button', { name })
  expect(within(canvas).queryByRole('button', { name: 'File 107' })).toBeNull()
  fireEvent.click(button('Find on canvas'))
  const search = screen.getByRole('searchbox', { name: 'Find on canvas' })
  fireEvent.change(search, { target: { value: 'File 107' } })
  fireEvent.submit(search.closest('form')!)
  const node = button('File 107')
  expect(node.getAttribute('aria-pressed')).toBe('true')
  const left = node.style.left
  fireEvent.click(button('Lock position'))
  fireEvent.change(screen.getByRole('combobox', { name: 'Layout' }), { target: { value: 'timeline' } })
  expect(button('File 107').style.left).toBe(left)
  fireEvent.keyDown(canvas, { key: 'z', code: 'KeyZ', metaKey: true })
  expect(button('File 107').style.left).not.toBe(left)
  fireEvent.click(button('Minimap'))
  view.unmount()
  render(<Fixture storageKey="other"/>)
  expect((screen.getByRole('combobox', { name: 'Layout' }) as HTMLSelectElement).value).toBe('tree')
  cleanup()
  render(<Fixture storageKey="one"/>)
  expect((screen.getByRole('combobox', { name: 'Layout' }) as HTMLSelectElement).value).toBe('timeline')
  expect(screen.getByRole('button', { name: 'Minimap' }).getAttribute('aria-pressed')).toBe('false')
  expect(localStorage.getItem('folderweave:canvas-layout:v1:one')).not.toContain('File 107')
})

it('取消拖动保留原位，完成拖动可撤销和重做', () => {
  render(<Fixture storageKey="drag"/>)
  const canvas = screen.getByRole('region', { name: 'Fixture' })
  const view = canvas.querySelector('.fw-canvas-viewport')!
  const node = within(canvas).getByRole('button', { name: 'Root' }) as HTMLButtonElement
  const initialLeft = node.style.left
  function drag() {
    fireEvent.pointerDown(node, { pointerId: 1, button: 0, clientX: 150, clientY: 200 })
    fireEvent.pointerMove(view, { pointerId: 1, clientX: 250, clientY: 280 })
  }
  drag()
  expect(node.style.left).not.toBe(initialLeft)
  fireEvent.keyDown(node, { key: 'Escape', code: 'Escape' })
  expect(node.style.left).toBe(initialLeft)
  drag()
  fireEvent.pointerUp(view, { pointerId: 1, button: 0, clientX: 250, clientY: 280 })
  const moved = node.style.left
  expect(moved).not.toBe(initialLeft)
  fireEvent.keyDown(node, { key: 'z', code: 'KeyZ', metaKey: true })
  expect(node.style.left).toBe(initialLeft)
  fireEvent.keyDown(node, { key: 'Z', code: 'KeyZ', metaKey: true, shiftKey: true })
  expect(node.style.left).toBe(moved)
})

it('从外部面板定位分页外节点并交还键盘焦点', () => {
  const view = render(<Fixture storageKey="external"/>)
  expect(screen.queryByRole('button', { name: 'File 107' })).toBeNull()
  view.rerender(<Fixture storageKey="external" reveal={{ id: 'n107' }}/>)
  const node = screen.getByRole('button', { name: 'File 107' })
  expect(document.activeElement).toBe(node)
  fireEvent.click(screen.getByRole('button', { name: 'Fit' }))
  view.rerender(<Fixture storageKey="external" reveal={{ id: 'n107' }}/>)
  expect(document.activeElement).toBe(node)
})

it('reveals both relationship endpoints from separate batches', () => {
  const view = render(<Fixture storageKey="relation"/>)
  expect(screen.queryByRole('button', { name: 'File 107' })).toBeNull()
  view.rerender(<Fixture storageKey="relation" reveal={{ id: 'n0', relatedId: 'n107' }}/>)
  expect(screen.getByRole('button', { name: 'File 107' })).toBeDefined()
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'File 0' }))
})

it('侧栏改变可用宽度时保留缩放比例', () => {
  let width = 900
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(() => ({
    x: 0, y: 0, top: 0, left: 0, right: width, bottom: 600, width, height: 600, toJSON: () => ({}),
  }))
  let notify = () => {}
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: ResizeObserverCallback) { notify = () => callback([], this as unknown as ResizeObserver) }
    observe() {}
    disconnect() {}
  })
  const view = render(<Fixture storageKey="resize"/>)
  fireEvent.click(screen.getByRole('button', {name: 'Zoom in'}))
  const zoom = view.container.querySelector('output')!
  expect(zoom.textContent).toBe('120%')
  width = 650
  act(notify)
  expect(zoom.textContent).toBe('120%')
})

it('节点焦点下 Escape 优先关闭预览', () => {
  const dismiss = vi.fn(() => true)
  render(<Fixture storageKey="dismiss" onDismissPreview={dismiss}/>)
  fireEvent.keyDown(screen.getByRole('button', { name: 'Root' }), { key: 'Escape', code: 'Escape' })
  expect(dismiss).toHaveBeenCalledOnce()
})
