// @vitest-environment jsdom
import { cleanup, fireEvent, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { click, fixture, send } from './canvasFixture'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); send.mockReset() })

it('交换包外发冲突说明如何取消项目文件夹并选择空位置', async () => {
  const { mount } = fixture()
  const original = send.getMockImplementation()!
  send.mockImplementation(async (cmd, args) => {
    if (cmd === 'hub_package_export') throw { code: 'PACKAGE_VISIBILITY_CONFLICT', message: '/private/location' }
    return original(cmd, args)
  })
  await mount()
  click('设置')
  click('导入 / 导出')
  const folders = screen.getByRole<HTMLInputElement>('checkbox', { name: /带上项目文件夹/ })
  if (!folders.checked) fireEvent.click(folders)
  click('导出到…')
  expect(await screen.findByText(/取消勾选.*项目文件夹.*选择新的空位置/)).toBeTruthy()
  expect(screen.queryByText('/private/location')).toBeNull()
  expect(folders.checked).toBe(true)
})
