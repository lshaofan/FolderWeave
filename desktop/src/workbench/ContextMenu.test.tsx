// @vitest-environment jsdom
import { useState } from 'react'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { ContextMenu } from './ContextMenu'

afterEach(() => { cleanup(); vi.useRealTimers() })

function FolderMenu({ select = vi.fn(), trigger }: { select?: () => void; trigger?: HTMLElement }) {
  const [open, setOpen] = useState(true)
  return <>
    <button>画布</button>
    {open && <ContextMenu trigger={trigger} x={20} y={20} onClose={() => setOpen(false)}
      items={[{ id: 'new', label: '新建', children: [{ id: 'folder', label: '文件夹', onSelect: select }] }]} />}
  </>
}

it('移到画布停留后关闭菜单，不需要再次点击文件夹', () => {
  vi.useFakeTimers()
  render(<FolderMenu />)
  fireEvent.mouseMove(screen.getByText('画布'), { clientX: 600, clientY: 400 })
  act(() => { vi.advanceTimersByTime(400) })
  expect(screen.queryByRole('menu')).toBeNull()
})

it('越过子菜单间隙并停留仍可点击子项', () => {
  vi.useFakeTimers()
  const select = vi.fn()
  render(<FolderMenu select={select} />)
  fireEvent.mouseEnter(screen.getByText('新建'))
  fireEvent.mouseMove(screen.getByText('画布'))
  act(() => { vi.advanceTimersByTime(100) })
  fireEvent.mouseMove(screen.getByText('文件夹'))
  act(() => { vi.advanceTimersByTime(500) })
  fireEvent.click(screen.getByText('文件夹'))
  expect(select).toHaveBeenCalledTimes(1)
  expect(screen.queryByRole('menu')).toBeNull()
})

it.each(['pointerdown', 'wheel', 'scroll', 'focusin', 'contextmenu', 'dragstart'])(
  '外部 %s 立即关闭，内部事件保留菜单', type => {
    render(<FolderMenu />)
    fireEvent(screen.getByText('新建'), new Event(type, { bubbles: true }))
    expect(screen.queryByRole('menu')).not.toBeNull()
    fireEvent(screen.getByText('画布'), new Event(type, { bubbles: true }))
    expect(screen.queryByRole('menu')).toBeNull()
  },
)

it('窗口失焦后关闭菜单', () => {
  render(<FolderMenu />)
  fireEvent.blur(window)
  expect(screen.queryByRole('menu')).toBeNull()
})

it('Esc 只关闭当前菜单，不触发画布取消选择', () => {
  const listener = vi.fn()
  window.addEventListener('keydown', listener)
  try {
    render(<FolderMenu />)
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.queryByRole('menu')).toBeNull()
    expect(listener).not.toHaveBeenCalled()
  } finally {
    window.removeEventListener('keydown', listener)
  }
})

it('打开时能直接使用键盘，Esc 返回原焦点', () => {
  const trigger = document.createElement('button')
  document.body.append(trigger)
  try {
    render(<FolderMenu trigger={trigger} />)
    expect(document.activeElement).toBe(screen.getByRole('menuitem'))
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' })
    expect(document.activeElement).toBe(trigger)
  } finally {
    trigger.remove()
  }
})

it('画布快捷键先收起菜单，仍能传给画布', () => {
  const listener = vi.fn()
  window.addEventListener('keydown', listener)
  try {
    render(<FolderMenu />)
    fireEvent.keyDown(screen.getByRole('menuitem'), { key: 'T', shiftKey: true })
    expect(screen.queryByRole('menu')).toBeNull()
    expect(listener).toHaveBeenCalledTimes(1)
  } finally {
    window.removeEventListener('keydown', listener)
  }
})

it('鼠标悬停后点击父菜单仍可选择子项', () => {
  const select = vi.fn()
  render(<FolderMenu select={select} />)
  const parent = screen.getByRole('menuitem', { name: '新建' })
  fireEvent.mouseEnter(parent)
  expect(screen.getByRole('menuitem', { name: '文件夹' })).toBeTruthy()
  fireEvent.click(parent)
  fireEvent.click(screen.getByRole('menuitem', { name: '文件夹' }))
  expect(select).toHaveBeenCalledTimes(1)
  expect(screen.queryByRole('menu')).toBeNull()
})

it('WebKit 鼠标按下不会把焦点还给外层画布，子菜单只在点击时执行一次', () => {
  const select = vi.fn()
  render(<section tabIndex={-1}><FolderMenu select={select} /></section>)
  const press = (label: string) => {
    const target = screen.getByText(label)
    // macOS 不会自动聚焦按下的按钮，默认动作会转而聚焦可聚焦的祖先。
    if (fireEvent.mouseDown(target, { button: 0 })) target.closest('section')!.focus()
    expect(screen.queryByText(label)).toBe(target)
    expect(document.activeElement).toBe(target.closest('button'))
    expect(select).not.toHaveBeenCalled()
    fireEvent.mouseUp(target)
    fireEvent.click(target)
  }
  press('新建')
  press('文件夹')
  expect(select).toHaveBeenCalledTimes(1)
  expect(screen.queryByRole('menu')).toBeNull()
})
