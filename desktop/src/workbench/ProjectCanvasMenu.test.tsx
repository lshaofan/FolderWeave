// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { ContextMenu } from './ContextMenu'

afterEach(() => { cleanup(); vi.useRealTimers() })

it('菜单覆盖触发节点引起的 mouseleave 不代表离开窗口，真正离开仍自动收起', () => {
  vi.useFakeTimers()
  const close = vi.fn()
  render(<><button>合同</button>
    <ContextMenu x={55} y={50} items={[{ id: 'open', label: '打开' }]} onClose={close} />
  </>)
  fireEvent.mouseLeave(screen.getByText('合同'), { relatedTarget: screen.getByRole('menuitem') })
  act(() => { vi.advanceTimersByTime(1000) })
  expect(close).not.toHaveBeenCalled()
  fireEvent.mouseLeave(document.documentElement)
  act(() => { vi.advanceTimersByTime(400) })
  expect(close).toHaveBeenCalledTimes(1)
})
