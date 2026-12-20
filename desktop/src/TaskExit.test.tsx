// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { TaskExit } from './TaskExit'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
afterEach(() => { cleanup(); vi.resetAllMocks() })

it('完整退出时告知影响全部窗口，保留或退出均不走单窗关闭命令', async () => {
  render(<TaskExit session="s" language="zh" onExpired={vi.fn()}/>)
  const show = () => fireEvent(window, new CustomEvent('folderweave-tasks-quit-blocked', {detail: 'native-token'}))
  show()
  expect(screen.getByRole('dialog').textContent).toContain('所有窗口')
  fireEvent.click(screen.getByRole('button', { name: '继续运行' }))
  expect(invoke).not.toHaveBeenCalled()
  show()
  fireEvent.click(screen.getByRole('button', { name: '取消任务并退出' }))
  await waitFor(() => expect(invoke).toHaveBeenCalledWith('tasks_request_quit', { version: 1, session: 's', token: 'native-token' }))
  expect(invoke).toHaveBeenCalledTimes(1)
})
